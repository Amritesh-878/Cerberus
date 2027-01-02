//! The bridge pipe: each helper connection carries one ask, and a `Listen` stays open for orders.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use crate::bridge::adding;
use crate::bridge::check;
use crate::bridge::gemini;
use crate::bridge::inbox;
use crate::bridge::news::{self, Sent};
use crate::bridge::peek;
use crate::bridge::queue::run_of;
use crate::bridge::wire::{
    Answer, Ask, AskKind, MOST_LINE, MOST_MESSAGE, Order, Outcome, Reply, TabEntry,
};
use crate::bridge::{Core, Hello, State, link};
use crate::checklist::chat::LEFT;
use crate::saved::TabId;

// Every tab holds one connection open and one per waiting message; more than this is not Cerberus.
const MOST_CONNECTIONS: usize = 256;
/// How long a new helper waits for the one it replaces to be seen gone, as when Claude Code restarts its servers.
const TAKEOVER_WAIT: Duration = Duration::from_secs(2);
const TAKEOVER_POLL: Duration = Duration::from_millis(25);
/// How long the status line has to name a chat whose first step a hook has told, which it does within half a second.
const NAMED_WAIT: Duration = Duration::from_secs(2);

/// What an Antigravity tab's token may ask for, every ask by name so that a new one has to be decided here.
fn antigravity_may(ask: &AskKind) -> bool {
    match ask {
        AskKind::Notes { .. }
        | AskKind::ReadChecklist
        | AskKind::UpdateChecklist { .. }
        | AskKind::ReadServices { .. }
        | AskKind::ControlService { .. }
        | AskKind::AddService { .. }
        | AskKind::Cancel { .. }
        | AskKind::List
        | AskKind::Send { .. }
        | AskKind::Wait { .. }
        | AskKind::Read { .. }
        | AskKind::Step { .. }
        | AskKind::Stopping { .. }
        | AskKind::Listed
        | AskKind::News => true,
        // They are about Claude Code's inbox, which an `agy` has none of; its hooks bring its messages.
        AskKind::Listen { .. } | AskKind::Facts { .. } | AskKind::Delivered { .. } => false,
    }
}

pub(super) const SILENT: &str = "the user has switched off messages in Cerberus's settings.";
pub(super) const UNKNOWN_CHAT: &str =
    "Cerberus doesn't know that tab's chat yet. Try again in a moment.";
/// Without the chat's name a program that another chat left running would write and read as the one on screen.
const UNNAMED: &str = "this Antigravity doesn't tell Cerberus which chat is asking, so its chats can't use messages. Antigravity 1.6.6 does.";

/// The chat that asks, by its tab's token.
#[derive(Clone, Copy)]
pub(super) struct Caller<'a> {
    pub token: &'a str,
    /// Where its program names it.
    pub chat: Option<&'a str>,
}

pub fn listen(core: &Arc<Core>) -> io::Result<()> {
    let mut listener = link::Listener::bind(&core.name)?;
    let core = Arc::clone(core);
    let open = Arc::new(AtomicUsize::new(0));
    thread::Builder::new().spawn(move || {
        loop {
            let stream = match listener.accept() {
                Ok(Ok(stream)) => stream,
                Ok(Err(e)) => {
                    eprintln!("bridge: a helper left early: {e}");
                    continue;
                }
                Err(e) => {
                    eprintln!("bridge: stopped listening: {e}");
                    return;
                }
            };
            if open.fetch_add(1, Ordering::AcqRel) >= MOST_CONNECTIONS {
                open.fetch_sub(1, Ordering::AcqRel);
                continue;
            }
            let core = Arc::clone(&core);
            let open = Arc::clone(&open);
            let started = thread::Builder::new().spawn(move || {
                if let Err(e) = answer(&core, stream) {
                    eprintln!("bridge: could not answer a helper: {e}");
                }
                open.fetch_sub(1, Ordering::AcqRel);
            });
            if started.is_err() {
                eprintln!("bridge: no thread for a helper");
            }
        }
    })?;
    Ok(())
}

