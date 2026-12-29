//! One transcript read for Find a chat: its title, folder and last time, and whether a query matches.

use std::cmp::Reverse;
use std::io::{self, Read as _, Seek, SeekFrom};

use serde::Deserialize;

use crate::findchat::scan::{Lines, PIECE, Words, has};
use crate::sessions::is_project_of;

/// A line longer than this is a paste or an image, not a message worth searching, so it is skipped.
pub const MOST_LINE: usize = 4 * 1024 * 1024;
const MOST_TITLE: usize = 100;
/// Characters of text kept on each side of a match.
const SNIPPET_SIDE: usize = 40;
/// The list fields sit in the first and last records, so a listing reads this much of each end first.
const FIRST_READ: u64 = 64 * 1024;
/// A read past this ends the search for a chat's folder.
const MOST_SEARCHED: usize = 512 * 1024;
/// No more than this is held of a file's end, however long the lines there are.
const MOST_AT_END: u64 = 16 * 1024 * 1024;

/// A typed word this long, of ASCII letters and digits, also matches a word one edit away.
pub const TYPO_FROM: usize = 5;

/// The words of a search in lower case. A chat ranks by how many of them it matches.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    words: Vec<String>,
}

impl Query {
    pub fn new(text: &str) -> Self {
        Self {
            words: text.split_whitespace().map(str::to_lowercase).collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    pub fn words(&self) -> &[String] {
        &self.words
    }
}

/// Where a short string (a title, a folder's name, a snippet) holds the words, for ranking and highlighting.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Field {
    /// Every word is in it, exactly or one edit away.
    pub all: bool,
    /// How many words are in it exactly.
    pub exact: u32,
    /// Character ranges to highlight, as start and length, in order.
    pub marks: Vec<[u32; 2]>,
}

/// Each word's exact matches anywhere in `text`, and for a typo word, whole words one edit from it.
pub fn field(text: &str, query: &Query) -> Field {
    let chars: Vec<char> = text.chars().collect();
    let lower: Vec<char> = chars
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    let mut marks = Vec::new();
    let (mut all, mut exact) = (true, 0);
    for word in &query.words {
        let wanted: Vec<char> = word.chars().collect();
        let mut hit = false;
        if !wanted.is_empty() && wanted.len() <= lower.len() {
            for start in 0..=lower.len() - wanted.len() {
                if lower[start..start + wanted.len()] == wanted[..] {
                    marks.push([start, wanted.len()]);
                    hit = true;
                }
            }
        }
        if hit {
            exact += 1;
            continue;
        }
        if forgives(word) {
            for (start, run) in runs(&lower) {
                let bytes: String = run.iter().collect();
                if bytes.len().abs_diff(word.len()) <= 1
                    && one_edit(word.as_bytes(), bytes.as_bytes())
                {
                    marks.push([start, run.len()]);
                    hit = true;
                }
            }
        }
        all &= hit;
    }
    marks.sort_unstable();
    let marks = marks
        .into_iter()
        .map(|[start, len]| [to_u32(start), to_u32(len)])
        .collect();
    Field { all, exact, marks }
}

fn to_u32(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Runs of ASCII letters and digits with where each starts, the words a typo can stand for.
fn runs(chars: &[char]) -> impl Iterator<Item = (usize, &[char])> {
    let mut at = 0;
    std::iter::from_fn(move || {
        while at < chars.len() && !chars[at].is_ascii_alphanumeric() {
            at += 1;
        }
        if at >= chars.len() {
            return None;
        }
        let start = at;
        while at < chars.len() && chars[at].is_ascii_alphanumeric() {
            at += 1;
        }
        Some((start, &chars[start..at]))
    })
}

/// A word's runs of ASCII letters and digits, which JSON never escapes, for the raw file check.
pub fn plain_pieces(word: &str) -> impl Iterator<Item = &str> {
    word.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|piece| piece.len() >= 2)
}

// Words with other characters (paths, accents) stay exact, which keeps the raw file check sound.
pub fn forgives(word: &str) -> bool {
    word.len() >= TYPO_FROM && word.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// How well a chat matched: how many words it has at all, then how many of those exactly.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Rank {
    pub words: u32,
    pub exact: u32,
}

// Ordered so the better of two hits is the larger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Hit {
    Missing,
    Typo,
    Exact,
}

/// What the list shows for a chat before anything is typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Meta {
    pub title: Option<String>,
    pub folder: Option<String>,
    /// Milliseconds since the Unix epoch of the newest record that has a time.
    pub last: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Read {
    pub meta: Meta,
    /// An empty query matches every chat, any other one needs a word.
    pub matched: bool,
    pub rank: Rank,
    /// One line of message text around the best match: exact over typo, then the earlier word.
    pub snippet: Option<String>,
}

// Only these names are read. Tool input and results, thinking and everything else are skipped unkept.
#[derive(Deserialize)]
struct RecordIn {
    #[serde(default, rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    timestamp: Option<String>,
    #[serde(default, rename = "isSidechain")]
    sidechain: Option<bool>,
    #[serde(default, rename = "isMeta")]
    meta: Option<bool>,
    #[serde(default)]
    message: Option<MessageIn>,
}

