//! Find a chat: every account's transcripts searched in memory, newest first, one search at a time.

mod agy;
pub mod app;
mod fuzzy;
pub mod read;
mod scan;

use std::cmp::Ordering as Order;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

use serde::Serialize;

use crate::accounts::AccountId;
use crate::findchat::agy::{Listed, Listing};
use crate::findchat::read::{Meta, Query, Read, field, folder_in, meta_of, read};
use crate::findchat::scan::Words;
use crate::saved::TabId;
use crate::sessions::{Cli, copy_order, is_project_of};

/// Results go out in batches this big, or sooner when this long has passed.
const BATCH: usize = 25;
const BATCH_WAIT: Duration = Duration::from_millis(80);

/// An account folder to search, and the account its chats resume on.
#[derive(Debug, Clone)]
pub struct Source {
    pub account: Option<AccountId>,
    pub config_dir: PathBuf,
}

/// Where to look for chats: each account's folder, and the folders tabs and projects use now.
#[derive(Debug, Clone, Default)]
pub struct Places {
    pub sources: Vec<Source>,
    /// Name the folder of a chat that was moved into one and not written in since.
    pub folders: Vec<String>,
}

/// One chat in the list. Its text is the transcript's own and goes nowhere but the dialog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub id: String,
    pub cli: Cli,
    pub account: Option<AccountId>,
    pub title: String,
    pub folder: Option<String>,
    /// The recorded folder is still there, so the chat can resume in it.
    pub folder_exists: bool,
    pub last: u64,
    /// Which list it is in: its name matched, its text holds every word, or the fallback.
    pub group: Group,
    /// Higher is better within its group.
    pub score: u32,
    /// What matched: the title, the folder's name, or the snippet of message text.
    pub place: Place,
    /// Character ranges of `place` to highlight, as start and length.
    pub marks: Vec<[u32; 2]>,
    pub snippet: Option<String>,
    /// A tab that already has this chat.
    pub open_in: Option<TabId>,
}

/// The lists, best first: a fuzzy name match, then all words in its text, then "Close matches".
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Group {
    Name,
    Text,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Place {
    Title,
    Folder,
    Text,
}

impl Found {
    /// The list's order, which the dialog keeps as batches merge: group, then score, then newest.
    pub fn order(&self, other: &Self) -> Order {
        (self.group, other.score, other.last).cmp(&(other.group, self.score, self.last))
    }
}

/// What a chat's check found, before it is given its id and account.
struct Matched {
    meta: Meta,
    group: Group,
    score: u32,
    place: Place,
    marks: Vec<[u32; 2]>,
    snippet: Option<String>,
}

/// What one look at a chat gave.
enum Checked {
    /// It is in the main lists.
    Hit(Matched),
    /// It is a close match, which shows only when the main lists stay empty.
    Close(Matched),
    /// Not all words could be in it, but these could, enough of them for a close match.
    Could(Meta, Vec<bool>),
    Nothing,
}

/// What a search asks of each file.
struct Asked<'a> {
    search: u64,
    cancelled: &'a dyn Fn() -> bool,
    folders: &'a [String],
    query: &'a Query,
    words: Words<'a>,
}

/// Whether so many of a search's words make a close match: at least half of them.
fn is_most(words: usize, all: usize) -> bool {
    words * 2 >= all
}

// A title or folder holding every word ranks above a chat whose words are only in its messages.
const IN_NAME: u32 = 1000;

/// The last part of a folder's path, as the list shows it.
fn folder_name(folder: &str) -> Option<&str> {
    folder.split(['/', '\\']).rfind(|part| !part.is_empty())
}

/// Each matched letter as a range, neighbours joined, for highlighting.
fn letter_ranges(marks: &[u32]) -> Vec<[u32; 2]> {
    let mut ranges: Vec<[u32; 2]> = Vec::new();
    for &at in marks {
        match ranges.last_mut() {
            Some([start, len]) if *start + *len == at => *len += 1,
            _ => ranges.push([at, 1]),
        }
    }
    ranges
}

