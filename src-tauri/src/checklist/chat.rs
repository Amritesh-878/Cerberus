//! The checklist as a tab's chat reads and changes it: numbers and text in, plain sentences out.

use serde::{Deserialize, Serialize};

use crate::checklist::list::{Item, ItemId, List, ListError, MOST_ITEMS, MOST_TEXT, Raw};

/// What `update_checklist` was called with; all of it is applied or none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Changes {
    pub add: Vec<Raw>,
    pub tick: Vec<ItemId>,
    pub untick: Vec<ItemId>,
    pub edit: Vec<Edit>,
    pub remove: Vec<ItemId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub id: ItemId,
    pub text: Raw,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }

    /// Adds come last, so removing in the same call makes room for them.
    pub fn apply(&self, list: &mut List) -> Result<(), ListError> {
        for edit in &self.edit {
            list.edit(edit.id, &edit.text.0)?;
        }
        for &id in &self.tick {
            list.tick(id, true)?;
        }
        for &id in &self.untick {
            list.tick(id, false)?;
        }
        for &id in &self.remove {
            list.remove(id)?;
        }
        for text in &self.add {
            list.add(&text.0)?;
        }
        Ok(())
    }
}

/// Why a change by the chat was refused and what to do instead, with no item's text in it.
pub fn refusal(error: &ListError) -> String {
    match error {
        ListError::Empty => {
            "An item needs some text. Nothing was changed. Send the text, or use remove.".to_owned()
        }
        ListError::Long(n) => format!(
            "An item is at most {MOST_TEXT} characters and one of these has {n}. Nothing was changed. Shorten it, or split it into two items."
        ),
        ListError::Full => format!(
            "A checklist holds at most {MOST_ITEMS} items. Nothing was changed. Remove finished items in the same call, or join some."
        ),
        ListError::Gone(id) => format!(
            "There is no item {id}; the user may have removed it. Nothing was changed. Call read_checklist for the current numbers."
        ),
    }
}

/// Every item with its number, one per line.
pub fn shown(items: &[Item]) -> String {
    if items.is_empty() {
        return "The checklist is empty.".to_owned();
    }
    let done = items.iter().filter(|i| i.done).count();
    let mut text = format!("{done} of {} ticked. Number, tick, text:", items.len());
    for item in items {
        let tick = if item.done { "x" } else { " " };
        text.push_str(&format!("\n{} [{tick}] {}", item.id, item.text.as_str()));
    }
    text
}

/// What the user changed since the chat last saw the list, by item number.
pub fn news(seen: &[Item], now: &[Item]) -> Option<String> {
    let before = |id: ItemId| seen.iter().find(|i| i.id == id);
    let numbers = |label: &str, ids: Vec<ItemId>| {
        let ids: Vec<String> = ids.iter().map(ToString::to_string).collect();
        (!ids.is_empty()).then(|| format!("{label} {}", ids.join(", ")))
    };
    let changed = |differs: &dyn Fn(&Item, &Item) -> bool| -> Vec<ItemId> {
        now.iter()
            .filter(|i| before(i.id).is_some_and(|was| differs(was, i)))
            .map(|i| i.id)
            .collect()
    };
    let is_in = |items: &[Item], id: ItemId| items.iter().any(|i| i.id == id);
    let kept = |items: &[Item], other: &[Item]| -> Vec<ItemId> {
        items
            .iter()
            .map(|i| i.id)
            .filter(|&id| is_in(other, id))
            .collect()
    };
    let added = now.iter().map(|i| i.id).filter(|&id| !is_in(seen, id));
    let removed = seen.iter().map(|i| i.id).filter(|&id| !is_in(now, id));
    let parts: Vec<String> = [
        numbers("added", added.collect()),
        numbers("ticked", changed(&|was, is| !was.done && is.done)),
        numbers("unticked", changed(&|was, is| was.done && !is.done)),
        numbers("reworded", changed(&|was, is| was.text != is.text)),
        numbers("removed", removed.collect()),
        (kept(seen, now) != kept(now, seen)).then(|| "changed the order".to_owned()),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| {
        format!(
            "Since this tab's chat last looked, the user {}.",
            parts.join("; ")
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checklist::list::Change;

    fn list(texts: &[&str]) -> List {
        let mut list = List::default();
        for text in texts {
            list.add(text).unwrap();
        }
        list
    }

    #[test]
    fn one_call_does_every_kind_of_change() {
        let mut list = list(&["one", "two", "three"]);
        list.tick(2, true).unwrap();
        let changes: Changes = serde_json::from_value(serde_json::json!({
            "add": ["four"], "tick": [1], "untick": [2],
            "edit": [{"id": 1, "text": "ONE"}], "remove": [3]
        }))
        .unwrap();

        changes.apply(&mut list).unwrap();

        assert_eq!(
            shown(&list.items),
            "1 of 3 ticked. Number, tick, text:\n1 [x] ONE\n2 [ ] two\n4 [ ] four"
        );
    }

    #[test]
    fn news_names_each_thing_the_user_did() {
        let mut now = list(&["a", "b", "c", "d"]);
        let seen = now.items.clone();
        assert_eq!(news(&seen, &now.items), None);

        now.tick(1, true).unwrap();
        now.edit(2, "B").unwrap();
        now.remove(3).unwrap();
        now.add("e").unwrap();
        now.apply(&Change::Move {
            id: 4,
            before: Some(1),
        })
        .unwrap();

        assert_eq!(
            news(&seen, &now.items).unwrap(),
            "Since this tab's chat last looked, the user added 5; ticked 1; reworded 2; removed 3; changed the order."
        );
    }

    #[test]
    fn a_refusal_says_what_to_do_and_never_the_text() {
        let mut list = list(&["a"]);
        let long = Changes {
            add: vec![Raw("FAKE-SECRET ".repeat(30))],
            ..Changes::default()
        };

        let long = refusal(&long.apply(&mut list).unwrap_err());
        let gone = refusal(&list.tick(9, true).unwrap_err());

        assert!(long.contains("Shorten it") && !long.contains("FAKE"));
        assert!(gone.contains("no item 9") && gone.contains("read_checklist"));
    }
}
