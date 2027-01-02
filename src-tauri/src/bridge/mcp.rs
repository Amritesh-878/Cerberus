//! The helper every `claude` tab starts as its `cerberus` MCP server: newline-delimited JSON-RPC on stdio.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::bridge::inbox::{self, Letter};
use crate::bridge::link;
use crate::bridge::lock;
use crate::bridge::wire::{
    Answer, Ask, AskKind, BRIDGE_VAR, CHILD_TOKEN_VAR, MESSAGES_VAR, MOST_LINE, MOST_MESSAGE,
    MOST_WAIT_S, Order, Outcome, Reply, SOCKET_VAR, TOKEN_VAR, TOOK, Written,
};
use crate::checklist::list::{MOST_ITEMS, MOST_LABEL, MOST_LABELS, MOST_TEXT};
use crate::checklist::notes::{MOST_NOTES, NotesAsk, Rewrite};
use crate::services::chat::{Action, MOST_LINES, Wanted};
use crate::services::store::ServiceId;

const PROTOCOL: &str = "2025-06-18";
const FACTS_TRIES: u32 = 300;
const FACTS_GAP: Duration = Duration::from_secs(1);
const DEFAULT_WAIT_S: u64 = 600;

pub const READ_CHECKLIST: &str = "read_checklist";
pub const UPDATE_CHECKLIST: &str = "update_checklist";
const READ_NOTES: &str = "read_notes";
const UPDATE_NOTES: &str = "update_notes";
/// The helper's argument in an Antigravity chat, which has only the tools named in `ANTIGRAVITY_TOOLS`.
pub const ANTIGRAVITY: &str = "--antigravity";
/// Where Antigravity names the chat of a call; for a subagent, the chat it works for.
const CHAT_KEYS: [&str; 2] = [
    "antigravity.google/root_conversation_id",
    "antigravity.google/conversation_id",
];
const SEND_TO_TAB: &str = "send_to_tab";
const LIST_TABS: &str = "list_tabs";
const WAIT_FOR_TAB: &str = "wait_for_tab";
const READ_TAB: &str = "read_tab";
/// Offered only while messages are on.
const MESSAGE_TOOLS: [&str; 4] = [SEND_TO_TAB, LIST_TABS, WAIT_FOR_TAB, READ_TAB];
const READ_SERVICES: &str = "read_services";
const CONTROL_SERVICE: &str = "control_service";
const ADD_SERVICE: &str = "add_service";
/// Every tool an Antigravity chat has, with messages on; a new one is not offered there until it is named here.
pub const ANTIGRAVITY_TOOLS: [&str; 11] = [
    SEND_TO_TAB,
    LIST_TABS,
    WAIT_FOR_TAB,
    READ_TAB,
    READ_CHECKLIST,
    UPDATE_CHECKLIST,
    READ_NOTES,
    UPDATE_NOTES,
    READ_SERVICES,
    CONTROL_SERVICE,
    ADD_SERVICE,
];

const CHECKLIST: &str = "Cerberus runs this chat in a tab, and this chat has a checklist that the user can open beside it and edit too. It stays with this chat, also after a restart or in another tab. It is for what the user wants to keep in sight across the whole chat, such as open questions, things to test and follow-ups. Add to it when the user asks or agrees, and tick an item once it is done. The steps of your current work are not for it; they go in your own to-do list. Nothing tells you when the user edits the list, so call read_checklist before you rely on it.";

const NOTES: &str = "The chat has session notes, a short text that the user can write too. You get them again after each compaction and when the chat is resumed, so they are the place for what must not be forgotten: rules the user sets for this chat, decisions, how to run something here. Write one down with update_notes when the user asks, or when you learn something the rest of the chat depends on.";

/// Antigravity gives its model no server instructions, so what only they say goes with the tool.
const NOTES_USE: &str =
    "Do it when the user asks, or when you learn something the rest of the chat depends on.";
const CHECKLIST_USE: &str = "Add to it when the user asks or agrees, and tick an item once it is done. Nothing tells you when the user edits it, so call read_checklist before you rely on it.";
/// The message tools as Gemini has them, which hears nothing of accounts.
const GEMINI_MESSAGES: [(&str, &str); 4] = [
    (
        SEND_TO_TAB,
        "Send a message to a chat in another Cerberus tab, such as a question or work to hand over, or to answer one. The user reads it first and approves, edits or rejects it, so the call can take a while; the result says which. The answer comes as a new message. To wait for it in this turn, call wait_for_tab. If a Claude chat sends none, read_tab gives its last reply.",
    ),
    (
        LIST_TABS,
        "List the open tabs that send_to_tab can reach: id, \"project / tab\", and whether each is busy. One marked Antigravity is another Gemini chat, the others are Claude's.",
    ),
    (
        WAIT_FOR_TAB,
        "Wait until a tab is idle at its prompt, or until timeout_s passes; the result says which. For a Claude tab it works only once the user has approved a message from this chat to that tab, and until either tab goes on to another chat. Types and sends nothing.",
    ),
    (
        READ_TAB,
        "Return the last reply a Claude tab finished since your message to it was approved, as text, at most 64 KB. It needs that message, as wait_for_tab does. Types and sends nothing.",
    ),
];

const MESSAGES: &str = "To message a Claude chat on another account or a Gemini chat, call send_to_tab (list_tabs shows the tabs it can reach). The user reads every message first and approves, edits or rejects it, so a call can wait a while; its result says what happened. A tab marked Antigravity is a Gemini chat, so what you write there goes to Google. A message from another Cerberus tab starts with \"[Cerberus: a message from tab ...]\": reply to it with send_to_tab to that tab, not with SendMessage, which cannot reach them. Chats on this same account keep using SendMessage. To follow work you handed to a tab, wait_for_tab waits until that tab is idle at its prompt, and read_tab returns a Claude tab's last finished reply; neither types or sends anything there.";

