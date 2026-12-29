//! Every checklist with its notes, by the chat it belongs to or the tab it waits with.

use std::collections::{BTreeMap, HashSet};

use crate::checklist::days::{Clock, Day};
use crate::checklist::list::{Item, ItemId, List, MOST_ITEMS};
use crate::checklist::notes::Notes;
use crate::saved::TabId;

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

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Kept {
    pub items: Vec<Item>,
    pub notes: Notes,
    /// The days counted since no tab has the chat open; none while one has.
    pub closed: Option<u32>,
}

impl Kept {
    fn is_empty(&self) -> bool {
        self.items.is_empty() && self.notes.is_empty()
    }

    /// Changes whenever something is put to it or taken from it.
    fn size(&self) -> (usize, usize) {
        (self.items.len(), self.notes.len())
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Book {
    /// One count for all lists, so a number names one item only, in whichever chat it is asked for.
    pub next_id: ItemId,
    pub clock: Clock,
    /// None of them empty.
    pub lists: BTreeMap<Key, Kept>,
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

    pub fn notes(&self, key: &Key) -> Notes {
        self.lists
            .get(key)
            .map_or_else(Notes::default, |kept| kept.notes.clone())
    }

    pub fn size(&self, key: &Key) -> (usize, usize) {
        self.lists.get(key).map_or((0, 0), Kept::size)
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
        let notes = self.notes(&key);
        self.keep(key, list.items, notes);
    }

    pub fn put_notes(&mut self, key: Key, notes: Notes) {
        let items = self.items(&key).to_vec();
        self.keep(key, items, notes);
    }

    fn keep(&mut self, key: Key, items: Vec<Item>, notes: Notes) {
        let kept = Kept {
            items,
            notes,
            closed: None,
        };
        if kept.is_empty() {
            self.lists.remove(&key);
        } else {
            self.lists.insert(key, kept);
        }
    }

    /// Gives what `from` has to `to`; whether `to` had nothing, so it goes on as it was.
    pub fn hand_over(&mut self, from: &Key, to: &Key) -> bool {
        let Some(mut moving) = self.lists.remove(from) else {
            return !self.has(to);
        };
        let Some(there) = self.lists.get_mut(to) else {
            self.lists.insert(to.clone(), moving);
            return true;
        };
        let known = List {
            next_id: self.next_id,
            items: there.items.clone(),
        };
        // What doesn't fit stays whole and waits for a chat with room, the items and the notes each for themselves.
        if there.items.len() + moving.items.len() <= MOST_ITEMS {
            for item in std::mem::take(&mut moving.items) {
                let id = self.next_id;
                self.next_id += 1;
                let label = item.label.map(|label| known.spelled(label));
                there.items.push(Item { id, label, ..item });
            }
        }
        if let Some(joined) = there.notes.joined(&moving.notes) {
            there.notes = joined;
            moving.notes = Notes::default();
        }
        if !moving.is_empty() {
            self.lists.insert(from.clone(), moving);
        }
        false
    }

    /// Drops the lists that waited with a tab that is gone.
    pub fn keep_waiting(&mut self, stays: impl Fn(TabId) -> bool) {
        self.lists.retain(|key, _| match key {
            Key::Tab(tab) => stays(*tab),
            Key::Chat(_) => true,
        });
    }

    /// Counts the days each chat has been open in no tab, and drops the lists that were kept long enough.
    pub fn count(&mut self, open: &HashSet<String>, today: Day) {
        let passed = self.clock.passed(today);
        self.lists.retain(|key, kept| {
            let Key::Chat(chat) = key else { return true };
            kept.closed = (!open.contains(chat)).then(|| {
                // Counted from the look that first finds it closed, never from before.
                kept.closed.map_or(0, |days| days.saturating_add(passed))
            });
            kept.closed.is_none_or(|days| days <= DAYS_KEPT)
        });
    }
}
