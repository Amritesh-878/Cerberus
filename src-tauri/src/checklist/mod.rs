//! The checklist each Claude chat keeps: changed by the user and by the chat, saved in the tabs' database.

pub mod app;
mod book;
pub mod chat;
mod days;
mod import;
pub mod list;
mod store;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Serialize, Serializer};

use crate::checklist::book::{Book, Key};
use crate::checklist::chat::Changes;
use crate::checklist::days::Day;
use crate::checklist::list::{Change, Item, List, ListError};
use crate::saved::{Saved, TabId, TreeError};

#[derive(Debug, thiserror::Error)]
pub enum ChecklistError {
    #[error(transparent)]
    List(#[from] ListError),
    #[error("{0}")]
    Off(String),
    #[error("This tab isn't saved, so it has no checklist.")]
    NoTab,
    #[error("This tab moved on to another chat, so nothing was changed.")]
    OtherChat,
    #[error("The checklist could not be saved: {0}.")]
    NotSaved(#[from] TreeError),
}

impl Serialize for ChecklistError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl ChecklistError {
    /// The same for the chat, with what to do instead.
    fn for_chat(&self, now: &List) -> String {
        match self {
            Self::List(e) => chat::refusal(e, now),
            Self::Off(_) | Self::NoTab | Self::OtherChat => {
                format!("{self} Nothing was changed. Tell the user, and carry on without it.")
            }
            Self::NotSaved(_) => {
                format!("{self} Nothing was changed. Try once more, then tell the user.")
            }
        }
    }
}

/// The saved tabs as they were read at start, each with the Claude chat saved for it.
pub enum Tabs {
    Saved(BTreeMap<TabId, Option<String>>),
    /// There was no tabs file to read, so ids start over and an old file's lists could land on new tabs.
    StartedOver,
    /// Nothing is saved this run, so no id can be trusted.
    Unavailable,
}

/// Names the list a tab shows, for the page to say which one a change was meant for.
pub type ListNo = u32;

/// What a tab shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Shown {
    /// Another number once the tab shows another chat's list.
    pub list: ListNo,
    pub items: Vec<Item>,
}

/// What the page shows at its start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct View {
    pub lists: BTreeMap<TabId, Shown>,
    /// An old file was set aside.
    pub notice: Option<String>,
    /// Why checklists are off this run.
    pub off: Option<String>,
}

/// What the lists need to know from the rest of the app; asked under their lock, so no answer is old by the time it is used.
pub trait Host: Send + Sync + 'static {
    /// Whether the tab is saved now, so no late change brings a closed tab's list back.
    fn known(&self, tab: TabId) -> bool;
    /// Every Claude chat a saved tab would resume.
    fn saved_chats(&self) -> HashSet<String>;
    /// Whether the chat can be resumed on any account; yes when that can't be told.
    fn has_file(&self, chat: &str) -> bool;
    fn today(&self) -> Day;
    fn changed(&self, tab: TabId, shown: &Shown);
}

/// The chat a tab is on, once that chat can be resumed.
#[derive(Clone, Default)]
struct At {
    chat: Option<String>,
    list: ListNo,
}

struct State {
    /// Or why there are none this run.
    book: Result<Book, String>,
    /// What the database holds; behind `book` only after a write failed.
    disk: Book,
    at: HashMap<TabId, At>,
    /// The highest number any tab's list was given.
    last_list: ListNo,
    /// What each chat was last shown, in memory only.
    seen: HashMap<Key, Vec<Item>>,
    /// Closed tabs on their way back, whose waiting lists stay though nothing else knows them for a moment.
    coming: HashSet<TabId>,
}

impl State {
    fn key(&self, tab: TabId) -> Key {
        Key::of(tab, self.at.get(&tab).and_then(|at| at.chat.as_deref()))
    }

    fn shown(&self, tab: TabId) -> Shown {
        let items = |book: &Book| book.items(&self.key(tab)).to_vec();
        Shown {
            list: self.at.get(&tab).map_or(0, |at| at.list),
            items: self.book.as_ref().map(items).unwrap_or_default(),
        }
    }

