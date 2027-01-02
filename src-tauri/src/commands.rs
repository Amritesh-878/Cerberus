use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, mpsc};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::ipc::{Channel, InvokeResponseBody, IpcResponse};
use tauri::{AppHandle, Manager, State};

use crate::accounts::{
    AccountId, Accounts, AccountsError, AuthState, AuthStatus, Candidate, Deletes, LoginFacts,
    PanelPrefs, Profiles, Removal, SavedKeys, SetupStep, SignIn, Unread,
};
use crate::agy::Settings;
use crate::agy_chat::{self, Follower, Start, Told, Typed};
use crate::blocking::blocking;
use crate::bridge::Bridge;
use crate::bridge::spawn::Server;
use crate::checklist::Checklists;
use crate::cli_link::{self, LinkError, Linked};
use crate::findchat::app::tab_with;
use crate::handover::{
    ContinueError, LAST_LOOK_WAIT, RunningTabs, continue_chat, move_to_folder, reopen_chat,
    take_chat,
};
use crate::live::agy::{AgentState, Fill, Word};
use crate::live::{HearAgy, Live};
use crate::programs::{
    AGY_UPDATE, Finder, Kind, PathQuoting, ProgramChoice, kind_of, pick_shell, quoting_of,
};
use crate::pty::{Exit, Owner, PtyError, PtyManager, Runs, SessionId, SpawnRequest};
use crate::saved::{EnvEdit, EnvError, Loaded, Saved, SavedTree, TabId, TreeError};
use crate::sessions::procs::Probes;
use crate::sessions::shell::{HandChat, Keeper, Report, Shell, watch_shell};
use crate::sessions::{
    ChatId, Cli, Resume, TabState, Watched, add_dir_args, agy_continues, chat_ended, plan_agy,
    plan_resume, watch,
};
use crate::suggestions::Suggestions;
use crate::work::{Doing, Doings};
use crate::{agy_wrapper, bash, wrapper};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Exited {
    exit_code: Option<u32>,
    /// A Claude tab's chat ended by itself, not by Cerberus stopping it, so the tab becomes a shell.
    ended: bool,
}

