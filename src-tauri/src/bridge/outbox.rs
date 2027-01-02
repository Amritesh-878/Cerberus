//! The life of an approved message to an Antigravity chat, from the user's click to its end. No input or output here: events go in, and what to do comes out.
//!
//! A message waits until one way takes it, and from then on no other way can:
//! - a step of Gemini (the hook before each call of the model) takes all that wait, and gives them back if its helper dies on the way;
//! - the end of a turn is put off while one waits, so that the next step takes it;
//! - an idle prompt has them typed in, once a look at the screen finds it there and empty.
//!
//! Gemini can only answer a message in a turn that has Antigravity's tools. Until a first turn they are not loaded, so for a chat that has had none Cerberus has them loaded first, which costs no call of the model.
//!
//! One that the user wants typed in after it did not show goes only the last way, as he may have to clear it again.
//! While Antigravity asks the user something nothing is typed, as a paste would be lost and an Enter would approve.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::bridge::queue::ChatOf;
use crate::live::agy::AgentState;

/// An idle line within this of a step whose turn no hook has ended may be from before it.
const TURN_GRACE: Duration = Duration::from_millis(3_000);
/// How long until a prompt that could not take a message is looked at again.
const LOOK_AGAIN: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 1_000 });
/// How long a new reason has to stand before the user is told, so a menu opened for a moment says nothing.
const STANDS: Duration = Duration::from_millis(if cfg!(test) { 600 } else { 2_000 });
/// A turn that begins this soon after Antigravity asked for the tools may have been on its way before, and then goes without them.
const LISTED_BEFORE: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 3_000 });
/// How long Antigravity has to ask for the tools; another server of the user's that starts slowly holds it up.
const TOOLS_WAIT: Duration = Duration::from_millis(if cfg!(test) { 600 } else { 15_000 });
/// How often in a row the end of a turn is put off with nothing taken since, as each costs a call of the model.
const MOST_PUT_OFF: u32 = 2;
/// The most one step takes, so its line stays well under the pipe's limit; the rest goes with the next.
const MOST_AT_ONCE: usize = 128 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Waiting,
    /// A hook's helper has it and has not said that it handed it on.
    Handed,
    /// Handed on to Antigravity, not shown yet.
    Written,
    /// Being typed into the prompt.
    Typing,
}

struct Parcel<L> {
    id: u64,
    /// The target tab's link.
    to: String,
    /// The chat it was approved for.
    chat: ChatOf,
    size: usize,
    stage: Stage,
    /// Only ever typed into the prompt.
    typed_only: bool,
    /// Why it waits, as the user was last told.
    told: Option<Why>,
    /// Another reason, and since when it is that.
    turned: Option<(Why, Instant)>,
    letter: L,
}

struct Elsewhere {
    chat: String,
    first: bool,
    keeps: bool,
    at: Instant,
}

/// What is known of one `agy`.
#[derive(Default)]
struct Gate {
    /// The chat on screen, `None` while that isn't known.
    chat: Option<ChatOf>,
    /// The last step of a chat that is not on screen: one that the tab left, or the next one before the tab is seen on it.
    elsewhere: Option<Elsewhere>,
    prompt: Option<AgentState>,
    /// A turn has begun in this process.
    begun: bool,
    /// Gemini has its tools in this turn or, while none runs, in the next one, so it can answer.
    ready: bool,
    /// When Antigravity asked for the tools with no turn begun.
    listed: Option<Instant>,
    /// Since when it is being made to.
    loading: Option<Instant>,
    /// The last step was one that keeps what it is given.
    keeps: bool,
    /// How often the end of the turn was put off since anything was taken.
    put_off: u32,
    /// Until then a turn may be about to start, so an idle prompt is no reason to type.
    quiet: Option<Instant>,
    /// What the last look at the prompt found in the way.
    held: Option<Why>,
    /// When the next look is due that was already asked for.
    next: Option<Instant>,
    /// The same for the reasons why messages wait.
    next_reasons: Option<Instant>,
}

impl Gate {
    fn shows_another(&self, chat: &str) -> bool {
        // The empty one gets its id with its first step.
        let shows = self.chat.as_ref().filter(|it| **it != ChatOf::Empty);
        shows.is_some_and(|it| !it.is(chat))
    }

    /// Whether it is for the chat on screen, so that no way takes it to another one.
    fn is_for<L>(&self, parcel: &Parcel<L>) -> bool {
        let shows = self.chat.as_ref();
        shows.is_some_and(|it| it.same(&parcel.chat))
    }

    fn stepped(&mut self, first: bool, keeps: bool, at: Instant) {
        if self.begun {
            self.ready |= first;
        } else {
            // Its tools are fixed a moment before its first step.
            let before = |listed| at.saturating_duration_since(listed) >= LISTED_BEFORE;
            self.ready = self.listed.is_some_and(before);
        }
        self.begun = true;
        // It is empty no more, and the status line that names it is on its way.
        self.chat.take_if(|it| *it == ChatOf::Empty);
        self.quiet = Some(at + TURN_GRACE);
        // A message it can't answer waits for the end of this turn.
        self.keeps = keeps && self.ready;
    }

    /// What to do for a chat with no turn yet, whose tools are not loaded.
    fn load(&mut self, now: Instant) -> Due {
        match self.loading {
            None => {
                self.loading = Some(now);
                Due::Load
            }
            Some(since) if now.saturating_duration_since(since) < TOOLS_WAIT => {
                self.later(LOOK_AGAIN, now)
            }
            Some(_) => Due::NoTools,
        }
    }

    fn why(&self, typed_only: bool) -> Why {
        let taken = match (self.ready, self.begun) {
            (false, false) => Why::Tools,
            (true, _) if !typed_only => Why::Step,
            _ => Why::Turn,
        };
        match self.prompt {
            Some(AgentState::Asking) => Why::Question,
            Some(AgentState::Idle) => self.held.unwrap_or(taken),
            _ => taken,
        }
    }

    fn saw(&mut self, found: Prompt) {
        self.held = match found {
            Prompt::Empty => None,
            Prompt::Draft => Some(Why::Draft),
            Prompt::Away => Some(Why::Away),
            Prompt::Unsure => self.held,
        };
    }

