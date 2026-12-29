use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::mpsc;
use std::time::Duration;

use super::*;
use crate::accounts::testdir::TestDir;
use crate::findchat::read::tests::FAKE_CHAT;
use crate::handover::ready_found;
use crate::sessions::{slug, transcript};

const ONE: &str = "11111111-1111-4111-8111-111111111111";
const TWO: &str = "22222222-2222-4222-8222-222222222222";
const THREE: &str = "33333333-3333-4333-8333-333333333333";
const FOUR: &str = "44444444-4444-4444-8444-444444444444";

fn chat(title: &str, cwd: &str, stamp: &str, text: &str) -> String {
    let cwd_json = serde_json::to_string(cwd).unwrap();
    [
        format!(
            r#"{{"type":"user","cwd":{cwd_json},"timestamp":"{stamp}","message":{{"content":{}}}}}"#,
            serde_json::to_string(title).unwrap()
        ),
        format!(
            r#"{{"type":"assistant","timestamp":"{stamp}","message":{{"content":[{{"type":"text","text":{}}}]}}}}"#,
            serde_json::to_string(text).unwrap()
        ),
        r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"FAKE-SECRET-result sk-ant-000"}]}}"#.to_owned(),
    ]
    .join("\n")
}

fn put(home: &Path, cwd: &str, id: &str, body: &str) {
    let dir = home.join("projects").join(slug(cwd));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(format!("{id}.jsonl")), body).unwrap();
}

fn places(sources: Vec<Source>) -> Places {
    Places {
        sources,
        folders: Vec::new(),
    }
}

/// Runs one search to its end and returns its chats in the order they came.
fn search(
    finder: &ChatFinder,
    sources: Vec<Source>,
    query: &str,
    open: HashMap<String, TabId>,
) -> Vec<Found> {
    let (tx, rx) = mpsc::channel();
    let number = finder.search(
        places(sources),
        query,
        move || open.clone(),
        move |batch| {
            let _ = tx.send(batch);
        },
    );
    let mut chats = Vec::new();
    loop {
        match rx.recv_timeout(Duration::from_secs(10)).unwrap() {
            Batch::Found {
                search,
                chats: more,
            } => {
                assert_eq!(search, number);
                chats.extend(more);
            }
            Batch::Done { search, .. } => {
                assert_eq!(search, number);
                return chats;
            }
            Batch::Antigravity { .. } => panic!("Claude's search says nothing of Antigravity"),
        }
    }
}

struct Corpus {
    _dir: TestDir,
    work: Source,
    home: Source,
    alive: String,
}

fn corpus() -> Corpus {
    let dir = TestDir::new();
    let alive = dir.path().join("alpha").to_string_lossy().into_owned();
    fs::create_dir_all(&alive).unwrap();
    let gone = dir.path().join("gone").to_string_lossy().into_owned();
    let work = dir.path().join("work-account");
    let home = dir.path().join("home-account");
    put(
        &work,
        &alive,
        ONE,
        &chat(
            "Fix the login bug",
            &alive,
            "2026-11-01T10:00:00.000Z",
            "Changed the redirect.",
        ),
    );
    put(
        &work,
        &gone,
        TWO,
        &chat(
            "Write release notes",
            &gone,
            "2026-11-05T10:00:00.000Z",
            "Drafted notes for v0.5.",
        ),
    );
    put(
        &home,
        &alive,
        THREE,
        &chat(
            "Plan the trip",
            &alive,
            "2026-10-01T10:00:00.000Z",
            "Booked the train.",
        ),
    );
    // Not chats: a subagent's file in a session folder, and a file with another name.
    let sub = work
        .join("projects")
        .join(slug(&alive))
        .join(ONE)
        .join("subagents");
    fs::create_dir_all(&sub).unwrap();
    fs::write(
        sub.join("agent-1.jsonl"),
        chat("subagent", &alive, "2026-11-09T10:00:00.000Z", "x"),
    )
    .unwrap();
    fs::write(
        work.join("projects").join(slug(&alive)).join("notes.txt"),
        "x",
    )
    .unwrap();
    Corpus {
        work: Source {
            account: Some(1),
            config_dir: work,
        },
        home: Source {
            account: Some(2),
            config_dir: home,
        },
        alive,
        _dir: dir,
    }
}

#[test]
fn an_empty_search_lists_every_accounts_chats_newest_first() {
    let fx = corpus();
    let finder = ChatFinder::default();

    let mut chats = search(
        &finder,
        vec![fx.work.clone(), fx.home.clone()],
        "",
        HashMap::new(),
    );
    chats.sort_by_key(|c| std::cmp::Reverse(c.last));

    let rows: Vec<(&str, Option<u32>, bool)> = chats
        .iter()
        .map(|c| (c.title.as_str(), c.account, c.folder_exists))
        .collect();
    assert_eq!(
        rows,
        [
            ("Write release notes", Some(1), false),
            ("Fix the login bug", Some(1), true),
            ("Plan the trip", Some(2), true),
        ]
    );
    assert_eq!(chats[1].folder.as_deref(), Some(fx.alive.as_str()));
    assert!(chats.iter().all(|c| c.snippet.is_none()));
}