/// The program's output stopped while it still runs, so the tab can only start it again.
#[derive(Serialize)]
struct Lost {
    lost: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Spawned {
    id: SessionId,
    resume: Resume,
    /// For the program that started, which after an ended chat is the shell.
    quoting: PathQuoting,
}

#[derive(Debug, thiserror::Error)]
pub enum SpawnError {
    #[error(transparent)]
    Accounts(#[from] AccountsError),
    #[error(transparent)]
    Pty(#[from] PtyError),
    #[error("the chat ended, and no shell is installed to open in its place")]
    NoShell,
}

/// Why Resume chat could not bring the tab's chat back.
#[derive(Debug, thiserror::Error)]
pub enum ResumeError {
    #[error("No chat saved for this tab")]
    NoChat,
}

impl Serialize for ResumeError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl Serialize for SpawnError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

#[tauri::command]
pub async fn list_programs() -> Vec<ProgramChoice> {
    blocking(move || Finder::from_env().choices()).await
}

/// The command that updates an installed `agy` too old for Cerberus to follow its chats; `None` for any other.
#[tauri::command]
pub async fn agy_update() -> Option<&'static str> {
    blocking(|| {
        let agy = Finder::from_env().agy()?;
        (crate::agy::settings(&agy) == Settings::TooOld).then_some(AGY_UPDATE)
    })
    .await
}

/// Whether the installed `agy` can open its own search of what was said in its chats.
#[tauri::command]
pub async fn agy_searches() -> bool {
    blocking(|| {
        Finder::from_env()
            .agy()
            .is_some_and(|agy| crate::agy::searches_chats(&agy))
    })
    .await
}

/// Output arrives on `events` as raw bytes, then `{ state }`, `{ exitCode, ended }` or `{ lost }` as the program goes.
#[tauri::command]
pub async fn pty_spawn(
    app: AppHandle,
    mut request: SpawnRequest,
    account: Option<AccountId>,
    tab: Option<TabId>,
    events: Channel<InvokeResponseBody>,
) -> Result<Spawned, SpawnError> {
    let after = app.clone();
    let started = blocking(move || {
        let manager = app.state::<PtyManager>();
        let accounts = app.state::<Accounts>();
        let mut cli = Cli::of_program(&request.program);
        let mut claude_home = (cli == Some(Cli::Claude))
            .then(|| accounts.claude_home(account))
            .transpose()?;
        // In the disk's case, since Claude Code names a chat's project after the folder exactly as started.
        request.cwd = request.cwd.as_deref().map(crate::sessions::on_disk_case);
        let cwd = request
            .cwd
            .clone()
            .unwrap_or_else(|| accounts.home().to_string_lossy().into_owned());
        let saved = app.state::<Saved>();
        if let Some(tab) = tab {
            // Ended before its chat is read, as a first message it just took is saved only once it stops.
            if !manager.close_tab(tab) {
                return Err(PtyError::StillRunning.into());
            }
            app.state::<Arc<RunningTabs>>()
                .saved_last(tab, LAST_LOOK_WAIT);
        }
        if let Some(tab) = tab {
            take_found(&app, &saved, tab)?;
        }
        let mut resume = Resume::New;
        let mut resumed = None;
        if let Some(home) = &claude_home {
            let session = tab.and_then(|t| saved.session_of(t, Cli::Claude));
            let ended = tab.is_some_and(|t| saved.is_ended(t));
            (request.args, resume) =
                plan_resume(&request.args, home, &cwd, session.as_deref(), ended);
            if resume == Resume::Resuming {
                resumed = session.map(|id| ChatId::new(Cli::Claude, &id));
            }
        } else if cli == Some(Cli::Agy) {
            let session = tab.and_then(|t| saved.session_of(t, Cli::Agy));
            let ended = tab.is_some_and(|t| saved.is_ended(t));
            (request.args, resume) = plan_agy(&request.args, session.as_deref(), ended);
            if resume == Resume::Resuming {
                resumed = session.map(|id| ChatId::new(Cli::Agy, &id));
            }
        }
        // Two programs on one chat would both write it; the core also refuses a start racing this one.
        if let (Some(tab), Some(chat)) = (tab, &resumed)
            && manager.runner_of(chat, tab).is_some()
        {
            return Err(PtyError::ChatOpen.into());
        }
        if let (Some(_), Some(tab)) = (&claude_home, tab) {
            // A chat whose file is gone can't be resumed, so the tab is on none until its new one has a message.
            let chat = saved
                .session_of(tab, Cli::Claude)
                .filter(|_| resume != Resume::Missing);
            app.state::<Arc<Checklists>>().follow(tab, chat.as_deref());
        }
        if resume == Resume::Ended {
            let shell = pick_shell(
                Finder::from_env().choices(),
                accounts.load()?.shell.as_deref(),
            );
            let (program, args) = shell
                .and_then(|s| Some((s.program?, s.args)))
                .ok_or(SpawnError::NoShell)?;
            (request.program, request.args) = (program, args);
            claude_home = None;
            cli = None;
        }
        // Antigravity CLI and Codex CLI have no Claude account, so they get no `CLAUDE_CONFIG_DIR`.
        request.claude_config_dir = match kind_of(&request.program) {
            Kind::OtherCli => None,
            Kind::Claude | Kind::Shell => accounts.claude_config_dir(account)?,
        };
        let runs_claude = claude_home.is_some();
        let quoting = quoting_of(&request.program);
        // A shell is watched on the tab's own account only, for a `claude` the user starts in it.
        let shell_home = (kind_of(&request.program) == Kind::Shell)
            .then(|| accounts.claude_home(account).ok())
            .flatten();
        if cli.is_some() {
            request.args = add_dir_args(&request.args, &request.dirs, &cwd);
        }
        if let Some(tab) = tab {
            request.tab_env = saved.env_of(tab);
            request.owner = Some(Owner {
                tab,
                claude: runs_claude,
                chat: resumed.clone(),
                runs: if kind_of(&request.program) == Kind::Shell {
                    Runs::Shell
                } else {
                    Runs::Program
                },
            });
        }
        let bin = app
            .state::<wrapper::Bin>()
            .dir()
            .map(std::path::Path::to_path_buf);
        // An unreadable profiles file is reported elsewhere; the shell still opens, as it did before.
        let suggest = accounts.load().is_ok_and(|p| p.suggestions);
        let wrapped = bin.is_some() && shell_home.is_some() && tab.is_some();
        let setup = app
            .state::<Suggestions>()
            .for_tab(
                (suggest, wrapped),
                runs_claude,
                &request.program,
                &request.args,
            )
            .or_else(|| {
                let data = app.path().app_data_dir().ok().filter(|_| wrapped)?;
                bash::for_tab(
                    &data,
                    &request.program,
                    &request.args,
                    |name| own_var(&request, name),
                    std::env::vars_os().map(|(name, _)| name),
                )
            });
        if let Some(setup) = setup {
            (request.args, request.env) = (setup.args, setup.env);
        }
        let bridge = Bridge::clone(&app.state::<Bridge>());
        let live = Live::clone(&app.state::<Live>());
        if let Some(tab) = tab {
            let chat = resumed.as_ref().filter(|_| runs_claude);
            live.starting(tab, chat.map(|chat| chat.id.as_str()));
        }
        let doing = tab.map_or_else(Doing::default, |tab| app.state::<Doings>().started(tab));
        let host = tab.map(|tab| TabHost {
            app: app.clone(),
            tab,
            events: events.clone(),
            id: Arc::default(),
            doing: doing.clone(),
        });
        let start = match (cli, resume) {
            (None, _) => Start::Shell,
            (Some(_), Resume::Resuming) => Start::Resumed,
            _ if agy_continues(&request.args) => Start::Continued,
            _ => Start::Fresh,
        };
        let host_id = host.as_ref().map(|host| Arc::clone(&host.id));
        let follower = host
            .filter(|_| cli == Some(Cli::Agy) || shell_home.is_some())
            .map(|host| Arc::new(Follower::new(host, start)));
        let (token, linked) = match (claude_home.as_deref(), shell_home.as_deref(), tab) {
            (Some(home), _, Some(tab)) => (
                link_server(&app, &accounts, &mut request, home, (tab, false)),
                account.map_or_else(LiveLink::default, |account| {
                    link_live(
                        &live,
                        &accounts,
                        &mut request,
                        (tab, account, false),
                        (home, &cwd),
                    )
                }),
            ),
            (None, Some(home), Some(tab)) => match &bin {
                Some(bin) => {
                    let shell = ShellLink {
                        home,
                        tab,
                        account,
                        bin,
                        cwd: &cwd,
                        follower: follower.as_ref(),
                    };
                    link_shell(&app, &accounts, &live, &mut request, &shell)
                }
                None => (None, LiveLink::default()),
            },
            (None, None, Some(tab)) if cli == Some(Cli::Agy) => {
                let lists = || Arc::clone(&app.state::<Arc<Checklists>>());
                let linked = follower.as_ref().and_then(|follower| {
                    let place = (tab, std::path::Path::new(&cwd));
                    link_agy((&live, &accounts), &mut request, place, lists(), follower)
                });
                // Without its status line the chat isn't known, and so neither are its notes.
                let notes = linked
                    .as_ref()
                    .and_then(|_| link_agy_notes(&app, &accounts, &mut request, tab));
                if let (None, Some(token)) = (&notes, &linked) {
                    live.untold(token);
                }
                lists().by_hand(tab, notes.is_none());
                lists().starts(tab);
                let linked = LiveLink {
                    token: linked,
                    hooked: false,
                };
                (notes, linked)
            }
            _ => (None, LiveLink::default()),
        };
        // The hooks ask through the bridge, so they give nothing without its link.
        let hooked = linked.hooked && token.is_some();
        let live_token = linked.token;
        if let (true, Some(tab)) = (runs_claude, tab) {
            app.state::<Arc<Checklists>>().by_hand(tab, !hooked);
        }
        let (exit_live, exit_live_token) = (live.clone(), live_token.clone());
        let (output_bridge, output_token) = (bridge.clone(), token.clone());
        let (exit_bridge, exit_token) = (bridge.clone(), token.clone());
        let ended_saved = Saved::clone(&saved);
        // Set once the chat's session file is seen; a `claude` gone before that never ran a chat.
        let ran = Arc::new(AtomicBool::new(false));
        let exit_ran = Arc::clone(&ran);
        let started_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|d| u64::try_from(d.as_millis()).ok())
            .unwrap_or(0);
        // Dropped when the program exits, which ends the session-file watcher.
        let (stop, stopped) = mpsc::channel::<()>();
        let exit_events = events.clone();
        let lost_events = events.clone();
        let state_events = events.clone();
        let running = Arc::clone(&app.state::<Arc<RunningTabs>>());
        let exit_running = Arc::clone(&running);
        let exit_app = app.clone();
        let failed_follower = follower.clone();
        if start == Start::Shell
            && let (Some(tab), Some(follower)) = (tab, &follower)
        {
            app.state::<agy_chat::Shells>()
                .set(tab, Arc::clone(follower));
        }
        if let Some(tab) = tab {
            running.started(tab);
        }
        let spawned = manager.spawn(
            &request,
            move |bytes| {
                if let Some(token) = &output_token {
                    output_bridge.output(token, &bytes);
                }
                // A send fails only once the webview is gone, and then nobody is left to show it.
                let _ = events.send(InvokeResponseBody::Raw(bytes));
            },
            move |exit: Exit| {
                drop(stop);
                if let Some(token) = &exit_token {
                    exit_bridge.closed(token);
                }
                if let Some(token) = &exit_live_token {
                    exit_live.closed(token);
                }
                // Only a flag that was kept makes the tab a shell; otherwise its next start would run `claude` again.
                let ran = match (cli, &follower) {
                    (Some(Cli::Agy), Some(follower)) => follower.has_chat(),
                    _ => exit_ran.load(Ordering::SeqCst),
                };
                if let (Some(tab), Some(follower)) = (tab, &follower) {
                    exit_app.state::<agy_chat::Shells>().drop_if(tab, follower);
                }
                let ended = chat_ended(cli.is_some(), exit, ran)
                    && tab.is_some_and(|tab| ended_saved.set_ended(tab, true));
                if let Some(tab) = tab {
                    exit_running.ended(tab);
                }
                let exited = Exited {
                    exit_code: exit.code,
                    ended,
                };
                if let Ok(body) = exited.body() {
                    let _ = exit_events.send(body);
                }
            },
            move || {
                if let Ok(body) = (Lost { lost: true }).body() {
                    let _ = lost_events.send(body);
                }
            },
        );
        let id = match spawned {
            Ok(id) => id,
            Err(e) => {
                if let Some(tab) = tab {
                    running.ended(tab);
                    if let Some(host_id) = &host_id {
                        let _ = host_id.set(None);
                    }
                    if let Some(follower) = &failed_follower {
                        app.state::<agy_chat::Shells>().drop_if(tab, follower);
                    }
                }
                if let Some(token) = &token {
                    bridge.closed(token);
                }
                if let Some(token) = &live_token {
                    live.closed(token);
                }
                return Err(e.into());
            }
        };
        if let Some(host_id) = &host_id {
            let _ = host_id.set(Some(id));
        }
        if let Some(token) = &token {
            bridge.attach(token, id);
        }
        if let (Some(tab), Some(chat)) = (tab, &resumed) {
            let_go(&manager, &saved, tab, chat);
        }
        let pid = manager.pid(id);
        if let (Some(tab), Some(pid)) = (tab, pid) {
            running.spawned(tab, pid, started_ms);
        }
        // With no pid there is no watcher, so the exit is judged as before.
        if pid.is_none() {
            ran.store(true, Ordering::SeqCst);
        }
        let others = claude_home
            .as_deref()
            .or(shell_home.as_deref())
            .map(|home| accounts.other_homes(home))
            .unwrap_or_default();
        if let (Some(config_dir), Some(pid)) = (claude_home, pid) {
            let watched = Watched {
                config_dir,
                pid,
                cwd,
                started_ms,
                resumed: resumed.map(|chat| chat.id),
                others,
            };
            let running_app = app.clone();
            let (running_bridge, running_token) = (bridge.clone(), token.clone());
            let on_running = move |chat: &str| {
                if let Some(token) = &running_token {
                    running_bridge.runs(token, Some(chat));
                }
                running_app.state::<PtyManager>().runs(id, Some(chat));
                if let Some(tab) = tab {
                    running_app.state::<Arc<Checklists>>().runs(tab, chat);
                }
            };
            let saved = Saved::clone(&saved);
            let session_ran = Arc::clone(&ran);
            let on_session = move |session: &str| {
                // A chat id seen is a chat that ran, even from a file whose status was never read.
                session_ran.store(true, Ordering::SeqCst);
                if let Some(tab) = tab {
                    saved.set_session(tab, Cli::Claude, session);
                }
            };
            let commanding = doing.clone();
            let on_command = move |runs: bool| commanding.left_command(runs);
            let state_ran = Arc::clone(&ran);
            let on_state = move |state: TabState| {
                state_ran.store(true, Ordering::SeqCst);
                doing.state(state);
                if let Some(token) = &token {
                    bridge.working(token, state.mid_turn());
                }
                if let Ok(body) = state.body() {
                    let _ = state_events.send(body);
                }
            };
            // Without a watcher the tab still works; it only loses its board mark and resume.
            match watch(
                watched, stopped, on_running, on_session, on_command, on_state,
            ) {
                Ok(watcher) => {
                    if let Some(tab) = tab {
                        running.watching(tab, watcher);
                    }
                }
                Err(e) => {
                    // Unwatched, its exit is judged as before: by itself means ended.
                    ran.store(true, Ordering::SeqCst);
                    eprintln!("could not watch tab {tab:?}: {e}");
                }
            }
        } else if let (Some(config_dir), Some(pid), Some(tab)) = (shell_home, pid, tab) {
            let shell = Shell {
                config_dir,
                pid,
                cwd,
                started_ms,
                probes: Probes::SYSTEM,
                others,
            };
            let report = TabReport {
                tab,
                keeper: Keeper::new(Saved::clone(&saved), tab),
                events: state_events,
                app: app.clone(),
                id,
                link: token.map(|token| (bridge, token)),
                hooked,
                doing,
            };
            // Without a watcher the shell still works; a `claude` started in it is just not followed.
            match watch_shell(shell, stopped, report) {
                Ok(watcher) => running.watching(tab, watcher),
                Err(e) => eprintln!("could not watch shell tab {tab}: {e}"),
            }
        }
        Ok(Spawned {
            id,
            resume,
            quoting,
        })
    })
    .await;
    if let Some(tab) = tab {
        let worked = started.is_ok();
        blocking(move || after.state::<Saved>().found_tried(tab, worked)).await;
    }
    started
}

/// Ties a found chat again to the tab that was opened for it, as its last start failed; refused if another tab has it by now.
fn take_found(app: &AppHandle, saved: &Saved, tab: TabId) -> Result<(), PtyError> {
    let Some(chat) = saved.found_for(tab) else {
        return Ok(());
    };
    if tab_with(app, &chat).is_some_and(|other| other != tab) {
        return Err(PtyError::ChatOpen);
    }
    saved.set_session(tab, chat.cli, &chat.id);
    Ok(())
}

/// Unlinks a tab that left this chat by `/clear` or `/resume` but is still saved on it, or both would resume it at the next start.
fn let_go(manager: &PtyManager, saved: &Saved, tab: TabId, chat: &ChatId) {
    for (other, runs) in manager.chats() {
        if other != tab && !runs.is_some_and(|runs| runs.is(chat)) {
            saved.forget_chat(other, chat);
        }
    }
}

/// What a tab's Antigravity follower does in the app.
struct TabHost {
    app: AppHandle,
    tab: TabId,
    events: Channel<InvokeResponseBody>,
    /// Set once the start is over; `None` when it failed.
    id: Arc<OnceLock<Option<SessionId>>>,
    doing: Doing,
}

impl TabHost {
    fn send(&self, body: impl IpcResponse) {
        if let Ok(body) = body.body() {
            // A send fails only once the webview is gone, and then nobody is left to show it.
            let _ = self.events.send(body);
        }
    }

