//! A chat's service request from the helper's call to the popup and back, with a shell that is never there.

use super::*;
use crate::services::Phase;

const COMMAND: &str = "nosuch-server --token FAKE-SECRET-token-0000";

impl World {
    /// Tab 5, started with messages off, so the helper never says hello.
    fn quiet_tab(&self) -> (Ticket, Helper) {
        let ticket = self.bridge.register(5, Path::new("acc-b"), false).unwrap();
        let helper = Helper::start(&ticket, None, None);
        (ticket, helper)
    }

    /// The same as a program of its own, already asking for a service.
    fn killable(&self) -> (Ticket, std::process::Child) {
        let ticket = self.bridge.register(5, Path::new("acc-b"), false).unwrap();
        let mut helper = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "bridge::tests::bridge_test_helper"])
            .env(AS_HELPER, "1")
            .envs(ticket.env.iter().map(|(name, value)| (*name, value)))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let request = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "add_service", "arguments": site()}});
        writeln!(helper.stdin.as_mut().unwrap(), "{request}").unwrap();
        (ticket, helper)
    }

    fn asked(&self) -> Vec<AskedView> {
        self.bridge.snapshot().services
    }

    fn one_asked(&self) -> AskedView {
        self.until(|state| state.asks.views().len() == 1);
        self.asked().remove(0)
    }

    fn none_asked(&self) {
        self.until(|state| state.asks.views().is_empty());
    }

    fn saved(&self) -> usize {
        self.peeks.services.view().services.len()
    }
}

fn site() -> Value {
    json!({ "name": "site", "command": COMMAND })
}

#[test]
fn a_request_names_its_tab_and_nothing_is_saved_before_the_click() {
    let world = World::new("2.1.317");
    let (_ticket, mut helper) = world.quiet_tab();

    helper.call("add_service", &site());
    let asked = world.one_asked();

    assert_eq!(asked.tab, 5);
    assert!(!asked.antigravity && world.bridge.is_gemini(5) != Some(true));
    assert_eq!(asked.draft.command, COMMAND, "shown whole");
    assert!(!asked.draft.start_with_app && asked.draft.restart);
    assert!(!helper.answered_within(Duration::from_millis(300)));
    assert_eq!(world.saved(), 0);
    assert!(!world.peeks.dir.path().join("services.json").exists());
    assert!(!format!("{:?}", world.bridge.snapshot()).contains("FAKE"));
}

#[test]
fn an_approval_adds_what_the_popup_held_and_the_chat_hears_of_it_without_the_command() {
    let world = World::new("2.1.317");
    let (_ticket, mut helper) = world.quiet_tab();
    helper.call("add_service", &site());
    let asked = world.one_asked();
    let approved = Draft {
        name: "my site".to_owned(),
        command: "other FAKE-SECRET-token-1111".to_owned(),
        ..asked.draft
    };

    world
        .bridge
        .decide_service(asked.id, Verdict::Approve { draft: approved })
        .unwrap();

    let (said, _) = helper.result();
    assert!(
        said.contains("\"my site\"") && said.contains("changed its command"),
        "{said}"
    );
    assert!(!said.contains("FAKE") && !said.contains("other"), "{said}");
    assert_eq!(world.saved(), 1);
    assert!(world.asked().is_empty());
    assert!(matches!(
        world.bridge.decide_service(asked.id, Verdict::Reject),
        Err(BridgeError::Gone)
    ));
}

#[test]
fn a_rejection_adds_nothing_and_says_so() {
    let world = World::new("2.1.317");
    let (_ticket, mut helper) = world.quiet_tab();
    helper.call("add_service", &site());
    let asked = world.one_asked();

    world
        .bridge
        .decide_service(asked.id, Verdict::Reject)
        .unwrap();

    assert_eq!(
        helper.result(),
        ("Not added: the user rejected it.".to_owned(), true)
    );
    assert_eq!(world.saved(), 0);
    assert!(world.asked().is_empty());
}

