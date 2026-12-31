//! What leaves the helper from Antigravity's hooks: when a turn runs, a written file's path, how a background command ended and a subagent's name.

use serde::{Deserialize, Serialize};

use crate::live::event::MOST_INPUT;
use crate::live::hooks::{description_like, id_like, name_like, path_like};
use crate::sessions::is_session_id;

/// The helper's mode for the hooks after a tool and at the end of a turn.
pub const MODE: &str = "agy-work";
/// The only tools whose hook runs, so that reading and searching wait for nothing.
pub const TOOLS: &str = "^(write_file|edit_file|run_command|invoke_subagent)$";
/// Antigravity rounds a command's time to a second.
const ROUNDING_MS: u64 = 1_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Said {
    /// Milliseconds since the Unix epoch, when the helper ran.
    pub at: u64,
    /// The chat the tab shows, also when one of its subagents spoke.
    pub chat: String,
    /// The subagent that spoke, by its own chat's id.
    pub by: Option<String>,
    pub what: What,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "what", rename_all = "camelCase")]
pub enum What {
    /// The model is about to be called; `first` in a turn.
    Began {
        first: bool,
    },
    /// The turn ended by itself; `idle` when nothing it started runs on.
    Stopped {
        idle: bool,
    },
    Wrote {
        path: String,
    },
    /// A command that ran in the background has ended.
    Ran {
        id: String,
        /// Gemini's short words for it, never the command itself, which can hold a password.
        summary: Option<String>,
        exit: Option<i32>,
        /// How long it ran, when Antigravity's words say so.
        ms: Option<u64>,
    },
    /// A subagent was started.
    Called {
        id: String,
        name: Option<String>,
    },
}

// Only these names are read; every other field, the prompt and the file's contents included, is skipped unkept.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Input {
    hook_event_name: String,
    conversation_id: String,
    #[serde(default)]
    root_conversation_id: Option<String>,
    #[serde(default)]
    invocation_num: u64,
    #[serde(default)]
    fully_idle: bool,
    #[serde(default)]
    error: Option<String>,
    /// Read for the exit code, the time and a subagent's id, and then dropped.
    #[serde(default)]
    result: Option<String>,
    #[serde(default)]
    tool_call: Option<ToolCall>,
}

