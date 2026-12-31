use super::*;
use crate::checklist::notes::{EMPTIED, MOST_NOTES};

const CHAT: &str = "11111111-2222-3333-4444-555555555555";
const OTHER: &str = "99999999-2222-3333-4444-555555555555";

fn text(lists: &Checklists, tab: TabId) -> String {
    let view = lists.view();
    let shown = view.lists.get(&tab);
    shown.map_or_else(String::new, |s| s.notes.text.as_str().to_owned())
}

/// Written on what the tab shows now.
fn write(lists: &Checklists, tab: TabId, text: &str) -> Result<String, ChecklistError> {
    let view = lists.view();
    let (list, version) = view
        .lists
        .get(&tab)
        .map_or((0, Notes::default().version()), |s| {
            (s.list, s.notes.version.clone())
        });
    lists.notes_by_user(tab, list, text, &version)
}

fn rewrite(text: &str, version: Option<&str>) -> NotesAsk {
    NotesAsk::Rewrite {
        rewrite: Rewrite {
            text: text.to_owned(),
            version: version.map(str::to_owned),
            session: None,
        },
    }
}

fn due(lists: &Checklists, tab: TabId, session: &str, moment: Moment) -> String {
    let session = session.to_owned();
    lists.notes(tab, None, &NotesAsk::Due { session, moment }).0
}

#[test]
fn notes_stay_with_their_chat_and_clear_starts_with_none() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3, 4]));
    lists.follow(3, Some(CHAT));
    write(&lists, 3, "- cents everywhere").unwrap();
    assert!(texts(&lists, 3).is_empty());

    lists.follow(3, Some(OTHER));
    assert_eq!(text(&lists, 3), "");
    lists.follow(4, Some(CHAT));
    assert_eq!(text(&lists, 4), "- cents everywhere");

    drop(lists);
    let tabs = Tabs::Saved(BTreeMap::from([(4, Some(CHAT.to_owned()))]));
    assert_eq!(text(&open(&dir, &tabs), 4), "- cents everywhere");
}

#[test]
fn notes_and_items_are_kept_together_and_emptied_apart() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3]));
    by_user(&lists, 3, &add("an item")).unwrap();
    write(&lists, 3, "FAKE-NOTE one").unwrap();
    assert!(on_disk(&dir, "FAKE-NOTE"));

    by_user(&lists, 3, &Change::Remove { id: 1 }).unwrap();
    assert_eq!(text(&lists, 3), "FAKE-NOTE one");

    by_user(&lists, 3, &add("another")).unwrap();
    write(&lists, 3, "").unwrap();
    assert_eq!(texts(&lists, 3), ["another"]);
    assert!(!on_disk(&dir, "FAKE-NOTE"));
}

#[test]
fn what_was_written_before_the_first_message_goes_to_the_chat_below_its_own() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3, 4]));
    write(&lists, 3, "first").unwrap();
    lists.follow(3, Some(CHAT));
    assert_eq!(text(&lists, 3), "first");

    write(&lists, 4, "second").unwrap();
    by_user(&lists, 4, &add("item")).unwrap();
    lists.follow(4, Some(CHAT));
    assert_eq!(text(&lists, 3), "first\n\nsecond");
    assert_eq!(texts(&lists, 4), ["item"]);
}

#[test]
fn notes_with_no_room_in_the_chat_wait_while_the_items_go() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3, 4]));
    lists.follow(3, Some(CHAT));
    write(&lists, 3, &"x".repeat(MOST_NOTES)).unwrap();
    write(&lists, 4, "no room").unwrap();
    by_user(&lists, 4, &add("item")).unwrap();

    lists.follow(4, Some(CHAT));
    assert_eq!(text(&lists, 4).len(), MOST_NOTES);
    assert_eq!(texts(&lists, 4), ["item"]);

    lists.follow(4, Some(OTHER));
    assert_eq!(text(&lists, 4), "no room");
}