    fn saved(&self) -> State<'_, Saved> {
        self.app.state()
    }
}

impl agy_chat::Host for TabHost {
    fn take(&self, id: &str) -> Result<(), TabId> {
        let chat = ChatId::new(Cli::Agy, id);
        let manager = self.app.state::<PtyManager>();
        manager.take(self.tab, &chat)?;
        let_go(&manager, &self.saved(), self.tab, &chat);
        Ok(())
    }

    fn keep(&self, id: &str) {
        self.saved().set_session(self.tab, Cli::Agy, id);
        self.saved().set_ended(self.tab, false);
        self.app.state::<Bridge>().shows(self.tab, Some(id));
    }

    fn keep_typed(&self, id: &str, cwd: Option<&str>) {
        let chat = ChatId::new(Cli::Agy, id);
        self.saved().keep_typed(self.tab, chat, cwd);
        // Sent as it is, since `tell_hand` waits for the status line this runs in.
        self.send(HandChat::Kept);
    }

    fn left(&self) {
        self.app.state::<PtyManager>().left(self.tab, Cli::Agy);
    }

    fn away(&self) {
        self.app.state::<PtyManager>().away(self.tab);
        self.app.state::<Bridge>().shows(self.tab, None);
    }

    fn keep_ended(&self) {
        self.saved().set_ended(self.tab, true);
    }

