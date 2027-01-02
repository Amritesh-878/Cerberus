//! Messages to an Antigravity chat, over the real pipe and through the real hooks' helper.

use super::*;
use crate::bridge::check::prefill_agy;
use crate::bridge::mcp::Client;
use crate::bridge::outbox::Why as Waits;
use crate::bridge::serve::Caller;
use crate::bridge::wire::{MOST_LINE, MOST_MESSAGE};
use crate::checklist::notes::Moment;
use crate::live::agy::AgentState::{self, Asking, Idle, Working};
use crate::live::agy_notes::TOO_LATE;
use crate::live::agy_work::tests::{CHAT, SUB, hook};
use crate::live::{agy_notes, agy_work};

const GEMINI: TabId = 5;
const OTHER_CHAT: &str = "55555555-5555-4555-8555-555555555555";
const HI: &str = "is the build green?";

/// What stands in the prompt after this message from tab 1.
fn text_of(message: &str) -> String {
    prefill_agy(&format!(
        "[Cerberus: message MARK from tab \"1\" (Claude, p / t1), approved by the user. Reply with send_to_tab to tab \"1\".]\n{message}"
    ))
}

/// The same with the message's own mark left out.
fn unmarked(text: &str) -> String {
    let Some((before, after)) = text.split_once("[Cerberus: message ") else {
        return text.to_owned();
    };
    let (mark, after) = after.split_once(' ').unwrap();
    assert_eq!(mark.len(), 4, "{text}");
    format!("{before}[Cerberus: message MARK {after}")
}

struct Agy {
    ticket: Ticket,
    chat: &'static str,
}

impl Agy {
    fn open(world: &World, tab: TabId, chat: &'static str) -> Self {
        let ticket = world.bridge.register_antigravity(tab, true).unwrap();
        world.bridge.attach(&ticket.token, 100 + tab);
        world.bridge.shows(tab, Some(chat));
        Self { ticket, chat }
    }

    /// Its first turn, which has no tools, is over.
    fn ready(world: &World, tab: TabId, chat: &'static str) -> Self {
        let agy = Self::open(world, tab, chat);
        agy.step();
        assert_eq!(agy.stop(), "{}");
        world.bridge.agy_is(tab, Idle);
        agy
    }

    fn run(&self, mode: &str, input: &str) -> String {
        self.run_on(mode, input.as_bytes())
    }

    fn run_on(&self, mode: &str, input: impl Read) -> String {
        let var = |name: &str| {
            let found = self.ticket.env.iter().find(|(n, _)| *n == name);
            found.map(|(_, value)| value.clone())
        };
        let env = helper::Env {
            pipe: None,
            token: None,
            messages: true,
            bridge: var(BRIDGE_VAR),
            bridge_token: var(TOKEN_VAR),
        };
        let mut out = Vec::new();
        helper::run(&[mode.to_owned()], input, &mut out, &env);
        String::from_utf8(out).unwrap()
    }

    fn step_by(&self, by: &str, more: &Value) -> String {
        let input = hook(by, "PreInvocation", more).replace(CHAT, self.chat);
        self.run(agy_notes::MODE, &input)
    }

    /// What the hook before a call of the model gives it, as the user's words.
    fn step(&self) -> Vec<String> {
        let answer = self.step_by(CHAT, &json!({ "invocationNum": 0 }));
        let answer: Value = serde_json::from_str(&answer).unwrap();
        let steps = answer["injectSteps"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let said = |step: &Value| step["userMessage"].as_str().map(str::to_owned);
        steps.iter().filter_map(said).collect()
    }

    fn stop(&self) -> String {
        let input = hook(CHAT, "Stop", &json!({})).replace(CHAT, self.chat);
        self.run(agy_work::MODE, &input)
    }
}

struct Room {
    world: World,
    agy: Agy,
}

impl Room {
    /// Tab 1 is a Claude chat, and tab 5 an Antigravity one after its first turn.
    fn new() -> Self {
        Self::with("2.1.317")
    }

    fn with(version: &str) -> Self {
        let world = World::new(version);
        let agy = Agy::ready(&world, GEMINI, CHAT);
        Self { world, agy }
    }

    /// The same with a chat that was just resumed and has had no turn.
    fn resumed() -> Self {
        let world = World::new("2.1.317");
        let agy = Agy::open(&world, GEMINI, CHAT);
        world.bridge.agy_is(GEMINI, Idle);
        Self { world, agy }
    }

    /// The same with a new tab at the prompt of its empty chat.
    fn empty() -> Self {
        let world = World::new("2.1.317");
        let ticket = world.bridge.register_antigravity(GEMINI, true).unwrap();
        world.bridge.attach(&ticket.token, 100 + GEMINI);
        world.bridge.shows_empty(GEMINI);
        world.bridge.agy_is(GEMINI, Idle);
        let agy = Agy { ticket, chat: CHAT };
        Self { world, agy }
    }

    fn is(&self, now: AgentState) {
        *lock(&self.world.peeks.asking) = if now == Asking {
            vec![GEMINI]
        } else {
            Vec::new()
        };
        self.world.bridge.agy_is(GEMINI, now);
        self.world.bridge.agy_works(GEMINI, now != Idle);
    }

    fn send(&mut self) -> u64 {
        self.world.helper(1).send_to_tab("5", HI);
        self.world.waiting()
    }

    fn approve(&self, id: u64) -> Decided {
        let text = HI.to_owned();
        self.world
            .bridge
            .decide(id, Decision::Approve { text }, no_typing)
            .unwrap()
    }

    fn sent(&mut self) -> Decided {
        let id = self.send();
        self.approve(id)
    }

    fn told(&mut self) -> (String, bool) {
        self.world.helper(1).result()
    }

