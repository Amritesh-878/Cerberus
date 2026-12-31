//! An Antigravity chat that writes to a Claude tab, and what it may then read there.

use super::*;
use crate::bridge::now_ms;

const GEMINI: TabId = 5;
const MISSING: &str = "only once the user has approved a message to it";

struct Gemini {
    world: World,
    ticket: Ticket,
    helper: Helper,
}

impl Gemini {
    /// Tab 5's chat is "g", and tab 2's Claude, too old for an inbox so that messages are typed in, is on "c".
    fn new() -> Self {
        Self::with("2.1.300")
    }

    fn with(version: &str) -> Self {
        let world = World::new(version);
        world
            .bridge
            .runs(&world.tabs[&2].ticket.token.clone(), Some("c"));
        let (ticket, helper) = open(&world, GEMINI);
        world.bridge.shows(GEMINI, Some("g"));
        world.peeks.lists.follow(GEMINI, Some("g"));
        Self {
            world,
            ticket,
            helper,
        }
    }

    fn call(&mut self, name: &str, args: &Value) -> (String, bool) {
        self.helper.call_from(Some("g"), name, args);
        self.helper.result()
    }

    fn read(&mut self) -> (String, bool) {
        self.call("read_tab", &json!({"tab": "2"}))
    }

    fn write(&mut self) -> u64 {
        let args = json!({"tab": "2", "message": "is it done?"});
        self.helper.call_from(Some("g"), "send_to_tab", &args)
    }

    fn decide(&self, decision: Decision) -> Decided {
        let id = self.world.waiting();
        let typed = |_: u32, _: &[u8]| Ok(());
        self.world.bridge.decide(id, decision, typed).unwrap()
    }

    /// Writes to tab 2, and the user approves it.
    fn approved(&mut self) -> String {
        self.write();
        let text = "is it done?".to_owned();
        assert!(matches!(
            self.decide(Decision::Approve { text }),
            Decided::Prefilled { from: 5, to: 2 }
        ));
        let (told, refused) = self.helper.result();
        assert!(!refused, "{told}");
        told
    }

    /// Tab 2 finishes a turn now.
    fn replies(&self, chat: &str, text: &str) {
        self.world.peeks.replied(2, Some(chat), now_ms() + 1, text);
    }

    fn claude(&self) -> &str {
        &self.world.tabs[&2].ticket.token
    }
}

fn open(world: &World, tab: TabId) -> (Ticket, Helper) {
    let ticket = world.bridge.register_antigravity(tab, true).unwrap();
    world.bridge.attach(&ticket.token, 100 + tab);
    let offer = Offer::Antigravity { messages: true };
    let helper = Helper::start_as(offer, &ticket, None, None);
    (ticket, helper)
}

#[test]
fn a_message_from_gemini_waits_for_the_user_and_says_who_wrote_it() {
    let mut gemini = Gemini::new();
    gemini.write();
    let id = gemini.world.waiting();
    let shown = &gemini.world.bridge.snapshot().pending[0];
    assert!(shown.antigravity && (shown.from, shown.to) == (5, 2));

    let typed: Typed = Arc::default();
    let into = Arc::clone(&typed);
    let edited = Decision::Approve {
        text: "is it done yet?".to_owned(),
    };
    let decided = gemini.world.bridge.decide(id, edited, move |pty, bytes| {
        lock(&into).push((pty, bytes.to_vec()));
        Ok(())
    });

    assert!(matches!(decided, Ok(Decided::Prefilled { from: 5, to: 2 })));
    let typed = lock(&typed);
    assert_eq!((typed.len(), typed[0].0), (1, 102));
    let text = String::from_utf8(typed[0].1.clone()).unwrap();
    assert!(text.contains(
        "[Cerberus: a message from tab \"5\" (A · p / t5), a Gemini chat, approved by the user. Reply with send_to_tab to tab \"5\".]\nis it done yet?"
    ));
    assert!(!text.contains('\r'));
    let (told, refused) = gemini.helper.result();
    assert!(!refused && told.contains("comes as a new message. To wait for it"));
    assert!(told.ends_with("is it done yet?"), "{told}");
    assert!(told.contains("p / t2") && !told.contains("B ·"), "{told}");
}

