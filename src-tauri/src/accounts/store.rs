use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::accounts::{AccountId, AccountsError, Profiles};

const VERSION: u32 = 3;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Saving<'a> {
    version: u32,
    next_id: AccountId,
    #[serde(flatten)]
    profiles: &'a Profiles,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    next_id: AccountId,
    #[serde(flatten)]
    profiles: Profiles,
}

#[derive(Deserialize)]
struct Versioned {
    version: u32,
}

// Folder links can change without the file, so its folders are compared again at least this often.
const KEEP_FOR: Duration = Duration::from_secs(5);

/// The file as it was last read, so an unchanged file is not parsed again on every status line.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    modified: Option<SystemTime>,
    len: u64,
}

impl Stamp {
    fn of(meta: &fs::Metadata) -> Self {
        Self {
            modified: meta.modified().ok(),
            len: meta.len(),
        }
    }
}

#[derive(Default)]
struct Read {
    kept: Option<(Stamp, Instant, Profiles)>,
    /// Raised after each save, so a load that read the file before it never keeps what it read.
    saves: u64,
}

pub struct Store {
    path: PathBuf,
    writing: Mutex<()>,
    read: Mutex<Read>,
}

impl Store {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            writing: Mutex::new(()),
            read: Mutex::default(),
        }
    }

    fn read(&self) -> MutexGuard<'_, Read> {
        self.read.lock().unwrap_or_else(PoisonError::into_inner)
    }

    // Read on every status line through the live cards, so a stat replaces the parse while nothing changed.
    pub fn load(&self) -> Result<Profiles, AccountsError> {
        let stamp = match fs::metadata(&self.path) {
            Ok(meta) => Stamp::of(&meta),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Profiles::default()),
            Err(e) => return Err(e.into()),
        };
        let saves = {
            let read = self.read();
            if let Some((known, at, profiles)) = &read.kept
                && *known == stamp
                && stamp.modified.is_some()
                && at.elapsed() < KEEP_FOR
            {
                return Ok(profiles.clone());
            }
            read.saves
        };
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Profiles::default()),
            Err(e) => return Err(e.into()),
        };
        let profiles = parse(&bytes)?;
        // Stamped before the read, so a write in between is read again next time rather than missed.
        let mut read = self.read();
        if read.saves == saves {
            read.kept = Some((stamp, Instant::now(), profiles.clone()));
        }
        Ok(profiles)
    }

    pub fn update(
        &self,
        change: impl FnOnce(&mut Profiles) -> Result<(), AccountsError>,
    ) -> Result<Profiles, AccountsError> {
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let mut profiles = self.load()?;
        change(&mut profiles)?;
        profiles.revision += 1;
        self.save(&profiles)?;
        Ok(profiles)
    }

    /// Keeps the old file beside the new start, in case its accounts are worth recovering by hand.
    pub fn reset(&self) -> Result<Profiles, AccountsError> {
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        // Read again, since only a damaged file may be moved away; a newer version's or a busy one is still good.
        match self.load() {
            Err(AccountsError::Corrupt(_)) => {}
            other => return other,
        }
        let unused = (1..)
            .map(|n| match n {
                1 => self.path.with_extension("json.bad"),
                n => self.path.with_extension(format!("json.bad{n}")),
            })
            .find(|backup| !backup.exists());
        let Some(backup) = unused else {
            return Err(io::Error::other("no free backup name").into());
        };
        let moved = fs::rename(&self.path, backup);
        self.forget();
        match moved {
            Ok(()) => Ok(Profiles::default()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Profiles::default()),
            Err(e) => Err(e.into()),
        }
    }

    // A crash mid-write leaves only the temp file broken; the rename swaps the whole file at once.
    fn save(&self, profiles: &Profiles) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let saving = Saving {
            version: VERSION,
            next_id: profiles.next_id,
            profiles,
        };
        let bytes = serde_json::to_vec_pretty(&saving).map_err(io::Error::other)?;
        // Named per process, so two app instances never write into one temp file.
        let temp = self
            .path
            .with_extension(format!("json.{}.tmp", std::process::id()));
        let mut file = File::create(&temp)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        let renamed = fs::rename(&temp, &self.path);
        self.forget();
        renamed
    }

    fn forget(&self) {
        let mut read = self.read();
        read.kept = None;
        read.saves += 1;
    }
}