    /// Only one look is ever on its way, however many events come meanwhile.
    fn later(&mut self, after: Duration, now: Instant) -> Due {
        if self.next.is_some_and(|next| next > now) {
            return Due::Nothing;
        }
        self.next = Some(now + after);
        Due::Later(after)
    }
}

/// What a look at the screen says of the prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Prompt {
    /// On screen, empty and left alone for a moment.
    Empty,
    /// Text stands in it.
    Draft,
    /// A menu or the list of chats has the keyboard, and a paste would vanish.
    Away,
    /// The user typed only just now, or nothing is known of it.
    Unsure,
}

/// Why a message is not with Gemini yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Why {
    /// It goes with Gemini's next step.
    Step,
    /// It is typed in once Gemini's turn is over.
    Turn,
    /// Antigravity loads Gemini's tools first.
    Tools,
    /// Antigravity asks the user something.
    Question,
    /// Text stands in the prompt.
    Draft,
    /// Something else is on screen in place of the prompt.
    Away,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Due {
    /// Look at the prompt now, and say so with `looked`.
    Look,
    /// Have Antigravity load the tools, and say what came of it with `loaded`.
    Load,
    /// They did not come, so `without_tools` has the messages that can't be answered.
    NoTools,
    /// Look again after this.
    Later(Duration),
    Nothing,
}

/// A message that ended without its way being done.
#[derive(Debug, PartialEq, Eq)]
pub struct Gone<L> {
    pub letter: L,
    /// No way had taken it, so it surely never arrived.
    pub untouched: bool,
}

/// The messages that wait for another reason now, and when to ask again.
pub type Turned = (Vec<(u64, Why)>, Option<Duration>);

pub struct Outbox<L> {
    gates: HashMap<String, Gate>,
    parcels: Vec<Parcel<L>>,
}

impl<L> Default for Outbox<L> {
    fn default() -> Self {
        Self {
            gates: HashMap::new(),
            parcels: Vec::new(),
        }
    }
}

impl<L> Outbox<L> {
    pub fn open(&mut self, to: &str) {
        self.gates.insert(to.to_owned(), Gate::default());
    }

    #[cfg(test)]
    pub fn is_ready(&self, to: &str) -> bool {
        self.gates.get(to).is_some_and(|gate| gate.ready)
    }

    /// The user approved it; `due` says what happens next.
    pub fn put(&mut self, id: u64, (to, chat): (&str, &ChatOf), size: usize, letter: L) {
        self.parcels.push(Parcel {
            id,
            to: to.to_owned(),
            chat: chat.clone(),
            size,
            stage: Stage::Waiting,
            typed_only: false,
            told: None,
            turned: None,
            letter,
        });
    }

    /// The same for one that did not show, which the user wants in the prompt: a step would send a second copy he can't stop.
    pub fn put_typed(&mut self, id: u64, to: (&str, &ChatOf), size: usize, letter: L) {
        self.put(id, to, size, letter);
        if let Some(parcel) = self.parcels.last_mut() {
            parcel.typed_only = true;
        }
    }

    /// What the tab's follower says the `agy` is doing.
    pub fn prompt(&mut self, to: &str, now: AgentState) {
        let Some(gate) = self.gates.get_mut(to) else {
            return;
        };
        gate.prompt = Some(now);
        gate.ready |= gate.begun && now == AgentState::Idle;
    }

    /// Antigravity asked Cerberus's server for the tools it gives Gemini.
    pub fn listed(&mut self, to: &str, now: Instant) {
        // In a first turn it asks too, and that turn goes without them.
        if let Some(gate) = self.gates.get_mut(to).filter(|gate| !gate.begun) {
            gate.listed.get_or_insert(now);
            gate.ready = true;
        }
    }

    /// What came of `Due::Load`: `Empty` when it was done or can't be, anything else when the prompt was not free for it.
    pub fn loaded(&mut self, to: &str, found: Prompt, now: Instant) -> Due {
        let Some(gate) = self.gates.get_mut(to) else {
            return Due::Nothing;
        };
        gate.saw(found);
        if found != Prompt::Empty {
            gate.loading = None;
        }
        gate.later(LOOK_AGAIN, now)
    }

    /// Takes out what waits for a chat whose tools did not come; the next message tries again.
    pub fn without_tools(&mut self, to: &str) -> Vec<L> {
        if let Some(gate) = self.gates.get_mut(to) {
            gate.loading = None;
        }
        let gone = self.drop_where(|p| p.to == to && p.stage == Stage::Waiting);
        gone.into_iter().map(|gone| gone.letter).collect()
    }

