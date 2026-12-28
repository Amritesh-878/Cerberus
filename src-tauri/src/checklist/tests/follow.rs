//! Which chat a list belongs to, as tabs open, clear, resume and close.

use super::*;
use crate::saved::tests::{project, tab};
use crate::saved::{Saved, SavedTree};
use crate::sessions::{ChatId, Cli};

const OLD: &str = "0f6c3a52-7d1e-4b8a-9c2f-5e4d3b2a1f00";
const NEW: &str = "a1b2c3d4-0000-4000-8000-000000000001";
const THIRD: &str = "a1b2c3d4-0000-4000-8000-000000000003";

fn on(tabs: &[(TabId, Option<&str>)]) -> Tabs {
    let chat = |chat: &Option<&str>| chat.map(str::to_owned);
    Tabs::Saved(tabs.iter().map(|(id, c)| (*id, chat(c))).collect())
}

/// Tab 3 on `OLD`, whose list has two items, and tab 4 without a chat.
fn cleared(dir: &TestDir) -> (Checklists, Arc<World>) {
    let world = World::new();
    let tabs = on(&[(3, Some(OLD)), (4, None)]);
    let lists = Checklists::open(&file(dir), &tabs, Arc::clone(&world));
    by_user(&lists, 3, &add("old one")).unwrap();
    by_user(&lists, 3, &add("old two")).unwrap();
    world.told();
    (lists, world)
}

fn without_file(world: &World, chat: &str) {
    world.gone.lock().unwrap().insert(chat.to_owned());
}

fn first_message(world: &World, chat: &str) {
    world.gone.lock().unwrap().remove(chat);
}

/// The real saved tabs with the lists on them, as the app has both.
struct App {
    saved: Saved,
    lists: Arc<Checklists>,
    world: Arc<World>,
}

impl App {
    fn start(dir: &TestDir) -> Self {
        let tree = dir.path().join("tree.db");
        let had_tabs = tree.exists();
        let saved = Saved::open(&tree, |_| {});
        let world = World::new();
        let lists = app::start(&file(dir), &saved, had_tabs, Arc::clone(&world));
        Self {
            saved,
            lists,
            world,
        }
    }

    /// The tabs the window holds now, saved and on disk.
    fn tabs(&self, ids: &[TabId]) {
        let tree = SavedTree {
            projects: vec![project(1, "alpha")],
            tabs: ids.iter().map(|id| tab(*id, 1, None, "claude")).collect(),
            next_id: 20,
        };
        self.saved.save(tree).unwrap();
        let mut closed = self.world.closed.lock().unwrap();
        *closed = (2..20).filter(|id| !ids.contains(id)).collect();
        drop(closed);
        self.saved.flush();
    }
}

#[test]
fn a_chat_resumed_in_a_new_tab_after_its_own_was_closed_has_its_list() {
    let dir = TestDir::new();
    let app = App::start(&dir);
    app.tabs(&[3]);
    app.saved.set_session(3, Cli::Claude, OLD);
    by_user(&app.lists, 3, &add("keep me")).unwrap();
    app.tabs(&[]);
    app.tabs(&[4]);
    without_file(&app.world, NEW);
    app.lists.runs(4, NEW);
    assert!(texts(&app.lists, 4).is_empty());
    app.world.told();

    app.saved.set_session(4, Cli::Claude, OLD);

    assert_eq!(texts(&app.lists, 4), ["keep me"]);
    assert_eq!(app.world.told(), [(4, vec!["keep me".to_owned()])]);
    assert!(app.lists.read_by_chat(4).0.contains("keep me"));
}

#[test]
fn a_start_and_an_ended_tab_show_the_saved_chats_list() {
    let dir = TestDir::new();
    let app = App::start(&dir);
    app.tabs(&[3, 4]);
    app.saved.set_session(3, Cli::Claude, OLD);
    app.saved.set_session(4, Cli::Claude, NEW);
    by_user(&app.lists, 3, &add("three")).unwrap();
    by_user(&app.lists, 4, &add("four")).unwrap();
    app.saved.set_ended(4, true);
    app.saved.flush();
    drop(app);

    // Nothing has run yet, and the ended one is a shell.
    let app = App::start(&dir);

    assert_eq!(texts(&app.lists, 3), ["three"]);
    assert_eq!(texts(&app.lists, 4), ["four"]);
    assert!(app.lists.read_by_chat(4).0.contains("four"));
}

