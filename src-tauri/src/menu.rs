use tauri::{Builder, Runtime};

/// Cmd+C, Cmd+V and Cmd+Q reach a macOS webview only through a menu, and Tauri's own binds Cmd+W to Close Window.
#[cfg(target_os = "macos")]
pub fn with_app_menu<R: Runtime>(builder: Builder<R>) -> Builder<R> {
    builder.menu(app_menu).on_menu_event(|app, event| {
        if event.id() == QUIT {
            use tauri::Manager;
            // Closed as its button does, so quitting asks before it ends work.
            let closing = app
                .get_webview_window("main")
                .is_some_and(|window| window.close().is_ok());
            if !closing {
                app.exit(0);
            }
        }
        if event.id() == SHORTCUTS {
            use tauri::Emitter;
            // Fails only once the window is gone, and then there is no sheet to show.
            let _ = app.emit("show-shortcuts", ());
        }
        for (item, shows) in [(UPDATES, "check-updates"), (SETTINGS, "show-settings")] {
            if event.id() == item {
                use tauri::Emitter;
                // The menu works while the window is in the Dock, where nobody would see the page.
                crate::open::launch::focus(app);
                let _ = app.emit(shows, ());
            }
        }
    })
}

#[cfg(target_os = "macos")]
const SHORTCUTS: &str = "shortcuts";

#[cfg(target_os = "macos")]
const UPDATES: &str = "check-updates";

#[cfg(target_os = "macos")]
const SETTINGS: &str = "settings";

/// Cerberus's own item, since the system's ends the app with no chance to ask.
#[cfg(target_os = "macos")]
const QUIT: &str = "quit-app";

/// The items whose keys the webview sets, so the menu never keeps a default the user changed.
#[cfg(target_os = "macos")]
struct KeyedItems<R: Runtime> {
    settings: KeyedItem<R>,
    shortcuts: KeyedItem<R>,
    quit: KeyedItem<R>,
}

#[cfg(target_os = "macos")]
struct KeyedItem<R: Runtime> {
    item: tauri::menu::MenuItem<R>,
    menu: tauri::menu::Submenu<R>,
}

#[cfg(target_os = "macos")]
impl<R: Runtime> KeyedItem<R> {
    fn set_keys(&self, keys: Option<String>) -> tauri::Result<()> {
        let clear = keys.is_none();
        self.item.set_accelerator(keys)?;
        if !clear {
            return Ok(());
        }
        // muda leaves the old keys on the native item when given none; one put back in its menu is made anew, without them.
        let items = self.menu.items()?;
        let Some(at) = items.iter().position(|item| item.id() == self.item.id()) else {
            return Ok(());
        };
        self.menu.remove(&self.item)?;
        self.menu.insert(&self.item, at)
    }
}

/// `None` takes an item's keys away, as while the shortcut sheet waits for new ones, so the page sees them.
#[tauri::command]
pub fn set_menu_keys(
    app: tauri::AppHandle,
    settings: Option<String>,
    shortcuts: Option<String>,
    quit: Option<String>,
) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        use tauri::Manager;
        let Some(items) = app.try_state::<KeyedItems<tauri::Wry>>() else {
            return Ok(());
        };
        let changes = [
            (&items.settings, settings),
            (&items.shortcuts, shortcuts),
            (&items.quit, quit),
        ];
        // Every item is set before an error is returned, or one failure would leave Quit without its keys.
        let set = changes.map(|(item, keys)| item.set_keys(keys));
        set.into_iter()
            .collect::<tauri::Result<()>>()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, settings, shortcuts, quit);
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub fn with_app_menu<R: Runtime>(builder: Builder<R>) -> Builder<R> {
    builder
}

#[cfg(target_os = "macos")]
fn app_menu<R: Runtime>(app: &tauri::AppHandle<R>) -> tauri::Result<tauri::menu::Menu<R>> {
    use tauri::Manager;
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem as Item, Submenu};
    let name = app.package_info().name.clone();
    let quit = MenuItem::with_id(app, QUIT, format!("Quit {name}"), true, Some("Cmd+Q"))?;
    let updates = MenuItem::with_id(app, UPDATES, "Check for Updates…", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, SETTINGS, "Settings…", true, None::<&str>)?;
    let app_items = Submenu::with_items(
        app,
        name,
        true,
        &[
            &Item::about(app, None, None)?,
            &updates,
            &Item::separator(app)?,
            &settings,
            &Item::separator(app)?,
            &Item::hide(app, None)?,
            &Item::hide_others(app, None)?,
            &Item::separator(app)?,
            &quit,
        ],
    )?;
    let edit = Submenu::with_items(
        app,
        "Edit",
        true,
        &[
            &Item::undo(app, None)?,
            &Item::redo(app, None)?,
            &Item::separator(app)?,
            &Item::cut(app, None)?,
            &Item::copy(app, None)?,
            &Item::paste(app, None)?,
            &Item::select_all(app, None)?,
        ],
    )?;
    let window = Submenu::with_items(
        app,
        "Window",
        true,
        &[&Item::minimize(app, None)?, &Item::maximize(app, None)?],
    )?;
    let shortcuts = MenuItem::with_id(app, SHORTCUTS, "Keyboard Shortcuts", true, None::<&str>)?;
    let help = Submenu::with_items(app, "Help", true, &[&shortcuts])?;
    app.manage(KeyedItems {
        settings: KeyedItem {
            item: settings,
            menu: app_items.clone(),
        },
        shortcuts: KeyedItem {
            item: shortcuts,
            menu: help.clone(),
        },
        quit: KeyedItem {
            item: quit,
            menu: app_items.clone(),
        },
    });
    Menu::with_items(app, &[&app_items, &edit, &window, &help])
}
