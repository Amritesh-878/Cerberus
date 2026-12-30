//! Which chat a list belongs to, as tabs open, clear, resume and close.

use super::*;
use crate::saved::SavedTree;
use crate::saved::tests::{project, tab};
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
    let lists = start(dir, &tabs, Arc::clone(&world));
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
    lists: Arc<Checklists>,
    saved: Saved,
    world: Arc<World>,
}

impl App {
    fn start(dir: &TestDir) -> Self {
        let tree = dir.path().join("tree.db");
        let had_tabs = tree.exists();
        let saved = Saved::open(&tree, |_| {});
        let world = World::new();
        let lists = app::start(&old_file(dir), &saved, had_tabs, Arc::clone(&world));
        Self {
            lists,
            saved,
            world,
        }
    }

    /// The tabs the window holds now, saved and on disk.
    fn tabs(&self, ids: &[TabId]) {
        self.tabs_keeping(ids, &[]);
    }

    /// The same, with the closed tabs that can still come back.
    fn tabs_keeping(&self, ids: &[TabId], keeping: &[TabId]) {
        let tree = SavedTree {
            projects: vec![project(1, "alpha")],
            tabs: ids.iter().map(|id| tab(*id, 1, None, "claude")).collect(),
            next_id: 20,
        };
        self.saved.save_keeping(tree, keeping).unwrap();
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
    assert!(app.lists.read_by_chat(4, None).0.contains("keep me"));
}

#[test]
fn a_tab_brought_back_has_its_list_with_or_without_a_chat() {
    let dir = TestDir::new();
    let app = App::start(&dir);
    app.tabs(&[3, 4]);
    app.saved.set_session(3, Cli::Claude, OLD);
    by_user(&app.lists, 3, &add("a chat's")).unwrap();
    by_user(&app.lists, 4, &add("waits")).unwrap();
    app.tabs_keeping(&[], &[3, 4]);
    app.tabs_keeping(&[8, 9], &[3, 4]);
    app.world.told();

    for (closed, tab) in [(3, 8), (4, 9)] {
        app.lists.hold(closed);
        app.saved.bring_back(closed, tab).unwrap();
        // The file is written, and lists of unknown tabs dropped, before this one is handed over.
        app.saved.flush();
        app.lists.came_back(closed, Some(tab));
    }

    assert_eq!(texts(&app.lists, 8), ["a chat's"]);
    assert_eq!(texts(&app.lists, 9), ["waits"]);
    let told = |tab, text: &str| (tab, vec![text.to_owned()]);
    assert_eq!(app.world.told(), [told(8, "a chat's"), told(9, "waits")]);

    // One that couldn't come back yet keeps its list for the next try.
    app.tabs_keeping(&[8], &[9]);
    app.lists.hold(9);
    app.lists.came_back(9, None);
    // Once it can't come back, what waited with it goes.
    app.tabs_keeping(&[8], &[9]);
    assert!(on_disk(&dir, "waits"));
    app.tabs(&[8]);
    assert!(!on_disk(&dir, "waits"));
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
    assert!(app.lists.read_by_chat(4, None).0.contains("four"));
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
fn labels_are_there_after_a_restart_and_join_the_old_chats_spelling() {
    let dir = TestDir::new();
    let (lists, world) = cleared(&dir);
    let labelled = |label: &str| Change::Add {
        text: Raw("x".to_owned()),
        label: Some(Raw(label.to_owned())),
    };
    by_user(&lists, 3, &labelled("Bug")).unwrap();
    without_file(&world, NEW);
    lists.runs(3, NEW);
    by_user(&lists, 3, &labelled("bug")).unwrap();
    by_user(&lists, 3, &labelled("question")).unwrap();
    drop(lists);

    let lists = open(&dir, &on(&[(3, Some(OLD))]));

    let items = lists.view().lists[&3].items.clone();
    let labels: Vec<_> = items.iter().map(|i| i.label.as_ref()).collect();
    let labels: Vec<_> = labels.iter().map(|l| l.map(|l| l.as_str())).collect();
    assert_eq!(
        labels,
        [None, None, Some("Bug"), Some("Bug"), Some("question")]
    );
}

#[test]
fn what_waits_stays_whole_when_the_chats_list_has_no_room() {
    let dir = TestDir::new();
    let world = World::new();
    let tabs = on(&[(3, Some(OLD))]);
    let lists = start(&dir, &tabs, Arc::clone(&world));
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

/// 1.3.0's file: a list each for tabs 3 and 4, and one of tab 2 that was emptied.
fn from_1_3_0(dir: &TestDir) {
    let item = |id: u32, text: &str| serde_json::json!({"id": id, "text": text, "done": id == 2});
    let old = serde_json::json!({"version": 1, "tabs": {
        "2": {"nextId": 40, "items": []},
        "3": {"nextId": 4, "items": [item(2, "in a chat"), item(3, "too")]},
        "4": {"nextId": 2, "items": [item(1, "in none")]},
    }});
    fs::write(old_file(dir), old.to_string()).unwrap();
}

#[test]
fn lists_from_1_3_0_go_to_each_tabs_chat_or_wait_with_the_tab() {
    let dir = TestDir::new();
    from_1_3_0(&dir);

    let lists = open(&dir, &on(&[(2, None), (3, Some(OLD)), (4, None)]));

    assert!(lists.view().notice.is_none() && !old_file(&dir).exists());
    let items = lists.view().lists[&3].items.clone();
    assert!(items[0].id == 2 && items[0].done && items[1].id == 3);
    assert_eq!(texts(&lists, 4), ["in none"]);
    by_user(&lists, 4, &add("next")).unwrap();
    assert_eq!(lists.view().lists[&4].items[1].id, 40, "above every nextId");
    drop(lists);
    let moved = open(&dir, &on(&[(9, Some(OLD)), (4, None)]));
    assert_eq!(texts(&moved, 9), ["in a chat", "too"]);
    assert_eq!(texts(&moved, 4), ["in none", "next"]);
}

#[test]
fn an_import_cut_short_before_the_file_was_deleted_is_not_made_twice() {
    let dir = TestDir::new();
    from_1_3_0(&dir);
    let tabs = on(&[(3, Some(OLD)), (4, None)]);
    let copy = fs::read(old_file(&dir)).unwrap();
    let lists = open(&dir, &tabs);
    by_user(&lists, 3, &Change::Remove { id: 2 }).unwrap();
    // As it is when the commit was made and the file not deleted yet.
    let mark = "INSERT INTO meta (key, value) VALUES ('checklists_imported', 1)";
    lists.saved.in_db(|db| db.execute(mark, [])).unwrap();
    drop(lists);
    fs::write(old_file(&dir), &copy).unwrap();

    let lists = open(&dir, &tabs);
    assert!(!old_file(&dir).exists() && lists.view().notice.is_none());
    assert!(!dir.path().join("checklists.json.bad").exists());
    assert_eq!(texts(&lists, 3), ["too"]);
    assert_eq!(texts(&lists, 4), ["in none"]);
    drop(lists);

    // The mark went with the file, so another old file is not deleted for it.
    fs::write(old_file(&dir), &copy).unwrap();
    let lists = open(&dir, &tabs);
    assert!(lists.view().notice.unwrap().contains("checklists.json.bad"));
    assert_eq!(texts(&lists, 3), ["too"]);
}

#[test]
fn an_import_that_fails_brings_nothing_over_and_keeps_the_file() {
    let dir = TestDir::new();
    from_1_3_0(&dir);
    let tabs = on(&[(3, Some(OLD)), (4, None)]);
    let copy = fs::read(old_file(&dir)).unwrap();
    // Fails on the second list, after the first went in.
    let trigger = "CREATE TRIGGER no BEFORE INSERT ON checklists WHEN NEW.tab = 4 BEGIN SELECT RAISE(ABORT, 'no'); END";
    db(&dir).in_db(|db| db.execute_batch(trigger)).unwrap();

    let lists = open(&dir, &tabs);

    assert!(lists.view().off.is_some());
    assert!(!on_disk(&dir, "in a chat"));
    assert_eq!(fs::read(old_file(&dir)).unwrap(), copy);
    allow(&lists);
    drop(lists);
    assert_eq!(texts(&open(&dir, &tabs), 3), ["in a chat", "too"]);
}

#[test]
fn with_the_saved_tabs_gone_an_old_file_is_set_aside() {
    let dir = TestDir::new();
    from_1_3_0(&dir);
    let copy = fs::read(old_file(&dir)).unwrap();

    let lists = open(&dir, &Tabs::StartedOver);

    assert!(lists.view().notice.unwrap().contains("saved tabs are gone"));
    assert!(texts(&lists, 3).is_empty());
    let kept = fs::read(dir.path().join("checklists.json.bad")).unwrap();
    assert_eq!(kept, copy);
}

#[test]
fn saving_the_tabs_leaves_every_list_in_place() {
    let dir = TestDir::new();
    let app = App::start(&dir);
    app.tabs(&[3, 4]);
    app.saved.set_session(3, Cli::Claude, OLD);
    by_user(&app.lists, 3, &add("a chat's")).unwrap();
    by_user(&app.lists, 4, &add("waits")).unwrap();

    app.tabs(&[3, 4, 5]);
    app.tabs(&[4, 3]);
    drop(app);

    let app = App::start(&dir);
    assert_eq!(texts(&app.lists, 3), ["a chat's"]);
    assert_eq!(texts(&app.lists, 4), ["waits"]);
}

#[test]
fn lists_change_while_the_tabs_are_being_saved() {
    let dir = TestDir::new();
    let app = App::start(&dir);
    app.tabs(&[3, 4]);
    let (done, all) = std::sync::mpsc::channel();
    for tab in [3, 4] {
        let (lists, done) = (Arc::clone(&app.lists), done.clone());
        thread::spawn(move || {
            for n in 0..30 {
                by_user(&lists, tab, &add(&n.to_string())).unwrap();
            }
            drop(lists);
            let _ = done.send(());
        });
    }

    for n in 0..30 {
        let chat = if n % 2 == 0 { OLD } else { NEW };
        app.saved.set_session(5, Cli::Claude, chat);
        app.tabs(if n % 2 == 0 { &[3, 4, 5] } else { &[3, 4] });
    }

    for _ in 0..2 {
        let wait = std::time::Duration::from_secs(20);
        all.recv_timeout(wait).expect("the two wait for each other");
    }
    assert_eq!(texts(&app.lists, 3).len() + texts(&app.lists, 4).len(), 60);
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
    let has = |text: &str| on_disk(&dir, text);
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
    assert!(!has(OLD));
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
        let lists = start(&dir, &on(&[(3, chat)]), world);
        lists.keep(&HashSet::from([3]));
    };
    let has = || on_disk(&dir, "old one");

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

    for late in [add("late"), Change::Tick { id: 1, done: true }] {
        let refused = lists.by_user(3, showed, &late).unwrap_err();
        assert!(matches!(refused, ChecklistError::OtherChat));
    }

    assert!(texts(&lists, 3).is_empty() && !on_disk(&dir, "late"));
    // A number the old chat still remembers names nothing here.
    by_user(&lists, 3, &add("new")).unwrap();
    let tick = Changes {
        tick: vec![1],
        ..Changes::default()
    };
    assert!(lists.changed_by_chat(3, None, &tick).1);
}

#[test]
fn a_chat_that_names_itself_reaches_only_its_own_list() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3]));
    by_user(&lists, 3, &add("waits for the next chat")).unwrap();
    let refused = |chat: &str| {
        let (read, unread) = lists.read_by_chat(3, Some(chat));
        let (changed, unchanged) = lists.changed_by_chat(3, Some(chat), &adds("late"));
        unread && unchanged && read == chat::LEFT && changed == chat::LEFT
    };

    assert!(refused(OLD), "the tab is on no chat yet");
    lists.follow(3, Some(NEW));
    assert!(refused(OLD) && !refused(&NEW.to_ascii_uppercase()));
    assert!(texts(&lists, 3).contains(&"late".to_owned()));
    assert!(!lists.read_by_chat(3, None).1);
}

