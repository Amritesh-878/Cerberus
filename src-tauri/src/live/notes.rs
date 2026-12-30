//! The hooks that give a chat its notes: asked for as it starts, is resumed or was compacted, and with each message.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::bridge::mcp::Client;
use crate::bridge::wire::{AskKind, Reply};
use crate::checklist::notes::{Moment, NotesAsk};
use crate::live::event::MOST_INPUT;
use crate::live::settings::{Shell, posix_quote, powershell_quote};

/// The helper's mode for these hooks, and what it does with no mode at all: Claude Code before 2.1.139 leaves `args` out.
pub const MODE: &str = "notes";
/// Claude Code waits for the answer, so a Cerberus that hangs may cost a message no more than this.
const MOST_WAIT_S: u32 = 5;

// Only these names are read; the message itself is skipped unkept.
#[derive(Deserialize)]
struct Input {
    hook_event_name: String,
    session_id: String,
    /// Why a session starts.
    #[serde(default)]
    source: Option<String>,
    /// Set when it is a subagent that was compacted, whose task has its own words.
    #[serde(default)]
    agent_id: Option<String>,
}

fn wanted(input: &[u8]) -> Option<(String, NotesAsk)> {
    if input.len() > MOST_INPUT {
        return None;
    }
    let input: Input = serde_json::from_slice(input).ok()?;
    let moment = match input.hook_event_name.as_str() {
        "SessionStart" if input.source.as_deref() == Some("compact") => Moment::Compacted,
        "SessionStart" => Moment::Start,
        "UserPromptSubmit" => Moment::Message,
        _ => return None,
    };
    if input.agent_id.is_some() {
        return None;
    }
    let session = input.session_id;
    Some((input.hook_event_name, NotesAsk::Due { session, moment }))
}

/// What Claude Code reads from the hook; nothing when there is nothing to give or Cerberus can't be asked.
pub fn answer(input: &[u8], bridge: Option<&str>, token: Option<&str>) -> Option<String> {
    let (event, want) = wanted(input)?;
    let app = Client {
        name: bridge?.to_owned(),
        token: token?.to_owned(),
        chat: None,
    };
    match app.ask(AskKind::Notes { want }).ok()? {
        Reply::Told { text, error: false } if !text.is_empty() => Some(
            json!({ "hookSpecificOutput": { "hookEventName": event, "additionalContext": text } })
                .to_string(),
        ),
        _ => None,
    }
}

/// Whether a shell reads the path as one plain word, so it also works for a version that hands it to one.
fn is_plain(path: &str) -> bool {
    path.chars()
        .all(|c| c.is_alphanumeric() || "/:._-+@~".contains(c))
}

/// Adds the hooks to those of a settings file.
pub fn add(hooks: &mut Map<String, Value>, helper: &Path, shell: Shell) {
    let slashed = |path: &Path| path.to_string_lossy().replace('\\', "/");
    let plain = [Some(helper.to_path_buf()), short(helper)]
        .into_iter()
        .flatten()
        .map(|path| slashed(&path))
        .find(|path| is_plain(path));
    // Started without a shell where that can be, since Git Bash alone would double what each message waits.
    let run = match (plain, shell) {
        (Some(path), _) => {
            json!({ "type": "command", "command": path, "args": [MODE], "timeout": MOST_WAIT_S })
        }
        (None, Shell::Posix) => json!({
            "type": "command", "command": format!("{} {MODE}", posix_quote(helper)), "timeout": MOST_WAIT_S
        }),
        (None, Shell::PowerShell) => json!({
            "type": "command", "command": format!("& {} {MODE}", powershell_quote(helper)), "timeout": MOST_WAIT_S
        }),
    };
    for event in ["SessionStart", "UserPromptSubmit"] {
        hooks.insert(event.to_owned(), json!([{ "hooks": [run.clone()] }]));
    }
}

/// Windows's own short name for the path, which has no spaces; not every disk keeps them.
#[cfg(windows)]
fn short(path: &Path) -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut found = vec![0u16; 1024];
    let size = u32::try_from(found.len()).ok()?;
    let length = unsafe { GetShortPathNameW(wide.as_ptr(), found.as_mut_ptr(), size) };
    let length = usize::try_from(length)
        .ok()
        .filter(|&n| n > 0 && n < found.len())?;
    Some(PathBuf::from(OsString::from_wide(&found[..length])))
}

#[cfg(not(windows))]
fn short(_: &Path) -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(event: &str, more: &str) -> String {
        format!(
            r#"{{"hook_event_name":"{event}","session_id":"a-1","prompt":"FAKE-SECRET","transcript_path":"/x"{more}}}"#
        )
    }

    #[test]
    fn a_start_and_a_message_ask_for_their_own_chat_and_nothing_else_does() {
        let due = |moment| NotesAsk::Due {
            session: "a-1".to_owned(),
            moment,
        };
        let ask = |event: &str, more: &str| wanted(input(event, more).as_bytes());

        let (event, want) = ask("SessionStart", r#","source":"compact""#).unwrap();
        assert_eq!(
            (event.as_str(), want),
            ("SessionStart", due(Moment::Compacted))
        );
        let (_, want) = ask("SessionStart", r#","source":"resume""#).unwrap();
        assert_eq!(want, due(Moment::Start));
        let (_, want) = ask("UserPromptSubmit", "").unwrap();
        assert_eq!(want, due(Moment::Message));
        assert!(!format!("{want:?}").contains("FAKE"));
        assert_eq!(ask("SessionStart", r#","agent_id":"x""#), None);
        assert_eq!(ask("Stop", ""), None);
        assert_eq!(wanted(b"{}"), None);
    }

    #[test]
    fn a_plain_path_starts_without_a_shell_and_reads_as_one_word_in_one() {
        let hook = |path: &str, shell| {
            let mut hooks = Map::new();
            add(&mut hooks, Path::new(path), shell);
            assert_eq!(hooks["SessionStart"], hooks["UserPromptSubmit"]);
            hooks["SessionStart"][0]["hooks"][0].clone()
        };

        let plain = hook("C:\\Users\\Jos\u{e9}\\Cerberus\\live.exe", Shell::Posix);
        assert_eq!(plain["timeout"], 5);
        assert_eq!(plain["args"], json!([MODE]));

        // No such file, so it has no short name either.
        let spaced = hook(r"Z:\Jo O'Neil\live.exe", Shell::Posix);
        assert_eq!(spaced["command"], r"'Z:/Jo O'\''Neil/live.exe' notes");
        assert_eq!(spaced.get("args"), None);
        let spaced = hook(r"Z:\Jo O'Neil\live.exe", Shell::PowerShell);
        assert_eq!(spaced["command"], r"& 'Z:\Jo O''Neil\live.exe' notes");
    }
}
