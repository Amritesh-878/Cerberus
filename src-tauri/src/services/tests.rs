use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use super::*;
use crate::accounts::testdir::TestDir;
use crate::services::url::strip_escapes;
use crate::sessions::procs::is_running;

const WAIT: Duration = Duration::from_secs(40);

/// What a chat did: the service, what, and the tab.
pub(super) type By = Arc<Mutex<Vec<(ServiceId, Did, TabId)>>>;

#[derive(Default)]
pub(super) struct TestSink {
    pub(super) views: Arc<Mutex<Vec<View>>>,
    pub(super) by: By,
    made_room: Arc<AtomicUsize>,
    pub(super) held: Option<Arc<Held>>,
}

/// Keeps the first start in its shell lookup until every other start has answered, then finds no shell.
#[derive(Default)]
pub(super) struct Held {
    others: usize,
    answered: AtomicUsize,
    asked: AtomicUsize,
}

impl Held {
    fn wait(&self) -> Option<ProgramChoice> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let start = Instant::now();
        while self.answered.load(Ordering::SeqCst) < self.others
            && start.elapsed() < Duration::from_secs(3)
        {
            thread::sleep(Duration::from_millis(5));
        }
        None
    }
}

impl Sink for TestSink {
    fn changed(&self, view: View) {
        self.views.lock().unwrap().push(view);
    }

    fn shell(&self, _wanted: Option<&str>) -> Option<ProgramChoice> {
        match &self.held {
            Some(held) => held.wait(),
            None => test_shell(),
        }
    }

    fn end_closing(&self) {
        self.made_room.fetch_add(1, Ordering::SeqCst);
    }

    fn by_chat(&self, service: ServiceId, did: Did, tab: TabId) {
        self.by.lock().unwrap().push((service, did, tab));
    }
}

#[cfg(windows)]
fn test_shell() -> Option<ProgramChoice> {
    crate::programs::Finder::from_env()
        .choices()
        .into_iter()
        .find(|c| c.id == "powershell" && c.program.is_some())
}

#[cfg(unix)]
fn test_shell() -> Option<ProgramChoice> {
    Some(ProgramChoice {
        id: "sh".into(),
        label: "sh".into(),
        program: Some("/bin/sh".into()),
        args: vec!["-l".into()],
        image_paste_key: None,
        is_shell: true,
        install_command: None,
        install_shell: None,
        searched: None,
    })
}

// Starts a child that outlives the shell's own wish to exit, prints a fake address, then exits.
#[cfg(windows)]
const STAND_IN: &str = "$c = Start-Process -FilePath powershell -ArgumentList '-NoProfile','-Command','Start-Sleep 120' -PassThru -WindowStyle Hidden; Write-Output \"child=$($c.Id)=\"; Write-Output 'ready on http://localhost:4321'; Start-Sleep 2; exit 3";
#[cfg(unix)]
const STAND_IN: &str =
    "sleep 120 & echo \"child=$!=\"; echo 'ready on http://localhost:4321'; sleep 2; exit 3";

#[cfg(windows)]
pub(super) const STAYS_UP: &str = "$c = Start-Process -FilePath powershell -ArgumentList '-NoProfile','-Command','Start-Sleep 120' -PassThru -WindowStyle Hidden; Write-Output \"child=$($c.Id)=\"; Start-Sleep 120";
#[cfg(unix)]
pub(super) const STAYS_UP: &str = "sleep 120 & echo \"child=$!=\"; sleep 120";

pub(super) fn draft(command: &str, restart: bool) -> Draft {
    Draft {
        name: "stand-in".into(),
        command: command.into(),
        folder: None,
        shell: None,
        start_with_app: false,
        restart,
    }
}

fn services(dir: &TestDir) -> (Services, Arc<Mutex<Vec<View>>>) {
    let views = Arc::default();
    let sink = TestSink {
        views: Arc::clone(&views),
        ..TestSink::default()
    };
    (
        Services::new(dir.path(), dir.path().to_path_buf(), sink),
        views,
    )
}