#[test]
fn an_empty_list_leaves_the_file_and_its_numbers_never_come_back() {
    let dir = TestDir::new();
    let (lists, _) = cleared(&dir);
    by_user(&lists, 3, &Change::Remove { id: 1 }).unwrap();
    by_user(&lists, 3, &Change::Remove { id: 2 }).unwrap();
    assert!(!on_disk(&dir, OLD));
    drop(lists);

    let lists = open(&dir, &on(&[(3, Some(OLD))]));
    by_user(&lists, 3, &add("three")).unwrap();

    assert_eq!(lists.view().lists[&3].items[0].id, 3);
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
    refuse(&lists, "INSERT");
    lists.follow(4, Some(NEW));
    assert_eq!(texts(&lists, 4), ["waits"]);
    allow(&lists);
    drop(lists);

    let lists = open(&dir, &on(&[(3, Some(OLD)), (4, Some(NEW))]));

    assert_eq!(texts(&lists, 4), ["waits"]);
    assert_eq!(texts(&lists, 3), ["old one", "old two"]);
}

#[test]
fn a_list_that_waited_shows_at_once_when_its_tab_is_back_on_a_chat() {
    let dir = TestDir::new();
    let world = World::new();
    let lists = start(&dir, &saved(&[9]), Arc::clone(&world));
    by_user(&lists, 9, &add("waits")).unwrap();
    lists.hold(9);
    world.closed.lock().unwrap().insert(9);
    lists.follow(3, Some(NEW));
    world.told();

    lists.came_back(9, Some(3));

    assert_eq!(world.told(), [(3, vec!["waits".to_owned()])]);
    assert_eq!(texts(&lists, 3), ["waits"]);
}

