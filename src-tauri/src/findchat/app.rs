//! The app's side of Find a chat: the accounts to search, the stream of results, and resuming one.

use std::collections::HashMap;

use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

use crate::accounts::{Accounts, AccountsError};
use crate::blocking::blocking;
use crate::findchat::{Batch, ChatFinder, Held, Source, holder};
use crate::pty::PtyManager;
use crate::saved::{Saved, TabId};
use crate::sessions::{Cli, transcript};

#[derive(Debug, thiserror::Error)]
pub enum FindError {
    #[error(transparent)]
    Accounts(#[from] AccountsError),
    #[error("that tab is not saved yet")]
    NoTab,
    // Names neither the chat nor its folder, so no transcript detail reaches an error.
    #[error("that chat is not in this tab's folder on its account")]
    NotThere,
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
        app.state::<Saved>().open_sessions(cli),
        app.state::<PtyManager>().chats(cli),
    )
}

/// A tab that moved on by `/clear` or `/resume` is still saved on the chat it left until its new one has a message.
fn open_now(
    mut saved: HashMap<String, TabId>,
    running: Vec<(TabId, String)>,
) -> HashMap<String, TabId> {
    for (tab, chat) in &running {
        saved.retain(|id, at| at != tab || id.eq_ignore_ascii_case(chat));
    }
    for (tab, chat) in running {
        saved.insert(chat.to_ascii_lowercase(), tab);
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
        let sources = sources(&accounts)?;
        Ok(finder.search(
            sources,
            &query,
            open_chats(&app, Cli::Claude),
            move |batch| {
                // Fails only once the dialog is gone, and its close stops the search.
                let _ = results.send(batch);
            },
        ))
    })
    .await
}

/// The dialog closed: the search stops and what it read leaves memory.
#[tauri::command(async)]
pub fn chat_find_close(finder: State<'_, ChatFinder>) {
    finder.close();
}

/// The account that has this chat, for a `claude --resume` typed in a tab on another one.
pub fn holder_of(app: &AppHandle, id: &str) -> Result<Option<Held>, AccountsError> {
    let sources = sources(&app.state::<Accounts>())?;
    Ok(holder(&sources, id, &open_chats(app, Cli::Claude)))
}

/// Gives a new, not yet started tab a found chat to resume, once its transcript is where the tab will look.
#[tauri::command]
pub async fn chat_resume(app: AppHandle, tab: TabId, session: String) -> Result<(), FindError> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        let saved = app.state::<Saved>();
        let saved_tab = saved.tab(tab).ok_or(FindError::NoTab)?;
        let home = accounts.chat_home(saved_tab.account)?;
        let cwd = saved_tab
            .cwd
            .unwrap_or_else(|| accounts.home().to_string_lossy().into_owned());
        transcript(&home, &cwd, &session).ok_or(FindError::NotThere)?;
        saved.set_session(tab, Cli::Claude, &session);
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_belongs_to_the_tab_running_it_and_not_to_one_that_left_it() {
        let saved = HashMap::from([("left".to_owned(), 1), ("kept".to_owned(), 2)]);

        let open = open_now(saved, vec![(1, "NEW".to_owned()), (3, "typed".to_owned())]);

        assert_eq!(
            open,
            HashMap::from([
                ("new".to_owned(), 1),
                ("kept".to_owned(), 2),
                ("typed".to_owned(), 3)
            ])
        );
    }
}
