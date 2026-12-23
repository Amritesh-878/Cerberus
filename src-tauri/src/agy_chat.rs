//! Follows the chat of a tab's `agy` from its status line, so the tab can resume, name and guard it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use serde::Serialize;

use crate::live::agy::Report;
use crate::saved::TabId;
use crate::sessions::Cli;
use crate::sessions::shell::HandChat;

// A resumed chat's id came with the first idle line in 1.6.3; this allows for one that loads slower.
const NOT_FOUND_AFTER_MS: u64 = 2_000;
const TYPED_POLL: Duration = Duration::from_millis(500);

/// What the tab's page hears about its Antigravity chat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "agy", rename_all = "camelCase")]
pub enum Told {
    /// The chat is up; its title is shown but never saved, as it is chat text.
    Up { title: Option<String> },
    /// Antigravity did not have the chat the tab asked for and opened an empty one.
    NotFound,
    /// The continued chat already runs in `tab`, so this `agy` is being stopped.
    OpenIn { tab: TabId },
}

/// What the follower needs from the rest of the app.
pub trait Host: Send + Sync + 'static {
    /// Holds the chat for this tab; `Err` names another tab that runs it.
    fn take(&self, id: &str) -> Result<(), TabId>;
    /// Saves the chat as the tab's, to resume at its next start.
    fn keep(&self, id: &str);
    /// Lets go of the chat a typed `agy` ran.
    fn left(&self);
    fn keep_ended(&self);
    fn tell(&self, told: Told);
    fn tell_hand(&self, chat: HandChat);
    /// Ends the tab's program without waiting for it.
    fn stop(&self);
    /// Whether Cerberus still has the tab's program open.
    fn open(&self) -> bool;
}

/// How the tab's `agy` started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// The tab's own program, on a new or the folder's newest chat.
    Fresh,
    Resumed,
    /// A shell tab, where an `agy` may be typed later.
    Shell,
}

#[derive(Default)]
struct State {
    /// False in a shell tab while no `agy` runs in it.
    active: bool,
    /// Counts each typed `agy`, so the watcher of an earlier one says nothing about the next.
    typed: u64,
    newest: u64,
    chat: Option<String>,
    up: Option<Told>,
    /// The first idle line with no chat since a resume; `None` once that is settled.
    empty_since: Option<u64>,
    resuming: bool,
    stopped: bool,
}

pub struct Follower {
    host: Box<dyn Host>,
    start: Start,
    state: Mutex<State>,
}