fn many(lists: &Checklists, tab: TabId, name: &str, count: usize) {
    for n in 0..count {
        by_user(lists, tab, &add(&format!("{name} {n}"))).unwrap();
    }
}

#[test]
fn a_waiting_list_too_long_for_its_chat_waits_with_the_tab_that_came_back() {
    let dir = TestDir::new();
    let app = App::start(&dir);
    app.tabs(&[3, 9]);
    app.saved.set_session(3, Cli::Claude, OLD);
    many(&app.lists, 3, "chat", 99);
    many(&app.lists, 9, "waits", 2);
    app.tabs_keeping(&[], &[3, 9]);
    app.tabs_keeping(&[8], &[3, 9]);
    app.saved.set_session(8, Cli::Claude, OLD);
    app.lists.hold(9);
    app.saved.bring_back(9, 8).unwrap();

    app.lists.came_back(9, Some(8));
    app.tabs(&[8]);

    assert_eq!(texts(&app.lists, 8).len(), 99);
    drop(app);
    let app = App::start(&dir);
    app.tabs(&[8]);
    assert!(on_disk(&dir, "waits 1"), "also after a restart");
    // A chat with room for them takes them.
    app.saved.set_session(8, Cli::Claude, NEW);
    assert_eq!(texts(&app.lists, 8), ["waits 0", "waits 1"]);
}

