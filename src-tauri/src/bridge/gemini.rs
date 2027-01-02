//! Getting approved messages into Antigravity chats: `outbox` decides, and this hands over, types in and tells both sides.

use std::io;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread;
use std::time::{Duration, Instant};

use crate::bridge::check::{Sighting, prefill_agy, to_gemini};
use crate::bridge::news::{Writer, earlier, took};
use crate::bridge::outbox::{Due, Gone, Why};
use crate::bridge::queue::{ChatOf, Pending};
use crate::bridge::serve::write_line;
use crate::bridge::wire::{Answer, Outcome, Reply};
use crate::bridge::{Bridge, BridgeError, Core, Decided, Kept, State, TabLink, link};
use crate::checklist::notes::{Moment, NotesAsk};
use crate::live::agy::AgentState;
use crate::saved::TabId;

/// How long the tab has to show a message that Antigravity took.
const SHOW_WAIT: Duration = Duration::from_millis(if cfg!(test) { 1_500 } else { 5_000 });
/// How long a sender's call stays open for a message that still waits: long enough for most steps, and short enough that two chats never hold each other up.
const HOLD: Duration = Duration::from_millis(if cfg!(test) { 4_000 } else { 10_000 });

const LEFT_CHAT: &str = "the user went on to another chat in that tab before it was delivered.";
/// It is not told which of the two it was, as the status line doesn't say.
const NO_LONGER_EMPTY: &str = "that tab's chat was still empty, and the user began it or opened another one before the message was typed in. Send it again if it should go to the chat that is there now.";

fn why_left(chat: Option<&ChatOf>) -> String {
    let empty = chat == Some(&ChatOf::Empty);
    if empty { NO_LONGER_EMPTY } else { LEFT_CHAT }.to_owned()
}

/// Why a message can't go to a chat whose Gemini has no tools to answer with.
pub(super) fn no_tools(tab: TabId) -> String {
    format!(
        "Gemini in tab \"{tab}\" can't get messages yet: the user has to write to that chat first, and its answer has to be finished."
    )
}

/// An approved message, with what its two sides are told by.
pub(super) struct Letter {
    pub id: u64,
    /// This chat alone hears of it later.
    pub from: Writer,
    pub to: TabId,
    /// The only chat it is for.
    chat: ChatOf,
    to_name: String,
    edited: Option<String>,
    /// Stands in the body, and tells it from every other message on the screen.
    mark: String,
    body: String,
    /// The sender's open call, until it is answered.
    waiter: Option<SyncSender<Outcome>>,
}

impl Letter {
    pub fn is_for(&self, chat: Option<&ChatOf>) -> bool {
        chat.is_some_and(|chat| chat.same(&self.chat))
    }
}

enum Fate {
    Seen,
    /// Antigravity took it or it was typed in, and the tab did not show it.
    Unseen,
    Typed,
    Failed(String),
}

type Ends = Vec<(Letter, Fate)>;

impl State {
    /// The tab's Antigravity chat when messages can reach it, now or once it has its tools, with its link's token.
    pub(super) fn gemini(&self, tab: TabId) -> Option<(&str, &TabLink)> {
        self.links
            .iter()
            .filter(|(_, l)| l.tab == tab && l.antigravity && l.messages && !self.silent)
            // A tab that starts again has its old link too until the old program has ended.
            .max_by_key(|(_, l)| l.born)
            .map(|(token, l)| (token.as_str(), l))
    }

    /// The chat a message to the tab is for.
    pub(super) fn gemini_chat(&self, tab: TabId) -> Option<ChatOf> {
        self.gemini(tab)?.1.chat_now()
    }
}