/// Waits for the name of a chat that began a moment ago, as its first tool call can come before that and would count as one of another chat.
fn until_named(core: &Core, ask: &Ask) {
    let until = Instant::now() + NAMED_WAIT;
    let begins = || {
        let state = core.state();
        let link = state.links.get(&ask.token);
        link.is_some_and(|l| l.is_beginning(ask.chat.as_deref()))
    };
    while begins() && Instant::now() < until {
        thread::sleep(TAKEOVER_POLL);
    }
}

fn answer(core: &Arc<Core>, stream: link::Stream) -> io::Result<()> {
    let mut line = String::new();
    BufReader::new((&stream).take(MOST_LINE)).read_line(&mut line)?;
    // The reader's own error would quote the line, which can hold a message or an item.
    let ask: Ask =
        serde_json::from_str(&line).map_err(|_| io::Error::other("its line does not read"))?;
    until_named(core, &ask);
    let link = {
        let state = core.state();
        state.links.get(&ask.token).map(|l| {
            let left = l.is_left(ask.chat.as_deref());
            let silent = l.antigravity && state.silent;
            (l.tab, l.messages, l.antigravity, left, silent)
        })
    };
    let Some((tab, messages, antigravity, left, silent)) = link else {
        // A wrong token learns nothing, not even that the pipe is Cerberus.
        return Ok(());
    };
    let by = Caller {
        token: &ask.token,
        chat: ask.chat.as_deref(),
    };
    let reply = match ask.kind {
        // The helper offers nothing else there, but anything the chat starts has the token too.
        kind if antigravity && !antigravity_may(&kind) => Reply::Told {
            text: "An Antigravity chat can't do that in Cerberus.".to_owned(),
            error: true,
        },
        _ if left => Reply::Told {
            text: LEFT.to_owned(),
            error: true,
        },
        AskKind::Notes { want } => {
            let (text, error) = core.hooks.notes(tab, by.chat, &want);
            Reply::Told { text, error }
        }
        AskKind::ReadChecklist => {
            let (text, error) = core.hooks.read_checklist(tab, by.chat);
            Reply::Told { text, error }
        }
        AskKind::UpdateChecklist { changes } => {
            let (text, error) = core.hooks.update_checklist(tab, by.chat, &changes);
            Reply::Told { text, error }
        }
        AskKind::ReadServices { service, lines } => {
            let (text, error) = core.hooks.read_services(tab, service, lines);
            Reply::Told { text, error }
        }
        AskKind::ControlService { service, action } => {
            let (text, error) = core.hooks.control_service(tab, service, action);
            Reply::Told { text, error }
        }
        AskKind::AddService { call, wanted } => {
            let (text, error) = adding::ask(
                core,
                (tab, &ask.token, ask.chat.clone()),
                call,
                &wanted,
                &stream,
            );
            Reply::Told { text, error }
        }
        AskKind::Cancel { call } => {
            cancel(core, tab, call);
            Reply::Ok
        }
        AskKind::Step {
            session,
            moment,
            first,
        } if antigravity => {
            let turn = (session, moment, first);
            return gemini::step(core, (tab, &ask.token), &stream, turn);
        }
        AskKind::Stopping { session } if antigravity => Reply::Stopping {
            goes_on: gemini::stopping(core, &ask.token, &session),
        },
        AskKind::Listed if antigravity => {
            gemini::listed(core, &ask.token);
            Reply::Ok
        }
        AskKind::Step { .. } | AskKind::Stopping { .. } | AskKind::Listed => Reply::Refused {
            reason: "only an Antigravity chat asks that".to_owned(),
        },
        AskKind::News => return news::answer(core, by, &stream),
        // The helper leaves these tools out, but anything the chat starts has the token too.
        _ if !messages => Reply::Refused {
            reason: "messages between accounts are off in this tab".to_owned(),
        },
        _ if silent => Reply::Refused {
            reason: SILENT.to_owned(),
        },
        _ if antigravity && by.chat.is_none() => Reply::Refused {
            reason: UNNAMED.to_owned(),
        },
        AskKind::Listen {
            messaging,
            pipe,
            run,
        } => {
            return listening(core, &ask.token, stream, (messaging, pipe), &run);
        }
        AskKind::Facts {
            version,
            peer_protocol,
        } => {
            if let Some(link) = core.state().links.get_mut(&ask.token) {
                link.facts = Some((version, peer_protocol));
            }
            core.changed();
            Reply::Ok
        }
        AskKind::List => Reply::Tabs {
            tabs: reachable(core, &ask.token),
        },
        AskKind::Send { call, to, message } => {
            // Decided before the send, since the target can close while the user reads.
            let answer = answer_to(core, antigravity, &to);
            let sent = send(core, by, call, &to, message, &stream);
            return news::sent(core, &stream, sent, answer);
        }
        AskKind::Wait { to, timeout_s } => {
            let (text, error) = peek::wait(core, by, &to, timeout_s);
            Reply::Told { text, error }
        }
        AskKind::Read { to } => {
            let (text, error) = peek::read(core, by, &to);
            Reply::Told { text, error }
        }
        AskKind::Delivered { id, written } => {
            let mut state = core.state();
            // Another tab's helper could guess an id; only the target's answer counts.
            if state.deliveries.get(&id).is_some_and(|(to, _)| *to == tab)
                && let Some((_, waiting)) = state.deliveries.remove(&id)
            {
                let _ = waiting.try_send(written);
            }
            Reply::Ok
        }
    };
    write_line(&stream, &reply)?;
    link::finish(&stream)
}

