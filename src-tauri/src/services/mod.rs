//! Services: named background programs Cerberus runs in a hidden terminal, restarts and lists.

pub mod app;
mod backoff;
pub mod chat;
#[cfg(test)]
mod chat_tests;
pub mod folders;
mod lines;
mod mask;
mod output;
mod run;
pub mod store;
#[cfg(test)]
mod tests;
mod tree;
mod url;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::programs::ProgramChoice;
use crate::pty::{PtyManager, SessionId};
use crate::saved::TabId;
use crate::services::backoff::Backoff;
use crate::services::chat::{Did, START_WAIT};
use crate::services::folders::Place;
use crate::services::output::Output;
use crate::services::store::{Command, Draft, Saved, ServiceId, Store, StoreError};
use crate::services::tree::{Endings, Tree};
use crate::services::url::{Finder, Rule};

/// What services need from the rest of the app.
pub trait Sink: Send + Sync + 'static {
    fn changed(&self, view: View);
    /// The shell to run in: the service's own pick if installed, else the Shell setting's.
    fn shell(&self, wanted: Option<&str>) -> Option<ProgramChoice>;
    /// Before a start someone asked for: what closed tabs still shut down ends now, as it may hold the same port.
    fn end_closing(&self) {}
    /// A tab's chat started or stopped it, so its row can say so.
    fn by_chat(&self, service: ServiceId, did: Did, tab: TabId);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Starting,
    Running,
    Restarting,
    Crashed,
    Stopped,
}

impl Phase {
    /// Running, or about to be without the user.
    pub fn is_on(self) -> bool {
        matches!(self, Self::Starting | Self::Running | Self::Restarting)
    }
}

/// One row, ready to draw; the command is never in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceView {
    pub id: ServiceId,
    pub name: String,
    pub phase: Phase,
    pub url: Option<String>,
    pub folder: Option<PathBuf>,
    pub shell: Option<String>,
    pub start_with_app: bool,
    pub restart: bool,
    pub small: bool,
    /// Why the last start failed, without the command.
    pub problem: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub folded: bool,
    pub services: Vec<ServiceView>,
}

pub type WatchId = u64;
type Watcher = Box<dyn Fn(&[u8]) + Send + Sync>;

struct Run {
    phase: Phase,
    url: Option<String>,
    problem: Option<String>,
    /// Raised by every start and stop, so a late exit or timer of an older run does nothing.
    generation: u64,
    session: Option<SessionId>,
    tree: Option<Tree>,
    /// Where its folder led when it began, for the run and all that is kept of it; the saved path can lead elsewhere since.
    folder: Option<PathBuf>,
    output: Output,
    finder: Finder,
    backoff: Backoff,
    started: Instant,
    /// The last run that ended by itself, by its generation, and its exit code.
    exit: Option<(u64, Option<u32>)>,
    /// Every command the kept output may echo, since an edit leaves the older lines there.
    commands: Vec<Command>,
}

impl Run {
    fn new() -> Self {
        Self {
            phase: Phase::Stopped,
            url: None,
            problem: None,
            generation: 0,
            session: None,
            tree: None,
            folder: None,
            output: Output::default(),
            finder: Finder::new(Rule::Local),
            backoff: Backoff::default(),
            started: Instant::now(),
            exit: None,
            commands: Vec::new(),
        }
    }
}

/// What a run held: its session and its programs, for `end`.
type Cut = (Option<SessionId>, Option<Tree>);

impl Run {
    /// Marks it stopped, so a late exit, timer or line of it does nothing.
    fn cut(&mut self) -> Cut {
        self.generation += 1;
        self.phase = Phase::Stopped;
        self.url = None;
        (self.session.take(), self.tree.take())
    }

    /// Drops what it printed, which belongs to the folder it ran in.
    fn forget(&mut self) {
        self.folder = None;
        self.output = Output::default();
        self.commands.clear();
        self.problem = None;
        self.exit = None;
    }

    /// `text` as a chat may read it.
    fn hidden(&self, text: &str) -> String {
        mask::hide_line(text, self.commands.iter().map(Command::text))
    }
}

