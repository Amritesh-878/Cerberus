//! Follows the chat of a tab's `agy` from its status line, so the tab can resume, name and guard it.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::agy_turn::Turn;
use crate::live::agy::{AgentState, Report};
use crate::live::agy_work::{Said, What};
use crate::saved::TabId;
use crate::sessions::hold::CommandHold;
use crate::sessions::shell::HandChat;
use crate::sessions::{Cli, TabState};

// A resumed chat's id came with the first idle line in 1.6.3; this allows for one that loads slower.
const NOT_FOUND_AFTER_MS: u64 = 2_000;
const TYPED_POLL: Duration = Duration::from_millis(500);
/// The `claude` watcher looks twice a second, so its last word on one that just ended comes well within this.
const CLAUDE_LAST_WORD: Duration = Duration::from_millis(1_200);
// The wrapper asks as its first act, so its process is never this much older than its word.
const WRAPPER_AGE_MS: u64 = 5_000;

/// What the tab's page hears about its Antigravity chat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "agy", rename_all = "camelCase")]
pub enum Told {
    /// The chat is up; its title is shown but never saved, as it is chat text.
    Up { title: Option<String> },
    /// Antigravity did not have the chat the tab asked for and opened an empty one.
    NotFound,
    /// `agy` never said whether it takes Cerberus's status line, so its chat is not followed this time.
    Slow,
    /// The continued chat already runs in `tab`, so this `agy` is being stopped.
    OpenIn { tab: TabId },
}

/// What the follower needs from the rest of the app.
pub trait Host: Send + Sync + 'static {
    /// Holds the chat for this tab; `Err` names another tab that runs it.
    fn take(&self, id: &str) -> Result<(), TabId>;
    /// Saves the chat as the tab's, to resume at its next start.
    fn keep(&self, id: &str);
    /// The same for one typed in the tab's shell, in the folder `cwd`, which only now takes the place of the tab's last chat.
    fn keep_typed(&self, id: &str, cwd: Option<&str>);
    /// The program is at the prompt of a new chat that has no id yet.
    fn empty(&self);
    /// Lets go of the chat a typed `agy` ran.
    fn left(&self);
    /// The program is on a chat another tab runs, so no longer on the tab's own.
    fn away(&self);
    fn keep_ended(&self);
    fn tell(&self, told: Told);
    fn tell_hand(&self, chat: HandChat);
    /// What the chat is doing, for the tab's mark and alerts.
    fn tell_state(&self, state: TabState);
    /// What `agy` itself is doing, also while a background command keeps the tab's state at working.
    fn tell_prompt(&self, now: AgentState);
    /// How many background commands it runs now, for what closing the tab would end.
    fn tell_commands(&self, running: u32);
    /// Ends the tab's program, or the `agy` typed in its shell, without waiting for it.
    fn stop(&self, typed: Option<Typed>);
    /// Whether Cerberus still has the tab's program open.
    fn open(&self) -> bool;
}

/// The process of an `agy` typed in a shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Typed {
    pub pid: u32,
    /// It started at or after this, in Unix milliseconds, so a reused pid is never taken for it.
    pub since_ms: u64,
}

/// How the tab's `agy` started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// The tab's own program, on a new chat.
    Fresh,
    /// The tab's own program, on the folder's newest chat, whichever tab had it.
    Continued,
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
    process: Option<Typed>,
    /// The typed one's folder.
    cwd: Option<String>,
    /// Asked for the folder's newest chat, so its first one was picked by no one.
    continued: bool,
    newest: u64,
    chat: Option<String>,
    /// It went on to a chat another tab runs, so `chat` is only the one it would resume.
    away: bool,
    up: Option<Told>,
    doing: Option<TabState>,
    /// The last word on the turn that was told.
    prompt: Option<AgentState>,
    turn: Turn,
    /// The chat on screen, by the last status line that named one.
    shown: Option<String>,
    /// Until when an idle line is doubted; one thread waits for each.
    doubted: Option<u64>,
    /// The first idle line with no chat since a resume; `None` once that is settled.
    empty_since: Option<u64>,
    hold: CommandHold,
    resuming: bool,
    /// Told that its chat is still empty.
    empty: bool,
    stopped: bool,
}