    fn typed(&self) -> Vec<String> {
        let typed = lock(&self.world.peeks.typed);
        let text = |(pty, bytes): &(u32, Vec<u8>)| {
            assert_eq!(*pty, 105);
            unmarked(std::str::from_utf8(bytes).unwrap())
        };
        typed.iter().map(text).collect()
    }

    /// What tab 1 hears with its next call, news included.
    fn list(&mut self) -> (String, bool) {
        self.world.helper(1).call("list_tabs", &json!({}));
        self.told()
    }

    /// A message that Antigravity took and the tab never showed, with the tab idle again.
    fn unseen(&mut self) -> u64 {
        self.agy.step();
        self.is(Working);
        let id = self.send();
        self.approve(id);
        assert_eq!(self.agy.step().len(), 1);
        assert_eq!(self.landed(), Decided::Unconfirmed { id, from: 1, to: 5 });
        assert!(self.told().0.contains("had not shown it"));
        assert_eq!(self.agy.stop(), "{}");
        self.is(Idle);
        id
    }

    /// The popup's "Type it in instead".
    fn type_in(&self, id: u64) -> Result<Decided, BridgeError> {
        self.world.bridge.type_in(id, no_typing)
    }

    /// Waits for this end, past any word on why it still waits.
    fn lands(&self, end: &Decided) {
        loop {
            let landed = self.landed();
            if !matches!(landed, Decided::Waiting { .. }) {
                assert_eq!(landed, *end);
                return;
            }
        }
    }

    fn shows(&self, bytes: &[u8]) {
        self.world.bridge.output(&self.agy.ticket.token, bytes);
    }

    /// Antigravity draws this message as the user's own words, wrapped in a narrow pane.
    fn draws(&self, message: &str) {
        let drawn = message.replacen(" from tab", "\r\n  from tab", 1);
        self.shows(format!("\x1b[1m> \x1b[m{drawn}").as_bytes());
    }