    fn tell(&self, told: Told) {
        self.send(told);
    }

    fn tell_hand(&self, chat: HandChat) {
        // The card starts and ends empty, so neither chat's numbers stand for the other's.
        self.app.state::<Live>().chat_ended(self.tab);
        tell_notes(&self.app, self.tab, &chat, false);
        let agy_typed = |runs| {
            if let Some(id) = self.id.get().copied().flatten() {
                self.app.state::<PtyManager>().agy_typed(id, runs);
            }
        };
        match chat {
            HandChat::Started { .. } => {
                self.doing.chat_started(true);
                agy_typed(true);
            }
            HandChat::Ended { .. } => {
                self.doing.chat_ended();
                agy_typed(false);
            }
            HandChat::Kept => {}
        }
        self.send(chat);
    }

    fn tell_state(&self, state: TabState) {
        self.doing.state(state);
        self.app
            .state::<Bridge>()
            .agy_works(self.tab, state.mid_turn());
        self.send(state);
    }

    fn tell_prompt(&self, now: AgentState) {
        self.app.state::<Bridge>().agy_is(self.tab, now);
    }

    fn tell_commands(&self, running: u32) {
        self.doing.commands(running);
    }

    fn stop(&self, typed: Option<Typed>) {
        let (app, id) = (self.app.clone(), Arc::clone(&self.id));
        // On its own thread, since the close waits for an exit that waits for this report to be heard.
        std::thread::spawn(move || {
            if let Some(Typed { pid, since_ms }) = typed {
                // On Windows the wrapper waits above the real `agy`; elsewhere it became it.
                if cfg!(windows) {
                    for below in (Probes::SYSTEM.below)(pid, since_ms) {
                        (Probes::SYSTEM.stop)(below, since_ms);
                    }
                }
                (Probes::SYSTEM.stop)(pid, since_ms);
                return;
            }
            // A report can beat the start's own bookkeeping, so this waits until the start is over.
            if let Some(id) = *id.wait() {
                app.state::<PtyManager>().kill(id);
            }
        });
    }

    fn open(&self) -> bool {
        self.id
            .get()
            .copied()
            .flatten()
            .is_none_or(|id| self.app.state::<PtyManager>().is_open(id))
    }
}

/// Sends a `claude` started in a shell tab to the tab as it starts, works and ends, and keeps its chat in the saved tab.
struct TabReport {
    tab: TabId,
    keeper: Keeper,
    events: Channel<InvokeResponseBody>,
    app: AppHandle,
    id: SessionId,
    /// The shell's bridge link, which a wrapped `claude` uses as its own.
    link: Option<(Bridge, String)>,
    /// A wrapped `claude` is given its chat's notes.
    hooked: bool,
    doing: Doing,
}

/// Tells the notes card whether the chat that starts in the shell is given its notes; an `agy` typed there never is.
fn tell_notes(app: &AppHandle, tab: TabId, chat: &HandChat, hooked: bool) {
    if let Some(given) = chat.gets_notes(hooked) {
        app.state::<Arc<Checklists>>().by_hand(tab, !given);
    }
}

