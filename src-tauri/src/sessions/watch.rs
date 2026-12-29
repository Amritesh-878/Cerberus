use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::sessions::hold::CommandHold;
use crate::sessions::limit::{Limit, limit_in};
use crate::sessions::procs::descendants;
use crate::sessions::{SessionFile, Status, parse_session_file, transcript};

const POLL: Duration = Duration::from_millis(500);
const QUICK_SEARCH: Duration = Duration::from_secs(10);
const SLOW_SEARCH: Duration = Duration::from_secs(2);
/// Two writes within one tick of the file system's clock look the same, so a file just written is read again.
const SETTLED: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum TabState {
    Working,
    Idle,
    /// A tool call, a question or a plan waits for the user's answer.
    Asking,
    #[serde(rename_all = "camelCase")]
    Limited {
        resets_at: Option<u64>,
    },
}

/// What one tab's session file last said, so only changes are reported.
#[derive(Default)]
struct Tracker {
    session: Option<String>,
    /// The last chat saved, which stays the one to resume while a newer chat is empty.
    saved: Option<String>,
    /// Whether the chat running now has been handed out to save; a chat returned to is handed out again.
    told: bool,
    state: Option<TabState>,
    /// When the prompt last seen opened, so the next one is told from it.
    asked: Option<u64>,
    hold: CommandHold,
    /// Whether the last turn left a background command running.
    command: bool,
    /// The chat the tab was started to resume, until its session file names it.
    resumed: Option<String>,
    /// The chat last reported as the one running.
    running: Option<String>,
}

impl TabState {
    /// The turn is not over: the chat works, or waits for an answer to go on.
    pub fn mid_turn(self) -> bool {
        matches!(self, Self::Working | Self::Asking)
    }
}

impl Tracker {
    /// The chat now running, once per change, so the tab holds that one and lets go of the last.
    fn now_running(&mut self, has_transcript: impl FnOnce(&str) -> bool) -> Option<String> {
        let current = self.session.as_deref()?;
        if self.running.as_deref() == Some(current) {
            return None;
        }
        // An empty id seen before the resumed chat's own may only be its start, so the resumed chat stays held.
        if self.resumed.as_deref().is_some_and(|id| id != current) && !has_transcript(current) {
            return None;
        }
        self.resumed = None;
        self.running = Some(current.to_owned());
        self.running.clone()
    }

    /// The state when it changed, and `Asking` again for each new prompt, so every prompt alerts.
    /// `limit` reads the transcript, so it runs only when a turn ends or a shown limit may be over.
    fn observe(
        &mut self,
        file: &SessionFile,
        now: u64,
        limit: impl FnOnce(&str) -> Option<Limit>,
    ) -> Option<TabState> {
        let new_chat = file.session_id.is_some() && file.session_id != self.session;
        if new_chat {
            self.session.clone_from(&file.session_id);
            self.told = false;
        }
        let turn_over = matches!(file.status, Status::Idle | Status::Shell);
        // Only the end of a turn says whether a command runs, and never how many.
        let commands = turn_over.then_some(u32::from(file.status == Status::Shell));
        let held = self
            .hold
            .held(turn_over, commands, now.saturating_mul(1000));
        let mut next_prompt = false;
        let state = match file.status {
            Status::Shell if held => Some(TabState::Working),
            Status::Busy => Some(TabState::Working),
            Status::Idle | Status::Shell => {
                let limit_over = matches!(
                    self.state,
                    Some(TabState::Limited { resets_at: Some(at) }) if at <= now
                );
                let turn_ended =
                    !matches!(self.state, Some(TabState::Idle | TabState::Limited { .. }));
                if new_chat || turn_ended || limit_over {
                    let found = self.session.as_deref().and_then(limit);
                    Some(found.map_or(TabState::Idle, |l| TabState::Limited {
                        resets_at: l.resets_at,
                    }))
                } else {
                    self.state
                }
            }
            Status::Waiting { since } => {
                let last = std::mem::replace(&mut self.asked, since);
                // The answer between two prompts can fall between two looks, so only the time tells them apart.
                next_prompt = since != last;
                Some(TabState::Asking)
            }
            Status::Unknown => self.state,
        };
        if state == self.state && !next_prompt {
            return None;
        }
        self.state = state;
        state
    }

    /// Whether the turn left a background command running, once per change; a turn under way doesn't say.
    fn command(&mut self, status: Status) -> Option<bool> {
        let runs = match status {
            Status::Shell => true,
            Status::Idle => false,
            Status::Busy | Status::Waiting { .. } | Status::Unknown => return None,
        };
        (std::mem::replace(&mut self.command, runs) != runs).then_some(runs)
    }