#[test]
fn every_way_the_saved_chat_changes_moves_the_tab() {
    let dir = TestDir::new();
    let app = App::start(&dir);
    app.tabs(&[3]);
    app.saved.keep_typed(3, ChatId::new(Cli::Claude, OLD), None);
    by_user(&app.lists, 3, &add("old")).unwrap();

    app.saved.forget_session(3);
    assert!(texts(&app.lists, 3).is_empty(), "a new chat");
    app.saved.set_session(3, Cli::Claude, OLD);
    assert_eq!(texts(&app.lists, 3), ["old"]);
    app.saved.forget_chat(3, &ChatId::new(Cli::Claude, OLD));
    assert!(texts(&app.lists, 3).is_empty(), "unlinked");
    app.saved.set_session(3, Cli::Claude, OLD);
    app.saved.keep_typed(3, ChatId::new(Cli::Agy, NEW), None);
    assert!(texts(&app.lists, 3).is_empty(), "another program's chat");
}

#[test]
fn clear_starts_empty_and_resume_brings_the_old_list_back() {
    let dir = TestDir::new();
    let (lists, world) = cleared(&dir);
    without_file(&world, NEW);

    lists.runs(3, NEW);
    assert!(texts(&lists, 3).is_empty());
    assert_eq!(world.told(), [(3, vec![])]);
    by_user(&lists, 3, &add("new")).unwrap();
    first_message(&world, NEW);
    lists.follow(3, Some(NEW));
    assert_eq!(texts(&lists, 3), ["new"]);

    lists.runs(3, OLD);
    assert_eq!(texts(&lists, 3), ["old one", "old two"]);
    lists.runs(3, NEW);
    assert_eq!(texts(&lists, 3), ["new"]);
}

#[test]
fn two_tabs_on_one_chat_show_one_list() {
    let dir = TestDir::new();
    let (lists, world) = cleared(&dir);
    // Another spelling of the same id is the same chat.
    lists.follow(4, Some(&OLD.to_ascii_uppercase()));
    assert_eq!(texts(&lists, 4), ["old one", "old two"]);
    world.told();

    by_user(&lists, 4, &Change::Remove { id: 1 }).unwrap();

    let mut told = world.told();
    told.sort_unstable();
    let left = vec!["old two".to_owned()];
    assert_eq!(told, [(3, left.clone()), (4, left)]);
    assert_eq!(texts(&lists, 3), ["old two"]);
}

#[test]
fn what_is_added_before_the_chat_has_an_id_becomes_the_chats() {
    let dir = TestDir::new();
    let lists = open(&dir, &on(&[(3, None)]));
    by_user(&lists, 3, &add("early")).unwrap();
    drop(lists);
    let lists = open(&dir, &on(&[(3, None)]));
    let shown = lists.view().lists[&3].clone();
    assert_eq!(words(&shown.items), ["early"]);

    lists.follow(3, Some(NEW));

    assert_eq!(lists.view().lists[&3], shown, "the same list to the page");
    drop(lists);
    let elsewhere = open(&dir, &on(&[(5, Some(NEW))]));
    assert_eq!(texts(&elsewhere, 5), ["early"]);
}

#[test]
fn a_list_goes_on_past_chats_that_nobody_can_open() {
    let dir = TestDir::new();
    let (lists, world) = cleared(&dir);
    without_file(&world, NEW);
    without_file(&world, THIRD);
    // Two chats in a row without a message.
    lists.runs(3, NEW);
    by_user(&lists, 3, &add("carried")).unwrap();
    lists.runs(3, THIRD);
    assert_eq!(texts(&lists, 3), ["carried"]);
    first_message(&world, THIRD);
    lists.follow(3, Some(THIRD));

    // Its file is deleted, so the next start begins a new chat.
    without_file(&world, THIRD);
    lists.follow(3, None);
    assert_eq!(texts(&lists, 3), ["carried"]);
    first_message(&world, NEW);
    lists.follow(3, Some(NEW));
    assert_eq!(texts(&lists, 3), ["carried"]);

    // One that is still there keeps its own.
    lists.follow(3, None);
    assert!(texts(&lists, 3).is_empty());
}

#[test]
fn items_added_after_clear_join_the_old_chat_when_a_restart_resumes_it() {
    let dir = TestDir::new();
    let (lists, world) = cleared(&dir);
    without_file(&world, NEW);
    lists.runs(3, NEW);
    by_user(&lists, 3, &add("after clear")).unwrap();
    assert_eq!(texts(&lists, 3), ["after clear"], "not the old chat's");
    drop(lists);

    // The tab is still saved on the old chat.
    let lists = open(&dir, &on(&[(3, Some(OLD))]));

    let items = lists.view().lists[&3].items.clone();
    assert_eq!(words(&items), ["old one", "old two", "after clear"]);
    assert_eq!(items.iter().map(|i| i.id).collect::<Vec<_>>(), [1, 2, 4]);
}