#[derive(Deserialize)]
struct MessageIn {
    #[serde(default)]
    content: Option<ContentIn>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ContentIn {
    Text(String),
    Blocks(Vec<BlockIn>),
}

#[derive(Deserialize)]
struct BlockIn {
    #[serde(default, rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    text: Option<String>,
}

/// The list fields alone, from each end of the file, read further only while those ends don't hold them.
pub fn meta_of(
    file: &mut (impl io::Read + Seek),
    len: u64,
    cancelled: &dyn Fn() -> bool,
) -> io::Result<Meta> {
    file.seek(SeekFrom::Start(0))?;
    let mut lines = Lines::new(file.by_ref().take(len), MOST_LINE, cancelled);
    let mut first = First::default();
    while !first.is_complete()
        && let Some(line) = lines.next()?
    {
        first.see(line);
    }
    let mut meta = first.meta();
    // The newest record is near the end, so the end is read first.
    meta.last = from_an_end(file, len, cancelled, |bytes, _| {
        let mut lines = bytes.rsplit(|&b| b == b'\n').take_while(|_| !cancelled());
        lines.find_map(time_of)
    })?;
    if meta.last.is_none() && len > MOST_AT_END {
        meta.last = last_time(file, len, cancelled)?;
    }
    Ok(meta)
}

fn time_of(line: &[u8]) -> Option<u64> {
    record(line)?.timestamp.as_deref().and_then(epoch_ms)
}

/// The time of the last record that has one, wherever in the file that is.
fn last_time(
    file: &mut (impl io::Read + Seek),
    len: u64,
    cancelled: &dyn Fn() -> bool,
) -> io::Result<Option<u64>> {
    file.seek(SeekFrom::Start(0))?;
    let mut lines = Lines::new(file.by_ref().take(len), MOST_LINE, cancelled);
    let mut last = None;
    while let Some(line) = lines.next()? {
        if has(line, "\"timestamp\"") {
            last = time_of(line).or(last);
        }
    }
    Ok(last)
}

/// The newest folder the chat worked in whose chats are kept in `project`, since a moved chat still begins with its old one.
/// Only the end of a long chat is searched, where one that went on after a move names its folder in most records.
pub fn folder_in(
    file: &mut (impl io::Read + Seek),
    len: u64,
    project: &str,
    cancelled: &dyn Fn() -> bool,
) -> io::Result<Option<String>> {
    let found = from_an_end(file, len, cancelled, |bytes, whole| {
        let folder = bytes
            .rsplit(|&b| b == b'\n')
            .take_while(|_| !cancelled())
            .filter(|line| has(line, "\"cwd\""))
            .filter_map(|line| record(line)?.cwd)
            .find(|cwd| is_project_of(project, cwd));
        // Answered with "none" to stop the reading there.
        let enough = whole || bytes.len() >= MOST_SEARCHED;
        (folder.is_some() || enough).then_some(folder)
    })?;
    Ok(found.flatten())
}

/// Reads whole lines at the file's end, four times more each round, until `found` answers, there is no more to hold or it is cancelled.
fn from_an_end<T>(
    file: &mut (impl io::Read + Seek),
    len: u64,
    cancelled: &dyn Fn() -> bool,
    mut found: impl FnMut(&[u8], bool) -> Option<T>,
) -> io::Result<Option<T>> {
    let mut window = FIRST_READ;
    loop {
        let whole = window >= len;
        file.seek(SeekFrom::Start(len.saturating_sub(window)))?;
        let mut bytes = Vec::with_capacity(usize::try_from(window.min(len)).unwrap_or_default());
        let mut left = file.by_ref().take(window.min(len));
        loop {
            if cancelled() {
                return Ok(None);
            }
            if left.by_ref().take(PIECE as u64).read_to_end(&mut bytes)? == 0 {
                break;
            }
        }
        // A line cut off at the edge of the read is not a record.
        if !whole {
            let first_break = bytes.iter().position(|&b| b == b'\n');
            bytes.drain(..first_break.map_or(bytes.len(), |i| i + 1));
        }
        if let Some(answer) = found(&bytes, whole) {
            return Ok(Some(answer));
        }
        if whole || window >= MOST_AT_END {
            return Ok(None);
        }
        window = window.saturating_mul(4);
    }
}

/// What the first records say of a chat.
#[derive(Default)]
struct First {
    title: Option<String>,
    folder: Option<String>,
    first_user: Option<String>,
}

impl First {
    fn see(&mut self, line: &[u8]) {
        let Some(record) = record(line) else { return };
        if self.folder.is_none() {
            self.folder = record.cwd.filter(|c| !c.is_empty());
        }
        match record.kind.as_deref() {
            Some("summary") => self.title = record.summary.as_deref().and_then(one_line),
            Some("user")
                if self.first_user.is_none()
                    && record.sidechain != Some(true)
                    && record.meta != Some(true) =>
            {
                self.first_user = texts(record.message)
                    .iter()
                    .find(|t| !is_command(t))
                    .and_then(|t| one_line(t));
            }
            _ => {}
        }
    }