#[derive(Deserialize)]
struct ToolCall {
    #[serde(default)]
    id: Option<String>,
    name: String,
    #[serde(default)]
    args: Args,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Args {
    #[serde(default)]
    path: Option<String>,
    #[serde(default, rename = "toolSummary")]
    summary: Option<String>,
    #[serde(default)]
    wait_ms_before_async: Option<f64>,
    #[serde(default)]
    type_name: Option<String>,
}

/// The kept fields of one hook input, or `None` when it says nothing a card or the tab's mark needs.
pub fn read(input: &[u8], at: u64) -> Option<Said> {
    if input.len() > MOST_INPUT {
        return None;
    }
    let input: Input = serde_json::from_slice(input).ok()?;
    let what = match input.hook_event_name.as_str() {
        "PreInvocation" => What::Began {
            first: input.invocation_num == 0,
        },
        "Stop" => What::Stopped {
            idle: input.fully_idle,
        },
        "PostToolUse" => {
            let result = input.result.as_deref().unwrap_or_default();
            // Antigravity fills it when the tool did nothing, as for an edit that found no match.
            let failed = input.error.is_some_and(|e| !e.is_empty());
            after(input.tool_call?, result, failed)?
        }
        _ => return None,
    };
    let chat = input
        .root_conversation_id
        .unwrap_or_else(|| input.conversation_id.clone());
    let by = Some(input.conversation_id).filter(|id| *id != chat);
    Said { at, chat, by, what }.checked()
}

fn after(call: ToolCall, result: &str, failed: bool) -> Option<What> {
    match call.name.as_str() {
        "write_file" | "edit_file" if !failed => Some(What::Wrote {
            path: call.args.path?,
        }),
        "run_command" => {
            let ran = ran(result);
            let waited = call.args.wait_ms_before_async.unwrap_or(0.0);
            // One that ended while its turn waited for it was never in the background.
            let left = ran.timed
                && ran
                    .ms
                    .is_none_or(|ms| ms.saturating_add(ROUNDING_MS) as f64 > waited);
            left.then_some(What::Ran {
                id: call.id?,
                summary: call.args.summary,
                exit: ran.exit,
                ms: ran.ms,
            })
        }
        "invoke_subagent" if !failed => Some(What::Called {
            id: called(result)?,
            name: call.args.type_name,
        }),
        _ => None,
    }
}

#[derive(Default)]
struct Ran {
    /// The words begin with a time, which only a background command's do.
    timed: bool,
    ms: Option<u64>,
    exit: Option<i32>,
}

/// Reads the words above a command's output, never the output itself.
fn ran(result: &str) -> Ran {
    let mut ran = Ran::default();
    for line in result.lines().take_while(|line| !line.is_empty()) {
        if let Some(time) = line.strip_prefix("Duration: ") {
            ran.timed = true;
            ran.ms = duration_ms(time);
        } else if let Some(code) = line.strip_prefix("Command exited with code ") {
            ran.exit = code.trim_end_matches('.').parse().ok();
        }
    }
    ran
}

/// `4s`, `1m5s` or `1h 2m 3s`; `None` for anything else.
fn duration_ms(text: &str) -> Option<u64> {
    let mut seconds = 0u64;
    let mut number = String::new();
    for c in text.trim().chars() {
        let unit = match c {
            '0'..='9' => {
                number.push(c);
                continue;
            }
            ' ' if number.is_empty() => continue,
            'h' => 3_600,
            'm' => 60,
            's' => 1,
            _ => return None,
        };
        let count: u64 = std::mem::take(&mut number).parse().ok()?;
        seconds = seconds.checked_add(count.checked_mul(unit)?)?;
    }
    number.is_empty().then(|| seconds.saturating_mul(1_000))
}

/// The new subagent's chat id, from `"conversationId":  "<id>"`.
fn called(result: &str) -> Option<String> {
    let (_, after) = result.split_once("\"conversationId\"")?;
    let value = after.trim_start().strip_prefix(':')?.trim_start();
    let (id, _) = value.strip_prefix('"')?.split_once('"')?;
    Some(id.to_owned())
}

impl Said {
    /// The chat whose own turn this ends; a subagent's end is not it.
    pub fn ends_turn_of(&self) -> Option<&str> {
        let ends = self.by.is_none() && matches!(self.what, What::Stopped { .. });
        ends.then_some(self.chat.as_str())
    }

