//! Antigravity's plugins and MCP servers for the panel, asked of `agy` itself: names and whether each is on, nothing else.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::blocking::blocking;
use crate::live::event::short_name;
use crate::programs::Finder;

const TIMEOUT: Duration = Duration::from_secs(10);
const MOST_NAME: usize = 80;
const MOST_ROWS: usize = 200;

#[derive(Debug, thiserror::Error)]
pub enum AgyError {
    #[error("Antigravity CLI is not installed")]
    Missing,
    #[error("the tab's folder does not exist")]
    NoFolder,
    // Never its output, which can hold a server's command or URL.
    #[error("Antigravity CLI could not list them")]
    Failed,
}

impl Serialize for AgyError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Plugin {
    name: String,
    enabled: bool,
    /// The names of the skills it brings.
    skills: Vec<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Server {
    name: String,
    enabled: bool,
}

// Only these names are read; the version, source and path are skipped.
#[derive(Deserialize)]
struct PluginIn {
    name: String,
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    skills: Vec<String>,
}

fn plugins(json: &[u8]) -> Option<Vec<Plugin>> {
    // 1.6.3 prints `[]` when there are none; its plain list says this, and another version may print nothing.
    let none = json.trim_ascii();
    if none.is_empty() || none.starts_with(b"No plugins") {
        return Some(Vec::new());
    }
    let name = |n: String| short_name(&n, MOST_NAME);
    let read: Vec<PluginIn> = serde_json::from_slice(json).ok()?;
    Some(
        read.into_iter()
            .take(MOST_ROWS)
            .filter_map(|p| {
                Some(Plugin {
                    name: name(p.name)?,
                    enabled: p.enabled,
                    skills: p.skills.into_iter().filter_map(name).collect(),
                })
            })
            .collect(),
    )
}

/// The table's name and status columns, found by its header, or `None` for one that can't be read; the command or URL column is never looked at.
fn servers(table: &str) -> Option<Vec<Server>> {
    let mut lines = table.lines();
    let columns = lines.by_ref().find_map(|line| {
        let at = |title: &str| line.find(title);
        (at("NAME") == Some(0)).then_some(())?;
        Some((at("TYPE")?, at("STATUS")?, at("COMMAND")?))
            .filter(|(kind, status, command)| kind < status && status < command)
    });
    let Some((kind, status, command)) = columns else {
        return table.starts_with("No MCP servers").then(Vec::new);
    };
    let rows: Vec<&str> = lines
        .filter(|line| !line.trim().is_empty())
        .take(MOST_ROWS)
        .collect();
    let read: Vec<Server> = rows
        .iter()
        .filter_map(|line| {
            let cell = |from: usize, to: usize| -> String {
                line.chars().skip(from).take(to - from).collect()
            };
            // A row whose status is no status is not laid out as the header says, so its name could be anything.
            let enabled = match cell(status, command).trim() {
                "enabled" => true,
                "disabled" => false,
                _ => return None,
            };
            let name = short_name(&cell(0, kind), MOST_NAME)?;
            Some(Server { name, enabled })
        })
        .collect();
    // Rows with none readable is a new layout, not an empty list.
    (rows.is_empty() || !read.is_empty()).then_some(read)
}

fn ask(args: &[&str], folder: Option<&Path>) -> Result<Vec<u8>, AgyError> {
    let agy = Finder::from_env().agy().ok_or(AgyError::Missing)?;
    ask_this(&agy, args, folder)
}

/// Asks the `agy` already found, for a caller that has checked what it can do.
pub fn ask_this(agy: &Path, args: &[&str], folder: Option<&Path>) -> Result<Vec<u8>, AgyError> {
    ask_while(agy, args, folder, || true)
}

/// The same, ending `agy` as soon as its answer is no longer wanted.
pub fn ask_while(
    agy: &Path,
    args: &[&str],
    folder: Option<&Path>,
    wanted: impl Fn() -> bool,
) -> Result<Vec<u8>, AgyError> {
    let mut command = crate::user_env::command(agy);
    command.args(args);
    if let Some(folder) = folder {
        // Asked elsewhere, it could answer for another project.
        if !folder.is_absolute() || !folder.is_dir() {
            return Err(AgyError::NoFolder);
        }
        command.current_dir(folder);
    }
    let ran = crate::run::run_while(command, TIMEOUT, wanted).map_err(|_| AgyError::Failed)?;
    ran.success.then_some(ran.stdout).ok_or(AgyError::Failed)
}

#[tauri::command]
pub async fn panel_agy_plugins(folder: Option<PathBuf>) -> Result<Vec<Plugin>, AgyError> {
    blocking(move || {
        let json = ask(&["plugin", "list", "--json"], folder.as_deref())?;
        plugins(&json).ok_or(AgyError::Failed)
    })
    .await
}

#[tauri::command]
pub async fn panel_agy_servers(folder: Option<PathBuf>) -> Result<Vec<Server>, AgyError> {
    blocking(move || {
        let table = ask(&["mcp", "list"], folder.as_deref())?;
        servers(&String::from_utf8_lossy(&table)).ok_or(AgyError::Failed)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    // Laid out as 1.6.3 prints it, with fake servers.
    const TABLE: &str = "\
NAME                        TYPE   STATUS    COMMAND/URL
fs                          stdio  enabled   node server.js --key FAKE-SECRET-arg
my api                      http   enabled   https://example.com/mcp?k=FAKE-SECRET-url
off                         stdio  disabled  node y.js
zed: odd - name (disabled)  stdio  enabled   node x.js
";

    fn server(name: &str, enabled: bool) -> Server {
        Server {
            name: name.to_owned(),
            enabled,
        }
    }

    #[test]
    fn servers_are_named_with_their_switch_and_never_their_command() {
        let found = servers(TABLE).unwrap();

        assert_eq!(
            found,
            [
                server("fs", true),
                server("my api", true),
                server("off", false),
                server("zed: odd - name (disabled)", true),
            ]
        );
        assert!(!format!("{found:?}").contains("FAKE-SECRET"));
    }

    #[test]
    fn a_table_laid_out_another_way_is_unreadable_and_not_empty() {
        assert_eq!(servers("No MCP servers configured.\n"), Some(Vec::new()));
        assert_eq!(servers("Servers: fs\n"), None);
        let renamed = TABLE
            .replace("enabled", "running")
            .replace("disabled", "stopped");
        assert_eq!(servers(&renamed), None);
        let moved = "NAME  COMMAND  TYPE  STATUS\nfs  node FAKE-SECRET  stdio  enabled\n";
        assert_eq!(servers(moved), None);
        let ragged = format!("{TABLE}second line of an argument FAKE-SECRET enabled\n");
        assert_eq!(servers(&ragged).unwrap().len(), 4);
    }

    #[test]
    fn a_folder_that_is_gone_is_not_answered_for_another() {
        let gone = std::env::temp_dir().join("cerberus-no-such-folder");
        // Without an `agy` installed, as on CI, that is said first.
        assert!(matches!(
            ask(&["mcp", "list"], Some(&gone)),
            Err(AgyError::NoFolder | AgyError::Missing)
        ));
    }

    #[test]
    fn plugins_keep_their_name_switch_and_skills() {
        let json = br#"[{"name":"notes","enabled":true,"version":"1","path":"C:\\FAKE-SECRET","skills":["draft","sum"]},
            {"name":"old\u0007","enabled":false}]"#;

        let found = plugins(json).unwrap();

        assert_eq!(
            found,
            [
                Plugin {
                    name: "notes".into(),
                    enabled: true,
                    skills: vec!["draft".into(), "sum".into()],
                },
                Plugin {
                    name: "old".into(),
                    enabled: false,
                    skills: Vec::new(),
                },
            ]
        );
        assert!(!format!("{found:?}").contains("FAKE-SECRET"));
    }

    #[test]
    fn no_plugins_is_an_empty_list_however_agy_says_so() {
        for said in ["[]\n", "No plugins installed.\n", "", "\r\n"] {
            assert_eq!(plugins(said.as_bytes()), Some(Vec::new()), "{said:?}");
        }
        assert_eq!(plugins(b"Plugins: notes"), None);
    }
}
