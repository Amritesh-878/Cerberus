//! The saved services (`services.json` beside the profiles), read and written whole.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub type ServiceId = u32;

pub const MOST_NAME: usize = 80;
const MOST_COMMAND: usize = 8 * 1024;

/// A command may carry a token, so it never prints in a debug line, a panic or an error.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Command(String);

impl Command {
    pub fn new(text: &str) -> Result<Self, StoreError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(StoreError::NoCommand);
        }
        if text.len() > MOST_COMMAND || text.contains(['\0', '\n', '\r']) {
            return Err(StoreError::BadCommand);
        }
        Ok(Self(text.to_owned()))
    }

    pub fn text(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<command>")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Service {
    pub id: ServiceId,
    pub name: String,
    pub command: Command,
    /// `None` runs in the home folder.
    #[serde(default)]
    pub folder: Option<PathBuf>,
    /// A shell program id, as tabs save it; `None` follows the Shell setting.
    #[serde(default)]
    pub shell: Option<String>,
    #[serde(default)]
    pub start_with_app: bool,
    #[serde(default = "on")]
    pub restart: bool,
    /// Its row in the sidebar is one line, without its address.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub small: bool,
}

fn on() -> bool {
    true
}

/// What the form sends to add or change one, and what the popup for a chat's request shows.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub name: String,
    pub command: String,
    pub folder: Option<PathBuf>,
    pub shell: Option<String>,
    pub start_with_app: bool,
    pub restart: bool,
}

impl fmt::Debug for Draft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Draft")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("a service needs a name")]
    NoName,
    #[error("a service's name is at most {MOST_NAME} characters")]
    LongName,
    #[error("another service is named {0}")]
    Taken(String),
    #[error("a service needs a command")]
    NoCommand,
    // Says what is wrong without echoing the command, which may hold a token.
    #[error("the command must be one line of at most {MOST_COMMAND} bytes")]
    BadCommand,
    #[error("that folder does not exist")]
    NoFolder,
    #[error("no such service")]
    Gone,
    #[error("services not saved: {0}")]
    Io(#[from] io::Error),
}

impl Serialize for StoreError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    #[serde(default)]
    pub services: Vec<Service>,
    /// The sidebar section is folded.
    #[serde(default)]
    pub folded: bool,
    #[serde(default)]
    pub next_id: ServiceId,
}

impl Saved {
    /// Puts a service in front of another one, or at the end.
    pub fn put_before(
        &mut self,
        id: ServiceId,
        before: Option<ServiceId>,
    ) -> Result<(), StoreError> {
        let at = |services: &[Service], id| services.iter().position(|s| s.id == id);
        let from = at(&self.services, id).ok_or(StoreError::Gone)?;
        // In front of itself is where it is.
        if before == Some(id) {
            return Ok(());
        }
        let service = self.services.remove(from);
        // One that was removed meanwhile leaves the end.
        let to = before
            .and_then(|before| at(&self.services, before))
            .unwrap_or(self.services.len());
        self.services.insert(to, service);
        Ok(())
    }

    /// Checks a draft against the others; `editing` is the service being changed, if any.
    pub fn checked(
        &self,
        draft: &Draft,
        editing: Option<ServiceId>,
    ) -> Result<Service, StoreError> {
        let name = draft.name.trim();
        if name.is_empty() {
            return Err(StoreError::NoName);
        }
        if name.chars().count() > MOST_NAME {
            return Err(StoreError::LongName);
        }
        if self
            .services
            .iter()
            .any(|s| Some(s.id) != editing && s.name.eq_ignore_ascii_case(name))
        {
            return Err(StoreError::Taken(name.to_owned()));
        }
        let folder = draft.folder.clone().filter(|f| !f.as_os_str().is_empty());
        if folder.as_deref().is_some_and(|f| !f.is_dir()) {
            return Err(StoreError::NoFolder);
        }
        Ok(Service {
            id: editing.unwrap_or(self.next_id),
            name: name.to_owned(),
            command: Command::new(&draft.command)?,
            folder,
            shell: draft.shell.clone().filter(|s| !s.is_empty()),
            start_with_app: draft.start_with_app,
            restart: draft.restart,
            small: editing
                .and_then(|id| self.services.iter().find(|s| s.id == id))
                .is_some_and(|s| s.small),
        })
    }
}