#[test]
fn an_approval_that_fails_keeps_the_request_and_names_the_reason() {
    let world = World::new("2.1.317");
    let (_ticket, mut helper) = world.quiet_tab();
    helper.call("add_service", &site());
    let asked = world.one_asked();
    let bad = Draft {
        command: " ".to_owned(),
        ..asked.draft.clone()
    };

    let refused = world
        .bridge
        .decide_service(asked.id, Verdict::Approve { draft: bad })
        .unwrap_err();

    assert_eq!(refused.to_string(), "a service needs a command");
    assert_eq!(world.asked(), std::slice::from_ref(&asked));
    assert_eq!(world.saved(), 0);
    world
        .bridge
        .decide_service(asked.id, Verdict::Reject)
        .unwrap();
    assert!(helper.result().1);
}

#[test]
fn one_request_per_tab_at_a_time() {
    let mut world = World::new("2.1.317");
    let (_ticket, mut helper) = world.quiet_tab();
    helper.call("add_service", &site());
    world.one_asked();

    helper.call("add_service", &site());
    let (said, error) = helper.result();
    world.helper(1).call("add_service", &site());

    assert!(error && said.contains("still deciding"), "{said}");
    world.until(|state| state.asks.views().len() == 2);
}

#[test]
fn a_cancel_takes_the_request_away_with_messages_off_and_on() {
    let mut world = World::new("2.1.317");
    let (_ticket, mut helper) = world.quiet_tab();
    let call = helper.call("add_service", &site());
    world.one_asked();
    helper.cancel(call);
    world.none_asked();

    let call = world.helper(1).call("add_service", &site());
    world.one_asked();
    world.helper(1).cancel(call);
    world.none_asked();

    assert!(
        !helper.answered_within(Duration::from_millis(200)),
        "a cancelled call has no answer"
    );
}

#[test]
fn a_request_goes_when_the_tab_leaves_the_antigravity_chat_that_made_it() {
    let world = World::new("2.1.317");
    let ticket = world.bridge.register_antigravity(5, false).unwrap();
    let mut helper = Helper::start(&ticket, None, None);
    world.bridge.shows(5, Some("a"));
    helper.call_from(Some("a"), "add_service", &site());
    let asked = world.one_asked();
    assert!(asked.antigravity && world.bridge.is_gemini(5) == Some(true));
    world.bridge.shows(5, Some("a"));
    world.bridge.shows(4, Some("b"));
    assert_eq!(world.asked().len(), 1, "still the same chat");

    // Antigravity cancels nothing here: the old chat goes on waiting unseen.
    world.bridge.shows(5, Some("b"));

    assert!(helper.result().1);
    assert!(world.asked().is_empty());
    let late = Verdict::Approve { draft: asked.draft };
    assert!(matches!(
        world.bridge.decide_service(asked.id, late),
        Err(BridgeError::Gone)
    ));
    assert_eq!(world.saved(), 0);
}

#[test]
fn a_cancel_that_comes_first_still_stops_its_request() {
    let world = World::new("2.1.317");
    let (ticket, _helper) = world.quiet_tab();
    let cancelled = ask(
        &world.bridge,
        &ticket.token,
        AskKind::Cancel {
            call: "r:1".to_owned(),
        },
    );
    assert_eq!(cancelled, Reply::Ok);

    let late = AskKind::AddService {
        call: "r:1".to_owned(),
        wanted: serde_json::from_value(site()).unwrap(),
    };
    let (bridge, token) = (world.bridge.clone(), ticket.token.clone());
    let (tx, answered) = mpsc::channel();
    thread::spawn(move || tx.send(ask(&bridge, &token, late)));
    let reply = answered.recv_timeout(WAIT).expect("it waits in the popup");

    assert!(matches!(reply, Reply::Told { error: true, .. }));
    assert!(world.asked().is_empty());
}