    fn is_complete(&self) -> bool {
        self.folder.is_some() && (self.title.is_some() || self.first_user.is_some())
    }

    fn meta(self) -> Meta {
        Meta {
            title: self.title.or(self.first_user),
            folder: self.folder,
            last: None,
        }
    }
}

/// Equal, or one insert, delete, substitution or swap of two neighbours apart.
pub fn one_edit(a: &[u8], b: &[u8]) -> bool {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    if long.len() - short.len() > 1 {
        return false;
    }
    let same = short.iter().zip(long).take_while(|(x, y)| x == y).count();
    if same == short.len() {
        return true;
    }
    if short.len() < long.len() {
        return short[same..] == long[same + 1..];
    }
    let swapped = same + 1 < short.len()
        && short[same] == long[same + 1]
        && short[same + 1] == long[same]
        && short[same + 2..] == long[same + 2..];
    swapped || short[same + 1..] == long[same + 1..]
}

/// Where in `text` a word of its own (a run of ASCII letters and digits) is one edit from `word`.
fn typo_at(text: &str, word: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if !bytes[at].is_ascii_alphanumeric() {
            at += 1;
            continue;
        }
        let end = bytes[at..]
            .iter()
            .position(|b| !b.is_ascii_alphanumeric())
            .map_or(bytes.len(), |len| at + len);
        let run = &bytes[at..end];
        if run.len().abs_diff(word.len()) <= 1
            && one_edit(word.as_bytes(), &run.to_ascii_lowercase())
        {
            return Some(at);
        }
        at = end;
    }
    None
}

fn record(line: &[u8]) -> Option<RecordIn> {
    if line.len() > MOST_LINE || line.iter().all(u8::is_ascii_whitespace) {
        return None;
    }
    serde_json::from_slice(line).ok()
}

/// Reads a transcript for `query`, asking `cancelled` between lines so a new keystroke stops it soon.
/// `folder` is the one the list shows; without it the chat's first one counts. `could` says which words the raw file could hold.
/// Only an empty query gives all of the list fields: any other parses just the lines that can matter to it, and ends early.
pub fn read(
    file: impl io::Read,
    folder: Option<&str>,
    query: &Query,
    (words, could): (&Words, &[bool]),
    cancelled: &dyn Fn() -> bool,
) -> io::Result<Option<Read>> {
    let mut meta = Meta::default();
    let mut first_user: Option<String> = None;
    let mut found = vec![Hit::Missing; query.words.len()];
    let mut snippet = None;
    let mut lines = Lines::new(file, MOST_LINE, cancelled);
    let mut lower = Vec::new();
    while let Some(line) = lines.next()? {
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        if !query.is_empty() {
            let open = |at: usize, hit: Hit| hit != Hit::Exact && could.get(at) != Some(&false);
            if !found.iter().enumerate().any(|(at, &hit)| open(at, hit)) {
                break;
            }
            // Parsing costs far more than this look, and most lines hold none of the words.
            lower.clear();
            lower.extend(line.iter().map(u8::to_ascii_lowercase));
            let matters = first_user.is_none()
                || has(line, "\"summary\"")
                || found.iter().enumerate().any(|(at, &hit)| {
                    open(at, hit) && words.could_be_on(at, &lower, hit == Hit::Missing)
                })
                || (folder.is_none() && meta.folder.is_none() && has(line, "\"cwd\""));
            if !matters {
                continue;
            }
        }
        // A line that is not a record, or is cut short, is skipped, and the rest of the chat still reads.
        let Ok(record) = serde_json::from_slice::<RecordIn>(line) else {
            continue;
        };
        if let Some(at) = record.timestamp.as_deref().and_then(epoch_ms) {
            meta.last = Some(meta.last.map_or(at, |was| was.max(at)));
        }
        if meta.folder.is_none() {
            meta.folder = record.cwd.clone().filter(|c| !c.is_empty());
        }
        match record.kind.as_deref() {
            Some("summary") => {
                if let Some(summary) = record.summary.as_deref().and_then(one_line) {
                    meta.title = Some(summary);
                }
            }
            Some(kind @ ("user" | "assistant")) => {
                if record.sidechain == Some(true) || record.meta == Some(true) {
                    continue;
                }
                for text in texts(record.message) {
                    if kind == "user" && first_user.is_none() && !is_command(&text) {
                        first_user = one_line(&text);
                    }
                    see(&text, &query.words, &mut found, Some(&mut snippet));
                }
            }
            _ => {}
        }
    }
    if cancelled() {
        return Ok(None);
    }
    if meta.title.is_none() {
        meta.title = first_user;
    }
    if let Some(folder) = folder {
        meta.folder = Some(folder.to_owned());
    }
    for field in [meta.title.clone(), meta.folder.clone()]
        .into_iter()
        .flatten()
    {
        see(&field, &query.words, &mut found, None);
    }
    let count = |least: Hit| {
        let n = found.iter().filter(|&&hit| hit >= least).count();
        u32::try_from(n).unwrap_or(u32::MAX)
    };
    let rank = Rank {
        words: count(Hit::Typo),
        exact: count(Hit::Exact),
    };
    Ok(Some(Read {
        matched: query.is_empty() || rank.words > 0,
        rank,
        snippet: snippet.map(|(_, line)| line),
        meta,
    }))
}

