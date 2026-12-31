//! `wait_for_tab` and `read_tab`: a chat looks at another tab, and nothing is typed or sent there.
//! What an Antigravity chat reads goes to Google, so it needs a message the user approved first.

use std::thread;
use std::time::{Duration, Instant};

use crate::bridge::news::{Writer, same_chat};
use crate::bridge::readers::Reading;
use crate::bridge::serve::{Caller, SILENT};
use crate::bridge::wire::{MOST_READ, MOST_WAIT_S};
use crate::bridge::{Core, State};
use crate::checklist::chat::LEFT;
use crate::live::FinishedReply;
use crate::saved::TabId;

const POLL: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 250 });
/// A message written to an inbox starts its turn within this, so until then an idle tab has not begun.
const START_GRACE: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 15 });
/// A finished reply is reported by a program of its own, which can come after the tab is seen idle.
const REPLY_GRACE: Duration = Duration::from_millis(if cfg!(test) { 3_000 } else { 2_000 });

const NO_ANSWER: &str = "It has finished no reply since the user approved your message. The message may still be in its input box, waiting for the user to press Enter there, or live cards are off in Cerberus's settings.";

const NOT_READ: &str = "Cerberus can't read what Gemini says there. Its answer comes as a new message when yours asks for one.";
const IN_PROMPT: &str =
    "Your message still stands in its input box, until the user presses Enter there.";

/// A tab `list_tabs` would show the caller, and whether it is an Antigravity chat.
fn reachable(state: &State, token: &str, to: &str) -> Result<(TabId, bool), String> {
    let unknown =
        || format!("there is no tab \"{to}\" to reach. list_tabs shows the tabs you can reach.");
    let to = to.trim().parse::<TabId>().map_err(|_| unknown())?;
    let by = state.links.get(token).ok_or_else(unknown)?;
    if state.gemini(to).is_some() && by.tab != to {
        return Ok((to, true));
    }
    match state.by_tab(to) {
        Some(target) if target.home != by.home => Ok((to, false)),
        Some(_) => Err(format!(
            "tab \"{to}\" is on this chat's own account; list_tabs shows the tabs you can reach."
        )),
        None => Err(unknown()),
    }
}

/// What the caller may read of the tab: anything for a Claude chat, and for an Antigravity one what its approved message allows, or why not.
fn allowed(state: &State, by: Caller, tab: TabId) -> Result<Option<Reading>, String> {
    let Some(link) = state.links.get(by.token).filter(|l| l.antigravity) else {
        return Ok(None);
    };
    if link.is_left(by.chat) {
        return Err(LEFT.to_owned());
    }
    if state.silent {
        return Err(SILENT.to_owned());
    }
    let of = state.by_tab(tab).and_then(|l| l.shows.as_deref());
    by.chat
        .and_then(|chat| state.readers.find((link.tab, chat), tab))
        .filter(|r| of.is_some_and(|of| of.eq_ignore_ascii_case(&r.of.chat)))
        .cloned()
        .map(Some)
        .ok_or_else(|| {
            format!("this chat can wait for tab \"{tab}\" and read it only once the user has approved a message to it from send_to_tab, and only until either tab goes on to another chat.")
        })
}

/// The tab's last finished reply, as far as the caller may have it.
fn reply(core: &Core, tab: TabId, allowed: Option<&Reading>) -> Option<FinishedReply> {
    // Held against the chat the reply came from, since the tab is seen on its next one a moment late.
    let fits = |reply: &FinishedReply| {
        allowed.is_none_or(|r| {
            let chat = reply.chat.as_deref();
            reply.at >= r.since && chat.is_some_and(|it| it.eq_ignore_ascii_case(&r.of.chat))
        })
    };
    core.hooks.last_reply(tab).filter(fits)
}

fn named(core: &Core, tab: TabId, antigravity: bool) -> String {
    format!(
        "Tab \"{tab}\" ({})",
        core.hooks.label(tab).told(antigravity)
    )
}

/// Idle at its prompt, and not about to start the turn a delivered message begins.
fn settled(state: &State, tab: TabId) -> Option<bool> {
    let link = match state.gemini(tab) {
        Some((_, link)) => link,
        None => state.by_tab(tab)?,
    };
    let starting = link.delivered_at.is_some_and(|landed| {
        landed.elapsed() < START_GRACE && link.busy_at.is_none_or(|busy| busy < landed)
    });
    Some(!link.busy && !starting)
}

/// Waits for an Antigravity tab, of which only its state is known, and that a list shows too.
fn wait_for_gemini(core: &Core, by: Caller, tab: TabId, timeout_s: u64) -> (String, bool) {
    let until = Instant::now() + Duration::from_secs(timeout_s);
    let google = {
        let state = core.state();
        state.links.get(by.token).is_some_and(|l| l.antigravity)
    };
    // Once, as a tab that closes meanwhile is no Antigravity one any more.
    let name = named(core, tab, google);
    loop {
        let (idle, typed, waits) = {
            let state = core.state();
            if let Some(why) = stopped(&state, by) {
                return why;
            }
            let Some((_, link)) = state.gemini(tab) else {
                drop(state);
                return (format!("{name} closed while you waited."), true);
            };
            let mine = |(from, chat): &Writer| {
                state.links.get(by.token).is_some_and(|l| {
                    let asks = by.chat.or(l.shows.as_deref());
                    l.tab == *from && same_chat(asks, chat.as_deref())
                })
            };
            let mut letters = state.outbox.letters();
            let waits = letters.any(|l| l.to == tab && mine(&l.from));
            let typed = link.typed.iter().any(mine);
            (settled(&state, tab) == Some(true), typed, waits)
        };
        let over = Instant::now() >= until;
        if idle && !waits {
            let more = if typed { IN_PROMPT } else { NOT_READ };
            return (format!("{name} is idle at its prompt. {more}"), false);
        }
        if over {
            let more = if waits {
                "Your message is not with Gemini yet."
            } else {
                "It is still working."
            };
            return (format!("{name}: {timeout_s} s are over. {more}"), false);
        }
        thread::sleep(POLL);
    }
}