fn parse(bytes: &[u8]) -> Result<Profiles, AccountsError> {
    let corrupt = |e: serde_json::Error| AccountsError::Corrupt(e.to_string());
    let mut saved: Value = serde_json::from_slice(bytes).map_err(corrupt)?;
    let Versioned { version } = Versioned::deserialize(&saved).map_err(corrupt)?;
    match version {
        1 => {
            upgrade_from_v1(&mut saved);
            upgrade_from_v2(&mut saved);
        }
        2 => upgrade_from_v2(&mut saved),
        VERSION => {}
        other => return Err(AccountsError::UnknownVersion(other)),
    }
    let Saved {
        next_id,
        mut profiles,
    } = serde_json::from_value(saved).map_err(corrupt)?;
    profiles.next_id = next_id;
    profiles.forget_unknown_colors();
    profiles.fix_duplicates();
    profiles.validate().map_err(|e| match e {
        AccountsError::Corrupt(_) => e,
        other => AccountsError::Corrupt(other.to_string()),
    })?;
    Ok(profiles)
}

// Version 1 had a default program and folder picked in the walkthrough; they keep their values.
fn upgrade_from_v1(saved: &mut Value) {
    let Some(fields) = saved.as_object_mut() else {
        return;
    };
    for (old, new) in [
        ("defaultProgram", "lastProgram"),
        ("defaultCwd", "startFolder"),
    ] {
        if let Some(value) = fields.remove(old) {
            fields.insert(new.to_owned(), value);
        }
    }
}

// Version 2 remembered the last program opened; a shell there becomes the Shell button's choice.
fn upgrade_from_v2(saved: &mut Value) {
    let Some(fields) = saved.as_object_mut() else {
        return;
    };
    let last = fields.remove("lastProgram");
    if let Some(shell) = last.filter(|p| p != "claude" && !p.is_null()) {
        fields.insert("shell".to_owned(), shell);
    }
}

#[cfg(test)]
mod tests {
    use crate::accounts::Unread;
    use std::path::Path;

    use super::*;
    use crate::accounts::SetupStep;
    use crate::accounts::testdir::{TestDir, native};

    fn store_in(dir: &TestDir) -> Store {
        Store::new(dir.path().join("app").join("profiles.json"))
    }

    fn add(store: &Store, name: &str, dir: &str) -> Profiles {
        store
            .update(|p| p.add(name, native(dir)).map(drop))
            .unwrap()
    }

    #[test]
    fn a_missing_file_is_a_first_run() {
        let dir = TestDir::new();

        assert_eq!(store_in(&dir).load().unwrap(), Profiles::default());
    }

    #[test]
    fn profiles_survive_a_round_trip() {
        let dir = TestDir::new();
        let store = store_in(&dir);
        add(&store, "personal", r"C:\h\.claude");
        add(&store, "work", r"C:\h\.claude-work");
        let saved = store
            .update(|p| {
                p.set_default_account(1)?;
                p.shell = Some("git-bash".to_owned());
                p.set_start_folder(Some(native(r"C:\code")))
            })
            .unwrap();

        let loaded = store_in(&dir).load().unwrap();

        assert_eq!(loaded, saved);
        assert_eq!(loaded.next_id, 2);
        assert_eq!(loaded.shell.as_deref(), Some("git-bash"));
    }

