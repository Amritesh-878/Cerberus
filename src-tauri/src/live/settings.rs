//! The `--settings` file a tab's `claude` gets: a status line that runs his, and the app's hooks.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::live::helper::{HOOK, PASS};
use crate::live::notes;

// Claude Code refuses a `--settings` file over 2 MiB, so a larger file is not one it reads either.
const MOST_SETTINGS: u64 = 2 * 1024 * 1024;

/// The shell Claude Code runs status line commands in: Git Bash or `sh`, else PowerShell on Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shell {
    Posix,
    #[cfg_attr(
        not(any(windows, test)),
        expect(dead_code, reason = "only Windows runs status lines in PowerShell")
    )]
    PowerShell,
}

/// The user's own status line, as Claude Code would pick it without Cerberus.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TheirLine {
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub padding: Option<Value>,
    #[serde(default)]
    pub refresh_interval: Option<Value>,
    #[serde(default)]
    pub hide_vim_mode_indicator: Option<Value>,
}

// Only `statusLine` is read; every other key, `env` and hooks included, is skipped unkept.
#[derive(Deserialize)]
struct SettingsIn {
    #[serde(default, rename = "statusLine")]
    status_line: Option<Value>,
}

/// The files that could set his status line, highest precedence first.
pub fn their_files(cwd: &Path, config_dir: &Path) -> [PathBuf; 3] {
    let project = cwd.join(".claude");
    [
        project.join("settings.local.json"),
        project.join("settings.json"),
        account_file(config_dir),
    ]
}

/// The account's own settings, which are the user's alone.
pub fn account_file(config_dir: &Path) -> PathBuf {
    config_dir.join("settings.json")
}

/// The first of `files` that sets a status line; an unreadable file is skipped, as Claude Code would.
pub fn their_line(files: &[PathBuf]) -> Option<TheirLine> {
    files.iter().find_map(|file| {
        let size = fs::metadata(file).ok()?.len();
        if size > MOST_SETTINGS {
            return None;
        }
        let parsed: SettingsIn = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
        // A `statusLine` that is not an object sets nothing, so a lower file may still.
        serde_json::from_value(parsed.status_line?).ok()
    })
}

/// Cerberus's status line command, or `None` when adding one would break his.
pub fn command(helper: &Path, shell: Shell, theirs: Option<&str>) -> Option<String> {
    let theirs = theirs.map(str::trim).filter(|c| !c.is_empty());
    match (shell, theirs) {
        (Shell::Posix, None) => Some(format!("{} status", posix_quote(helper))),
        // The group keeps `&&`, `;` and a trailing comment in his command; the newline ends a comment.
        (Shell::Posix, Some(theirs)) => Some(format!(
            "{} status {PASS} | {{ {theirs}\n}}",
            posix_quote(helper)
        )),
        (Shell::PowerShell, None) => Some(format!("& {} status", powershell_quote(helper))),
        // A PowerShell pipe re-encodes text between programs, so his command would not get the same bytes.
        (Shell::PowerShell, Some(_)) => None,
    }
}

/// The hook command; hooks add to his rather than replace them, so it needs no wrapping.
pub fn hook_command(helper: &Path, shell: Shell) -> String {
    match shell {
        Shell::Posix => format!("{} {HOOK}", posix_quote(helper)),
        Shell::PowerShell => format!("& {} {HOOK}", powershell_quote(helper)),
    }
}

// The write tools only, so other tool calls start no process at all.
const WRITE_MATCHER: &str = "Write|Edit|MultiEdit|NotebookEdit";

fn hooks(command: &str) -> Value {
    // Async, so Claude Code never waits on the app; its output is ignored either way.
    let run = json!([{ "type": "command", "command": command, "async": true }]);
    json!({
        "PostToolUse": [{ "matcher": WRITE_MATCHER, "hooks": run }],
        "Stop": [{ "hooks": run }],
        "SubagentStart": [{ "hooks": run }],
        "SubagentStop": [{ "hooks": run }],
    })
}

