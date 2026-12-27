use std::sync::{Arc, mpsc};
use std::thread;

use super::*;
use crate::accounts::testdir::TestDir;
use crate::checklist::list::{MOST_ITEMS, Raw};

fn file(dir: &TestDir) -> PathBuf {
    dir.path().join(FILE_NAME)
}

fn saved(ids: &[TabId]) -> Tabs {
    Tabs::Saved(ids.iter().copied().collect())
}

fn open(dir: &TestDir, tabs: &Tabs) -> Checklists {
    Checklists::open(&file(dir), tabs, |_| true, |_, _| {})
}

fn add(text: &str) -> Change {
    Change::Add {
        text: Raw(text.to_owned()),
    }
}

fn adds(text: &str) -> Changes {
    Changes {
        add: vec![Raw(text.to_owned())],
        ..Changes::default()
    }
}

fn texts(lists: &Checklists, tab: TabId) -> Vec<String> {
    let view = lists.view();
    let items = view.lists.get(&tab).cloned().unwrap_or_default();
    items.iter().map(|i| i.text.as_str().to_owned()).collect()
}

#[test]
fn a_list_is_there_after_a_restart_with_its_numbers() {
    let dir = TestDir::new();
    let first = open(&dir, &saved(&[3]));
    first.by_user(3, &add("one")).unwrap();
    first.by_user(3, &add("two")).unwrap();
    first.by_user(3, &Change::Remove { id: 2 }).unwrap();
    drop(first);

    let again = open(&dir, &saved(&[3]));
    again.by_user(3, &add("three")).unwrap();

    assert_eq!(texts(&again, 3), ["one", "three"]);
    assert_eq!(again.view().lists[&3][1].id, 3, "2 is never used again");
}

#[test]
fn a_chat_hears_what_the_user_changed_since_it_looked() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3]));
    let (first, error) = lists.changed_by_chat(3, &adds("one"));
    assert!(!error);
    assert_eq!(first, "Done. 0 of 1 ticked. Number, tick, text:\n1 [ ] one");

    lists
        .by_user(3, &Change::Tick { id: 1, done: true })
        .unwrap();
    lists.by_user(3, &add("two")).unwrap();

    let (read, _) = lists.read_by_chat(3);
    assert_eq!(
        read,
        "Since this tab's chat last looked, the user added 2; ticked 1.\n1 of 2 ticked. Number, tick, text:\n1 [x] one\n2 [ ] two"
    );
    assert!(lists.read_by_chat(3).0.starts_with("1 of 2 ticked"));
}

#[test]
fn a_refused_call_changes_nothing_at_all() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3]));
    lists.by_user(3, &add("one")).unwrap();
    let before = fs::read(file(&dir)).unwrap();

    let (text, error) = lists.changed_by_chat(
        3,
        &Changes {
            tick: vec![1, 9],
            ..adds("FAKE-SECRET")
        },
    );

    assert!(error && text.contains("no item 9") && !text.contains("FAKE"));
    assert_eq!(fs::read(file(&dir)).unwrap(), before);
    assert_eq!(texts(&lists, 3), ["one"]);
    assert!(lists.changed_by_chat(3, &Changes::default()).1);
}

#[test]
fn changes_at_the_same_moment_all_stay_and_are_told_in_order() {
    let dir = TestDir::new();
    let (tx, told) = mpsc::channel();
    let tx = Mutex::new(tx);
    let lists = Arc::new(Checklists::open(
        &file(&dir),
        &saved(&[3]),
        |_| true,
        move |_, items| {
            let _ = tx.lock().unwrap().send(items.len());
        },
    ));

    let workers: Vec<_> = (0..4)
        .map(|n| {
            let lists = Arc::clone(&lists);
            thread::spawn(move || {
                for i in 0..5 {
                    let text = format!("{n}-{i}");
                    if n % 2 == 0 {
                        lists.by_user(3, &add(&text)).unwrap();
                    } else {
                        assert!(!lists.changed_by_chat(3, &adds(&text)).1);
                    }
                }
            })
        })
        .collect();
    for worker in workers {
        worker.join().unwrap();
    }

    let mut found = texts(&lists, 3);
    found.sort_unstable();
    found.dedup();
    assert_eq!(found.len(), 20);
    assert_eq!(
        told.try_iter().collect::<Vec<_>>(),
        (1..=20).collect::<Vec<_>>()
    );
    drop(lists);
    assert_eq!(texts(&open(&dir, &saved(&[3])), 3).len(), 20);
}