#[test]
fn a_change_made_on_older_words_is_refused_for_both() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3]));
    let first = write(&lists, 3, "one").unwrap();
    let (_, failed) = lists.notes(3, None, &rewrite("one\ntwo", Some(&first)));
    assert!(!failed);

    let late = lists.notes_by_user(3, 0, "ONE", &first).unwrap_err();
    assert!(matches!(late, ChecklistError::OtherNotes));
    for version in [Some(first.as_str()), None] {
        let (said, failed) = lists.notes(3, None, &rewrite("mine", version));
        assert!(failed && said.contains("one\ntwo") && !said.contains("mine"));
    }
    assert_eq!(text(&lists, 3), "one\ntwo");

    // The refusal names the version there is, so the next try can work.
    let now = Notes::restored("one\ntwo").version();
    let (said, _) = lists.notes(3, None, &rewrite("one\nthree", Some(&now)));
    assert!(said.starts_with("Done."));
}

#[test]
fn a_version_of_notes_deleted_since_brings_nothing_back() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3]));
    let old = write(&lists, 3, "one").unwrap();
    write(&lists, 3, "").unwrap();

    let late = lists.notes_by_user(3, 0, "one and more", &old);
    assert!(matches!(late, Err(ChecklistError::OtherNotes)));
    let (said, failed) = lists.notes(3, None, &rewrite("one and more", Some(&old)));
    assert!(failed && said.contains("without a version"), "{said}");
    assert_eq!(text(&lists, 3), "");

    let (said, _) = lists.notes(3, None, &rewrite("two", None));
    assert!(said.starts_with("Done."));
}

#[test]
fn a_page_that_was_told_no_version_writes_the_first_notes_only() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3]));

    lists.notes_by_user(3, 0, "first", "").unwrap();
    let again = lists.notes_by_user(3, 0, "second", "");

    assert!(matches!(again, Err(ChecklistError::OtherNotes)));
    assert_eq!(text(&lists, 3), "first");
}

#[test]
fn blanks_are_answered_with_the_version_that_was_kept() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3]));
    lists.follow(3, Some(CHAT));

    assert!(!lists.notes(3, None, &rewrite("\n", None)).1);
    assert_eq!(due(&lists, 3, CHAT, Moment::Message), "");
    let version = write(&lists, 3, " ").unwrap();
    assert_eq!(version, lists.view().lists[&3].notes.version);

    // With an item beside them the blanks themselves are kept.
    by_user(&lists, 3, &add("item")).unwrap();
    let version = write(&lists, 3, " ").unwrap();
    assert_eq!(version, lists.view().lists[&3].notes.version);
    assert_eq!(version, Notes::restored(" ").version());
}

#[test]
fn other_tabs_hear_of_joined_notes_that_are_as_long_as_before() {
    let dir = TestDir::new();
    let world = World::new();
    let lists = start(&dir, &saved(&[3, 4, 9]), Arc::clone(&world));
    lists.follow(3, Some(CHAT));
    let told = || -> Vec<TabId> { world.told().into_iter().map(|(tab, _)| tab).collect() };

    write(&lists, 3, "foo   ").unwrap();
    write(&lists, 4, "x").unwrap();
    told();
    lists.follow(4, Some(CHAT));
    assert_eq!(text(&lists, 3), "foo\n\nx");
    assert!(told().contains(&3));

    write(&lists, 3, "foo   ").unwrap();
    write(&lists, 9, "y").unwrap();
    lists.hold(9);
    world.closed.lock().unwrap().insert(9);
    told();
    lists.came_back(9, Some(3));
    assert_eq!(text(&lists, 3), "foo\n\ny");
    assert!(told().contains(&3));
}

#[test]
fn a_chat_is_given_its_notes_at_a_start_and_once_after_the_user_changed_them() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3]));
    lists.follow(3, Some(CHAT));
    assert_eq!(due(&lists, 3, CHAT, Moment::Start), "");
    assert_eq!(due(&lists, 3, CHAT, Moment::Message), "");

    write(&lists, 3, "- cents everywhere").unwrap();
    let told = due(&lists, 3, CHAT, Moment::Message);
    assert!(told.contains("session notes") && told.ends_with("\n- cents everywhere"));
    assert_eq!(due(&lists, 3, CHAT, Moment::Message), "");

    for _ in 0..2 {
        let again = due(&lists, 3, &CHAT.to_uppercase(), Moment::Start);
        assert!(again.ends_with("\n- cents everywhere"));
    }
    assert_eq!(due(&lists, 3, CHAT, Moment::Message), "");

    write(&lists, 3, "- euros").unwrap();
    let told = due(&lists, 3, CHAT, Moment::Message);
    assert!(told.contains("The user changed") && told.ends_with("\n- euros"));
}