/// Sends an approved message on its way; what isn't over at once is told to both sides later.
pub(super) fn approve(
    core: &Arc<Core>,
    (pending, for_chat): (Pending<SyncSender<Outcome>>, &ChatOf),
    text: &str,
) -> Decided {
    let (from, to, id) = (pending.from, pending.to, pending.id);
    let to_name = core.hooks.label(to).told(pending.gemini.is_some());
    let writes = if pending.gemini.is_some() {
        "Gemini"
    } else {
        "Claude"
    };
    // Without the account, as the whole text goes to Google.
    let place = core.hooks.label(from).unnamed();
    let mark = link::random_hex(2).unwrap_or_else(|_| id.to_string());
    let body = format!(
        "{} ({writes}, {place}), approved by the user. Reply with send_to_tab to tab \"{from}\".]\n{text}",
        to_gemini(&mark, from)
    );
    let mut state = core.state();
    let by = state
        .links
        .values()
        .find(|l| l.tab == from)
        .and_then(|l| l.shows.clone());
    let letter = Letter {
        id,
        from: (from, pending.gemini.or(by)),
        to,
        chat: for_chat.clone(),
        to_name,
        edited: (text != pending.text).then(|| text.to_owned()),
        mark,
        body,
        waiter: Some(pending.waiter),
    };
    let there = state
        .gemini(to)
        .map(|(token, link)| (token.to_owned(), link.chat_now()));
    // Both were so when it was sent, and what changed since has just not been told.
    let ends = match there {
        Some((token, now)) if letter.is_for(now.as_ref()) => {
            let size = letter.body.len();
            state.outbox.put(id, (&token, for_chat), size, letter);
            drop(state);
            settle(core, &token)
        }
        there => {
            drop(state);
            let why = if there.is_some() {
                why_left(Some(for_chat))
            } else {
                "the target tab is closed.".to_owned()
            };
            vec![(letter, Fate::Failed(why))]
        }
    };
    if let Some(decided) = tell(core, ends, Some(id)) {
        return decided;
    }
    later(core, HOLD, move |core| let_go(core, id));
    waits(core, id, (from, to))
}

/// What the popup says of a message that is on its way; a change of that is told later.
fn waits(core: &Core, id: u64, (from, to): (TabId, TabId)) -> Decided {
    let mut state = core.state();
    let why = state.outbox.why(id);
    state.outbox.told(id, why.unwrap_or(Why::Step));
    Decided::Waiting { id, from, to, why }
}

/// Has a message that did not show typed in, as the user asked, while its tab is still on the chat it was approved for.
pub(super) fn type_in(core: &Arc<Core>, letter: Letter) -> Result<Decided, BridgeError> {
    let (id, from, to) = (letter.id, letter.from.0, letter.to);
    let token = {
        let mut state = core.state();
        let token = state
            .gemini(to)
            .filter(|(_, l)| letter.is_for(l.chat_now().as_ref()))
            .map(|(token, _)| token.to_owned())
            .ok_or(BridgeError::NotKept)?;
        let chat = letter.chat.clone();
        state
            .outbox
            .put_typed(id, (&token, &chat), letter.body.len(), letter);
        token
    };
    let ends = settle(core, &token);
    Ok(tell(core, ends, Some(id)).unwrap_or_else(|| waits(core, id, (from, to))))
}

/// Answers the sender's call although its message still waits or is being taken; what becomes of it is told with the chat's next call.
fn let_go(core: &Arc<Core>, id: u64) {
    let mut state = core.state();
    let why = state.outbox.why(id);
    let Some(letter) = state.outbox.letter_mut(id) else {
        return;
    };
    let (to, edited) = (letter.to_name.clone(), letter.edited.clone());
    if let Some(waiter) = letter.waiter.take() {
        let _ = waiter.try_send(Outcome::Waiting { to, edited, why });
    }
}

fn later(core: &Arc<Core>, after: Duration, then: impl FnOnce(&Arc<Core>) + Send + 'static) {
    let weak = Arc::downgrade(core);
    let waiting = thread::Builder::new().spawn(move || {
        thread::sleep(after);
        if let Some(core) = weak.upgrade() {
            then(&core);
        }
    });
    if let Err(e) = waiting {
        eprintln!("bridge: no thread for a message to Antigravity: {e}");
    }
}