pub(super) fn posix_quote(path: &Path) -> String {
    // Git Bash takes `C:/…`; backslashes would need escaping it does not do inside single quotes.
    let text = path.to_string_lossy().replace('\\', "/");
    format!("'{}'", text.replace('\'', r"'\''"))
}

pub(super) fn powershell_quote(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "''"))
}

/// What a tab gets with live cards off: only the hooks for its chat's notes.
pub fn notes_only(helper: &Path, shell: Shell) -> Value {
    let mut hooks = Map::new();
    notes::add(&mut hooks, helper, shell);
    json!({ "hooks": hooks })
}

/// The settings object: the hooks, and Cerberus's status line with his display keys when it has one.
pub fn settings(status: Option<&str>, hook: &str, theirs: Option<&TheirLine>) -> Value {
    let mut file = Map::new();
    file.insert("hooks".into(), hooks(hook));
    let Some(command) = status else {
        return Value::Object(file);
    };
    let mut line = Map::new();
    line.insert("type".into(), json!("command"));
    line.insert("command".into(), json!(command));
    if let Some(theirs) = theirs {
        for (key, value) in [
            ("padding", &theirs.padding),
            ("refreshInterval", &theirs.refresh_interval),
            ("hideVimModeIndicator", &theirs.hide_vim_mode_indicator),
        ] {
            if let Some(value) = value {
                line.insert(key.into(), value.clone());
            }
        }
    }
    file.insert("statusLine".into(), Value::Object(line));
    Value::Object(file)
}

pub fn write(path: &Path, settings: &Value) -> io::Result<()> {
    write_whole(path, &serde_json::to_vec_pretty(settings)?)
}

/// Writes a file that a program may be reading as it starts: all of it or none.
pub fn write_whole(path: &Path, text: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    // One file serves every tab, and rarely changes.
    if fs::read(path).is_ok_and(|now| now == text) {
        return Ok(());
    }
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    let whole = path.with_extension(format!("{}-{next}.tmp", std::process::id()));
    // Renamed into place, so a CLI starting now never reads part of it.
    let placed = fs::write(&whole, text).and_then(|()| replace(&whole, path));
    if placed.is_err() {
        let _ = fs::remove_file(&whole);
    }
    placed
}

