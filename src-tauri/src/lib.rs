mod accounts;
mod agy;
mod agy_chat;
mod agy_prompt;
mod agy_turn;
mod agy_wrapper;
mod bash;
mod blocking;
mod bridge;
mod cards;
mod checklist;
mod cli_link;
mod cli_script;
mod commands;
mod findchat;
mod handback;
mod handover;
mod hidden;
#[cfg(all(test, windows))]
mod installer;
mod job;
mod live;
#[cfg(unix)]
mod login_path;
mod menu;
mod messages;
mod open;
mod panel;
mod programs;
mod pty;
mod quit;
mod reach;
#[cfg(any(target_os = "macos", all(test, unix)))]
mod relaunch;
mod reopen;
mod run;
mod saved;
mod services;
#[cfg(windows)]
mod session_end;
mod sessions;
mod suggestions;
mod tasks;
mod tokens;
mod update;
mod user_env;
#[cfg(windows)]
mod winsec;
mod work;
mod wrapper;

use std::sync::{Arc, Once};

use tauri::webview::PageLoadEvent;
use tauri::{Emitter, Manager, RunEvent};

use crate::accounts::Accounts;
use crate::bridge::Bridge;
use crate::bridge::spawn::Server;
use crate::findchat::ChatFinder;
use crate::handover::{LAST_LOOK_WAIT, RunningTabs};
use crate::live::Live;
use crate::panel::PrCache;
use crate::pty::PtyManager;
use crate::saved::Saved;
use crate::services::Services;
use crate::sessions::Cli;
use crate::suggestions::Suggestions;

/// The console command: `cerberus open`, or the `claude` or `agy` wrapper when a shell tab runs it under that name.
pub fn console() -> std::process::ExitCode {
    match wrapper::called_as() {
        Some(Cli::Claude) => wrapper::run(),
        Some(Cli::Agy) => agy_wrapper::run(),
        None => open::console(),
    }
}

/// The `cerberus-mcp` helper's whole life: MCP on stdio until its `claude` closes it.
pub fn mcp_server() {
    bridge::mcp::run(
        std::io::stdin().lock(),
        std::io::stdout(),
        bridge::mcp::Env::from_process(),
    );
}

