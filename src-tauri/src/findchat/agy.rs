//! Antigravity's chats for Find a chat: `agy conversations list`, read by title only and held while the dialog is open.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::agy::lists_chats;
use crate::findchat::fuzzy;
use crate::findchat::read::{Query, epoch_ms, field, one_line};
use crate::findchat::{Found, Group, IN_NAME, Place, letter_ranges};
use crate::panel::agy::ask_while;
use crate::programs::Finder;
use crate::sessions::{Cli, is_session_id};

/// The newest this many; the rest are left out.
const MOST_ROWS: usize = 5_000;
/// What `agy` prints as the title of a chat that has none.
const NO_TITLE: &str = "(untitled)";

/// One chat of the list. It is the user's own data, so it has no `Debug` that a log line could print.
pub struct AgyChat {
    id: String,
    title: Option<String>,
    /// Its local date and time read as if they were UTC: `agy` names no zone, and only the webview knows the user's.
    last: u64,
}

pub enum Listed {
    Missing,
    Failed,
    Chats(Vec<AgyChat>),
}

/// Asks `agy` for its chats until told the dialog has closed.
pub type Ask = fn(&AtomicBool) -> Listed;

/// The answer of one opening of the dialog, asked for once however many searches wait on it.
#[derive(Default)]
pub struct Listing {
    answer: OnceLock<Listed>,
    closed: AtomicBool,
}

impl Listing {
    pub fn get(&self, list: Ask) -> &Listed {
        self.answer.get_or_init(|| list(&self.closed))
    }

    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
    }

    #[cfg(test)]
    pub fn answered(&self) -> bool {
        self.answer.get().is_some()
    }
}

/// Asks `agy` for every chat it has saved, and stops it once `closed`.
pub fn list(closed: &AtomicBool) -> Listed {
    let Some(agy) = Finder::from_env().agy() else {
        return Listed::Missing;
    };
    // An `agy` from before this command could take its words for a prompt.
    if !lists_chats(&agy) {
        return Listed::Failed;
    }
    let wanted = || !closed.load(Ordering::Acquire);
    ask_while(
        &agy,
        &["conversations", "list", "--limit", "0"],
        None,
        wanted,
    )
    .ok()
    .and_then(|table| chats(&String::from_utf8_lossy(&table)))
    .map_or(Listed::Failed, Listed::Chats)
}

