//! Brings over `checklists.json`, where 1.3.0 kept one list per tab.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use serde::Deserialize;

use crate::checklist::book::{Book, Key};
use crate::checklist::list::List;
use crate::checklist::store;
use crate::saved::{Saved, TabId, set_aside};

pub const OLD_FILE: &str = "checklists.json";
const VERSION: u64 = 1;

#[derive(Deserialize)]
struct Old {
    version: u64,
    tabs: BTreeMap<TabId, List>,
}

/// Each tab's list waits with the tab, until the chat saved for the tab takes it.
fn parse(bytes: &[u8]) -> Option<Book> {
    let old: Old = serde_json::from_slice(bytes).ok()?;
    if old.version != VERSION || !old.tabs.values().all(List::is_whole) {
        return None;
    }
    let mut book = Book::default();
    // Above every number a chat may still remember, also those of items that are gone.
    let next_id = old.tabs.values().map(|list| list.next_id).max();
    for (tab, list) in old.tabs {
        book.put(Key::Tab(tab), list);
    }
    book.next_id = next_id.unwrap_or(1);
    Some(book)
}

/// Deletes the file, since a copy would keep what the user removes from a list later.
fn delete(path: &Path, saved: &Saved) {
    // What is left undone here is done at the next start.
    if let Err(e) = fs::remove_file(path) {
        eprintln!("checklists: the old file is still there: {}", e.kind());
    } else if let Err(e) = saved.in_db(|db| store::import_done(db)) {
        eprintln!("checklists: {e}");
    }
}

/// Puts the old file's lists in `book` and the database, or the file aside; `Err` says why checklists are off.
pub fn bring_over(
    path: &Path,
    saved: &Saved,
    tabs_are_saved: bool,
    book: &mut Book,
) -> Result<Option<String>, String> {
    let failed =
        || "Checklists are off, because the old ones could not be brought over.".to_owned();
    let imported = saved
        .in_db(|db| store::is_imported(db))
        .map_err(|_| failed())?;
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            if imported && let Err(e) = saved.in_db(|db| store::import_done(db)) {
                eprintln!("checklists: {e}");
            }
            return Ok(None);
        }
        Err(e) => {
            eprintln!("checklists: could not read the old file: {}", e.kind());
            return Err(failed());
        }
    };
    if imported {
        delete(path, saved);
        return Ok(None);
    }
    let why = match parse(&bytes) {
        Some(old) if tabs_are_saved && *book == Book::default() => {
            saved.in_db(|db| store::import(db, &old)).map_err(|e| {
                eprintln!("checklists: {e}");
                failed()
            })?;
            *book = old;
            delete(path, saved);
            return Ok(None);
        }
        Some(_) if tabs_are_saved => "An old file of checklists was left out.",
        Some(_) => "Your saved tabs are gone, so the checklists start empty.",
        None => "The saved checklists could not be read, so they start empty.",
    };
    match set_aside(path) {
        Ok(kept) => Ok(Some(format!("{why} The old file is kept as {kept}."))),
        Err(e) => {
            eprintln!("checklists: could not set the old file aside: {}", e.kind());
            Err(failed())
        }
    }
}