/// The title or the folder's name with every word's letters in order, whichever scores higher.
fn by_name(meta: &Meta, query: &Query) -> Option<Matched> {
    let title = meta
        .title
        .as_deref()
        .and_then(|t| fuzzy::all_words(query.words(), t))
        .map(|f| (f, Place::Title));
    let folder = meta
        .folder
        .as_deref()
        .and_then(folder_name)
        .and_then(|f| fuzzy::all_words(query.words(), f))
        .map(|f| (f, Place::Folder));
    let (best, place) = match (title, folder) {
        (Some(t), Some(f)) => {
            if f.0.score > t.0.score {
                f
            } else {
                t
            }
        }
        (t, f) => t.or(f)?,
    };
    Some(Matched {
        meta: meta.clone(),
        group: Group::Name,
        score: best.score,
        place,
        marks: letter_ranges(&best.marks),
        snippet: None,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Batch {
    Found {
        search: u64,
        chats: Vec<Found>,
    },
    Done {
        search: u64,
        searched: usize,
    },
    /// Antigravity's titles were looked through too, or could not be listed.
    Antigravity {
        search: u64,
        searched: usize,
        state: Titles,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Titles {
    Listed,
    Failed,
    /// Antigravity CLI is not installed.
    Missing,
}

impl Batch {
    /// A batch already in the list's order, so the dialog's merge only interleaves it.
    fn found(search: u64, mut chats: Vec<Found>) -> Self {
        chats.sort_by(Found::order);
        Self::Found { search, chats }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    modified: u64,
    len: u64,
}

/// Lives while the dialog is open, and `close` drops everything it learned.
#[derive(Clone)]
pub struct ChatFinder {
    current: Arc<AtomicU64>,
    cache: Arc<Mutex<HashMap<PathBuf, (Stamp, Meta)>>>,
    /// Antigravity's chats for this opening of the dialog.
    listing: Arc<Mutex<Option<Arc<Listing>>>>,
    /// Held by the search that works, so the ones typed meanwhile never add up in memory or on the disk.
    working: Arc<Mutex<()>>,
    list_agy: agy::Ask,
    is_folder: fn(&Path) -> bool,
    wait: Duration,
}

impl Default for ChatFinder {
    fn default() -> Self {
        Self::with_wait(BATCH_WAIT)
    }
}

impl ChatFinder {
    fn with_wait(wait: Duration) -> Self {
        Self {
            current: Arc::default(),
            cache: Arc::default(),
            listing: Arc::default(),
            working: Arc::default(),
            list_agy: agy::list,
            is_folder: Path::is_dir,
            wait,
        }
    }

    fn cache(&self) -> MutexGuard<'_, HashMap<PathBuf, (Stamp, Meta)>> {
        self.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts a search on its own thread and returns its number, and any earlier search stops.
    pub fn search(
        &self,
        places: Places,
        text: &str,
        open: impl Fn() -> HashMap<String, TabId> + Send + Sync + 'static,
        send: impl Fn(Batch) + Send + Sync + 'static,
    ) -> u64 {
        let search = self.current.fetch_add(1, Ordering::AcqRel) + 1;
        let finder = self.clone();
        // A pasted id, alone or in `claude --resume <id>`, finds that chat on whichever account has it.
        let wanted = session_id_in(text);
        let query = Query::new(if wanted.is_some() { "" } else { text });
        let send = Arc::new(send);
        let sender = Arc::clone(&send);
        let started = thread::Builder::new().spawn(move || {
            finder.run(
                search,
                &places,
                (&query, wanted.as_deref()),
                &open,
                &*sender,
            );
        });
        if started.is_err() {
            send(Batch::Done {
                search,
                searched: 0,
            });
        }
        search
    }

    /// The dialog closed: the running search stops and nothing read stays in memory.
    pub fn close(&self) {
        // Held from before the number moves on, so the next opening never finds this one's answer.
        let mut listing = self.listing();
        self.current.fetch_add(1, Ordering::AcqRel);
        // An `agy` still listing is stopped, so its titles never come.
        if let Some(listing) = listing.take() {
            listing.close();
        }
        drop(listing);
        self.cache().clear();
    }

    fn listing(&self) -> MutexGuard<'_, Option<Arc<Listing>>> {
        self.listing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Adds Antigravity's chats to search number `search` by title, on a thread of its own so Claude's results never wait.
    pub fn titles(
        &self,
        search: u64,
        text: &str,
        open: impl Fn() -> HashMap<String, TabId> + Send + Sync + 'static,
        send: impl Fn(Batch) + Send + Sync + 'static,
    ) {
        let finder = self.clone();
        let text = text.to_owned();
        let send = Arc::new(send);
        let sender = Arc::clone(&send);
        let started =
            thread::Builder::new().spawn(move || finder.run_titles(search, &text, &open, &*sender));
        if started.is_err() {
            send(Batch::Antigravity {
                search,
                searched: 0,
                state: Titles::Failed,
            });
        }
    }

    fn run_titles(
        &self,
        search: u64,
        text: &str,
        open: &dyn Fn() -> HashMap<String, TabId>,
        send: &dyn Fn(Batch),
    ) {
        let cancelled = || self.current.load(Ordering::Acquire) != search;
        let listing = {
            let mut listing = self.listing();
            // Under the lock `close` clears with, so a search it stopped never asks again.
            if cancelled() {
                return;
            }
            Arc::clone(listing.get_or_insert_default())
        };
        let listed = listing.get(self.list_agy);
        if cancelled() {
            return;
        }
        let (state, all) = match listed {
            Listed::Chats(chats) => (Titles::Listed, chats.as_slice()),
            Listed::Failed => (Titles::Failed, &[][..]),
            Listed::Missing => (Titles::Missing, &[][..]),
        };
        let wanted = session_id_in(text);
        let query = Query::new(if wanted.is_some() { "" } else { text });
        let looked: Vec<_> = all
            .iter()
            .filter(|chat| wanted.as_deref().is_none_or(|id| chat.is(id)))
            .collect();
        // Read only now, as `agy` can take seconds to answer and a tab may have moved on since.
        let open = open();
        let found: Vec<Found> = looked
            .iter()
            .filter_map(|chat| {
                let mut found = chat.found(&query)?;
                found.open_in = open.get(chat.id()).copied();
                Some(found)
            })
            .collect();
        if !found.is_empty() {
            send(Batch::found(search, found));
        }
        send(Batch::Antigravity {
            search,
            searched: looked.len(),
            state,
        });
    }

    fn run(
        &self,
        search: u64,
        places: &Places,
        (query, wanted): (&Query, Option<&str>),
        open: &dyn Fn() -> HashMap<String, TabId>,
        send: &dyn Fn(Batch),
    ) {
        let cancelled = || self.current.load(Ordering::Acquire) != search;
        let turn = take_turn(&self.working);
        // A newer search may have come while this one waited.
        if cancelled() {
            return;
        }
        let mut files = newest_copies(list(&places.sources, &cancelled));
        if cancelled() {
            return;
        }
        if let Some(wanted) = wanted {
            files.retain(|(path, _, _)| {
                path.file_stem()
                    .and_then(|s| s.to_str())
                    .is_some_and(|id| id.eq_ignore_ascii_case(wanted))
            });
        }
        // Newest first, so the chats most likely wanted show before the rest are read.
        files.sort_by_key(|f| std::cmp::Reverse(f.2.modified));
        let asked = Asked {
            search,
            cancelled: &cancelled,
            folders: &places.folders,
            query,
            words: Words::of(query),
        };
        let mut out = Outbox {
            search,
            cancelled: &cancelled,
            wait: self.wait,
            open,
            send,
            batch: Vec::new(),
            sent: Instant::now(),
            is_folder: self.is_folder,
            folders: HashMap::new(),
            working: &self.working,
            turn: Some(turn),
        };
        let mut found_any = false;
        let mut later = Vec::new();
        for file in &files {
            if cancelled() {
                return;
            }
            out.send_if_due();
            match self.check(&asked, &file.0, file.2) {
                Checked::Hit(hit) => {
                    found_any = true;
                    later.clear();
                    out.put(file, hit);
                }
                Checked::Nothing => {}
                close => {
                    if !found_any {
                        later.push((file, close));
                    }
                }
            }
        }
        // "Close matches" come only when nothing holds every word, so they never mix into the main list.
        for (file, close) in later {
            if cancelled() {
                return;
            }
            out.send_if_due();
            let hit = match close {
                Checked::Could(meta, could) => close_in(&asked, &file.0, meta, &could),
                Checked::Hit(hit) | Checked::Close(hit) => Some(hit),
                Checked::Nothing => None,
            };
            if let Some(hit) = hit {
                out.put(file, hit);
            }
        }
        if cancelled() {
            return;
        }
        out.send_all();
        send(Batch::Done {
            search,
            searched: files.len(),
        });
    }

    /// Where and how well the chat matches; a file that can't be read is skipped.
    fn check(&self, asked: &Asked, path: &Path, stamp: Stamp) -> Checked {
        let query = asked.query;
        let known = self
            .cache()
            .get(path)
            .filter(|(was, _)| *was == stamp)
            .map(|(_, meta)| meta.clone());
        // Only the ends of the file, so listing a chat never reads all of it.
        let Some(meta) = known.or_else(|| self.first_look(asked, path, stamp)) else {
            return Checked::Nothing;
        };
        if query.is_empty() {
            return Checked::Hit(listed(meta));
        }
        // A name that matches needs no read of the chat.
        if let Some(hit) = by_name(&meta, query) {
            return Checked::Hit(hit);
        }
        // One letter is for names only; message text is searched from two letters on.
        if query
            .words()
            .iter()
            .map(|w| w.chars().count())
            .sum::<usize>()
            < 2
        {
            return Checked::Nothing;
        }
        // Most files lack a word, and this look is far cheaper than parsing their records.
        let could = fs::File::open(path).and_then(|file| {
            let folder = meta.folder.as_deref();
            asked.words.could_be_in(file, folder, asked.cancelled)
        });
        let Ok(Some(could)) = could else {
            return Checked::Nothing;
        };
        let all = could.len();
        let possible = could.iter().filter(|&&could| could).count();
        if possible < all {
            return if possible > 0 && is_most(possible, all) {
                Checked::Could(meta, could)
            } else {
                Checked::Nothing
            };
        }
        let Some(found) = read_at(asked, path, &meta, &could) else {
            return Checked::Nothing;
        };
        if usize::try_from(found.rank.words) == Ok(all) {
            return Checked::Hit(by_text(meta, found.snippet, found.rank.exact, query));
        }
        close_match(meta, found, query).map_or(Checked::Nothing, Checked::Close)
    }

    /// The list fields of a chat not seen before, kept until the dialog closes.
    fn first_look(&self, asked: &Asked, path: &Path, stamp: Stamp) -> Option<Meta> {
        let meta = meta_at(path, asked.folders, asked.cancelled).ok()?;
        let mut cache = self.cache();
        // Under the lock `close` clears with, so a search it stopped can't refill the cache after.
        if self.current.load(Ordering::Acquire) == asked.search {
            cache.insert(path.to_path_buf(), (stamp, meta.clone()));
        }
        Some(meta)
    }
}

fn take_turn(working: &Mutex<()>) -> MutexGuard<'_, ()> {
    working.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Collects a search's chats and sends them on in batches.
struct Outbox<'a> {
    search: u64,
    cancelled: &'a dyn Fn() -> bool,
    wait: Duration,
    open: &'a dyn Fn() -> HashMap<String, TabId>,
    send: &'a dyn Fn(Batch),
    batch: Vec<Found>,
    sent: Instant,
    is_folder: fn(&Path) -> bool,
    /// Which folders are still there, each asked once.
    folders: HashMap<String, bool>,
    working: &'a Mutex<()>,
    /// This search's hold on `working`, until it ends.
    turn: Option<MutexGuard<'a, ()>>,
}

impl Outbox<'_> {
    fn put(&mut self, (path, account, stamp): &Transcript, hit: Matched) {
        let Some(id) = path.file_stem().and_then(|s| s.to_str()) else {
            return;
        };
        let folder_exists = match hit.meta.folder.as_deref() {
            Some(folder) => self.is_there(folder),
            None => false,
        };
        // Asking for the folder may have taken long, and another search may be wanted by now.
        if (self.cancelled)() {
            return;
        }
        self.batch.push(Found {
            id: id.to_owned(),
            cli: Cli::Claude,
            account: *account,
            title: hit.meta.title.unwrap_or_else(|| "Untitled chat".to_owned()),
            folder: hit.meta.folder,
            folder_exists,
            last: hit.meta.last.unwrap_or(stamp.modified),
            group: hit.group,
            score: hit.score,
            place: hit.place,
            marks: hit.marks,
            snippet: hit.snippet,
            open_in: None,
        });
        if self.batch.len() >= BATCH {
            self.send_all();
        }
        self.send_if_due();
    }

    /// Whether the chat can resume in `folder`.
    fn is_there(&mut self, folder: &str) -> bool {
        if let Some(&there) = self.folders.get(folder) {
            return there;
        }
        // A network drive that is away takes many seconds to say so, and the next search must not wait for that.
        self.turn = None;
        let there = (self.is_folder)(Path::new(folder));
        self.turn = Some(take_turn(self.working));
        self.folders.insert(folder.to_owned(), there);
        there
    }

    /// Asked before every file, so a lone early match shows while the rest are still read.
    fn send_if_due(&mut self) {
        if self.sent.elapsed() >= self.wait {
            self.send_all();
        }
    }

    fn send_all(&mut self) {
        if self.batch.is_empty() {
            return;
        }
        let open = (self.open)();
        for chat in &mut self.batch {
            chat.open_in = open.get(&chat.id).copied();
        }
        (self.send)(Batch::found(self.search, std::mem::take(&mut self.batch)));
        self.sent = Instant::now();
    }
}

/// Reads a chat's messages for the words that `could` be in it.
fn read_at(asked: &Asked, path: &Path, meta: &Meta, could: &[bool]) -> Option<Read> {
    let file = fs::File::open(path).ok()?;
    let words = (&asked.words, could);
    read(
        file,
        meta.folder.as_deref(),
        asked.query,
        words,
        asked.cancelled,
    )
    .ok()?
}

/// A close match in a chat that lacks some of the words.
fn close_in(asked: &Asked, path: &Path, meta: Meta, could: &[bool]) -> Option<Matched> {
    let found = read_at(asked, path, &meta, could)?;
    close_match(meta, found, asked.query)
}

/// A chat with at least half of the words but not all, which is a close match.
fn close_match(meta: Meta, found: Read, query: &Query) -> Option<Matched> {
    let words = usize::try_from(found.rank.words).ok()?;
    let all = query.words().len();
    if words == 0 || words >= all || !is_most(words, all) {
        return None;
    }
    let marks = found.snippet.as_deref().map(|s| field(s, query).marks);
    Some(Matched {
        meta,
        group: Group::Close,
        score: found.rank.words * 100 + found.rank.exact,
        place: Place::Text,
        marks: marks.unwrap_or_default(),
        snippet: found.snippet,
    })
}

/// A chat listed with nothing typed: newest first, nothing marked.
fn listed(meta: Meta) -> Matched {
    Matched {
        meta,
        group: Group::Text,
        score: 0,
        place: Place::Text,
        marks: Vec::new(),
        snippet: None,
    }
}

/// A chat holding every word: shown by its title or folder when one holds them all, else by its snippet.
fn by_text(meta: Meta, snippet: Option<String>, exact: u32, query: &Query) -> Matched {
    let title = meta.title.as_deref().map(|t| field(t, query));
    let folder = meta
        .folder
        .as_deref()
        .and_then(folder_name)
        .map(|f| field(f, query));
    let (place, marks, bonus) = match (title, folder) {
        (Some(t), _) if t.all => (Place::Title, t.marks, IN_NAME),
        (_, Some(f)) if f.all => (Place::Folder, f.marks, IN_NAME),
        _ => (
            Place::Text,
            snippet
                .as_deref()
                .map(|s| field(s, query).marks)
                .unwrap_or_default(),
            0,
        ),
    };
    Matched {
        meta,
        group: Group::Text,
        score: bonus + exact,
        place,
        marks,
        snippet,
    }
}

/// Where a chat is, found by its file's name alone, so no transcript is opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    /// The account holding its newest copy, since a moved chat leaves the older one behind.
    pub account: Option<AccountId>,
    /// A tab that already has this chat.
    pub open_in: Option<TabId>,
}

/// The account and tab that have the chat with this id, or `None` when no account folder holds it.
pub fn holder(sources: &[Source], id: &str, open: &HashMap<String, TabId>) -> Option<Held> {
    let (_, account, _) = list(sources, &|| false)
        .into_iter()
        .filter(|(path, _, _)| {
            path.file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|stem| stem.eq_ignore_ascii_case(id))
        })
        .max_by_key(|f| f.2.modified)?;
    Some(Held {
        account,
        open_in: open.get(&id.to_ascii_lowercase()).copied(),
    })
}

/// The first chat id in `text`, shaped as Claude Code writes them (8-4-4-4-12 hex digits), lower-cased.
pub fn session_id_in(text: &str) -> Option<String> {
    let shaped = |word: &str| {
        let parts: Vec<&str> = word.split('-').collect();
        parts.len() == 5
            && parts
                .iter()
                .zip([8, 4, 4, 4, 12])
                .all(|(part, len)| part.len() == len && part.chars().all(|c| c.is_ascii_hexdigit()))
    };
    text.split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '=' | ',' | ';'))
        .find(|word| shaped(word))
        .map(str::to_ascii_lowercase)
}

