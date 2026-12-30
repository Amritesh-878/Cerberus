//! The checklist as a chat reads and changes it: numbers and text in, plain sentences out.

use serde::{Deserialize, Serialize};

use crate::checklist::list::{
    Item, ItemId, List, ListError, MOST_ITEMS, MOST_LABEL, MOST_LABELS, MOST_TEXT, Raw,
};

/// What a chat hears that asks in a tab which shows another one by now.
pub const LEFT: &str =
    "Nothing was done: this tab has gone on to another chat. Try again in a moment.";

/// What `update_checklist` was called with; all of it is applied or none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Changes {
    pub add: Vec<Add>,
    pub tick: Vec<ItemId>,
    pub untick: Vec<ItemId>,
    pub edit: Vec<Edit>,
    pub remove: Vec<ItemId>,
}

/// An item to add: its text alone, or with a label.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Add {
    Text(Raw),
    Labelled(Labelled),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Labelled {
    pub text: Raw,
    pub label: Option<Raw>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub id: ItemId,
    pub text: Option<Raw>,
    /// Empty takes the label off.
    pub label: Option<Raw>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }

    /// Adds come last, so removing in the same call makes room for them.
    pub fn apply(&self, list: &mut List) -> Result<(), ListError> {
        list.within_labels(|list| self.make(list))
    }

    fn make(&self, list: &mut List) -> Result<(), ListError> {
        let words = |raw: &'_ Option<Raw>| raw.as_ref().map(|raw| raw.0.clone());
        for edit in &self.edit {
            let (text, label) = (words(&edit.text), words(&edit.label));
            list.edit(edit.id, text.as_deref(), label.as_deref())?;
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
        for add in &self.add {
            match add {
                Add::Text(text) => list.add(&text.0, None)?,
                Add::Labelled(Labelled { text, label }) => {
                    list.add(&text.0, words(label).as_deref())?;
                }
            }
        }
        Ok(())
    }
}

/// Why a change by the chat was refused and what to do instead, with no item's text in it; `now` is the list as it still is.
pub fn refusal(error: &ListError, now: &List) -> String {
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
        ListError::LongLabel(n) => format!(
            "A label is at most {MOST_LABEL} characters and one of these has {n}. Nothing was changed. Shorten it."
        ),
        ListError::Labels => {
            let labels: Vec<_> = now.labels().iter().map(|l| l.as_str()).collect();
            let known = if labels.is_empty() {
                "none yet".to_owned()
            } else {
                labels.join(", ")
            };
            format!(
                "A checklist holds at most {MOST_LABELS} different labels. Nothing was changed. In use: {known}. Use one of them, or none."
            )
        }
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
    let label = if items.iter().any(|i| i.label.is_some()) {
        " {label},"
    } else {
        ""
    };
    let mut text = format!(
        "{done} of {} ticked. Number, tick,{label} text:",
        items.len()
    );
    for item in items {
        let tick = if item.done { "x" } else { " " };
        let label = item.label.as_ref();
        let label = label.map_or_else(String::new, |l| format!(" {{{}}}", l.as_str()));
        text.push_str(&format!(
            "\n{} [{tick}]{label} {}",
            item.id,
            item.text.as_str()
        ));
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
        numbers("relabelled", changed(&|was, is| was.label != is.label)),
        numbers("removed", removed.collect()),
        (kept(seen, now) != kept(now, seen)).then(|| "changed the order".to_owned()),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| {
        format!(
            "Since this chat last looked, the user {}.",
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
            list.add(text, None).unwrap();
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
    fn a_label_comes_with_an_add_or_an_edit_and_shows_in_a_read() {
        let mut list = list(&["one", "two"]);
        let changes: Changes = serde_json::from_value(serde_json::json!({
            "add": ["plain", {"text": "three", "label": "Bug"}, {"text": "four"}],
            "edit": [{"id": 1, "label": "bug"}, {"id": 2, "text": "TWO"}]
        }))
        .unwrap();
        changes.apply(&mut list).unwrap();
        assert_eq!(
            shown(&list.items),
            "0 of 5 ticked. Number, tick, {label}, text:\n1 [ ] {bug} one\n2 [ ] TWO\n3 [ ] plain\n4 [ ] {bug} three\n5 [ ] four"
        );

        let off = serde_json::json!({"edit": [{"id": 1, "label": ""}, {"id": 4, "label": ""}]});
        let off: Changes = serde_json::from_value(off).unwrap();
        off.apply(&mut list).unwrap();
        assert!(shown(&list.items).starts_with("0 of 5 ticked. Number, tick, text:\n1 [ ] one"));
        for odd in [
            serde_json::json!({"add": [{"label": "bug"}]}),
            serde_json::json!({"add": [{"text": "x", "labels": ["bug"]}]}),
        ] {
            assert!(serde_json::from_value::<Changes>(odd).is_err());
        }
    }

    #[test]
    fn one_label_too_many_names_the_ones_in_use() {
        let mut list = List::default();
        for n in 0..MOST_LABELS {
            list.add("FAKE-SECRET", Some(&format!("label {n}")))
                .unwrap();
        }
        let add = |text: &str| Changes {
            add: vec![Add::Labelled(Labelled {
                text: Raw("x".to_owned()),
                label: Some(Raw(text.to_owned())),
            })],
            ..Changes::default()
        };

        let error = add("ninth").apply(&mut list.clone()).unwrap_err();
        let said = refusal(&error, &list);
        assert!(said.contains("label 0, label 1") && said.contains("Use one of them"));
        assert!(!said.contains("ninth") && !said.contains("FAKE"));

        // One goes in the same call, so there is room.
        let mut swap = add("ninth");
        swap.remove = vec![1];
        assert!(swap.apply(&mut list.clone()).is_ok());
        let long = add(&"x".repeat(21)).apply(&mut list.clone()).unwrap_err();
        assert!(refusal(&long, &list).contains("at most 20"));
    }

    #[test]
    fn news_names_each_thing_the_user_did() {
        let mut now = list(&["a", "b", "c", "d"]);
        let seen = now.items.clone();
        assert_eq!(news(&seen, &now.items), None);

        now.tick(1, true).unwrap();
        now.edit(2, Some("B"), Some("bug")).unwrap();
        now.remove(3).unwrap();
        now.add("e", None).unwrap();
        now.apply(&Change::Move {
            id: 4,
            before: Some(1),
        })
        .unwrap();

        assert_eq!(
            news(&seen, &now.items).unwrap(),
            "Since this chat last looked, the user added 5; ticked 1; reworded 2; relabelled 2; removed 3; changed the order."
        );
    }

    #[test]
    fn a_refusal_says_what_to_do_and_never_the_text() {
        let mut list = list(&["a"]);
        let long = Changes {
            add: vec![Add::Text(Raw("FAKE-SECRET ".repeat(30)))],
            ..Changes::default()
        };

        let long = refusal(&long.apply(&mut list).unwrap_err(), &list);
        let gone = refusal(&list.tick(9, true).unwrap_err(), &list);

        assert!(long.contains("Shorten it") && !long.contains("FAKE"));
        assert!(gone.contains("no item 9") && gone.contains("read_checklist"));
    }
}