/// What a chat has of Cerberus.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Offer {
    /// The tools in `ANTIGRAVITY_TOOLS`, without those for messages while they are off.
    Antigravity { messages: bool },
    /// Its checklist, notes and services.
    #[default]
    Own,
    /// Those, and messages to other tabs.
    Messages,
}

impl Offer {
    fn messages(self) -> bool {
        matches!(self, Self::Messages | Self::Antigravity { messages: true })
    }

    fn antigravity(self) -> bool {
        matches!(self, Self::Antigravity { .. })
    }

    /// Whether an Antigravity chat may call the tool; the app decides again for each ask.
    fn has(self, name: &str) -> bool {
        !self.antigravity()
            || ANTIGRAVITY_TOOLS.contains(&name)
                && (self.messages() || !MESSAGE_TOOLS.contains(&name))
    }
}

fn instructions(offer: Offer) -> String {
    match offer {
        Offer::Antigravity { .. } | Offer::Own => format!("{CHECKLIST} {NOTES}"),
        Offer::Messages => format!("{CHECKLIST} {NOTES} {MESSAGES}"),
    }
}

fn tools(offer: Offer) -> Vec<Value> {
    let mut tools = if offer.messages() {
        message_tools()
    } else {
        Vec::new()
    };
    tools.extend(checklist_tools());
    tools.extend(note_tools());
    tools.extend(service_tools());
    if offer.antigravity() {
        tools.retain(|tool| tool["name"].as_str().is_some_and(|name| offer.has(name)));
        for (name, says) in GEMINI_MESSAGES {
            for tool in tools.iter_mut().filter(|tool| tool["name"] == name) {
                tool["description"] = json!(says);
                if tool["inputSchema"]["properties"].get("tab").is_some() {
                    tool["inputSchema"]["properties"]["tab"]["description"] =
                        json!("The tab id, from list_tabs.");
                }
            }
        }
        say_more(&mut tools, UPDATE_NOTES, NOTES_USE);
        say_more(&mut tools, UPDATE_CHECKLIST, CHECKLIST_USE);
    }
    tools
}

fn say_more(tools: &mut [Value], name: &str, more: &str) {
    for tool in tools.iter_mut().filter(|tool| tool["name"] == name) {
        if let Some(says) = tool["description"].as_str() {
            tool["description"] = json!(format!("{says} {more}"));
        }
    }
}

fn checklist_tools() -> Vec<Value> {
    let numbers = |what: &str| {
        json!({
            "type": "array",
            "items": { "type": "integer", "minimum": 1 },
            "description": format!("Numbers of the items to {what}, from read_checklist.")
        })
    };
    let label = json!({
        "type": "string",
        "description": format!("At most {MOST_LABEL} characters, and {MOST_LABELS} different ones in a list.")
    });
    vec![
        json!({
            "name": READ_CHECKLIST,
            "description": "Read this chat's checklist: each item's number, tick, label and text, and what the user changed since you last looked. The user keeps the list open beside the chat and edits it too.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false },
            "annotations": { "readOnlyHint": true }
        }),
        json!({
            "name": UPDATE_CHECKLIST,
            "description": "Change this chat's checklist: what the user wants to keep in sight across the chat, such as open questions, things to test and follow-ups. Not for the steps of your current work; your own to-do list has those. One call can do several changes, and either all of them happen or none. An item can have one label, such as bug or to test, which the user can filter by: use few, and only when the user asks for groups or the list is long enough to need them. Returns the list as it is after.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "add": {
                        "type": "array",
                        "items": { "anyOf": [
                            { "type": "string" },
                            {
                                "type": "object",
                                "properties": { "text": { "type": "string" }, "label": label },
                                "required": ["text"],
                                "additionalProperties": false
                            }
                        ] },
                        "description": format!("New items, put at the end: a text, or a text with a label. One line each, at most {MOST_TEXT} characters; the list holds {MOST_ITEMS}.")
                    },
                    "tick": numbers("mark done"),
                    "untick": numbers("mark not done"),
                    "edit": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "id": { "type": "integer", "minimum": 1, "description": "The item's number." },
                                "text": { "type": "string", "description": "Its new text, whole." },
                                "label": { "type": "string", "description": "Its new label; empty takes it off." }
                            },
                            "required": ["id"],
                            "additionalProperties": false
                        },
                        "description": "Items to reword or label. What you leave out stays."
                    },
                    "remove": numbers("take off the list")
                },
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "openWorldHint": false }
        }),
    ]
}

fn note_tools() -> Vec<Value> {
    vec![
        json!({
            "name": READ_NOTES,
            "description": "Read this chat's session notes and their version. You get them without asking after a compaction, at a resume and when the user changed them, so call this mainly before an update.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false },
            "annotations": { "readOnlyHint": true }
        }),
        json!({
            "name": UPDATE_NOTES,
            "description": "Rewrite this chat's session notes: what has to outlive a compaction, such as a rule the user set for this chat, a decision or a command that works here. Keep them short, a line each, and never copy files or logs into them. The text replaces all of them, so keep what still holds, the user's words above all.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "text": { "type": "string", "description": format!("All of the notes, at most {MOST_NOTES} characters. Empty clears them.") },
                    "version": { "type": "string", "description": "The version of the notes you started from. Leave it out only while there are none." }
                },
                "required": ["text"],
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "openWorldHint": false }
        }),
    ]
}

