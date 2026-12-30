//! What an `agy` found on PATH is and can do, read from its help.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

/// Its help lists these; `--version` prints a bare number that proves nothing.
#[cfg(unix)]
const OWN_FLAGS: [&str; 2] = ["--conversation", "--dangerously-skip-permissions"];
const HELP_TIMEOUT: Duration = Duration::from_secs(3);
/// A first start can wait on a virus scan or a cold disk, so one that said nothing is asked once more for this long.
const SLOW_TIMEOUT: Duration = Duration::from_secs(12);

/// Answers by file, flag and modification time, since each check starts the program.
static SAID: Mutex<Option<Said>> = Mutex::new(None);
type Said = HashMap<(PathBuf, &'static str), (SystemTime, String)>;

/// A folder whose name says it holds Antigravity's `agy`.
pub fn names_it(dir: &Path) -> bool {
    let named = dir.to_string_lossy().to_lowercase();
    named.contains("antigravity") || named.contains("agy")
}

/// A link into a folder that names Antigravity, else a help text that lists its own flags.
#[cfg(unix)]
pub fn is_antigravity(agy: &Path) -> bool {
    let resolved = std::fs::canonicalize(agy).ok();
    if resolved
        .as_deref()
        .and_then(Path::parent)
        .is_some_and(names_it)
    {
        return true;
    }
    // A program that did not answer in time is asked again next time, not ruled out.
    help(agy, HELP_TIMEOUT).is_some_and(|help| OWN_FLAGS.iter().all(|flag| help.contains(flag)))
}

// The Windows installer's folder is known, so no other `agy` is taken there.
#[cfg(not(unix))]
pub fn is_antigravity(_agy: &Path) -> bool {
    false
}

/// Whether an `agy` can be started with Cerberus's status line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settings {
    Taken,
    /// It is from before `--settings` and would refuse to start with it.
    TooOld,
    /// It never said, which does not make it old.
    NoAnswer,
}

pub fn settings(agy: &Path) -> Settings {
    settings_within(agy, [HELP_TIMEOUT, SLOW_TIMEOUT])
}

fn settings_within(agy: &Path, waits: [Duration; 2]) -> Settings {
    match waits.into_iter().find_map(|wait| help(agy, wait)) {
        Some(help) if help.contains("--settings") => Settings::Taken,
        Some(_) => Settings::TooOld,
        None => Settings::NoAnswer,
    }
}

/// Before this, another folder could take the place of the tab's own as the one the chat works in.
const FOLDERS_KEEP_THEIR_PLACE: [u32; 3] = [1, 5, 32];

/// Whether it can be started with a folder of Cerberus's own beside the tab's.
pub fn takes_folder(agy: &Path) -> bool {
    said(agy, "--version", HELP_TIMEOUT)
        .and_then(|text| version(&text))
        .is_some_and(|version| version >= FOLDERS_KEEP_THEIR_PLACE)
}

/// `1.6.4` as numbers; anything else is unknown.
fn version(text: &str) -> Option<[u32; 3]> {
    let parts: Vec<u32> = text
        .trim()
        .split('.')
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    parts.try_into().ok()
}

/// Whether it has `conversations list`; one that did not answer counts as not.
pub fn lists_chats(agy: &Path) -> bool {
    lists_command(agy, "conversations")
}

/// Whether it has `agentview`, its own search of what was said; one that did not answer counts as not.
pub fn searches_chats(agy: &Path) -> bool {
    lists_command(agy, "agentview")
}

fn lists_command(agy: &Path, command: &str) -> bool {
    help(agy, HELP_TIMEOUT).is_some_and(|help| names_command(&help, command))
}

fn names_command(help: &str, command: &str) -> bool {
    help.lines()
        .any(|line| line.split_whitespace().next() == Some(command))
}

fn help(agy: &Path, wait: Duration) -> Option<String> {
    said(agy, "--help", wait)
}

/// What it says to `flag`, asked for once per version of the file; `None` when it did not answer.
fn said(agy: &Path, flag: &'static str, wait: Duration) -> Option<String> {
    let modified = agy.metadata().and_then(|m| m.modified()).ok()?;
    let mut known = SAID.lock().unwrap_or_else(PoisonError::into_inner);
    let known = known.get_or_insert_with(HashMap::new);
    if let Some((at, text)) = known.get(&(agy.to_path_buf(), flag))
        && *at == modified
    {
        return Some(text.clone());
    }
    let mut command = crate::user_env::command(agy);
    command.arg(flag);
    let ran = crate::run::run_joined(command, wait).ok()?;
    let text = String::from_utf8_lossy(&ran.stdout).into_owned();
    if text.trim().is_empty() {
        return None;
    }
    known.insert((agy.to_path_buf(), flag), (modified, text.clone()));
    Some(text)
}

#[cfg(test)]
mod version_tests {
    use super::*;

