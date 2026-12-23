//! Antigravity CLI's status line: the settings it is started with, and the few named fields kept from its input.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::live::event::{MOST_INPUT, number, session_like, short_name, text};
use crate::live::settings::posix_quote;

/// The helper's mode for Antigravity's status line.
pub const MODE: &str = "agy";
const MOST_TITLE: usize = 80;

/// What an `agy` said about its chat; the account's email and plan are never read.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// Milliseconds since the Unix epoch, when the helper ran.
    pub at: u64,
    /// Empty until a chat is open, which for a new one is its first message.
    pub chat: Option<String>,
    pub title: Option<String>,
    /// Waiting for input, so a chat it was asked to resume has been opened or not found.
    pub idle: bool,
}

// Only these names are read; serde skips every other field without keeping it.
#[derive(Deserialize)]
struct Input {
    #[serde(default, deserialize_with = "text")]
    conversation_id: Option<String>,
    #[serde(default, deserialize_with = "text")]
    conversation_title: Option<String>,
    #[serde(default, deserialize_with = "text")]
    agent_state: Option<String>,
    #[serde(default)]
    model: Value,
    #[serde(default)]
    context_window: Value,
}

#[derive(Deserialize)]
struct Model {
    #[serde(default, deserialize_with = "text")]
    display_name: Option<String>,
}

#[derive(Deserialize)]
struct Context {
    #[serde(default, deserialize_with = "number")]
    used_percentage: Option<f64>,
}

/// The kept fields and the line to print, or `None` for what is not Antigravity's input.
pub fn read(input: &[u8], at: u64) -> Option<(Report, String)> {
    if input.len() > MOST_INPUT {
        return None;
    }
    let input: Input = serde_json::from_slice(input).ok()?;
    let line = plain_line(input.model, input.context_window);
    let report = Report {
        at,
        chat: input.conversation_id,
        title: input.conversation_title,
        idle: input.agent_state.as_deref() == Some("idle"),
    };
    Some((report.checked(), line))
}

/// Cerberus's settings take the place of the user's own status line, so this shows what most of them do.
fn plain_line(model: Value, context: Value) -> String {
    let model = serde_json::from_value::<Model>(model)
        .ok()
        .and_then(|m| short_name(&m.display_name?, MOST_TITLE));
    let used = serde_json::from_value::<Context>(context)
        .ok()
        .and_then(|c| c.used_percentage)
        .map(|used| format!("{:.0}% context", used.clamp(0.0, 100.0)));
    [model, used]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}

impl Report {
    /// The same checks again on the app's side, since anything holding the token could send a line.
    pub fn checked(self) -> Self {
        Self {
            chat: self
                .chat
                .filter(|id| session_like(id) && crate::sessions::is_session_id(id)),
            title: self.title.and_then(|t| short_name(&t, MOST_TITLE)),
            ..self
        }
    }
}

/// The settings an `agy` is started with, for that run only.
pub fn settings(helper: &Path) -> Value {
    let helper = if cfg!(windows) {
        cmd_escape(helper)
    } else {
        posix_quote(helper)
    };
    json!({ "statusLine": { "type": "command", "command": format!("{helper} {MODE}") } })
}

/// Antigravity runs the line through `cmd`, and before 1.6.2 it broke quotes, so special characters are escaped one by one.
fn cmd_escape(path: &Path) -> String {
    path.to_string_lossy()
        .chars()
        .flat_map(|c| {
            let special = " \t&()[]{}^=;!'+,`~<>|@".contains(c);
            special.then_some('^').into_iter().chain([c])
        })
        .collect()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Each status line of one short real chat in order, scrubbed: started, first message, titled, done, `/clear`.
    pub const REPLAY: &str = include_str!("fixtures/agy-1.6.3.jsonl");

    #[test]
    fn a_real_chats_lines_give_its_id_title_and_state_and_never_the_account() {
        let read: Vec<_> = REPLAY
            .lines()
            .map(|line| read(line.as_bytes(), 1).unwrap())
            .collect();

        let seen: Vec<_> = read
            .iter()
            .map(|(r, _)| (r.chat.as_deref(), r.title.as_deref(), r.idle))
            .collect();
        let first = Some("11111111-1111-4111-8111-111111111111");
        let second = Some("22222222-2222-4222-8222-222222222222");
        assert_eq!(
            seen,
            [
                (None, None, false),
                (None, None, true),
                (first, None, false),
                (first, Some("A fake title"), false),
                (first, Some("A fake title"), true),
                (second, None, true),
            ]
        );
        assert_eq!(read[4].1, "Gemini Neon (High) · 4% context");
        let sent = serde_json::to_string(&read.iter().map(|(r, _)| r).collect::<Vec<_>>()).unwrap();
        assert!(!sent.contains("FAKE-SECRET"), "{sent}");
    }

    #[test]
    fn a_missing_or_odd_field_only_empties_itself() {
        let odd = r#"{"conversation_id":7,"conversation_title":["x"],"agent_state":"idle",
            "model":"Gemini","context_window":{"used_percentage":"lots"}}"#;

        let (report, line) = read(odd.as_bytes(), 3).unwrap();

        assert_eq!(
            report,
            Report {
                at: 3,
                idle: true,
                ..Report::default()
            }
        );
        assert_eq!(line, "");
        assert!(read(b"{}", 1).is_some());
        assert_eq!(read(b"not json", 1), None);
        assert_eq!(read(&vec![b' '; MOST_INPUT + 1], 1), None);
    }

    #[test]
    fn an_id_that_could_be_a_flag_or_path_is_dropped_and_a_title_loses_its_controls() {
        let forged = |chat: &str| Report {
            chat: Some(chat.to_owned()),
            title: Some("\u{1b}[31mRed\n".to_owned()),
            ..Report::default()
        };

        assert_eq!(
            forged("--dangerously-skip-permissions").checked().chat,
            None
        );
        assert_eq!(forged("../x").checked().chat, None);
        assert_eq!(forged("").checked().chat, None);
        assert_eq!(forged("a-1").checked().title.as_deref(), Some("[31mRed"));
    }

    #[test]
    fn a_helper_path_with_spaces_is_escaped_without_quotes_for_cmd() {
        let path = Path::new(r"C:\Users\Jo O'Neil (x)&y\Cerberus\cerberus-live.exe");

        assert_eq!(
            cmd_escape(path),
            r"C:\Users\Jo^ O^'Neil^ ^(x^)^&y\Cerberus\cerberus-live.exe"
        );
    }

    /// What Antigravity does with the line on Windows: `cmd /C` with the whole of it quoted once.
    #[cfg(windows)]
    #[test]
    fn cmd_runs_a_program_from_an_escaped_path() {
        use std::os::windows::process::CommandExt;
        let dir = crate::accounts::testdir::TestDir::new();
        let folder = dir.path().join("a b (c)&d'e");
        std::fs::create_dir_all(&folder).unwrap();
        let script = folder.join("h.cmd");
        std::fs::write(&script, "@echo ran %1\r\n").unwrap();

        let line = format!("/C \"{} {MODE}\"", cmd_escape(&script));
        let ran = std::process::Command::new("cmd")
            .raw_arg(line)
            .output()
            .unwrap();

        assert_eq!(String::from_utf8_lossy(&ran.stdout).trim(), "ran agy");
    }
}
