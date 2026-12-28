//! How many days a closed chat's list has been kept, counted so that a wrong clock can't end them all at once.

use serde::{Deserialize, Serialize};

/// Days since 1970.
pub type Day = u32;

// A clock that jumped looks the same as a long break, so a longer gap than this counts as no more than this.
const MOST_AT_ONCE: u32 = 7;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clock {
    /// The latest day ever seen.
    high: Day,
    /// The day of the last look, which is before `high` after the clock went back.
    last: Day,
}

impl Clock {
    /// The days since the last look.
    pub fn passed(&mut self, today: Day) -> u32 {
        // Past the latest day the time since is real; below it one of the two was wrong, so only days seen from here count.
        let from = if today >= self.high {
            self.high
        } else {
            self.last
        };
        self.high = self.high.max(today);
        self.last = today;
        today.saturating_sub(from).min(MOST_AT_ONCE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counted(days: &[Day]) -> Vec<u32> {
        let mut clock = Clock::default();
        clock.passed(days[0]);
        days[1..].iter().map(|&day| clock.passed(day)).collect()
    }

    #[test]
    fn each_day_counts_once() {
        assert_eq!(counted(&[100, 100, 101, 103]), [0, 1, 2]);
    }

    #[test]
    fn a_jump_counts_as_a_week_at_most_and_going_back_as_nothing() {
        // A clock years ahead for two days, then right again.
        assert_eq!(counted(&[100, 9000, 9001, 103, 104]), [7, 1, 0, 1]);
        // A dead battery starts every day long ago, until the network sets the time.
        assert_eq!(counted(&[100, 5, 101, 5, 102]), [0, 1, 0, 1]);
    }
}