/// Takes the call out of the popup, or notes it for one still on its way.
fn cancel(core: &Core, tab: TabId, call: String) {
    let waiter = {
        let mut state = core.state();
        let message = state.queue.cancel(tab, &call);
        if message.is_none() && !state.asks.cancel(tab, &call) {
            state.early_cancels.insert((tab, call));
            return;
        }
        message.map(|pending| pending.waiter)
    };
    if let Some(waiter) = waiter {
        let _ = waiter.try_send(Outcome::Cancelled);
    }
    core.changed();
}

fn listening(
    core: &Arc<Core>,
    token: &str,
    stream: link::Stream,
    (messaging, pipe): (bool, Option<String>),
    run: &str,
) -> io::Result<()> {
    // Checked before it is kept, so words in its place never go along with a message.
    let pipe = pipe.filter(|pipe| inbox::is_address(pipe));
    let peer = link::Peer::of(&stream);
    let listen = Arc::new(Mutex::new(stream));
    // Held until Ready is written, so no order reaches the helper ahead of it.
    let first = listen.lock().unwrap_or_else(PoisonError::into_inner);
    let deadline = Instant::now() + TAKEOVER_WAIT;
    let ended = loop {
        let mut state = core.state();
        let Some(link) = state.links.get_mut(token) else {
            return Ok(());
        };
        // The token is in every process the chat starts, so only a helper whose own run has ended is replaced.
        if link
            .hello
            .as_ref()
            .is_some_and(|h| h.watched && h.run != run)
        {
            if Instant::now() >= deadline {
                eprintln!("bridge: turned away a second helper for tab {}", link.tab);
                return Ok(());
            }
            drop(state);
            thread::sleep(TAKEOVER_POLL);
            continue;
        }
        let again = link.hello.is_some();
        let tab = link.tab;
        link.hello = Some(Hello {
            messaging,
            pipe,
            listen: Arc::clone(&listen),
            run: run.to_owned(),
            watched: peer.is_ok(),
        });
        // A second hello is a restarted helper, whose earlier calls ended with it; its own may already be queued.
        break if again {
            state.queue.drop_from(tab, run)
        } else {
            Vec::new()
        };
    };
    let ready = write_line(&first, &Order::Ready);
    drop(first);
    for pending in ended {
        let _ = pending.waiter.try_send(Outcome::Cancelled);
    }
    if let Err(e) = ready {
        helper_gone(core, token, run);
        return Err(e);
    }
    core.changed();
    match peer {
        Ok(peer) => watch(Arc::downgrade(core), token.to_owned(), run.to_owned(), peer),
        Err(e) => eprintln!("bridge: a helper's exit can't be watched: {e}"),
    }
    Ok(())
}

