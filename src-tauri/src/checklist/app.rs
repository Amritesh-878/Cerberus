//! The app's side of checklists: where they start, what the page hears, and its commands.

use std::path::Path;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::blocking::blocking;
use crate::checklist::list::{Change, Item};
use crate::checklist::{ChecklistError, Checklists, FILE_NAME, Tabs, View};
use crate::saved::{Saved, TabId};

#[derive(Clone, Serialize)]
struct Changed<'a> {
    tab: TabId,
    items: &'a [Item],
}

/// `had_tabs` is whether a tabs file was there before `saved` opened it.
pub fn open(app: &AppHandle, config_dir: &Path, saved: &Saved, had_tabs: bool) -> Checklists {
    let tabs = match saved.load() {
        Err(_) => Tabs::Unavailable,
        Ok(loaded) if loaded.notice.is_some() || !had_tabs => Tabs::StartedOver,
        Ok(loaded) => Tabs::Saved(loaded.tree.tabs.iter().map(|t| t.id).collect()),
    };
    let (now, shown) = (saved.clone(), app.clone());
    let lists = Checklists::open(
        &config_dir.join(FILE_NAME),
        &tabs,
        move |tab| now.tab(tab).is_some(),
        move |tab, items| {
            // Fails only once the window is gone, and then nobody is left to show it.
            let _ = shown.emit("checklist", Changed { tab, items });
        },
    );
    let app = app.clone();
    saved.when_on_disk(move |tabs| {
        // Not there yet for a save during the start.
        if let Some(lists) = app.try_state::<Checklists>() {
            lists.keep(tabs);
        }
    });
    lists
}

#[tauri::command]
pub async fn checklists_view(app: AppHandle) -> View {
    blocking(move || app.state::<Checklists>().view()).await
}

#[tauri::command]
pub async fn checklist_change(
    app: AppHandle,
    tab: TabId,
    change: Change,
) -> Result<(), ChecklistError> {
    blocking(move || app.state::<Checklists>().by_user(tab, &change)).await
}