/// The list fields of a chat, as long as the file is now: it may have grown since it was listed.
fn meta_at(path: &Path, folders: &[String], cancelled: &dyn Fn() -> bool) -> std::io::Result<Meta> {
    let mut file = fs::File::open(path)?;
    let len = file.metadata()?.len();
    let mut meta = meta_of(&mut file, len, cancelled)?;
    let Some(project) = path.parent().and_then(Path::file_name) else {
        return Ok(meta);
    };
    let project = project.to_string_lossy();
    let here = |folder: &String| is_project_of(&project, folder);
    // A chat moved to another folder begins with records of the old one, where an older copy may still be.
    if !meta.folder.as_ref().is_some_and(here) {
        let moved_to = match folders.iter().find(|f| here(f)) {
            Some(known) => Some(known.clone()),
            None => folder_in(&mut file, len, &project, cancelled)?,
        };
        meta.folder = moved_to.or(meta.folder);
    }
    Ok(meta)
}

type Transcript = (PathBuf, Option<AccountId>, Stamp);

/// Each account's newest copy of each chat, since a move to another folder leaves the older one behind.
fn newest_copies(files: Vec<Transcript>) -> Vec<Transcript> {
    let mut newest: HashMap<(Option<AccountId>, String), Transcript> = HashMap::new();
    for file in files {
        let Some(id) = file.0.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let key = (file.1, id.to_ascii_lowercase());
        if newest
            .get(&key)
            .is_none_or(|was| copy_order(&file.0) > copy_order(&was.0))
        {
            newest.insert(key, file);
        }
    }
    newest.into_values().collect()
}

/// Every `projects/<folder>/<id>.jsonl` of every source, with its account and stamp; cut short once it is cancelled.
fn list(sources: &[Source], cancelled: &dyn Fn() -> bool) -> Vec<Transcript> {
    let mut files = Vec::new();
    for source in sources {
        let Ok(folders) = fs::read_dir(source.config_dir.join("projects")) else {
            continue;
        };
        for folder in folders.flatten().filter(|e| e.path().is_dir()) {
            if cancelled() {
                return files;
            }
            let Ok(chats) = fs::read_dir(folder.path()) else {
                continue;
            };
            for chat in chats.flatten() {
                let path = chat.path();
                let is_chat = path.extension().is_some_and(|e| e == "jsonl")
                    && path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .is_some_and(crate::sessions::is_session_id);
                let Ok(info) = chat.metadata() else { continue };
                if !is_chat || !info.is_file() {
                    continue;
                }
                let modified = info
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .and_then(|d| u64::try_from(d.as_millis()).ok())
                    .unwrap_or(0);
                files.push((
                    path,
                    source.account,
                    Stamp {
                        modified,
                        len: info.len(),
                    },
                ));
            }
        }
    }
    files
}

#[cfg(test)]
mod bench;
#[cfg(test)]
mod tests;
