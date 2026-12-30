//! Antigravity CLI's status line: the settings it is started with, and the few named fields kept from its input.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::live::agy_work::Said;
use crate::live::event::{
    MOST_INPUT, MOST_TITLE, Status, Window, number, session_like, short_name, text,
};
use crate::live::settings::posix_quote;

/// The helper's mode for Antigravity's status line.
pub const MODE: &str = "agy";
const MOST_MODE: usize = 24;

/// What an `agy` is doing, from the words it uses; any other word says nothing new.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AgentState {
    Starting,
    Idle,
    Working,
    /// A tool call waits for the user's yes or no, or a question for an answer.
    Asking,
}

/// What an `agy` said about its chat and its limits; the account's email and plan are never read.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// Milliseconds since the Unix epoch, when the helper ran.
    pub at: u64,
    /// Empty until a chat is open, which for a new one is its first message.
    pub chat: Option<String>,
    pub title: Option<String>,
    pub state: Option<AgentState>,
    /// Commands still running in the background, which may be a build that wakes the chat or a server that never ends.
    #[serde(default)]
    pub commands: u32,
    /// Subagents that run or wait for the user.
    #[serde(default)]
    pub subagents: u32,
    pub model: Option<String>,
    /// Share of the context in use, 0 to 100; `None` while the chat has had no reply.
    pub context: Option<f64>,
    pub five_hour: Option<Window>,
    pub weekly: Option<Window>,
}

