//! Cerberus's own record of replies' token counts: one row per reply, kept 90 days, so totals outlive deleted chats.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use std::time::Duration;

use rusqlite::config::DbConfig;
use rusqlite::{Connection, ErrorCode, params};

use crate::accounts::AccountId;
use crate::tokens::read::Reply;
use crate::tokens::{Recorded, Tokens};

const VERSION: i64 = 1;
const BUSY_WAIT: Duration = Duration::from_secs(1);
const REPLIES: &str = "
    CREATE TABLE replies (
        id INTEGER PRIMARY KEY,
        account INTEGER NOT NULL,
        at_ms INTEGER NOT NULL,
        model TEXT NOT NULL,
        fast INTEGER NOT NULL,
        input INTEGER NOT NULL,
        output INTEGER NOT NULL,
        cache_read INTEGER NOT NULL,
        cache_write INTEGER NOT NULL,
        cost REAL
    );
    CREATE INDEX replies_at ON replies (at_ms);
";
// How far each chat file has been recorded, so a restart reads only what changed.
const FILES: &str = "
    CREATE TABLE files (
        path TEXT PRIMARY KEY,
        len INTEGER NOT NULL,
        modified INTEGER NOT NULL,
        offset INTEGER NOT NULL
    );
";

/// Which ranges a total covers: today is in all three, the last week in two.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Band {
    Today,
    Week,
    Month,
}

/// One account's tokens for one model in one band; `cost` is `None` when any reply in it had no price.
#[derive(Debug, Clone, PartialEq)]
pub struct Total {
    pub account: AccountId,
    pub model: String,
    pub fast: bool,
    pub band: Band,
    pub tokens: Tokens,
    pub cost: Option<f64>,
}

/// One chat file's new replies and how far that leaves it recorded.
pub struct Batch {
    pub path: PathBuf,
    pub recorded: Recorded,
    pub account: AccountId,
    pub replies: Vec<(Reply, Option<f64>)>,
}

pub struct Store {
    connection: Connection,
}

/// Only a file SQLite says is no database, or a damaged one, is set aside; busy, locked and every other error leave it be.
fn not_a_store(e: &rusqlite::Error) -> bool {
    matches!(
        e.sqlite_error_code(),
        Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt)
    )
}