#[test]
fn a_pasted_id_finds_that_chat_on_whichever_account_has_it() {
    let fx = corpus();
    let finder = ChatFinder::default();
    let sources = || vec![fx.work.clone(), fx.home.clone()];

    for typed in [
        THREE.to_owned(),
        format!("claude --resume {THREE}"),
        format!("  '{}' ", THREE.to_uppercase()),
    ] {
        let chats = search(&finder, sources(), &typed, HashMap::new());
        let found: Vec<(&str, Option<u32>)> =
            chats.iter().map(|c| (c.id.as_str(), c.account)).collect();
        assert_eq!(found, [(THREE, Some(2))], "{typed}");
    }
    let missing = "44444444-4444-4444-8444-444444444444";
    assert!(search(&finder, sources(), missing, HashMap::new()).is_empty());
}

#[test]
fn only_an_id_shaped_word_counts_as_an_id() {
    assert_eq!(
        session_id_in(&format!("claude --resume {ONE}")).as_deref(),
        Some(ONE)
    );
    assert_eq!(session_id_in("login bug"), None);
    assert_eq!(session_id_in("11111111-1111-4111-8111"), None);
    assert_eq!(session_id_in("1111111g-1111-4111-8111-111111111111"), None);
}

#[test]
fn words_find_a_chat_on_any_account_with_a_line_around_the_match() {
    let fx = corpus();
    let finder = ChatFinder::default();
    let sources = vec![fx.work.clone(), fx.home.clone()];
    search(&finder, sources.clone(), "", HashMap::new());

    let train = search(&finder, sources.clone(), "TRAIN booked", HashMap::new());
    let both = search(&finder, sources.clone(), "alpha", HashMap::new());
    let none = search(&finder, sources, "giraffe zebu", HashMap::new());

    assert_eq!(train.len(), 1);
    assert_eq!(train[0].id, THREE);
    assert_eq!(train[0].snippet.as_deref(), Some("Booked the train."));
    assert_eq!(
        train[0].marks,
        [[0, 6], [11, 5]],
        "both words marked in the line"
    );
    assert_eq!(both.len(), 2, "the folder name matches both chats in it");
    assert!(both.iter().all(|c| c.place == Place::Folder));
    assert!(none.is_empty());
}

/// Runs one search and returns its chats in the list's order, as the dialog shows them.
fn ranked(finder: &ChatFinder, sources: Vec<Source>, query: &str) -> Vec<(String, Group, Place)> {
    let mut chats = search(finder, sources, query, HashMap::new());
    chats.sort_by(Found::order);
    chats
        .into_iter()
        .map(|c| (c.id, c.group, c.place))
        .collect()
}

#[test]
fn letters_in_order_find_a_title_and_mark_them() {
    let fx = corpus();
    let finder = ChatFinder::default();
    let sources = vec![fx.work.clone(), fx.home.clone()];

    let found = search(&finder, sources, "fxlog", HashMap::new());

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, ONE);
    assert_eq!(found[0].group, Group::Name);
    assert_eq!(found[0].place, Place::Title);
    assert_eq!(found[0].marks, [[0, 1], [2, 1], [8, 3]]);
}

#[test]
fn a_chat_lists_only_when_it_holds_every_word() {
    let fx = corpus();
    let finder = ChatFinder::default();
    let sources = vec![fx.work.clone(), fx.home.clone()];

    let all = ranked(&finder, sources.clone(), "booked train");
    let red = ranked(&finder, sources, "changed redirect");

    assert_eq!(all, [(THREE.to_owned(), Group::Text, Place::Text)]);
    assert_eq!(red, [(ONE.to_owned(), Group::Text, Place::Text)]);
}

#[test]
fn close_matches_come_only_when_no_chat_holds_every_word() {
    let fx = corpus();
    let finder = ChatFinder::default();
    let sources = vec![fx.work.clone(), fx.home.clone()];

    let most = ranked(&finder, sources.clone(), "notes login redirect");
    let tie = ranked(&finder, sources.clone(), "train login");
    let found = ranked(&finder, sources, "login redirect");

    assert_eq!(
        most,
        [(ONE.to_owned(), Group::Close, Place::Text)],
        "two of three words; one of three is not most"
    );
    assert_eq!(
        tie,
        [
            (ONE.to_owned(), Group::Close, Place::Text),
            (THREE.to_owned(), Group::Close, Place::Text)
        ],
        "one word each, so the newest first"
    );
    assert_eq!(
        found,
        [(ONE.to_owned(), Group::Text, Place::Text)],
        "a full match leaves no close ones"
    );
}

