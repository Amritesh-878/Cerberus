use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde::de::IgnoredAny;

use crate::sessions::carry::set_aside_copies;
use crate::sessions::copies;

// A limit is the last assistant record, a few KB; tool output after it would be a new turn anyway.
const TAIL_BYTES: u64 = 64 * 1024;

/// A usage limit the chat's last turn hit; `resets_at` is in seconds since 1970, when known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limit {
    pub resets_at: Option<u64>,
}

// Only these fields are kept; serde skips the message and every other field without storing them.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    #[serde(rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    is_api_error_message: bool,
    error: Option<String>,
    quota_limits: Option<Quota>,
}

// Untagged with a catch-all, so an odd `quotaLimits` costs only the reset time, never the whole record.
#[derive(Deserialize)]
#[serde(untagged)]
enum Quota {
    Known(QuotaLimits),
    Other(IgnoredAny),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct QuotaLimits {
    #[serde(default)]
    resets_at: Option<Seconds>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Seconds {
    Number(f64),
    Other(IgnoredAny),
}

impl Quota {
    /// Rounded up, so a reset is never shown earlier than it is.
    fn resets_at(&self) -> Option<u64> {
        match self {
            Self::Known(QuotaLimits {
                resets_at: Some(Seconds::Number(at)),
            }) if at.is_finite() && *at >= 0.0 => Some(at.ceil() as u64),
            _ => None,
        }
    }
}

/// The limit the chat's last turn hit on this account; `others` are the config dirs its chat may have been copied from.
pub fn limit_in(
    transcript: &Path,
    now: u64,
    id: &str,
    others: &[PathBuf],
) -> io::Result<Option<Limit>> {
    let tail = tail(transcript)?;
    let Some((record, limit)) = last_limit(&tail, now) else {
        return Ok(None);
    };
    Ok((!hit_elsewhere(transcript, record, id, others)).then_some(limit))
}

/// Whether the limit was hit on another account, whose own copy of the chat then holds the very same record.
fn hit_elsewhere(transcript: &Path, record: &[u8], id: &str, others: &[PathBuf]) -> bool {
    let holds = |copy: &Path| {
        tail(copy).is_ok_and(|tail| tail.split(|&b| b == b'\n').any(|line| line == record))
    };
    let own = fs::canonicalize(transcript).ok();
    let copied = others
        .iter()
        .flat_map(|dir| copies(dir, id))
        // Two accounts can reach one folder, and then the "other" copy is this very file.
        .filter(|copy| fs::canonicalize(copy).ok() != own)
        .any(|copy| holds(&copy));
    // A chat back on the account it hit the limit on: the copy the move set aside there has the record too.
    copied && !set_aside_copies(transcript).iter().any(|old| holds(old))
}

fn tail(path: &Path) -> io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let start = len.saturating_sub(TAIL_BYTES);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(TAIL_BYTES).read_to_end(&mut bytes)?;
    // A cut-off first line is not a record.
    if start > 0 {
        let first_break = bytes
            .iter()
            .position(|&b| b == b'\n')
            .map_or(bytes.len(), |i| i + 1);
        bytes.drain(..first_break);
    }
    Ok(bytes)
}

/// The last answer's own line and its limit, when that answer is one still ahead.
fn last_limit(tail: &[u8], now: u64) -> Option<(&[u8], Limit)> {
    let (line, last) = tail
        .split(|&b| b == b'\n')
        .rev()
        .filter_map(|line| Some((line, serde_json::from_slice::<Record>(line).ok()?)))
        .find(|(_, record)| record.kind.as_deref() == Some("assistant"))?;
    if !last.is_api_error_message || last.error.as_deref() != Some("rate_limit") {
        return None;
    }
    let resets_at = last.quota_limits.as_ref().and_then(Quota::resets_at);
    match resets_at {
        Some(at) if at <= now => None,
        _ => Some((line, Limit { resets_at })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::testdir::TestDir;

    /// The limit alone, for the tests that are not about which record it came from.
    fn last_limit(tail: &[u8], now: u64) -> Option<Limit> {
        super::last_limit(tail, now).map(|(_, limit)| limit)
    }

    const NOW: u64 = 1_800_000_000;
    const RESETS: u64 = NOW + 3_600;
    const FAKE_SECRET: &str = "sk-fake-0000-not-a-real-key";

    fn user(text: &str) -> String {
        format!(
            r#"{{"type":"user","message":{{"role":"user","content":"{text}"}},"sessionId":"s"}}"#
        )
    }

    fn reply(text: &str) -> String {
        format!(
            r#"{{"type":"assistant","message":{{"role":"assistant","content":[{{"type":"text","text":"{text}"}}]}}}}"#
        )
    }

    fn limit_record(resets_at: Option<u64>) -> String {
        let quota = resets_at.map_or(String::new(), |at| {
            format!(
                r#""quotaLimits":{{"status":"rejected","resetsAt":{at},"rateLimitType":"five_hour"}},"#
            )
        });
        format!(
            r#"{{"type":"assistant","message":{{"model":"<synthetic>","role":"assistant","content":[{{"type":"text","text":"You've hit your session limit · resets 5:50am (Etc/Fake) {FAKE_SECRET}"}}]}},{quota}"error":"rate_limit","isApiErrorMessage":true}}"#
        )
    }

    fn lines(records: &[String]) -> Vec<u8> {
        records
            .iter()
            .map(|r| format!("{r}\n"))
            .collect::<String>()
            .into_bytes()
    }

    #[test]
    fn a_turn_that_hit_the_limit_gives_only_its_reset_time() {
        let tail = lines(&[
            user(&format!("my key is {FAKE_SECRET}")),
            limit_record(Some(RESETS)),
            r#"{"type":"system","subtype":"fake"}"#.to_owned(),
        ]);

        let found = last_limit(&tail, NOW);

        assert_eq!(
            found,
            Some(Limit {
                resets_at: Some(RESETS)
            })
        );
        // The result type holds a number and nothing else, so no transcript text can travel with it.
        assert!(!format!("{found:?}").contains("sk-fake"));
    }

    #[test]
    fn a_later_answer_clears_the_limit() {
        let tail = lines(&[limit_record(Some(RESETS)), user("again"), reply("done")]);

        assert_eq!(last_limit(&tail, NOW), None);
    }

    #[test]
    fn a_new_prompt_after_the_limit_keeps_it_until_an_answer_comes() {
        let tail = lines(&[limit_record(Some(RESETS)), user("again")]);

        assert_eq!(
            last_limit(&tail, NOW),
            Some(Limit {
                resets_at: Some(RESETS)
            })
        );
    }

    #[test]
    fn a_limit_whose_reset_has_passed_is_over() {
        let tail = lines(&[limit_record(Some(NOW - 1))]);

        assert_eq!(last_limit(&tail, NOW), None);
    }

    #[test]
    fn a_limit_without_quota_fields_has_no_reset_time() {
        let tail = lines(&[limit_record(None)]);

        assert_eq!(last_limit(&tail, NOW), Some(Limit { resets_at: None }));
    }

    #[test]
    fn other_api_errors_are_not_limits() {
        let tail = lines(&[
            r#"{"type":"assistant","error":"overloaded","isApiErrorMessage":true}"#.to_owned(),
        ]);

        assert_eq!(last_limit(&tail, NOW), None);
    }

    fn limit_with_quota(quota: &str) -> String {
        format!(
            r#"{{"type":"assistant","message":{{"content":[{{"type":"text","text":"fake limit text"}}]}},"quotaLimits":{quota},"error":"rate_limit","isApiErrorMessage":true}}"#
        )
    }

    #[test]
    fn a_fractional_reset_time_is_read_and_rounded_up() {
        let tail = lines(&[limit_with_quota(&format!(r#"{{"resetsAt":{RESETS}.25}}"#))]);

        assert_eq!(
            last_limit(&tail, NOW),
            Some(Limit {
                resets_at: Some(RESETS + 1)
            })
        );
    }

    #[test]
    fn an_odd_quota_field_still_counts_as_a_limit() {
        for quota in [
            r#"{"resetsAt":"soon"}"#,
            r#""rejected""#,
            "null",
            r#"{"resetsAt":-5}"#,
        ] {
            let tail = lines(&[reply("earlier"), limit_with_quota(quota)]);

            assert_eq!(
                last_limit(&tail, NOW),
                Some(Limit { resets_at: None }),
                "{quota}"
            );
        }
    }

    #[test]
    fn a_half_written_last_line_falls_back_to_the_record_before_it() {
        let mut tail = lines(&[limit_record(Some(RESETS))]);
        tail.extend_from_slice(br#"{"type":"assistant","message":{"content":[{"te"#);

        assert_eq!(
            last_limit(&tail, NOW),
            Some(Limit {
                resets_at: Some(RESETS)
            })
        );
    }

    #[test]
    fn broken_lines_and_an_empty_tail_find_nothing() {
        assert_eq!(last_limit(b"", NOW), None);
        assert_eq!(last_limit(b"{not json\n\n{\"type\":", NOW), None);
    }

    #[test]
    fn only_the_tail_of_a_long_transcript_is_read() {
        let dir = TestDir::new();
        let path = dir.path().join("chat.jsonl");
        let padding = reply(&"x".repeat(1_000));
        let mut records = vec![padding; 200];
        records.push(limit_record(Some(RESETS)));
        fs::write(&path, lines(&records)).unwrap();

        let read = tail(&path).unwrap();

        assert!(read.len() as u64 <= TAIL_BYTES);
        assert!(read.starts_with(b"{\"type\":\"assistant\""));
        assert_eq!(
            limit_in(&path, NOW, "chat", &[]).unwrap(),
            Some(Limit {
                resets_at: Some(RESETS)
            })
        );
    }

    const ID: &str = "0f6c3a52-7d1e-4b8a-9c2f-5e4d3b2a1f00";

    /// The chat's file on `account`, holding `records`.
    fn chat_on(dir: &TestDir, account: &str, records: &[String]) -> PathBuf {
        let project = dir.path().join(account).join("projects").join("C--work");
        fs::create_dir_all(&project).unwrap();
        let path = project.join(format!("{ID}.jsonl"));
        fs::write(&path, lines(records)).unwrap();
        path
    }

    #[test]
    fn a_limit_copied_from_another_account_is_not_this_ones() {
        let dir = TestDir::new();
        let records = [user("go"), limit_record(Some(RESETS))];
        let old = chat_on(&dir, "work", &records);
        let moved = chat_on(&dir, "personal", &records);
        let (work, personal) = (dir.path().join("work"), dir.path().join("personal"));

        assert_eq!(
            limit_in(&moved, NOW, ID, std::slice::from_ref(&work)).unwrap(),
            None
        );
        // One folder under two accounts holds one copy, so its limit is its own.
        assert!(limit_in(&old, NOW, ID, &[work]).unwrap().is_some());

        let mut later = records.to_vec();
        later.push(limit_record(Some(RESETS + 60)));
        chat_on(&dir, "personal", &later);
        assert_eq!(
            limit_in(&moved, NOW, ID, &[dir.path().join("work"), personal]).unwrap(),
            Some(Limit {
                resets_at: Some(RESETS + 60)
            }),
            "a real limit on the new account was hidden"
        );
    }

    #[test]
    fn a_chat_moved_back_to_the_account_it_hit_the_limit_on_is_limited_there() {
        let dir = TestDir::new();
        let records = [user("go"), limit_record(Some(RESETS))];
        let back = chat_on(&dir, "work", &records);
        chat_on(&dir, "personal", &records);
        fs::copy(&back, back.with_extension("jsonl.cerberus-old")).unwrap();

        assert!(
            limit_in(&back, NOW, ID, &[dir.path().join("personal")])
                .unwrap()
                .is_some()
        );
    }
}