impl Follower {
    pub fn new(host: impl Host, start: Start) -> Self {
        Self {
            host: Box::new(host),
            start,
            state: Mutex::new(State {
                active: start != Start::Shell,
                resuming: start == Start::Resumed,
                ..State::default()
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn hear(&self, report: &Report) {
        let mut state = self.state();
        // Helpers run side by side, so an older line can arrive last.
        if !state.active || state.stopped || report.at < state.newest {
            return;
        }
        state.newest = report.at;
        let Some(id) = &report.chat else {
            self.look_for_missing(&mut state, report);
            return;
        };
        state.resuming = false;
        if state.chat.as_ref() != Some(id) {
            if let Err(tab) = self.host.take(id) {
                // Only the first chat of a tab's own start is stopped; one picked inside `agy` is the user's to leave.
                if self.start == Start::Fresh && state.chat.is_none() {
                    state.stopped = true;
                    self.host.tell(Told::OpenIn { tab });
                    self.host.stop();
                }
                // Not saved while another tab has it, or both would resume it; asked again on the next line.
                return;
            }
            self.host.keep(id);
            state.chat = Some(id.clone());
        }
        let up = Told::Up {
            title: report.title.clone(),
        };
        if state.up.as_ref() != Some(&up) {
            self.host.tell(up.clone());
            state.up = Some(up);
        }
    }

    fn look_for_missing(&self, state: &mut State, report: &Report) {
        if !state.resuming || !report.idle {
            return;
        }
        let since = *state.empty_since.get_or_insert(report.at);
        if report.at.saturating_sub(since) >= NOT_FOUND_AFTER_MS {
            state.resuming = false;
            self.host.tell(Told::NotFound);
        }
    }

    /// Whether the program has run a chat that is saved, so its exit ends one.
    pub fn has_chat(&self) -> bool {
        self.state().chat.is_some()
    }

    /// An `agy` was typed in the shell tab and runs as process `pid`, in `cwd`.
    pub fn typed(self: &Arc<Self>, pid: u32, cwd: Option<String>, is_running: fn(u32) -> bool) {
        if self.start != Start::Shell {
            return;
        }
        // The last one's end may not have been seen yet.
        let before = self.state().typed;
        self.typed_ended(before);
        let now = {
            let mut state = self.state();
            *state = State {
                active: true,
                typed: before + 1,
                ..State::default()
            };
            state.typed
        };
        self.host.tell_hand(HandChat::Started {
            cwd,
            wrapped: true,
            cli: Cli::Agy,
        });
        let follower = Arc::clone(self);
        let watching = thread::Builder::new().spawn(move || {
            while is_running(pid) && follower.state().typed == now {
                thread::sleep(TYPED_POLL);
            }
            follower.typed_ended(now);
        });
        if let Err(e) = watching {
            eprintln!("could not watch an agy typed in a shell tab: {e}");
        }
    }

    fn typed_ended(&self, typed: u64) {
        let saved = {
            let mut state = self.state();
            if !state.active || state.typed != typed {
                return;
            }
            state.active = false;
            state.chat.take().is_some()
        };
        // Cerberus closing the shell closes its chat too, which then resumes with the tab.
        if !self.host.open() {
            return;
        }
        self.host.left();
        if saved {
            self.host.keep_ended();
        }
        self.host.tell_hand(HandChat::Ended { saved });
    }
}

/// The follower of each shell tab, for the `agy` wrapper's word that one started.
#[derive(Default)]
pub struct Shells(Mutex<HashMap<TabId, Arc<Follower>>>);

impl Shells {
    fn all(&self) -> MutexGuard<'_, HashMap<TabId, Arc<Follower>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn set(&self, tab: TabId, follower: Arc<Follower>) {
        self.all().insert(tab, follower);
    }

    pub fn of(&self, tab: TabId) -> Option<Arc<Follower>> {
        self.all().get(&tab).cloned()
    }

    /// Drops the tab's follower unless a newer start already replaced it.
    pub fn drop_if(&self, tab: TabId, follower: &Arc<Follower>) {
        let mut all = self.all();
        if all.get(&tab).is_some_and(|now| Arc::ptr_eq(now, follower)) {
            all.remove(&tab);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;
    use crate::live::agy::{read, tests::REPLAY};

    const FIRST: &str = "11111111-1111-4111-8111-111111111111";
    const SECOND: &str = "22222222-2222-4222-8222-222222222222";

    /// Writes down each call; `other` runs the chat it names.
    #[derive(Clone, Default)]
    struct Fake {
        calls: Arc<Mutex<Vec<String>>>,
        other: Arc<Mutex<Option<(String, TabId)>>>,
        closed: Arc<AtomicBool>,
    }

    impl Fake {
        fn note(&self, call: impl Into<String>) {
            self.calls.lock().unwrap().push(call.into());
        }
        fn calls(&self) -> Vec<String> {
            std::mem::take(&mut self.calls.lock().unwrap())
        }
    }

    impl Host for Fake {
        fn take(&self, id: &str) -> Result<(), TabId> {
            match &*self.other.lock().unwrap() {
                Some((chat, tab)) if chat == id => Err(*tab),
                _ => Ok(()),
            }
        }
        fn keep(&self, id: &str) {
            self.note(format!("keep {}", &id[..1]));
        }
        fn left(&self) {
            self.note("left");
        }
        fn keep_ended(&self) {
            self.note("keep ended");
        }
        fn tell(&self, told: Told) {
            self.note(serde_json::to_string(&told).unwrap());
        }
        fn tell_hand(&self, chat: HandChat) {
            self.note(serde_json::to_string(&chat).unwrap());
        }
        fn stop(&self) {
            self.note("stop");
        }
        fn open(&self) -> bool {
            !self.closed.load(Ordering::SeqCst)
        }
    }

    fn follow(start: Start) -> (Fake, Arc<Follower>) {
        let fake = Fake::default();
        (fake.clone(), Arc::new(Follower::new(fake, start)))
    }

    fn line(at: u64, chat: Option<&str>, idle: bool) -> Report {
        Report {
            at,
            chat: chat.map(str::to_owned),
            title: None,
            idle,
        }
    }

    const UP: &str = r#"{"agy":"up","title":null}"#;

    #[test]
    fn a_real_chat_is_kept_once_it_has_an_id_then_named_then_left_by_clear() {
        let (fake, follower) = follow(Start::Fresh);

        for (at, input) in (1..).zip(REPLAY.lines()) {
            follower.hear(&read(input.as_bytes(), at).unwrap().0);
        }

        assert_eq!(
            fake.calls(),
            [
                "keep 1",
                UP,
                r#"{"agy":"up","title":"A fake title"}"#,
                "keep 2",
                UP
            ]
        );
        assert!(follower.has_chat());
    }

    #[test]
    fn a_line_that_arrives_late_does_not_bring_back_the_chat_the_tab_left() {
        let (fake, follower) = follow(Start::Fresh);
        follower.hear(&line(5, Some(SECOND), true));
        fake.calls();

        follower.hear(&line(4, Some(FIRST), true));

        assert_eq!(fake.calls(), Vec::<String>::new());
    }

    #[test]
    fn a_chat_that_was_not_found_is_said_once_and_the_saved_one_stays_until_a_message() {
        let (fake, follower) = follow(Start::Resumed);

        follower.hear(&line(1_000, None, false));
        follower.hear(&line(9_000, None, true));
        follower.hear(&line(9_500, None, true));
        assert_eq!(
            fake.calls(),
            Vec::<String>::new(),
            "it may still be loading"
        );
        follower.hear(&line(11_000, None, true));
        follower.hear(&line(14_000, None, true));
        assert_eq!(fake.calls(), [r#"{"agy":"notFound"}"#]);
        assert!(!follower.has_chat());

        follower.hear(&line(15_000, Some(SECOND), false));
        assert_eq!(fake.calls(), ["keep 2", UP]);
    }

    #[test]
    fn a_resumed_chat_that_loads_slowly_is_not_called_missing() {
        let (fake, follower) = follow(Start::Resumed);

        follower.hear(&line(1_000, None, true));
        follower.hear(&line(2_500, Some(FIRST), true));
        follower.hear(&line(9_000, None, true));

        assert_eq!(fake.calls(), ["keep 1", UP]);
    }

    #[test]
    fn a_continued_chat_another_tab_runs_is_stopped_and_not_saved() {
        let (fake, follower) = follow(Start::Fresh);
        *fake.other.lock().unwrap() = Some((FIRST.to_owned(), 7));

        follower.hear(&line(1, Some(FIRST), true));
        follower.hear(&line(2, Some(FIRST), true));

        assert_eq!(fake.calls(), [r#"{"agy":"openIn","tab":7}"#, "stop"]);
        assert!(!follower.has_chat());
    }

    #[test]
    fn a_chat_picked_inside_agy_that_another_tab_runs_is_saved_only_once_it_is_free() {
        let (fake, follower) = follow(Start::Resumed);
        follower.hear(&line(1, Some(FIRST), true));
        fake.calls();
        *fake.other.lock().unwrap() = Some((SECOND.to_owned(), 7));

        follower.hear(&line(2, Some(SECOND), true));
        assert_eq!(fake.calls(), Vec::<String>::new());

        *fake.other.lock().unwrap() = None;
        follower.hear(&line(3, Some(SECOND), true));
        assert_eq!(fake.calls(), ["keep 2"]);
    }

    fn wait_for(fake: &Fake, last: &str) -> Vec<String> {
        let mut all = Vec::new();
        for _ in 0..200 {
            all.extend(fake.calls());
            if all.last().is_some_and(|c| c == last) {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
        all
    }

    const STARTED: &str = r#"{"chat":"started","cwd":"/w","wrapped":true,"cli":"agy"}"#;

    #[test]
    fn an_agy_typed_in_a_shell_is_followed_until_it_ends() {
        static RUNS: AtomicBool = AtomicBool::new(true);
        let (fake, follower) = follow(Start::Shell);
        follower.hear(&line(1, Some(FIRST), true));
        assert_eq!(fake.calls(), Vec::<String>::new(), "none was typed yet");

        follower.typed(9, Some("/w".to_owned()), |_| RUNS.load(Ordering::SeqCst));
        follower.hear(&line(2, Some(FIRST), true));
        assert_eq!(fake.calls(), [STARTED, "keep 1", UP]);

        RUNS.store(false, Ordering::SeqCst);
        let ended = r#"{"chat":"ended","saved":true}"#;
        assert_eq!(wait_for(&fake, ended), ["left", "keep ended", ended]);
        follower.hear(&line(3, Some(FIRST), true));
        assert_eq!(fake.calls(), Vec::<String>::new());
    }

    #[test]
    fn a_typed_agy_with_no_chat_hands_the_shell_back_and_one_closed_with_the_shell_is_not_ended() {
        let (fake, follower) = follow(Start::Shell);
        follower.typed(9, Some("/w".to_owned()), |_| false);
        let ended = r#"{"chat":"ended","saved":false}"#;
        assert_eq!(wait_for(&fake, ended), [STARTED, "left", ended]);

        fake.closed.store(true, Ordering::SeqCst);
        follower.typed(9, Some("/w".to_owned()), |_| false);
        thread::sleep(Duration::from_millis(100));
        assert_eq!(fake.calls(), [STARTED]);
    }
}