// Control characters, and ones that reorder or hide the text around them.
fn shows_nothing(c: char) -> bool {
    (c.is_control() && !c.is_whitespace())
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

/// The table's rows by its header's columns, or `None` for one laid out another way; size and status are never looked at.
fn chats(table: &str) -> Option<Vec<AgyChat>> {
    let mut lines = table.lines();
    let columns = lines.by_ref().find_map(|line| {
        let at = |title: &str| line.find(title);
        (at("ID") == Some(0)).then_some(())?;
        Some((at("SIZE")?, at("MODIFIED")?, at("STATUS")?, at("TITLE")?))
            .filter(|(size, time, status, title)| size < time && time < status && status < title)
    });
    let Some((size, time, status, title)) = columns else {
        return table
            .trim_start()
            .starts_with("No saved conversations")
            .then(Vec::new);
    };
    let mut rows = 0;
    let mut read = Vec::new();
    for line in lines.filter(|line| !line.trim().is_empty() && !line.starts_with("Showing ")) {
        rows += 1;
        let cell = |from: usize, to: usize| -> String {
            line.chars().skip(from).take(to - from).collect()
        };
        let id = cell(0, size).trim().to_ascii_lowercase();
        let stamp = cell(time, status).trim().replace(' ', "T");
        // A row whose id or time is neither is not laid out as the header says, so its title could be anything.
        let (true, Some(last)) = (is_session_id(&id), epoch_ms(&format!("{stamp}:00Z"))) else {
            continue;
        };
        let shown: String = cell(title, usize::MAX)
            .chars()
            .filter(|c| !shows_nothing(*c))
            .collect();
        read.push(AgyChat {
            id,
            title: one_line(&shown).filter(|t| t != NO_TITLE),
            last,
        });
    }
    read.sort_by_key(|chat| std::cmp::Reverse(chat.last));
    read.truncate(MOST_ROWS);
    // Rows with none readable is a new layout, not an empty list.
    (rows == 0 || !read.is_empty()).then_some(read)
}

struct Hit {
    group: Group,
    score: u32,
    marks: Vec<[u32; 2]>,
}

/// The title matched as a Claude chat's is: letters in order, then whole words with typos, then most of the words.
fn by_title(title: &str, query: &Query) -> Option<Hit> {
    if let Some(found) = fuzzy::all_words(query.words(), title) {
        return Some(Hit {
            group: Group::Name,
            score: found.score,
            marks: letter_ranges(&found.marks),
        });
    }
    let words = field(title, query);
    if words.all {
        return Some(Hit {
            group: Group::Text,
            score: IN_NAME + words.exact,
            marks: words.marks,
        });
    }
    let held = query
        .words()
        .iter()
        .filter(|word| field(title, &Query::new(word)).all)
        .count();
    (held > 0 && held * 2 >= query.words().len()).then(|| Hit {
        group: Group::Close,
        score: u32::try_from(held).unwrap_or(u32::MAX).saturating_mul(100) + words.exact,
        marks: words.marks,
    })
}

impl AgyChat {
    pub fn is(&self, id: &str) -> bool {
        self.id.eq_ignore_ascii_case(id)
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    /// The chat as a row of the list, if its title matches; with nothing typed every chat does.
    pub fn found(&self, query: &Query) -> Option<Found> {
        let (place, hit) = if query.is_empty() {
            let listed = Hit {
                group: Group::Text,
                score: 0,
                marks: Vec::new(),
            };
            (Place::Text, listed)
        } else {
            (Place::Title, by_title(self.title.as_deref()?, query)?)
        };
        Some(Found {
            id: self.id.clone(),
            cli: Cli::Agy,
            account: None,
            title: self
                .title
                .clone()
                .unwrap_or_else(|| "Untitled chat".to_owned()),
            folder: None,
            folder_exists: false,
            last: self.last,
            group: hit.group,
            score: hit.score,
            place,
            marks: hit.marks,
            snippet: None,
            open_in: None,
        })
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const ONE: &str = "aaaaaaaa-1111-4111-8111-111111111111";
    pub const TWO: &str = "aaaaaaaa-2222-4222-8222-222222222222";

    // Laid out as 1.6.4 prints it, with made-up chats.
    pub const TABLE: &str = "\
Saved conversations: 3 (total 2.4 MB)

ID                                    SIZE      MODIFIED          STATUS  TITLE
aaaaaaaa-1111-4111-8111-111111111111  1.9 MB    2026-12-25 18:19  idle    Fix the login  redirect
aaaaaaaa-2222-4222-8222-222222222222  512.0 KB  2026-12-24 09:05  idle    Plan the garden \u{2026}
aaaaaaaa-3333-4333-8333-333333333333  12.0 KB   2026-12-01 00:00  idle    (untitled)

Showing 3 of 3 conversations (use --limit 0 to show all).
";

    pub fn listed(table: &str) -> Listed {
        chats(table).map_or(Listed::Failed, Listed::Chats)
    }

    fn titles(table: &str) -> Option<Vec<Option<String>>> {
        Some(chats(table)?.into_iter().map(|c| c.title).collect())
    }

    fn found(query: &str) -> Vec<(String, Group)> {
        let query = Query::new(query);
        chats(TABLE)
            .unwrap()
            .iter()
            .filter_map(|c| c.found(&query))
            .map(|f| (f.title, f.group))
            .collect()
    }

    #[test]
    fn a_row_gives_its_id_title_and_time() {
        let read = chats(TABLE).unwrap();

        assert_eq!(read.len(), 3);
        assert!(read[0].is(ONE) && read[1].is(TWO));
        assert_eq!(read[0].title.as_deref(), Some("Fix the login redirect"));
        assert_eq!(read[1].title.as_deref(), Some("Plan the garden \u{2026}"));
        assert_eq!(read[2].title, None, "(untitled) is no title");
        assert_eq!(Some(read[0].last), epoch_ms("2026-12-25T18:19:00Z"));
    }

    #[test]
    fn a_list_laid_out_another_way_is_unreadable_and_not_empty() {
        assert_eq!(titles("No saved conversations found.\n"), Some(Vec::new()));
        assert_eq!(titles(""), None);
        assert_eq!(titles("Unknown command: conversations\n"), None);
        assert_eq!(titles(&TABLE.replace("MODIFIED", "CHANGED ")), None);
        assert_eq!(titles(&TABLE.replace("2026-", "26/")), None);
        let empty: String = TABLE.lines().take(3).collect::<Vec<_>>().join("\n");
        assert_eq!(titles(&empty), Some(Vec::new()));
    }

    #[test]
    fn a_row_with_no_safe_id_is_left_out() {
        let odd = TABLE.replace(ONE, "--dangerously-skip-permissions --x  ");

        assert_eq!(chats(&odd).unwrap().len(), 2);
    }

    #[test]
    fn a_very_long_list_keeps_its_newest() {
        let row = |id: usize, day: &str| {
            format!("{id:08}-1111-4111-8111-111111111111  1.0 KB    {day} 10:00  idle    chat\n")
        };
        let header: String = TABLE.lines().take(3).map(|l| format!("{l}\n")).collect();
        let old: String = (0..MOST_ROWS).map(|n| row(n, "2026-01-01")).collect();

        let read = chats(&format!("{header}{old}{}", row(99_999, "2026-12-25"))).unwrap();

        assert_eq!(read.len(), MOST_ROWS);
        assert!(read[0].is("00099999-1111-4111-8111-111111111111"));
    }

    #[test]
    fn a_title_is_cleaned_and_cut() {
        let long = format!("\u{1b}[31mred\u{202e}evil\u{7} {}", "x".repeat(500));

        let title = titles(&TABLE.replace("Plan the garden \u{2026}", &long)).unwrap()[1]
            .clone()
            .unwrap();

        assert!(!title.chars().any(|c| c.is_control() || shows_nothing(c)));
        assert!(title.chars().count() <= 101, "{}", title.chars().count());
    }

    #[test]
    fn titles_match_as_a_claude_chats_do() {
        let login = || "Fix the login redirect".to_owned();

        assert_eq!(found("fxlog"), [(login(), Group::Name)]);
        assert_eq!(found("redirecct"), [(login(), Group::Text)]);
        assert_eq!(found("login zebra"), [(login(), Group::Close)]);
        assert_eq!(found("zebra"), []);
        assert_eq!(
            found("untitled"),
            [],
            "a chat with no title has none to match"
        );
        assert_eq!(found("").len(), 3);
    }
}
