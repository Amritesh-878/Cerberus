mod db;
mod env;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rusqlite::{Connection, ErrorCode};
use serde::{Deserialize, Serialize, Serializer};

use crate::accounts::AccountId;
use crate::programs::without_account;
use crate::saved::db::Db;
pub use crate::saved::env::{EnvEdit, EnvError, EnvVar};
use crate::services::folders::TabFolders;
use crate::sessions::{ChatId, Cli, is_session_id};

pub type TabId = u32;
pub type ProjectId = u32;

pub const FILE_NAME: &str = "tree.db";

// Saves wait for a quiet moment, but never longer than the cap, so a burst of changes is one write.
const QUIET: Duration = Duration::from_millis(300);
const MOST_DELAY: Duration = Duration::from_secs(2);
const RETRY: Duration = Duration::from_secs(2);
const MOST_DIRS: usize = 16;
const LONGEST_DIR: usize = 4096;

#[derive(Debug, thiserror::Error)]
pub enum TreeError {
    #[error("the saved tabs file could not be read or written: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("could not create the saved tabs folder: {0}")]
    Io(#[from] io::Error),
    #[error("the saved tabs file is version {0}, which this app does not know")]
    UnknownVersion(i64),
    #[error("the tab tree is not valid: {0}")]
    Invalid(String),
    #[error("saved tabs are unavailable: {0}")]
    Unavailable(String),
    #[error("another Cerberus window has the saved tabs open")]
    InUse,
}

impl TreeError {
    /// A file that is not a database, lacks a table or column, or holds a tree that breaks the rules; a newer or busy file is not corrupt.
    fn is_corrupt(&self) -> bool {
        match self {
            Self::Invalid(_) => true,
            Self::Db(e) => {
                // SQLite's plain error is about the SQL, which is fixed here, so the file's tables are not what its version says.
                let wrong_tables = e
                    .sqlite_error()
                    .is_some_and(|e| e.extended_code == rusqlite::ffi::SQLITE_ERROR);
                wrong_tables
                    || matches!(
                        e.sqlite_error_code(),
                        Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt)
                    )
            }
            _ => false,
        }
    }
}

impl Serialize for TreeError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedProject {
    pub id: ProjectId,
    pub name: String,
    pub folder: String,
    /// How Start a task opens a coder tab for this project; a webview from before it sends none.
    #[serde(default)]
    pub tasks: ProjectTasks,
}

/// Start a task's settings for one project, each unset until first chosen.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTasks {
    /// The folder of task files, chosen once per project.
    pub folder: Option<String>,
    /// The project's own task prompt; unset uses the default.
    pub prompt: Option<String>,
    /// The account the last task in this project opened on.
    pub account: Option<AccountId>,
    /// The program id the last task in this project opened on; unset means Claude Code.
    #[serde(default)]
    pub program: Option<String>,
    /// Worktrees whose PR merged are removed at start and hourly; off until the user turns it on.
    #[serde(default)]
    pub clean_merged: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedTab {
    pub id: TabId,
    pub project_id: ProjectId,
    pub parent_id: Option<TabId>,
    pub title: String,
    /// The program id from `list_programs`, so a moved install is found again on restore.
    pub program: String,
    pub cwd: Option<String>,
    pub account: Option<AccountId>,
    /// Folders beside `cwd` that a chat is started with, as `--add-dir`.
    #[serde(default)]
    pub dirs: Vec<String>,
    /// The task a coder tab opened by Start a task is doing, and where its handoff goes.
    #[serde(default)]
    pub handoff: Option<TabHandoff>,
}

/// A coder tab's task: its handoff file and how far it has got.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabHandoff {
    /// `TASK-026`, shown on the tab's row and in the message.
    pub task_id: String,
    pub file: String,
    /// Milliseconds since the epoch when the task opened; a file older than that is from an earlier run.
    pub since: u64,
    pub state: HandoffState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HandoffState {
    Working,
    Ready,
    Sent,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedTree {
    pub projects: Vec<SavedProject>,
    pub tabs: Vec<SavedTab>,
    pub next_id: u32,
}

impl SavedTree {
    fn validate(&self) -> Result<(), TreeError> {
        let invalid = |reason: String| Err(TreeError::Invalid(reason));
        let mut ids = HashSet::new();
        let projects: HashSet<_> = self.projects.iter().map(|p| p.id).collect();
        for project in &self.projects {
            if !ids.insert(project.id) {
                return invalid(format!("id {} is used twice", project.id));
            }
            if project.name.trim().is_empty() || project.folder.is_empty() {
                return invalid(format!("project {} has no name or folder", project.id));
            }
        }
        let tabs: HashMap<_, _> = self.tabs.iter().map(|t| (t.id, t)).collect();
        for tab in &self.tabs {
            if !ids.insert(tab.id) {
                return invalid(format!("id {} is used twice", tab.id));
            }
            if !projects.contains(&tab.project_id) {
                return invalid(format!("tab {} has no project", tab.id));
            }
            if tab.title.trim().is_empty() || tab.program.is_empty() {
                return invalid(format!("tab {} has no title or program", tab.id));
            }
            let odd_dir = |d: &String| {
                d.is_empty() || d.len() > LONGEST_DIR || d.chars().any(char::is_control)
            };
            if tab.dirs.len() > MOST_DIRS || tab.dirs.iter().any(odd_dir) {
                return invalid(format!(
                    "\"{}\" has more than {MOST_DIRS} extra folders, or one that cannot be used",
                    tab.title
                ));
            }
            if let Some(parent) = tab.parent_id {
                let fits = tabs.get(&parent).is_some_and(|p| {
                    p.id != tab.id && p.parent_id.is_none() && p.project_id == tab.project_id
                });
                if !fits {
                    return invalid(format!(
                        "tab {} sits under a tab that cannot hold it",
                        tab.id
                    ));
                }
            }
        }
        if ids.iter().any(|&id| id >= self.next_id) {
            return invalid("an id is not below the next id".to_owned());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Snapshot {
    tree: SavedTree,
    sessions: HashMap<TabId, ChatId>,
    /// Tabs whose chat ended by itself; they reopen as a shell until Resume chat.
    ended: HashSet<TabId>,
    /// Kept out of `SavedTree`, so variable values never travel to the webview.
    env: HashMap<TabId, Vec<EnvVar>>,
    /// Each just-kept typed chat's folder before and since, until the page sends the new one; never written.
    moved: HashMap<TabId, (Option<String>, Option<String>)>,
    /// What closed tabs had, while the page can bring them back; never written.
    closed: HashMap<TabId, ClosedTab>,
}

/// Why nothing of a closed tab was given to another; the closed one is still as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotBack {
    /// The new tab never got here, or its project is gone by now.
    NoTab,
    /// Nothing is saved this run.
    Off,
}

/// What a tab has that the page doesn't, its variables' values above all.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct ClosedTab {
    chat: Option<ChatId>,
    ended: bool,
    env: Vec<EnvVar>,
    /// Where its chat works, which the page may not have heard yet.
    cwd: Option<String>,
}

/// What came back with a closed tab, for the page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Back {
    pub ended: bool,
    pub typed: Option<TypedChat>,
}

/// A chat typed in a shell that closed before the page heard of it: the CLI and folder the tab is on now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TypedChat {
    pub cli: Cli,
    pub cwd: Option<String>,
}

impl Snapshot {
    /// Forgets what the tabs that `tree` lacks had, but for those in `closed`, which can still come back.
    fn close_tabs(&mut self, tree: &SavedTree, closed: &[TabId]) {
        let kept: HashSet<_> = tree.tabs.iter().map(|t| t.id).collect();
        for SavedTab { id: tab, cwd, .. } in &self.tree.tabs {
            let tab = *tab;
            if !kept.contains(&tab) && closed.contains(&tab) {
                let had = ClosedTab {
                    cwd: cwd.clone(),
                    chat: self.sessions.remove(&tab),
                    ended: self.ended.contains(&tab),
                    env: self.env.remove(&tab).unwrap_or_default(),
                };
                self.closed.insert(tab, had);
            }
        }
        self.closed.retain(|id, _| closed.contains(id));
        self.sessions.retain(|id, _| kept.contains(id));
        self.ended.retain(|id| kept.contains(id));
        self.env.retain(|id, _| kept.contains(id));
        self.moved.retain(|id, _| kept.contains(id));
    }

