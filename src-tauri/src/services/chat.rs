//! Services as a tab's chat uses them: numbers and words in, plain sentences out, never a command.

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::checklist::list::Raw;
use crate::saved::TabId;
use crate::services::folders::{Reach, TabFolders, real};
use crate::services::store::{Draft, MOST_NAME, ServiceId, StoreError};
use crate::services::{Begun, Cause, Phase, ServiceView, Services, Settled, lines, mask};

/// How long a start is watched for an address, from the moment the run began.
pub const START_WAIT: Duration = Duration::from_secs(30);
pub const MOST_LINES: u32 = 200;
const DEFAULT_LINES: u32 = 40;
/// What a failed start is told with.
const LAST_LINES: usize = 20;
/// An echo can begin on a line that is cut, so a few more are searched than shown.
const SEARCHED_MORE: usize = 100;
/// More spaces than this in a row could push the rest of a command out of sight.
const MOST_SPACES: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Start,
    Stop,
    Restart,
}

/// What a chat did to a service, for its row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Did {
    Started,
    Stopped,
    Restarted,
}

/// What `add_service` was called with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wanted {
    pub name: String,
    pub command: Raw,
    #[serde(default)]
    pub folder: Option<String>,
}

/// An approved service, already starting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Added {
    pub id: ServiceId,
    pub begun: Begun,
    /// What the user changed in the popup, in words.
    pub changed: Vec<&'static str>,
}

/// The answer to a chat, and whether it reads as an error.
pub type Told = (String, bool);

impl Services {
    fn reach(&self, tab: &TabFolders) -> Reach {
        Reach::new(tab, &self.inner.home)
    }

    /// The tab's own services, and how many others there are. Looked up on disk, so with no lock held.
    fn seen(&self, reach: &Reach) -> (Vec<Look>, usize) {
        let (seen, others): (Vec<_>, Vec<_>) = self
            .looks()
            .into_iter()
            .partition(|l| reach.sees(l.view.folder.as_deref()));
        (seen, others.len())
    }

    /// Every service as it is at one moment, with its command's secrets hidden.
    fn looks(&self) -> Vec<Look> {
        let state = self.inner.state();
        let look = |mut view: ServiceView| {
            let run = state.runs.get(&view.id)?;
            view.url = view.url.map(|url| run.hidden(&url));
            view.problem = view.problem.map(|problem| run.hidden(&problem));
            // Of the last run only; one that Stop ended has no exit of its own.
            let exit = run.exit.filter(|(ended, _)| *ended == run.generation);
            Some(Look {
                view,
                exit: exit.map(|(_, code)| code),
            })
        };
        let views = self.inner.view_of(&state).services;
        views.into_iter().filter_map(look).collect()
    }

    pub fn read_by_chat(&self, tab: &TabFolders, id: Option<ServiceId>, most: Option<u32>) -> Told {
        let (seen, others) = self.seen(&self.reach(tab));
        if let Some(id) = id {
            let Some(look) = seen.iter().find(|l| l.view.id == id) else {
                return no_such(id);
            };
            let most = most.unwrap_or(DEFAULT_LINES).clamp(1, MOST_LINES);
            let most = usize::try_from(most).unwrap_or(LAST_LINES);
            let Some(last) = self.last_lines(id, look.view.folder.as_deref(), most) else {
                return moved();
            };
            let state = look.line();
            return if last.is_empty() {
                (format!("{state}\nIt has printed nothing."), false)
            } else {
                (format!("{state}\nThe last it printed:\n{last}"), false)
            };
        }
        let mut lines: Vec<String> = seen.iter().map(Look::line).collect();
        if lines.is_empty() {
            lines.push("This tab's project has no services.".to_owned());
        }
        match others {
            0 => {}
            1 => lines.push("1 other service belongs to another project.".to_owned()),
            n => lines.push(format!("{n} other services belong to other projects.")),
        }
        if let Some(shell) = self.inner.sink.shell(None) {
            lines.push(format!("A new service's command runs in {}.", shell.label));
        }
        (lines.join("\n"), false)
    }

    /// The end of what it printed, without its command; `None` once it runs in another folder.
    fn last_lines(&self, id: ServiceId, folder: Option<&Path>, most: usize) -> Option<String> {
        let (bytes, commands) = {
            let state = self.inner.state();
            let run = state.runs.get(&id).filter(|_| state.is_in(id, folder))?;
            (run.output.replay(), run.commands.clone())
        };
        let all = lines::plain(&bytes);
        let from = all.len().saturating_sub(most + SEARCHED_MORE);
        let shown = mask::hide(&all[from..], commands.iter().map(|c| c.text()));
        Some(shown[shown.len().saturating_sub(most)..].join("\n"))
    }