#[test]
fn a_broken_file_is_kept_aside_and_the_lists_start_empty() {
    let too_many: Vec<_> = (0..=MOST_ITEMS)
        .map(|id| serde_json::json!({"id": id, "text": "x", "done": false}))
        .collect();
    let too_many =
        serde_json::json!({"version": 1, "tabs": {"3": {"nextId": 500, "items": too_many}}})
            .to_string();
    for broken in [
        "",
        "{\"version\":1,\"tabs\":{\"3\":",
        "{\"tabs\":{}}",
        r#"{"version":1,"tabs":{"3":{"nextId":2,"items":[{"id":2,"text":"x","done":false}]}}}"#,
        "{\"version\":1,\"tabs\":{\"3\":{\"nextId\":2,\"items\":[{\"id\":1,\"text\":\"a\\nb\",\"done\":false}]}}}",
        &too_many,
    ] {
        let dir = TestDir::new();
        fs::write(file(&dir), broken).unwrap();

        let lists = open(&dir, &saved(&[3]));

        let view = lists.view();
        assert!(view.lists.is_empty() && view.off.is_none(), "{broken}");
        assert!(view.notice.unwrap().contains("checklists.json.bad"));
        let kept = fs::read_to_string(dir.path().join("checklists.json.bad")).unwrap();
        assert_eq!(kept, broken);
        lists.by_user(3, &add("new")).unwrap();
        assert_eq!(texts(&open(&dir, &saved(&[3])), 3), ["new"]);
    }
}

#[test]
fn a_newer_file_is_never_touched() {
    let dir = TestDir::new();
    let newer = r#"{"version":2,"tabs":["another shape"]}"#;
    fs::write(file(&dir), newer).unwrap();

    let lists = open(&dir, &saved(&[]));
    let refused = lists.by_user(3, &add("x")).unwrap_err().to_string();
    let (for_chat, error) = lists.changed_by_chat(3, &adds("x"));
    lists.keep(&HashSet::new());

    assert!(refused.contains("newer Cerberus"));
    assert!(error && for_chat.contains("Tell the user"));
    assert_eq!(lists.view().off.unwrap(), refused);
    assert_eq!(fs::read_to_string(file(&dir)).unwrap(), newer);
}

#[test]
fn a_file_that_cannot_be_read_turns_checklists_off() {
    let dir = TestDir::new();
    fs::create_dir(file(&dir)).unwrap();

    let lists = open(&dir, &saved(&[3]));

    assert!(lists.view().off.is_some());
    assert!(lists.by_user(3, &add("x")).is_err());
    assert!(file(&dir).is_dir());
}

#[test]
fn a_list_goes_with_its_tab_only_when_the_saved_tabs_were_read() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3, 4]));
    lists.by_user(3, &add("three")).unwrap();
    lists.by_user(4, &add("four")).unwrap();
    drop(lists);
    let both = fs::read(file(&dir)).unwrap();

    let off = open(&dir, &Tabs::Unavailable);
    off.keep(&HashSet::new());
    assert!(off.view().off.is_some());
    assert_eq!(fs::read(file(&dir)).unwrap(), both, "tabs not opened");

    let over = open(&dir, &Tabs::StartedOver);
    assert!(over.view().lists.is_empty());
    let kept = dir.path().join("checklists.json.bad");
    assert!(over.view().notice.unwrap().contains("saved tabs are gone"));
    assert_eq!(fs::read(&kept).unwrap(), both, "tabs started over");
    fs::rename(&kept, file(&dir)).unwrap();

    drop(Checklists::open(
        &file(&dir),
        &saved(&[4]),
        |tab| tab == 4,
        |_, _| {},
    ));
    let lists = Checklists::open(&file(&dir), &saved(&[4]), |_| false, |_, _| {});
    assert_eq!(lists.view().lists.keys().collect::<Vec<_>>(), [&4]);
    lists.keep(&HashSet::new());
    let text = fs::read_to_string(file(&dir)).unwrap();
    assert_eq!(text, r#"{"version":1,"tabs":{}}"#);
}

