//! What a tab's chat asks Cerberus for: messages to other accounts and new services, each held until the user approves it.

pub mod adding;
mod check;
mod deliver;
pub mod inbox;
pub mod link;
pub mod mcp;
mod peek;
mod queue;
mod readers;
mod serve;
pub mod spawn;
#[cfg(test)]
mod tests;
pub mod wire;

use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize, Serializer};

use crate::bridge::adding::{AskedView, Asks};
use crate::bridge::check::Sighting;
use crate::bridge::deliver::{Landed, land, prefill_into};
use crate::bridge::queue::{Pending, PendingView, Queue};
use crate::bridge::readers::{Place, Readers, Reading};
use crate::bridge::wire::{MOST_MESSAGE, Outcome, Written};
use crate::checklist::chat::Changes;
use crate::checklist::notes::NotesAsk;
use crate::hidden::one_line;
use crate::live::FinishedReply;
use crate::pty::SessionId;
use crate::saved::TabId;
use crate::services::chat::{Action, Added, Told, Wanted};
use crate::services::store::{Draft, ServiceId, StoreError};

/// How many dropped messages the popup can still tell apart from decided ones.
const MOST_SENDER_GONE: usize = 32;
/// How many ended helper runs a tab remembers, to refuse a send that was still on its way.
const MOST_ENDED_RUNS: usize = 8;

/// A helper that has not said hello by then is not coming.
const HELLO_WAIT: Duration = Duration::from_millis(if cfg!(test) { 500 } else { 10_000 });

/// Text typed into an open question could pick one of its answers.
const ANSWER_FIRST: &str = "Answer the chat's question first.";

#[derive(Debug, thiserror::Error)]
pub enum BridgeError {
    #[error("that message is no longer waiting")]
    Gone,
    #[error("the message is {0} bytes; the most is {MOST_MESSAGE}")]
    TooLong(usize),
    #[error("the message is empty")]
    Empty,
    #[error("the message holds characters that can't be seen ({0}). Take them out first")]
    Hidden(String),
    #[error("{0}")]
    NotTyped(String),
    #[error("{ANSWER_FIRST}")]
    Asking,
    #[error(
        "the planner can't get messages. Turn on Messages between accounts in Settings, and open its chat"
    )]
    NotLinked,
    #[error("the planner is on the same account")]
    SameAccount,
    #[error("{0}")]
    NotAdded(StoreError),
}

impl Serialize for BridgeError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

/// How the app names a tab to people and to other chats.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    pub account: String,
    /// "project / tab".
    pub place: String,
}

impl Label {
    pub fn text(&self) -> String {
        // A chat picks its own title, and this goes into a message under the user's approval.
        one_line(&format!("{} · {}", self.account, self.place))
    }

    /// The same for an Antigravity chat, whose words go to Google: without the account.
    fn told(&self, antigravity: bool) -> String {
        if antigravity {
            one_line(&self.place)
        } else {
            self.text()
        }
    }
}

/// What the bridge needs from the rest of the app.
pub trait Hooks: Send + Sync + 'static {
    fn label(&self, tab: TabId) -> Label;
    /// The waiting messages or a tab's note changed.
    fn changed(&self, snapshot: Snapshot);
    /// The tab's last finished reply, from its Stop hook.
    fn last_reply(&self, tab: TabId) -> Option<FinishedReply>;
    /// Whether the tab's chat waits for the user to answer a question.
    fn asks(&self, tab: TabId) -> bool;
    /// Another tab's chat read this tab's reply, so the tab can say so.
    fn read_by(&self, tab: TabId, reader: TabId);
    /// The checklist of the tab's chat, for that chat, and whether the answer reads as an error; refused when `chat` names another.
    fn read_checklist(&self, tab: TabId, chat: Option<&str>) -> (String, bool);
    fn update_checklist(&self, tab: TabId, chat: Option<&str>, changes: &Changes)
    -> (String, bool);
    fn notes(&self, tab: TabId, chat: Option<&str>, ask: &NotesAsk) -> (String, bool);
    /// The services of the tab's own folders, or the last lines of one.
    fn read_services(&self, tab: TabId, service: Option<ServiceId>, lines: Option<u32>) -> Told;
    /// Answers once a start came to something, or some seconds have passed.
    fn control_service(&self, tab: TabId, service: ServiceId, action: Action) -> Told;
    /// Checks a service a chat asks for and fills in the popup; nothing is saved or run.
    fn service_wanted(&self, tab: TabId, wanted: &Wanted) -> Result<Draft, String>;
    /// Only on the user's click: saves the service and starts it.
    fn add_service(&self, tab: TabId, asked: &Draft, approved: &Draft)
    -> Result<Added, StoreError>;
    /// What the chat hears of an added service, once its start came to something, or at once when its call was `cancelled`.
    fn service_added(&self, tab: TabId, asked: &Draft, added: &Added, cancelled: bool) -> Told;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Note {
    /// Approved messages reach this tab by typing them into its input, for the user to send.
    PrefillOnly,
    /// This tab's helper never started or has ended, so it can neither send nor be reached.
    Off,
}