/// The child pids the stand-in printed so far, from the replayed output.
fn children(services: &Services, id: ServiceId) -> Vec<u32> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let into = Arc::clone(&seen);
    let watch = services
        .watch(id, move |bytes| {
            into.lock().unwrap().extend_from_slice(bytes)
        })
        .unwrap();
    services.unwatch(watch);
    let text = strip_escapes(&String::from_utf8_lossy(&seen.lock().unwrap()));
    text.split("child=")
        .skip(1)
        .filter_map(|rest| rest.split('=').next()?.trim().parse().ok())
        .collect()
}

pub(super) fn wait_for(what: &str, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < WAIT, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(50));
    }
}

fn phase(services: &Services) -> Phase {
    services.view().services[0].phase
}

fn gone(pid: u32) -> bool {
    !is_running(pid)
}

#[test]
fn a_service_that_exits_is_restarted_and_its_last_child_goes_with_it() {
    let dir = TestDir::new();
    let (services, views) = services(&dir);
    services.add(&draft(STAND_IN, true)).unwrap();

    services.start(0).unwrap();
    wait_for("the address", || services.url(0).is_some());
    let url = services.url(0);
    wait_for("a second run", || children(&services, 0).len() >= 2);
    let pids = children(&services, 0);

    assert_eq!(url.as_deref(), Some("http://localhost:4321/"));
    wait_for("the first run's child to end", || gone(pids[0]));
    let seen: Vec<Phase> = views
        .lock()
        .unwrap()
        .iter()
        .map(|v| v.services[0].phase)
        .collect();
    assert!(seen.contains(&Phase::Restarting), "{seen:?}");

    services.stop(0).unwrap();
    assert_eq!(phase(&services), Phase::Stopped);
    assert_eq!(services.url(0), None);
    wait_for("the second run's child to end", || gone(pids[1]));
}

#[test]
fn stop_ends_the_shell_and_every_child_and_no_restart_follows() {
    let dir = TestDir::new();
    let (services, _) = services(&dir);
    services.add(&draft(STAYS_UP, true)).unwrap();
    services.start(0).unwrap();
    wait_for("the child", || !children(&services, 0).is_empty());
    let child = children(&services, 0)[0];
    assert!(is_running(child));

    services.stop(0).unwrap();

    wait_for("the child to end", || gone(child));
    thread::sleep(Duration::from_millis(1500));
    assert_eq!(
        phase(&services),
        Phase::Stopped,
        "Stop caused the exit, so nothing restarts"
    );
    assert_eq!(children(&services, 0).len(), 1);
}

#[test]
fn a_start_that_lands_after_a_stop_ends_its_whole_tree_at_once() {
    let dir = TestDir::new();
    let (services, _) = services(&dir);
    services.add(&draft(STAYS_UP, false)).unwrap();
    services.start(0).unwrap();
    wait_for("the child", || !children(&services, 0).is_empty());
    let child = children(&services, 0)[0];
    let (session, generation) = {
        let state = services.inner.state();
        let run = &state.runs[&0];
        (run.session.unwrap(), run.generation)
    };

    // As a spawn that finishes after a stop, or after the quit's stop_all, has raised the generation.
    services.inner.started(0, generation + 1, session);

    let quick = Instant::now();
    while !gone(child) && quick.elapsed() < Duration::from_millis(1500) {
        thread::sleep(Duration::from_millis(50));
    }
    assert!(
        gone(child),
        "the child went with the late start, not after a grace"
    );
    services.stop_all();
}

#[test]
fn stopping_every_service_waits_for_a_start_still_landing() {
    let dir = TestDir::new();
    let (services, _) = services(&dir);
    services.inner.state().landing = 1;
    let inner = Arc::clone(&services.inner);
    let lands = thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        drop(crate::services::run::Landing(&inner));
    });

    let started = Instant::now();
    services.stop_all();

    assert!(started.elapsed() >= Duration::from_millis(250));
    lands.join().unwrap();
}