    /// The model is about to be called for this chat, `first` in a turn; hands over what waits for it, unless the call would not keep it.
    pub fn step<'a>(
        &'a mut self,
        (to, chat): (&'a str, &'a str),
        first: bool,
        keeps: bool,
        now: Instant,
    ) -> Vec<(u64, &'a L)> {
        let Some(gate) = self.gates.get_mut(to) else {
            return Vec::new();
        };
        if gate.shows_another(chat) {
            gate.elsewhere = Some(Elsewhere {
                chat: chat.to_owned(),
                first,
                keeps,
                at: now,
            });
            return Vec::new();
        }
        gate.stepped(first, keeps, now);
        if !gate.keeps {
            return Vec::new();
        }
        let mut size = 0;
        let mut handed = Vec::new();
        for parcel in for_a_step(&mut self.parcels, to, chat) {
            size += parcel.size;
            if size > MOST_AT_ONCE && !handed.is_empty() {
                break;
            }
            parcel.stage = Stage::Handed;
            handed.push((parcel.id, &parcel.letter));
        }
        handed
    }

    /// The turn is about to end; true asks Antigravity for one more step, which brings what waits.
    pub fn stop(&mut self, (to, chat): (&str, &str), now: Instant) -> bool {
        let waits = for_a_step(&mut self.parcels, to, chat).next().is_some();
        let Some(gate) = self.gates.get_mut(to).filter(|g| !g.shows_another(chat)) else {
            return false;
        };
        // After a compaction the next step is one too, so what waits is typed in instead.
        let goes_on = waits && gate.keeps && gate.put_off < MOST_PUT_OFF;
        gate.put_off = if goes_on { gate.put_off + 1 } else { 0 };
        // Without one more step the turn is surely over, so its idle line is believed at once.
        gate.quiet = goes_on.then(|| now + TURN_GRACE);
        goes_on
    }

    /// The helper handed them on, so Antigravity has them unless the user stops it in that very moment.
    pub fn written(&mut self, ids: &[u64]) {
        for parcel in self.parcels.iter().filter(|p| ids.contains(&p.id)) {
            if let Some(gate) = self.gates.get_mut(&parcel.to) {
                gate.put_off = 0;
            }
        }
        self.turn(ids, Stage::Handed, Stage::Written);
    }

    /// The helper ended first. Antigravity takes nothing of a hook that was killed or failed, so they wait again, without those whose chat the tab has left meanwhile.
    pub fn given_back(&mut self, ids: &[u64]) -> Vec<L> {
        self.turn(ids, Stage::Handed, Stage::Waiting);
        let gates = std::mem::take(&mut self.gates);
        let left = self.drop_where(|p| {
            let here = gates.get(&p.to).is_some_and(|gate| gate.is_for(p));
            ids.contains(&p.id) && p.stage == Stage::Waiting && !here
        });
        self.gates = gates;
        left.into_iter().map(|gone| gone.letter).collect()
    }

    fn turn(&mut self, ids: &[u64], from: Stage, to: Stage) {
        for parcel in self.parcels.iter_mut() {
            if ids.contains(&parcel.id) && parcel.stage == from {
                parcel.stage = to;
            }
        }
    }

    /// Whether what waits for the tab could be typed in now, as far as the hooks and the status line say.
    pub fn due(&mut self, to: &str, now: Instant) -> Due {
        let Some(gate) = self.gates.get_mut(to) else {
            return Due::Nothing;
        };
        let mut here = self.parcels.iter().filter(|p| p.to == to);
        let waits = here
            .clone()
            .any(|p| p.stage == Stage::Waiting && gate.is_for(p));
        // The next one would go in right behind it, before that is drawn.
        let typing = here.any(|p| p.stage == Stage::Typing);
        if gate.prompt != Some(AgentState::Idle) || !waits {
            gate.held = None;
            return Due::Nothing;
        }
        match gate.quiet.filter(|&quiet| quiet > now) {
            Some(quiet) => gate.later(quiet - now, now),
            None if typing => gate.later(LOOK_AGAIN, now),
            None if !gate.ready => gate.load(now),
            None => Due::Look,
        }
    }

    /// What the look at this chat's prompt found: the messages to type now as one text, or when to look again. No other way takes those, so the caller must type them and `end` them.
    pub fn looked(
        &mut self,
        to: &str,
        (chat, found): (Option<&ChatOf>, Prompt),
        now: Instant,
    ) -> Result<Vec<u64>, Due> {
        // A turn can have begun during the look.
        let due = self.due(to, now);
        let Some(gate) = self.gates.get_mut(to).filter(|_| due == Due::Look) else {
            return Err(due);
        };
        // The tab can have gone on to another chat too, whose prompt nobody has looked at.
        let same = |chat: &ChatOf| gate.chat.as_ref().is_none_or(|now| now.same(chat));
        if !chat.is_some_and(same) {
            return Err(gate.later(LOOK_AGAIN, now));
        }
        gate.saw(found);
        if found != Prompt::Empty {
            return Err(gate.later(LOOK_AGAIN, now));
        }
        let here = waiting(&mut self.parcels, to).filter(|p| gate.is_for(p));
        let typed = here.map(|parcel| {
            parcel.stage = Stage::Typing;
            parcel.id
        });
        Ok(typed.collect())
    }

    /// Takes a message out, as its way is done.
    pub fn end(&mut self, id: u64) -> Option<L> {
        let at = self.parcels.iter().position(|p| p.id == id)?;
        Some(self.parcels.remove(at).letter)
    }

    pub fn letter(&self, id: u64) -> Option<&L> {
        self.parcels.iter().find(|p| p.id == id).map(|p| &p.letter)
    }

    pub fn letter_mut(&mut self, id: u64) -> Option<&mut L> {
        let parcel = self.parcels.iter_mut().find(|p| p.id == id)?;
        Some(&mut parcel.letter)
    }

    /// Why a message still waits; `None` once a way has taken it.
    pub fn why(&self, id: u64) -> Option<Why> {
        let parcel = self.parcels.iter().find(|p| p.id == id)?;
        let gate = self.gates.get(&parcel.to)?;
        (parcel.stage == Stage::Waiting).then(|| gate.why(parcel.typed_only))
    }

    /// The user is told that it waits, and why; a change of that is news from now on.
    pub fn told(&mut self, id: u64, why: Why) {
        if let Some(parcel) = self.parcels.iter_mut().find(|p| p.id == id) {
            parcel.told = Some(why);
        }
    }

    /// What waits for the tab for another reason than the user was told, each change once and only when it has stood for a moment.
    pub fn turned(&mut self, to: &str, now: Instant) -> Turned {
        let mut news = Vec::new();
        let mut soonest = None;
        let Some(gate) = self.gates.get_mut(to) else {
            return (news, soonest);
        };
        // The look that follows says what is in the way, if anything is.
        let unknown = gate.quiet.is_some_and(|quiet| quiet > now);
        if gate.prompt == Some(AgentState::Idle) && unknown {
            return (news, soonest);
        }
        for parcel in waiting(&mut self.parcels, to) {
            let why = gate.why(parcel.typed_only);
            if parcel.told.is_none_or(|told| told == why) {
                parcel.turned = None;
                continue;
            }
            let since = parcel.turned.filter(|(new, _)| *new == why);
            let (_, since) = *parcel.turned.insert(since.unwrap_or((why, now)));
            let left = STANDS.saturating_sub(now.saturating_duration_since(since));
            if left.is_zero() {
                (parcel.told, parcel.turned) = (Some(why), None);
                news.push((parcel.id, why));
            } else {
                soonest = Some(soonest.map_or(left, |s: Duration| s.min(left)));
            }
        }
        // One timer is enough, however many events ask.
        if gate.next_reasons.is_some_and(|next| next > now) {
            soonest = None;
        } else if let Some(after) = soonest {
            gate.next_reasons = Some(now + after);
        }
        (news, soonest)
    }

    /// Whether the tab's next step brings a message.
    pub fn comes_to(&self, to: &str) -> bool {
        let comes = |p: &Parcel<L>| p.to == to && p.stage == Stage::Waiting && !p.typed_only;
        self.parcels.iter().any(comes)
    }

    /// Whether anything waits for the tab, whatever way it goes.
    pub fn waits_for(&self, to: &str) -> bool {
        let waits = |p: &Parcel<L>| p.to == to && p.stage == Stage::Waiting;
        self.parcels.iter().any(waits)
    }

    pub fn letters(&self) -> impl Iterator<Item = &L> {
        self.parcels.iter().map(|p| &p.letter)
    }

    /// The tab shows this chat now, `None` for one it can't be on. What a helper has under way still goes to the chat it was for.
    pub fn chat_is(&mut self, to: &str, chat: Option<&str>) -> Vec<L> {
        if let Some(gate) = self.gates.get_mut(to) {
            gate.chat = chat.map(|id| ChatOf::Id(id.to_owned()));
            // What it was for is dropped here, so the next message has its own time.
            gate.loading = None;
            // Its first step can come before the status line that names it.
            if let Some(step) = gate.elsewhere.take()
                && chat.is_some_and(|chat| chat.eq_ignore_ascii_case(&step.chat))
            {
                gate.stepped(step.first, step.keeps, step.at);
            }
        }
        let left = |p: &Parcel<L>| {
            let same = chat.is_some_and(|chat| p.chat.is(chat));
            p.to == to && p.stage == Stage::Waiting && !same
        };
        self.drop_where(left)
            .into_iter()
            .map(|g| g.letter)
            .collect()
    }

    /// The tab shows the empty chat it started with.
    pub fn chat_is_empty(&mut self, to: &str) {
        if let Some(gate) = self.gates.get_mut(to) {
            gate.chat = Some(ChatOf::Empty);
        }
    }

    /// The tab's `agy` has ended.
    pub fn closed(&mut self, to: &str) -> Vec<Gone<L>> {
        self.gates.remove(to);
        self.drop_where(|p| p.to == to)
    }

    /// Messages were switched off, or Cerberus closes.
    pub fn clear(&mut self) -> Vec<Gone<L>> {
        for gate in self.gates.values_mut() {
            gate.loading = None;
        }
        self.drop_where(|_| true)
    }

    fn drop_where(&mut self, goes: impl Fn(&Parcel<L>) -> bool) -> Vec<Gone<L>> {
        let (gone, kept): (Vec<_>, Vec<_>) = self.parcels.drain(..).partition(goes);
        self.parcels = kept;
        gone.into_iter()
            .map(|p| Gone {
                untouched: p.stage == Stage::Waiting,
                letter: p.letter,
            })
            .collect()
    }
}