/// Types in what is due once the prompt is free for it, and looks again later when it isn't.
fn settle(core: &Arc<Core>, token: &str) -> Ends {
    let (tab, pty, chat) = {
        let mut state = core.state();
        match state.outbox.due(token, Instant::now()) {
            Due::Nothing => return Vec::new(),
            Due::Later(after) => {
                drop(state);
                look(core, token, after);
                return Vec::new();
            }
            Due::Load => {
                drop(state);
                load(core, token);
                return Vec::new();
            }
            Due::NoTools => {
                let failed = |letter: Letter| {
                    let why = no_tools(letter.to);
                    (letter, Fate::Failed(why))
                };
                let letters = state.outbox.without_tools(token).into_iter();
                return letters.map(failed).collect();
            }
            Due::Look => {}
        }
        let Some(link) = state.links.get(token) else {
            return Vec::new();
        };
        (link.tab, link.pty, link.chat_now())
    };
    let found = core.hooks.prompt_of(tab);
    let (ids, text) = {
        let mut state = core.state();
        let found = (chat.as_ref(), found);
        match state.outbox.looked(token, found, Instant::now()) {
            Ok(ids) => {
                let letters = ids.iter().filter_map(|&id| state.outbox.letter(id));
                let (typed, bodies): (Vec<_>, Vec<_>) =
                    letters.map(|l| (l.from.clone(), l.body.clone())).unzip();
                // Before it is typed, as the user can press Enter before it was seen there.
                if let Some(link) = state.links.get_mut(token) {
                    link.typed = typed;
                }
                (ids, bodies.join("\n\n"))
            }
            Err(due) => {
                drop(state);
                if let Due::Later(after) = due {
                    look(core, token, after);
                }
                return Vec::new();
            }
        }
    };
    let typed = pty.ok_or_else(|| "the target tab is closed.".to_owned());
    let typed = typed.and_then(|pty| {
        core.hooks
            .type_into(pty, prefill_agy(&text).as_bytes())
            .map_err(|e| format!("could not type into the target tab: {e}"))
    });
    let stands = typed.is_ok() && core.hooks.stands_in(tab, &text);
    let mut state = core.state();
    let link = state.links.get_mut(token);
    let shows = link.as_ref().and_then(|l| l.chat_now());
    if !stands && let Some(link) = link {
        link.typed.clear();
    }
    ids.into_iter()
        .filter_map(|id| {
            let letter = state.outbox.end(id)?;
            let fate = match &typed {
                Err(why) => Fate::Failed(why.clone()),
                Ok(()) if stands && letter.is_for(shows.as_ref()) => Fate::Typed,
                Ok(()) => Fate::Unseen,
            };
            Some((letter, fate))
        })
        .collect()
}

/// Has the tools loaded on a thread of its own, as that takes the tab's page a few seconds.
fn load(core: &Arc<Core>, token: &str) {
    let token = token.to_owned();
    later(core, Duration::ZERO, move |core| {
        let Some(tab) = core.state().links.get(&token).map(|link| link.tab) else {
            return;
        };
        let found = core.hooks.load_tools(tab);
        let due = core.state().outbox.loaded(&token, found, Instant::now());
        if let Due::Later(after) = due {
            look(core, &token, after);
        }
    });
}

/// Antigravity asked for Gemini's tools, so what waits for them can go in.
pub(super) fn listed(core: &Arc<Core>, token: &str) {
    core.state().outbox.listed(token, Instant::now());
    look(core, token, Duration::ZERO);
}

/// The same on a thread of its own, since what told of the change must not wait for the tab's input.
fn look(core: &Arc<Core>, token: &str, after: Duration) {
    let token = token.to_owned();
    later(core, after, move |core| {
        let ends = settle(core, &token);
        tell(core, ends, None);
        say_turned(core, &token);
    });
}

/// Tells the user of each message to the tab that now waits for something else than he was told.
fn say_turned(core: &Arc<Core>, token: &str) {
    let (turned, again) = {
        let mut state = core.state();
        let (turned, again) = state.outbox.turned(token, Instant::now());
        let ends = |(id, why)| {
            let letter = state.outbox.letter(id)?;
            Some((id, letter.from.0, letter.to, why))
        };
        let turned: Vec<_> = turned.into_iter().filter_map(ends).collect();
        (turned, again)
    };
    for (id, from, to, why) in turned {
        let why = Some(why);
        core.hooks
            .landed(id, Decided::Waiting { id, from, to, why });
    }
    if let Some(after) = again {
        let token = token.to_owned();
        later(core, after, move |core| say_turned(core, &token));
    }
}

