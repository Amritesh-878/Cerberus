use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;

use super::*;
use crate::accounts::testdir::TestDir;
use crate::checklist::list::{MOST_ITEMS, MOST_TEXT, Raw};

mod follow;
mod notes;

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
    /// Whose change each of those was.
    by_chat: Mutex<Vec<Option<ByChat>>>,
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

    fn changed(&self, tab: TabId, shown: &Shown, by_chat: Option<ByChat>) {
        self.by_chat.lock().unwrap().push(by_chat);
        self.told.lock().unwrap().push((tab, shown.clone()));
    }
}

fn words(items: &[Item]) -> Vec<String> {
    items.iter().map(|i| i.text.as_str().to_owned()).collect()
}

/// Where 1.3.0 kept its lists.
fn old_file(dir: &TestDir) -> PathBuf {
    dir.path().join(import::OLD_FILE)
}

fn db(dir: &TestDir) -> Saved {
    Saved::open(&dir.path().join("tree.db"), |_| {})
}

/// Whether the text is anywhere in the database's bytes or its journal's, deleted or not.
fn on_disk(dir: &TestDir, text: &str) -> bool {
    let holds = |name: &str| {
        fs::read(dir.path().join(name)).is_ok_and(|bytes| {
            bytes
                .windows(text.len())
                .any(|part| part == text.as_bytes())
        })
    };
    assert!(dir.path().join("tree.db").exists());
    holds("tree.db") || holds("tree.db-journal")
}

/// Makes the database refuse one kind of write to the lists, as a full disk would.
fn refuse(lists: &Checklists, what: &str) {
    let trigger = format!(
        "CREATE TRIGGER no BEFORE {what} ON checklists BEGIN SELECT RAISE(ABORT, 'disk full (fake)'); END"
    );
    lists.saved.in_db(|db| db.execute_batch(&trigger)).unwrap();
}

fn allow(lists: &Checklists) {
    lists
        .saved
        .in_db(|db| db.execute_batch("DROP TRIGGER no"))
        .unwrap();
}

/// Saved tabs, none with a chat yet.
fn saved(ids: &[TabId]) -> Tabs {
    Tabs::Saved(ids.iter().map(|id| (*id, None)).collect())
}

fn open(dir: &TestDir, tabs: &Tabs) -> Checklists {
    start(dir, tabs, World::new())
}

fn start(dir: &TestDir, tabs: &Tabs, world: Arc<World>) -> Checklists {
    Checklists::open(&db(dir), &old_file(dir), tabs, world)
}

/// A change made on the list the tab shows now.
fn by_user(lists: &Checklists, tab: TabId, change: &Change) -> Result<(), ChecklistError> {
    let now = lists.view().lists.get(&tab).map_or(0, |shown| shown.list);
    lists.by_user(tab, now, change)
}

fn add(text: &str) -> Change {
    Change::Add {
        text: Raw(text.to_owned()),
        label: None,
    }
}

fn adds(text: &str) -> Changes {
    Changes {
        add: vec![chat::Add::Text(Raw(text.to_owned()))],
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
    let (first, error) = lists.changed_by_chat(3, None, &adds("one"));
    assert!(!error);
    assert_eq!(first, "Done. 0 of 1 ticked. Number, tick, text:\n1 [ ] one");

    by_user(&lists, 3, &Change::Tick { id: 1, done: true }).unwrap();
    by_user(&lists, 3, &add("two")).unwrap();

    let (read, _) = lists.read_by_chat(3, None);
    assert_eq!(
        read,
        "Since this chat last looked, the user added 2; ticked 1.\n1 of 2 ticked. Number, tick, text:\n1 [x] one\n2 [ ] two"
    );
    assert!(lists.read_by_chat(3, None).0.starts_with("1 of 2 ticked"));
}

#[test]
fn a_refused_call_changes_nothing_at_all() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3]));
    by_user(&lists, 3, &add("one")).unwrap();

    let (text, error) = lists.changed_by_chat(
        3,
        None,
        &Changes {
            tick: vec![1, 9],
            ..adds("FAKE-SECRET")
        },
    );

    assert!(error && text.contains("no item 9") && !text.contains("FAKE"));
    assert!(!on_disk(&dir, "FAKE"));
    assert_eq!(texts(&lists, 3), ["one"]);
    assert!(lists.changed_by_chat(3, None, &Changes::default()).1);
}