pub struct Follower {
    host: Box<dyn Host>,
    start: Start,
    state: Mutex<State>,
    /// Held from a typed `agy`'s start or end to the last thing it tells, so one's end never lands on the next.
    turn: Mutex<()>,
    /// A `claude` runs in the shell, or ended and its watcher has not said so yet.
    claude: AtomicBool,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

impl Follower {
    pub fn new(host: impl Host, start: Start) -> Self {
        Self {
            host: Box::new(host),
            start,
            state: Mutex::new(State {
                active: start != Start::Shell,
                resuming: start == Start::Resumed,
                continued: start == Start::Continued,
                ..State::default()
            }),
            turn: Mutex::default(),
            claude: AtomicBool::new(false),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// False for a line that is not about the `agy` running now, whose numbers then count for nothing either.
    pub fn hear(self: &Arc<Self>, report: &Report) -> bool {
        let mut guard = self.state();
        let state = &mut *guard;
        // Helpers run side by side, so an older line can arrive last.
        if !state.active || state.stopped || report.at < state.newest {
            return false;
        }
        state.newest = report.at;
        self.follow(state, report);
        if state.stopped {
            return false;
        }
        self.host.tell_commands(report.commands);
        let new = |id: &&String| state.shown.as_ref() != Some(*id);
        if let Some(chat) = report.chat.as_ref().filter(new)
            && state.shown.replace(chat.clone()).is_some()
        {
            state.turn = Turn::default();
        }
        match report.state {
            Some(word) if word != AgentState::Starting => state.turn.line(word, report.at),
            _ => {
                state.hold.held(false, Some(report.commands), report.at);
                return true;
            }
        }
        self.tell_doing(state, Some(report.commands), report.at);
        self.doubt(state, report.at);
        true
    }

    /// The same for a hook of it: false when it is about a chat the tab no longer shows, which runs on after `/clear`.
    pub fn hear_work(self: &Arc<Self>, said: &Said) -> bool {
        let mut guard = self.state();
        let state = &mut *guard;
        let shown = state.shown.as_ref().is_none_or(|id| *id == said.chat);
        if !state.active || state.stopped || !shown {
            return false;
        }
        // A subagent's turns are its own, and the status line says whether one runs.
        if said.by.is_none() {
            match said.what {
                What::Began { first } => state.turn.began(said.at, first),
                What::Stopped { .. } => state.turn.stopped(said.at),
                _ => return true,
            }
            // A late hook changes what is known now, not what was at its time.
            let now = said.at.max(state.newest);
            self.tell_doing(state, None, now);
            self.doubt(state, now);
        }
        true
    }

    /// Tells the tab's state when it changed; `commands` is `None` when only a hook spoke.
    fn tell_doing(&self, state: &mut State, commands: Option<u32>, at: u64) {
        let word = state.turn.state();
        if let Some(now) = word.filter(|_| word != state.prompt) {
            state.prompt = word;
            self.host.tell_prompt(now);
        }
        // Counted by the lines' own times, since `agy` sends one about twice a second while a command runs.
        let idle = word == Some(AgentState::Idle);
        let held = state.hold.held(idle, commands, at);
        let doing = match word {
            Some(AgentState::Idle) if held => TabState::Working,
            Some(AgentState::Idle) => TabState::Idle,
            Some(AgentState::Working) => TabState::Working,
            Some(AgentState::Asking) => TabState::Asking,
            Some(AgentState::Starting) | None => return,
        };
        // Until its chat is open or not found, a resume is still under way whatever the word is.
        if !state.resuming && state.doing != Some(doing) {
            state.doing = Some(doing);
            self.host.tell_state(doing);
        }
    }

    /// Believes an idle line from the moment of a turn's start after a while, since after Esc none may follow it.
    fn doubt(self: &Arc<Self>, state: &mut State, at: u64) {
        let Some(until) = state.turn.doubt() else {
            return;
        };
        if state.doubted.replace(until) == Some(until) {
            return;
        }
        let (follower, typed) = (Arc::clone(self), state.typed);
        let waiting = thread::Builder::new().spawn(move || {
            thread::sleep(Duration::from_millis(until.saturating_sub(at)));
            let mut state = follower.state();
            // The program can have ended meanwhile, and the tab's next one tells its own state.
            let same =
                state.active && !state.stopped && state.typed == typed && follower.host.open();
            if same && state.turn.settle(until) {
                follower.tell_doing(&mut state, None, until);
            }
        });
        if let Err(e) = waiting {
            eprintln!("could not wait for an agy's next status line: {e}");
        }
    }

    fn follow(&self, state: &mut State, report: &Report) {
        let Some(id) = &report.chat else {
            self.look_for_missing(state, report);
            let none = state.chat.is_none() && !state.resuming && !state.away;
            if none && report.state == Some(AgentState::Idle) && !state.empty {
                state.empty = true;
                self.host.empty();
            }
            return;
        };
        state.resuming = false;
        if state.away || state.chat.as_ref() != Some(id) {
            if let Err(tab) = self.host.take(id) {
                // Only a chat `--continue` found is stopped; one picked inside `agy` is the user's to leave.
                if state.continued && state.chat.is_none() {
                    state.stopped = true;
                    self.host.tell(Told::OpenIn { tab });
                    self.host.stop(state.process);
                } else if !state.away {
                    state.away = true;
                    self.host.away();
                }
                // Not saved while another tab has it, or both would resume it; asked again on the next line.
                return;
            }
            if self.start == Start::Shell {
                self.host.keep_typed(id, state.cwd.as_deref());
            } else {
                self.host.keep(id);
            }
            state.chat = Some(id.clone());
            state.away = false;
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
        if !state.resuming || report.state != Some(AgentState::Idle) {
            return;
        }
        let since = *state.empty_since.get_or_insert(report.at);
        if report.at.saturating_sub(since) >= NOT_FOUND_AFTER_MS {
            state.resuming = false;
            self.host.tell(Told::NotFound);
        }
    }

    /// This start runs without Cerberus's status line, as `agy` was too slow to say it takes one.
    pub fn too_slow(&self) {
        self.host.tell(Told::Slow);
    }

    /// Whether the program has run a chat that is saved, so its exit ends one.
    pub fn has_chat(&self) -> bool {
        self.state().chat.is_some()
    }

    /// Notes that a `claude` started in the shell, or that all about its end has been saved and told.
    pub fn claude_runs(&self, runs: bool) {
        self.claude.store(runs, Ordering::SeqCst);
    }

    /// An `agy` was typed in the shell tab and runs as process `pid`, in `cwd`; `continued` asks for the folder's newest chat.
    /// False when it can't be followed, so it should run as typed.
    pub fn typed(
        self: &Arc<Self>,
        pid: u32,
        continued: bool,
        cwd: Option<String>,
        is_running: fn(u32) -> bool,
    ) -> bool {
        if self.start != Start::Shell {
            return false;
        }
        // A `claude` that just ended still has its chat to save, which must not replace this one's.
        let deadline = Instant::now() + CLAUDE_LAST_WORD;
        while self.claude.load(Ordering::SeqCst) {
            // Its save could still come at any time, so the tab stays with that chat.
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        // The last one's end may not have been seen yet.
        let before = self.state().typed;
        self.end(before);
        let started = now_ms();
        let now = {
            let mut state = self.state();
            *state = State {
                active: true,
                typed: before + 1,
                process: Some(Typed {
                    pid,
                    since_ms: started.saturating_sub(WRAPPER_AGE_MS),
                }),
                cwd: cwd.clone(),
                continued,
                // A last line of the one before says nothing about this one.
                newest: started,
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
            let _turn = follower.turn.lock().unwrap_or_else(PoisonError::into_inner);
            follower.end(now);
        });
        if let Err(e) = watching {
            eprintln!("could not watch an agy typed in a shell tab: {e}");
        }
        true
    }

    /// Ends the typed `agy` numbered `typed`, if it is still the one followed; the caller holds the turn.
    fn end(&self, typed: u64) {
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
    use super::*;
    use crate::live::agy::{read, tests::REPLAY};
    use crate::live::agy_work;
    use crate::sessions::hold::COMMAND_HOLD_MS;

    const FIRST: &str = "11111111-1111-4111-8111-111111111111";
    const SECOND: &str = "22222222-2222-4222-8222-222222222222";

    /// Writes down each call; `other` runs the chat it names.
    #[derive(Clone, Default)]
    struct Fake {
        calls: Arc<Mutex<Vec<String>>>,
        other: Arc<Mutex<Option<(String, TabId)>>>,
        closed: Arc<AtomicBool>,
        states: Arc<Mutex<Vec<TabState>>>,
        prompts: Arc<Mutex<Vec<AgentState>>>,
        commands: Arc<Mutex<u32>>,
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
        fn keep_typed(&self, id: &str, cwd: Option<&str>) {
            self.note(format!("keep typed {} in {cwd:?}", &id[..1]));
        }
        fn empty(&self) {
            self.note("empty");
        }
        fn left(&self) {
            self.note("left");
        }
        fn away(&self) {
            self.note("away");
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
        // Written apart, so each test of the chat reads as the chat alone.
        fn tell_state(&self, state: TabState) {
            self.states.lock().unwrap().push(state);
        }
        fn tell_prompt(&self, now: AgentState) {
            self.prompts.lock().unwrap().push(now);
        }
        fn tell_commands(&self, running: u32) {
            *self.commands.lock().unwrap() = running;
        }
        fn stop(&self, typed: Option<Typed>) {
            self.note(typed.map_or("stop".to_owned(), |t| format!("stop {}", t.pid)));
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
            state: Some(if idle {
                AgentState::Idle
            } else {
                AgentState::Working
            }),
            ..Report::default()
        }
    }

    const UP: &str = r#"{"agy":"up","title":null}"#;

    #[test]
    fn a_command_that_outlasts_its_turn_still_counts_as_running() {
        let (fake, follower) = follow(Start::Fresh);
        let says = |at, commands| {
            follower.hear(&Report {
                commands,
                ..line(at, Some(FIRST), true)
            });
            *fake.commands.lock().unwrap()
        };

        assert_eq!(says(1, 2), 2);
        assert_eq!(says(1 + 2 * COMMAND_HOLD_MS, 2), 2);
        assert_eq!(says(2 + 2 * COMMAND_HOLD_MS, 0), 0);
    }

    #[test]
    fn an_agy_too_slow_to_follow_is_told_to_its_tab() {
        let (fake, follower) = follow(Start::Shell);

        follower.too_slow();

        assert_eq!(fake.calls(), [r#"{"agy":"slow"}"#]);
    }

    #[test]
    fn a_real_chat_is_kept_once_it_has_an_id_then_named_then_left_by_clear() {
        let (fake, follower) = follow(Start::Fresh);

        for (at, input) in (1..).zip(REPLAY.lines()) {
            follower.hear(&read(input.as_bytes(), at).unwrap().0);
        }

        assert_eq!(
            fake.calls(),
            [
                "empty",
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
    fn a_new_chat_is_told_empty_once_and_a_resumed_one_only_when_it_was_not_found() {
        let (fake, follower) = follow(Start::Fresh);
        follower.hear(&line(1, None, false));
        assert!(fake.calls().is_empty(), "not at its prompt yet");
        follower.hear(&line(2, None, true));
        follower.hear(&line(3, None, true));
        assert_eq!(fake.calls(), ["empty"]);

        let (fake, follower) = follow(Start::Resumed);
        follower.hear(&line(1, None, true));
        assert!(fake.calls().is_empty(), "its id is still to come");
        follower.hear(&line(1 + NOT_FOUND_AFTER_MS, None, true));
        assert_eq!(fake.calls(), [r#"{"agy":"notFound"}"#, "empty"]);
    }

    #[test]
    fn a_tab_that_goes_to_a_chat_another_tab_runs_has_left_its_own() {
        let (fake, follower) = follow(Start::Fresh);
        follower.hear(&line(1, Some(FIRST), true));
        fake.calls();
        *fake.other.lock().unwrap() = Some((SECOND.to_owned(), 7));

        follower.hear(&line(2, Some(SECOND), true));
        follower.hear(&line(3, Some(SECOND), true));
        assert_eq!(fake.calls(), ["away"], "told once, and nothing is saved");
        assert!(follower.has_chat(), "its exit still ends a chat");

        follower.hear(&line(4, Some(FIRST), true));
        assert_eq!(fake.calls(), ["keep 1"], "held again once it is back");
    }

    #[test]
    fn each_change_of_state_is_told_once_and_an_unknown_word_changes_nothing() {
        let (fake, follower) = follow(Start::Resumed);
        let said = |at, chat, state| {
            follower.hear(&Report {
                state,
                ..line(at, chat, true)
            })
        };

        said(1, None, Some(AgentState::Starting));
        said(2, None, Some(AgentState::Idle));
        assert!(fake.states.lock().unwrap().is_empty(), "still resuming");
        for (at, state) in (3..).zip([
            Some(AgentState::Idle),
            Some(AgentState::Working),
            Some(AgentState::Working),
            None,
            Some(AgentState::Asking),
            None,
            Some(AgentState::Working),
            Some(AgentState::Idle),
        ]) {
            assert!(said(at, Some(FIRST), state));
        }
        assert!(
            !said(4, Some(FIRST), Some(AgentState::Working)),
            "a late line"
        );

        assert_eq!(
            *fake.states.lock().unwrap(),
            [
                TabState::Idle,
                TabState::Working,
                TabState::Asking,
                TabState::Working,
                TabState::Idle,
            ]
        );
    }

    /// One recorded case of `agy` 1.6.6, hooks and status lines in their real order, heard up to `until`.
    fn turn(case: &str, until: u64) -> (Fake, Arc<Follower>) {
        let (fake, follower) = follow(Start::Fresh);
        for logged in include_str!("live/fixtures/agy-1.6.6-turns.jsonl").lines() {
            let logged: serde_json::Value = serde_json::from_str(logged).unwrap();
            let at = logged["at"].as_u64().unwrap();
            if logged["case"] != case || at > until {
                continue;
            }
            if let Some(line) = logged.get("line") {
                follower.hear(&read(line.to_string().as_bytes(), at).unwrap().0);
            } else if let Some(said) = agy_work::read(logged["hook"].to_string().as_bytes(), at) {
                follower.hear_work(&said);
            }
        }
        (fake, follower)
    }

    fn told(case: &str) -> Vec<TabState> {
        let (fake, _follower) = turn(case, u64::MAX);
        std::mem::take(&mut *fake.states.lock().unwrap())
    }

    #[test]
    fn a_turn_ends_once_however_it_ends() {
        use TabState::{Asking, Idle, Working};

        assert_eq!(
            told("esc"),
            [Idle, Working, Idle],
            "with Esc, which runs no hook"
        );
        assert_eq!(
            told("queued"),
            [Idle, Working, Idle],
            "with a message queued behind it"
        );
        assert_eq!(told("compacted"), [Idle, Working, Idle, Working, Idle]);
        assert_eq!(told("cleared"), [Idle, Working, Idle, Working, Idle]);
        assert_eq!(told("commands"), [Idle, Working, Idle]);
        assert_eq!(
            told("subagent"),
            [Idle, Working, Idle],
            "idle only once it has woken and ended"
        );
        // Esc at the first question, No at the second, Yes at the third.
        assert_eq!(
            told("asked"),
            [
                Idle, Working, Asking, Idle, Working, Asking, Working, Idle, Working, Asking,
                Working, Idle
            ]
        );
    }

    #[test]
    fn a_turn_is_known_from_its_hook_before_any_status_line_says_so() {
        // The hook of the message comes at 2256, the first line that says working at 2347.
        let (fake, _follower) = turn("esc", 2_256);

        assert_eq!(fake.states.lock().unwrap().last(), Some(&TabState::Working));
    }

    #[test]
    fn an_idle_line_that_stays_the_last_is_believed_after_a_moment() {
        let (fake, follower) = turn("esc", 2_256);

        follower.hear(&line(2_300, Some(FIRST), true));
        assert_eq!(fake.states.lock().unwrap().last(), Some(&TabState::Working));

        let deadline = Instant::now() + Duration::from_secs(5);
        while fake.states.lock().unwrap().last() != Some(&TabState::Idle) {
            assert!(Instant::now() < deadline, "it stayed working");
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn began(follower: &Arc<Follower>, at: u64) {
        assert!(follower.hear_work(&Said {
            at,
            chat: FIRST.to_owned(),
            by: None,
            what: What::Began { first: true },
        }));
    }

    #[test]
    fn a_turns_hook_that_comes_after_its_end_never_reopens_it() {
        let (fake, follower) = follow(Start::Fresh);
        follower.hear(&line(100, Some(FIRST), false));
        follower.hear(&line(1_000, Some(FIRST), true));

        began(&follower, 90);

        assert_eq!(
            *fake.states.lock().unwrap(),
            [TabState::Working, TabState::Idle]
        );
    }

    #[test]
    fn a_turn_whose_hook_comes_after_an_early_idle_line_does_not_run_forever() {
        let (fake, follower) = follow(Start::Fresh);
        follower.hear(&line(2_300, Some(FIRST), true));
        began(&follower, 2_256);
        assert_eq!(fake.states.lock().unwrap().last(), Some(&TabState::Working));

        let deadline = Instant::now() + Duration::from_secs(5);
        while fake.states.lock().unwrap().last() != Some(&TabState::Idle) {
            assert!(Instant::now() < deadline, "it stayed working");
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn an_agy_that_has_ended_says_nothing_more_of_its_tab() {
        let (fake, follower) = follow(Start::Fresh);
        follower.hear(&line(2_300, Some(FIRST), true));
        began(&follower, 2_256);

        fake.closed.store(true, Ordering::SeqCst);

        thread::sleep(Duration::from_millis(1_500));
        assert_eq!(fake.states.lock().unwrap().last(), Some(&TabState::Working));
    }

    #[test]
    fn a_chat_left_with_clear_and_a_subagent_never_change_the_tabs_state() {
        let (fake, follower) = follow(Start::Fresh);
        follower.hear(&line(1, Some(FIRST), true));
        follower.hear(&line(2, Some(SECOND), true));
        let began = |chat: &str, by: Option<&str>| {
            follower.hear_work(&Said {
                at: 3,
                chat: chat.to_owned(),
                by: by.map(str::to_owned),
                what: What::Began { first: true },
            })
        };

        assert!(!began(FIRST, None), "it runs on unseen");
        assert!(began(SECOND, Some("sub")));
        assert_eq!(*fake.states.lock().unwrap(), [TabState::Idle]);
        assert!(began(SECOND, None));
        assert_eq!(
            *fake.states.lock().unwrap(),
            [TabState::Idle, TabState::Working]
        );
    }

    /// What the tab was told over one logged case of `agy` 1.6.4, state by state.
    fn states(case: &str) -> Vec<TabState> {
        let (fake, follower) = follow(Start::Fresh);
        for logged in include_str!("live/fixtures/agy-1.6.4-states.jsonl").lines() {
            let logged: serde_json::Value = serde_json::from_str(logged).unwrap();
            if logged["case"] != case {
                continue;
            }
            let at = logged["at"].as_u64().unwrap();
            let line = logged["line"].to_string();
            follower.hear(&read(line.as_bytes(), at).unwrap().0);
        }
        std::mem::take(&mut *fake.states.lock().unwrap())
    }

    #[test]
    fn a_chat_that_works_by_itself_never_reads_as_finished_or_asking() {
        use TabState::{Asking, Idle, Working};

        assert_eq!(states("subagent"), [Working], "it was still running");
        assert_eq!(states("command"), [Idle, Working, Idle]);
        assert_eq!(states("allowed"), [Working, Idle]);
        assert_eq!(states("plan and subagent"), [Idle, Working, Idle]);
        assert_eq!(states("plan"), [Idle, Working, Asking, Working, Idle]);
        assert_eq!(states("accept-edits")[..3], [Idle, Working, Asking]);
        assert_eq!(
            states("subagent asks"),
            [Idle, Working, Asking, Working, Idle]
        );
    }

    #[test]
    fn a_command_that_never_ends_holds_back_only_the_first_turns_end() {
        let (fake, follower) = follow(Start::Fresh);
        let said = |at, state, commands| {
            follower.hear(&Report {
                state: Some(state),
                commands,
                ..line(at, Some(FIRST), true)
            });
            std::mem::take(&mut *fake.states.lock().unwrap())
        };

        assert_eq!(said(0, AgentState::Working, 1), [TabState::Working]);
        assert_eq!(said(1_000, AgentState::Idle, 1), []);
        let prompts = std::mem::take(&mut *fake.prompts.lock().unwrap());
        assert_eq!(
            prompts,
            [AgentState::Working, AgentState::Idle],
            "the prompt is free although the tab still works"
        );
        assert_eq!(said(30_900, AgentState::Idle, 1), []);
        assert_eq!(said(31_000, AgentState::Idle, 1), [TabState::Idle]);
        assert_eq!(said(40_000, AgentState::Working, 1), [TabState::Working]);
        assert_eq!(said(41_000, AgentState::Idle, 1), [TabState::Idle]);

        assert_eq!(said(50_000, AgentState::Working, 2), [TabState::Working]);
        assert_eq!(said(51_000, AgentState::Idle, 2), [], "a second command");
        assert_eq!(
            said(52_000, AgentState::Idle, 1),
            [],
            "the one left may be the second"
        );
        assert_eq!(said(81_000, AgentState::Idle, 1), [TabState::Idle]);
        assert_eq!(said(90_000, AgentState::Working, 1), [TabState::Working]);
        assert_eq!(said(91_000, AgentState::Idle, 0), [TabState::Idle]);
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
        assert_eq!(fake.calls(), [r#"{"agy":"notFound"}"#, "empty"]);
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
        let (fake, follower) = follow(Start::Continued);
        *fake.other.lock().unwrap() = Some((FIRST.to_owned(), 7));

        follower.hear(&line(1, Some(FIRST), true));
        follower.hear(&line(2, Some(FIRST), true));

        assert_eq!(fake.calls(), [r#"{"agy":"openIn","tab":7}"#, "stop"]);
        assert!(!follower.has_chat());
    }

    #[test]
    fn a_chat_picked_inside_agy_that_another_tab_runs_is_saved_only_once_it_is_free() {
        let (fake, follower) = follow(Start::Fresh);
        *fake.other.lock().unwrap() = Some((SECOND.to_owned(), 7));

        follower.hear(&line(2, Some(SECOND), true));
        assert_eq!(fake.calls(), ["away"]);

        *fake.other.lock().unwrap() = None;
        follower.hear(&line(3, Some(SECOND), true));
        assert_eq!(fake.calls(), ["keep 2", UP]);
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

    /// Past any time a test runs at.
    const LATER: u64 = 1 << 50;

    #[test]
    fn a_typed_continue_of_a_chat_another_tab_runs_stops_that_agy_and_not_the_shell() {
        let (fake, follower) = follow(Start::Shell);
        *fake.other.lock().unwrap() = Some((FIRST.to_owned(), 7));

        follower.typed(9, true, None, |_| true);
        fake.calls();
        follower.hear(&line(LATER, Some(FIRST), true));

        assert_eq!(fake.calls(), [r#"{"agy":"openIn","tab":7}"#, "stop 9"]);
    }

    #[test]
    fn an_agy_typed_right_after_another_starts_only_once_that_ones_end_is_told() {
        let (fake, follower) = follow(Start::Shell);
        follower.typed(9, false, Some("/w".to_owned()), |_| true);
        follower.hear(&line(LATER, Some(FIRST), true));
        fake.calls();

        follower.typed(10, false, Some("/w".to_owned()), |_| true);

        let ended = r#"{"chat":"ended","saved":true}"#;
        assert_eq!(fake.calls(), ["left", "keep ended", ended, STARTED]);
        thread::sleep(TYPED_POLL * 2);
        assert_eq!(
            fake.calls(),
            Vec::<String>::new(),
            "the first one's watcher"
        );
    }

    #[test]
    fn an_agy_typed_right_after_a_claude_waits_for_that_chats_last_save() {
        let (fake, follower) = follow(Start::Shell);
        follower.claude_runs(true);
        let (said, other) = (fake.clone(), Arc::clone(&follower));
        let watcher = thread::spawn(move || {
            thread::sleep(Duration::from_millis(150));
            said.note("claude saved");
            other.claude_runs(false);
        });

        follower.typed(9, false, Some("/w".to_owned()), |_| true);

        watcher.join().unwrap();
        assert_eq!(fake.calls(), ["claude saved", STARTED]);
    }

    #[test]
    fn an_agy_typed_while_a_claude_has_still_not_been_saved_is_not_followed() {
        let (fake, follower) = follow(Start::Shell);
        follower.claude_runs(true);

        assert!(!follower.typed(9, false, Some("/w".to_owned()), |_| true));
        follower.hear(&line(LATER, Some(FIRST), true));

        assert_eq!(fake.calls(), Vec::<String>::new());
        follower.claude_runs(false);
        assert!(follower.typed(9, false, Some("/w".to_owned()), |_| true));
    }

    #[test]
    fn an_agy_typed_in_a_shell_is_followed_until_it_ends() {
        static RUNS: AtomicBool = AtomicBool::new(true);
        let (fake, follower) = follow(Start::Shell);
        follower.hear(&line(1, Some(FIRST), true));
        assert_eq!(fake.calls(), Vec::<String>::new(), "none was typed yet");

        follower.typed(9, false, Some("/w".to_owned()), |_| {
            RUNS.load(Ordering::SeqCst)
        });
        follower.hear(&line(2, Some(SECOND), true));
        assert_eq!(fake.calls(), [STARTED], "a line from before it was typed");
        follower.hear(&line(LATER, Some(FIRST), true));
        assert_eq!(fake.calls(), [r#"keep typed 1 in Some("/w")"#, UP]);

        RUNS.store(false, Ordering::SeqCst);
        let ended = r#"{"chat":"ended","saved":true}"#;
        assert_eq!(wait_for(&fake, ended), ["left", "keep ended", ended]);
        follower.hear(&line(LATER + 1, Some(FIRST), true));
        assert_eq!(fake.calls(), Vec::<String>::new());
    }

    #[test]
    fn a_typed_agy_cleared_and_left_with_nothing_new_said_still_ends_as_saved() {
        let (fake, follower) = follow(Start::Shell);
        follower.typed(9, false, Some("/w".to_owned()), |_| true);
        follower.hear(&line(LATER, Some(FIRST), true));
        follower.hear(&line(LATER + 1, Some(SECOND), true));
        follower.hear(&line(LATER + 2, None, true));
        fake.calls();

        follower.typed(10, false, Some("/w".to_owned()), |_| true);

        let ended = r#"{"chat":"ended","saved":true}"#;
        assert_eq!(fake.calls(), ["left", "keep ended", ended, STARTED]);
    }

    #[test]
    fn a_typed_agy_with_no_chat_hands_the_shell_back_and_one_closed_with_the_shell_is_not_ended() {
        let (fake, follower) = follow(Start::Shell);
        follower.typed(9, false, Some("/w".to_owned()), |_| false);
        let ended = r#"{"chat":"ended","saved":false}"#;
        assert_eq!(wait_for(&fake, ended), [STARTED, "left", ended]);

        fake.closed.store(true, Ordering::SeqCst);
        follower.typed(9, false, Some("/w".to_owned()), |_| false);
        thread::sleep(Duration::from_millis(100));
        assert_eq!(fake.calls(), [STARTED]);
    }
}