fn texts(message: Option<MessageIn>) -> Vec<String> {
    match message.and_then(|m| m.content) {
        Some(ContentIn::Text(text)) => vec![text],
        Some(ContentIn::Blocks(blocks)) => blocks
            .into_iter()
            .filter(|b| b.kind.as_deref() == Some("text"))
            .filter_map(|b| b.text)
            .collect(),
        None => Vec::new(),
    }
}

// Slash commands and their output arrive as user records wrapped in tags, not as words the user typed.
fn is_command(text: &str) -> bool {
    let start = text.trim_start();
    start.starts_with("<command-") || start.starts_with("<local-command")
}

/// The best snippet so far and the hit that made it: exact over typo, then the earlier word.
type Snip = Option<((Hit, Reverse<usize>), String)>;

/// Marks each word `text` holds, and gives the snippet to a better hit than it has when one is asked.
fn see(text: &str, words: &[String], found: &mut [Hit], mut snippet: Option<&mut Snip>) {
    if words.is_empty() {
        return;
    }
    let lower = text.to_lowercase();
    for (index, (word, hit)) in words.iter().zip(found.iter_mut()).enumerate() {
        if *hit == Hit::Exact {
            continue;
        }
        // Lower-casing can change byte lengths, so a match is placed by characters before it.
        let (now, before) = if let Some(at) = lower.find(word.as_str()) {
            (Hit::Exact, lower.get(..at))
        } else if *hit == Hit::Missing
            && forgives(word)
            && let Some(at) = typo_at(text, word)
        {
            (Hit::Typo, text.get(..at))
        } else {
            continue;
        };
        *hit = now;
        if let Some(best) = snippet.as_deref_mut() {
            let key = (now, Reverse(index));
            if best.as_ref().is_none_or(|(was, _)| key > *was) {
                let chars = before.map_or(0, |b| b.chars().count());
                *best = Some((key, around(text, chars)));
            }
        }
    }
}

/// About `SNIPPET_SIDE` characters each side of the one `before` characters in, on one line.
fn around(text: &str, before: usize) -> String {
    let start = before.saturating_sub(SNIPPET_SIDE);
    let mut left = text.chars().skip(start);
    let cut: String = left
        .by_ref()
        .take(before + SNIPPET_SIDE * 2 - start)
        .collect();
    let flat = cut.split_whitespace().collect::<Vec<_>>().join(" ");
    let lead = if start > 0 { "…" } else { "" };
    let tail = if left.next().is_some() { "…" } else { "" };
    format!("{lead}{flat}{tail}")
}

pub fn one_line(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    let flat = line.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = flat.chars().take(MOST_TITLE).collect();
    Some(if flat.chars().count() > MOST_TITLE {
        format!("{cut}…")
    } else {
        cut
    })
}