/// Tells the senders and the popup what became of these; the one numbered `own` is handed back for the popup's own call instead.
fn tell(core: &Core, ends: Ends, own: Option<u64>) -> Option<Decided> {
    let mut mine = None;
    for (mut letter, fate) in ends {
        let (id, from, to) = (letter.id, letter.from.0, letter.to);
        let (to_name, edited) = (letter.to_name.clone(), letter.edited.clone());
        let unseen = matches!(fate, Fate::Unseen);
        let (outcome, decided) = match fate {
            Fate::Seen => (
                Outcome::Delivered {
                    to: to_name,
                    edited,
                },
                Decided::Delivered { from, to },
            ),
            Fate::Typed => (
                Outcome::Prefilled {
                    to: to_name,
                    edited,
                },
                Decided::Prefilled { from, to },
            ),
            Fate::Unseen => (
                Outcome::Unshown {
                    to: to_name,
                    edited,
                },
                Decided::Unconfirmed { id, from, to },
            ),
            Fate::Failed(reason) => (
                Outcome::Failed {
                    reason: reason.clone(),
                },
                Decided::Failed { reason },
            ),
        };
        if let Some(waiter) = letter.waiter.take() {
            let _ = waiter.try_send(outcome);
        } else {
            let news = earlier(&letter.to_name, &outcome, Answer::Comes);
            core.state().keep_news(&letter.from, news);
        }
        let mut too_late = false;
        if unseen {
            let mut state = core.state();
            let shows = state.gemini_chat(to);
            // The tab can have gone on since, and what was kept for the chat it left was dropped then.
            too_late = state.silent || !letter.is_for(shows.as_ref());
            if !too_late {
                state.unseen.insert(id, Kept::Gemini(letter));
            }
        }
        if own == Some(id) {
            mine = Some(decided);
        } else {
            core.hooks.landed(id, decided);
        }
        if too_late {
            core.too_late(vec![id]);
        }
    }
    mine
}

/// Ends messages that no way can take any more.
pub(super) fn drop_all(core: &Core, gone: Vec<Gone<Letter>>, untouched: &str, touched: &str) {
    let ends = gone
        .into_iter()
        .map(|g| {
            let why = if g.untouched { untouched } else { touched };
            (g.letter, Fate::Failed(why.to_owned()))
        })
        .collect();
    tell(core, ends, None);
}

/// Ends what was for a chat its tab has left: `asked` still waited for the user, `letters` were approved.
pub(super) fn left(core: &Core, asked: Vec<Pending<SyncSender<Outcome>>>, letters: Vec<Letter>) {
    for pending in asked {
        let reason = why_left(pending.to_gemini.as_ref());
        let _ = pending.waiter.try_send(Outcome::Failed {
            reason: reason.clone(),
        });
        core.hooks.landed(pending.id, Decided::Failed { reason });
    }
    let failed = |letter: Letter| {
        let why = why_left(Some(&letter.chat));
        (letter, Fate::Failed(why))
    };
    tell(core, letters.into_iter().map(failed).collect(), None);
}