    #[test]
    fn a_command_is_known_by_its_own_line_and_not_by_a_word_about_it() {
        let help =
            "  --hub    Opens what agentview shows\n\nAvailable subcommands:\n  agent    List\n";

        assert!(!names_command(help, "agentview"));
        assert!(names_command(
            &format!("{help}  agentview       Open the CLI on the Agent View\n"),
            "agentview"
        ));
    }

    #[test]
    fn a_folder_is_given_from_the_version_that_keeps_the_tabs_own_first() {
        let takes = |text: &str| version(text).is_some_and(|v| v >= FOLDERS_KEEP_THEIR_PLACE);

        for new in ["1.5.32", "1.6.4\r\n", "2.0.0"] {
            assert!(takes(new), "{new}");
        }
        for old in ["1.5.31", "1.4.99", "", "agy 1.6.4", "1.6"] {
            assert!(!takes(old), "{old}");
        }
    }
}

#[cfg(test)]
mod slow_tests {
    use super::*;
    use crate::accounts::testdir::TestDir;

    /// A stand-in `agy` whose first `slow` runs hang and whose later ones print its help.
    fn slow_agy(dir: &Path, slow: usize) -> PathBuf {
        let ran = |n: usize| dir.join(format!("ran-{n}"));
        #[cfg(windows)]
        {
            let agy = dir.join("agy.cmd");
            let hangs: String = (0..slow)
                .map(|n| {
                    let ran = ran(n).display().to_string();
                    format!("if not exist \"{ran}\" (\r\n  echo x> \"{ran}\"\r\n  ping -n 30 127.0.0.1 >nul\r\n)\r\n")
                })
                .collect();
            std::fs::write(&agy, format!("@echo off\r\n{hangs}echo   --settings\r\n")).unwrap();
            agy
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let agy = dir.join("agy");
            let hangs: String = (0..slow)
                .map(|n| {
                    let ran = ran(n).display().to_string();
                    format!("[ -e '{ran}' ] || {{ : > '{ran}'; sleep 30; }}\n")
                })
                .collect();
            std::fs::write(&agy, format!("#!/bin/sh\n{hangs}echo '  --settings'\n")).unwrap();
            std::fs::set_permissions(&agy, std::fs::Permissions::from_mode(0o755)).unwrap();
            agy
        }
    }

    #[test]
    fn a_slow_agy_is_asked_once_more_and_never_called_too_old() {
        let waits = [Duration::from_secs(2), Duration::from_secs(10)];
        let once = TestDir::new();
        assert_eq!(
            settings_within(&slow_agy(once.path(), 1), waits),
            Settings::Taken
        );

        let never = TestDir::new();
        let agy = slow_agy(never.path(), 2);
        assert_eq!(settings_within(&agy, [waits[0]; 2]), Settings::NoAnswer);
        assert_eq!(
            settings_within(&agy, waits),
            Settings::Taken,
            "it is asked again at the next start"
        );
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;
    use crate::accounts::testdir::TestDir;

    fn script(path: &Path, body: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn a_link_into_an_antigravity_folder_is_antigravity() {
        let root = TestDir::new();
        let real = root.path().join("opt/antigravity/bin/agy");
        script(&real, "exit 0");
        let link = root.path().join("usr/bin/agy");
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        symlink(&real, &link).unwrap();

        assert!(is_antigravity(&link));
    }

    #[test]
    fn a_program_whose_help_lists_antigravitys_flags_is_antigravity() {
        let root = TestDir::new();
        let agy = root.path().join("usr/bin/agy");
        script(
            &agy,
            "printf 'Usage of agy:\\n  --continue\\n  --conversation\\n  --dangerously-skip-permissions\\n' >&2",
        );

        assert!(is_antigravity(&agy));
    }

    #[test]
    fn an_agy_from_before_the_settings_flag_is_known_by_its_help() {
        let root = TestDir::new();
        let (new, old) = (root.path().join("new/agy"), root.path().join("old/agy"));
        script(&new, "printf '  --conversation\\n  --settings\\n' >&2");
        script(&old, "printf '  --conversation\\n' >&2");
        let lists = root.path().join("lists/agy");
        script(
            &lists,
            "printf '  --conversation\\n  conversations   Manage\\n' >&2",
        );

        assert_eq!(settings(&new), Settings::Taken);
        assert!(!lists_chats(&new));
        assert!(lists_chats(&lists));
        assert_eq!(settings(&old), Settings::TooOld);
    }

    #[test]
    fn an_unrelated_agy_is_not() {
        let root = TestDir::new();
        let agy = root.path().join("usr/bin/agy");
        script(&agy, "echo 'usage: agy [-v] file'");

        assert!(!is_antigravity(&agy));
    }

    #[test]
    fn a_program_that_hangs_on_help_is_not_and_is_cut_off() {
        let root = TestDir::new();
        let agy = root.path().join("usr/bin/agy");
        script(&agy, "sleep 30");
        let started = std::time::Instant::now();

        assert!(!is_antigravity(&agy));
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}
