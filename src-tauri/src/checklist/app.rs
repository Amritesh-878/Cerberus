//! The app's side of checklists and notes: where they start, which chat each tab is on, what the page hears, and its commands.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::accounts::Accounts;
use crate::blocking::blocking;
use crate::checklist::days::Day;
use crate::checklist::import::OLD_FILE;
use crate::checklist::list::Change;
use crate::checklist::{ByChat, ChecklistError, Checklists, Host, ListNo, Shown, Tabs, View};
use crate::saved::{Saved, TabId};
use crate::sessions::{Cli, has_copy};

const DAY_S: u64 = 86_400;

#[derive(Clone, Serialize)]
struct Changed<'a> {
    tab: TabId,
    #[serde(flatten)]
    shown: &'a Shown,
    #[serde(rename = "byChat")]
    by_chat: Option<ByChat>,
}

struct AppHost {
    app: AppHandle,
    saved: Saved,
}

impl Host for AppHost {
    fn known(&self, tab: TabId) -> bool {
        self.saved.tab(tab).is_some()
    }

    fn saved_chats(&self) -> HashSet<String> {
        [Cli::Claude, Cli::Agy]
            .into_iter()
            .flat_map(|cli| self.saved.open_sessions(cli).into_keys())
            .collect()
    }

    fn has_file(&self, chat: &str) -> bool {
        // With the accounts unknown, or a folder that can't be read, the chat may still be there.
        self.app.state::<Accounts>().homes().map_or(true, |homes| {
            homes
                .iter()
                .any(|home| has_copy(home, chat).unwrap_or(true))
        })
    }

    fn today(&self) -> Day {
        let since = SystemTime::now().duration_since(UNIX_EPOCH);
        since.map_or(0, |d| Day::try_from(d.as_secs() / DAY_S).unwrap_or(0))
    }

    fn changed(&self, tab: TabId, shown: &Shown, by_chat: Option<ByChat>) {
        // Fails only once the window is gone, and then nobody is left to show it.
        let _ = self.app.emit(
            "checklist",
            Changed {
                tab,
                shown,
                by_chat,
            },
        );
    }
}

/// `had_tabs` is whether a tabs file was there before `saved` opened it.
pub fn open(app: &AppHandle, config_dir: &Path, saved: &Saved, had_tabs: bool) -> Arc<Checklists> {
    let host = AppHost {
        app: app.clone(),
        saved: saved.clone(),
    };
    start(&config_dir.join(OLD_FILE), saved, had_tabs, host)
}

/// Opens the lists and keeps them on each tab's saved chat from here on.
pub(super) fn start(
    old_file: &Path,
    saved: &Saved,
    had_tabs: bool,
    host: impl Host,
) -> Arc<Checklists> {
    let tabs = match saved.load() {
        Err(_) => Tabs::Unavailable,
        Ok(loaded) if loaded.notice.is_some() || !had_tabs => Tabs::StartedOver,
        Ok(loaded) => Tabs::Saved(
            loaded
                .tree
                .tabs
                .iter()
                .map(|t| {
                    let of = |cli| saved.session_of(t.id, cli);
                    (t.id, of(Cli::Claude).or_else(|| of(Cli::Agy)))
                })
                .collect(),
        ),
    };
    let lists = Arc::new(Checklists::open(saved, old_file, &tabs, host));
    for chat in saved.open_sessions(Cli::Agy).keys() {
        lists.of_other(chat);
    }
    // Weak, since the lists hold the saved tabs too and neither would ever close.
    let kept = Arc::downgrade(&lists);
    saved.when_on_disk(move |tabs| {
        if let Some(lists) = kept.upgrade() {
            lists.keep(tabs);
        }
    });
    let followed = Arc::downgrade(&lists);
    saved.when_chat_saved(move |tab, chat| {
        if let Some(lists) = followed.upgrade() {
            if let Some(chat) = chat.filter(|chat| chat.cli != Cli::Claude) {
                lists.of_other(&chat.id);
            }
            lists.follow(tab, chat.map(|chat| chat.id.as_str()));
        }
    });
    lists
}

#[tauri::command]
pub async fn checklists_view(app: AppHandle) -> View {
    blocking(move || app.state::<Arc<Checklists>>().view()).await
}

/// The version the notes have after it.
#[tauri::command]
pub async fn notes_change(
    app: AppHandle,
    tab: TabId,
    list: ListNo,
    text: String,
    version: String,
) -> Result<String, ChecklistError> {
    blocking(move || {
        app.state::<Arc<Checklists>>()
            .notes_by_user(tab, list, &text, &version)
    })
    .await
}

#[tauri::command]
pub async fn checklist_change(
    app: AppHandle,
    tab: TabId,
    list: ListNo,
    change: Change,
) -> Result<(), ChecklistError> {
    blocking(move || app.state::<Arc<Checklists>>().by_user(tab, list, &change)).await
}
