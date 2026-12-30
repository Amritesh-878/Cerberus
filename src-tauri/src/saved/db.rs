use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension, params};

use crate::saved::env::{self, EnvVar};
use crate::saved::{ProjectTasks, SavedProject, SavedTab, SavedTree, Snapshot, TabId, TreeError};
use crate::sessions::{ChatId, Cli};

/// SQLite reads `%`, `?` and `#` in a URI path as syntax, so they are escaped.
fn unlocked_uri(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let mut uri = String::from(if text.starts_with('/') {
        "file://"
    } else {
        "file:///"
    });
    for c in text.chars() {
        match c {
            '%' => uri.push_str("%25"),
            '?' => uri.push_str("%3f"),
            '#' => uri.push_str("%23"),
            c => uri.push(c),
        }
    }
    uri.push_str("?immutable=1");
    uri
}

// Forward only: a merged step is never edited, and each one runs once, in order.
const MIGRATIONS: [&str; 8] = [
    "
    CREATE TABLE projects (
        id INTEGER PRIMARY KEY,
        name TEXT NOT NULL,
        folder TEXT NOT NULL,
        sort INTEGER NOT NULL
    );
    CREATE TABLE tabs (
        id INTEGER PRIMARY KEY,
        project_id INTEGER NOT NULL,
        parent_id INTEGER,
        title TEXT NOT NULL,
        program TEXT NOT NULL,
        cwd TEXT,
        account_id INTEGER,
        session_id TEXT,
        sort INTEGER NOT NULL
    );
    CREATE TABLE meta (
        key TEXT PRIMARY KEY,
        value INTEGER NOT NULL
    );
",
    // A chat that ended by itself: its tab comes back as a shell until Resume chat.
    "ALTER TABLE tabs ADD COLUMN ended INTEGER NOT NULL DEFAULT 0;",
    // A tab's extra folders and its variables, each a JSON list.
    "
    ALTER TABLE tabs ADD COLUMN dirs TEXT NOT NULL DEFAULT '[]';
    ALTER TABLE tabs ADD COLUMN env TEXT NOT NULL DEFAULT '[]';
",
    // A project's Start a task settings, as JSON.
    "ALTER TABLE projects ADD COLUMN tasks TEXT NOT NULL DEFAULT '{}';",
    // A coder tab's task and handoff, as JSON; `null` for every other tab.
    "ALTER TABLE tabs ADD COLUMN handoff TEXT NOT NULL DEFAULT 'null';",
    // The CLI a tab's chat id belongs to; every id saved before is Claude Code's.
    "ALTER TABLE tabs ADD COLUMN session_cli TEXT NOT NULL DEFAULT 'claude';",
    // A checklist per chat, or per tab while its chat has no message; it refers to no row, since every save writes the tabs anew.
    "
    CREATE TABLE checklists (
        chat TEXT UNIQUE,
        tab INTEGER UNIQUE,
        closed INTEGER,
        items TEXT NOT NULL,
        CHECK ((chat IS NULL) <> (tab IS NULL))
    );
",
    // A chat's notes, beside its checklist since both are kept and let go together.
    "ALTER TABLE checklists ADD COLUMN notes TEXT NOT NULL DEFAULT '';",
];

/// A JSON column; a broken one makes the file corrupt, so it is set aside rather than half read.
fn json_column<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, TreeError> {
    serde_json::from_str(text).map_err(|_| {
        TreeError::Invalid(
            "a tab's folders, variables or handoff, or a project's task settings, cannot be read"
                .to_owned(),
        )
    })
}

pub struct Db(Connection);

