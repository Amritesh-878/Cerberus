//! What leaves the helper: a few named fields of Claude Code's status line and hook input, nothing else.

use serde::de::{Deserializer, IgnoredAny};
use serde::{Deserialize, Serialize};

pub use crate::live::hooks::{Subagent, Task, TaskKind, Tasks, Wrote};

/// A status line input is a few KiB; anything far larger is not one.
pub const MOST_INPUT: usize = 1024 * 1024;
/// One event line from the helper, token and fields included; the largest checked event is about 430 KiB.
pub const MOST_LINE: u64 = 512 * 1024;
const MOST_SESSION: usize = 128;
const MOST_MODEL: usize = 64;
pub(super) const MOST_TITLE: usize = 80;
// No model's window is near this; a larger count is garbage.
const MOST_CONTEXT_TOKENS: f64 = 100_000_000.0;
// Unix seconds past this are milliseconds or garbage, not a reset time.
const LATEST_RESET_S: f64 = 10_000_000_000.0;

pub const PIPE_VAR: &str = "CERBERUS_LIVE_PIPE";
pub const TOKEN_VAR: &str = "CERBERUS_LIVE_TOKEN";

/// The one line a helper writes per update; the token names its tab.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub token: String,
    pub event: Event,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Event {
    Status(Status),
    Wrote(Wrote),
    Tasks(Tasks),
    Subagent(Subagent),
    Agy(crate::live::agy::Report),
    AgyWork(crate::live::agy_work::Said),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// Milliseconds since the Unix epoch, when the helper ran.
    pub at: u64,
    pub session: Option<String>,
    /// The chat's name, given by the user or by Claude Code; `None` while it has neither.
    #[serde(default)]
    pub name: Option<String>,
    pub model: Option<String>,
    /// Share in use, 0 to 100, as Claude Code gives it: of the auto-compact window when there is one.
    pub context: Option<f64>,
    /// Tokens in the context window, from the last reply's usage; the share above may be of a smaller window.
    #[serde(default)]
    pub context_tokens: Option<u64>,
    /// Unix seconds when the chat's prompt cache expires, as Claude Code last reported it.
    #[serde(default)]
    pub cache_expires_at: Option<u64>,
    pub five_hour: Option<Window>,
    pub seven_day: Option<Window>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Window {
    /// 0 to 100.
    pub used: f64,
    /// Unix seconds.
    pub resets_at: u64,
}

// Only these names are read; serde skips every other field without keeping it.
#[derive(Deserialize)]
struct StatusIn {
    #[serde(default, deserialize_with = "text")]
    session_id: Option<String>,
    #[serde(default, deserialize_with = "text")]
    session_name: Option<String>,
    #[serde(default)]
    model: Option<ModelIn>,
    #[serde(default)]
    context_window: Option<ContextIn>,
    #[serde(default)]
    rate_limits: Option<LimitsIn>,
    #[serde(default)]
    prompt_cache: Option<CacheIn>,
}

#[derive(Deserialize)]
struct CacheIn {
    #[serde(default, deserialize_with = "number")]
    expires_at: Option<f64>,
}

#[derive(Deserialize)]
struct ModelIn {
    #[serde(default, deserialize_with = "text")]
    display_name: Option<String>,
    #[serde(default, deserialize_with = "text")]
    id: Option<String>,
}

#[derive(Deserialize)]
struct ContextIn {
    #[serde(default, deserialize_with = "number")]
    used_percentage: Option<f64>,
    #[serde(default, deserialize_with = "usage")]
    current_usage: UsageField,
}

// Absent or null is the docs' empty context; anything else that isn't an object is a bad report, not an empty one.
#[derive(Default)]
enum UsageField {
    #[default]
    Empty,
    Bad,
    Given(UsageIn),
}

// The last reply's input counts; output tokens are left out, as Claude Code leaves them out of the context.
#[derive(Deserialize)]
struct UsageIn {
    #[serde(default, deserialize_with = "count")]
    input_tokens: Option<Option<f64>>,
    #[serde(default, deserialize_with = "count")]
    cache_creation_input_tokens: Option<Option<f64>>,
    #[serde(default, deserialize_with = "count")]
    cache_read_input_tokens: Option<Option<f64>>,
}

impl UsageIn {
    /// Input, cache writes and cache reads: the whole prompt the next request sends again.
    fn tokens(&self) -> Option<u64> {
        let parts = [
            self.input_tokens,
            self.cache_creation_input_tokens,
            self.cache_read_input_tokens,
        ];
        let given: Vec<Option<f64>> = parts.into_iter().flatten().collect();
        // A part that is there but not a count spoils the sum; a part that is absent is just not reported.
        let counts: Option<Vec<f64>> = given.into_iter().collect();
        let counts = counts.filter(|c| !c.is_empty() && c.iter().all(|&n| n >= 0.0))?;
        tokens(counts.iter().sum())
    }
}

#[derive(Deserialize)]
struct LimitsIn {
    #[serde(default)]
    five_hour: Option<WindowIn>,
    #[serde(default)]
    seven_day: Option<WindowIn>,
}

#[derive(Deserialize)]
struct WindowIn {
    #[serde(default, deserialize_with = "number")]
    used_percentage: Option<f64>,
    #[serde(default, deserialize_with = "number")]
    resets_at: Option<f64>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Lenient<T> {
    Value(T),
    Other(IgnoredAny),
}

// A field of an unexpected type reads as missing instead of failing the whole update.
pub(super) fn number<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    Ok(match Lenient::<f64>::deserialize(d)? {
        Lenient::Value(n) if n.is_finite() => Some(n),
        _ => None,
    })
}

// Only an object is a usage: serde would also fill the struct from an array by position.
fn usage<'de, D: Deserializer<'de>>(d: D) -> Result<UsageField, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::Null => UsageField::Empty,
        found @ serde_json::Value::Object(_) => {
            serde_json::from_value(found).map_or(UsageField::Bad, UsageField::Given)
        }
        _ => UsageField::Bad,
    })
}