#[test]
fn changes_at_the_same_moment_all_stay_and_are_told_in_order() {
    let dir = TestDir::new();
    let world = World::new();
    let lists = Arc::new(start(&dir, &saved(&[3]), Arc::clone(&world)));

    let workers: Vec<_> = (0..4)
        .map(|n| {
            let lists = Arc::clone(&lists);
            thread::spawn(move || {
                for i in 0..5 {
                    let text = format!("{n}-{i}");
                    if n % 2 == 0 {
                        by_user(&lists, 3, &add(&text)).unwrap();
                    } else {
                        assert!(!lists.changed_by_chat(3, None, &adds(&text)).1);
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
fn a_broken_old_file_is_kept_aside_and_the_lists_start_empty() {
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
        "{\"version\":9,\"tabs\":{}}",
        r#"{"version":1,"tabs":{"3":{"nextId":2,"items":[{"id":2,"text":"x","done":false}]}}}"#,
        &format!(
            r#"{{"version":1,"tabs":{{"3":{{"nextId":2,"items":[{{"id":1,"text":"{}","done":false}}]}}}}}}"#,
            "x".repeat(MOST_TEXT + 1)
        ),
        &too_many,
    ] {
        let dir = TestDir::new();
        fs::write(old_file(&dir), broken).unwrap();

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
        drop(lists);
        assert_eq!(texts(&open(&dir, &saved(&[3])), 3), ["new"]);
    }
}

/// Characters that 1.3.0 left in an item, and that are taken out now.
fn once_kept() -> Vec<char> {
    let now_hidden =
        |c: &char| !c.is_whitespace() && crate::hidden::one_line(&format!("a{c}b")) == "ab";
    let then_hidden = |c: &char| {
        c.is_control()
            || matches!(c, '\u{061C}' | '\u{200B}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2069}' | '\u{FEFF}' | '\u{E0000}'..='\u{E007F}')
    };
    let kept: Vec<char> = ('\0'..=char::MAX)
        .filter(|c| now_hidden(c) && !then_hidden(c))
        .collect();
    assert!(kept.contains(&'\u{AD}') && kept.contains(&'\u{FE0E}') && kept.len() > 100);
    kept
}

/// One list with an item for each of these texts, as JSON, and the text every one should read as.
fn written_then() -> (serde_json::Value, Vec<String>) {
    // As many as a list holds, then all of the rest in one item each.
    let kept = once_kept();
    let mut then: Vec<(String, &str)> = kept
        .chunks(kept.len().div_ceil(MOST_ITEMS - 4))
        .map(|some| {
            (
                format!("read{}me", some.iter().collect::<String>()),
                "readme",
            )
        })
        .collect();
    then.push(("\u{AD}".to_owned(), "(empty)"));
    then.push(("a\u{FE0F} \u{200D}b".to_owned(), "a b"));
    then.push(("two\u{2028}lines".to_owned(), "two lines"));
    then.push(("\u{2764}\u{FE0F}".to_owned(), "\u{2764}\u{FE0F}"));
    let items: Vec<_> = then
        .iter()
        .zip(1..)
        .map(|((text, _), id)| serde_json::json!({"id": id, "text": text, "done": id == 2}))
        .collect();
    let now = then.into_iter().map(|(_, now)| now.to_owned()).collect();
    (items.into(), now)
}

#[test]
fn an_old_files_items_are_read_without_what_is_hidden_now() {
    let dir = TestDir::new();
    let (items, now) = written_then();
    let old = serde_json::json!({"version": 1, "tabs": {
        "3": {"nextId": 500, "items": items},
        "4": {"nextId": 2, "items": [{"id": 1, "text": "plain", "done": false}]},
    }});
    fs::write(old_file(&dir), old.to_string()).unwrap();

    for start in ["import", "restart"] {
        let lists = open(&dir, &saved(&[3, 4]));
        let view = lists.view();
        assert_eq!((view.off, view.notice), (None, None), "{start}");
        assert_eq!(texts(&lists, 3), now, "{start}");
        assert!(view.lists[&3].items[1].done);
        assert_eq!(texts(&lists, 4), ["plain"]);
    }
    assert!(!dir.path().join("checklists.json.bad").exists());
}

#[test]
fn a_database_written_before_opens_whole_and_its_lists_can_be_changed() {
    let dir = TestDir::new();
    let first = open(&dir, &saved(&[3, 4]));
    by_user(&first, 3, &add("x")).unwrap();
    by_user(&first, 4, &add("plain")).unwrap();
    let (mut items, now) = written_then();
    items[0]["label"] = "to\u{AD}test".into();
    items[1]["label"] = "\u{AD}".into();
    items[2]["label"] = "To Test".into();
    items[3]["label"] = "to\u{2028}\u{180E}test".into();
    first
        .saved
        .in_db(|db| {
            db.execute(
                "UPDATE checklists SET items = ?1 WHERE tab = 3",
                [items.to_string()],
            )?;
            db.execute(
                "UPDATE meta SET value = 500 WHERE key = 'checklist_next_id'",
                [],
            )
        })
        .unwrap();
    drop(first);

    let lists = open(&dir, &saved(&[3, 4]));

    assert_eq!(lists.view().off, None);
    assert_eq!(texts(&lists, 3), now);
    assert_eq!(texts(&lists, 4), ["plain"]);
    let shown = lists.view().lists[&3].items.clone();
    let label = |at: usize| shown[at].label.as_ref().map(|l| l.as_str().to_owned());
    assert_eq!(label(0).as_deref(), Some("totest"));
    assert_eq!(label(1), None);
    assert_eq!(label(2).as_deref(), Some("To Test"));
    assert_eq!(
        label(3).as_deref(),
        Some("To Test"),
        "one label, one spelling"
    );

    by_user(&lists, 3, &Change::Remove { id: 1 }).unwrap();
    drop(lists);
    assert_eq!(texts(&open(&dir, &saved(&[3, 4])), 3), now[1..]);
}

#[test]
fn an_old_file_that_cannot_be_read_turns_checklists_off_until_it_can() {
    let dir = TestDir::new();
    fs::create_dir(old_file(&dir)).unwrap();

    let lists = open(&dir, &saved(&[3]));

    assert!(lists.view().off.is_some());
    assert!(by_user(&lists, 3, &add("x")).is_err());
    for chat in [None, Some("named")] {
        let (for_chat, error) = lists.changed_by_chat(3, chat, &adds("x"));
        assert!(error && for_chat.contains("Tell the user"));
    }
    assert!(old_file(&dir).is_dir());
}

#[test]
fn with_saving_off_checklists_are_off_and_the_lists_stay() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3]));
    by_user(&lists, 3, &add("three")).unwrap();

    // The first still holds the file, as another Cerberus would.
    let off = open(&dir, &Tabs::Unavailable);
    off.keep(&HashSet::new());

    assert!(off.view().off.is_some() && by_user(&off, 3, &add("x")).is_err());
    drop((off, lists));
    assert_eq!(texts(&open(&dir, &saved(&[3])), 3), ["three"]);
}

#[test]
fn lists_that_cannot_be_read_are_left_as_they_are() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3]));
    by_user(&lists, 3, &add("three")).unwrap();
    let broken = "UPDATE checklists SET items = '[{\"id\":1}]'";
    lists.saved.in_db(|db| db.execute(broken, [])).unwrap();
    drop(lists);

    let off = open(&dir, &saved(&[3]));
    off.keep(&HashSet::new());

    assert!(off.view().off.unwrap().contains("could not be read"));
    let rows = "SELECT count(*) FROM checklists";
    let left = off
        .saved
        .in_db(|db| db.query_row(rows, [], |row| row.get::<_, u32>(0)));
    assert_eq!(left.unwrap(), 1);
}