fn waiting<'a, L>(
    parcels: &'a mut [Parcel<L>],
    to: &'a str,
) -> impl Iterator<Item = &'a mut Parcel<L>> {
    parcels
        .iter_mut()
        .filter(move |p| p.to == to && p.stage == Stage::Waiting)
}

/// What a step of this chat may take, or the end of its turn wait for.
fn for_a_step<'a, L>(
    parcels: &'a mut [Parcel<L>],
    to: &'a str,
    chat: &'a str,
) -> impl Iterator<Item = &'a mut Parcel<L>> {
    waiting(parcels, to).filter(move |p| !p.typed_only && p.chat.is(chat))
}

#[cfg(test)]
mod tests {
    use super::*;
    use AgentState::{Asking, Idle, Working};

    const TAB: &str = "token";
    const CHAT: &str = "chat-a";
    const HERE: (&str, &str) = (TAB, CHAT);

    fn of(chat: &str) -> ChatOf {
        ChatOf::Id(chat.to_owned())
    }

    /// One tab's outbox with a clock of its own, and what became of each message.
    struct Run {
        outbox: Outbox<&'static str>,
        /// What the tab shows, and so what each new message is for.
        chat: ChatOf,
        now: Instant,
        /// What stands in the prompt, as a look would find it.
        box_: Prompt,
        typed: Vec<Vec<u64>>,
        taken: Vec<u64>,
        /// How often the tools were to be loaded, and how many messages ended for want of them.
        loads: u32,
        dropped: usize,
    }

    impl Run {
        /// A tab whose first turn is over and that is idle.
        fn new() -> Self {
            let mut run = Self::fresh();
            run.step(true);
            assert!(!run.stop());
            run.outbox.prompt(TAB, Idle);
            assert!(run.outbox.is_ready(TAB));
            run
        }

        fn fresh() -> Self {
            let mut outbox = Outbox::default();
            outbox.open(TAB);
            outbox.chat_is(TAB, Some(CHAT));
            Self {
                outbox,
                chat: of(CHAT),
                now: Instant::now(),
                box_: Prompt::Empty,
                typed: Vec::new(),
                taken: Vec::new(),
                loads: 0,
                dropped: 0,
            }
        }

        fn pass(&mut self, ms: u64) {
            self.now += Duration::from_millis(ms);
        }

        fn put(&mut self, id: u64) {
            self.outbox.put(id, (TAB, &self.chat), 10, "letter");
        }

        fn is(&mut self, state: AgentState) {
            self.outbox.prompt(TAB, state);
            self.look();
        }

        /// Types what is due now, and says when to look again.
        fn look(&mut self) -> Option<Duration> {
            let due = match self.outbox.due(TAB, self.now) {
                Due::Look => self
                    .outbox
                    .looked(TAB, (Some(&self.chat), self.box_), self.now),
                other => Err(other),
            };
            match due {
                Ok(ids) => {
                    for &id in &ids {
                        assert!(self.outbox.end(id).is_some());
                    }
                    self.typed.push(ids);
                    self.box_ = Prompt::Draft;
                    None
                }
                Err(Due::Later(after)) => Some(after),
                Err(Due::Nothing) => None,
                Err(Due::Look) => panic!("a look says what it found"),
                Err(Due::Load) => {
                    self.loads += 1;
                    let due = self.outbox.loaded(TAB, self.box_, self.now);
                    assert!(matches!(due, Due::Later(_)));
                    None
                }
                Err(Due::NoTools) => {
                    self.dropped += self.outbox.without_tools(TAB).len();
                    None
                }
            }
        }

