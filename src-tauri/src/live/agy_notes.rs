//! What gives an Antigravity chat its notes and tools and tells of its work: a folder of Cerberus's own that `agy` is started with, holding hooks and an MCP server.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::bridge::mcp::{ANTIGRAVITY, ANTIGRAVITY_TOOLS, Client};
use crate::bridge::wire::{AskKind, Reply, TOOK};
use crate::checklist::notes::Moment;
use crate::live::agy_work;
use crate::live::event::MOST_INPUT;
use crate::live::settings::{posix_quote, write};

/// The helper's mode for Antigravity's hook.
pub const MODE: &str = "agy-notes";
/// Antigravity waits for the answer before each call of the model, and ends a hook that takes longer.
pub const HOOK_WAIT_S: u32 = 5;
/// From then on a helper hands no message on, as Antigravity may have given up on it already.
pub(crate) const TOO_LATE: Duration = Duration::from_millis(if cfg!(test) { 3_000 } else { 4_500 });
/// How long a call may take; Antigravity would end one after 180 s, while the user may still be deciding in the popup.
const MOST_CALL_S: u32 = 24 * 60 * 60;
/// An empty answer in the shape Antigravity asks for.
pub(super) const NOTHING: &str = "{}";

// Only these names are read, and of the message only whether it is this command.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Input {
    conversation_id: String,
    /// Another one for a subagent, whose task has its own words.
    #[serde(default)]
    root_conversation_id: Option<String>,
    #[serde(default)]
    last_user_input: Option<String>,
    #[serde(default)]
    invocation_num: u64,
}

fn wanted(input: &[u8]) -> Option<AskKind> {
    if input.len() > MOST_INPUT {
        return None;
    }
    let input: Input = serde_json::from_slice(input).ok()?;
    let session = input.conversation_id;
    if input
        .root_conversation_id
        .is_some_and(|root| root != session)
    {
        return None;
    }
    let compacts = input
        .last_user_input
        .is_some_and(|text| text.trim_start().starts_with("/compact"));
    // What is given with this call would only be summarized away, so it waits for the next.
    let moment = if compacts {
        Moment::Compacting
    } else {
        Moment::Message
    };
    let first = input.invocation_num == 0;
    Some(AskKind::Step {
        session,
        moment,
        first,
    })
}

/// Answers the hook, which `began` then, before a call of the model: the chat's notes, and messages from other tabs as if the user had sent them.
pub fn answer(
    input: &[u8],
    began: Instant,
    bridge: Option<&str>,
    token: Option<&str>,
    mut out: impl Write,
) -> io::Result<()> {
    let ask = || {
        let app = Client {
            name: bridge?.to_owned(),
            token: token?.to_owned(),
            chat: None,
        };
        match app.ask_on(wanted(input)?).ok()? {
            (Reply::Step { notes, messages }, app) => Some((notes, messages, app)),
            _ => None,
        }
    };
    let Some((notes, messages, app)) = ask() else {
        return say(&mut out, NOTHING);
    };
    // The notes go all the same, as Cerberus takes them for told.
    if messages.is_empty() || began.elapsed() >= TOO_LATE {
        return say(&mut out, &steps(&notes, &[]));
    }
    say(&mut out, &steps(&notes, &messages))?;
    // Only now, so that a helper that ends before leaves them waiting in Cerberus.
    (&app).write_all(TOOK.as_bytes())
}

fn say(out: &mut impl Write, answer: &str) -> io::Result<()> {
    out.write_all(answer.as_bytes())?;
    out.flush()
}

fn steps(notes: &str, messages: &[String]) -> String {
    let notes = (!notes.is_empty()).then(|| json!({ "systemMessage": { "systemMessage": notes } }));
    let messages = messages.iter().map(|text| json!({ "userMessage": text }));
    let steps: Vec<Value> = notes.into_iter().chain(messages).collect();
    if steps.is_empty() {
        return NOTHING.to_owned();
    }
    json!({ "injectSteps": steps }).to_string()
}

/// Answers the hook at the end of a turn: one more step when a message waits for the chat, which then brings it.
pub fn stopping(chat: &str, bridge: Option<&str>, token: Option<&str>) -> String {
    let goes_on = || {
        let app = Client {
            name: bridge?.to_owned(),
            token: token?.to_owned(),
            chat: None,
        };
        let session = chat.to_owned();
        match app.ask(AskKind::Stopping { session }).ok()? {
            Reply::Stopping { goes_on } => Some(goes_on),
            _ => None,
        }
    };
    if goes_on() != Some(true) {
        return NOTHING.to_owned();
    }
    json!({ "decision": "continue", "reason": "A message from another Cerberus tab follows." })
        .to_string()
}