    /// Keeps a typed chat's folder over a save the page sent before it heard of the chat.
    fn keep_folders(&mut self) {
        for tab in &mut self.tree.tabs {
            match self.moved.get(&tab.id) {
                Some((before, since)) if tab.cwd == *before => tab.cwd.clone_from(since),
                _ => {
                    self.moved.remove(&tab.id);
                }
            }
        }
    }

    /// Gives a saved tab a chat typed in its shell, with the folder it works in when that is known.
    fn type_chat(&mut self, tab: TabId, chat: &ChatId, cwd: Option<String>) {
        if let Some(saved) = self.tree.tabs.iter_mut().find(|t| t.id == tab)
            && let Some(cwd) = cwd.filter(|cwd| saved.cwd.as_ref() != Some(cwd))
        {
            let before = saved.cwd.replace(cwd.clone());
            self.moved.insert(tab, (before, Some(cwd)));
        }
        self.sessions.insert(tab, chat.clone());
        self.ended.remove(&tab);
        self.follow_chats();
    }

    /// Puts each tab on the CLI its chat belongs to, or that chat could never be resumed from it.
    fn follow_chats(&mut self) {
        for tab in &mut self.tree.tabs {
            if let Some(chat) = self.sessions.get(&tab.id)
                && Cli::of_program(&tab.program) != Some(chat.cli)
            {
                chat.cli.name().clone_into(&mut tab.program);
            }
        }
    }
}

enum Message {
    Changed,
    Flush(Sender<()>),
}

/// Where the snapshot is written; a trait so a failing disk can be faked in tests.
trait Store: Send + 'static {
    fn write(&mut self, snapshot: &Snapshot) -> Result<(), TreeError>;
}

impl Store for Arc<Mutex<Db>> {
    fn write(&mut self, snapshot: &Snapshot) -> Result<(), TreeError> {
        lock(self).write(snapshot)
    }
}

/// The saved tree, and what to tell the user when an unreadable file was set aside to get it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Loaded {
    pub tree: SavedTree,
    pub notice: Option<String>,
    pub ended: Vec<TabId>,
}

struct Live {
    snapshot: Arc<Mutex<Snapshot>>,
    notice: Option<String>,
    saver: Mutex<Sender<Message>>,
    thread: Mutex<Option<JoinHandle<()>>>,
    /// Set once the app starts to quit; a chat that exits after that was closed with it, not ended.
    quitting: AtomicBool,
    cases: Mutex<Cases>,
    /// Found chats given to tabs whose start has not worked yet. Never written, since a tab only has a chat it has run.
    found: Mutex<HashMap<TabId, ChatId>>,
    on_disk: Arc<OnDisk>,
    on_chat: OnChat,
    /// Held while a chat is told, so the last one told is the one saved.
    telling: Mutex<()>,
    /// The one connection the file allows, shared with what else is kept in it.
    db: Option<Arc<Mutex<Db>>>,
}

/// Told every tab the file holds or that can still be brought back, each time the file is up to date.
type OnDisk = OnceLock<Box<dyn Fn(&HashSet<TabId>) + Send + Sync>>;

/// Told the chat a tab would resume, each time it is set or dropped.
type OnChat = OnceLock<Box<dyn Fn(TabId, Option<&ChatId>) + Send + Sync>>;

/// Each folder's spelling on disk, looked up once per folder text while a tab or project still uses it.
#[derive(Default)]
struct Cases(HashMap<String, (String, Instant)>);

// A folder renamed to another case on disk is picked up by the first save this long after its last look-up.
const RESPELL_AFTER: Duration = Duration::from_secs(10);

impl Cases {
    /// Puts every folder in the tree in the disk's case; only folder texts new or not looked up lately are read from the disk.
    fn respell(&mut self, tree: &mut SavedTree, now: Instant, look_up: impl Fn(&str) -> String) {
        let mut used: HashMap<String, (String, Instant)> = HashMap::new();
        let folders = tree
            .tabs
            .iter_mut()
            .filter_map(|t| t.cwd.as_mut())
            .chain(tree.projects.iter_mut().map(|p| &mut p.folder));
        for folder in folders {
            let known = used
                .get(folder.as_str())
                .or_else(|| self.0.get(folder.as_str()))
                .filter(|(_, at)| now.saturating_duration_since(*at) < RESPELL_AFTER)
                .cloned();
            let (real, at) = known.unwrap_or_else(|| (look_up(folder), now));
            // The answer is its own spelling too, for a webview that sends the folder back as saved.
            used.insert(real.clone(), (real.clone(), at));
            used.insert(std::mem::replace(folder, real.clone()), (real, at));
        }
        self.0 = used;
    }
}

#[derive(Clone)]
pub struct Saved(Arc<Result<Live, String>>);