    /// Every tab that shows this list; two tabs can be on one chat.
    fn tabs_on(&self, key: &Key) -> Vec<TabId> {
        match key {
            Key::Tab(tab) => vec![*tab],
            Key::Chat(chat) => self
                .at
                .iter()
                .filter(|(_, at)| at.chat.as_ref() == Some(chat))
                .map(|(tab, _)| *tab)
                .collect(),
        }
    }

    /// Whether the list went from `from` to `to` as it was.
    fn hand_over(&mut self, from: &Key, to: &Key) -> bool {
        let Ok(book) = &mut self.book else {
            return false;
        };
        let whole = book.hand_over(from, to);
        // Still there only when the other list had no room for it.
        if book.has(from) {
            return whole;
        }
        if let Some(seen) = self.seen.remove(from)
            && whole
        {
            self.seen.insert(to.clone(), seen);
        }
        whole
    }

    /// Puts the tab on `chat`, with what waited for it; the tabs that show something else now.
    fn follow(&mut self, host: &dyn Host, tab: TabId, chat: Option<&str>) -> Vec<TabId> {
        let chat = chat.map(str::to_ascii_lowercase);
        let old = self.at.get(&tab).and_then(|at| at.chat.clone());
        let (waiting, next) = (Key::Tab(tab), Key::of(tab, chat.as_deref()));
        let before = self.shown(tab);
        let there = self.book.as_ref().map_or(0, |book| book.items(&next).len());
        let mut goes_on = true;
        if let Some(old) = old.filter(|old| Some(old) != chat.as_ref()) {
            let left = Key::Chat(old.clone());
            let has_list = self.book.as_ref().is_ok_and(|book| book.has(&left));
            // Nobody can open a chat with no file again, so its list stays with the tab.
            goes_on = has_list
                && self.tabs_on(&left) == [tab]
                && !host.has_file(&old)
                && self.hand_over(&left, &waiting);
        }
        if chat.is_some() {
            let whole = self.hand_over(&waiting, &next);
            goes_on &= whole || self.key(tab) == next;
        }
        let at = self.at.entry(tab).or_default();
        at.chat = chat;
        if !goes_on {
            self.last_list += 1;
            at.list = self.last_list;
        }
        let now = self
            .book
            .as_ref()
            .map_or(there, |book| book.items(&next).len());
        let mut tabs = if now == there {
            Vec::new()
        } else {
            self.tabs_on(&next)
        };
        tabs.retain(|other| *other != tab);
        if self.shown(tab) != before {
            tabs.push(tab);
        }
        tabs
    }
}

pub struct Checklists {
    saved: Saved,
    notice: Option<String>,
    state: Mutex<State>,
    host: Box<dyn Host>,
}

/// The saved lists and what to tell about an old file, or why there are none this run.
fn load(saved: &Saved, old_file: &Path, tabs: &Tabs) -> Result<(Book, Option<String>), String> {
    if matches!(tabs, Tabs::Unavailable) {
        return Err("Checklists are off, because the saved tabs could not be opened.".to_owned());
    }
    let mut book = match saved.in_db(|db| store::load(db)) {
        Ok(Some(book)) => book,
        found => {
            if let Err(e) = found {
                eprintln!("checklists: {e}");
            }
            return Err("Checklists are off, because they could not be read.".to_owned());
        }
    };
    let tabs_are_saved = matches!(tabs, Tabs::Saved(_));
    let notice = import::bring_over(old_file, saved, tabs_are_saved, &mut book)?;
    Ok((book, notice))
}

