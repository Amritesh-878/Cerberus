use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::accounts::testdir::TestDir;
use crate::checklist::list::Raw;
use crate::services::chat::{Action, Did, Wanted};
use crate::services::folders::{TabFolders, real};
use crate::services::store::Draft;
use crate::services::tests::{By, STAYS_UP, TestSink, draft, wait_for};
use crate::services::{Cause, Phase, Services};

const TAB: u32 = 7;
/// Answers by itself, so no real server or tunnel runs.
#[cfg(windows)]
const SERVES: &str = "Write-Output 'ready on http://localhost:4321'; Start-Sleep 60";
#[cfg(unix)]
const SERVES: &str = "echo 'ready on http://localhost:4321'; sleep 60";
/// Not a program, so the shell's own error comes back.
const BROKEN: &str = "nosuch-program run --token FAKE-SECRET-token-0000";

struct Desk {
    services: Services,
    by: By,
    dir: TestDir,
}

/// A home with two projects, `web` and `api`, and a start that waits `wait` for its address.
fn desk(wait: Duration) -> Desk {
    let dir = TestDir::new();
    for folder in ["home/web/app", "home/api"] {
        fs::create_dir_all(dir.path().join(folder)).unwrap();
    }
    let sink = TestSink::default();
    let by = Arc::clone(&sink.by);
    let mut services = Services::new(dir.path(), dir.path().join("home"), sink);
    Arc::get_mut(&mut services.inner).unwrap().start_wait = wait;
    Desk { services, by, dir }
}

impl Desk {
    fn at(&self, folder: &str) -> PathBuf {
        self.dir.path().join("home").join(folder)
    }

    fn tab(&self, folder: &str) -> TabFolders {
        TabFolders {
            own: Some(self.at(folder)),
            others: Vec::new(),
        }
    }

    fn add(&self, name: &str, folder: Option<&str>, command: &str) -> u32 {
        let draft = Draft {
            name: name.to_owned(),
            folder: folder.map(|f| self.at(f)),
            ..draft(command, false)
        };
        self.services
            .add(&draft)
            .unwrap()
            .services
            .last()
            .unwrap()
            .id
    }

    fn control(&self, folder: &str, id: u32, action: Action) -> (String, bool) {
        self.services
            .control_by_chat((TAB, &self.tab(folder)), id, action)
    }

    fn wanted(&self, name: &str, command: &str, folder: Option<&str>) -> Result<Draft, String> {
        let wanted = Wanted {
            name: name.to_owned(),
            command: Raw(command.to_owned()),
            folder: folder.map(str::to_owned),
        };
        self.services.proposed(&self.tab("web"), &wanted)
    }
}

const LONG: Duration = Duration::from_secs(40);
const SHORT: Duration = Duration::from_millis(300);

#[test]
fn a_chat_reads_its_projects_services_and_only_counts_the_others() {
    let desk = desk(SHORT);
    let web = desk.add("site", Some("web/app"), "x --token FAKE-SECRET-token-0000");
    desk.add("private-api", Some("api"), "y");
    desk.add("private-home", None, "z");

    let (said, error) = desk.services.read_by_chat(&desk.tab("web"), None, None);

    assert!(!error);
    assert!(
        said.starts_with(&format!("{web} \"site\": stopped\n")),
        "{said}"
    );
    assert!(
        said.contains("2 other services belong to other projects."),
        "{said}"
    );
    assert!(said.contains("A new service's command runs in"), "{said}");
    for hidden in ["private", "FAKE", "api"] {
        assert!(!said.contains(hidden), "{said}");
    }
}

#[test]
fn a_guessed_number_answers_as_one_that_does_not_exist_and_does_nothing() {
    let desk = desk(SHORT);
    let other = desk.add("private-api", Some("api"), SERVES);
    let none = other + 50;
    let tab = desk.tab("web");
    let as_none = |said: String| said.replace(&other.to_string(), &none.to_string());

    let (read, error) = desk.services.read_by_chat(&tab, Some(other), None);
    assert!(error);
    assert_eq!(
        as_none(read),
        desk.services.read_by_chat(&tab, Some(none), None).0
    );
    for action in [Action::Start, Action::Stop, Action::Restart] {
        let (said, error) = desk.control("web", other, action);
        assert!(error);
        assert_eq!(as_none(said), desk.control("web", none, action).0);
    }

    assert_eq!(desk.services.view().services[0].phase, Phase::Stopped);
    assert!(desk.by.lock().unwrap().is_empty());
}