// A panicked holder leaves the snapshot whole, so poisoning is not a reason to fail.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Saved {
    /// A newer or busy file leaves saving off, so it is never written over; a corrupt one is set aside.
    pub fn open(path: &Path, report: impl Fn(Option<&str>) + Send + 'static) -> Self {
        let load = || Db::open(path).and_then(|db| Ok((db.load()?, db)));
        let opened = match load() {
            Err(e) if e.is_corrupt() => {
                eprintln!("set aside an unreadable tabs file: {e}");
                set_aside(path).map_err(TreeError::from).and_then(|kept| {
                    let notice = format!(
                        "The saved tabs and checklists could not be read, so Cerberus started with none. The old file is kept as {kept}."
                    );
                    load().map(|(snapshot, db)| (snapshot, db, Some(notice)))
                })
            }
            other => other.map(|(snapshot, db)| (snapshot, db, None)),
        };
        Self(Arc::new(
            opened
                .map(|(snapshot, db, notice)| {
                    let db = Arc::new(Mutex::new(db));
                    let mut live = Self::start(snapshot, Arc::clone(&db), notice, report);
                    live.db = Some(db);
                    live
                })
                .map_err(|e| e.to_string()),
        ))
    }

    fn start(
        snapshot: Snapshot,
        store: impl Store,
        notice: Option<String>,
        report: impl Fn(Option<&str>) + Send + 'static,
    ) -> Live {
        let snapshot = Arc::new(Mutex::new(snapshot));
        let (tx, rx) = mpsc::channel();
        let shared = Arc::clone(&snapshot);
        let written = lock(&snapshot).clone();
        let on_disk = Arc::<OnDisk>::default();
        let told = Arc::clone(&on_disk);
        let thread = thread::spawn(move || save_loop(store, &shared, written, &rx, report, &told));
        Live {
            snapshot,
            notice,
            saver: Mutex::new(tx),
            thread: Mutex::new(Some(thread)),
            quitting: AtomicBool::new(false),
            cases: Mutex::default(),
            found: Mutex::default(),
            on_disk,
            on_chat: OnChat::new(),
            telling: Mutex::default(),
            db: None,
        }
    }

    fn live(&self) -> Result<&Live, TreeError> {
        self.0
            .as_ref()
            .as_ref()
            .map_err(|e| TreeError::Unavailable(e.clone()))
    }

    /// For what goes with a tab: a tab is gone for good only once the file says so. Set once.
    pub fn when_on_disk(&self, hear: impl Fn(&HashSet<TabId>) + Send + Sync + 'static) {
        if let Ok(live) = self.live() {
            let _ = live.on_disk.set(Box::new(hear));
        }
    }

    /// For what else is kept in the file; what `work` commits is on disk when this returns.
    pub fn in_db<T>(
        &self,
        work: impl FnOnce(&mut Connection) -> rusqlite::Result<T>,
    ) -> Result<T, TreeError> {
        let db = self.live()?.db.as_ref();
        let db = db.ok_or_else(|| TreeError::Unavailable("no file".to_owned()))?;
        Ok(work(lock(db).connection_mut())?)
    }

    /// For what goes with a chat. Set once, and called with no lock held.
    pub fn when_chat_saved(&self, hear: impl Fn(TabId, Option<&ChatId>) + Send + Sync + 'static) {
        if let Ok(live) = self.live() {
            let _ = live.on_chat.set(Box::new(hear));
        }
    }

    pub fn load(&self) -> Result<Loaded, TreeError> {
        let live = self.live()?;
        let snapshot = lock(&live.snapshot);
        let mut ended: Vec<_> = snapshot.ended.iter().copied().collect();
        ended.sort_unstable();
        Ok(Loaded {
            tree: snapshot.tree.clone(),
            notice: live.notice.clone(),
            ended,
        })
    }

    #[cfg(test)]
    pub fn save(&self, tree: SavedTree) -> Result<(), TreeError> {
        self.save_keeping(tree, &[])
    }

    /// `closed`: the closed tabs that the page can still bring back.
    pub fn save_keeping(&self, mut tree: SavedTree, closed: &[TabId]) -> Result<(), TreeError> {
        tree.validate()?;
        let live = self.live()?;
        // Kept in the disk's own case, so a chat's project folder name matches the tab's folder.
        lock(&live.cases).respell(&mut tree, Instant::now(), crate::sessions::on_disk_case);
        {
            let mut snapshot = lock(&live.snapshot);
            snapshot.close_tabs(&tree, closed);
            lock(&live.found)
                .retain(|id, _| closed.contains(id) || tree.tabs.iter().any(|t| t.id == *id));
            snapshot.tree = tree;
            // The page can still send a tab as it was before the chat typed in its shell was saved.
            snapshot.keep_folders();
            snapshot.follow_chats();
        }
        live.changed();
        Ok(())
    }

    /// Follows a tab onto a new chat, as after `/clear`; ids that could not be a session are ignored.
    pub fn set_session(&self, tab: TabId, cli: Cli, session: &str) {
        let Ok(live) = self.live() else { return };
        if !is_session_id(session) {
            return;
        }
        let chat = ChatId::new(cli, session);
        let changed = {
            let mut snapshot = lock(&live.snapshot);
            // The last look at a chat can come after its tab closed, and the tab may still come back.
            if let Some(closed) = snapshot.closed.get_mut(&tab) {
                closed.chat = Some(chat.clone());
            }
            snapshot.tree.tabs.iter().any(|t| t.id == tab)
                && snapshot.sessions.insert(tab, chat.clone()).as_ref() != Some(&chat)
        };
        // Told when nothing changed too: a tab can come back to its saved chat from one that had no message.
        live.tell_chat(tab, Some(&chat));
        if changed {
            live.changed();
        }
    }

    /// Gives a tab that has not started a found chat to resume, which it loses again if that start fails.
    pub fn give_found(&self, tab: TabId, cli: Cli, session: &str) {
        self.set_session(tab, cli, session);
        if let (Ok(live), true) = (self.live(), is_session_id(session)) {
            lock(&live.found).insert(tab, ChatId::new(cli, session));
        }
    }

    /// The found chat the tab was opened for, until a start of it has worked.
    pub fn found_for(&self, tab: TabId) -> Option<ChatId> {
        lock(&self.live().ok()?.found).get(&tab).cloned()
    }

    /// After a start: one that worked makes its found chat the tab's for good, and a failed one leaves it free for another tab.
    pub fn found_tried(&self, tab: TabId, started: bool) {
        let Ok(live) = self.live() else { return };
        if started {
            lock(&live.found).remove(&tab);
        } else if let Some(chat) = self.found_for(tab) {
            self.forget_chat(tab, &chat);
        }
    }

    /// Makes a chat typed in the tab's shell the tab's own: its program, folder and id at once, so no write holds only half of it.
    pub fn keep_typed(&self, tab: TabId, chat: ChatId, cwd: Option<&str>) {
        let Ok(live) = self.live() else { return };
        if !is_session_id(&chat.id) {
            return;
        }
        let cwd = cwd.map(crate::sessions::on_disk_case);
        {
            let mut snapshot = lock(&live.snapshot);
            // The last look at the shell can come after its tab closed, and the tab may still come back.
            if let Some(closed) = snapshot.closed.get_mut(&tab) {
                closed.chat = Some(chat.clone());
                closed.ended = false;
                closed.cwd = cwd.or(closed.cwd.take());
            } else if snapshot.tree.tabs.iter().any(|t| t.id == tab) {
                snapshot.type_chat(tab, &chat, cwd);
            } else {
                return;
            }
        }
        live.tell_chat(tab, Some(&chat));
        live.changed();
    }

    /// Starts the tab's next run on a new chat; the old one stays on disk, where Find chat still lists it.
    pub fn forget_session(&self, tab: TabId) {
        let Ok(live) = self.live() else { return };
        lock(&live.found).remove(&tab);
        let changed = {
            let mut snapshot = lock(&live.snapshot);
            let dropped = snapshot.sessions.remove(&tab).is_some();
            snapshot.ended.remove(&tab) || dropped
        };
        live.tell_chat(tab, None);
        if changed {
            live.changed();
        }
    }

    /// Unlinks the tab from `chat` only while it is still saved on it, so a newer chat saved meanwhile stays.
    pub fn forget_chat(&self, tab: TabId, chat: &ChatId) {
        let Ok(live) = self.live() else { return };
        let dropped = {
            let mut snapshot = lock(&live.snapshot);
            let on_it = snapshot.sessions.get(&tab) == Some(chat);
            if on_it {
                snapshot.sessions.remove(&tab);
                snapshot.ended.remove(&tab);
            }
            on_it
        };
        if dropped {
            live.tell_chat(tab, None);
            live.changed();
        }
    }

    /// Marks or clears a tab's chat as ended; a tab that is not saved is ignored.
    /// Whether the tab is saved, so the flag is kept; a setup tab or a store with saving off keeps nothing.
    pub fn set_ended(&self, tab: TabId, ended: bool) -> bool {
        let Ok(live) = self.live() else { return false };
        // Quitting closes every chat, and none of those closes may turn its tab into a shell.
        if ended && live.quitting.load(Ordering::SeqCst) {
            return false;
        }
        let (known, changed) = {
            let mut snapshot = lock(&live.snapshot);
            let known = snapshot.tree.tabs.iter().any(|t| t.id == tab);
            let changed = known
                && if ended {
                    snapshot.ended.insert(tab)
                } else {
                    snapshot.ended.remove(&tab)
                };
            (known, changed)
        };
        if changed {
            live.changed();
        }
        known
    }

    /// Saves the folder the user moved the tab to at once, whatever a typed chat had made it.
    pub fn folder_chosen(&self, tab: TabId, folder: &str) {
        let Ok(live) = self.live() else { return };
        let folder = crate::sessions::on_disk_case(folder);
        {
            let mut snapshot = lock(&live.snapshot);
            snapshot.moved.remove(&tab);
            if let Some(saved) = snapshot.tree.tabs.iter_mut().find(|t| t.id == tab) {
                saved.cwd = Some(folder);
            }
        }
        live.changed();
    }

    /// Clears the ended mark when the tab has a chat of its own program to resume; without one it stays a shell rather than start a new chat.
    pub fn resume(&self, tab: TabId) -> bool {
        let has_chat = self
            .tab(tab)
            .and_then(|t| self.session_of(tab, Cli::of_program(&t.program)?))
            .is_some();
        if !has_chat {
            return false;
        }
        self.set_ended(tab, false);
        true
    }

    pub fn is_ended(&self, tab: TabId) -> bool {
        self.live()
            .is_ok_and(|live| lock(&live.snapshot).ended.contains(&tab))
    }

    pub fn tab(&self, tab: TabId) -> Option<SavedTab> {
        let live = self.live().ok()?;
        let snapshot = lock(&live.snapshot);
        snapshot.tree.tabs.iter().find(|t| t.id == tab).cloned()
    }

    /// Where a tab's chat works: its folder, its project's and the ones added to it.
    pub fn folders(&self, tab: TabId) -> Option<TabFolders> {
        let live = self.live().ok()?;
        let snapshot = lock(&live.snapshot);
        let tree = &snapshot.tree;
        let tab = tree.tabs.iter().find(|t| t.id == tab)?;
        let project = tree.projects.iter().find(|p| p.id == tab.project_id);
        Some(TabFolders {
            own: tab.cwd.as_ref().map(PathBuf::from),
            others: project
                .map(|p| &p.folder)
                .into_iter()
                .chain(&tab.dirs)
                .map(PathBuf::from)
                .collect(),
        })
    }

    /// Every tab's folder and every project's, tabs first.
    pub fn all_folders(&self) -> Vec<String> {
        let Ok(live) = self.live() else {
            return Vec::new();
        };
        let snapshot = lock(&live.snapshot);
        let tree = &snapshot.tree;
        let tabs = tree.tabs.iter().filter_map(|t| t.cwd.clone());
        tabs.chain(tree.projects.iter().map(|p| p.folder.clone()))
            .collect()
    }

    /// The saved tabs on an account, as "project / tab", so removing it can name them.
    pub fn tabs_on(&self, account: AccountId) -> Vec<String> {
        let Ok(live) = self.live() else {
            return Vec::new();
        };
        let snapshot = lock(&live.snapshot);
        let tree = &snapshot.tree;
        tree.tabs
            .iter()
            .filter(|t| t.account == Some(account))
            .map(|t| place_in(tree, t, &t.title))
            .collect()
    }

    /// The first account id above every one a saved tab names, so a new account never takes over an old one's tabs.
    pub fn free_account(&self) -> AccountId {
        self.live().map_or(0, |live| {
            let snapshot = lock(&live.snapshot);
            let named = snapshot.tree.tabs.iter().filter_map(|t| t.account);
            named.max().map_or(0, |id| id.saturating_add(1))
        })
    }

    /// Where a saved tab is and what it runs, so a message between tabs can name it.
    pub fn place(&self, tab: TabId) -> Option<Place> {
        let live = self.live().ok()?;
        let snapshot = lock(&live.snapshot);
        let tree = &snapshot.tree;
        let found = tree.tabs.iter().find(|t| t.id == tab)?;
        let task = found.handoff.as_ref().map(|h| h.task_id.as_str());
        Some(Place {
            account: found.account,
            program: found.program.clone(),
            named: place_in(tree, found, &found.title),
            unnamed: place_in(tree, found, without_account(&found.title, task)),
        })
    }

    /// The tab's variable names, for the dialog; values stay in the core.
    pub fn env_names(&self, tab: TabId) -> Vec<String> {
        self.env_of(tab).into_iter().map(|v| v.name).collect()
    }

    pub fn env_of(&self, tab: TabId) -> Vec<EnvVar> {
        let Ok(live) = self.live() else {
            return Vec::new();
        };
        lock(&live.snapshot)
            .env
            .get(&tab)
            .cloned()
            .unwrap_or_default()
    }

    /// Applies the dialog's edits all or none, and returns the names now set.
    pub fn set_env(&self, tab: TabId, edits: Vec<EnvEdit>) -> Result<Vec<String>, EnvError> {
        let live = self.live().map_err(|_| EnvError::NoTab)?;
        let names = {
            let mut snapshot = lock(&live.snapshot);
            if !snapshot.tree.tabs.iter().any(|t| t.id == tab) {
                return Err(EnvError::NoTab);
            }
            let current = snapshot.env.get(&tab).map_or(&[][..], Vec::as_slice);
            let vars = env::edited(current, edits)?;
            let names = vars.iter().map(|v| v.name.clone()).collect();
            if vars.is_empty() {
                snapshot.env.remove(&tab);
            } else {
                snapshot.env.insert(tab, vars);
            }
            names
        };
        live.changed();
        Ok(names)
    }

    /// The tab's saved chat, when it belongs to `cli`.
    pub fn session_of(&self, tab: TabId, cli: Cli) -> Option<String> {
        let live = self.live().ok()?;
        let snapshot = lock(&live.snapshot);
        let chat = snapshot.sessions.get(&tab).filter(|c| c.cli == cli)?;
        Some(chat.id.clone())
    }

    pub fn closed_chat(&self, tab: TabId) -> Option<ChatId> {
        let live = self.live().ok()?;
        lock(&live.snapshot).closed.get(&tab)?.chat.clone()
    }

    /// Gives `tab` what the closed one had, or keeps it for `tab` if that is closed by now too.
    pub fn bring_back(&self, closed: TabId, tab: TabId) -> Result<Back, NotBack> {
        let live = self.live().map_err(|_| NotBack::Off)?;
        let (chat, back) = {
            let mut snapshot = lock(&live.snapshot);
            let again = snapshot.closed.contains_key(&tab);
            if !again && !snapshot.tree.tabs.iter().any(|t| t.id == tab) {
                return Err(NotBack::NoTab);
            }
            let had = snapshot.closed.remove(&closed).unwrap_or_default();
            let mut found = lock(&live.found);
            if let Some(chat) = found.remove(&closed) {
                found.insert(tab, chat);
            }
            drop(found);
            if again {
                snapshot.closed.insert(tab, had);
                return Ok(Back::default());
            }
            let mut typed = None;
            if let Some(chat) = &had.chat {
                let place = |s: &Snapshot| {
                    let tab = s.tree.tabs.iter().find(|t| t.id == tab)?;
                    Some((Cli::of_program(&tab.program), tab.cwd.clone()))
                };
                let as_sent = place(&snapshot);
                snapshot.type_chat(tab, chat, had.cwd);
                let now = place(&snapshot);
                typed = now.filter(|now| as_sent.as_ref() != Some(now));
            }
            if had.ended {
                snapshot.ended.insert(tab);
            }
            if !had.env.is_empty() {
                snapshot.env.insert(tab, had.env);
            }
            let typed = typed.and_then(|(cli, cwd)| Some(TypedChat { cli: cli?, cwd }));
            let ended = had.ended;
            (had.chat, Back { ended, typed })
        };
        if chat.is_some() {
            live.tell_chat(tab, chat.as_ref());
        }
        live.changed();
        Ok(back)
    }

    /// Which tab has each of `cli`'s saved chats, so Find a chat can switch to it instead of opening it twice.
    pub fn open_sessions(&self, cli: Cli) -> HashMap<String, TabId> {
        let Ok(live) = self.live() else {
            return HashMap::new();
        };
        let snapshot = lock(&live.snapshot);
        snapshot
            .sessions
            .iter()
            .filter(|(tab, chat)| {
                chat.cli == cli && snapshot.tree.tabs.iter().any(|t| t.id == **tab)
            })
            .map(|(tab, chat)| (chat.id.clone(), *tab))
            .collect()
    }

    /// From here on no chat is marked ended, so the chats the quit closes reopen as they were.
    pub fn quit(&self) {
        if let Ok(live) = self.live() {
            live.quitting.store(true, Ordering::SeqCst);
        }
    }

    /// The quit was called off, as a cancelled shutdown is, so a chat that ends from here on is saved as ended again.
    // Only Windows tells the app that a shutdown was called off.
    #[cfg(any(windows, test))]
    pub fn stay(&self) {
        if let Ok(live) = self.live() {
            live.quitting.store(false, Ordering::SeqCst);
        }
    }

    pub fn flush(&self) {
        let Ok(live) = self.live() else { return };
        let (tx, rx) = mpsc::channel();
        if lock(&live.saver).send(Message::Flush(tx)).is_ok() {
            let _ = rx.recv_timeout(Duration::from_secs(5));
        }
    }
}

