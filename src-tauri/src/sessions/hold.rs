//! How long a turn that ended with its background command still running counts as working.

/// A build wakes the chat again within this; a server never does.
pub const COMMAND_HOLD_MS: u64 = 30_000;

#[derive(Default)]
pub struct CommandHold {
    /// The first look since a background command held the turn open.
    since: Option<u64>,
    /// Running commands that already outlasted the hold, so a server delays only the first turn's end.
    outlasted: u32,
    /// How many ran at the last look that could tell.
    commands: u32,
}

impl CommandHold {
    /// Whether the turn still counts as working `at` these milliseconds; `commands` is `None` when the look can't tell.
    pub fn held(&mut self, turn_over: bool, commands: Option<u32>, at: u64) -> bool {
        let now = commands.unwrap_or(self.commands);
        let before = std::mem::replace(&mut self.commands, now);
        if now < before && before > self.outlasted {
            // Only a count is known, so the one left may be the newer one, which has not had its own hold.
            self.outlasted = 0;
        }
        self.outlasted = self.outlasted.min(now);
        if !turn_over || now <= self.outlasted {
            self.since = None;
            return false;
        }
        let since = *self.since.get_or_insert(at);
        if at.saturating_sub(since) < COMMAND_HOLD_MS {
            return true;
        }
        self.outlasted = now;
        self.since = None;
        false
    }
}