#[test]
fn a_start_answers_with_the_address_as_soon_as_it_shows() {
    let desk = desk(LONG);
    let id = desk.add("site", Some("web"), SERVES);

    let (said, error) = desk.control("web", id, Action::Start);
    let (again, _) = desk.control("web", id, Action::Start);
    let (stopped, _) = desk.control("web", id, Action::Stop);
    let (twice, _) = desk.control("web", id, Action::Stop);

    assert_eq!(
        (said.as_str(), error),
        ("\"site\" is running at http://localhost:4321/.", false)
    );
    assert!(again.contains("It was already on"), "{again}");
    assert_eq!(stopped, "Stopped \"site\".");
    assert_eq!(twice, "\"site\" was not running.");
    assert_eq!(
        *desk.by.lock().unwrap(),
        [(id, Did::Started, TAB), (id, Did::Stopped, TAB)],
        "only what the chat really did"
    );
}

#[test]
fn a_service_with_no_address_says_so_after_the_wait() {
    let desk = desk(Duration::from_secs(3));
    let id = desk.add("worker", Some("web"), STAYS_UP);
    let from = Instant::now();

    let (said, error) = desk.control("web", id, Action::Start);

    assert!(from.elapsed() >= Duration::from_secs(3));
    assert!(
        !error && said.contains("has printed no address so far"),
        "{said}"
    );
    let quick = Instant::now();
    desk.control("web", id, Action::Start);
    assert!(
        quick.elapsed() < Duration::from_secs(1),
        "one past its wait answers at once"
    );
    desk.services.stop_all();
}

#[test]
fn a_failed_start_gives_its_last_lines_and_never_the_command() {
    let desk = desk(LONG);
    let id = desk.add("broken", Some("web"), BROKEN);

    let (said, error) = desk.control("web", id, Action::Start);
    let (read, _) = desk
        .services
        .read_by_chat(&desk.tab("web"), Some(id), Some(200));

    assert!(error);
    for said in [said, read] {
        assert!(said.contains("stopped by itself with exit code"), "{said}");
        assert!(
            said.contains("nosuch-program"),
            "the shell's error shows: {said}"
        );
        for part in ["FAKE", "SECRET", "run --token"] {
            assert!(!said.contains(part), "{said}");
        }
    }
}

#[test]
fn an_older_commands_echo_stays_hidden_after_an_edit() {
    let desk = desk(LONG);
    let id = desk.add("broken", Some("web"), BROKEN);
    desk.control("web", id, Action::Start);
    let edited = Draft {
        name: "broken".to_owned(),
        folder: Some(desk.at("web")),
        ..draft("exit 0", false)
    };
    desk.services.update(id, &edited).unwrap();

    desk.control("web", id, Action::Start);
    let (read, _) = desk
        .services
        .read_by_chat(&desk.tab("web"), Some(id), Some(200));

    assert!(
        read.contains("nosuch-program") && !read.contains("FAKE"),
        "{read}"
    );
}

#[test]
fn a_stop_or_a_quit_ends_the_wait() {
    for quit in [false, true] {
        let desk = desk(LONG);
        let id = desk.add("worker", Some("web"), STAYS_UP);
        let services = desk.services.clone();
        let ends = thread::spawn(move || {
            wait_for("the start", || {
                services.view().services[0].phase == Phase::Running
            });
            if quit {
                services.stop_all();
            } else {
                services.stop(id).unwrap();
            }
        });

        let (said, error) = desk.control("web", id, Action::Start);

        ends.join().unwrap();
        let expected = if quit {
            "Cerberus is closing"
        } else {
            "was stopped before"
        };
        assert!(error && said.contains(expected), "{said}");
    }
}