/// `2026-11-09T12:34:56.789Z` as milliseconds since the Unix epoch, and any other shape as `None`.
pub fn epoch_ms(stamp: &str) -> Option<u64> {
    let b = stamp.as_bytes();
    if b.len() < 20 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || !stamp.ends_with('Z') {
        return None;
    }
    let num = |from: usize, to: usize| stamp.get(from..to)?.parse::<u64>().ok();
    let (year, month, day) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    let (hour, minute, second) = (num(11, 13)?, num(14, 16)?, num(17, 19)?);
    // Before the epoch is not a real chat's time, and year 0 would underflow the calendar below.
    if year < 1970
        || !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    let millis = match stamp.get(19..stamp.len() - 1) {
        Some("") => 0,
        Some(frac) if frac.starts_with('.') && frac.len() > 1 => {
            let digits: String = frac[1..].chars().chain("000".chars()).take(3).collect();
            digits.parse::<u64>().ok()?
        }
        _ => return None,
    };
    // Howard Hinnant's days-from-civil, for the proleptic Gregorian calendar.
    let (y, m) = if month <= 2 {
        (year - 1, month + 9)
    } else {
        (year, month - 3)
    };
    let era = y / 400;
    let yoe = y - era * 400;
    let doy = (153 * m + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = (era * 146_097 + doe).checked_sub(719_468)?;
    Some(((days * 24 + hour) * 60 + minute) * 60_000 + second * 1000 + millis)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A fake chat shaped like Claude Code's records, with a fake secret in every part that is skipped.
    pub const FAKE_CHAT: &str = concat!(
        r#"{"type":"user","cwd":"C:\\code\\alpha","sessionId":"s","timestamp":"2026-11-01T10:00:00.000Z","message":{"role":"user","content":"<command-name>/clear</command-name>"}}"#,
        "\n",
        r#"{"type":"user","cwd":"C:\\code\\alpha","timestamp":"2026-11-01T10:00:01.000Z","message":{"role":"user","content":"Fix the login redirect bug\nmore detail here"}}"#,
        "\n",
        r#"{"type":"assistant","timestamp":"2026-11-01T10:00:05.000Z","message":{"role":"assistant","content":[{"type":"thinking","thinking":"FAKE-SECRET-thinking zebra"},{"type":"text","text":"I found the redirect in auth.ts and changed the callback url."},{"type":"tool_use","name":"Bash","input":{"command":"echo FAKE-SECRET-tooluse zebra"}}]}}"#,
        "\n",
        r#"{"type":"user","timestamp":"2026-11-01T10:00:06.000Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t","content":"FAKE-SECRET-toolresult sk-ant-000 zebra"}]}}"#,
        "\n",
        r#"{"type":"assistant","isSidechain":true,"timestamp":"2026-11-01T10:00:07.000Z","message":{"content":[{"type":"text","text":"FAKE-SECRET-sidechain zebra"}]}}"#,
        "\n",
        "{not json at all\n",
        r#"{"type":"assistant","timestamp":"2026-11-02T09:30:00.000Z","message":{"role":"assistant","content":[{"type":"text","text":"Done. The login page now returns to the dashboard."}]}}"#,
        "\n",
    );

    fn never() -> bool {
        false
    }

    fn read_all(chat: &str, query: &str) -> Read {
        let query = Query::new(query);
        let could = vec![true; query.words().len()];
        let words = (&Words::of(&query), &could[..]);
        read(chat.as_bytes(), None, &query, words, &never)
            .unwrap()
            .unwrap()
    }

    fn read_fake(query: &str) -> Read {
        read_all(FAKE_CHAT, query)
    }

    /// Which words of `query` the raw check says `chat` could hold.
    fn could(chat: &str, query: &str) -> Vec<bool> {
        let query = Query::new(query);
        let words = Words::of(&query);
        words
            .could_be_in(chat.as_bytes(), None, &never)
            .unwrap()
            .unwrap()
    }

    #[test]
    fn the_title_is_the_first_typed_message_and_the_folder_and_last_time_are_read() {
        let found = read_fake("");

        assert_eq!(
            found.meta.title.as_deref(),
            Some("Fix the login redirect bug")
        );
        assert_eq!(found.meta.folder.as_deref(), Some(r"C:\code\alpha"));
        assert_eq!(found.meta.last, epoch_ms("2026-11-02T09:30:00.000Z"));
        assert!(found.matched, "an empty query matches every chat");
        assert_eq!(found.snippet, None);
    }

    #[test]
    fn a_summary_record_names_the_chat() {
        let with_summary = format!(
            "{}\n{FAKE_CHAT}",
            r#"{"type":"summary","summary":"Login redirect fix","leafUuid":"x"}"#
        );

        let found = read_all(&with_summary, "");

        assert_eq!(found.meta.title.as_deref(), Some("Login redirect fix"));
    }

    #[test]
    fn words_count_in_any_message_title_or_folder_case_blind() {
        let rank = |query: &str| read_fake(query).rank;

        assert_eq!(
            rank("LOGIN dashboard"),
            Rank { words: 2, exact: 2 },
            "words from two messages"
        );
        assert_eq!(
            rank("alpha callback"),
            Rank { words: 2, exact: 2 },
            "a folder word and a message word"
        );
        assert!(!read_fake("giraffe").matched);
        assert_eq!(rank("giraffe"), Rank::default());
    }

    #[test]
    fn one_wrong_word_keeps_the_chat_with_fewer_words() {
        let found = read_fake("login giraffe dashboard");

        assert!(found.matched);
        assert_eq!(found.rank, Rank { words: 2, exact: 2 });
    }

    #[test]
    fn one_edit_is_an_insert_a_delete_a_substitution_or_a_swap() {
        let near = |a: &str, b: &str| one_edit(a.as_bytes(), b.as_bytes());

        assert!(near("ledger", "ledger"));
        assert!(
            near("ledger", "ledgers") && near("ledger", "xledger") && near("ledger", "ledgxer")
        );
        assert!(near("ledger", "ledge") && near("ledger", "edger") && near("ledger", "leger"));
        assert!(near("ledger", "ledgar") && near("ledger", "xedger") && near("ledger", "ledgex"));
        assert!(near("ledger", "eldger") && near("ledger", "ledgre") && near("ledger", "lexger"));
        assert!(!near("ledger", "ledgerss"), "two inserts");
        assert!(!near("ledger", "lxdgxr"), "two substitutions");
        assert!(!near("ledger", "edlgre"), "two swaps");
        assert!(
            !near("ledger", "lgdeer"),
            "a swap of letters that aren't neighbours"
        );
    }

    #[test]
    fn a_word_of_five_or_more_letters_also_finds_a_word_one_edit_away() {
        assert_eq!(
            read_fake("redirct").rank,
            Rank { words: 1, exact: 0 },
            "a delete"
        );
        assert!(read_fake("dashbaord").matched, "a swap");
        assert!(read_fake("callbacks").matched, "an insert");
        assert!(read_fake("lagin").matched, "a substitution at five letters");
        assert!(!read_fake("logn").matched, "four letters stay exact");
        assert!(!read_fake("atuh").matched, "four letters stay exact");
        assert!(
            !read_fake("auth.tz").matched,
            "a word with punctuation stays exact"
        );
        assert!(!read_fake("rdirct").matched, "two edits");
    }

    #[test]
    fn an_exact_match_ranks_and_shows_above_a_typo() {
        let typo = read_fake("dashbord callback");

        assert_eq!(typo.rank, Rank { words: 2, exact: 1 });
        assert!(typo.rank < read_fake("dashboard callback").rank);
        assert_eq!(
            typo.snippet.as_deref(),
            Some("…the redirect in auth.ts and changed the callback url."),
            "the exact word's line, though the typo is the first word"
        );
        assert_eq!(
            read_fake("dashbord").snippet.as_deref(),
            Some("Done. The login page now returns to the dashboard.")
        );
        assert_eq!(
            read_fake("loginn redirect").snippet.as_deref(),
            Some("Fix the login redirect bug more detail here")
        );
    }

    #[test]
    fn tool_input_and_output_thinking_and_sidechains_never_match_or_show() {
        let found = read_fake("zebra");

        assert!(!found.matched);
        let with_secret = read_fake("fake-secret");
        assert!(!with_secret.matched);
        assert!(with_secret.snippet.is_none());
    }

    #[test]
    fn the_snippet_is_one_line_around_the_first_words_match() {
        let found = read_fake("callback");

        assert_eq!(
            found.snippet.as_deref(),
            Some("…the redirect in auth.ts and changed the callback url.")
        );
        let long = format!(
            r#"{{"type":"user","message":{{"content":"{}needle{}"}}}}"#,
            "a ".repeat(60),
            " b".repeat(60)
        );
        let cut = read_all(&long, "needle").snippet.unwrap();
        assert!(
            cut.starts_with('…') && cut.ends_with('…') && cut.contains("needle"),
            "{cut}"
        );
    }

    #[test]
    fn a_huge_line_is_skipped_and_the_rest_still_reads() {
        let huge = format!(
            "{}\n{FAKE_CHAT}",
            format_args!(
                r#"{{"type":"user","message":{{"content":"{}"}}}}"#,
                "x".repeat(MOST_LINE + 1)
            )
        );

        let found = read_all(&huge, "dashboard");

        assert!(found.matched);
        assert_eq!(
            found.meta.title.as_deref(),
            Some("Fix the login redirect bug")
        );
    }

    /// Counts what is read, as a file would be.
    struct Counted<'a> {
        bytes: std::io::Cursor<&'a [u8]>,
        read: usize,
    }

    impl io::Read for Counted<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = self.bytes.read(buf)?;
            self.read += n;
            Ok(n)
        }
    }

    impl Seek for Counted<'_> {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            self.bytes.seek(to)
        }
    }

    /// The list fields and how many bytes it took to read them.
    fn meta_read(bytes: &[u8]) -> (Meta, usize) {
        let mut file = Counted {
            bytes: std::io::Cursor::new(bytes),
            read: 0,
        };
        let meta = meta_of(&mut file, u64::try_from(bytes.len()).unwrap(), &never).unwrap();
        (meta, file.read)
    }

    fn meta(bytes: &[u8]) -> Meta {
        meta_read(bytes).0
    }

    /// The fake chat with `middle` lines of tool output between its first message and its last.
    fn long_chat(first: &str, middle: usize, last: &str) -> String {
        let output = format!(
            r#"{{"type":"user","timestamp":"2026-11-01T10:00:02.000Z","message":{{"content":[{{"type":"tool_result","content":"{}"}}]}}}}"#,
            "x".repeat(10_000)
        );
        let mut chat = format!(
            r#"{{"type":"user","cwd":"C:\\code\\alpha","timestamp":"2026-11-01T10:00:01.000Z","message":{{"content":"{first}"}}}}"#
        );
        for _ in 0..middle {
            chat.push('\n');
            chat.push_str(&output);
        }
        chat.push('\n');
        chat.push_str(last);
        chat.push('\n');
        chat
    }

    #[test]
    fn listing_a_long_chat_reads_only_its_ends() {
        let last = r#"{"type":"assistant","timestamp":"2026-11-02T09:30:00.000Z","message":{"content":"Done."}}"#;
        let chat = long_chat("Fix the login redirect bug", 1_000, last);

        let (quick, read) = meta_read(chat.as_bytes());

        assert_eq!(quick.title.as_deref(), Some("Fix the login redirect bug"));
        assert_eq!(quick.folder.as_deref(), Some(r"C:\code\alpha"));
        assert_eq!(quick.last, epoch_ms("2026-11-02T09:30:00.000Z"));
        assert!(read <= 2 * 64 * 1024, "{read} of {} bytes read", chat.len());
    }

    #[test]
    fn a_first_message_or_last_record_longer_than_the_first_read_is_still_found() {
        let pasted = format!("Pasted {}", "y".repeat(200_000));
        let last = format!(
            r#"{{"type":"user","timestamp":"2026-11-02T09:30:00.000Z","message":{{"content":[{{"type":"tool_result","content":"{}"}}]}}}}"#,
            "z".repeat(300_000)
        );
        let chat = long_chat(&pasted, 100, &last);

        let quick = meta(chat.as_bytes());

        assert_eq!(
            quick.title.as_deref().map(|t| t.starts_with("Pasted yyy")),
            Some(true)
        );
        assert_eq!(quick.folder.as_deref(), Some(r"C:\code\alpha"));
        assert_eq!(quick.last, epoch_ms("2026-11-02T09:30:00.000Z"));
        assert_eq!(quick, read_all(&chat, "").meta);
    }

    #[test]
    fn a_last_time_before_a_very_long_end_without_one_is_still_found() {
        let last = r#"{"type":"assistant","message":{"content":"Done."}}"#;
        let untimed = format!(
            r#"{{"type":"assistant","message":{{"content":"{}"}}}}"#,
            "x".repeat(MOST_LINE - 100)
        );
        let end = [&untimed[..], &untimed, &untimed, &untimed, &untimed, last].join("\n");
        let chat = long_chat("Fix the login redirect bug", 3, &end);

        assert_eq!(
            meta(chat.as_bytes()).last,
            epoch_ms("2026-11-01T10:00:02.000Z")
        );
    }

    #[test]
    fn a_read_ends_once_no_word_can_match_better() {
        let last = r#"{"type":"assistant","message":{"content":"The dashboard is done."}}"#;
        let chat = long_chat("Fix the login redirect bug", 300, last);
        let read_with = |query: &str, could: &[bool]| {
            let mut file = Counted {
                bytes: std::io::Cursor::new(chat.as_bytes()),
                read: 0,
            };
            let query = Query::new(query);
            let words = Words::of(&query);
            let found = read(&mut file, None, &query, (&words, could), &never);
            (found.unwrap().unwrap().rank, file.read)
        };

        let (one, first_only) = read_with("login giraffe", &[true, false]);
        let (both, all) = read_with("login dashboard", &[true, true]);

        assert_eq!(one, Rank { words: 1, exact: 1 });
        assert!(first_only <= 64 * 1024, "{first_only} bytes read");
        assert_eq!(both, Rank { words: 2, exact: 2 });
        assert_eq!(all, chat.len());
    }

    #[test]
    fn a_letter_that_turns_plain_in_lower_case_is_still_found() {
        // The file has both words elsewhere, so it is read, and only the one message has them in its text.
        let tool = r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"istan kelvin"}]}}"#;
        let said = "{\"type\":\"assistant\",\"message\":{\"content\":\"In \u{130}stanbul at 3 \u{212a}elvin\"}}";
        let chat = long_chat("Fix the login redirect bug", 1, &format!("{tool}\n{said}"));

        assert_eq!(read_all(&chat, "kelvin").rank, Rank { words: 1, exact: 1 });
        assert_eq!(read_all(&chat, "in i").rank, Rank { words: 2, exact: 2 });
        assert_eq!(
            read_all(&chat, "\u{130}stan").rank,
            Rank { words: 1, exact: 1 }
        );
    }

    #[test]
    fn a_folder_no_record_names_is_searched_for_at_the_end_alone() {
        let last = r#"{"type":"assistant","message":{"content":"Done."}}"#;
        let chat = long_chat("Fix the login redirect bug", 1_000, last);
        let look = |project: &str, cancelled: bool| {
            let mut file = Counted {
                bytes: std::io::Cursor::new(chat.as_bytes()),
                read: 0,
            };
            let len = u64::try_from(chat.len()).unwrap();
            let found = folder_in(&mut file, len, project, &|| cancelled).unwrap();
            (found, file.read)
        };

        let (found, read) = look("C--code-beta", false);
        let (_, stopped) = look("C--code-beta", true);

        assert_eq!(found, None);
        assert!(
            read < 2 * 1024 * 1024,
            "{read} of {} bytes read",
            chat.len()
        );
        assert!(stopped <= 64 * 1024, "{stopped} bytes read once stopped");
    }

    #[test]
    fn the_quick_list_fields_match_a_full_read() {
        let quick = meta(FAKE_CHAT.as_bytes());

        assert_eq!(quick, read_fake("").meta);
        let with_summary = format!(
            "{}\n{FAKE_CHAT}",
            r#"{"type":"summary","summary":"Login redirect fix","leafUuid":"x"}"#
        );
        assert_eq!(
            meta(with_summary.as_bytes()).title.as_deref(),
            Some("Login redirect fix")
        );
    }

    #[test]
    fn a_tool_result_after_the_first_message_keeps_the_title_when_the_folder_comes_late() {
        let late_folder = concat!(
            r#"{"type":"user","message":{"content":"First words here"}}"#,
            "
",
            r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"x"}]}}"#,
            "
