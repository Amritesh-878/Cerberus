//! The checklist each tab keeps: changed by the user and by the tab's chat, saved in `checklists.json`.

pub mod app;
pub mod chat;
pub mod list;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize, Serializer};

use crate::checklist::chat::Changes;
use crate::checklist::list::{Change, Item, List, ListError};
use crate::live::settings::replace;
use crate::saved::{TabId, set_aside};

pub const FILE_NAME: &str = "checklists.json";
const VERSION: u64 = 1;

#[derive(Debug, thiserror::Error)]
pub enum ChecklistError {
    #[error(transparent)]
    List(#[from] ListError),
    #[error("{0}")]
    Off(String),
    #[error("This tab isn't saved, so it has no checklist.")]
    NoTab,
    #[error("The checklist could not be saved: {0}.")]
    Io(ErrorKind),
}

impl Serialize for ChecklistError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl ChecklistError {
    /// The same for the chat, with what to do instead.
    fn for_chat(&self) -> String {
        match self {
            Self::List(e) => chat::refusal(e),
            Self::Off(_) | Self::NoTab => {
                format!("{self} Nothing was changed. Tell the user, and carry on without it.")
            }
            Self::Io(_) => {
                format!("{self} Nothing was changed. Try once more, then tell the user.")
            }
        }
    }
}

/// Which tabs a list can belong to, as the saved tabs were read at start.
pub enum Tabs {
    Saved(HashSet<TabId>),
    /// There was no tabs file to read, so ids start over and an old list could land on a new tab.
    StartedOver,
    /// Nothing is saved this run, so no id can be trusted.
    Unavailable,
}

type Lists = BTreeMap<TabId, List>;

#[derive(Serialize)]
struct Written<'a> {
    version: u64,
    tabs: &'a Lists,
}

#[derive(Deserialize)]
struct Read {
    tabs: Lists,
}

#[derive(Deserialize)]
struct Version {
    version: u64,
}

struct State {
    /// Or why there are none this run.
    lists: Result<Lists, String>,
    /// What each tab's chat was last shown, in memory only.
    seen: HashMap<TabId, Vec<Item>>,
    /// A closed tab's list is still in the file, because it could not be written.
    owed: bool,
}

/// What the page shows at its start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct View {
    pub lists: BTreeMap<TabId, Vec<Item>>,
    /// An old file was set aside.
    pub notice: Option<String>,
    /// Why checklists are off this run.
    pub off: Option<String>,
}

type Sink = Box<dyn Fn(TabId, &[Item]) + Send + Sync>;
type Known = Box<dyn Fn(TabId) -> bool + Send + Sync>;

pub struct Checklists {
    path: PathBuf,
    notice: Option<String>,
    state: Mutex<State>,
    /// Whether a tab is saved now; asked under the lock, so no late change brings a closed tab's list back.
    known: Known,
    changed: Sink,
}

enum Found {
    Lists(Lists),
    Broken,
    Newer,
}

/// Says only what is wrong, since a reader's own error would quote the file.
fn parse(bytes: &[u8]) -> Found {
    match serde_json::from_slice::<Version>(bytes) {
        Ok(Version { version }) if version > VERSION => Found::Newer,
        Ok(Version { version: VERSION }) => match serde_json::from_slice::<Read>(bytes) {
            Ok(read) if read.tabs.values().all(List::is_whole) => Found::Lists(read.tabs),
            _ => Found::Broken,
        },
        _ => Found::Broken,
    }
}

fn load(path: &Path, tabs: &Tabs) -> (Result<Lists, String>, Option<String>) {
    let off = |why: &str| (Err(why.to_owned()), None);
    if matches!(tabs, Tabs::Unavailable) {
        return off("Checklists are off, because the saved tabs could not be opened.");
    }
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return (Ok(Lists::new()), None),
        Err(e) => {
            eprintln!("checklists: could not read the file: {}", e.kind());
            return off("Checklists are off, because their file could not be read.");
        }
    };
    let why = match (parse(&bytes), tabs) {
        (Found::Newer, _) => {
            return off("A newer Cerberus saved the checklists. Update Cerberus to use them.");
        }
        (Found::Lists(lists), Tabs::Saved(_)) => return (Ok(lists), None),
        (Found::Lists(_), _) => "Your saved tabs are gone, so the checklists start empty.",
        (Found::Broken, _) => "The saved checklists could not be read, so they start empty.",
    };
    match set_aside(path) {
        Ok(kept) => {
            let notice = format!("{why} The old file is kept as {kept}.");
            (Ok(Lists::new()), Some(notice))
        }
        Err(e) => {
            eprintln!("checklists: could not set the file aside: {}", e.kind());
            off("Checklists are off, because their file could not be read or moved.")
        }
    }
}