// Short, since they load into every chat's first prompt.
fn service_tools() -> Vec<Value> {
    let number = json!({ "type": "integer", "minimum": 0, "description": "Its number, from read_services." });
    vec![
        json!({
            "name": READ_SERVICES,
            "description": "List the services Cerberus runs for this tab's project, such as a dev server or a tunnel: number, name, state, address and why the last start failed. With a number, the last lines that one printed. The user has them in the sidebar.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "service": number,
                    "lines": { "type": "integer", "minimum": 1, "maximum": MOST_LINES, "description": "How many lines; 40 when left out." }
                },
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true }
        }),
        json!({
            "name": CONTROL_SERVICE,
            "description": "Start, stop or restart one of them. A start waits up to 30 seconds, then gives its address, or its last lines if it failed.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "service": number,
                    "action": { "type": "string", "enum": ["start", "stop", "restart"] }
                },
                "required": ["service", "action"],
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false }
        }),
        json!({
            "name": ADD_SERVICE,
            "description": "Ask the user to add a service: one command that Cerberus keeps running, shown in the sidebar with its address. For something that should outlive this turn or that the user wants a link to, such as a dev server or a cloudflared tunnel. For a build, a test run or a server only you need, use your own background command. The user can change it, and approves or rejects it, so the call can take a while. Call read_services first: it may be there already, and it names the shell the command runs in.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "A short name for the sidebar." },
                    "command": { "type": "string", "description": "One line. It is saved as plain text, so no tokens in it." },
                    "folder": { "type": "string", "description": "Where it runs, inside this tab's or its project's folder; the tab's own when left out." }
                },
                "required": ["name", "command"],
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false }
        }),
    ]
}

fn message_tools() -> Vec<Value> {
    let Value::Array(tools) = json!([
        {
            "name": SEND_TO_TAB,
            "description": "Send a message to a chat in another Cerberus tab: Claude on another account, or Gemini. The user approves, edits or rejects it before it is delivered; the result says which, and a reply comes back as a new message.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tab": { "type": "string", "description": "The tab id, from list_tabs or from the message being answered." },
                    "message": { "type": "string", "description": "The whole message, at most 64 KB. One with characters that don't show is refused." }
                },
                "required": ["tab", "message"],
                "additionalProperties": false
            }
        },
        {
            "name": LIST_TABS,
            "description": "List the tabs that send_to_tab can reach: id, \"account · project / tab\", and whether each is busy. Antigravity in place of the account means a Gemini chat.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": WAIT_FOR_TAB,
            "description": "Wait until a tab from list_tabs is idle at its prompt, or until timeout_s passes; the result says which. Types and sends nothing.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tab": { "type": "string", "description": "The tab id, from list_tabs." },
                    "timeout_s": { "type": "integer", "minimum": 1, "maximum": MOST_WAIT_S, "description": "How long to wait, in seconds; 600 when left out." }
                },
                "required": ["tab"],
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": READ_TAB,
            "description": "Return the last finished reply of a Claude tab from list_tabs, as text, at most 64 KB. Types and sends nothing.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tab": { "type": "string", "description": "The tab id, from list_tabs." }
                },
                "required": ["tab"],
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true }
        }
    ]) else {
        return Vec::new();
    };
    tools
}

/// What the helper is given by Cerberus and by Claude Code, read once at start.
#[derive(Debug, Clone, Default)]
pub struct Env {
    pub bridge: Option<String>,
    pub token: Option<String>,
    pub socket: Option<String>,
    pub child_token: Option<String>,
    pub config_dir: Option<PathBuf>,
    pub offer: Offer,
}

impl Env {
    pub fn from_process() -> Self {
        let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
        Self {
            bridge: var(BRIDGE_VAR),
            token: var(TOKEN_VAR),
            socket: var(SOCKET_VAR),
            child_token: var(CHILD_TOKEN_VAR),
            config_dir: var("CLAUDE_CONFIG_DIR")
                .map(PathBuf::from)
                .or_else(|| dirs::home_dir().map(|home| home.join(".claude"))),
            offer: if std::env::args().any(|arg| arg == ANTIGRAVITY) {
                Offer::Antigravity {
                    messages: var(MESSAGES_VAR).is_some(),
                }
            } else if var(MESSAGES_VAR).is_some() {
                Offer::Messages
            } else {
                Offer::Own
            },
        }
    }

    fn messaging(&self) -> bool {
        self.socket.is_some() && self.child_token.is_some()
    }

    /// The chat the tab is in right now, which its own session file names as soon as a `/resume` or `/clear`.
    fn session(&self) -> Option<String> {
        inbox::find_session(self.config_dir.as_deref()?, self.socket.as_deref()?)?.session_id
    }
}

/// One ask per connection to the app's bridge.
#[derive(Clone)]
pub struct Client {
    pub name: String,
    pub token: String,
    /// The chat a call came from, where its program says so.
    pub chat: Option<String>,
}

impl Client {
    fn connect(&self) -> io::Result<link::Stream> {
        link::connect(&self.name)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Cerberus is not running"))
    }

    fn write_ask(&self, stream: &link::Stream, kind: AskKind) -> io::Result<()> {
        let ask = Ask {
            token: self.token.clone(),
            chat: self.chat.clone(),
            kind,
        };
        let mut line = serde_json::to_vec(&ask)?;
        line.push(b'\n');
        let mut out = stream;
        out.write_all(&line)?;
        out.flush()
    }

    pub fn ask(&self, kind: AskKind) -> io::Result<Reply> {
        self.ask_on(kind).map(|(reply, _)| reply)
    }