/// Waits on its own thread for a helper to go, then takes its messages out of the popup.
fn watch(core: Weak<Core>, token: String, run: String, peer: link::Peer) {
    let started = thread::Builder::new().spawn(move || {
        peer.gone();
        if let Some(core) = core.upgrade() {
            helper_gone(&core, &token, &run);
        }
    });
    if started.is_err() {
        eprintln!("bridge: no thread to watch a helper");
    }
}

pub(super) fn helper_gone(core: &Core, token: &str, run: &str) {
    let waiters = {
        let mut state = core.state();
        let Some(link) = state.links.get_mut(token) else {
            return;
        };
        link.end_run(run);
        let tab = link.tab;
        let gone = state.queue.drop_run(tab, run);
        state.sender_left(gone)
    };
    for waiter in waiters {
        let _ = waiter.try_send(Outcome::Cancelled);
    }
    core.changed();
}

/// Runs `left` once the program behind a request that still `waits` is gone; without a hello nothing else tells.
pub(super) fn watch_caller(
    core: &Arc<Core>,
    stream: &link::Stream,
    waits: impl Fn(&State) -> bool + Send + 'static,
    left: impl FnOnce(&Core) + Send + 'static,
) {
    let peer = match link::Peer::of(stream) {
        Ok(peer) => peer,
        Err(e) => {
            eprintln!("bridge: a caller's exit can't be watched: {e}");
            return;
        }
    };
    let core = Arc::downgrade(core);
    let started = thread::Builder::new().spawn(move || {
        peer.gone_while(|| core.upgrade().is_some_and(|core| waits(&core.state())));
        if let Some(core) = core.upgrade() {
            left(&core);
        }
    });
    if started.is_err() {
        eprintln!("bridge: no thread to watch a caller");
    }
}

pub(super) fn write_line(stream: &link::Stream, value: &impl serde::Serialize) -> io::Result<()> {
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    let mut out = stream;
    out.write_all(&line)?;
    out.flush()
}

/// How an answer can come: always as a message, and an Antigravity chat may read a Claude chat's reply too.
fn answer_to(core: &Core, antigravity: bool, to: &str) -> Answer {
    let to = to.trim().parse::<TabId>().ok();
    if antigravity && !to.is_some_and(|to| core.state().runs_antigravity(to)) {
        Answer::Read
    } else {
        Answer::Comes
    }
}

/// The Claude tabs on other accounts and the Antigravity tabs, labelled with no lock held.
fn reachable(core: &Core, token: &str) -> Vec<TabEntry> {
    let (tabs, antigravity) = {
        let state = core.state();
        let Some(by) = state.links.get(token) else {
            return Vec::new();
        };
        let claude = state
            .links
            .values()
            .filter(|l| l.hello.is_some() && l.home != by.home)
            .map(|l| (l.tab, l.busy, None));
        let agy = state.links.values().filter(|l| l.antigravity);
        let mut others: Vec<TabId> = agy.map(|l| l.tab).filter(|&tab| tab != by.tab).collect();
        others.sort_unstable();
        others.dedup();
        let agy = others.into_iter().filter_map(|tab| {
            let (_, link) = state.gemini(tab)?;
            Some((tab, link.busy, Some(state.gemini_chat(tab).is_none())))
        });
        let mut tabs: Vec<_> = claude.chain(agy).collect();
        tabs.sort_unstable();
        (tabs, by.antigravity)
    };
    tabs.into_iter()
        .map(|(tab, busy, gemini)| TabEntry {
            id: tab.to_string(),
            label: core.hooks.label(tab).told(antigravity),
            busy,
            new: gemini == Some(true),
        })
        .collect()
}

/// Takes an Antigravity chat's message out of the popup once the program that sent it is gone.
fn caller_left(core: &Core, id: u64) {
    let waiters = {
        let mut state = core.state();
        let gone = state.queue.take(id);
        state.sender_left(gone.into_iter().collect())
    };
    if !waiters.is_empty() {
        core.changed();
    }
}

