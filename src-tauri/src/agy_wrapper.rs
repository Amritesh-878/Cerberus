//! `agy` typed in a shell tab: the real `agy` with Cerberus's status line, so the tab knows its chat.

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use crate::agy::Settings;
use crate::sessions::is_session_id;
use crate::wrapper::{self, ARGS_VAR, PIPE_VAR, TAB_VAR};

/// The settings file the tab's `agy` is started with, set on the shell by the app.
pub const SETTINGS_VAR: &str = "CERBERUS_AGY_SETTINGS";
/// Tells the app an `agy` is starting in the tab: `[STARTED, tab, "<pid> <continued: 0 or 1> <folder>"]`.
pub const STARTED: &str = "wrapper-agy-started";
/// Says a chat is about to be resumed, so a tab that has it open is shown instead: `[RESUME_HERE, tab, "<pid> <id>"]`.
pub const RESUME_HERE: &str = "wrapper-agy-resume-here";
/// Says an `agy` runs in the tab that was too slow to be followed: `[SLOW, tab, ""]`.
pub const SLOW: &str = "wrapper-agy-slow";

const SUBCOMMANDS: [&str; 19] = [
    "acp",
    "agent",
    "agents",
    "agentview",
    "changelog",
    "conversations",
    "help",
    "install",
    "login",
    "logout",
    "mcp",
    "mic-serve",
    "models",
    "plugin",
    "plugins",
    "remote-control",
    "server",
    "update",
    "usage",
];

/// Print mode, other front ends and settings of the user's own: none of these is a chat the tab can follow.
const PLAIN_FLAGS: [&str; 10] = [
    "p",
    "print",
    "prompt",
    "h",
    "help",
    "v",
    "version",
    "hub",
    "remote-agent",
    "settings",
];

/// Flags whose next argument is their value, so it is not taken for a subcommand.
const VALUE_FLAGS: [&str; 18] = [
    "add-dir",
    "agent",
    "conversation",
    "effort",
    "hub-port",
    "i",
    "input-format",
    "json-schema",
    "log-file",
    "mode",
    "model",
    "output-format",
    "print-timeout",
    "project",
    "prompt-interactive",
    "r",
    "resume",
    "settings",
];

const CONTINUE_FLAGS: [&str; 2] = ["c", "continue"];
const RESUME_FLAGS: [&str; 3] = ["conversation", "r", "resume"];

/// What the typed arguments start.
#[derive(Debug, PartialEq, Eq)]
enum Typed {
    /// A subcommand, print mode or anything else that is not a chat in this terminal.
    Plain,
    Chat {
        resume: Option<String>,
        /// Asks for the folder's newest chat.
        continues: bool,
    },
}

fn typed(args: &[OsString]) -> Typed {
    let mut resume = None;
    let mut continues = false;
    let mut args = args.iter().map(|a| a.to_string_lossy());
    while let Some(arg) = args.next() {
        let Some(flag) = arg.strip_prefix("--").or_else(|| arg.strip_prefix('-')) else {
            if SUBCOMMANDS.contains(&arg.as_ref()) {
                return Typed::Plain;
            }
            continue;
        };
        let (name, given) = match flag.split_once('=') {
            Some((name, value)) => (name, Some(value.to_owned())),
            None => (flag, None),
        };
        if PLAIN_FLAGS.contains(&name) {
            return Typed::Plain;
        }
        continues |= CONTINUE_FLAGS.contains(&name);
        if !VALUE_FLAGS.contains(&name) {
            continue;
        }
        let value = given.or_else(|| args.next().map(|v| v.into_owned()));
        if RESUME_FLAGS.contains(&name) {
            resume = value.filter(|id| is_session_id(id));
        }
    }
    Typed::Chat { resume, continues }
}

/// Runs as `agy`: never sends input, only adds the tab's status line.
pub fn run() -> ExitCode {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    let first = wrapper::real(|finder| finder.find("agy").or_else(|| finder.agy()));
    let Some(real) = first else {
        eprintln!("agy: Antigravity CLI is not installed, or not on PATH");
        return ExitCode::from(127);
    };
    // Another program may be called `agy`, and it gets none of this.
    let is_antigravity = wrapper::real(|finder| finder.agy()).as_ref() == Some(&real);
    let mut command = Command::new(&real);
    if is_antigravity
        && let Typed::Chat { resume, continues } = typed(&args)
        && let Some(link) = Link::from_env()
        && takes_settings(&real, &link)
    {
        let pid = std::process::id();
        if let Some(id) = resume
            && let Some((0, said)) = link.ask(RESUME_HERE, &format!("{pid} {id}"))
        {
            println!("{said}");
            return ExitCode::SUCCESS;
        }
        let cwd = env::current_dir().unwrap_or_default();
        // An app that did not answer follows nothing, so the user's own status line may stay.
        if let Some((0, _)) = link.ask(
            STARTED,
            &format!("{pid} {} {}", u8::from(continues), cwd.display()),
        ) {
            command.arg("--settings").arg(&link.settings);
        }
    }
    plain_children(&mut command);
    command.args(&args);
    wrapper::start(command, "agy", "Antigravity CLI")
}