#[test]
fn a_request_fills_the_popup_and_saves_and_runs_nothing() {
    let desk = desk(SHORT);

    let asked = desk.wanted(" site ", " npm run dev ", None).unwrap();
    let inside = desk.wanted("site", "npm run dev", Some("app")).unwrap();

    assert_eq!(
        (asked.name.as_str(), asked.command.as_str()),
        ("site", "npm run dev")
    );
    assert!(!asked.start_with_app && asked.restart && asked.shell.is_none());
    assert!(asked.folder.unwrap().ends_with("web"));
    assert!(inside.folder.unwrap().ends_with("app"));
    assert!(desk.services.view().services.is_empty());
    assert!(!desk.dir.path().join("services.json").exists());
}

#[test]
fn a_folder_elsewhere_and_a_folder_that_is_not_there_get_one_answer() {
    let desk = desk(SHORT);
    let elsewhere = desk.at("api").to_string_lossy().into_owned();

    let refused = desk.wanted("site", "x", Some(&elsewhere)).unwrap_err();

    for folder in ["../api", "gone", "..", "/"] {
        assert_eq!(desk.wanted("site", "x", Some(folder)).unwrap_err(), refused);
    }
    assert!(!refused.contains("api"), "{refused}");
}

#[test]
fn a_request_with_a_hidden_character_is_refused_without_its_text() {
    let desk = desk(SHORT);
    let padded = format!("npm run dev{}& FAKE-SECRET", " ".repeat(400));
    for command in [
        "echo FAKE-SECRET\u{202e}ved nur mpn",
        "echo FAKE-SECRET\u{200b}",
        "echo FAKE-SECRET\nrm x",
        "echo\tFAKE-SECRET",
        "echo\u{a0}FAKE-SECRET",
        "echo \u{1b}[8mFAKE-SECRET",
        padded.as_str(),
        "",
    ] {
        let refused = desk.wanted("site", command, None).unwrap_err();
        assert!(!refused.contains("FAKE"), "{refused}");
    }
    assert!(desk.wanted("si\u{202e}te", "x", None).is_err());
    assert!(
        desk.wanted("s\u{ef}te \u{2192}", "echo 'gr\u{fc}n'", None)
            .is_ok()
    );
}

#[test]
fn a_name_in_use_is_refused_here_and_made_free_for_another_projects() {
    let desk = desk(SHORT);
    let mine = desk.add("site", Some("web"), "x");
    desk.add("shared", Some("api"), "x");
    desk.add("shared 2", Some("api"), "x");

    let refused = desk.wanted("SITE", "x", None).unwrap_err();
    let free = desk.wanted("shared", "x", None).unwrap();

    assert!(
        refused.contains(&format!("service {mine} already")),
        "{refused}"
    );
    assert_eq!(free.name, "shared 3");
}

#[test]
fn an_approved_service_starts_and_the_chat_hears_what_changed_but_not_the_command() {
    let desk = desk(LONG);
    let tab = desk.tab("web");
    let asked = desk.wanted("site", "npm run dev", None).unwrap();
    let approved = Draft {
        name: "my site".to_owned(),
        command: SERVES.to_owned(),
        ..asked.clone()
    };

    let added = desk.services.add_for_chat(TAB, &asked, &approved).unwrap();
    let (said, error) = desk.services.added_for_chat(&tab, &asked, &added, false);

    assert_eq!(
        said,
        format!(
            "The user approved it: service {}, \"my site\". The user picked that name. The user changed its command. \"my site\" is running at http://localhost:4321/.",
            added.id
        )
    );
    assert!(!error);
    assert_eq!(*desk.by.lock().unwrap(), [(added.id, Did::Started, TAB)]);
    desk.services.stop_all();
}

