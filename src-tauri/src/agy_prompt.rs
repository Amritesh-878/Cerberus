//! Asks the page what stands in the prompt of a tab's `agy`, as only its terminal knows what is on screen, and tells it before a message is typed into a Claude tab.

use std::collections::HashMap;
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::bridge::outbox::Prompt;
use crate::saved::TabId;

/// A page that is busy drawing answers later than this only when it hangs.
const LOOK_WAIT: Duration = Duration::from_secs(2);
/// The page looks for typed text for up to 3 seconds.
const SHOWN_WAIT: Duration = Duration::from_secs(5);

/// The page waits up to 3 seconds for the command to show, 3 for the list and 1 for its end.
const LOAD_WAIT: Duration = Duration::from_secs(9);

#[derive(Default)]
struct Asked {
    next: u64,
    open: HashMap<u64, SyncSender<Prompt>>,
}

/// The looks the page has not answered yet.
#[derive(Default)]
pub struct Looks(Mutex<Asked>);

#[derive(Clone, Serialize)]
struct Look<'a> {
    id: u64,
    tab: TabId,
    /// Text just typed there, to say whether it shows.
    typed: Option<&'a str>,
}

impl Looks {
    fn asked(&self) -> MutexGuard<'_, Asked> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn ask(
    app: &AppHandle,
    event: &str,
    (tab, typed): (TabId, Option<&str>),
    most: Duration,
) -> Option<Prompt> {
    let looks = app.state::<Looks>();
    let (answer, answered) = mpsc::sync_channel(1);
    let id = {
        let mut asked = looks.asked();
        asked.next += 1;
        let id = asked.next;
        asked.open.insert(id, answer);
        id
    };
    let sent = app.emit(event, Look { id, tab, typed });
    let found = sent.ok().and_then(|()| answered.recv_timeout(most).ok());
    looks.asked().open.remove(&id);
    found
}

pub fn prompt_of(app: &AppHandle, tab: TabId) -> Prompt {
    ask(app, "agy-look", (tab, None), LOOK_WAIT).unwrap_or(Prompt::Unsure)
}

pub fn stands_in(app: &AppHandle, tab: TabId, text: &str) -> bool {
    ask(app, "agy-look", (tab, Some(text)), SHOWN_WAIT) == Some(Prompt::Draft)
}

/// Without an answer the page may have typed the command, so it is not asked again at once.
pub fn load_tools(app: &AppHandle, tab: TabId) -> Prompt {
    ask(app, "agy-load", (tab, None), LOAD_WAIT).unwrap_or(Prompt::Empty)
}

/// Tells the page that text is about to be typed into the tab's Claude chat, so that it sends no `/add-dir` with Enter over it; true once what it sent before is written.
pub fn may_type(app: &AppHandle, tab: TabId) -> bool {
    ask(app, "core-types", (tab, None), LOOK_WAIT).is_some()
}

#[derive(Clone, Serialize)]
struct Typed {
    tab: TabId,
    typed: bool,
}

/// Follows each `may_type`: whether the text is in the chat's input now, or the page needn't wait for it any more.
pub fn done_typing(app: &AppHandle, tab: TabId, typed: bool) {
    // Fails only once the window is gone, and then no page can send anything.
    let _ = app.emit("core-typed", Typed { tab, typed });
}

/// The page's answer to an `agy-look`, an `agy-load` or a `core-types`.
#[tauri::command(async)]
pub fn agy_looked(looks: State<'_, Looks>, id: u64, found: Prompt) {
    if let Some(answer) = looks.asked().open.remove(&id) {
        let _ = answer.try_send(found);
    }
}