// macOS always types messages in, so inbox delivery is Windows only.
#[cfg(windows)]
#[test]
fn a_message_from_gemini_reaches_the_inbox_with_no_address() {
    let mut gemini = Gemini::with("2.1.317");
    gemini.write();
    let deciding = approve_later(&gemini.world, "is it done?", no_typing);

    let bytes = gemini.world.show_arrival(2);

    assert!(matches!(
        deciding.join().unwrap().unwrap(),
        Decided::Delivered { from: 5, to: 2 }
    ));
    let sent = String::from_utf8(bytes).unwrap();
    let line: Value = serde_json::from_str(sent.lines().nth(1).unwrap()).unwrap();
    assert!(line.get("from").is_none());
    let content = line["message"]["content"].as_str().unwrap();
    assert!(content.starts_with(
        "<cross-session-message from-name=\"A · p / t5\">\n[Cerberus: a message from tab"
    ));
    let (told, _) = gemini.helper.result();
    assert_eq!(
        told,
        "Delivered to p / t2. The answer comes as a new message. To wait for it in this turn, call wait_for_tab. If none comes, read_tab gives that tab's last reply."
    );
    gemini.replies("c", "Yes, done.");
    assert!(gemini.read().0.ends_with("Yes, done."));
}

#[test]
fn nothing_of_a_claude_chat_is_read_before_the_user_approved_a_message_to_it() {
    let mut gemini = Gemini::new();
    gemini.replies("c", "FAKE-SECRET");
    let wait = json!({"tab": "2", "timeout_s": 1});

    for (name, args) in [("read_tab", json!({"tab": "2"})), ("wait_for_tab", wait)] {
        let (text, refused) = gemini.call(name, &args);
        assert!(refused && text.contains(MISSING), "{name}: {text}");
    }
    gemini.write();
    gemini.decide(Decision::Reject);
    assert!(gemini.helper.result().1);
    let (text, refused) = gemini.read();
    assert!(refused && text.contains(MISSING), "{text}");
    assert!(lock(&gemini.world.peeks.reads).is_empty());
}

#[test]
fn after_an_approval_gemini_reads_only_what_that_chat_finished_since() {
    let mut gemini = Gemini::new();
    gemini.world.peeks.replied(2, Some("c"), 1, "FAKE-SECRET");
    gemini.approved();

    let (text, refused) = gemini.read();
    assert!(
        !refused && text.contains("finished no reply since"),
        "{text}"
    );
    // Of a chat the tab was on a moment ago, or one that isn't named.
    for chat in [Some("before-the-clear"), None] {
        let peeks = &gemini.world.peeks;
        peeks.replied(2, chat, now_ms() + 1, "FAKE-SECRET");
        assert!(!gemini.read().0.contains("FAKE-SECRET"));
    }

    gemini.replies("C", "Yes, done.");
    let (text, refused) = gemini.read();
    assert!(
        !refused && text.ends_with("last finished reply:\nYes, done."),
        "{text}"
    );
    assert!(text.starts_with("Tab \"2\" (p / t2)"), "{text}");
    assert_eq!(*lock(&gemini.world.peeks.reads), [(2, 5)]);
    // Another tab of Antigravity's has no part in it.
    let (_other, mut helper) = open(&gemini.world, 6);
    gemini.world.bridge.shows(6, Some("h"));
    helper.call_from(Some("h"), "read_tab", &json!({"tab": "2"}));
    assert!(helper.result().0.contains(MISSING));
    let (text, _) = gemini.call("read_tab", &json!({"tab": "1"}));
    assert!(text.contains(MISSING), "{text}");
}