        fn hand(&mut self, first: bool) -> Vec<u64> {
            let handed = self.outbox.step(HERE, first, true, self.now);
            handed.iter().map(|(id, _)| *id).collect()
        }

        fn step(&mut self, first: bool) {
            let ids = self.hand(first);
            self.outbox.written(&ids);
            for &id in &ids {
                assert!(self.outbox.end(id).is_some());
            }
            self.taken.extend(ids);
        }

        fn stop(&mut self) -> bool {
            self.outbox.stop(HERE, self.now)
        }

        /// The user presses Enter, which starts a turn.
        fn enter(&mut self) {
            self.box_ = Prompt::Empty;
            self.step(true);
            self.is(Working);
        }

        fn ended(&self) -> (Vec<Vec<u64>>, Vec<u64>) {
            assert_eq!(self.outbox.letters().count(), 0, "nothing is left over");
            (self.typed.clone(), self.taken.clone())
        }
    }

    #[test]
    fn an_idle_prompt_has_it_typed_and_no_later_step_takes_it() {
        let mut run = Run::new();
        run.put(1);
        run.look();
        run.enter();
        assert!(!run.stop());
        run.is(Idle);

        assert_eq!(run.ended(), (vec![vec![1]], vec![]));
    }

    #[test]
    fn a_look_at_one_chats_prompt_lets_nothing_be_typed_into_the_next_one() {
        const NEXT: &str = "chat-b";
        let mut run = Run::new();
        run.put(1);
        assert_eq!(run.outbox.due(TAB, run.now), Due::Look);

        assert_eq!(run.outbox.chat_is(TAB, Some(NEXT)).len(), 1);
        run.outbox.put(2, (TAB, &of(NEXT)), 10, "letter");
        let was = of(CHAT);
        let stale = (Some(&was), Prompt::Empty);
        let again = run.outbox.looked(TAB, stale, run.now);

        assert_eq!(again, Err(Due::Later(LOOK_AGAIN)));
        run.now += LOOK_AGAIN;
        assert_eq!(run.outbox.due(TAB, run.now), Due::Look);
        let next = of(NEXT);
        let own = (Some(&next), Prompt::Empty);
        assert_eq!(run.outbox.looked(TAB, own, run.now), Ok(vec![2]));
    }

    #[test]
    fn a_working_chat_takes_it_with_its_next_step_and_the_idle_prompt_does_not_get_it_too() {
        let mut run = Run::new();
        run.step(true);
        run.is(Working);
        run.put(1);
        assert_eq!(run.look(), None);
        assert_eq!(run.outbox.why(1), Some(Why::Step));
        run.step(false);
        assert!(!run.stop());
        run.is(Idle);
        run.pass(5_000);
        run.look();

        assert_eq!(run.ended(), (vec![], vec![1]));
    }

    #[test]
    fn an_ending_turn_goes_on_for_it_and_a_stale_idle_line_types_nothing() {
        let mut run = Run::new();
        run.step(true);
        run.is(Working);
        run.put(1);
        assert!(run.stop());
        run.is(Idle);
        assert!(run.typed.is_empty());
        run.step(false);
        assert!(!run.stop(), "only one more step");
        run.pass(5_000);
        run.is(Idle);

        assert_eq!(run.ended(), (vec![], vec![1]));
    }

    #[test]
    fn a_turn_stopped_with_esc_has_it_typed_once_idle() {
        // Esc in a step, and Esc in the moment the turn was told to go on.
        for told_to_go_on in [false, true] {
            let mut run = Run::new();
            run.step(true);
            run.is(Working);
            run.put(1);
            if told_to_go_on {
                assert!(run.stop());
            }
            run.pass(100);
            run.outbox.prompt(TAB, Idle);
            let after = run.look().expect("a step may be under way");
            assert_eq!(run.look(), None, "one look on its way is enough");
            run.pass(u64::try_from(after.as_millis()).unwrap() + 1);
            run.look();

            assert_eq!(run.ended(), (vec![vec![1]], vec![]));
        }
    }

    #[test]
    fn a_message_approved_after_the_stop_hook_has_answered_is_typed_with_the_idle_line() {
        let mut run = Run::new();
        run.step(true);
        run.is(Working);
        assert!(!run.stop());
        run.put(1);
        assert_eq!(run.look(), None);
        run.is(Idle);

        assert_eq!(run.ended(), (vec![vec![1]], vec![]));
    }

    #[test]
    fn an_idle_line_told_too_early_types_nothing_into_a_turn_the_hook_has_started() {
        let mut run = Run::new();
        run.step(true);
        run.put(1);
        run.pass(600);
        run.outbox.prompt(TAB, Idle);
        assert!(run.look().is_some());
        run.pass(400);
        run.is(Working);
        run.pass(10_000);
        assert_eq!(run.look(), None);
        run.step(false);

        assert_eq!(run.ended(), (vec![], vec![1]));
    }

    #[test]
    fn nothing_is_typed_while_a_question_is_open() {
        for refused in [false, true] {
            let mut run = Run::new();
            run.step(true);
            run.is(Working);
            run.is(Asking);
            run.put(1);
            run.pass(60_000);
            assert_eq!(run.look(), None);
            assert_eq!(run.outbox.why(1), Some(Why::Question));
            if refused {
                run.is(Idle);
                assert_eq!(run.ended(), (vec![vec![1]], vec![]));
            } else {
                run.is(Working);
                run.step(false);
                assert_eq!(run.ended(), (vec![], vec![1]));
            }
        }
    }