fn hooks(helper: &Path) -> Value {
    let helper = if cfg!(windows) {
        format!("\"{}\"", helper.display())
    } else {
        posix_quote(helper)
    };
    let run = |mode: &str| json!({ "type": "command", "command": format!("{helper} {mode}"), "timeout": HOOK_WAIT_S });
    json!({
        "cerberus-notes": { "PreInvocation": [run(MODE)] },
        "cerberus-work": {
            "PostToolUse": [{ "matcher": agy_work::TOOLS, "hooks": [run(agy_work::MODE)] }],
            "Stop": [run(agy_work::MODE)],
        },
    })
}

fn servers(helper: &Path) -> Value {
    // In the prompt rather than looked up, so the chat knows what they are for.
    let eager = ANTIGRAVITY_TOOLS.map(|tool| (tool.to_owned(), json!({ "eager": true })));
    json!({ "mcpServers": { "cerberus": {
        "command": helper, "args": [ANTIGRAVITY], "timeoutSeconds": MOST_CALL_S,
        "tools": Value::Object(eager.into_iter().collect())
    } } })
}

/// Writes the folder, the same for every tab: which tab an `agy` is in comes from its environment.
pub fn prepare(dir: &Path, live: &Path, mcp: &Path) -> io::Result<PathBuf> {
    let own = dir.join(".agents");
    write(&own.join("hooks.json"), &hooks(live))?;
    write(&own.join("mcp_config.json"), &servers(mcp))?;
    Ok(dir.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::testdir::TestDir;

    #[test]
    fn a_message_asks_and_a_compaction_only_notes_that_the_notes_are_gone() {
        let ask = |more: &str| {
            wanted(format!(r#"{{"conversationId":"a-1","transcriptPath":"/x"{more}}}"#).as_bytes())
        };
        let step = |moment, first| {
            let session = "a-1".to_owned();
            Some(AskKind::Step {
                session,
                moment,
                first,
            })
        };

        let said = r#","rootConversationId":"a-1","lastUserInput":"FAKE-SECRET""#;
        assert_eq!(ask(said), step(Moment::Message, true));
        let later = r#","invocationNum":3"#;
        assert_eq!(ask(later), step(Moment::Message, false));
        assert_eq!(
            ask(r#","lastUserInput":"/compact keep the names""#),
            step(Moment::Compacting, true)
        );
        assert_eq!(ask(r#","rootConversationId":"b-2""#), None);
        assert_eq!(wanted(b"[]"), None);
        let mut out = Vec::new();
        answer(b"[]", Instant::now(), None, None, &mut out).unwrap();
        assert_eq!(out, b"{}");
    }

    #[test]
    fn notes_come_before_the_messages_and_nothing_is_an_empty_answer() {
        assert_eq!(steps("", &[]), "{}");
        let both: Value =
            serde_json::from_str(&steps("notes", &["one".to_owned(), "two".to_owned()])).unwrap();
        assert_eq!(
            both,
            json!({ "injectSteps": [
                { "systemMessage": { "systemMessage": "notes" } },
                { "userMessage": "one" },
                { "userMessage": "two" }
            ] })
        );
    }

    #[test]
    fn the_folder_holds_only_the_hooks_and_the_server_and_names_no_tab() {
        let dir = TestDir::new();
        let (live, mcp) = (Path::new("/a b/live"), Path::new("/a b/mcp"));

        // As an older Cerberus left it.
        let own = dir.path().join("agy").join(".agents");
        std::fs::create_dir_all(&own).unwrap();
        let old = r#"{"mcpServers":{"cerberus":{"args":["--notes"],"env":{"A":"1"}},"gone":{}}}"#;
        std::fs::write(own.join("mcp_config.json"), old).unwrap();

        let folder = prepare(&dir.path().join("agy"), live, mcp).unwrap();

        assert_eq!(own, folder.join(".agents"));
        let mut names: Vec<_> = std::fs::read_dir(&own)
            .unwrap()
            .map(|f| f.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, ["hooks.json", "mcp_config.json"]);
        let read = |name: &str| -> Value {
            serde_json::from_slice(&std::fs::read(own.join(name)).unwrap()).unwrap()
        };
        let hook = &read("hooks.json")["cerberus-notes"]["PreInvocation"][0]["command"];
        let quoted = if cfg!(windows) { '"' } else { '\'' };
        assert_eq!(*hook, format!("{quoted}/a b/live{quoted} agy-notes"));
        let work = &read("hooks.json")["cerberus-work"];
        let command = json!(format!("{quoted}/a b/live{quoted} agy-work"));
        assert_eq!(work["Stop"][0]["command"], command);
        let after = &work["PostToolUse"][0];
        assert_eq!(after["hooks"][0]["command"], command);
        assert_eq!(after["matcher"], agy_work::TOOLS);
        let servers = &read("mcp_config.json")["mcpServers"];
        assert_eq!(servers.as_object().unwrap().len(), 1);
        let server = &servers["cerberus"];
        assert_eq!(server["args"], json!(["--antigravity"]));
        assert_eq!(server["timeoutSeconds"], 86_400);
        for tool in ANTIGRAVITY_TOOLS {
            assert_eq!(server["tools"][tool]["eager"], true, "{tool}");
        }
        assert_eq!(server.get("env"), None);
    }
}