#[test]
fn a_wait_ends_with_the_answer_or_says_that_the_message_may_wait_for_enter() {
    let mut gemini = Gemini::new();
    gemini.approved();
    let wait = json!({"tab": "2", "timeout_s": 60});

    let (text, refused) = gemini.call("wait_for_tab", &wait);
    assert!(!refused && text.contains("press Enter there"), "{text}");
    assert!(text.starts_with("Tab \"2\" (p / t2) is idle"), "{text}");

    gemini.world.bridge.working(gemini.claude(), true);
    gemini.helper.call_from(Some("g"), "wait_for_tab", &wait);
    assert!(!gemini.helper.answered_within(Duration::from_millis(300)));
    gemini.replies("c", "Yes, done.");
    gemini.world.bridge.working(gemini.claude(), false);
    let (text, _) = gemini.helper.result();
    assert!(text.ends_with("read_tab gives its last reply."), "{text}");
}

#[test]
fn reading_ends_when_either_tab_goes_on_or_messages_are_switched_off() {
    type End = fn(&Gemini);
    let ends: [(&str, End); 4] = [
        ("claude goes on", |g| {
            g.world.bridge.runs(g.claude(), Some("d"));
            g.world.bridge.runs(g.claude(), Some("c"));
        }),
        ("gemini goes on", |g| {
            g.world.bridge.shows(GEMINI, Some("h"));
            g.world.bridge.shows(GEMINI, Some("g"));
        }),
        ("another tab has the chat", |g| {
            g.world.bridge.shows(GEMINI, None);
            g.world.bridge.shows(GEMINI, Some("g"));
        }),
        ("switched off and on", |g| {
            g.world.bridge.messages(false);
            g.world.bridge.messages(true);
        }),
    ];
    let ended = |what: &str, end: End| {
        let mut gemini = Gemini::new();
        gemini.approved();
        gemini.replies("c", "Yes, done.");
        // The same chats again end nothing.
        gemini.world.bridge.runs(gemini.claude(), Some("c"));
        gemini.world.bridge.shows(GEMINI, Some("g"));
        assert!(gemini.read().0.ends_with("Yes, done."), "{what}");
        gemini.world.bridge.working(gemini.claude(), true);
        let wait = json!({"tab": "2", "timeout_s": 60});
        gemini.helper.call_from(Some("g"), "wait_for_tab", &wait);
        assert!(!gemini.helper.answered_within(Duration::from_millis(100)));

        end(&gemini);

        let (waited, refused) = gemini.helper.result();
        assert!(refused, "{what}: {waited}");
        let (text, refused) = gemini.read();
        assert!(refused && text.contains(MISSING), "{what}: {text}");
        waited
    };
    for (what, end) in ends {
        // On a slow machine the wait can come only after the end, and is refused at once.
        let mut tries = (0..5).map(|_| ended(what, end));
        assert!(
            tries.any(|text| text.starts_with("Stopped waiting")),
            "{what}"
        );
    }
}

#[test]
fn messages_switched_off_stop_an_open_gemini_tab_and_leave_claudes_alone() {
    let mut gemini = Gemini::new();
    gemini.world.helper(1).send_to_tab("2", "from Claude");
    gemini.world.waiting();
    gemini.write();
    gemini.world.until(|state| state.queue.views().len() == 2);

    gemini.world.bridge.messages(false);

    let (text, refused) = gemini.helper.result();
    assert!(refused && text.contains("switched off messages"), "{text}");
    let snapshot = gemini.world.bridge.snapshot();
    let left: Vec<_> = snapshot.pending.iter().map(|p| p.from).collect();
    assert_eq!((left, snapshot.sender_gone.len()), (vec![1], 0));
    for (name, args) in [
        ("list_tabs", json!({})),
        ("send_to_tab", json!({"tab": "2", "message": "hi"})),
        ("wait_for_tab", json!({"tab": "2"})),
        ("read_tab", json!({"tab": "2"})),
    ] {
        let (text, refused) = gemini.call(name, &args);
        assert!(
            refused && text.contains("switched off messages"),
            "{name}: {text}"
        );
    }
    assert!(!gemini.call("read_checklist", &json!({})).1);
    gemini.world.helper(1).call("list_tabs", &json!({}));

    gemini.world.bridge.messages(true);
    assert!(gemini.call("list_tabs", &json!({})).0.contains("tab \"2\""));
}

