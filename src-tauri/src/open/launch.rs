use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

use crate::accounts::{AccountId, Accounts};
use crate::findchat::{self, Held};
use crate::open::shell::{arguments, checked, own_arguments, say};
use crate::open::{
    BAD_USAGE, Checked, Command, MISSED, Spec, Target, opening, parse, pipe, resolve, usage_for,
};
use crate::pty::PtyManager;
use crate::saved::{Saved, TabId};
use crate::sessions::procs::is_running;
use crate::sessions::{ChatId, Cli};
use crate::{agy_chat, agy_wrapper, wrapper};

/// Tells the page where a chat typed with `claude --resume <id>` is: open in another tab, or on another account.
const CHAT_ELSEWHERE: &str = "chat-elsewhere";

/// The last tab asked for, held until the page takes it, so a request made while it loads is kept.
#[derive(Default)]
pub struct Pending(Mutex<Option<Target>>);

impl Pending {
    fn slot(&self) -> MutexGuard<'_, Option<Target>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Answers `cerberus open` before any window, and exits unless this process should become the app.
pub fn from_command_line(identifier: &str) -> Command {
    match checked(identifier, &own_arguments()) {
        Checked::Run(command, note) => {
            if let Some(note) = note {
                say(0, &note);
            }
            command
        }
        Checked::Exit(code, message) => {
            say(code, &message);
            std::process::exit(code)
        }
    }
}

/// Points the page at the tab `spec` names in the live tree, and says what it opened or why nothing matched.
fn show(app: &AppHandle, spec: &Spec) -> Result<String, String> {
    let saved = app
        .try_state::<Saved>()
        .ok_or("the saved tabs are not loaded yet")?;
    let loaded = saved.load().map_err(|e| e.to_string())?;
    let found = resolve(&loaded.tree, spec).map_err(|miss| miss.to_string())?;
    if let Some(pending) = app.try_state::<Pending>() {
        *pending.slot() = Some(found.target());
    }
    // Fails only once the window is gone, and then nobody is left to show the tab.
    let _ = app.emit("open-request", ());
    Ok(opening(&found))
}

/// Brings the window to the front, out of the taskbar or Dock.
pub fn focus<R: Runtime>(app: &AppHandle<R>) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    // Each fails only while the window is closing, and then there is nothing to bring forward.
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
}

/// Shows a request this process was started with, once the saved tree is loaded.
pub fn request(app: &AppHandle, spec: &Spec) {
    // The command line already checked the name, and a miss now has nobody to tell.
    let _ = show(app, spec);
}

/// Runs in the first app for each later launch, which exits once this returns.
pub fn on_second_launch(app: &AppHandle, args: Vec<String>, _cwd: String) {
    if let Some(Command::Open(spec)) = parse(&arguments(args.into_iter())) {
        let _ = show(app, &spec);
    }
    focus(app);
}

fn answer(app: &AppHandle, args: &[String]) -> (i32, String) {
    if let Some(answer) = wrapper_answer(app, args) {
        return answer;
    }
    let Some(Command::Open(spec)) = parse(args) else {
        let tree = || Some(app.try_state::<Saved>()?.load().ok()?.tree);
        return (BAD_USAGE, usage_for(args, tree));
    };
    match show(app, &spec) {
        Ok(opened) => {
            focus(app);
            (0, opened)
        }
        Err(why) => (MISSED, why),
    }
}