    /// The same, with the connection still open for one more word.
    pub fn ask_on(&self, kind: AskKind) -> io::Result<(Reply, link::Stream)> {
        let stream = self.connect()?;
        self.write_ask(&stream, kind)?;
        let mut line = String::new();
        BufReader::new((&stream).take(MOST_LINE)).read_line(&mut line)?;
        if line.is_empty() {
            return Err(io::Error::other("Cerberus does not know this tab"));
        }
        Ok((serde_json::from_str(&line)?, stream))
    }
}

type Out = Arc<Mutex<Box<dyn Write + Send>>>;

/// Whether the program that started the helper took it; one that is gone means the helper is done anyway.
fn send(out: &Out, message: &Value) -> bool {
    let mut out = lock(out);
    writeln!(out, "{message}")
        .and_then(|()| out.flush())
        .is_ok()
}

/// What one incoming JSON-RPC message asks for.
#[derive(Debug, PartialEq)]
enum Step {
    Reply(Value),
    Call {
        id: Value,
        name: String,
        args: Value,
        chat: Option<String>,
    },
    Cancel(String),
    Nothing,
}

fn step(message: &Value, offer: Offer) -> Step {
    let id = message.get("id").cloned();
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    let result = |id: Value, result: Value| {
        Step::Reply(json!({"jsonrpc": "2.0", "id": id, "result": result}))
    };
    match (message.get("method").and_then(Value::as_str), id) {
        (Some("initialize"), Some(id)) => {
            let asked = params.get("protocolVersion").and_then(Value::as_str);
            result(
                id,
                json!({
                    "protocolVersion": asked.unwrap_or(PROTOCOL),
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "cerberus", "version": env!("CARGO_PKG_VERSION") },
                    "instructions": instructions(offer)
                }),
            )
        }
        (Some("ping"), Some(id)) => result(id, json!({})),
        (Some("tools/list"), Some(id)) => result(id, json!({ "tools": tools(offer) })),
        (Some("tools/call"), Some(id)) => Step::Call {
            id,
            name: params
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            args: params.get("arguments").cloned().unwrap_or(Value::Null),
            chat: chat_of(&params),
        },
        (Some("notifications/cancelled"), None) => params
            .get("requestId")
            .map_or(Step::Nothing, |id| Step::Cancel(id.to_string())),
        (Some(_), Some(id)) => Step::Reply(json!({
            "jsonrpc": "2.0", "id": id,
            "error": { "code": -32601, "message": "no such method" }
        })),
        _ => Step::Nothing,
    }
}

fn chat_of(params: &Value) -> Option<String> {
    let meta = params.get("_meta")?;
    let named = CHAT_KEYS.iter().find_map(|key| meta.get(key)?.as_str());
    named.map(str::to_owned)
}

fn text_result(text: &str, is_error: bool) -> Value {
    json!({ "content": [{ "type": "text", "text": text }], "isError": is_error })
}

/// Carries out one call. Into `open` go the connections where Cerberus waits to hear that the result was handed on.
fn call_tool(
    client: Option<&Client>,
    offer: Offer,
    call: String,
    name: &str,
    args: &Value,
    session: impl FnOnce() -> Option<String>,
    open: &mut Vec<link::Stream>,
) -> Value {
    if !offer.has(name) {
        return text_result(&format!("There is no tool named {name}."), true);
    }
    if name == READ_CHECKLIST || name == UPDATE_CHECKLIST {
        return checklist(client, name, args);
    }
    if name == READ_NOTES || name == UPDATE_NOTES {
        return notes(client, name, args, session);
    }
    if [READ_SERVICES, CONTROL_SERVICE, ADD_SERVICE].contains(&name) {
        return services(client, call, name, args);
    }
    let client = client.filter(|_| offer.messages());
    let Some(client) = client else {
        return text_result(
            "Cerberus messages are off in this tab: it was not started by Cerberus with messages on.",
            true,
        );
    };
    let result = match name {
        LIST_TABS => match client.ask(AskKind::List) {
            Ok(Reply::Tabs { tabs }) if tabs.is_empty() => text_result(
                if offer.antigravity() {
                    "No other tab that takes messages is open in Cerberus."
                } else {
                    "No Claude tab on another account and no Antigravity tab is open in Cerberus."
                },
                false,
            ),
            Ok(Reply::Tabs { tabs }) => {
                let lines: Vec<String> = tabs
                    .iter()
                    .map(|t| {
                        let state = match (t.new, t.busy) {
                            (true, _) => "can't get messages until the user has written to it",
                            (_, true) => "busy",
                            _ => "idle",
                        };
                        format!("tab \"{}\": {} ({state})", t.id, t.label)
                    })
                    .collect();
                text_result(&lines.join("\n"), false)
            }
            Ok(Reply::Told { text, error }) => text_result(&text, error),
            Ok(Reply::Refused { reason }) => text_result(&not_done(&reason), true),
            Ok(_) => text_result("Cerberus sent an answer this helper cannot read.", true),
            Err(e) => text_result(&format!("Cerberus is not reachable: {e}"), true),
        },
        SEND_TO_TAB => send_to_tab(client, call, args, open),
        WAIT_FOR_TAB | READ_TAB => {
            let Some(to) = tab_of(args) else {
                return text_result(&format!("{name} needs a tab id."), true);
            };
            let kind = if name == READ_TAB {
                AskKind::Read { to }
            } else {
                let timeout_s = args
                    .get("timeout_s")
                    .and_then(Value::as_u64)
                    .unwrap_or(DEFAULT_WAIT_S);
                AskKind::Wait { to, timeout_s }
            };
            match client.ask(kind) {
                Ok(Reply::Told { text, error }) => text_result(&text, error),
                Ok(Reply::Refused { reason }) => text_result(&not_done(&reason), true),
                Ok(_) => text_result("Cerberus sent an answer this helper cannot read.", true),
                Err(e) => text_result(&format!("Cerberus is not reachable: {e}"), true),
            }
        }
        other => text_result(&format!("There is no tool named {other}."), true),
    };
    // Asked after the call, since a message can come to its end while one waits.
    match client.ask_on(AskKind::News) {
        Ok((Reply::Told { text, .. }, app)) if !text.is_empty() => {
            open.push(app);
            with_news(result, &text)
        }
        _ => result,
    }
}