// `Some(None)` is a count that was given but isn't a finite number, kept apart from an absent one.
fn count<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Option<f64>>, D::Error> {
    Ok(Some(match Lenient::<f64>::deserialize(d)? {
        Lenient::Value(n) if n.is_finite() => Some(n),
        _ => None,
    }))
}

pub(super) fn text<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match Lenient::<String>::deserialize(d)? {
        Lenient::Value(s) => Some(s),
        Lenient::Other(_) => None,
    })
}

/// The kept fields of one status line input, or `None` when it is not one.
pub fn status_from(input: &[u8], at: u64) -> Option<Status> {
    if input.len() > MOST_INPUT {
        return None;
    }
    // Only an object is an input: serde would also fill the struct from an array by position.
    if input.trim_ascii_start().first() != Some(&b'{') {
        return None;
    }
    let parsed: StatusIn = serde_json::from_slice(input).ok()?;
    let limits = parsed.rate_limits;
    let model = parsed.model.and_then(|m| m.display_name.or(m.id));
    let context = parsed.context_window;
    let share = context
        .as_ref()
        .and_then(|c| c.used_percentage)
        .map(percent);
    // Since 2.1.336 the share is of the auto-compact window, which the input doesn't give, so the count comes from usage.
    let usage = context.map_or(UsageField::Empty, |c| c.current_usage);
    Some(Status {
        at,
        session: parsed.session_id.filter(|s| session_like(s)),
        name: parsed.session_name.as_deref().and_then(chat_name),
        model: model.as_deref().and_then(model_name),
        context: share,
        // A missing usage beside a share is the empty context after `/compact`, as the docs say to read it.
        context_tokens: match usage {
            UsageField::Given(usage) => usage.tokens(),
            UsageField::Empty => share.map(|_| 0),
            UsageField::Bad => None,
        },
        cache_expires_at: parsed
            .prompt_cache
            .and_then(|c| c.expires_at)
            .and_then(unix_seconds),
        five_hour: limits.as_ref().and_then(|l| window(l.five_hour.as_ref())),
        seven_day: limits.as_ref().and_then(|l| window(l.seven_day.as_ref())),
    })
}

