//! What a tab's chat asks Cerberus for: messages to other accounts and new services, each held until the user approves it.

pub mod adding;
mod check;
mod deliver;
mod gemini;
pub mod inbox;
pub mod link;
pub mod mcp;
mod news;
pub mod outbox;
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
use crate::bridge::deliver::{Landed, land, page_ready, paste};
use crate::bridge::gemini::Letter;
use crate::bridge::news::{Writer, same_chat};
use crate::bridge::outbox::{Outbox, Prompt, Why as Waits};
use crate::bridge::queue::{ChatOf, Pending, PendingView, Queue};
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

/// The switch was used while a way already had the message.
const SILENT_TOO_LATE: &str = "the user has switched off messages in Cerberus's settings while it was being delivered, so it may already have arrived.";

/// Text typed into an open question could pick one of its answers.
const ANSWER_FIRST: &str = "Answer the chat's question first.";

#[derive(Debug, thiserror::Error)]
pub enum BridgeError {
    #[error("that message is no longer waiting")]
    Gone,
    #[error(
        "that message can't be typed in any more. Its tab closed or is on another chat, or messages were switched off"
    )]
    NotKept,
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
    /// "Antigravity" for a tab of that, which has no account.
    pub account: String,
    /// "project / tab".
    pub place: String,
    /// The same without the account that a tab's default name ends in.
    pub unnamed: String,
    /// Its chat is Gemini's.
    pub antigravity: bool,
}

impl Label {
    pub fn text(&self) -> String {
        // A chat picks its own title, and this goes into a message under the user's approval.
        one_line(&format!("{} · {}", self.account, self.place))
    }

    /// "project / tab" as Google may hear it: without an account.
    pub fn unnamed(&self) -> String {
        one_line(&self.unnamed)
    }

