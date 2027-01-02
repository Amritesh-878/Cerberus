use std::sync::{Condvar, Mutex, PoisonError};
#[cfg(windows)]
use std::thread;
use std::time::Duration;

use super::lock;

/// Set once the program has really exited, so a close can wait for it.
#[derive(Default)]
pub struct Ended {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    done: bool,
    /// Something waits for the program to be gone, so its close gives it no time beyond the first.
    needed: bool,
}

impl Ended {
    pub fn set(&self) {
        lock(&self.state).done = true;
        self.changed.notify_all();
    }

    pub fn is_set(&self) -> bool {
        lock(&self.state).done
    }

    pub fn need(&self) {
        lock(&self.state).needed = true;
        self.changed.notify_all();
    }

    /// Whether the program has exited, waiting up to `wait` for it.
    pub fn wait(&self, wait: Duration) -> bool {
        self.wait_while(wait, |state| !state.done)
    }

    /// The same, but gives up at once when something needs the program gone, now or during the wait.
    #[cfg(any(windows, test))]
    pub fn wait_unless_needed(&self, wait: Duration) -> bool {
        self.wait_while(wait, |state| !state.done && !state.needed)
    }

    fn wait_while(&self, wait: Duration, go_on: impl Fn(&State) -> bool) -> bool {
        let (state, _) = self
            .changed
            .wait_timeout_while(lock(&self.state), wait, |state| go_on(state))
            .unwrap_or_else(PoisonError::into_inner);
        state.done
    }
}

/// How often a wait that returned with the program still running looks again.
#[cfg(windows)]
const RECHECK: Duration = Duration::from_millis(500);

/// Waits until the program has really exited and returns its code; a wait that fails early is never taken for an exit.
#[cfg(windows)]
pub fn wait_for_exit(child: &mut (dyn portable_pty::Child + Send + Sync)) -> Option<u32> {
    loop {
        let waited = child.wait();
        if child.process_id().is_some_and(still_running) {
            eprintln!("pty: a wait returned while its program still runs: {waited:?}");
            thread::sleep(RECHECK);
            continue;
        }
        if let Err(e) = &waited {
            eprintln!("pty: a wait failed and the program's exit is unconfirmed: {e}");
        }
        return waited.ok().map(|status| status.exit_code());
    }
}

/// A `waitpid` that succeeds has reaped the program; one that fails is checked, so a program still running is waited for again.
#[cfg(unix)]
pub fn wait_for_exit(child: &mut (dyn portable_pty::Child + Send + Sync)) -> Option<u32> {
    loop {
        match child.wait() {
            Ok(status) => return Some(status.exit_code()),
            // Unreaped, its pid is still its own, so the check cannot hit another program.
            Err(e)
                if child
                    .process_id()
                    .is_some_and(crate::sessions::procs::is_running) =>
            {
                eprintln!("pty: a wait failed while its program still runs: {e}");
                std::thread::sleep(Duration::from_millis(500));
            }
            Err(e) => {
                eprintln!("pty: a wait failed and the program's exit is unconfirmed: {e}");
                return None;
            }
        }
    }
}

// The child's own handle is still open, so its pid cannot belong to another process yet.
#[cfg(windows)]
fn still_running(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };

    // SAFETY: a handle this function opens, waits on for no time and closes.
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if process.is_null() {
            eprintln!(
                "pty: program {pid} could not be checked, so its exit is unconfirmed: {}",
                std::io::Error::last_os_error()
            );
            return false;
        }
        let running = WaitForSingleObject(process, 0) == WAIT_TIMEOUT;
        CloseHandle(process);
        running
    }
}

/// Ends what is left of a program's tree once closing its terminal did not: every process it started, then itself.
#[cfg(windows)]
pub fn stop_tree(pid: u32, since_ms: u64, root: impl FnOnce()) -> bool {
    HeldTree::below(pid, since_ms).end(root)
}

/// What a program had started, held open so it is still found once the program itself is gone.
#[cfg(windows)]
pub struct HeldTree {
    below: Vec<Held>,
    unverified: Vec<Held>,
    unknown: Vec<u32>,
}

#[cfg(windows)]
impl HeldTree {
    pub fn below(pid: u32, since_ms: u64) -> Self {
        use crate::sessions::procs::descendants;

        // Opened first, since a child whose parent is gone is found by no later walk; a held handle keeps its pid from reuse.
        let (below, unknown): (Vec<_>, Vec<_>) = descendants(pid, since_ms)
            .into_iter()
            .map(|child| Held::open(child, since_ms))
            .partition(Result::is_ok);
        // Listed again with the handles open: a pid reused before its open has another parent and drops out here.
        // A failed listing comes back empty, so what drops out is reported unconfirmed, never ended unverified.
        let still = descendants(pid, since_ms);
        let (below, unverified) = below
            .into_iter()
            .flatten()
            .partition(|child: &Held| still.contains(&child.pid));
        Self {
            below,
            unverified,
            unknown: unknown
                .into_iter()
                .filter_map(Result::err)
                .flatten()
                .collect(),
        }
    }

