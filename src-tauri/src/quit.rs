//! Closing the window ends every tab, so it asks first when that would end work.

use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager, Window, WindowEvent};

use crate::work;

/// The page's event with what a close would end.
const ASK: &str = "window-close";
/// A page that shows no question for this long is stuck, and the next close goes through.
const ANSWER_LIMIT: Duration = Duration::from_secs(3);

/// When the window was first asked to close with no question shown since.
#[derive(Default)]
pub struct Quit(Mutex<Option<Instant>>);

impl Quit {
    /// Whether this close may go through without asking.
    fn asked(&self, now: Instant) -> bool {
        let mut first = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let first = *first.get_or_insert(now);
        now.duration_since(first) >= ANSWER_LIMIT
    }

    fn shown(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

pub fn on_window_event(window: &Window, event: &WindowEvent) {
    let WindowEvent::CloseRequested { api, .. } = event else {
        return;
    };
    let app = window.app_handle();
    if app.state::<Quit>().asked(Instant::now()) {
        return;
    }
    api.prevent_close();
    let asking = app.clone();
    // Off the main thread, since looking for running commands walks processes.
    if thread::Builder::new().spawn(move || ask(&asking)).is_err() {
        end(app);
    }
}

fn ask(app: &AppHandle) {
    let under_way = work::under_way(app, None);
    if under_way.is_empty() || app.emit(ASK, under_way).is_err() {
        end(app);
        return;
    }
    // A close from the taskbar can reach a minimized window, whose question nobody would see.
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn end(app: &AppHandle) {
    let closed = app
        .get_webview_window("main")
        .is_some_and(|window| window.destroy().is_ok());
    if !closed {
        app.exit(0);
    }
}

/// The question is on screen, so a second close asks again rather than going through.
#[tauri::command]
pub fn window_close_shown(quit: tauri::State<'_, Quit>) {
    quit.shown();
}

/// The user chose to end what runs and close.
#[tauri::command]
pub fn window_close_now(app: AppHandle) {
    end(&app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_close_goes_through_only_when_no_question_came_up_in_time() {
        let quit = Quit::default();
        let start = Instant::now();
        assert!(!quit.asked(start));
        assert!(
            !quit.asked(start + Duration::from_millis(200)),
            "a double click is one close"
        );
        assert!(quit.asked(start + ANSWER_LIMIT), "the page is stuck");

        quit.shown();
        assert!(!quit.asked(start + ANSWER_LIMIT));
    }
}