// A crash mid-write leaves only the temporary file broken.
fn write(path: &Path, tabs: &Lists) -> io::Result<()> {
    let bytes = serde_json::to_vec(&Written {
        version: VERSION,
        tabs,
    })?;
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

impl Checklists {
    /// Never fails: a file that can't be used leaves checklists off or empty, and `View` says why.
    pub fn open(
        path: &Path,
        tabs: &Tabs,
        known: impl Fn(TabId) -> bool + Send + Sync + 'static,
        changed: impl Fn(TabId, &[Item]) + Send + Sync + 'static,
    ) -> Self {
        let (lists, notice) = load(path, tabs);
        let checklists = Self {
            path: path.to_owned(),
            notice,
            state: Mutex::new(State {
                lists,
                seen: HashMap::new(),
                owed: false,
            }),
            known: Box::new(known),
            changed: Box::new(changed),
        };
        if let Tabs::Saved(ids) = tabs {
            checklists.keep(ids);
        }
        checklists
    }

    // A panicked holder leaves the lists whole, so poisoning is not a reason to fail.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn view(&self) -> View {
        let state = self.state();
        let items = |lists: &Lists| {
            let items = lists.iter().map(|(tab, list)| (*tab, list.items.clone()));
            items.collect()
        };
        View {
            lists: state.lists.as_ref().map(items).unwrap_or_default(),
            notice: self.notice.clone(),
            off: state.lists.as_ref().err().cloned(),
        }
    }

    /// Drops the lists of tabs that are gone from the tabs file, which holds `on_disk`, and from the window.
    pub fn keep(&self, on_disk: &HashSet<TabId>) {
        let mut state = self.state();
        let State { lists, seen, owed } = &mut *state;
        let Ok(lists) = lists else { return };
        let stays = |tab: &TabId| on_disk.contains(tab) || (self.known)(*tab);
        seen.retain(|tab, _| stays(tab));
        let before = lists.len();
        lists.retain(|tab, _| stays(tab));
        if lists.len() == before && !*owed {
            return;
        }
        let written = write(&self.path, lists);
        *owed = written.is_err();
        if let Err(e) = written {
            // Tried again at the next save of the tabs, and at the next start.
            eprintln!(
                "checklists: a closed tab's list is still saved: {}",
                e.kind()
            );
        }
    }

    /// One change at a time: worked out on a copy, saved, then shown, so a failure leaves everything as it was.
    fn change(
        &self,
        state: &mut State,
        tab: TabId,
        edit: impl FnOnce(&mut List) -> Result<(), ListError>,
    ) -> Result<Vec<Item>, ChecklistError> {
        let lists = match &mut state.lists {
            Ok(lists) => lists,
            Err(why) => return Err(ChecklistError::Off(why.clone())),
        };
        if !(self.known)(tab) {
            return Err(ChecklistError::NoTab);
        }
        let mut next = lists.get(&tab).cloned().unwrap_or_default();
        edit(&mut next)?;
        let items = next.items.clone();
        if lists.get(&tab).map_or(&List::default(), |now| now) != &next {
            let mut all = lists.clone();
            all.insert(tab, next);
            write(&self.path, &all).map_err(|e| ChecklistError::Io(e.kind()))?;
            *lists = all;
            state.owed = false;
            // Under the lock, so the page hears changes in the order they were made.
            (self.changed)(tab, &items);
        }
        Ok(items)
    }

    pub fn by_user(&self, tab: TabId, change: &Change) -> Result<(), ChecklistError> {
        self.change(&mut self.state(), tab, |list| list.apply(change))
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
        let before = match &state.lists {
            Ok(lists) => lists.get(&tab).map_or_else(Vec::new, |l| l.items.clone()),
            Err(_) => Vec::new(),
        };
        let done = self.change(&mut state, tab, |list| {
            changes.map_or(Ok(()), |changes| changes.apply(list))
        });
        let items = match done {
            Ok(items) => items,
            Err(e) => return (e.for_chat(), true),
        };
        let mut text = chat::shown(&items);
        if let Some(news) = state
            .seen
            .insert(tab, items)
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
mod tests;