    /// The chat to save, once: Claude Code writes its transcript on the first message, and an empty chat cannot be resumed.
    fn unsaved(&mut self, has_transcript: impl FnOnce(&str) -> bool) -> Option<String> {
        let current = self.session.as_deref()?;
        if self.told || !has_transcript(current) {
            return None;
        }
        self.told = true;
        self.saved = Some(current.to_owned());
        self.saved.clone()
    }
}

pub struct Watched {
    /// The account's config dir, which holds `sessions/` and `projects/`.
    pub config_dir: PathBuf,
    /// The tab's process; a shim such as `claude.cmd` runs the real `claude` below it.
    pub pid: u32,
    /// Where the tab started, for a session file that does not say.
    pub cwd: String,
    /// When the tab's process started, in milliseconds since 1970.
    pub started_ms: u64,
    /// The chat the process was started to resume.
    pub resumed: Option<String>,
    /// The other accounts' config dirs, whose copy of a moved chat tells their limit from this account's.
    pub others: Vec<PathBuf>,
}

/// A file from before the tab started belongs to a dead process that had the same pid.
fn is_current(file: &SessionFile, modified_ms: Option<u64>, started_ms: u64) -> bool {
    file.started_at
        .or(modified_ms)
        .is_some_and(|at| at >= started_ms)
}

/// The session file at `path`, unless it is unreadable or older than `started_ms`.
pub(super) fn read_current(path: &Path, started_ms: u64) -> Option<SessionFile> {
    let file = parse_session_file(&fs::read(path).ok()?)?;
    let modified = fs::metadata(path).and_then(|m| m.modified()).ok();
    is_current(&file, modified.and_then(unix_ms), started_ms).then_some(file)
}

fn unix_ms(time: SystemTime) -> Option<u64> {
    u64::try_from(time.duration_since(UNIX_EPOCH).ok()?.as_millis()).ok()
}

/// A session file as it was last read, so it is parsed again only once its time or size has changed.
#[derive(Default)]
struct Kept(Option<(PathBuf, SystemTime, u64, SessionFile)>);

impl Kept {
    fn read(&mut self, path: &Path, started_ms: u64) -> Option<SessionFile> {
        // Taken before the read, so a write in between shows up at the next look.
        let found = fs::metadata(path).ok()?;
        let (modified, len) = (found.modified().ok(), found.len());
        if let Some((of, at, size, file)) = &self.0
            && of == path
            && Some(*at) == modified
            && *size == len
        {
            return Some(file.clone());
        }
        let file = read_current(path, started_ms);
        let settled = modified.filter(|at| at.elapsed().is_ok_and(|age| age > SETTLED));
        self.0 = settled
            .zip(file.clone())
            .map(|(at, file)| (path.to_path_buf(), at, len, file));
        file
    }
}

/// How long to wait before another search for a file that was not there: quick at first, then slower.
fn search_gap(age: Duration) -> Duration {
    if age < QUICK_SEARCH {
        POLL
    } else {
        SLOW_SEARCH
    }
}

/// Finds the `claude` process's session file and the chat's transcript, each searched for only as often as `search_gap` allows.
struct Finder {
    watched: Watched,
    born: Instant,
    pid: Option<u32>,
    next_pid_search: Instant,
    transcript: Option<(String, PathBuf)>,
    next_transcript_search: Instant,
    kept: Kept,
}

impl Finder {
    fn new(watched: Watched) -> Self {
        let now = Instant::now();
        Self {
            watched,
            born: now,
            pid: None,
            next_pid_search: now,
            transcript: None,
            next_transcript_search: now,
            kept: Kept::default(),
        }
    }

    /// A finder for a process already known to be `claude`, so it never walks the process tree.
    fn at(watched: Watched) -> Self {
        let pid = watched.pid;
        Self {
            pid: Some(pid),
            ..Self::new(watched)
        }
    }

    fn file_of(&self, pid: u32) -> PathBuf {
        self.watched
            .config_dir
            .join("sessions")
            .join(format!("{pid}.json"))
    }

    fn read(&mut self, pid: u32) -> Option<SessionFile> {
        let path = self.file_of(pid);
        self.kept.read(&path, self.watched.started_ms)
    }

    fn session(&mut self) -> Option<SessionFile> {
        if let Some(pid) = self.pid {
            return self.read(pid);
        }
        let now = Instant::now();
        if now < self.next_pid_search {
            return None;
        }
        self.next_pid_search = now + search_gap(now - self.born);
        let root = self.watched.pid;
        let (pid, file) = std::iter::once(root)
            .chain(descendants(root, self.watched.started_ms))
            .find_map(|pid| Some((pid, self.read(pid)?)))?;
        self.pid = Some(pid);
        Some(file)
    }

    fn transcript(&mut self, cwd: &str, id: &str) -> Option<PathBuf> {
        if let Some((known, path)) = &self.transcript
            && known == id
        {
            return Some(path.clone());
        }
        let now = Instant::now();
        if now < self.next_transcript_search {
            return None;
        }
        self.next_transcript_search = now + search_gap(now - self.born);
        let path = transcript(&self.watched.config_dir, cwd, id)?;
        self.transcript = Some((id.to_owned(), path.clone()));
        Some(path)
    }