pub struct Store {
    path: PathBuf,
    /// Set when the file could not be read at all, so no save replaces what may still be fine.
    held: AtomicBool,
    /// Set when the file held something that did not read, so what is here may not be every service.
    lacks: AtomicBool,
}

impl Store {
    pub fn new(dir: &Path) -> Self {
        Self {
            path: dir.join("services.json"),
            held: AtomicBool::new(false),
            lacks: AtomicBool::new(false),
        }
    }

    /// A missing file is no services; an entry that doesn't read is skipped, the rest kept.
    /// Whatever is dropped stays in `services.json.bad`, since the next save rewrites the file.
    pub fn load(&self) -> Saved {
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Saved::default(),
            Err(e) => {
                eprintln!("services: could not read the saved list: {}", e.kind());
                self.held.store(true, Ordering::Release);
                self.lacks.store(true, Ordering::Release);
                return Saved::default();
            }
        };
        let Ok(Value::Object(mut file)) = serde_json::from_slice::<Value>(&bytes) else {
            eprintln!("services: the saved list is not readable, so it starts empty");
            self.keep_aside(&bytes);
            return Saved::default();
        };
        let entries = match file.remove("services") {
            Some(Value::Array(entries)) => entries,
            None => Vec::new(),
            Some(_) => {
                eprintln!("services: what the saved list holds is no list, so it starts empty");
                self.keep_aside(&bytes);
                Vec::new()
            }
        };
        let mut saved: Saved = serde_json::from_value(Value::Object(file)).unwrap_or_default();
        let mut skipped = 0;
        for entry in entries {
            match serde_json::from_value::<Service>(entry) {
                Ok(service)
                    if !saved.services.iter().any(|s| s.id == service.id)
                        && Command::new(service.command.text()).is_ok() =>
                {
                    saved.services.push(service);
                }
                _ => skipped += 1,
            }
        }
        if skipped > 0 {
            eprintln!("services: skipped {skipped} saved entries that did not read");
            self.keep_aside(&bytes);
        }
        let past_ids = saved.services.iter().map(|s| s.id + 1).max().unwrap_or(0);
        saved.next_id = saved.next_id.max(past_ids);
        saved
    }

    /// Whether every service the file held was read.
    pub fn read_all(&self) -> bool {
        !self.lacks.load(Ordering::Acquire)
    }

    fn keep_aside(&self, bytes: &[u8]) {
        self.lacks.store(true, Ordering::Release);
        if let Err(e) = fs::write(self.path.with_extension("json.bad"), bytes) {
            eprintln!(
                "services: could not keep the unreadable list aside: {}",
                e.kind()
            );
            self.held.store(true, Ordering::Release);
        }
    }

    // A crash mid-write leaves only the temp file broken; the rename swaps the whole file at once.
    pub fn save(&self, saved: &Saved) -> io::Result<()> {
        if self.held.load(Ordering::Acquire) {
            return Err(io::Error::other(
                "services.json could not be read at start, so it is left as it is",
            ));
        }
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let bytes = serde_json::to_vec_pretty(saved).map_err(io::Error::other)?;
        let temp = self
            .path
            .with_extension(format!("json.{}.tmp", std::process::id()));
        let mut file = File::create(&temp)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::testdir::TestDir;

    const SECRET: &str = "cloudflared tunnel --token FAKE-SECRET-token-0000";

    fn draft(name: &str, command: &str) -> Draft {
        Draft {
            name: name.into(),
            command: command.into(),
            folder: None,
            shell: None,
            start_with_app: true,
            restart: true,
        }
    }

    #[test]
    fn the_list_survives_a_round_trip() {
        let dir = TestDir::new();
        let store = Store::new(dir.path());
        let mut saved = Saved::default();
        let service = saved.checked(&draft(" tunnel ", SECRET), None).unwrap();
        saved.services.push(service);
        saved.next_id = 1;
        saved.folded = true;

        store.save(&saved).unwrap();

        assert_eq!(store.load(), saved);
        assert_eq!(store.load().services[0].name, "tunnel");
    }

    #[test]
    fn bad_entries_are_skipped_and_the_rest_kept() {
        let dir = TestDir::new();
        fs::write(
            dir.path().join("services.json"),
            r#"{"folded": true, "nextId": 2, "services": [
                {"id": 0, "name": "ok", "command": "npm run dev"},
                {"id": 1, "name": "no command"},
                {"id": 0, "name": "same id", "command": "x"},
                {"id": 5, "name": "two lines", "command": "a\nb"},
                "not even an object",
                {"id": 7, "name": "later", "command": "uvicorn app:app", "startWithApp": true}
            ]}"#,
        )
        .unwrap();

        let saved = Store::new(dir.path()).load();

        let names: Vec<_> = saved.services.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["ok", "later"]);
        assert!(saved.folded);
        assert_eq!(saved.next_id, 8, "never reuses a saved id");
        assert!(saved.services[0].restart, "restart is on unless saved off");
    }

    #[test]
    fn what_did_not_read_is_kept_aside_before_a_save_replaces_it() {
        let dir = TestDir::new();
        let broken = r#"{"services": [{"id": 0, "name": "ok", "command": "x"}, {"id": 1}]}"#;
        fs::write(dir.path().join("services.json"), broken).unwrap();
        let store = Store::new(dir.path());

        let saved = store.load();
        store.save(&saved).unwrap();

        let aside = fs::read_to_string(dir.path().join("services.json.bad")).unwrap();
        assert_eq!(aside, broken);
        assert_eq!(store.load().services.len(), 1);
    }

    #[test]
    fn a_file_that_could_not_be_read_is_never_overwritten() {
        let dir = TestDir::new();
        // A folder where the file should be fails the read, as a locked file would.
        fs::create_dir_all(dir.path().join("services.json")).unwrap();
        let store = Store::new(dir.path());

        assert_eq!(store.load(), Saved::default());

        assert!(store.save(&Saved::default()).is_err());
        assert!(dir.path().join("services.json").is_dir());
    }

    #[test]
    fn services_that_are_no_list_are_not_read_whole() {
        for (file, whole) in [
            (r#"{"folded":true}"#, true),
            (r#"{"services":[]}"#, true),
            (r#"{"services":{"id":1,"name":"web","command":"x"}}"#, false),
            (r#"{"services":null}"#, false),
        ] {
            let dir = TestDir::new();
            fs::write(dir.path().join("services.json"), file).unwrap();
            let store = Store::new(dir.path());

            assert_eq!(store.load().services.len(), 0);

            assert_eq!(store.read_all(), whole, "{file}");
            let aside = fs::read_to_string(dir.path().join("services.json.bad"));
            assert_eq!(aside.ok().as_deref(), (!whole).then_some(file));
        }
    }

    #[test]
    fn a_broken_or_missing_file_is_an_empty_list() {
        let dir = TestDir::new();
        assert_eq!(Store::new(dir.path()).load(), Saved::default());
        fs::write(dir.path().join("services.json"), "{ nope").unwrap();
        assert_eq!(Store::new(dir.path()).load(), Saved::default());
    }

    #[test]
    fn the_command_is_in_no_debug_line_or_error() {
        let saved = Saved::default();
        let service = saved.checked(&draft("t", SECRET), None).unwrap();
        let bad = saved
            .checked(&draft("t", &format!("{SECRET}\nrm")), None)
            .unwrap_err();
        let long = saved
            .checked(&draft("t", &SECRET.repeat(1000)), None)
            .unwrap_err();

        for text in [
            format!("{service:?}"),
            format!("{:?}", draft("t", SECRET)),
            bad.to_string(),
            format!("{bad:?}"),
            long.to_string(),
        ] {
            assert!(!text.contains("FAKE-SECRET"), "{text}");
        }
        assert_eq!(service.command.text(), SECRET);
    }

    #[test]
    fn a_draft_needs_a_free_name_a_command_and_a_real_folder() {
        let mut saved = Saved::default();
        saved
            .services
            .push(saved.checked(&draft("web", "npm run dev"), None).unwrap());

        assert!(matches!(
            saved.checked(&draft("  ", "x"), None),
            Err(StoreError::NoName)
        ));
        assert!(matches!(
            saved.checked(&draft("WEB", "x"), None),
            Err(StoreError::Taken(_))
        ));
        assert!(
            saved.checked(&draft("web", "npm start"), Some(0)).is_ok(),
            "its own name is fine"
        );
        assert!(matches!(
            saved.checked(&draft("api", " "), None),
            Err(StoreError::NoCommand)
        ));
        let mut elsewhere = draft("api", "x");
        elsewhere.folder = Some(PathBuf::from("/no/such/folder/here"));
        assert!(matches!(
            saved.checked(&elsewhere, None),
            Err(StoreError::NoFolder)
        ));
    }
}
