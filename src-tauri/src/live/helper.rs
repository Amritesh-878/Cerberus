//! The `cerberus-live` helper: Claude Code runs it as a tab's status line and hook command, Antigravity CLI as its status line.

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::bridge::link;
use crate::live::agy;
use crate::live::event::{Event, Line, PIPE_VAR, TOKEN_VAR, status_from};
use crate::live::hooks::hook_from;

pub const STATUS: &str = "status";
pub const HOOK: &str = "hook";
/// Passed when the user has a status line of his own, which reads what this one passes on.
pub const PASS: &str = "--pass";

/// Where the helper sends its line, from the tab's environment.
pub struct Env {
    pub pipe: Option<OsString>,
    pub token: Option<OsString>,
    /// The tab has messages on, so another tab's chat may read its replies.
    pub messages: bool,
}

impl Env {
    pub fn from_process() -> Self {
        Self::read(|name| std::env::var_os(name))
    }

    fn read(var: impl Fn(&str) -> Option<OsString>) -> Self {
        Self {
            pipe: var(PIPE_VAR),
            token: var(TOKEN_VAR),
            messages: var(crate::bridge::wire::MESSAGES_VAR).is_some_and(|v| !v.is_empty()),
        }
    }
}

/// Never fails the status line or the hook: a problem only means the app misses this one update.
pub fn run(args: &[String], stdin: impl Read, mut stdout: impl Write, env: &Env) {
    let mode = args.first().map(String::as_str);
    if ![Some(STATUS), Some(HOOK), Some(agy::MODE)].contains(&mode) {
        return;
    }
    let mut stdin = stdin;
    let mut input = Vec::new();
    // All of it, since his command must get every byte; only the parse is capped.
    if stdin.read_to_end(&mut input).is_err() {
        return;
    }
    if mode == Some(STATUS) && args.iter().any(|a| a == PASS) {
        // His command reads it first, so the app's send never delays his line.
        let _ = pass_on(&mut stdout, &input);
    }
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
        .unwrap_or(0);
    let event = if mode == Some(HOOK) {
        hook_from(&input, at, env.messages)
    } else if mode == Some(agy::MODE) {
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
        let token = crate::bridge::wire::TOKEN_VAR;

        assert!(!messages(&[PIPE_VAR, TOKEN_VAR, token]));
        assert!(messages(&[token, crate::bridge::wire::MESSAGES_VAR]));
    }
}