/// The `cerberus-live` helper's whole life: one status line update, passed on and reported.
pub fn live_helper() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    live::helper::run(
        &args,
        std::io::stdin().lock(),
        std::io::stdout().lock(),
        &live::helper::Env::from_process(),
    );
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "linux")]
    user_env::keep_image_fds_from_children();
    // Before the login shell read, which can take seconds, since the command answers and exits.
    #[cfg(target_os = "linux")]
    if std::env::var_os(cli_link::CLI_VAR).is_some() {
        std::process::exit(open::appimage_console());
    }
    #[cfg(unix)]
    login_path::adopt();
    let context = tauri::generate_context!();
    let command = open::from_command_line(&context.config().identifier);
    // Joined before anything starts, so the webview and every tab are in the job too.
    if let Err(e) = job::end_children_with_app() {
        eprintln!("tab programs may outlive a crash: {e}");
    }
    let app = menu::with_app_menu(tauri::Builder::default())
        .plugin(tauri_plugin_single_instance::init(open::on_second_launch))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        // Only the update commands reach it, and only when the user asks or has said yes to a check on start; the webview has no updater permission.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(PtyManager::default())
        .manage(Arc::new(RunningTabs::default()))
        .manage(open::Pending::default())
        .manage(PrCache::default())
        .manage(panel::CleanLog::default())
        .manage(panel::Roots::default())
        .manage(ChatFinder::default())
        .manage(wrapper::Wrapped::default())
        .manage(agy_chat::Shells::default())
        .manage(agy_prompt::Looks::default())
        .manage(update::Found::default())
        .manage(work::Doings::default())
        .manage(quit::Quit::default())
        .setup(move |app| {
            let paths = app.path();
            let config_dir = paths.app_config_dir()?;
            app.manage(Accounts::new(&config_dir, paths.home_dir()?));
            app.manage(Suggestions::new(&paths.app_data_dir()?));
            app.manage(Server::prepare(&paths.app_data_dir()?));
            // Without it shell tabs start as before, and Settings says why.
            let bin = wrapper::install(&paths.app_data_dir()?).map_err(|e| e.to_string());
            if let Err(e) = &bin {
                eprintln!("the claude wrapper is off: {e}");
            }
            app.manage(wrapper::Bin(bin));
            // Without its pipe the bridge is off, and every tab starts as it did before.
            let bridge =
                Bridge::start(messages::AppHooks(app.handle().clone())).unwrap_or_else(|e| {
                    eprintln!("messages between accounts are off: {e}");
                    Bridge::off()
                });
            app.manage(bridge);
            app.manage(start_live(app.handle(), &paths.app_data_dir()?));
            let handle = app.handle().clone();
            let report = move |failure: Option<&str>| {
                // Fails only once the window is gone, and then nobody is left to show it.
                let _ = handle.emit("tree-save", failure);
            };
            let tabs_file = config_dir.join(saved::FILE_NAME);
            let had_tabs = tabs_file.exists();
            let saved = Saved::open(&tabs_file, report);
            app.manage(checklist::app::open(
                app.handle(),
                &config_dir,
                &saved,
                had_tabs,
            ));
            app.manage(saved);
            app.manage(tokens::app::TokenLedger(std::sync::Mutex::new(
                tokens::Ledger::new(paths.app_data_dir()?.join("usage.db")),
            )));
            app.manage(Services::new(
                &config_dir,
                paths.home_dir()?,
                services::app::AppSink(app.handle().clone()),
            ));
            if let open::Command::Open(spec) = &command {
                open::request(app.handle(), spec);
            }
            open::listen(app.handle());
            #[cfg(windows)]
            session_end::watch(app.handle());
            Ok(())
        })
        .on_window_event(quit::on_window_event)
        .on_page_load(|webview, payload| {
            match payload.event() {
                // A reload drops the page that owned every session; closed off this thread, as each close waits for its program.
                PageLoadEvent::Started => {
                    // Taken now, so a tab the new page starts meanwhile is never among them.
                    let open = webview.state::<PtyManager>().open_now();
                    let spare = open.clone();
                    if std::thread::Builder::new()
                        .spawn(move || open.close())
                        .is_err()
                    {
                        spare.close();
                    }
                }
                PageLoadEvent::Finished => start_in_background(webview.app_handle()),
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_programs,
            commands::agy_update,
            commands::agy_searches,
            commands::pty_spawn,
            commands::pty_write,
            commands::pty_resize,
            commands::pty_ack,
            commands::pty_kill,
            commands::resume_chat,
            commands::tab_new_chat,
            reopen::closed_tab_open_in,
            reopen::tab_bring_back,
            commands::tab_chat_size,
            commands::reopen_as_claude,
            commands::tab_env,
            commands::tab_has_chat,
            commands::tab_set_env,
            commands::tab_move_folder,
            commands::load_profiles,
            commands::reset_profiles,
            commands::detect_accounts,
            commands::suggest_config_dir,
            commands::add_account,
            commands::rename_account,
            commands::remove_account,
            commands::account_logins,
            commands::account_sign_in,
            commands::same_login_account,
            commands::use_account_folder,
            commands::chat_deletion,
            commands::keep_chats,
            wrapper::wrapper_failure,
            commands::set_default_account,
            commands::set_account_color,
            commands::set_start_folder,
            commands::set_shell,
            commands::set_new_tab_program,
            commands::set_shortcuts,
            menu::set_menu_keys,
            commands::set_sidebar_width,
            commands::set_split_share,
            commands::set_sidebar_collapsed,
            commands::set_panel,
            commands::set_alerts,
            commands::set_suggestions,
            commands::set_check_updates,
            commands::set_setup_step,
            commands::account_status,
            commands::tree_load,
            commands::tree_save,
            commands::continue_on_account,
            commands::chat_take,
            commands::install_cli,
            commands::cli_state,
            panel::panel_changes,
            handback::handoff_message,
            handback::handoff_offer,
            handback::handoff_written,
            tasks::task_branches,
            tasks::task_default_prompt,
            tasks::task_files,
            tasks::task_folder,
            tasks::task_plan,
            tasks::task_worktree,
            tasks::task_worktree_defaults,
            panel::panel_written,
            panel::panel_worktrees,
            panel::panel_remove_worktrees,
            panel::panel_clean_merged,
            panel::panel_prs,
            panel::panel_open_pr,
            panel::panel_pr_link,
            panel::panel_pr_ready,
            panel::panel_open_folder,
            panel::panel_open_vscode,
            panel::panel_connectors,
            panel::panel_skills,
            panel::agy::panel_agy_plugins,
            panel::agy::panel_agy_servers,
            messages::set_messages,
            checklist::app::checklists_view,
            checklist::app::checklist_change,
            checklist::app::notes_change,
            cards::live_view,
            tokens::app::usage_tokens,
            cards::live_dismiss,
            cards::live_dismiss_agy,
            cards::live_offers,
            cards::live_open_output,
            cards::live_read_output,
            cards::live_output_stamp,
            cards::set_live,
            cards::set_warn_at,
            messages::bridge_snapshot,
            messages::bridge_decide,
            messages::bridge_decide_service,
            messages::bridge_discard,
            agy_prompt::agy_looked,
            messages::bridge_type_in,
            open::launch::open_take,
            findchat::app::chat_find,
            findchat::app::chat_find_close,
            findchat::app::chat_resume,
            findchat::app::chat_tab,
            services::app::services_view,
            services::app::service_add,
            services::app::service_update,
            services::app::service_remove,
            services::app::service_start,
            services::app::service_stop,
            services::app::service_restart,
            services::app::service_command,
            services::app::service_open_url,
            services::app::services_fold,
            services::app::service_move,
            services::app::service_shrink,
            services::app::service_watch,
            services::app::service_unwatch,
            work::tabs_work,
            quit::close_check,
            quit::close_kept,
            quit::window_close_shown,
            quit::window_close_now,
            quit::typed_saved,
            update::update_about,
            update::update_check,
            update::update_on_start,
            update::update_just_done,
            update::update_running,
            update::update_install,
            update::update_open_link,
        ])
        .build(context)
        .expect("error while building tauri application");

    #[cfg(target_os = "macos")]
    let mut restarting = false;
    app.run(move |handle, event| {
        #[cfg(target_os = "macos")]
        if let RunEvent::ExitRequested { code, .. } = &event {
            restarting |= *code == Some(tauri::RESTART_EXIT_CODE);
        }
        // Before any tab closes, so the chats quitting ends are never saved as ended.
        if let RunEvent::ExitRequested { .. } = event {
            handle.state::<Saved>().quit();
        }
        if let RunEvent::Exit = event {
            wind_down(handle);
            job::spare_children_on_exit();
            // Last, once everything is saved, since it doesn't come back.
            #[cfg(target_os = "macos")]
            if restarting {
                relaunch::exit_then_open(handle);
            }
        }
    });
}