/// An `agy` or `claude` that this one starts is not the tab's chat, so it runs plain. Nor does this one speak for a
/// Claude chat of the tab: it has no account, and reports only through its status line.
fn plain_children(command: &mut Command) {
    for name in [ARGS_VAR, TAB_VAR].into_iter().chain(wrapper::SPEAKS) {
        command.env_remove(name);
    }
}

/// One too old for the settings, or too slow to say, runs as typed, and the tab stays a shell.
fn takes_settings(real: &Path, link: &Link) -> bool {
    match crate::agy::settings(real) {
        Settings::Taken => true,
        Settings::TooOld => false,
        Settings::NoAnswer => {
            let _ = link.ask(SLOW, "");
            false
        }
    }
}

/// What the app set on the shell; absent outside a Cerberus shell tab, where the wrapper is plain `agy`.
struct Link {
    tab: String,
    pipe: String,
    settings: PathBuf,
}

impl Link {
    fn from_env() -> Option<Self> {
        Some(Self {
            tab: env::var(TAB_VAR).ok()?,
            pipe: env::var(PIPE_VAR).ok()?,
            settings: env::var_os(SETTINGS_VAR).map(PathBuf::from)?,
        })
    }

    fn ask(&self, request: &str, value: &str) -> Option<(i32, String)> {
        let args = [request.to_owned(), self.tab.clone(), value.to_owned()];
        crate::open::pipe::ask(&self.pipe, &args).ok().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0b5f4a2e-8c1d-4e7a-9f3b-2a6c8d0e1f42";

    fn chat(resume: Option<String>, continues: bool) -> Typed {
        Typed::Chat { resume, continues }
    }

    fn of(list: &[&str]) -> Typed {
        typed(&list.iter().map(OsString::from).collect::<Vec<_>>())
    }

    #[test]
    fn it_gets_nothing_that_speaks_for_the_tabs_claude() {
        let mut command = Command::new("agy");

        plain_children(&mut command);

        let taken: Vec<_> = command
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .map(|(name, _)| name.to_string_lossy().into_owned())
            .collect();
        for name in [
            "CERBERUS_BRIDGE",
            "CERBERUS_BRIDGE_TOKEN",
            "CERBERUS_MESSAGES",
        ] {
            assert!(taken.iter().any(|n| n == name), "{name}: {taken:?}");
        }
        assert!(
            !taken.iter().any(|n| n.contains("LIVE")),
            "its status line reports through this"
        );
    }

    #[test]
    fn subcommands_print_mode_and_own_settings_run_plain() {
        for args in [
            &["mcp", "list"][..],
            &["--add-dir", "/x", "plugin", "list"],
            &["-p", "hello"],
            &["--model", "x", "--print", "hello"],
            &["--print=hello"],
            &["--version"],
            &["--settings", "mine.json"],
            &["--hub"],
        ] {
            assert_eq!(of(args), Typed::Plain, "{args:?}");
        }
    }

    #[test]
    fn a_chat_is_told_from_a_subcommand_named_as_a_flags_value() {
        let new = chat(None, false);

        assert_eq!(of(&[]), new);
        assert_eq!(of(&["--project", "server"]), new);
        assert_eq!(of(&["-i", "help"]), new);
        assert_eq!(of(&["--continue"]), chat(None, true));
        assert_eq!(of(&["-c", "--model", "x"]), chat(None, true));
        assert_eq!(of(&["--dangerously-skip-permissions"]), new);
    }

    #[test]
    fn the_chat_to_resume_is_read_in_every_form() {
        let one = format!("--conversation={ID}");
        for args in [
            &["--conversation", ID][..],
            &["-r", ID],
            &["--resume", ID],
            &[&one],
        ] {
            let resume = Some(ID.to_owned());
            assert_eq!(of(args), chat(resume, false), "{args:?}");
        }
        assert_eq!(of(&["-r", "../x"]), chat(None, false));
    }
}