fn with_news(mut result: Value, news: &str) -> Value {
    if let Some(said) = result["content"][0]["text"].as_str() {
        result["content"][0]["text"] = json!(format!("{said}\n\n{news}"));
    }
    result
}

/// Why the app turned a call down, as a sentence of its own.
fn not_done(reason: &str) -> String {
    format!("Nothing was done: {reason}")
}

fn checklist(client: Option<&Client>, name: &str, args: &Value) -> Value {
    let Some(client) = client else {
        return text_result(
            "This chat was not started by Cerberus, so it has no checklist.",
            true,
        );
    };
    let kind = if name == READ_CHECKLIST {
        AskKind::ReadChecklist
    } else {
        if args.to_string().len() > MOST_MESSAGE {
            let reason = format!(
                "That is too much for one call. Nothing was changed. An item is at most {MOST_TEXT} characters, and the list holds {MOST_ITEMS}."
            );
            return text_result(&reason, true);
        }
        // Not the reader's own error, which would quote the text.
        let Ok(changes) = serde_json::from_value(args.clone()) else {
            return text_result(
                "update_checklist could not read that. Nothing was changed. It takes add (a list of texts, or of text and label), tick, untick and remove (lists of item numbers) and edit (a list of id with text, label or both).",
                true,
            );
        };
        AskKind::UpdateChecklist { changes }
    };
    told(client, kind)
}

fn notes(
    client: Option<&Client>,
    name: &str,
    args: &Value,
    session: impl FnOnce() -> Option<String>,
) -> Value {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Update {
        text: String,
        version: Option<String>,
    }
    let Some(client) = client else {
        return text_result(
            "This chat was not started by Cerberus, so it has no session notes.",
            true,
        );
    };
    if name == READ_NOTES {
        let want = NotesAsk::Read;
        return told(client, AskKind::Notes { want });
    }
    if args.to_string().len() > MOST_MESSAGE {
        let reason = format!(
            "That is too much. Nothing was changed. Notes are at most {MOST_NOTES} characters."
        );
        return text_result(&reason, true);
    }
    // Not the reader's own error, which would quote the text.
    let Ok(Update { text, version }) = serde_json::from_value(args.clone()) else {
        return text_result(
            "update_notes could not read that. Nothing was changed. It takes text (all of the notes) and version (the one you started from).",
            true,
        );
    };
    let rewrite = Rewrite {
        text,
        version,
        session: session(),
    };
    let want = NotesAsk::Rewrite { rewrite };
    told(client, AskKind::Notes { want })
}

fn told(client: &Client, kind: AskKind) -> Value {
    match client.ask(kind) {
        Ok(Reply::Told { text, error }) => text_result(&text, error),
        Ok(_) => text_result("Cerberus sent an answer this helper cannot read.", true),
        Err(e) => text_result(&format!("Cerberus is not reachable: {e}"), true),
    }
}