impl Report for TabReport {
    fn chat(&mut self, chat: &HandChat) {
        let follower = self.app.state::<agy_chat::Shells>().of(self.tab);
        let started = matches!(chat, HandChat::Started { .. });
        if let (true, Some(follower)) = (started, &follower) {
            follower.claude_runs(true);
        }
        self.keeper.chat(chat);
        if matches!(chat, HandChat::Ended { .. }) {
            self.app.state::<Live>().chat_ended(self.tab);
        }
        let chat = match chat {
            HandChat::Started { cwd, .. } => HandChat::Started {
                cwd: cwd.clone(),
                wrapped: self
                    .app
                    .state::<wrapper::Wrapped>()
                    .runs(self.tab, Probes::SYSTEM.is_running),
                cli: Cli::Claude,
            },
            ended => ended.clone(),
        };
        tell_notes(&self.app, self.tab, &chat, self.hooked);
        match &chat {
            HandChat::Started { wrapped, .. } => self.doing.chat_started(*wrapped),
            HandChat::Ended { .. } => self.doing.chat_ended(),
            HandChat::Kept => {}
        }
        if let Ok(body) = chat.body() {
            let _ = self.events.send(body);
        }
        if let (false, Some(follower)) = (started, &follower) {
            follower.claude_runs(false);
        }
    }

    fn running(&mut self, id: Option<&str>) {
        let manager = self.app.state::<PtyManager>();
        let (saved, lists) = (
            self.app.state::<Saved>(),
            self.app.state::<Arc<Checklists>>(),
        );
        manager.runs(self.id, id);
        if let Some((bridge, token)) = &self.link {
            bridge.runs(token, id);
        }
        if let Some(id) = id {
            let_go(&manager, &saved, self.tab, &ChatId::new(Cli::Claude, id));
            lists.runs(self.tab, id);
        } else {
            let chat = saved.session_of(self.tab, Cli::Claude);
            lists.follow(self.tab, chat.as_deref());
        }
    }

    fn session(&mut self, id: &str) {
        self.keeper.session(id);
        if let Ok(body) = HandChat::Kept.body() {
            let _ = self.events.send(body);
        }
    }

    fn command(&mut self, runs: bool) {
        self.doing.left_command(runs);
    }

    fn state(&mut self, state: TabState) {
        self.doing.state(state);
        if let Some((bridge, token)) = &self.link {
            bridge.working(token, state.mid_turn());
        }
        if let Ok(body) = state.body() {
            let _ = self.events.send(body);
        }
    }

    fn open(&self) -> bool {
        self.app.state::<PtyManager>().is_open(self.id)
    }
}

/// Links the tab to the bridge and adds the `cerberus` MCP server, for its checklist, its services and, with messages on, those.
fn link_server(
    app: &AppHandle,
    accounts: &Accounts,
    request: &mut SpawnRequest,
    home: &std::path::Path,
    (tab, shell): (TabId, bool),
) -> Option<String> {
    let server = app.state::<Server>();
    if !server.ready() {
        return None;
    }
    // An unreadable profiles file is reported elsewhere; the tab starts without messages.
    let messages = accounts.load().is_ok_and(|p| p.messages);
    let bridge = app.state::<Bridge>();
    let ticket = if shell {
        bridge.register_shell(tab, home, messages)?
    } else {
        bridge.register(tab, home, messages)?
    };
    request.args = server.args(&request.args, messages);
    request.env.extend(ticket.env);
    Some(ticket.token)
}

/// A shell tab whose `claude` goes through the wrapper.
struct ShellLink<'a> {
    home: &'a std::path::Path,
    tab: TabId,
    account: Option<AccountId>,
    bin: &'a std::path::Path,
    cwd: &'a str,
    follower: Option<&'a Arc<Follower>>,
}

/// Gives a shell tab what a Claude tab gets at its start, held for the wrapper: links in its env, flags in a variable.
fn link_shell(
    app: &AppHandle,
    accounts: &Accounts,
    live: &Live,
    request: &mut SpawnRequest,
    shell: &ShellLink,
) -> (Option<String>, LiveLink) {
    // Stands in for the `claude` the wrapper starts, so the links' flags land here and not on the shell.
    let mut claude = SpawnRequest {
        program: String::new(),
        args: Vec::new(),
        cwd: None,
        cols: 0,
        rows: 0,
        claude_config_dir: None,
        env: Vec::new(),
        dirs: Vec::new(),
        tab_env: Vec::new(),
        owner: None,
    };
    let token = link_server(app, accounts, &mut claude, shell.home, (shell.tab, true));
    let mut linked = shell.account.map_or_else(LiveLink::default, |account| {
        link_live(
            live,
            accounts,
            &mut claude,
            (shell.tab, account, true),
            (shell.home, shell.cwd),
        )
    });
    let cards = accounts.load().is_ok_and(|p| p.live);
    if let Some(follower) = shell.follower {
        match &linked.token {
            Some(token) => live.hear_agy(token, hearing(follower)),
            // With live cards off or no account only `agy` reports, since its chat can't be resumed otherwise.
            None => {
                if let Some(ticket) = live.register_agy(
                    shell.tab,
                    std::path::Path::new(shell.cwd),
                    hearing(follower),
                    cards,
                ) {
                    claude.env.extend(ticket.env);
                    linked.token = Some(ticket.token);
                }
            }
        }
        if let Some(settings) = live.agy_settings() {
            claude
                .env
                .push((agy_wrapper::SETTINGS_VAR, settings.into()));
        }
    }
    // The tab's own PATH, when it sets one, is the one the wrapper goes in front of.
    let path = own_var(request, "PATH");
    let pipe = crate::open::pipe::name(&app.config().identifier);
    request.env.extend(claude.env);
    request.env.extend(wrapper::shell_env(
        shell.bin,
        (shell.tab, shell.home),
        pipe,
        &claude.args,
        path,
    ));
    request.args = wrapper::powershell_args(&request.program, std::mem::take(&mut request.args));
    (token, linked)
}