/// Who wants a run to begin, which decides whether one already there counts.
#[derive(Debug, Clone, Copy)]
enum Cause<'a> {
    /// The user or a chat; one already on is left as it is.
    Asked,
    /// A chat, for the service as it runs in the folder that was checked; `again` restarts one already on.
    Chat { place: &'a Place, again: bool },
    /// The wait after the run of this generation ended.
    Again(u64),
}

/// What came of a start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Settled {
    Address(String),
    /// Running, with no address printed in time.
    Quiet,
    /// It ended by itself; `again` is whether it is being started once more.
    Exited {
        code: Option<u32>,
        again: bool,
    },
    Failed(String),
    /// Someone stopped or removed it meanwhile.
    Stopped,
    /// It runs in another folder now, which may not be the chat's to see.
    Moved,
    Closing,
}

/// A run to follow with `settle`, and whether this start began it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Begun {
    pub generation: u64,
    pub new: bool,
}

#[derive(Default)]
struct State {
    saved: Saved,
    runs: HashMap<ServiceId, Run>,
    watchers: HashMap<WatchId, (ServiceId, Watcher)>,
    next_watch: WatchId,
    /// Set as the app quits; saved services start after the page loads, so a late start must not outlive it.
    closing: bool,
    /// Starts past `begin` whose spawn has not been answered yet.
    landing: usize,
    /// Runs whose programs `Inner::end` was given, or is about to be, and has not told to end yet.
    ending: usize,
}

impl State {
    /// Marks a service's run stopped and takes what it held, for `Inner::end`.
    fn cut(&mut self, id: ServiceId) -> Option<Cut> {
        let cut = self.runs.get_mut(&id)?.cut();
        self.ending += usize::from(cut.1.is_some());
        Some(cut)
    }

    /// Whether it is still saved in the place it was seen in, and what ran there did too.
    fn is_in(&self, id: ServiceId, place: &Place) -> bool {
        let service = self.saved.services.iter().find(|s| s.id == id);
        let ran_there = |run: &Run| run.folder.as_ref().is_none_or(|f| *f == place.real);
        service.is_some_and(|s| s.folder == place.saved)
            && self.runs.get(&id).is_some_and(ran_there)
    }
}

// A spawn answers in milliseconds; past this the quit goes on without it.
const LANDING_WAIT: Duration = Duration::from_secs(5);

struct Inner {
    store: Store,
    pty: PtyManager,
    home: PathBuf,
    sink: Box<dyn Sink>,
    state: Mutex<State>,
    landed: Condvar,
    endings: Endings,
    /// Woken by every change, for a start that waits to see what comes of it.
    moved: Condvar,
    start_wait: Duration,
}

#[derive(Clone)]
pub struct Services {
    inner: Arc<Inner>,
}

impl Services {
    /// Reads the saved list from `dir`; nothing starts until `start_saved`.
    pub fn new(dir: &std::path::Path, home: PathBuf, sink: impl Sink) -> Self {
        let store = Store::new(dir);
        let saved = store.load();
        let runs = saved.services.iter().map(|s| (s.id, Run::new())).collect();
        Self {
            inner: Arc::new(Inner {
                store,
                pty: PtyManager::default(),
                home,
                sink: Box::new(sink),
                state: Mutex::new(State {
                    saved,
                    runs,
                    ..State::default()
                }),
                landed: Condvar::new(),
                endings: Endings::default(),
                moved: Condvar::new(),
                start_wait: START_WAIT,
            }),
        }
    }

    /// Starts the services marked "Start with Cerberus".
    pub fn start_saved(&self) {
        let ids: Vec<ServiceId> = self
            .inner
            .state()
            .saved
            .services
            .iter()
            .filter(|s| s.start_with_app)
            .map(|s| s.id)
            .collect();
        for id in ids {
            let _ = self.start(id);
        }
    }

    pub fn view(&self) -> View {
        self.inner.view()
    }

    /// Each saved service's name and folder, running or not; `None` when the saved list did not read whole.
    pub fn folders(&self) -> Option<Vec<(String, PathBuf)>> {
        self.inner.store.read_all().then(|| {
            let home = &self.inner.home;
            let state = self.inner.state();
            let services = state.saved.services.iter();
            services
                .map(|s| (s.name.clone(), s.folder.as_ref().unwrap_or(home).clone()))
                .collect()
        })
    }

