//! `checklists.json`: every list, by the chat it belongs to or the tab it waits with.

use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::checklist::Tabs;
use crate::checklist::days::{Clock, Day};
use crate::checklist::list::{Item, ItemId, List, MOST_ITEMS};
use crate::live::settings::replace;
use crate::saved::{TabId, free_name, set_aside};
use crate::sessions::is_session_id;

const VERSION: u64 = 2;
/// One list per tab, from before a list belonged to its chat.
const BY_TAB: u64 = 1;
/// How long the list of a chat that no tab has open is kept.
pub const DAYS_KEPT: u32 = 30;

/// Whose list it is. It has no `Debug`, so a chat's id can't end up in a log.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Key {
    Chat(String),
    /// A tab whose chat can't be resumed yet, so nothing but the tab leads back to the list.
    Tab(TabId),
}

impl Key {
    pub fn of(tab: TabId, chat: Option<&str>) -> Self {
        chat.map_or(Self::Tab(tab), |id| Self::Chat(id.to_owned()))
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Kept {
    items: Vec<Item>,
    /// The days counted since no tab has the chat open; none while one has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    closed: Option<u32>,
}

/// Every list, none of them empty.
#[derive(Clone)]
pub struct Book {
    /// One count for all lists, so a number names one item only, in whichever chat it is asked for.
    next_id: ItemId,
    clock: Clock,
    lists: BTreeMap<Key, Kept>,
}

impl Default for Book {
    fn default() -> Self {
        Self {
            next_id: 1,
            clock: Clock::default(),
            lists: BTreeMap::new(),
        }
    }
}

impl Book {
    pub fn items(&self, key: &Key) -> &[Item] {
        self.lists.get(key).map_or(&[], |kept| &kept.items)
    }

    pub fn has(&self, key: &Key) -> bool {
        self.lists.contains_key(key)
    }

    pub fn waiting(&self) -> impl Iterator<Item = TabId> {
        self.lists.keys().filter_map(|key| match key {
            Key::Tab(tab) => Some(*tab),
            Key::Chat(_) => None,
        })
    }

    /// A copy to work out a change on; `put` takes it back.
    pub fn list(&self, key: &Key) -> List {
        List {
            next_id: self.next_id,
            items: self.items(key).to_vec(),
        }
    }

    pub fn put(&mut self, key: Key, list: List) {
        self.next_id = list.next_id;
        if list.items.is_empty() {
            self.lists.remove(&key);
        } else {
            let kept = Kept {
                items: list.items,
                closed: None,
            };
            self.lists.insert(key, kept);
        }
    }

    /// Gives `from`'s list to `to`; whether `to` had none, so the list goes on as it was.
    pub fn hand_over(&mut self, from: &Key, to: &Key) -> bool {
        let Some(moving) = self.lists.remove(from) else {
            return !self.has(to);
        };
        let Some(there) = self.lists.get_mut(to) else {
            self.lists.insert(to.clone(), moving);
            return true;
        };
        if there.items.len() + moving.items.len() > MOST_ITEMS {
            // Both stay whole, and these wait for a chat with room.
            self.lists.insert(from.clone(), moving);
            return false;
        }
        for item in moving.items {
            let id = self.next_id;
            self.next_id += 1;
            there.items.push(Item { id, ..item });
        }
        false
    }

    /// Drops the lists that waited with a tab that is gone; whether there were any.
    pub fn keep_waiting(&mut self, stays: impl Fn(TabId) -> bool) -> bool {
        let before = self.lists.len();
        self.lists.retain(|key, _| match key {
            Key::Tab(tab) => stays(*tab),
            Key::Chat(_) => true,
        });
        self.lists.len() != before
    }

    /// Counts the days each chat has been open in no tab and drops the lists that were kept long enough; whether anything changed.
    pub fn count(&mut self, open: &HashSet<String>, today: Day) -> bool {
        let passed = self.clock.passed(today);
        let mut changed = false;
        self.lists.retain(|key, kept| {
            let Key::Chat(chat) = key else { return true };
            let closed = (!open.contains(chat)).then(|| {
                // Counted from the look that first finds it closed, never from before.
                kept.closed.map_or(0, |days| days.saturating_add(passed))
            });
            changed |= closed != kept.closed;
            kept.closed = closed;
            closed.is_none_or(|days| days <= DAYS_KEPT)
        });
        changed
    }

    fn split(&self) -> Written {
        let mut written = Written {
            version: VERSION,
            next_id: self.next_id,
            clock: self.clock,
            chats: BTreeMap::new(),
            waiting: BTreeMap::new(),
        };
        for (key, kept) in &self.lists {
            match key {
                Key::Chat(chat) => {
                    written.chats.insert(chat.clone(), kept.clone());
                }
                Key::Tab(tab) => {
                    written.waiting.insert(*tab, kept.items.clone());
                }
            }
        }
        written
    }

    // A crash mid-write leaves only the temporary file broken.
    pub fn write(&self, path: &Path) -> io::Result<()> {
        let bytes = serde_json::to_vec(&self.split())?;
        let temp = path.with_extension(format!("json.{}.tmp", std::process::id()));
        let mut file = File::create(&temp)?;
        let placed = file
            .write_all(&bytes)
            .and_then(|()| file.sync_all())
            .and_then(|()| {
                drop(file);
                replace(&temp, path)
            });
        if placed.is_err() {
            let _ = fs::remove_file(&temp);
        }
        placed
    }

    /// Puts the waiting lists in a file of their own beside `path`, and returns its name.
    fn set_waiting_aside(&mut self, path: &Path) -> io::Result<String> {
        if self.waiting().count() == self.lists.len() {
            let kept = set_aside(path)?;
            self.lists.clear();
            return Ok(kept);
        }
        let mut chats = self.clone();
        chats.keep_waiting(|_| false);
        self.lists.retain(|key, _| matches!(key, Key::Tab(_)));
        let aside = free_name(path)?;
        self.write(&aside)?;
        chats.write(path)?;
        *self = chats;
        Ok(aside
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned()))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Written {
    version: u64,
    next_id: ItemId,
    clock: Clock,
    chats: BTreeMap<String, Kept>,
    waiting: BTreeMap<TabId, Vec<Item>>,
}

#[derive(Deserialize)]
struct ByTab {
    tabs: BTreeMap<TabId, List>,
}

#[derive(Deserialize)]
struct Version {
    version: u64,
}

enum Found {
    Lists(Book),
    Broken,
    Newer,
}

fn now(written: Written) -> Option<Book> {
    let next_id = written.next_id;
    let chats = written
        .chats
        .into_iter()
        .map(|(id, kept)| (Key::Chat(id), kept));
    let waiting = written.waiting.into_iter().map(|(tab, items)| {
        let kept = Kept {
            items,
            closed: None,
        };
        (Key::Tab(tab), kept)
    });
    let lists: BTreeMap<_, _> = chats.chain(waiting).collect();
    let whole = lists.iter().all(|(key, kept)| {
        let named = match key {
            Key::Chat(id) => is_session_id(id),
            Key::Tab(_) => true,
        };
        let items = kept.items.clone();
        named && List { next_id, items }.is_whole()
    });
    whole.then_some(Book {
        next_id,
        clock: written.clock,
        lists,
    })
}

/// Each tab's list waits with the tab, until the chat saved for the tab takes it.
fn from_tabs(tabs: BTreeMap<TabId, List>) -> Option<Book> {
    if !tabs.values().all(List::is_whole) {
        return None;
    }
    let mut book = Book::default();
    let next_id = tabs.values().map(|list| list.next_id).max();
    for (tab, list) in tabs {
        book.put(Key::Tab(tab), list);
    }
    // Above every number a chat may still remember.
    book.next_id = next_id.unwrap_or(1);
    Some(book)
}

/// Says only what is wrong, since a reader's own error would quote the file.
fn parse(bytes: &[u8]) -> Found {
    let book = match serde_json::from_slice::<Version>(bytes) {
        Ok(Version { version }) if version > VERSION => return Found::Newer,
        Ok(Version { version: VERSION }) => serde_json::from_slice(bytes).ok().and_then(now),
        Ok(Version { version: BY_TAB }) => serde_json::from_slice::<ByTab>(bytes)
            .ok()
            .and_then(|read| from_tabs(read.tabs)),
        _ => None,
    };
    book.map_or(Found::Broken, Found::Lists)
}

/// The lists, or why there are none this run, and what to tell the user about a file set aside.
pub fn load(path: &Path, tabs: &Tabs) -> (Result<Book, String>, Option<String>) {
    let off = |why: &str| (Err(why.to_owned()), None);
    if matches!(tabs, Tabs::Unavailable) {
        return off("Checklists are off, because the saved tabs could not be opened.");
    }
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return (Ok(Book::default()), None),
        Err(e) => {
            eprintln!("checklists: could not read the file: {}", e.kind());
            return off("Checklists are off, because their file could not be read.");
        }
    };
    let (book, kept) = match parse(&bytes) {
        Found::Newer => {
            return off("A newer Cerberus saved the checklists. Update Cerberus to use them.");
        }
        Found::Lists(book) if matches!(tabs, Tabs::Saved(_)) || book.waiting().next().is_none() => {
            return (Ok(book), None);
        }
        Found::Lists(mut book) => {
            let kept = book.set_waiting_aside(path).map(|kept| {
                format!(
                    "Your saved tabs are gone, so the checklists of chats without a message yet start empty. The old ones are kept in {kept}."
                )
            });
            (book, kept)
        }
        Found::Broken => {
            let kept = set_aside(path).map(|kept| {
                format!(
                    "The saved checklists could not be read, so they start empty. The old file is kept as {kept}."
                )
            });
            (Book::default(), kept)
        }
    };
    match kept {
        Ok(notice) => (Ok(book), Some(notice)),
        Err(e) => {
            eprintln!("checklists: could not set the file aside: {}", e.kind());
            off("Checklists are off, because their file could not be read or moved.")
        }
    }
}