impl Db {
    pub fn open(path: &Path) -> Result<Self, TreeError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let connection = Connection::open(path)?;
        // A second window learns at once that the file is taken, instead of after rusqlite's 5 s default wait.
        connection.busy_timeout(Duration::ZERO)?;
        // Held until the app exits, so a second Cerberus cannot replace this one's tabs with its own.
        connection.pragma_update(None, "locking_mode", "EXCLUSIVE")?;
        connection
            .execute_batch("BEGIN EXCLUSIVE; COMMIT;")
            .map_err(|e| match e.sqlite_error_code() {
                Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => TreeError::InUse,
                _ => TreeError::Db(e),
            })?;
        // What the user removes is overwritten, and not left in a journal that stays beside the open file.
        connection.pragma_update(None, "secure_delete", "ON")?;
        connection.pragma_update(None, "journal_mode", "TRUNCATE")?;
        let mut db = Self(connection);
        db.migrate()?;
        Ok(db)
    }

    /// Reads past the running app's exclusive lock: `immutable` takes no lock and ignores the journal.
    pub fn read_unlocked(path: &Path) -> Result<SavedTree, TreeError> {
        if !path.exists() {
            return Ok(SavedTree::default());
        }
        let connection = Connection::open_with_flags(
            unlocked_uri(path),
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
        )?;
        let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        match usize::try_from(version) {
            Ok(0) => Ok(SavedTree::default()),
            // Read as it is: an older file is migrated only by the app that opens it to write.
            Ok(done) if done <= MIGRATIONS.len() => Ok(Self(connection).load_version(done)?.tree),
            _ => Err(TreeError::UnknownVersion(version)),
        }
    }

    #[cfg(test)]
    pub fn in_memory() -> Result<Self, TreeError> {
        let mut db = Self(Connection::open_in_memory()?);
        db.migrate()?;
        Ok(db)
    }

    fn migrate(&mut self) -> Result<(), TreeError> {
        let version: i64 = self
            .0
            .query_row("PRAGMA user_version", [], |row| row.get(0))?;
        let done = usize::try_from(version).unwrap_or(usize::MAX);
        if done > MIGRATIONS.len() {
            return Err(TreeError::UnknownVersion(version));
        }
        for (step_number, step) in (1_i64..).zip(MIGRATIONS).skip(done) {
            let tx = self.0.transaction()?;
            tx.execute_batch(step)?;
            tx.pragma_update(None, "user_version", step_number)?;
            tx.commit()?;
        }
        Ok(())
    }

    pub fn load(&self) -> Result<Snapshot, TreeError> {
        self.load_version(MIGRATIONS.len())
    }

    fn load_version(&self, version: usize) -> Result<Snapshot, TreeError> {
        // Older versions lack the later columns, so their tabs read as not ended, with no extras.
        let ended_column = if version >= 2 { "ended" } else { "0" };
        let extra_columns = if version >= 3 {
            "dirs, env"
        } else {
            "'[]', '[]'"
        };
        let tasks_column = if version >= 4 { "tasks" } else { "'{}'" };
        let handoff_column = if version >= 5 { "handoff" } else { "'null'" };
        // Every chat saved before the column is Claude Code's.
        let cli_column = if version >= 6 {
            "session_cli"
        } else {
            "'claude'"
        };
        let projects = self
            .0
            .prepare(&format!(
                "SELECT id, name, folder, {tasks_column} FROM projects ORDER BY sort"
            ))?
            .query_map([], |row| {
                Ok((
                    SavedProject {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        folder: row.get(2)?,
                        tasks: ProjectTasks::default(),
                    },
                    row.get::<_, String>(3)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(|(project, tasks)| {
                Ok(SavedProject {
                    tasks: json_column(&tasks)?,
                    ..project
                })
            })
            .collect::<Result<Vec<_>, TreeError>>()?;
        let mut sessions = HashMap::new();
        let mut ended = HashSet::new();
        let mut env = HashMap::new();
        let rows = self
            .0
            .prepare(&format!(
                "SELECT id, project_id, parent_id, title, program, cwd, account_id, session_id, {ended_column}, {extra_columns}, {handoff_column}, {cli_column}
                 FROM tabs ORDER BY sort"
            ))?
            .query_map([], |row| {
                let tab = SavedTab {
                    id: row.get(0)?,
                    project_id: row.get(1)?,
                    parent_id: row.get(2)?,
                    title: row.get(3)?,
                    program: row.get(4)?,
                    cwd: row.get(5)?,
                    account: row.get(6)?,
                    dirs: Vec::new(),
                    handoff: None,
                };
                let extras: (String, String, String) = (row.get(9)?, row.get(10)?, row.get(11)?);
                let session: Option<String> = row.get(7)?;
                Ok((tab, (session, row.get::<_, String>(12)?), row.get::<_, bool>(8)?, extras))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut tabs = Vec::with_capacity(rows.len());
        for (mut tab, (session, cli), has_ended, (dirs, vars, handoff)) in rows {
            if let Some(session) = session {
                let cli = Cli::named(&cli).ok_or_else(|| {
                    TreeError::Invalid(format!("tab {} has a chat of an unknown program", tab.id))
                })?;
                sessions.insert(tab.id, ChatId { cli, id: session });
            }
            if has_ended {
                ended.insert(tab.id);
            }
            tab.dirs = json_column(&dirs)?;
            tab.handoff = json_column(&handoff)?;
            let vars = env::kept(json_column::<Vec<EnvVar>>(&vars)?);
            if !vars.is_empty() {
                env.insert(tab.id, vars);
            }
            tabs.push(tab);
        }
        let next_id: Option<TabId> = self
            .0
            .query_row("SELECT value FROM meta WHERE key = 'next_id'", [], |row| {
                row.get(0)
            })
            .optional()?;
        let tree = SavedTree {
            projects,
            tabs,
            next_id: next_id.unwrap_or(1),
        };
        tree.validate()?;
        Ok(Snapshot {
            tree,
            sessions,
            ended,
            env,
            moved: HashMap::new(),
            closed: HashMap::new(),
        })
    }

    /// Replaces everything saved with `snapshot` in one transaction, so a crash keeps the old tree whole.
    pub fn write(&mut self, snapshot: &Snapshot) -> Result<(), TreeError> {
        let tx = self.0.transaction()?;
        tx.execute("DELETE FROM tabs", [])?;
        tx.execute("DELETE FROM projects", [])?;
        {
            let mut insert = tx.prepare(
                "INSERT INTO projects (id, name, folder, sort, tasks) VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for (sort, p) in (0_i64..).zip(&snapshot.tree.projects) {
                let tasks = serde_json::to_string(&p.tasks)
                    .map_err(|e| TreeError::Invalid(e.to_string()))?;
                insert.execute(params![p.id, p.name, p.folder, sort, tasks])?;
            }
            let mut insert = tx.prepare(
                "INSERT INTO tabs (id, project_id, parent_id, title, program, cwd, account_id, session_id, ended, sort, dirs, env, handoff, session_cli)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            )?;
            for (sort, t) in (0_i64..).zip(&snapshot.tree.tabs) {
                let chat = snapshot.sessions.get(&t.id);
                let vars = snapshot.env.get(&t.id).map_or(&[][..], Vec::as_slice);
                let as_json = |e: serde_json::Error| TreeError::Invalid(e.to_string());
                let dirs = serde_json::to_string(&t.dirs).map_err(as_json)?;
                let vars = serde_json::to_string(vars).map_err(as_json)?;
                let handoff = serde_json::to_string(&t.handoff).map_err(as_json)?;
                insert.execute(params![
                    t.id,
                    t.project_id,
                    t.parent_id,
                    t.title,
                    t.program,
                    t.cwd,
                    t.account,
                    chat.map(|c| &c.id),
                    snapshot.ended.contains(&t.id),
                    sort,
                    dirs,
                    vars,
                    handoff,
                    chat.map_or(Cli::Claude, |c| c.cli).name()
                ])?;
            }
        }
        tx.execute(
            "INSERT INTO meta (key, value) VALUES ('next_id', ?1)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [snapshot.tree.next_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn connection_mut(&mut self) -> &mut Connection {
        &mut self.0
    }

    #[cfg(test)]
    pub fn connection(&self) -> &Connection {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::testdir::TestDir;
    use crate::saved::Saved;
    use crate::saved::tests::{SESSION, two_projects};
    use crate::saved::{HandoffState, TabHandoff};

    #[test]
    fn a_tree_survives_a_round_trip_in_order() {
        let mut db = Db::in_memory().unwrap();
        let mut snapshot = Snapshot {
            tree: two_projects(),
            sessions: HashMap::from([(3, ChatId::new(Cli::Claude, SESSION))]),
            ended: HashSet::new(),
            env: HashMap::new(),
            moved: HashMap::new(),
            closed: HashMap::new(),
        };
        snapshot.tree.tabs.swap(0, 2);

        db.write(&snapshot).unwrap();

        assert_eq!(db.load().unwrap(), snapshot);
    }

    #[test]
    fn an_ended_chat_survives_a_round_trip() {
        let mut db = Db::in_memory().unwrap();
        let snapshot = Snapshot {
            tree: two_projects(),
            sessions: HashMap::from([(3, ChatId::new(Cli::Claude, SESSION))]),
            ended: HashSet::from([3]),
            env: HashMap::new(),
            moved: HashMap::new(),
            closed: HashMap::new(),
        };

        db.write(&snapshot).unwrap();

        assert_eq!(db.load().unwrap(), snapshot);
    }

    #[test]
    fn a_file_from_before_ended_chats_migrates_with_none_ended() {
        let dir = TestDir::new();
        let path = dir.path().join("tree.db");
        {
            let first = Connection::open(&path).unwrap();
            first.execute_batch(MIGRATIONS[0]).unwrap();
            first
                .execute_batch(
                    "INSERT INTO projects VALUES (1, 'app', 'C:\\work\\app', 0);
                     INSERT INTO tabs VALUES (3, 1, NULL, 'planner', 'claude', NULL, 1, NULL, 0);
                     INSERT INTO meta VALUES ('next_id', 4);",
                )
                .unwrap();
            first.pragma_update(None, "user_version", 1).unwrap();
        }

        let db = Db::open(&path).unwrap();

        let version: i64 = db
            .connection()
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, i64::try_from(MIGRATIONS.len()).unwrap());
        let loaded = db.load().unwrap();
        assert_eq!(loaded.tree.tabs.len(), 1);
        assert!(loaded.ended.is_empty());
    }

    #[test]
    fn a_projects_task_settings_survive_a_round_trip() {
        let mut db = Db::in_memory().unwrap();
        let mut tree = two_projects();
        tree.projects[1].tasks = ProjectTasks {
            folder: Some("C:/plans/tasks".to_owned()),
            prompt: Some("Do {task_id} in {folder}".to_owned()),
            account: Some(2),
            program: Some("agy".to_owned()),
            clean_merged: true,
        };
        let snapshot = Snapshot {
            tree,
            sessions: HashMap::new(),
            ended: HashSet::new(),
            env: HashMap::new(),
            moved: HashMap::new(),
            closed: HashMap::new(),
        };

        db.write(&snapshot).unwrap();

        assert_eq!(db.load().unwrap(), snapshot);
    }

    #[test]
    fn task_settings_saved_before_automatic_removal_read_as_off() {
        let older: ProjectTasks =
            json_column(r#"{"folder": "C:/plans/tasks", "prompt": null, "account": 1}"#).unwrap();

        assert!(!older.clean_merged);
        assert_eq!(older.folder.as_deref(), Some("C:/plans/tasks"));
    }

    #[test]
    fn task_settings_saved_before_a_task_could_open_another_cli_name_none() {
        let older: ProjectTasks = json_column(
            r#"{"folder": null, "prompt": "Do it", "account": 1, "cleanMerged": true}"#,
        )
        .unwrap();

        assert_eq!(older.program, None);
        assert_eq!(older.prompt.as_deref(), Some("Do it"));
        assert!(older.clean_merged);
    }

    #[test]
    fn a_coder_tabs_handoff_survives_a_round_trip() {
        let mut db = Db::in_memory().unwrap();
        let mut tree = two_projects();
        tree.tabs[0].handoff = Some(TabHandoff {
            task_id: "TASK-026".to_owned(),
            file: "C:/plans/completed/task-026.md".to_owned(),
            since: 1_800_000_000_000,
            state: HandoffState::Ready,
        });
        let snapshot = Snapshot {
            tree,
            sessions: HashMap::new(),
            ended: HashSet::new(),
            env: HashMap::new(),
            moved: HashMap::new(),
            closed: HashMap::new(),
        };

        db.write(&snapshot).unwrap();

        assert_eq!(db.load().unwrap(), snapshot);
    }

    #[test]
    fn a_file_from_before_handoffs_loads_its_tabs_with_none() {
        let dir = TestDir::new();
        let path = dir.path().join("tree.db");
        {
            let first = Connection::open(&path).unwrap();
            for step in &MIGRATIONS[..4] {
                first.execute_batch(step).unwrap();
            }
            first
                .execute_batch(
                    "INSERT INTO projects VALUES (1, 'app', 'C:/work/app', 0, '{}');
                     INSERT INTO tabs (id, project_id, parent_id, title, program, cwd, account_id, session_id, sort)
                     VALUES (2, 1, NULL, 'planner', 'claude', 'C:/work/app', NULL, NULL, 0);
                     INSERT INTO meta VALUES ('next_id', 3);",
                )
                .unwrap();
            first.pragma_update(None, "user_version", 4).unwrap();
        }

        let read = Db::read_unlocked(&path).unwrap();
        let migrated = Db::open(&path).unwrap().load().unwrap();

        assert_eq!(read.tabs[0].handoff, None);
        assert_eq!(migrated.tree.tabs[0].handoff, None);
        assert_eq!(migrated.tree.tabs[0].title, "planner");
    }

    /// The previous release's file, with one chat saved, one ended and a tab with none.
    fn version_five(path: &Path) {
        let first = Connection::open(path).unwrap();
        for step in &MIGRATIONS[..5] {
            first.execute_batch(step).unwrap();
        }
        first
            .execute_batch(&format!(
                "INSERT INTO projects VALUES (1, 'app', 'C:/work/app', 0, '{{}}');
                 INSERT INTO tabs (id, project_id, parent_id, title, program, cwd, account_id, session_id, sort, ended)
                 VALUES (2, 1, NULL, 'planner', 'claude', 'C:/work/app', 1, '{SESSION}', 0, 0),
                        (3, 1, 2, 'coder', 'claude', 'C:/work/app', 1, 'a-1', 1, 1),
                        (4, 1, NULL, 'gemini', 'agy', 'C:/work/app', NULL, NULL, 2, 0);
                 INSERT INTO meta VALUES ('next_id', 5);"
            ))
            .unwrap();
        first.pragma_update(None, "user_version", 5).unwrap();
    }

    #[test]
    fn a_file_from_before_checklists_gains_none_and_keeps_its_tabs() {
        let dir = TestDir::new();
        let path = dir.path().join("tree.db");
        version_five(&path);
        {
            let six = Connection::open(&path).unwrap();
            six.execute_batch(MIGRATIONS[5]).unwrap();
            six.pragma_update(None, "user_version", 6).unwrap();
        }

        let db = Db::open(&path).unwrap();

        let count = "SELECT count(*) FROM checklists";
        let lists: u32 = db.connection().query_row(count, [], |r| r.get(0)).unwrap();
        assert_eq!(lists, 0);
        assert!(!db.load().unwrap().tree.tabs.is_empty());
    }

    #[test]
    fn chats_saved_before_other_clis_had_any_stay_claudes() {
        let dir = TestDir::new();
        let path = dir.path().join("tree.db");
        version_five(&path);

        let read = Db::read_unlocked(&path).unwrap();
        let mut db = Db::open(&path).unwrap();
        let mut loaded = db.load().unwrap();

        assert_eq!(read, loaded.tree);
        assert_eq!(
            loaded.sessions,
            HashMap::from([
                (2, ChatId::new(Cli::Claude, SESSION)),
                (3, ChatId::new(Cli::Claude, "a-1")),
            ])
        );
        assert_eq!(loaded.ended, HashSet::from([3]));

        loaded.sessions.insert(4, ChatId::new(Cli::Agy, SESSION));
        db.write(&loaded).unwrap();
        assert_eq!(db.load().unwrap(), loaded);
    }

    #[test]
    fn a_file_from_a_newer_cerberus_is_refused_and_left_as_it_is() {
        let dir = TestDir::new();
        let path = dir.path().join("tree.db");
        drop(Db::open(&path).unwrap());
        let newer = i64::try_from(MIGRATIONS.len()).unwrap() + 1;
        Connection::open(&path)
            .unwrap()
            .pragma_update(None, "user_version", newer)
            .unwrap();
        let before = std::fs::read(&path).unwrap();

        assert!(matches!(Db::open(&path), Err(TreeError::UnknownVersion(v)) if v == newer));
        assert!(matches!(
            Db::read_unlocked(&path),
            Err(TreeError::UnknownVersion(_))
        ));
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    #[test]
    fn a_file_from_before_task_settings_loads_with_none_set() {
        let dir = TestDir::new();
        let path = dir.path().join("tree.db");
        {
            let first = Connection::open(&path).unwrap();
            for step in &MIGRATIONS[..3] {
                first.execute_batch(step).unwrap();
            }
            first
                .execute_batch(
                    "INSERT INTO projects VALUES (1, 'app', 'C:/work/app', 0);
                     INSERT INTO meta VALUES ('next_id', 2);",
                )
                .unwrap();
            first.pragma_update(None, "user_version", 3).unwrap();
        }

        let read = Db::read_unlocked(&path).unwrap();
        let migrated = Db::open(&path).unwrap().load().unwrap();

        assert_eq!(read.projects[0].tasks, ProjectTasks::default());
        assert_eq!(migrated.tree.projects[0].tasks, ProjectTasks::default());
        assert_eq!(migrated.tree.projects[0].name, "app");
    }

    #[test]
    fn a_file_from_before_tab_environments_loads_with_no_folders_or_variables() {
        let dir = TestDir::new();
        let path = dir.path().join("tree.db");
        {
            let first = Connection::open(&path).unwrap();
            first.execute_batch(MIGRATIONS[0]).unwrap();
            first.execute_batch(MIGRATIONS[1]).unwrap();
            first
                .execute_batch(
                    "INSERT INTO projects VALUES (1, 'app', 'C:/work/app', 0);
                     INSERT INTO tabs VALUES (3, 1, NULL, 'planner', 'claude', NULL, 1, NULL, 0, 1);
                     INSERT INTO meta VALUES ('next_id', 4);",
                )
                .unwrap();
            first.pragma_update(None, "user_version", 2).unwrap();
        }

        assert!(Db::read_unlocked(&path).unwrap().tabs[0].dirs.is_empty());
        let loaded = Db::open(&path).unwrap().load().unwrap();

        assert!(loaded.tree.tabs[0].dirs.is_empty());
        assert!(loaded.ended.contains(&3));
        assert!(loaded.env.is_empty());
    }

    #[test]
    fn a_tabs_folders_and_variables_survive_a_round_trip() {
        let mut db = Db::in_memory().unwrap();
        let mut tree = two_projects();
        tree.tabs[0].dirs = vec![r"C:\work\plans".to_owned(), "/srv/docs".to_owned()];
        let vars = vec![EnvVar {
            name: "API_URL".to_owned(),
            value: "http://localhost:9".to_owned(),
        }];
        let snapshot = Snapshot {
            env: HashMap::from([(tree.tabs[0].id, vars)]),
            tree,
            ..Snapshot::default()
        };

        db.write(&snapshot).unwrap();

        assert_eq!(db.load().unwrap(), snapshot);
    }

    #[test]
    fn a_broken_folder_list_makes_the_file_corrupt_not_half_read() {
        let mut db = Db::in_memory().unwrap();
        db.write(&Snapshot {
            tree: two_projects(),
            ..Snapshot::default()
        })
        .unwrap();
        db.connection()
            .execute("UPDATE tabs SET dirs = 'not json'", [])
            .unwrap();

        assert!(db.load().unwrap_err().is_corrupt());
    }

    #[test]
    fn a_version_1_file_reads_while_unmigrated_and_stays_version_1() {
        let dir = TestDir::new();
        let path = dir.path().join("tree.db");
        {
            let first = Connection::open(&path).unwrap();
            first.execute_batch(MIGRATIONS[0]).unwrap();
            first
                .execute_batch(
                    "INSERT INTO projects VALUES (1, 'app', 'C:/work/app', 0);
                     INSERT INTO tabs VALUES (3, 1, NULL, 'planner', 'claude', NULL, 1, NULL, 0);
                     INSERT INTO meta VALUES ('next_id', 4);",
                )
                .unwrap();
            first.pragma_update(None, "user_version", 1).unwrap();
        }

        let tree = Db::read_unlocked(&path).unwrap();

        assert_eq!(tree.tabs.len(), 1);
        let version: i64 = Connection::open(&path)
            .unwrap()
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, 1);
    }

    #[test]
    fn a_new_file_is_migrated_to_the_latest_version() {
        let db = Db::in_memory().unwrap();

        let version: i64 = db
            .connection()
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();

        assert_eq!(version, i64::try_from(MIGRATIONS.len()).unwrap());
        assert_eq!(
            db.load().unwrap(),
            Snapshot {
                tree: SavedTree {
                    next_id: 1,
                    ..SavedTree::default()
                },
                sessions: HashMap::new(),
                ended: HashSet::new(),
                env: HashMap::new(),
                moved: HashMap::new(),
                closed: HashMap::new(),
            }
        );
    }

    #[test]
    fn reopening_a_file_keeps_its_tabs_and_migrates_nothing_twice() {
        let dir = TestDir::new();
        let path = dir.path().join("tree.db");
        let snapshot = Snapshot {
            tree: two_projects(),
            sessions: HashMap::new(),
            ended: HashSet::new(),
            env: HashMap::new(),
            moved: HashMap::new(),
            closed: HashMap::new(),
        };
        Db::open(&path).unwrap().write(&snapshot).unwrap();

        let reopened = Db::open(&path).unwrap();

        assert_eq!(reopened.load().unwrap(), snapshot);
    }

    #[test]
    fn the_tree_reads_while_the_app_holds_the_file() {
        let dir = TestDir::new();
        let folder = dir.path().join("odd 100% #1");
        let path = folder.join("tree.db");
        let mut held = Db::open(&path).unwrap();
        held.write(&Snapshot {
            tree: two_projects(),
            sessions: HashMap::new(),
            ended: HashSet::new(),
            env: HashMap::new(),
            moved: HashMap::new(),
            closed: HashMap::new(),
        })
        .unwrap();

        assert!(matches!(Db::open(&path), Err(TreeError::InUse)));
        assert_eq!(Db::read_unlocked(&path).unwrap(), two_projects());
    }

    #[test]
    fn a_missing_or_unmigrated_file_reads_as_empty() {
        let dir = TestDir::new();
        let path = dir.path().join("tree.db");

        assert_eq!(Db::read_unlocked(&path).unwrap(), SavedTree::default());
        let other = Connection::open(&path).unwrap();
        other.execute_batch("CREATE TABLE unrelated (x);").unwrap();
        assert_eq!(Db::read_unlocked(&path).unwrap(), SavedTree::default());
        other.pragma_update(None, "user_version", 99).unwrap();
        assert!(matches!(
            Db::read_unlocked(&path),
            Err(TreeError::UnknownVersion(99))
        ));
    }

    #[test]
    fn a_file_from_a_newer_app_is_an_error() {
        let dir = TestDir::new();
        let path = dir.path().join("tree.db");
        Connection::open(&path)
            .unwrap()
            .pragma_update(None, "user_version", 99)
            .unwrap();

        let saved = Saved::open(&path, |_| {});

        assert!(matches!(saved.load(), Err(TreeError::Unavailable(_))));
        assert!(
            !dir.path().join("tree.db.bad").exists(),
            "a newer file was set aside"
        );
        assert!(saved.save(two_projects()).is_err());
        assert!(!saved.set_ended(3, true), "a flag was kept with saving off");
    }
}
