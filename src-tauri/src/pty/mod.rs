#[cfg(windows)]
mod batch;
mod close;
mod coalesce;
pub mod console_keys;
mod flow;

use std::borrow::Cow;
use std::collections::HashMap;
use std::ffi::OsString;
use std::fmt::Display;
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, TryLockError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use portable_pty::{Child, ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::{Deserialize, Serialize, Serializer};

use crate::programs::Finder;
use crate::pty::close::{Ended, stop_tree, wait_for_exit};
use crate::pty::coalesce::Batching;
use crate::pty::flow::FlowGate;
use crate::saved::{EnvVar, TabId};
use crate::sessions::procs::is_running;
use crate::sessions::{ChatId, Cli};

pub type SessionId = u32;

const BATCHING: Batching = Batching {
    window: Duration::from_millis(4),
    max: 256 * 1024,
};
// Unread output the reader may queue before it stops reading and the program blocks on its writes.
const QUEUED_READS: usize = 16;
const READ_CHUNK: usize = 64 * 1024;
const UNACKED_HIGH: usize = 1024 * 1024;
const UNACKED_LOW: usize = 256 * 1024;
/// How long a closed tab's program has to exit by itself, as a terminal gives it, before its tree is ended.
const HANG_UP_GRACE: Duration = Duration::from_secs(2);
/// The same for what runs in a Windows shell tab with no chat; Windows tells its programs one after another and ends each after about 5 s.
const SHELL_GRACE: Duration = Duration::from_secs(10);
/// How long a TERM'd process group has before KILL.
#[cfg(unix)]
const TERM_GRACE: Duration = Duration::from_secs(2);
/// How long an ended tree has to be gone before the close gives up waiting.
const STOP_WAIT: Duration = Duration::from_secs(5);
/// Output that stops while the program still runs is a lost connection only after this long.
const LOST_GRACE: Duration = Duration::from_secs(1);
/// A Claude Code start forced to end within about 10 s counts as failed (2.1.346); one that exits by itself does not.
const CLAUDE_BOOT: Duration = Duration::from_secs(12);

#[derive(Debug, thiserror::Error)]
pub enum PtyError {
    #[error("program not found: {0}")]
    NotFound(String),
    #[error("folder not found: {0}")]
    NoSuchDir(String),
    #[cfg(windows)]
    #[error("{0} runs through cmd, which cannot pass an argument holding a quote or a line break")]
    BatchArgument(String),
    #[error("could not start {program}: {reason}")]
    Spawn { program: String, reason: String },
    #[error("pseudo-terminal failed: {0}")]
    Pty(String),
    #[error("could not start a terminal thread: {0}")]
    Thread(io::Error),
    #[error("no terminal session {0}")]
    NoSession(SessionId),
    #[error("this tab's last program is still running; try again in a moment")]
    StillRunning,
    #[error("this chat is already running in another tab; close it there first")]
    ChatOpen,
    #[error("terminal input failed: {0}")]
    Io(#[from] io::Error),
}

impl Serialize for PtyError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

#[derive(Debug, Deserialize)]
pub struct SpawnRequest {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<String>,
    pub cols: u16,
    pub rows: u16,
    /// Set by the core from the tab's account, never by the webview.
    #[serde(skip)]
    pub claude_config_dir: Option<PathBuf>,
    /// Set by the core for shell suggestions, never by the webview.
    #[serde(skip)]
    pub env: Vec<(&'static str, OsString)>,
    /// Folders a Claude Code chat is also given; the core checks each before passing it on.
    #[serde(default)]
    pub dirs: Vec<String>,
    /// The tab's own variables, set by the core from the saved tab; Cerberus's own are applied after them.
    #[serde(skip)]
    pub tab_env: Vec<EnvVar>,
    /// Set by the core: the tab whose one program this is, so starting another first ends it.
    #[serde(skip)]
    pub owner: Option<Owner>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owner {
    pub tab: TabId,
    /// Claude Code, which is never closed while it is still starting.
    pub claude: bool,
    /// The chat a start resumes, which no other tab may be running.
    pub chat: Option<ChatId>,
    pub runs: Runs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Runs {
    Shell,
    Program,
}

/// The chat a tab's program runs, so no other tab starts it.
#[derive(Debug, Default)]
enum Chat {
    #[default]
    None,
    /// A resume typed in a shell is starting under process `pid`, and has not said which chat it runs yet.
    Coming {
        id: ChatId,
        pid: u32,
    },
    Runs(ChatId),
    /// The program went to a chat this tab can't hold, as another tab runs it.
    Away,
}

impl Chat {
    fn is(&self, chat: &ChatId, is_running: impl Fn(u32) -> bool) -> bool {
        match self {
            Self::None | Self::Away => false,
            Self::Coming { id, pid } => id.is(chat) && is_running(*pid),
            Self::Runs(id) => id.is(chat),
        }
    }
}

struct Session {
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    writer: Mutex<Option<Box<dyn Write + Send>>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    flow: Arc<FlowGate>,
    pid: Option<u32>,
    #[cfg(windows)]
    program: PathBuf,
    /// Counts what was typed or sent to it, so nothing new began in a shell while this stays.
    typed: AtomicU64,
    /// An `agy` runs in it: its own program, or one typed in its shell.
    agy: AtomicBool,
    /// Keys were written in the console's own form; see `console_keys`.
    whole_keys: AtomicBool,
    owner: Option<Owner>,
    chat: Mutex<Chat>,
    started: Instant,
    started_ms: u64,
    /// Until this long after its start it is never ended by force; zero for anything but Claude Code.
    boot: Duration,
    /// Set by the first close, so the exit it causes is not taken for one by itself.
    closing: Arc<AtomicBool>,
    /// Set while a close is acting on it, so a second one waits rather than acting twice.
    acting: AtomicBool,
    /// Set when its start failed after the program ran, so the start's error reports it instead of an exit.
    quiet: AtomicBool,
    /// Set once the program has really exited, so nothing is signalled after its pid could be reused.
    ended: Arc<Ended>,
}

type Sessions = Arc<Mutex<HashMap<SessionId, Arc<Session>>>>;

/// How a program ended: its code, and whether it ended by itself rather than by `kill` or `kill_all`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Exit {
    pub code: Option<u32>,
    pub by_itself: bool,
}

pub struct PtyManager {
    sessions: Sessions,
    next_id: AtomicU32,
    /// One lock per tab, held from ending its old program to registering the new one.
    starting: Mutex<HashMap<TabId, Arc<Mutex<()>>>>,
    /// One lock per resumed chat, held from checking it is free to registering its start, so two tabs never both take it.
    claims: Mutex<HashMap<ChatId, Arc<Mutex<()>>>>,
    /// Shared by each start from its program running to its session being listed, so `running` never misses one between the two.
    listing: RwLock<()>,
    /// How long a Claude Code start is never ended by force.
    boot: Duration,
}

impl Default for PtyManager {
    fn default() -> Self {
        Self {
            sessions: Sessions::default(),
            next_id: AtomicU32::default(),
            starting: Mutex::default(),
            claims: Mutex::default(),
            listing: RwLock::default(),
            boot: CLAUDE_BOOT,
        }
    }
}

// A panicked holder leaves the map or handle usable, so poisoning is not a reason to fail.
fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

impl PtyManager {
    /// Starts `request.program` after ending its tab's last one; `on_lost` means its output stopped while it runs.
    pub fn spawn(
        &self,
        request: &SpawnRequest,
        on_output: impl FnMut(Vec<u8>) + Send + 'static,
        on_exit: impl FnOnce(Exit) + Send + 'static,
        on_lost: impl FnOnce() + Send + 'static,
    ) -> Result<SessionId, PtyError> {
        let starting = request.owner.as_ref().map(|owner| self.starting(owner.tab));
        let _starting = starting.as_deref().map(lock);
        if let Some(owner) = &request.owner
            && !self.close_tab(owner.tab)
        {
            return Err(PtyError::StillRunning);
        }
        let chat = request.owner.as_ref().and_then(|owner| owner.chat.as_ref());
        let claim = chat.map(|chat| self.claim(chat));
        let _claiming = claim.as_deref().map(lock);
        if let (Some(owner), Some(chat)) = (&request.owner, chat)
            && self.runner_of(chat, owner.tab).is_some()
        {
            return Err(PtyError::ChatOpen);
        }
        let command = command_for(request)?;
        let pair = native_pty_system()
            .openpty(size(request.cols, request.rows))
            .map_err(pty_failed)?;
        let started = Instant::now();
        let started_ms = now_ms();
        let listing = self.listing.read().unwrap_or_else(PoisonError::into_inner);
        let mut child = pair
            .slave
            .spawn_command(command)
            .map_err(|e| PtyError::Spawn {
                program: request.program.clone(),
                reason: spawn_reason(&e.to_string()).to_owned(),
            })?;
        // The pseudo-console closes only when every handle to it is gone, so keep just the master's.
        drop(pair.slave);
        let handles = pair
            .master
            .try_clone_reader()
            .and_then(|reader| Ok((reader, pair.master.take_writer()?)));
        let (reader, writer) = match handles {
            Ok(handles) => handles,
            Err(e) => {
                let _ = child.kill();
                // Still holding the tab's and the chat's locks, so nothing starts on them until this exit is real.
                wait_for_exit(&mut *child);
                return Err(pty_failed(e));
            }
        };

        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let flow = Arc::new(FlowGate::new(UNACKED_HIGH, UNACKED_LOW));
        let gate = Arc::clone(&flow);
        let mut on_output = on_output;
        let on_output = move |bytes: Vec<u8>| {
            gate.reserve(bytes.len());
            on_output(bytes);
        };
        let session = Arc::new(Session {
            master: Mutex::new(Some(pair.master)),
            writer: Mutex::new(Some(writer)),
            killer: Mutex::new(child.clone_killer()),
            flow,
            pid: child.process_id(),
            #[cfg(windows)]
            program: PathBuf::from(&request.program),
            typed: AtomicU64::new(0),
            agy: AtomicBool::new(Cli::of_program(&request.program) == Some(Cli::Agy)),
            whole_keys: AtomicBool::new(false),
            owner: request.owner.clone(),
            chat: Mutex::new(chat.map_or(Chat::None, |chat| Chat::Runs(chat.clone()))),
            started,
            started_ms,
            boot: if request.owner.as_ref().is_some_and(|owner| owner.claude) {
                self.boot
            } else {
                Duration::ZERO
            },
            closing: Arc::default(),
            acting: AtomicBool::new(false),
            quiet: AtomicBool::new(false),
            ended: Arc::default(),
        });
        // Registered before the waiter starts, or a fast exit would find nothing to close.
        lock(&self.sessions).insert(id, Arc::clone(&session));
        drop(listing);
        let threads = Threads {
            on_output,
            on_exit,
            on_lost,
        };
        if let Err(e) = self.start_threads(id, reader, child, &session, threads) {
            // The error reports this start; its waiter, if it runs, confirms the exit and takes the session out.
            session.quiet.store(true, Ordering::SeqCst);
            // Unconfirmed, it stays in the map, holding its tab and chat so neither starts twice.
            close(&session, Need::Gone);
            return Err(PtyError::Thread(e));
        }
        Ok(id)
    }

    fn start_threads<O, E, L>(
        &self,
        id: SessionId,
        reader: Box<dyn Read + Send>,
        mut child: Box<dyn Child + Send + Sync>,
        session: &Arc<Session>,
        threads: Threads<O, E, L>,
    ) -> io::Result<()>
    where
        O: FnMut(Vec<u8>) + Send + 'static,
        E: FnOnce(Exit) + Send + 'static,
        L: FnOnce() + Send + 'static,
    {
        let Threads {
            on_output,
            on_exit,
            on_lost,
        } = threads;
        let (tx, rx) = mpsc::sync_channel(QUEUED_READS);
        // The waiter starts first, so a later thread that fails to start still leaves the exit confirmed.
        let (pump_tx, pump_rx) = mpsc::channel::<thread::JoinHandle<()>>();
        let sessions = Arc::clone(&self.sessions);
        let waited = Arc::clone(session);
        thread::Builder::new().spawn(move || {
            let code = wait_for_exit(&mut *child);
            waited.ended.set();
            lock(&sessions).remove(&id);
            // A close sets `closing` before it acts, so an exit without it came by itself.
            let by_itself = !waited.closing.load(Ordering::SeqCst);
            // Closing the pseudo-console ends the reader, so all output is sent before the exit.
            release(&waited);
            // A panicked pump lost only output; the tab still needs its exit.
            if let Ok(pump) = pump_rx.recv() {
                let _ = pump.join();
            }
            if !waited.quiet.load(Ordering::SeqCst) {
                on_exit(Exit { code, by_itself });
            }
        })?;
        let (ended, closing) = (Arc::clone(&session.ended), Arc::clone(&session.closing));
        thread::Builder::new().spawn(move || {
            read_into(reader, &tx);
            drop(tx);
            // A closed pseudo-console or an exit also ends the output; only a program still running without one is lost.
            if !ended.wait(LOST_GRACE) && !closing.load(Ordering::SeqCst) {
                on_lost();
            }
        })?;
        let pump =
            thread::Builder::new().spawn(move || coalesce::pump(&rx, &BATCHING, on_output))?;
        let _ = pump_tx.send(pump);
        Ok(())
    }

    pub fn write(&self, id: SessionId, data: &[u8]) -> Result<(), PtyError> {
        let session = self.session(id)?;
        // A pane reports by itself that it gained or lost the focus.
        if !matches!(data, b"\x1b[I" | b"\x1b[O") {
            // Counted first, so whatever it starts is never older than its count.
            session.typed.fetch_add(1, Ordering::SeqCst);
        }
        let mut writer = lock(&session.writer);
        let writer = writer.as_mut().ok_or(PtyError::NoSession(id))?;
        let whole = if cfg!(windows) && session.agy.load(Ordering::SeqCst) {
            console_keys::for_agy(data)
        } else {
            Cow::Borrowed(data)
        };
        let data = &*whole;
        // Under the writer's lock, so an Esc right behind such keys is changed too.
        if cfg!(windows) && console_keys::is_in(data) {
            session.whole_keys.store(true, Ordering::SeqCst);
        }
        let data = if session.whole_keys.load(Ordering::SeqCst) {
            console_keys::after(data)
        } else {
            data
        };
        writer.write_all(data)?;
        writer.flush()?;
        Ok(())
    }

    pub fn resize(&self, id: SessionId, cols: u16, rows: u16) -> Result<(), PtyError> {
        let session = self.session(id)?;
        let master = lock(&session.master);
        master
            .as_ref()
            .ok_or(PtyError::NoSession(id))?
            .resize(size(cols, rows))
            .map_err(pty_failed)
    }

    /// Returns output credit once the webview has drawn `bytes` of it.
    pub fn ack(&self, id: SessionId, bytes: usize) {
        if let Ok(session) = self.session(id) {
            session.flow.ack(bytes);
        }
    }

    /// Closes the program's terminal, gives it time to shut down, then ends its tree; returns once it is gone.
    pub fn kill(&self, id: SessionId) {
        if let Ok(session) = self.session(id) {
            close(&session, Need::Nothing);
        }
    }

    /// Something waits for the tab's programs, so their close, under way or to come, gives them no longer than a chat.
    pub fn needs_gone(&self, tab: TabId) {
        for session in self.of_tab(tab) {
            session.ended.need();
        }
    }

    /// Ends the programs of closed tabs that are still shutting down, so what starts or goes next never meets them.
    pub fn end_closing(&self) {
        close_together(self.closing(), Need::Gone);
    }

    /// Waits until they have ended, for work nobody waits for.
    pub fn wait_closing(&self) {
        close_together(self.closing(), Need::Nothing);
    }

    pub fn pid(&self, id: SessionId) -> Option<u32> {
        self.session(id).ok()?.pid
    }

    /// False once the program ended or Cerberus began closing it.
    pub fn is_open(&self, id: SessionId) -> bool {
        lock(&self.sessions)
            .get(&id)
            .is_some_and(|session| !session.closing.load(Ordering::SeqCst))
    }

    /// Notes the Claude chat a program runs now, as its session file names it; `None` once a shell's `claude` has ended.
    pub fn runs(&self, id: SessionId, chat: Option<&str>) {
        let Ok(session) = self.session(id) else {
            return;
        };
        let mut now = lock(&session.chat);
        match chat {
            Some(chat) => *now = Chat::Runs(ChatId::new(Cli::Claude, chat)),
            // The next chat may be typed before the last one's end is seen, and it stays held.
            None if matches!(*now, Chat::Coming { .. }) => {}
            // Another CLI's chat may have begun in the shell before this end was seen.
            None if matches!(&*now, Chat::Runs(chat) if chat.cli != Cli::Claude) => {}
            None if matches!(*now, Chat::Away) => {}
            None => *now = Chat::None,
        }
    }

    /// Notes the chat the tab's program reported running; `Err` names another tab that runs it, and then nothing changes.
    pub fn take(&self, tab: TabId, chat: &ChatId) -> Result<(), TabId> {
        let claim = self.claim(chat);
        let _claiming = lock(&claim);
        // A program can report before its own start has listed it, and the chat is noted on what is listed.
        let _listed = self.listing.write().unwrap_or_else(PoisonError::into_inner);
        if let Some(other) = self.runner_of(chat, tab) {
            return Err(other);
        }
        self.set_chat(tab, || Chat::Runs(chat.clone()));
        Ok(())
    }

    /// Lets go of the chat of `cli` the tab ran, once the program that ran it is gone.
    pub fn left(&self, tab: TabId, cli: Cli) {
        for session in lock(&self.sessions).values() {
            if session.owner.as_ref().is_some_and(|o| o.tab == tab) {
                let mut now = lock(&session.chat);
                if matches!(&*now, Chat::Runs(chat) if chat.cli == cli)
                    || matches!(*now, Chat::Away)
                {
                    *now = Chat::None;
                }
            }
        }
    }

    /// Notes that an `agy` typed in this shell began or ended; by session, as the tab can have another program by then.
    pub fn agy_typed(&self, id: SessionId, runs: bool) {
        if let Ok(session) = self.session(id) {
            session.agy.store(runs, Ordering::SeqCst);
        }
    }

    /// Notes that the tab's program left its chat for one this tab can't hold.
    pub fn away(&self, tab: TabId) {
        self.set_chat(tab, || Chat::Away);
    }

    fn set_chat(&self, tab: TabId, chat: impl Fn() -> Chat) {
        for session in lock(&self.sessions).values() {
            if !session.ended.is_set() && session.owner.as_ref().is_some_and(|o| o.tab == tab) {
                *lock(&session.chat) = chat();
            }
        }
    }

    /// Holds a chat for the CLI that process `pid` is about to start in the tab's shell; `Err` names a tab that has it.
    pub fn expect(&self, tab: TabId, chat: &ChatId, pid: u32) -> Result<(), TabId> {
        let claim = self.claim(chat);
        let _claiming = lock(&claim);
        if let Some(other) = self.runner_of(chat, tab) {
            return Err(other);
        }
        self.set_chat(tab, || Chat::Coming {
            id: chat.clone(),
            pid,
        });
        Ok(())
    }

    /// Each tab whose program is on a chat now, and which; `None` for one the tab can't hold.
    pub fn chats(&self) -> Vec<(TabId, Option<ChatId>)> {
        lock(&self.sessions)
            .values()
            .filter(|session| !session.ended.is_set())
            .filter_map(|session| match (&session.owner, &*lock(&session.chat)) {
                (Some(owner), Chat::Runs(chat)) => Some((owner.tab, Some(chat.clone()))),
                (Some(owner), Chat::Away) => Some((owner.tab, None)),
                _ => None,
            })
            .collect()
    }

    /// Closes every program at once and returns when all are gone.
    pub fn kill_all(&self) {
        self.open_now().close();
    }

    /// The programs running now; each start has a new id.
    pub fn running(&self) -> Vec<SessionId> {
        let _listed = self.listing.write().unwrap_or_else(PoisonError::into_inner);
        lock(&self.sessions)
            .iter()
            .filter(|(_, session)| !session.ended.is_set())
            .map(|(id, _)| *id)
            .collect()
    }

    /// Each tab whose program runs and is not being closed.
    pub fn tabs(&self) -> Vec<(TabId, SessionId, Runs)> {
        lock(&self.sessions)
            .iter()
            .filter(|(_, session)| {
                !session.ended.is_set() && !session.closing.load(Ordering::SeqCst)
            })
            .filter_map(|(id, session)| {
                let owner = session.owner.as_ref()?;
                Some((owner.tab, *id, owner.runs))
            })
            .collect()
    }

    /// How often something was typed or sent to the program.
    pub fn typed(&self, id: SessionId) -> Option<u64> {
        Some(self.session(id).ok()?.typed.load(Ordering::SeqCst))
    }

    /// The commands the shell runs now, by process id; empty at its prompt, `None` when the system doesn't say.
    pub fn commands(&self, id: SessionId) -> Option<Vec<u32>> {
        let Ok(session) = self.session(id) else {
            return Some(Vec::new());
        };
        commands_of(&session, session.pid?)
    }

    /// The programs running now, to close later without touching any started after this call.
    pub fn open_now(&self) -> Open {
        Open(lock(&self.sessions).values().cloned().collect())
    }

    /// Ends whatever the tab still runs, so it never has two programs on one chat; false if one outlived it.
    pub fn close_tab(&self, tab: TabId) -> bool {
        close_together(self.of_tab(tab), Need::Gone)
    }

    /// Another tab whose program, running or still closing, has this chat: a Claude tab's own or one typed in a shell.
    pub fn runner_of(&self, chat: &ChatId, tab: TabId) -> Option<TabId> {
        lock(&self.sessions)
            .values()
            .filter(|session| !session.ended.is_set())
            .filter(|session| lock(&session.chat).is(chat, is_running))
            .filter_map(|session| session.owner.as_ref())
            .map(|owner| owner.tab)
            .find(|other| *other != tab)
    }

    fn of_tab(&self, tab: TabId) -> Vec<Arc<Session>> {
        lock(&self.sessions)
            .values()
            .filter(|session| session.owner.as_ref().is_some_and(|owner| owner.tab == tab))
            .cloned()
            .collect()
    }

    fn closing(&self) -> Vec<Arc<Session>> {
        lock(&self.sessions)
            .values()
            .filter(|session| session.closing.load(Ordering::SeqCst))
            .cloned()
            .collect()
    }

    fn starting(&self, tab: TabId) -> Arc<Mutex<()>> {
        Arc::clone(lock(&self.starting).entry(tab).or_default())
    }

    fn claim(&self, chat: &ChatId) -> Arc<Mutex<()>> {
        Arc::clone(
            lock(&self.claims)
                .entry(ChatId::new(chat.cli, &chat.id.to_ascii_lowercase()))
                .or_default(),
        )
    }

    fn session(&self, id: SessionId) -> Result<Arc<Session>, PtyError> {
        lock(&self.sessions)
            .get(&id)
            .cloned()
            .ok_or(PtyError::NoSession(id))
    }
}

/// A shell hands the terminal to each command it waits for; one put in the background with `&` is not seen.
#[cfg(unix)]
fn commands_of(session: &Session, shell: u32) -> Option<Vec<u32>> {
    let master = lock(&session.master);
    // Let go of only once the tab closes, which ends what it ran.
    let Some(master) = master.as_ref() else {
        return Some(Vec::new());
    };
    let group = u32::try_from(master.process_group_leader()?).ok()?;
    Some(if group == shell {
        Vec::new()
    } else {
        vec![group]
    })
}

/// Windows has no foreground group, but a shell at its prompt has no programs below it; a cmdlet isn't seen.
#[cfg(windows)]
fn commands_of(session: &Session, shell: u32) -> Option<Vec<u32>> {
    crate::sessions::procs::commands_below(&session.program, shell, session.started_ms)
}

/// The callbacks a session's threads call.
struct Threads<O, E, L> {
    on_output: O,
    on_exit: E,
    on_lost: L,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

/// Programs taken by `open_now`, closed together.
#[derive(Clone)]
pub struct Open(Vec<Arc<Session>>);

impl Open {
    /// Returns once all are gone; false if one outlived its close.
    pub fn close(self) -> bool {
        close_together(self.0, Need::Gone)
    }
}

/// The system's own words. Around them the library puts every argument, and one of those can hold a token.
fn spawn_reason(said: &str) -> &str {
    if said.starts_with("CreateProcessW `") {
        return said
            .rsplit_once("` failed: ")
            .map_or("Windows refused it", |(_, reason)| reason);
    }
    if said.starts_with("invalid encoding for command line argument") {
        return "one of its arguments holds a character that can't be passed on";
    }
    said
}

/// Whether whoever closes a program needs it gone: then it never gets more than `HANG_UP_GRACE`, counted from its first close.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Need {
    Gone,
    Nothing,
}

/// Closes each on its own thread, so one slow program does not hold the others; true once all have exited.
fn close_together(sessions: Vec<Arc<Session>>, need: Need) -> bool {
    let mut gone = true;
    let closers: Vec<_> = sessions
        .into_iter()
        .filter_map(|session| {
            let spare = Arc::clone(&session);
            match thread::Builder::new().spawn(move || close(&session, need)) {
                Ok(closer) => Some(closer),
                Err(_) => {
                    gone &= close(&spare, need);
                    None
                }
            }
        })
        .collect();
    for closer in closers {
        gone &= closer.join().unwrap_or(false);
    }
    gone
}

/// Lets go of the terminal: Windows closes the pseudo-console, which sends its programs the close event a window close does.
fn release(session: &Session) {
    session.flow.close();
    // A write blocked on a program that reads nothing holds the writer; closing the terminal below fails that write.
    match session.writer.try_lock() {
        Ok(mut writer) => drop(writer.take()),
        Err(TryLockError::Poisoned(writer)) => drop(writer.into_inner().take()),
        Err(TryLockError::WouldBlock) => {}
    }
    drop(lock(&session.master).take());
}

/// Ends a program the way closing its terminal does, then its whole tree if it is still running; true once it has exited.
fn close(session: &Session, need: Need) -> bool {
    session.flow.close();
    let grace = match need {
        Need::Gone => {
            session.ended.need();
            HANG_UP_GRACE
        }
        Need::Nothing => SHELL_GRACE,
    };
    if session.acting.swap(true, Ordering::SeqCst) {
        // Another close is ending it; this one only waits.
        return session.ended.wait(session.boot + grace + STOP_WAIT);
    }
    // A program an earlier close could not end is ended by force again, with no second grace.
    let gone = if session.closing.swap(true, Ordering::SeqCst) {
        force(session)
    } else {
        hang_up(session) || finish(session)
    };
    session.acting.store(false, Ordering::SeqCst);
    gone
}

/// Closes the terminal and waits for the program to exit by itself; true if it did.
fn hang_up(session: &Session) -> bool {
    // On Unix the close is a hangup, which this sends at once rather than when the last copy of the master is gone.
    #[cfg(unix)]
    let _ = lock(&session.killer).kill();
    release(session);
    // Forced to end while starting, Claude Code counts a failed start, and after a few turns its full-screen view off.
    let booting = session.boot.saturating_sub(session.started.elapsed());
    session.ended.wait(HANG_UP_GRACE.max(booting))
}

/// Ends what outlived the hangup; a shell passes it on and is gone at once, and what ran in it ends in its own time.
#[cfg(unix)]
fn finish(session: &Session) -> bool {
    force(session)
}

/// Ends what outlived the close event, after more time when a shell with no chat runs it and nothing needs it gone.
#[cfg(windows)]
fn finish(session: &Session) -> bool {
    if !is_plain_shell(session) {
        return force(session);
    }
    // Held from now, as a program that ends by itself leaves behind what never heard the close.
    let tree = session
        .pid
        .map(|pid| close::HeldTree::below(pid, session.started_ms));
    let gone = session
        .ended
        .wait_unless_needed(SHELL_GRACE.saturating_sub(HANG_UP_GRACE))
        || force(session);
    tree.is_none_or(|tree| tree.end(|| {})) && gone
}

/// Not one a chat runs in, which ends in time and holds its chat until then.
#[cfg(windows)]
fn is_plain_shell(session: &Session) -> bool {
    let shell = session
        .owner
        .as_ref()
        .is_some_and(|owner| owner.runs == Runs::Shell);
    shell && !session.agy.load(Ordering::SeqCst) && matches!(*lock(&session.chat), Chat::None)
}

/// Ends the program's whole tree; true once the program has exited.
fn force(session: &Session) -> bool {
    if session.ended.is_set() {
        return true;
    }
    // Fails only when the process already exited, which is the outcome wanted.
    let root = || drop(lock(&session.killer).kill());
    let tree_gone = session
        .pid
        .is_none_or(|pid| stop_tree(pid, session.started_ms, root));
    // Left in the map, so the tab's next start or the app's quit tries again.
    let gone = session.ended.wait(STOP_WAIT) && tree_gone;
    if !gone {
        eprintln!(
            "pty: a closed tab's program is still running: {:?}",
            session.pid
        );
    }
    gone
}

fn command_for(request: &SpawnRequest) -> Result<CommandBuilder, PtyError> {
    let program = Finder::from_env()
        .find(&request.program)
        .ok_or_else(|| PtyError::NotFound(request.program.clone()))?;
    #[cfg(windows)]
    let mut command = if batch::is_batch(&program) {
        batch::command(&program, &request.args)
            .ok_or_else(|| PtyError::BatchArgument(request.program.clone()))?
    } else {
        let mut command = CommandBuilder::new(&program);
        command.args(&request.args);
        command
    };
    #[cfg(unix)]
    let mut command = CommandBuilder::new(&program);
    #[cfg(unix)]
    command.args(&request.args);
    if let Some(cwd) = &request.cwd {
        if !Path::new(cwd).is_dir() {
            return Err(PtyError::NoSuchDir(cwd.clone()));
        }
        command.cwd(cwd);
    }
    strip_inherited_session_vars(&mut command);
    for var in &request.tab_env {
        command.env(&var.name, &var.value);
    }
    command.env("TERM", "xterm-256color");
    command.env("COLORTERM", "truecolor");
    #[cfg(target_os = "macos")]
    if lacks_locale(|name| std::env::var_os(name).is_some()) {
        command.env("LANG", "en_US.UTF-8");
    }
    match &request.claude_config_dir {
        Some(dir) => command.env("CLAUDE_CONFIG_DIR", dir),
        // An inherited value would move a default-account tab onto another account.
        None => command.env_remove("CLAUDE_CONFIG_DIR"),
    }
    for (name, value) in &request.env {
        command.env(name, value);
    }
    crate::user_env::restore(&mut command);
    Ok(command)
}

// An app opened from Finder gets no locale, and then shells and Claude Code mangle anything outside ASCII.
#[cfg(any(target_os = "macos", test))]
fn lacks_locale(is_set: impl Fn(&str) -> bool) -> bool {
    !["LANG", "LC_ALL", "LC_CTYPE"].into_iter().any(is_set)
}

// Set by a Claude Code session for its own shells; settings such as `CLAUDE_CODE_USE_BEDROCK` are not here.
const SESSION_VARS: [&str; 12] = [
    "CLAUDECODE",
    "CLAUDE_CODE_CHILD_NOTES_DIR",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_EXECPATH",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN",
    "CLAUDE_CODE_SESSION_ATTENDED",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_EFFORT",
    "CLAUDE_PID",
    "AI_AGENT",
];

// Inherited when Cerberus runs from a Claude Code shell; `claude` in a tab would then draw no colour and save no transcript.
fn strip_inherited_session_vars(command: &mut CommandBuilder) {
    let names: Vec<String> = command
        .iter_full_env_as_str()
        .map(|(name, _)| name.to_owned())
        .collect();
    let is_session = |name: &String| SESSION_VARS.contains(&name.to_ascii_uppercase().as_str());
    // A NO_COLOR next to a session's variables came from Claude Code, not from the user.
    let from_claude = names.iter().any(is_session);
    let removed: Vec<String> = names
        .into_iter()
        .filter(|name| is_session(name) || (from_claude && name.eq_ignore_ascii_case("NO_COLOR")))
        .collect();
    for name in removed {
        command.env_remove(name);
    }
}

fn pty_failed(error: impl Display) -> PtyError {
    PtyError::Pty(error.to_string())
}

fn read_into(mut reader: Box<dyn Read + Send>, tx: &SyncSender<Vec<u8>>) {
    let mut buf = vec![0; READ_CHUNK];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if tx.send(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            // A closed pseudo-console reads as a broken pipe: the normal end of output.
            Err(_) => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::Receiver;
    use std::time::Instant;

    use super::*;
    #[cfg(windows)]
    use crate::accounts::testdir::TestDir;

    const TIMEOUT: Duration = Duration::from_secs(20);

    // The same checks on each platform, through its own shell.
    #[cfg(windows)]
    const SHELL: (&str, &[&str]) = ("cmd", &["/q", "/k"]);
    #[cfg(unix)]
    const SHELL: (&str, &[&str]) = ("sh", &[]);
    #[cfg(windows)]
    const ECHO: (&str, &[&str]) = ("cmd", &["/c", "echo", "hello-pty"]);
    #[cfg(unix)]
    const ECHO: (&str, &[&str]) = ("echo", &["hello-pty"]);
    // The shell expands what was typed, so the echoed keys alone cannot match.
    #[cfg(windows)]
    const TYPED: (&[u8], &str) = (b"echo typed-%OS%\r", "typed-Windows_NT");
    #[cfg(unix)]
    const TYPED: (&[u8], &str) = (b"echo typed-$((40+2))\r", "typed-42");
    #[cfg(windows)]
    const STILL: (&[u8], &str) = (b"echo still-%OS%\r", "still-Windows_NT");
    #[cfg(unix)]
    const STILL: (&[u8], &str) = (b"echo still-$((40+2))\r", "still-42");
    #[cfg(windows)]
    const SIZE_COMMAND: &[u8] = b"mode con\r";
    #[cfg(unix)]
    const SIZE_COMMAND: &[u8] = b"stty size\r";
    #[cfg(windows)]
    const NO_FOLDER: &str = r"C:\no\such\folder\cerberus";
    #[cfg(unix)]
    const NO_FOLDER: &str = "/no/such/folder/cerberus";

    fn shell(manager: &PtyManager) -> (SessionId, Receiver<Event>) {
        start(manager, SHELL.0, SHELL.1)
    }

    enum Event {
        Output(Vec<u8>),
        Exit(Exit),
    }

    fn start(manager: &PtyManager, program: &str, args: &[&str]) -> (SessionId, Receiver<Event>) {
        start_as(manager, program, args, None, Vec::new())
    }

    fn start_as(
        manager: &PtyManager,
        program: &str,
        args: &[&str],
        owner: Option<Owner>,
        env: Vec<(&'static str, OsString)>,
    ) -> (SessionId, Receiver<Event>) {
        let (tx, rx) = mpsc::channel();
        let exit_tx = tx.clone();
        let request = SpawnRequest {
            program: program.to_owned(),
            args: args.iter().map(|a| (*a).to_owned()).collect(),
            cwd: None,
            cols: 80,
            rows: 24,
            claude_config_dir: None,
            env,
            dirs: Vec::new(),
            tab_env: Vec::new(),
            owner,
        };
        let id = manager
            .spawn(
                &request,
                move |bytes| {
                    let _ = tx.send(Event::Output(bytes));
                },
                move |exit| {
                    let _ = exit_tx.send(Event::Exit(exit));
                },
                || {},
            )
            .unwrap();
        (id, rx)
    }

    /// Collects output until `done` holds or the program exits, answering ConPTY's cursor query.
    fn collect(
        manager: &PtyManager,
        id: SessionId,
        rx: &Receiver<Event>,
        done: impl Fn(&str) -> bool,
    ) -> (String, Option<Exit>) {
        let deadline = Instant::now() + TIMEOUT;
        let mut text = String::new();
        while Instant::now() < deadline {
            match rx.recv_timeout(deadline - Instant::now()) {
                Ok(Event::Output(bytes)) => {
                    let chunk = String::from_utf8_lossy(&bytes);
                    for _ in chunk.matches("[6n") {
                        let _ = manager.write(id, b"[1;1R");
                    }
                    text.push_str(&chunk);
                    if done(&text) {
                        return (text, None);
                    }
                }
                Ok(Event::Exit(exit)) => return (text, Some(exit)),
                Err(_) => break,
            }
        }
        (text, None)
    }

    #[test]
    fn unacked_output_stalls_at_the_high_mark_and_kill_still_ends_it() {
        let file = std::env::temp_dir().join(format!("cerberus-flood-{}.txt", std::process::id()));
        std::fs::write(
            &file,
            "0123456789abcdefghijklmnopqrstuvwxyz\r\n".repeat(200_000),
        )
        .unwrap();
        let manager = PtyManager::default();
        #[cfg(windows)]
        let (id, rx) = start(&manager, "cmd", &["/c", "type", file.to_str().unwrap()]);
        #[cfg(unix)]
        let (id, rx) = start(&manager, "cat", &[file.to_str().unwrap()]);

        let mut received = 0;
        while let Ok(Event::Output(bytes)) = rx.recv_timeout(Duration::from_secs(1)) {
            if bytes.windows(4).any(|w| w == b"\x1b[6n") {
                let _ = manager.write(id, b"\x1b[1;1R");
            }
            received += bytes.len();
        }
        manager.kill(id);
        let (_, exit) = collect(&manager, id, &rx, |_| false);
        std::fs::remove_file(&file).unwrap();

        // The gate admits one more batch below the high mark, and a batch can pass `max` by a chunk.
        let most = UNACKED_HIGH - 1 + BATCHING.max - 1 + READ_CHUNK;
        assert!(
            (UNACKED_HIGH..=most).contains(&received),
            "received {received} bytes with nothing acked"
        );
        assert!(exit.is_some(), "no exit after kill");
    }

    #[test]
    fn output_streams_and_the_exit_code_follows() {
        let manager = PtyManager::default();
        let (id, rx) = start(&manager, ECHO.0, ECHO.1);

        let (text, exit) = collect(&manager, id, &rx, |_| false);

        assert!(text.contains("hello-pty"), "output was {text:?}");
        assert_eq!(
            exit,
            Some(Exit {
                code: Some(0),
                by_itself: true
            })
        );
        assert!(lock(&manager.sessions).is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn a_cmd_files_arguments_arrive_whole_and_none_runs_as_a_command() {
        let dir = std::env::temp_dir().join(format!("cerberus-batch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let shim = dir.join("args.cmd");
        // Like npm's shim, `%*` goes on to another command, which reads it again.
        std::fs::write(
            &shim,
            "@echo off
for %%a in (%*) do echo ARG=[%%~a]
",
        )
        .unwrap();
        let manager = PtyManager::default();
        let args = [
            r"--add-dir=C:\code\R&D",
            "x&set /a 40+2",
            "100%OS%",
            "a^b|c",
            "with space",
        ];
        let (id, rx) = start(&manager, shim.to_str().unwrap(), &args);

        let (text, exit) = collect(&manager, id, &rx, |_| false);
        std::fs::remove_dir_all(&dir).unwrap();

        for arg in args {
            assert!(text.contains(&format!("ARG=[{arg}]")), "{arg} in {text:?}");
        }
        assert!(
            !text.contains("42"),
            "an argument ran as a command: {text:?}"
        );
        assert!(exit.is_some(), "no exit: {text:?}");
    }

    #[cfg(windows)]
    #[test]
    fn a_quote_in_a_cmd_files_argument_is_refused() {
        let dir = std::env::temp_dir().join(format!("cerberus-quote-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let shim = dir.join("args.cmd");
        std::fs::write(
            &shim,
            "@echo off
",
        )
        .unwrap();
        let request = SpawnRequest {
            program: shim.to_string_lossy().into_owned(),
            args: vec![r#"--add-dir=C:\dir"&calc"#.to_owned()],
            cwd: None,
            cols: 80,
            rows: 24,
            claude_config_dir: None,
            env: Vec::new(),
            dirs: Vec::new(),
            tab_env: Vec::new(),
            owner: None,
        };

        let result = command_for(&request);
        std::fs::remove_dir_all(&dir).unwrap();

        assert!(matches!(result, Err(PtyError::BatchArgument(_))));
    }

    #[test]
    fn input_reaches_the_program() {
        let manager = PtyManager::default();
        let (id, rx) = shell(&manager);

        manager.write(id, TYPED.0).unwrap();
        let (text, _) = collect(&manager, id, &rx, |t| t.contains(TYPED.1));

        assert!(text.contains(TYPED.1), "output was {text:?}");
        manager.kill(id);
    }

    #[test]
    fn resize_reaches_a_live_session() {
        let manager = PtyManager::default();
        let (id, rx) = shell(&manager);

        manager.resize(id, 101, 33).unwrap();
        manager.write(id, SIZE_COMMAND).unwrap();
        let (text, _) = collect(&manager, id, &rx, |t| t.contains("101") && t.contains("33"));

        assert!(
            text.contains("101") && text.contains("33"),
            "output was {text:?}"
        );
        manager.kill(id);
    }

    fn tab_shell(manager: &PtyManager, tab: TabId, claude: bool) -> (SessionId, Receiver<Event>) {
        let owner = Some(Owner {
            tab,
            claude,
            chat: None,
            runs: Runs::Shell,
        });
        start_as(manager, SHELL.0, SHELL.1, owner, Vec::new())
    }

    #[test]
    fn asking_what_runs_waits_for_a_start_that_is_not_listed_yet() {
        let manager = PtyManager::default();
        let (tx, answer) = mpsc::channel();
        thread::scope(|scope| {
            let starting = manager.listing.read().unwrap();
            scope.spawn(|| tx.send(manager.running()));
            assert!(answer.recv_timeout(Duration::from_millis(50)).is_err());
            drop(starting);
            assert_eq!(answer.recv_timeout(Duration::from_secs(5)), Ok(vec![]));
        });

        let (id, _events) = tab_shell(&manager, 1, false);
        assert_eq!(manager.running(), [id]);
        manager.kill(id);
        assert!(manager.running().is_empty());
    }

    #[cfg(windows)]
    const WAIT_COMMAND: &[u8] = b"ping -n 4 127.0.0.1 >nul\r";
    #[cfg(unix)]
    const WAIT_COMMAND: &[u8] = b"sleep 3\r";

    fn soon(mut check: impl FnMut() -> bool) -> bool {
        let limit = Instant::now() + TIMEOUT;
        while Instant::now() < limit {
            if check() {
                return true;
            }
            thread::sleep(Duration::from_millis(50));
        }
        false
    }

    fn at_prompt(manager: &PtyManager, id: SessionId) -> bool {
        manager.commands(id).is_some_and(|c| c.is_empty())
    }

    fn busy(manager: &PtyManager, id: SessionId) -> bool {
        manager.commands(id).is_some_and(|c| !c.is_empty())
    }

    #[test]
    fn a_shell_at_its_prompt_runs_no_command_until_one_is_typed() {
        let manager = PtyManager::default();
        let (id, rx) = tab_shell(&manager, 9, false);
        manager.write(id, STILL.0).unwrap();
        collect(&manager, id, &rx, |t| t.contains(STILL.1));
        assert_eq!(manager.tabs(), [(9, id, Runs::Shell)]);
        assert!(soon(|| at_prompt(&manager, id)), "an idle shell");

        manager.write(id, WAIT_COMMAND).unwrap();
        assert!(soon(|| busy(&manager, id)), "a waiting command");

        assert!(soon(|| at_prompt(&manager, id)), "once it has ended");
        manager.kill(id);
        assert!(manager.tabs().is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn powershell_and_git_bash_at_their_prompts_run_no_command() {
        let shells = crate::programs::Finder::from_env().choices();
        for shell in shells.into_iter().filter(|c| c.is_shell) {
            let Some(program) = shell.program else {
                continue;
            };
            let manager = PtyManager::default();
            let args: Vec<&str> = shell.args.iter().map(String::as_str).collect();
            let owner = Some(Owner {
                tab: 9,
                claude: false,
                chat: None,
                runs: Runs::Shell,
            });
            let (id, rx) = start_as(&manager, &program, &args, owner, Vec::new());
            manager.write(id, b"echo rea''dy\r").unwrap();
            collect(&manager, id, &rx, |t| t.contains("ready"));

            assert!(soon(|| at_prompt(&manager, id)), "{program} at rest");
            manager.write(id, b"ping -n 60 127.0.0.1\r").unwrap();
            assert!(soon(|| busy(&manager, id)), "{program} busy");
            manager.kill(id);
        }
    }

    /// Presses Ctrl+C until the prompt is back, since Git Bash can miss one while a program is just starting.
    #[cfg(windows)]
    fn interrupted(manager: &PtyManager, id: SessionId) -> bool {
        soon(|| {
            manager.write(id, b"\x03").unwrap();
            thread::sleep(Duration::from_millis(200));
            at_prompt(manager, id)
        })
    }

    /// Runs `check` on a Git Bash tab at its prompt, or on nothing where Git isn't installed.
    #[cfg(windows)]
    fn in_git_bash(check: impl Fn(&PtyManager, SessionId)) {
        let Some(bash) = crate::programs::Finder::from_env().git_bash() else {
            return;
        };
        let manager = PtyManager::default();
        let owner = Some(Owner {
            tab: 9,
            claude: false,
            chat: None,
            runs: Runs::Shell,
        });
        let args = ["--login", "-i"];
        let (id, rx) = start_as(&manager, bash.to_str().unwrap(), &args, owner, Vec::new());
        manager.write(id, b"echo rea''dy\r").unwrap();
        collect(&manager, id, &rx, |t| t.contains("ready"));
        assert!(soon(|| at_prompt(&manager, id)), "at rest");
        check(&manager, id);
        manager.kill(id);
    }

    #[cfg(windows)]
    #[test]
    fn git_bashs_own_tools_and_scripts_are_seen_until_they_end() {
        let lines: [&[u8]; 4] = [
            b"sleep 60\r",
            b"tail -f /dev/null\r",
            b"bash -c 'while :; do sleep 0.2; done'\r",
            b"while :; do x=$(sleep 0.3); done\r",
        ];
        thread::scope(|scope| {
            for line in lines {
                scope.spawn(move || {
                    in_git_bash(|manager, id| {
                        let said = String::from_utf8_lossy(line);
                        manager.write(id, line).unwrap();
                        assert!(soon(|| busy(manager, id)), "{said}");
                        assert!(interrupted(manager, id), "{said} ended");
                    });
                });
            }
        });
    }

    #[cfg(windows)]
    #[test]
    fn a_loop_agreed_to_in_git_bash_is_not_asked_about_again_and_the_next_command_is() {
        in_git_bash(|manager, id| {
            let now = || crate::work::in_shell(manager, 9, id);
            manager.write(id, b"while :; do sleep 0.3; done\r").unwrap();
            // One look, as a second one can fall between two sleeps.
            let mut found = None;
            assert!(soon(|| {
                found = now();
                found.is_some()
            }));
            let agreed = found.unwrap();
            let first = manager.commands(id).unwrap();

            assert!(soon(|| manager.commands(id).is_some_and(
                |c| !c.is_empty() && !c.iter().any(|pid| first.contains(pid))
            )));
            for _ in 0..5 {
                assert!(now().is_none_or(|work| work.within(&agreed)));
            }

            assert!(interrupted(manager, id));
            manager.write(id, b"sleep 60\r").unwrap();
            assert!(soon(|| now().is_some_and(|work| !work.within(&agreed))));
        });
    }

    #[cfg(windows)]
    #[test]
    fn what_draws_git_bashs_prompt_is_told_from_a_typed_command() {
        in_git_bash(|manager, id| {
            let session = manager.session(id).unwrap();
            let kinds = || {
                let below = crate::sessions::procs::bash_now(
                    &session.program,
                    session.pid.unwrap(),
                    session.started_ms,
                );
                below.map(|b| (b.jobs.len(), b.helpers.len()))
            };

            manager.write(id, b"sleep 60\r").unwrap();
            assert!(soon(|| kinds() == Some((1, 0))), "typed");
            manager.write(id, b"\x03").unwrap();
            assert!(soon(|| kinds() == Some((0, 0))));
            // A prompt that takes long enough to be caught drawing.
            manager.write(id, b"PS1='$(sleep 60)$ '\r").unwrap();
            assert!(soon(|| kinds() == Some((0, 1))), "drawing its prompt");
        });
    }

    #[test]
    fn typing_is_counted_and_a_focus_report_is_not() {
        let manager = PtyManager::default();
        let (id, _rx) = shell(&manager);
        let before = manager.typed(id).unwrap();

        manager.write(id, b"\x1b[I").unwrap();
        manager.write(id, b"\x1b[O").unwrap();
        assert_eq!(manager.typed(id), Some(before));
        manager.write(id, b"x").unwrap();
        assert_eq!(manager.typed(id), Some(before + 1));
        manager.kill(id);
    }

    #[cfg(windows)]
    #[test]
    fn only_an_agy_is_given_symbols_as_whole_keys() {
        const SYMBOLS: &str = "\x1b[200~\u{b7} \u{20ac}\x1b[201~";
        let manager = PtyManager::default();
        let given_whole = |id| {
            manager.write(id, SYMBOLS.as_bytes()).unwrap();
            let session = manager.session(id).unwrap();
            session.whole_keys.swap(false, Ordering::SeqCst)
        };

        let (shell, _shell_rx) = tab_shell(&manager, 5, false);
        assert!(!given_whole(shell));
        manager.agy_typed(shell, true);
        assert!(given_whole(shell), "an agy typed in the shell");
        manager.agy_typed(shell, false);
        assert!(!given_whole(shell), "its shell again");
        let (next, _next_rx) = tab_shell(&manager, 5, false);
        manager.agy_typed(next, true);
        manager.agy_typed(shell, false);
        assert!(given_whole(next), "the end of the one before comes late");

        let dir = TestDir::new();
        let named = dir.path().join("agy.exe");
        std::fs::copy(std::env::var_os("ComSpec").unwrap(), &named).unwrap();
        let (own, _own_rx) = start(&manager, named.to_str().unwrap(), SHELL.1);
        assert!(given_whole(own), "a tab's own agy");
        manager.kill_all();
    }

    #[test]
    fn starting_a_tabs_program_ends_the_one_it_had_first() {
        let manager = PtyManager::default();
        let (first, first_rx) = tab_shell(&manager, 9, false);
        let pid = manager.pid(first).unwrap();

        let (second, second_rx) = tab_shell(&manager, 9, false);

        // The old one is gone by the time the new one is registered, not some time after.
        assert!(
            !crate::sessions::procs::is_running(pid),
            "the old program outlived the start"
        );
        let exit = first_rx
            .recv_timeout(TIMEOUT)
            .ok()
            .and_then(|event| match event {
                Event::Exit(exit) => Some(exit),
                Event::Output(_) => first_rx.iter().find_map(|e| match e {
                    Event::Exit(exit) => Some(exit),
                    Event::Output(_) => None,
                }),
            });
        assert_eq!(
            exit.map(|e| e.by_itself),
            Some(false),
            "the old program's end was not Cerberus's"
        );
        assert!(manager.is_open(second));
        manager.write(second, STILL.0).unwrap();
        let (text, _) = collect(&manager, second, &second_rx, |t| t.contains(STILL.1));
        assert!(text.contains(STILL.1), "output was {text:?}");
        manager.kill(second);
    }

    fn claude_chat(id: &str) -> ChatId {
        ChatId::new(Cli::Claude, id)
    }

    fn chat_shell(manager: &PtyManager, tab: TabId, chat: &str) -> Result<SessionId, PtyError> {
        let request = SpawnRequest {
            program: SHELL.0.to_owned(),
            args: SHELL.1.iter().map(|a| (*a).to_owned()).collect(),
            cwd: None,
            cols: 80,
            rows: 24,
            claude_config_dir: None,
            env: Vec::new(),
            dirs: Vec::new(),
            tab_env: Vec::new(),
            owner: Some(Owner {
                tab,
                claude: true,
                chat: Some(claude_chat(chat)),
                runs: Runs::Program,
            }),
        };
        manager.spawn(&request, |_| {}, |_| {}, || {})
    }

    #[test]
    fn a_chat_another_tab_runs_is_not_started_again() {
        let manager = PtyManager {
            boot: Duration::ZERO,
            ..PtyManager::default()
        };
        let first = chat_shell(&manager, 1, "chat-a").unwrap();

        let other_tab = chat_shell(&manager, 2, "chat-a");
        let same_tab = chat_shell(&manager, 1, "chat-a");
        let other_chat = chat_shell(&manager, 3, "chat-b");

        assert!(
            matches!(other_tab, Err(PtyError::ChatOpen)),
            "{other_tab:?}"
        );
        assert!(same_tab.is_ok(), "{same_tab:?}");
        assert!(other_chat.is_ok(), "{other_chat:?}");
        assert!(
            !manager.is_open(first),
            "the tab's own earlier start still runs"
        );
        manager.kill_all();
    }

    #[test]
    fn two_tabs_starting_one_chat_at_once_get_one_start() {
        let manager = Arc::new(PtyManager {
            boot: Duration::ZERO,
            ..PtyManager::default()
        });
        let gate = Arc::new(std::sync::Barrier::new(2));
        let racers: Vec<_> = [1, 2]
            .map(|tab| {
                let (manager, gate) = (Arc::clone(&manager), Arc::clone(&gate));
                thread::spawn(move || {
                    gate.wait();
                    chat_shell(&manager, tab, "chat-raced")
                })
            })
            .into_iter()
            .collect();
        let results: Vec<_> = racers.into_iter().map(|r| r.join().unwrap()).collect();

        let started = results.iter().filter(|r| r.is_ok()).count();
        let refused = results
            .iter()
            .filter(|r| matches!(r, Err(PtyError::ChatOpen)))
            .count();
        assert_eq!((started, refused), (1, 1), "{results:?}");
        manager.kill_all();
    }

    #[test]
    fn programs_taken_before_a_start_are_closed_without_it() {
        let manager = PtyManager::default();
        let (old, _) = shell(&manager);
        let open = manager.open_now();
        let (new, _) = shell(&manager);

        assert!(open.close());

        assert!(!manager.is_open(old));
        assert!(
            manager.is_open(new),
            "a program started after the snapshot was closed"
        );
        manager.kill(new);
    }

    #[test]
    fn another_tabs_start_leaves_this_tabs_program_running() {
        let manager = PtyManager::default();
        let (kept, kept_rx) = tab_shell(&manager, 4, false);

        let (other, _) = tab_shell(&manager, 5, false);
        manager.write(kept, STILL.0).unwrap();
        let (text, exit) = collect(&manager, kept, &kept_rx, |t| t.contains(STILL.1));

        assert_eq!(exit, None, "the other tab's start ended this one");
        assert!(text.contains(STILL.1), "output was {text:?}");
        manager.kill(kept);
        manager.kill(other);
    }

    #[test]
    fn kill_returns_once_the_program_is_gone() {
        let manager = PtyManager::default();
        let (id, rx) = shell(&manager);
        collect(&manager, id, &rx, |t| !t.is_empty());
        let pid = manager.pid(id).unwrap();

        manager.kill(id);

        assert!(
            !crate::sessions::procs::is_running(pid),
            "kill returned before the program ended"
        );
        assert!(!manager.is_open(id));
    }

    #[test]
    fn a_starting_claude_that_exits_on_the_close_is_not_held() {
        let manager = PtyManager {
            boot: Duration::from_secs(60),
            ..PtyManager::default()
        };
        let (id, rx) = tab_shell(&manager, 3, true);
        // Running for real, since a program closed while its console is still being set up may never hear the close.
        manager.write(id, STILL.0).unwrap();
        collect(&manager, id, &rx, |t| t.contains(STILL.1));
        let closed = Instant::now();

        manager.kill(id);

        assert!(closed.elapsed() < HANG_UP_GRACE, "{:?}", closed.elapsed());
    }

    fn no_boot() -> PtyManager {
        PtyManager {
            boot: Duration::ZERO,
            ..PtyManager::default()
        }
    }

    #[test]
    fn a_chat_running_in_a_shell_tab_is_not_started_by_its_own_tab() {
        let manager = no_boot();
        let (hand, _) = tab_shell(&manager, 2, false);
        manager.runs(hand, Some("chat-a"));

        let own_tab = chat_shell(&manager, 1, "chat-a");
        assert!(matches!(own_tab, Err(PtyError::ChatOpen)), "{own_tab:?}");
        assert_eq!(manager.chats(), [(2, Some(claude_chat("chat-a")))]);

        manager.runs(hand, None);
        let after = chat_shell(&manager, 1, "chat-a");
        assert!(after.is_ok(), "{after:?}");
        manager.kill_all();
    }

    #[test]
    fn a_chat_its_tab_has_left_is_free_and_the_one_it_runs_is_held() {
        let manager = no_boot();
        let first = chat_shell(&manager, 1, "chat-a").unwrap();
        manager.runs(first, Some("chat-b"));

        let left = chat_shell(&manager, 2, "chat-a");
        let held = chat_shell(&manager, 3, "chat-b");

        assert!(left.is_ok(), "{left:?}");
        assert!(matches!(held, Err(PtyError::ChatOpen)), "{held:?}");
        manager.kill_all();
    }

    #[test]
    fn a_reported_chat_is_held_for_its_own_cli_until_its_program_leaves_it() {
        let manager = no_boot();
        let (first, _first) = tab_shell(&manager, 1, false);
        let (_, _second) = tab_shell(&manager, 2, false);
        let chat = ChatId::new(Cli::Agy, "chat-a");

        assert_eq!(manager.take(1, &chat), Ok(()));
        assert_eq!(manager.take(2, &chat), Err(1), "one chat, one tab");
        assert_eq!(manager.take(2, &claude_chat("chat-a")), Ok(()));
        let mut all = manager.chats();
        all.sort_by_key(|(tab, _)| *tab);
        assert_eq!(
            all,
            [(1, Some(chat.clone())), (2, Some(claude_chat("chat-a")))]
        );
        // A `claude` that ended in the same shell before, noticed late.
        manager.runs(first, None);
        assert_eq!(manager.take(2, &chat), Err(1));

        manager.left(1, Cli::Agy);
        assert_eq!(manager.take(2, &chat), Ok(()));

        manager.away(2);
        assert_eq!(manager.chats(), [(2, None)], "on a chat it can't hold");
        assert_eq!(manager.take(1, &chat), Ok(()), "and its old one is free");
        manager.left(2, Cli::Agy);
        assert_eq!(manager.chats(), [(1, Some(chat))]);
        manager.kill_all();
    }

    #[test]
    fn a_chat_reported_before_its_program_is_listed_waits_and_is_then_held() {
        let manager = no_boot();
        let chat = ChatId::new(Cli::Agy, "chat-a");
        let (tx, taken) = mpsc::channel();
        thread::scope(|scope| {
            let starting = manager.listing.read().unwrap();
            scope.spawn(|| tx.send(manager.take(1, &chat)));
            assert!(taken.recv_timeout(Duration::from_millis(50)).is_err());
            drop(starting);
            assert_eq!(taken.recv_timeout(Duration::from_secs(5)), Ok(Ok(())));
        });
    }

    #[test]
    fn a_chat_typed_in_a_shell_is_held_from_before_it_starts_until_that_start_is_gone() {
        let manager = no_boot();
        let (hand, _hand) = tab_shell(&manager, 2, false);
        let (typed, _typed) = shell(&manager);
        let pid = manager.pid(typed).unwrap();

        assert_eq!(manager.expect(2, &claude_chat("chat-a"), pid), Ok(()));
        assert_eq!(manager.expect(3, &claude_chat("CHAT-A"), pid), Err(2));
        // The end of the chat before it, noticed late.
        manager.runs(hand, None);
        let own_tab = chat_shell(&manager, 1, "chat-a");
        assert!(matches!(own_tab, Err(PtyError::ChatOpen)), "{own_tab:?}");

        manager.kill(typed);
        let after = chat_shell(&manager, 1, "chat-a");
        assert!(after.is_ok(), "{after:?}");
        assert_eq!(manager.expect(2, &claude_chat("chat-a"), pid), Err(1));
        manager.kill_all();
    }

    /// Runs only inside the program a close test below starts: it reports how it took its console's close event.
    #[cfg(windows)]
    #[test]
    fn close_test_program() {
        use std::os::windows::process::CommandExt;

        use windows_sys::Win32::System::Console::{CTRL_CLOSE_EVENT, SetConsoleCtrlHandler};

        static MARK: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        static STUBBORN: AtomicBool = AtomicBool::new(false);
        static SLOW: AtomicBool = AtomicBool::new(false);
        unsafe extern "system" fn on_close(event: u32) -> i32 {
            if event != CTRL_CLOSE_EVENT {
                return 0;
            }
            if STUBBORN.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_secs(60));
                return 1;
            }
            if SLOW.load(Ordering::SeqCst) {
                thread::sleep(SLOW_CLOSE);
            }
            if let Some(mark) = MARK.get() {
                let _ = std::fs::write(mark, "closed");
            }
            0
        }
        let Some(mode) = std::env::var_os(CLOSE_TEST) else {
            return;
        };
        STUBBORN.store(mode == "stubborn", Ordering::SeqCst);
        SLOW.store(mode == "slow", Ordering::SeqCst);
        if let Some(mark) = std::env::var_os(CLOSE_MARK) {
            let _ = MARK.set(PathBuf::from(mark));
        }
        // SAFETY: registers a handler that only touches statics.
        unsafe { SetConsoleCtrlHandler(Some(on_close), 1) };
        if mode != "graceful" {
            // Started with its own hidden console, like a chat's background shell, so the close never reaches it.
            let mut child = std::process::Command::new("cmd")
                .args(["/c", "ping -n 120 127.0.0.1 >nul"])
                .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
                .spawn()
                .unwrap();
            println!("child-pid={}", child.id());
            thread::spawn(move || child.wait());
        }
        println!("close-test-ready");
        thread::sleep(Duration::from_secs(120));
    }

    #[cfg(windows)]
    const CLOSE_TEST: &str = "CERBERUS_CLOSE_TEST";
    #[cfg(windows)]
    const CLOSE_MARK: &str = "CERBERUS_CLOSE_MARK";
    /// Longer than `HANG_UP_GRACE`, and shorter than the 5 s after which Windows itself ends a program.
    #[cfg(windows)]
    const SLOW_CLOSE: Duration = Duration::from_millis(3500);

    #[cfg(windows)]
    fn start_close_test(
        manager: &PtyManager,
        mode: &str,
        mark: &Path,
        owner: Option<Owner>,
    ) -> (SessionId, Receiver<Event>, String) {
        let exe = std::env::current_exe().unwrap();
        let env = vec![
            (CLOSE_TEST, OsString::from(mode)),
            (CLOSE_MARK, mark.as_os_str().to_owned()),
        ];
        let args = ["--exact", "pty::tests::close_test_program", "--nocapture"];
        let (id, rx) = start_as(manager, exe.to_str().unwrap(), &args, owner, env);
        let (text, exit) = collect(manager, id, &rx, |t| t.contains("close-test-ready"));
        assert!(
            exit.is_none() && text.contains("close-test-ready"),
            "output was {text:?}"
        );
        (id, rx, text)
    }

    #[cfg(windows)]
    fn child_in(text: &str) -> Option<u32> {
        let rest = text.split("child-pid=").nth(1)?;
        rest.split_whitespace().next()?.parse().ok()
    }

    /// Closes a shell tab whose program needs `SLOW_CLOSE` to shut down, with `during` once the close is under way.
    #[cfg(windows)]
    fn close_slowly(
        name: &str,
        before: impl FnOnce(&PtyManager, SessionId),
        during: impl FnOnce(&PtyManager, u32),
    ) -> (bool, Duration) {
        let manager = PtyManager::default();
        let mark =
            std::env::temp_dir().join(format!("cerberus-slow-{name}-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&mark);
        let owner = Owner {
            tab: 6,
            claude: false,
            chat: None,
            runs: Runs::Shell,
        };
        let (id, _rx, text) = start_close_test(&manager, "slow", &mark, Some(owner));
        let child = child_in(&text).expect("no child pid");
        let pid = manager.pid(id).unwrap();
        before(&manager, id);
        let closed = Instant::now();
        let waited = thread::scope(|scope| {
            let closing = scope.spawn(|| {
                manager.kill(id);
                closed.elapsed()
            });
            assert!(soon(|| !manager.is_open(id)));
            during(&manager, pid);
            closing.join().unwrap()
        });
        let left = [pid, child].map(crate::sessions::procs::is_running);
        if left[1] {
            let _ = std::process::Command::new("taskkill")
                .args(["/F", "/PID", &child.to_string()])
                .output();
        }
        assert_eq!(left, [false, false], "{name}: something outlived the close");
        let finished = std::fs::remove_file(&mark).is_ok();
        (finished, waited)
    }

    #[cfg(windows)]
    #[test]
    fn a_program_in_a_closed_shell_tab_shuts_down_in_its_own_time() {
        let (finished, waited) = close_slowly(
            "own-time",
            |_, _| {},
            |manager, pid| {
                manager.wait_closing();
                assert!(!crate::sessions::procs::is_running(pid));
            },
        );

        assert!(finished, "ended by force after {waited:?}");
        assert!(waited < SHELL_GRACE, "{waited:?}");
    }

    #[cfg(windows)]
    #[test]
    fn whatever_needs_a_closed_tabs_program_gone_ends_it_after_its_first_two_seconds() {
        type Way = fn(&PtyManager);
        let ways: [(&str, Way); 6] = [
            ("back", |manager| assert!(manager.close_tab(6))),
            ("restart", |manager| {
                let (id, _rx) = tab_shell(manager, 6, false);
                manager.kill(id);
            }),
            ("service-or-worktree", PtyManager::end_closing),
            ("reload", |manager| assert!(manager.open_now().close())),
            ("quit-or-update", PtyManager::kill_all),
            // A move or a resume waits by itself.
            ("move-or-resume", |manager| manager.needs_gone(6)),
        ];
        thread::scope(|scope| {
            for (name, way) in ways {
                scope.spawn(move || {
                    let (finished, waited) = close_slowly(
                        name,
                        |_, _| {},
                        |manager, pid| {
                            way(manager);
                            assert!(
                                name == "move-or-resume"
                                    || !crate::sessions::procs::is_running(pid),
                                "{name}: met the old program"
                            );
                        },
                    );
                    assert!(!finished, "{name}: waited {waited:?} for it");
                    assert!(waited >= HANG_UP_GRACE, "{name}: only {waited:?}");
                });
            }
        });
    }

    #[cfg(windows)]
    #[test]
    fn a_shell_tab_with_a_chat_in_it_closes_as_a_chats_tab_does() {
        let claude = close_slowly(
            "claude-typed",
            |manager, id| manager.runs(id, Some("chat-a")),
            |_, _| {},
        );
        let agy = close_slowly(
            "agy-typed",
            |manager, id| manager.agy_typed(id, true),
            |_, _| {},
        );

        assert!(!claude.0, "waited {:?}", claude.1);
        assert!(!agy.0, "waited {:?}", agy.1);
    }

    #[cfg(windows)]
    #[test]
    fn a_closed_tab_gives_its_program_the_close_event_first() {
        let manager = PtyManager::default();
        let mark = std::env::temp_dir().join(format!("cerberus-close-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&mark);
        let (id, _rx, _) = start_close_test(&manager, "graceful", &mark, None);
        let closed = Instant::now();

        manager.kill(id);

        let heard = std::fs::read_to_string(&mark).ok();
        let _ = std::fs::remove_file(&mark);
        assert_eq!(
            heard.as_deref(),
            Some("closed"),
            "the program never got its close event"
        );
        assert!(closed.elapsed() < HANG_UP_GRACE, "{:?}", closed.elapsed());
    }

    #[cfg(windows)]
    #[test]
    fn a_program_that_ignores_the_close_is_ended_with_everything_it_started() {
        let manager = PtyManager::default();
        let mark =
            std::env::temp_dir().join(format!("cerberus-stubborn-{}.txt", std::process::id()));
        let (id, _rx, text) = start_close_test(&manager, "stubborn", &mark, None);
        let child = child_in(&text).expect("no child pid");
        let pid = manager.pid(id).unwrap();
        let closed = Instant::now();

        manager.kill(id);
        let waited = closed.elapsed();
        let left = [pid, child].map(crate::sessions::procs::is_running);
        if left[1] {
            let _ = std::process::Command::new("taskkill")
                .args(["/F", "/PID", &child.to_string()])
                .output();
        }

        assert_eq!(
            left,
            [false, false],
            "the program or its child outlived the close"
        );
        assert!(
            waited >= HANG_UP_GRACE,
            "ended before its grace: {waited:?}"
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_starting_claude_is_never_ended_by_force() {
        let boot = HANG_UP_GRACE + Duration::from_secs(2);
        let manager = PtyManager {
            boot,
            ..PtyManager::default()
        };
        let mark =
            std::env::temp_dir().join(format!("cerberus-booting-{}.txt", std::process::id()));
        let exe = std::env::current_exe().unwrap();
        let env = vec![
            (CLOSE_TEST, OsString::from("stubborn")),
            (CLOSE_MARK, mark.as_os_str().to_owned()),
        ];
        let args = ["--exact", "pty::tests::close_test_program", "--nocapture"];
        let owner = Some(Owner {
            tab: 8,
            claude: true,
            chat: None,
            runs: Runs::Program,
        });
        let started = Instant::now();
        let (id, rx) = start_as(&manager, exe.to_str().unwrap(), &args, owner, env);
        let (text, _) = collect(&manager, id, &rx, |t| t.contains("close-test-ready"));
        let child = child_in(&text);

        manager.kill(id);
        let ended_after = started.elapsed();
        if let Some(child) = child {
            let _ = std::process::Command::new("taskkill")
                .args(["/F", "/PID", &child.to_string()])
                .output();
        }

        assert!(
            ended_after >= boot,
            "forced to end {ended_after:?} after its start"
        );
    }

    #[test]
    fn kill_ends_the_child() {
        let manager = PtyManager::default();
        let (id, rx) = shell(&manager);

        manager.kill(id);
        let (_, exit) = collect(&manager, id, &rx, |_| false);

        assert_eq!(exit.map(|e| e.by_itself), Some(false), "no killed exit");
        assert!(matches!(
            manager.write(id, b"x"),
            Err(PtyError::NoSession(_))
        ));
        manager.kill(id);
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_ignores_the_hangup_still_ends_after_close() {
        let manager = PtyManager::default();
        let (id, rx) = start(
            &manager,
            "/bin/sh",
            &[
                "-c",
                "trap '' HUP TERM; echo ready; while :; do sleep 1; done",
            ],
        );
        collect(&manager, id, &rx, |t| t.contains("ready"));
        let closed = Instant::now();

        manager.kill(id);
        let (_, exit) = collect(&manager, id, &rx, |_| false);

        assert!(exit.is_some(), "the program outlived its tab");
        assert!(
            closed.elapsed() < HANG_UP_GRACE + TERM_GRACE * 3,
            "{:?}",
            closed.elapsed()
        );
    }

    #[test]
    fn killing_one_session_leaves_the_others_running() {
        let manager = PtyManager::default();
        let (closed_id, closed) = shell(&manager);
        let (open_id, open) = shell(&manager);

        manager.kill(closed_id);
        let (_, exit) = collect(&manager, closed_id, &closed, |_| false);
        manager.write(open_id, STILL.0).unwrap();
        let (text, open_exit) = collect(&manager, open_id, &open, |t| t.contains(STILL.1));

        assert!(exit.is_some(), "no exit after kill");
        assert_eq!(open_exit, None, "the other session ended");
        assert!(text.contains(STILL.1), "output was {text:?}");
        manager.kill(open_id);
    }

    #[test]
    fn kill_all_ends_every_session() {
        let manager = PtyManager::default();
        let (first_id, first) = shell(&manager);
        let (second_id, second) = shell(&manager);

        manager.kill_all();

        for (id, rx) in [(first_id, &first), (second_id, &second)] {
            let exit = collect(&manager, id, rx, |_| false).1;
            assert_eq!(exit.map(|e| e.by_itself), Some(false));
        }
    }

    #[test]
    fn a_missing_program_is_an_error() {
        let manager = PtyManager::default();
        let request = SpawnRequest {
            program: "no-such-program-cerberus".to_owned(),
            args: Vec::new(),
            cwd: None,
            cols: 80,
            rows: 24,
            claude_config_dir: None,
            env: Vec::new(),
            dirs: Vec::new(),
            tab_env: Vec::new(),
            owner: None,
        };

        let result = manager.spawn(&request, |_| {}, |_| {}, || {});

        assert!(matches!(result, Err(PtyError::NotFound(_))));
    }

    #[test]
    fn a_missing_folder_is_an_error() {
        let manager = PtyManager::default();
        let request = SpawnRequest {
            program: SHELL.0.to_owned(),
            args: Vec::new(),
            cwd: Some(NO_FOLDER.to_owned()),
            cols: 80,
            rows: 24,
            claude_config_dir: None,
            env: Vec::new(),
            dirs: Vec::new(),
            tab_env: Vec::new(),
            owner: None,
        };

        let result = manager.spawn(&request, |_| {}, |_| {}, || {});

        assert!(matches!(result, Err(PtyError::NoSuchDir(_))));
    }

    fn shell_under(claude_config_dir: Option<&str>) -> CommandBuilder {
        command_for(&SpawnRequest {
            program: SHELL.0.to_owned(),
            args: Vec::new(),
            cwd: None,
            cols: 80,
            rows: 24,
            claude_config_dir: claude_config_dir.map(PathBuf::from),
            env: Vec::new(),
            dirs: Vec::new(),
            tab_env: Vec::new(),
            owner: None,
        })
        .unwrap()
    }

    #[test]
    fn a_tab_under_a_named_account_gets_its_config_dir() {
        let command = shell_under(Some(r"C:\Users\u\.claude-acc2"));

        assert_eq!(
            command.get_env("CLAUDE_CONFIG_DIR"),
            Some(std::ffi::OsStr::new(r"C:\Users\u\.claude-acc2"))
        );
    }

    #[test]
    fn a_tabs_own_variables_reach_the_program_under_cerberuss_own() {
        let var = |name: &str, value: &str| EnvVar {
            name: name.to_owned(),
            value: value.to_owned(),
        };
        let command = command_for(&SpawnRequest {
            program: SHELL.0.to_owned(),
            args: Vec::new(),
            cwd: None,
            cols: 80,
            rows: 24,
            claude_config_dir: Some(PathBuf::from("/data/acc")),
            env: Vec::new(),
            dirs: Vec::new(),
            // A managed name is refused when saved; this checks the order still protects it.
            tab_env: vec![var("API_URL", "http://localhost:9"), var("TERM", "dumb")],
            owner: None,
        })
        .unwrap();

        assert_eq!(
            command.get_env("API_URL"),
            Some(std::ffi::OsStr::new("http://localhost:9"))
        );
        assert_eq!(
            command.get_env("TERM"),
            Some(std::ffi::OsStr::new("xterm-256color"))
        );
        assert_eq!(
            command.get_env("CLAUDE_CONFIG_DIR"),
            Some(std::ffi::OsStr::new("/data/acc"))
        );
    }

    #[test]
    fn variables_the_core_adds_reach_the_program() {
        let command = command_for(&SpawnRequest {
            program: SHELL.0.to_owned(),
            args: Vec::new(),
            cwd: None,
            cols: 80,
            rows: 24,
            claude_config_dir: None,
            env: vec![("ZDOTDIR", OsString::from("/data/shell/zsh"))],
            dirs: Vec::new(),
            tab_env: Vec::new(),
            owner: None,
        })
        .unwrap();

        assert_eq!(
            command.get_env("ZDOTDIR"),
            Some(std::ffi::OsStr::new("/data/shell/zsh"))
        );
    }

    #[test]
    fn a_tab_under_the_default_account_has_no_config_dir() {
        assert_eq!(shell_under(None).get_env("CLAUDE_CONFIG_DIR"), None);
    }

    #[test]
    fn variables_from_a_parent_claude_session_are_removed() {
        let mut command = CommandBuilder::new("cmd");
        command.env_clear();
        for name in [
            "NO_COLOR",
            "CLAUDECODE",
            "CLAUDE_CODE_CHILD_SESSION",
            "CLAUDE_CODE_CHILD_NOTES_DIR",
            "claude_code_messaging_socket",
            "CLAUDE_PID",
            "AI_AGENT",
        ] {
            command.env(name, "1");
        }
        command.env("CLAUDE_CONFIG_DIR", r"C:\Users\u\.claude-acc2");
        command.env("CLAUDE_CODE_USE_BEDROCK", "1");

        strip_inherited_session_vars(&mut command);

        assert_eq!(
            env_names(&command),
            ["CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CONFIG_DIR"]
        );
    }

    #[test]
    fn no_color_stays_when_no_claude_session_set_it() {
        let mut command = CommandBuilder::new("cmd");
        command.env_clear();
        command.env("NO_COLOR", "1");

        strip_inherited_session_vars(&mut command);

        assert_eq!(env_names(&command), ["NO_COLOR"]);
    }

    // With no job object on Unix, this is what ends a tab's program when the app dies.
    #[cfg(unix)]
    #[test]
    fn closing_the_terminal_hangs_up_its_program() {
        let pair = native_pty_system().openpty(size(80, 24)).unwrap();
        let mut command = CommandBuilder::new("/bin/sh");
        // The trailing `true` keeps sh in charge, so the hangup reaches a shell and its child.
        command.args(["-c", "sleep 30; true"]);
        let mut child = pair.slave.spawn_command(command).unwrap();
        let pid = child.process_id();
        drop(pair);

        let deadline = Instant::now() + TIMEOUT;
        let mut ended = false;
        while !ended && Instant::now() < deadline {
            ended = child.try_wait().unwrap().is_some();
            std::thread::sleep(Duration::from_millis(20));
        }
        if !ended {
            let _ = child.kill();
        }

        assert!(ended, "pid {pid:?} outlived its terminal");
    }

    #[test]
    fn a_locale_is_added_only_when_none_is_set() {
        assert!(lacks_locale(|_| false));
        assert!(!lacks_locale(|name| name == "LANG"));
        assert!(!lacks_locale(|name| name == "LC_CTYPE"));
    }

    fn env_names(command: &CommandBuilder) -> Vec<String> {
        let mut names: Vec<_> = command
            .iter_full_env_as_str()
            .map(|(name, _)| name.to_ascii_uppercase())
            .collect();
        names.sort();
        names
    }
}