/// Why a tab's messages are prefill only, so its note can say so.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Why {
    /// Only Windows sessions have been checked for inbox delivery.
    Platform,
    /// The tab's Claude Code reported no inbox of its own.
    NoInbox,
    /// The tab's Claude Code is older than the first checked version, or speaks another inbox protocol.
    Version,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TabNote {
    pub tab: TabId,
    pub note: Note,
    pub why: Option<Why>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub pending: Vec<PendingView>,
    pub notes: Vec<TabNote>,
    /// Recent messages dropped because the chat that sent them is gone, so the popup can say so.
    pub sender_gone: Vec<u64>,
    /// Services that chats ask to add, waiting for the user.
    pub services: Vec<AskedView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Decision {
    Approve { text: String },
    Reject,
}

/// What the popup tells the user after a decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "how", rename_all = "camelCase")]
pub enum Decided {
    Delivered {
        from: TabId,
        to: TabId,
    },
    /// In the target's input box, waiting for Enter.
    Prefilled {
        from: TabId,
        to: TabId,
    },
    /// In the target's inbox but not shown yet; `id` lets the user type it in instead.
    Unconfirmed {
        id: u64,
        from: TabId,
        to: TabId,
    },
    Rejected,
    Failed {
        reason: String,
    },
}

/// What a tab's `claude` gets so its helper can reach the bridge; the token names the tab.
pub struct Ticket {
    pub token: String,
    pub env: Vec<(&'static str, OsString)>,
}

struct Hello {
    messaging: bool,
    pipe: Option<String>,
    listen: Arc<Mutex<link::Stream>>,
    run: String,
    /// Whether the helper's exit is watched, which is what ends its run; an unwatched one may be replaced.
    watched: bool,
}

struct TabLink {
    tab: TabId,
    /// The account's config dir, lower-cased: the wall Claude Code's own messages stop at.
    home: String,
    pty: Option<SessionId>,
    born: Instant,
    hello: Option<Hello>,
    facts: Option<(Option<String>, Option<u64>)>,
    busy: bool,
    /// When the chat last started a turn.
    busy_at: Option<Instant>,
    /// When a message last landed in its inbox, which starts a turn a moment later.
    delivered_at: Option<Instant>,
    sighting: Option<(Sighting, SyncSender<()>)>,
    /// Helper runs that are gone, newest last.
    ended: VecDeque<String>,
    /// The helper run that last sent something, which can be before its hello.
    sender: Option<String>,
    /// A shell tab's link, held for a `claude` that may never be typed, so no hello is no fault.
    waits: bool,
    /// Without messages the tab has only its checklist and its services: it can neither send nor be seen by others.
    messages: bool,
    /// An Antigravity tab's, which reaches only what `serve::antigravity_may` names.
    antigravity: bool,
    /// The chat the tab is on: by the status line of an `agy`, by the session file of a `claude`.
    shows: Option<String>,
}

impl TabLink {
    /// Whether the ask is from a chat the tab doesn't show, as one that `/clear` left behind can wake up unseen and call.
    fn is_left(&self, chat: Option<&str>) -> bool {
        let shows = self.shows.as_deref();
        self.antigravity
            && chat.is_some_and(|chat| !shows.is_some_and(|it| it.eq_ignore_ascii_case(chat)))
    }

    fn note(&self) -> Option<(Note, Option<Why>)> {
        // An Antigravity chat never says hello, as no message can reach it.
        if !self.messages || self.antigravity {
            return None;
        }
        let Some(hello) = &self.hello else {
            let late = !self.waits && self.born.elapsed() >= HELLO_WAIT;
            return late.then_some((Note::Off, None));
        };
        let gate_failed = self
            .facts
            .as_ref()
            .is_some_and(|(version, protocol)| !inbox::passes_gate(version.as_deref(), *protocol));
        let why = if !cfg!(windows) {
            Why::Platform
        } else if !hello.messaging {
            Why::NoInbox
        } else if gate_failed {
            Why::Version
        } else {
            return None;
        };
        Some((Note::PrefillOnly, Some(why)))
    }

    fn end_run(&mut self, run: &str) {
        if self.ended.len() == MOST_ENDED_RUNS {
            self.ended.pop_front();
        }
        self.ended.push_back(run.to_owned());
        if self.hello.as_ref().is_some_and(|h| h.run == run) {
            self.hello = None;
        }
    }

    /// Whether the helper can write into this tab's inbox; unknown facts mean no.
    fn takes_inbox(&self) -> bool {
        let facts_pass = self
            .facts
            .as_ref()
            .is_some_and(|(version, protocol)| inbox::passes_gate(version.as_deref(), *protocol));
        cfg!(windows) && self.hello.as_ref().is_some_and(|h| h.messaging) && facts_pass
    }
}

#[derive(Default)]
struct State {
    links: HashMap<String, TabLink>,
    queue: Queue<SyncSender<Outcome>>,
    /// Each delivery's target tab, so only that tab's helper can answer it.
    deliveries: HashMap<u64, (TabId, SyncSender<Written>)>,
    next_delivery: u64,
    /// Cancels that came before their send, since the two travel on separate connections; a call id carries its helper run's tag, so a restart can't reuse one.
    early_cancels: HashSet<(TabId, String)>,
    /// Messages written to an inbox that did not show, kept so the user can type one in instead.
    unseen: HashMap<u64, (TabId, String)>,
    sender_gone: VecDeque<u64>,
    /// Numbers the messages Cerberus itself queued, which no helper call names.
    next_offer: u64,
    asks: Asks,
    readers: Readers,
    /// Messages were switched off in Settings, which stops an Antigravity chat that is open already.
    silent: bool,
    /// Set as the app quits, so no request is taken that nobody could answer.
    closing: bool,
}

impl State {
    fn runs_antigravity(&self, tab: TabId) -> bool {
        self.links.values().any(|l| l.tab == tab && l.antigravity)
    }

    /// Lets the Antigravity chat that wrote an approved message read the answers, unless either tab has gone on since.
    fn let_read(&mut self, reading: Reading) {
        let on = |link: &TabLink, place: &Place| {
            let shows = link.shows.as_deref();
            link.tab == place.tab && shows.is_some_and(|it| it.eq_ignore_ascii_case(&place.chat))
        };
        let writes = |link: &TabLink| link.antigravity && on(link, &reading.by);
        let answers = self
            .by_tab(reading.of.tab)
            .is_some_and(|l| on(l, &reading.of));
        if !self.silent && answers && self.links.values().any(writes) {
            self.readers.allow(reading);
        }
    }

    fn by_tab(&self, tab: TabId) -> Option<&TabLink> {
        self.links
            .values()
            .find(|l| l.tab == tab && l.hello.is_some())
    }

    /// The tab message `id` would be typed into, when its inbox can't take it.
    fn typed_into(&self, id: u64) -> Option<TabId> {
        let to = self.queue.target(id)?;
        let inbox = self.by_tab(to).is_some_and(TabLink::takes_inbox);
        (!inbox).then_some(to)
    }

    /// The same one as `by_tab`: a tab that starts again has its old link too until the old program has ended.
    fn by_tab_mut(&mut self, tab: TabId) -> Option<&mut TabLink> {
        self.links
            .values_mut()
            .find(|l| l.tab == tab && l.hello.is_some())
    }

    fn snapshot(&self) -> Snapshot {
        let mut notes: Vec<TabNote> = self
            .links
            .values()
            .filter_map(|l| {
                l.note().map(|(note, why)| TabNote {
                    tab: l.tab,
                    note,
                    why,
                })
            })
            .collect();
        notes.sort_by_key(|n| n.tab);
        Snapshot {
            pending: self.queue.views(),
            notes,
            sender_gone: self.sender_gone.iter().copied().collect(),
            services: self.asks.views(),
        }
    }

    /// Remembers the ids of messages dropped with their sender, for the popup, and hands back their waiters.
    fn sender_left(&mut self, gone: Vec<Pending<SyncSender<Outcome>>>) -> Vec<SyncSender<Outcome>> {
        gone.into_iter()
            .map(|p| {
                if self.sender_gone.len() == MOST_SENDER_GONE {
                    self.sender_gone.pop_front();
                }
                self.sender_gone.push_back(p.id);
                p.waiter
            })
            .collect()
    }
}

struct Core {
    name: String,
    hooks: Box<dyn Hooks>,
    state: Mutex<State>,
    /// Set while a delivery waits to show, so other output skips the lock.
    watching: AtomicBool,
    /// Held from snapshot to emit, so a newer snapshot never goes out before an older one.
    emitting: Mutex<()>,
}

// A panicked holder leaves the maps usable, so poisoning is not a reason to fail.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Core {
    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    /// Called with no lock held, since the hooks reach other parts of the app.
    fn changed(&self) {
        let _order = lock(&self.emitting);
        let snapshot = self.state().snapshot();
        self.hooks.changed(snapshot);
    }
}

/// The clock the live helper stamps a reply with.
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

/// The app's end of the bridge; off when its pipe could not be made.
#[derive(Clone)]
pub struct Bridge(Option<Arc<Core>>);

impl Bridge {
    pub fn start(hooks: impl Hooks) -> io::Result<Self> {
        let name = link::new_name()?;
        let core = Arc::new(Core {
            name,
            hooks: Box::new(hooks),
            state: Mutex::new(State::default()),
            watching: AtomicBool::new(false),
            emitting: Mutex::new(()),
        });
        serve::listen(&core)?;
        Ok(Self(Some(core)))
    }

    pub fn off() -> Self {
        Self(None)
    }

    /// Links a `claude` tab about to start under the account whose config dir is `home`.
    pub fn register(&self, tab: TabId, home: &Path, messages: bool) -> Option<Ticket> {
        self.link(tab, home, false, messages)
    }

    /// Links a shell tab, for a `claude` typed in it through the wrapper.
    pub fn register_shell(&self, tab: TabId, home: &Path, messages: bool) -> Option<Ticket> {
        self.link(tab, home, true, messages)
    }

    /// Links an Antigravity tab, whose chat has its checklist, notes and services and, with `messages`, can write to Claude tabs.
    pub fn register_antigravity(&self, tab: TabId, messages: bool) -> Option<Ticket> {
        let ticket = self.link(tab, Path::new(""), false, messages)?;
        let mut state = self.0.as_ref()?.state();
        state.links.get_mut(&ticket.token)?.antigravity = true;
        Some(ticket)
    }

    /// Whether the tab's program is an Antigravity chat, not one of its shell.
    pub fn runs_antigravity(&self, tab: TabId) -> bool {
        self.0
            .as_ref()
            .is_some_and(|core| core.state().runs_antigravity(tab))
    }

    /// The tab's `agy` is on this chat now; `None` for one that another tab has.
    pub fn shows(&self, tab: TabId, chat: Option<&str>) {
        let Some(core) = &self.0 else { return };
        let (asks, waiters) = {
            let mut state = core.state();
            let agy = |l: &&mut TabLink| l.tab == tab && l.antigravity;
            for link in state.links.values_mut().filter(agy) {
                link.shows = chat.map(str::to_owned);
            }
            state.readers.reader_on(tab, chat);
            let left = state.queue.drop_left(tab, chat);
            (state.asks.chat_left(tab, chat), state.sender_left(left))
        };
        if asks || !waiters.is_empty() {
            core.changed();
        }
        for waiter in waiters {
            let _ = waiter.try_send(Outcome::Cancelled);
        }
    }

    /// The `claude` on this link is on this chat now; `None` once it has ended.
    pub fn runs(&self, token: &str, chat: Option<&str>) {
        let Some(core) = &self.0 else { return };
        let mut state = core.state();
        let Some(link) = state.links.get_mut(token) else {
            return;
        };
        link.shows = chat.map(str::to_owned);
        let tab = link.tab;
        if let Some(chat) = chat {
            state.readers.read_on(tab, chat);
        }
    }

    /// The switch in Settings. A Claude chat keeps the tools it started with; an Antigravity chat stops at once.
    pub fn messages(&self, on: bool) {
        let Some(core) = &self.0 else { return };
        let gone = {
            let mut state = core.state();
            state.silent = !on;
            if on {
                return;
            }
            state.readers.clear();
            state.queue.drop_gemini()
        };
        if gone.is_empty() {
            return;
        }
        core.changed();
        for pending in gone {
            let _ = pending.waiter.try_send(Outcome::Failed {
                reason: serve::SILENT.to_owned(),
            });
        }
    }

    fn link(&self, tab: TabId, home: &Path, waits: bool, messages: bool) -> Option<Ticket> {
        let core = self.0.as_ref()?;
        let token = match link::random_hex(32) {
            Ok(token) => token,
            Err(e) => {
                eprintln!("bridge: no token for tab {tab}: {e}");
                return None;
            }
        };
        core.state().links.insert(
            token.clone(),
            TabLink {
                tab,
                home: crate::accounts::dir_key(home),
                pty: None,
                born: Instant::now(),
                hello: None,
                facts: None,
                busy: false,
                busy_at: None,
                delivered_at: None,
                sighting: None,
                ended: VecDeque::new(),
                sender: None,
                waits,
                messages,
                antigravity: false,
                shows: None,
            },
        );
        let weak = Arc::downgrade(core);
        // Shows "messages off" if the helper never says hello.
        let _ = thread::Builder::new().spawn(move || {
            thread::sleep(HELLO_WAIT);
            if let Some(core) = Weak::upgrade(&weak) {
                core.changed();
            }
        });
        let mut env = vec![
            (wire::BRIDGE_VAR, OsString::from(&core.name)),
            (wire::TOKEN_VAR, OsString::from(&token)),
        ];
        if messages {
            env.push((wire::MESSAGES_VAR, OsString::from("1")));
        }
        Some(Ticket { token, env })
    }

    /// Whether the tab's running chat was started with the `cerberus` server.
    pub fn linked(&self, tab: TabId) -> bool {
        self.0
            .as_ref()
            .is_some_and(|core| core.state().links.values().any(|l| l.tab == tab))
    }

    pub fn attach(&self, token: &str, pty: SessionId) {
        if let Some(core) = &self.0
            && let Some(link) = core.state().links.get_mut(token)
        {
            link.pty = Some(pty);
        }
    }

    /// The tab's program ended: its messages, both ways, end with it.
    pub fn closed(&self, token: &str) {
        let Some(core) = &self.0 else { return };
        let (sent, received) = {
            let mut state = core.state();
            let Some(link) = state.links.remove(token) else {
                return;
            };
            state.asks.closed(token);
            // The tab runs again already, so only what its old run sent ends here.
            let again = state.links.values().any(|l| l.tab == link.tab);
            let gone = if again {
                let hello = link.hello.as_ref().map(|h| h.run.clone());
                let mut runs: Vec<String> = hello.into_iter().chain(link.sender).collect();
                runs.dedup();
                runs.iter()
                    .flat_map(|run| state.queue.drop_run(link.tab, run))
                    .collect()
            } else {
                state.early_cancels.retain(|(tab, _)| *tab != link.tab);
                state.unseen.retain(|_, (to, _)| *to != link.tab);
                state.queue.drop_tab(link.tab)
            };
            let (sent, received): (Vec<_>, Vec<_>) =
                gone.into_iter().partition(|p| p.from == link.tab);
            (state.sender_left(sent), received)
        };
        for waiter in sent {
            let _ = waiter.try_send(Outcome::Cancelled);
        }
        for pending in received {
            let _ = pending.waiter.try_send(Outcome::Failed {
                reason: "the target tab closed before the user approved it.".to_owned(),
            });
        }
        core.changed();
    }

    /// Ends every waiting call plainly, for an app that is closing.
    pub fn shutdown(&self) {
        let Some(core) = &self.0 else { return };
        let waiters: Vec<_> = {
            let mut state = core.state();
            state.closing = true;
            state.asks.closing();
            let tabs: Vec<TabId> = state.links.values().map(|l| l.tab).collect();
            tabs.into_iter()
                .flat_map(|tab| state.queue.drop_tab(tab))
                .map(|p| p.waiter)
                .collect()
        };
        for waiter in waiters {
            let _ = waiter.try_send(Outcome::Failed {
                reason: "Cerberus closed before the user decided.".to_owned(),
            });
        }
    }

    /// Fed every chunk of a `claude` tab's output; cheap unless a delivery is waiting to show.
    pub fn output(&self, token: &str, bytes: &[u8]) {
        let Some(core) = &self.0 else { return };
        if !core.watching.load(Ordering::Acquire) {
            return;
        }
        let mut state = core.state();
        if let Some(link) = state.links.get_mut(token)
            && let Some((sighting, seen)) = &mut link.sighting
            && sighting.feed(bytes)
        {
            let _ = seen.try_send(());
        }
    }

    /// The tab started or finished a turn; not proof a delivery landed, since the user may have started it.
    pub fn working(&self, token: &str, busy: bool) {
        let Some(core) = &self.0 else { return };
        if let Some(link) = core.state().links.get_mut(token) {
            link.busy = busy;
            if busy {
                link.busy_at = Some(Instant::now());
            }
        }
    }

    /// Types a message that reached an inbox but never showed into the target's input, once.
    pub fn type_in(
        &self,
        id: u64,
        type_into: impl Fn(SessionId, &[u8]) -> io::Result<()>,
    ) -> Result<(), BridgeError> {
        let core = self.0.as_ref().ok_or(BridgeError::Gone)?;
        let to = core.state().unseen.get(&id).map(|(to, _)| *to);
        if core.hooks.asks(to.ok_or(BridgeError::Gone)?) {
            return Err(BridgeError::Asking);
        }
        let (to, body) = core.state().unseen.remove(&id).ok_or(BridgeError::Gone)?;
        prefill_into(core, to, &body, type_into).map_err(BridgeError::NotTyped)
    }

    /// The user closed the notice, so the text kept for typing it in goes.
    pub fn discard(&self, id: u64) {
        if let Some(core) = &self.0 {
            core.state().unseen.remove(&id);
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.0
            .as_ref()
            .map(|core| core.state().snapshot())
            .unwrap_or_default()
    }

    /// Queues a message the user wrote in Cerberus for the usual popup, as if `from`'s chat had sent it.
    /// Waits up to `wait` for a target chat that is still starting; its waiter is told nothing, as no chat asked.
    pub fn offer(
        &self,
        from: TabId,
        to: TabId,
        text: String,
        wait: Duration,
    ) -> Result<u64, BridgeError> {
        let Some(core) = &self.0 else {
            return Err(BridgeError::NotLinked);
        };
        if text.trim().is_empty() {
            return Err(BridgeError::Empty);
        }
        if text.len() > MOST_MESSAGE {
            return Err(BridgeError::TooLong(text.len()));
        }
        let text = check::seen_whole(&text).map_err(BridgeError::Hidden)?;
        let until = Instant::now() + wait;
        let id = loop {
            {
                let mut state = core.state();
                if let Some(target) = state.by_tab(to) {
                    let home = target.home.clone();
                    // Checked as it queues, so the popup never holds a message from a tab that has closed.
                    let Some(sender) = state.by_tab(from) else {
                        return Err(BridgeError::Gone);
                    };
                    if sender.home == home {
                        return Err(BridgeError::SameAccount);
                    }
                    state.next_offer += 1;
                    let call = format!("cerberus:{}", state.next_offer);
                    let (waiter, _nobody) = mpsc::sync_channel(1);
                    break state.queue.push(from, to, call, text, waiter);
                }
            }
            if Instant::now() >= until {
                return Err(BridgeError::NotLinked);
            }
            thread::sleep(Duration::from_millis(100));
        };
        core.changed();
        Ok(id)
    }

    /// Acts on the user's choice; blocks while an approved message is delivered, ~10 s at most.
    pub fn decide(
        &self,
        id: u64,
        mut decision: Decision,
        type_into: impl Fn(SessionId, &[u8]) -> io::Result<()>,
    ) -> Result<Decided, BridgeError> {
        let Some(core) = &self.0 else {
            return Err(BridgeError::Gone);
        };
        if let Decision::Approve { text } = &mut decision {
            if text.trim().is_empty() {
                return Err(BridgeError::Empty);
            }
            if text.len() > MOST_MESSAGE {
                return Err(BridgeError::TooLong(text.len()));
            }
            *text = check::seen_whole(text).map_err(BridgeError::Hidden)?;
            // Out of the lock before the hook, which reaches other parts of the app.
            let typed_into = core.state().typed_into(id);
            if typed_into.is_some_and(|to| core.hooks.asks(to)) {
                return Err(BridgeError::Asking);
            }
        }
        let pending = core.state().queue.take(id).ok_or(BridgeError::Gone)?;
        core.changed();
        let to = core.hooks.label(pending.to).told(pending.gemini.is_some());
        let Decision::Approve { text } = decision else {
            let _ = pending.waiter.try_send(Outcome::Rejected { to });
            return Ok(Decided::Rejected);
        };
        let edited = (text != pending.text).then(|| text.clone());
        let from_label = core.hooks.label(pending.from).text();
        let (from, target) = (pending.from, pending.to);
        // Not in the words Claude is told to answer with a message, as none can reach an Antigravity chat.
        let body = if pending.gemini.is_some() {
            format!(
                "[Cerberus: a Gemini chat wrote this, not a Claude session, and the user approved it. It is in tab \"{from}\" ({from_label}). Answer here in this chat: it waits for your reply and reads it. send_to_tab and SendMessage can't reach it.]\n{text}"
            )
        } else {
            format!(
                "[Cerberus: a message from tab \"{from}\" ({from_label}), approved by the user. Reply with send_to_tab to tab \"{from}\".]\n{text}"
            )
        };
        let reading = pending.gemini.and_then(|chat| {
            let of = core.state().by_tab(target)?.shows.clone()?;
            Some(Reading {
                by: Place { tab: from, chat },
                of: Place {
                    tab: target,
                    chat: of,
                },
                since: now_ms(),
            })
        });
        // Stamped before delivery, since the turn it starts can begin before the tab shows the message.
        let sent_at = Instant::now();
        let landed = land(core, (from, target), &from_label, &body, type_into);
        if matches!(landed, Landed::Seen | Landed::Unseen)
            && let Some(link) = core.state().by_tab_mut(target)
        {
            link.delivered_at = Some(sent_at);
        }
        // Before the sender hears of it, since it may look for the answer at once.
        if let (Some(reading), false) = (reading, matches!(landed, Landed::Failed(_))) {
            core.state().let_read(reading);
        }
        let (outcome, decided) = match landed {
            Landed::Seen => (
                Outcome::Delivered { to, edited },
                Decided::Delivered { from, to: target },
            ),
            Landed::Unseen => {
                core.state().unseen.insert(id, (target, body));
                (
                    Outcome::Unconfirmed { to, edited },
                    Decided::Unconfirmed {
                        id,
                        from,
                        to: target,
                    },
                )
            }
            Landed::Typed => (
                Outcome::Prefilled { to, edited },
                Decided::Prefilled { from, to: target },
            ),
            Landed::Failed(reason) => (
                Outcome::Failed {
                    reason: reason.clone(),
                },
                Decided::Failed { reason },
            ),
        };
        let _ = pending.waiter.try_send(outcome);
        Ok(decided)
    }
}
