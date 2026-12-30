use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;

use super::*;
use crate::accounts::testdir::{TestDir, native};
use crate::live::event::tests::FAKE_INPUT;
use crate::live::helper::{self, Env};

#[derive(Clone)]
struct FakeSink {
    agy_warnings: Arc<Mutex<Vec<Warning>>>,
    agy_kept: Arc<Mutex<Option<KeptAgyUsage>>>,
    /// The disk takes nothing.
    agy_full: Arc<AtomicBool>,
    views: Sender<View>,
    warnings: Arc<Mutex<Vec<Warning>>>,
    kept: Arc<Mutex<Vec<KeptUsage>>>,
    warn_at: u8,
}

impl Sink for FakeSink {
    fn accounts(&self) -> Vec<AccountId> {
        vec![1, 2, 3]
    }
    fn warn_at(&self) -> u8 {
        self.warn_at
    }
    fn changed(&self, view: View) {
        let _ = self.views.send(view);
    }
    fn keep(&self, usage: Vec<KeptUsage>) {
        *self.kept.lock().unwrap() = usage;
    }
    fn agy_warned(&self, warning: Warning) {
        self.agy_warnings.lock().unwrap().push(warning);
    }
    fn restored_agy(&self) -> Option<KeptAgyUsage> {
        *self.agy_kept.lock().unwrap()
    }
    fn keep_agy(&self, usage: KeptAgyUsage) -> bool {
        if self.agy_full.load(Ordering::SeqCst) {
            return false;
        }
        *self.agy_kept.lock().unwrap() = Some(usage);
        true
    }
    fn warned(&self, warning: Warning) {
        self.warnings.lock().unwrap().push(warning);
    }
}

pub(crate) struct Fixture {
    pub(crate) live: Live,
    pub(super) views: Receiver<View>,
    warnings: Arc<Mutex<Vec<Warning>>>,
    kept: Arc<Mutex<Vec<KeptUsage>>>,
    agy_warnings: Arc<Mutex<Vec<Warning>>>,
    agy_kept: Arc<Mutex<Option<KeptAgyUsage>>>,
    agy_full: Arc<AtomicBool>,
    pub(super) dir: TestDir,
}

pub(crate) fn start(warn_at: u8) -> Fixture {
    start_in(warn_at, Shell::Posix)
}

fn start_in(warn_at: u8, shell: Shell) -> Fixture {
    start_with(warn_at, shell, None)
}

fn start_with(warn_at: u8, shell: Shell, agy: Option<KeptAgyUsage>) -> Fixture {
    let (agy_warnings, agy_kept) = (Arc::default(), Arc::new(Mutex::new(agy)));
    let agy_full = Arc::new(AtomicBool::new(false));
    let dir = TestDir::new();
    let (tx, views) = mpsc::channel();
    let warnings = Arc::default();
    let kept = Arc::default();
    let sink = FakeSink {
        views: tx,
        warnings: Arc::clone(&warnings),
        kept: Arc::clone(&kept),
        agy_warnings: Arc::clone(&agy_warnings),
        agy_kept: Arc::clone(&agy_kept),
        agy_full: Arc::clone(&agy_full),
        warn_at,
    };
    let helper = PathBuf::from("/app/cerberus-live");
    let live = Live::start(dir.path(), helper, shell, sink).unwrap();
    Fixture {
        live,
        views,
        warnings,
        kept,
        agy_warnings,
        agy_kept,
        agy_full,
        dir,
    }
}

pub(super) fn env_of(ticket: &Ticket) -> Env {
    let get = |name| {
        ticket
            .env
            .iter()
            .find(|(k, _)| *k == name)
            .map(|(_, v)| v.clone())
    };
    Env {
        pipe: get(PIPE_VAR),
        token: get(TOKEN_VAR),
        messages: false,
        bridge: None,
        bridge_token: None,
    }
}

#[test]
fn with_live_cards_off_a_tab_still_gets_the_hooks_for_its_notes_and_no_others() {
    let fx = start(85);

    let arg = fx.live.notes_arg().unwrap();

    let file = arg.strip_prefix("--settings=").unwrap();
    let written: serde_json::Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
    let hooks: Vec<_> = written["hooks"].as_object().unwrap().keys().collect();
    assert_eq!(hooks, ["SessionStart", "UserPromptSubmit"]);
    assert_eq!(written.as_object().unwrap().len(), 1);
    assert_eq!(Live::off().notes_arg(), None);
}

#[test]
fn a_line_that_changes_nothing_sends_the_page_nothing() {
    let fx = start(85);
    let cwd = fx.dir.path().to_path_buf();
    let ticket = fx.live.register(7, 3, &cwd, &cwd).unwrap();
    let env = env_of(&ticket);
    status_line(&env, &status_of("a", 20.0), false);
    let first = next_view_where(&fx.views, |v| !v.meters.is_empty());

    for _ in 0..3 {
        status_line(&env, &status_of("a", 20.0), false);
    }
    fx.live.refresh();
    status_line(&env, &status_of("a", 21.0), false);

    let next = fx.views.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_ne!(next, first);
    assert_eq!(next.meters[0].five_hour.as_ref().unwrap().used, 21.0);
}

/// Runs the helper as Claude Code would, and returns what it printed.
pub(super) fn status_line(env: &Env, input: &str, pass: bool) -> Vec<u8> {
    let mut args = vec!["status".to_owned()];
    if pass {
        args.push(helper::PASS.to_owned());
    }
    let mut out = Vec::new();
    helper::run(&args, input.as_bytes(), &mut out, env);
    out
}

pub(super) fn next_view_where(views: &Receiver<View>, done: impl Fn(&View) -> bool) -> View {
    loop {
        let view = views.recv_timeout(Duration::from_secs(5)).unwrap();
        if done(&view) {
            return view;
        }
    }
}

#[test]
fn a_status_line_update_reaches_the_tab_card_and_its_accounts_meter() {
    let fx = start(95);
    let ticket = fx
        .live
        .register(7, 2, fx.dir.path(), fx.dir.path())
        .unwrap();

    let printed = status_line(&env_of(&ticket), FAKE_INPUT, false);
    let view = next_view_where(&fx.views, |v| !v.meters.is_empty());

    assert!(printed.is_empty(), "with no line of his own, nothing shows");
    assert_eq!(view.tabs[0].tab, 7);
    assert_eq!(view.tabs[0].context, Some(42.5));
    assert_eq!(view.tabs[0].context_tokens, Some(85_000));
    assert_eq!(view.tabs[0].model.as_deref(), Some("Opus 5.5"));
    assert_eq!(view.meters[0].account, 2);
    assert_eq!(view.meters[0].five_hour.map(|w| w.used), Some(87.2));
    assert!(view.warnings.is_empty(), "87.2 is below 95");
}

