//! What an `agy` is doing, from its status line and its hooks together, since neither says enough alone.

use crate::live::agy::AgentState;

/// A status line this long after a turn's start was written after it; one before may still tell of the prompt it began at.
pub const SETTLE_MS: u64 = 500;
/// A running turn says so in the status line well within this, so an idle line from before it is then the last word.
const UNHEARD_MS: u64 = 3_000;

/// The hooks say at once that a turn runs, and the status line says a little later that it is over, also after Esc.
/// Each comes on its own connection in any order, so only their times count.
#[derive(Default)]
pub struct Turn {
    /// The last status line's word, and when.
    line: Option<(AgentState, u64)>,
    /// When a status line last said that it works or asks.
    busy: Option<u64>,
    stopped: Option<u64>,
    start: u64,
    /// When the model was last about to be called.
    step: Option<u64>,
    /// The time of the idle line that ended the turn.
    over: Option<u64>,
}

impl Turn {
    /// The model is about to be called, which Antigravity waits with until the hook has answered.
    pub fn began(&mut self, at: u64, first: bool) {
        if self.step.is_some_and(|step| at <= step) {
            return;
        }
        // A later step that comes after the end belongs to the turn that ended, unless it is newer.
        if first || self.step.is_none() || self.over.is_some_and(|over| over < at) {
            self.start = at;
        }
        self.step = Some(at);
        self.over = None;
        self.weigh();
    }

    /// The turn ended by itself. A queued message can start the next one before any status line, so this alone is no idle prompt.
    pub fn stopped(&mut self, at: u64) {
        self.stopped = self.stopped.max(Some(at));
        self.weigh();
    }

    pub fn line(&mut self, state: AgentState, at: u64) {
        self.line = Some((state, at));
        if matches!(state, AgentState::Working | AgentState::Asking) {
            self.busy = Some(at);
        }
        self.weigh();
    }

    /// The last model call and the idle line heard while its turn is not known to be over.
    fn open(&self) -> Option<(u64, u64)> {
        match (self.step, self.line, self.over) {
            (Some(step), Some((AgentState::Idle, line)), None) => Some((step, line)),
            _ => None,
        }
    }

    /// Ends the turn when the idle line can only be about its end.
    fn weigh(&mut self) {
        let Some((step, line)) = self.open() else {
            return;
        };
        // Something only a running or ended turn says came between its start and the idle line.
        let known = [self.busy, self.stopped]
            .into_iter()
            .flatten()
            .any(|at| (self.start..=line).contains(&at));
        if line >= step + SETTLE_MS || (line >= step && known) {
            self.over = Some(line);
        }
    }

    /// When an idle line that may be from before the turn has to be believed, as no other followed it.
    pub fn doubt(&self) -> Option<u64> {
        let (step, line) = self.open()?;
        let wait = if line < step { UNHEARD_MS } else { SETTLE_MS };
        // A queued message starts a moment after the stop.
        Some(self.stopped.map_or(step, |at| at.max(step)) + wait)
    }

    /// Whether the doubt is over at `now`, which makes the prompt idle.
    pub fn settle(&mut self, now: u64) -> bool {
        let over = self.doubt().is_some_and(|until| now >= until);
        if over {
            self.over = self.open().map(|(_, line)| line);
        }
        over
    }