impl Live {
    fn changed(&self) {
        // Fails only once the saver thread is gone, and then nothing is left to tell.
        let _ = lock(&self.saver).send(Message::Changed);
    }

    /// `chat` counts only for a tab that is gone; for another, what is saved by now is told.
    fn tell_chat(&self, tab: TabId, chat: Option<&ChatId>) {
        let Some(hear) = self.on_chat.get() else {
            return;
        };
        let _telling = lock(&self.telling);
        let now = {
            let snapshot = lock(&self.snapshot);
            if snapshot.tree.tabs.iter().any(|t| t.id == tab) {
                snapshot.sessions.get(&tab).cloned()
            } else {
                chat.cloned()
            }
        };
        hear(tab, now.as_ref());
    }
}

// Ends the writer and waits for it, so the file and its lock are free once this is dropped.
impl Drop for Live {
    fn drop(&mut self) {
        drop(std::mem::replace(
            &mut *lock(&self.saver),
            mpsc::channel().0,
        ));
        // The writer itself can hold the last handle while it tells what goes with a tab, and can't wait for itself.
        if let Some(thread) = lock(&self.thread).take()
            && thread.thread().id() != thread::current().id()
        {
            let _ = thread.join();
        }
    }
}

/// How a tab is named in messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub account: Option<AccountId>,
    pub program: String,
    /// "project / tab".
    pub named: String,
    /// The same without the account that a tab's default name ends in.
    pub unnamed: String,
}

fn place_in(tree: &SavedTree, tab: &SavedTab, title: &str) -> String {
    let project = tree
        .projects
        .iter()
        .find(|p| p.id == tab.project_id)
        .map_or("", |p| p.name.as_str());
    format!("{project} / {title}")
}

