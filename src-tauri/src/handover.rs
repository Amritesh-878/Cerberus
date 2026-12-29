use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::{Serialize, Serializer};

use crate::accounts::{AccountId, Accounts, AccountsError};
use crate::saved::{Saved, SavedTab, TabId};
use crate::sessions::carry::{
    CarryError, bring_newest, copy_chat, copy_newest, copy_to_folder, settle_newest,
};
use crate::sessions::procs::Probes;
use crate::sessions::{Cli, newest_chat};

// Long enough for a closed tab's `claude` to finish exiting, short enough to answer a click.
const EXIT_WAIT: Duration = Duration::from_secs(5);
const TREE_POLL: Duration = Duration::from_millis(100);
// A chat's own background shells and servers get this long to end with it before they are ended.
const LEFT_GRACE: Duration = Duration::from_millis(1500);
const WATCHER_POLL: Duration = Duration::from_millis(20);
// A watcher's last look takes a few milliseconds, so a quit waits in steps it won't show.
const LAST_LOOK_POLL: Duration = Duration::from_millis(2);
/// How long a start or a quit waits for that last look; a disk that slow loses the chat rather than hang the app.
pub const LAST_LOOK_WAIT: Duration = Duration::from_secs(1);

#[derive(Debug, thiserror::Error)]
pub enum ContinueError {
    #[error("this tab is not saved")]
    NoTab,
    #[error("that folder does not exist")]
    NoFolder,
    #[error("this tab already runs on that account")]
    SameAccount,
    #[error("this chat is already moving")]
    Busy,
    #[error("the chat is still running; close it first")]
    Running,
    #[error("this tab has no saved chat yet")]
    NoChat,
    #[error("{0} is signed out; sign it in from Settings first")]
    SignedOut(String),
    #[error(transparent)]
    Accounts(#[from] AccountsError),
    #[error(transparent)]
    Carry(#[from] CarryError),
}

impl Serialize for ContinueError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

#[derive(Default)]
struct TabProcs {
    live: usize,
    /// Counts every start, so a program that came and went while a move waited is still noticed.
    starts: u64,
    /// The tab's last program and when it started (Unix milliseconds), kept after it exits so anything it left running can be waited for.
    root: Option<(u32, u64)>,
    watchers: Vec<JoinHandle<()>>,
}

/// Each tab's programs and watchers, so a chat is never copied while anything may still write to it.
pub struct RunningTabs {
    tabs: Mutex<HashMap<TabId, TabProcs>>,
    changed: Condvar,
    moving: Mutex<HashSet<TabId>>,
    probes: Probes,
}

impl Default for RunningTabs {
    fn default() -> Self {
        Self::with(Probes::SYSTEM)
    }
}

// A panicked holder leaves the counts whole, so poisoning is not a reason to fail.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Holds a tab's place in the moving set until dropped, so a second move of it is refused.
struct Moving<'a>(&'a RunningTabs, TabId);

impl Drop for Moving<'_> {
    fn drop(&mut self) {
        lock(&self.0.moving).remove(&self.1);
    }
}

impl RunningTabs {
    fn with(probes: Probes) -> Self {
        Self {
            tabs: Mutex::default(),
            changed: Condvar::new(),
            moving: Mutex::default(),
            probes,
        }
    }

    pub fn started(&self, tab: TabId) {
        let mut tabs = lock(&self.tabs);
        let procs = tabs.entry(tab).or_default();
        procs.live += 1;
        procs.starts += 1;
    }

    pub fn spawned(&self, tab: TabId, pid: u32, started_ms: u64) {
        lock(&self.tabs).entry(tab).or_default().root = Some((pid, started_ms));
    }

    pub fn watching(&self, tab: TabId, watcher: JoinHandle<()>) {
        let mut tabs = lock(&self.tabs);
        let watchers = &mut tabs.entry(tab).or_default().watchers;
        // Each restart adds one, and a finished one still holds its thread's handle.
        watchers.retain(|w| !w.is_finished());
        watchers.push(watcher);
    }

    /// Drops what is kept of tabs that are gone for good, once nothing of theirs runs. A tab from `next` on is newer than what `wanted` knows, so it stays.
    pub fn keep_only(&self, next: TabId, wanted: impl Fn(TabId) -> bool) {
        lock(&self.tabs).retain(|&tab, procs| {
            tab >= next
                || wanted(tab)
                || procs.live > 0
                || procs.watchers.iter().any(|w| !w.is_finished())
        });
    }

    pub fn ended(&self, tab: TabId) {
        if let Some(procs) = lock(&self.tabs).get_mut(&tab) {
            procs.live = procs.live.saturating_sub(1);
        }
        self.changed.notify_all();
    }

    /// Waits for the tab's stopped program to be noted and its watcher's last look, so the chat it saves is the one read next.
    pub fn saved_last(&self, tab: TabId, wait: Duration) -> bool {
        self.watched_out(wait, |id| *id == tab)
    }

    /// The same for every tab, for a quit that has closed them all; a move under way holds its tab's watchers itself, so it counts too.
    pub fn all_saved_last(&self, wait: Duration) -> bool {
        let deadline = Instant::now() + wait;
        while !lock(&self.moving).is_empty() {
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(LAST_LOOK_POLL);
        }
        self.watched_out(deadline.saturating_duration_since(Instant::now()), |_| true)
    }

    fn watched_out(&self, wait: Duration, wanted: impl Fn(&TabId) -> bool) -> bool {
        let deadline = Instant::now() + wait;
        loop {
            let busy = lock(&self.tabs).iter().any(|(id, procs)| {
                wanted(id) && (procs.live > 0 || procs.watchers.iter().any(|w| !w.is_finished()))
            });
            if !busy {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(LAST_LOOK_POLL);
        }
    }

    fn begin_move(&self, tab: TabId) -> Option<Moving<'_>> {
        let inserted = lock(&self.moving).insert(tab);
        inserted.then(|| Moving(self, tab))
    }