    pub fn control_by_chat(
        &self,
        (tab, folders): (TabId, &TabFolders),
        id: ServiceId,
        action: Action,
    ) -> Told {
        let (seen, _) = self.seen(&self.reach(folders));
        let Some(look) = seen.iter().find(|l| l.view.id == id) else {
            return no_such(id);
        };
        self.control_seen(tab, &look.view, action)
    }

    /// Acts on it only while it runs in the folder it was seen in, which is looked at under the same lock.
    pub(super) fn control_seen(&self, tab: TabId, seen: &ServiceView, action: Action) -> Told {
        let (id, name, folder) = (seen.id, &seen.name, seen.folder.as_deref());
        if action == Action::Stop {
            let Some(was_on) = self.inner.stop_in(id, folder) else {
                return moved();
            };
            self.inner.changed();
            if !was_on {
                return (format!("\"{name}\" was not running."), false);
            }
            self.inner.sink.by_chat(id, Did::Stopped, tab);
            return (format!("Stopped \"{name}\"."), false);
        }
        let again = action == Action::Restart;
        let Ok(begun) = self.begin(id, Cause::Chat { folder, again }) else {
            return no_such(id);
        };
        if begun.new {
            let did = if again { Did::Restarted } else { Did::Started };
            self.inner.sink.by_chat(id, did, tab);
        }
        self.outcome(seen, begun)
    }

    /// Waits for what came of a start and puts it in words.
    fn outcome(&self, seen: &ServiceView, begun: Begun) -> Told {
        let (id, name, folder) = (seen.id, &seen.name, seen.folder.as_deref());
        let already = if begun.new {
            ""
        } else {
            " It was already on, so nothing was started."
        };
        match self.settle(id, folder, begun, self.inner.start_wait) {
            Settled::Address(url) => (format!("\"{name}\" is running at {url}.{already}"), false),
            Settled::Quiet => (
                format!(
                    "\"{name}\" is running and has printed no address so far.{already} read_services with its number shows its output."
                ),
                false,
            ),
            Settled::Exited { code, again } => {
                let Some(last) = self.last_lines(id, folder, LAST_LINES) else {
                    return moved();
                };
                let next = if again {
                    " Cerberus is starting it again."
                } else {
                    ""
                };
                let ended = with_code(code);
                (
                    format!(
                        "\"{name}\" stopped by itself{ended}.{next} The last it printed:\n{last}"
                    ),
                    code != Some(0) || again,
                )
            }
            Settled::Failed(problem) => (format!("\"{name}\" did not start: {problem}"), true),
            Settled::Stopped => (
                format!("\"{name}\" was stopped before it had an address."),
                true,
            ),
            Settled::Moved => moved(),
            Settled::Closing => (
                "Cerberus is closing, and its services stop with it.".to_owned(),
                true,
            ),
        }
    }

    /// Checks what a chat wants to add, and fills in the popup; nothing is saved or run.
    pub fn proposed(&self, tab: &TabFolders, wanted: &Wanted) -> Result<Draft, String> {
        let command = wanted.command.0.trim();
        let texts = [
            Some(wanted.name.as_str()),
            Some(command),
            wanted.folder.as_deref(),
        ];
        for text in texts.into_iter().flatten() {
            if let Some(c) = text.chars().find(|&c| unseen(c)) {
                return Err(format!(
                    "it holds a character that can't be seen (U+{:04X}). The name, the command and the folder are one line each, of plain characters.",
                    u32::from(c)
                ));
            }
            if text.contains(&" ".repeat(MOST_SPACES)) {
                return Err(format!("it holds {MOST_SPACES} or more spaces in a row."));
            }
        }
        let reach = self.reach(tab);
        let folder = self.folder_for(&reach, wanted.folder.as_deref())?;
        let (seen, _) = self.seen(&reach);
        let name = wanted.name.trim();
        if let Some(there) = seen.iter().find(|l| l.view.name.eq_ignore_ascii_case(name)) {
            return Err(format!(
                "service {} already has that name. Start that one with control_service, or pick another name.",
                there.view.id
            ));
        }
        let mut draft = Draft {
            name: name.to_owned(),
            command: command.to_owned(),
            folder,
            shell: None,
            start_with_app: false,
            restart: true,
        };
        // A name another project's service has is made free here, so the chat learns nothing of that one.
        let mut next = 2;
        loop {
            let checked = self.inner.state().saved.checked(&draft, None);
            match checked {
                Ok(_) => return Ok(draft),
                Err(StoreError::Taken(_)) => {
                    let end = format!(" {next}");
                    let room = MOST_NAME - end.chars().count();
                    draft.name = name.chars().take(room).chain(end.chars()).collect();
                    next += 1;
                }
                Err(e) => return Err(format!("{e}.")),
            }
        }
    }