/// One thing heard from an `agy`.
pub enum Word<'a> {
    Line(&'a Report),
    Hook(&'a Said),
}

/// A chat's context only falls by itself when it is compacted, and then by far more than this share.
const COMPACTED: f64 = 10.0;

/// How full a tab's chat was last, since `agy` never says that it compacted one.
#[derive(Default)]
pub struct Fill(Option<(String, f64)>);

impl Fill {
    /// Whether the chat was compacted since its last line.
    pub fn compacted(&mut self, report: &Report) -> bool {
        let (Some(chat), Some(used)) = (&report.chat, report.context) else {
            return false;
        };
        let before = self.0.replace((chat.clone(), used));
        before.is_some_and(|(of, before)| of == *chat && before - used >= COMPACTED)
    }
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
    tool_confirmation_pending: Value,
    #[serde(default)]
    subagents: Value,
    #[serde(default)]
    task_count: Value,
    #[serde(default, deserialize_with = "text")]
    cycle_mode: Option<String>,
    #[serde(default)]
    model: Value,
    #[serde(default)]
    context_window: Value,
    #[serde(default)]
    quota: Value,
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
    /// `null` until the chat's first reply, when a use of 0 says nothing.
    #[serde(default = "given")]
    current_usage: Value,
}

fn given() -> Value {
    Value::Bool(true)
}

#[derive(Deserialize)]
struct Bucket {
    #[serde(default, deserialize_with = "number")]
    remaining_fraction: Option<f64>,
    #[serde(default, deserialize_with = "text")]
    reset_time: Option<String>,
}

/// The kept fields and the line to print, or `None` for what is not Antigravity's input.
pub fn read(input: &[u8], at: u64) -> Option<(Report, String)> {
    if input.len() > MOST_INPUT {
        return None;
    }
    let input: Input = serde_json::from_slice(input).ok()?;
    let state = doing(&input);
    let commands = input.task_count.as_u64().unwrap_or(0);
    let busy = subagents(&input, "running") + subagents(&input, "waiting");
    let model = serde_json::from_value::<Model>(input.model)
        .ok()
        .and_then(|m| m.display_name);
    let context = serde_json::from_value::<Context>(input.context_window)
        .ok()
        .filter(|c| !c.current_usage.is_null())
        .and_then(|c| c.used_percentage);
    let report = Report {
        at,
        chat: input.conversation_id,
        title: input.conversation_title,
        state,
        commands: u32::try_from(commands).unwrap_or(u32::MAX),
        subagents: u32::try_from(busy).unwrap_or(u32::MAX),
        model,
        context,
        five_hour: window(&input.quota, "gemini-5h"),
        weekly: window(&input.quota, "gemini-weekly"),
    }
    .checked();
    let line = plain_line(&report, input.cycle_mode.as_deref());
    Some((report, line))
}

fn doing(input: &Input) -> Option<AgentState> {
    // Beside any word, as a subagent can ask while its parent is idle.
    if input.tool_confirmation_pending == Value::Bool(true) {
        return Some(AgentState::Asking);
    }
    let state = input.agent_state.as_deref().and_then(state_of)?;
    if state != AgentState::Idle {
        return Some(state);
    }
    let any = |status| subagents(input, status) > 0;
    // The parent's turn ends while its subagents work on, and their reports wake it again.
    Some(if any("waiting") {
        AgentState::Asking
    } else if any("running") {
        AgentState::Working
    } else {
        AgentState::Idle
    })
}

fn subagents(input: &Input, status: &str) -> usize {
    let all = input.subagents.as_array();
    all.map_or(0, |all| {
        all.iter().filter(|s| s["status"] == status).count()
    })
}

fn state_of(word: &str) -> Option<AgentState> {
    match word {
        "authenticating" | "initializing" => Some(AgentState::Starting),
        // `reviewing` is a finished turn with a plan or file still unread, and it stays after later turns too.
        "idle" | "reviewing" => Some(AgentState::Idle),
        "working" => Some(AgentState::Working),
        // Only a call that waits on the user says this; one that just runs is `working`.
        "tool_use" => Some(AgentState::Asking),
        _ => None,
    }
}

/// One limit's use and reset; a window nothing has been used in has no reset time, and so no reading.
fn window(quota: &Value, bucket: &str) -> Option<Window> {
    let bucket = Bucket::deserialize(quota.get(bucket)?).ok()?;
    let left = bucket.remaining_fraction?.clamp(0.0, 1.0);
    Some(Window {
        used: (1.0 - left) * 100.0,
        resets_at: utc_seconds(&bucket.reset_time?)?,
    })
}

/// `2026-12-23T16:24:11Z`, with or without a fraction, in Unix seconds; the steady field, unlike the seconds left.
fn utc_seconds(time: &str) -> Option<u64> {
    let (date, clock) = time.strip_suffix('Z')?.split_once('T')?;
    let clock = clock.split_once('.').map_or(clock, |(whole, _)| whole);
    let numbers = |text: &str, by: char| -> Option<[u64; 3]> {
        let all: Vec<u64> = text
            .split(by)
            .map(|n| n.parse().ok())
            .collect::<Option<_>>()?;
        all.try_into().ok()
    };
    let [year, month, day] = numbers(date, '-')?;
    let [hour, minute, second] = numbers(clock, ':')?;
    let in_range = (1970..=9999).contains(&year)
        && (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && hour < 24
        && minute < 60
        && second <= 60;
    if !in_range {
        return None;
    }
    // Years run from March, so a leap day is a year's last.
    let year = if month <= 2 { year - 1 } else { year };
    let from_march = (month + 9) % 12;
    let days =
        365 * year + year / 4 - year / 100 + year / 400 + (153 * from_march + 2) / 5 + day - 1;
    // Days from 0000-03-01 to 1970-01-01.
    let since_1970 = days.checked_sub(719_468)?;
    Some(since_1970 * 86_400 + hour * 3_600 + minute * 60 + second)
}

/// Cerberus's line hides Antigravity's own footer, so it says what that would: whether commands run unasked comes first.
fn plain_line(report: &Report, mode: Option<&str>) -> String {
    // The mode that asks first sends none, and so does auto for its first seconds, so a missing one is never named.
    let mode = Some(mode.and_then(|m| short_name(m, MOST_MODE)).map_or_else(
        || "shift+tab to change mode".to_owned(),
        |m| format!("{m} mode (shift+tab to cycle)"),
    ));
    let used = report.context.map(|used| format!("{used:.0}% context"));
    [mode, report.model.clone(), used]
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
            model: self.model.and_then(|m| short_name(&m, MOST_TITLE)),
            context: self
                .context
                .filter(|c| c.is_finite())
                .map(|c| c.clamp(0.0, 100.0)),
            five_hour: self.five_hour.and_then(Window::checked),
            weekly: self.weekly.and_then(Window::checked),
            ..self
        }
    }

    /// Its limits in the shape the meters read.
    pub fn limits(&self) -> Status {
        Status {
            at: self.at,
            session: None,
            name: None,
            model: None,
            context: None,
            context_tokens: None,
            cache_expires_at: None,
            five_hour: self.five_hour,
            seven_day: self.weekly,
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
    fn a_chat_that_is_suddenly_emptier_was_compacted_and_another_chat_was_not() {
        let mut fill = Fill::default();
        let mut seen = |chat: &str, context: Option<f64>| {
            fill.compacted(&Report {
                chat: Some(chat.to_owned()),
                context,
                ..Report::default()
            })
        };

        assert!(!seen("a", Some(60.0)));
        assert!(!seen("a", Some(95.0)));
        assert!(!seen("a", None), "no reading says nothing");
        assert!(!seen("a", Some(93.0)), "a count that is a little off");
        assert!(seen("a", Some(12.0)));
        assert!(!seen("a", Some(12.0)), "once");
        assert!(!seen("a", Some(80.0)));
        assert!(!seen("b", Some(3.0)), "after /clear");
    }

    #[test]
    fn a_real_chats_lines_give_its_id_title_and_state_and_never_the_account() {
        let read: Vec<_> = REPLAY
            .lines()
            .map(|line| read(line.as_bytes(), 1).unwrap())
            .collect();

        let seen: Vec<_> = read
            .iter()
            .map(|(r, _)| (r.chat.as_deref(), r.title.as_deref(), r.state))
            .collect();
        let first = Some("11111111-1111-4111-8111-111111111111");
        let second = Some("22222222-2222-4222-8222-222222222222");
        assert_eq!(
            seen,
            [
                (None, None, Some(AgentState::Starting)),
                (None, None, Some(AgentState::Idle)),
                (first, None, Some(AgentState::Working)),
                (first, Some("A fake title"), Some(AgentState::Working)),
                (first, Some("A fake title"), Some(AgentState::Idle)),
                (second, None, Some(AgentState::Idle)),
            ]
        );
        let context: Vec<_> = read.iter().map(|(r, _)| r.context).collect();
        assert_eq!(
            context,
            [None, None, None, None, Some(4.494_140_625), None],
            "empty until the chat's first reply, and again after `/clear`"
        );
        let limit = Some(Window {
            used: 50.0,
            resets_at: 4_102_444_800,
        });
        assert_eq!((read[4].0.five_hour, read[4].0.weekly), (limit, limit));
        assert_eq!(
            read[1].1, "shift+tab to change mode · Gemini 4 Neon (High)",
            "this chat was in auto mode, which is not known yet"
        );
        assert_eq!(
            read[4].1,
            "auto mode (shift+tab to cycle) · Gemini Neon (High) · 4% context"
        );
        let sent = serde_json::to_string(&read.iter().map(|(r, _)| r).collect::<Vec<_>>()).unwrap();
        assert!(!sent.contains("FAKE-SECRET"), "{sent}");
    }

    #[test]
    fn a_missing_or_odd_field_only_empties_itself() {
        let odd = r#"{"conversation_id":7,"conversation_title":["x"],"agent_state":"idle",
            "tool_confirmation_pending":"yes","model":"Gemini","context_window":{"used_percentage":"lots"},
            "quota":{"gemini-5h":[1],"gemini-weekly":{"remaining_fraction":0.5,"reset_time":"soon"}}}"#;

        let (report, line) = read(odd.as_bytes(), 3).unwrap();

        assert_eq!(
            report,
            Report {
                at: 3,
                state: Some(AgentState::Idle),
                ..Report::default()
            }
        );
        assert_eq!(line, "shift+tab to change mode");
        assert!(read(b"{}", 1).is_some());
        assert_eq!(read(b"not json", 1), None);
        assert_eq!(read(&vec![b' '; MOST_INPUT + 1], 1), None);
    }

    #[test]
    fn the_line_shows_the_mode_first_and_an_unknown_one_as_it_is_but_clean_and_short() {
        let line = |fields: &str| read(format!("{{{fields}}}").as_bytes(), 1).unwrap().1;

        for mode in ["auto", "plan", "accept-edits"] {
            assert_eq!(
                line(&format!(r#""agent_state":"idle","cycle_mode":"{mode}""#)),
                format!("{mode} mode (shift+tab to cycle)")
            );
        }
        assert_eq!(
            line(r#""agent_state":"idle","cycle_mode":"\u001b[31mnew-and-much-too-long-a-word""#),
            "[31mnew-and-much-too-lon mode (shift+tab to cycle)"
        );
        assert_eq!(
            line(r#""agent_state":"idle""#),
            "shift+tab to change mode",
            "never named, as auto mode's first lines have none either"
        );
    }

    #[test]
    fn an_idle_parent_works_while_a_subagent_does_and_asks_when_one_waits() {
        let with = |word: &str, subs: &str| {
            state(&format!(r#""agent_state":"{word}","subagents":{subs}"#))
        };
        let both = r#"[{"status":"completed"},{"status":"running"}]"#;

        assert_eq!(with("idle", both), Some(AgentState::Working));
        assert_eq!(with("reviewing", both), Some(AgentState::Working));
        assert_eq!(
            with("idle", r#"[{"status":"running"},{"status":"waiting"}]"#),
            Some(AgentState::Asking)
        );
        for over in [
            r#"[{"status":"completed"}]"#,
            "[]",
            "7",
            r#"[1,{"status":2}]"#,
        ] {
            assert_eq!(with("idle", over), Some(AgentState::Idle), "{over}");
        }
    }

    fn state(fields: &str) -> Option<AgentState> {
        read(format!("{{{fields}}}").as_bytes(), 1).unwrap().0.state
    }

    #[test]
    fn approvals_and_questions_wait_a_review_has_finished_and_an_unknown_word_says_nothing() {
        let asking = r#""agent_state":"tool_use","tool_confirmation_pending":true"#;
        assert_eq!(state(asking), Some(AgentState::Asking));
        assert_eq!(
            state(r#""agent_state":"tool_use""#),
            Some(AgentState::Asking),
            "a question has no pending flag"
        );
        assert_eq!(
            state(r#""agent_state":"working","tool_confirmation_pending":true"#),
            Some(AgentState::Asking),
            "a subagent's approval"
        );
        assert_eq!(
            state(r#""agent_state":"reviewing""#),
            Some(AgentState::Idle)
        );
        assert_eq!(state(r#""agent_state":"dreaming""#), None);
        assert_eq!(state(""), None);
    }

    #[test]
    fn a_limit_reads_its_use_and_reset_and_one_with_no_reset_is_no_reading() {
        let quota = json!({
            "used": {"remaining_fraction": 0.25, "reset_time": "2026-12-23T16:24:11.5Z"},
            "fresh": {"remaining_fraction": 1},
            "bare": {"reset_time": "2026-12-23T16:24:11Z"},
        });

        let used = window(&quota, "used").unwrap();
        assert_eq!((used.used, used.resets_at), (75.0, 1_798_043_051));
        assert_eq!(window(&quota, "fresh"), None);
        assert_eq!(window(&quota, "bare"), None);
        assert_eq!(window(&quota, "renamed"), None);
    }

    #[test]
    fn times_are_read_over_leap_days_and_odd_ones_are_not() {
        assert_eq!(utc_seconds("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(utc_seconds("2028-02-29T12:00:00Z"), Some(1_835_438_400));
        assert_eq!(utc_seconds("2100-01-01T00:00:00Z"), Some(4_102_444_800));
        for odd in [
            "",
            "2026-12-23",
            "2026-13-01T00:00:00Z",
            "2026-12-23T16:24:11+05:30",
        ] {
            assert_eq!(utc_seconds(odd), None, "{odd}");
        }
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
