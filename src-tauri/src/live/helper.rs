//! The `cerberus-live` helper: Claude Code runs it as a tab's status line and hook command, Antigravity CLI as its status line.

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::bridge::{link, wire};
use crate::live::agy;
use crate::live::agy_notes;
use crate::live::agy_work;
use crate::live::event::{Event, Line, PIPE_VAR, TOKEN_VAR, status_from};
use crate::live::hooks::hook_from;
use crate::live::notes;

pub const STATUS: &str = "status";
pub const HOOK: &str = "hook";
/// Passed when the user has a status line of his own, which reads what this one passes on.
pub const PASS: &str = "--pass";
const MODES: [&str; 6] = [
    STATUS,
    HOOK,
    agy::MODE,
    notes::MODE,
    agy_notes::MODE,
    agy_work::MODE,
];

/// Where the helper sends its line, from the tab's environment.
pub struct Env {
    pub pipe: Option<OsString>,
    pub token: Option<OsString>,
    /// The tab has messages on, so another tab's chat may read its replies.
    pub messages: bool,
    /// Where the notes are asked for.
    pub bridge: Option<OsString>,
    pub bridge_token: Option<OsString>,
}

impl Env {
    pub fn from_process() -> Self {
        Self::read(|name| std::env::var_os(name))
    }

    fn read(var: impl Fn(&str) -> Option<OsString>) -> Self {
        Self {
            pipe: var(PIPE_VAR),
            token: var(TOKEN_VAR),
            messages: var(wire::MESSAGES_VAR).is_some_and(|v| !v.is_empty()),
            bridge: var(wire::BRIDGE_VAR),
            bridge_token: var(wire::TOKEN_VAR),
        }
    }
}

/// Never fails the status line or the hook: a problem only means the app misses this one update.
pub fn run(args: &[String], stdin: impl Read, mut stdout: impl Write, env: &Env) {
    // Antigravity counts its wait from here, so what comes before the notes are asked for counts too.
    let began = Instant::now();
    let mode = args.first().map_or(notes::MODE, String::as_str);
    if !MODES.contains(&mode) {
        return;
    }
    let mut stdin = stdin;
    let mut input = Vec::new();
    // All of it, since his command must get every byte; only the parse is capped.
    if stdin.read_to_end(&mut input).is_err() {
        return;
    }
    let at = now_ms();
    let text = |var: &Option<OsString>| var.as_ref()?.to_str().map(str::to_owned);
    let (bridge, token) = (text(&env.bridge), text(&env.bridge_token));
    let (bridge, token) = (bridge.as_deref(), token.as_deref());
    if mode == agy_work::MODE || mode == agy_notes::MODE {
        let said = agy_work::read(&input, at);
        let ends = said.as_ref().and_then(|said| said.ends_turn_of());
        let ends = ends.filter(|_| env.messages).map(str::to_owned);
        // Before the notes are asked for, so the tab knows of the turn as soon as Antigravity starts it.
        if let Some(said) = said {
            let _ = send(env, Event::AgyWork(said));
        }
        let _ = if mode == agy_notes::MODE {
            agy_notes::answer(&input, began, bridge, token, &mut stdout)
        } else {
            let answer = ends.map_or_else(
                || agy_notes::NOTHING.to_owned(),
                |chat| agy_notes::stopping(&chat, bridge, token),
            );
            pass_on(&mut stdout, answer.as_bytes())
        };
        return;
    }
    if mode == notes::MODE {
        if let Some(answer) = notes::answer(&input, bridge, token) {
            let _ = pass_on(&mut stdout, answer.as_bytes());
        }
        return;
    }
    if mode == STATUS && args.iter().any(|a| a == PASS) {
        // His command reads it first, so the app's send never delays his line.
        let _ = pass_on(&mut stdout, &input);
    }
    let event = if mode == HOOK {
        hook_from(&input, at, env.messages)
    } else if mode == agy::MODE {
        agy::read(&input, at).map(|(report, line)| {
            let _ = pass_on(&mut stdout, line.as_bytes());
            Event::Agy(report)
        })
    } else {
        status_from(&input, at).map(Event::Status)
    };
    if let Some(event) = event {
        let _ = send(env, event);
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

fn pass_on(mut stdout: impl Write, input: &[u8]) -> io::Result<()> {
    stdout.write_all(input)?;
    stdout.flush()
}

fn send(env: &Env, event: Event) -> io::Result<()> {
    let (Some(pipe), Some(token)) = (&env.pipe, &env.token) else {
        return Ok(());
    };
    let (Some(pipe), Some(token)) = (pipe.to_str(), token.to_str()) else {
        return Ok(());
    };
    let Some(stream) = link::connect(pipe)? else {
        return Ok(());
    };
    let line = Line {
        token: token.to_owned(),
        event,
    };
    let mut bytes = serde_json::to_vec(&line)?;
    bytes.push(b'\n');
    (&stream).write_all(&bytes)?;
    link::finish(&stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_with_only_a_checklist_never_sends_its_replies() {
        let messages = |set: &[&str]| {
            Env::read(|name| set.contains(&name).then(|| OsString::from("1"))).messages
        };
        let token = wire::TOKEN_VAR;

        assert!(!messages(&[PIPE_VAR, TOKEN_VAR, token]));
        assert!(messages(&[token, wire::MESSAGES_VAR]));
    }
}