    #[test]
    fn a_helper_that_dies_gives_it_back_and_the_next_way_has_it_once() {
        let mut run = Run::new();
        run.step(true);
        run.is(Working);
        run.put(1);
        let ids = run.hand(false);
        assert_eq!(ids, [1]);
        // Neither another step nor an idle prompt gets it meanwhile.
        assert!(run.hand(false).is_empty());
        run.pass(5_000);
        run.is(Idle);
        assert_eq!((run.outbox.why(1), run.typed.len()), (None, 0));
        assert!(run.outbox.given_back(&ids).is_empty());
        run.look();

        assert_eq!(run.ended(), (vec![vec![1]], vec![]));
    }

    #[test]
    fn one_that_comes_back_after_its_chat_has_gone_is_typed_nowhere() {
        for chat in [Some("chat-b"), None] {
            let mut run = Run::new();
            run.step(true);
            run.put(1);
            let ids = run.hand(false);
            assert!(run.outbox.chat_is(TAB, chat).is_empty(), "under way");
            run.pass(5_000);

            assert_eq!(run.outbox.given_back(&ids), ["letter"], "{chat:?}");
            run.is(Idle);
            assert!(run.typed.is_empty());
        }
    }

    #[test]
    fn a_second_one_is_not_typed_behind_one_that_is_still_being_drawn() {
        let mut run = Run::new();
        run.put(1);
        let first = run
            .outbox
            .looked(TAB, (Some(&of(CHAT)), Prompt::Empty), run.now);
        assert_eq!(first, Ok(vec![1]));
        // The prompt still looks empty.
        run.put(2);
        assert_eq!(run.look(), Some(LOOK_AGAIN));
        assert!(run.typed.is_empty());

        run.outbox.end(1);
        run.pass(1_000);
        run.look();
        assert_eq!(run.ended(), (vec![vec![2]], vec![]));
    }

    #[test]
    fn what_antigravity_has_does_not_come_back() {
        let mut run = Run::new();
        run.step(true);
        run.put(1);
        let ids = run.hand(false);
        run.outbox.written(&ids);
        assert!(run.outbox.given_back(&ids).is_empty());
        run.pass(5_000);
        run.is(Idle);

        assert!(run.typed.is_empty() && !run.stop() && run.hand(true).is_empty());
        assert_eq!(run.outbox.end(1), Some("letter"));
        assert_eq!(run.outbox.end(1), None);
    }

    #[test]
    fn two_go_together_and_one_that_comes_after_a_typed_one_waits_until_that_is_sent() {
        let mut run = Run::new();
        run.step(true);
        run.is(Working);
        run.put(1);
        run.put(2);
        run.step(false);
        assert_eq!(run.taken, [1, 2]);

        run.pass(5_000);
        run.put(3);
        run.put(4);
        run.is(Idle);
        assert_eq!(run.typed, [[3, 4]]);
        run.put(5);
        run.look();
        assert_eq!(run.outbox.why(5), Some(Why::Draft));
        run.enter();

        assert_eq!(run.ended(), (vec![vec![3, 4]], vec![1, 2, 5]));
    }

    #[test]
    fn a_prompt_with_text_or_a_menu_in_its_place_is_looked_at_until_it_is_free() {
        for (found, why) in [(Prompt::Draft, Why::Draft), (Prompt::Away, Why::Away)] {
            let mut run = Run::new();
            run.box_ = found;
            run.put(1);
            for again in [found, Prompt::Unsure] {
                run.box_ = again;
                assert_eq!(run.look(), Some(LOOK_AGAIN));
                assert_eq!(run.outbox.why(1), Some(why));
                run.pass(1_000);
            }
            run.box_ = Prompt::Empty;
            run.look();
            assert_eq!(run.ended(), (vec![vec![1]], vec![]));
        }
    }

    #[test]
    fn a_turn_that_begins_during_the_look_takes_it() {
        let mut run = Run::new();
        run.put(1);
        assert_eq!(run.outbox.due(TAB, run.now), Due::Look);
        run.step(true);
        let found = run
            .outbox
            .looked(TAB, (Some(&of(CHAT)), Prompt::Empty), run.now);
        assert_eq!(found, Err(Due::Nothing));
        assert_eq!(run.ended(), (vec![], vec![1]));
    }

    #[test]
    fn a_chat_is_ready_once_a_turn_of_this_process_is_over() {
        let mut run = Run::fresh();
        run.outbox.prompt(TAB, Idle);
        assert!(!run.outbox.is_ready(TAB), "no turn yet");
        run.step(true);
        run.step(false);
        run.outbox.prompt(TAB, Working);
        assert!(!run.outbox.is_ready(TAB), "the first turn has no tools");
        // A prompt the user queued behind the first starts with no idle line between.
        run.step(true);
        assert!(run.outbox.is_ready(TAB));
        run.outbox.chat_is(TAB, Some("chat-b"));
        assert!(run.outbox.is_ready(TAB), "the tools stay after /clear");
        run.outbox.closed(TAB);
        run.outbox.open(TAB);
        assert!(!run.outbox.is_ready(TAB));
    }

    #[test]
    fn a_resumed_chat_has_its_tools_loaded_once_and_the_message_typed_when_they_are_there() {
        let mut run = Run::fresh();
        run.outbox.prompt(TAB, Idle);
        run.look();
        assert_eq!(run.loads, 0, "only once a message waits");
        run.put(1);
        for _ in 0..3 {
            run.look();
            run.pass(100);
        }
        assert_eq!((run.loads, run.typed.len()), (1, 0));
        assert_eq!(run.outbox.why(1), Some(Why::Tools));

        run.outbox.listed(TAB, run.now);
        run.look();

        assert_eq!((run.typed.as_slice(), run.dropped), (&[vec![1]][..], 0));
        run.pass(200);
        run.enter();
        run.put(2);
        assert_eq!(run.hand(false), [2], "that turn has the tools");
    }

    #[test]
    fn a_prompt_that_is_not_free_has_no_tools_loaded_until_it_is() {
        for (found, why) in [(Prompt::Draft, Why::Draft), (Prompt::Away, Why::Away)] {
            let mut run = Run::fresh();
            run.outbox.prompt(TAB, Idle);
            run.put(1);
            run.box_ = found;
            for _ in 0..20 {
                run.look();
                run.pass(100);
            }
            assert_eq!((run.outbox.why(1), run.dropped), (Some(why), 0));
            run.box_ = Prompt::Empty;
            run.look();
            assert_eq!(run.outbox.why(1), Some(Why::Tools));
        }
    }

