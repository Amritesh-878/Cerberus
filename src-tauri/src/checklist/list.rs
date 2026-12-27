//! One tab's checklist and the changes made to it, each by the user or by the tab's chat.

use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};

pub type ItemId = u32;

pub const MOST_ITEMS: usize = 100;
/// In characters, not bytes.
pub const MOST_TEXT: usize = 200;

/// Text as the chat or the page sent it; it never prints in a debug line, a panic or an error.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Raw(pub String);

impl fmt::Debug for Raw {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<text>")
    }
}

/// An item's words: one line, no control characters, within the limit.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Text(String);

impl fmt::Debug for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<text>")
    }
}

/// Characters that show nothing or turn the text around, so what is on screen is what the chat reads.
fn hides(c: char) -> bool {
    matches!(
        c,
        '\u{061C}'
            | '\u{200B}'
            | '\u{200E}'
            | '\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2069}'
            | '\u{FEFF}'
            | '\u{E0000}'..='\u{E007F}'
    )
}

impl Text {
    pub fn clean(raw: &str) -> Result<Self, ListError> {
        let spaced: String = raw
            .chars()
            .filter(|&c| !hides(c))
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let line = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
        match line.chars().count() {
            0 => Err(ListError::Empty),
            n if n > MOST_TEXT => Err(ListError::Long(n)),
            _ => Ok(Self(line)),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What the user reads when a change is refused; it never holds an item's text.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ListError {
    #[error("An item needs some text.")]
    Empty,
    #[error("An item is at most {MOST_TEXT} characters, and this one has {0}.")]
    Long(usize),
    #[error("A checklist holds at most {MOST_ITEMS} items.")]
    Full,
    #[error("That item is no longer in the list.")]
    Gone(ItemId),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub id: ItemId,
    pub text: Text,
    pub done: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct List {
    /// Never goes back, so an id a chat still remembers can't name another item.
    pub next_id: ItemId,
    pub items: Vec<Item>,
}

impl Default for List {
    fn default() -> Self {
        Self {
            next_id: 1,
            items: Vec::new(),
        }
    }
}

/// One change by the user, about the items it names and never the whole list.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Change {
    Add {
        text: Raw,
    },
    Tick {
        id: ItemId,
        done: bool,
    },
    Edit {
        id: ItemId,
        text: Raw,
    },
    /// In front of `before`, or to the end.
    Move {
        id: ItemId,
        before: Option<ItemId>,
    },
    Remove {
        id: ItemId,
    },
    /// The items the user saw ticked; one ticked since stays.
    Clear {
        ids: Vec<ItemId>,
    },
}

impl List {
    /// Whether a list read from the file is one this app could have written.
    pub fn is_whole(&self) -> bool {
        let mut ids = HashSet::new();
        self.items.len() <= MOST_ITEMS
            && self.items.iter().all(|item| {
                item.id < self.next_id
                    && ids.insert(item.id)
                    && Text::clean(item.text.as_str()).as_ref() == Ok(&item.text)
            })
    }

    fn at(&self, id: ItemId) -> Result<usize, ListError> {
        self.items
            .iter()
            .position(|item| item.id == id)
            .ok_or(ListError::Gone(id))
    }

    pub fn add(&mut self, raw: &str) -> Result<(), ListError> {
        let text = Text::clean(raw)?;
        if self.items.len() >= MOST_ITEMS {
            return Err(ListError::Full);
        }
        self.items.push(Item {
            id: self.next_id,
            text,
            done: false,
        });
        self.next_id += 1;
        Ok(())
    }

    pub fn tick(&mut self, id: ItemId, done: bool) -> Result<(), ListError> {
        let at = self.at(id)?;
        self.items[at].done = done;
        Ok(())
    }

    pub fn edit(&mut self, id: ItemId, raw: &str) -> Result<(), ListError> {
        let at = self.at(id)?;
        self.items[at].text = Text::clean(raw)?;
        Ok(())
    }

    pub fn remove(&mut self, id: ItemId) -> Result<(), ListError> {
        let at = self.at(id)?;
        self.items.remove(at);
        Ok(())
    }

    fn put_before(&mut self, id: ItemId, before: Option<ItemId>) -> Result<(), ListError> {
        if before == Some(id) {
            return Ok(());
        }
        let item = self.items.remove(self.at(id)?);
        // The item it was dropped on can be gone by now; the end is then as good a place as any.
        let to = before
            .and_then(|b| self.at(b).ok())
            .unwrap_or(self.items.len());
        self.items.insert(to, item);
        Ok(())
    }

    pub fn apply(&mut self, change: &Change) -> Result<(), ListError> {
        match change {
            Change::Add { text } => self.add(&text.0),
            Change::Tick { id, done } => self.tick(*id, *done),
            Change::Edit { id, text } => self.edit(*id, &text.0),
            Change::Move { id, before } => self.put_before(*id, *before),
            Change::Remove { id } => {
                // Gone already is what was asked for.
                self.items.retain(|item| item.id != *id);
                Ok(())
            }
            Change::Clear { ids } => {
                self.items
                    .retain(|item| !(item.done && ids.contains(&item.id)));
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn list(texts: &[&str]) -> List {
        let mut list = List::default();
        for text in texts {
            list.add(text).unwrap();
        }
        list
    }

    fn ids(list: &List) -> Vec<ItemId> {
        list.items.iter().map(|i| i.id).collect()
    }

    #[test]
    fn an_item_is_one_line_with_nothing_hidden_in_it() {
        let text = Text::clean("  a\r\nb\tc\u{1b}[31m \u{202E}d\u{200B}\u{E0041}  ").unwrap();

        assert_eq!(text.as_str(), "a b c [31m d");
        assert_eq!(Text::clean("<b>x</b>").unwrap().as_str(), "<b>x</b>");
        assert_eq!(Text::clean(" \n\u{200B} "), Err(ListError::Empty));
    }

    #[test]
    fn length_and_number_are_limited() {
        assert!(Text::clean(&"é".repeat(MOST_TEXT)).is_ok());
        assert_eq!(
            Text::clean(&"é".repeat(MOST_TEXT + 1)),
            Err(ListError::Long(MOST_TEXT + 1))
        );
        let mut full = list(&vec!["x"; MOST_ITEMS]);
        assert_eq!(full.add("one more"), Err(ListError::Full));
        assert_eq!(full.items.len(), MOST_ITEMS);
    }

    #[test]
    fn a_number_keeps_its_item_when_others_go_or_move_and_is_never_used_again() {
        let mut list = list(&["one", "two", "three"]);

        list.apply(&Change::Remove { id: 1 }).unwrap();
        list.apply(&Change::Move {
            id: 3,
            before: Some(2),
        })
        .unwrap();
        list.apply(&Change::Tick { id: 3, done: true }).unwrap();
        assert_eq!(ids(&list), [3, 2]);
        assert_eq!(list.items[0].text.as_str(), "three");
        assert!(list.items[0].done && !list.items[1].done);

        list.apply(&Change::Remove { id: 3 }).unwrap();
        list.add("four").unwrap();
        assert_eq!(ids(&list), [2, 4]);
        assert_eq!(list.tick(3, true), Err(ListError::Gone(3)));
    }

    #[test]
    fn clearing_leaves_what_was_ticked_after_the_user_looked() {
        let mut list = list(&["seen", "ticked since", "open"]);
        list.tick(1, true).unwrap();
        list.tick(2, true).unwrap();

        list.apply(&Change::Clear { ids: vec![1, 3] }).unwrap();

        assert_eq!(ids(&list), [2, 3]);
    }

    #[test]
    fn a_move_past_an_item_that_is_gone_goes_to_the_end() {
        let mut list = list(&["a", "b", "c"]);

        list.apply(&Change::Move {
            id: 1,
            before: Some(9),
        })
        .unwrap();

        assert_eq!(ids(&list), [2, 3, 1]);
    }

    #[test]
    fn text_never_prints() {
        let list = list(&["FAKE-SECRET"]);
        let change = Change::Add {
            text: Raw("FAKE-SECRET".to_owned()),
        };

        assert!(!format!("{list:?} {change:?}").contains("FAKE"));
    }
}