/// What an approval gives while the message is typed in: `meanwhile` happens then, and it ends as `types` says.
fn approve_with(gemini: &mut Gemini, meanwhile: impl Fn(&Gemini), types: io::Result<()>) {
    gemini.write();
    let id = gemini.world.waiting();
    let types = Mutex::new(Some(types));
    let decision = Decision::Approve {
        text: "is it done?".to_owned(),
    };
    let typing = |_: u32, _: &[u8]| {
        meanwhile(gemini);
        lock(&types).take().unwrap()
    };
    gemini.world.bridge.decide(id, decision, typing).unwrap();
    gemini.helper.result();
}

#[test]
fn a_tab_that_left_and_came_back_during_the_delivery_gives_no_right_to_read() {
    type Meanwhile = fn(&Gemini);
    let cases: [(&str, Meanwhile, bool); 4] = [
        ("nothing", |_| {}, true),
        (
            "claude left",
            |g| {
                g.world.bridge.runs(g.claude(), Some("d"));
                g.world.bridge.runs(g.claude(), Some("c"));
            },
            false,
        ),
        (
            "gemini left",
            |g| {
                g.world.bridge.shows(GEMINI, Some("h"));
                g.world.bridge.shows(GEMINI, Some("g"));
            },
            false,
        ),
        (
            "off and on",
            |g| {
                g.world.bridge.messages(false);
                g.world.bridge.messages(true);
            },
            false,
        ),
    ];
    for (what, meanwhile, may) in cases {
        let mut gemini = Gemini::new();
        approve_with(&mut gemini, meanwhile, Ok(()));
        gemini.replies("c", "FAKE-SECRET");
        assert_eq!(gemini.read().0.contains("FAKE-SECRET"), may, "{what}");
    }
}

#[test]
fn while_a_newer_message_is_delivered_no_older_reply_is_read() {
    let mut gemini = Gemini::new();
    gemini.approved();
    gemini.replies("c", "Yes, done.");
    let since = |g: &Gemini| {
        let core = g.world.bridge.0.as_ref().unwrap();
        let state = core.state();
        state.readers.find((GEMINI, "g"), 2).map(|r| r.since)
    };
    let held = |g: &Gemini| assert_eq!(since(g), Some(u64::MAX));

    approve_with(&mut gemini, held, Err(io::Error::other("no")));
    assert!(gemini.read().0.ends_with("Yes, done."), "it did not arrive");

    thread::sleep(Duration::from_millis(5));
    approve_with(&mut gemini, held, Ok(()));
    assert!(gemini.read().0.contains("finished no reply since"));
}

#[test]
fn a_reply_looked_up_as_the_right_to_read_ends_is_not_given() {
    let mut gemini = Gemini::new();
    gemini.approved();
    gemini.replies("c", "FAKE-SECRET");
    let bridge = gemini.world.bridge.clone();
    *lock(&gemini.world.peeks.on_reply) = Some(Box::new(move || bridge.messages(false)));

    let (text, refused) = gemini.read();

    assert!(refused && text.contains("switched off messages"), "{text}");
    assert!(lock(&gemini.world.peeks.reads).is_empty());
}

#[test]
fn a_claude_tab_whose_chat_is_not_known_yet_gets_nothing_from_gemini() {
    let mut gemini = Gemini::new();
    let claude = gemini.claude().to_owned();
    gemini.write();
    gemini.world.waiting();
    gemini.world.bridge.runs(&claude, None);
    let text = "is it done?".to_owned();
    let decided = gemini.decide(Decision::Approve { text });
    assert!(matches!(decided, Decided::Failed { .. }));
    assert!(
        gemini
            .helper
            .result()
            .0
            .contains("doesn't know that tab's chat")
    );

    gemini.write();
    let (text, refused) = gemini.helper.result();
    assert!(refused && text.contains("Try again in a moment"), "{text}");
    assert!(gemini.world.bridge.snapshot().pending.is_empty());
}