    /// The tab's name for another chat, `to_google` for one of Antigravity's.
    pub fn told(&self, to_google: bool) -> String {
        match (to_google, self.antigravity) {
            (false, _) => self.text(),
            (true, false) => self.unnamed(),
            (true, true) => one_line(&format!("{} \u{b7} {}", self.account, self.unnamed)),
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
    /// Types into a tab's program.
    fn type_into(&self, pty: SessionId, bytes: &[u8]) -> io::Result<()>;
    /// Told before a message is typed into a Claude tab; false when the page, which can send a command there with Enter, doesn't answer.
    fn may_type(&self, tab: TabId) -> bool;
    /// Follows each `may_type`, whatever it said: whether anything was typed there.
    fn done_typing(&self, tab: TabId, typed: bool);
    /// What a look at the prompt of a tab's `agy` finds.
    fn prompt_of(&self, tab: TabId) -> Prompt;
    /// Has the tab's `agy` load Gemini's tools by opening and closing its list of MCP servers; `Empty` unless the prompt was not free for that.
    fn load_tools(&self, tab: TabId) -> Prompt;
    /// Whether `text`, just typed there, shows in it within a few seconds.
    fn stands_in(&self, tab: TabId, text: &str) -> bool;
    /// What became of a message to an Antigravity chat after the user's decision was answered.
    fn landed(&self, id: u64, decided: Decided);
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
    /// Given to the target's chat but not shown yet; `id` lets the user type it in instead.
    Unconfirmed {
        id: u64,
        from: TabId,
        to: TabId,
    },
    /// On its way to an Antigravity chat; `why` is `None` once a way has taken it.
    Waiting {
        id: u64,
        from: TabId,
        to: TabId,
        why: Option<Waits>,
    },
    Rejected,
    Failed {
        reason: String,
    },
    /// One that was `Unconfirmed` can't be typed in any more, and whether it arrived is still not known.
    TooLate,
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
    /// What its output is watched for, by the number of the message or delivery, and who hears when it shows.
    sightings: Vec<(u64, Sighting, SyncSender<()>)>,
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
    /// Counts up with each change of the chat and each switch of messages, so that a tab that left and came back is told from one that stayed.
    shown_since: u64,
    /// The chat the tab is on: by the status line of an `agy`, by the session file of a `claude`.
    shows: Option<String>,
    /// An `agy` is at the prompt of the empty chat it started with, which has no id yet.
    empty: bool,
    /// The chat that became of the empty one, by the hook before its first step, until the status line names it too.
    began: Option<String>,
    /// Who wrote what was typed into the prompt of an `agy` and stands there until the chat's next turn begins.
    typed: Vec<Writer>,
    /// What the chat hears with its next call, of messages whose own calls did not hear it.
    news: Vec<String>,
}

impl TabLink {
    fn is_busy(&mut self, busy: bool) {
        self.busy = busy;
        if busy {
            self.busy_at = Some(Instant::now());
        }
    }

    fn on_chat(&mut self, chat: Option<&str>, change: u64) {
        if !same_chat(self.shows.as_deref(), chat) {
            self.shown_since = change;
        }
        // The next chat has asked nothing, so it is told nothing of the last one's messages.
        if chat.is_none() || !same_chat(self.shows.as_deref(), chat) {
            self.news.clear();
            self.typed.clear();
        }
        self.shows = chat.map(str::to_owned);
        self.empty = false;
        self.began = None;
    }

    /// Whether the status line is still to name this chat, which has just begun.
    fn is_beginning(&self, chat: Option<&str>) -> bool {
        self.began.is_some() && same_chat(self.began.as_deref(), chat)
    }

    /// The Antigravity chat on screen, as far as it is known.
    fn chat_now(&self) -> Option<ChatOf> {
        let id = self.shows.clone().map(ChatOf::Id);
        id.or_else(|| self.empty.then_some(ChatOf::Empty))
    }

    /// Whether the tab is known to be on another chat than this one.
    fn shows_another(&self, chat: &str) -> bool {
        self.shows.is_some() && !same_chat(self.shows.as_deref(), Some(chat))
    }

    /// Whether the ask is from a chat the tab doesn't show, as one that `/clear` left behind can wake up unseen and call.
    fn is_left(&self, chat: Option<&str>) -> bool {
        let shows = self.shows.as_deref();
        self.antigravity
            && chat.is_some_and(|chat| !shows.is_some_and(|it| it.eq_ignore_ascii_case(chat)))
    }

    fn note(&self) -> Option<(Note, Option<Why>)> {
        // An Antigravity chat never says hello, as its hooks bring its messages.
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

/// A message that was given to a chat and did not show there, kept so that the user can have it typed in instead.
enum Kept {
    Claude {
        from: TabId,
        to: TabId,
        body: String,
    },
    Gemini(Letter),
}

impl Kept {
    fn to(&self) -> TabId {
        match self {
            Self::Claude { to, .. } => *to,
            Self::Gemini(letter) => letter.to,
        }
    }
}

#[derive(Default)]
struct State {
    links: HashMap<String, TabLink>,
    queue: Queue<SyncSender<Outcome>>,
    /// Each delivery's target tab, so only that tab's helper can answer it.
    deliveries: HashMap<u64, (TabId, SyncSender<Written>)>,
    next_delivery: u64,
    /// The newest of the links' `shown_since`.
    changes: u64,
    /// Cancels that came before their send, since the two travel on separate connections; a call id carries its helper run's tag, so a restart can't reuse one.
    early_cancels: HashSet<(TabId, String)>,
    unseen: HashMap<u64, Kept>,
    sender_gone: VecDeque<u64>,
    /// Numbers the messages Cerberus itself queued, which no helper call names.
    next_offer: u64,
    asks: Asks,
    /// Approved messages on their way to Antigravity chats.
    outbox: Outbox<Letter>,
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

    /// Since when each of the two chats is on screen, or `None` when one isn't or messages are off.
    fn both_shown(&self, reading: &Reading) -> Option<(u64, u64)> {
        let on = |link: &TabLink, place: &Place| {
            link.tab == place.tab && same_chat(link.shows.as_deref(), Some(&place.chat))
        };
        let writes = |link: &&TabLink| link.antigravity && on(link, &reading.by);
        let by = self.links.values().find(writes)?;
        let of = self.by_tab(reading.of.tab).filter(|l| on(l, &reading.of))?;
        (!self.silent).then_some((by.shown_since, of.shown_since))
    }

    /// Drops the kept messages that can't be typed in any more; the popup is to hear of each.
    fn drop_kept(&mut self, goes: impl Fn(&Kept) -> bool) -> Vec<u64> {
        let gone = self.unseen.extract_if(|_, kept| goes(kept));
        gone.map(|(id, _)| id).collect()
    }

    /// A number that no earlier change had.
    fn next_change(&mut self) -> u64 {
        self.changes += 1;
        self.changes
    }

    fn by_tab(&self, tab: TabId) -> Option<&TabLink> {
        self.links
            .values()
            .find(|l| l.tab == tab && l.hello.is_some())
    }

    /// The tab message `id` would be typed into at once, when its inbox can't take it. One for an Antigravity chat waits by itself.
    fn typed_into(&self, id: u64) -> Option<TabId> {
        let to = self.queue.target(id)?;
        if self.runs_antigravity(to) {
            return None;
        }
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

    /// Tells the popup of messages it can't have typed in any more.
    fn too_late(&self, ids: Vec<u64>) {
        for id in ids {
            self.hooks.landed(id, Decided::TooLate);
        }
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
        state.outbox.open(&ticket.token);
        Some(ticket)
    }

    /// Whether the tab's newest program is an Antigravity chat or, once that said hello, a Claude one; `None` for a shell and for a tab with nothing running.
    pub fn is_gemini(&self, tab: TabId) -> Option<bool> {
        let state = self.0.as_ref()?.state();
        let links = state.links.values().filter(|l| l.tab == tab);
        let newest = links.max_by_key(|l| l.born)?;
        (newest.antigravity || newest.hello.is_some()).then_some(newest.antigravity)
    }

    /// The tab's `agy` is at the prompt of a chat that is still empty, which ends with the next `shows`.
    pub fn shows_empty(&self, tab: TabId) {
        let Some(core) = &self.0 else { return };
        let mut state = core.state();
        let newest = state.gemini(tab).map(|(token, _)| token.to_owned());
        let Some(token) = newest else { return };
        if let Some(link) = state.links.get_mut(&token).filter(|l| l.shows.is_none()) {
            link.empty = true;
            state.outbox.chat_is_empty(&token);
        }
    }

    /// The tab's `agy` is on this chat now; `None` for one that another tab has.
    pub fn shows(&self, tab: TabId, chat: Option<&str>) {
        let Some(core) = &self.0 else { return };
        let (asks, waiters, unreached, letters, kept) = {
            let mut guard = core.state();
            let state = &mut *guard;
            let mut letters = Vec::new();
            let change = state.next_change();
            for (token, link) in &mut state.links {
                if link.tab == tab && link.antigravity {
                    link.on_chat(chat, change);
                    letters.extend(state.outbox.chat_is(token, chat));
                }
            }
            let now = chat.map(|id| ChatOf::Id(id.to_owned()));
            let kept = state.drop_kept(|kept| match kept {
                Kept::Gemini(letter) => letter.to == tab && !letter.is_for(now.as_ref()),
                Kept::Claude { .. } => false,
            });
            state.readers.reader_on(tab, chat);
            let left = state.queue.drop_left(tab, chat);
            let unreached = state.queue.drop_unreached(tab, chat);
            let asks = state.asks.chat_left(tab, chat);
            (asks, state.sender_left(left), unreached, letters, kept)
        };
        core.too_late(kept);
        if asks || !waiters.is_empty() || !unreached.is_empty() {
            core.changed();
        }
        gemini::left(core, unreached, letters);
        for waiter in waiters {
            let _ = waiter.try_send(Outcome::Cancelled);
        }
    }

    /// The `claude` on this link is on this chat now; `None` once it has ended.
    pub fn runs(&self, token: &str, chat: Option<&str>) {
        let Some(core) = &self.0 else { return };
        let mut state = core.state();
        let change = state.next_change();
        let Some(link) = state.links.get_mut(token) else {
            return;
        };
        link.on_chat(chat, change);
        let tab = link.tab;
        if let Some(chat) = chat {
            state.readers.read_on(tab, chat);
        }
    }

    /// The switch in Settings. A Claude chat keeps the tools it started with; an Antigravity chat stops at once.
    pub fn messages(&self, on: bool) {
        let Some(core) = &self.0 else { return };
        let (gone, letters, kept) = {
            let mut state = core.state();
            state.silent = !on;
            if on {
                return;
            }
            state.readers.clear();
            let change = state.next_change();
            for link in state.links.values_mut() {
                link.shown_since = change;
            }
            let kept = state.drop_kept(|kept| matches!(kept, Kept::Gemini(_)));
            (state.queue.drop_gemini(), state.outbox.clear(), kept)
        };
        core.too_late(kept);
        gemini::drop_all(core, letters, serve::SILENT, SILENT_TOO_LATE);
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
                sightings: Vec::new(),
                ended: VecDeque::new(),
                sender: None,
                waits,
                messages,
                antigravity: false,
                shown_since: 0,
                shows: None,
                empty: false,
                began: None,
                typed: Vec::new(),
                news: Vec::new(),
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
        let (sent, received, letters, kept) = {
            let mut state = core.state();
            let Some(link) = state.links.remove(token) else {
                return;
            };
            let letters = state.outbox.closed(token);
            state.asks.closed(token);
            // The tab runs again already, so only what its old run sent ends here.
            let again = state.links.values().any(|l| l.tab == link.tab);
            let mut kept = Vec::new();
            let gone = if again {
                let hello = link.hello.as_ref().map(|h| h.run.clone());
                let mut runs: Vec<String> = hello.into_iter().chain(link.sender).collect();
                runs.dedup();
                runs.iter()
                    .flat_map(|run| state.queue.drop_run(link.tab, run))
                    .collect()
            } else {
                state.early_cancels.retain(|(tab, _)| *tab != link.tab);
                kept = state.drop_kept(|kept| kept.to() == link.tab);
                state.queue.drop_tab(link.tab)
            };
            let (sent, received): (Vec<_>, Vec<_>) =
                gone.into_iter().partition(|p| p.from == link.tab);
            (state.sender_left(sent), received, letters, kept)
        };
        core.too_late(kept);
        for waiter in sent {
            let _ = waiter.try_send(Outcome::Cancelled);
        }
        for pending in received {
            let _ = pending.waiter.try_send(Outcome::Failed {
                reason: "the target tab closed before the user approved it.".to_owned(),
            });
        }
        gemini::drop_all(
            core,
            letters,
            "the target tab closed before it was delivered.",
            "the target tab closed while it was being delivered, so it may not have arrived.",
        );
        core.changed();
    }

    /// Ends every waiting call plainly, for an app that is closing.
    pub fn shutdown(&self) {
        let Some(core) = &self.0 else { return };
        let (waiters, letters) = {
            let mut state = core.state();
            state.closing = true;
            state.asks.closing();
            let tabs: Vec<TabId> = state.links.values().map(|l| l.tab).collect();
            let waiters: Vec<_> = tabs
                .into_iter()
                .flat_map(|tab| state.queue.drop_tab(tab))
                .map(|p| p.waiter)
                .collect();
            (waiters, state.outbox.clear())
        };
        gemini::drop_all(
            core,
            letters,
            "Cerberus closed before it was delivered.",
            "Cerberus closed while it was being delivered, so it may not have arrived.",
        );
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
        let Some(link) = state.links.get_mut(token) else {
            return;
        };
        for (_, sighting, seen) in &mut link.sightings {
            if sighting.feed(bytes) {
                let _ = seen.try_send(());
            }
        }
    }

    /// The tab started or finished a turn; not proof a delivery landed, since the user may have started it.
    pub fn working(&self, token: &str, busy: bool) {
        let Some(core) = &self.0 else { return };
        if let Some(link) = core.state().links.get_mut(token) {
            link.is_busy(busy);
        }
    }

    /// Types a message that was given to a chat but never showed into its input, once. One for an Antigravity chat waits until its prompt is free.
    pub fn type_in(
        &self,
        id: u64,
        type_into: impl Fn(SessionId, &[u8]) -> io::Result<()>,
    ) -> Result<Decided, BridgeError> {
        let core = self.0.as_ref().ok_or(BridgeError::NotKept)?;
        let claude = core.state().unseen.get(&id).map(|kept| match kept {
            Kept::Claude { to, .. } => Some(*to),
            Kept::Gemini(_) => None,
        });
        // Out of the lock before the hook, which reaches other parts of the app.
        let claude = claude.ok_or(BridgeError::NotKept)?;
        if claude.is_some_and(|to| core.hooks.asks(to)) {
            return Err(BridgeError::Asking);
        }
        // Before the message is taken out, so one that the page only held up can be tried again.
        if let Some(to) = claude {
            page_ready(core, to).map_err(BridgeError::NotTyped)?;
        }
        let kept = core.state().unseen.remove(&id);
        let Some(kept) = kept else {
            // Its tab closed meanwhile, or the user closed the notice.
            if let Some(to) = claude {
                core.hooks.done_typing(to, false);
            }
            return Err(BridgeError::NotKept);
        };
        let typed = match kept {
            Kept::Claude { from, to, body } => paste(core, to, &body, type_into)
                .map(|()| Decided::Prefilled { from, to })
                .map_err(BridgeError::NotTyped),
            Kept::Gemini(letter) => gemini::type_in(core, letter),
        };
        if typed.is_err() {
            core.too_late(vec![id]);
        }
        typed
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

    /// Acts on the user's choice; blocks while an approved message is delivered to a Claude tab, ~10 s at most.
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
        if let Some(chat) = pending.to_gemini.clone() {
            return Ok(gemini::approve(core, (pending, &chat), &text));
        }
        let edited = (text != pending.text).then(|| text.clone());
        let from_label = core.hooks.label(pending.from).text();
        let (from, target) = (pending.from, pending.to);
        // With two Gemini chats asking one Claude chat, only an answer by message surely reaches the right one.
        let who = if pending.gemini.is_some() {
            ", a Gemini chat"
        } else {
            ""
        };
        let body = format!(
            "[Cerberus: a message from tab \"{from}\" ({from_label}){who}, approved by the user. Reply with send_to_tab to tab \"{from}\".]\n{text}"
        );
        let mut reads = None;
        if let Some(chat) = pending.gemini {
            let mut state = core.state();
            let Some(of) = state.by_tab(target).and_then(|l| l.shows.clone()) else {
                drop(state);
                let reason = serve::UNKNOWN_CHAT.to_owned();
                let _ = pending.waiter.try_send(Outcome::Failed {
                    reason: reason.clone(),
                });
                return Ok(Decided::Failed { reason });
            };
            let reading = Reading {
                by: Place { tab: from, chat },
                of: Place {
                    tab: target,
                    chat: of,
                },
                since: now_ms(),
            };
            let shown = state.both_shown(&reading);
            // An earlier approval gives nothing out while this one is under way, as its replies may be older than this message.
            let before = state.readers.hold(&reading);
            reads = Some((reading, shown, before));
        }
        // Stamped before delivery, since the turn it starts can begin before the tab shows the message.
        let sent_at = Instant::now();
        let landed = land(core, (from, target), &from_label, &body, type_into);
        if matches!(landed, Landed::Seen | Landed::Unseen)
            && let Some(link) = core.state().by_tab_mut(target)
        {
            link.delivered_at = Some(sent_at);
        }
        // Before the sender hears of it, since it may look for the answer at once.
        if let Some((reading, shown, before)) = reads {
            let mut state = core.state();
            if matches!(landed, Landed::Failed(_)) {
                state.readers.let_go(&reading, before);
            } else if shown.is_some() && state.both_shown(&reading) == shown {
                state.readers.allow(reading);
            }
        }
        let (outcome, decided) = match landed {
            Landed::Seen => (
                Outcome::Delivered { to, edited },
                Decided::Delivered { from, to: target },
            ),
            Landed::Unseen => {
                let kept = Kept::Claude {
                    from,
                    to: target,
                    body,
                };
                core.state().unseen.insert(id, kept);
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
