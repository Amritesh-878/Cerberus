//! What an `agy` is doing, from its status line and its hooks together, since neither says enough alone.

use crate::live::agy::AgentState;

/// A status line this long after a turn's start was written after it; one before may still tell of the prompt it began at.
pub const SETTLE_MS: u64 = 500;

/// The hooks say at once that a turn runs, and the status line says a little later that it is over, also after Esc.
#[derive(Default)]
pub struct Turn {
    /// The last status line's word.
    line: Option<AgentState>,
    /// When the model was last about to be called, until the turn is over.
    began: Option<u64>,
    /// Something was heard since the start that only a running or ended turn says, so an idle line is about its end.
    known: bool,
}

impl Turn {
    /// The model is about to be called, which Antigravity waits with until the hook has answered.
    pub fn began(&mut self, at: u64, first: bool) {
        // What was heard before a turn's first call is about the one before.
        if first || self.began.is_none() {
            self.known = false;
        }
        self.began = Some(self.began.map_or(at, |before| before.max(at)));
    }

    /// The turn ended by itself. A queued message can start the next one before any status line, so this alone is no idle prompt.
    pub fn stopped(&mut self, at: u64) {
        if self.began.is_some_and(|began| began <= at) {
            self.known = true;
        }
    }

    pub fn line(&mut self, state: AgentState, at: u64) {
        self.line = Some(state);
        let Some(began) = self.began else { return };
        match state {
            AgentState::Working | AgentState::Asking if at >= began => self.known = true,
            AgentState::Idle if self.known || at >= began + SETTLE_MS => self.began = None,
            _ => {}
        }
    }

    /// When an idle line that may be from before the turn has to be believed, as no other followed it.
    pub fn doubt(&self) -> Option<u64> {
        let idle = self.line == Some(AgentState::Idle);
        self.began.filter(|_| idle).map(|began| began + SETTLE_MS)
    }

    /// Whether the doubt is over at `now`, which makes the prompt idle.
    pub fn settle(&mut self, now: u64) -> bool {
        let over = self.doubt().is_some_and(|until| now >= until);
        if over {
            self.began = None;
        }
        over
    }

    /// `Asking` stays until a status line says otherwise: a subagent can ask while the turn goes on.
    pub fn state(&self) -> Option<AgentState> {
        match self.line {
            Some(AgentState::Asking) => Some(AgentState::Asking),
            _ if self.began.is_some() => Some(AgentState::Working),
            line => line,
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