#[test]
fn a_wait_that_ends_just_after_the_turn_says_that_the_tab_is_idle() {
    let mut gemini = Gemini::new();
    gemini.approved();
    gemini.world.bridge.working(gemini.claude(), true);
    gemini.world.bridge.working(gemini.claude(), false);

    // Shorter than the time a reply gets to be reported, so it ends first on any machine.
    let wait = json!({"tab": "2", "timeout_s": 1});
    let (text, _) = gemini.call("wait_for_tab", &wait);
    assert!(
        text.contains("is idle at its prompt, but has reported no reply"),
        "{text}"
    );
}

#[test]
fn a_waiting_message_goes_with_its_chat_its_call_or_its_program() {
    type End = fn(&mut Gemini, u64);
    let ends: [(&str, End, usize); 3] = [
        ("/clear", |g, _| g.world.bridge.shows(GEMINI, Some("h")), 1),
        ("Esc", |g, call| g.helper.cancel(call), 0),
        (
            "its agy ended",
            |g, _| g.world.bridge.closed(&g.ticket.token),
            1,
        ),
    ];
    for (what, end, said) in ends {
        let mut gemini = Gemini::new();
        let call = gemini.write();
        gemini.world.waiting();
        // A status line that names the same chat again.
        gemini.world.bridge.shows(GEMINI, Some("g"));
        assert_eq!(gemini.world.bridge.snapshot().pending.len(), 1, "{what}");

        end(&mut gemini, call);

        gemini.world.until(|state| state.queue.views().is_empty());
        let gone = gemini.world.bridge.snapshot().sender_gone;
        assert_eq!(gone.len(), said, "{what}");
    }
}

#[test]
fn a_chat_that_clear_left_can_neither_write_wait_nor_read() {
    let mut gemini = Gemini::new();
    gemini.approved();
    gemini.replies("c", "Yes, done.");
    for (name, args) in [
        ("list_tabs", json!({})),
        ("send_to_tab", json!({"tab": "2", "message": "hi"})),
        ("wait_for_tab", json!({"tab": "2"})),
        ("read_tab", json!({"tab": "2"})),
    ] {
        gemini.helper.call_from(Some("left"), name, &args);
        let (text, refused) = gemini.helper.result();
        assert!(
            refused && text.contains("gone on to another chat"),
            "{name}: {text}"
        );
    }
    assert!(gemini.world.bridge.snapshot().pending.is_empty());
}

#[test]
fn a_call_that_names_no_chat_reaches_no_message_and_hears_why() {
    let mut gemini = Gemini::new();
    gemini.approved();
    gemini.replies("c", "FAKE-SECRET");
    for (name, args) in [
        ("list_tabs", json!({})),
        ("send_to_tab", json!({"tab": "2", "message": "hi"})),
        ("wait_for_tab", json!({"tab": "2"})),
        ("read_tab", json!({"tab": "2"})),
    ] {
        gemini.helper.call(name, &args);
        let (text, refused) = gemini.helper.result();
        assert!(
            refused && text.contains("doesn't tell Cerberus which chat is asking"),
            "{name}: {text}"
        );
    }
    assert!(gemini.world.bridge.snapshot().pending.is_empty());
    assert!(lock(&gemini.world.peeks.reads).is_empty());
    // An older `agy` keeps what it had before there were messages.
    for name in ["read_notes", "read_checklist", "read_services"] {
        gemini.helper.call(name, &json!({}));
        assert!(!gemini.helper.result().1, "{name}");
    }
}

#[test]
fn gemini_sees_every_claude_tab_without_its_account_and_is_no_fault_to_show() {
    let mut gemini = Gemini::new();
    let (tabs, _) = gemini.call("list_tabs", &json!({}));
    for tab in 1..=3 {
        assert!(tabs.contains(&format!("tab \"{tab}\"")), "{tabs}");
    }
    assert!(!tabs.contains('·'), "no account name: {tabs}");
    assert!(!tabs.contains("\"5\""), "{tabs}");
    thread::sleep(HELLO_WAIT + Duration::from_millis(100));
    let notes = gemini.world.bridge.snapshot().notes;
    assert!(!notes.iter().any(|n| n.tab == 5), "no fault to show");
}