/// Renames the store and its `-wal` and `-shm` files, in place of any set aside before; when one can't move, all stay.
fn set_aside(
    file: &Path,
    mut rename: impl FnMut(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    let kept = file.with_extension("db.unreadable");
    let beside = |path: &Path, end: &str| {
        let mut name = path.as_os_str().to_owned();
        name.push(end);
        PathBuf::from(name)
    };
    let missing_is_fine = |done: io::Result<()>| match done {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        other => other,
    };
    // With no store set aside, a log there is this store's own, from a move the app's end cut short.
    if kept.exists() {
        for end in ["-wal", "-shm", ""] {
            missing_is_fine(fs::remove_file(beside(&kept, end)))?;
        }
    }
    let mut moved = Vec::new();
    // The store goes last, so a move cut short is taken up again at the next start.
    for end in ["-wal", "-shm", ""] {
        let (from, to) = (beside(file, end), beside(&kept, end));
        match rename(&from, &to) {
            Ok(()) => moved.push((from, to)),
            Err(e) if e.kind() == ErrorKind::NotFound && !end.is_empty() => {}
            Err(e) => {
                for (from, to) in moved.iter().rev() {
                    rename(to, from)?;
                }
                return Err(e);
            }
        }
    }
    Ok(())
}

/// A stable 64-bit FNV-1a hash.
pub fn hash(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// A message id's hash, so the file holds no ids and a reply is still recognised.
fn key_of(id: &str) -> i64 {
    i64::from_ne_bytes(hash(id).to_ne_bytes())
}

fn signed(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

fn unsigned(n: i64) -> u64 {
    u64::try_from(n).unwrap_or(0)
}

impl Store {
    /// Opens or makes the store, or `None` to try again next look; a newer file is left alone, only a non-database is set aside.
    pub fn open(file: &Path) -> Option<Self> {
        match Self::open_file(file) {
            Ok(Some(store)) => Some(store),
            Ok(None) => Self::in_memory(),
            Err(e) if not_a_store(&e) => {
                eprintln!("tokens: the reply store can't be read ({e}); it was set aside");
                // A log left behind would be read into the new store, so without the whole move there is none on disk.
                set_aside(file, |from, to| fs::rename(from, to))
                    .inspect_err(|e| eprintln!("tokens: it could not be set aside: {e}"))
                    .ok()
                    .and_then(|()| Self::open_file(file).ok().flatten())
                    .or_else(Self::in_memory)
            }
            Err(e) => {
                eprintln!(
                    "tokens: the reply store can't be opened now ({e}); counting waits for the next look"
                );
                None
            }
        }
    }

    fn open_file(file: &Path) -> rusqlite::Result<Option<Self>> {
        if let Some(dir) = file.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let connection = Connection::open(file)?;
        // Closing would delete the log of a store that turns out damaged or newer.
        connection.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
        // A store held by another program is tried again on the next look, so the card doesn't wait long for it.
        connection.busy_timeout(BUSY_WAIT)?;
        let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version > VERSION {
            return Ok(None);
        }
        // Counts can be read again from the chats, so a cheap commit matters more than surviving a power cut.
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        if version == 0 {
            connection.execute_batch(REPLIES)?;
            connection.execute_batch(FILES)?;
            connection.pragma_update(None, "user_version", VERSION)?;
        }
        connection.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, false)?;
        Ok(Some(Self { connection }))
    }

    fn in_memory() -> Option<Self> {
        let connection = Connection::open_in_memory().ok()?;
        connection.execute_batch(REPLIES).ok()?;
        connection.execute_batch(FILES).ok()?;
        Some(Self { connection })
    }

    /// How far each chat file was recorded by earlier runs.
    pub fn progress(&self) -> HashMap<PathBuf, Recorded> {
        let read = || -> rusqlite::Result<HashMap<PathBuf, Recorded>> {
            let mut query = self
                .connection
                .prepare("SELECT path, len, modified, offset FROM files")?;
            let rows = query.query_map([], |row| {
                Ok((
                    PathBuf::from(row.get::<_, String>(0)?),
                    Recorded {
                        len: unsigned(row.get(1)?),
                        modified: unsigned(row.get(2)?),
                        offset: unsigned(row.get(3)?),
                    },
                ))
            })?;
            rows.collect()
        };
        read().unwrap_or_else(|e| {
            eprintln!("tokens: could not read how far chats were recorded: {e}");
            HashMap::new()
        })
    }

    /// Records new replies and the files' new places in one commit; a kept reply stays with its first account and only grows.
    pub fn record(&mut self, batches: &[Batch]) -> rusqlite::Result<()> {
        let tx = self.connection.transaction()?;
        {
            let mut upsert = tx.prepare_cached(
                "INSERT INTO replies (id, account, at_ms, model, fast, input, output, cache_read, cache_write, cost)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                 ON CONFLICT (id) DO UPDATE SET
                    input = max(input, excluded.input),
                    output = max(output, excluded.output),
                    cache_read = max(cache_read, excluded.cache_read),
                    cache_write = max(cache_write, excluded.cache_write),
                    cost = CASE
                        WHEN cost IS NULL AND (excluded.input < input OR excluded.output < output
                            OR excluded.cache_read < cache_read OR excluded.cache_write < cache_write) THEN NULL
                        ELSE coalesce(max(cost, excluded.cost), excluded.cost, cost) END
                 WHERE account = excluded.account",
            )?;
            let mut place = tx.prepare_cached(
                "INSERT INTO files (path, len, modified, offset) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (path) DO UPDATE SET len = excluded.len, modified = excluded.modified, offset = excluded.offset",
            )?;
            for batch in batches {
                for (reply, cost) in &batch.replies {
                    upsert.execute(params![
                        key_of(&reply.id),
                        batch.account,
                        signed(reply.at_ms),
                        reply.model,
                        reply.fast,
                        signed(reply.tokens.input),
                        signed(reply.tokens.output),
                        signed(reply.tokens.cache_read),
                        signed(reply.tokens.cache_write),
                        cost,
                    ])?;
                }
                place.execute(params![
                    batch.path.to_string_lossy(),
                    signed(batch.recorded.len),
                    signed(batch.recorded.modified),
                    signed(batch.recorded.offset),
                ])?;
            }
        }
        tx.commit()
    }

    /// The price table this store's replies were last priced by; 0 for a store from before that was kept.
    pub fn priced_by(&self) -> rusqlite::Result<i32> {
        // The header's spare number, so a build that knows nothing of it still reads the file.
        self.connection
            .query_row("PRAGMA application_id", [], |row| row.get(0))
    }

    pub fn set_priced_by(&self, mark: i32) -> rusqlite::Result<()> {
        self.connection.pragma_update(None, "application_id", mark)
    }

    /// The models, each with whether in fast mode, that have replies with no price.
    pub fn unpriced(&self) -> rusqlite::Result<HashSet<(String, bool)>> {
        self.connection
            .prepare("SELECT DISTINCT model, fast FROM replies WHERE cost IS NULL")?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect()
    }

    /// Gives kept replies that have no price theirs, and changes nothing else; how many got one.
    pub fn price(&mut self, replies: &[(Reply, f64)]) -> rusqlite::Result<usize> {
        let tx = self.connection.transaction()?;
        let mut priced = 0;
        {
            // A copied chat can hold a reply half written, whose price would be too low, so only the version counted here gives one.
            let mut update = tx.prepare_cached(
                "UPDATE replies SET cost = ?2 WHERE id = ?1 AND cost IS NULL
                    AND input = ?3 AND output = ?4 AND cache_read = ?5 AND cache_write = ?6",
            )?;
            for (reply, cost) in replies {
                priced += update.execute(params![
                    key_of(&reply.id),
                    cost,
                    signed(reply.tokens.input),
                    signed(reply.tokens.output),
                    signed(reply.tokens.cache_read),
                    signed(reply.tokens.cache_write),
                ])?;
            }
        }
        tx.commit()?;
        Ok(priced)
    }

    /// Forgets the places of chat files that are gone; their replies stay.
    pub fn forget(&mut self, paths: &[PathBuf]) -> rusqlite::Result<()> {
        let tx = self.connection.transaction()?;
        {
            let mut delete = tx.prepare_cached("DELETE FROM files WHERE path = ?1")?;
            for path in paths {
                delete.execute([path.to_string_lossy()])?;
            }
        }
        tx.commit()
    }

    /// Each account's totals per model in one pass: from `month_ms`, split where the week and today start, up to `end_ms`.
    pub fn totals(
        &self,
        month_ms: u64,
        week_ms: u64,
        today_ms: u64,
        end_ms: u64,
    ) -> rusqlite::Result<Vec<Total>> {
        let mut query = self.connection.prepare_cached(
            "SELECT account, model, fast,
                    CASE WHEN at_ms >= ?3 THEN 0 WHEN at_ms >= ?2 THEN 1 ELSE 2 END AS band,
                    sum(input), sum(output), sum(cache_read), sum(cache_write),
                    CASE WHEN count(cost) = count(*) THEN sum(cost) END
             FROM replies WHERE at_ms >= ?1 AND at_ms < ?4
             GROUP BY account, model, fast, band",
        )?;
        let rows = query.query_map(
            params![
                signed(month_ms),
                signed(week_ms),
                signed(today_ms),
                signed(end_ms)
            ],
            |row| {
                let band = match row.get::<_, i64>(3)? {
                    0 => Band::Today,
                    1 => Band::Week,
                    _ => Band::Month,
                };
                Ok(Total {
                    account: row.get(0)?,
                    model: row.get(1)?,
                    fast: row.get(2)?,
                    band,
                    tokens: Tokens {
                        input: unsigned(row.get(4)?),
                        output: unsigned(row.get(5)?),
                        cache_read: unsigned(row.get(6)?),
                        cache_write: unsigned(row.get(7)?),
                    },
                    cost: row.get(8)?,
                })
            },
        )?;
        rows.collect()
    }

    /// Drops replies from before `before_ms`; how many went.
    pub fn prune(&mut self, before_ms: u64) -> rusqlite::Result<usize> {
        self.connection
            .execute("DELETE FROM replies WHERE at_ms < ?1", [signed(before_ms)])
    }

    /// Leaves the store as a build with no price for `model` wrote it.
    #[cfg(test)]
    pub fn unprice(&self, model: &str, mark: i32) {
        self.connection
            .execute("UPDATE replies SET cost = NULL WHERE model = ?1", [model])
            .unwrap();
        self.set_priced_by(mark).unwrap();
    }

    #[cfg(test)]
    pub fn break_writes(&self) {
        self.connection.execute_batch("DROP TABLE replies").unwrap();
    }

    #[cfg(test)]
    pub fn mend_writes(&self) {
        self.connection.execute_batch(REPLIES).unwrap();
    }

    #[cfg(test)]
    pub fn owner_of(&self, id: &str) -> Option<AccountId> {
        use rusqlite::OptionalExtension;
        self.connection
            .query_row(
                "SELECT account FROM replies WHERE id = ?1",
                [key_of(id)],
                |row| row.get(0),
            )
            .optional()
            .ok()
            .flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::testdir::TestDir;

    #[test]
    fn a_set_aside_that_fails_or_is_cut_short_keeps_the_stores_own_log() {
        let dir = TestDir::new();
        let at = |name: &str| dir.path().join(name);
        let read = |name: &str| fs::read_to_string(at(name)).ok();
        let file = at("usage.db");
        for (name, text) in [
            ("usage.db", "broken"),
            ("usage.db-wal", "log"),
            ("usage.db.unreadable", "older"),
            ("usage.db.unreadable-wal", "older log"),
        ] {
            fs::write(at(name), text).unwrap();
        }

        let locked = set_aside(&file, |from, to| {
            if from == file {
                return Err(ErrorKind::PermissionDenied.into());
            }
            fs::rename(from, to)
        });
        assert!(locked.is_err());
        assert_eq!(read("usage.db-wal").as_deref(), Some("log"));
        assert_eq!(read("usage.db").as_deref(), Some("broken"));

        // The app ended after the log had moved.
        fs::rename(at("usage.db-wal"), at("usage.db.unreadable-wal")).unwrap();
        set_aside(&file, |from, to| fs::rename(from, to)).unwrap();
        assert_eq!(read("usage.db.unreadable").as_deref(), Some("broken"));
        assert_eq!(read("usage.db.unreadable-wal").as_deref(), Some("log"));
        assert!(!file.exists());
    }
}
