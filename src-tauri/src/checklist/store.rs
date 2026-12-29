//! The checklists in the saved tabs' database.

use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::checklist::book::{Book, Kept, Key};
use crate::checklist::days::Clock;
use crate::checklist::list::List;
use crate::checklist::notes::Notes;
use crate::saved::TabId;
use crate::sessions::is_session_id;

const NEXT_ID: &str = "checklist_next_id";
const HIGH_DAY: &str = "checklist_high_day";
const LAST_DAY: &str = "checklist_last_day";
/// Set while an imported file may still be there, so it is never imported twice.
const IMPORTED: &str = "checklists_imported";

fn number(connection: &Connection, key: &str) -> rusqlite::Result<Option<u32>> {
    connection
        .query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| {
            row.get(0)
        })
        .optional()
}

fn set_number(connection: &Connection, key: &str, value: u32) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

fn columns(key: &Key) -> (Option<&str>, Option<TabId>) {
    match key {
        Key::Chat(chat) => (Some(chat), None),
        Key::Tab(tab) => (None, Some(*tab)),
    }
}

/// `None` when a row is not one this app could have written.
pub fn load(connection: &Connection) -> rusqlite::Result<Option<Book>> {
    let next_id = number(connection, NEXT_ID)?.unwrap_or(1);
    let clock = Clock {
        high: number(connection, HIGH_DAY)?.unwrap_or(0),
        last: number(connection, LAST_DAY)?.unwrap_or(0),
    };
    let rows = connection
        .prepare("SELECT chat, tab, closed, items, notes FROM checklists")?
        .query_map([], |row| {
            let whose: (Option<String>, Option<TabId>) = (row.get(0)?, row.get(1)?);
            let texts: (String, String) = (row.get(3)?, row.get(4)?);
            Ok((whose, row.get(2)?, texts))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut lists = BTreeMap::new();
    for (whose, closed, (items, notes)) in rows {
        let key = match whose {
            (Some(chat), None) if is_session_id(&chat) => Key::Chat(chat),
            (None, Some(tab)) => Key::Tab(tab),
            _ => return Ok(None),
        };
        let Ok(items) = serde_json::from_str(&items) else {
            return Ok(None);
        };
        let Some(list) = (List { next_id, items }).restored() else {
            return Ok(None);
        };
        let kept = Kept {
            items: list.items,
            notes: Notes::restored(&notes),
            closed,
        };
        lists.insert(key, kept);
    }
    Ok(Some(Book {
        next_id,
        clock,
        lists,
    }))
}

/// Writes what differs, so the lists nobody touched are not written again.
fn write_in(tx: &Transaction<'_>, disk: &Book, book: &Book) -> rusqlite::Result<()> {
    for (key, _) in disk
        .lists
        .iter()
        .filter(|(key, kept)| book.lists.get(key) != Some(kept))
    {
        let (chat, tab) = columns(key);
        tx.execute(
            "DELETE FROM checklists WHERE chat IS ?1 AND tab IS ?2",
            params![chat, tab],
        )?;
    }
    for (key, kept) in book
        .lists
        .iter()
        .filter(|(key, kept)| disk.lists.get(key) != Some(kept))
    {
        let (chat, tab) = columns(key);
        let items = serde_json::to_string(&kept.items)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))?;
        tx.execute(
            "INSERT INTO checklists (chat, tab, closed, items, notes) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![chat, tab, kept.closed, items, kept.notes.as_str()],
        )?;
    }
    set_number(tx, NEXT_ID, book.next_id)?;
    set_number(tx, HIGH_DAY, book.clock.high)?;
    set_number(tx, LAST_DAY, book.clock.last)
}

/// Turns what the file holds from `disk` into `book`, all or nothing.
pub fn write(connection: &mut Connection, disk: &Book, book: &Book) -> rusqlite::Result<()> {
    let tx = connection.transaction()?;
    write_in(&tx, disk, book)?;
    tx.commit()
}

/// The lists of an old file, together with the note that they are in.
pub fn import(connection: &mut Connection, book: &Book) -> rusqlite::Result<()> {
    let tx = connection.transaction()?;
    write_in(&tx, &Book::default(), book)?;
    set_number(&tx, IMPORTED, 1)?;
    tx.commit()
}

pub fn is_imported(connection: &Connection) -> rusqlite::Result<bool> {
    Ok(number(connection, IMPORTED)?.is_some())
}

/// The old file is gone, so one that turns up later is not taken for it.
pub fn import_done(connection: &Connection) -> rusqlite::Result<()> {
    connection
        .execute("DELETE FROM meta WHERE key = ?1", [IMPORTED])
        .map(|_| ())
}