/// Ends tabs and services and saves, as a quit does, so the chats it ends come back resuming.
fn wind_down(handle: &tauri::AppHandle) {
    handle.state::<Saved>().quit();
    handle.state::<Live>().keep_last();
    handle.state::<Bridge>().shutdown();
    handle.state::<PtyManager>().kill_all();
    // A first message sent just before the quit is saved by the watchers' last look, so the save waits for it.
    handle
        .state::<Arc<RunningTabs>>()
        .all_saved_last(LAST_LOOK_WAIT);
    // Before the job lets go of children on exit, so no service outlives the app.
    handle.state::<Services>().stop_all();
    handle.state::<Saved>().flush();
}

static IN_BACKGROUND: Once = Once::new();

// After the first page load and off the main thread, so saved services and the worktree sweep never delay the window.
fn start_in_background(app: &tauri::AppHandle) {
    IN_BACKGROUND.call_once(|| {
        let app = app.clone();
        let started = std::thread::Builder::new().spawn(move || {
            app.state::<Services>().start_saved();
            panel::start_cleanup(app);
        });
        if let Err(e) = started {
            eprintln!("saved services and the worktree sweep did not start: {e}");
        }
    });
}

// Without the helper or its pipe the cards stay empty, and every tab starts as it did before.
fn start_live(app: &tauri::AppHandle, data_dir: &std::path::Path) -> Live {
    let Some(helper) = live::helper_path() else {
        eprintln!("live cards are off: the cerberus-live helper is missing");
        return Live::off();
    };
    Live::start(
        data_dir,
        helper,
        live::claude_shell(),
        cards::AppSink(app.clone()),
    )
    .unwrap_or_else(|e| {
        eprintln!("live cards are off: {e}");
        Live::off()
    })
}