    /// Waits for the tab's program, everything it started, and its watchers to end.
    fn settle(&self, tab: TabId, wait: Duration) -> bool {
        let deadline = Instant::now() + wait;
        let tabs = lock(&self.tabs);
        let (mut tabs, _) = self
            .changed
            .wait_timeout_while(tabs, wait, |tabs| {
                tabs.get(&tab).is_some_and(|p| p.live > 0)
            })
            .unwrap_or_else(PoisonError::into_inner);
        let Some(procs) = tabs.get_mut(&tab) else {
            return true;
        };
        if procs.live > 0 {
            return false;
        }
        // The entry stays in the map, so a start or an end that lands during the waits below still counts.
        let root = procs.root;
        let starts = procs.starts;
        let watchers = std::mem::take(&mut procs.watchers);
        drop(tabs);
        let keep = |watchers: Vec<JoinHandle<()>>| {
            lock(&self.tabs)
                .entry(tab)
                .or_default()
                .watchers
                .extend(watchers);
        };
        // A wrapper such as `claude.cmd` can exit while the `claude` it started is still writing.
        if let Some((root, since)) = root {
            // The chat was stopped before it could end its own background shells, so after a grace they are ended for it.
            let grace = Instant::now() + LEFT_GRACE.min(wait / 2);
            let mut stopped = false;
            loop {
                let left = (self.probes.below)(root, since);
                if left.is_empty() {
                    break;
                }
                // The root exited, so a process holding its pid now is another program, whose children are not this chat's.
                if !stopped && Instant::now() >= grace && !(self.probes.is_running)(root) {
                    left.into_iter()
                        .for_each(|pid| (self.probes.stop)(pid, since));
                    stopped = true;
                    // Looked at again at once, since a stopped process is usually gone already.
                    continue;
                }
                if Instant::now() >= deadline {
                    keep(watchers);
                    return false;
                }
                thread::sleep(TREE_POLL);
            }
        }
        // A watcher's last poll could still save a newer chat id; it must end first, but never holds the move past the wait.
        while watchers.iter().any(|w| !w.is_finished()) {
            if Instant::now() >= deadline {
                keep(watchers);
                return false;
            }
            thread::sleep(WATCHER_POLL);
        }
        for watcher in watchers {
            let _ = watcher.join();
        }
        let mut tabs = lock(&self.tabs);
        // A program that started during the waits may have left a tree or a watcher not waited on.
        if tabs
            .get(&tab)
            .is_some_and(|p| p.live > 0 || p.starts != starts)
        {
            return false;
        }
        tabs.remove(&tab);
        true
    }
}

pub fn continue_chat(
    saved: &Saved,
    accounts: &Accounts,
    running: &RunningTabs,
    signed_in: impl FnOnce(AccountId) -> Result<bool, AccountsError>,
    tab: TabId,
    account: AccountId,
) -> Result<(), ContinueError> {
    continue_within(saved, accounts, running, signed_in, tab, account, EXIT_WAIT)
}

fn continue_within(
    saved: &Saved,
    accounts: &Accounts,
    running: &RunningTabs,
    signed_in: impl FnOnce(AccountId) -> Result<bool, AccountsError>,
    tab: TabId,
    account: AccountId,
    wait: Duration,
) -> Result<(), ContinueError> {
    let _moving = running.begin_move(tab).ok_or(ContinueError::Busy)?;
    let saved_tab = saved.tab(tab).ok_or(ContinueError::NoTab)?;
    let to = accounts.claude_home(Some(account))?;
    let from = match accounts.chat_home(saved_tab.account) {
        Ok(from) => Some(from),
        // Its account was lost with the accounts file, so the chat is looked for by its id below.
        Err(AccountsError::NoAccount(_)) => None,
        Err(e) => return Err(e.into()),
    };
    if saved_tab.account == Some(account) || from.as_ref() == Some(&to) {
        return Err(ContinueError::SameAccount);
    }
    if !running.settle(tab, wait) {
        return Err(ContinueError::Running);
    }
    let id = saved
        .session_of(tab, Cli::Claude)
        .ok_or(ContinueError::NoChat)?;
    if !signed_in(account)? {
        let name = accounts.load()?.account(account)?.name.clone();
        return Err(ContinueError::SignedOut(name));
    }
    // Read again, as a chat typed in the tab can become its own, in another folder, while the move waits.
    let cwd = saved
        .tab(tab)
        .ok_or(ContinueError::NoTab)?
        .cwd
        .unwrap_or_else(|| accounts.home().to_string_lossy().into_owned());
    let running_by = &running.probes.running_by;
    if let Some(from) = from {
        copy_chat(&from, &to, &cwd, &id, running_by)?;
    } else {
        let from = newest_home(accounts, &to, &id).ok_or(ContinueError::NoChat)?;
        bring_newest(&from, &to, &cwd, &id, running_by)?;
    }
    // The chat goes on under the new account, so the tab resumes it there instead of opening the shell.
    saved.set_ended(tab, false);
    Ok(())
}

/// The account folder with the newest copy of the chat, `to` included.
fn newest_home(accounts: &Accounts, to: &Path, id: &str) -> Option<PathBuf> {
    let written = |home: &Path| newest_chat(home, id)?.metadata().ok()?.modified().ok();
    let mut homes = vec![to.to_path_buf()];
    homes.extend(accounts.other_homes(to));
    homes
        .into_iter()
        .filter_map(|home| Some((written(&home)?, home)))
        .max_by_key(|(written, _)| *written)
        .map(|(_, home)| home)
}