    /// The next word of a message that was still on its way when it was approved.
    fn landed(&self) -> Decided {
        let end = Instant::now() + WAIT;
        while Instant::now() < end {
            if let Some((_, decided)) = lock(&self.world.peeks.landed).pop() {
                return decided;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("nothing landed");
    }
}

#[test]
fn an_idle_chat_has_it_typed_without_enter_and_both_sides_are_told() {
    let mut room = Room::new();
    let id = room.send();
    let shown = &room.world.bridge.snapshot().pending[0];
    assert!(shown.to_antigravity && !shown.antigravity);

    assert_eq!(room.approve(id), Decided::Prefilled { from: 1, to: 5 });

    let typed = room.typed();
    assert_eq!(typed, [text_of(HI)], "no account's name goes to Google");
    assert!(!typed[0].contains('\r'));
    let (told, refused) = room.told();
    assert!(
        !refused && told.contains("when the user presses Enter there"),
        "{told}"
    );
    assert!(
        room.agy.step().is_empty() && room.agy.stop() == "{}",
        "once"
    );
}

#[test]
fn a_working_chat_gets_it_with_its_next_step_and_never_again() {
    let mut room = Room::new();
    room.agy.step();
    room.is(Working);
    assert!(matches!(
        room.sent(),
        Decided::Waiting {
            why: Some(Waits::Step),
            ..
        }
    ));
    // A subagent's call is not the chat's.
    let sub = json!({ "invocationNum": 0, "rootConversationId": CHAT });
    assert_eq!(room.agy.step_by(SUB, &sub), "{}");

    let got = room.agy.step();
    room.draws(&got[0]);

    assert_eq!(got.len(), 1);
    assert!(got[0].ends_with(HI));
    assert_eq!(room.landed(), Decided::Delivered { from: 1, to: 5 });
    let (told, refused) = room.told();
    assert!(
        !refused && told.starts_with("Delivered to A \u{b7} p / t5."),
        "{told}"
    );
    assert_eq!(room.agy.stop(), "{}");
    room.is(Idle);
    thread::sleep(Duration::from_millis(100));
    assert!(room.agy.step().is_empty() && room.typed().is_empty());
}

#[test]
fn a_turn_that_ends_goes_on_for_it() {
    let mut room = Room::new();
    room.agy.step();
    room.is(Working);
    room.sent();

    let answer: Value = serde_json::from_str(&room.agy.stop()).unwrap();

    assert_eq!(answer["decision"], "continue");
    room.is(Idle);
    assert_eq!(room.agy.step().len(), 1);
    assert_eq!(room.agy.stop(), "{}");
    assert!(room.typed().is_empty());
}

#[test]
fn a_message_the_tab_never_shows_is_not_sent_again_unless_asked() {
    let mut room = Room::new();
    let id = room.unseen();
    assert!(room.agy.step().is_empty() && room.typed().is_empty());
    room.agy.stop();
    let instead = room.type_in(id).unwrap();
    assert_eq!(instead, Decided::Prefilled { from: 1, to: 5 });
    assert_eq!(room.typed(), [text_of(HI)]);
    assert!(matches!(room.type_in(id), Err(BridgeError::NotKept)));
    // The sender was told that it had not shown, so this is news for it.
    let (told, _) = room.list();
    assert!(
        told.contains("Your earlier message to A \u{b7} p / t5: Approved and placed"),
        "{told}"
    );
}

#[test]
fn typing_it_in_instead_waits_for_the_prompt_and_never_goes_with_a_step() {
    let mut room = Room::new();
    let id = room.unseen();
    lock(&room.world.peeks.prompt).0 = Prompt::Away;

    let waits = room.type_in(id).unwrap();
    assert!(
        matches!(
            waits,
            Decided::Waiting {
                why: Some(Waits::Away),
                ..
            }
        ),
        "a menu is open: {waits:?}"
    );
    thread::sleep(Duration::from_millis(100));
    assert!(room.typed().is_empty());
    // The user goes on without it.
    assert!(room.agy.step().is_empty());
    room.is(Working);
    assert_eq!(room.agy.stop(), "{}");
    lock(&room.world.peeks.prompt).0 = Prompt::Empty;
    room.is(Idle);

    room.lands(&Decided::Prefilled { from: 1, to: 5 });
    assert_eq!(room.typed(), [text_of(HI)]);
}

#[test]
fn nothing_is_typed_in_instead_once_the_chat_or_the_switch_has_changed() {
    type End = fn(&Room);
    let ends: [(&str, End); 5] = [
        ("/clear", |r| {
            r.world.bridge.shows(GEMINI, Some(OTHER_CHAT));
        }),
        ("/clear and back", |r| {
            r.world.bridge.shows(GEMINI, Some(OTHER_CHAT));
            r.world.bridge.shows(GEMINI, Some(CHAT));
        }),
        ("another tab has it", |r| r.world.bridge.shows(GEMINI, None)),
        ("off and on", |r| {
            r.world.bridge.messages(false);
            r.world.bridge.messages(true);
        }),
        ("closed", |r| r.world.bridge.closed(&r.agy.ticket.token)),
    ];
    for (what, end) in ends {
        let mut room = Room::new();
        let id = room.unseen();

        end(&room);

        assert_eq!(room.landed(), Decided::TooLate, "{what}");
        let refused = room.type_in(id).unwrap_err().to_string();
        assert!(refused.contains("can't be typed in any more"), "{what}");
        thread::sleep(Duration::from_millis(80));
        assert!(room.typed().is_empty(), "{what}");
    }
}

#[test]
fn a_message_that_does_not_show_until_its_chat_is_left_is_not_kept() {
    let mut room = Room::new();
    room.agy.step();
    room.is(Working);
    let id = room.send();
    room.approve(id);
    assert_eq!(room.agy.step().len(), 1);

    room.world.bridge.shows(GEMINI, Some(OTHER_CHAT));

    room.world
        .until(|_| lock(&room.world.peeks.landed).len() >= 2);
    let ends = lock(&room.world.peeks.landed).clone();
    let unseen = Decided::Unconfirmed { id, from: 1, to: 5 };
    assert_eq!(ends, [(id, unseen), (id, Decided::TooLate)]);
    room.world
        .until(|state| state.unseen.is_empty() && state.outbox.letters().next().is_none());
}

#[test]
fn one_typed_in_instead_goes_with_its_chat_too() {
    let mut room = Room::new();
    let id = room.unseen();
    lock(&room.world.peeks.prompt).0 = Prompt::Away;
    room.type_in(id).unwrap();

    room.world.bridge.shows(GEMINI, Some(OTHER_CHAT));
    lock(&room.world.peeks.prompt).0 = Prompt::Empty;

    let end = room.landed();
    assert!(matches!(&end, Decided::Failed { reason } if reason.contains("another chat")));
    thread::sleep(Duration::from_millis(150));
    assert!(room.typed().is_empty());
}

/// What a program of the tab's asks with its token alone.
fn asks(room: &Room, kind: AskKind) -> (Reply, link::Stream) {
    let client = Client {
        name: room.agy.ticket.env[0].1.to_str().unwrap().to_owned(),
        token: room.agy.ticket.token.clone(),
        chat: None,
    };
    client.ask_on(kind).unwrap()
}

fn a_step() -> AskKind {
    AskKind::Step {
        session: CHAT.to_owned(),
        moment: Moment::Message,
        first: false,
    }
}

#[test]
fn a_program_that_never_says_it_took_a_message_holds_it_only_for_a_moment() {
    let mut room = Room::new();
    room.agy.step();
    room.is(Working);
    room.sent();
    let (reply, open) = asks(&room, a_step());
    assert!(matches!(reply, Reply::Step { messages, .. } if messages.len() == 1));

    // The program lives on and keeps its end open.
    room.world
        .until(|state| state.outbox.waits_for(&room.agy.ticket.token));

    let got = room.agy.step();
    assert_eq!(got.len(), 1);
    room.draws(&got[0]);
    room.lands(&Decided::Delivered { from: 1, to: 5 });
    let end = Instant::now() + WAIT;
    while (&open).write_all(b"took\n").is_ok() {
        assert!(Instant::now() < end, "too late to say it");
        thread::sleep(Duration::from_millis(10));
    }
    assert!(room.agy.step().is_empty());
}

#[test]
fn a_helper_that_gets_its_answer_too_late_hands_on_the_notes_alone() {
    let name = link::new_name().unwrap();
    let mut listener = link::Listener::bind(&name).unwrap();
    let slow = thread::spawn(move || {
        let stream = listener.accept().unwrap().unwrap();
        let mut line = String::new();
        BufReader::new(&stream).read_line(&mut line).unwrap();
        let messages = vec![HI.to_owned()];
        let reply = Reply::Step {
            notes: "a note".to_owned(),
            messages,
        };
        writeln!(&stream, "{}", serde_json::to_string(&reply).unwrap()).unwrap();
        link::hears(&stream, "took\n", WAIT)
    });
    let input = hook(CHAT, "PreInvocation", &json!({ "invocationNum": 1 }));
    let mut out = Vec::new();

    agy_notes::answer(
        input.as_bytes(),
        Instant::now().checked_sub(TOO_LATE).unwrap(),
        Some(&name),
        Some("t"),
        &mut out,
    )
    .unwrap();

    let steps: Value = serde_json::from_slice(&out).unwrap();
    let note = json!({ "systemMessage": { "systemMessage": "a note" } });
    assert_eq!(steps, json!({ "injectSteps": [note] }));
    assert!(!slow.join().unwrap(), "it said that it took them");
}

/// Input that comes only when it is too late to hand a message on.
struct Slow<'a>(&'a [u8]);

impl Read for Slow<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if !self.0.is_empty() {
            thread::sleep(TOO_LATE);
        }
        self.0.read(buf)
    }
}