#[test]
fn a_closed_tab_and_a_closing_app_end_the_request() {
    let mut world = World::new("2.1.317");
    let (ticket, mut helper) = world.quiet_tab();
    helper.call("add_service", &site());
    world.one_asked();
    world.bridge.closed(&ticket.token);
    assert!(helper.result().1);
    assert!(world.asked().is_empty());

    world.helper(1).call("add_service", &site());
    world.one_asked();
    world.bridge.shutdown();
    let (said, error) = world.helper(1).result();
    assert!(error && said.contains("Cerberus closed before"), "{said}");
    world.helper(1).call("add_service", &site());
    assert!(world.helper(1).result().0.contains("is closing"));
    assert_eq!(world.saved(), 0);
}

#[test]
fn a_killed_helper_takes_its_request_with_it_with_messages_off() {
    let world = World::new("2.1.317");
    let (_ticket, mut helper) = world.killable();
    world.one_asked();

    helper.kill().unwrap();
    helper.wait().unwrap();

    world.none_asked();
    assert_eq!(world.saved(), 0);
}

#[test]
fn a_program_with_the_token_reaches_only_that_tabs_services() {
    let world = World::new("2.1.317");
    let (ticket, mut helper) = world.quiet_tab();
    let draft = Draft {
        name: "private".to_owned(),
        command: COMMAND.to_owned(),
        folder: world.peeks.folders(1).own,
        shell: None,
        start_with_app: false,
        restart: false,
    };
    let id = world.peeks.services.add(&draft).unwrap().services[0].id;

    helper.call("read_services", &json!({}));
    let (list, _) = helper.result();
    helper.call("read_services", &json!({ "service": id }));
    let (guess, guessed) = helper.result();
    let action = Action::Start;
    let direct = ask(
        &world.bridge,
        &ticket.token,
        AskKind::ControlService {
            service: id,
            action,
        },
    );

    assert!(
        list.contains("1 other service") && !list.contains("private"),
        "{list}"
    );
    assert!(guessed && guess.contains("There is no service"), "{guess}");
    assert!(matches!(direct, Reply::Told { error: true, .. }));
    let view = world.peeks.services.view();
    assert_eq!(view.services[0].phase, Phase::Stopped);
    assert_eq!(view.services[0].problem, None, "never tried");
}

/// Runs `meanwhile` while the approval of the one request is being saved, and gives the approval's result.
fn approve_with(
    world: &World,
    draft: Draft,
    meanwhile: impl FnOnce(&AskedView),
) -> Result<(), BridgeError> {
    let asked = world.one_asked();
    let (entered_tx, entered) = mpsc::channel();
    let (release, held) = mpsc::channel();
    *lock(&world.peeks.saving) = Some((entered_tx, held));
    let bridge = world.bridge.clone();
    thread::scope(|scope| {
        // Dropped if a check below fails, which lets the save go on and the test end.
        let release: Sender<()> = release;
        let verdict = Verdict::Approve { draft };
        let deciding = scope.spawn(|| bridge.decide_service(asked.id, verdict));
        entered.recv_timeout(WAIT).unwrap();
        meanwhile(&asked);
        release.send(()).unwrap();
        deciding.join().unwrap()
    })
}

fn good() -> Draft {
    Draft {
        name: "site".to_owned(),
        command: COMMAND.to_owned(),
        folder: None,
        shell: None,
        start_with_app: false,
        restart: false,
    }
}

/// One the core refuses to save.
fn bad() -> Draft {
    Draft {
        command: " ".to_owned(),
        ..good()
    }
}

#[test]
fn a_request_stays_in_the_popup_marked_busy_while_it_is_saved() {
    let world = World::new("2.1.317");
    let (_ticket, mut helper) = world.quiet_tab();
    helper.call("add_service", &site());

    let refused = approve_with(&world, bad(), |asked| {
        let busy = AskedView {
            busy: true,
            ..asked.clone()
        };
        assert_eq!(world.asked(), std::slice::from_ref(&busy));
        assert!(matches!(
            world.bridge.decide_service(asked.id, Verdict::Reject),
            Err(BridgeError::Gone)
        ));
    });

    assert!(matches!(refused, Err(BridgeError::NotAdded(_))));
    assert!(!world.one_asked().busy);
    assert!(!helper.answered_within(Duration::from_millis(100)));
}

