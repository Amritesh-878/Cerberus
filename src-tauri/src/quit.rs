//! Closing the window ends every tab, so it asks first when that would end work.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Window, WindowEvent};

use crate::blocking::blocking;
use crate::saved::TabId;
use crate::services::{ServiceView, Services};
use crate::work::{self, Work};

/// The page's event with what a close would end.
const ASK: &str = "window-close";
/// A page that shows no question for this long after it was told is stuck, and the next close goes through.
const ANSWER_LIMIT: Duration = Duration::from_secs(3);
/// After a look this long, the next close has the page ask without its answer.
const LOOK_LIMIT: Duration = Duration::from_secs(10);

/// Every look at what a close would end has a number, in the order they start.
type CheckId = u64;

/// What one check found; `work` is `None` when it could not be read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Checked {
    check: CheckId,
    work: Option<Vec<Work>>,
    /// Services that closing the window would stop and that don't come back with the next start.
    services: Vec<String>,
}

/// What closing the window would end.
struct Ends {
    work: Vec<Work>,
    services: Vec<String>,
}

impl Ends {
    fn now(app: &AppHandle) -> Self {
        Self {
            work: work::under_way(app, None),
            services: lost(app.state::<Services>().view().services),
        }
    }

    fn is_empty(&self) -> bool {
        self.work.is_empty() && self.services.is_empty()
    }
}

/// The names of those that run and that only the user starts again; one that starts with Cerberus loses nothing.
fn lost(services: Vec<ServiceView>) -> Vec<String> {
    services
        .into_iter()
        .filter(|service| service.phase.is_on() && !service.start_with_app)
        .map(|service| service.name)
        .collect()
}

#[derive(Default)]
struct Checks {
    started: CheckId,
    /// The newest check with a question; one that started before it has no more say.
    asked: CheckId,
    /// The newest check when the user last chose Keep open; none up to it may ask or close.
    kept: CheckId,
    /// The window's own check, until its question is on screen.
    window: Option<WindowCheck>,
}

#[derive(Clone, Copy)]
struct WindowCheck {
    check: CheckId,
    started: Instant,
    /// When the page was given the question; none while the core still looks.
    told: Option<Instant>,
}

impl Checks {
    fn start(&mut self) -> CheckId {
        self.started += 1;
        self.started
    }

    fn is_stale(&self, check: CheckId) -> bool {
        check <= self.kept || check < self.asked
    }

    fn ask(&mut self, check: CheckId) {
        self.asked = check;
        // An older window check can't ask any more, so it must not count as a stuck page either.
        self.window = self.window.filter(|window| window.check >= check);
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Request {
    /// The page is stuck, so this close goes through.
    Through,
    /// The last request is still being looked into, or the page has just been told.
    Wait,
    /// The look takes too long, so the page asks without knowing what runs.
    AskAnyway(CheckId),
    Look(CheckId),
}

#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    /// Keep open or a newer question came first.
    Drop,
    Close,
    /// The page shows the question, or closes if nothing runs and Keep open wasn't chosen meanwhile.
    Page(Checked),
}

/// Which checks may still ask or close anything.
#[derive(Default)]
pub struct Quit(Mutex<Checks>);

impl Quit {
    fn checks(&self) -> MutexGuard<'_, Checks> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn request(&self, now: Instant) -> Request {
        let mut checks = self.checks();
        match checks.window {
            Some(WindowCheck {
                told: Some(told), ..
            }) if now.duration_since(told) >= ANSWER_LIMIT => Request::Through,
            Some(WindowCheck {
                check,
                started,
                told: None,
            }) if now.duration_since(started) >= LOOK_LIMIT => Request::AskAnyway(check),
            Some(_) => Request::Wait,
            None => {
                let check = checks.start();
                checks.window = Some(WindowCheck {
                    check,
                    started: now,
                    told: None,
                });
                Request::Look(check)
            }
        }
    }

    fn window_check(&self, check: CheckId, look: impl FnOnce() -> Option<Ends>) -> Verdict {
        let ends = look();
        let mut checks = self.checks();
        if checks.is_stale(check) {
            return Verdict::Drop;
        }
        if ends.as_ref().is_none_or(|ends| !ends.is_empty()) {
            checks.ask(check);
        } else if checks.asked <= checks.kept {
            return Verdict::Close;
        }
        if let Some(window) = checks.window.as_mut().filter(|w| w.check == check) {
            window.told.get_or_insert_with(Instant::now);
        }
        let (work, services) = ends.map_or((None, Vec::new()), |e| (Some(e.work), e.services));
        Verdict::Page(Checked {
            check,
            work,
            services,
        })
    }

    /// `None` when Keep open or a newer question came first.
    fn tabs_check(&self, check: CheckId, look: impl FnOnce() -> Vec<Work>) -> Option<Checked> {
        let work = look();
        let mut checks = self.checks();
        if checks.is_stale(check) {
            return None;
        }
        if !work.is_empty() {
            checks.ask(check);
        }
        Some(Checked {
            check,
            work: Some(work),
            services: Vec::new(),
        })
    }

