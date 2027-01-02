//! Starting, stopping and restarting a service's runs, and passing their output on.

use std::path::PathBuf;
use std::sync::{Arc, MutexGuard, OnceLock, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant};

use crate::pty::{SessionId, SpawnRequest};
use crate::services::backoff::Next;
use crate::services::folders::{Place, real};
use crate::services::store::{Service, ServiceId};
use crate::services::tree::{Tree, shell_args};
use crate::services::url::{Finder, Rule};
use crate::services::{Cause, Cut, Inner, Phase, ServiceView, State, View, Watcher};

const CURSOR_QUERY: &[u8] = b"\x1b[6n";
const CURSOR_ANSWER: &[u8] = b"\x1b[1;1R";
pub(super) const COLS: u16 = 120;
const ROWS: u16 = 40;
// Dim, so a viewer can tell runs apart in the replayed output.
const STARTED: &[u8] = b"\x1b[2m--- started ---\x1b[0m\r\n";
/// The same without spaces, as the search for secrets reads it.
pub(super) const RUN_BEGINS: &str = "---started---";

/// Counts a start as answered however its launch ends, so a quit waiting on it is never stuck.
pub(super) struct Landing<'a>(pub(super) &'a Inner);

impl Drop for Landing<'_> {
    fn drop(&mut self) {
        self.0.state().landing -= 1;
        self.0.landed.notify_all();
    }
}

/// A service's folder as it was saved, and where that led on disk.
pub(super) struct Leads {
    saved: Option<PathBuf>,
    to: Option<PathBuf>,
}

/// The service's folder is another one than was looked up.
#[derive(Debug)]
pub(super) struct Edited;