#[test]
fn without_restart_an_exit_leaves_it_stopped() {
    let dir = TestDir::new();
    let (services, _) = services(&dir);
    services.add(&draft("exit 3", false)).unwrap();

    services.start(0).unwrap();

    wait_for("the exit", || phase(&services) == Phase::Stopped);
    thread::sleep(Duration::from_millis(1500));
    assert_eq!(phase(&services), Phase::Stopped);
}

#[test]
fn a_start_after_the_app_stopped_its_services_is_refused() {
    let dir = TestDir::new();
    let (services, _) = services(&dir);
    services.add(&draft("exit 3", false)).unwrap();

    services.stop_all();
    services.start(0).unwrap();

    assert_eq!(phase(&services), Phase::Stopped);
}

#[test]
fn the_list_comes_back_after_a_restart_of_the_app_and_never_holds_the_command() {
    let dir = TestDir::new();
    {
        let (services, _) = services(&dir);
        services
            .add(&draft("echo FAKE-SECRET-token", true))
            .unwrap();
        services.fold(true).unwrap();
    }

    let (again, _) = services(&dir);

    let view = again.view();
    assert!(view.folded);
    assert_eq!(view.services[0].name, "stand-in");
    assert_eq!(view.services[0].phase, Phase::Stopped);
    assert!(
        !serde_json::to_string(&view)
            .unwrap()
            .contains("FAKE-SECRET")
    );
    assert_eq!(again.command(0).unwrap(), "echo FAKE-SECRET-token");
}

#[test]
fn the_order_and_the_one_line_rows_are_the_users_and_outlive_a_restart_and_an_edit() {
    let dir = TestDir::new();
    let named = |name: &str| Draft {
        name: name.into(),
        ..draft("exit 0", false)
    };
    let names = |view: &View| {
        let services = view.services.iter();
        services
            .map(|s| format!("{}{}", s.name, if s.small { " -" } else { "" }))
            .collect::<Vec<_>>()
    };
    {
        let (services, _) = services(&dir);
        for name in ["a", "b", "c"] {
            services.add(&named(name)).unwrap();
        }
        let view = services.put_before(2, Some(0)).unwrap();
        assert_eq!(names(&view), ["c", "a", "b"]);
        assert_eq!(
            names(&services.put_before(2, None).unwrap()),
            ["a", "b", "c"]
        );
        assert_eq!(
            names(&services.put_before(1, Some(1)).unwrap()),
            ["a", "b", "c"]
        );
        // The one it was dropped on is gone by now.
        assert_eq!(
            names(&services.put_before(0, Some(9)).unwrap()),
            ["b", "c", "a"]
        );
        assert!(services.put_before(9, None).is_err());
        assert!(services.shrink(9, true).is_err());
        services.shrink(1, true).unwrap();
        services.update(1, &named("b2")).unwrap();
    }

    let (again, _) = services(&dir);

    assert_eq!(names(&again.view()), ["b2 -", "c", "a"]);
    assert_eq!(names(&again.shrink(1, false).unwrap()), ["b2", "c", "a"]);
}

#[test]
fn starts_at_the_same_moment_are_one_start() {
    const STARTS: usize = 8;
    for _ in 0..20 {
        let dir = TestDir::new();
        let held = Arc::new(Held {
            others: STARTS - 1,
            answered: AtomicUsize::new(0),
            asked: AtomicUsize::new(0),
        });
        let sink = TestSink {
            held: Some(Arc::clone(&held)),
            ..TestSink::default()
        };
        let services = Services::new(dir.path(), dir.path().to_path_buf(), sink);
        services.add(&draft("x", true)).unwrap();
        let together = Barrier::new(STARTS);
        thread::scope(|scope| {
            for _ in 0..STARTS {
                scope.spawn(|| {
                    together.wait();
                    services.start(0).unwrap();
                    held.answered.fetch_add(1, Ordering::SeqCst);
                });
            }
        });

        assert_eq!(held.asked.load(Ordering::SeqCst), 1);
        assert_eq!(services.inner.state().runs[&0].generation, 1);
    }
}