    fn shown(&self, check: CheckId) {
        let mut checks = self.checks();
        checks.window = checks.window.filter(|window| window.check != check);
    }

    fn keep(&self) -> CheckId {
        let mut checks = self.checks();
        checks.kept = checks.started;
        checks.window = None;
        checks.kept
    }

    /// Whether Keep open has not been chosen since `check` started.
    fn may_end(&self, check: CheckId) -> bool {
        check > self.checks().kept
    }
}

pub fn on_window_event(window: &Window, event: &WindowEvent) {
    let WindowEvent::CloseRequested { api, .. } = event else {
        return;
    };
    let app = window.app_handle();
    let check = match app.state::<Quit>().request(Instant::now()) {
        Request::Through => return,
        Request::Wait => {
            api.prevent_close();
            return;
        }
        Request::AskAnyway(check) => {
            api.prevent_close();
            close_or_ask(app, check, || None);
            return;
        }
        Request::Look(check) => check,
    };
    api.prevent_close();
    let looking = app.clone();
    // Off the main thread, since looking for running commands walks processes.
    let started = thread::Builder::new().spawn(move || {
        close_or_ask(&looking, check, || Some(Ends::now(&looking)));
    });
    if started.is_err() {
        close_or_ask(app, check, || None);
    }
}

fn close_or_ask(app: &AppHandle, check: CheckId, look: impl FnOnce() -> Option<Ends>) {
    let quit = app.state::<Quit>();
    let checked = match quit.window_check(check, look) {
        Verdict::Drop => return,
        Verdict::Close => return end(app),
        Verdict::Page(checked) => checked,
    };
    if app.emit(ASK, checked).is_err() {
        if quit.may_end(check) {
            end(app);
        }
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

/// What closing `tabs` would end, or `None` when Keep open or a newer question came first.
#[tauri::command]
pub async fn close_check(app: AppHandle, tabs: Vec<TabId>) -> Option<Checked> {
    let check = app.state::<Quit>().checks().start();
    blocking(move || {
        app.state::<Quit>()
            .tabs_check(check, || work::under_way(&app, Some(&tabs)))
    })
    .await
}

/// The user chose Keep open: no check up to the returned one may ask or close anything.
#[tauri::command]
pub fn close_kept(quit: tauri::State<'_, Quit>) -> CheckId {
    quit.keep()
}

/// The question is on screen, so a second close asks again rather than going through.
#[tauri::command]
pub fn window_close_shown(quit: tauri::State<'_, Quit>, check: CheckId) {
    quit.shown(check);
}

/// The user chose to end what `check` found and close, or it found nothing.
#[tauri::command]
pub fn window_close_now(app: AppHandle, check: CheckId) {
    if app.state::<Quit>().may_end(check) {
        end(&app);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;
    use crate::services::Phase;

    /// Runs `meanwhile` once the check has started looking and before it is told what runs.
    fn window_check_around(quit: &Quit, found: Vec<Work>, meanwhile: impl FnOnce()) -> Verdict {
        let Request::Look(check) = quit.request(Instant::now()) else {
            panic!("a first close is looked into");
        };
        let (looking, started) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        // The gate goes in, so a failure in `meanwhile` drops it and frees the check rather than hanging.
        thread::scope(move |scope| {
            let verdict = scope.spawn(move || {
                quit.window_check(check, move || {
                    looking.send(()).unwrap();
                    gate.recv().unwrap();
                    Some(Ends {
                        work: found,
                        services: Vec::new(),
                    })
                })
            });
            started.recv().unwrap();
            meanwhile();
            release.send(()).unwrap();
            verdict.join().unwrap()
        })
    }

    fn asked(quit: &Quit) -> CheckId {
        match window_check_around(quit, vec![work::working(1)], || ()) {
            Verdict::Page(checked) => checked.check,
            other => panic!("no question: {other:?}"),
        }
    }

    #[test]
    fn a_close_goes_through_only_when_the_page_was_told_and_showed_nothing_in_time() {
        let quit = Quit::default();
        let first = asked(&quit);
        let told = Instant::now();
        assert_eq!(quit.request(told), Request::Wait);
        assert_eq!(quit.request(told + ANSWER_LIMIT), Request::Through);

        quit.shown(first);
        let second = asked(&quit);
        assert_eq!(second, first + 1, "a question on screen is asked again");
        quit.shown(first);
        assert_eq!(
            quit.request(Instant::now() + ANSWER_LIMIT),
            Request::Through,
            "an old question says nothing about the new one"
        );
    }

    #[test]
    fn while_the_core_still_looks_a_close_waits_and_after_the_limit_asks_without_an_answer() {
        let quit = Quit::default();
        let pressed = Instant::now();

        let verdict = window_check_around(&quit, vec![work::working(1)], || {
            assert_eq!(quit.request(pressed + ANSWER_LIMIT), Request::Wait);
            let late = Instant::now() + LOOK_LIMIT;
            assert_eq!(quit.request(late), Request::AskAnyway(1));
            assert_eq!(
                quit.window_check(1, || None),
                Verdict::Page(Checked {
                    check: 1,
                    work: None,
                    services: Vec::new(),
                })
            );
            assert_eq!(quit.request(Instant::now()), Request::Wait);
            assert_eq!(
                quit.request(Instant::now() + ANSWER_LIMIT),
                Request::Through,
                "the page was told and stays silent"
            );
        });

        assert!(
            matches!(verdict, Verdict::Page(Checked { work: Some(_), .. })),
            "the look's own answer still reaches the page: {verdict:?}"
        );
    }

    #[test]
    fn a_second_close_starts_no_second_check_while_one_runs() {
        let quit = Quit::default();

        let verdict = window_check_around(&quit, vec![work::working(1)], || {
            assert_eq!(quit.request(Instant::now()), Request::Wait);
        });

        assert!(matches!(verdict, Verdict::Page(_)));
    }

    #[test]
    fn a_window_with_nothing_running_closes_at_once() {
        let quit = Quit::default();
        assert_eq!(
            window_check_around(&quit, Vec::new(), || ()),
            Verdict::Close
        );
    }

    #[test]
    fn a_check_that_ends_after_keep_open_neither_asks_nor_closes() {
        for found in [vec![work::working(1)], Vec::new()] {
            let quit = Quit::default();
            asked(&quit);
            quit.shown(1);

            let verdict = window_check_around(&quit, found, || {
                quit.keep();
            });

            assert_eq!(verdict, Verdict::Drop);
        }
    }

    #[test]
    fn a_close_after_keep_open_is_looked_into_again() {
        let quit = Quit::default();
        let first = asked(&quit);
        assert_eq!(quit.keep(), first);
        assert!(!quit.may_end(first), "a late yes to a kept question");

        let second = asked(&quit);
        assert!(quit.may_end(second));
    }

    #[test]
    fn with_a_question_up_an_empty_check_is_left_to_the_page() {
        let quit = Quit::default();
        let first = asked(&quit);
        quit.shown(first);

        let verdict = window_check_around(&quit, Vec::new(), || ());

        assert_eq!(
            verdict,
            Verdict::Page(Checked {
                check: first + 1,
                work: Some(Vec::new()),
                services: Vec::new(),
            }),
            "Keep open may be on its way"
        );
    }

    #[test]
    fn a_check_that_ends_after_a_newer_question_is_dropped() {
        let quit = Quit::default();
        let verdict = window_check_around(&quit, Vec::new(), || {
            let tab = quit.checks().start();
            assert!(quit.tabs_check(tab, || vec![work::working(1)]).is_some());
        });
        assert_eq!(verdict, Verdict::Drop);
        assert!(
            matches!(quit.request(Instant::now()), Request::Look(_)),
            "the window can be closed again"
        );

        let quit = Quit::default();
        let tab = quit.checks().start();
        asked(&quit);
        assert_eq!(quit.tabs_check(tab, Vec::new), None);
    }

    #[test]
    fn a_tabs_check_that_ends_after_keep_open_is_dropped() {
        let quit = Quit::default();
        let tab = quit.checks().start();
        let checked = quit.tabs_check(tab, || {
            quit.keep();
            Vec::new()
        });
        assert_eq!(checked, None);
    }

    #[test]
    fn a_running_service_that_the_next_start_does_not_bring_back_asks_too() {
        let service = |name: &str, phase, start_with_app| ServiceView {
            id: 1,
            name: name.to_owned(),
            phase,
            url: None,
            folder: None,
            shell: None,
            start_with_app,
            restart: true,
            small: false,
            problem: None,
        };
        let services = lost(vec![
            service("tunnel", Phase::Running, false),
            service("comes back", Phase::Running, true),
            service("waits", Phase::Restarting, false),
            service("ended", Phase::Stopped, false),
            service("broken", Phase::Crashed, false),
        ]);
        assert_eq!(services, ["tunnel", "waits"]);

        let quit = Quit::default();
        let Request::Look(check) = quit.request(Instant::now()) else {
            panic!("a first close is looked into");
        };
        let ends = Ends {
            work: Vec::new(),
            services: services.clone(),
        };
        assert_eq!(
            quit.window_check(check, || Some(ends)),
            Verdict::Page(Checked {
                check,
                work: Some(Vec::new()),
                services,
            })
        );
    }

    #[test]
    fn a_check_that_could_not_look_asks() {
        let quit = Quit::default();
        let Request::Look(check) = quit.request(Instant::now()) else {
            panic!("a first close is looked into");
        };
        assert_eq!(
            quit.window_check(check, || None),
            Verdict::Page(Checked {
                check,
                work: None,
                services: Vec::new(),
            })
        );
    }
}