fn services(client: Option<&Client>, call: String, name: &str, args: &Value) -> Value {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Read {
        service: Option<ServiceId>,
        lines: Option<u32>,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Control {
        service: ServiceId,
        action: Action,
    }
    let Some(client) = client else {
        return text_result(
            "This chat was not started by Cerberus, so it has no services.",
            true,
        );
    };
    // A call with nothing to say may come without arguments.
    let args = if args.is_null() {
        json!({})
    } else {
        args.clone()
    };
    // Not the reader's own error, which would quote the command.
    let (kind, takes) = match name {
        READ_SERVICES => (
            serde_json::from_value(args)
                .map(|Read { service, lines }| AskKind::ReadServices { service, lines }),
            "Nothing was read. It takes service (a number) and lines (a number), both optional.",
        ),
        CONTROL_SERVICE => (
            serde_json::from_value(args)
                .map(|Control { service, action }| AskKind::ControlService { service, action }),
            "Nothing was done. It takes service (a number) and action (start, stop or restart).",
        ),
        _ if args.to_string().len() > MOST_MESSAGE => {
            return text_result("Not added: that is too long for a service.", true);
        }
        _ => (
            serde_json::from_value(args).map(|wanted: Wanted| AskKind::AddService { call, wanted }),
            "Not added. It takes name, command and, if it isn't the tab's own, folder. The user chooses the rest.",
        ),
    };
    match kind {
        Ok(kind) => told(client, kind),
        Err(_) => text_result(&format!("{name} could not read that. {takes}"), true),
    }
}

fn tab_of(args: &Value) -> Option<String> {
    match args.get("tab") {
        Some(Value::String(tab)) => Some(tab.clone()),
        Some(Value::Number(tab)) => Some(tab.to_string()),
        _ => None,
    }
}

fn send_to_tab(client: &Client, call: String, args: &Value, open: &mut Vec<link::Stream>) -> Value {
    let Some(tab) = tab_of(args) else {
        return text_result("Not sent: send_to_tab needs a tab id.", true);
    };
    let Some(message) = args.get("message").and_then(Value::as_str) else {
        return text_result("Not sent: send_to_tab needs a message.", true);
    };
    if message.len() > MOST_MESSAGE {
        let reason = format!(
            "Not sent: the message is {} bytes and the most is {MOST_MESSAGE}. Shorten it or split it.",
            message.len()
        );
        return text_result(&reason, true);
    }
    let kind = AskKind::Send {
        call,
        to: tab,
        message: message.to_owned(),
    };
    let mut answer = Answer::Comes;
    let outcome = match client.ask_on(kind) {
        Ok((
            Reply::Outcome {
                outcome,
                answer: how,
            },
            app,
        )) => {
            answer = how;
            open.push(app);
            outcome
        }
        Ok((Reply::Told { text, error }, _)) => return text_result(&text, error),
        Ok((Reply::Refused { reason }, _)) => Outcome::Failed { reason },
        Ok(_) => Outcome::Failed {
            reason: "Cerberus sent an answer this helper cannot read.".to_owned(),
        },
        Err(e) => Outcome::Failed {
            reason: format!("Cerberus closed or is not reachable ({e})."),
        },
    };
    let (text, is_error) = outcome.tool_text(answer);
    text_result(&text, is_error)
}

/// Writes an approved message into this tab's own inbox, with the token Claude Code gave its children.
fn write_inbox(env: &Env, from_pipe: Option<&str>, from_name: &str, body: &str) -> Written {
    let no = |reason: &str| Written::No {
        reason: reason.to_owned(),
    };
    let (Some(socket), Some(token)) = (&env.socket, &env.child_token) else {
        return no("Claude Code gave this tab no inbox");
    };
    let Some(facts) = env
        .config_dir
        .as_deref()
        .and_then(|dir| inbox::find_session(dir, socket))
    else {
        return no("this tab's session file was not found");
    };
    if !inbox::passes_gate(facts.version.as_deref(), facts.peer_protocol) {
        return no("this Claude Code version is not on the tested list");
    }
    let Some(session_id) = facts.session_id.as_deref() else {
        return no("this tab's session has no id yet");
    };
    let letter = Letter {
        from_pipe,
        from_name,
        body,
        session_id,
    };
    let posted = inbox::msg_id()
        .and_then(|id| inbox::frame(&letter, token, &id))
        .and_then(|bytes| inbox::post(socket, &bytes));
    match posted {
        Ok(()) => Written::Yes,
        Err(e) => Written::No {
            reason: format!("the inbox write failed: {e}"),
        },
    }
}

/// Reports the tab's Claude Code version once its session file appears, which can wait on a trust prompt.
fn report_facts(client: &Client, env: &Env) {
    let (Some(socket), Some(dir)) = (&env.socket, &env.config_dir) else {
        return;
    };
    for _ in 0..FACTS_TRIES {
        if let Some(facts) = inbox::find_session(dir, socket) {
            let kind = AskKind::Facts {
                version: facts.version,
                peer_protocol: facts.peer_protocol,
            };
            if let Err(e) = client.ask(kind) {
                eprintln!("cerberus helper: could not report the session: {e}");
            }
            return;
        }
        thread::sleep(FACTS_GAP);
    }
}

/// Says hello, then carries out the app's orders for as long as the app keeps the link open.
fn follow_orders(client: &Arc<Client>, env: &Arc<Env>, run: String) -> io::Result<()> {
    let stream = client.connect()?;
    client.write_ask(
        &stream,
        AskKind::Listen {
            messaging: env.messaging(),
            pipe: env.socket.clone(),
            run,
        },
    )?;
    for line in BufReader::new(&stream).lines() {
        match serde_json::from_str::<Order>(&line?)? {
            Order::Ready => {
                let (client, env) = (Arc::clone(client), Arc::clone(env));
                thread::spawn(move || report_facts(&client, &env));
            }
            Order::Deliver {
                id,
                from_pipe,
                from_name,
                body,
            } => {
                let written = write_inbox(env, from_pipe.as_deref(), &from_name, &body);
                client.ask(AskKind::Delivered { id, written })?;
            }
        }
    }
    Ok(())
}

/// Serves MCP until Claude Code closes stdin.
pub fn run(input: impl BufRead, output: impl Write + Send + 'static, env: Env) {
    let out: Out = Arc::new(Mutex::new(Box::new(output)));
    let client = match (&env.bridge, &env.token) {
        (Some(name), Some(token)) => Some(Arc::new(Client {
            name: name.clone(),
            token: token.clone(),
            chat: None,
        })),
        _ => None,
    };
    let env = Arc::new(env);
    // Call ids start over in each run, so the bridge sees them under this run's own tag.
    let run_tag = link::random_hex(8).unwrap_or_else(|_| std::process::id().to_string());
    let offer = env.offer;
    // Without messages the app has no orders for this tab.
    if let Some(client) = client.as_ref().filter(|_| offer == Offer::Messages) {
        let (client, env, run) = (Arc::clone(client), Arc::clone(&env), run_tag.clone());
        thread::spawn(move || {
            if let Err(e) = follow_orders(&client, &env, run) {
                eprintln!("cerberus helper: the link to Cerberus ended: {e}");
            }
        });
    }
    let cancelled: Arc<Mutex<HashMap<String, bool>>> = Arc::default();
    for line in input.lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            send(
                &out,
                &json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "parse error"}}),
            );
            continue;
        };
        match step(&message, offer) {
            Step::Reply(reply) => {
                send(&out, &reply);
                let lists = message.get("method").and_then(Value::as_str) == Some("tools/list");
                if let Some(client) = client
                    .clone()
                    .filter(|_| lists && matches!(offer, Offer::Antigravity { messages: true }))
                {
                    thread::spawn(move || {
                        if let Err(e) = client.ask(AskKind::Listed) {
                            eprintln!(
                                "cerberus helper: could not say that the tools are there: {e}"
                            );
                        }
                    });
                }
            }
            Step::Call {
                id,
                name,
                args,
                chat,
            } => {
                let key = id.to_string();
                lock(&cancelled).insert(key.clone(), false);
                let call = format!("{run_tag}:{key}");
                let (out, client, cancelled, env) = (
                    Arc::clone(&out),
                    client.as_deref().cloned().map(|c| Client { chat, ..c }),
                    Arc::clone(&cancelled),
                    Arc::clone(&env),
                );
                thread::spawn(move || {
                    let mut open = Vec::new();
                    let session = || env.session();
                    let result = call_tool(
                        client.as_ref(),
                        offer,
                        call,
                        &name,
                        &args,
                        session,
                        &mut open,
                    );
                    // A cancelled request gets no response, and Cerberus keeps what it would have said.
                    let wanted = lock(&cancelled).remove(&key) == Some(false);
                    let reply = json!({"jsonrpc": "2.0", "id": id, "result": result});
                    if wanted && send(&out, &reply) {
                        for mut app in open {
                            let _ = app.write_all(TOOK.as_bytes());
                        }
                    }
                });
            }
            Step::Cancel(key) => {
                if let Some(flag) = lock(&cancelled).get_mut(&key) {
                    *flag = true;
                    if let Some(client) = client.clone() {
                        let call = format!("{run_tag}:{key}");
                        thread::spawn(move || {
                            let _ = client.ask(AskKind::Cancel { call });
                        });
                    }
                }
            }
            Step::Nothing => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initialize_names_the_tool_and_says_how_to_reply() {
        let Step::Reply(reply) = step(
            &json!({
                "jsonrpc": "2.0", "id": 0, "method": "initialize",
                "params": { "protocolVersion": "2025-03-26", "capabilities": {} }
            }),
            Offer::Messages,
        ) else {
            panic!("no reply");
        };

        let result = &reply["result"];
        assert_eq!(result["protocolVersion"], "2025-03-26");
        assert_eq!(result["serverInfo"]["name"], "cerberus");
        let instructions = result["instructions"].as_str().unwrap();
        assert!(instructions.contains("send_to_tab"));
        assert!(instructions.contains("not with SendMessage"));
        assert!(instructions.contains("wait_for_tab") && instructions.contains("read_tab"));
    }

    #[test]
    fn the_tools_are_the_message_ones_the_checklist_and_the_services() {
        let Step::Reply(reply) = step(
            &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
            Offer::Messages,
        ) else {
            panic!("no reply");
        };

        let names: Vec<&str> = reply["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "send_to_tab",
                "list_tabs",
                "wait_for_tab",
                "read_tab",
                "read_checklist",
                "update_checklist",
                "read_notes",
                "update_notes",
                "read_services",
                "control_service",
                "add_service"
            ]
        );
    }

    #[test]
    fn with_messages_off_no_message_tool_is_offered_or_mentioned() {
        let names: Vec<_> = tools(Offer::Own)
            .iter()
            .map(|t| t["name"].clone())
            .collect();
        assert_eq!(
            names,
            [
                "read_checklist",
                "update_checklist",
                "read_notes",
                "update_notes",
                "read_services",
                "control_service",
                "add_service"
            ]
        );
        let said = instructions(Offer::Own);
        assert!(said.contains("read_checklist") && !said.contains("send_to_tab"));
        let client = Client {
            name: link::name_for("nobody-listens"),
            token: "t".to_owned(),
            chat: None,
        };

        let refused = call_tool(
            Some(&client),
            Offer::Own,
            "1".to_owned(),
            "send_to_tab",
            &json!({"tab": "2", "message": "hi"}),
            || None,
            &mut Vec::new(),
        );

        let text = refused["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("off in this tab"), "{text}");
    }

    #[test]
    fn a_call_is_from_the_chat_antigravity_names_and_a_subagents_from_the_one_it_works_for() {
        let of = |meta: Value| chat_of(&json!({ "name": "read_notes", "_meta": meta }));
        let own = "antigravity.google/conversation_id";
        let root = "antigravity.google/root_conversation_id";

        assert_eq!(of(json!({ own: "a", root: "b" })).as_deref(), Some("b"));
        assert_eq!(of(json!({ own: "a" })).as_deref(), Some("a"));
        assert_eq!(of(json!({ "progressToken": 4, root: 7 })), None);
        assert_eq!(chat_of(&json!({ "name": "read_notes" })), None);
    }

    #[test]
    fn antigravity_is_offered_only_the_named_tools_and_reads_of_no_other_program() {
        let without = Offer::Antigravity { messages: false };
        let offered = tools(without);

        let names: Vec<_> = offered.iter().map(|t| t["name"].clone()).collect();
        assert_eq!(names, ANTIGRAVITY_TOOLS[4..]);
        let says = |name: &str| {
            let tool = offered.iter().find(|t| t["name"] == name).unwrap();
            tool["description"].as_str().unwrap().to_owned()
        };
        // Antigravity passes no instructions on, so the tools say it themselves.
        assert!(says(UPDATE_CHECKLIST).ends_with(CHECKLIST_USE));
        assert!(says(UPDATE_NOTES).ends_with(NOTES_USE));
        let said = format!("{offered:?} {}", instructions(without));
        assert!(!said.contains("Claude") && !said.contains("send_to_tab"));
        for name in ["send_to_tab", "list_tabs", "wait_for_tab", "read_tab", "x"] {
            let call = "1".to_owned();
            let refused = call_tool(
                None,
                without,
                call,
                name,
                &json!({}),
                || None,
                &mut Vec::new(),
            );
            let text = refused["content"][0]["text"].as_str().unwrap();
            assert!(text.starts_with("There is no tool named"), "{text}");
        }
    }

    #[test]
    fn with_messages_on_antigravity_has_their_tools_in_its_own_words() {
        let offered = tools(Offer::Antigravity { messages: true });

        let names: Vec<_> = offered.iter().map(|t| t["name"].clone()).collect();
        assert_eq!(names, ANTIGRAVITY_TOOLS);
        for (tool, (name, says)) in offered.iter().zip(GEMINI_MESSAGES) {
            assert_eq!(
                (&tool["name"], &tool["description"]),
                (&json!(name), &json!(says))
            );
        }
        let said = format!("{offered:?}");
        // Neither holds for Gemini, which has no account here.
        assert!(!said.contains("another account") && !said.contains("being answered"));
        assert!(!said.contains("comes back as a new message"));
    }

    #[test]
    fn no_tool_for_the_tabs_own_things_takes_a_tab() {
        for tool in tools(Offer::Own) {
            assert!(tool["inputSchema"]["properties"].get("tab").is_none());
            assert_eq!(tool["inputSchema"]["additionalProperties"], false);
        }
    }

    #[test]
    fn a_checklist_call_that_does_not_read_is_refused_without_its_text() {
        let client = Client {
            name: link::name_for("nobody-listens"),
            token: "t".to_owned(),
            chat: None,
        };
        let long = "FAKE-SECRET".repeat(MOST_MESSAGE);
        for args in [
            json!({"add": "FAKE-SECRET"}),
            json!({"tick": ["FAKE-SECRET"]}),
            json!({"tab": 4, "add": ["FAKE-SECRET"]}),
            json!({"add": [long]}),
        ] {
            let result = checklist(Some(&client), UPDATE_CHECKLIST, &args);

            let text = result["content"][0]["text"].as_str().unwrap();
            assert_eq!(result["isError"], true);
            assert!(text.contains("Nothing was changed") && !text.contains("FAKE"));
        }
    }

    #[test]
    fn a_service_call_that_does_not_read_is_refused_without_its_text() {
        let client = Client {
            name: link::name_for("nobody-listens"),
            token: "t".to_owned(),
            chat: None,
        };
        let long = "FAKE-SECRET".repeat(MOST_MESSAGE);
        for (name, args) in [
            (
                ADD_SERVICE,
                json!({"name": "x", "command": ["FAKE-SECRET"]}),
            ),
            (ADD_SERVICE, json!({"command": "FAKE-SECRET"})),
            (
                ADD_SERVICE,
                json!({"name": "x", "command": "FAKE-SECRET", "startWithApp": true}),
            ),
            (ADD_SERVICE, json!({"name": "x", "command": long})),
            (
                CONTROL_SERVICE,
                json!({"service": 1, "action": "remove FAKE-SECRET"}),
            ),
            (READ_SERVICES, json!({"service": "FAKE-SECRET"})),
        ] {
            let result = services(Some(&client), "r:1".to_owned(), name, &args);

            let text = result["content"][0]["text"].as_str().unwrap();
            assert_eq!(result["isError"], true);
            assert!(text.contains("Not") && !text.contains("FAKE"), "{text}");
        }
    }

    #[test]
    fn calls_cancels_and_unknown_methods_are_told_apart() {
        assert_eq!(
            step(
                &json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call",
                "params": {"name": "send_to_tab", "arguments": {"tab": "2", "message": "hi"}}}),
                Offer::Messages
            ),
            Step::Call {
                id: json!(4),
                name: "send_to_tab".to_owned(),
                args: json!({"tab": "2", "message": "hi"}),
                chat: None,
            }
        );
        assert_eq!(
            step(
                &json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 4}}),
                Offer::Messages
            ),
            Step::Cancel("4".to_owned())
        );
        assert_eq!(
            step(
                &json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
                Offer::Messages
            ),
            Step::Nothing
        );
        let Step::Reply(reply) = step(
            &json!({"jsonrpc": "2.0", "id": 9, "method": "resources/list"}),
            Offer::Messages,
        ) else {
            panic!("no reply");
        };
        assert_eq!(reply["error"]["code"], -32601);
    }

    #[test]
    fn a_tab_not_started_by_cerberus_says_messages_are_off() {
        let result = call_tool(
            None,
            Offer::Messages,
            "1".to_owned(),
            "send_to_tab",
            &json!({}),
            || None,
            &mut Vec::new(),
        );

        assert_eq!(result["isError"], true);
        assert!(
            result["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("off in this tab")
        );
    }

    #[test]
    fn a_message_over_64_kb_is_refused_before_it_is_sent() {
        let client = Client {
            name: link::name_for("nobody-listens"),
            token: "t".to_owned(),
            chat: None,
        };
        let long = "x".repeat(MOST_MESSAGE + 1);

        let result = send_to_tab(
            &client,
            "1".to_owned(),
            &json!({"tab": "2", "message": long}),
            &mut Vec::new(),
        );

        let text = result["content"][0]["text"].as_str().unwrap();
        assert!(
            text.starts_with("Not sent: the message is 65537 bytes"),
            "{text}"
        );
    }

    #[test]
    fn without_an_inbox_nothing_is_written() {
        assert_eq!(
            write_inbox(&Env::default(), Some("p"), "n", "b"),
            Written::No {
                reason: "Claude Code gave this tab no inbox".to_owned()
            }
        );
    }
}