#[test]
fn a_list_that_finds_no_room_with_its_new_tab_either_is_not_dropped() {
    let dir = TestDir::new();
    let world = World::new();
    let lists = start(&dir, &saved(&[3, 9]), Arc::clone(&world));
    many(&lists, 3, "own", 60);
    many(&lists, 9, "waits", 60);
    lists.hold(9);
    world.closed.lock().unwrap().insert(9);

    lists.came_back(9, Some(3));
    lists.keep(&HashSet::from([3]));

    assert_eq!(texts(&lists, 3).len(), 60);
    assert!(on_disk(&dir, "waits 59"));
}

#[test]
fn every_tab_on_the_chat_hears_of_a_list_that_came_back() {
    let dir = TestDir::new();
    let world = World::new();
    let lists = start(&dir, &saved(&[4, 9]), Arc::clone(&world));
    by_user(&lists, 9, &add("waits")).unwrap();
    lists.hold(9);
    world.closed.lock().unwrap().insert(9);
    lists.follow(3, Some(NEW));
    lists.follow(4, Some(NEW));
    world.told();

    lists.came_back(9, Some(3));

    let mut told = world.told();
    told.sort_unstable();
    let waits = vec!["waits".to_owned()];
    assert_eq!(told, [(3, waits.clone()), (4, waits)]);
}