    pub fn add(&self, draft: &Draft) -> Result<View, StoreError> {
        self.add_one(draft)?;
        Ok(self.inner.changed())
    }

    fn add_one(&self, draft: &Draft) -> Result<ServiceId, StoreError> {
        let mut state = self.inner.state();
        let service = state.saved.checked(draft, None)?;
        let id = service.id;
        let mut saved = state.saved.clone();
        saved.services.push(service);
        saved.next_id = id + 1;
        // Saved first, so a failed write leaves nothing in memory that a restart would drop.
        self.inner.store.save(&saved)?;
        state.saved = saved;
        state.runs.insert(id, Run::new());
        Ok(id)
    }

    /// A running service restarts with its new settings.
    pub fn update(&self, id: ServiceId, draft: &Draft) -> Result<View, StoreError> {
        let (was_on, cut) = {
            let mut state = self.inner.state();
            let service = state.saved.checked(draft, Some(id))?;
            let at = state
                .saved
                .services
                .iter()
                .position(|s| s.id == id)
                .ok_or(StoreError::Gone)?;
            let mut saved = state.saved.clone();
            let moved = saved.services[at].folder != service.folder;
            saved.services[at] = service;
            // A failed write keeps the old command, so no restart runs one that isn't saved.
            self.inner.store.save(&saved)?;
            state.saved = saved;
            let was_on = state.runs.get(&id).ok_or(StoreError::Gone)?.phase.is_on();
            // Cut under the same lock, so nothing the old folder's run still prints is kept for the new one's chats.
            let cut = moved.then(|| state.cut(id)).flatten();
            if let Some(run) = state.runs.get_mut(&id).filter(|_| moved) {
                run.forget();
            }
            (was_on, cut)
        };
        if let Some(cut) = cut {
            self.inner.end(cut);
        }
        if was_on {
            self.restart(id)?;
        }
        Ok(self.inner.changed())
    }

    /// Saved first: a failed write leaves the service listed and running as it was.
    pub fn remove(&self, id: ServiceId) -> Result<View, StoreError> {
        {
            let mut state = self.inner.state();
            let mut saved = state.saved.clone();
            saved.services.retain(|s| s.id != id);
            if saved.services.len() == state.saved.services.len() {
                return Err(StoreError::Gone);
            }
            self.inner.store.save(&saved)?;
            state.saved = saved;
        }
        // Gone from the saved list, so no pending restart can start it again.
        self.inner.stop(id);
        {
            let mut state = self.inner.state();
            state.runs.remove(&id);
            state.watchers.retain(|_, (service, _)| *service != id);
        }
        Ok(self.inner.changed())
    }

    pub fn start(&self, id: ServiceId) -> Result<View, StoreError> {
        self.begin(id, Cause::Asked)?;
        Ok(self.inner.view())
    }

    /// Starts it unless it is on already.
    fn begin(&self, id: ServiceId, cause: Cause) -> Result<Begun, StoreError> {
        let new = Inner::launch(&self.inner, id, cause);
        let begun = {
            let state = self.inner.state();
            let run = state.runs.get(&id).ok_or(StoreError::Gone)?;
            Begun {
                generation: new.unwrap_or(run.generation),
                new: new.is_some(),
            }
        };
        if new.is_some() {
            self.inner.changed();
        }
        Ok(begun)
    }