    /// Searches at once: a turn just ended, and a limit it hit must not wait out the gap.
    fn transcript_now(&mut self, cwd: &str, id: &str) -> Option<PathBuf> {
        self.next_transcript_search = Instant::now();
        self.transcript(cwd, id)
    }
}

/// What one poll found new.
#[derive(Default)]
pub(super) struct Look {
    /// Whether the turn left a background command running.
    pub command: Option<bool>,
    pub state: Option<TabState>,
    /// The chat the process now runs, saved or not.
    pub running: Option<String>,
    /// A chat id to save, now that the chat can be resumed.
    pub unsaved: Option<String>,
}

/// One `claude` process's session file: its state changes, and its chat id once that chat can be resumed.
pub(super) struct Follower {
    finder: Finder,
    tracker: Tracker,
    /// The chat's folder as its session file last said, or the tab's when it never did.
    cwd: String,
}

impl Follower {
    fn new(finder: Finder) -> Self {
        Self {
            cwd: finder.watched.cwd.clone(),
            tracker: Tracker {
                resumed: finder.watched.resumed.clone(),
                ..Tracker::default()
            },
            finder,
        }
    }

    /// Follows the process `watched.pid` itself.
    pub(super) fn at(watched: Watched) -> Self {
        Self::new(Finder::at(watched))
    }

    pub(super) fn step(&mut self) -> Look {
        // The file appears a moment after the process starts, so a missing one is normal.
        let Some(session) = self.finder.session() else {
            return Look::default();
        };
        let now = unix_now();
        if let Some(cwd) = &session.cwd {
            self.cwd.clone_from(cwd);
        }
        let (finder, cwd) = (&mut self.finder, &self.cwd);
        let state = self.tracker.observe(&session, now, |id| {
            let transcript = finder.transcript_now(cwd, id)?;
            limit_in(&transcript, now, id, &finder.watched.others)
                .ok()
                .flatten()
        });
        Look {
            command: self.tracker.command(session.status),
            state,
            running: self
                .tracker
                .now_running(|id| finder.transcript(cwd, id).is_some()),
            unsaved: self
                .tracker
                .unsaved(|id| finder.transcript(cwd, id).is_some()),
        }
    }

    /// Once the process is gone: a chat id still to save, and whether the chat can be resumed at all.
    pub(super) fn finish(&mut self) -> (Option<String>, bool) {
        self.finder.next_pid_search = Instant::now();
        // A process Cerberus ended leaves its file, which may name a chat begun since the last poll.
        if let Some(file) = self.finder.session() {
            if let Some(cwd) = file.cwd {
                self.cwd = cwd;
            }
            if file.session_id.is_some() && file.session_id != self.tracker.session {
                self.tracker.session = file.session_id;
                self.tracker.told = false;
            }
        }
        let (finder, cwd) = (&mut self.finder, &self.cwd);
        let unsaved = self
            .tracker
            .unsaved(|id| finder.transcript_now(cwd, id).is_some());
        (unsaved, self.tracker.saved.is_some())
    }
}

