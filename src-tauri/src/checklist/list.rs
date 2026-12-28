//! One chat's checklist and the changes made to it, each by the user or by the chat.

use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::hidden::one_line;

pub type ItemId = u32;

pub const MOST_ITEMS: usize = 100;
/// In characters, not bytes.
pub const MOST_TEXT: usize = 200;
pub const MOST_LABELS: usize = 8;
/// In characters, not bytes.
pub const MOST_LABEL: usize = 20;
/// Stands in a saved item of which nothing shows, so its tick and place stay the user's to remove.
const NO_WORDS: &str = "(empty)";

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

impl Text {
    pub fn clean(raw: &str) -> Result<Self, ListError> {
        let line = one_line(raw);
        match line.chars().count() {
            0 => Err(ListError::Empty),
            n if n > MOST_TEXT => Err(ListError::Long(n)),
            _ => Ok(Self(line)),
        }
    }

    /// The same for a label; no words mean no label.
    fn label(raw: &str) -> Result<Option<Self>, ListError> {
        let line = one_line(raw);
        match line.chars().count() {
            0 => Ok(None),
            n if n > MOST_LABEL => Err(ListError::LongLabel(n)),
            _ => Ok(Some(Self(line))),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether two labels are one, however each is spelled.
    pub fn is(&self, other: &Self) -> bool {
        self.0.to_lowercase() == other.0.to_lowercase()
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
    #[error("A label is at most {MOST_LABEL} characters, and this one has {0}.")]
    LongLabel(usize),
    #[error("A checklist holds at most {MOST_LABELS} different labels.")]
    Labels,
    #[error("That item is no longer in the list.")]
    Gone(ItemId),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub id: ItemId,
    pub text: Text,
    pub done: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<Text>,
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
        label: Option<Raw>,
    },
    Tick {
        id: ItemId,
        done: bool,
    },
    /// What is left out stays as it is, so nothing Claude did to it meanwhile is lost.
    Edit {
        id: ItemId,
        text: Option<Raw>,
        label: Option<Raw>,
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
    /// A list as it was saved, with its texts as they are cleaned now, since an older version may have left in what is taken out today.
    /// `None` only for one that no version could have written.
    pub fn restored(self) -> Option<Self> {
        let mut ids = HashSet::new();
        let ids_fit = self
            .items
            .iter()
            .all(|item| item.id < self.next_id && ids.insert(item.id));
        if self.items.len() > MOST_ITEMS || !ids_fit {
            return None;
        }
        let mut list = Self {
            next_id: self.next_id,
            items: Vec::with_capacity(self.items.len()),
        };
        for item in self.items {
            let text = match Text::clean(item.text.as_str()) {
                Err(ListError::Empty) => Text(NO_WORDS.to_owned()),
                text => text.ok()?,
            };
            let label = item.label.map(|label| Text::label(label.as_str()));
            // Two labels can be one now, and the list spells it as it was first.
            let label = label.transpose().ok()?.flatten().map(|l| list.spelled(l));
            list.items.push(Item {
                text,
                label,
                ..item
            });
        }
        Some(list)
    }

    /// The labels in use, each once, in the order of the items.
    pub fn labels(&self) -> Vec<&Text> {
        let mut found: Vec<&Text> = Vec::new();
        for label in self.items.iter().filter_map(|item| item.label.as_ref()) {
            if !found.iter().any(|other| other.is(label)) {
                found.push(label);
            }
        }
        found
    }

    /// The label as the list already spells it.
    pub fn spelled(&self, label: Text) -> Text {
        self.labels()
            .into_iter()
            .find(|known| known.is(&label))
            .cloned()
            .unwrap_or(label)
    }

    /// Runs one call's changes and refuses them when they bring one label too many; more can only come from two lists joined.
    pub fn within_labels(
        &mut self,
        changes: impl FnOnce(&mut Self) -> Result<(), ListError>,
    ) -> Result<(), ListError> {
        let before = self.labels().len();
        changes(self)?;
        let now = self.labels().len();
        if now > MOST_LABELS && now > before {
            return Err(ListError::Labels);
        }
        Ok(())
    }

    fn at(&self, id: ItemId) -> Result<usize, ListError> {
        self.items
            .iter()
            .position(|item| item.id == id)
            .ok_or(ListError::Gone(id))
    }

    pub fn add(&mut self, raw: &str, label: Option<&str>) -> Result<(), ListError> {
        let text = Text::clean(raw)?;
        let label = Text::label(label.unwrap_or_default())?.map(|label| self.spelled(label));
        if self.items.len() >= MOST_ITEMS {
            return Err(ListError::Full);
        }
        self.items.push(Item {
            id: self.next_id,
            text,
            done: false,
            label,
        });
        self.next_id += 1;
        Ok(())
    }

    pub fn tick(&mut self, id: ItemId, done: bool) -> Result<(), ListError> {
        let at = self.at(id)?;
        self.items[at].done = done;
        Ok(())
    }

    pub fn edit(
        &mut self,
        id: ItemId,
        text: Option<&str>,
        label: Option<&str>,
    ) -> Result<(), ListError> {
        let at = self.at(id)?;
        if let Some(text) = text {
            self.items[at].text = Text::clean(text)?;
        }
        if let Some(label) = label {
            // Its own label doesn't count, so the last item with one can have it spelled anew.
            self.items[at].label = None;
            self.items[at].label = Text::label(label)?.map(|label| self.spelled(label));
        }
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
        self.within_labels(|list| list.make(change))
    }

    fn make(&mut self, change: &Change) -> Result<(), ListError> {
        let given = |raw: &'_ Option<Raw>| raw.as_ref().map(|raw| raw.0.clone());
        match change {
            Change::Add { text, label } => self.add(&text.0, given(label).as_deref()),
            Change::Tick { id, done } => self.tick(*id, *done),
            Change::Edit { id, text, label } => {
                self.edit(*id, given(text).as_deref(), given(label).as_deref())
            }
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
            list.add(text, None).unwrap();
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
        assert_eq!(full.add("one more", None), Err(ListError::Full));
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
        list.add("four", None).unwrap();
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
            label: Some(Raw("FAKE-LABEL".to_owned())),
        };

        assert!(!format!("{list:?} {change:?}").contains("FAKE"));
    }

    fn labelled(list: &List) -> Vec<Option<&str>> {
        list.items
            .iter()
            .map(|i| i.label.as_ref().map(Text::as_str))
            .collect()
    }

    #[test]
    fn a_label_is_one_short_line_and_spelled_as_it_was_first() {
        let mut list = List::default();
        list.add("one", Some(" to\r\n test\u{202E} ")).unwrap();
        list.add("two", Some("To Test")).unwrap();
        list.add("three", Some(" \u{200B}")).unwrap();
        list.add("four", None).unwrap();
        assert_eq!(
            labelled(&list),
            [Some("to test"), Some("to test"), None, None]
        );

        let long = "é".repeat(MOST_LABEL + 1);
        assert_eq!(
            list.add("five", Some(&long)),
            Err(ListError::LongLabel(MOST_LABEL + 1))
        );
        assert!(list.edit(4, None, Some(&long[2..])).is_ok());
        // The only item with a label can have it spelled anew.
        list.edit(4, None, Some("Bug")).unwrap();
        list.edit(4, None, Some("bug")).unwrap();
        list.edit(1, None, Some("")).unwrap();
        assert_eq!(labelled(&list), [None, Some("to test"), None, Some("bug")]);
    }

    #[test]
    fn an_edit_leaves_what_it_does_not_name() {
        let mut list = List::default();
        list.add("one", Some("bug")).unwrap();
        list.tick(1, true).unwrap();

        list.edit(1, Some("uno"), None).unwrap();
        assert_eq!(labelled(&list), [Some("bug")]);
        list.edit(1, None, Some("question")).unwrap();

        assert_eq!(list.items[0].text.as_str(), "uno");
        assert!(list.items[0].done);
    }

    #[test]
    fn a_ninth_label_is_refused_and_a_joined_list_with_more_still_works() {
        let mut list = List::default();
        let add = |n: usize| Change::Add {
            text: Raw("x".to_owned()),
            label: Some(Raw(format!("label {n}"))),
        };
        for n in 0..MOST_LABELS {
            list.apply(&add(n)).unwrap();
        }
        assert_eq!(list.clone().apply(&add(0)), Ok(()));
        assert_eq!(list.clone().apply(&add(9)), Err(ListError::Labels));

        // Two lists joined can hold more, and only a new one more is refused.
        list.add("x", Some("label 9")).unwrap();
        assert_eq!(list.apply(&Change::Tick { id: 1, done: true }), Ok(()));
        assert_eq!(list.apply(&add(10)), Err(ListError::Labels));
    }
}