    /// Checked in the helper and again on the app's side, since anything holding the token could send a line.
    pub fn checked(self) -> Option<Self> {
        let chat = |id: &String| id_like(id) && is_session_id(id);
        if !chat(&self.chat) || self.by.as_ref().is_some_and(|by| !chat(by)) {
            return None;
        }
        let what = match self.what {
            What::Wrote { path } => What::Wrote {
                path: path_like(&path).then_some(path)?,
            },
            What::Ran {
                id,
                summary,
                exit,
                ms,
            } => What::Ran {
                id: id_like(&id).then_some(id)?,
                summary: summary.as_deref().and_then(description_like),
                exit,
                ms,
            },
            What::Called { id, name } => What::Called {
                id: chat(&id).then_some(id)?,
                name: name.as_deref().and_then(name_like),
            },
            turn @ (What::Began { .. } | What::Stopped { .. }) => turn,
        };
        Some(Self { what, ..self })
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::{Value, json};

    pub const CHAT: &str = "11111111-1111-4111-8111-111111111111";
    pub const SUB: &str = "33333333-3333-4333-8333-333333333333";
    const TOOL: &str = "44444444-4444-4444-8444-444444444444";

    /// Shaped like 1.6.6's hook input, with fake secrets everywhere but the kept fields.
    pub fn hook(by: &str, event: &str, more: &Value) -> String {
        let mut input = json!({
            "hookEventName": event, "conversationId": by, "rootConversationId": CHAT,
            "lastUserInput": "FAKE-SECRET-prompt", "cwd": "C:\\FAKE-SECRET-cwd",
            "workspacePaths": ["C:\\FAKE-SECRET-cwd"], "modelName": "FAKE-SECRET-model",
            "transcriptPath": "C:\\FAKE-SECRET\\transcript.jsonl",
            "artifactDirectoryPath": "C:\\FAKE-SECRET\\artifacts",
        });
        let fields = input.as_object_mut().unwrap();
        fields.extend(more.as_object().unwrap().clone());
        input.to_string()
    }

    pub fn tool(by: &str, name: &str, args: &Value, result: &str, error: &str) -> String {
        let call = json!({ "id": TOOL, "name": name, "args": args });
        let more = json!({ "toolCall": call, "result": result, "error": error, "stepIdx": 2 });
        hook(by, "PostToolUse", &more)
    }

    pub fn written(by: &str, path: &str) -> String {
        let args = json!({ "Path": path, "Content": "FAKE-SECRET-content", "Overwrite": true });
        tool(by, "write_file", &args, "Created file.", "")
    }

    fn what(input: &str) -> Option<What> {
        read(input.as_bytes(), 5).map(|said| said.what)
    }

    fn command(wait: u64, result: &str) -> Option<What> {
        let args = json!({ "CommandLine": "deploy --token FAKE-SECRET", "WaitMsBeforeAsync": wait, "toolSummary": "Building\n the app" });
        what(&tool(CHAT, "run_command", &args, result, ""))
    }

    #[test]
    fn a_turns_start_and_end_name_the_chat_and_the_subagent_that_spoke() {
        let began = |by, n| {
            read(
                hook(by, "PreInvocation", &json!({ "invocationNum": n })).as_bytes(),
                5,
            )
        };

        let first = began(CHAT, 0).unwrap();
        assert_eq!((first.at, first.chat.as_str(), first.by), (5, CHAT, None));
        assert_eq!(first.what, What::Began { first: true });
        let later = began(SUB, 2).unwrap();
        assert_eq!(
            (later.chat.as_str(), later.by.as_deref()),
            (CHAT, Some(SUB))
        );
        assert_eq!(later.what, What::Began { first: false });
        let stop = hook(
            CHAT,
            "Stop",
            &json!({ "fullyIdle": false, "terminationReason": "NO_TOOL_CALL" }),
        );
        assert_eq!(what(&stop), Some(What::Stopped { idle: false }));
        let ends = |input: &str| {
            let said = read(input.as_bytes(), 5).unwrap();
            said.ends_turn_of().map(str::to_owned)
        };
        assert_eq!(ends(&stop).as_deref(), Some(CHAT));
        assert_eq!(ends(&hook(SUB, "Stop", &json!({}))), None);
        assert_eq!(ends(&hook(CHAT, "PreInvocation", &json!({}))), None);
        assert_eq!(what(&hook(CHAT, "SessionStart", &json!({}))), None);
    }

    #[test]
    fn a_file_counts_only_once_it_was_written() {
        let path = if cfg!(windows) {
            r"C:\work\a b.md"
        } else {
            "/work/a b.md"
        };
        assert_eq!(
            what(&written(CHAT, path)),
            Some(What::Wrote {
                path: path.to_owned()
            })
        );

        let args = json!({ "Path": path });
        let refused = tool(CHAT, "edit_file", &args, "", "no edits were applied");
        assert_eq!(what(&refused), None);
        assert_eq!(what(&written(CHAT, "work/relative.md")), None);
        assert_eq!(what(&tool(CHAT, "read_file", &args, "text", "")), None);
    }

    #[test]
    fn a_command_counts_only_when_it_ran_in_the_background() {
        let output =
            "\n\nCommand output:\nDuration: 9s\nCommand exited with code 7.\nFAKE-SECRET-output";
        let ran = |exit, ms| {
            Some(What::Ran {
                id: TOOL.to_owned(),
                summary: Some("Building the app".to_owned()),
                exit,
                ms,
            })
        };

        let done = format!("Duration: 4s\nCommand exited with code 0.{output}");
        assert_eq!(command(200, &done), ran(Some(0), Some(4_000)));
        let failed = format!("Duration: 1m5s\nCommand exited with code 3.{output}");
        assert_eq!(command(1_000, &failed), ran(Some(3), Some(65_000)));
        assert_eq!(
            command(200, "Duration: a while\nIt was stopped."),
            ran(None, None)
        );
        assert_eq!(
            command(5_000, &format!("Command exited with code 1.{output}")),
            None
        );
        assert_eq!(
            command(9_000, &done),
            None,
            "its turn waited longer than it ran"
        );
        assert_eq!(command(200, ""), None);
    }

    #[test]
    fn times_are_read_with_and_without_spaces_and_others_are_not() {
        for (text, ms) in [
            ("0s", 0),
            ("59s", 59_000),
            ("2m", 120_000),
            ("1h 2m 3s", 3_723_000),
        ] {
            assert_eq!(duration_ms(text), Some(ms), "{text}");
        }
        for text in ["", "5", "1.5s", "-1s", "s", "99999999999999999999s"] {
            assert_eq!(
                duration_ms(text).filter(|_| !text.is_empty()),
                None,
                "{text}"
            );
        }
    }

    #[test]
    fn a_subagent_is_known_by_its_name_and_its_own_chat() {
        let args = json!({ "TypeName": "research", "Role": "FAKE-SECRET-role", "Prompt": "FAKE-SECRET-prompt" });
        let result = format!(
            "Created the following subagent:\n{{\n  \"conversationId\":  \"{SUB}\",\n  \"logAbsoluteUri\":  \"file:///C:/FAKE-SECRET\"\n}}"
        );

        assert_eq!(
            what(&tool(CHAT, "invoke_subagent", &args, &result, "")),
            Some(What::Called {
                id: SUB.to_owned(),
                name: Some("research".to_owned())
            })
        );
        assert_eq!(
            what(&tool(CHAT, "invoke_subagent", &args, "no id here", "")),
            None
        );
    }

    #[test]
    fn no_prompt_command_content_output_or_transcript_path_leaves_the_helper() {
        let path = if cfg!(windows) {
            r"C:\work\a.md"
        } else {
            "/work/a.md"
        };
        let args = json!({ "CommandLine": "deploy --token FAKE-SECRET-token", "WaitMsBeforeAsync": 1, "toolSummary": "Deploying",
            "TypeName": "self", "Role": "FAKE-SECRET-role", "Prompt": "FAKE-SECRET-prompt" });
        let result = format!(
            "Duration: 2s\nCommand exited with code 1.\n\"conversationId\": \"{SUB}\"\n\nCommand output:\nFAKE-SECRET-output"
        );
        let inputs = [
            hook(CHAT, "PreInvocation", &json!({ "invocationNum": 0 })),
            hook(
                CHAT,
                "Stop",
                &json!({ "fullyIdle": true, "error": "FAKE-SECRET-error" }),
            ),
            written(SUB, path),
            tool(CHAT, "run_command", &args, &result, "FAKE-SECRET-error"),
            tool(CHAT, "invoke_subagent", &args, &result, ""),
        ];

        for input in inputs {
            assert!(input.contains("FAKE-SECRET"));
            let said = read(input.as_bytes(), 1).unwrap();
            let sent = serde_json::to_string(&said).unwrap();
            assert!(!sent.contains("FAKE-SECRET"), "{sent}");
            assert!(!format!("{said:?}").contains("FAKE-SECRET"));
        }
    }

    #[test]
    fn a_forged_line_is_cleaned_or_dropped_on_the_apps_side_too() {
        let forged = |chat: &str, what| {
            Said {
                at: 1,
                chat: chat.to_owned(),
                by: None,
                what,
            }
            .checked()
            .map(|said| said.what)
        };
        let ran = |id: &str| What::Ran {
            id: id.to_owned(),
            summary: Some("\u{1b}[31mred\n".to_owned() + &"x".repeat(500)),
            exit: None,
            ms: None,
        };

        assert_eq!(forged("../x", What::Began { first: true }), None);
        assert_eq!(forged(CHAT, ran("a b")), None);
        let Some(What::Ran {
            summary: Some(summary),
            ..
        }) = forged(CHAT, ran("a"))
        else {
            panic!("the summary is kept");
        };
        assert!(
            summary.starts_with("[31mred x") && summary.len() == 120,
            "{summary}"
        );
        assert_eq!(
            forged(
                CHAT,
                What::Wrote {
                    path: "a.md".to_owned()
                }
            ),
            None
        );
        assert_eq!(
            forged(
                CHAT,
                What::Called {
                    id: "--x".to_owned(),
                    name: None
                }
            ),
            None
        );
        assert_eq!(read(&vec![b' '; MOST_INPUT + 1], 1), None);
        assert_eq!(read(b"[]", 1), None);
    }
}