impl Status {
    /// The same checks again on the app's side, since anything holding the token could send a line.
    pub fn checked(self) -> Self {
        Self {
            at: self.at,
            session: self.session.filter(|s| session_like(s)),
            name: self.name.as_deref().and_then(chat_name),
            model: self.model.as_deref().and_then(model_name),
            context: self.context.filter(|c| c.is_finite()).map(percent),
            context_tokens: self.context_tokens.and_then(|t| tokens(t as f64)),
            cache_expires_at: self.cache_expires_at.and_then(|s| unix_seconds(s as f64)),
            five_hour: self.five_hour.and_then(Window::checked),
            seven_day: self.seven_day.and_then(Window::checked),
        }
    }
}

impl Window {
    /// The same window in range, or `None` when its reset is not a time.
    pub(super) fn checked(self) -> Option<Self> {
        window(Some(&WindowIn {
            used_percentage: Some(self.used).filter(|u| u.is_finite()),
            resets_at: Some(self.resets_at as f64),
        }))
    }
}

fn window(found: Option<&WindowIn>) -> Option<Window> {
    let found = found?;
    let resets = found.resets_at?;
    if !(1.0..LATEST_RESET_S).contains(&resets) {
        return None;
    }
    Some(Window {
        used: percent(found.used_percentage?),
        // In range by the check above, so the cast neither wraps nor saturates.
        resets_at: resets as u64,
    })
}

fn unix_seconds(n: f64) -> Option<u64> {
    // In range by the check, so the cast neither wraps nor saturates.
    (1.0..LATEST_RESET_S).contains(&n).then_some(n as u64)
}

fn percent(n: f64) -> f64 {
    n.clamp(0.0, 100.0)
}

fn tokens(n: f64) -> Option<u64> {
    // In range by the check, so the cast neither wraps nor saturates.
    (0.0..=MOST_CONTEXT_TOKENS)
        .contains(&n)
        .then_some(n.round() as u64)
}