    #[test]
    fn a_file_changed_by_hand_is_read_again_and_its_own_writes_show_at_once() {
        let dir = TestDir::new();
        let store = store_in(&dir);
        add(&store, "personal", r"C:\h\.claude");
        assert_eq!(store.load().unwrap().accounts.len(), 1);
        add(&store, "work", r"C:\h\.claude-work");
        assert_eq!(store.load().unwrap().accounts.len(), 2);

        let path = dir.path().join("app").join("profiles.json");
        let text = fs::read_to_string(&path).unwrap();
        fs::write(&path, text.replace("\"work\"", "\"hand edited\"")).unwrap();

        let names: Vec<String> = store
            .load()
            .unwrap()
            .accounts
            .into_iter()
            .map(|a| a.name)
            .collect();
        assert_eq!(names, ["personal", "hand edited"]);
    }

    #[test]
    fn a_kept_read_is_used_only_for_a_few_seconds_so_folder_links_are_checked_again() {
        let dir = TestDir::new();
        let store = store_in(&dir);
        add(&store, "personal", r"C:\h\.claude");
        store.load().unwrap();
        let marked = |store: &Store| {
            let mut read = store.read();
            let (_, _, profiles) = read.kept.as_mut().unwrap();
            profiles.accounts[0].name = "kept copy".to_owned();
        };

        marked(&store);
        assert_eq!(store.load().unwrap().accounts[0].name, "kept copy");
        marked(&store);
        let mut read = store.read();
        let (_, at, _) = read.kept.as_mut().unwrap();
        *at = Instant::now().checked_sub(KEEP_FOR).unwrap();
        drop(read);
        assert_eq!(store.load().unwrap().accounts[0].name, "personal");
    }

    #[test]
    fn a_write_replaces_the_file_whole_and_leaves_no_temp_file() {
        let dir = TestDir::new();
        let store = store_in(&dir);
        let app = dir.path().join("app");
        add(&store, "one", r"C:\h\.claude-one");
        fs::write(app.join("profiles.json.1.tmp"), b"a crashed write").unwrap();

        add(&store, "two", r"C:\h\.claude-two");

        let mut files: Vec<_> = fs::read_dir(&app)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        // Listing order is the file system's; APFS does not sort by name.
        files.sort();
        assert_eq!(files, ["profiles.json", "profiles.json.1.tmp"]);
        assert_eq!(store.load().unwrap().accounts.len(), 2);
    }

    #[test]
    fn every_save_raises_the_revision() {
        let dir = TestDir::new();
        let store = store_in(&dir);

        let first = add(&store, "one", r"C:\h\.claude-one");
        let second = add(&store, "two", r"C:\h\.claude-two");

        assert_eq!((first.revision, second.revision), (1, 2));
        assert_eq!(store_in(&dir).load().unwrap().revision, 2);
    }

    #[test]
    fn a_failed_change_writes_nothing() {
        let dir = TestDir::new();
        let store = store_in(&dir);
        add(&store, "one", r"C:\h\.claude-one");

        let result = store.update(|p| p.add("ONE", native(r"C:\h\x")).map(drop));

        assert!(matches!(result, Err(AccountsError::DuplicateName(_))));
        assert_eq!(store.load().unwrap().accounts.len(), 1);
    }

    fn write_raw(dir: &TestDir, text: &str) -> Store {
        let path = dir.path().join("profiles.json");
        // Fixtures spell folders the Windows way, as JSON escapes them.
        #[cfg(not(windows))]
        let text = &text.replace("C:", "").replace(r"\\", "/");
        fs::write(&path, text).unwrap();
        Store::new(path)
    }

    #[test]
    fn a_corrupt_file_is_an_error_not_a_crash() {
        let dir = TestDir::new();

        let result = write_raw(&dir, "{ not json").load();

        assert!(matches!(result, Err(AccountsError::Corrupt(_))));
    }

