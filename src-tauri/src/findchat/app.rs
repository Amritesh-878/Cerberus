//! The app's side of Find a chat: the accounts to search, the stream of results, and resuming one.

use std::collections::HashMap;

use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

use crate::accounts::{Accounts, AccountsError};
use crate::blocking::blocking;
use crate::findchat::{Batch, ChatFinder, Held, Places, Source, holder};
use crate::handover::ready_found;
use crate::pty::PtyManager;
use crate::saved::{Saved, TabId};
use crate::sessions::carry::CarryError;
use crate::sessions::{ChatId, Cli, is_session_id};

#[derive(Debug, thiserror::Error)]
pub enum FindError {
    #[error(transparent)]
    Accounts(#[from] AccountsError),
    #[error("that tab is not saved yet")]
    NoTab,
    // Names neither the chat nor its folder, so no transcript detail reaches an error.
    #[error("that chat is not on its account any more")]
    NotThere,
    #[error(transparent)]
    Carry(CarryError),
    #[error("that chat is already open in another tab")]
    OpenElsewhere,
    #[error("that is not a chat's id")]
    BadId,
}

impl serde::Serialize for FindError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

/// Every account's folder, or with no account set up, the default one that tabs then use.
fn sources(accounts: &Accounts) -> Result<Vec<Source>, AccountsError> {
    let profiles = accounts.load()?;
    if profiles.accounts.is_empty() {
        return Ok(vec![Source {
            account: None,
            config_dir: accounts.claude_home(None)?,
        }]);
    }
    profiles
        .accounts
        .iter()
        .map(|a| {
            Ok(Source {
                account: Some(a.id),
                config_dir: accounts.claude_home(Some(a.id))?,
            })
        })
        .collect()
}

/// Which tab has each of `cli`'s chats: the one running it, else the one saved on it.
pub fn open_chats(app: &AppHandle, cli: Cli) -> HashMap<String, TabId> {
    open_now(
        cli,
        app.state::<Saved>().open_sessions(cli),
        app.state::<PtyManager>().chats(),
    )
}

/// The tab that has this chat now.
pub fn tab_with(app: &AppHandle, chat: &ChatId) -> Option<TabId> {
    open_chats(app, chat.cli)
        .get(&chat.id.to_ascii_lowercase())
        .copied()
}

/// A tab that moved on by `/clear`, `/resume` or another program is still saved on the chat it left until its new one has a message.
fn open_now(
    cli: Cli,
    mut saved: HashMap<String, TabId>,
    running: Vec<(TabId, Option<ChatId>)>,
) -> HashMap<String, TabId> {
    for (tab, chat) in &running {
        saved.retain(|id, at| {
            at != tab || chat.as_ref().is_some_and(|c| c.is(&ChatId::new(cli, id)))
        });
    }
    for (tab, chat) in running {
        if let Some(chat) = chat.filter(|chat| chat.cli == cli) {
            saved.insert(chat.id.to_ascii_lowercase(), tab);
        }
    }
    saved
}

/// Searches every account's chats for `query`. Results stream on `results`, and the number returned names this search.
#[tauri::command]
pub async fn chat_find(
    app: AppHandle,
    query: String,
    results: Channel<Batch>,
) -> Result<u64, FindError> {
    blocking(move || {
        let finder = app.state::<ChatFinder>();
        let accounts = app.state::<Accounts>();
        let places = Places {
            sources: sources(&accounts)?,
            folders: app.state::<Saved>().all_folders(),
        };
        let titles = results.clone();
        let (claudes, agys) = (app.clone(), app.clone());
        // Each send fails only once the dialog is gone, and its close stops the search.
        let search = finder.search(
            places,
            &query,
            move || open_chats(&claudes, Cli::Claude),
            move |batch| {
                let _ = results.send(batch);
            },
        );
        finder.titles(
            search,
            &query,
            move || open_chats(&agys, Cli::Agy),
            move |batch| {
                let _ = titles.send(batch);
            },
        );
        Ok(search)
    })
    .await
}

/// The dialog closed: the search stops and what it read leaves memory.
#[tauri::command(async)]
pub fn chat_find_close(finder: State<'_, ChatFinder>) {
    finder.close();
}

/// The tab that has a found chat now, since its row may be older than the tab's move to another chat.
#[tauri::command]
pub async fn chat_tab(app: AppHandle, cli: Cli, session: String) -> Option<TabId> {
    blocking(move || tab_with(&app, &ChatId::new(cli, &session))).await
}

/// The account that has this chat, for a `claude --resume` typed in a tab on another one.
pub fn holder_of(app: &AppHandle, id: &str) -> Result<Option<Held>, AccountsError> {
    let sources = sources(&app.state::<Accounts>())?;
    Ok(holder(&sources, id, &open_chats(app, Cli::Claude)))
}

/// The list may be older than another tab's start on the same chat, so that is checked again.
fn may_resume(id: &str, tab: TabId, open: &HashMap<String, TabId>) -> Result<(), FindError> {
    if !is_session_id(id) {
        return Err(FindError::BadId);
    }
    match open.get(&id.to_ascii_lowercase()) {
        Some(other) if *other != tab => Err(FindError::OpenElsewhere),
        _ => Ok(()),
    }
}

/// Gives a new, not yet started tab a found chat to resume, once its newest copy is where the tab will look.
#[tauri::command]
pub async fn chat_resume(app: AppHandle, tab: TabId, session: String) -> Result<(), FindError> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        let saved = app.state::<Saved>();
        let saved_tab = saved.tab(tab).ok_or(FindError::NoTab)?;
        if Cli::of_program(&saved_tab.program) == Some(Cli::Agy) {
            // Cerberus has no file of an Antigravity chat to look at; one that is gone is told once `agy` runs.
            may_resume(&session, tab, &open_chats(&app, Cli::Agy))?;
            saved.give_found(tab, Cli::Agy, &session);
            return Ok(());
        }
        let home = accounts.chat_home(saved_tab.account)?;
        let cwd = saved_tab
            .cwd
            .unwrap_or_else(|| accounts.home().to_string_lossy().into_owned());
        ready_found(&home, &cwd, &session).map_err(|e| match e {
            CarryError::Missing => FindError::NotThere,
            other => FindError::Carry(other),
        })?;
        saved.give_found(tab, Cli::Claude, &session);
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_webview_saves_nothing_typed_in_the_search_box() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();