/// Windows refuses to replace a file another program has open, which a reader holds for a moment only.
pub fn replace(from: &Path, to: &Path) -> io::Result<()> {
    for _ in 0..20 {
        match fs::rename(from, to) {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                thread::sleep(Duration::from_millis(10));
            }
            done => return done,
        }
    }
    fs::rename(from, to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::testdir::TestDir;

    #[test]
    fn the_highest_file_with_a_status_line_wins_and_nothing_else_is_read() {
        let dir = TestDir::new();
        let cwd = dir.path().join("work");
        let home = dir.path().join("home");
        fs::create_dir_all(cwd.join(".claude")).unwrap();
        fs::create_dir_all(&home).unwrap();
        fs::write(
            home.join("settings.json"),
            r#"{"statusLine":{"type":"command","command":"user-line"},
                "env":{"API_KEY":"FAKE-SECRET-sk-000"}}"#,
        )
        .unwrap();
        fs::write(
            cwd.join(".claude/settings.json"),
            r#"{"statusLine":{"type":"command","command":"project-line","padding":2,"refreshInterval":5}}"#,
        )
        .unwrap();
        // Broken, so Claude Code would skip it and so does this.
        fs::write(cwd.join(".claude/settings.local.json"), "{ nope").unwrap();

        let line = their_line(&their_files(&cwd, &home)).unwrap();

        assert_eq!(line.command.as_deref(), Some("project-line"));
        assert_eq!(line.padding, Some(json!(2)));
        assert_eq!(line.refresh_interval, Some(json!(5)));
        assert!(!format!("{line:?}").contains("FAKE-SECRET"));
    }

    #[test]
    fn a_settings_file_is_never_read_half_written() {
        let dir = TestDir::new();
        let file = dir.path().join("live").join("agy.json");
        let (old, new) = (
            json!({ "statusLine": "old" }),
            json!({ "statusLine": "new" }),
        );
        write(&file, &old).unwrap();
        // A CLI that opened the file just before it changes.
        let reader = fs::File::open(&file).unwrap();

        write(&file, &new).unwrap();

        assert_eq!(serde_json::from_reader::<_, Value>(reader).unwrap(), old);
        let now = fs::read(&file).unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&now).unwrap(), new);
        let left: Vec<_> = fs::read_dir(file.parent().unwrap()).unwrap().collect();
        assert_eq!(left.len(), 1, "{left:?}");
    }

    #[test]
    fn no_status_line_anywhere_is_none() {
        let dir = TestDir::new();
        fs::write(dir.path().join("settings.json"), r#"{"statusLine":"odd"}"#).unwrap();

        assert_eq!(their_line(&their_files(dir.path(), dir.path())), None);
    }

    #[test]
    fn with_no_line_of_his_the_helper_runs_alone() {
        let helper = Path::new(r"C:\Users\Jo O'Neil\AppData\Local\Cerberus\cerberus-live.exe");

        assert_eq!(
            command(helper, Shell::Posix, None).unwrap(),
            r"'C:/Users/Jo O'\''Neil/AppData/Local/Cerberus/cerberus-live.exe' status"
        );
        assert_eq!(
            command(helper, Shell::PowerShell, Some("  ")).unwrap(),
            r"& 'C:\Users\Jo O''Neil\AppData\Local\Cerberus\cerberus-live.exe' status"
        );
    }

    #[test]
    fn his_line_reads_what_the_helper_passes_on() {
        let helper = Path::new("/Applications/Cerberus.app/Contents/MacOS/cerberus-live");

        assert_eq!(
            command(
                helper,
                Shell::Posix,
                Some("jq -r .model.id && echo hi # mine")
            )
            .unwrap(),
            "'/Applications/Cerberus.app/Contents/MacOS/cerberus-live' status --pass \
             | { jq -r .model.id && echo hi # mine\n}"
        );
        assert_eq!(command(helper, Shell::PowerShell, Some("mine")), None);
    }

    #[test]
    fn the_hooks_run_the_helper_async_and_only_after_writes_among_tool_calls() {
        let helper = Path::new("/app/cerberus-live");
        let hook = hook_command(helper, Shell::Posix);

        let written = settings(None, &hook, None);

        assert_eq!(hook, "'/app/cerberus-live' hook");
        assert_eq!(
            hook_command(Path::new(r"C:\a b\cerberus-live.exe"), Shell::PowerShell),
            r"& 'C:\a b\cerberus-live.exe' hook"
        );
        assert!(written.get("statusLine").is_none());
        let hooks = &written["hooks"];
        assert_eq!(hooks["PostToolUse"][0]["matcher"], WRITE_MATCHER);
        for event in ["PostToolUse", "Stop", "SubagentStart", "SubagentStop"] {
            assert_eq!(hooks[event][0]["hooks"][0]["command"], hook, "{event}");
            assert_eq!(hooks[event][0]["hooks"][0]["async"], true, "{event}");
        }
        assert_eq!(hooks.as_object().unwrap().len(), 4);
    }

    #[test]
    fn his_display_keys_are_kept_and_the_file_holds_only_the_status_line() {
        let theirs = TheirLine {
            command: Some("mine".into()),
            padding: Some(json!(1)),
            refresh_interval: None,
            hide_vim_mode_indicator: Some(json!(true)),
        };

        let written = settings(Some("cmd"), "hook", Some(&theirs));

        assert_eq!(
            written["statusLine"],
            json!({"type": "command", "command": "cmd", "padding": 1,
                "hideVimModeIndicator": true})
        );
        assert_eq!(
            settings(Some("cmd"), "hook", None)["statusLine"],
            json!({"type": "command", "command": "cmd"})
        );
        assert_eq!(
            written.as_object().unwrap().len(),
            2,
            "hooks and the status line, nothing else"
        );
    }
}