#[test]
fn a_helper_that_was_slow_before_it_asked_hands_no_message_on() {
    let mut room = Room::new();
    room.agy.step();
    room.is(Working);
    room.sent();
    let input = hook(CHAT, "PreInvocation", &json!({ "invocationNum": 1 }));

    let said = room.agy.run_on(agy_notes::MODE, Slow(input.as_bytes()));

    assert!(!said.contains(HI), "{said}");
    room.world
        .until(|state| state.outbox.waits_for(&room.agy.ticket.token));
    assert_eq!(room.agy.step().len(), 1);
}

#[test]
fn a_sender_hears_in_time_of_a_message_that_is_just_being_taken() {
    let mut room = Room::new();
    room.agy.step();
    room.is(Working);
    room.sent();
    let (_, open) = asks(&room, a_step());

    let (told, refused) = room.told();

    assert!(!refused && told.contains("it is on its way to"), "{told}");
    drop(open);
    room.world
        .until(|state| state.outbox.waits_for(&room.agy.ticket.token));
    let got = room.agy.step();
    room.draws(&got[0]);
    room.lands(&Decided::Delivered { from: 1, to: 5 });
    assert!(room.list().0.contains("Your earlier message to"));
}

#[test]
fn two_steps_in_a_row_each_look_for_their_own_message() {
    let mut room = Room::new();
    room.agy.step();
    room.is(Working);
    // Too much for one step.
    for _ in 0..2 {
        let id = room.send();
        let text = "x".repeat(MOST_MESSAGE);
        let approved = Decision::Approve { text };
        room.world.bridge.decide(id, approved, no_typing).unwrap();
    }
    let (first, second) = (room.agy.step(), room.agy.step());
    assert_eq!((first.len(), second.len()), (1, 1));

    room.draws(&first[0]);
    room.draws(&second[0]);

    for _ in 0..2 {
        assert_eq!(room.landed(), Decided::Delivered { from: 1, to: 5 });
    }
}

#[test]
fn what_a_cancelled_call_would_have_said_comes_with_the_next_one() {
    let mut room = Room::new();
    room.is(Asking);
    // Esc while the call is still open for a message that was approved.
    let call = room.world.helper(1).send_to_tab("5", HI);
    let id = room.world.waiting();
    room.approve(id);
    room.world.helper(1).cancel(call);
    room.world.until(|state| state.early_cancels.len() == 1);
    room.is(Idle);
    room.lands(&Decided::Prefilled { from: 1, to: 5 });
    room.world
        .until(|state| state.links.values().any(|l| !l.news.is_empty()));

    // Esc in a wait, which ends only later and would have brought it.
    let claude = room.world.tabs[&2].ticket.token.clone();
    room.world.bridge.working(&claude, true);
    let wait = json!({"tab": "2", "timeout_s": 60});
    let call = room.world.helper(1).call("wait_for_tab", &wait);
    thread::sleep(Duration::from_millis(100));
    room.world.helper(1).cancel(call);
    room.world.until(|state| state.early_cancels.len() == 2);
    room.world.bridge.working(&claude, false);

    // The wait that ends gives back what it would have brought a moment later.
    let mut told = room.list().0;
    for _ in 0..50 {
        if told.contains("earlier message") {
            break;
        }
        thread::sleep(Duration::from_millis(50));
        told = room.list().0;
    }
    assert_eq!(
        told.matches("Your earlier message to A \u{b7} p / t5: Approved and placed")
            .count(),
        1,
        "{told}"
    );
    room.world
        .until(|state| state.links.values().all(|l| l.news.is_empty()));
    assert!(!room.list().0.contains("earlier message"), "once");
}

#[test]
fn a_program_that_names_no_chat_takes_no_news_away() {
    let mut room = Room::new();
    let token = room.agy.ticket.token.clone();
    let core = room.world.bridge.0.as_ref().unwrap();
    let writer = (GEMINI, Some(CHAT.to_owned()));
    core.state().keep_news(&writer, "a word".to_owned());

    let (reply, _) = asks(&room, AskKind::News);

    assert!(matches!(reply, Reply::Told { text, .. } if text.is_empty()));
    assert_eq!(core.state().links[&token].news, ["a word"]);
    assert!(!room.list().0.contains("a word"), "nor another chat");
}

#[test]
fn news_goes_only_to_the_chat_the_tab_is_on_when_it_is_taken() {
    let room = Room::new();
    let token = room.agy.ticket.token.clone();
    let mut state = room.world.bridge.0.as_ref().unwrap().state();
    state.keep_news(&(GEMINI, Some(CHAT.to_owned())), "a word".to_owned());
    let mut take = |chat| {
        let token = token.as_str();
        state.take_news(Caller { token, chat }).1
    };

    // Let in while the tab was still on that chat.
    assert!(take(Some(OTHER_CHAT)).is_empty());
    assert_eq!(take(Some(CHAT)), ["a word"]);
}