",
            r#"{"type":"assistant","cwd":"C:\\late","timestamp":"2026-11-01T10:00:00.000Z","message":{"content":"ok"}}"#,
        );

        let quick = meta(late_folder.as_bytes());

        assert_eq!(quick.title.as_deref(), Some("First words here"));
        assert_eq!(quick.folder.as_deref(), Some(r"C:\late"));
    }

    #[test]
    fn the_raw_check_lets_through_a_file_that_could_hold_any_word() {
        let holds = |query: &str| could(FAKE_CHAT, query).contains(&true);

        assert!(holds("LOGIN Dashboard"));
        assert!(holds("giraffe login"), "one word is enough");
        assert!(holds("dashbaord"), "a word one edit away");
        assert!(!holds("giraffe"));
        assert!(
            !holds("zzzz-nothing"),
            "every plain piece of a word is needed"
        );
        assert!(!holds("dshbaord"), "two edits away");
        assert!(holds(r"c:\code\alpha"), "a folder with backslashes");
    }

    #[test]
    fn the_all_words_check_skips_a_file_missing_any_word() {
        let holds = |query: &str| !could(FAKE_CHAT, query).contains(&false);

        assert!(holds("LOGIN Dashboard"));
        assert!(!holds("giraffe login"), "every word is needed");
        assert!(
            holds("dashbaord login"),
            "a word one edit away still counts"
        );
    }

    #[test]
    fn a_field_marks_exact_words_and_a_whole_word_one_edit_away() {
        let found = field("Fix the Login dashboard", &Query::new("login dashbaord"));
        let short = field("Fix the bug", &Query::new("fxi"));

        assert!(found.all);
        assert_eq!(found.exact, 1);
        assert_eq!(found.marks, [[8, 5], [14, 9]]);
        assert!(!short.all, "a word under five letters gets no typo");
    }

    #[test]
    fn the_raw_check_never_skips_a_file_one_edit_matches() {
        let word = "authentication";
        let mut typos = Vec::new();
        for at in 0..=word.len() {
            let (head, tail) = word.split_at(at);
            typos.push(format!("{head}x{tail}"));
            if !tail.is_empty() {
                typos.push(format!("{head}{}", &tail[1..]));
                typos.push(format!("{head}z{}", &tail[1..]));
            }
            if tail.len() >= 2 {
                let mut swapped: Vec<u8> = word.bytes().collect();
                swapped.swap(at, at + 1);
                typos.push(String::from_utf8(swapped).unwrap());
            }
        }
        // JSON puts escapes and quotes right against a word in the raw file.
        for text in [
            "Fixed the Authentication flow",
            "line one\\nauthentication",
            "say \\\"authentication\\\" twice",
            "\\u00e9authentication\\t",
        ] {
            let chat = format!(r#"{{"type":"user","message":{{"content":"{text}"}}}}"#);
            for typo in &typos {
                assert!(read_all(&chat, typo).matched, "{typo} in {text}");
                assert_eq!(could(&chat, typo), [true], "{typo} in {text}");
            }
        }
    }

    #[test]
    fn a_cancel_at_the_files_end_reads_no_larger_window() {
        // No record has a time, so an end that isn't cancelled is read four times larger each round.
        let bytes = b"{}\n".repeat(700_000);
        let len = bytes.len() as u64;
        let looks = std::cell::Cell::new(0);
        let read = |stop_after: usize| {
            looks.set(0);
            let asked = std::cell::Cell::new(0);
            let cancelled = || asked.replace(asked.get() + 1) >= stop_after;
            from_an_end(&mut io::Cursor::new(&bytes), len, &cancelled, |_, _| {
                looks.set(looks.get() + 1);
                None::<()>
            })
            .unwrap();
            looks.get()
        };

        assert!(read(usize::MAX) > 2);
        assert_eq!(read(2), 1);
        assert_eq!(read(0), 0);
    }

    #[test]
    fn a_cancel_stops_the_read() {
        let query = Query::new("login");
        let words = Words::of(&query);
        let chat = FAKE_CHAT.as_bytes();

        let raw = words.could_be_in(chat, None, &|| true).unwrap();
        let found = read(chat, None, &query, (&words, &[true]), &|| true).unwrap();

        assert_eq!(raw, None);
        assert_eq!(found, None);
    }

    #[test]
    fn times_read_as_epoch_milliseconds() {
        assert_eq!(epoch_ms("1970-01-01T00:00:00.000Z"), Some(0));
        assert_eq!(
            epoch_ms("2026-11-09T12:34:56.789Z"),
            Some(1_794_227_696_789)
        );
        assert_eq!(epoch_ms("2026-11-09T12:34:56Z"), Some(1_794_227_696_000));
        assert_eq!(epoch_ms("2026-13-09T12:34:56Z"), None);
        assert_eq!(epoch_ms("0000-01-01T00:00:00Z"), None);
        assert_eq!(epoch_ms("0000-02-29T00:00:00.5Z"), None);
        assert_eq!(epoch_ms("yesterday"), None);
    }

    #[test]
    fn plain_pieces_are_the_ones_a_raw_file_check_can_use() {
        let pieces = |word| plain_pieces(word).collect::<Vec<_>>();

        assert_eq!(pieces("login"), ["login"]);
        assert_eq!(pieces(r"c:\code"), ["code"]);
        assert_eq!(pieces("naïve"), ["na", "ve"]);
        assert_eq!(pieces("zzzz-nothing"), ["zzzz", "nothing"]);
        assert!(pieces("a").is_empty());
    }
}