#[test]
fn a_misremembered_word_keeps_the_chat_below_an_exact_one() {
    let fx = corpus();
    let finder = ChatFinder::default();
    let sources = vec![fx.work.clone(), fx.home.clone()];

    let typo = ranked(&finder, sources.clone(), "relaese booked");
    let title = ranked(&finder, sources, "lgoin");

    assert_eq!(
        typo,
        [
            (THREE.to_owned(), Group::Close, Place::Text),
            (TWO.to_owned(), Group::Close, Place::Text)
        ],
        "the older exact match before the newer typo"
    );
    assert_eq!(
        title,
        [(ONE.to_owned(), Group::Text, Place::Title)],
        "a typo in the title is a title match"
    );
}

#[test]
fn a_name_match_comes_before_a_chat_whose_words_are_only_in_its_messages() {
    let fx = corpus();
    put(
        &fx.home.config_dir,
        &fx.alive,
        FOUR,
        &chat(
            "Pack for the coast",
            &fx.alive,
            "2026-11-08T10:00:00.000Z",
            "Write the release notes later.",
        ),
    );
    let finder = ChatFinder::default();
    let sources = vec![fx.work.clone(), fx.home.clone()];

    let notes = ranked(&finder, sources, "release notes");

    assert_eq!(
        notes,
        [
            (TWO.to_owned(), Group::Name, Place::Title),
            (FOUR.to_owned(), Group::Text, Place::Text)
        ],
        "the older title match first"
    );
}

#[test]
fn one_letter_lists_names_only() {
    let fx = corpus();
    let finder = ChatFinder::default();
    let sources = vec![fx.work.clone(), fx.home.clone()];

    let found = search(&finder, sources, "w", HashMap::new());

    assert!(found.iter().all(|c| c.group == Group::Name));
    assert!(found.iter().any(|c| c.id == TWO), "Write release notes");
}

#[test]
fn a_tool_result_secret_never_matches_or_reaches_a_result() {
    let fx = corpus();
    let finder = ChatFinder::default();
    let sources = vec![fx.work.clone(), fx.home.clone()];

    let listed = search(&finder, sources.clone(), "", HashMap::new());
    let secret = search(
        &finder,
        sources.clone(),
        "fake-secret-result",
        HashMap::new(),
    );
    let typo = search(&finder, sources, "secrett resullt", HashMap::new());

    assert!(secret.is_empty());
    assert!(typo.is_empty(), "a word one edit from the secret");
    assert!(
        !serde_json::to_string(&listed)
            .unwrap()
            .contains("FAKE-SECRET")
    );
}

#[test]
fn a_chat_already_in_a_tab_says_which() {
    let fx = corpus();
    let finder = ChatFinder::default();
    let open = HashMap::from([(ONE.to_owned(), 7)]);

    let chats = search(&finder, vec![fx.work.clone()], "login", open);

    assert_eq!(chats[0].open_in, Some(7));
}

#[test]
fn a_new_search_stops_the_last_and_close_forgets_what_was_read() {
    let fx = corpus();
    let finder = ChatFinder::default();
    let (tx, rx) = mpsc::channel();
    let first = finder.search(places(vec![fx.work.clone()]), "", HashMap::new, move |b| {
        let _ = tx.send(b);
    });

    let second = search(&finder, vec![fx.work.clone()], "notes", HashMap::new());

    assert_eq!(second.len(), 1);
    // The first search ended early or finished first, and it never reports after the second began.
    while let Ok(batch) = rx.try_recv() {
        let number = match batch {
            Batch::Found { search, .. }
            | Batch::Done { search, .. }
            | Batch::Antigravity { search, .. } => search,
        };
        assert_eq!(number, first);
    }
    finder.close();
    assert!(finder.cache().is_empty());
}

#[test]
fn a_search_starts_only_when_the_one_before_has_stopped() {
    let fx = corpus();
    let finder = ChatFinder::default();
    let (sent, was_sent) = mpsc::channel();
    let (go_on, may_go_on) = mpsc::channel::<()>();
    let held = Mutex::new(may_go_on);
    // The first search stands still where it hands over its chats.
    finder.search(places(vec![fx.work.clone()]), "", HashMap::new, move |_| {
        sent.send(()).unwrap();
        let _ = held.lock().unwrap().recv();
    });
    was_sent.recv_timeout(Duration::from_secs(10)).unwrap();
    let (tx, rx) = mpsc::channel();

    finder.search(places(vec![fx.work.clone()]), "", HashMap::new, move |b| {
        let _ = tx.send(b);
    });

    assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
    drop(go_on);
    assert!(rx.recv_timeout(Duration::from_secs(10)).is_ok());
}