#[test]
fn a_service_the_user_put_elsewhere_is_out_of_the_chats_sight() {
    let desk = desk(LONG);
    let asked = desk.wanted("site", SERVES, None).unwrap();
    let approved = Draft {
        folder: Some(desk.at("api")),
        ..asked.clone()
    };

    let added = desk.services.add_for_chat(TAB, &asked, &approved).unwrap();
    let (said, _) = desk
        .services
        .added_for_chat(&desk.tab("web"), &asked, &added, false);

    assert!(said.contains("outside this tab's"), "{said}");
    assert!(!said.contains("4321"), "{said}");
    assert!(desk.control("web", added.id, Action::Stop).1);
    desk.services.stop_all();
}

#[test]
fn an_approval_that_cannot_be_saved_says_why_and_adds_nothing() {
    let desk = desk(SHORT);
    let asked = desk.wanted("site", "x", None).unwrap();
    desk.add("site", Some("web"), "x");

    let refused = desk.services.add_for_chat(TAB, &asked, &asked).unwrap_err();

    assert_eq!(refused.to_string(), "another service is named site");
    assert_eq!(desk.services.view().services.len(), 1);
}

/// Prints a tunnel's address with the command's own token in it; the last word only makes it read as a tunnel.
#[cfg(windows)]
const LEAKS: &str = "Write-Output 'https://demo.trycloudflare.com/?token=FAKE-SECRET-token-0000'; Start-Sleep 60 # cloudflared";
#[cfg(unix)]
const LEAKS: &str =
    "echo 'https://demo.trycloudflare.com/?token=FAKE-SECRET-token-0000'; sleep 60 # cloudflared";

#[test]
fn an_address_is_told_without_the_commands_token() {
    let desk = desk(LONG);
    let id = desk.add("tunnel", Some("web"), LEAKS);

    let (started, error) = desk.control("web", id, Action::Start);
    let (list, _) = desk.services.read_by_chat(&desk.tab("web"), None, None);

    assert!(!error);
    let address = "https://demo.trycloudflare.com";
    assert_eq!(desk.services.url(id).as_deref(), Some(address));
    for said in [started, list] {
        assert!(said.contains(address), "{said}");
        assert!(!said.contains("FAKE"), "{said}");
    }
    desk.services.stop_all();
}

impl Desk {
    fn edit(&self, id: u32, folder: &str, command: &str) {
        let name = self.services.view().services[0].name.clone();
        let edited = Draft {
            name,
            folder: Some(self.at(folder)),
            ..draft(command, false)
        };
        self.services.update(id, &edited).unwrap();
    }
}

#[test]
fn a_service_that_moved_since_it_was_seen_is_neither_started_nor_stopped() {
    let desk = desk(LONG);
    let id = desk.add("site", Some("web"), STAYS_UP);
    let seen = desk.services.view().services.remove(0);
    let place = desk.services.place(seen.folder.as_deref()).unwrap();
    desk.edit(id, "api", STAYS_UP);

    let (start, refused) = desk
        .services
        .control_seen(TAB, (&seen, &place), Action::Start);
    assert!(
        refused && start.contains("changed that service's folder"),
        "{start}"
    );
    assert_eq!(desk.services.view().services[0].phase, Phase::Stopped);

    desk.services.start(id).unwrap();
    wait_for("the start", || {
        desk.services.view().services[0].phase == Phase::Running
    });
    let runs = desk.services.inner.state().runs[&id].generation;
    for action in [Action::Stop, Action::Restart] {
        assert_eq!(
            desk.services.control_seen(TAB, (&seen, &place), action),
            (start.clone(), true)
        );
    }
    assert_eq!(desk.services.inner.state().runs[&id].generation, runs);
    assert_eq!(desk.services.view().services[0].phase, Phase::Running);
    assert!(desk.by.lock().unwrap().is_empty());
    desk.services.stop_all();
}

#[test]
fn a_service_that_moves_during_the_wait_is_answered_without_address_or_output() {
    for new_run in [SERVES, BROKEN] {
        let desk = desk(LONG);
        let id = desk.add("site", Some("web"), STAYS_UP);
        let (said, error) = thread::scope(|scope| {
            scope.spawn(|| {
                wait_for("the start", || {
                    desk.services.view().services[0].phase == Phase::Running
                });
                desk.edit(id, "api", new_run);
            });
            desk.control("web", id, Action::Start)
        });

        assert!(
            error && said.contains("changed that service's folder"),
            "{said}"
        );
        assert!(!said.contains("4321") && !said.contains("nosuch"), "{said}");
        desk.services.stop_all();
    }
}