#[test]
fn removing_a_service_stops_it_and_forgets_it() {
    let dir = TestDir::new();
    let (services, _) = services(&dir);
    services.add(&draft(STAYS_UP, false)).unwrap();
    services.start(0).unwrap();
    wait_for("the child", || !children(&services, 0).is_empty());
    let child = children(&services, 0)[0];

    services.remove(0).unwrap();

    assert!(services.view().services.is_empty());
    wait_for("the child to end", || gone(child));
    assert!(matches!(services.start(0), Err(StoreError::Gone)));
}

#[test]
fn a_change_that_cannot_be_saved_changes_nothing() {
    let dir = TestDir::new();
    let (services, _) = services(&dir);
    services.add(&draft(STAYS_UP, false)).unwrap();
    services.start(0).unwrap();
    wait_for("the child", || !children(&services, 0).is_empty());
    let child = children(&services, 0)[0];
    // A folder where the file goes makes every later write fail, on both platforms.
    std::fs::remove_file(dir.path().join("services.json")).unwrap();
    std::fs::create_dir(dir.path().join("services.json")).unwrap();
    let mut other = draft("echo two", false);
    other.name = "two".into();
    let mut renamed = draft("echo changed", false);
    renamed.name = "renamed".into();

    assert!(services.add(&other).is_err());
    assert!(services.update(0, &renamed).is_err());
    assert!(services.remove(0).is_err());
    assert!(services.fold(true).is_err());

    let view = services.view();
    assert_eq!(view.services.len(), 1);
    assert_eq!(view.services[0].name, "stand-in");
    assert_eq!(services.command(0).unwrap(), STAYS_UP);
    assert!(!view.folded);
    assert!(is_running(child), "a failed remove leaves it running");
    assert!(
        matches!(services.add(&other), Err(StoreError::Io(_))),
        "the name is still free, only the write failed"
    );
    services.stop(0).unwrap();
    wait_for("the child to end", || gone(child));
}