        // WebView2's form history ignores `autocomplete="off"`, so only the window's switch stops it.
        for window in config["app"]["windows"].as_array().unwrap() {
            assert_eq!(window["generalAutofillEnabled"], false);
        }
    }

    #[test]
    fn an_antigravity_chat_resumes_once_and_only_by_an_id() {
        let open = HashMap::from([("aaaaaaaa-1".to_owned(), 7)]);

        assert!(may_resume("aaaaaaaa-2", 9, &open).is_ok());
        assert!(may_resume("aaaaaaaa-1", 7, &open).is_ok());
        assert!(matches!(
            may_resume("AAAAAAAA-1", 9, &open),
            Err(FindError::OpenElsewhere)
        ));
        for odd in ["--help", "a b", "a&calc", ""] {
            assert!(matches!(may_resume(odd, 9, &open), Err(FindError::BadId)));
        }
    }

    #[test]
    fn a_chat_belongs_to_the_tab_running_it_and_not_to_one_that_left_it() {
        let saved = HashMap::from([("left".to_owned(), 1), ("kept".to_owned(), 2)]);

        let on = |id| Some(ChatId::new(Cli::Claude, id));
        let open = open_now(Cli::Claude, saved, vec![(1, on("NEW")), (3, on("typed"))]);

        assert_eq!(
            open,
            HashMap::from([
                ("new".to_owned(), 1),
                ("kept".to_owned(), 2),
                ("typed".to_owned(), 3)
            ])
        );
    }

    #[test]
    fn a_tab_now_on_another_programs_chat_or_one_it_cannot_hold_has_left_its_own() {
        for cli in [Cli::Claude, Cli::Agy] {
            let other = if cli == Cli::Agy {
                Cli::Claude
            } else {
                Cli::Agy
            };
            let saved = HashMap::from([
                ("one".to_owned(), 1),
                ("two".to_owned(), 2),
                ("three".to_owned(), 3),
            ]);

            let running = vec![(1, Some(ChatId::new(other, "one"))), (2, None)];
            let open = open_now(cli, saved, running);

            assert_eq!(open, HashMap::from([("three".to_owned(), 3)]));
        }
    }
}