#[test]
fn a_new_folder_drops_what_the_old_one_printed_and_the_same_folder_keeps_it() {
    let desk = desk(LONG);
    let id = desk.add("broken", Some("web"), BROKEN);
    desk.control("web", id, Action::Start);
    let read = |folder: &str| {
        desk.services
            .read_by_chat(&desk.tab(folder), Some(id), Some(200))
            .0
    };

    desk.edit(id, "web", "exit 0");
    assert!(read("web").contains("nosuch-program"));

    desk.edit(id, "api", "exit 0");
    let said = read("api");
    assert!(said.contains("It has printed nothing."), "{said}");
    assert!(!said.contains("exit code"), "{said}");
    assert!(desk.services.inner.state().runs[&id].commands.is_empty());
}

#[test]
fn a_running_service_that_moves_ends_and_only_its_new_run_is_kept() {
    let desk = desk(LONG);
    let id = desk.add("site", Some("web"), STAYS_UP);
    desk.services.start(id).unwrap();
    let read = |folder: &str| {
        desk.services
            .read_by_chat(&desk.tab(folder), Some(id), None)
            .0
    };
    wait_for("the child", || read("web").contains("child="));

    desk.edit(id, "api", SERVES);

    wait_for("the address", || desk.services.url(id).is_some());
    assert!(!read("api").contains("child="), "{}", read("api"));
    desk.services.stop_all();
}

impl Desk {
    /// As if its command had printed `chunks`, one after the other.
    fn prints(&self, id: u32, chunks: &[&str]) {
        let mut state = self.services.inner.state();
        let command = state.saved.services[0].command.clone();
        let run = state.runs.get_mut(&id).unwrap();
        run.commands.push(command);
        for chunk in chunks {
            run.output.push(chunk.as_bytes());
        }
    }

    fn read(&self, folder: &str, id: u32) -> String {
        self.services
            .read_by_chat(&self.tab(folder), Some(id), None)
            .0
    }
}

#[test]
fn a_secret_is_hidden_where_a_long_line_is_cut() {
    for before in [4080, 4085, 4089, 4094] {
        let desk = desk(SHORT);
        let id = desk.add("site", Some("web"), "app --token 'demo1234'");
        desk.prints(id, &[&format!("{} demo1234 on\n", "x".repeat(before))]);

        let said = desk.read("web", id);

        assert!(said.contains("xxx"), "{before}");
        assert!(!said.contains("dem"), "{before}: {}", &said[4000..]);
        assert!(said.len() < 4300, "{before}: the line is still cut");
    }
}

#[test]
fn the_end_of_a_secret_whose_start_was_dropped_is_hidden() {
    for (first, rest) in [
        ("sign-in demo", "1234 refused"),
        ("a\nsign-in demo", "\n1234 refused"),
    ] {
        let desk = desk(SHORT);
        let id = desk.add("site", Some("web"), "app --token 'demo1234'");
        // Just enough to drop the first two.
        let long = "y".repeat(2 * 1024 * 1024 - rest.len());
        desk.prints(id, &[&"x".repeat(1000), first, rest, &long]);

        let said = desk.read("web", id);

        assert!(!said.contains("sign-in"), "it was dropped");
        assert!(said.contains("refused"), "{}", &said[..200]);
        assert!(!said.contains("1234"), "{}", &said[..200]);
    }
}

/// Makes `at` lead to `to`, in place of what it led to; a junction on Windows needs no rights a link would.
fn lead(at: &std::path::Path, to: &std::path::Path) {
    #[cfg(windows)]
    {
        if at.exists() {
            fs::remove_dir(at).unwrap();
        }
        let native = |p: &std::path::Path| p.to_string_lossy().replace('/', "\\");
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([native(at), native(to)])
            .output()
            .unwrap();
        assert!(made.status.success());
    }
    #[cfg(unix)]
    {
        let _ = fs::remove_file(at);
        std::os::unix::fs::symlink(to, at).unwrap();
    }
}

