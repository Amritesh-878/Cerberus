//! The checklist and the notes each chat keeps: changed by the user and by the chat, saved in the tabs' database.

pub mod app;
mod book;
pub mod chat;
mod days;
mod import;
pub mod list;
pub mod notes;
mod store;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Serialize, Serializer};

use crate::checklist::book::{Book, Key};
use crate::checklist::chat::Changes;
use crate::checklist::days::Day;
use crate::checklist::list::{Change, Item, List, ListError};
use crate::checklist::notes::{MOST_NOTES, Moment, Notes, NotesAsk, Rewrite};
use crate::saved::{Saved, TabId, TreeError};

#[derive(Debug, thiserror::Error)]
pub enum ChecklistError {
    #[error(transparent)]
    List(#[from] ListError),
    #[error("{0}")]
    Off(String),
    #[error("This tab isn't saved, so it has no checklist and no notes.")]
    NoTab,
    #[error("This tab moved on to another chat, so nothing was changed.")]
    OtherChat,
    #[error("Notes are at most {MOST_NOTES} characters, and these have {0}.")]
    LongNotes(usize),
    #[error("The notes were changed meanwhile.")]
    OtherNotes,
    #[error("This could not be saved: {0}.")]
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
            Self::LongNotes(n) => format!(
                "Notes are at most {MOST_NOTES} characters and these have {n}. Nothing was changed. Shorten them; what is long belongs in a file."
            ),
            Self::Off(_) | Self::NoTab | Self::OtherChat | Self::OtherNotes => {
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
    pub notes: ShownNotes,
    /// The chat doesn't get the notes by itself.
    #[serde(rename = "byHand")]
    pub by_hand: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ShownNotes {
    pub text: Notes,
    /// For the page to say which text a change was made on.
    pub version: String,
}

impl From<Notes> for ShownNotes {
    fn from(text: Notes) -> Self {
        let version = text.version();
        Self { text, version }
    }
}

/// Which of the two the chat itself changed, for the page to say so until the user has seen it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ByChat {
    Checklist,
    Notes,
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
    /// `by_chat` is `None` for whatever the chat did not do itself.
    fn changed(&self, tab: TabId, shown: &Shown, by_chat: Option<ByChat>);
}

/// The chat a tab is on, once that chat can be resumed.
#[derive(Clone, Default)]
struct At {
    chat: Option<String>,
    list: ListNo,
}

/// The version of its notes a chat has.
struct Given {
    version: String,
    /// The program started again since, so the chat gets the notes once more.
    again: bool,
}

impl Given {
    fn now(version: String) -> Self {
        Self {
            version,
            again: false,
        }
    }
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
    /// The version of the notes each chat was last given or wrote itself, in memory only.
    given: HashMap<Key, Given>,
    /// Chats of another program than Claude Code, whose files Cerberus never looks for.
    others: HashSet<String>,
    /// Tabs whose program can't be given the notes, so the user types them in.
    by_hand: HashSet<TabId>,
    /// Closed tabs on their way back, whose waiting lists stay though nothing else knows them for a moment.
    coming: HashSet<TabId>,
}

impl State {
    fn key(&self, tab: TabId) -> Key {
        Key::of(tab, self.at.get(&tab).and_then(|at| at.chat.as_deref()))
    }

    fn shown(&self, tab: TabId) -> Shown {
        let key = self.key(tab);
        let (items, notes) = self
            .book
            .as_ref()
            .map(|book| (book.items(&key).to_vec(), book.notes(&key)))
            .unwrap_or_default();
        Shown {
            list: self.at.get(&tab).map_or(0, |at| at.list),
            items,
            notes: notes.into(),
            by_hand: self.by_hand.contains(&tab),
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
        if let Some(given) = self.given.remove(from)
            && whole
        {
            self.given.insert(to.clone(), given);
        }
        whole
    }

    /// Puts the tab on `chat`, with what waited for it; the tabs that show something else now.
    fn follow(&mut self, host: &dyn Host, tab: TabId, chat: Option<&str>) -> Vec<TabId> {
        let chat = chat.map(str::to_ascii_lowercase);
        let old = self.at.get(&tab).and_then(|at| at.chat.clone());
        let (waiting, next) = (Key::Tab(tab), Key::of(tab, chat.as_deref()));
        let before = self.shown(tab);
        let holds = |state: &Self| state.book.as_ref().ok().map(|book| book.holds(&next));
        let there = holds(self);
        let mut goes_on = true;
        if let Some(old) = old.filter(|old| Some(old) != chat.as_ref()) {
            let left = Key::Chat(old.clone());
            let has_list = self.book.as_ref().is_ok_and(|book| book.has(&left));
            // Nobody can open a chat with no file again, so its list stays with the tab.
            goes_on = has_list
                && self.tabs_on(&left) == [tab]
                && !self.others.contains(&old)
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
        let mut tabs = if holds(self) == there {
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
            given: HashMap::new(),
            others: HashSet::new(),
            by_hand: HashSet::new(),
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

    /// The lists for an ask that `chat` made, if it is named; checked under the lock the ask then works in, since the tab can go on to another chat at any moment before.
    fn state_for(
        &self,
        tab: TabId,
        chat: Option<&str>,
    ) -> Result<MutexGuard<'_, State>, (String, bool)> {
        let state = self.state();
        let on = state.at.get(&tab).and_then(|at| at.chat.as_deref());
        let left = chat.is_some_and(|chat| !on.is_some_and(|on| on.eq_ignore_ascii_case(chat)));
        // Trying again would not help where there are no lists at all, which the ask then says itself.
        if left && self.book(&state, tab).is_ok() {
            return Err((chat::LEFT.to_owned(), true));
        }
        Ok(state)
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
            given,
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
        let still = |key: &Key| match key {
            Key::Chat(chat) => open.contains(chat) || book.has(key),
            Key::Tab(_) => true,
        };
        seen.retain(|key, _| still(key));
        given.retain(|key, _| still(key));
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
        state.by_hand.retain(|tab| stays(*tab));
        let still = |key: &Key| match key {
            Key::Tab(tab) => stays(*tab),
            Key::Chat(_) => true,
        };
        state.seen.retain(|key, _| still(key));
        state.given.retain(|key, _| still(key));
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
            self.host.changed(tab, &state.shown(tab), None);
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
        let holds = |state: &State, key: &Key| state.book.as_ref().ok().map(|book| book.holds(key));
        let (left, waits, shows) = (Key::Tab(closed), Key::Tab(tab), state.key(tab));
        let before = holds(&state, &shows);
        // With the tab first, since a list under a closed tab's number is dropped at the next save of the tabs.
        state.hand_over(&left, &waits);
        if state.book.as_ref().is_ok_and(|book| book.has(&left)) {
            // What was added to the new tab meanwhile leave it no room, so it stays where it is.
            state.coming.insert(closed);
        }
        if shows != waits {
            state.hand_over(&waits, &shows);
        }
        self.settle(&mut state);
        if holds(&state, &shows) != before {
            for tab in state.tabs_on(&shows) {
                self.host.changed(tab, &state.shown(tab), None);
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
        by_chat: Option<ByChat>,
        edit: impl FnOnce(&mut List) -> Result<(), ListError>,
    ) -> Result<Vec<Item>, ChecklistError> {
        let key = state.key(tab);
        let book = self.book(state, tab)?;
        let mut next = book.list(&key);
        edit(&mut next)?;
        let items = next.items.clone();
        if book.items(&key) != items {
            let mut all = book.clone();
            all.put(key.clone(), next);
            self.save(state, &key, all, by_chat)?;
        }
        Ok(items)
    }

    fn book<'a>(&self, state: &'a State, tab: TabId) -> Result<&'a Book, ChecklistError> {
        let book = state
            .book
            .as_ref()
            .map_err(|why| ChecklistError::Off(why.clone()))?;
        if self.host.known(tab) {
            Ok(book)
        } else {
            Err(ChecklistError::NoTab)
        }
    }

    /// Writes the book with its change to `key`, and only then shows it.
    fn save(
        &self,
        state: &mut State,
        key: &Key,
        all: Book,
        by_chat: Option<ByChat>,
    ) -> Result<(), ChecklistError> {
        self.saved.in_db(|db| store::write(db, &state.disk, &all))?;
        state.disk.clone_from(&all);
        state.book = Ok(all);
        // Under the lock, so the page hears changes in the order they were made.
        for tab in state.tabs_on(key) {
            self.host.changed(tab, &state.shown(tab), by_chat);
        }
        Ok(())
    }

    /// The notes must be the ones named by `version`, which only the first ones can do without; else nothing is written, so no words are lost and none come back.
    fn rewrite(
        &self,
        state: &mut State,
        tab: TabId,
        (text, version): (&str, Option<&str>),
        by_chat: Option<ByChat>,
    ) -> Result<Notes, ChecklistError> {
        let key = state.key(tab);
        let book = self.book(state, tab)?;
        let now = book.notes(&key);
        let next = Notes::clean(text).map_err(ChecklistError::LongNotes)?;
        if next == now {
            return Ok(next);
        }
        // Empty is what the page names before it was told of any.
        let fits = match version.filter(|version| !version.is_empty()) {
            Some(version) => version == now.version(),
            None => now.is_empty(),
        };
        if !fits {
            return Err(ChecklistError::OtherNotes);
        }
        let mut all = book.clone();
        all.put_notes(key.clone(), next);
        // Read back, since blanks alone are not kept.
        let kept = all.notes(&key);
        self.save(state, &key, all, by_chat)?;
        Ok(kept)
    }

    /// `list` and `version` are what the page showed when the user wrote; the answer is the version there is now.
    pub fn notes_by_user(
        &self,
        tab: TabId,
        list: ListNo,
        text: &str,
        version: &str,
    ) -> Result<String, ChecklistError> {
        let mut state = self.state();
        if state.book.is_ok() && state.shown(tab).list != list {
            return Err(ChecklistError::OtherChat);
        }
        self.rewrite(&mut state, tab, (text, Some(version)), None)
            .map(|notes| notes.version())
    }

    /// The answer to the tab's helper, and whether it reads as an error; `chat` is the one that asks, where its program names it.
    pub fn notes(&self, tab: TabId, chat: Option<&str>, ask: &NotesAsk) -> (String, bool) {
        match ask {
            NotesAsk::Read => self.notes_read_by_chat(tab, chat),
            NotesAsk::Rewrite { rewrite } => self.notes_by_chat(tab, chat, rewrite),
            NotesAsk::Due { session, moment } => {
                let due = self.notes_due(tab, session, *moment);
                (due.unwrap_or_default(), false)
            }
        }
    }

    fn notes_read_by_chat(&self, tab: TabId, chat: Option<&str>) -> (String, bool) {
        let mut state = match self.state_for(tab, chat) {
            Ok(state) => state,
            Err(left) => return left,
        };
        let key = state.key(tab);
        match self.book(&state, tab).map(|book| book.notes(&key)) {
            Ok(notes) => {
                state.given.insert(key, Given::now(notes.version()));
                (notes::read(&notes), false)
            }
            Err(e) => (e.for_chat(&List::default()), true),
        }
    }

    fn notes_by_chat(&self, tab: TabId, chat: Option<&str>, rewrite: &Rewrite) -> (String, bool) {
        let mut state = match self.state_for(tab, chat) {
            Ok(state) => state,
            Err(left) => return left,
        };
        let key = state.key(tab);
        // The version alone can't tell two chats with the same notes apart.
        if let (Key::Chat(chat), Some(session)) = (&key, &rewrite.session)
            && !chat.eq_ignore_ascii_case(session)
        {
            return (notes::OTHER_CHAT.to_owned(), true);
        }
        let asked = (rewrite.text.as_str(), rewrite.version.as_deref());
        let done = self.rewrite(&mut state, tab, asked, Some(ByChat::Notes));
        let (known, answer) = match done {
            Ok(notes) => (notes.version(), (notes::written(&notes), false)),
            Err(ChecklistError::OtherNotes) => {
                let now = state.shown(tab).notes;
                (now.version, (notes::outdated(&now.text), true))
            }
            Err(e) => return (e.for_chat(&List::default()), true),
        };
        state.given.insert(key, Given::now(known));
        answer
    }

    /// The tab's chat may have lost what it was given, so it is given again.
    pub fn lost(&self, tab: TabId) {
        let mut state = self.state();
        let key = state.key(tab);
        state.given.remove(&key);
    }

    /// The tab's program starts again, so its chat is given the notes again, or hears that they are gone.
    pub fn starts(&self, tab: TabId) {
        let mut state = self.state();
        let key = state.key(tab);
        if let Some(given) = state.given.get_mut(&key) {
            given.again = true;
        }
    }

    /// `chat` is one of another program than Claude Code.
    pub fn of_other(&self, chat: &str) {
        self.state().others.insert(chat.to_ascii_lowercase());
    }

    /// Whether the program that starts in the tab can't be given the notes.
    pub fn by_hand(&self, tab: TabId, by_hand: bool) {
        let mut state = self.state();
        let changed = if by_hand {
            state.by_hand.insert(tab)
        } else {
            state.by_hand.remove(&tab)
        };
        if changed {
            self.host.changed(tab, &state.shown(tab), None);
        }
    }

    /// What Claude Code adds to the chat `session` in the tab by itself, if there is something it doesn't have.
    fn notes_due(&self, tab: TabId, session: &str, moment: Moment) -> Option<String> {
        let mut state = self.state();
        let book = self.book(&state, tab).ok()?;
        let own = Key::Chat(session.to_ascii_lowercase());
        let on_it = state.tabs_on(&own);
        // With its list and notes both empty the chat has nothing saved, and may still have to hear that.
        let key = if on_it.contains(&tab) {
            own
        } else if on_it.iter().any(|other| self.host.known(*other)) {
            // Another tab's chat; if it was just resumed here too, it is given them once this tab is seen on it.
            if moment == Moment::Start
                && let Some(given) = state.given.get_mut(&own)
            {
                given.again = true;
            }
            return None;
        } else if book.has(&own) {
            // Resumed here a moment ago, before the tab was seen on it.
            own
        } else {
            // After `/clear` the tab can still be on the old chat for a moment, whose notes are not this one's.
            let waits = state.at.get(&tab).is_none_or(|at| at.chat.is_none());
            waits.then_some(Key::Tab(tab))?
        };
        let notes = book.notes(&key);
        if moment == Moment::Compacting {
            state.given.remove(&key);
            return None;
        }
        if notes.is_empty() {
            // A chat that is only resumed still has the old ones, so it hears it with its next message.
            if moment == Moment::Start {
                return None;
            }
            let had = state.given.remove(&key)?;
            let takes_back = moment == Moment::Message && had.version != notes.version();
            return takes_back.then(|| notes::EMPTIED.to_owned());
        }
        let version = notes.version();
        let had = state.given.get(&key).filter(|given| !given.again);
        if moment == Moment::Message && had.is_some_and(|given| given.version == version) {
            return None;
        }
        let changed = moment == Moment::Message && had.is_some();
        state.given.insert(key, Given::now(version));
        Some(notes::given(&notes, changed))
    }

    /// `list` is the one the page showed when the user made the change.
    pub fn by_user(&self, tab: TabId, list: ListNo, change: &Change) -> Result<(), ChecklistError> {
        let mut state = self.state();
        if state.book.is_ok() && state.shown(tab).list != list {
            return Err(ChecklistError::OtherChat);
        }
        self.change(&mut state, tab, None, |list| list.apply(change))
            .map(|_| ())
    }

    /// The tool's answer, and whether it reads as an error; `chat` is the one that asks, where its program names it.
    pub fn read_by_chat(&self, tab: TabId, chat: Option<&str>) -> (String, bool) {
        self.for_chat(tab, chat, None)
    }

    pub fn changed_by_chat(
        &self,
        tab: TabId,
        chat: Option<&str>,
        changes: &Changes,
    ) -> (String, bool) {
        if changes.is_empty() {
            let text = "Nothing was asked for. Give at least one of add, tick, untick, edit or remove; read_checklist only reads.";
            return (text.to_owned(), true);
        }
        self.for_chat(tab, chat, Some(changes))
    }

    fn for_chat(
        &self,
        tab: TabId,
        chat: Option<&str>,
        changes: Option<&Changes>,
    ) -> (String, bool) {
        let mut state = match self.state_for(tab, chat) {
            Ok(state) => state,
            Err(left) => return left,
        };
        let before = state.shown(tab).items;
        let done = self.change(&mut state, tab, Some(ByChat::Checklist), |list| {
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
