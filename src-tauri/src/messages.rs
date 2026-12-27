//! The app's side of messages between accounts: naming tabs, telling the webview, and its commands.

use std::io;

use tauri::{AppHandle, Emitter, Manager, State};

use crate::accounts::{Accounts, AccountsError, Profiles};
use crate::blocking::blocking;
use crate::bridge::{Bridge, BridgeError, Decided, Decision, Hooks, Label, Snapshot};
use crate::checklist::chat::Changes;
use crate::checklist::{self, Checklists};
use crate::live::Live;
use crate::pty::PtyManager;
use crate::saved::{Saved, TabId};
use crate::work::Doings;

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
            .unwrap_or_else(|| "Default account".to_owned());
        Label {
            account,
            place: place.map_or_else(|| format!("tab {tab}"), |(_, place)| place),
        }
    }

    fn changed(&self, snapshot: Snapshot) {
        // Fails only once the window is gone, and then nobody is left to show it.
        let _ = self.0.emit("bridge", snapshot);
    }

    fn last_reply(&self, tab: TabId) -> Option<String> {
        self.0.state::<Live>().last_reply(tab)
    }

    fn asks(&self, tab: TabId) -> bool {
        self.0.state::<Doings>().asks(tab)
    }

    fn read_by(&self, tab: TabId, reader: TabId) {
        let by = self.label(reader).text();
        let _ = self.0.emit("bridge-read", ReadBy { tab, by });
    }

    fn read_checklist(&self, tab: TabId) -> (String, bool) {
        if self.0.state::<Saved>().tab(tab).is_none() {
            return checklist::no_tab();
        }
        self.0.state::<Checklists>().read_by_chat(tab)
    }

    fn update_checklist(&self, tab: TabId, changes: &Changes) -> (String, bool) {
        if self.0.state::<Saved>().tab(tab).is_none() {
            return checklist::no_tab();
        }
        self.0.state::<Checklists>().changed_by_chat(tab, changes)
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

#[tauri::command]
pub async fn set_messages(app: AppHandle, on: bool) -> Result<Profiles, AccountsError> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        accounts.set_messages(on)
    })
    .await
}