/// The tree as last written, read without waiting for a running app's lock.
pub fn read_unlocked(path: &Path) -> Result<SavedTree, TreeError> {
    let mut tries = 3;
    loop {
        match Db::read_unlocked(path) {
            // A read can land mid-write, since it takes no lock, so a failure is tried again.
            Err(TreeError::Db(_) | TreeError::Invalid(_)) if tries > 1 => {
                tries -= 1;
                thread::sleep(Duration::from_millis(50));
            }
            other => return other,
        }
    }
}

/// Renames the file, and its journal, to the first free `.bad`, `.bad2`, ... name and returns that name.
pub fn set_aside(path: &Path) -> io::Result<String> {
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    let name = |n: u32| -> PathBuf {
        let suffix = if n == 1 {
            "bad".to_owned()
        } else {
            format!("bad{n}")
        };
        path.with_extension(format!("{extension}.{suffix}"))
    };
    let kept = (1..1000)
        .map(name)
        .find(|candidate| !candidate.exists())
        .ok_or_else(|| io::Error::other("no free name to set the file aside"))?;
    fs::rename(path, &kept)?;
    let mut journal = path.as_os_str().to_owned();
    journal.push("-journal");
    let mut kept_journal = kept.as_os_str().to_owned();
    kept_journal.push("-journal");
    match fs::rename(&journal, &kept_journal) {
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    Ok(kept
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned()))
}