/// Follows a `claude` process's session file until `stop` fires or its sender is dropped, then looks once more.
pub fn watch(
    watched: Watched,
    stop: Receiver<()>,
    mut on_running: impl FnMut(&str) + Send + 'static,
    mut on_session: impl FnMut(&str) + Send + 'static,
    mut on_command: impl FnMut(bool) + Send + 'static,
    mut on_state: impl FnMut(TabState) + Send + 'static,
) -> io::Result<JoinHandle<()>> {
    thread::Builder::new().spawn(move || {
        let mut follower = Follower::new(Finder::new(watched));
        while let Err(RecvTimeoutError::Timeout) = stop.recv_timeout(POLL) {
            let look = follower.step();
            if let Some(id) = look.running {
                on_running(&id);
            }
            if let Some(runs) = look.command {
                on_command(runs);
            }
            if let Some(state) = look.state {
                on_state(state);
            }
            if let Some(id) = look.unsaved {
                on_session(&id);
            }
        }
        // A first message sent just before the stop still makes the chat the tab's.
        if let (Some(id), _) = follower.finish() {
            on_session(&id);
        }
    })
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::sync::mpsc;
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::accounts::testdir::TestDir;

    const FIRST: &str = "0f6c3a52-7d1e-4b8a-9c2f-5e4d3b2a1f00";
    const SECOND: &str = "a1b2c3d4-0000-4000-8000-000000000001";
    const NOW: u64 = 1_800_000_000;

    fn file(session: &str, status: Status) -> SessionFile {
        SessionFile {
            session_id: Some(session.to_owned()),
            cwd: Some(r"C:\work\app".to_owned()),
            status,
            started_at: None,
            interactive: true,
        }
    }

    fn no_limit(_: &str) -> Option<Limit> {
        None
    }

    /// Each state of the session file in 22 short chats on 2.1.358 and a fake API, as the file held it.
    const STATES: &str = include_str!("fixtures/states-2.1.358.jsonl");

    /// What the tab is told in the logged `case`, looking every `gap` ms from `first_look` on.
    fn told(case: &str, first_look: u64, gap: usize) -> Vec<TabState> {
        let files: Vec<(u64, SessionFile)> = STATES
            .lines()
            .filter_map(|line| {
                let logged: serde_json::Value = serde_json::from_str(line).unwrap();
                let at = logged["statusUpdatedAt"].as_u64().unwrap();
                (logged["case"] == case).then(|| (at, parse_session_file(line.as_bytes()).unwrap()))
            })
            .collect();
        let (start, end) = (files[0].0, files[files.len() - 1].0 + 32_000);
        let mut tracker = Tracker::default();
        (start + first_look..end)
            .step_by(gap)
            .filter_map(|now| {
                let (_, file) = files.iter().rev().find(|(at, _)| *at <= now)?;
                let told = tracker.observe(file, now / 1000, no_limit);
                if matches!(file.status, Status::Waiting { .. }) {
                    assert_ne!(told, Some(TabState::Working), "{case}: a prompt is open");
                }
                told
            })
            .collect()
    }

    #[test]
    fn each_logged_prompt_asks_once_and_the_turns_end_is_idle() {
        let cases = [
            ("approval allowed", 1),
            ("approval denied", 1),
            ("approval stopped with Esc", 1),
            ("approval allowed, fullscreen", 1),
            ("two in a row", 2),
            ("two at once", 2),
            ("question answered, fullscreen", 1),
            ("question stopped with Esc", 1),
            ("plan approved", 1),
            ("plan stopped with Esc, fullscreen", 1),
            ("MCP question", 1),
            ("subagent's approval", 1),
            ("background subagent's approval denied", 1),
            ("background command approved", 1),
            ("background command, no prompt", 0),
            ("background command beside work", 0),
            ("approval beside a background command", 1),
            ("approval beside a background command, stopped with Esc", 1),
            ("subagent beside a background command", 0),
            ("server left running, then another turn", 0),
            ("background subagent, no prompt", 0),
            ("the user's own /model menu", 0),
        ];
        for (case, prompts) in cases {
            for first_look in (0..500).step_by(20) {
                let told = told(case, first_look, 500);

                let asked = told.iter().filter(|s| **s == TabState::Asking).count();
                assert_eq!(asked, prompts, "{case} from {first_look} ms: {told:?}");
                assert_eq!(told.last(), Some(&TabState::Idle), "{case}: {told:?}");
            }
        }
    }

    #[test]
    fn a_logged_prompt_whose_answer_fell_between_two_looks_is_told_from_the_next() {
        // Each logged prompt stays open for over 2 s, and the work between the two takes less than 1 s.
        for case in ["two in a row", "two at once"] {
            for first_look in (0..2000).step_by(20) {
                let told = told(case, first_look, 2000);

                let asked = told.iter().filter(|s| **s == TabState::Asking).count();
                assert_eq!(asked, 2, "{case} from {first_look} ms: {told:?}");
            }
        }
    }

    #[test]
    fn a_server_left_running_delays_only_the_first_turns_end() {
        let mut tracker = Tracker::default();
        let mut look = |status, now| tracker.observe(&file(FIRST, status), NOW + now, no_limit);

        assert_eq!(look(Status::Busy, 0), Some(TabState::Working));
        assert_eq!(look(Status::Shell, 1), None);
        assert_eq!(look(Status::Shell, 30), None);
        assert_eq!(look(Status::Shell, 31), Some(TabState::Idle));
        assert_eq!(look(Status::Busy, 40), Some(TabState::Working));
        assert_eq!(look(Status::Shell, 41), Some(TabState::Idle));
        assert_eq!(look(Status::Idle, 50), None);
        assert_eq!(look(Status::Busy, 60), Some(TabState::Working));
        assert_eq!(look(Status::Shell, 61), None, "a new command after it");
    }

    #[test]
    fn an_answered_prompt_is_not_shown_again_while_a_command_runs() {
        let mut tracker = Tracker::default();
        let asks = file(FIRST, Status::Waiting { since: Some(1) });
        tracker.observe(&asks, NOW, no_limit);

        let changed = tracker.observe(&file(FIRST, Status::Shell), NOW + 1, no_limit);

        assert_eq!(changed, Some(TabState::Working));
    }

    #[test]
    fn a_chat_that_asks_is_still_in_its_turn() {
        assert!(TabState::Working.mid_turn() && TabState::Asking.mid_turn());
        assert!(!TabState::Idle.mid_turn());
    }

    #[test]
    fn a_command_left_running_is_told_until_a_turn_ends_without_one() {
        let mut tracker = Tracker::default();

        assert_eq!(tracker.command(Status::Idle), None);
        assert_eq!(tracker.command(Status::Shell), Some(true));
        assert_eq!(tracker.command(Status::Shell), None);
        assert_eq!(tracker.command(Status::Busy), None);
        assert_eq!(tracker.command(Status::Idle), Some(false));
    }

    #[test]
    fn a_status_from_another_version_changes_nothing() {
        let mut tracker = Tracker::default();
        tracker.observe(&file(FIRST, Status::Busy), NOW, no_limit);

        let changed = tracker.observe(&file(FIRST, Status::Unknown), NOW + 60, no_limit);

        assert_eq!(changed, None);
    }

    #[test]
    fn a_prompt_right_after_an_answered_one_is_told_as_a_new_one() {
        let waiting = |since| file(FIRST, Status::Waiting { since: Some(since) });
        let mut tracker = Tracker::default();
        let mut look = |since| tracker.observe(&waiting(since), NOW, no_limit);

        assert_eq!(look(1), Some(TabState::Asking));
        assert_eq!(look(1), None);
        assert_eq!(look(2), Some(TabState::Asking), "the next prompt");
        assert_eq!(look(2), None);
    }

    #[test]
    fn the_first_look_reports_the_state() {
        let mut tracker = Tracker::default();

        let changed = tracker.observe(&file(FIRST, Status::Busy), NOW, no_limit);

        assert_eq!(changed, Some(TabState::Working));
    }

    #[test]
    fn nothing_new_reports_nothing() {
        let mut tracker = Tracker::default();
        tracker.observe(&file(FIRST, Status::Busy), NOW, no_limit);

        assert_eq!(
            tracker.observe(&file(FIRST, Status::Busy), NOW, no_limit),
            None
        );
        assert_eq!(tracker.unsaved(|_| true).as_deref(), Some(FIRST));
        assert_eq!(tracker.unsaved(|_| true), None);
    }

    #[test]
    fn a_chat_is_saved_only_once_it_has_a_transcript() {
        let mut tracker = Tracker::default();
        tracker.observe(&file(FIRST, Status::Idle), NOW, no_limit);

        assert_eq!(tracker.unsaved(|_| false), None);
        assert_eq!(tracker.unsaved(|_| true).as_deref(), Some(FIRST));
    }

    #[test]
    fn a_cleared_chat_is_saved_under_its_new_id() {
        let mut tracker = Tracker::default();
        tracker.observe(&file(FIRST, Status::Idle), NOW, no_limit);
        tracker.unsaved(|_| true);

        tracker.observe(&file(SECOND, Status::Idle), NOW, no_limit);

        assert_eq!(tracker.unsaved(|id| id == SECOND).as_deref(), Some(SECOND));
    }

    #[test]
    fn a_chat_returned_to_is_saved_again_and_an_empty_one_between_keeps_it() {
        let mut tracker = Tracker::default();
        tracker.observe(&file(FIRST, Status::Idle), NOW, no_limit);
        assert_eq!(tracker.unsaved(|_| true).as_deref(), Some(FIRST));

        tracker.observe(&file(SECOND, Status::Idle), NOW, no_limit);
        assert_eq!(tracker.unsaved(|_| false), None);
        assert_eq!(tracker.saved.as_deref(), Some(FIRST));

        // Another tab may have taken the chat over meanwhile, which unlinked this one.
        tracker.observe(&file(FIRST, Status::Idle), NOW, no_limit);
        assert_eq!(tracker.unsaved(|_| true).as_deref(), Some(FIRST));
    }

    #[test]
    fn a_chat_the_tab_has_left_is_let_go_at_once() {
        let mut tracker = Tracker {
            resumed: Some(FIRST.to_owned()),
            ..Tracker::default()
        };
        tracker.observe(&file(FIRST, Status::Idle), NOW, no_limit);
        assert_eq!(tracker.now_running(|_| true).as_deref(), Some(FIRST));
        assert_eq!(tracker.now_running(|_| true), None, "told twice");

        // As after `/clear`, before anything is sent.
        tracker.observe(&file(SECOND, Status::Idle), NOW, no_limit);

        assert_eq!(tracker.now_running(|_| false).as_deref(), Some(SECOND));
    }

    #[test]
    fn an_empty_id_before_the_resumed_chats_own_does_not_let_that_chat_go() {
        let mut tracker = Tracker {
            resumed: Some(FIRST.to_owned()),
            ..Tracker::default()
        };
        tracker.observe(&file(SECOND, Status::Idle), NOW, no_limit);

        assert_eq!(tracker.now_running(|_| false), None);
        assert_eq!(tracker.now_running(|_| true).as_deref(), Some(SECOND));
    }

    #[test]
    fn the_transcript_is_read_only_when_a_turn_ends() {
        let mut tracker = Tracker::default();
        let reads = Cell::new(0);
        let counting = |_: &str| {
            reads.set(reads.get() + 1);
            None
        };

        tracker.observe(&file(FIRST, Status::Busy), NOW, counting);
        tracker.observe(&file(FIRST, Status::Idle), NOW, counting);
        tracker.observe(&file(FIRST, Status::Idle), NOW, counting);
        tracker.observe(&file(FIRST, Status::Idle), NOW, counting);

        assert_eq!(reads.get(), 1);
    }

    #[test]
    fn a_turn_that_hit_the_limit_shows_limited_with_its_reset() {
        let mut tracker = Tracker::default();
        tracker.observe(&file(FIRST, Status::Busy), NOW, no_limit);

        let changed = tracker.observe(&file(FIRST, Status::Idle), NOW, |id| {
            assert_eq!(id, FIRST);
            Some(Limit {
                resets_at: Some(NOW + 60),
            })
        });

        assert_eq!(
            changed,
            Some(TabState::Limited {
                resets_at: Some(NOW + 60)
            })
        );
    }

    #[test]
    fn a_limit_ends_once_its_reset_time_passes() {
        let mut tracker = Tracker::default();
        let limited = |_: &str| {
            Some(Limit {
                resets_at: Some(NOW + 60),
            })
        };
        tracker.observe(&file(FIRST, Status::Idle), NOW, limited);

        let before = tracker.observe(&file(FIRST, Status::Idle), NOW + 59, limited);
        let after = tracker.observe(&file(FIRST, Status::Idle), NOW + 60, no_limit);

        assert_eq!(before, None);
        assert_eq!(after, Some(TabState::Idle));
    }

    #[test]
    fn an_unknown_status_keeps_the_last_state() {
        let mut tracker = Tracker::default();
        tracker.observe(&file(FIRST, Status::Busy), NOW, no_limit);

        let changed = tracker.observe(&file(FIRST, Status::Unknown), NOW, no_limit);

        assert_eq!(changed, None);
    }

    #[test]
    fn states_reach_the_webview_as_tagged_objects() {
        let limited = TabState::Limited {
            resets_at: Some(NOW),
        };

        assert_eq!(
            serde_json::to_string(&limited).unwrap(),
            r#"{"state":"limited","resetsAt":1800000000}"#
        );
        assert_eq!(
            serde_json::to_string(&TabState::Working).unwrap(),
            r#"{"state":"working"}"#
        );
    }

    #[test]
    fn a_session_file_from_before_the_tab_started_is_ignored() {
        let mut stale = file(FIRST, Status::Busy);
        stale.started_at = Some(1_000);
        let mut fresh = file(FIRST, Status::Busy);
        fresh.started_at = Some(2_000);
        let unknown = file(FIRST, Status::Busy);

        assert!(!is_current(&stale, Some(9_000), 2_000));
        assert!(is_current(&fresh, None, 2_000));
        assert!(is_current(&unknown, Some(2_500), 2_000));
        assert!(!is_current(&unknown, Some(1_500), 2_000));
        assert!(!is_current(&unknown, None, 2_000));
    }

    #[test]
    fn a_settled_file_is_parsed_once_and_again_after_any_write() {
        let dir = TestDir::new();
        let path = dir.path().join("7.json");
        let text = |status: &str| {
            format!(r#"{{"sessionId":"{FIRST}","status":"{status}","startedAt":5}}"#)
        };
        let write = |status: &str, age: u64| {
            fs::write(&path, text(status)).unwrap();
            let at = SystemTime::now() - Duration::from_secs(age);
            let file = fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(at).unwrap();
            at
        };
        let mut kept = Kept::default();
        let mut status = || kept.read(&path, 0).map(|file| file.status);

        let settled = write("busy", 60);
        assert_eq!(status(), Some(Status::Busy));
        // Same size and time, so only a file that is read again could say idle.
        fs::write(&path, text("idle")).unwrap();
        let file = fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(settled).unwrap();
        drop(file);
        assert_eq!(status(), Some(Status::Busy));

        write("idle", 30);
        assert_eq!(status(), Some(Status::Idle));

        // Written a moment ago: the next write may carry the same time.
        let fresh = write("busy", 0);
        assert_eq!(status(), Some(Status::Busy));
        fs::write(&path, text("idle")).unwrap();
        let file = fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(fresh).unwrap();
        drop(file);
        assert_eq!(status(), Some(Status::Idle));

        fs::remove_file(&path).unwrap();
        assert_eq!(status(), None);
    }

    #[test]
    fn searches_slow_down_after_the_first_seconds() {
        assert_eq!(search_gap(Duration::from_secs(1)), POLL);
        assert_eq!(
            search_gap(QUICK_SEARCH + Duration::from_secs(1)),
            SLOW_SEARCH
        );
    }

    fn watched_in(dir: &TestDir, pid: u32, started_ms: u64) -> Watched {
        Watched {
            config_dir: dir.path().to_path_buf(),
            pid,
            cwd: r"C:\work\app".to_owned(),
            started_ms,
            resumed: None,
            others: Vec::new(),
        }
    }

    fn write_transcript(dir: &TestDir, records: &str) -> PathBuf {
        let folder = dir.path().join("projects").join("C--work-app");
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join(format!("{FIRST}.jsonl"));
        fs::write(&path, records).unwrap();
        path
    }

    #[test]
    fn a_found_transcript_is_kept_and_a_missing_one_waits_for_the_gap() {
        let dir = TestDir::new();
        let mut finder = Finder::new(watched_in(&dir, std::process::id(), 0));

        assert_eq!(finder.transcript(r"C:\work\app", FIRST), None);
        let path = write_transcript(&dir, "{}\n");
        assert_eq!(
            finder.transcript(r"C:\work\app", FIRST),
            None,
            "searched before the gap"
        );
        finder.next_transcript_search = Instant::now();
        assert_eq!(finder.transcript(r"C:\work\app", FIRST), Some(path.clone()));
        fs::remove_dir_all(dir.path().join("projects")).unwrap();

        assert_eq!(
            finder.transcript(r"C:\work\app", FIRST),
            Some(path),
            "searched again"
        );
    }

    #[test]
    fn a_limit_on_the_first_turn_shows_even_while_searches_are_slow() {
        let dir = TestDir::new();
        let mut finder = Finder::new(watched_in(&dir, std::process::id(), 0));
        finder.born = Instant::now() - QUICK_SEARCH - Duration::from_secs(1);
        let mut tracker = Tracker::default();
        let now = unix_now();
        tracker.observe(&file(FIRST, Status::Busy), now, no_limit);
        assert!(finder.transcript(r"C:\work\app", FIRST).is_none());
        write_transcript(
            &dir,
            &format!(
                r#"{{"type":"assistant","quotaLimits":{{"resetsAt":{}}},"error":"rate_limit","isApiErrorMessage":true}}{}"#,
                now + 60,
                "\n"
            ),
        );

        let changed = tracker.observe(&file(FIRST, Status::Idle), now, |id| {
            limit_in(&finder.transcript_now(r"C:\work\app", id)?, now, id, &[])
                .ok()
                .flatten()
        });

        assert_eq!(
            changed,
            Some(TabState::Limited {
                resets_at: Some(now + 60)
            })
        );
    }

    fn now_ms() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(0))
    }

    fn write_session(dir: &TestDir, pid: u32, status: &str) {
        let sessions = dir.path().join("sessions");
        fs::create_dir_all(&sessions).unwrap();
        let file = format!(
            r#"{{"pid":{pid},"sessionId":"{FIRST}","cwd":"C:\\work\\app","status":"{status}","name":"fake chat name","startedAt":{}}}"#,
            now_ms()
        );
        fs::write(sessions.join(format!("{pid}.json")), file).unwrap();
    }

    /// Everything the watcher hands out, as text: saved chat ids and the state messages sent to the page.
    fn run(watched: Watched, done: impl Fn(&[String]) -> bool) -> Vec<String> {
        let events = Arc::new(Mutex::new(Vec::new()));
        let (sessions, states) = (Arc::clone(&events), Arc::clone(&events));
        let (stop, stopped) = mpsc::channel();
        watch(
            watched,
            stopped,
            |_| {},
            move |id| sessions.lock().unwrap().push(format!("session {id}")),
            |_| {},
            move |state| {
                let json = serde_json::to_string(&state).unwrap();
                states.lock().unwrap().push(format!("state {json}"));
            },
        )
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done(&events.lock().unwrap()) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(50));
        }
        drop(stop);
        events.lock().unwrap().clone()
    }

    #[test]
    fn nothing_but_the_chat_id_and_reset_time_leaves_the_watcher() {
        let dir = TestDir::new();
        let pid = std::process::id();
        let resets = unix_now() + 3_600;
        let secret = "sk-fake-0000-not-a-real-key";
        write_transcript(
            &dir,
            &format!(
                "{{\"type\":\"user\",\"message\":{{\"role\":\"user\",\"content\":\"my key is {secret}\"}}}}\n\
                 {{\"type\":\"assistant\",\"message\":{{\"content\":[{{\"type\":\"text\",\"text\":\"You've hit your session limit {secret}\"}}]}},\
                 \"quotaLimits\":{{\"status\":\"rejected\",\"resetsAt\":{resets},\"rateLimitType\":\"five_hour\"}},\
                 \"error\":\"rate_limit\",\"isApiErrorMessage\":true}}\n"
            ),
        );
        write_session(&dir, pid, "idle");

        let events = run(watched_in(&dir, pid, now_ms() - 1_000), |e| e.len() >= 2);

        assert_eq!(
            events,
            [
                format!(r#"state {{"state":"limited","resetsAt":{resets}}}"#),
                format!("session {FIRST}"),
            ]
        );
        for text in [
            secret,
            "hit your",
            "fake chat name",
            "five_hour",
            "rejected",
        ] {
            assert!(
                !events.iter().any(|e| e.contains(text)),
                "{text} left the watcher"
            );
        }
    }

    #[test]
    fn a_chat_moved_off_a_limit_is_idle_on_its_new_account() {
        let dir = TestDir::new();
        let pid = std::process::id();
        let record = format!(
            r#"{{"type":"assistant","quotaLimits":{{"resetsAt":{}}},"error":"rate_limit","isApiErrorMessage":true}}{}"#,
            unix_now() + 3_600,
            "\n"
        );
        write_transcript(&dir, &record);
        let old = TestDir::new();
        write_transcript(&old, &record);
        write_session(&dir, pid, "idle");
        let watched = Watched {
            others: vec![old.path().to_path_buf()],
            ..watched_in(&dir, pid, now_ms() - 1_000)
        };

        let events = run(watched, |e| e.len() >= 2);

        assert_eq!(
            events,
            [
                r#"state {"state":"idle"}"#.to_owned(),
                format!("session {FIRST}"),
            ]
        );
    }

    #[test]
    fn a_first_message_just_before_the_stop_is_saved() {
        let dir = TestDir::new();
        let pid = std::process::id();
        write_session(&dir, pid, "idle");
        let events = Arc::new(Mutex::new(Vec::new()));
        let (sessions, states) = (Arc::clone(&events), Arc::clone(&events));
        let (stop, stopped) = mpsc::channel();
        let watcher = watch(
            watched_in(&dir, pid, now_ms() - 1_000),
            stopped,
            |_| {},
            move |id| sessions.lock().unwrap().push(id.to_owned()),
            |_| {},
            move |_| states.lock().unwrap().push("state".to_owned()),
        )
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while events.lock().unwrap().is_empty() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }

        // Right after a look, so only the last one can see the message.
        write_transcript(&dir, "{}\n");
        drop(stop);
        watcher.join().unwrap();

        assert_eq!(*events.lock().unwrap(), ["state", FIRST]);
    }

    #[test]
    fn a_stale_session_file_from_a_reused_pid_is_not_followed() {
        let dir = TestDir::new();
        let pid = std::process::id();
        write_session(&dir, pid, "busy");

        let until = Instant::now() + Duration::from_secs(2);
        let events = run(watched_in(&dir, pid, now_ms() + 60_000), |_| {
            Instant::now() > until
        });

        assert_eq!(events, Vec::<String>::new());
    }

    #[cfg(windows)]
    #[test]
    fn a_session_below_a_cmd_shim_is_found() {
        let dir = TestDir::new();
        let mut shim = std::process::Command::new("cmd")
            .args(["/c", "ping -n 30 127.0.0.1 >nul"])
            .spawn()
            .unwrap();
        let started_ms = now_ms() - 1_000;
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut below = Vec::new();
        while below.is_empty() && Instant::now() < deadline {
            below = descendants(shim.id(), 0);
        }
        write_session(&dir, below[0], "busy");

        let events = run(watched_in(&dir, shim.id(), started_ms), |e| !e.is_empty());
        let _ = std::process::Command::new("taskkill")
            .args(["/F", "/T", "/PID", &shim.id().to_string()])
            .output();
        let _ = shim.wait();

        assert_eq!(events, [r#"state {"state":"working"}"#]);
    }

    #[cfg(unix)]
    #[test]
    fn a_session_below_a_wrapper_is_found() {
        let dir = TestDir::new();
        // The trailing `true` keeps sh from replacing itself with sleep.
        let mut wrapper = std::process::Command::new("/bin/sh")
            .args(["-c", "sleep 30; true"])
            .spawn()
            .unwrap();
        let started_ms = now_ms() - 1_000;
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut below = Vec::new();
        while below.is_empty() && Instant::now() < deadline {
            below = descendants(wrapper.id(), 0);
        }
        write_session(&dir, below[0], "busy");

        let events = run(watched_in(&dir, wrapper.id(), started_ms), |e| {
            !e.is_empty()
        });
        for pid in below.iter().chain([&wrapper.id()]) {
            // SAFETY: plain signal to a test-owned process.
            unsafe { libc::kill(libc::pid_t::try_from(*pid).unwrap(), libc::SIGKILL) };
        }
        let _ = wrapper.wait();

        assert_eq!(events, [r#"state {"state":"working"}"#]);
    }
}
