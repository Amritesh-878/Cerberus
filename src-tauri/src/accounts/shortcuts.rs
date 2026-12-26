use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// Changed shortcuts by action, one entry per set of keys: `None` keeps the default and an empty text means no keys.
pub type SavedKeys = BTreeMap<String, Vec<Option<String>>>;

const MOST_ACTIONS: usize = 100;
const MOST_SLOTS: usize = 4;
const LONGEST: usize = 64;

fn plain(text: &str) -> bool {
    text.len() <= LONGEST && !text.chars().any(char::is_control)
}

/// Drops what no version of the app writes; which keys can be used is the webview's to say.
pub fn tidy(keys: SavedKeys) -> SavedKeys {
    keys.into_iter()
        .map(|(action, slots)| {
            // Only the damaged entry goes back to the default; the ones beside it keep their places.
            let slots: Vec<_> = slots
                .into_iter()
                .map(|keys| keys.filter(|keys| plain(keys)))
                .collect();
            (action, slots)
        })
        .filter(|(action, slots)| {
            !action.is_empty()
                && plain(action)
                && slots.len() <= MOST_SLOTS
                && slots.iter().any(Option::is_some)
        })
        .take(MOST_ACTIONS)
        .collect()
}

/// Reads whatever is there, since a damaged shortcut must cost the default, never the whole accounts file.
pub fn lenient<'de, D: Deserializer<'de>>(from: D) -> Result<SavedKeys, D::Error> {
    let Value::Object(actions) = Value::deserialize(from)? else {
        return Ok(SavedKeys::new());
    };
    let read = |slots: Value| -> Option<Vec<Option<String>>> {
        let Value::Array(slots) = slots else {
            return None;
        };
        // A wrong entry becomes the default in its place, so the ones after it keep theirs.
        Some(
            slots
                .into_iter()
                .map(|keys| keys.as_str().map(str::to_owned))
                .collect(),
        )
    };
    Ok(tidy(
        actions
            .into_iter()
            .filter_map(|(action, slots)| Some((action, read(slots)?)))
            .collect(),
    ))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::accounts::Accounts;
    use crate::accounts::testdir::TestDir;

    fn keys(text: &str) -> Option<String> {
        Some(text.to_owned())
    }

    fn accounts_in(home: &TestDir) -> Accounts {
        Accounts::new(&home.path().join("app"), home.path().to_path_buf())
    }

    fn raw(home: &TestDir) -> String {
        fs::read_to_string(home.path().join("app").join("profiles.json")).unwrap()
    }

    fn write(home: &TestDir, shortcuts: &str) {
        let app = home.path().join("app");
        fs::create_dir_all(&app).unwrap();
        let text = format!(
            r#"{{"version":3,"nextId":0,"accounts":[],"defaultAccount":null,
            "shell":"git-bash","startFolder":null,"shortcuts":{shortcuts}}}"#
        );
        fs::write(app.join("profiles.json"), text).unwrap();
    }

    #[test]
    fn changed_shortcuts_survive_a_restart_in_the_same_file_version() {
        let home = TestDir::new();
        let changed = SavedKeys::from([
            ("newTab".to_owned(), vec![keys("Ctrl+Alt+K")]),
            ("nextTab".to_owned(), vec![None, keys("")]),
        ]);

        accounts_in(&home).set_shortcuts(changed.clone()).unwrap();

        assert_eq!(accounts_in(&home).load().unwrap().shortcuts, changed);
        assert!(raw(&home).contains(r#""version": 3"#));
    }

    #[test]
    fn with_nothing_changed_the_file_has_no_such_field() {
        let home = TestDir::new();
        let accounts = accounts_in(&home);
        accounts
            .set_shortcuts(SavedKeys::from([("newTab".to_owned(), vec![keys("F8")])]))
            .unwrap();
        assert!(raw(&home).contains("shortcuts"));

        accounts.set_shortcuts(SavedKeys::new()).unwrap();

        assert!(!raw(&home).contains("shortcuts"));
        assert_eq!(accounts.load().unwrap().shortcuts, SavedKeys::new());
    }

    #[test]
    fn a_damaged_field_costs_only_itself() {
        for damaged in ["5", "null", r#""x""#, "[1]", r#"{"newTab":7}"#] {
            let home = TestDir::new();
            write(&home, damaged);

            let loaded = accounts_in(&home).load().unwrap();

            assert_eq!(loaded.shortcuts, SavedKeys::new(), "{damaged}");
            assert_eq!(loaded.shell.as_deref(), Some("git-bash"));
        }
    }

    #[test]
    fn a_wrong_entry_leaves_the_ones_beside_it() {
        let home = TestDir::new();
        write(
            &home,
            r#"{"nextTab":[7,"F8"],"previousTab":["F\n9","F10"],"later":["F9"],"panel":{}}"#,
        );

        assert_eq!(
            accounts_in(&home).load().unwrap().shortcuts,
            SavedKeys::from([
                ("later".to_owned(), vec![keys("F9")]),
                ("nextTab".to_owned(), vec![None, keys("F8")]),
                ("previousTab".to_owned(), vec![None, keys("F10")]),
            ])
        );
    }

    #[test]
    fn what_no_version_writes_is_dropped() {
        let long = "x".repeat(LONGEST + 1);
        let kept = ("newTab".to_owned(), vec![keys("F8")]);

        let tidied = tidy(SavedKeys::from([
            kept.clone(),
            (String::new(), vec![keys("F9")]),
            (long.clone(), vec![keys("F9")]),
            ("panel".to_owned(), vec![keys(&long)]),
            ("sidebar".to_owned(), vec![keys("F\n9")]),
            ("settings".to_owned(), vec![None]),
            ("closeTab".to_owned(), vec![keys("F9"); MOST_SLOTS + 1]),
        ]));

        assert_eq!(tidied, SavedKeys::from([kept]));
    }
}