/// Why the caller's wait ends whatever the other tab does.
fn stopped(state: &State, by: Caller) -> Option<(String, bool)> {
    let Some(link) = state.links.get(by.token) else {
        return Some(("Stopped waiting: this chat's tab closed.".to_owned(), true));
    };
    if link.antigravity {
        if link.is_left(by.chat) {
            return Some((format!("Stopped waiting: {LEFT}"), true));
        }
        if state.silent {
            return Some((format!("Stopped waiting: {SILENT}"), true));
        }
    }
    // It comes with the caller's next step, and the tab waited for may be the one that sent it and waits in turn.
    state.outbox.comes_to(by.token).then(|| {
        let text = "Stopped waiting: a message from another tab is here for this chat. It comes with your next step.";
        (text.to_owned(), false)
    })
}

pub(super) fn wait(core: &Core, by: Caller, to: &str, timeout_s: u64) -> (String, bool) {
    let timeout_s = timeout_s.clamp(1, MOST_WAIT_S);
    let until = Instant::now() + Duration::from_secs(timeout_s);
    let found = {
        let state = core.state();
        reachable(&state, by.token, to).and_then(|(tab, gemini)| {
            if gemini {
                return Ok((tab, None));
            }
            allowed(&state, by, tab).map(|may| (tab, Some(may.is_some())))
        })
    };
    let (tab, antigravity) = match found {
        Ok((tab, Some(antigravity))) => (tab, antigravity),
        Ok((tab, None)) => return wait_for_gemini(core, by, tab, timeout_s),
        Err(reason) => return (reason, true),
    };
    let mut idle_since = None;
    let name = || named(core, tab, antigravity);
    loop {
        let (idle, may) = {
            let state = core.state();
            if let Some(why) = stopped(&state, by) {
                return why;
            }
            let Some(idle) = settled(&state, tab) else {
                drop(state);
                return (format!("{} closed while you waited.", name()), true);
            };
            match allowed(&state, by, tab) {
                Ok(may) => (idle, may),
                Err(why) => return (format!("Stopped waiting: {why}"), true),
            }
        };
        if idle {
            let since = *idle_since.get_or_insert_with(Instant::now);
            if may.is_none() || reply(core, tab, may.as_ref()).is_some() {
                return (
                    format!(
                        "{} is idle at its prompt. read_tab gives its last reply.",
                        name()
                    ),
                    false,
                );
            }
            if since.elapsed() >= REPLY_GRACE {
                return (
                    format!("{} is idle at its prompt. {NO_ANSWER}", name()),
                    false,
                );
            }
        } else {
            idle_since = None;
        }
        if Instant::now() >= until {
            let said = if idle {
                "is idle at its prompt, but has reported no reply to your message yet. Try read_tab in a moment.".to_owned()
            } else {
                format!("is still working after {timeout_s} s.")
            };
            return (format!("{} {said}", name()), false);
        }
        thread::sleep(POLL);
    }
}

pub(super) fn read(core: &Core, by: Caller, to: &str) -> (String, bool) {
    let (tab, reader, busy, may) = {
        let state = core.state();
        let found = reachable(&state, by.token, to).and_then(|(tab, gemini)| {
            if gemini {
                return Err(NOT_READ.to_owned());
            }
            allowed(&state, by, tab).map(|may| (tab, may))
        });
        let (tab, may) = match found {
            Ok(found) => found,
            Err(reason) => return (reason, true),
        };
        let Some(reader) = state.links.get(by.token).map(|l| l.tab) else {
            return ("this chat's tab is not linked.".to_owned(), true);
        };
        (tab, reader, settled(&state, tab) == Some(false), may)
    };
    let name = named(core, tab, may.is_some());
    let found = reply(core, tab, may.as_ref());
    // Either tab can have gone on during the look, or a newer message been approved.
    if may.is_some() {
        match allowed(&core.state(), by, tab) {
            Ok(now) if now == may => {}
            Ok(_) => return (format!("{name}: {NO_ANSWER}"), false),
            Err(why) => return (why, true),
        }
    }
    let Some(reply) = found else {
        if may.is_some() {
            return (format!("{name}: {NO_ANSWER}"), false);
        }
        return (
            format!(
                "{name} has no finished reply yet. Live cards must be on for it to report one."
            ),
            false,
        );
    };
    core.hooks.read_by(tab, reader);
    let mut text = format!("{name}'s last finished reply");
    if busy {
        text.push_str(" (it is working on a newer one)");
    }
    let (kept, cut) = capped(&reply.text, MOST_READ);
    text.push_str(":\n");
    text.push_str(kept);
    if cut {
        text.push_str("\n[Cut at 64 KB.]");
    }
    (text, false)
}

/// At most `most` bytes, cut on a character boundary.
pub fn capped(text: &str, most: usize) -> (&str, bool) {
    if text.len() <= most {
        return (text, false);
    }
    let mut end = most;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    (&text[..end], true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_reply_is_cut_on_a_character_boundary() {
        let text = "aé";

        assert_eq!(capped(text, 2), ("a", true));
        assert_eq!(capped(text, 3), ("aé", false));
    }
}