    #[test]
    fn tools_that_never_come_end_the_message_and_the_next_one_tries_again() {
        let mut run = Run::fresh();
        run.outbox.prompt(TAB, Idle);
        for round in 1..=2_u32 {
            run.put(round.into());
            run.look();
            run.pass(590);
            run.look();
            assert_eq!(run.dropped, round as usize - 1);
            run.pass(60);
            run.look();
            assert_eq!((run.loads, run.dropped), (round, round as usize));
        }
        assert!(run.typed.is_empty());
    }

    #[test]
    fn a_message_after_a_dropped_one_has_its_own_time_for_the_tools() {
        for switched_off in [false, true] {
            let mut run = Run::fresh();
            run.outbox.prompt(TAB, Idle);
            run.put(1);
            run.look();
            let gone = if switched_off {
                run.outbox.clear().len()
            } else {
                run.outbox.chat_is(TAB, Some("chat-b")).len()
            };
            assert_eq!(gone, 1);
            run.outbox.chat_is(TAB, Some(CHAT));
            run.pass(700);
            run.put(2);
            run.look();
            assert_eq!((run.loads, run.dropped), (2, 0), "{switched_off}");
        }
    }

    #[test]
    fn a_turn_that_begins_as_the_tools_are_asked_for_goes_without_them_and_takes_nothing() {
        for (ms, has_them) in [(0, false), (190, false), (200, true)] {
            let mut run = Run::fresh();
            run.outbox.prompt(TAB, Idle);
            run.outbox.listed(TAB, run.now);
            run.pass(ms);
            run.put(1);
            let handed = run.hand(true);
            assert_eq!(handed.len(), usize::from(has_them), "{ms}");
            if !has_them {
                assert_eq!(run.outbox.why(1), Some(Why::Turn));
                assert!(!run.stop(), "no call of the model is spent on it");
                run.is(Idle);
                assert_eq!((run.typed.len(), run.loads), (1, 0));
            }
        }
    }

    /// A tab at the prompt of the empty chat it started with, with one message for that.
    fn empty() -> Run {
        let mut run = Run::fresh();
        run.outbox.chat_is_empty(TAB);
        run.chat = ChatOf::Empty;
        run.outbox.prompt(TAB, Idle);
        run.put(1);
        run
    }

    #[test]
    fn an_empty_chat_has_its_tools_loaded_and_the_message_typed() {
        let mut run = empty();
        run.look();
        run.outbox.listed(TAB, run.now);
        run.pass(100);
        run.look();
        assert_eq!((run.loads, run.typed), (1, vec![vec![1]]));
    }

    #[test]
    fn what_was_for_the_empty_chat_goes_to_no_chat_with_an_id() {
        // The user sends something first, and the hook or the status line is the first to say so.
        for hook_first in [true, false] {
            let mut run = empty();
            run.outbox.listed(TAB, run.now);
            run.pass(500);
            if hook_first {
                assert!(run.hand(true).is_empty() && !run.stop());
                run.is(Idle);
                assert!(run.typed.is_empty());
            }
            assert_eq!(run.outbox.chat_is(TAB, Some(CHAT)).len(), 1);
            run.chat = of(CHAT);
            run.is(Idle);
            assert!(run.hand(true).is_empty() && run.typed.is_empty());
        }
        // A look from before the change is no reason to type into the chat that is there now.
        let mut run = empty();
        run.outbox.listed(TAB, run.now);
        run.outbox.chat_is(TAB, Some(CHAT));
        run.outbox.put(2, (TAB, &of(CHAT)), 10, "letter");
        let stale = (Some(&ChatOf::Empty), Prompt::Empty);
        assert!(run.outbox.looked(TAB, stale, run.now).is_err());
    }

    #[test]
    fn a_first_turn_that_asks_for_the_tools_itself_still_has_none() {
        let mut run = Run::fresh();
        run.step(true);
        run.outbox.listed(TAB, run.now);
        run.put(1);
        run.pass(500);
        assert!(run.hand(false).is_empty() && !run.stop());
        run.is(Idle);
        assert_eq!((run.typed.len(), run.loads), (1, 0));
    }

    #[test]
    fn another_chat_a_closed_tab_and_the_switch_drop_what_waits() {
        for chat in [Some("chat-b"), None] {
            let mut run = Run::new();
            run.step(true);
            run.put(1);
            run.put(2);
            let handed = run.hand(false);
            run.put(3);
            assert_eq!(run.outbox.chat_is(TAB, Some("CHAT-A")), Vec::<&str>::new());
            assert_eq!(run.outbox.chat_is(TAB, chat), ["letter"], "{chat:?}");
            assert_eq!(handed, [1, 2]);
            assert!(run.outbox.end(1).is_some() && run.outbox.end(3).is_none());
        }
        for end in [Outbox::clear, |o: &mut Outbox<_>| o.closed(TAB)] {
            let mut run = Run::new();
            run.step(true);
            run.put(1);
            run.hand(false);
            run.put(2);
            let gone = end(&mut run.outbox);
            let sure: Vec<_> = gone.iter().map(|g| g.untouched).collect();
            assert_eq!(sure, [false, true]);
            run.pass(5_000);
            run.is(Idle);
            assert!(run.typed.is_empty());
        }
    }

    #[test]
    fn a_compaction_ends_and_has_it_typed_in_instead() {
        let mut run = Run::new();
        run.box_ = Prompt::Draft;
        run.put(1);
        run.look();
        // The user sends `/compact` as his draft.
        run.box_ = Prompt::Empty;
        assert!(run.outbox.step(HERE, true, false, run.now).is_empty());
        run.is(Working);
        assert!(!run.stop(), "the next step would be a compaction too");
        run.is(Idle);

        assert_eq!(run.ended(), (vec![vec![1]], vec![]));
    }