#[test]
fn much_news_comes_in_answers_that_each_fit_a_line() {
    let room = Room::new();
    let token = room.world.tabs[&1].ticket.token.as_str();
    let mut state = room.world.bridge.0.as_ref().unwrap().state();
    // Each takes twice as much once it is escaped.
    let words: Vec<_> = (0..16)
        .map(|n| format!("{n} {}", "\n".repeat(MOST_MESSAGE)))
        .collect();
    for word in &words {
        state.keep_news(&(1, None), word.clone());
    }

    let mut got = Vec::new();
    while got.len() < words.len() {
        let (_, news) = state.take_news(Caller { token, chat: None });
        assert!(!news.is_empty());
        let text = news.join("\n");
        let line = serde_json::to_vec(&Reply::Told { text, error: false }).unwrap();
        assert!((line.len() as u64) < MOST_LINE, "{}", line.len());
        got.extend(news);
    }

    assert!(got == words, "all of it, in order");
}

#[test]
fn a_waiting_message_and_a_compaction_end_the_turn_and_it_is_typed_in() {
    let mut room = Room::new();
    lock(&room.world.peeks.prompt).0 = Prompt::Draft;
    room.sent();
    lock(&room.world.peeks.prompt).0 = Prompt::Empty;
    // Antigravity names the same words again for every step of a turn that goes on.
    let compact = json!({ "invocationNum": 0, "lastUserInput": "/compact" });
    room.is(Working);
    assert_eq!(room.agy.step_by(CHAT, &compact), "{}");

    assert_eq!(room.agy.stop(), "{}");

    room.is(Idle);
    room.lands(&Decided::Prefilled { from: 1, to: 5 });
    assert_eq!(room.typed(), [text_of(HI)]);
}

#[test]
fn switched_off_while_gemini_takes_it_the_message_may_have_arrived() {
    let mut room = Room::new();
    room.agy.step();
    room.is(Working);
    room.sent();
    let (_, _open) = asks(&room, a_step());

    room.world.bridge.messages(false);

    let (told, refused) = room.told();
    assert!(
        refused
            && told.contains("switched off messages")
            && told.contains("may already have arrived"),
        "{told}"
    );
}

#[test]
fn the_hooks_of_a_chat_that_clear_left_do_not_touch_the_next_ones_message() {
    let mut room = Room::new();
    let left = Agy {
        ticket: Ticket {
            token: room.agy.ticket.token.clone(),
            env: room.agy.ticket.env.clone(),
        },
        chat: OTHER_CHAT,
    };
    room.sent();
    room.told();
    let wait = json!({"tab": "5", "timeout_s": 60});

    // Its background command wakes it, and its turn begins and ends unseen.
    assert!(left.step().is_empty() && left.stop() == "{}");

    room.world.helper(1).call("wait_for_tab", &wait);
    assert!(room.told().0.contains("still stands in its input box"));
    room.agy.step();
    room.world.helper(1).call("wait_for_tab", &wait);
    assert!(!room.told().0.contains("still stands"));
}

#[test]
fn only_the_writer_hears_that_a_message_still_stands_in_the_prompt() {
    let mut room = Room::new();
    room.sent();
    room.told();
    let wait = json!({"tab": "5", "timeout_s": 60});
    room.world.helper(1).call("wait_for_tab", &wait);
    assert!(room.told().0.contains("still stands in its input box"));

    room.world.helper(2).call("wait_for_tab", &wait);
    let (told, _) = room.world.helper(2).result();
    assert!(
        told.contains("is idle at its prompt") && !told.contains("Your message"),
        "{told}"
    );

    // Sent while a background command keeps the tab at work, so no change of its state tells.
    room.world.bridge.agy_works(GEMINI, true);
    room.sent();
    room.told();
    room.agy.step();
    room.world.bridge.agy_works(GEMINI, false);
    room.world.helper(1).call("wait_for_tab", &wait);
    let (told, _) = room.told();
    assert!(!told.contains("still stands"), "{told}");
}

#[test]
fn the_user_is_told_when_a_message_waits_for_something_else() {
    let mut room = Room::new();
    room.agy.step();
    room.is(Working);
    let id = room.send();
    let waits = |why| Decided::Waiting {
        id,
        from: 1,
        to: 5,
        why: Some(why),
    };
    assert_eq!(room.approve(id), waits(Waits::Step));

    // A question that is answered at once says nothing.
    room.is(Asking);
    thread::sleep(Duration::from_millis(30));
    room.is(Working);
    thread::sleep(Duration::from_millis(900));
    assert!(lock(&room.world.peeks.landed).is_empty());

    room.is(Asking);
    assert_eq!(room.landed(), waits(Waits::Question));
    // The user ends the turn with Esc, and has written something himself by then.
    lock(&room.world.peeks.prompt).0 = Prompt::Draft;
    room.is(Idle);
    assert_eq!(room.landed(), waits(Waits::Draft));
    thread::sleep(Duration::from_millis(900));
    assert!(lock(&room.world.peeks.landed).is_empty(), "once");

    lock(&room.world.peeks.prompt).0 = Prompt::Empty;
    assert_eq!(room.landed(), Decided::Prefilled { from: 1, to: 5 });
}

#[test]
fn a_helper_that_dies_after_it_took_it_loses_nothing() {
    let mut room = Room::new();
    room.agy.step();
    room.is(Working);
    room.sent();
    let client = Client {
        name: room.agy.ticket.env[0].1.to_str().unwrap().to_owned(),
        token: room.agy.ticket.token.clone(),
        chat: None,
    };
    let took = client.ask_on(AskKind::Step {
        session: CHAT.to_owned(),
        moment: Moment::Message,
        first: false,
    });
    let (Reply::Step { messages, .. }, open) = took.unwrap() else {
        panic!("no step");
    };
    assert_eq!(messages.len(), 1);
    assert!(room.agy.step().is_empty(), "it is under way");

    drop(open);

    room.world
        .until(|state| state.outbox.waits_for(&room.agy.ticket.token));
    let got = room.agy.step();
    assert_eq!(got.len(), 1);
    room.draws(&got[0]);
    assert_eq!(room.landed(), Decided::Delivered { from: 1, to: 5 });
}