    /// Ends the program with `root`, then all it had started; true once they are gone.
    pub fn end(self, root: impl FnOnce()) -> bool {
        root();
        for child in &self.below {
            child.terminate();
        }
        let deadline = std::time::Instant::now() + CHILDREN_WAIT;
        let mut left: Vec<u32> = self
            .below
            .iter()
            .filter(|child| !child.wait_until(deadline))
            .map(|child| child.pid)
            .collect();
        left.extend(self.unknown);
        left.extend(
            self.unverified
                .iter()
                .filter(|child| !child.wait_until(std::time::Instant::now()))
                .map(|child| child.pid),
        );
        if !left.is_empty() {
            eprintln!("pty: a closed tab's program may have left these running: {left:?}");
        }
        left.is_empty()
    }
}

/// How long the ended processes of a tree have, together, to be gone before the close reports them.
#[cfg(windows)]
const CHILDREN_WAIT: Duration = Duration::from_secs(2);

/// A process of the tree, held open from before it is ended until it is confirmed gone.
#[cfg(windows)]
struct Held {
    pid: u32,
    handle: windows_sys::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
impl Held {
    /// The process if it started with the tab; `Err(Some(pid))` when its state cannot be read, `Err(None)` when it is gone or not the tab's.
    fn open(pid: u32, since_ms: u64) -> Result<Self, Option<u32>> {
        use windows_sys::Win32::Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, GetLastError};
        use windows_sys::Win32::System::Threading::{
            OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
        };

        let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE;
        // SAFETY: a handle this function opens, and closes unless it hands it to `Held`, which closes it on drop.
        unsafe {
            let handle = OpenProcess(access, 0, pid);
            if handle.is_null() {
                let gone = GetLastError() == ERROR_INVALID_PARAMETER;
                return Err((!gone).then_some(pid));
            }
            match crate::sessions::procs::created_ms(handle) {
                Some(created) if created >= since_ms => Ok(Self { pid, handle }),
                Some(_) => {
                    CloseHandle(handle);
                    Err(None)
                }
                None => {
                    CloseHandle(handle);
                    Err(Some(pid))
                }
            }
        }
    }

    fn terminate(&self) {
        // SAFETY: the handle is open and was checked to be this tree's process.
        unsafe { windows_sys::Win32::System::Threading::TerminateProcess(self.handle, 1) };
    }

    fn wait_until(&self, deadline: std::time::Instant) -> bool {
        use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
        use windows_sys::Win32::System::Threading::WaitForSingleObject;

        let left = deadline.saturating_duration_since(std::time::Instant::now());
        let millis = u32::try_from(left.as_millis()).unwrap_or(u32::MAX);
        // SAFETY: waits on a handle this value keeps open.
        unsafe { WaitForSingleObject(self.handle, millis) == WAIT_OBJECT_0 }
    }
}

#[cfg(windows)]
impl Drop for Held {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by `Held::open` and is closed only here.
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.handle) };
    }
}

/// TERM, then KILL, to the program's process group (it leads its own) for as long as any of it keeps running.
#[cfg(unix)]
pub fn stop_tree(pid: u32, _since_ms: u64, _root: impl FnOnce()) -> bool {
    let Ok(group) = libc::pid_t::try_from(pid) else {
        return true;
    };
    // SAFETY: signals only; while any member is alive the group's id cannot belong to another program.
    let group_alive = || unsafe { libc::killpg(group, 0) } == 0;
    if !group_alive() {
        return true;
    }
    // SAFETY: as above.
    unsafe { libc::killpg(group, libc::SIGTERM) };
    // The root's exit does not end the wait early: the rest of its group may still be running.
    let deadline = std::time::Instant::now() + super::TERM_GRACE;
    while group_alive() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    if group_alive() {
        // SAFETY: as above.
        unsafe { libc::killpg(group, libc::SIGKILL) };
    }
    // KILL cannot be caught or ignored.
    true
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::thread;
    use std::time::Instant;

    use super::*;

    #[test]
    fn a_wait_returns_as_soon_as_the_program_ends() {
        let ended = Arc::new(Ended::default());
        let setter = Arc::clone(&ended);
        let started = Instant::now();
        let handle = thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            setter.set();
        });

        assert!(ended.wait(Duration::from_secs(10)));
        assert!(started.elapsed() < Duration::from_secs(5));
        handle.join().unwrap();
    }

    #[test]
    fn a_wait_gives_up_after_its_time() {
        let ended = Ended::default();

        assert!(!ended.wait(Duration::from_millis(30)));
        assert!(!ended.is_set());
    }

    #[test]
    fn a_wait_ends_early_once_the_program_is_needed_gone_before_or_during_it() {
        let ended = Arc::new(Ended::default());
        let needer = Arc::clone(&ended);
        let started = Instant::now();
        let handle = thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            needer.need();
        });

        assert!(!ended.wait_unless_needed(Duration::from_secs(10)));
        assert!(!ended.wait_unless_needed(Duration::from_secs(10)));
        assert!(started.elapsed() < Duration::from_secs(5));
        handle.join().unwrap();
        ended.set();
        assert!(ended.wait_unless_needed(Duration::ZERO));
    }
}
