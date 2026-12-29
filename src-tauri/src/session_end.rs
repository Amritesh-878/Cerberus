//! Windows asks each window before a shutdown or sign-out ends the session, before it closes the tab programs.

use std::sync::OnceLock;

use tauri::{AppHandle, Manager};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{WM_ENDSESSION, WM_QUERYENDSESSION};

use crate::quit;
use crate::saved::Saved;

static APP: OnceLock<AppHandle> = OnceLock::new();

#[derive(Debug, PartialEq, Eq)]
enum Ending {
    Asked,
    CalledOff,
}

fn ending(message: u32, wparam: WPARAM) -> Option<Ending> {
    match message {
        WM_QUERYENDSESSION => Some(Ending::Asked),
        // `FALSE` means another program or the user stopped the shutdown.
        WM_ENDSESSION if wparam == 0 => Some(Ending::CalledOff),
        _ => None,
    }
}

/// From the main thread, which owns the window; without it a shutdown can still save a chat as ended.
pub fn watch(app: &AppHandle) {
    let Some(hwnd) = app
        .get_webview_window("main")
        .and_then(|window| window.hwnd().ok())
    else {
        eprintln!("a shutdown may end chats: no window to watch");
        return;
    };
    let _ = APP.set(app.clone());
    // SAFETY: the window belongs to this thread and outlives the subclass, which Windows removes with it.
    let watching = unsafe { SetWindowSubclass(hwnd.0.cast(), Some(on_message), 1, 0) };
    if watching == 0 {
        eprintln!("a shutdown may end chats: the window can't be watched");
    }
}

unsafe extern "system" fn on_message(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if let Some(app) = APP.get() {
        match ending(message, wparam) {
            Some(Ending::Asked) => {
                app.state::<Saved>().quit();
                quit::save_typed_soon(app);
            }
            Some(Ending::CalledOff) => app.state::<Saved>().stay(),
            None => {}
        }
    }
    // SAFETY: the arguments are the ones Windows passed in, handed on unchanged.
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_ending_quits_and_a_shutdown_called_off_stays() {
        assert_eq!(ending(WM_QUERYENDSESSION, 0), Some(Ending::Asked));
        assert_eq!(ending(WM_ENDSESSION, 0), Some(Ending::CalledOff));
        assert_eq!(ending(WM_ENDSESSION, 1), None);
        assert_eq!(ending(0x0010, 0), None);
    }
}