#[test]
fn an_open_question_holds_it_back_and_the_sender_hears_the_end_with_its_next_call() {
    let mut room = Room::new();
    room.agy.step();
    room.is(Asking);
    assert!(matches!(
        room.sent(),
        Decided::Waiting {
            why: Some(Waits::Question),
            ..
        }
    ));
    let (told, refused) = room.told();
    assert!(
        !refused && told.contains("answered Antigravity's question"),
        "{told}"
    );
    assert!(room.typed().is_empty());

    // Answered with no, which ends the turn.
    room.is(Idle);
    assert_eq!(room.landed(), Decided::Prefilled { from: 1, to: 5 });
    assert_eq!(room.typed().len(), 1);

    room.world.helper(1).call("list_tabs", &json!({}));
    let (told, _) = room.told();
    assert!(
        told.contains("Your earlier message to A \u{b7} p / t5: Approved and placed"),
        "{told}"
    );
    room.world.helper(1).call("list_tabs", &json!({}));
    assert!(!room.told().0.contains("earlier message"), "once");
}

#[test]
fn a_prompt_with_text_or_a_menu_is_typed_into_only_once_it_is_free() {
    for (found, why, said) in [
        (Prompt::Draft, Waits::Draft, "sent the text that stands"),
        (Prompt::Away, Waits::Away, "is on screen again"),
    ] {
        let mut room = Room::new();
        lock(&room.world.peeks.prompt).0 = found;
        let id = room.send();
        let why = Decided::Waiting {
            id,
            from: 1,
            to: 5,
            why: Some(why),
        };
        assert_eq!(room.approve(id), why);
        let (told, _) = room.told();
        assert!(told.contains(said), "{told}");
        assert!(room.typed().is_empty());

        lock(&room.world.peeks.prompt).0 = Prompt::Empty;

        assert_eq!(room.landed(), Decided::Prefilled { from: 1, to: 5 });
        assert_eq!(room.typed().len(), 1);
    }
}

#[test]
fn a_typed_message_that_does_not_show_is_said_and_not_typed_again() {
    let mut room = Room::new();
    lock(&room.world.peeks.prompt).1 = false;
    let id = room.send();

    let unseen = Decided::Unconfirmed { id, from: 1, to: 5 };
    assert_eq!(room.approve(id), unseen);

    assert!(room.told().0.contains("had not shown it"));
    thread::sleep(Duration::from_millis(100));
    assert_eq!(room.typed().len(), 1);
}

#[test]
fn whatever_ends_its_way_is_told_once_and_nothing_arrives() {
    type End = fn(&Room);
    let ends: [(&str, End, &str); 5] = [
        (
            "/clear",
            |r| r.world.bridge.shows(GEMINI, Some(OTHER_CHAT)),
            "went on to another chat",
        ),
        (
            "another tab has it",
            |r| r.world.bridge.shows(GEMINI, None),
            "went on to another chat",
        ),
        (
            "closed",
            |r| r.world.bridge.closed(&r.agy.ticket.token),
            "target tab closed",
        ),
        (
            "messages off",
            |r| r.world.bridge.messages(false),
            "switched off messages",
        ),
        ("quit", |r| r.world.bridge.shutdown(), "Cerberus closed"),
    ];
    for (what, end, why) in ends {
        for approved in [false, true] {
            let mut room = Room::new();
            room.agy.step();
            room.is(Working);
            let id = room.send();
            if approved {
                room.approve(id);
            }
            // A status line that names the same chat again.
            room.world.bridge.shows(GEMINI, Some(CHAT));

            end(&room);

            let (told, refused) = room.told();
            assert!(refused && told.contains(why), "{what} {approved}: {told}");
            assert!(room.world.bridge.snapshot().pending.is_empty());
            if approved {
                assert!(matches!(room.landed(), Decided::Failed { .. }), "{what}");
            }
            room.is(Idle);
            thread::sleep(Duration::from_millis(30));
            assert!(
                room.agy.step().is_empty() && room.typed().is_empty(),
                "{what}"
            );
        }
    }
}

#[test]
fn a_tab_whose_chat_is_not_known_is_listed_as_new_and_gets_nothing() {
    let mut room = Room::new();
    let fresh = Agy::open(&room.world, 6, OTHER_CHAT);
    room.world.bridge.shows(6, None);
    for idle in [false, true] {
        if idle {
            room.world.bridge.agy_is(6, Idle);
        }
        room.world.helper(1).call("list_tabs", &json!({}));
        let (tabs, _) = room.told();
        assert!(tabs.contains("tab \"5\": A \u{b7} p / t5 (idle)"), "{tabs}");
        assert!(
            tabs.contains("tab \"6\": B \u{b7} p / t6 (can't get messages yet)"),
            "{tabs}"
        );
        room.world.helper(1).send_to_tab("6", HI);
        let (told, refused) = room.told();
        assert!(
            refused && told.contains("doesn't know which chat tab \"6\" shows"),
            "{told}"
        );
    }
    room.world.bridge.shows(6, Some(OTHER_CHAT));
    room.world.helper(1).call("list_tabs", &json!({}));
    assert!(room.told().0.contains("p / t6 (idle)"));
    assert!(fresh.step().is_empty());
}

#[test]
fn a_resumed_chat_gets_one_before_its_first_turn_once_its_server_was_asked_for_the_tools() {
    let mut room = Room::resumed();
    let waits = room.sent();
    assert!(
        matches!(
            waits,
            Decided::Waiting {
                why: Some(Waits::Tools),
                ..
            }
        ),
        "{waits:?}"
    );
    let loads = Arc::clone(&room.world.peeks.loads);
    room.world.until(|_| *lock(&loads) == 1);
    assert!(room.typed().is_empty());

    let _server = lists_tools(&room.agy);

    room.lands(&Decided::Prefilled { from: 1, to: 5 });
    assert_eq!(room.typed(), [text_of(HI)]);
    let (told, refused) = room.told();
    assert!(!refused && told.contains("presses Enter there"), "{told}");
    assert_eq!(*lock(&loads), 1);
}