#[test]
fn a_run_stays_with_the_folder_it_began_in_when_its_path_leads_elsewhere() {
    let desk = desk(SHORT);
    let link = desk.at("link");
    lead(&link, &desk.at("web"));
    let id = desk.add("site", Some("link"), STAYS_UP);
    desk.control("web", id, Action::Start);
    wait_for("the child", || desk.read("web", id).contains("child="));

    lead(&link, &desk.at("api"));

    for folder in ["web", "api"] {
        let said = desk.read(folder, id);
        assert!(said.starts_with("There is no service"), "{folder}: {said}");
        assert!(desk.control(folder, id, Action::Stop).1, "{folder}");
        assert!(desk.control(folder, id, Action::Restart).1, "{folder}");
    }
    assert_eq!(desk.services.view().services[0].phase, Phase::Running);

    // The user's own restart begins it in the new folder, which then has it, without the old output.
    let old = desk.services.inner.state().runs[&id].output.replay();
    desk.services.restart(id).unwrap();
    wait_for("the new child", || desk.read("api", id).contains("child="));
    let new = desk.services.inner.state().runs[&id].output.replay();
    assert!(!new.starts_with(&old));
    assert!(desk.read("web", id).starts_with("There is no service"));
    assert!(!desk.control("api", id, Action::Stop).1);
    desk.services.stop_all();
}

#[test]
fn output_that_redraws_without_end_is_left_out_and_says_so() {
    let desk = desk(SHORT);
    let id = desk.add("site", Some("web"), "app --token 'demo1234'");
    let redraws = "\u{1b}[2Kx".repeat(20_000);
    let long = "y".repeat(1_000_000);
    desk.prints(
        id,
        &["ready\nsign-in demo\n", "1234", &long, &redraws, "\nlate\n"],
    );
    let started = Instant::now();

    let said = desk.read("web", id);

    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(
        said.contains("ready\n") && said.contains("The rest is left out"),
        "{said}"
    );
    assert!(!said.contains("late") && said.len() < 1_000, "{said}");
    // Its second half is in what was left out.
    assert!(
        said.contains("sign-in [hidden]") && !said.contains("demo"),
        "{said}"
    );
}

#[test]
fn output_is_not_shown_when_the_command_is_too_tangled_to_search() {
    let desk = desk(SHORT);
    // Nonsense that every shell's rules read as other commands inside it, again and again.
    let tangle = r##"\"\"a\""""`"''\\'' ``\\"##.repeat(300);
    let command = format!("{tangle} API_KEY='abc def' app");
    let id = desk.add("site", Some("web"), &command);
    desk.prints(id, &["key abc def refused\n"]);
    let started = Instant::now();

    let said = desk.read("web", id);

    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(said.contains("can't be shown safely"), "{said}");
    assert!(!said.contains("abc") && !said.contains("def"), "{said}");
}

#[test]
fn a_start_looks_again_when_its_folder_was_changed_meanwhile() {
    let desk = desk(SHORT);
    let id = desk.add("site", Some("web"), STAYS_UP);
    let inner = &desk.services.inner;
    let before = inner.leads_to(id).unwrap();
    desk.edit(id, "api", STAYS_UP);

    assert!(inner.begin(id, Cause::Asked, &before).is_err());
    assert_eq!(desk.services.view().services[0].phase, Phase::Stopped);
    desk.services.start(id).unwrap();

    let ran_in = inner.state().runs[&id].folder.clone();
    assert_eq!(ran_in, real(&desk.at("api")));
    assert!(!desk.control("api", id, Action::Stop).1);
    desk.services.stop_all();
}