/// Queues the message for the popup and waits, as long as it takes, for the user's decision.
fn send(
    core: &Arc<Core>,
    by: Caller,
    call: String,
    to: &str,
    message: String,
    stream: &link::Stream,
) -> Sent {
    let refuse = |reason: String| Sent::from(Outcome::Failed { reason });
    if message.trim().is_empty() {
        return refuse("the message is empty.".to_owned());
    }
    if message.len() > MOST_MESSAGE {
        return refuse(format!(
            "the message is {} bytes and the most is {MOST_MESSAGE}. Shorten it or split it.",
            message.len()
        ));
    }
    let message = match check::seen_whole(&message) {
        Ok(message) => message,
        Err(codes) => {
            return refuse(format!(
                "the message holds characters the user couldn't see ({codes}). Send it again without them."
            ));
        }
    };
    let Ok(to) = to.trim().parse::<TabId>() else {
        return refuse(format!(
            "there is no tab \"{to}\". list_tabs shows the tabs you can reach."
        ));
    };
    let (tx, rx) = mpsc::sync_channel(1);
    let (id, gemini, writer) = {
        let mut state = core.state();
        let Some(from) = state.links.get(by.token).map(|l| l.tab) else {
            return Outcome::Cancelled.into();
        };
        if state.early_cancels.remove(&(from, call.clone())) {
            return Outcome::Cancelled.into();
        }
        let Some(sender) = state.links.get(by.token) else {
            return Outcome::Cancelled.into();
        };
        let gemini = if sender.antigravity {
            // Again under the lock, as the tab can go on or the switch be used while the ask is on its way.
            if sender.is_left(by.chat) {
                return Outcome::Cancelled.into();
            }
            if state.silent {
                return refuse(SILENT.to_owned());
            }
            let Some(chat) = by.chat else {
                return refuse(UNNAMED.to_owned());
            };
            Some(chat.to_owned())
        } else {
            None
        };
        // A send can still be on its way when its helper's exit is seen.
        if run_of(&call).is_some_and(|run| sender.ended.iter().any(|r| r == run)) {
            return Outcome::Cancelled.into();
        }
        let writer = (from, gemini.clone().or_else(|| sender.shows.clone()));
        let to_gemini = if state.gemini(to).is_some() {
            if to == from {
                return refuse(format!("tab \"{to}\" is this chat's own tab."));
            }
            let Some(chat) = state.gemini_chat(to) else {
                return refuse(format!(
                    "Cerberus doesn't know which chat tab \"{to}\" shows, so it can't get messages now. Try again in a moment, and tell the user if it stays so."
                ));
            };
            Some(chat)
        } else {
            let Some(target) = state.by_tab(to) else {
                return refuse(format!(
                    "tab \"{to}\" is not one Cerberus can reach. list_tabs shows the tabs you can reach."
                ));
            };
            if sender.home == target.home {
                return refuse(format!(
                    "tab \"{to}\" is on this chat's own account; use SendMessage for chats on the same account."
                ));
            }
            // Approving it lets Gemini read that chat's answers, so it has to be known which chat that is.
            if gemini.is_some() && target.shows.is_none() {
                return refuse(UNKNOWN_CHAT.to_owned());
            }
            None
        };
        let run = run_of(&call).map(str::to_owned);
        if let Some(sender) = state.links.get_mut(by.token) {
            sender.sender = run;
        }
        let from_gemini = gemini.is_some();
        let id = state
            .queue
            .push_by((gemini, to_gemini), (from, to), call, message, tx);
        (id, from_gemini, writer)
    };
    // After it is queued, so a helper already gone is found there.
    if gemini {
        let waits = move |state: &State| state.queue.target(id).is_some();
        watch_caller(core, stream, waits, move |core| caller_left(core, id));
    }
    core.changed();
    let outcome = rx.recv().unwrap_or_else(|_| Outcome::Failed {
        reason: "Cerberus closed before the user decided.".to_owned(),
    });
    let to = core.hooks.label(to).told(gemini);
    Sent {
        outcome,
        decided: Some((writer, to)),
    }
}