// One take at a time, so two tabs moving one chat never share its staging files.
static TAKING: Mutex<()> = Mutex::new(());

/// Copies the newest copy of a chat `from` holds to the tab's own account and folder, for a `claude --resume <id>` typed in that tab.
pub fn take_chat(
    saved: &Saved,
    accounts: &Accounts,
    running: &RunningTabs,
    tab: TabId,
    from: AccountId,
    id: &str,
) -> Result<(), ContinueError> {
    let saved_tab = saved.tab(tab).ok_or(ContinueError::NoTab)?;
    let source = accounts.chat_home(Some(from))?;
    let to = accounts.chat_home(saved_tab.account)?;
    if saved_tab.account == Some(from) || source == to {
        return Err(ContinueError::SameAccount);
    }
    let cwd = saved_tab
        .cwd
        .unwrap_or_else(|| accounts.home().to_string_lossy().into_owned());
    let _taking = TAKING.lock().unwrap_or_else(PoisonError::into_inner);
    copy_newest(&source, &to, &cwd, id, &running.probes.running_by)?;
    Ok(())
}

/// Readies the newest copy of a found chat for a tab that resumes it in `cwd` on the account at `home`.
pub fn ready_found(home: &Path, cwd: &str, id: &str) -> Result<(), CarryError> {
    let _taking = TAKING.lock().unwrap_or_else(PoisonError::into_inner);
    settle_newest(home, cwd, id, &Probes::SYSTEM.running_by)
}

/// Readies a stopped tab to resume its chat as a Claude tab once its shell, and the `claude` started in it, have ended.
pub fn reopen_chat(saved: &Saved, running: &RunningTabs, tab: TabId) -> Result<(), ContinueError> {
    reopen_within(saved, running, tab, EXIT_WAIT)
}

fn reopen_within(
    saved: &Saved,
    running: &RunningTabs,
    tab: TabId,
    wait: Duration,
) -> Result<(), ContinueError> {
    let _moving = running.begin_move(tab).ok_or(ContinueError::Busy)?;
    // Two `claude` processes on one chat would both write its file.
    if !running.settle(tab, wait) {
        return Err(ContinueError::Running);
    }
    // A chat that ended just before the shell closed is the one the user asked to reopen.
    saved.set_ended(tab, false);
    Ok(())
}

/// Copies the tab's chat to `folder`'s project once its program has stopped, so it resumes there.
pub fn move_to_folder(
    saved: &Saved,
    accounts: &Accounts,
    running: &RunningTabs,
    tab: TabId,
    folder: &str,
) -> Result<(), ContinueError> {
    move_within(saved, accounts, running, tab, folder, EXIT_WAIT)?;
    // The user picked this folder, even if it is the one a chat typed meanwhile took the tab from.
    saved.folder_chosen(tab, folder);
    Ok(())
}

fn move_within(
    saved: &Saved,
    accounts: &Accounts,
    running: &RunningTabs,
    tab: TabId,
    folder: &str,
    wait: Duration,
) -> Result<(), ContinueError> {
    let path = std::path::Path::new(folder);
    if !path.is_absolute() || !path.is_dir() {
        return Err(ContinueError::NoFolder);
    }
    let _moving = running.begin_move(tab).ok_or(ContinueError::Busy)?;
    if !running.settle(tab, wait) {
        return Err(ContinueError::Running);
    }
    // Read once all has ended, as a chat typed in the tab can become its own, in another folder, at the last look.
    let saved_tab = saved.tab(tab).ok_or(ContinueError::NoTab)?;
    let Some(id) = saved.session_of(tab, Cli::Claude) else {
        // A shell, or a chat that never started, has nothing to carry but a found chat whose start failed.
        return carry_found(saved, accounts, running, &saved_tab, folder);
    };
    let home = accounts.chat_home(saved_tab.account)?;
    let from = saved_tab
        .cwd
        .unwrap_or_else(|| accounts.home().to_string_lossy().into_owned());
    if from == folder {
        return Ok(());
    }
    match copy_to_folder(&home, &from, folder, &id, &running.probes.running_by) {
        // A chat whose file is gone starts anew in the new folder, as it would have in the old one.
        Err(CarryError::Missing) => Ok(()),
        other => Ok(other?),
    }
}