/// Antigravity asks Cerberus's server for its tools.
fn lists_tools(agy: &Agy) -> Helper {
    let offer = Offer::Antigravity { messages: true };
    let mut server = Helper::start_as(offer, &agy.ticket, None, None);
    let ask = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
    writeln!(server.stdin, "{ask}").unwrap();
    server
}

#[test]
fn a_new_tab_gets_one_typed_into_its_empty_chat() {
    let mut room = Room::empty();
    assert!(room.list().0.contains("p / t5 (idle)"));
    room.sent();
    let _server = lists_tools(&room.agy);

    room.lands(&Decided::Prefilled { from: 1, to: 5 });

    assert_eq!(room.typed(), [text_of(HI)]);
    assert!(room.told().0.contains("presses Enter there"));
}

#[test]
fn a_first_call_before_the_status_line_names_the_new_chat_waits_for_that() {
    let room = Room::empty();
    let mut server = lists_tools(&room.agy);
    server.lines.recv_timeout(WAIT).unwrap();
    assert!(room.agy.step().is_empty());

    server.call_from(Some(OTHER_CHAT), "list_tabs", &json!({}));
    let (told, refused) = server.result();
    assert!(refused && told.contains("another chat"), "{told}");

    server.call_from(Some(CHAT), "list_tabs", &json!({}));
    thread::sleep(Duration::from_millis(200));
    assert!(server.lines.try_recv().is_err(), "no answer yet");
    room.world.bridge.shows(GEMINI, Some(CHAT));
    let (told, refused) = server.result();
    assert!(!refused && told.contains("p / t1"), "{told}");
}

#[test]
fn a_chat_opened_over_a_typed_message_has_neither_got_it_nor_may_be_read() {
    let mut room = Room::empty();
    room.sent();
    let _server = lists_tools(&room.agy);
    room.lands(&Decided::Prefilled { from: 1, to: 5 });
    assert!(room.told().0.contains("presses Enter there"));

    room.world.bridge.shows(GEMINI, Some(OTHER_CHAT));
    thread::sleep(Duration::from_millis(100));

    assert!(lock(&room.world.peeks.landed).is_empty());
    let core = room.world.bridge.0.as_ref().unwrap();
    assert!(core.state().gemini(GEMINI).unwrap().1.typed.is_empty());
    let other = Agy {
        chat: OTHER_CHAT,
        ..room.agy
    };
    assert!(other.step().is_empty());
    let world = &mut room.world;
    world.helper(1).call("read_tab", &json!({ "tab": "5" }));
    let (told, refused) = world.helper(1).result();
    assert!(refused, "{told}");
}

#[test]
fn a_message_for_an_empty_chat_ends_once_the_tab_has_a_chat_with_an_id() {
    for approved in [false, true] {
        let mut room = Room::empty();
        let id = room.send();
        if approved {
            room.approve(id);
        }

        room.world.bridge.shows(GEMINI, Some(CHAT));

        assert!(matches!(room.landed(), Decided::Failed { .. }));
        let (told, refused) = room.told();
        assert!(refused && told.contains("chat was still empty"), "{told}");
        let _server = lists_tools(&room.agy);
        room.is(Idle);
        thread::sleep(Duration::from_millis(100));
        assert!(room.typed().is_empty() && room.agy.step().is_empty());
    }
}

#[test]
fn a_resumed_chat_whose_tools_never_come_is_told_to_the_sender_as_before() {
    let mut room = Room::resumed();
    room.sent();
    assert!(matches!(room.landed(), Decided::Failed { .. }));
    let (told, refused) = room.told();
    assert!(
        refused && told.contains("has to write to that chat first"),
        "{told}"
    );
    assert!(room.typed().is_empty());
}

#[test]
fn two_gemini_chats_that_ask_one_claude_chat_each_get_their_own_answer() {
    // Too old for an inbox, so that messages are typed in.
    let room = Room::with("2.1.300");
    let other = Agy::ready(&room.world, 6, OTHER_CHAT);
    let mut world = room.world;
    let claude = world.tabs[&2].ticket.token.clone();
    world.bridge.runs(&claude, Some("c"));
    let offer = Offer::Antigravity { messages: true };
    let mut asked = Vec::new();
    for (tab, agy) in [(5, &room.agy), (6, &other)] {
        let mut helper = Helper::start_as(offer, &agy.ticket, None, None);
        helper.call_from(
            Some(agy.chat),
            "send_to_tab",
            &json!({"tab": "2", "message": HI}),
        );
        let id = world.waiting();
        let typing = |_: u32, bytes: &[u8]| {
            let got = String::from_utf8(bytes.to_vec()).unwrap();
            assert!(got.contains("a Gemini chat, approved by the user"), "{got}");
            assert!(
                got.contains(&format!("Reply with send_to_tab to tab \"{tab}\"")),
                "{got}"
            );
            Ok(())
        };
        let text = HI.to_owned();
        world
            .bridge
            .decide(id, Decision::Approve { text }, typing)
            .unwrap();
        assert!(
            helper
                .result()
                .0
                .contains("The answer comes as a new message")
        );
        agy.step();
        world.bridge.agy_is(tab, Working);
        asked.push(helper);
    }
    // Both wait in their turns, and Claude answers both before either looks.
    for (helper, agy) in asked.iter_mut().zip([&room.agy, &other]) {
        world.bridge.working(&claude, true);
        let wait = json!({"tab": "2", "timeout_s": 60});
        helper.call_from(Some(agy.chat), "wait_for_tab", &wait);
    }
    for (tab, text) in [("5", "for five"), ("6", "for six")] {
        world.helper(2).send_to_tab(tab, text);
        let id = world.waiting();
        let text = text.to_owned();
        world
            .bridge
            .decide(id, Decision::Approve { text }, no_typing)
            .unwrap();
        // The call may stay open until the message arrives.
        thread::sleep(Duration::from_millis(50));
    }

    for (helper, (agy, answer)) in asked
        .iter()
        .zip([(&room.agy, "for five"), (&other, "for six")])
    {
        let (told, refused) = helper.result();
        assert!(
            !refused && told.contains("a message from another tab is here"),
            "{told}"
        );
        let got = agy.step();
        assert!(got.len() == 1 && got[0].ends_with(answer), "{got:?}");
    }
}