impl Checklists {
    /// Never fails: lists that can't be used leave checklists off or empty, and `View` says why. `old_file` is 1.3.0's.
    pub fn open(saved: &Saved, old_file: &Path, tabs: &Tabs, host: impl Host) -> Self {
        let (book, notice) = match load(saved, old_file, tabs) {
            Ok((book, notice)) => (Ok(book), notice),
            Err(why) => (Err(why), None),
        };
        let mut state = State {
            disk: book.clone().unwrap_or_default(),
            book,
            at: HashMap::new(),
            last_list: 0,
            seen: HashMap::new(),
            coming: HashSet::new(),
        };
        if let Tabs::Saved(tabs) = tabs {
            for (tab, chat) in tabs {
                state.follow(&host, *tab, chat.as_deref());
            }
        }
        let checklists = Self {
            saved: saved.clone(),
            notice,
            state: Mutex::new(state),
            host: Box::new(host),
        };
        let ids = match tabs {
            Tabs::Saved(tabs) => tabs.keys().copied().collect(),
            Tabs::StartedOver | Tabs::Unavailable => HashSet::new(),
        };
        checklists.keep(&ids);
        checklists
    }

    // A panicked holder leaves the lists whole, so poisoning is not a reason to fail.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn view(&self) -> View {
        let state = self.state();
        let waiting = state.book.iter().flat_map(Book::waiting);
        let tabs: BTreeSet<TabId> = state.at.keys().copied().chain(waiting).collect();
        View {
            lists: tabs
                .into_iter()
                .map(|tab| (tab, state.shown(tab)))
                .collect(),
            notice: self.notice.clone(),
            off: state.book.as_ref().err().cloned(),
        }
    }

    /// Counts the days of closed chats, and writes what the database doesn't have yet.
    fn settle(&self, state: &mut State) {
        let State {
            book,
            at,
            seen,
            disk,
            ..
        } = state;
        let Ok(book) = book else { return };
        let mut open: HashSet<String> = at.values().filter_map(|at| at.chat.clone()).collect();
        // A tab that ran `/clear` would still resume the chat it left, until the new one has a message.
        open.extend(
            self.host
                .saved_chats()
                .iter()
                .map(|chat| chat.to_ascii_lowercase()),
        );
        book.count(&open, self.host.today());
        seen.retain(|key, _| match key {
            Key::Chat(chat) => open.contains(chat) || book.has(key),
            Key::Tab(_) => true,
        });
        if disk == book {
            return;
        }
        match self.saved.in_db(|db| store::write(db, disk, book)) {
            Ok(()) => disk.clone_from(book),
            // Tried again at the next save of the tabs, and worked out again at the next start.
            Err(e) => eprintln!("checklists: not saved yet: {e}"),
        }
    }

    /// Drops what waited with tabs that are gone from the tabs file, which holds `on_disk`, and from the window.
    pub fn keep(&self, on_disk: &HashSet<TabId>) {
        let mut state = self.state();
        let coming = state.coming.clone();
        let stays =
            |tab: TabId| on_disk.contains(&tab) || coming.contains(&tab) || self.host.known(tab);
        state.at.retain(|tab, _| stays(*tab));
        state.seen.retain(|key, _| match key {
            Key::Tab(tab) => stays(*tab),
            Key::Chat(_) => true,
        });
        if let Ok(book) = &mut state.book {
            book.keep_waiting(stays);
        }
        self.settle(&mut state);
    }

    /// The tab is on `chat` now, one that can be resumed; `None` while it has no such chat.
    pub fn follow(&self, tab: TabId, chat: Option<&str>) {
        let mut state = self.state();
        // A chat's first message can be seen just after its tab closed, and the list then still goes to the chat.
        let waits = |book: &Book| book.has(&Key::Tab(tab));
        if !self.host.known(tab) && !state.book.as_ref().is_ok_and(waits) {
            return;
        }
        let tabs = state.follow(&*self.host, tab, chat);
        self.settle(&mut state);
        for tab in tabs {
            self.host.changed(tab, &state.shown(tab));
        }
    }

    /// The closed tab is about to come back: what waits with it stays until `came_back`.
    pub fn hold(&self, closed: TabId) {
        self.state().coming.insert(closed);
    }

    /// `tab` is the closed one again, so what waited with that waits with it, or goes to its chat's list if that has room; `None` when it couldn't come back.
    pub fn came_back(&self, closed: TabId, tab: Option<TabId>) {
        let mut state = self.state();
        state.coming.remove(&closed);
        let Some(tab) = tab else { return };
        state.at.remove(&closed);
        let count =
            |state: &State, key: &Key| state.book.as_ref().map_or(0, |book| book.items(key).len());
        let (left, waits, shows) = (Key::Tab(closed), Key::Tab(tab), state.key(tab));
        let before = count(&state, &shows);
        // With the tab first, since a list under a closed tab's number is dropped at the next save of the tabs.
        state.hand_over(&left, &waits);
        if count(&state, &left) > 0 {
            // Items added to the new tab meanwhile leave it no room, so it stays where it is.
            state.coming.insert(closed);
        }
        if shows != waits {
            state.hand_over(&waits, &shows);
        }
        self.settle(&mut state);
        if count(&state, &shows) != before {
            for tab in state.tabs_on(&shows) {
                self.host.changed(tab, &state.shown(tab));
            }
        }
    }

    /// The tab's program runs `chat`, which has no file before its first message.
    pub fn runs(&self, tab: TabId, chat: &str) {
        let resumable = self.host.has_file(chat);
        self.follow(tab, resumable.then_some(chat));
    }

    /// One change at a time: worked out on a copy, saved, then shown, so a failure leaves everything as it was.
    fn change(
        &self,
        state: &mut State,
        tab: TabId,
        edit: impl FnOnce(&mut List) -> Result<(), ListError>,
    ) -> Result<Vec<Item>, ChecklistError> {
        let key = state.key(tab);
        let book = match &mut state.book {
            Ok(book) => book,
            Err(why) => return Err(ChecklistError::Off(why.clone())),
        };
        if !self.host.known(tab) {
            return Err(ChecklistError::NoTab);
        }
        let mut next = book.list(&key);
        edit(&mut next)?;
        let items = next.items.clone();
        if book.items(&key) != items {
            let mut all = book.clone();
            all.put(key.clone(), next);
            self.saved.in_db(|db| store::write(db, &state.disk, &all))?;
            state.disk.clone_from(&all);
            *book = all;
            // Under the lock, so the page hears changes in the order they were made.
            for tab in state.tabs_on(&key) {
                self.host.changed(tab, &state.shown(tab));
            }
        }
        Ok(items)
    }

    /// `list` is the one the page showed when the user made the change.
    pub fn by_user(&self, tab: TabId, list: ListNo, change: &Change) -> Result<(), ChecklistError> {
        let mut state = self.state();
        if state.book.is_ok() && state.shown(tab).list != list {
            return Err(ChecklistError::OtherChat);
        }
        self.change(&mut state, tab, |list| list.apply(change))
            .map(|_| ())
    }

    /// The tool's answer, and whether it reads as an error.
    pub fn read_by_chat(&self, tab: TabId) -> (String, bool) {
        self.for_chat(tab, None)
    }

    pub fn changed_by_chat(&self, tab: TabId, changes: &Changes) -> (String, bool) {
        if changes.is_empty() {
            let text = "Nothing was asked for. Give at least one of add, tick, untick, edit or remove; read_checklist only reads.";
            return (text.to_owned(), true);
        }
        self.for_chat(tab, Some(changes))
    }

    fn for_chat(&self, tab: TabId, changes: Option<&Changes>) -> (String, bool) {
        let mut state = self.state();
        let before = state.shown(tab).items;
        let done = self.change(&mut state, tab, |list| {
            changes.map_or(Ok(()), |changes| changes.apply(list))
        });
        let items = match done {
            Ok(items) => items,
            Err(e) => {
                let now = List {
                    next_id: 0,
                    items: before,
                };
                return (e.for_chat(&now), true);
            }
        };
        let mut text = chat::shown(&items);
        let key = state.key(tab);
        if let Some(news) = state
            .seen
            .insert(key, items)
            .and_then(|seen| chat::news(&seen, &before))
        {
            text = format!("{news}\n{text}");
        }
        if changes.is_some() {
            text = format!("Done. {text}");
        }
        (text, false)
    }
}

#[cfg(test)]
pub(crate) mod tests;