    fn folder_for(
        &self,
        reach: &Reach,
        wanted: Option<&str>,
    ) -> Result<Option<std::path::PathBuf>, String> {
        let own = reach.own().ok_or("this tab's folder is not there.")?;
        let folder = match wanted.map(str::trim).filter(|f| !f.is_empty()) {
            // One answer for a folder elsewhere and one that isn't there, so nothing is learnt about other folders.
            Some(wanted) => real(&own.join(Path::new(wanted)))
                .filter(|f| f.is_dir() && reach.holds(f))
                .ok_or(
                    "that folder is not one of this tab's. Leave folder out for the tab's own, or name one inside it, inside its project or inside a folder added to the tab.",
                )?,
            None => own.to_path_buf(),
        };
        Ok((!reach.is_home(&folder)).then_some(folder))
    }

    /// The user's click: saves and starts it. `asked` is what the popup first showed.
    pub fn add_for_chat(
        &self,
        tab: TabId,
        asked: &Draft,
        approved: &Draft,
    ) -> Result<Added, StoreError> {
        let id = self.add_one(approved)?;
        self.inner.changed();
        let begun = self.begin(id, Cause::Asked)?;
        self.inner.sink.by_chat(id, Did::Started, tab);
        let changed = [
            (asked.command.trim() != approved.command.trim(), "command"),
            (asked.folder != approved.folder, "folder"),
            (asked.shell != approved.shell, "shell"),
        ];
        Ok(Added {
            id,
            begun,
            changed: changed
                .into_iter()
                .filter_map(|(is, what)| is.then_some(what))
                .collect(),
        })
    }

    /// What the chat hears of an approved service, once its start came to something.
    pub fn added_for_chat(&self, tab: &TabFolders, asked: &Draft, added: &Added) -> Told {
        let id = added.id;
        let service = self.view().services.into_iter().find(|s| s.id == id);
        let Some(service) = service else {
            return (
                "The user approved it and has removed it since.".to_owned(),
                true,
            );
        };
        let mut said = format!("The user approved it: service {id}, \"{}\".", service.name);
        if service.name != asked.name.trim() {
            said.push_str(" The user picked that name.");
        }
        if !added.changed.is_empty() {
            said.push_str(&format!(
                " The user changed its {}.",
                added.changed.join(" and its ")
            ));
        }
        if !self.reach(tab).sees(service.folder.as_deref()) {
            said.push_str(" It runs in a folder outside this tab's, so you can't see or control it from here.");
            return (said, false);
        }
        let (outcome, error) = self.outcome(&service, added.begun);
        (format!("{said} {outcome}"), error)
    }
}

/// One service as a chat may be told of it.
struct Look {
    view: ServiceView,
    /// The exit code of a last run that ended by itself.
    exit: Option<Option<u32>>,
}

impl Look {
    fn line(&self) -> String {
        let service = &self.view;
        let state = match service.phase {
            Phase::Starting => "starting",
            Phase::Running => "running",
            Phase::Restarting => "restarting",
            Phase::Crashed => "crashed",
            Phase::Stopped => "stopped",
        };
        let mut line = format!("{} \"{}\": {state}", service.id, service.name);
        if let Some(url) = &service.url {
            line.push_str(&format!(", {url}"));
        }
        if let Some(problem) = &service.problem {
            line.push_str(&format!(". The last start failed: {problem}"));
        } else if let Some(code) = self.exit {
            line.push_str(&format!(". It stopped by itself{}", with_code(code)));
        }
        line
    }
}

fn moved() -> Told {
    (
        "The user has just changed that service's folder, so it may not be this tab's any more. read_services shows the ones that are.".to_owned(),
        true,
    )
}

fn no_such(id: ServiceId) -> Told {
    (
        format!("There is no service {id} for this tab. read_services shows the ones there are."),
        true,
    )
}

fn with_code(code: Option<u32>) -> String {
    code.map_or_else(String::new, |code| format!(" with exit code {code}"))
}

/// A character that shows nothing, passes for a plain space or turns the text around.
fn unseen(c: char) -> bool {
    c.is_control()
        || (c.is_whitespace() && c != ' ')
        || matches!(
            c,
            '\u{AD}'
                | '\u{34F}'
                | '\u{61C}'
                | '\u{115F}'
                | '\u{1160}'
                | '\u{17B4}'
                | '\u{17B5}'
                | '\u{180B}'..='\u{180F}'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{2800}'
                | '\u{3164}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FEFF}'
                | '\u{FFA0}'
                | '\u{FFF0}'..='\u{FFFB}'
                | '\u{1D173}'..='\u{1D17A}'
                | '\u{E0000}'..='\u{E0FFF}'
        )
}
