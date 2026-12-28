use std::fs;
use std::sync::Arc;
use std::thread;

use super::*;
use crate::accounts::testdir::TestDir;
use crate::checklist::list::{MOST_ITEMS, Raw};

mod follow;

/// The rest of the app as a test sets it: which tabs and chats there are, what is on disk, and the day.
#[derive(Default)]
pub struct World {
    /// Tabs that are closed; every other one is saved.
    closed: Mutex<HashSet<TabId>>,
    saved: Mutex<HashSet<String>>,
    /// Chats without a file on any account.
    gone: Mutex<HashSet<String>>,
    day: Mutex<Day>,
    told: Mutex<Vec<(TabId, Shown)>>,
}

impl World {
    pub fn new() -> Arc<Self> {
        let world = Self::default();
        *world.day.lock().unwrap() = 20_000;
        Arc::new(world)
    }

    fn told(&self) -> Vec<(TabId, Vec<String>)> {
        let told = std::mem::take(&mut *self.told.lock().unwrap());
        told.into_iter()
            .map(|(tab, shown)| (tab, words(&shown.items)))
            .collect()
    }
}

impl Host for Arc<World> {
    fn known(&self, tab: TabId) -> bool {
        !self.closed.lock().unwrap().contains(&tab)
    }

    fn saved_chats(&self) -> HashSet<String> {
        self.saved.lock().unwrap().clone()
    }

    fn has_file(&self, chat: &str) -> bool {
        !self.gone.lock().unwrap().contains(chat)
    }

    fn today(&self) -> Day {
        *self.day.lock().unwrap()
    }

    fn changed(&self, tab: TabId, shown: &Shown) {
        self.told.lock().unwrap().push((tab, shown.clone()));
    }
}

fn words(items: &[Item]) -> Vec<String> {
    items.iter().map(|i| i.text.as_str().to_owned()).collect()
}

fn file(dir: &TestDir) -> PathBuf {
    dir.path().join(FILE_NAME)
}

/// Saved tabs, none with a chat yet.
fn saved(ids: &[TabId]) -> Tabs {
    Tabs::Saved(ids.iter().map(|id| (*id, None)).collect())
}

fn open(dir: &TestDir, tabs: &Tabs) -> Checklists {
    Checklists::open(&file(dir), tabs, World::new())
}

/// A change made on the list the tab shows now.
fn by_user(lists: &Checklists, tab: TabId, change: &Change) -> Result<(), ChecklistError> {
    let now = lists.view().lists.get(&tab).map_or(0, |shown| shown.list);
    lists.by_user(tab, now, change)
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
    view.lists
        .get(&tab)
        .map_or_else(Vec::new, |shown| words(&shown.items))
}

#[test]
fn a_list_is_there_after_a_restart_with_its_numbers() {
    let dir = TestDir::new();
    let first = open(&dir, &saved(&[3]));
    by_user(&first, 3, &add("one")).unwrap();
    by_user(&first, 3, &add("two")).unwrap();
    by_user(&first, 3, &Change::Remove { id: 2 }).unwrap();
    drop(first);

    let again = open(&dir, &saved(&[3]));
    by_user(&again, 3, &add("three")).unwrap();

    assert_eq!(texts(&again, 3), ["one", "three"]);
    assert_eq!(
        again.view().lists[&3].items[1].id,
        3,
        "2 is never used again"
    );
}

#[test]
fn a_chat_hears_what_the_user_changed_since_it_looked() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3]));
    let (first, error) = lists.changed_by_chat(3, &adds("one"));
    assert!(!error);
    assert_eq!(first, "Done. 0 of 1 ticked. Number, tick, text:\n1 [ ] one");

    by_user(&lists, 3, &Change::Tick { id: 1, done: true }).unwrap();
    by_user(&lists, 3, &add("two")).unwrap();

    let (read, _) = lists.read_by_chat(3);
    assert_eq!(
        read,
        "Since this chat last looked, the user added 2; ticked 1.\n1 of 2 ticked. Number, tick, text:\n1 [x] one\n2 [ ] two"
    );
    assert!(lists.read_by_chat(3).0.starts_with("1 of 2 ticked"));
}