impl Inner {
    pub(super) fn state(&self) -> MutexGuard<'_, State> {
        // Every change leaves the state whole, so a panic elsewhere does not spoil it.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn view_of(&self, state: &State) -> View {
        View {
            folded: state.saved.folded,
            services: state
                .saved
                .services
                .iter()
                .map(|s| {
                    let run = state.runs.get(&s.id);
                    ServiceView {
                        id: s.id,
                        name: s.name.clone(),
                        phase: run.map_or(Phase::Stopped, |r| r.phase),
                        url: run.and_then(|r| r.url.clone()),
                        folder: s.folder.clone(),
                        shell: s.shell.clone(),
                        start_with_app: s.start_with_app,
                        restart: s.restart,
                        small: s.small,
                        problem: run.and_then(|r| r.problem.clone()),
                    }
                })
                .collect(),
        }
    }

    pub(super) fn view(&self) -> View {
        let state = self.state();
        self.view_of(&state)
    }

    pub(super) fn changed(&self) -> View {
        let view = self.view();
        self.moved.notify_all();
        self.sink.changed(view.clone());
        view
    }

    pub(super) fn stop(&self, id: ServiceId) {
        let cut = self.state().cut(id);
        if let Some(cut) = cut {
            self.end(cut);
        }
    }

    /// Stops it only while it runs in `place`; whether it was on, or `None` when it has moved or gone.
    pub(super) fn stop_in(&self, id: ServiceId, place: &Place) -> Option<bool> {
        let (was_on, cut) = {
            let mut state = self.state();
            if !state.is_in(id, place) {
                return None;
            }
            (state.runs.get(&id)?.phase.is_on(), state.cut(id)?)
        };
        self.end(cut);
        Some(was_on)
    }

    /// Ends what a run held, with no lock held, since that waits for its programs.
    pub(super) fn end(&self, (session, tree): Cut) {
        if let Some(tree) = tree {
            self.endings.end(tree);
            self.state().ending -= 1;
            self.landed.notify_all();
        }
        if let Some(session) = session {
            self.pty.kill(session);
        }
    }

    /// Looked up on disk, so with no lock held; `None` when the service is gone.
    pub(super) fn leads_to(&self, id: ServiceId) -> Option<Leads> {
        let saved = {
            let state = self.state();
            let service = state.saved.services.iter().find(|s| s.id == id)?;
            service.folder.clone()
        };
        Some(Leads {
            to: real(saved.as_deref().unwrap_or(&self.home)),
            saved,
        })
    }

    /// The new run's generation, or `None` when nothing was begun.
    pub(super) fn launch(inner: &Arc<Inner>, id: ServiceId, cause: Cause) -> Option<u64> {
        let (service, generation, cut) = loop {
            let leads = inner.leads_to(id)?;
            // Only an edit of its folder in between makes it look again.
            if let Ok(begun) = inner.begin(id, cause, &leads) {
                break begun?;
            }
        };
        let _landing = Landing(inner);
        inner.end(cut);
        if !matches!(cause, Cause::Again(_)) {
            inner.sink.end_closing();
        }
        let request = match inner.request(&service) {
            Ok(request) => request,
            Err(problem) => {
                inner.failed(id, generation, problem);
                return Some(generation);
            }
        };
        // Output credit goes back at once: nothing waits on a webview to draw it.
        let session_of: Arc<OnceLock<SessionId>> = Arc::default();
        let (out, ended) = (Arc::downgrade(inner), Arc::downgrade(inner));
        let acked = Arc::clone(&session_of);
        let spawned = inner.pty.spawn(
            &request,
            move |bytes| {
                let Some(inner) = out.upgrade() else {
                    return;
                };
                let asks_cursor = contains(&bytes, CURSOR_QUERY);
                inner.output(id, generation, &bytes);
                let session = acked.get().copied().or_else(|| session_soon(&acked));
                if let Some(session) = session {
                    inner.pty.ack(session, bytes.len());
                    // No terminal draws a service, so this answers in its place, or ConPTY waits forever.
                    if asks_cursor {
                        let _ = inner.pty.write(session, CURSOR_ANSWER);
                    }
                }
            },
            move |exit| {
                if let Some(inner) = ended.upgrade() {
                    Inner::exited(&inner, id, generation, exit.code);
                }
            },
            // A service's output is only logged, so one that goes quiet is left to its own exit.
            || {},
        );
        match spawned {
            Ok(session) => {
                let _ = session_of.set(session);
                inner.started(id, generation, session);
            }
            Err(e) => inner.failed(id, generation, e.to_string()),
        }
        Some(generation)
    }

    /// Marks a new run; `None` when the service is gone or already on. One lock for the look and the mark, so two starts at once are one.
    /// `leads` was looked up before this; an error when the service's folder has been edited since.
    pub(super) fn begin(
        &self,
        id: ServiceId,
        cause: Cause,
        leads: &Leads,
    ) -> Result<Option<(Service, u64, Cut)>, Edited> {
        let mut state = self.state();
        let service = state.saved.services.iter().find(|s| s.id == id);
        if service.is_some_and(|s| s.folder != leads.saved) {
            return Err(Edited);
        }
        Ok(Self::begin_in(&mut state, id, cause, leads.to.clone()))
    }

    fn begin_in(
        state: &mut State,
        id: ServiceId,
        cause: Cause,
        leads_to: Option<PathBuf>,
    ) -> Option<(Service, u64, Cut)> {
        if state.closing {
            return None;
        }
        let service = state.saved.services.iter().find(|s| s.id == id)?.clone();
        let run = state.runs.get_mut(&id)?;
        let is_on = matches!(run.phase, Phase::Starting | Phase::Running);
        match cause {
            Cause::Asked if is_on => return None,
            Cause::Asked => run.backoff.reset(),
            Cause::Chat { place, .. }
                if service.folder != place.saved || leads_to.as_ref() != Some(&place.real) =>
            {
                return None;
            }
            Cause::Chat { again: false, .. } if is_on => return None,
            Cause::Chat { .. } => run.backoff.reset(),
            Cause::Again(ended) => {
                if run.generation != ended || run.phase != Phase::Restarting {
                    return None;
                }
            }
        }
        let cut = run.cut();
        if leads_to.is_some() && run.folder != leads_to {
            // As after an edited folder: what it printed elsewhere is not for this one's chats.
            if run.folder.is_some() {
                run.forget();
            }
            run.folder = leads_to;
        }
        run.phase = Phase::Starting;
        run.problem = None;
        run.started = Instant::now();
        run.finder = Finder::new(Rule::for_command(service.command.text()));
        run.output.push(STARTED);
        if !run.commands.contains(&service.command) {
            run.commands.push(service.command.clone());
        }
        let generation = run.generation;
        let watched: Vec<&Watcher> = state
            .watchers
            .values()
            .filter(|(service, _)| *service == id)
            .map(|(_, send)| send)
            .collect();
        for send in watched {
            send(STARTED);
        }
        state.landing += 1;
        state.ending += usize::from(cut.1.is_some());
        Some((service, generation, cut))
    }

    pub(super) fn request(&self, service: &Service) -> Result<SpawnRequest, String> {
        let shell = self
            .sink
            .shell(service.shell.as_deref())
            .ok_or("no shell is installed to run it in")?;
        let program = shell.program.clone().ok_or("its shell is not installed")?;
        let args = shell_args(&shell.id, &shell.args, service.command.text())
            .map_err(|e| e.to_string())?;
        let cwd = service.folder.clone().unwrap_or_else(|| self.home.clone());
        Ok(SpawnRequest {
            program,
            args,
            cwd: Some(cwd.to_string_lossy().into_owned()),
            cols: COLS,
            rows: ROWS,
            claude_config_dir: None,
            env: Vec::new(),
            dirs: Vec::new(),
            tab_env: Vec::new(),
            owner: None,
        })
    }

    pub(super) fn started(&self, id: ServiceId, generation: u64, session: SessionId) {
        let pid = self.pty.pid(session);
        let mut state = self.state();
        let current = state.runs.get_mut(&id).filter(|r| {
            r.generation == generation && matches!(r.phase, Phase::Starting | Phase::Running)
        });
        let Some(run) = current else {
            // Stopped, or already exited, while it was starting: the app may be quitting, so its tree goes at once, with no grace.
            drop(state);
            if let Some(Ok(tree)) = pid.map(Tree::adopt) {
                drop(tree);
            }
            self.pty.kill(session);
            return;
        };
        run.session = Some(session);
        // A tree that can't be adopted still has its shell ended by Stop; only its children could stay.
        run.tree = pid.and_then(|pid| match Tree::adopt(pid) {
            Ok(tree) => Some(tree),
            Err(e) => {
                eprintln!("services: could not hold service {id}'s processes together: {e}");
                None
            }
        });
    }

    pub(super) fn failed(&self, id: ServiceId, generation: u64, problem: String) {
        {
            let mut state = self.state();
            if let Some(run) = state
                .runs
                .get_mut(&id)
                .filter(|r| r.generation == generation)
            {
                run.phase = Phase::Stopped;
                run.problem = Some(problem);
            }
        }
        self.changed();
    }

    pub(super) fn output(&self, id: ServiceId, generation: u64, bytes: &[u8]) {
        let found = {
            let mut state = self.state();
            let State { runs, watchers, .. } = &mut *state;
            let Some(run) = runs.get_mut(&id).filter(|r| r.generation == generation) else {
                return;
            };
            run.output.push(bytes);
            for (service, send) in watchers.values() {
                if *service == id {
                    send(bytes);
                }
            }
            let url = run.finder.feed(bytes);
            let first_output = run.phase == Phase::Starting;
            if first_output {
                run.phase = Phase::Running;
            }
            if let Some(url) = &url {
                run.url = Some(url.clone());
            }
            first_output || url.is_some()
        };
        if found {
            self.changed();
        }
    }

    pub(super) fn exited(inner: &Arc<Inner>, id: ServiceId, generation: u64, code: Option<u32>) {
        let next = {
            let mut state = inner.state();
            let restart = state
                .saved
                .services
                .iter()
                .find(|s| s.id == id)
                .is_some_and(|s| s.restart);
            let Some(run) = state
                .runs
                .get_mut(&id)
                .filter(|r| r.generation == generation)
            else {
                // Stop or a newer start caused this exit.
                return;
            };
            run.session = None;
            run.exit = Some((generation, code));
            // Ends whatever the exited shell left behind.
            run.tree = None;
            run.url = None;
            let next = if restart {
                run.backoff.exited(Instant::now(), run.started.elapsed())
            } else {
                Next::Crashed
            };
            run.phase = match next {
                Next::RestartIn(_) => Phase::Restarting,
                Next::Crashed if restart => Phase::Crashed,
                Next::Crashed => Phase::Stopped,
            };
            next
        };
        inner.changed();
        if let Next::RestartIn(wait) = next {
            Self::restart_after(inner, id, generation, wait);
        }
    }

    pub(super) fn restart_after(
        inner: &Arc<Inner>,
        id: ServiceId,
        generation: u64,
        wait: Duration,
    ) {
        let weak: Weak<Inner> = Arc::downgrade(inner);
        let timer = thread::Builder::new().spawn(move || {
            thread::sleep(wait);
            let Some(inner) = weak.upgrade() else {
                return;
            };
            if Inner::launch(&inner, id, Cause::Again(generation)).is_some() {
                inner.changed();
            }
        });
        if timer.is_err() {
            inner.failed(id, generation, "could not wait to restart it".into());
        }
    }
}

fn contains(bytes: &[u8], part: &[u8]) -> bool {
    bytes.windows(part.len()).any(|w| w == part)
}

// Output can beat `spawn`'s return by a moment; the session id follows right after.
fn session_soon(session: &OnceLock<SessionId>) -> Option<SessionId> {
    for _ in 0..200 {
        if let Some(&id) = session.get() {
            return Some(id);
        }
        thread::sleep(Duration::from_millis(5));
    }
    None
}