#[test]
fn gemini_writes_to_gemini_but_not_to_itself() {
    let room = Room::new();
    let other = Agy::ready(&room.world, 6, OTHER_CHAT);
    let mut helper = Helper::start_as(
        Offer::Antigravity { messages: true },
        &other.ticket,
        None,
        None,
    );
    let send = |helper: &mut Helper, tab: &str| {
        helper.call_from(
            Some(OTHER_CHAT),
            "send_to_tab",
            &json!({"tab": tab, "message": HI}),
        );
    };
    send(&mut helper, "6");
    assert!(helper.result().0.contains("own tab"));
    send(&mut helper, "5");
    let id = room.world.waiting();
    let shown = &room.world.bridge.snapshot().pending[0];
    assert!(shown.to_antigravity && shown.antigravity);

    assert_eq!(room.approve(id), Decided::Prefilled { from: 6, to: 5 });

    assert!(room.typed()[0].contains("tab \"6\" (Gemini, p / t6), approved"));
    let (told, _) = helper.result();
    assert!(
        told.contains("A \u{b7} p / t5") && !told.contains("read_tab"),
        "{told}"
    );
}

#[test]
fn waiting_for_a_gemini_tab_follows_its_turn_and_its_replies_are_not_read() {
    let mut room = Room::new();
    let wait = json!({"tab": "5", "timeout_s": 60});
    room.agy.step();
    room.is(Working);
    room.world.helper(1).call("wait_for_tab", &wait);
    assert!(
        !room
            .world
            .helper(1)
            .answered_within(Duration::from_millis(100))
    );
    room.agy.stop();
    room.is(Idle);
    let (told, refused) = room.told();
    assert!(
        !refused && told.contains("is idle at its prompt. Cerberus can't read"),
        "{told}"
    );

    room.world.helper(1).call("read_tab", &json!({"tab": "5"}));
    let (told, refused) = room.told();
    assert!(refused && told.contains("comes as a new message"), "{told}");

    room.sent();
    room.told();
    room.world.helper(1).call("wait_for_tab", &wait);
    assert!(room.told().0.contains("still stands in its input box"));
}

#[test]
fn an_earlier_message_drawn_again_is_no_proof_that_a_new_one_arrived() {
    let mut room = Room::new();
    room.agy.step();
    room.is(Working);
    let mut drawn = Vec::new();
    for shown in [true, false] {
        let id = room.send();
        room.approve(id);
        let got = room.agy.step();
        assert_eq!(got.len(), 1);
        drawn.extend(got);
        // The same words from the same tab, and the screen is drawn anew.
        room.draws(&drawn[0]);
        let end = if shown {
            Decided::Delivered { from: 1, to: 5 }
        } else {
            Decided::Unconfirmed { id, from: 1, to: 5 }
        };
        assert_eq!(room.landed(), end);
        room.told();
    }
}

#[test]
fn of_two_that_go_together_each_is_looked_for_by_itself() {
    let mut room = Room::new();
    room.agy.step();
    room.is(Working);
    let first = room.send();
    room.approve(first);
    let second = room.send();
    room.approve(second);
    let got = room.agy.step();
    assert_eq!(got.len(), 2);

    room.draws(&got[1]);

    let mut ends = [room.landed(), room.landed()];
    ends.sort_by_key(|end| matches!(end, Decided::Delivered { .. }));
    let unseen = Decided::Unconfirmed {
        id: first,
        from: 1,
        to: 5,
    };
    assert_eq!(ends, [unseen, Decided::Delivered { from: 1, to: 5 }]);
}

#[test]
fn one_its_dead_helper_gives_back_after_clear_is_typed_nowhere() {
    let mut room = Room::new();
    room.agy.step();
    room.is(Working);
    room.sent();
    let (_, open) = asks(&room, a_step());
    room.world.bridge.shows(GEMINI, Some(OTHER_CHAT));
    room.is(Idle);

    drop(open);

    let end = room.landed();
    assert!(matches!(&end, Decided::Failed { reason } if reason.contains("another chat")));
    assert!(room.told().0.contains("another chat"));
    thread::sleep(Duration::from_millis(150));
    assert!(room.typed().is_empty());
}

#[test]
fn a_tab_that_starts_again_is_followed_by_its_new_program() {
    let room = Room::new();
    let again = Agy::open(&room.world, GEMINI, CHAT);
    again.step();

    room.world.bridge.agy_is(GEMINI, Idle);

    let core = room.world.bridge.0.as_ref().unwrap();
    assert!(core.state().outbox.is_ready(&again.ticket.token));
    assert_eq!(room.world.bridge.is_gemini(GEMINI), Some(true));
    assert_eq!(room.world.bridge.is_gemini(1), Some(false));
    assert_eq!(room.world.bridge.is_gemini(77), None);
}