/// A variable as the tab would have it: its own, else the app's.
fn own_var(request: &SpawnRequest, name: &str) -> Option<std::ffi::OsString> {
    request
        .tab_env
        .iter()
        .find(|var| var.name.eq_ignore_ascii_case(name))
        .map(|var| std::ffi::OsString::from(&var.value))
        .or_else(|| std::env::var_os(name))
}

/// What a tab's `claude` was linked with.
#[derive(Default)]
struct LiveLink {
    /// For its live cards.
    token: Option<String>,
    /// It has the hooks that give its chat the notes.
    hooked: bool,
}

/// Gives the tab the settings for its chat's notes and, with live cards on, its status line and token.
fn link_live(
    live: &Live,
    accounts: &Accounts,
    request: &mut SpawnRequest,
    (tab, account, in_shell): (TabId, AccountId, bool),
    (home, cwd): (&std::path::Path, &str),
) -> LiveLink {
    // An unreadable profiles file is reported elsewhere; the tab starts without live cards.
    if !accounts.load().is_ok_and(|p| p.live) {
        let arg = live.notes_arg();
        let hooked = arg.is_some();
        request.args.splice(0..0, arg);
        return LiveLink {
            token: None,
            hooked,
        };
    }
    let cwd = std::path::Path::new(cwd);
    let ticket = if in_shell {
        live.register_shell(tab, account, cwd, home)
    } else {
        live.register(tab, account, cwd, home)
    };
    let Some(ticket) = ticket else {
        return LiveLink::default();
    };
    let hooked = ticket.arg.is_some();
    request.args.splice(0..0, ticket.arg);
    request.env.extend(ticket.env);
    LiveLink {
        token: Some(ticket.token),
        hooked,
    }
}

fn hearing(follower: &Arc<Follower>) -> HearAgy {
    let follower = Arc::clone(follower);
    Arc::new(move |word| match word {
        Word::Line(report) => follower.hear(report),
        Word::Hook(said) => follower.hear_work(said),
    })
}

/// Hears an Antigravity tab as its follower does, and has the notes given again once the chat was compacted.
fn hearing_notes(follower: &Arc<Follower>, lists: Arc<Checklists>, tab: TabId) -> HearAgy {
    let follow = hearing(follower);
    let fill = Mutex::new(Fill::default());
    Arc::new(move |word| {
        let report = match word {
            Word::Line(report) => report,
            Word::Hook(_) => return follow(word),
        };
        let heard = follow(word);
        let mut fill = fill.lock().unwrap_or_else(PoisonError::into_inner);
        if heard && fill.compacted(report) {
            lists.lost(tab);
        }
        heard
    })
}

/// Gives the tab's `agy` what its chat gets its notes and tools by; `None` leaves the notes for the user to type in.
fn link_agy_notes(
    app: &AppHandle,
    accounts: &Accounts,
    request: &mut SpawnRequest,
    tab: TabId,
) -> Option<String> {
    if !crate::agy::takes_folder(std::path::Path::new(&request.program)) {
        return None;
    }
    let folder = app
        .state::<Live>()
        .agy_folder(app.state::<Server>().helper()?)?;
    // An unreadable profiles file is reported elsewhere; the tab starts without messages.
    let messages = accounts.load().is_ok_and(|p| p.messages);
    let bridge = app.state::<Bridge>();
    let ticket = bridge.register_antigravity(tab, messages)?;
    request
        .args
        .splice(0..0, ["--add-dir".to_owned(), folder.display().to_string()]);
    request.env.extend(ticket.env);
    Some(ticket.token)
}

/// Starts the tab's `agy` with Cerberus's status line, which is how its chat is known; without one it still runs.
fn link_agy(
    (live, accounts): (&Live, &Accounts),
    request: &mut SpawnRequest,
    (tab, cwd): (TabId, &std::path::Path),
    lists: Arc<Checklists>,
    follower: &Arc<Follower>,
) -> Option<String> {
    match crate::agy::settings(std::path::Path::new(&request.program)) {
        Settings::Taken => {}
        Settings::TooOld => return None,
        Settings::NoAnswer => {
            follower.too_slow();
            return None;
        }
    }
    let settings = live.agy_settings()?;
    // With live cards off the chat is still followed, since nothing else gives its id.
    let cards = accounts.load().is_ok_and(|p| p.live);
    let ticket = live.register_agy(tab, cwd, hearing_notes(follower, lists, tab), cards)?;
    request.args.splice(
        0..0,
        ["--settings".to_owned(), settings.display().to_string()],
    );
    request.env.extend(ticket.env);
    Some(ticket.token)
}

/// Whether the tab has a saved chat of the program it runs; one never sent a message has none and just starts on another account.
#[tauri::command]
pub async fn tab_has_chat(app: AppHandle, tab: TabId) -> bool {
    blocking(move || {
        let saved = app.state::<Saved>();
        saved
            .tab(tab)
            .and_then(|t| saved.session_of(tab, Cli::of_program(&t.program)?))
            .is_some()
    })
    .await
}

/// The tab's variable names; their values never leave the core.
#[tauri::command]
pub async fn tab_env(app: AppHandle, tab: TabId) -> Vec<String> {
    blocking(move || {
        let saved = app.state::<Saved>();
        saved.env_names(tab)
    })
    .await
}

/// Saves the dialog's variable edits for the tab's next start, all or none.
#[tauri::command]
pub async fn tab_set_env(
    app: AppHandle,
    tab: TabId,
    edits: Vec<EnvEdit>,
) -> Result<Vec<String>, EnvError> {
    blocking(move || {
        let saved = app.state::<Saved>();
        saved.set_env(tab, edits)
    })
    .await
}

/// Readies a stopped tab's chat to resume in `folder`; the webview then starts the tab there.
#[tauri::command]
pub async fn tab_move_folder(
    app: AppHandle,
    tab: TabId,
    folder: String,
) -> Result<(), ContinueError> {
    blocking(move || {
        app.state::<PtyManager>().needs_gone(tab);
        move_to_folder(
            &app.state::<Saved>(),
            &app.state::<Accounts>(),
            &app.state::<Arc<RunningTabs>>(),
            tab,
            &folder,
        )
    })
    .await
}