/// A shell tab's `claude` or `agy` wrapper: notes that it started, or opens a chat its account doesn't have; `None` for anything else.
fn wrapper_answer(app: &AppHandle, args: &[String]) -> Option<(i32, String)> {
    let [kind, tab, value] = args else {
        return None;
    };
    let tab: TabId = tab.parse().ok()?;
    if kind == wrapper::STARTED {
        app.state::<wrapper::Wrapped>()
            .started(tab, value.parse().ok()?);
        return Some((0, String::new()));
    }
    if kind == agy_wrapper::STARTED {
        let mut parts = value.splitn(3, ' ');
        let pid = parts.next()?.parse().ok()?;
        let continued = parts.next()? == "1";
        let cwd = parts.next()?;
        let cwd = Some(cwd.to_owned()).filter(|cwd| std::path::Path::new(cwd).is_dir());
        let Some(follower) = app.state::<agy_chat::Shells>().of(tab) else {
            return Some((MISSED, String::new()));
        };
        let followed = follower.typed(pid, continued, cwd, is_running);
        return Some((if followed { 0 } else { MISSED }, String::new()));
    }
    if kind == agy_wrapper::SLOW {
        if let Some(follower) = app.state::<agy_chat::Shells>().of(tab) {
            follower.too_slow();
        }
        return Some((0, String::new()));
    }
    let resumed = match kind.as_str() {
        wrapper::RESUME_HERE => Some(Cli::Claude),
        agy_wrapper::RESUME_HERE => Some(Cli::Agy),
        _ => None,
    };
    if let Some(cli) = resumed {
        let (pid, id) = value.split_once(' ')?;
        let chat = ChatId::new(cli, id);
        let Some(open) = open_here(app, tab, &chat, pid.parse().ok()?) else {
            // Free, so the wrapper goes on and runs the CLI.
            return Some((MISSED, String::new()));
        };
        return Some(show_elsewhere(app, switched_to(open)));
    }
    if kind != wrapper::RESUME {
        return None;
    }
    let held = match findchat::app::holder_of(app, value) {
        Ok(Some(held)) => held,
        Ok(None) => {
            return Some((
                MISSED,
                "That chat is not in any account's folder.".to_owned(),
            ));
        }
        // Not looked at, so the wrapper runs `claude` itself, which says whether it has the chat.
        Err(_) => return Some((MISSED, String::new())),
    };
    Some(match elsewhere(app, tab, value, &held) {
        Some(found) => show_elsewhere(app, found),
        // On this tab's own account after all: the wrapper runs `claude` itself.
        None => (MISSED, String::new()),
    })
}

fn show_elsewhere(app: &AppHandle, (said, shown): (String, Elsewhere)) -> (i32, String) {
    if let Err(e) = app.emit(CHAT_ELSEWHERE, shown) {
        return (MISSED, format!("could not show where the chat is: {e}"));
    }
    focus(app);
    (0, said)
}

fn switched_to(tab: TabId) -> (String, Elsewhere) {
    let said = "It's open in another tab. Switched to it.".to_owned();
    (said, Elsewhere::Open { tab })
}

/// Another tab that has the chat open; with none, the chat is held for the CLI process `pid` is about to start.
fn open_here(app: &AppHandle, tab: TabId, chat: &ChatId, pid: u32) -> Option<TabId> {
    let saved = app.state::<Saved>();
    let on_it = findchat::app::open_chats(app, chat.cli)
        .get(&chat.id.to_ascii_lowercase())
        .copied()
        // An ended chat's tab runs only a shell, so the chat can go on here.
        .filter(|&other| other != tab && !saved.is_ended(other));
    on_it.or_else(|| app.state::<PtyManager>().expect(tab, chat, pid).err())
}

/// What the page shows for a chat another tab or account has, and what the shell prints.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Elsewhere {
    /// Another tab has it open, and the page switches to that tab.
    Open { tab: TabId },
    /// Another account holds it; `tab` asked, and its bar offers the move.
    #[serde(rename_all = "camelCase")]
    Account {
        tab: TabId,
        id: String,
        from: AccountId,
        text: String,
        move_label: String,
    },
}

fn elsewhere(app: &AppHandle, tab: TabId, id: &str, held: &Held) -> Option<(String, Elsewhere)> {
    // The asking tab's own chat is not in another tab; its copy is on another account, which the move below brings.
    if let Some(open) = held.open_in.filter(|&open| open != tab) {
        return Some(switched_to(open));
    }
    let from = held.account?;
    let own = app.state::<Saved>().tab(tab)?.account;
    if own == Some(from) {
        return None;
    }
    let accounts = app.state::<Accounts>().load().ok()?.accounts;
    let name = |id: AccountId| accounts.iter().find(|a| a.id == id).map(|a| a.name.clone());
    let from_name = name(from)?;
    let to_name = own
        .and_then(name)
        .unwrap_or_else(|| "this tab's account".to_owned());
    let text = format!("That chat is on {from_name}.");
    let move_label = format!("Move it to {to_name}");
    let said = format!("{text} To resume it here, use {move_label} above.");
    Some((
        said,
        Elsewhere::Account {
            tab,
            id: id.to_ascii_lowercase(),
            from,
            text,
            move_label,
        },
    ))
}

/// Lets `cerberus open` resolve against the live tree, which can be up to a save delay ahead of the file.
pub fn listen(app: &AppHandle) {
    let handle = app.clone();
    let name = pipe::name(&app.config().identifier);
    if let Err(e) = pipe::serve(&name, move |args| answer(&handle, args)) {
        eprintln!("cerberus open will read the saved file instead of this window: {e}");
    }
}

#[tauri::command]
pub fn open_take(pending: State<'_, Pending>) -> Option<Target> {
    pending.slot().take()
}