    /// `Asking` stays until a status line says otherwise: a subagent can ask while the turn goes on.
    pub fn state(&self) -> Option<AgentState> {
        match self.line.map(|(word, _)| word) {
            Some(AgentState::Asking) => Some(AgentState::Asking),
            _ if self.step.is_some() && self.over.is_none() => Some(AgentState::Working),
            word => word,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use AgentState::{Asking, Idle, Working};

    #[test]
    fn a_turn_runs_from_its_hook_on_and_an_older_idle_line_does_not_end_it() {
        let mut turn = Turn::default();
        turn.line(Idle, 100);
        turn.began(700, true);
        assert_eq!(turn.state(), Some(Working));

        turn.line(Idle, 710);
        assert_eq!(
            turn.state(),
            Some(Working),
            "written as the message was sent"
        );
        turn.line(Working, 800);
        turn.line(Idle, 1_100);
        assert_eq!(
            turn.state(),
            Some(Idle),
            "stopped with Esc, which no hook tells"
        );
        assert_eq!(turn.doubt(), None);
    }

    #[test]
    fn an_idle_line_no_other_follows_is_believed_a_little_later() {
        let mut turn = Turn::default();
        turn.began(700, true);
        turn.line(Idle, 750);

        assert_eq!(turn.doubt(), Some(1_200));
        assert!(!turn.settle(1_199));
        assert!(turn.settle(1_200));
        assert_eq!((turn.state(), turn.doubt()), (Some(Idle), None));
        assert!(!turn.settle(5_000), "once");
    }

    #[test]
    fn a_short_turn_ends_with_the_first_line_after_its_stop() {
        let mut turn = Turn::default();
        turn.began(700, true);
        turn.stopped(760);
        assert_eq!(turn.state(), Some(Working), "a queued message may follow");

        turn.line(Idle, 900);
        assert_eq!(turn.state(), Some(Idle));
    }

    #[test]
    fn a_message_queued_behind_a_turn_keeps_it_working() {
        let mut turn = Turn::default();
        turn.began(700, true);
        turn.line(Working, 800);
        turn.stopped(4_859);
        turn.began(5_116, true);

        turn.line(Idle, 5_130);
        assert_eq!(
            turn.state(),
            Some(Working),
            "the line is about the turn before"
        );
        turn.stopped(5_322);
        turn.line(Idle, 5_638);
        assert_eq!(turn.state(), Some(Idle));
    }

    #[test]
    fn a_question_stays_until_a_line_says_it_is_answered() {
        let mut turn = Turn::default();
        turn.began(700, true);
        turn.line(Asking, 1_000);
        turn.began(1_500, false);
        assert_eq!(turn.state(), Some(Asking), "a subagent's");
        turn.line(Working, 1_600);
        assert_eq!(turn.state(), Some(Working));
    }

    #[derive(Clone, Copy, Debug)]
    enum Heard {
        Began(u64, bool),
        Stopped(u64),
        Line(AgentState, u64),
    }
    use Heard::{Began, Line, Stopped};

    impl Heard {
        fn at(self) -> u64 {
            match self {
                Began(at, _) | Stopped(at) | Line(_, at) => at,
            }
        }
    }

    fn orders(all: &[Heard]) -> Vec<Vec<Heard>> {
        if all.is_empty() {
            return vec![Vec::new()];
        }
        let each = (0..all.len()).flat_map(|i| {
            let mut rest = all.to_vec();
            let first = rest.remove(i);
            orders(&rest).into_iter().map(move |mut order| {
                order.insert(0, first);
                order
            })
        });
        each.collect()
    }

    /// The turn after each order these can arrive in; as in the follower, a line older than the last is dropped.
    fn every_order(all: &[Heard], check: impl Fn(Turn, &[Heard])) {
        for order in orders(all) {
            let (mut turn, mut newest) = (Turn::default(), 0);
            for &heard in &order {
                match heard {
                    Began(at, first) => turn.began(at, first),
                    Stopped(at) => turn.stopped(at),
                    Line(state, at) if at >= newest => {
                        newest = at;
                        turn.line(state, at);
                    }
                    Line(..) => {}
                }
            }
            check(turn, &order);
        }
    }

    #[test]
    fn a_turn_that_ended_is_idle_in_whatever_order_its_end_is_heard() {
        let ended = [
            Began(100, true),
            Line(Working, 250),
            Began(300, false),
            Stopped(400),
            Line(Idle, 550),
        ];
        every_order(&ended, |turn, order| {
            assert_eq!(turn.state(), Some(Idle), "{order:?}");
        });
    }

    #[test]
    fn a_turn_stopped_with_esc_is_idle_at_the_latest_after_the_doubt() {
        // The last hook's program can be slower to start than the idle line's.
        for step in [350, 430] {
            let stopped = [
                Began(100, true),
                Line(Working, 250),
                Began(step, false),
                Line(Idle, 420),
            ];
            every_order(&stopped, |mut turn, order| {
                if let Some(until) = turn.doubt() {
                    assert!(turn.settle(until));
                }
                assert_eq!(turn.state(), Some(Idle), "{order:?}");
            });
        }
    }

    #[test]
    fn a_new_turn_never_reads_as_idle_from_what_was_said_of_the_last() {
        for first in [true, false] {
            let next = [
                Began(100, true),
                Line(Working, 250),
                Line(Idle, 900),
                Began(2_000, first),
                Line(Idle, 2_010),
            ];
            every_order(&next, |turn, order| {
                let place = |at| order.iter().position(|heard| heard.at() == at);
                // A step that is no turn's first shows a new turn only once the last one's end is known.
                if first || place(100).max(place(900)) < place(2_000).min(place(2_010)) {
                    assert_eq!(turn.state(), Some(Working), "{order:?}");
                    assert_eq!(turn.doubt(), Some(2_500), "{order:?}");
                }
            });
        }
        let queued = [
            Began(100, true),
            Line(Working, 250),
            Stopped(4_000),
            Began(4_250, true),
            Line(Idle, 4_260),
        ];
        every_order(&queued, |turn, order| {
            assert_eq!(turn.state(), Some(Working), "{order:?}");
        });
    }

    #[test]
    fn an_idle_line_from_just_before_the_stop_waits_for_a_queued_message() {
        let mut turn = Turn::default();
        turn.began(100, true);
        turn.stopped(400);
        turn.line(Idle, 110);
        assert_eq!((turn.state(), turn.doubt()), (Some(Working), Some(900)));
        turn.began(650, true);
        assert!(!turn.settle(900));
        assert_eq!(turn.state(), Some(Working));
    }

    #[test]
    fn an_idle_line_from_before_the_turn_is_believed_only_much_later() {
        let mut turn = Turn::default();
        turn.line(Idle, 100);
        turn.began(700, true);

        assert!(!turn.settle(1_200), "its first line may be slow");
        assert!(turn.settle(3_700));
        turn.stopped(3_800);
        assert_eq!(turn.state(), Some(Idle), "a late stop starts nothing");
    }

    #[test]
    fn without_hooks_the_status_line_alone_decides() {
        let mut turn = Turn::default();
        assert_eq!(turn.state(), None);
        for state in [Idle, Working, Asking, Idle] {
            turn.line(state, 1);
            assert_eq!((turn.state(), turn.doubt()), (Some(state), None));
        }
    }
}