#[test]
fn a_change_that_cannot_be_saved_leaves_the_list_as_it_was() {
    let dir = TestDir::new();
    let world = World::new();
    let lists = start(&dir, &saved(&[3]), Arc::clone(&world));
    by_user(&lists, 3, &add("one")).unwrap();
    world.told();
    refuse(&lists, "INSERT");

    let refused = by_user(&lists, 3, &add("FAKE-SECRET")).unwrap_err();
    let (for_chat, error) = lists.changed_by_chat(3, None, &adds("FAKE-SECRET"));

    assert!(matches!(refused, ChecklistError::NotSaved(_)));
    assert!(error && for_chat.contains("Nothing was changed"));
    assert!(!format!("{refused} {refused:?} {for_chat}").contains("FAKE"));
    assert_eq!(texts(&lists, 3), ["one"]);
    assert!(world.told().is_empty());
    allow(&lists);
    drop(lists);
    assert_eq!(texts(&open(&dir, &saved(&[3])), 3), ["one"]);
}

#[test]
fn a_removed_or_changed_item_is_nowhere_in_the_file() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3, 4]));
    // Long and many, so lists move between pages as they grow and shrink.
    let secret = |n: usize| format!("FAKE-SECRET-{n:03} {}", "x".repeat(150));
    for n in 0..60 {
        by_user(&lists, 3 + TabId::from(n % 2 == 0), &add(&secret(n))).unwrap();
    }
    assert!(on_disk(&dir, "FAKE-SECRET-000"));

    let harmless = Change::Edit {
        id: 1,
        text: Some(Raw("harmless".to_owned())),
        label: None,
    };
    by_user(&lists, 4, &harmless).unwrap();
    assert!(!on_disk(&dir, "FAKE-SECRET-000") && on_disk(&dir, "FAKE-SECRET-059"));
    for id in 2..=60 {
        by_user(&lists, 3 + TabId::from(id % 2 == 1), &Change::Remove { id }).unwrap();
    }

    assert!(!on_disk(&dir, "FAKE-SECRET"), "while it runs");
    assert!(on_disk(&dir, "harmless"));
    drop(lists);
    assert!(!on_disk(&dir, "FAKE-SECRET"), "after it closed");
}