#[test]
fn a_shell_tab_takes_the_accounts_status_line_and_never_its_first_folders() {
    let fx = start(85);
    let (home, repo) = (fx.dir.path().join("home"), fx.dir.path().join("repo"));
    fs::create_dir_all(repo.join(".claude")).unwrap();
    fs::create_dir_all(&home).unwrap();
    let line =
        |command: &str| format!(r#"{{"statusLine":{{"type":"command","command":"{command}"}}}}"#);
    fs::write(repo.join(".claude/settings.json"), line("from-the-repo")).unwrap();
    fs::write(home.join("settings.json"), line("from-the-account")).unwrap();
    let written = |ticket: &Ticket| {
        let file = ticket.arg.as_deref().unwrap();
        fs::read_to_string(file.trim_start_matches("--settings=")).unwrap()
    };

    let in_shell = written(&fx.live.register_shell(7, 2, &repo, &home).unwrap());
    let in_tab = written(&fx.live.register(8, 2, &repo, &home).unwrap());

    for (text, has, lacks) in [
        (in_shell, "from-the-account", "from-the-repo"),
        (in_tab, "from-the-repo", "from-the-account"),
    ] {
        assert!(text.contains(has) && !text.contains(lacks), "{text}");
    }
}

#[test]
fn no_dropped_field_reaches_the_view_or_the_settings_file() {
    let fx = start(85);
    let ticket = fx
        .live
        .register(7, 2, fx.dir.path(), fx.dir.path())
        .unwrap();

    status_line(&env_of(&ticket), FAKE_INPUT, false);
    let view = next_view_where(&fx.views, |v| !v.meters.is_empty());
    let settings = std::fs::read_to_string(fx.dir.path().join("live/tab-7.json")).unwrap();

    let shown = serde_json::to_string(&view).unwrap();
    for text in [&shown, &settings] {
        assert!(!text.contains("FAKE-SECRET"), "{text}");
        assert!(!text.contains("someone"), "{text}");
    }
    assert_eq!(
        ticket.arg.as_deref(),
        Some(
            format!(
                "--settings={}",
                fx.dir.path().join("live").join("tab-7.json").display()
            )
            .as_str()
        )
    );
}

#[test]
fn his_status_line_gets_every_byte_and_the_app_still_hears() {
    let fx = start(85);
    let project = fx.dir.path().join("work/.claude");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(
        project.join("settings.json"),
        json!({"statusLine": {"type": "command", "command": "my-line"}}).to_string(),
    )
    .unwrap();
    let ticket = fx
        .live
        .register(4, 1, &fx.dir.path().join("work"), fx.dir.path())
        .unwrap();

    let printed = status_line(&env_of(&ticket), FAKE_INPUT, true);
    next_view_where(&fx.views, |v| !v.meters.is_empty());
    let settings: serde_json::Value =
        serde_json::from_slice(&std::fs::read(fx.dir.path().join("live/tab-4.json")).unwrap())
            .unwrap();

    assert_eq!(printed, FAKE_INPUT.as_bytes());
    assert_eq!(
        settings["statusLine"]["command"],
        "'/app/cerberus-live' status --pass | { my-line\n}"
    );
}

#[test]
fn crossing_the_line_warns_once_and_offers_accounts_below_it() {
    let fx = start(85);
    let work = fx
        .live
        .register(7, 2, fx.dir.path(), fx.dir.path())
        .unwrap();
    let other = fx
        .live
        .register(8, 3, fx.dir.path(), fx.dir.path())
        .unwrap();
    let full = FAKE_INPUT.replace("87.2", "91");

    status_line(&env_of(&other), &full, false);
    next_view_where(&fx.views, |v| v.meters.iter().any(|m| m.account == 3));
    status_line(&env_of(&work), FAKE_INPUT, false);
    let view = next_view_where(&fx.views, |v| v.warnings.len() == 2);
    // The same window again, a little fuller: no second notification.
    status_line(&env_of(&work), &FAKE_INPUT.replace("87.2", "88"), false);
    next_view_where(&fx.views, |v| v.warnings.iter().any(|w| w.used == 88.0));

    let work_warning = view.warnings.iter().find(|w| w.account == 2).unwrap();
    assert_eq!(work_warning.tab, 7);
    assert_eq!(work_warning.offers, [1], "3 is past the line too");
    let notified: Vec<_> = fx
        .warnings
        .lock()
        .unwrap()
        .iter()
        .map(|w| w.account)
        .collect();
    assert_eq!(notified, [3, 2]);

    fx.live.dismiss(2);
    let after = next_view_where(&fx.views, |v| v.warnings.len() == 1);
    assert_eq!(after.warnings[0].account, 3);
}

#[test]
fn a_wrong_token_is_ignored_and_a_closed_tab_empties_its_card() {
    let fx = start(85);
    let ticket = fx
        .live
        .register(7, 2, fx.dir.path(), fx.dir.path())
        .unwrap();
    let forged = Env {
        token: Some("0".repeat(32).into()),
        ..env_of(&ticket)
    };

    status_line(&forged, FAKE_INPUT, false);
    fx.live.closed(&ticket.token);
    let view = next_view_where(&fx.views, |v| v.tabs.is_empty());

    assert!(view.meters.is_empty(), "the forged line reported nothing");
    // A closed tab's token no longer reports; a live tab's line, sent after, proves the first was read.
    status_line(&env_of(&ticket), FAKE_INPUT, false);
    let live = fx
        .live
        .register(9, 1, fx.dir.path(), fx.dir.path())
        .unwrap();
    status_line(&env_of(&live), FAKE_INPUT, false);
    let view = next_view_where(&fx.views, |v| !v.meters.is_empty());
    let reported: Vec<_> = view.meters.iter().map(|m| m.account).collect();
    assert_eq!(reported, [1]);
}

#[test]
fn without_the_pipe_the_helper_still_passes_his_input_on() {
    let env = Env {
        pipe: Some(link::name_for("nobody-listens").into()),
        token: Some("x".into()),
        messages: false,
        bridge: None,
        bridge_token: None,
    };

    assert_eq!(status_line(&env, FAKE_INPUT, true), FAKE_INPUT.as_bytes());
    assert!(status_line(&env, FAKE_INPUT, false).is_empty());
}

#[test]
fn a_limited_chat_is_offered_only_the_accounts_below_the_line() {
    let fx = start(85);
    let other = fx
        .live
        .register(8, 3, fx.dir.path(), fx.dir.path())
        .unwrap();
    assert_eq!(
        fx.live.offers(2),
        Some(vec![1, 3]),
        "nothing reported is below"
    );

    status_line(&env_of(&other), &FAKE_INPUT.replace("87.2", "91"), false);
    next_view_where(&fx.views, |v| v.meters.iter().any(|m| m.account == 3));

    assert_eq!(fx.live.offers(2), Some(vec![1]));
    assert_eq!(fx.live.offers(3), Some(vec![1, 2]));
    assert_eq!(Live::off().offers(2), None);
}

#[test]
fn off_registers_nothing() {
    let live = Live::off();

    assert!(
        live.register(1, 1, Path::new("."), Path::new("."))
            .is_none()
    );
    assert_eq!(live.view(), View::default());
}

pub(super) fn hook(env: &Env, input: &str) {
    let mut out = Vec::new();
    helper::run(&[helper::HOOK.to_owned()], input.as_bytes(), &mut out, env);
    assert!(
        out.is_empty(),
        "a hook prints nothing, so it changes nothing in Claude Code"
    );
}

#[test]
fn replies_from_a_tab_that_keeps_its_own_status_line_never_mark_the_plan_silent() {
    let fx = start_in(85, Shell::PowerShell);
    let project = fx.dir.path().join("work/.claude");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(
        project.join("settings.json"),
        json!({"statusLine": {"type": "command", "command": "my-line"}}).to_string(),
    )
    .unwrap();
    let theirs = fx
        .live
        .register(4, 1, &fx.dir.path().join("work"), fx.dir.path())
        .unwrap();
    let ours = fx
        .live
        .register(7, 2, fx.dir.path(), fx.dir.path())
        .unwrap();
    // The views from registering are stale.
    while fx.views.try_recv().is_ok() {}
    let silent =
        |view: &View, account| view.meters.iter().any(|m| m.account == account && m.silent);
    // Each reply lists another task, so it changes the view once, and waiting for that keeps the replies in order.
    let replies = |ticket: &Ticket| {
        let mut last = None;
        for n in 0..3 {
            let stop = crate::live::hooks::tests::FAKE_STOP
                .replace("aec41a0ac0cf62716", &format!("aec41a0ac0cf6271{n}"));
            hook(&env_of(ticket), &stop);
            last = Some(fx.views.recv_timeout(Duration::from_secs(5)).unwrap());
        }
        last.unwrap()
    };

    let after_theirs = replies(&theirs);
    let after_ours = replies(&ours);

    assert!(
        after_theirs
            .tabs
            .iter()
            .any(|t| t.tab == 4 && t.kept_theirs)
    );
    assert!(
        !silent(&after_theirs, 1),
        "that tab can't report usage, so its replies prove nothing"
    );
    assert!(
        silent(&after_ours, 2),
        "a tab with Cerberus's line still counts"
    );
}

#[test]
fn hooks_fill_the_tabs_outputs_and_tasks_with_no_dropped_field_anywhere() {
    let fx = start(85);
    let ticket = fx
        .live
        .register(7, 2, fx.dir.path(), fx.dir.path())
        .unwrap();
    let written = fx.dir.path().join("out.txt");
    let write = crate::live::hooks::tests::FAKE_WRITE.replace(
        // The fixture's JSON escapes each backslash, so the real path is escaped the same way.
        r#"C:\\work\\out.txt"#,
        serde_json::to_string(&written.to_string_lossy())
            .unwrap()
            .trim_matches('"'),
    );

    hook(&env_of(&ticket), &write);
    next_view_where(&fx.views, |v| !v.tabs[0].outputs.is_empty());
    hook(&env_of(&ticket), crate::live::hooks::tests::FAKE_STOP);
    let view = next_view_where(&fx.views, |v| v.tabs[0].tasks.len() == 2);

    let tab = &view.tabs[0];
    assert_eq!(tab.outputs[0].name, "out.txt");
    assert_eq!(tab.outputs[0].folder, "");
    assert_eq!(
        tab.tasks
            .iter()
            .map(|t| t.label.as_str())
            .collect::<Vec<_>>(),
        // Seen in one report, so they share a start and sort by id.
        ["general-purpose", "shell"]
    );
    let settings = std::fs::read_to_string(fx.dir.path().join("live").join("tab-7.json")).unwrap();
    for text in [serde_json::to_string(&view).unwrap(), settings.clone()] {
        assert!(!text.contains("FAKE-SECRET"), "{text}");
    }
    let settings: serde_json::Value = serde_json::from_str(&settings).unwrap();
    assert_eq!(
        settings["hooks"]["Stop"][0]["hooks"][0]["command"],
        "'/app/cerberus-live' hook"
    );
    for event in ["SessionStart", "UserPromptSubmit"] {
        let hook = &settings["hooks"][event][0]["hooks"][0];
        assert_eq!(hook["command"], "/app/cerberus-live");
        assert_eq!(hook["args"][0], "notes");
    }
    assert!(settings.get("statusLine").is_some());
}

#[test]
fn only_a_file_the_chat_wrote_can_be_opened_and_a_closed_tabs_tasks_end() {
    let fx = start(85);
    let ticket = fx
        .live
        .register(7, 2, fx.dir.path(), fx.dir.path())
        .unwrap();
    hook(&env_of(&ticket), crate::live::hooks::tests::FAKE_STOP);
    next_view_where(&fx.views, |v| v.tabs[0].tasks.len() == 2);

    let refused = fx
        .live
        .open_output(7, &fx.dir.path().join("secret.txt").to_string_lossy());

    assert_eq!(refused.unwrap_err().kind(), std::io::ErrorKind::NotFound);
    fx.live.closed(&ticket.token);
    let again = fx
        .live
        .register(7, 2, fx.dir.path(), fx.dir.path())
        .unwrap();
    let view = next_view_where(&fx.views, |v| !v.tabs.is_empty());
    assert!(view.tabs[0].tasks.is_empty());
    assert_eq!(view.tabs[0].finished, 2);
    assert!(again.arg.is_some());
}

#[test]
fn a_chat_started_in_a_shell_ends_its_tasks_while_the_shell_runs_on() {
    let fx = start(85);
    let shell = fx
        .live
        .register(7, 2, fx.dir.path(), fx.dir.path())
        .unwrap();
    hook(&env_of(&shell), crate::live::hooks::tests::FAKE_STOP);
    next_view_where(&fx.views, |v| v.tabs[0].tasks.len() == 2);
    assert_eq!(fx.live.tasks(7).map(|ids| ids.len()), Some(2));
    assert_eq!(fx.live.tasks(8), None, "a tab that reports nothing");

    fx.live.chat_ended(7);
    let view = next_view_where(&fx.views, |v| v.tabs[0].tasks.is_empty());
    assert_eq!(fx.live.tasks(7), Some(Vec::new()));

    let tab = &view.tabs[0];
    assert_eq!(tab.done.len(), 2);
    assert!(
        tab.done
            .iter()
            .all(|t| t.ended.is_some_and(|e| e >= t.since)),
        "each shows how long it ran"
    );
}

#[test]
fn a_restart_that_registers_before_the_old_exit_still_ends_the_old_tasks() {
    let fx = start(85);
    let old = fx
        .live
        .register(7, 2, fx.dir.path(), fx.dir.path())
        .unwrap();
    hook(&env_of(&old), crate::live::hooks::tests::FAKE_STOP);
    next_view_where(&fx.views, |v| v.tabs[0].tasks.len() == 2);

    let _new = fx
        .live
        .register(7, 2, fx.dir.path(), fx.dir.path())
        .unwrap();
    fx.live.closed(&old.token);
    let view = next_view_where(&fx.views, |v| !v.tabs.is_empty());

    assert!(view.tabs[0].tasks.is_empty());
    assert_eq!(view.tabs[0].finished, 2);
}

#[test]
fn without_an_editor_a_written_file_is_shown_in_its_folder_never_run() {
    let script = Path::new("/work/tools/run.cmd");

    assert_eq!(shown_instead(script).unwrap(), Path::new("/work/tools"));
    assert!(shown_instead(Path::new("run.cmd")).is_err());
}

#[test]
fn the_pane_reads_only_files_the_chat_wrote() {
    let fx = start(85);
    let ticket = fx
        .live
        .register(7, 2, fx.dir.path(), fx.dir.path())
        .unwrap();
    let written = fx.dir.path().join("out.txt");
    std::fs::write(
        &written,
        "fresh text
",
    )
    .unwrap();
    let other = fx.dir.path().join("secret.txt");
    std::fs::write(
        &other,
        "FAKE-SECRET
",
    )
    .unwrap();
    let write = crate::live::hooks::tests::FAKE_WRITE.replace(
        r#"C:\\work\\out.txt"#,
        serde_json::to_string(&written.to_string_lossy())
            .unwrap()
            .trim_matches('"'),
    );
    hook(&env_of(&ticket), &write);
    next_view_where(&fx.views, |v| !v.tabs[0].outputs.is_empty());
    let path = written.to_string_lossy().into_owned();

    let shown = fx.live.read_output(7, &path, |_| None).unwrap();
    let refused = fx.live.read_output(7, &other.to_string_lossy(), |_| None);

    assert!(
        matches!(shown, files::FileView::Text { ref text, base: None, .. } if text == "fresh text
")
    );
    assert_eq!(refused.unwrap_err().kind(), std::io::ErrorKind::NotFound);
    assert!(fx.live.output_stamp(7, &path).is_some());
    assert_eq!(fx.live.output_stamp(7, &other.to_string_lossy()), None);
    assert_eq!(fx.live.output_stamp(8, &path), None, "another tab");
}

pub(super) fn text(reply: Option<FinishedReply>) -> Option<String> {
    reply.map(|reply| reply.text)
}

#[test]
fn a_reply_is_kept_only_from_a_tab_with_messages_on_and_goes_when_it_closes() {
    let fx = start(85);
    let quiet = fx
        .live
        .register(7, 2, fx.dir.path(), fx.dir.path())
        .unwrap();
    let linked = fx
        .live
        .register(8, 3, fx.dir.path(), fx.dir.path())
        .unwrap();
    let with_messages = Env {
        messages: true,
        ..env_of(&linked)
    };

    hook(&env_of(&quiet), crate::live::hooks::tests::FAKE_STOP);
    hook(&with_messages, crate::live::hooks::tests::FAKE_STOP);
    next_view_where(&fx.views, |v| v.tabs.iter().all(|t| t.tasks.len() == 2));

    assert_eq!(fx.live.last_reply(7), None);
    let reply = fx.live.last_reply(8).unwrap();
    assert_eq!(reply.text, "FAKE-SECRET-reply");
    let chat = "747dc9d6-05c0-4623-aa7a-06d23f871b07";
    assert_eq!(reply.chat.as_deref(), Some(chat));
    assert!(reply.at > 0);
    let view = serde_json::to_string(&fx.live.view()).unwrap();
    assert!(
        !view.contains("FAKE-SECRET"),
        "the reply never reaches the cards"
    );
    fx.live.closed(&linked.token);
    assert_eq!(fx.live.last_reply(8), None);
}

/// Mirrors the app's sink on a real profiles file, counting its writes.
struct FileSink {
    accounts: crate::accounts::Accounts,
    writes: Arc<Mutex<u32>>,
}

impl Sink for FileSink {
    fn accounts(&self) -> Vec<AccountId> {
        self.accounts
            .load()
            .map(|p| p.accounts.iter().map(|a| a.id).collect())
            .unwrap_or_default()
    }
    fn warn_at(&self) -> u8 {
        self.accounts.load().map_or(90, |p| p.warn_at)
    }
    fn changed(&self, _view: View) {}
    fn warned(&self, _warning: Warning) {}
    fn keep(&self, usage: Vec<KeptUsage>) {
        *self.writes.lock().unwrap() += 1;
        self.accounts.keep_usage(usage).unwrap();
    }
}

/// A live core on a real profiles file with five accounts, and its count of writes.
fn on_profiles(dir: &TestDir) -> (Live, Arc<Mutex<u32>>) {
    let accounts = crate::accounts::Accounts::new(dir.path(), dir.path().to_path_buf());
    for n in 1..=5 {
        accounts
            .add(&format!("acc {n}"), dir.path().join(format!("acc-{n}")))
            .unwrap();
    }
    let writes = Arc::default();
    let sink = FileSink {
        accounts,
        writes: Arc::clone(&writes),
    };
    let live = Live::start(
        dir.path(),
        PathBuf::from("/app/cerberus-live"),
        Shell::Posix,
        sink,
    )
    .unwrap();
    (live, writes)
}

/// Sends one status line as `token`'s tab would at `at`.
fn send_at(live: &Live, token: &str, input: &str, at: u64) {
    live.core.as_ref().unwrap().receive(event::Line {
        token: token.to_owned(),
        event: event::Event::Status(event::status_from(input.as_bytes(), at).unwrap()),
    });
}

#[test]
fn an_idle_tabs_repeat_neither_moves_the_time_nor_replaces_another_tabs_reading() {
    let fx = start(85);
    let dir = fx.dir.path();
    let idle = fx.live.register(7, 2, dir, dir).unwrap().token;
    let busy = fx.live.register(8, 2, dir, dir).unwrap().token;
    let old = FAKE_INPUT.replace("87.2", "44");
    let reading = || {
        let segment = fx.live.view().pool.five_hour[1];
        (segment.used, segment.last_reading)
    };

    send_at(&fx.live, &idle, &old, 1_000);
    send_at(&fx.live, &idle, &old, 2_000);
    assert_eq!(reading(), (Some(44.0), Some(1_000)), "no reply came");

    send_at(&fx.live, &busy, &FAKE_INPUT.replace("87.2", "91"), 3_000);
    fx.live.dismiss(2);
    send_at(&fx.live, &idle, &old, 4_000);
    // `/clear` empties the count, and a window that reset is left out; neither is a reply.
    let mut quiet = event::status_from(old.as_bytes(), 5_000).unwrap();
    quiet.context_tokens = Some(0);
    quiet.five_hour = None;
    fx.live.core.as_ref().unwrap().receive(event::Line {
        token: idle,
        event: event::Event::Status(quiet),
    });
    assert_eq!(reading(), (Some(91.0), Some(3_000)));
    assert_eq!(fx.live.view().pool.seven_day[1].last_reading, Some(3_000));
}

#[test]
fn a_reply_with_the_same_percentages_still_moves_the_time() {
    let fx = start(95);
    let dir = fx.dir.path();
    let token = fx.live.register(7, 2, dir, dir).unwrap().token;
    let at = || fx.live.view().pool.five_hour[1].last_reading;

    send_at(&fx.live, &token, FAKE_INPUT, 1_000);
    send_at(
        &fx.live,
        &token,
        &FAKE_INPUT.replace("80000", "80500"),
        2_000,
    );
    assert_eq!(at(), Some(2_000), "the context grew");
    let cached = FAKE_INPUT
        .replace("80000", "80500")
        .replace("4102444000", "4102444060");
    send_at(&fx.live, &token, &cached, 3_000);
    assert_eq!(at(), Some(3_000), "the prompt cache was renewed");
}

/// A status line every 300 ms, its numbers unchanged, for each tick counted from the first.
fn stream(live: &Live, token: &str, ticks: std::ops::Range<u64>) {
    let core = live.core.as_ref().unwrap();
    for tick in ticks {
        let mut status =
            crate::live::event::status_from(FAKE_INPUT.as_bytes(), 1_000_000 + tick * 300).unwrap();
        // The limits stay while each reply adds to the context.
        status.context_tokens = Some(85_000 + tick);
        core.receive(event::Line {
            token: token.to_owned(),
            event: event::Event::Status(status),
        });
    }
}

#[test]
fn a_streaming_tab_writes_its_usage_once_a_minute_and_the_newest_time_on_quit() {
    let dir = TestDir::new();
    let (live, writes) = on_profiles(&dir);
    let ticket = live.register(7, 2, dir.path(), dir.path()).unwrap();
    let kept_at = || {
        let accounts = crate::accounts::Accounts::new(dir.path(), dir.path().to_path_buf());
        accounts.load().unwrap().usage[0].at
    };

    stream(&live, &ticket.token, 0..200);
    assert_eq!(
        *writes.lock().unwrap(),
        1,
        "the same numbers for a minute are one write"
    );
    assert_eq!(kept_at(), 1_000_000);
    stream(&live, &ticket.token, 200..210);
    assert_eq!(
        *writes.lock().unwrap(),
        2,
        "a minute on, the newer time is written"
    );
    assert_eq!(kept_at(), 1_060_000);

    live.keep_last();
    assert_eq!(kept_at(), 1_062_700, "the quit writes the newest time");
    live.keep_last();
    assert_eq!(*writes.lock().unwrap(), 3, "nothing new, nothing written");
}

/// One minute of status lines every 300 ms from a streaming tab, its numbers unchanged; prints writes and time.
#[test]
#[ignore = "benchmark: cargo test --release --lib bench_ -- --ignored --nocapture"]
fn bench_a_minute_of_status_lines() {
    let dir = TestDir::new();
    let (live, writes) = on_profiles(&dir);
    let ticket = live.register(7, 2, dir.path(), dir.path()).unwrap();
    let started = std::time::Instant::now();
    stream(&live, &ticket.token, 0..200);
    let streamed = started.elapsed();
    let accounts = crate::accounts::Accounts::new(dir.path(), dir.path().to_path_buf());
    let started = std::time::Instant::now();
    for _ in 0..1_000 {
        accounts.load().unwrap();
    }
    println!(
        "200 status lines: {streamed:?}, {} profiles writes; profiles read {:?} each",
        writes.lock().unwrap(),
        started.elapsed() / 1_000
    );
}

/// `FAKE_INPUT` as another chat, with its 5-hour share and nothing in its context yet.
fn status_of(session: &str, used: f64) -> String {
    let mut input: serde_json::Value = serde_json::from_str(FAKE_INPUT).unwrap();
    input["session_id"] = json!(session);
    input["rate_limits"]["five_hour"]["used_percentage"] = json!(used);
    input.to_string()
}

#[test]
fn an_older_status_line_never_replaces_a_newer_ones_numbers() {
    let fx = start(95);
    let ticket = fx
        .live
        .register(7, 2, fx.dir.path(), fx.dir.path())
        .unwrap();
    let older = FAKE_INPUT.replace("42.5", "12.5");

    send_at(&fx.live, &ticket.token, FAKE_INPUT, 20);
    send_at(&fx.live, &ticket.token, &older, 10);

    assert_eq!(fx.live.view().tabs[0].context, Some(42.5));
}

#[test]
fn an_ended_shell_chat_leaves_no_numbers_and_no_reply() {
    let fx = start(95);
    let ticket = fx
        .live
        .register(7, 2, fx.dir.path(), fx.dir.path())
        .unwrap();
    let env = Env {
        messages: true,
        ..env_of(&ticket)
    };
    status_line(&env, FAKE_INPUT, false);
    hook(&env, crate::live::hooks::tests::FAKE_STOP);
    next_view_where(&fx.views, |v| {
        v.tabs[0].context.is_some() && !v.tabs[0].tasks.is_empty()
    });

    fx.live.chat_ended(7);

    let tab = &fx.live.view().tabs[0];
    assert_eq!(
        (tab.context, tab.context_tokens, tab.cache_expires_at),
        (None, None, None)
    );
    assert_eq!(fx.live.last_reply(7), None);
}

/// Both tabs on account 2, tab 7 having crossed the line and tab 8 having replied below it.
fn two_tabs_one_warned(fx: &Fixture) -> (Ticket, Ticket) {
    let add = |tab| {
        fx.live
            .register(tab, 2, fx.dir.path(), fx.dir.path())
            .unwrap()
    };
    let (warned, other) = (add(7), add(8));
    send_at(&fx.live, &other.token, &status_of("two", 50.0), 10);
    send_at(&fx.live, &warned.token, &status_of("one", 90.0), 20);
    assert_eq!(fx.live.view().warnings[0].tab, 7);
    (warned, other)
}

#[test]
fn a_warning_goes_to_another_tab_on_the_account_when_its_own_moves_or_closes() {
    let moved = start(85);
    two_tabs_one_warned(&moved);
    moved
        .live
        .register(7, 3, moved.dir.path(), moved.dir.path())
        .unwrap();
    assert_eq!(moved.live.view().warnings[0].tab, 8);

    let closed = start(85);
    let (warned, _) = two_tabs_one_warned(&closed);
    closed.live.closed(&warned.token);
    assert_eq!(closed.live.view().warnings[0].tab, 8);
}

#[test]
fn a_shell_that_runs_no_chat_is_never_given_the_warning() {
    let fx = start(85);
    let (warned, other) = two_tabs_one_warned(&fx);
    fx.live.closed(&other.token);
    fx.live
        .register(9, 2, fx.dir.path(), fx.dir.path())
        .unwrap();
    fx.live.closed(&warned.token);

    assert_eq!(fx.live.view().warnings[0].tab, 7, "no chat to hand it to");
}

#[test]
fn a_warning_leaves_a_shell_whose_chat_ended_for_a_chat_still_running() {
    let fx = start(85);
    two_tabs_one_warned(&fx);
    assert_eq!(fx.live.view().warnings[0].tab, 7);

    fx.live.chat_ended(7);

    assert_eq!(fx.live.view().warnings[0].tab, 8);
}

#[test]
fn the_new_chats_reply_stays_when_its_clear_is_reported_late() {
    let fx = start(95);
    let ticket = fx
        .live
        .register(7, 2, fx.dir.path(), fx.dir.path())
        .unwrap();
    let reply = |text: &str, at| {
        fx.live.core.as_ref().unwrap().receive(event::Line {
            token: ticket.token.clone(),
            event: event::Event::Tasks(Tasks {
                at,
                tasks: Vec::new(),
                reply: Some(text.to_owned()),
                chat: None,
            }),
        });
    };
    send_at(&fx.live, &ticket.token, &status_of("one", 10.0), 10);
    reply("old", 11);
    reply("new", 30);

    send_at(&fx.live, &ticket.token, &status_of("two", 10.0), 20);

    assert_eq!(text(fx.live.last_reply(7)).as_deref(), Some("new"));
}

/// Runs the helper as Antigravity would, and returns what it printed.
fn agy_line(env: &Env, input: &str) -> String {
    let mut out = Vec::new();
    helper::run(&[agy::MODE.to_owned()], input.as_bytes(), &mut out, env);
    String::from_utf8(out).unwrap()
}

fn hearing() -> (HearAgy, Receiver<agy::Report>) {
    let (tx, heard) = mpsc::channel();
    let hear: HearAgy = Arc::new(move |word| {
        if let agy::Word::Line(report) = word {
            let _ = tx.send(report.clone());
        }
        true
    });
    (hear, heard)
}

#[test]
fn an_agys_status_lines_reach_its_tab_with_no_account_until_it_closes() {
    let fx = start(95);
    let (hear, heard) = hearing();
    let ticket = fx.live.register_agy(7, fx.dir.path(), hear, true).unwrap();
    let env = env_of(&ticket);

    // Heard one by one, since several can carry the same millisecond and overtake each other.
    let mut reports = Vec::new();
    for input in agy::tests::REPLAY.lines() {
        let printed = agy_line(&env, input);
        assert!(printed.contains("Gemini"), "{printed}");
        reports.push(heard.recv_timeout(Duration::from_secs(5)).unwrap());
    }
    assert_eq!(reports.len(), 6);
    assert!(reports[5].chat.is_some());
    // The tab has no Claude account, so a Claude status line on its token counts for none.
    status_line(&env, FAKE_INPUT, false);

    fx.live.closed(&ticket.token);
    agy_line(&env, agy::tests::REPLAY.lines().last().unwrap());
    assert!(heard.recv_timeout(Duration::from_millis(300)).is_err());
    assert!(fx.live.view().meters.is_empty());
}

#[test]
fn a_shell_tabs_link_serves_a_claude_and_an_agy() {
    let fx = start(95);
    let ticket = fx
        .live
        .register(7, 2, fx.dir.path(), fx.dir.path())
        .unwrap();
    let (hear, heard) = hearing();
    fx.live.hear_agy(&ticket.token, hear);

    status_line(&env_of(&ticket), FAKE_INPUT, false);
    agy_line(&env_of(&ticket), agy::tests::REPLAY.lines().nth(3).unwrap());

    next_view_where(&fx.views, |v| !v.meters.is_empty());
    let report = heard.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(report.title.as_deref(), Some("A fake title"));
}

/// Runs the helper as one of Antigravity's hooks would.
fn agy_hook(env: &Env, input: &str) {
    let mut out = Vec::new();
    helper::run(
        &[agy_work::MODE.to_owned()],
        input.as_bytes(),
        &mut out,
        env,
    );
    assert_eq!(out, b"{}", "Antigravity gets no word of its own");
}

#[test]
fn an_agys_hooks_fill_its_cards_and_nothing_else_of_them_reaches_the_app() {
    use agy_work::tests::{CHAT, SUB, hook, tool, written};

    let fx = start(95);
    let env = agy_tab(&fx, 7);
    let (one, two) = (
        native(r"C:\work\one.md").to_string_lossy().into_owned(),
        native(r"C:\work\two.md").to_string_lossy().into_owned(),
    );
    agy_hook(
        &env,
        &hook(CHAT, "PreInvocation", &json!({ "invocationNum": 0 })),
    );
    agy_hook(&env, &written(CHAT, &one));
    next_view_where(&fx.views, |v| v.tabs[0].outputs.len() == 1);
    agy_hook(&env, &written(SUB, &two));
    next_view_where(&fx.views, |v| v.tabs[0].outputs.len() == 2);
    let args = json!({ "CommandLine": "deploy --token FAKE-SECRET", "WaitMsBeforeAsync": 200, "toolSummary": "Deploying" });
    let result = "Duration: 4s\nCommand exited with code 3.\n\nCommand output:\nFAKE-SECRET";
    agy_hook(&env, &tool(CHAT, "run_command", &args, result, ""));
    let view = next_view_where(&fx.views, |v| !v.tabs[0].done.is_empty());

    let shown = &view.tabs[0];
    assert_eq!(shown.outputs[0].path, two, "a subagent's file too");
    assert_eq!(shown.done[0].description.as_deref(), Some("Deploying"));
    assert_eq!(shown.done[0].exit, Some(3));
    assert!(
        !serde_json::to_string(&view)
            .unwrap()
            .contains("FAKE-SECRET")
    );
    assert_eq!(fx.live.written(7), [two, one]);
}

#[test]
fn a_running_command_of_an_agy_shows_with_no_name_and_goes_with_the_program() {
    let fx = start(95);
    let ticket = fx
        .live
        .register_agy(7, fx.dir.path(), Arc::new(|_| true), true)
        .unwrap();
    let busy = r#"{"conversation_id":"a-1","agent_state":"idle","task_count":2}"#;

    agy_line(&env_of(&ticket), busy);

    let view = next_view_where(&fx.views, |v| v.tabs[0].tasks.len() == 2);
    assert!(view.tabs[0].tasks.iter().all(|t| t.description.is_none()));
    assert_eq!(
        fx.live.tasks(7),
        None,
        "closing counts them by the status line"
    );
    fx.live
        .register_agy(7, fx.dir.path(), Arc::new(|_| true), true)
        .unwrap();
    assert!(fx.live.view().tabs[0].tasks.is_empty());
}

#[test]
fn an_agy_without_the_hooks_is_said_to_tell_nothing() {
    let fx = start(95);
    let ticket = fx
        .live
        .register_agy(7, fx.dir.path(), Arc::new(|_| true), true)
        .unwrap();
    assert!(!fx.live.view().tabs[0].untold);

    fx.live.untold(&ticket.token);

    assert!(fx.live.view().tabs[0].untold);
}

#[test]
fn a_hook_of_a_chat_the_tab_no_longer_shows_changes_no_card() {
    use agy_work::tests::{CHAT, written};

    let fx = start(95);
    let hear: HearAgy = Arc::new(|word| matches!(word, agy::Word::Line(_)));
    let ticket = fx.live.register_agy(7, fx.dir.path(), hear, true).unwrap();
    let path = native(r"C:\work\one.md");

    agy_hook(&env_of(&ticket), &written(CHAT, &path.to_string_lossy()));
    agy_line(&env_of(&ticket), &agy_input(0.75, FIFTH));

    let view = next_view_where(&fx.views, |v| v.tabs[0].context.is_some());
    assert!(view.tabs[0].outputs.is_empty());
}

#[test]
fn antigravitys_settings_hold_only_the_status_line_and_sit_in_cerberuss_folder() {
    let fx = start(95);

    let file = fx.live.agy_settings().unwrap();

    assert!(file.starts_with(fx.dir.path()));
    let written: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(written.as_object().unwrap().len(), 1);
    let command = written["statusLine"]["command"].as_str().unwrap();
    assert!(command.ends_with("cerberus-live agy") || command.ends_with("cerberus-live' agy"));
    assert_eq!(Live::off().agy_settings(), None);
}

/// Waits for what a report does after its view is out.
fn until(done: impl Fn() -> bool) {
    for _ in 0..250 {
        if done() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("it never happened");
}

/// One `agy` status line with this much of its 5-hour window left.
fn agy_input(left: f64, context: &str) -> String {
    agy_limits(left, 0.9, context)
}

fn agy_limits(left: f64, week: f64, context: &str) -> String {
    format!(
        r#"{{"conversation_id":"a-1","agent_state":"idle","model":{{"display_name":"Gemini"}},
            "context_window":{context},"email":"FAKE-SECRET-email","plan_tier":"FAKE-SECRET-plan",
            "quota":{{"gemini-5h":{{"remaining_fraction":{left},"reset_time":"2100-01-01T00:00:00Z"}},
                "gemini-weekly":{{"remaining_fraction":{week},"reset_time":"2100-01-02T00:00:00Z"}}}}}}"#
    )
}

const FIFTH: &str = r#"{"used_percentage":20,"current_usage":{}}"#;

fn agy_tab(fx: &Fixture, tab: TabId) -> Env {
    let ticket = fx
        .live
        .register_agy(tab, fx.dir.path(), Arc::new(|_| true), true)
        .unwrap();
    env_of(&ticket)
}

fn agy_used(view: &View) -> Option<f64> {
    view.agy.five_hour[0].used
}

#[test]
fn an_agys_context_and_limits_show_apart_from_every_claude_accounts() {
    let fx = start(95);
    let env = agy_tab(&fx, 7);

    agy_line(&env, &agy_input(0.75, FIFTH));
    let view = next_view_where(&fx.views, |v| agy_used(v).is_some());

    assert_eq!(view.tabs[0].context, Some(20.0));
    assert_eq!(view.tabs[0].account, None);
    assert_eq!(view.tabs[0].model.as_deref(), Some("Gemini"));
    assert_eq!(agy_used(&view), Some(25.0));
    assert!(view.meters.is_empty(), "no Claude account reported");
    assert!(view.pool.five_hour.iter().all(|s| s.used.is_none()));
    until(|| fx.agy_kept.lock().unwrap().is_some());
    let kept = fx.agy_kept.lock().unwrap().unwrap();
    assert_eq!(kept.five_hour.map(|w| w.used), Some(25.0));

    agy_line(
        &env,
        &agy_input(0.75, r#"{"used_percentage":0,"current_usage":null}"#),
    );
    let cleared = next_view_where(&fx.views, |v| v.tabs[0].context.is_none());
    assert_eq!(
        agy_used(&cleared),
        Some(25.0),
        "the limits outlive the chat"
    );
}

#[test]
fn an_idle_agy_tabs_old_numbers_never_replace_a_newer_reading() {
    let fx = start(95);
    let (idle, busy) = (agy_tab(&fx, 7), agy_tab(&fx, 8));
    agy_line(&idle, &agy_input(0.75, FIFTH));
    next_view_where(&fx.views, |v| agy_used(v) == Some(25.0));
    agy_line(&busy, &agy_input(0.5, FIFTH));
    next_view_where(&fx.views, |v| agy_used(v) == Some(50.0));

    agy_line(
        &idle,
        &agy_input(0.75, r#"{"used_percentage":21,"current_usage":{}}"#),
    );
    let view = next_view_where(&fx.views, |v| v.tabs[0].context == Some(21.0));

    assert_eq!(agy_used(&view), Some(50.0));
}

#[test]
fn a_limit_that_is_old_beside_a_new_one_does_not_replace_a_newer_reading() {
    let fx = start(95);
    let (first, second) = (agy_tab(&fx, 7), agy_tab(&fx, 8));
    agy_line(&first, &agy_limits(0.75, 0.9, FIFTH));
    next_view_where(&fx.views, |v| agy_used(v) == Some(25.0));
    agy_line(&second, &agy_limits(0.5, 0.75, FIFTH));
    next_view_where(&fx.views, |v| agy_used(v) == Some(50.0));

    agy_line(&first, &agy_limits(0.75, 0.625, FIFTH));
    let view = next_view_where(&fx.views, |v| v.agy.seven_day[0].used == Some(37.5));

    assert_eq!(agy_used(&view), Some(50.0));
}

#[test]
fn limits_that_could_not_be_saved_are_saved_by_a_later_line_that_says_nothing_new() {
    let fx = start(95);
    let env = agy_tab(&fx, 7);
    fx.agy_full.store(true, Ordering::SeqCst);
    agy_line(&env, &agy_input(0.75, FIFTH));
    next_view_where(&fx.views, |v| agy_used(v) == Some(25.0));
    assert_eq!(*fx.agy_kept.lock().unwrap(), None);

    fx.agy_full.store(false, Ordering::SeqCst);
    agy_line(&env, &agy_input(0.75, FIFTH));

    until(|| fx.agy_kept.lock().unwrap().is_some());
}

#[test]
fn antigravitys_low_limit_warns_once_and_offers_no_account() {
    let fx = start(90);
    let env = agy_tab(&fx, 7);
    agy_line(&env, &agy_input(0.08, FIFTH));
    let view = next_view_where(&fx.views, |v| v.agy_warning.is_some());
    until(|| !fx.agy_warnings.lock().unwrap().is_empty());
    agy_line(&env, &agy_input(0.05, FIFTH));
    next_view_where(&fx.views, |v| {
        v.agy_warning.as_ref().is_some_and(|w| w.used > 94.0)
    });

    assert!(view.agy_warning.unwrap().offers.is_empty());
    assert!(view.warnings.is_empty());
    assert_eq!(fx.agy_warnings.lock().unwrap().len(), 1);
    assert!(fx.warnings.lock().unwrap().is_empty());
    fx.live.dismiss_agy();
    assert_eq!(fx.live.view().agy_warning, None);
}

#[test]
fn with_live_cards_off_an_agy_is_followed_and_shows_nothing() {
    let fx = start(50);
    let (hear, heard) = hearing();
    let ticket = fx.live.register_agy(7, fx.dir.path(), hear, false).unwrap();

    agy_line(&env_of(&ticket), &agy_input(0.1, FIFTH));

    let report = heard.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(report.chat.as_deref(), Some("a-1"));
    fx.live.closed(&ticket.token);
    let view = fx.live.view();
    assert!(view.tabs.is_empty());
    assert_eq!(agy_used(&view), None);
    assert_eq!(*fx.agy_kept.lock().unwrap(), None);
}

#[test]
fn a_line_the_tab_does_not_count_changes_no_card() {
    let fx = start(50);
    let (tx, refused) = mpsc::channel();
    let refuse: HearAgy = Arc::new(move |_| {
        let _ = tx.send(());
        false
    });
    let ticket = fx
        .live
        .register_agy(7, fx.dir.path(), refuse, true)
        .unwrap();

    agy_line(&env_of(&ticket), &agy_input(0.1, FIFTH));
    refused.recv_timeout(Duration::from_secs(5)).unwrap();

    fx.live.closed(&ticket.token);
    assert_eq!(agy_used(&fx.live.view()), None);
}

#[test]
fn antigravitys_limits_from_the_last_run_show_with_their_time() {
    let window = crate::accounts::UsageWindow {
        used: 40.0,
        resets_at: 4_102_444_800,
    };
    let kept = KeptAgyUsage {
        at: 1_000,
        five_hour: Some(window),
        seven_day: None,
        five_hour_at: None,
        seven_day_at: None,
    };

    let fx = start_with(90, Shell::Posix, Some(kept));

    let segment = fx.live.view().agy.five_hour[0];
    assert_eq!((segment.used, segment.as_of), (Some(40.0), Some(1_000)));
}

/// Hands the app one line as if it had been sent at `at`.
fn agy_said(fx: &Fixture, ticket: &Ticket, at: u64, left: f64) {
    let (report, _) = agy::read(agy_input(left, FIFTH).as_bytes(), at).unwrap();
    fx.live.core.as_ref().unwrap().receive(Line {
        token: ticket.token.clone(),
        event: Event::Agy(report),
    });
}

#[test]
fn an_older_low_reading_from_another_tab_neither_shows_nor_warns() {
    let fx = start(90);
    let tab = |id| {
        fx.live
            .register_agy(id, fx.dir.path(), Arc::new(|_| true), true)
            .unwrap()
    };
    let (first, second) = (tab(7), tab(8));

    agy_said(&fx, &first, 2_000, 0.5);
    agy_said(&fx, &second, 1_000, 0.05);

    let view = fx.live.view();
    assert_eq!(agy_used(&view), Some(50.0));
    assert_eq!(view.agy_warning, None);
    assert!(fx.agy_warnings.lock().unwrap().is_empty());
}

#[test]
fn a_line_dated_in_the_future_does_not_hold_back_the_next_ones() {
    let fx = start(95);
    let ticket = fx
        .live
        .register_agy(7, fx.dir.path(), Arc::new(|_| true), true)
        .unwrap();

    agy_said(&fx, &ticket, u64::MAX, 0.75);
    std::thread::sleep(Duration::from_millis(5));
    agy_said(&fx, &ticket, now_ms(), 0.5);

    assert_eq!(agy_used(&fx.live.view()), Some(50.0));
}

/// Hands the app one `claude` status line of `session` as if it had been sent at `at`.
fn claude_said(fx: &Fixture, ticket: &Ticket, at: u64, session: &str, name: Option<&str>) {
    let input = json!({"session_id": session, "session_name": name});
    let status = event::status_from(input.to_string().as_bytes(), at).unwrap();
    fx.live.core.as_ref().unwrap().receive(Line {
        token: ticket.token.clone(),
        event: Event::Status(status),
    });
}

fn chat_name(fx: &Fixture) -> Option<String> {
    fx.live.view().tabs[0].chat_name.clone()
}

fn claude_tab(fx: &Fixture) -> Ticket {
    let dir = fx.dir.path();
    fx.live.register(7, 2, dir, dir).unwrap()
}

#[test]
fn a_chats_name_follows_the_chat_the_tab_shows() {
    let fx = start(85);
    let ticket = claude_tab(&fx);
    assert_eq!(chat_name(&fx), None);

    claude_said(&fx, &ticket, 10, "a", Some("Fake one"));
    assert_eq!(chat_name(&fx).as_deref(), Some("Fake one"));
    claude_said(&fx, &ticket, 20, "a", Some("Fake two"));
    assert_eq!(chat_name(&fx).as_deref(), Some("Fake two"));
    claude_said(&fx, &ticket, 30, "a", None);
    assert_eq!(chat_name(&fx).as_deref(), Some("Fake two"));

    claude_said(&fx, &ticket, 40, "b", None);
    assert_eq!(chat_name(&fx), None, "`/clear` starts a chat with no name");
    claude_said(&fx, &ticket, 35, "a", Some("Fake two"));
    assert_eq!(chat_name(&fx), None, "a late line of the old chat");
    claude_said(&fx, &ticket, 50, "c", Some("Fake three"));
    assert_eq!(
        chat_name(&fx).as_deref(),
        Some("Fake three"),
        "`/resume` opens a named one"
    );
}

#[test]
fn a_restart_keeps_the_name_only_when_it_resumes_the_same_chat() {
    let fx = start(85);
    for (next, kept) in [
        (Some("a"), Some("Fake one")),
        (Some("b"), None),
        (None, None),
    ] {
        let ticket = claude_tab(&fx);
        claude_said(&fx, &ticket, now_ms(), "a", Some("Fake one"));
        fx.live.closed(&ticket.token);
        assert!(fx.live.view().tabs.is_empty());

        fx.live.starting(7, next);
        claude_tab(&fx);

        assert_eq!(chat_name(&fx).as_deref(), kept, "resuming {next:?}");
    }
}

#[test]
fn a_late_line_of_the_old_chat_never_names_the_next_one() {
    let fx = start(85);
    for (next, kept) in [
        (None, None),
        (Some("b"), None),
        (Some("a"), Some("Fake one")),
    ] {
        fx.live.starting(7, Some("a"));
        let old = claude_tab(&fx);
        claude_said(&fx, &old, now_ms(), "a", Some("Fake one"));

        fx.live.starting(7, next);
        // The old exit hasn't landed, so its link still reports.
        claude_said(&fx, &old, now_ms(), "a", Some("Fake one"));
        claude_tab(&fx);

        assert_eq!(chat_name(&fx).as_deref(), kept, "resuming {next:?}");
    }
}

#[test]
fn a_chat_typed_in_a_shell_takes_its_name_with_it_when_it_ends() {
    let fx = start(85);
    let shell = claude_tab(&fx);
    claude_said(&fx, &shell, 10, "a", Some("Fake one"));
    assert_eq!(chat_name(&fx).as_deref(), Some("Fake one"));

    fx.live.chat_ended(7);
    assert_eq!(chat_name(&fx), None);
    claude_said(&fx, &shell, 20, "a", Some("Fake one"));
    assert_eq!(chat_name(&fx), None, "sent before the chat ended");
}

#[test]
fn a_chats_name_goes_to_its_tabs_view_and_nowhere_else() {
    let fx = start(85);
    let ticket = claude_tab(&fx);

    status_line(&env_of(&ticket), FAKE_INPUT, false);
    let mut view = next_view_where(&fx.views, |v| !v.warnings.is_empty());
    until(|| !fx.warnings.lock().unwrap().is_empty());

    let name = view.tabs[0].chat_name.take();
    assert_eq!(name.as_deref(), Some("Fake chat name"));
    let kept = fx.kept.lock().unwrap().clone();
    assert!(!kept.is_empty());
    let mut texts = vec![
        serde_json::to_string(&view).unwrap(),
        serde_json::to_string(&*fx.warnings.lock().unwrap()).unwrap(),
        serde_json::to_string(&kept).unwrap(),
        format!("{:?} {:?}", ticket.arg, ticket.env),
    ];
    for file in std::fs::read_dir(fx.dir.path().join("live")).unwrap() {
        texts.push(std::fs::read_to_string(file.unwrap().path()).unwrap());
    }
    for text in texts {
        assert!(!text.contains("Fake chat name"), "{text}");
    }
}