#[test]
fn what_waits_stays_whole_when_the_chats_list_has_no_room() {
    let dir = TestDir::new();
    let world = World::new();
    let tabs = on(&[(3, Some(OLD))]);
    let lists = Checklists::open(&file(&dir), &tabs, Arc::clone(&world));
    for _ in 0..MOST_ITEMS - 1 {
        by_user(&lists, 3, &add("old")).unwrap();
    }
    without_file(&world, NEW);
    lists.runs(3, NEW);
    by_user(&lists, 3, &add("a")).unwrap();
    by_user(&lists, 3, &add("b")).unwrap();

    lists.follow(3, Some(OLD));
    assert_eq!(texts(&lists, 3), vec!["old"; MOST_ITEMS - 1]);

    lists.runs(3, NEW);
    assert_eq!(texts(&lists, 3), ["a", "b"]);
}

#[test]
fn lists_from_1_3_0_go_to_each_tabs_chat_or_wait_with_the_tab() {
    let dir = TestDir::new();
    let item = |id: u32, text: &str| serde_json::json!({"id": id, "text": text, "done": id == 2});
    let old = serde_json::json!({"version": 1, "tabs": {
        "3": {"nextId": 4, "items": [item(2, "in a chat"), item(3, "too")]},
        "4": {"nextId": 2, "items": [item(1, "in none")]},
        "5": {"nextId": 40, "items": []},
    }});
    fs::write(file(&dir), old.to_string()).unwrap();

    let lists = open(&dir, &on(&[(3, Some(OLD)), (4, None), (5, None)]));

    assert!(lists.view().notice.is_none());
    let items = lists.view().lists[&3].items.clone();
    assert!(items[0].id == 2 && items[0].done && items[1].id == 3);
    assert_eq!(texts(&lists, 4), ["in none"]);
    by_user(&lists, 4, &add("next")).unwrap();
    assert_eq!(lists.view().lists[&4].items[1].id, 40, "above every nextId");
    drop(lists);
    let text = fs::read_to_string(file(&dir)).unwrap();
    let now: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(now["version"], 2);
    assert_eq!(now["chats"][OLD]["items"].as_array().unwrap().len(), 2);
    assert_eq!(now["waiting"]["4"].as_array().unwrap().len(), 2);
    let moved = open(&dir, &on(&[(9, Some(OLD))]));
    assert_eq!(texts(&moved, 9), ["in a chat", "too"]);
}

#[test]
fn a_closed_chats_list_goes_after_30_days_and_an_open_ones_never() {
    let dir = TestDir::new();
    let (lists, world) = cleared(&dir);
    lists.follow(4, Some(NEW));
    by_user(&lists, 4, &add("open")).unwrap();
    // Long open first, which must not count.
    *world.day.lock().unwrap() += 6;
    world.closed.lock().unwrap().insert(3);
    let still_open = HashSet::from([4]);
    lists.keep(&still_open);
    let has = |text: &str| fs::read_to_string(file(&dir)).unwrap().contains(text);
    let next_day = || {
        *world.day.lock().unwrap() += 1;
        lists.keep(&still_open);
    };

    for _ in 0..29 {
        next_day();
    }
    assert!(has("old one"), "day 29");
    next_day();
    next_day();
    assert!(!has("old one"), "day 31");
    assert!(!fs::read_to_string(file(&dir)).unwrap().contains(OLD));
    for _ in 0..40 {
        next_day();
    }
    assert!(has("open"));
}

#[test]
fn opening_the_chat_again_starts_the_days_over_also_across_a_restart() {
    let dir = TestDir::new();
    let (lists, world) = cleared(&dir);
    let day = *world.day.lock().unwrap();
    drop(lists);
    let look = |at: Day, chat: Option<&str>| {
        let world = World::new();
        *world.day.lock().unwrap() = day + at;
        let lists = Checklists::open(&file(&dir), &on(&[(3, chat)]), world);
        lists.keep(&HashSet::from([3]));
    };
    let has = || fs::read_to_string(file(&dir)).unwrap().contains("old one");

    for at in 0..=25 {
        look(at, None);
    }
    look(26, Some(OLD));
    for at in 27..=56 {
        look(at, None);
        assert!(has(), "day {at}");
    }
    for at in 57..=58 {
        look(at, None);
    }
    assert!(!has());
}

#[test]
fn a_clock_that_was_wrong_for_a_while_deletes_nothing() {
    let dir = TestDir::new();
    let (lists, world) = cleared(&dir);
    lists.follow(3, None);
    for days in [4000, 4001, 1, 2, 9000, 3] {
        *world.day.lock().unwrap() = 20_000 + days;
        lists.keep(&HashSet::from([3]));
    }

    lists.follow(3, Some(OLD));

    assert_eq!(texts(&lists, 3), ["old one", "old two"]);
}