#[test]
fn a_change_that_cannot_be_saved_is_not_shown_either() {
    let dir = TestDir::new();
    let lists = Checklists::open(
        &dir.path().join("gone").join(FILE_NAME),
        &saved(&[3]),
        |_| true,
        |_, _| panic!("nothing changed"),
    );

    let refused = lists.by_user(3, &add("FAKE-SECRET")).unwrap_err();

    assert!(matches!(refused, ChecklistError::Io(_)));
    assert!(!format!("{refused} {refused:?}").contains("FAKE"));
    assert!(texts(&lists, 3).is_empty());
}

/// Lists for tabs 3 and 4, each with an item, and the tabs the window holds.
fn two_tabs(dir: &TestDir) -> (Checklists, Arc<Mutex<HashSet<TabId>>>) {
    let window = Arc::new(Mutex::new(HashSet::from([3, 4])));
    let now = Arc::clone(&window);
    let lists = Checklists::open(
        &file(dir),
        &saved(&[3, 4]),
        move |tab| now.lock().unwrap().contains(&tab),
        |_, _| {},
    );
    lists.by_user(3, &add("three")).unwrap();
    lists.by_user(4, &add("four")).unwrap();
    (lists, window)
}

#[test]
fn a_list_stays_until_the_tabs_file_says_its_tab_is_gone() {
    let dir = TestDir::new();
    let (lists, window) = two_tabs(&dir);

    window.lock().unwrap().remove(&3);
    lists.keep(&HashSet::from([3, 4]));
    assert_eq!(texts(&open(&dir, &saved(&[3, 4])), 3), ["three"]);

    // A tab opened since the file was written is no closed tab either.
    lists.keep(&HashSet::new());
    let kept = lists.view().lists;
    assert_eq!(kept.keys().collect::<Vec<_>>(), [&4]);
    assert!(!fs::read_to_string(file(&dir)).unwrap().contains("three"));
}

#[test]
fn a_late_change_never_brings_a_closed_tabs_list_back() {
    let dir = TestDir::new();
    let (lists, window) = two_tabs(&dir);
    window.lock().unwrap().remove(&3);
    lists.keep(&HashSet::from([4]));

    let by_user = lists.by_user(3, &add("late"));
    let (by_chat, error) = lists.changed_by_chat(3, &adds("late"));

    assert!(matches!(by_user, Err(ChecklistError::NoTab)));
    assert!(error && by_chat.contains("Nothing was changed"));
    assert!(!fs::read_to_string(file(&dir)).unwrap().contains("late"));
}

#[test]
fn a_closed_tabs_list_that_could_not_be_removed_is_removed_at_the_next_save() {
    let dir = TestDir::new();
    let (lists, window) = two_tabs(&dir);
    window.lock().unwrap().remove(&3);
    // A folder where the temporary file goes makes the write fail.
    let temp = file(&dir).with_extension(format!("json.{}.tmp", std::process::id()));
    fs::create_dir(&temp).unwrap();
    lists.keep(&HashSet::from([4]));
    assert!(fs::read_to_string(file(&dir)).unwrap().contains("three"));
    assert!(texts(&lists, 3).is_empty());

    fs::remove_dir(&temp).unwrap();
    lists.keep(&HashSet::from([4]));
    assert!(!fs::read_to_string(file(&dir)).unwrap().contains("three"));
}