/// Lets an ended chat's tab run `claude --resume` again the next time it starts.
#[tauri::command]
pub async fn resume_chat(app: AppHandle, tab: TabId) -> Result<(), ResumeError> {
    blocking(move || {
        if app.state::<Saved>().resume(tab) {
            Ok(())
        } else {
            Err(ResumeError::NoChat)
        }
    })
    .await
}

/// Lets a tab whose chat would not resume start a new chat in the same folder and account.
#[tauri::command]
pub async fn tab_new_chat(app: AppHandle, tab: TabId) {
    blocking(move || app.state::<Saved>().forget_session(tab)).await;
}

/// The size of the tab's chat file in bytes, or `None` when it has none on its account.
#[tauri::command]
pub async fn tab_chat_size(app: AppHandle, tab: TabId) -> Option<u64> {
    blocking(move || {
        let saved = app.state::<Saved>();
        let accounts = app.state::<Accounts>();
        let saved_tab = saved.tab(tab)?;
        let session = saved.session_of(tab, Cli::Claude)?;
        let home = accounts.chat_home(saved_tab.account).ok()?;
        let cwd = saved_tab
            .cwd
            .unwrap_or_else(|| accounts.home().to_string_lossy().into_owned());
        crate::sessions::chat_size(&home, &cwd, &session)
    })
    .await
}

/// Waits for a stopped tab's shell and the `claude` started in it to end, so the tab can resume that chat as a Claude tab.
#[tauri::command]
pub async fn reopen_as_claude(app: AppHandle, tab: TabId) -> Result<(), ContinueError> {
    blocking(move || {
        app.state::<PtyManager>().needs_gone(tab);
        reopen_chat(&app.state::<Saved>(), &app.state::<Arc<RunningTabs>>(), tab)
    })
    .await
}

#[tauri::command]
pub async fn pty_write(app: AppHandle, id: SessionId, data: String) -> Result<(), PtyError> {
    blocking(move || {
        let manager = app.state::<PtyManager>();
        manager.write(id, data.as_bytes())
    })
    .await
}

#[tauri::command]
pub async fn pty_resize(
    app: AppHandle,
    id: SessionId,
    cols: u16,
    rows: u16,
) -> Result<(), PtyError> {
    blocking(move || {
        let manager = app.state::<PtyManager>();
        manager.resize(id, cols, rows)
    })
    .await
}

#[tauri::command(async)]
pub fn pty_ack(manager: State<'_, PtyManager>, id: SessionId, bytes: usize) {
    manager.ack(id, bytes);
}

#[tauri::command]
pub async fn pty_kill(app: AppHandle, id: SessionId) {
    blocking(move || {
        let manager = app.state::<PtyManager>();
        manager.kill(id);
    })
    .await
}

#[tauri::command]
pub async fn load_profiles(app: AppHandle) -> Result<Profiles, Unread> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        accounts.load().map_err(Unread::from)
    })
    .await
}

#[tauri::command]
pub async fn reset_profiles(app: AppHandle) -> Result<Profiles, Unread> {
    blocking(move || {
        // Unread tabs may name any account id, so no new account could be kept off them.
        app.state::<Saved>()
            .load()
            .map_err(|e| Unread::from(AccountsError::TabsUnread(e.to_string())))?;
        let accounts = app.state::<Accounts>();
        accounts.reset().map_err(Unread::from)
    })
    .await
}

#[tauri::command]
pub async fn detect_accounts(app: AppHandle) -> Result<Vec<Candidate>, AccountsError> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        accounts.candidates()
    })
    .await
}

#[tauri::command]
pub async fn suggest_config_dir(app: AppHandle, name: String) -> PathBuf {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        accounts.suggested_dir(&name)
    })
    .await
}

#[tauri::command]
pub async fn add_account(
    app: AppHandle,
    name: String,
    config_dir: PathBuf,
) -> Result<Profiles, AccountsError> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        accounts.add_from(app.state::<Saved>().free_account(), &name, config_dir)
    })
    .await
}

#[tauri::command]
pub async fn rename_account(
    app: AppHandle,
    id: AccountId,
    name: String,
) -> Result<Profiles, AccountsError> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        accounts.update(|p| p.rename(id, &name))
    })
    .await
}

#[tauri::command]
pub async fn remove_account(
    app: AppHandle,
    id: AccountId,
    confirmed: bool,
) -> Result<Removal, AccountsError> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        let saved = app.state::<Saved>();
        accounts.remove(id, confirmed, |account| saved.tabs_on(account))
    })
    .await
}

#[tauri::command]
pub async fn set_account_color(
    app: AppHandle,
    id: AccountId,
    color: String,
) -> Result<Profiles, AccountsError> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        accounts.update(|p| p.set_color(id, &color))
    })
    .await
}

/// What a sign-in tab watches: `None` until the account's folder holds a login.
#[tauri::command]
pub async fn account_sign_in(
    app: AppHandle,
    id: AccountId,
) -> Result<Option<SignIn>, AccountsError> {
    blocking(move || app.state::<Accounts>().sign_in(id)).await
}

/// The account already on the login of a folder that Add or Import refused.
#[tauri::command]
pub async fn same_login_account(
    app: AppHandle,
    config_dir: PathBuf,
) -> Result<Option<AccountId>, AccountsError> {
    blocking(move || app.state::<Accounts>().same_login_as(&config_dir)).await
}

/// Points an account at another folder on its login, while none of its tabs is open.
#[tauri::command]
pub async fn use_account_folder(
    app: AppHandle,
    id: AccountId,
    config_dir: PathBuf,
) -> Result<Profiles, AccountsError> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        let saved = app.state::<Saved>();
        accounts.use_folder(id, config_dir, |account| saved.tabs_on(account))
    })
    .await
}

/// Which accounts share a login or an organization; the ids themselves stay in the core.
#[tauri::command]
pub async fn account_logins(app: AppHandle) -> Result<Vec<LoginFacts>, AccountsError> {
    blocking(move || app.state::<Accounts>().logins()).await
}

/// Accounts whose chats Claude Code deletes within a year, and after how many days.
#[tauri::command]
pub async fn chat_deletion(app: AppHandle) -> Result<Vec<Deletes>, AccountsError> {
    blocking(move || app.state::<Accounts>().chat_deletion()).await
}