    #[test]
    fn a_repeated_name_gets_a_number_on_load_instead_of_breaking_the_file() {
        let dir = TestDir::new();
        let text = r#"{"version":3,"nextId":2,"accounts":[
            {"id":0,"name":"a","configDir":"C:\\h\\.claude"},
            {"id":1,"name":"A","configDir":"C:\\h\\.claude-2"}
        ],"defaultAccount":0,"shell":null,"startFolder":null}"#;

        let loaded = write_raw(&dir, text).load().unwrap();

        let names: Vec<_> = loaded.accounts.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["a", "A 2"]);
    }

    #[test]
    fn a_second_account_on_one_folder_is_retired_on_load_and_the_first_stays_default() {
        let dir = TestDir::new();
        let text = r#"{"version":3,"nextId":2,"accounts":[
            {"id":0,"name":"Work","configDir":"C:\\h\\.claude-work"},
            {"id":1,"name":"Work copy","configDir":"C:\\h\\.claude-work\\"}
        ],"defaultAccount":1,"shell":null,"startFolder":null}"#;

        let loaded = write_raw(&dir, text).load().unwrap();

        assert_eq!(
            loaded.accounts.iter().map(|a| a.id).collect::<Vec<_>>(),
            [0]
        );
        assert_eq!(loaded.retired.iter().map(|a| a.id).collect::<Vec<_>>(), [1]);
        assert_eq!(loaded.default_account, Some(0));
    }

    #[test]
    fn a_default_on_a_retired_copy_moves_to_the_account_kept_for_that_folder() {
        let dir = TestDir::new();
        let text = r#"{"version":3,"nextId":3,"accounts":[
            {"id":0,"name":"Personal","configDir":"C:\\h\\.claude"},
            {"id":1,"name":"Work","configDir":"C:\\h\\.claude-work"},
            {"id":2,"name":"Work copy","configDir":"C:\\h\\.claude-work"}
        ],"defaultAccount":2,"shell":null,"startFolder":null}"#;

        let loaded = write_raw(&dir, text).load().unwrap();

        assert_eq!(
            loaded.default_account,
            Some(1),
            "Work, not the first account"
        );
    }

    #[test]
    fn an_account_id_past_the_next_one_is_corrupt() {
        let dir = TestDir::new();
        let text = r#"{"version":3,"nextId":1,"accounts":[
            {"id":4,"name":"a","configDir":"C:\\h\\.claude"}
        ],"defaultAccount":4,"shell":null,"startFolder":null}"#;

        let result = write_raw(&dir, text).load();

        assert!(matches!(result, Err(AccountsError::Corrupt(_))));
    }

    #[test]
    fn antigravitys_limits_are_kept_as_numbers_and_times_only() {
        let dir = TestDir::new();
        let store = Store::new(dir.path().join("profiles.json"));
        let usage = crate::accounts::KeptAgyUsage {
            at: 5,
            five_hour: Some(crate::accounts::UsageWindow {
                used: 25.0,
                resets_at: 9,
            }),
            seven_day: None,
            five_hour_at: None,
            seven_day_at: None,
        };
        store.update(|_| Ok(())).unwrap();
        let without = fs::read_to_string(dir.path().join("profiles.json")).unwrap();

        store
            .update(|p| {
                p.agy_usage = Some(usage);
                Ok(())
            })
            .unwrap();

        assert!(!without.contains("agyUsage"));
        assert_eq!(store.load().unwrap().agy_usage, Some(usage));
        let raw: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.path().join("profiles.json")).unwrap()).unwrap();
        assert_eq!(
            raw["agyUsage"],
            serde_json::json!({"at": 5, "fiveHour": {"used": 25.0, "resetsAt": 9}, "sevenDay": null})
        );
    }

    #[test]
    fn an_unknown_version_is_an_error() {
        let dir = TestDir::new();

        let result = write_raw(&dir, r#"{"version":9,"accounts":"anything"}"#).load();

        assert!(matches!(result, Err(AccountsError::UnknownVersion(9))));
    }

    #[test]
    fn a_version_1_file_keeps_its_shell_and_folder() {
        let dir = TestDir::new();
        let text = r#"{"version":1,"nextId":1,"accounts":[
            {"id":0,"name":"a","configDir":"C:\\h\\.claude"}
        ],"defaultAccount":0,"defaultProgram":"powershell","defaultCwd":"C:\\code"}"#;
        let store = write_raw(&dir, text);

        let loaded = store.load().unwrap();
        let saved = store.update(|_| Ok(())).unwrap();

        assert_eq!(loaded.shell.as_deref(), Some("powershell"));
        assert_eq!(loaded.start_folder, Some(native(r"C:\code")));
        assert_eq!(saved.revision, loaded.revision + 1);
        assert_eq!(
            Profiles {
                revision: 0,
                ..saved
            },
            loaded
        );
        let raw = fs::read_to_string(dir.path().join("profiles.json")).unwrap();
        assert!(raw.contains(r#""version": 3"#) && !raw.contains("defaultCwd"));
    }

    #[test]
    fn a_file_from_before_the_new_tab_program_loads_without_one() {
        let dir = TestDir::new();
        let text = r#"{"version":3,"nextId":0,"accounts":[],"defaultAccount":null,
            "shell":"git-bash","startFolder":null}"#;

        let loaded = write_raw(&dir, text).load().unwrap();

        assert_eq!(loaded.shell.as_deref(), Some("git-bash"));
        assert_eq!(loaded.new_tab_program, None);
    }

    #[test]
    fn a_version_2_file_drops_claude_as_its_last_program() {
        let dir = TestDir::new();
        let text = r#"{"version":2,"nextId":0,"accounts":[],"defaultAccount":null,
            "lastProgram":"claude","startFolder":null}"#;

        let loaded = write_raw(&dir, text).load().unwrap();

        assert_eq!(loaded.shell, None);
    }

    #[test]
    fn a_saved_colour_survives_a_restart_and_an_account_without_one_saves_none() {
        let dir = TestDir::new();
        let store = Store::new(dir.path().join("profiles.json"));
        store
            .update(|p| {
                p.add("work", native(r"C:\h\.claude-work"))?;
                p.add("home", native(r"C:\h\.claude-home"))?;
                p.accounts[1].color = None;
                p.set_color(0, "teal")
            })
            .unwrap();

        let raw = fs::read_to_string(dir.path().join("profiles.json")).unwrap();
        let loaded = Store::new(dir.path().join("profiles.json")).load().unwrap();

        assert_eq!(loaded.accounts[0].color.as_deref(), Some("teal"));
        assert_eq!(loaded.accounts[1].color, None);
        assert_eq!(raw.matches("\"color\"").count(), 1);
    }

    #[test]
    fn an_account_saved_before_colours_loads_with_none_and_keeps_its_old_one() {
        let dir = TestDir::new();
        let text = r#"{"version":3,"nextId":1,"accounts":[
            {"id":0,"name":"work","configDir":"C:\\h\\.claude-work"}],
            "defaultAccount":0,"shell":null,"startFolder":null}"#;

        let loaded = write_raw(&dir, text).load().unwrap();

        assert_eq!(loaded.accounts[0].color, None);
    }

    #[test]
    fn a_colour_from_a_newer_palette_loads_as_none_not_as_a_broken_file() {
        let dir = TestDir::new();
        let text = r#"{"version":3,"nextId":1,"accounts":[
            {"id":0,"name":"work","configDir":"C:\\h\\.claude-work","color":"magenta"}],
            "defaultAccount":0,"shell":null,"startFolder":null}"#;

        let loaded = write_raw(&dir, text).load().unwrap();

        assert_eq!(loaded.accounts[0].color, None);
    }

    #[test]
    fn a_file_saved_before_setup_was_tracked_has_finished_setup() {
        let dir = TestDir::new();
        let text = r#"{"version":3,"nextId":0,"accounts":[],"defaultAccount":null,
            "shell":null,"startFolder":null}"#;

        assert_eq!(write_raw(&dir, text).load().unwrap().setup, None);
    }

    #[test]
    fn a_first_run_starts_setup_and_the_step_reached_survives_a_restart() {
        let dir = TestDir::new();
        let store = Store::new(dir.path().join("profiles.json"));
        assert_eq!(store.load().unwrap().setup, Some(SetupStep::Install));

        store
            .update(|p| {
                p.setup = Some(SetupStep::Accounts);
                Ok(())
            })
            .unwrap();

        let restarted = Store::new(dir.path().join("profiles.json"));
        assert_eq!(restarted.load().unwrap().setup, Some(SetupStep::Accounts));
    }

    #[test]
    fn an_unknown_setup_step_is_refused() {
        let dir = TestDir::new();
        let text = r#"{"version":3,"nextId":0,"accounts":[],"defaultAccount":null,
            "shell":null,"startFolder":null,"setup":"somewhere"}"#;

        assert!(matches!(
            write_raw(&dir, text).load(),
            Err(AccountsError::Corrupt(_))
        ));
    }

    #[test]
    fn a_file_saved_before_the_alerts_suggestions_and_messages_settings_has_them_on() {
        let dir = TestDir::new();
        let text = r#"{"version":3,"nextId":0,"accounts":[],"defaultAccount":null,
            "shell":null,"startFolder":null,"sidebarWidth":300}"#;

        let loaded = write_raw(&dir, text).load().unwrap();

        assert!(loaded.alerts);
        assert!(loaded.suggestions);
        assert!(loaded.messages);
        assert_eq!(loaded.sidebar_width, Some(300));
    }

    #[test]
    fn an_upgraded_file_has_no_answer_about_checks_and_a_later_versions_field_is_no_error() {
        let dir = TestDir::new();
        let text = r#"{"version":3,"nextId":0,"accounts":[],"defaultAccount":null,
            "shell":null,"startFolder":null,"sidebarWidth":null,"fromALaterVersion":true}"#;

        let loaded = write_raw(&dir, text).load().unwrap();

        assert_eq!((loaded.check_updates, loaded.updates_checked), (None, None));
    }

    #[test]
    fn reset_sets_the_bad_file_aside() {
        let dir = TestDir::new();
        let store = write_raw(&dir, "{ not json");

        assert_eq!(store.reset().unwrap(), Profiles::default());

        assert_eq!(store.load().unwrap(), Profiles::default());
        assert!(Path::new(&dir.path().join("profiles.json.bad")).is_file());
    }

    #[test]
    fn a_newer_versions_file_is_never_set_aside() {
        let dir = TestDir::new();
        let text = r#"{"version":99,"accounts":[]}"#;
        let store = write_raw(&dir, text);

        assert!(matches!(
            store.reset(),
            Err(AccountsError::UnknownVersion(99))
        ));

        let kept = fs::read_to_string(dir.path().join("profiles.json")).unwrap();
        assert_eq!(kept, text);
        assert!(!dir.path().join("profiles.json.bad").exists());
    }

    #[test]
    fn only_a_damaged_file_offers_to_start_fresh() {
        let offers = |e: AccountsError| Unread::from(e).start_fresh;

        assert!(offers(AccountsError::Corrupt("x".to_owned())));
        assert!(!offers(AccountsError::UnknownVersion(4)));
        assert!(!offers(io::Error::other("busy").into()));
        assert!(!offers(AccountsError::TabsUnread("x".to_owned())));
    }

    #[test]
    fn a_second_reset_keeps_the_first_backup() {
        let dir = TestDir::new();
        let store = write_raw(&dir, "first");
        store.reset().unwrap();
        fs::write(dir.path().join("profiles.json"), "second").unwrap();

        store.reset().unwrap();

        let read = |name: &str| fs::read_to_string(dir.path().join(name)).unwrap();
        assert_eq!(read("profiles.json.bad"), "first");
        assert_eq!(read("profiles.json.bad2"), "second");
    }
}
