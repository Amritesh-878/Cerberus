use std::sync::{Condvar, Mutex, PoisonError};
#[cfg(windows)]
use std::thread;
use std::time::Duration;

use super::lock;

/// Set once the program has really exited, so a close can wait for it.
#[derive(Default)]
pub struct Ended {
    done: Mutex<bool>,
    changed: Condvar,
}

impl Ended {
    pub fn set(&self) {
        *lock(&self.done) = true;
        self.changed.notify_all();
    }

    #[cfg(any(unix, test))]
    pub fn is_set(&self) -> bool {
        *lock(&self.done)
    }

    /// Whether the program has exited, waiting up to `wait` for it.
    pub fn wait(&self, wait: Duration) -> bool {
        let done = lock(&self.done);
        let (done, _) = self
            .changed
            .wait_timeout_while(done, wait, |done| !*done)
            .unwrap_or_else(PoisonError::into_inner);
        *done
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
        return waited.ok().map(|status| status.exit_code());
    }
}

/// `waitpid` returns only once the program has exited and reaps it, so its pid may already be another's.
#[cfg(unix)]
pub fn wait_for_exit(child: &mut (dyn portable_pty::Child + Send + Sync)) -> Option<u32> {
    child.wait().ok().map(|status| status.exit_code())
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
            return false;
        }
        let running = WaitForSingleObject(process, 0) == WAIT_TIMEOUT;
        CloseHandle(process);
        running
    }
}

/// Ends what is left of a program's tree once closing its terminal did not: every process it started, then itself.
#[cfg(windows)]
pub fn stop_tree(pid: u32, since_ms: u64, root: impl FnOnce(), _ended: &Ended) {
    use crate::sessions::procs::{descendants, stop_since};

    // Listed first, since a child whose parent is gone is found by no later walk.
    let below = descendants(pid, since_ms);
    root();
    for child in below {
        stop_since(child, since_ms);
    }
}

/// TERM, then KILL, to the program's process group (it leads its own) for as long as it keeps running.
#[cfg(unix)]
pub fn stop_tree(pid: u32, _since_ms: u64, _root: impl FnOnce(), ended: &Ended) {
    let Ok(group) = libc::pid_t::try_from(pid) else {
        return;
    };
    for (signal, grace) in [
        (libc::SIGTERM, super::TERM_GRACE),
        (libc::SIGKILL, Duration::ZERO),
    ] {
        if ended.is_set() {
            return;
        }
        // SAFETY: sends a signal and touches no memory; a group that is gone makes it fail harmlessly.
        unsafe { libc::killpg(group, signal) };
        if ended.wait(grace) {
            return;
        }
    }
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
}