#[test]
fn a_caller_that_leaves_while_a_failing_save_runs_takes_its_request_along() {
    for by_cancel in [true, false] {
        let world = World::new("2.1.317");
        let (ticket, mut helper) = world.quiet_tab();
        let call = helper.call("add_service", &site());

        let refused = approve_with(&world, bad(), |_| {
            if by_cancel {
                helper.cancel(call);
                world.until(|state| state.asks.left());
            } else {
                world.bridge.closed(&ticket.token);
            }
        });

        assert!(refused.is_err());
        assert!(world.asked().is_empty());
        assert_eq!(world.saved(), 0);
    }
}

#[test]
fn a_killed_helper_during_a_failing_save_leaves_nothing_behind() {
    let world = World::new("2.1.317");
    let (_ticket, mut helper) = world.killable();

    let refused = approve_with(&world, bad(), |_| {
        helper.kill().unwrap();
        helper.wait().unwrap();
        world.until(|state| state.asks.left());
    });

    assert!(refused.is_err());
    assert!(world.asked().is_empty());
}

#[test]
fn the_users_click_stands_when_the_caller_leaves_during_a_good_save() {
    let world = World::new("2.1.317");
    let (_ticket, mut helper) = world.quiet_tab();
    let call = helper.call("add_service", &site());

    approve_with(&world, good(), |_| {
        helper.cancel(call);
        world.until(|state| state.asks.left());
    })
    .unwrap();

    assert_eq!(world.saved(), 1);
    assert!(world.asked().is_empty());
}

#[test]
fn a_call_cancelled_after_the_click_hears_that_the_service_was_added() {
    for (own, added) in [(true, true), (false, true), (false, false)] {
        let world = World::new("2.1.317");
        let (ticket, _helper) = world.quiet_tab();
        // The home folder is not the tab's, as when the user picks another one in the popup.
        let draft = Draft {
            folder: own.then(|| world.peeks.folders(5).own.unwrap()),
            ..if added { good() } else { bad() }
        };
        let request = AskKind::AddService {
            call: "r:1".to_owned(),
            wanted: serde_json::from_value(site()).unwrap(),
        };
        let (bridge, token) = (world.bridge.clone(), ticket.token.clone());
        let (tx, answered) = mpsc::channel();
        thread::spawn(move || tx.send(ask(&bridge, &token, request)));

        let _ = approve_with(&world, draft, |_| {
            let call = "r:1".to_owned();
            ask(&world.bridge, &ticket.token, AskKind::Cancel { call });
            world.until(|state| state.asks.left());
        });

        let Reply::Told { text, error } = answered.recv_timeout(WAIT).unwrap() else {
            panic!("no answer in words");
        };
        assert_eq!(world.saved(), usize::from(added));
        assert_eq!(error, !added, "{text}");
        assert_eq!(text.contains("The user approved it"), added, "{text}");
        assert_eq!(text.contains("read_services"), own, "{text}");
        assert_eq!(text.contains("outside this tab's"), added && !own, "{text}");
        assert_eq!(text.starts_with("Not added"), !added, "{text}");
    }
}

#[test]
fn nothing_watches_a_caller_once_its_request_is_decided() {
    let world = World::new("2.1.317");
    let (_ticket, mut helper) = world.quiet_tab();
    let watchers = || Arc::weak_count(world.bridge.0.as_ref().unwrap());
    // Each tab's wait for a hello counts too, until it is over.
    thread::sleep(HELLO_WAIT + Duration::from_millis(300));
    let before = watchers();

    for _ in 0..3 {
        helper.call("add_service", &site());
        let asked = world.one_asked();
        world
            .bridge
            .decide_service(asked.id, Verdict::Reject)
            .unwrap();
        assert!(helper.result().1);
    }

    let started = Instant::now();
    while watchers() > before && started.elapsed() < Duration::from_secs(5) {
        thread::sleep(Duration::from_millis(20));
    }
    // Fewer when a wait for a hello was slow to end.
    assert!(watchers() <= before, "the helper still runs");
}