#[test]
fn a_chat_that_lost_its_notes_is_given_them_with_its_next_message() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3]));
    lists.follow(3, Some(CHAT));
    write(&lists, 3, "- cents").unwrap();
    assert_ne!(due(&lists, 3, CHAT, Moment::Message), "");

    assert_eq!(due(&lists, 3, CHAT, Moment::Compacting), "");
    assert_ne!(due(&lists, 3, CHAT, Moment::Message), "");
    lists.lost(3);
    assert_ne!(due(&lists, 3, CHAT, Moment::Message), "");
    assert_eq!(due(&lists, 3, CHAT, Moment::Message), "");
}

/// A chat that was given notes which the user then emptied, with nothing on its list.
fn emptied(dir: &TestDir) -> Checklists {
    let lists = open(dir, &saved(&[3]));
    lists.follow(3, Some(CHAT));
    write(&lists, 3, "- cents").unwrap();
    assert_ne!(due(&lists, 3, CHAT, Moment::Message), "");
    write(&lists, 3, "").unwrap();
    lists
}

#[test]
fn a_chat_hears_once_that_the_user_emptied_its_notes() {
    let dir = TestDir::new();
    let lists = emptied(&dir);

    assert_eq!(due(&lists, 3, CHAT, Moment::Message), EMPTIED);
    assert_eq!(due(&lists, 3, CHAT, Moment::Message), "");
}

#[test]
fn a_resumed_chat_still_hears_it_and_a_compacted_one_has_nothing_to_forget() {
    for (moment, said) in [
        (Moment::Start, EMPTIED),
        (Moment::Compacted, ""),
        (Moment::Compacting, ""),
    ] {
        let dir = TestDir::new();
        let lists = emptied(&dir);

        assert_eq!(due(&lists, 3, CHAT, moment), "", "{moment:?}");
        assert_eq!(due(&lists, 3, CHAT, Moment::Message), said, "{moment:?}");
    }
    // The same for Antigravity, whose start and own compaction are told to Cerberus another way.
    let dir = TestDir::new();
    let lists = emptied(&dir);
    lists.starts(3);
    assert_eq!(due(&lists, 3, CHAT, Moment::Message), EMPTIED);
    let dir = TestDir::new();
    let lists = emptied(&dir);
    lists.lost(3);
    assert_eq!(due(&lists, 3, CHAT, Moment::Message), "");
}

#[test]
fn a_chat_that_emptied_its_notes_or_never_had_any_hears_nothing() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3]));
    lists.follow(3, Some(CHAT));
    assert_eq!(due(&lists, 3, CHAT, Moment::Message), "");
    // Written and emptied again before the chat was given them.
    write(&lists, 3, "never seen").unwrap();
    write(&lists, 3, "").unwrap();
    assert_eq!(due(&lists, 3, CHAT, Moment::Message), "");

    let version = write(&lists, 3, "- cents").unwrap();
    assert_ne!(due(&lists, 3, CHAT, Moment::Message), "");
    assert!(!lists.notes(3, None, &rewrite("", Some(&version))).1);
    assert_eq!(due(&lists, 3, CHAT, Moment::Message), "");
}

#[test]
fn a_program_that_starts_again_hears_that_its_notes_were_emptied_before_its_next_message() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3]));
    lists.follow(3, Some(CHAT));
    lists.starts(3);
    assert_eq!(due(&lists, 3, CHAT, Moment::Message), "", "never had any");
    write(&lists, 3, "- cents").unwrap();
    assert_ne!(due(&lists, 3, CHAT, Moment::Message), "");

    lists.starts(3);
    write(&lists, 3, "").unwrap();

    assert_eq!(due(&lists, 3, CHAT, Moment::Message), EMPTIED);
    assert_eq!(due(&lists, 3, CHAT, Moment::Message), "");
}