pub(super) fn session_like(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MOST_SESSION
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn chat_name(s: &str) -> Option<String> {
    short_name(s, MOST_TITLE)
}

fn model_name(s: &str) -> Option<String> {
    short_name(s, MOST_MODEL)
}

/// Text for one line of the app: no control characters, trimmed and cut to `most`.
pub(crate) fn short_name(s: &str, most: usize) -> Option<String> {
    let clean: String = s.chars().filter(|c| !c.is_control()).take(most).collect();
    let clean = clean.trim();
    (!clean.is_empty()).then(|| clean.to_owned())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    // A fake status line input shaped like the real one, with fake secrets in every dropped field.
    pub const FAKE_INPUT: &str = r#"{
        "session_id": "b1fe1f2e-f7e7-4e25-922d-0596af0123fb",
        "session_name": "Fake chat name",
        "transcript_path": "C:\\Users\\someone\\FAKE-SECRET-transcript.jsonl",
        "cwd": "C:\\FAKE-SECRET-cwd",
        "prompt_id": "FAKE-SECRET-prompt",
        "model": {"id": "claude-opus-5-5", "display_name": "Opus 5.5"},
        "workspace": {"current_dir": "C:\\FAKE-SECRET-dir", "project_dir": "C:\\FAKE-SECRET-dir", "added_dirs": []},
        "version": "2.1.319",
        "output_style": {"name": "FAKE-SECRET-style"},
        "cost": {"total_cost_usd": 1.5, "total_lines_added": 3},
        "context_window": {"total_input_tokens": 85000, "context_window_size": 1000000,
            "current_usage": {"input_tokens": 1000, "output_tokens": 500, "cache_creation_input_tokens": 4000,
                "cache_read_input_tokens": 80000}, "used_percentage": 42.5, "remaining_percentage": 57.5},
        "prompt_cache": {"last_miss_cause": "FAKE-SECRET-cause", "expires_at": 4102444000, "ttl": "1h"},
        "rate_limits": {
            "five_hour": {"used_percentage": 87.2, "resets_at": 4102444800},
            "seven_day": {"used_percentage": 41, "resets_at": 4102531200},
            "spend_limit": {"used_usd": 9.99, "period": "FAKE-SECRET-period"}
        }
    }"#;

    #[test]
    fn only_the_named_fields_are_kept() {
        let status = status_from(FAKE_INPUT.as_bytes(), 7).unwrap();

        assert_eq!(
            status,
            Status {
                at: 7,
                session: Some("b1fe1f2e-f7e7-4e25-922d-0596af0123fb".into()),
                name: Some("Fake chat name".into()),
                model: Some("Opus 5.5".into()),
                context: Some(42.5),
                context_tokens: Some(85_000),
                cache_expires_at: Some(4_102_444_000),
                five_hour: Some(Window {
                    used: 87.2,
                    resets_at: 4_102_444_800
                }),
                seven_day: Some(Window {
                    used: 41.0,
                    resets_at: 4_102_531_200
                }),
            }
        );
        let line = serde_json::to_string(&Line {
            token: "t".into(),
            event: Event::Status(status),
        })
        .unwrap();
        assert!(!line.contains("FAKE-SECRET"), "{line}");
        assert!(!line.contains("someone"), "{line}");
    }

    #[test]
    fn an_early_input_has_no_limits_and_no_context_yet() {
        let early = r#"{"session_id":"abc","model":{"id":"claude-x"},
            "context_window":{"used_percentage":null,"current_usage":null}}"#;

        let status = status_from(early.as_bytes(), 1).unwrap();

        assert_eq!(status.context, None);
        assert_eq!(status.context_tokens, None);
        assert_eq!(status.model.as_deref(), Some("claude-x"));
        assert_eq!(status.five_hour, None);
        assert_eq!(status.seven_day, None);
    }

    #[test]
    fn the_count_comes_from_usage_not_the_share_of_the_window() {
        // Seen on 2.1.337 with a 1M model: the share is of the auto-compact window, so 46% of 1M would say 460k.
        let input = r#"{"context_window":{"total_input_tokens":184400,"context_window_size":1000000,
            "current_usage":{"input_tokens":1000,"output_tokens":5,"cache_creation_input_tokens":30000,
                "cache_read_input_tokens":153400},"used_percentage":46,"remaining_percentage":54}}"#;

        let status = status_from(input.as_bytes(), 1).unwrap();

        assert_eq!(
            status.context,
            Some(46.0),
            "the share stays as Claude Code gave it"
        );
        assert_eq!(status.context_tokens, Some(184_400));
    }

    #[test]
    fn after_compact_the_count_is_zero_whether_usage_is_zeros_or_null() {
        let zeros = r#"{"context_window":{"used_percentage":0,"current_usage":{"input_tokens":0,
            "output_tokens":0,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}}}"#;
        let null = r#"{"context_window":{"used_percentage":0,"current_usage":null}}"#;

        for input in [zeros, null] {
            let status = status_from(input.as_bytes(), 1).unwrap();
            assert_eq!(status.context_tokens, Some(0), "{input}");
        }
    }

    #[test]
    fn an_absent_part_is_not_reported_and_the_rest_still_count() {
        let input = r#"{"context_window":{"current_usage":{"input_tokens":1200,"cache_read_input_tokens":240000}}}"#;

        let status = status_from(input.as_bytes(), 1).unwrap();

        assert_eq!(status.context_tokens, Some(241_200));
    }

    #[test]
    fn odd_usage_reads_as_no_count() {
        for usage in [
            r#""lots""#,
            r#"[1000]"#,
            r#"{"input_tokens":-5,"cache_read_input_tokens":200000}"#,
            r#"{"input_tokens":1000,"cache_creation_input_tokens":0,"cache_read_input_tokens":"lots"}"#,
            r#"{"input_tokens":1000,"cache_read_input_tokens":null}"#,
            r#"{"output_tokens":9}"#,
            r#"{"input_tokens":1e12}"#,
        ] {
            // The share is there, so a bad usage must not read as the empty context after `/compact`.
            let input =
                format!(r#"{{"context_window":{{"used_percentage":47,"current_usage":{usage}}}}}"#);
            let status = status_from(input.as_bytes(), 1).unwrap();
            assert_eq!(status.context_tokens, None, "{usage}");
        }
    }

    #[test]
    fn odd_values_read_as_missing_or_are_held_in_range() {
        let odd = r#"{"session_id":"../../etc","model":{"display_name":"\u001b[31mRed\u0007"},
            "context_window":{"used_percentage":"lots"},
            "rate_limits":{"five_hour":{"used_percentage":250,"resets_at":1762700400},
                           "seven_day":{"used_percentage":5,"resets_at":1762700400000}}}"#;

        let status = status_from(odd.as_bytes(), 1).unwrap();

        assert_eq!(status.session, None);
        assert_eq!(status.model.as_deref(), Some("[31mRed"));
        assert_eq!(status.context, None);
        assert_eq!(status.five_hour.map(|w| w.used), Some(100.0));
        assert_eq!(status.seven_day, None);
    }

    #[test]
    fn a_chat_name_is_one_short_line_or_nothing() {
        let long = "x".repeat(200);
        let cases = [
            (r#""Fake\r\n\u001b[31m name\u0000""#, Some("Fake[31m name")),
            (r#""  Fake name  ""#, Some("Fake name")),
            (&format!(r#""{long}""#), Some(&long[..MOST_TITLE])),
            (r#""\n\t ""#, None),
            (r#""""#, None),
            ("null", None),
            ("7", None),
            (r#"{"a":"Fake"}"#, None),
        ];
        for (given, kept) in cases {
            let input = format!(r#"{{"session_id":"abc","session_name":{given}}}"#);
            let status = status_from(input.as_bytes(), 1).unwrap();
            assert_eq!(status.name.as_deref(), kept, "{given}");
            assert_eq!(status.session.as_deref(), Some("abc"), "{given}");
        }
    }

    #[test]
    fn what_is_not_a_status_input_is_nothing() {
        assert_eq!(status_from(b"not json", 1), None);
        assert_eq!(status_from(b"[1,2]", 1), None);
        assert_eq!(status_from(br#"["abc","Fake name"]"#, 1), None);
        assert_eq!(status_from(&vec![b' '; MOST_INPUT + 1], 1), None);
    }

    #[test]
    fn the_app_checks_a_line_again() {
        let forged = Status {
            at: 1,
            session: Some("x y".into()),
            name: Some(format!("\u{1b}]0;Fake\n{}", "x".repeat(200))),
            model: Some(String::new()),
            context: Some(f64::NAN),
            context_tokens: Some(u64::MAX),
            cache_expires_at: Some(1_762_700_400_000),
            five_hour: Some(Window {
                used: -5.0,
                resets_at: 1_762_700_400,
            }),
            seven_day: Some(Window {
                used: 5.0,
                resets_at: 0,
            }),
        };

        let checked = forged.checked();

        assert_eq!(checked.session, None);
        assert_eq!(checked.name, Some(format!("]0;Fake{}", "x".repeat(73))));
        assert_eq!(checked.model, None);
        assert_eq!(checked.context, None);
        assert_eq!(checked.context_tokens, None);
        assert_eq!(checked.cache_expires_at, None);
        assert_eq!(checked.five_hour.map(|w| w.used), Some(0.0));
        assert_eq!(checked.seven_day, None);
    }
}