#[test]
fn a_refused_call_changes_nothing_at_all() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3]));
    by_user(&lists, 3, &add("one")).unwrap();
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
    let world = World::new();
    let lists = Arc::new(Checklists::open(
        &file(&dir),
        &saved(&[3]),
        Arc::clone(&world),
    ));

    let workers: Vec<_> = (0..4)
        .map(|n| {
            let lists = Arc::clone(&lists);
            thread::spawn(move || {
                for i in 0..5 {
                    let text = format!("{n}-{i}");
                    if n % 2 == 0 {
                        by_user(&lists, 3, &add(&text)).unwrap();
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
        world
            .told()
            .iter()
            .map(|(_, items)| items.len())
            .collect::<Vec<_>>(),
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
        assert!(
            texts(&lists, 3).is_empty() && view.off.is_none(),
            "{broken}"
        );
        assert!(view.notice.unwrap().contains("checklists.json.bad"));
        let kept = fs::read_to_string(dir.path().join("checklists.json.bad")).unwrap();
        assert_eq!(kept, broken);
        by_user(&lists, 3, &add("new")).unwrap();
        assert_eq!(texts(&open(&dir, &saved(&[3])), 3), ["new"]);
    }
}

#[test]
fn a_newer_file_is_never_touched() {
    let dir = TestDir::new();
    let newer = r#"{"version":3,"chats":["another shape"]}"#;
    fs::write(file(&dir), newer).unwrap();

    let lists = open(&dir, &saved(&[]));
    let refused = by_user(&lists, 3, &add("x")).unwrap_err().to_string();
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
    assert!(by_user(&lists, 3, &add("x")).is_err());
    assert!(file(&dir).is_dir());
}

#[test]
fn what_waits_goes_with_its_tab_only_when_the_saved_tabs_were_read() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3, 4]));
    by_user(&lists, 3, &add("three")).unwrap();
    by_user(&lists, 4, &add("four")).unwrap();
    drop(lists);
    let both = fs::read(file(&dir)).unwrap();

    let off = open(&dir, &Tabs::Unavailable);
    off.keep(&HashSet::new());
    assert!(off.view().off.is_some());
    assert_eq!(fs::read(file(&dir)).unwrap(), both, "tabs not opened");

    let world = World::new();
    world.closed.lock().unwrap().insert(3);
    let lists = Checklists::open(&file(&dir), &saved(&[4]), world);
    assert_eq!(lists.view().lists.keys().collect::<Vec<_>>(), [&4]);
    assert!(!fs::read_to_string(file(&dir)).unwrap().contains("three"));
}

#[test]
fn a_change_that_cannot_be_saved_is_not_shown_either() {
    let dir = TestDir::new();
    let world = World::new();
    let lists = Checklists::open(
        &dir.path().join("gone").join(FILE_NAME),
        &saved(&[3]),
        Arc::clone(&world),
    );

    let refused = by_user(&lists, 3, &add("FAKE-SECRET")).unwrap_err();

    assert!(matches!(refused, ChecklistError::Io(_)));
    assert!(!format!("{refused} {refused:?}").contains("FAKE"));
    assert!(texts(&lists, 3).is_empty() && world.told().is_empty());
}

/// Lists that wait with tabs 3 and 4, each with an item.
fn two_tabs(dir: &TestDir) -> (Checklists, Arc<World>) {
    let world = World::new();
    let lists = Checklists::open(&file(dir), &saved(&[3, 4]), Arc::clone(&world));
    by_user(&lists, 3, &add("three")).unwrap();
    by_user(&lists, 4, &add("four")).unwrap();
    (lists, world)
}

#[test]
fn a_waiting_list_stays_until_the_tabs_file_says_its_tab_is_gone() {
    let dir = TestDir::new();
    let (lists, world) = two_tabs(&dir);

    world.closed.lock().unwrap().insert(3);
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
    let (lists, world) = two_tabs(&dir);
    world.closed.lock().unwrap().insert(3);
    lists.keep(&HashSet::from([4]));

    let by_user = by_user(&lists, 3, &add("late"));
    let (by_chat, error) = lists.changed_by_chat(3, &adds("late"));

    assert!(matches!(by_user, Err(ChecklistError::NoTab)));
    assert!(error && by_chat.contains("Nothing was changed"));
    assert!(!fs::read_to_string(file(&dir)).unwrap().contains("late"));
}

#[test]
fn a_closed_tabs_list_that_could_not_be_removed_is_removed_at_the_next_save() {
    let dir = TestDir::new();
    let (lists, world) = two_tabs(&dir);
    world.closed.lock().unwrap().insert(3);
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