#[test]
fn a_tab_is_not_given_the_notes_of_a_chat_another_tab_has_open() {
    let dir = TestDir::new();
    let world = World::new();
    let lists = start(&dir, &saved(&[3, 4]), Arc::clone(&world));
    lists.follow(3, Some(CHAT));
    lists.follow(4, Some(OTHER));
    write(&lists, 4, "of the other tab").unwrap();

    for moment in [Moment::Message, Moment::Start, Moment::Compacted] {
        assert_eq!(due(&lists, 3, OTHER, moment), "", "{moment:?}");
    }
    assert_ne!(due(&lists, 4, OTHER, Moment::Message), "");
    assert_eq!(due(&lists, 3, OTHER, Moment::Compacting), "");
    assert_eq!(due(&lists, 4, OTHER, Moment::Message), "");

    // Really resumed here too, which is known only a moment later.
    assert_eq!(due(&lists, 3, OTHER, Moment::Start), "");
    lists.follow(3, Some(OTHER));
    assert_ne!(due(&lists, 3, OTHER, Moment::Message), "");
}

#[test]
fn a_chat_resumed_in_a_tab_is_given_its_notes_before_the_tab_is_seen_on_it() {
    let dir = TestDir::new();
    let world = World::new();
    let lists = start(&dir, &saved(&[3, 4]), Arc::clone(&world));
    lists.follow(4, Some(OTHER));
    write(&lists, 4, "of the closed tab").unwrap();
    // Closed, though the tabs file still has it.
    world.closed.lock().unwrap().insert(4);

    for on in [Some(CHAT), None] {
        lists.follow(3, on);
        assert_ne!(due(&lists, 3, OTHER, Moment::Start), "", "{on:?}");
        lists.follow(3, Some(OTHER));
        assert_eq!(due(&lists, 3, OTHER, Moment::Message), "", "{on:?}");
    }
}

#[test]
fn a_new_chat_hears_nothing_of_notes_emptied_in_the_old_one() {
    let dir = TestDir::new();
    let lists = emptied(&dir);

    assert_eq!(due(&lists, 3, OTHER, Moment::Message), "");
    lists.follow(3, None);
    assert_eq!(due(&lists, 3, OTHER, Moment::Message), "");
}

#[test]
fn a_program_that_starts_again_is_given_its_notes_again() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3]));
    lists.follow(3, Some(CHAT));
    write(&lists, 3, "- cents").unwrap();
    assert_ne!(due(&lists, 3, CHAT, Moment::Message), "");

    lists.starts(3);
    assert_ne!(due(&lists, 3, CHAT, Moment::Message), "");
}

#[test]
fn another_programs_chat_keeps_its_notes_though_it_has_no_file_here() {
    let dir = TestDir::new();
    let world = World::new();
    world.gone.lock().unwrap().insert(CHAT.to_owned());
    let lists = start(&dir, &saved(&[3]), Arc::clone(&world));
    lists.of_other(CHAT);
    lists.follow(3, Some(CHAT));
    write(&lists, 3, "of the first chat").unwrap();

    lists.follow(3, Some(OTHER));
    assert_eq!(text(&lists, 3), "");
    lists.follow(3, Some(CHAT));
    assert_eq!(text(&lists, 3), "of the first chat");
}

#[test]
fn the_page_hears_once_that_a_program_takes_no_notes() {
    let dir = TestDir::new();
    let world = World::new();
    let lists = start(&dir, &saved(&[3]), Arc::clone(&world));
    let by_hand = || lists.view().lists.get(&3).is_some_and(|s| s.by_hand);

    lists.follow(3, None);
    lists.by_hand(3, true);
    lists.by_hand(3, true);
    assert!(by_hand());
    assert_eq!(world.told().len(), 1);
    lists.by_hand(3, false);
    assert!(!by_hand());
}