static FOLDER_ASKED: AtomicBool = AtomicBool::new(false);
static FOLDER_ANSWERS: AtomicBool = AtomicBool::new(false);

#[test]
fn a_folder_that_does_not_answer_never_holds_up_the_next_search() {
    let fx = corpus();
    let away = Source {
        account: None,
        config_dir: fx._dir.path().join("away-account"),
    };
    put(
        &away.config_dir,
        r"Z:\away",
        FOUR,
        &chat("On a drive", r"Z:\away", "2026-11-01T10:00:00.000Z", "x"),
    );
    let finder = ChatFinder {
        is_folder: |folder| {
            if folder == Path::new(r"Z:\away") {
                FOLDER_ASKED.store(true, Ordering::Release);
                wait_for("the drive answers", || {
                    FOLDER_ANSWERS.load(Ordering::Acquire)
                });
            }
            true
        },
        ..ChatFinder::default()
    };
    let (tx, first) = mpsc::channel();
    finder.search(places(vec![away]), "", HashMap::new, move |b| {
        let _ = tx.send(b);
    });
    wait_for("the folder is asked for", || {
        FOLDER_ASKED.load(Ordering::Acquire)
    });

    let second = search(&finder, vec![fx.work.clone()], "notes", HashMap::new());

    assert_eq!(second.len(), 1);
    FOLDER_ANSWERS.store(true, Ordering::Release);
    // It ends without a word, as another search is wanted by then.
    let ended = first.recv_timeout(Duration::from_secs(10));
    assert_eq!(ended, Err(mpsc::RecvTimeoutError::Disconnected));
}

#[test]
fn only_a_chat_that_could_hold_half_of_the_words_is_read_for_a_close_match() {
    let fx = corpus();
    let finder = ChatFinder::default();
    let file = transcript(&fx.work.config_dir, &fx.alive, ONE).unwrap();
    let stamp = Stamp {
        modified: 1,
        len: 1,
    };
    let look = |query: &str| {
        let query = Query::new(query);
        let asked = Asked {
            search: 0,
            cancelled: &|| false,
            folders: &[],
            query: &query,
            words: Words::of(&query),
        };
        finder.check(&asked, &file, stamp)
    };

    assert!(matches!(look("redirect changed"), Checked::Hit(_)));
    assert!(matches!(look("redirect giraffe"), Checked::Could(_, could) if could == [true, false]));
    assert!(matches!(look("redirect giraffe quokka"), Checked::Nothing));
    assert!(matches!(look("giraffe quokka"), Checked::Nothing));
    // In the file, but only in what a tool gave back, so the read itself says how close it is.
    assert!(matches!(look("redirect secret"), Checked::Close(_)));
}

#[test]
fn a_full_read_matches_the_reader_on_a_whole_chat() {
    let dir = TestDir::new();
    let home = dir.path().join("acct");
    put(&home, r"C:\code\alpha", ONE, FAKE_CHAT);
    let finder = ChatFinder::default();

    let chats = search(
        &finder,
        vec![Source {
            account: None,
            config_dir: home,
        }],
        "dashboard",
        HashMap::new(),
    );

    assert_eq!(chats.len(), 1);
    assert_eq!(chats[0].title, "Fix the login redirect bug");
    assert_eq!(chats[0].account, None);
}

#[test]
fn a_lone_early_match_shows_while_the_rest_are_still_read() {
    let dir = TestDir::new();
    let home = dir.path().join("acct");
    let cwd = dir.path().join("w").to_string_lossy().into_owned();
    // The match is the newest chat, so it is read first, and the rest outlast the wait by far.
    let filler = format!(
        "{}
{}",
        chat("filler", &cwd, "2026-01-01T00:00:00.000Z", "nothing here"),
        format_args!(
            r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","content":"{}"}}]}}}}"#,
            "quokka ".repeat(2000)
        )
    );
    for i in 0..1500u32 {
        let id = format!("{i:08x}-0000-4000-8000-000000000000");
        put(&home, &cwd, &id, &filler);
    }
    put(
        &home,
        &cwd,
        ONE,
        &chat(
            "the one",
            &cwd,
            "2026-11-01T00:00:00.000Z",
            "a quokka appears",
        ),
    );
    let newest = std::time::SystemTime::now() + Duration::from_secs(60);
    let file = home
        .join("projects")
        .join(slug(&cwd))
        .join(format!("{ONE}.jsonl"));
    fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(newest)
        .unwrap();
    // A tool result's word gets past the raw check, so every filler is parsed in full.
    let finder = ChatFinder::with_wait(Duration::from_millis(20));
    let (tx, rx) = mpsc::channel();

    finder.search(
        places(vec![Source {
            account: None,
            config_dir: home,
        }]),
        "quokka",
        HashMap::new,
        move |b| {
            let _ = tx.send(b);
        },
    );
    let first = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    finder.close();

    assert!(matches!(first, Batch::Found { ref chats, .. } if chats[0].id == ONE));
    // Sent mid-scan, so the close stopped the search before it could finish.
    assert!(rx.recv_timeout(Duration::from_millis(500)).is_err());
}

