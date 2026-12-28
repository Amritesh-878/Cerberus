//! What a Git Bash shell runs, from its own `ps`: Windows loses the parent of every program bash starts by a fork.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::run::run;

// It answers in about 50 ms; one that takes this long leaves the shell unchecked, and then the user is asked.
const TIMEOUT: Duration = Duration::from_secs(2);

/// One line of `ps -l`, whose ids are Git Bash's own except `windows`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Row {
    pid: u32,
    parent: u32,
    group: u32,
    windows: u32,
}

/// The programs directly below a shell, by their Windows ids.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Below {
    /// Bash gives each command typed at its prompt a group of its own.
    pub jobs: Vec<u32>,
    /// In the shell's own group: what draws its prompt, or a `$(...)` it waits for.
    pub helpers: Vec<u32>,
}

/// Git's `ps` for the `bash.exe` at `program`, which is in `bin` or `usr\bin`.
fn ps_for(program: &Path) -> Option<PathBuf> {
    let bin = program.parent()?;
    [bin.join("ps.exe"), bin.join(r"..\usr\bin\ps.exe")]
        .into_iter()
        .find(|ps| ps.is_file())
}

/// What the shell with the Windows id `shell` runs; `None` when its `ps` is missing, fails or doesn't list the shell.
pub fn below(program: &Path, shell: u32) -> Option<Below> {
    let mut ps = Command::new(ps_for(program)?);
    ps.arg("-l");
    let ran = run(ps, TIMEOUT).ok().filter(|ran| ran.success)?;
    below_in(&rows(&String::from_utf8_lossy(&ran.stdout)), shell)
}

/// A line can begin with a state letter, and an ended program bash has not collected yet is left out.
fn rows(table: &str) -> Vec<Row> {
    table
        .lines()
        .filter(|line| !line.trim_end().ends_with("<defunct>"))
        .filter_map(|line| {
            let line = line
                .strip_prefix(|c: char| c.is_ascii_alphabetic())
                .unwrap_or(line);
            let mut ids = line.split_whitespace().map(str::parse::<u32>);
            let mut id = || ids.next()?.ok();
            Some(Row {
                pid: id()?,
                parent: id()?,
                group: id()?,
                windows: id()?,
            })
        })
        .collect()
}

fn below_in(rows: &[Row], shell: u32) -> Option<Below> {
    let shell = rows.iter().find(|row| row.windows == shell)?;
    let (helpers, jobs): (Vec<Row>, Vec<Row>) = rows
        .iter()
        .filter(|row| row.parent == shell.pid)
        .partition(|row| row.group == shell.group);
    let ids = |rows: Vec<Row>| rows.into_iter().map(|row| row.windows).collect();
    Some(Below {
        jobs: ids(jobs),
        helpers: ids(helpers),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Laid out as Git for Windows prints it.
    const TABLE: &str = "\
      PID    PPID    PGID     WINPID   TTY         UID    STIME COMMAND
     2070       1    2070      42104  cons0     197609 15:21:46 /usr/bin/bash
     2071       1    2071      33160  cons1     197609 15:21:46 /usr/bin/bash
S    2131    2071    2131      51796  cons1     197609 15:21:50 /usr/bin/sleep
     2132    2070    2070      38172  cons0     197609 15:21:50 /usr/bin/bash
     2133    2071    2133      13308  cons1     197609 15:21:50 /usr/bin/bash
     2141    2133    2133      54896  cons1     197609 15:21:51 /usr/bin/sleep
     2142    2071    2142      54897  cons1     197609 15:21:51 <defunct>
";

    #[test]
    fn a_shells_jobs_are_told_from_what_draws_its_prompt_and_from_another_shells() {
        let rows = rows(TABLE);

        assert_eq!(rows.len(), 6);
        assert_eq!(
            below_in(&rows, 33160),
            Some(Below {
                jobs: vec![51796, 13308],
                helpers: Vec::new()
            })
        );
        assert_eq!(
            below_in(&rows, 42104),
            Some(Below {
                jobs: Vec::new(),
                helpers: vec![38172]
            })
        );
    }

    #[test]
    fn a_shell_ps_does_not_list_is_not_taken_for_idle() {
        assert_eq!(below_in(&rows(TABLE), 7), None);
        assert_eq!(below_in(&rows("ps: unknown option -- l"), 33160), None);
        assert_eq!(below(Path::new(r"C:\no\such\bin\bash.exe"), 33160), None);
    }
}