#[tauri::command]
pub async fn keep_chats(app: AppHandle, id: AccountId) -> Result<Vec<Deletes>, AccountsError> {
    blocking(move || app.state::<Accounts>().keep_chats(id)).await
}

#[tauri::command]
pub async fn set_default_account(app: AppHandle, id: AccountId) -> Result<Profiles, AccountsError> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        accounts.update(|p| p.set_default_account(id))
    })
    .await
}

#[tauri::command]
pub async fn set_start_folder(
    app: AppHandle,
    folder: Option<PathBuf>,
) -> Result<Profiles, AccountsError> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        accounts.set_start_folder(folder)
    })
    .await
}

#[tauri::command]
pub async fn set_sidebar_width(app: AppHandle, width: u32) -> Result<Profiles, AccountsError> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        accounts.set_sidebar_width(width)
    })
    .await
}

#[tauri::command]
pub async fn set_sidebar_collapsed(
    app: AppHandle,
    collapsed: bool,
) -> Result<Profiles, AccountsError> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        accounts.set_sidebar_collapsed(collapsed)
    })
    .await
}

#[tauri::command]
pub async fn set_split_share(app: AppHandle, share: u32) -> Result<Profiles, AccountsError> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        accounts.set_split_share(share)
    })
    .await
}

#[tauri::command]
pub async fn set_panel(app: AppHandle, panel: PanelPrefs) -> Result<Profiles, AccountsError> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        accounts.set_panel(panel)
    })
    .await
}

#[tauri::command]
pub async fn set_setup_step(
    app: AppHandle,
    step: Option<SetupStep>,
) -> Result<Profiles, AccountsError> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        accounts.set_setup(step, &app.package_info().version.to_string())
    })
    .await
}

#[tauri::command]
pub async fn set_alerts(app: AppHandle, on: bool) -> Result<Profiles, AccountsError> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        accounts.set_alerts(on)
    })
    .await
}

#[tauri::command]
pub async fn set_check_updates(app: AppHandle, on: bool) -> Result<Profiles, AccountsError> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        accounts.set_check_updates(on)
    })
    .await
}

#[tauri::command]
pub async fn set_suggestions(app: AppHandle, on: bool) -> Result<Profiles, AccountsError> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        accounts.set_suggestions(on)
    })
    .await
}

#[tauri::command]
pub async fn set_shell(app: AppHandle, shell: String) -> Result<Profiles, AccountsError> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        accounts.set_shell(shell)
    })
    .await
}

#[tauri::command]
pub async fn set_new_tab_program(
    app: AppHandle,
    program: Option<String>,
) -> Result<Profiles, AccountsError> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        accounts.set_new_tab_program(program)
    })
    .await
}

#[tauri::command]
pub async fn set_shortcuts(
    app: AppHandle,
    shortcuts: SavedKeys,
) -> Result<Profiles, AccountsError> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        accounts.set_shortcuts(shortcuts)
    })
    .await
}

#[tauri::command]
pub async fn account_status(app: AppHandle, id: AccountId) -> Result<AuthStatus, AccountsError> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        accounts.status(id)
    })
    .await
}

#[tauri::command]
pub async fn tree_load(app: AppHandle) -> Result<Loaded, TreeError> {
    blocking(move || {
        let saved = app.state::<Saved>();
        saved.load()
    })
    .await
}

#[tauri::command]
pub async fn tree_save(
    app: AppHandle,
    tree: SavedTree,
    closed: Vec<TabId>,
) -> Result<(), TreeError> {
    blocking(move || {
        let open: Vec<TabId> = tree.tabs.iter().map(|t| t.id).collect();
        let next = tree.next_id;
        app.state::<Saved>().save_keeping(tree, &closed)?;
        app.state::<Arc<RunningTabs>>()
            .keep_only(next, |tab| open.contains(&tab) || closed.contains(&tab));
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn continue_on_account(
    app: AppHandle,
    tab: TabId,
    account: AccountId,
) -> Result<(), ContinueError> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        let signed_in = |id| Ok(accounts.status(id)?.state == AuthState::LoggedIn);
        app.state::<PtyManager>().needs_gone(tab);
        continue_chat(
            &app.state::<Saved>(),
            &accounts,
            &app.state::<Arc<RunningTabs>>(),
            signed_in,
            tab,
            account,
        )
    })
    .await
}

/// Copies a chat `claude --resume` asked for in `tab` from the account holding it to the tab's own.
#[tauri::command]
pub async fn chat_take(
    app: AppHandle,
    tab: TabId,
    from: AccountId,
    session: String,
) -> Result<(), ContinueError> {
    blocking(move || {
        take_chat(
            &app.state::<Saved>(),
            &app.state::<Accounts>(),
            &app.state::<Arc<RunningTabs>>(),
            tab,
            from,
            &session,
        )
    })
    .await
}

#[tauri::command]
pub async fn install_cli(app: AppHandle) -> Result<Linked, LinkError> {
    blocking(move || cli_link::install(app.path().home_dir().ok())).await
}

#[tauri::command]
pub async fn cli_state(app: AppHandle) -> Result<String, LinkError> {
    blocking(move || cli_link::state(app.path().home_dir().ok())).await
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::accounts::testdir::TestDir;

    #[test]
    fn settings_the_user_passes_are_not_taken_for_the_hooks_of_the_notes() {
        let home = TestDir::new();
        let accounts = Accounts::new(&home.path().join("app"), home.path().to_path_buf());
        let theirs = "--settings=custom.json";
        let mut request = SpawnRequest {
            program: "claude".to_owned(),
            args: vec![theirs.to_owned()],
            cwd: None,
            cols: 0,
            rows: 0,
            claude_config_dir: None,
            env: Vec::new(),
            dirs: Vec::new(),
            tab_env: Vec::new(),
            owner: None,
        };

        let mut link = |live: &Live| {
            let tab = (3, 1, false);
            let at = (Path::new("home"), "folder");
            link_live(live, &accounts, &mut request, tab, at).hooked
        };

        // Without its helper program there is nothing to write a settings file for.
        assert!(!link(&Live::off()));
        assert!(link(&crate::live::tests::start(85).live));
        assert_eq!(request.args.len(), 2);
        assert_eq!(request.args[1], theirs);
    }
}