/// What search number `search` gives for one chat with nothing typed.
fn list_one(finder: &ChatFinder, search: u64, file: &Path, stamp: Stamp) -> Checked {
    let query = Query::new("");
    let asked = Asked {
        search,
        cancelled: &|| false,
        folders: &[],
        query: &query,
        words: Words::of(&query),
    };
    finder.check(&asked, file, stamp)
}

#[test]
fn a_chat_that_grew_after_it_was_listed_is_read_to_its_new_end() {
    let fx = corpus();
    let finder = ChatFinder::default();
    let file = fx
        .work
        .config_dir
        .join("projects")
        .join(slug(&fx.alive))
        .join(format!("{ONE}.jsonl"));
    // Listed while the file was still empty.
    let stamp = Stamp {
        modified: 1,
        len: 0,
    };

    let Checked::Hit(found) = list_one(&finder, 0, &file, stamp) else {
        panic!("an empty search lists every chat");
    };

    assert!(found.meta.title.is_some());
    assert!(found.meta.folder.is_some());
}

#[test]
fn a_stopped_search_adds_nothing_to_the_cache() {
    let fx = corpus();
    let finder = ChatFinder::default();
    let file = fx
        .work
        .config_dir
        .join("projects")
        .join(slug(&fx.alive))
        .join(format!("{ONE}.jsonl"));
    let stamp = Stamp {
        modified: 1,
        len: 1,
    };
    finder.current.store(5, Ordering::Release);

    let stale = list_one(&finder, 4, &file, stamp);
    assert!(
        matches!(stale, Checked::Hit(_)),
        "it still answers its own caller"
    );
    assert!(finder.cache().is_empty());
    list_one(&finder, 5, &file, stamp);
    assert_eq!(finder.cache().len(), 1);
}

static ASKED: AtomicUsize = AtomicUsize::new(0);
static ANSWERS: AtomicBool = AtomicBool::new(false);