    /// Waits for an address or an end, until `wait` after the run began, while it stays in `place`.
    fn settle(&self, id: ServiceId, place: &Place, begun: Begun, wait: Duration) -> Settled {
        let mut generation = begun.generation;
        let mut state = self.inner.state();
        loop {
            if state.closing {
                return Settled::Closing;
            }
            let Some(run) = state.runs.get(&id) else {
                return Settled::Stopped;
            };
            if !state.is_in(id, place) {
                return Settled::Moved;
            }
            if let Some((ended, code)) = run.exit
                && ended >= generation
            {
                let again = run.phase.is_on();
                return Settled::Exited { code, again };
            }
            if let Some(problem) = &run.problem {
                return Settled::Failed(run.hidden(problem));
            }
            if let Some(url) = &run.url {
                return Settled::Address(run.hidden(url));
            }
            if !run.phase.is_on() {
                return Settled::Stopped;
            }
            // Someone restarted it, so the newer run is the one to follow.
            generation = generation.max(run.generation);
            let left = wait.saturating_sub(run.started.elapsed());
            if left.is_zero() {
                return Settled::Quiet;
            }
            state = self
                .inner
                .moved
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    pub fn stop(&self, id: ServiceId) -> Result<View, StoreError> {
        if !self.inner.state().runs.contains_key(&id) {
            return Err(StoreError::Gone);
        }
        self.inner.stop(id);
        Ok(self.inner.changed())
    }

    pub fn restart(&self, id: ServiceId) -> Result<View, StoreError> {
        self.stop(id)?;
        self.start(id)
    }

    /// For the edit form only.
    pub fn command(&self, id: ServiceId) -> Result<String, StoreError> {
        let state = self.inner.state();
        let service = state.saved.services.iter().find(|s| s.id == id);
        service
            .map(|s| s.command.text().to_owned())
            .ok_or(StoreError::Gone)
    }

    pub fn url(&self, id: ServiceId) -> Option<String> {
        self.inner.state().runs.get(&id)?.url.clone()
    }

    /// The output so far, then every new chunk to `send` until `unwatch`.
    pub fn watch(
        &self,
        id: ServiceId,
        send: impl Fn(&[u8]) + Send + Sync + 'static,
    ) -> Option<WatchId> {
        let mut state = self.inner.state();
        // Under the lock, so no new chunk can reach `send` ahead of the replay.
        send(&state.runs.get(&id)?.output.replay());
        let watch = state.next_watch;
        state.next_watch += 1;
        state.watchers.insert(watch, (id, Box::new(send)));
        Some(watch)
    }

    pub fn unwatch(&self, watch: WatchId) {
        self.inner.state().watchers.remove(&watch);
    }

    pub fn fold(&self, folded: bool) -> Result<View, StoreError> {
        self.arrange(|saved| {
            saved.folded = folded;
            Ok(())
        })
    }

    /// Puts a service in front of `before`, or at the end of the list.
    pub fn put_before(&self, id: ServiceId, before: Option<ServiceId>) -> Result<View, StoreError> {
        self.arrange(|saved| saved.put_before(id, before))
    }

    /// Makes a service's row one line, or whole again.
    pub fn shrink(&self, id: ServiceId, small: bool) -> Result<View, StoreError> {
        self.arrange(|saved| {
            let service = saved.services.iter_mut().find(|s| s.id == id);
            service.ok_or(StoreError::Gone)?.small = small;
            Ok(())
        })
    }

    /// Changes how the list looks and saves it, with nothing that runs touched.
    fn arrange(
        &self,
        change: impl FnOnce(&mut Saved) -> Result<(), StoreError>,
    ) -> Result<View, StoreError> {
        {
            let mut state = self.inner.state();
            let mut saved = state.saved.clone();
            change(&mut saved)?;
            self.inner.store.save(&saved)?;
            state.saved = saved;
        }
        Ok(self.inner.changed())
    }

    /// The app is closing: every service's tree ends now.
    pub fn stop_all(&self) {
        let trees: Vec<Tree> = {
            let mut state = self.inner.state();
            state.closing = true;
            // A start already past `begin` lands first, so its run holds its session and tree when it is stopped.
            // A stop that has taken a tree ends it first, so the wait below is for that one too.
            let (mut state, _) = self
                .inner
                .landed
                .wait_timeout_while(state, LANDING_WAIT, |s| s.landing > 0 || s.ending > 0)
                .unwrap_or_else(PoisonError::into_inner);
            state.runs.values_mut().filter_map(|r| r.cut().1).collect()
        };
        self.inner.moved.notify_all();
        // All at once, so several slow ones share one grace.
        for tree in trees {
            self.inner.endings.end(tree);
        }
        self.inner.pty.kill_all();
        // Also those stopped just before: the app's exit would take the threads that end them for good.
        self.inner.endings.wait();
    }
}