#[test]
fn a_chat_the_tab_would_still_resume_counts_as_open() {
    let dir = TestDir::new();
    let (lists, world) = cleared(&dir);
    without_file(&world, NEW);
    world.saved.lock().unwrap().insert(OLD.to_owned());
    lists.runs(3, NEW);
    for _ in 0..40 {
        *world.day.lock().unwrap() += 1;
        lists.keep(&HashSet::from([3, 4]));
    }

    lists.runs(3, OLD);

    assert_eq!(texts(&lists, 3), ["old one", "old two"]);
}

#[test]
fn a_change_for_the_chat_the_page_showed_never_lands_in_another() {
    let dir = TestDir::new();
    let (lists, world) = cleared(&dir);
    without_file(&world, NEW);
    let showed = lists.view().lists[&3].list;
    lists.runs(3, NEW);
    let before = fs::read(file(&dir)).unwrap();

    for late in [add("late"), Change::Tick { id: 1, done: true }] {
        let refused = lists.by_user(3, showed, &late).unwrap_err();
        assert!(matches!(refused, ChecklistError::OtherChat));
    }

    assert_eq!(fs::read(file(&dir)).unwrap(), before);
    assert!(texts(&lists, 3).is_empty());
    // A number the old chat still remembers names nothing here.
    by_user(&lists, 3, &add("new")).unwrap();
    let tick = Changes {
        tick: vec![1],
        ..Changes::default()
    };
    assert!(lists.changed_by_chat(3, &tick).1);
}

#[test]
fn an_empty_list_leaves_the_file_and_its_numbers_never_come_back() {
    let dir = TestDir::new();
    let (lists, _) = cleared(&dir);
    by_user(&lists, 3, &Change::Remove { id: 1 }).unwrap();
    by_user(&lists, 3, &Change::Remove { id: 2 }).unwrap();
    assert!(!fs::read_to_string(file(&dir)).unwrap().contains(OLD));
    drop(lists);

    let lists = open(&dir, &on(&[(3, Some(OLD))]));
    by_user(&lists, 3, &add("three")).unwrap();

    assert_eq!(lists.view().lists[&3].items[0].id, 3);
}

#[test]
fn with_the_saved_tabs_gone_only_waiting_lists_are_set_aside() {
    let dir = TestDir::new();
    let (lists, _) = cleared(&dir);
    by_user(&lists, 4, &add("waits")).unwrap();
    drop(lists);

    let over = open(&dir, &Tabs::StartedOver);

    let notice = over.view().notice.unwrap();
    assert!(notice.contains("saved tabs are gone") && notice.contains("checklists.json.bad"));
    let aside = fs::read_to_string(dir.path().join("checklists.json.bad")).unwrap();
    assert!(aside.contains("waits") && !aside.contains("old one"));
    assert!(texts(&over, 4).is_empty(), "a new tab with the old number");
    over.follow(4, Some(OLD));
    assert_eq!(texts(&over, 4), ["old one", "old two"]);
    drop(over);
    let again = open(&dir, &Tabs::StartedOver);
    assert!(again.view().notice.is_none());
}

#[test]
fn a_first_message_just_before_the_tab_closed_still_gives_the_chat_its_list() {
    let dir = TestDir::new();
    let (lists, world) = cleared(&dir);
    by_user(&lists, 4, &add("early")).unwrap();
    world.closed.lock().unwrap().insert(4);

    lists.follow(4, Some(NEW));
    lists.keep(&HashSet::from([3]));

    lists.follow(3, Some(NEW));
    assert_eq!(texts(&lists, 3), ["early"]);
}

#[test]
fn a_move_that_could_not_be_written_is_made_again_at_the_next_start() {
    let dir = TestDir::new();
    let (lists, _) = cleared(&dir);
    by_user(&lists, 4, &add("waits")).unwrap();
    // A folder where the temporary file goes makes the write fail.
    let temp = file(&dir).with_extension(format!("json.{}.tmp", std::process::id()));
    fs::create_dir(&temp).unwrap();
    lists.follow(4, Some(NEW));
    assert_eq!(texts(&lists, 4), ["waits"]);
    drop(lists);
    fs::remove_dir(&temp).unwrap();

    let lists = open(&dir, &on(&[(3, Some(OLD)), (4, Some(NEW))]));

    assert_eq!(texts(&lists, 4), ["waits"]);
    assert_eq!(texts(&lists, 3), ["old one", "old two"]);
}