/// Answers the hook before a call of the model: the chat's notes, and what waits for it.
pub(super) fn step(
    core: &Arc<Core>,
    (tab, token): (TabId, &str),
    stream: &link::Stream,
    (session, moment, first): (String, Moment, bool),
) -> io::Result<()> {
    let due = NotesAsk::Due {
        session: session.clone(),
        moment,
    };
    let (notes, error) = core.hooks.notes(tab, None, &due);
    let notes = if error { String::new() } else { notes };
    let (ids, messages, shown) = {
        let mut state = core.state();
        let takes = state
            .links
            .get(token)
            .is_some_and(|l| l.antigravity && l.messages);
        // Before anything is handed over: the Enter that began this turn has taken along what stood in the prompt.
        if first
            && let Some(link) = state.links.get_mut(token)
            && !link.shows_another(&session)
        {
            link.typed.clear();
            if std::mem::take(&mut link.empty) {
                link.began = Some(session.clone());
            }
        }
        // What comes with this call would only be summarized away.
        let keeps = takes && !state.silent && moment != Moment::Compacting;
        let handed = state
            .outbox
            .step((token, &session), first, keeps, Instant::now());
        let mut sightings = Vec::new();
        let (mut ids, mut messages, mut shown) = (Vec::new(), Vec::new(), Vec::new());
        for (id, letter) in handed {
            let (seen, shows) = mpsc::sync_channel(1);
            sightings.push((id, Sighting::to_gemini(&letter.mark, letter.from.0), seen));
            ids.push(id);
            messages.push(letter.body.clone());
            shown.push((id, shows));
        }
        // Watched before it is handed over, so a tab that shows it at once is still seen.
        if let Some(link) = state.links.get_mut(token).filter(|_| !ids.is_empty()) {
            // An earlier step may still look for its own.
            link.sightings.extend(sightings);
            core.watching.store(true, Ordering::Release);
        }
        (ids, messages, shown)
    };
    let answered = write_line(stream, &Reply::Step { notes, messages });
    if ids.is_empty() {
        answered?;
        return link::finish(stream);
    }
    if answered.is_err() || !took(stream) {
        // First, as the next step can take them once they are given back.
        unwatch(core, token, &ids);
        let gone = core.state().outbox.given_back(&ids);
        left(core, Vec::new(), gone);
        look(core, token, Duration::ZERO);
        return answered;
    }
    core.state().outbox.written(&ids);
    let until = Instant::now() + SHOW_WAIT;
    let seen = |shows: &Receiver<()>| {
        let wait = until.saturating_duration_since(Instant::now());
        shows.recv_timeout(wait).is_ok()
    };
    let shown: Vec<_> = shown.iter().map(|(id, it)| (*id, seen(it))).collect();
    unwatch(core, token, &ids);
    let ends = {
        let mut state = core.state();
        let end = |(id, seen)| {
            let fate = if seen { Fate::Seen } else { Fate::Unseen };
            Some((state.outbox.end(id)?, fate))
        };
        shown.into_iter().filter_map(end).collect()
    };
    tell(core, ends, None);
    Ok(())
}

fn unwatch(core: &Core, token: &str, ids: &[u64]) {
    let mut state = core.state();
    if let Some(link) = state.links.get_mut(token) {
        link.sightings.retain(|(id, ..)| !ids.contains(id));
    }
    let still = state.links.values().any(|l| !l.sightings.is_empty());
    core.watching.store(still, Ordering::Release);
}

/// Whether the turn that is about to end goes on, as a message waits for one more step.
pub(super) fn stopping(core: &Core, token: &str, session: &str) -> bool {
    let mut state = core.state();
    let takes = state
        .links
        .get(token)
        .is_some_and(|l| l.antigravity && l.messages);
    takes && !state.silent && state.outbox.stop((token, session), Instant::now())
}

impl Bridge {
    /// What the tab's `agy` is doing now, by its follower.
    pub fn agy_is(&self, tab: TabId, now: AgentState) {
        let Some(core) = &self.0 else { return };
        let mut state = core.state();
        // A tab that starts again has its old link too until the old program has ended.
        let of = state
            .links
            .iter()
            .filter(|(_, l)| l.antigravity && l.tab == tab)
            .max_by_key(|(_, l)| l.born);
        let Some(token) = of.map(|(token, _)| token.clone()) else {
            return;
        };
        state.outbox.prompt(&token, now);
        let waits = state.outbox.waits_for(&token);
        drop(state);
        if waits {
            look(core, &token, Duration::ZERO);
        }
    }

    /// The tab's turn began or is over, with its background commands, as its mark says.
    pub fn agy_works(&self, tab: TabId, busy: bool) {
        let Some(core) = &self.0 else { return };
        for link in core.state().links.values_mut() {
            if link.tab == tab && link.antigravity {
                link.is_busy(busy);
            }
        }
    }
}