/// Readies the chat a tab was opened for, but has not started, in its new folder, where its next start looks for it.
fn carry_found(
    saved: &Saved,
    accounts: &Accounts,
    running: &RunningTabs,
    tab: &SavedTab,
    folder: &str,
) -> Result<(), ContinueError> {
    let Some(chat) = saved.found_for(tab.id).filter(|c| c.cli == Cli::Claude) else {
        return Ok(());
    };
    // Free since the failed start, so another tab may have it by now, and then it is that tab's.
    let has = |other: TabId| saved.session_of(other, Cli::Claude);
    let taken = saved.load().is_ok_and(|loaded| {
        let mut others = loaded.tree.tabs.iter().filter(|other| other.id != tab.id);
        others.any(|other| has(other.id).is_some_and(|id| id.eq_ignore_ascii_case(&chat.id)))
    });
    if taken {
        return Ok(());
    }
    let home = accounts.chat_home(tab.account)?;
    match settle_newest(&home, folder, &chat.id, &running.probes.running_by) {
        Err(CarryError::Missing) => Ok(()),
        other => Ok(other?),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use super::*;
    use crate::accounts::testdir::TestDir;
    use crate::saved::{SavedProject, SavedTab, SavedTree};
    use crate::sessions::slug;

    const ID: &str = "0f6c3a52-7d1e-4b8a-9c2f-5e4d3b2a1f00";
    const NEWER_ID: &str = "a1b2c3d4-0000-4000-8000-000000000001";
    const CWD: &str = r"C:\work\app";

    fn nothing_below(_: u32, _: u64) -> Vec<u32> {
        Vec::new()
    }

    fn nothing_running(_: u32) -> bool {
        false
    }

    fn stop_nothing(_: u32, _: u64) {}

    fn quiet() -> RunningTabs {
        RunningTabs::with(Probes {
            below: nothing_below,
            is_running: nothing_running,
            running_by: |_, _| false,
            stop: stop_nothing,
        })
    }

    #[test]
    fn a_gone_tab_is_dropped_only_once_nothing_of_it_runs() {
        let running = quiet();
        for tab in [1, 2, 3, 4] {
            running.started(tab);
        }
        for tab in [1, 2, 4] {
            running.ended(tab);
        }
        let kept = || {
            let mut tabs: Vec<TabId> = lock(&running.tabs).keys().copied().collect();
            tabs.sort_unstable();
            tabs
        };

        running.keep_only(4, |tab| tab == 2);
        assert_eq!(
            kept(),
            [2, 3, 4],
            "2 is open, 3 still runs, 4 is newer than the save"
        );

        running.ended(3);
        running.keep_only(5, |tab| tab == 2);
        assert_eq!(kept(), [2]);
    }

    #[test]
    fn a_stopped_tabs_last_look_is_waited_for_but_never_past_the_wait() {
        let running = quiet();
        assert!(running.saved_last(2, Duration::ZERO), "nothing to wait for");
        running.started(2);
        assert!(!running.saved_last(2, Duration::from_millis(20)));
        assert!(running.saved_last(3, Duration::ZERO), "another tab waits");

        let (done, wait) = std::sync::mpsc::channel::<()>();
        running.watching(
            2,
            thread::spawn(move || {
                let _ = wait.recv();
            }),
        );
        running.ended(2);
        assert!(!running.saved_last(2, Duration::from_millis(20)));
        assert!(!running.all_saved_last(Duration::from_millis(20)));
        drop(done);

        assert!(running.saved_last(2, Duration::from_secs(5)));
        let moving = running.begin_move(2);
        assert!(!running.all_saved_last(Duration::from_millis(20)));
        drop(moving);
        assert!(running.all_saved_last(Duration::from_secs(5)));
    }

    #[test]
    fn a_tab_whose_account_was_lost_with_the_file_still_moves_and_its_id_is_never_reused() {
        let w = world_with(quiet());
        fs::write(w.dir.path().join("app").join("profiles.json"), "{ damaged").unwrap();
        w.accounts.reset().unwrap();
        let add = |name: &str, folder: &str| {
            let folder = w.dir.path().join(folder);
            let free = w.saved.free_account();
            w.accounts.add_from(free, name, folder).unwrap()
        };
        add("work", ".claude-work");
        let accounts = add("personal", ".claude-personal").accounts;
        let ids: Vec<_> = accounts.iter().map(|a| a.id).collect();
        assert_eq!(ids, [1, 2], "the saved tab still names account 0");

        w.continue_to(1, true).unwrap();

        assert!(w.copied(ID).exists());
    }

    /// `world`, its accounts file lost and `work` added again as account 1, with the only copies of `ID` those written after.
    fn world_with_a_lost_account(running: RunningTabs) -> World {
        let w = world_with(running);
        fs::write(w.dir.path().join("app").join("profiles.json"), "{ damaged").unwrap();
        w.accounts.reset().unwrap();
        w.accounts
            .add_from(1, "work", w.dir.path().join(".claude-work"))
            .unwrap();
        fs::remove_dir_all(w.dir.path().join(".claude-personal")).unwrap();
        w
    }

    /// Writes a copy of the chat in the `work` account, `age` seconds old.
    fn write_copy(w: &World, project: &str, text: &str, age: u64) {
        let dir = w.dir.path().join(".claude-work").join("projects");
        fs::create_dir_all(dir.join(project)).unwrap();
        let file = dir.join(project).join(format!("{ID}.jsonl"));
        fs::write(&file, text).unwrap();
        let written = std::time::SystemTime::now() - Duration::from_secs(age);
        let file = fs::File::options().write(true).open(file).unwrap();
        file.set_modified(written).unwrap();
    }

    #[test]
    fn a_lost_accounts_chat_in_another_project_is_brought_to_the_tabs_own() {
        let w = world_with_a_lost_account(quiet());
        write_copy(&w, "C--elsewhere", "newest", 0);

        w.continue_to(1, true).unwrap();

        assert_eq!(fs::read_to_string(w.copied(ID)).unwrap(), "newest");
    }

    #[test]
    fn a_lost_accounts_newest_copy_is_carried_over_an_older_one_in_the_tabs_project() {
        let w = world_with_a_lost_account(quiet());
        write_copy(&w, &slug(CWD), "older", 600);
        write_copy(&w, "C--elsewhere", "newest", 0);

        w.continue_to(1, true).unwrap();

        assert_eq!(fs::read_to_string(w.copied(ID)).unwrap(), "newest");
    }

    #[test]
    fn a_lost_accounts_chat_open_elsewhere_is_not_moved_even_with_nothing_to_copy() {
        let w = world_with_a_lost_account(RunningTabs::with(Probes {
            below: nothing_below,
            is_running: nothing_running,
            running_by: |_, _| true,
            stop: stop_nothing,
        }));
        write_copy(&w, &slug(CWD), "here", 0);
        let sessions = w.dir.path().join(".claude-work").join("sessions");
        fs::create_dir_all(&sessions).unwrap();
        fs::write(
            sessions.join("4242.json"),
            format!(r#"{{"pid":4242,"sessionId":"{ID}","cwd":"x","status":"idle"}}"#),
        )
        .unwrap();

        assert!(matches!(
            w.continue_to(1, true),
            Err(ContinueError::Carry(CarryError::OpenOnTarget))
        ));
    }

    struct World {
        dir: TestDir,
        accounts: Accounts,
        saved: Saved,
        running: RunningTabs,
    }

    /// Two accounts (0 and 1) and one saved Claude tab (id 2) on account 0 whose chat is `ID`.
    fn world_with(running: RunningTabs) -> World {
        let dir = TestDir::new();
        let accounts = Accounts::new(&dir.path().join("app"), dir.path().to_path_buf());
        accounts
            .add("personal", dir.path().join(".claude-personal"))
            .unwrap();
        accounts
            .add("work", dir.path().join(".claude-work"))
            .unwrap();
        let saved = Saved::open(&dir.path().join("app").join("tree.db"), |_| {});
        saved
            .save(SavedTree {
                projects: vec![SavedProject {
                    id: 1,
                    name: "app".to_owned(),
                    folder: CWD.to_owned(),
                    tasks: Default::default(),
                }],
                tabs: vec![SavedTab {
                    id: 2,
                    project_id: 1,
                    parent_id: None,
                    title: "planner".to_owned(),
                    program: "claude".to_owned(),
                    cwd: Some(CWD.to_owned()),
                    account: Some(0),
                    dirs: Vec::new(),
                    handoff: None,
                }],
                next_id: 3,
            })
            .unwrap();
        let project = dir
            .path()
            .join(".claude-personal")
            .join("projects")
            .join(slug(CWD));
        fs::create_dir_all(&project).unwrap();
        for id in [ID, NEWER_ID] {
            fs::write(project.join(format!("{id}.jsonl")), "{\"fake\":\"chat\"}\n").unwrap();
        }
        saved.set_session(2, Cli::Claude, ID);
        World {
            dir,
            accounts,
            saved,
            running,
        }
    }

    fn world() -> World {
        world_with(quiet())
    }

    impl World {
        fn continue_to(&self, account: AccountId, signed_in: bool) -> Result<(), ContinueError> {
            continue_within(
                &self.saved,
                &self.accounts,
                &self.running,
                |_| Ok(signed_in),
                2,
                account,
                Duration::from_millis(300),
            )
        }

        fn copied(&self, id: &str) -> PathBuf {
            self.dir
                .path()
                .join(".claude-work")
                .join("projects")
                .join(slug(CWD))
                .join(format!("{id}.jsonl"))
        }
    }

    #[test]
    fn a_stopped_chat_is_copied_to_the_new_folder_on_its_own_account() {
        let world = world();
        let plans = world.dir.path().join("plans");
        fs::create_dir_all(&plans).unwrap();
        let plans = plans.to_string_lossy().into_owned();

        move_within(
            &world.saved,
            &world.accounts,
            &world.running,
            2,
            &plans,
            Duration::from_millis(300),
        )
        .unwrap();

        let home = world.dir.path().join(".claude-personal");
        assert!(crate::sessions::transcript(&home, &plans, ID).is_some());
        assert!(!world.copied(ID).exists(), "the chat left its account");
    }

    #[test]
    fn a_found_chat_whose_start_failed_goes_along_to_the_new_folder() {
        let world = world();
        world.saved.give_found(2, Cli::Claude, ID);
        world.saved.found_tried(2, false);
        assert_eq!(world.saved.session_of(2, Cli::Claude), None);
        let plans = world.dir.path().join("plans");
        fs::create_dir_all(&plans).unwrap();
        let plans = plans.to_string_lossy().into_owned();

        move_within(
            &world.saved,
            &world.accounts,
            &world.running,
            2,
            &plans,
            Duration::from_millis(300),
        )
        .unwrap();

        let home = world.dir.path().join(".claude-personal");
        assert!(crate::sessions::transcript(&home, &plans, ID).is_some());
    }

    #[test]
    fn a_found_chat_that_goes_along_is_its_newest_copy_and_no_other_tabs() {
        for (newer_there, others) in [(true, false), (false, false), (false, true)] {
            let world = world();
            world.saved.give_found(2, Cli::Claude, ID);
            world.saved.found_tried(2, false);
            let plans = world.dir.path().join("plans");
            fs::create_dir_all(&plans).unwrap();
            let plans = plans.to_string_lossy().into_owned();
            let home = world.dir.path().join(".claude-personal");
            // Another tab resumed it in the new folder, or in a third one, and wrote more.
            let elsewhere = if newer_there {
                plans.as_str()
            } else {
                r"C:\work\third"
            };
            let project = home.join("projects").join(slug(elsewhere));
            fs::create_dir_all(&project).unwrap();
            thread::sleep(Duration::from_millis(30));
            fs::write(project.join(format!("{ID}.jsonl")), "newer").unwrap();
            if others {
                let mut tree = world.saved.load().unwrap().tree;
                let mut other = tree.tabs[0].clone();
                other.id = 3;
                tree.tabs.push(other);
                tree.next_id = 4;
                world.saved.save(tree).unwrap();
                world.saved.set_session(3, Cli::Claude, ID);
            }

            move_within(
                &world.saved,
                &world.accounts,
                &world.running,
                2,
                &plans,
                Duration::from_millis(300),
            )
            .unwrap();

            let there = crate::sessions::transcript(&home, &plans, ID);
            if others {
                assert_eq!(there, None, "it is the other tab's");
                continue;
            }
            let there = there.unwrap();
            assert_eq!(fs::read_to_string(&there).unwrap(), "newer");
            let files = fs::read_dir(there.parent().unwrap()).unwrap().count();
            assert_eq!(files, 1, "nothing was replaced");
        }
    }

    #[test]
    fn a_typed_chat_kept_while_a_move_waits_is_carried_from_its_own_folder() {
        for to_account in [false, true] {
            let world = world();
            let folder = |name: &str| {
                let dir = world.dir.path().join(name);
                fs::create_dir_all(&dir).unwrap();
                crate::sessions::on_disk_case(&dir.to_string_lossy())
            };
            let (own, plans) = (folder("own"), folder("plans"));
            let home = world.dir.path().join(".claude-personal");
            let project = home.join("projects").join(slug(&own));
            fs::create_dir_all(&project).unwrap();
            fs::write(project.join(format!("{NEWER_ID}.jsonl")), "typed").unwrap();
            let (saved, chat_folder) = (world.saved.clone(), own.clone());
            world.running.watching(
                2,
                thread::spawn(move || {
                    thread::sleep(Duration::from_millis(50));
                    let chat = crate::sessions::ChatId::new(Cli::Claude, NEWER_ID);
                    saved.keep_typed(2, chat, Some(&chat_folder));
                }),
            );

            let (home, folder) = if to_account {
                world.continue_to(1, true).unwrap();
                (world.dir.path().join(".claude-work"), &own)
            } else {
                move_within(
                    &world.saved,
                    &world.accounts,
                    &world.running,
                    2,
                    &plans,
                    Duration::from_secs(5),
                )
                .unwrap();
                (home, &plans)
            };

            let carried = crate::sessions::transcript(&home, folder, NEWER_ID);
            assert!(carried.is_some(), "to account: {to_account}");
        }
    }

    #[test]
    fn a_move_back_to_the_folder_a_typed_chat_left_stays() {
        let world = world();
        let folder = |name: &str| {
            let dir = world.dir.path().join(name);
            fs::create_dir_all(&dir).unwrap();
            crate::sessions::on_disk_case(&dir.to_string_lossy())
        };
        let (first, typed) = (folder("first"), folder("typed"));
        let mut tree = world.saved.load().unwrap().tree;
        for tab in &mut tree.tabs {
            tab.cwd = Some(first.clone());
        }
        world.saved.save(tree.clone()).unwrap();
        let chat = crate::sessions::ChatId::new(Cli::Claude, NEWER_ID);
        world.saved.keep_typed(2, chat, Some(&typed));

        move_to_folder(&world.saved, &world.accounts, &world.running, 2, &first).unwrap();
        // A quit before the page's next save.
        world.saved.flush();
        let on_disk = crate::saved::read_unlocked(&world.dir.path().join("app").join("tree.db"));
        assert_eq!(on_disk.unwrap().tabs[0].cwd.as_ref(), Some(&first));
        world.saved.save(tree).unwrap();

        assert_eq!(world.saved.tab(2).unwrap().cwd, Some(first));
    }

    #[test]
    fn a_folder_move_waits_for_a_running_chat_and_refuses_a_missing_folder() {
        let world = world();
        let plans = world.dir.path().join("plans");
        fs::create_dir_all(&plans).unwrap();
        let plans = plans.to_string_lossy().into_owned();
        let gone = world.dir.path().join("gone").to_string_lossy().into_owned();
        let moving = |folder: &str| {
            move_within(
                &world.saved,
                &world.accounts,
                &world.running,
                2,
                folder,
                Duration::from_millis(50),
            )
        };

        assert!(matches!(moving(&gone), Err(ContinueError::NoFolder)));
        assert!(matches!(moving("relative"), Err(ContinueError::NoFolder)));
        world.running.started(2);
        assert!(matches!(moving(&plans), Err(ContinueError::Running)));
    }

    #[test]
    fn a_reopen_waits_for_the_shell_and_its_chat_then_resumes_even_an_ended_chat() {
        let world = world();
        world.saved.set_ended(2, true);
        world.running.started(2);
        let reopen = || reopen_within(&world.saved, &world.running, 2, Duration::from_millis(50));

        assert!(matches!(reopen(), Err(ContinueError::Running)));
        assert!(world.saved.is_ended(2));
        world.running.ended(2);
        reopen().unwrap();

        assert!(!world.saved.is_ended(2));
        assert_eq!(world.saved.session_of(2, Cli::Claude).as_deref(), Some(ID));
    }

    #[test]
    fn a_chat_on_another_account_is_copied_to_the_tab_that_asked_for_it() {
        let world = world();
        let mut tree = world.saved.load().unwrap().tree;
        let mut shell = tree.tabs[0].clone();
        shell.id = 3;
        shell.program = "shell".to_owned();
        shell.account = Some(1);
        tree.tabs.push(shell);
        tree.next_id = 4;
        world.saved.save(tree).unwrap();
        let take =
            |tab, from| take_chat(&world.saved, &world.accounts, &world.running, tab, from, ID);

        assert!(matches!(take(2, 0), Err(ContinueError::SameAccount)));
        assert!(matches!(take(9, 0), Err(ContinueError::NoTab)));
        // A newer copy in another folder's project is the one taken, into the tab's own folder.
        let newer = world
            .dir
            .path()
            .join(".claude-personal")
            .join("projects")
            .join(slug(r"C:\work\moved"));
        fs::create_dir_all(&newer).unwrap();
        thread::sleep(Duration::from_millis(20));
        fs::write(newer.join(format!("{ID}.jsonl")), "{\"newest\":true}\n").unwrap();
        take(3, 0).unwrap();

        assert_eq!(
            fs::read_to_string(world.copied(ID)).unwrap(),
            "{\"newest\":true}\n"
        );
        let home = world.dir.path().join(".claude-personal");
        assert!(
            crate::sessions::transcript(&home, CWD, ID).is_some(),
            "the original stays"
        );
        assert!(matches!(
            take_chat(
                &world.saved,
                &world.accounts,
                &world.running,
                3,
                0,
                "not-an-id"
            ),
            Err(ContinueError::Carry(CarryError::Missing))
        ));
    }

    #[test]
    fn a_stopped_chat_is_copied_to_a_signed_in_account() {
        let world = world();

        world.continue_to(1, true).unwrap();

        assert!(world.copied(ID).is_file());
    }

    #[test]
    fn a_running_chat_is_refused() {
        let world = world();
        world.running.started(2);

        assert!(matches!(
            world.continue_to(1, true),
            Err(ContinueError::Running)
        ));
        assert!(!world.copied(ID).exists());
    }

    #[test]
    fn a_chat_closed_a_moment_ago_waits_for_its_program_to_end() {
        let world = world();
        world.running.started(2);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(10));
                world.running.ended(2);
            });
            assert!(world.continue_to(1, true).is_ok());
        });
    }

    static LEFT_RUNNING: AtomicUsize = AtomicUsize::new(0);

    fn below_for_a_while(_: u32, _: u64) -> Vec<u32> {
        if LEFT_RUNNING.load(Ordering::SeqCst) == 0 {
            return Vec::new();
        }
        LEFT_RUNNING.fetch_sub(1, Ordering::SeqCst);
        vec![99]
    }

    fn below_for_ever(_: u32, _: u64) -> Vec<u32> {
        vec![99]
    }

    #[test]
    fn a_program_left_running_by_a_wrapper_is_waited_for() {
        LEFT_RUNNING.store(2, Ordering::SeqCst);
        let world = world_with(RunningTabs::with(Probes {
            below: below_for_a_while,
            is_running: nothing_running,
            running_by: |_, _| false,
            stop: stop_nothing,
        }));
        world.running.started(2);
        world.running.spawned(2, 7, 0);
        world.running.ended(2);

        assert!(world.continue_to(1, true).is_ok());
        assert_eq!(LEFT_RUNNING.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_program_that_never_ends_below_a_wrapper_is_refused() {
        let world = world_with(RunningTabs::with(Probes {
            below: below_for_ever,
            is_running: nothing_running,
            running_by: |_, _| false,
            stop: stop_nothing,
        }));
        world.running.started(2);
        world.running.spawned(2, 7, 0);
        world.running.ended(2);

        assert!(matches!(
            world.continue_to(1, true),
            Err(ContinueError::Running)
        ));
        assert!(!world.copied(ID).exists());
    }

    static STOPPED: AtomicBool = AtomicBool::new(false);
    static STOPPED_SINCE: AtomicUsize = AtomicUsize::new(0);

    fn below_until_stopped(_: u32, _: u64) -> Vec<u32> {
        if STOPPED.load(Ordering::SeqCst) {
            Vec::new()
        } else {
            vec![99]
        }
    }

    fn stop_and_record(pid: u32, since: u64) {
        assert_eq!(pid, 99);
        STOPPED_SINCE.store(usize::try_from(since).unwrap(), Ordering::SeqCst);
        STOPPED.store(true, Ordering::SeqCst);
    }

    static NEVER_STOPPED: AtomicBool = AtomicBool::new(false);

    fn stop_must_not_run(_: u32, _: u64) {
        NEVER_STOPPED.store(true, Ordering::SeqCst);
    }

    fn root_pid_taken_again(pid: u32) -> bool {
        pid == 7
    }

    #[test]
    fn a_root_pid_taken_by_another_program_is_never_used_to_stop_anything() {
        let world = world_with(RunningTabs::with(Probes {
            below: below_for_ever,
            is_running: root_pid_taken_again,
            running_by: |_, _| false,
            stop: stop_must_not_run,
        }));
        world.running.started(2);
        world.running.spawned(2, 7, 1_234);
        world.running.ended(2);

        assert!(matches!(
            world.continue_to(1, true),
            Err(ContinueError::Running)
        ));
        assert!(!NEVER_STOPPED.load(Ordering::SeqCst));
    }

    #[test]
    fn what_a_stopped_chat_left_running_is_ended_after_a_grace_so_the_move_goes_on() {
        let world = world_with(RunningTabs::with(Probes {
            below: below_until_stopped,
            is_running: nothing_running,
            running_by: |_, _| false,
            stop: stop_and_record,
        }));
        world.running.started(2);
        world.running.spawned(2, 7, 1_234);
        world.running.ended(2);

        // A wait well past the grace, so a slow runner still sees the move finish.
        let moved = continue_within(
            &world.saved,
            &world.accounts,
            &world.running,
            |_| Ok(true),
            2,
            1,
            Duration::from_secs(10),
        );

        assert!(moved.is_ok(), "{moved:?}");
        assert_eq!(STOPPED_SINCE.load(Ordering::SeqCst), 1_234);
        assert!(world.copied(ID).is_file());
    }

    static TREE_HELD: AtomicBool = AtomicBool::new(false);
    static TREE_POLLED: AtomicBool = AtomicBool::new(false);

    type Event = fn(&RunningTabs, TabId);

    fn below_while_held(_: u32, _: u64) -> Vec<u32> {
        TREE_POLLED.store(true, Ordering::SeqCst);
        if TREE_HELD.load(Ordering::SeqCst) {
            vec![99]
        } else {
            Vec::new()
        }
    }

    #[test]
    fn starts_and_ends_during_the_tree_wait_are_counted() {
        let world = world_with(RunningTabs::with(Probes {
            below: below_while_held,
            is_running: nothing_running,
            running_by: |_, _| false,
            stop: stop_nothing,
        }));
        world.running.started(2);
        world.running.spawned(2, 7, 0);
        world.running.ended(2);
        let during_the_wait = |events: &[Event]| {
            TREE_HELD.store(true, Ordering::SeqCst);
            TREE_POLLED.store(false, Ordering::SeqCst);
            thread::scope(|scope| {
                scope.spawn(|| {
                    // The events wait for the tree wait to begin, not for a guess at how long that takes.
                    let begun = Instant::now() + Duration::from_secs(20);
                    while !TREE_POLLED.load(Ordering::SeqCst) && Instant::now() < begun {
                        thread::sleep(Duration::from_millis(1));
                    }
                    for event in events {
                        event(&world.running, 2);
                    }
                    TREE_HELD.store(false, Ordering::SeqCst);
                });
                // Far past any scheduling delay, since the hold ends on its own once the events are in.
                continue_within(
                    &world.saved,
                    &world.accounts,
                    &world.running,
                    |_| Ok(true),
                    2,
                    1,
                    Duration::from_secs(20),
                )
            })
        };

        let restarted = during_the_wait(&[RunningTabs::started as Event]);
        assert!(matches!(restarted, Err(ContinueError::Running)));
        assert!(!world.copied(ID).exists());

        world.running.ended(2);
        // Ended before its pid was read, so it left no root or watcher behind.
        let came_and_went = during_the_wait(&[RunningTabs::started as Event, RunningTabs::ended]);
        assert!(matches!(came_and_went, Err(ContinueError::Running)));
        assert!(!world.copied(ID).exists());

        let quiet = during_the_wait(&[]);
        assert!(quiet.is_ok(), "an end was lost: {quiet:?}");
        assert!(world.copied(ID).is_file());
    }

    #[test]
    fn a_watchers_last_word_lands_before_the_chat_id_is_read() {
        let world = world();
        let done = Arc::new(AtomicBool::new(false));
        let finished = Arc::clone(&done);
        let saved = world.saved.clone();
        world.running.watching(
            2,
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(50));
                saved.set_session(2, Cli::Claude, NEWER_ID);
                finished.store(true, Ordering::SeqCst);
            }),
        );

        world.continue_to(1, true).unwrap();

        assert!(done.load(Ordering::SeqCst));
        assert!(world.copied(NEWER_ID).is_file());
        assert!(!world.copied(ID).exists());
    }

    #[test]
    fn a_watcher_that_never_ends_fails_the_move_after_the_wait() {
        let world = world();
        let (release, held) = std::sync::mpsc::channel::<()>();
        world.running.watching(
            2,
            thread::spawn(move || {
                let _ = held.recv();
            }),
        );
        let started = Instant::now();

        let result = world.continue_to(1, true);

        assert!(matches!(result, Err(ContinueError::Running)), "{result:?}");
        assert!(started.elapsed() < Duration::from_secs(3));
        assert!(!world.copied(ID).exists());
        release.send(()).unwrap();
        assert!(
            world.continue_to(1, true).is_ok(),
            "the kept watcher was waited for"
        );
    }

    #[test]
    fn a_second_move_of_the_same_tab_is_refused_while_the_first_runs() {
        let world = world();
        let first = world.running.begin_move(2);

        assert!(first.is_some());
        assert!(matches!(
            world.continue_to(1, true),
            Err(ContinueError::Busy)
        ));
        drop(first);
        assert!(world.continue_to(1, true).is_ok());
    }

    #[test]
    fn a_moved_chat_is_no_longer_ended_and_a_refused_one_still_is() {
        let world = world();
        assert!(world.saved.set_ended(2, true));

        assert!(world.continue_to(1, false).is_err());
        assert!(world.saved.is_ended(2));

        world.continue_to(1, true).unwrap();
        assert!(!world.saved.is_ended(2));
    }

    #[test]
    fn a_signed_out_target_is_refused_by_name() {
        let world = world();

        let result = world.continue_to(1, false);

        assert!(matches!(result, Err(ContinueError::SignedOut(name)) if name == "work"));
        assert!(!world.copied(ID).exists());
    }

    #[test]
    fn a_target_with_an_older_copy_gets_the_chat_and_keeps_the_old_one() {
        let world = world();
        fs::create_dir_all(world.copied(ID).parent().unwrap()).unwrap();
        fs::write(world.copied(ID), "older copy").unwrap();

        world.continue_to(1, true).unwrap();

        assert_eq!(
            fs::read_to_string(world.copied(ID)).unwrap(),
            "{\"fake\":\"chat\"}\n"
        );
        let kept = world.copied(ID).with_extension("jsonl.cerberus-old");
        assert_eq!(fs::read_to_string(kept).unwrap(), "older copy");
    }

    #[test]
    fn the_account_the_tab_already_runs_on_is_refused() {
        let world = world();

        assert!(matches!(
            world.continue_to(0, true),
            Err(ContinueError::SameAccount)
        ));
    }

    #[test]
    fn a_tab_with_no_saved_chat_is_refused() {
        let world = world();
        let mut tree = world.saved.load().unwrap().tree;
        tree.tabs[0].id = 3;
        tree.next_id = 4;
        world.saved.save(tree).unwrap();

        let result = continue_within(
            &world.saved,
            &world.accounts,
            &world.running,
            |_| Ok(true),
            3,
            1,
            Duration::ZERO,
        );

        assert!(matches!(result, Err(ContinueError::NoChat)));
    }
}