#[test]
fn a_chat_resumed_a_moment_ago_never_rewrites_the_same_notes_of_the_one_before() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3, 4]));
    lists.follow(3, Some(CHAT));
    write(&lists, 3, "- the same").unwrap();
    lists.follow(4, Some(OTHER));
    let version = write(&lists, 4, "- the same").unwrap();
    let by = |session: &str| NotesAsk::Rewrite {
        rewrite: Rewrite {
            text: "- the other's".to_owned(),
            version: Some(version.clone()),
            session: Some(session.to_owned()),
        },
    };

    let (said, refused) = lists.notes(3, None, &by(OTHER));
    assert!(refused && said.contains("Try again"), "{said}");
    assert_eq!(text(&lists, 3), "- the same");

    lists.follow(3, Some(OTHER));
    assert!(!lists.notes(3, None, &by(&OTHER.to_ascii_uppercase())).1);
    lists.follow(3, Some(CHAT));
    assert_eq!(text(&lists, 3), "- the same");
    assert_eq!(text(&lists, 4), "- the other's");
}

#[test]
fn a_chat_is_not_told_of_notes_it_wrote_or_read_itself() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3]));
    lists.notes(3, None, &rewrite("by the chat", None));
    assert_eq!(due(&lists, 3, CHAT, Moment::Message), "");

    write(&lists, 3, "by the user").unwrap();
    let (said, _) = lists.notes(3, None, &NotesAsk::Read);
    assert!(said.contains("by the user"));
    assert_eq!(due(&lists, 3, CHAT, Moment::Message), "");
}

#[test]
fn a_new_chat_is_never_given_the_notes_of_the_one_the_tab_just_left() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3]));
    lists.follow(3, Some(CHAT));
    write(&lists, 3, "of the old chat").unwrap();

    // Claude Code is on the new chat before Cerberus has seen it.
    assert_eq!(due(&lists, 3, OTHER, Moment::Start), "");
    assert_eq!(due(&lists, 3, OTHER, Moment::Message), "");

    lists.follow(3, None);
    write(&lists, 3, "of the new chat").unwrap();
    let told = due(&lists, 3, OTHER, Moment::Message);
    assert!(told.contains("of the new chat") && !told.contains("of the old"));
    // Once the chat has its first message, what it was given stays known.
    lists.follow(3, Some(OTHER));
    assert_eq!(due(&lists, 3, OTHER, Moment::Message), "");
}

#[test]
fn notes_too_long_for_the_limit_are_refused_and_the_old_ones_stay() {
    let dir = TestDir::new();
    let lists = open(&dir, &saved(&[3]));
    write(&lists, 3, "short").unwrap();
    let long = "x".repeat(MOST_NOTES + 5);

    let error = write(&lists, 3, &long).unwrap_err();
    assert_eq!(
        error.to_string(),
        "Notes are at most 4000 characters, and these have 4005."
    );
    let now = Notes::restored("short").version();
    let (said, failed) = lists.notes(3, None, &rewrite(&long, Some(&now)));
    assert!(failed && said.contains("Shorten them") && !said.contains("xx"));
    assert_eq!(text(&lists, 3), "short");
}

#[test]
fn only_what_the_chat_changed_itself_is_told_as_its_own() {
    let dir = TestDir::new();
    let world = World::new();
    let lists = start(&dir, &saved(&[3]), Arc::clone(&world));
    let told = || std::mem::take(&mut *world.by_chat.lock().unwrap());
    lists.follow(3, Some(CHAT));
    told();

    assert!(!lists.changed_by_chat(3, None, &adds("one")).1);
    assert!(!lists.notes(3, None, &rewrite("- cents", None)).1);
    assert_eq!(told(), [Some(ByChat::Checklist), Some(ByChat::Notes)]);

    by_user(&lists, 3, &add("two")).unwrap();
    write(&lists, 3, "- euros").unwrap();
    lists.by_hand(3, true);
    lists.follow(3, Some(OTHER));
    lists.follow(3, Some(CHAT));
    assert_eq!(told(), [None; 5]);

    // Nothing is different after either.
    lists.notes(3, None, &NotesAsk::Read);
    let tick = Changes {
        tick: vec![1],
        ..Changes::default()
    };
    assert!(!lists.changed_by_chat(3, None, &tick).1);
    assert_eq!(told(), [Some(ByChat::Checklist)]);
    lists.changed_by_chat(3, None, &tick);
    assert!(told().is_empty());
}
