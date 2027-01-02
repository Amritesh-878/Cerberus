//! The app's side of messages between accounts: naming tabs, telling the webview, and its commands.

use std::io;
use std::sync::{Arc, Mutex, PoisonError};

use tauri::{AppHandle, Emitter, Manager, State};

use crate::accounts::{AccountId, Accounts, AccountsError, Profiles};
use crate::agy_prompt;
use crate::blocking::blocking;
use crate::bridge::adding::Verdict;
use crate::bridge::outbox::Prompt;
use crate::bridge::{Bridge, BridgeError, Decided, Decision, Hooks, Label, Snapshot};
use crate::checklist::Checklists;
use crate::checklist::chat::Changes;
use crate::checklist::notes::NotesAsk;
use crate::live::{FinishedReply, Live};
use crate::pty::{PtyManager, SessionId};
use crate::saved::{Place, Saved, TabId};
use crate::services::Services;
use crate::services::chat::{Action, Added, Told, Wanted};
use crate::services::store::{Draft, ServiceId, StoreError};
use crate::work::Doings;

const NO_TAB: &str = "This tab isn't saved, so it has no services.";

pub struct AppHooks(pub AppHandle);

/// A tab's name; `gemini` says whose chat runs in it, and what it is saved as counts while none does.
fn label_of(
    tab: TabId,
    place: Option<Place>,
    gemini: Option<bool>,
    account: impl Fn(AccountId) -> Option<String>,
) -> Label {
    let antigravity = gemini.unwrap_or_else(|| place.as_ref().is_some_and(|p| p.program == "agy"));
    let id = place.as_ref().and_then(|p| p.account);
    let account = if antigravity {
        // One Google login per computer; what is saved is the account of the shell it was typed in.
        "Antigravity".to_owned()
    } else {
        id.and_then(account)
            .unwrap_or_else(|| "Default account".to_owned())
    };
    let (place, unnamed) = place.map_or_else(
        || (format!("tab {tab}"), format!("tab {tab}")),
        |p| (p.named, p.unnamed),
    );
    Label {
        account,
        place,
        unnamed,
        antigravity,
    }
}

impl Hooks for AppHooks {
    fn label(&self, tab: TabId) -> Label {
        let runs = self.0.state::<Bridge>().is_gemini(tab);
        label_of(tab, self.0.state::<Saved>().place(tab), runs, |id| {
            let profiles = self.0.state::<Accounts>().load().ok()?;
            profiles.account(id).ok().map(|a| a.name.clone())
        })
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

    fn type_into(&self, pty: SessionId, bytes: &[u8]) -> io::Result<()> {
        self.0
            .state::<PtyManager>()
            .write(pty, bytes)
            .map_err(io::Error::other)
    }

    fn may_type(&self, tab: TabId) -> bool {
        agy_prompt::may_type(&self.0, tab)
    }

    fn done_typing(&self, tab: TabId, typed: bool) {
        agy_prompt::done_typing(&self.0, tab, typed);
    }

    fn prompt_of(&self, tab: TabId) -> Prompt {
        agy_prompt::prompt_of(&self.0, tab)
    }

    fn load_tools(&self, tab: TabId) -> Prompt {
        agy_prompt::load_tools(&self.0, tab)
    }

    fn stands_in(&self, tab: TabId, text: &str) -> bool {
        agy_prompt::stands_in(&self.0, tab, text)
    }

    fn landed(&self, id: u64, decided: Decided) {
        let _ = self.0.emit("bridge-landed", Landed { id, decided });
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

/// Tells the webview what became of a message that was still on its way when the user's decision was answered.
#[derive(Clone, serde::Serialize)]
struct Landed {
    id: u64,
    decided: Decided,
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

/// Types an approved message that never showed into the target's input, or has it wait until that is free.
#[tauri::command]
pub async fn bridge_type_in(app: AppHandle, id: u64) -> Result<Decided, BridgeError> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::testdir::TestDir;
    use crate::saved::tests::two_projects;

    /// Tab 3 as it is saved with this title and program, on the account "Work".
    fn label(title: &str, program: &str, gemini: Option<bool>) -> Label {
        let dir = TestDir::new();
        let saved = Saved::open(&dir.path().join("tree.db"), |_| {});
        let mut tree = two_projects();
        title.clone_into(&mut tree.tabs[0].title);
        program.clone_into(&mut tree.tabs[0].program);
        saved.save(tree).unwrap();
        label_of(3, saved.place(3), gemini, |id| {
            (id == 2).then(|| "Work".to_owned())
        })
    }

    #[test]
    fn google_hears_no_account_in_any_tabs_default_name() {
        // The account was renamed since, or taken away.
        for account in ["Work", "Before", "removed account"] {
            for (program, name) in [("claude", "Claude Code"), ("powershell", "PowerShell")] {
                let title = format!("{name} \u{b7} {account}");
                let label = label(&title, program, Some(false));
                assert_eq!(label.told(true), format!("app / {name}"));
                assert_eq!(label.unnamed(), format!("app / {name}"));
                assert_eq!(label.text(), format!("Work \u{b7} app / {title}"));
            }
        }
        // A shell's name that stayed when a chat was started in it by hand.
        let typed = label("Git Bash \u{b7} Work", "claude", Some(false));
        assert_eq!(typed.told(true), "app / Git Bash");
        let own = label("prices for Work", "claude", Some(false));
        assert_eq!(own.told(true), "app / prices for Work");
    }

    #[test]
    fn an_antigravity_tab_is_never_named_after_its_shells_account() {
        for runs in [Some(true), None] {
            let label = label("PowerShell \u{b7} Work", "agy", runs);
            assert_eq!(label.told(true), "Antigravity \u{b7} app / PowerShell");
            assert!(label.text().starts_with("Antigravity \u{b7} app / "));
        }
        // A Claude chat runs there now, and the tab is not saved as one yet.
        let claude = label("Antigravity CLI", "agy", Some(false));
        assert_eq!(claude.text(), "Work \u{b7} app / Antigravity CLI");
        assert_eq!(
            label_of(9, None, None, |_| None).text(),
            "Default account \u{b7} tab 9"
        );
    }
}
