//! Which Claude chats an Antigravity chat may wait for and read. What it reads goes to Google, so each needs a message that the user approved. In memory only.

use crate::saved::TabId;

/// A chat in a tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub tab: TabId,
    pub chat: String,
}

impl Place {
    fn is(&self, tab: TabId, chat: &str) -> bool {
        self.tab == tab && self.chat.eq_ignore_ascii_case(chat)
    }
}

/// What one approved message lets its Antigravity chat read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    /// The Antigravity chat.
    pub by: Place,
    /// The Claude chat.
    pub of: Place,
    /// When its newest message was approved, in Unix milliseconds; an earlier reply is no answer to it.
    pub since: u64,
}

impl Reading {
    fn is_same_pair(&self, other: &Self) -> bool {
        self.by.is(other.by.tab, &other.by.chat) && self.of.is(other.of.tab, &other.of.chat)
    }
}

#[derive(Default)]
pub struct Readers(Vec<Reading>);

impl Readers {
    pub fn allow(&mut self, reading: Reading) {
        self.0.retain(|r| !r.is_same_pair(&reading));
        self.0.push(reading);
    }

    /// Holds back what an earlier message of the same pair allows, and gives its time.
    pub fn hold(&mut self, newer: &Reading) -> Option<u64> {
        let held = self.0.iter_mut().find(|r| r.is_same_pair(newer))?;
        Some(std::mem::replace(&mut held.since, u64::MAX))
    }

    /// The newer message did not arrive, so the earlier one counts again if nothing ended it meanwhile.
    pub fn let_go(&mut self, newer: &Reading, before: Option<u64>) {
        let held = self.0.iter_mut().find(|r| r.is_same_pair(newer));
        if let (Some(held), Some(since)) = (held, before) {
            held.since = since;
        }
    }

    pub fn find(&self, (tab, chat): (TabId, &str), of: TabId) -> Option<&Reading> {
        self.0.iter().find(|r| r.by.is(tab, chat) && r.of.tab == of)
    }

    /// The Antigravity tab shows this chat now, `None` for one it can't be on.
    pub fn reader_on(&mut self, tab: TabId, chat: Option<&str>) {
        self.0
            .retain(|r| r.by.tab != tab || chat.is_some_and(|chat| r.by.is(tab, chat)));
    }

    /// The Claude tab is on this chat now.
    pub fn read_on(&mut self, tab: TabId, chat: &str) {
        self.0.retain(|r| r.of.tab != tab || r.of.is(tab, chat));
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(by: (TabId, &str), of: (TabId, &str), since: u64) -> Reading {
        let place = |(tab, chat): (TabId, &str)| Place {
            tab,
            chat: chat.to_owned(),
        };
        Reading {
            by: place(by),
            of: place(of),
            since,
        }
    }

    fn since(readers: &Readers, by: (TabId, &str), of: TabId) -> Option<u64> {
        readers.find(by, of).map(|r| r.since)
    }

    #[test]
    fn a_reading_is_for_one_pair_of_chats_and_the_newest_message_counts() {
        let mut readers = Readers::default();
        readers.allow(reading((5, "g"), (2, "c"), 10));
        readers.allow(reading((5, "G"), (2, "C"), 20));
        readers.allow(reading((6, "h"), (2, "c"), 30));

        assert_eq!(since(&readers, (5, "G"), 2), Some(20));
        assert_eq!(since(&readers, (6, "h"), 2), Some(30));
        assert_eq!(since(&readers, (5, "h"), 2), None);
        assert_eq!(since(&readers, (5, "g"), 3), None);
        assert_eq!(readers.0.len(), 2);
    }

    #[test]
    fn an_earlier_message_allows_nothing_while_a_newer_one_is_under_way() {
        let newer = reading((5, "G"), (2, "c"), 20);
        let mut readers = Readers::default();
        assert_eq!(readers.hold(&newer), None);
        readers.let_go(&newer, None);
        assert_eq!(since(&readers, (5, "g"), 2), None);

        readers.allow(reading((5, "g"), (2, "c"), 10));
        let before = readers.hold(&newer);
        assert_eq!(since(&readers, (5, "g"), 2), Some(u64::MAX));
        readers.let_go(&newer, before);
        assert_eq!(since(&readers, (5, "g"), 2), Some(10));

        let before = readers.hold(&newer);
        readers.read_on(2, "other");
        readers.let_go(&newer, before);
        assert_eq!(since(&readers, (5, "g"), 2), None);
    }

    #[test]
    fn it_ends_once_either_tab_goes_on_and_does_not_come_back() {
        let both = || {
            let mut readers = Readers::default();
            readers.allow(reading((5, "g"), (2, "c"), 10));
            readers.allow(reading((6, "h"), (3, "d"), 10));
            readers
        };

        for chat in [Some("other"), None] {
            let mut readers = both();
            readers.reader_on(5, Some("g"));
            assert!(since(&readers, (5, "g"), 2).is_some());
            readers.reader_on(5, chat);
            readers.reader_on(5, Some("g"));
            assert_eq!(since(&readers, (5, "g"), 2), None);
            assert!(since(&readers, (6, "h"), 3).is_some());
        }
        let mut readers = both();
        readers.read_on(2, "c");
        assert!(since(&readers, (5, "g"), 2).is_some());
        readers.read_on(2, "other");
        readers.read_on(2, "c");
        assert_eq!(since(&readers, (5, "g"), 2), None);
        assert!(since(&readers, (6, "h"), 3).is_some());
    }
}