fn settle(rx: &Receiver<Message>, waiting: &mut Vec<Sender<()>>) {
    let deadline = Instant::now() + MOST_DELAY;
    loop {
        let wait = QUIET.min(deadline.saturating_duration_since(Instant::now()));
        match rx.recv_timeout(wait) {
            Ok(Message::Changed) => {}
            Ok(Message::Flush(reply)) => {
                waiting.push(reply);
                return;
            }
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn save_loop(
    mut store: impl Store,
    snapshot: &Mutex<Snapshot>,
    mut written: Snapshot,
    rx: &Receiver<Message>,
    report: impl Fn(Option<&str>),
    on_disk: &OnDisk,
) {
    let mut failure: Option<String> = None;
    loop {
        let next = if failure.is_some() {
            rx.recv_timeout(RETRY)
        } else {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        let mut waiting = Vec::new();
        match next {
            Ok(Message::Flush(reply)) => waiting.push(reply),
            Ok(Message::Changed) => settle(rx, &mut waiting),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let current = lock(snapshot).clone();
        // A tree changed back to what is on disk needs no write, and any earlier failure is over.
        let outcome = if current == written {
            None
        } else {
            match store.write(&current) {
                Ok(()) => {
                    written = current;
                    None
                }
                Err(e) => {
                    eprintln!("could not save tabs, retrying: {e}");
                    Some(e.to_string())
                }
            }
        };
        if outcome != failure {
            report(outcome.as_deref());
            failure = outcome;
        }
        if failure.is_none()
            && let Some(hear) = on_disk.get()
        {
            let saved = written.tree.tabs.iter().map(|t| t.id);
            hear(&saved.chain(written.closed.keys().copied()).collect());
        }
        for reply in waiting {
            let _ = reply.send(());
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::accounts::testdir::TestDir;

    pub const SESSION: &str = "0f6c3a52-7d1e-4b8a-9c2f-5e4d3b2a1f00";
    pub const OTHER_SESSION: &str = "a1b2c3d4-0000-4000-8000-000000000001";

    pub fn project(id: ProjectId, name: &str) -> SavedProject {
        SavedProject {
            id,
            name: name.to_owned(),
            folder: format!(r"C:\work\{name}"),
            tasks: Default::default(),
        }
    }

    pub fn tab(
        id: TabId,
        project_id: ProjectId,
        parent_id: Option<TabId>,
        program: &str,
    ) -> SavedTab {
        SavedTab {
            id,
            project_id,
            parent_id,
            title: format!("tab {id}"),
            program: program.to_owned(),
            cwd: Some(r"C:\work\app".to_owned()),
            account: Some(2),
            dirs: Vec::new(),
            handoff: None,
        }
    }

    /// Two projects, five tabs: three Claude, two shells, one a sub-tab.
    pub fn two_projects() -> SavedTree {
        SavedTree {
            projects: vec![project(1, "app"), project(2, "site")],
            tabs: vec![
                tab(3, 1, None, "claude"),
                tab(4, 1, Some(3), "claude"),
                tab(5, 1, None, "powershell"),
                tab(6, 2, None, "claude"),
                tab(7, 2, None, "git-bash"),
            ],
            next_id: 8,
        }
    }

    #[test]
    fn the_tabs_on_an_account_are_named_with_their_project() {
        let dir = TestDir::new();
        let saved = Saved::open(&dir.path().join("tree.db"), |_| {});
        let mut tree = two_projects();
        for tab in &mut tree.tabs {
            if tab.id == 4 || tab.id == 7 {
                tab.account = Some(5);
            }
        }
        saved.save(tree).unwrap();

        assert_eq!(saved.tabs_on(5), ["app / tab 4", "site / tab 7"]);
        assert!(saved.tabs_on(9).is_empty());
        let place = saved.place(7).unwrap();
        assert_eq!(
            (place.account, place.named.as_str(), place.program.as_str()),
            (Some(5), "site / tab 7", "git-bash")
        );
        assert_eq!(saved.place(99), None);
    }

    #[test]
    fn a_tab_is_named_without_its_account_but_with_its_task() {
        let dir = TestDir::new();
        let saved = Saved::open(&dir.path().join("tree.db"), |_| {});
        let mut tree = two_projects();
        "TASK-025 \u{b7} Prices".clone_into(&mut tree.tabs[0].title);
        tree.tabs[0].handoff = Some(TabHandoff {
            task_id: "TASK-025".to_owned(),
            file: "task-025.md".to_owned(),
            since: 1,
            state: HandoffState::Working,
        });
        "ash \u{b7} Before".clone_into(&mut tree.tabs[1].title);
        saved.save(tree).unwrap();

        let unnamed = |tab| saved.place(tab).unwrap().unnamed;
        assert_eq!(unnamed(3), "app / TASK-025 \u{b7} Prices");
        assert_eq!(unnamed(4), "app / ash");
    }

    #[test]
    fn a_save_looks_up_only_the_folders_the_last_save_had_not() {
        let mut cases = Cases::default();
        let asked = std::cell::RefCell::new(Vec::new());
        let look_up = |folder: &str| {
            asked.borrow_mut().push(folder.to_owned());
            folder.to_uppercase()
        };
        let mut tree = two_projects();
        let now = Instant::now();

        cases.respell(&mut tree.clone(), now, look_up);
        assert_eq!(asked.borrow().len(), 2, "one look-up per folder text");
        asked.borrow_mut().clear();
        cases.respell(&mut tree, now, look_up);
        assert!(asked.borrow().is_empty());
        assert_eq!(tree.tabs[0].cwd.as_deref(), Some(r"C:\WORK\APP"));
        assert_eq!(tree.projects[1].folder, r"C:\WORK\SITE");

        tree.tabs[0].cwd = Some(r"C:\work\other".to_owned());
        cases.respell(&mut tree, now, look_up);
        assert_eq!(*asked.borrow(), [r"C:\work\other"]);
    }

    #[test]
    fn a_folder_is_looked_up_again_a_while_after_its_last_look_up() {
        let mut cases = Cases::default();
        let asked = std::cell::Cell::new(0);
        let look_up = |folder: &str| {
            asked.set(asked.get() + 1);
            folder.to_owned()
        };
        let mut tree = SavedTree {
            projects: vec![project(1, "app")],
            tabs: Vec::new(),
            next_id: 2,
        };
        let start = Instant::now();

        cases.respell(&mut tree, start, look_up);
        cases.respell(&mut tree, start + RESPELL_AFTER / 2, look_up);
        assert_eq!(asked.get(), 1);
        cases.respell(&mut tree, start + RESPELL_AFTER, look_up);
        assert_eq!(asked.get(), 2, "a rename to another case on disk is seen");
    }

    #[test]
    fn a_chat_is_found_only_as_its_own_clis() {
        let dir = TestDir::new();
        let saved = Saved::open(&dir.path().join("tree.db"), |_| {});
        saved.save(two_projects()).unwrap();
        saved.keep_typed(5, ChatId::new(Cli::Agy, SESSION), None);
        saved.set_session(6, Cli::Claude, OTHER_SESSION);

        assert_eq!(saved.session_of(5, Cli::Agy).as_deref(), Some(SESSION));
        assert_eq!(saved.session_of(5, Cli::Claude), None);
        let open = |cli| saved.open_sessions(cli);
        assert_eq!(open(Cli::Agy), HashMap::from([(SESSION.to_owned(), 5)]));
        assert_eq!(
            open(Cli::Claude),
            HashMap::from([(OTHER_SESSION.to_owned(), 6)])
        );
        saved.set_ended(5, true);
        assert!(saved.resume(5), "an ended Antigravity chat resumes too");
        assert!(!saved.is_ended(5));
    }

    #[test]
    fn saves_reach_the_file_and_a_restart_reads_them_back() {
        let dir = TestDir::new();
        let path = dir.path().join("tree.db");
        let saved = Saved::open(&path, |_| {});

        saved.save(two_projects()).unwrap();
        saved.set_session(6, Cli::Claude, SESSION);
        saved.flush();
        drop(saved);
        let restarted = Saved::open(&path, |_| {});

        assert_eq!(
            restarted.load().unwrap(),
            Loaded {
                tree: two_projects(),
                notice: None,
                ended: Vec::new(),
            }
        );
        assert_eq!(
            restarted.session_of(6, Cli::Claude).as_deref(),
            Some(SESSION)
        );
        assert_eq!(restarted.session_of(3, Cli::Claude), None);
    }

    #[test]
    fn a_tabs_variables_survive_a_restart_and_leave_with_the_tab() {
        let dir = TestDir::new();
        let path = dir.path().join("tree.db");
        let saved = Saved::open(&path, |_| {});
        saved.save(two_projects()).unwrap();
        let set = |name: &str, value: &str| EnvEdit {
            name: name.to_owned(),
            value: Some(value.to_owned()),
        };

        assert_eq!(
            saved.set_env(6, vec![set("API_URL", "http://localhost:9")]),
            Ok(vec!["API_URL".to_owned()])
        );
        assert_eq!(saved.set_env(99, vec![set("A", "1")]), Err(EnvError::NoTab));
        assert!(matches!(
            saved.set_env(6, vec![set("B", "2"), set("CLAUDE_CONFIG_DIR", "x")]),
            Err(EnvError::Managed(_))
        ));
        saved.flush();
        drop(saved);
        let restarted = Saved::open(&path, |_| {});

        assert_eq!(restarted.env_names(6), ["API_URL"]);
        assert_eq!(restarted.env_of(6)[0].value, "http://localhost:9");
        assert!(
            !serde_json::to_string(&restarted.load().unwrap())
                .unwrap()
                .contains("localhost:9"),
            "a value reached what the webview loads"
        );
        let mut without = two_projects();
        without.tabs.retain(|t| t.id != 6);
        restarted.save(without).unwrap();
        assert!(restarted.env_of(6).is_empty());
    }

    #[test]
    fn an_ended_chat_stays_ended_across_a_restart_until_cleared() {
        let dir = TestDir::new();
        let path = dir.path().join("tree.db");
        let saved = Saved::open(&path, |_| {});
        saved.save(two_projects()).unwrap();

        assert!(saved.set_ended(3, true));
        assert!(!saved.set_ended(99, true));
        saved.flush();
        drop(saved);
        let restarted = Saved::open(&path, |_| {});

        assert!(restarted.is_ended(3));
        assert_eq!(restarted.load().unwrap().ended, [3]);
        restarted.set_ended(3, false);
        assert!(!restarted.is_ended(3));
    }

    #[test]
    fn resume_needs_a_saved_chat() {
        let dir = TestDir::new();
        let saved = Saved::open(&dir.path().join("tree.db"), |_| {});
        saved.save(two_projects()).unwrap();
        saved.set_ended(3, true);
        saved.set_ended(6, true);
        saved.set_session(6, Cli::Claude, SESSION);

        assert!(!saved.resume(3));
        assert!(saved.is_ended(3));
        assert!(saved.resume(6));
        assert!(!saved.is_ended(6));
    }

    #[test]
    fn a_chat_of_another_program_is_not_resumed() {
        let dir = TestDir::new();
        let saved = Saved::open(&dir.path().join("tree.db"), |_| {});
        saved.save(two_projects()).unwrap();
        saved.set_ended(6, true);
        // As in a file written by a build that saved the program without its chat.
        saved.set_session(6, Cli::Agy, SESSION);

        assert!(!saved.resume(6));
        assert!(saved.is_ended(6));
    }

    #[test]
    fn a_typed_chat_takes_the_tab_with_its_program_folder_and_id_at_once() {
        for (own, typed) in [(Cli::Claude, Cli::Agy), (Cli::Agy, Cli::Claude)] {
            let dir = TestDir::new();
            let path = dir.path().join("tree.db");
            let saved = Saved::open(&path, |_| {});
            let mut before = two_projects();
            before.tabs[0].program = own.name().to_owned();
            saved.save(before.clone()).unwrap();
            saved.set_session(3, own, SESSION);
            saved.set_ended(3, true);

            let folder = dir.path().to_string_lossy().into_owned();
            saved.keep_typed(3, ChatId::new(typed, OTHER_SESSION), Some(&folder));
            let tab = saved.tab(3).unwrap();
            assert_eq!(tab.program, typed.name());
            assert_eq!(tab.cwd, Some(crate::sessions::on_disk_case(&folder)));
            assert_eq!(tab.account, Some(2));
            // The page's last save from before it heard of the chat.
            saved.save(before.clone()).unwrap();
            saved.flush();
            let folder = Some(crate::sessions::on_disk_case(&folder));
            assert_eq!(saved.tab(3).unwrap().cwd, folder);
            let on_disk = read_unlocked(&path).unwrap();
            assert_eq!(on_disk.tabs[0].cwd, folder, "what a restart reads");
            // Once the page has caught up, a move back to the first folder is the user's.
            let mut caught_up = before.clone();
            caught_up.tabs[0].cwd.clone_from(&folder);
            saved.save(caught_up).unwrap();
            saved.save(before.clone()).unwrap();
            assert_eq!(saved.tab(3).unwrap().cwd, before.tabs[0].cwd);
            saved.flush();
            drop(saved);

            let restarted = Saved::open(&path, |_| {});
            assert_eq!(restarted.tab(3).unwrap().program, typed.name());
            assert_eq!(
                restarted.session_of(3, typed).as_deref(),
                Some(OTHER_SESSION)
            );
            assert!(!restarted.is_ended(3));
        }
    }

    #[test]
    fn a_chat_that_exits_while_the_app_quits_is_not_ended() {
        let dir = TestDir::new();
        let path = dir.path().join("tree.db");
        let saved = Saved::open(&path, |_| {});
        saved.save(two_projects()).unwrap();
        assert!(saved.set_ended(6, true));

        saved.quit();

        assert!(!saved.set_ended(3, true));
        assert!(saved.set_ended(6, false));
        saved.flush();
        drop(saved);
        let restarted = Saved::open(&path, |_| {});
        assert!(restarted.load().unwrap().ended.is_empty());
    }

    #[test]
    fn a_chat_that_ends_after_a_quit_was_called_off_is_ended() {
        let dir = TestDir::new();
        let saved = Saved::open(&dir.path().join("tree.db"), |_| {});
        saved.save(two_projects()).unwrap();

        saved.quit();
        saved.stay();

        assert!(saved.set_ended(3, true));
    }

    #[test]
    fn a_closed_tab_forgets_that_its_chat_ended() {
        let dir = TestDir::new();
        let saved = Saved::open(&dir.path().join("tree.db"), |_| {});
        saved.save(two_projects()).unwrap();
        saved.set_ended(6, true);
        let mut without = two_projects();
        without.tabs.retain(|t| t.id != 6);

        saved.save(without).unwrap();

        assert!(!saved.is_ended(6));
    }

    #[test]
    fn a_corrupt_file_is_set_aside_and_saving_starts_fresh() {
        let dir = TestDir::new();
        let path = dir.path().join("tree.db");
        fs::write(&path, b"not a database, just fake bytes").unwrap();

        let saved = Saved::open(&path, |_| {});
        let loaded = saved.load().unwrap();
        saved.save(two_projects()).unwrap();
        saved.flush();
        drop(saved);

        assert_eq!(loaded.tree.tabs, []);
        assert!(loaded.notice.is_some_and(|n| n.contains("tree.db.bad")));
        assert_eq!(
            fs::read(dir.path().join("tree.db.bad")).unwrap(),
            b"not a database, just fake bytes"
        );
        assert_eq!(
            Saved::open(&path, |_| {}).load().unwrap().tree,
            two_projects()
        );
    }

    #[test]
    fn a_file_with_missing_tables_is_set_aside_and_a_newer_one_is_not() {
        for table in ["projects", "tabs", "meta"] {
            let dir = TestDir::new();
            let path = dir.path().join("tree.db");
            drop(Db::open(&path).unwrap());
            let damage = rusqlite::Connection::open(&path).unwrap();
            damage
                .execute_batch(&format!("DROP TABLE {table}"))
                .unwrap();
            drop(damage);

            let saved = Saved::open(&path, |_| {});

            let notice = saved.load().unwrap().notice;
            assert!(notice.is_some_and(|n| n.contains("tree.db.bad")), "{table}");
            assert!(saved.save(two_projects()).is_ok());
            assert!(dir.path().join("tree.db.bad").is_file());
        }

        let dir = TestDir::new();
        let path = dir.path().join("tree.db");
        let newer = rusqlite::Connection::open(&path).unwrap();
        newer.execute_batch("CREATE TABLE later (x)").unwrap();
        newer.pragma_update(None, "user_version", 99).unwrap();
        drop(newer);
        assert!(Saved::open(&path, |_| {}).load().is_err());
        assert!(!dir.path().join("tree.db.bad").exists());
    }

    #[test]
    fn a_second_corrupt_file_takes_the_next_free_name() {
        let dir = TestDir::new();
        let path = dir.path().join("tree.db");
        fs::write(dir.path().join("tree.db.bad"), b"older fake bytes").unwrap();
        fs::write(&path, b"newer fake bytes").unwrap();

        let loaded = Saved::open(&path, |_| {}).load().unwrap();

        assert!(loaded.notice.is_some_and(|n| n.contains("tree.db.bad2")));
        assert_eq!(
            fs::read(dir.path().join("tree.db.bad2")).unwrap(),
            b"newer fake bytes"
        );
        assert_eq!(
            fs::read(dir.path().join("tree.db.bad")).unwrap(),
            b"older fake bytes"
        );
    }

    #[test]
    fn a_second_app_on_the_same_file_saves_nothing() {
        let dir = TestDir::new();
        let path = dir.path().join("tree.db");
        let first = Saved::open(&path, |_| {});

        let started = Instant::now();
        let second = Saved::open(&path, |_| {});

        assert!(
            started.elapsed() < Duration::from_secs(1),
            "the second app waited for the lock"
        );
        assert!(first.save(two_projects()).is_ok());
        assert!(
            matches!(second.load(), Err(TreeError::Unavailable(e)) if e.contains("another Cerberus"))
        );
        assert!(second.save(two_projects()).is_err());
    }

    /// Fails its first `failures` writes, then keeps what it is given.
    struct FlakyDisk {
        failures: usize,
        kept: Arc<Mutex<Option<Snapshot>>>,
    }

    impl Store for FlakyDisk {
        fn write(&mut self, snapshot: &Snapshot) -> Result<(), TreeError> {
            if self.failures > 0 {
                self.failures -= 1;
                return Err(TreeError::Invalid("disk full (fake)".to_owned()));
            }
            *lock(&self.kept) = Some(snapshot.clone());
            Ok(())
        }
    }

    type Kept = Arc<Mutex<Option<Snapshot>>>;

    fn flaky(failures: usize) -> (Saved, Kept, Receiver<Option<String>>) {
        let kept = Arc::new(Mutex::new(None));
        let disk = FlakyDisk {
            failures,
            kept: Arc::clone(&kept),
        };
        let (tx, reports) = mpsc::channel();
        let report = move |failure: Option<&str>| {
            let _ = tx.send(failure.map(str::to_owned));
        };
        let saved = Saved(Arc::new(Ok(Saved::start(
            Snapshot::default(),
            disk,
            None,
            report,
        ))));
        (saved, kept, reports)
    }

    #[test]
    fn a_failed_write_is_reported_then_retried_until_it_lands() {
        let (saved, kept, reports) = flaky(1);

        saved.save(two_projects()).unwrap();

        let wait = RETRY * 3;
        assert!(
            reports
                .recv_timeout(wait)
                .unwrap()
                .is_some_and(|e| e.contains("disk full"))
        );
        assert_eq!(reports.recv_timeout(wait).unwrap(), None);
        assert_eq!(lock(&kept).as_ref().map(|s| &s.tree), Some(&two_projects()));
    }

    #[test]
    fn what_goes_with_a_tab_hears_of_it_only_once_the_file_has_it() {
        let (saved, kept, reports) = flaky(1);
        let (tx, heard) = mpsc::channel();
        let disk = Arc::clone(&kept);
        saved.when_on_disk(move |tabs| {
            let written = lock(&disk).is_some();
            let _ = tx.send((written, tabs.len()));
        });

        saved.save(two_projects()).unwrap();

        let wait = RETRY * 3;
        assert!(reports.recv_timeout(wait).unwrap().is_some());
        assert!(heard.try_recv().is_err(), "told before it was saved");
        let tabs = two_projects().tabs.len();
        assert_eq!(heard.recv_timeout(wait).unwrap(), (true, tabs));
    }

    #[test]
    fn changing_the_tree_back_ends_a_failure_without_a_write() {
        let (saved, kept, reports) = flaky(usize::MAX);
        saved.save(two_projects()).unwrap();
        assert!(reports.recv_timeout(RETRY).unwrap().is_some());

        saved.save(SavedTree::default()).unwrap();

        assert_eq!(reports.recv_timeout(RETRY * 3).unwrap(), None);
        assert!(lock(&kept).is_none());
    }

    #[test]
    fn a_new_chat_in_a_tab_replaces_the_saved_one() {
        let dir = TestDir::new();
        let saved = Saved::open(&dir.path().join("tree.db"), |_| {});
        saved.save(two_projects()).unwrap();

        saved.set_session(3, Cli::Claude, SESSION);
        saved.set_session(3, Cli::Claude, OTHER_SESSION);

        assert_eq!(
            saved.session_of(3, Cli::Claude).as_deref(),
            Some(OTHER_SESSION)
        );
    }

    #[test]
    fn a_found_chat_is_the_tabs_only_once_a_start_has_worked() {
        let dir = TestDir::new();
        let saved = Saved::open(&dir.path().join("tree.db"), |_| {});
        saved.save(two_projects()).unwrap();
        let told: Arc<Mutex<Vec<Option<String>>>> = Arc::default();
        let hears = Arc::clone(&told);
        saved.when_chat_saved(move |_, chat| lock(&hears).push(chat.map(|c| c.id.clone())));

        saved.give_found(3, Cli::Claude, SESSION);
        assert_eq!(saved.open_sessions(Cli::Claude)[SESSION], 3);
        saved.found_tried(3, false);

        assert!(saved.open_sessions(Cli::Claude).is_empty(), "free again");
        assert_eq!(*lock(&told), [Some(SESSION.to_owned()), None]);
        let found = ChatId::new(Cli::Claude, SESSION);
        assert_eq!(saved.found_for(3), Some(found), "for the next try");

        saved.set_session(3, Cli::Claude, SESSION);
        saved.found_tried(3, true);
        saved.found_tried(3, false);
        assert_eq!(
            saved.session_of(3, Cli::Claude).as_deref(),
            Some(SESSION),
            "a later start that fails keeps the tab's own chat"
        );
    }

    #[test]
    fn a_found_chat_that_never_started_comes_back_with_its_closed_tab() {
        let dir = TestDir::new();
        let saved = Saved::open(&dir.path().join("tree.db"), |_| {});
        let mut without = two_projects();
        without.tabs.retain(|t| t.id != 7);
        saved.save(two_projects()).unwrap();
        saved.give_found(7, Cli::Claude, SESSION);
        saved.found_tried(7, false);
        saved.save_keeping(without, &[7]).unwrap();
        assert!(
            saved.open_sessions(Cli::Claude).is_empty(),
            "free meanwhile"
        );

        saved.bring_back(7, 3).unwrap();

        let found = ChatId::new(Cli::Claude, SESSION);
        assert_eq!(saved.found_for(3), Some(found), "for its next start");
        assert_eq!(saved.found_for(7), None);
    }

    #[test]
    fn a_new_chat_or_a_closed_tab_gives_up_the_found_one() {
        let dir = TestDir::new();
        let saved = Saved::open(&dir.path().join("tree.db"), |_| {});
        saved.save(two_projects()).unwrap();

        saved.give_found(3, Cli::Claude, SESSION);
        saved.forget_session(3);
        assert_eq!(saved.found_for(3), None);

        saved.give_found(7, Cli::Agy, SESSION);
        let mut closed = two_projects();
        closed.tabs.retain(|t| t.id != 7);
        saved.save(closed).unwrap();
        saved.save(two_projects()).unwrap();
        assert_eq!(saved.found_for(7), None, "a new tab can get its number");
        saved.give_found(3, Cli::Claude, r"..\..\x");
        assert_eq!(saved.found_for(3), None);
    }

    #[test]
    fn a_closed_tab_forgets_its_chat() {
        let dir = TestDir::new();
        let saved = Saved::open(&dir.path().join("tree.db"), |_| {});
        saved.save(two_projects()).unwrap();
        saved.set_session(7, Cli::Claude, SESSION);

        let mut closed = two_projects();
        closed.tabs.retain(|t| t.id != 7);
        saved.save(closed).unwrap();

        assert_eq!(saved.session_of(7, Cli::Claude), None);
    }

    #[test]
    fn a_session_id_that_could_be_a_path_or_flag_is_ignored() {
        let dir = TestDir::new();
        let saved = Saved::open(&dir.path().join("tree.db"), |_| {});
        saved.save(two_projects()).unwrap();

        saved.set_session(3, Cli::Claude, r"..\..\x");
        saved.set_session(3, Cli::Claude, "--dangerously-skip-permissions");

        assert_eq!(saved.session_of(3, Cli::Claude), None);
    }

    #[test]
    fn a_forgotten_chat_leaves_the_tab_with_none_and_not_ended() {
        let dir = TestDir::new();
        let path = dir.path().join("tree.db");
        let saved = Saved::open(&path, |_| {});
        saved.save(two_projects()).unwrap();
        saved.set_session(3, Cli::Claude, "0f6c3a52-7d1e-4b8a-9c2f-5e4d3b2a1f00");
        saved.set_ended(3, true);
        saved.set_session(6, Cli::Claude, SESSION);

        saved.forget_session(3);
        saved.flush();

        assert_eq!(saved.session_of(3, Cli::Claude), None);
        assert!(!saved.is_ended(3));
        // The file is held exclusively, so the first store lets go before the restart reads it.
        drop(saved);
        let reopened = Saved::open(&path, |_| {});
        assert!(reopened.load().is_ok());
        assert_eq!(
            reopened.session_of(6, Cli::Claude).as_deref(),
            Some(SESSION),
            "kept chats read back"
        );
        assert_eq!(
            reopened.session_of(3, Cli::Claude),
            None,
            "saved to disk too"
        );
        assert!(!reopened.is_ended(3));
    }

    fn rejected(change: impl FnOnce(&mut SavedTree)) -> bool {
        let mut tree = two_projects();
        change(&mut tree);
        matches!(tree.validate(), Err(TreeError::Invalid(_)))
    }

    #[test]
    fn a_tree_that_breaks_the_rules_is_refused() {
        assert!(two_projects().validate().is_ok());
        assert!(rejected(|t| t.tabs[1].id = 3));
        assert!(rejected(|t| t.tabs[0].project_id = 9));
        assert!(rejected(|t| t.tabs[1].parent_id = Some(4)));
        assert!(rejected(|t| t.tabs[1].parent_id = Some(99)));
        assert!(rejected(|t| t.tabs[1].parent_id = Some(6)));
        assert!(rejected(|t| t.tabs[0].parent_id = Some(4)));
        assert!(rejected(|t| t.next_id = 7));
        assert!(rejected(|t| t.tabs[0].title = " ".to_owned()));
        assert!(rejected(|t| t.projects[0].folder = String::new()));
    }

    /// Times `save` of 10 projects and 20 tabs in folders under the bench folder, typed in lower case; prints it.
    #[test]
    #[ignore = "benchmark: SAVED_BENCH_DIR=<folder of folders> cargo test --release --lib bench_ -- --ignored --nocapture"]
    fn bench_save_twenty_tabs() {
        let Some(root) = std::env::var_os("SAVED_BENCH_DIR").map(std::path::PathBuf::from) else {
            return;
        };
        let folder = |n: u32| {
            let path = root
                .join(format!("Client{n}"))
                .join("Repos")
                .join(format!("Project-{n}"))
                .join("App");
            path.to_string_lossy().to_lowercase()
        };
        let tree = SavedTree {
            projects: (0..10)
                .map(|n| SavedProject {
                    folder: folder(n),
                    ..project(n + 1, &format!("p{n}"))
                })
                .collect(),
            tabs: (0..20)
                .map(|n| SavedTab {
                    cwd: Some(folder(n % 10)),
                    ..tab(n + 11, n % 10 + 1, None, "claude")
                })
                .collect(),
            next_id: 31,
        };
        let dir = TestDir::new();
        let saved = Saved::open(&dir.path().join("tree.db"), |_| {});
        let started = std::time::Instant::now();
        for _ in 0..100 {
            saved.save(tree.clone()).unwrap();
        }
        println!("save with 20 tabs: {:?} each", started.elapsed() / 100);
    }

    #[test]
    fn a_tabs_folders_are_its_own_its_projects_and_the_added_ones() {
        let (dir, saved) = (TestDir::new(), two_projects());
        let live = Saved::open(&dir.path().join(FILE_NAME), |_| {});
        let mut tree = saved;
        tree.tabs[0].dirs = vec!["/added".to_owned()];
        let (id, project) = (tree.tabs[0].id, tree.tabs[0].project_id);
        let cwd = tree.tabs[0].cwd.clone().map(PathBuf::from);
        let folder = tree.projects.iter().find(|p| p.id == project).unwrap();
        let folder = PathBuf::from(&folder.folder);
        live.save(tree).unwrap();

        let folders = live.folders(id).unwrap();

        assert_eq!(folders.own, cwd);
        assert_eq!(folders.others, [folder, PathBuf::from("/added")]);
        assert!(live.folders(9999).is_none());
    }

    #[test]
    fn the_last_chat_told_is_the_one_saved_however_late_the_others_are() {
        let dir = TestDir::new();
        let saved = Saved::open(&dir.path().join("tree.db"), |_| {});
        saved.save(two_projects()).unwrap();
        let (told, hears) = mpsc::channel();
        let (go, waits) = mpsc::channel::<()>();
        let first = Mutex::new(Some(waits));
        saved.when_chat_saved(move |_, chat| {
            told.send(chat.map(|c| c.id.clone())).unwrap();
            // The first one told is slow, as with a disk to look at.
            if let Some(waits) = lock(&first).take() {
                waits.recv().unwrap();
            }
        });
        let until = |id: Option<&str>| {
            let end = Instant::now() + Duration::from_secs(10);
            while saved.session_of(5, Cli::Claude).as_deref() != id {
                assert!(Instant::now() < end, "the chat was never saved");
                thread::sleep(Duration::from_millis(1));
            }
        };

        thread::scope(|s| {
            s.spawn(|| saved.set_session(5, Cli::Claude, SESSION));
            assert_eq!(hears.recv().unwrap().as_deref(), Some(SESSION));
            s.spawn(|| saved.forget_chat(5, &ChatId::new(Cli::Claude, SESSION)));
            until(None);
            s.spawn(|| saved.set_session(5, Cli::Claude, "newer-chat"));
            until(Some("newer-chat"));
            go.send(()).unwrap();
        });

        let later: Vec<_> = hears.try_iter().collect();
        assert_eq!(
            later,
            [Some("newer-chat".to_owned()), Some("newer-chat".to_owned())]
        );
    }

    #[test]
    fn a_tab_is_unlinked_only_from_the_chat_named() {
        let dir = TestDir::new();
        let saved = Saved::open(&dir.path().join("tree.db"), |_| {});
        saved.save(two_projects()).unwrap();
        saved.set_session(5, Cli::Claude, "newer-chat");

        saved.forget_chat(5, &ChatId::new(Cli::Agy, "newer-chat"));
        saved.forget_chat(5, &ChatId::new(Cli::Claude, SESSION));
        assert_eq!(
            saved.session_of(5, Cli::Claude).as_deref(),
            Some("newer-chat")
        );

        saved.forget_chat(5, &ChatId::new(Cli::Claude, "newer-chat"));
        assert_eq!(saved.session_of(5, Cli::Claude), None);
    }
}
