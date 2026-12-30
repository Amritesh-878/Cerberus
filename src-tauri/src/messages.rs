//! The app's side of messages between accounts: naming tabs, telling the webview, and its commands.

use std::io;
use std::sync::{Arc, Mutex, PoisonError};

use tauri::{AppHandle, Emitter, Manager, State};

use crate::accounts::{Accounts, AccountsError, Profiles};
use crate::blocking::blocking;
use crate::bridge::adding::Verdict;
use crate::bridge::{Bridge, BridgeError, Decided, Decision, Hooks, Label, Snapshot};
use crate::checklist::Checklists;
use crate::checklist::chat::Changes;
use crate::checklist::notes::NotesAsk;
use crate::live::{FinishedReply, Live};
use crate::pty::PtyManager;
use crate::saved::{Saved, TabId};
use crate::services::Services;
use crate::services::chat::{Action, Added, Told, Wanted};
use crate::services::store::{Draft, ServiceId, StoreError};
use crate::work::Doings;

const NO_TAB: &str = "This tab isn't saved, so it has no services.";

pub struct AppHooks(pub AppHandle);

impl Hooks for AppHooks {
    fn label(&self, tab: TabId) -> Label {
        let place = self.0.state::<Saved>().place(tab);
        let account = place
            .as_ref()
            .and_then(|(account, _)| *account)
            .and_then(|id| {
                let profiles = self.0.state::<Accounts>().load().ok()?;
                profiles.account(id).ok().map(|a| a.name.clone())
            })
            .unwrap_or_else(|| {
                // One Google login per computer, so its tabs have no account to name.
                let is_agy = self.0.state::<Bridge>().runs_antigravity(tab);
                if is_agy {
                    "Antigravity"
                } else {
                    "Default account"
                }
                .to_owned()
            });
        Label {
            account,
            place: place.map_or_else(|| format!("tab {tab}"), |(_, place)| place),
        }
    }

    fn changed(&self, snapshot: Snapshot) {
        // Fails only once the window is gone, and then nobody is left to show it.
        let _ = self.0.emit("bridge", snapshot);
    }

    fn last_reply(&self, tab: TabId) -> Option<FinishedReply> {
        self.0.state::<Live>().last_reply(tab)
    }

    fn asks(&self, tab: TabId) -> bool {
        self.0.state::<Doings>().asks(tab)
    }

    fn read_by(&self, tab: TabId, reader: TabId) {
        let by = self.label(reader).text();
        let _ = self.0.emit("bridge-read", ReadBy { tab, by });
    }

    fn read_checklist(&self, tab: TabId, chat: Option<&str>) -> (String, bool) {
        self.0.state::<Arc<Checklists>>().read_by_chat(tab, chat)
    }

    fn update_checklist(
        &self,
        tab: TabId,
        chat: Option<&str>,
        changes: &Changes,
    ) -> (String, bool) {
        self.0
            .state::<Arc<Checklists>>()
            .changed_by_chat(tab, chat, changes)
    }

    fn notes(&self, tab: TabId, chat: Option<&str>, ask: &NotesAsk) -> (String, bool) {
        self.0.state::<Arc<Checklists>>().notes(tab, chat, ask)
    }

    fn read_services(&self, tab: TabId, service: Option<ServiceId>, lines: Option<u32>) -> Told {
        match self.0.state::<Saved>().folders(tab) {
            Some(folders) => self
                .0
                .state::<Services>()
                .read_by_chat(&folders, service, lines),
            None => (NO_TAB.to_owned(), true),
        }
    }

    fn control_service(&self, tab: TabId, service: ServiceId, action: Action) -> Told {
        match self.0.state::<Saved>().folders(tab) {
            Some(folders) => {
                self.0
                    .state::<Services>()
                    .control_by_chat((tab, &folders), service, action)
            }
            None => (NO_TAB.to_owned(), true),
        }
    }

    fn service_wanted(&self, tab: TabId, wanted: &Wanted) -> Result<Draft, String> {
        let folders = self.0.state::<Saved>().folders(tab).ok_or(NO_TAB)?;
        self.0.state::<Services>().proposed(&folders, wanted)
    }

    fn add_service(
        &self,
        tab: TabId,
        asked: &Draft,
        approved: &Draft,
    ) -> Result<Added, StoreError> {
        self.0
            .state::<Services>()
            .add_for_chat(tab, asked, approved)
    }

    fn service_added(&self, tab: TabId, asked: &Draft, added: &Added, cancelled: bool) -> Told {
        match self.0.state::<Saved>().folders(tab) {
            Some(folders) => self
                .0
                .state::<Services>()
                .added_for_chat(&folders, asked, added, cancelled),
            None => (NO_TAB.to_owned(), true),
        }
    }
}

/// Tells the webview that a tab's reply was read, and by which tab.
#[derive(Clone, serde::Serialize)]
struct ReadBy {
    tab: TabId,
    by: String,
}

#[tauri::command(async)]
pub fn bridge_snapshot(bridge: State<'_, Bridge>) -> Snapshot {
    bridge.snapshot()
}

/// Approve, edit or reject a waiting message; an approval returns once it is delivered or typed in.
#[tauri::command]
pub async fn bridge_decide(
    app: AppHandle,
    id: u64,
    decision: Decision,
) -> Result<Decided, BridgeError> {
    blocking(move || {
        let bridge = app.state::<Bridge>();
        let manager = app.state::<PtyManager>();
        bridge.decide(id, decision, |pty, bytes| {
            manager.write(pty, bytes).map_err(io::Error::other)
        })
    })
    .await
}

/// Approve, change or reject a service a chat asks for; an approval saves it and starts it.
#[tauri::command]
pub async fn bridge_decide_service(
    app: AppHandle,
    id: u64,
    verdict: Verdict,
) -> Result<(), BridgeError> {
    blocking(move || app.state::<Bridge>().decide_service(id, verdict)).await
}

/// Types an approved message that reached an inbox but never showed into the target's input.
#[tauri::command]
pub async fn bridge_type_in(app: AppHandle, id: u64) -> Result<(), BridgeError> {
    blocking(move || {
        let bridge = app.state::<Bridge>();
        let manager = app.state::<PtyManager>();
        bridge.type_in(id, |pty, bytes| {
            manager.write(pty, bytes).map_err(io::Error::other)
        })
    })
    .await
}

/// The user closed an unconfirmed message's notice, so its kept text is dropped.
#[tauri::command(async)]
pub fn bridge_discard(bridge: State<'_, Bridge>, id: u64) {
    bridge.discard(id);
}

/// Held from the save to the bridge, so of two quick clicks the later one counts in both.
static SWITCHING: Mutex<()> = Mutex::new(());

#[tauri::command]
pub async fn set_messages(app: AppHandle, on: bool) -> Result<Profiles, AccountsError> {
    blocking(move || {
        let _switching = SWITCHING.lock().unwrap_or_else(PoisonError::into_inner);
        let profiles = app.state::<Accounts>().set_messages(on)?;
        app.state::<Bridge>().messages(profiles.messages);
        Ok(profiles)
    })
    .await
}