#[test]
fn every_saved_services_folder_is_known_unless_the_list_did_not_read_whole() {
    let dir = TestDir::new();
    let home = dir.path().join("home");
    let list = |text: &str| {
        std::fs::write(dir.path().join("services.json"), text).unwrap();
        Services::new(dir.path(), home.clone(), TestSink::default()).folders()
    };
    let web = serde_json::to_string(&dir.path().join("web")).unwrap();
    let good = format!(
        r#"{{"id":1,"name":"web","command":"x","folder":{web}}},{{"id":2,"name":"tool","command":"x"}}"#
    );

    let whole = list(&format!(r#"{{"services":[{good}]}}"#));
    let part = list(&format!(r#"{{"services":[{good},{{"name":"no id"}}]}}"#));

    assert_eq!(
        whole.unwrap(),
        [
            ("web".to_owned(), dir.path().join("web")),
            ("tool".to_owned(), home.clone())
        ]
    );
    assert_eq!(part, None);
    assert_eq!(list("not json"), None);
}

#[test]
fn a_start_asked_for_first_ends_what_closed_tabs_still_shut_down() {
    let dir = TestDir::new();
    let made_room = Arc::new(AtomicUsize::new(0));
    let sink = TestSink {
        made_room: Arc::clone(&made_room),
        held: Some(Arc::default()),
        ..TestSink::default()
    };
    let services = Services::new(dir.path(), dir.path().to_path_buf(), sink);

    let id = services.add(&draft("serve", false)).unwrap().services[0].id;
    assert_eq!(made_room.load(Ordering::SeqCst), 0, "before any start");
    services.start(id).unwrap();

    assert_eq!(made_room.load(Ordering::SeqCst), 1);
}

/// Every shell is a file that no system can start.
struct NoProgram(std::path::PathBuf, &'static str);

impl Sink for NoProgram {
    fn changed(&self, _view: View) {}

    fn shell(&self, _wanted: Option<&str>) -> Option<ProgramChoice> {
        Some(ProgramChoice {
            id: self.1.into(),
            label: self.1.into(),
            program: Some(self.0.to_string_lossy().into_owned()),
            args: vec!["-l".into()],
            image_paste_key: None,
            is_shell: true,
            install_command: None,
            install_shell: None,
            searched: None,
        })
    }

    fn by_chat(&self, _service: ServiceId, _did: Did, _tab: TabId) {}
}

#[test]
fn a_service_that_cant_start_says_why_without_its_command() {
    for shell in ["powershell", "git-bash", "sh"] {
        let dir = TestDir::new();
        let program = dir.path().join("shell.exe");
        std::fs::write(&program, "not a program").unwrap();
        let sink = NoProgram(program, shell);
        let services = Services::new(dir.path(), dir.path().to_path_buf(), sink);
        services
            .add(&draft("serve --token FAKE-SECRET", false))
            .unwrap();

        services.start(0).unwrap();

        wait_for("the failure", || phase(&services) == Phase::Stopped);
        let problem = services.view().services[0].problem.clone().unwrap();
        assert!(problem.contains("shell.exe"), "{problem}");
        // "FAKE-SECRET" as PowerShell gets it holds this, whatever comes before it.
        for command in [
            "FAKE",
            "Encoded",
            "serve",
            "RgBBAEsARQAt",
            "YAQQBLAEUALQ",
            "GAEEASwBFAC0A",
        ] {
            assert!(!problem.contains(command), "{shell}: {problem}");
        }
    }
}

#[cfg(unix)]
const IGNORES_TERM: &str =
    "sh -c 'trap \"\" TERM HUP; echo \"child=$$=\"; sleep 120; sleep 120' & wait";

#[cfg(unix)]
#[test]
fn a_quit_waits_for_a_service_that_ignores_term_and_ends_it_for_good() {
    for stopped_before in [false, true] {
        let dir = TestDir::new();
        let (services, _) = services(&dir);
        services.add(&draft(IGNORES_TERM, false)).unwrap();
        services.start(0).unwrap();
        wait_for("the child", || !children(&services, 0).is_empty());
        let child = children(&services, 0)[0];
        if stopped_before {
            services.stop(0).unwrap();
            assert!(is_running(child), "it has its grace");
        }

        let started = Instant::now();
        services.stop_all();

        // Killed, it only waits to be reaped.
        thread::sleep(Duration::from_millis(300));
        assert!(gone(child), "stopped before: {stopped_before}");
        assert!(started.elapsed() < Duration::from_secs(8));
    }
}

#[test]
fn a_quit_waits_for_a_stop_that_has_not_ended_its_programs_yet() {
    let dir = TestDir::new();
    let (services, _) = services(&dir);
    services.add(&draft(STAYS_UP, false)).unwrap();
    services.start(0).unwrap();
    wait_for("the child", || !children(&services, 0).is_empty());
    let child = children(&services, 0)[0];
    let inner = Arc::clone(&services.inner);
    // A stop holds the programs from here until it ends them.
    let cut = inner.state().cut(0).unwrap();
    let stopping = thread::spawn(move || {
        thread::sleep(Duration::from_millis(500));
        inner.end(cut);
    });

    services.stop_all();

    let since = Instant::now();
    while !gone(child) && since.elapsed() < Duration::from_millis(300) {
        thread::sleep(Duration::from_millis(20));
    }
    assert!(gone(child));
    stopping.join().unwrap();
}