/// Prints 60 lines, so the console scrolls, then a line that the secret crosses the console's edge in.
#[cfg(windows)]
const WRAPS: &str = "$env:API_KEY='abcd1234efgh5678'; 1..60; Write-Output ('z' * 109 + ' key ' + $env:API_KEY + ' end'); Write-Output ('y' * 230 + ' key ' + $env:API_KEY + ' end'); exit 3";
#[cfg(unix)]
const WRAPS: &str = "export API_KEY=abcd1234efgh5678; seq 60; z=$(printf 'z%.0s' $(seq 109)); echo \"$z key $API_KEY end\"; echo \"$z$z$z key $API_KEY end\"; exit 3";

#[test]
fn a_secret_that_the_console_wraps_reaches_no_chat() {
    let desk = desk(LONG);
    let id = desk.add("site", Some("web"), WRAPS);

    let (started, error) = desk.control("web", id, Action::Start);

    assert!(error && started.contains("exit code 3"), "{started}");
    for said in [started, desk.read("web", id)] {
        assert_eq!(said.matches(" key [hidden] end").count(), 2, "{said}");
        for half in ["abcd", "1234", "efgh", "5678"] {
            assert!(!said.contains(half), "{said}");
        }
    }
}

#[test]
fn a_secret_is_hidden_wherever_the_edge_cuts_it_and_whatever_has_come_so_far() {
    const SECRET: &str = "abcd1234efgh5678";
    let command = format!("app --token {SECRET}");
    for at in 1..SECRET.len() {
        let line = format!("{} {}", "z".repeat(119 - at), &SECRET[..at]);
        // As the console sends it: the character at the edge comes again after the jump.
        let rest = format!("{} end\r\nnext\r\n", &SECRET[at - 1..]);
        let jump = "\r\n\x1b[39;120H";
        for (chunks, all) in [
            (vec![line.as_str(), jump, &rest], true),
            (
                vec![
                    line.as_str(),
                    "\x1b[m\r\n\x1b[31m",
                    "\x1b[39;120H\x1b[32m",
                    &rest,
                ],
                true,
            ),
            // Read before the second half has come.
            (vec![line.as_str()], false),
            (vec![line.as_str(), "\r\n"], false),
            (vec![line.as_str(), jump], false),
        ] {
            let desk = desk(SHORT);
            let id = desk.add("site", Some("web"), &command);
            desk.prints(id, &chunks);

            let said = desk.read("web", id);

            let shown = if all {
                "z [hidden] end\nnext"
            } else {
                "z [hidden]"
            };
            assert!(said.ends_with(shown), "{at} {chunks:?}: {said}");
        }
    }
}

#[test]
fn a_secret_whose_first_half_was_dropped_or_never_finished_is_hidden() {
    let command = "app --token abcd1234efgh5678";
    let fill = "y".repeat(2 * 1024 * 1024 - 60);
    let dropped = desk(SHORT);
    let id = dropped.add("site", Some("web"), command);
    let start = format!("{} key abcd12\r\n", "z".repeat(109));
    dropped.prints(id, &[&start, "\x1b[39;120H234efgh5678 end\r\n", &fill]);
    let said = dropped.read("web", id);
    assert!(said.contains("[hidden] end"), "{}", &said[..300]);
    assert!(
        !said.contains("234") && !said.contains("key"),
        "{}",
        &said[..300]
    );

    // A stop cut the first run short, and the second one goes on below it.
    let stopped = desk(SHORT);
    let id = stopped.add("site", Some("web"), command);
    stopped.prints(
        id,
        &[
            "key abcd1234ef",
            "\x1b[2m--- started ---\x1b[0m\r\nready\r\n",
        ],
    );
    let said = stopped.read("web", id);
    assert!(said.ends_with("ready") && !said.contains("abcd"), "{said}");
}

/// Prints what cloudflared 2026.7.3 does: its box, then some 60 lines more. The last word only makes it read as a tunnel.
#[cfg(windows)]
const CHATTY_TUNNEL: &str = "Write-Output 'INF |  https://four-fake-words.z1.trycloudflare.com  |'; 1..60 | ForEach-Object { \"INF line $_\" }; Start-Sleep 60 # cloudflared";
#[cfg(unix)]
const CHATTY_TUNNEL: &str = "echo 'INF |  https://four-fake-words.z1.trycloudflare.com  |'; seq -f 'INF line %g' 60; sleep 60 # cloudflared";