/// Lists that wait with tabs 3 and 4, each with an item.
fn two_tabs(dir: &TestDir) -> (Checklists, Arc<World>) {
    let world = World::new();
    let lists = start(dir, &saved(&[3, 4]), Arc::clone(&world));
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
    assert!(on_disk(&dir, "three"));

    // A tab opened since the file was written is no closed tab either.
    lists.keep(&HashSet::new());
    let kept = lists.view().lists;
    assert_eq!(kept.keys().collect::<Vec<_>>(), [&4]);
    assert!(!on_disk(&dir, "three") && on_disk(&dir, "four"));
}

#[test]
fn a_late_change_never_brings_a_closed_tabs_list_back() {
    let dir = TestDir::new();
    let (lists, world) = two_tabs(&dir);
    world.closed.lock().unwrap().insert(3);
    lists.keep(&HashSet::from([4]));

    let by_user = by_user(&lists, 3, &add("late"));
    let (by_chat, error) = lists.changed_by_chat(3, None, &adds("late"));

    assert!(matches!(by_user, Err(ChecklistError::NoTab)));
    assert!(error && by_chat.contains("Nothing was changed"));
    assert!(!on_disk(&dir, "late"));
}

#[test]
fn a_closed_tabs_list_that_could_not_be_removed_is_removed_at_the_next_save() {
    let dir = TestDir::new();
    let (lists, world) = two_tabs(&dir);
    world.closed.lock().unwrap().insert(3);
    refuse(&lists, "DELETE");
    lists.keep(&HashSet::from([4]));
    assert!(on_disk(&dir, "three") && texts(&lists, 3).is_empty());

    allow(&lists);
    lists.keep(&HashSet::from([4]));
    assert!(!on_disk(&dir, "three"));
}