    #[test]
    fn an_end_is_put_off_only_so_often_while_nothing_is_taken() {
        let mut run = Run::new();
        run.step(true);
        run.is(Working);
        run.put(1);
        // Each helper dies before it hands anything on.
        for _ in 0..MOST_PUT_OFF {
            assert!(run.stop());
            let ids = run.hand(false);
            assert_eq!(ids, [1]);
            assert!(run.outbox.given_back(&ids).is_empty());
        }
        assert!(!run.stop());
        run.is(Idle);
        assert_eq!(run.typed, [[1]]);

        // What is taken starts the count again.
        run.enter();
        for id in 2..10 {
            run.put(id);
            assert!(run.stop());
            run.step(false);
        }
        assert_eq!(run.taken, [2, 3, 4, 5, 6, 7, 8, 9]);
    }

    #[test]
    fn the_hooks_of_a_chat_that_the_tab_left_move_nothing() {
        let old = (TAB, "left");
        let mut run = Run::new();
        run.outbox.chat_is(TAB, Some("left"));
        run.outbox.chat_is(TAB, Some("CHAT-A"));
        run.step(true);
        run.is(Working);
        run.put(1);

        assert!(!run.outbox.stop(old, run.now));
        run.outbox.prompt(TAB, Idle);
        assert!(run.look().is_some(), "the turn on screen still counts");
        run.pass(5_000);
        assert!(run.outbox.step(old, true, true, run.now).is_empty());
        run.look();

        assert_eq!(run.ended(), (vec![vec![1]], vec![]));
    }

    #[test]
    fn a_first_step_before_the_tab_is_seen_on_its_chat_counts_once_it_is() {
        for seen in [None, Some("the-one-before")] {
            let mut run = Run::fresh();
            run.outbox.chat_is(TAB, seen);
            run.step(true);
            run.outbox.chat_is(TAB, Some(CHAT));
            run.outbox.prompt(TAB, Working);
            assert!(!run.outbox.is_ready(TAB));
            run.stop();
            run.outbox.prompt(TAB, Idle);
            assert!(run.outbox.is_ready(TAB), "{seen:?}");
        }
        let mut run = Run::fresh();
        run.outbox.chat_is(TAB, Some("the-one-before"));
        run.step(true);
        run.outbox.chat_is(TAB, Some("a-third"));
        run.outbox.prompt(TAB, Idle);
        assert!(!run.outbox.is_ready(TAB));
    }

    #[test]
    fn a_first_step_before_the_tab_is_seen_on_its_chat_says_whether_the_next_keeps_messages() {
        for keeps in [true, false] {
            let mut run = Run::fresh();
            run.outbox.chat_is(TAB, Some("the-one-before"));
            let before = (TAB, "the-one-before");
            run.outbox.step(before, true, !keeps, run.now);
            run.outbox.step(HERE, true, keeps, run.now);
            run.outbox.chat_is(TAB, Some(CHAT));
            run.put(1);
            assert_eq!(run.stop(), keeps);
        }
    }

    #[test]
    fn a_new_reason_is_news_once_and_only_when_it_stands() {
        let mut run = Run::new();
        run.step(true);
        run.is(Working);
        run.put(1);
        let turned = |run: &mut Run| run.outbox.turned(TAB, run.now);
        run.outbox.prompt(TAB, Asking);
        assert_eq!(
            turned(&mut run),
            (vec![], None),
            "the user knows nothing yet"
        );
        run.outbox.prompt(TAB, Working);
        run.outbox.told(1, Why::Step);

        run.outbox.prompt(TAB, Asking);
        assert_eq!(turned(&mut run), (vec![], Some(STANDS)));
        assert_eq!(turned(&mut run), (vec![], None), "one timer is enough");
        run.pass(400);
        run.outbox.prompt(TAB, Working);
        assert_eq!(turned(&mut run).0, []);
        run.pass(400);
        run.outbox.prompt(TAB, Asking);
        assert_eq!(turned(&mut run).0, [], "short ones don't add up");
        run.pass(600);
        assert_eq!(turned(&mut run), (vec![(1, Why::Question)], None));
        run.pass(1_000);
        assert_eq!(turned(&mut run), (vec![], None), "once");

        // Esc, and text stands in the prompt.
        run.step(true);
        run.put(2);
        run.outbox.told(2, Why::Step);
        run.box_ = Prompt::Draft;
        run.outbox.prompt(TAB, Idle);
        run.look();
        run.pass(1_000);
        assert_eq!(turned(&mut run), (vec![], None), "not looked yet");
        run.pass(3_000);
        run.look();
        assert_eq!(turned(&mut run), (vec![], Some(STANDS)));
        run.pass(600);
        assert_eq!(turned(&mut run).0, [(2, Why::Draft)]);
    }

    #[test]
    fn one_that_did_not_show_is_only_ever_typed_in() {
        let mut run = Run::new();
        run.step(true);
        run.is(Working);
        run.outbox.put_typed(1, (TAB, &of(CHAT)), 10, "letter");
        run.put(2);
        assert_eq!(run.outbox.why(1), Some(Why::Turn));
        run.step(false);
        assert_eq!(run.taken, [2]);
        assert!(run.outbox.waits_for(TAB) && !run.outbox.comes_to(TAB));
        assert!(!run.stop(), "no turn goes on for it");
        run.is(Idle);

        assert_eq!(run.ended(), (vec![vec![1]], vec![2]));
    }

    #[test]
    fn a_step_of_another_chat_or_of_a_compaction_takes_nothing() {
        let mut run = Run::new();
        run.step(true);
        run.put(1);
        let other = run.outbox.step((TAB, "chat-b"), false, true, run.now).len();
        let compacting = run.outbox.step(HERE, false, false, run.now).len();
        assert_eq!((other, compacting), (0, 0));
        assert!(!run.outbox.stop((TAB, "chat-b"), run.now));
        run.step(false);
        assert_eq!(run.taken, [1]);
    }

    #[test]
    fn a_step_takes_no_more_than_fits_and_always_one() {
        let mut run = Run::new();
        for id in 1..=3 {
            run.outbox
                .put(id, (TAB, &of(CHAT)), MOST_AT_ONCE / 2, "letter");
        }
        run.outbox
            .put(4, (TAB, &of(CHAT)), 2 * MOST_AT_ONCE, "letter");
        assert_eq!(run.hand(true), [1, 2]);
        assert_eq!(run.hand(false), [3]);
        assert_eq!(run.hand(false), [4]);
    }
}