#[test]
fn a_tunnels_address_is_told_however_much_it_printed_since() {
    let desk = desk(LONG);
    let id = desk.add("tunnel", Some("web"), CHATTY_TUNNEL);
    let address = "https://four-fake-words.z1.trycloudflare.com";

    let (started, error) = desk.control("web", id, Action::Start);
    wait_for("the last line", || {
        desk.read("web", id).contains("INF line 60")
    });
    let said = desk.read("web", id);
    let (list, _) = desk.services.read_by_chat(&desk.tab("web"), None, None);

    assert!(
        !error && started.contains(&format!("is running at {address}.")),
        "{started}"
    );
    for said in [&said, &list] {
        assert!(
            said.starts_with(&format!("{id} \"tunnel\": running, {address}\n")),
            "{said}"
        );
    }
    assert!(
        !said.contains("INF |") && said.contains("INF line 21\n"),
        "{said}"
    );
    desk.services.stop_all();
}

/// Sixty lines, so the console scrolls, then an address across its edge.
#[cfg(windows)]
const FAR_RIGHT: &str =
    "1..60; Write-Output ('z' * 99 + ' http://localhost:51173/ is up'); Start-Sleep 60";
#[cfg(unix)]
const FAR_RIGHT: &str =
    "seq 60; echo \"$(printf 'z%.0s' $(seq 99)) http://localhost:51173/ is up\"; sleep 60";

#[test]
fn an_address_across_the_consoles_edge_is_told_whole() {
    let desk = desk(LONG);
    let id = desk.add("site", Some("web"), FAR_RIGHT);

    let (said, error) = desk.control("web", id, Action::Start);

    assert!(
        !error && said.contains("is running at http://localhost:51173/."),
        "{said}"
    );
    desk.services.stop_all();
}

/// The words for a service that isn't this tab's: neither its number nor its name.
#[test]
fn an_approved_service_outside_the_tabs_folders_is_told_without_its_name() {
    let desk = desk(LONG);
    let asked = desk.wanted("site", STAYS_UP, None).unwrap();
    let approved = Draft {
        name: "private name".to_owned(),
        folder: Some(desk.at("api")),
        ..asked.clone()
    };
    let added = desk.services.add_for_chat(TAB, &asked, &approved).unwrap();

    for cancelled in [false, true] {
        let (said, error) =
            desk.services
                .added_for_chat(&desk.tab("web"), &asked, &added, cancelled);
        assert!(!error && said.contains("The user approved it"), "{said}");
        assert!(said.contains("outside this tab's"), "{said}");
        for hidden in ["private", "read_services", &format!("service {}", added.id)] {
            assert!(!said.contains(hidden), "{said}");
        }
    }
    desk.services.stop_all();
}

#[test]
fn a_cancelled_call_names_read_services_only_when_that_shows_the_service() {
    let desk = desk(LONG);
    let link = desk.at("web/link");
    fs::create_dir_all(desk.at("web/inner")).unwrap();
    lead(&link, &desk.at("web/inner"));
    let asked = desk.wanted("site", STAYS_UP, Some("app")).unwrap();
    let approved = Draft {
        folder: Some(link.clone()),
        ..asked.clone()
    };
    let added = desk.services.add_for_chat(TAB, &asked, &approved).unwrap();
    let tell = || {
        desk.services
            .added_for_chat(&desk.tab("web"), &asked, &added, true)
            .0
    };
    let shows = || desk.read("web", added.id).contains("\"site\"");

    assert!(
        shows() && tell().contains("read_services shows it"),
        "{}",
        tell()
    );
    // It still runs where the link led then, though that leads elsewhere in the same project now.
    lead(&link, &desk.at("web/app"));
    assert!(!shows() && !tell().contains("read_services"), "{}", tell());
    desk.services.stop_all();
}