fn wait_for(what: &str, happened: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !happened() {
        assert!(Instant::now() < deadline, "never: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A finder whose stand-in `agy` answers with `list_agy`.
fn with_agy(list_agy: agy::Ask) -> ChatFinder {
    ChatFinder {
        list_agy,
        ..ChatFinder::default()
    }
}

/// Runs one search of both kinds and returns what came until both have ended.
fn both(
    finder: &ChatFinder,
    sources: Vec<Source>,
    query: &str,
    open: &[(&str, TabId)],
) -> Vec<Batch> {
    let (tx, rx) = mpsc::channel();
    let also = tx.clone();
    let number = finder.search(places(sources), query, HashMap::new, move |b| {
        let _ = tx.send(b);
    });
    let open: HashMap<String, TabId> = open
        .iter()
        .map(|(id, tab)| ((*id).to_owned(), *tab))
        .collect();
    finder.titles(
        number,
        query,
        move || open.clone(),
        move |b| {
            let _ = also.send(b);
        },
    );
    rx.iter().collect()
}

fn chats_in(batches: &[Batch]) -> Vec<Found> {
    let mut chats: Vec<Found> = batches
        .iter()
        .filter_map(|b| match b {
            Batch::Found { chats, .. } => Some(chats.clone()),
            _ => None,
        })
        .flatten()
        .collect();
    chats.sort_by(Found::order);
    chats
}

fn ended(batches: &[Batch]) -> Option<(usize, Titles)> {
    batches.iter().find_map(|b| match b {
        Batch::Antigravity {
            searched, state, ..
        } => Some((*searched, *state)),
        _ => None,
    })
}

#[test]
fn antigravitys_chats_join_the_list_by_title_with_the_tab_that_has_them() {
    let fx = corpus();
    let finder = with_agy(|_| agy::tests::listed(agy::tests::TABLE));
    let sources = || vec![fx.work.clone(), fx.home.clone()];

    let login = both(&finder, sources(), "login", &[(agy::tests::ONE, 9)]);
    let id = both(
        &finder,
        sources(),
        &format!("agy --conversation={}", agy::tests::TWO),
        &[],
    );

    let chats = chats_in(&login);
    let agys: Vec<_> = chats.iter().filter(|c| c.cli == Cli::Agy).collect();
    assert_eq!(agys.len(), 1);
    assert_eq!(
        (agys[0].id.as_str(), agys[0].open_in),
        (agy::tests::ONE, Some(9))
    );
    assert_eq!((agys[0].account, &agys[0].folder), (None, &None));
    assert!(chats.iter().any(|c| c.cli == Cli::Claude));
    assert_eq!(ended(&login), Some((3, Titles::Listed)));
    let ids: Vec<_> = chats_in(&id).into_iter().map(|c| c.id).collect();
    assert_eq!(ids, [agy::tests::TWO]);
    assert_eq!(ended(&id), Some((1, Titles::Listed)));
}

#[test]
fn a_failing_or_missing_agy_leaves_claudes_results_as_they_were() {
    let fx = corpus();
    let sources = || vec![fx.work.clone(), fx.home.clone()];
    let mut alone = search(&ChatFinder::default(), sources(), "", HashMap::new());
    alone.sort_by(Found::order);

    let agys: [(agy::Ask, Titles); 2] = [
        (|_| Listed::Failed, Titles::Failed),
        (|_| Listed::Missing, Titles::Missing),
    ];
    for (agy, state) in agys {
        let batches = both(&with_agy(agy), sources(), "", &[]);

        assert_eq!(chats_in(&batches), alone);
        assert_eq!(ended(&batches), Some((0, state)));
    }
}

#[test]
fn a_slow_agy_is_asked_once_an_opening_and_never_holds_claudes_results() {
    let fx = corpus();
    let finder = with_agy(|_| {
        ASKED.fetch_add(1, Ordering::SeqCst);
        wait_for("the gate", || ANSWERS.load(Ordering::SeqCst));
        agy::tests::listed(agy::tests::TABLE)
    });
    let (tx, rx) = mpsc::channel();
    let first = finder.search(places(vec![fx.work.clone()]), "", HashMap::new, |_| {});
    let old = tx.clone();
    finder.titles(first, "", HashMap::new, move |b| {
        let _ = old.send(b);
    });

    wait_for("the first ask", || ASKED.load(Ordering::SeqCst) == 1);
    // The next keystroke, while `agy` still runs.
    let claudes = search(&finder, vec![fx.work.clone()], "login", HashMap::new());
    let second = finder.current.load(Ordering::Acquire);
    finder.titles(second, "login", HashMap::new, move |b| {
        let _ = tx.send(b);
    });

    assert!(!claudes.is_empty());
    let answered = |f: &ChatFinder| f.listing().as_ref().is_some_and(|l| l.answered());
    assert!(!answered(&finder), "Claude's came while `agy` still ran");
    ANSWERS.store(true, Ordering::SeqCst);
    let batches: Vec<_> = rx.iter().collect();
    assert_eq!(
        chats_in(&batches).len(),
        1,
        "only the newest search answers"
    );
    assert_eq!(ended(&batches), Some((3, Titles::Listed)));
    assert_eq!(ASKED.load(Ordering::SeqCst), 1);
    finder.close();
    assert!(finder.listing().is_none(), "the titles left memory");
    both(&finder, vec![fx.work.clone()], "", &[]);
    assert_eq!(ASKED.load(Ordering::SeqCst), 2, "a new opening asks again");
}

#[test]
fn the_next_opening_never_finds_the_last_ones_answer() {
    let fx = corpus();
    let finder = with_agy(|_| Listed::Failed);
    both(&finder, vec![fx.work.clone()], "", &[]);
    assert!(finder.listing().is_some());
    let before = finder.current.load(Ordering::Acquire);
    // Stops the close halfway, after its number has moved on.
    let cache = finder.cache();
    let closing = finder.clone();
    let close = std::thread::spawn(move || closing.close());
    wait_for("the close", || {
        finder.current.load(Ordering::Acquire) > before
    });

    let left = finder.listing().is_some();
    drop(cache);
    close.join().unwrap();

    assert!(!left);
}

static LISTING: AtomicBool = AtomicBool::new(false);
static STOPPED: AtomicBool = AtomicBool::new(false);

#[test]
fn closing_stops_an_agy_that_still_lists_and_shows_nothing_of_it() {
    let finder = with_agy(|closed| {
        LISTING.store(true, Ordering::SeqCst);
        wait_for("the close", || closed.load(Ordering::SeqCst));
        STOPPED.store(true, Ordering::SeqCst);
        agy::tests::listed(agy::tests::TABLE)
    });
    let (tx, rx) = mpsc::channel();
    let search = finder.current.load(Ordering::Acquire);
    finder.titles(search, "", HashMap::new, move |b| {
        let _ = tx.send(b);
    });
    wait_for("the ask", || LISTING.load(Ordering::SeqCst));
    let listing = Arc::downgrade(finder.listing().as_ref().unwrap());

    finder.close();

    wait_for("the stop", || STOPPED.load(Ordering::SeqCst));
    assert_eq!(rx.iter().count(), 0, "no title is sent");
    wait_for("the titles to go", || listing.strong_count() == 0);
}

#[test]
fn a_tab_that_moved_on_while_agy_listed_is_not_offered() {
    let finder = with_agy(|_| {
        MOVED.store(true, Ordering::SeqCst);
        agy::tests::listed(agy::tests::TABLE)
    });
    let open = || {
        let tab = if MOVED.load(Ordering::SeqCst) { 5 } else { 4 };
        HashMap::from([(agy::tests::ONE.to_owned(), tab)])
    };
    let (tx, rx) = mpsc::channel();
    let search = finder.current.load(Ordering::Acquire);
    finder.titles(search, "login", open, move |b| {
        let _ = tx.send(b);
    });

    let chats = chats_in(&rx.iter().collect::<Vec<_>>());

    assert_eq!(chats[0].open_in, Some(5));
}

static MOVED: AtomicBool = AtomicBool::new(false);

#[test]
fn a_chat_is_found_by_its_file_name_on_the_account_with_its_newest_copy() {
    let dir = TestDir::new();
    let main = dir.path().join(".claude-main");
    let work = dir.path().join(".claude-work");
    // Not a transcript at all: only the name is looked at.
    put(&main, r"C:\code\api", ONE, "not json");
    std::thread::sleep(Duration::from_millis(20));
    put(&work, r"C:\code\other", ONE, "not json");
    let sources = [
        Source {
            account: Some(0),
            config_dir: main.clone(),
        },
        Source {
            account: Some(1),
            config_dir: work,
        },
    ];
    let open = HashMap::from([(TWO.to_owned(), 7)]);

    assert_eq!(
        holder(&sources, &ONE.to_ascii_uppercase(), &open),
        Some(Held {
            account: Some(1),
            open_in: None
        })
    );
    put(&main, r"C:\code\api", TWO, "");
    assert_eq!(
        holder(&sources, TWO, &open),
        Some(Held {
            account: Some(0),
            open_in: Some(7)
        })
    );
    assert_eq!(holder(&sources, THREE, &open), None);
}

/// A chat begun in alpha whose tab was moved to beta, with the older copy left in alpha.
fn moved_chat(home: &Path, alpha: &str, beta: &str, after: &str) {
    let before = chat("Begun here", alpha, "2026-11-01T10:00:00.000Z", "giraffe");
    put(home, alpha, ONE, &before);
    std::thread::sleep(Duration::from_millis(20));
    put(home, beta, ONE, &format!("{before}\n{after}"));
}

#[test]
fn a_chat_moved_to_another_folder_is_one_row_that_opens_its_newest_copy() {
    let dir = TestDir::new();
    let home = dir.path().join("acct");
    let folder = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
    let (alpha, beta) = (folder("alpha"), folder("beta"));
    let after = chat("More", &beta, "2026-11-02T10:00:00.000Z", "zebra");
    moved_chat(&home, &alpha, &beta, &after);
    let source = Source {
        account: Some(1),
        config_dir: home.clone(),
    };

    // "beta zebra" also needs the folder's own name, which only the newer records hold.
    for query in ["", "zebra", "giraffe", "beta zebra", ONE] {
        let found = search(
            &ChatFinder::default(),
            vec![source.clone()],
            query,
            HashMap::new(),
        );

        assert_eq!(found.len(), 1, "{query:?}: {found:?}");
        assert_eq!(found[0].folder.as_deref(), Some(beta.as_str()), "{query:?}");
        ready_found(&home, &beta, ONE).unwrap();
        let opens = transcript(&home, &beta, ONE).unwrap();
        assert!(fs::read_to_string(opens).unwrap().contains("zebra"));
    }
}

#[test]
fn a_moved_chat_not_written_in_since_is_in_the_folder_a_tab_or_project_has() {
    let dir = TestDir::new();
    let home = dir.path().join("acct");
    let folder = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
    let (alpha, beta) = (folder("alpha"), folder("beta"));
    let body = chat("Begun here", &alpha, "2026-11-01T10:00:00.000Z", "giraffe");
    put(&home, &beta, ONE, &body);
    let file = home
        .join("projects")
        .join(slug(&beta))
        .join(format!("{ONE}.jsonl"));

    let known = meta_at(&file, &[folder("gamma"), beta.clone()], &|| false).unwrap();
    let unknown = meta_at(&file, &[], &|| false).unwrap();

    assert_eq!(known.folder, Some(beta));
    assert_eq!(unknown.folder.as_ref(), Some(&alpha));
    // Nothing names beta, so the chat opens where it began, with the copy brought there.
    ready_found(&home, &alpha, ONE).unwrap();
    let opens = transcript(&home, &alpha, ONE).unwrap();
    assert_eq!(fs::read_to_string(opens).unwrap(), body);
}

#[test]
fn an_older_copy_in_the_folder_a_chat_opens_in_gives_way_to_the_newest() {
    let dir = TestDir::new();
    let home = dir.path().join("acct");
    let (alpha, beta) = (r"C:\code\alpha", r"C:\code\beta");
    moved_chat(&home, alpha, beta, "zebra");

    ready_found(&home, alpha, ONE).unwrap();

    let opens = transcript(&home, alpha, ONE).unwrap();
    assert!(fs::read_to_string(&opens).unwrap().contains("zebra"));
    let kept = opens.with_file_name(format!("{ONE}.jsonl.cerberus-old"));
    assert!(kept.is_file(), "the older copy is kept beside it");
    assert!(ready_found(&home, alpha, TWO).is_err(), "no such chat");
}

#[test]
fn a_moved_chat_is_found_by_the_name_of_its_new_folder() {
    let dir = TestDir::new();
    let home = dir.path().join("acct");
    let folder = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
    let (alpha, beta) = (folder("alpha"), folder("beta"));
    let body = chat("Begun here", &alpha, "2026-11-01T10:00:00.000Z", "giraffe");
    // No record names beta, only the folder that a tab or project has.
    put(&home, &beta, ONE, &body);
    let find = |query: &str| {
        let (tx, rx) = mpsc::channel();
        let source = Source {
            account: Some(1),
            config_dir: home.clone(),
        };
        let places = Places {
            sources: vec![source],
            folders: vec![beta.clone()],
        };
        let finder = ChatFinder::default();
        finder.search(places, query, HashMap::new, move |batch| {
            let _ = tx.send(batch);
        });
        let batches: Vec<Batch> = rx.iter().collect();
        chats_in(&batches)
    };

    for query in ["beta giraffe", "giraffe beta", "bta giraffe"] {
        let found = find(query);
        assert_eq!(found.len(), 1, "{query}");
        assert_eq!(found[0].folder.as_deref(), Some(beta.as_str()));
    }
    assert_eq!(
        find("gamma giraffe")
            .iter()
            .filter(|c| c.group != Group::Close)
            .count(),
        0
    );
}

#[test]
fn search_and_opening_pick_the_same_copy_when_the_times_are_equal() {
    let dir = TestDir::new();
    let home = dir.path().join("acct");
    let folder = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
    // Made last, yet first by name, so neither the order on disk nor the time tells.
    let (older, newer, opened) = (folder("b"), folder("a"), folder("c"));
    let at = std::time::SystemTime::now();
    for (cwd, word) in [(&older, "giraffe"), (&newer, "zebra")] {
        let body = chat("Begun here", &opened, "2026-11-01T10:00:00.000Z", word);
        put(&home, cwd, ONE, &body);
        let file = home
            .join("projects")
            .join(slug(cwd))
            .join(format!("{ONE}.jsonl"));
        fs::File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(at)
            .unwrap();
        std::thread::sleep(Duration::from_millis(30));
    }
    let source = Source {
        account: Some(1),
        config_dir: home.clone(),
    };
    let finds = |word: &str| {
        let sources = vec![source.clone()];
        !search(&ChatFinder::default(), sources, word, HashMap::new()).is_empty()
    };
    let shown = if finds("zebra") { "zebra" } else { "giraffe" };
    assert!(
        !(finds("zebra") && finds("giraffe")),
        "one copy is searched"
    );

    ready_found(&home, &opened, ONE).unwrap();

    let opens = transcript(&home, &opened, ONE).unwrap();
    assert!(fs::read_to_string(&opens).unwrap().contains(shown));
    // The same times again, so opening it once more must not take it for an older one.
    for cwd in [&newer, &opened] {
        let copy = transcript(&home, cwd, ONE).unwrap();
        let file = fs::File::options().write(true).open(copy).unwrap();
        file.set_modified(at).unwrap();
    }
    ready_found(&home, &opened, ONE).unwrap();
    assert_eq!(fs::read_dir(opens.parent().unwrap()).unwrap().count(), 1);
}

#[test]
fn a_known_folder_is_taken_before_the_file_is_searched() {
    let dir = TestDir::new();
    let home = dir.path().join("acct");
    // Both have one project folder, so which of them comes back shows where it was looked for.
    let (began, recorded, known) = (r"C:\code\alpha", r"C:\code\be.ta", r"C:\code\be-ta");
    let body = [began, recorded]
        .map(|cwd| chat("Begun here", cwd, "2026-11-01T10:00:00.000Z", "giraffe"))
        .join("\n");
    put(&home, recorded, ONE, &body);
    let file = home
        .join("projects")
        .join(slug(recorded))
        .join(format!("{ONE}.jsonl"));

    let with = |folders: &[String]| meta_at(&file, folders, &|| false).unwrap().folder;

    assert_eq!(with(&[known.to_owned()]).as_deref(), Some(known));
    assert_eq!(with(&[]).as_deref(), Some(recorded));
}
