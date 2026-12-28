//! What each tab still has under way, so nothing that ends a tab ends it unasked.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::blocking::blocking;
use crate::live::Live;
use crate::pty::{PtyManager, Runs, SessionId};
use crate::saved::TabId;
use crate::sessions::TabState;

/// A chat in the middle of something.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Busy {
    Working,
    Asking,
}

/// What ending one tab would end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Work {
    pub tab: TabId,
    chat: Option<Busy>,
    /// The chat's background commands and subagents still running.
    tasks: u32,
    /// A shell tab runs a command.
    command: bool,
    /// The system didn't say whether the shell runs one.
    unchecked: bool,
    /// The chat doesn't report its background tasks, so there may be some.
    unseen: bool,
    /// One mark for each thing under way, so what began later can be told from it.
    marks: Vec<String>,
    /// The shell and how often it was typed in, for a loop there that starts a new program each time round.
    line: Option<(SessionId, u64)>,
}

/// Starts the mark of a shell's command.
const COMMAND: &str = "command ";

impl Work {
    /// Whether all of it was already under way in `agreed`; what ended since doesn't matter.
    pub fn within(&self, agreed: &Self) -> bool {
        // Nothing was typed since, so a new program comes from what ran then.
        let same_line = self.line.is_some() && self.line == agreed.line;
        self.tab == agreed.tab
            && self
                .marks
                .iter()
                .all(|mark| agreed.marks.contains(mark) || (same_line && mark.starts_with(COMMAND)))
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Now {
    state: Option<TabState>,
    /// How many turns the tab's chats have begun, so a new one is told from the last.
    turns: u32,
    /// Background commands, as Antigravity counts them; `None` until it has said.
    commands: Option<u32>,
    /// Claude's last turn left a background command running, whether live cards are on or not.
    left_command: bool,
    /// A chat typed in the shell runs, and whether its background tasks are reported.
    typed: Option<bool>,
}

/// What one start of a tab's program last said it was doing.
#[derive(Clone, Default)]
pub struct Doing(Arc<Mutex<Now>>);

impl Doing {
    fn now(&self) -> MutexGuard<'_, Now> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn state(&self, state: TabState) {
        let mut now = self.now();
        if busy(Some(state)).is_some() && busy(now.state).is_none() {
            now.turns += 1;
        }
        now.state = Some(state);
    }

    pub fn commands(&self, running: u32) {
        self.now().commands = Some(running);
    }

    pub fn left_command(&self, runs: bool) {
        self.now().left_command = runs;
    }

    pub fn chat_started(&self, reports: bool) {
        self.new_chat(Some(reports));
    }

    pub fn chat_ended(&self) {
        self.new_chat(None);
    }

    fn new_chat(&self, typed: Option<bool>) {
        let mut now = self.now();
        *now = Now {
            typed,
            turns: now.turns,
            ..Now::default()
        };
    }
}

fn busy(state: Option<TabState>) -> Option<Busy> {
    match state? {
        TabState::Working => Some(Busy::Working),
        TabState::Asking => Some(Busy::Asking),
        TabState::Idle | TabState::Limited { .. } => None,
    }
}

/// The newest start of each tab.
#[derive(Default)]
pub struct Doings(Mutex<HashMap<TabId, Doing>>);

impl Doings {
    fn all(&self) -> MutexGuard<'_, HashMap<TabId, Doing>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A late word from the tab's last program then goes to that start's own record, not this one's.
    pub fn started(&self, tab: TabId) -> Doing {
        let doing = Doing::default();
        self.all().insert(tab, doing.clone());
        doing
    }

    /// Whether the tab's chat waits for the user to answer a question.
    pub fn asks(&self, tab: TabId) -> bool {
        self.of(tab).state == Some(TabState::Asking)
    }

    fn of(&self, tab: TabId) -> Now {
        self.all()
            .get(&tab)
            .map(|doing| *doing.now())
            .unwrap_or_default()
    }
}

/// `tasks` is what the live cards know, `None` for a tab without them; `commands` is asked only of a shell with no chat in it.
fn work_of(
    tab: TabId,
    runs: Runs,
    now: Now,
    tasks: Option<Vec<String>>,
    commands: impl FnOnce() -> Option<Vec<u32>>,
) -> Option<Work> {
    let shell = runs == Runs::Shell;
    let chat = busy(now.state);
    let commands = if shell && now.typed.is_none() {
        commands()
    } else {
        Some(Vec::new())
    };
    let unchecked = commands.is_none();
    let commands = commands.unwrap_or_default();
    let seen = now.commands.is_some() || (tasks.is_some() && now.typed != Some(false));
    let tasks = tasks.unwrap_or_default();
    // The cards list that command too, so it counts only when they show nothing.
    let left = now.left_command && tasks.is_empty();
    let counted = now.commands.unwrap_or(0);

    let mut marks: Vec<String> = tasks.iter().map(|id| format!("task {id}")).collect();
    // Antigravity gives a count and no ids, and Claude's session file neither.
    marks.extend((1..=counted).map(|n| format!("background command {n}")));
    marks.extend(left.then(|| format!("left by turn {}", now.turns)));
    marks.extend(commands.iter().map(|pid| format!("{COMMAND}{pid}")));
    marks.extend(chat.map(|_| format!("turn {}", now.turns)));
    marks.extend(unchecked.then(|| "unchecked".to_owned()));

    let work = Work {
        tab,
        chat,
        tasks: counted
            .saturating_add(u32::from(left))
            .saturating_add(u32::try_from(tasks.len()).unwrap_or(u32::MAX)),
        command: !commands.is_empty(),
        unchecked,
        unseen: !seen && (!shell || now.typed.is_some()),
        marks,
        line: None,
    };
    (!work.marks.is_empty()).then_some(work)
}

fn look(
    manager: &PtyManager,
    (tab, id, runs): (TabId, SessionId, Runs),
    now: Now,
    tasks: Option<Vec<String>>,
) -> Option<Work> {
    let typed = manager.typed(id);
    let work = work_of(tab, runs, now, tasks, || manager.commands(id))?;
    // Typed in during the look, it may already run something the look missed.
    let still = typed.filter(|_| work.command && manager.typed(id) == typed);
    Some(Work {
        line: still.map(|typed| (id, typed)),
        ..work
    })
}

/// Each of `tabs`, or of all with `None`, that has something under way; walks processes, so never on the main thread.
pub fn under_way(app: &AppHandle, tabs: Option<&[TabId]>) -> Vec<Work> {
    let manager = app.state::<PtyManager>();
    let live = app.state::<Live>();
    let doings = app.state::<Doings>();
    let mut all: Vec<Work> = manager
        .tabs()
        .into_iter()
        .filter(|(tab, ..)| tabs.is_none_or(|tabs| tabs.contains(tab)))
        .filter_map(|(tab, id, runs)| {
            look(&manager, (tab, id, runs), doings.of(tab), live.tasks(tab))
        })
        .collect();
    all.sort_by_key(|work| work.tab);
    all
}

#[tauri::command]
pub async fn tabs_work(app: AppHandle, tabs: Vec<TabId>) -> Vec<Work> {
    blocking(move || under_way(&app, Some(&tabs))).await
}

#[cfg(test)]
pub fn working(tab: TabId) -> Work {
    Work {
        tab,
        chat: Some(Busy::Working),
        tasks: 0,
        command: false,
        unchecked: false,
        unseen: false,
        marks: vec!["turn 1".to_owned()],
        line: None,
    }
}

/// What a real shell tab with no chat has under way.
#[cfg(all(test, windows))]
pub fn in_shell(manager: &PtyManager, tab: TabId, id: SessionId) -> Option<Work> {
    look(manager, (tab, id, Runs::Shell), Now::default(), None)
}

/// A shell tab running these commands.
#[cfg(test)]
pub fn running(tab: TabId, commands: &[u32]) -> Work {
    let commands = commands.to_vec();
    work_of(tab, Runs::Shell, Now::default(), None, || Some(commands)).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(state: TabState) -> Now {
        let doing = Doing::default();
        doing.state(state);
        *doing.now()
    }

    fn never() -> Option<Vec<u32>> {
        panic!("only a shell with no chat is asked for a command")
    }

    fn ids(ids: &[&str]) -> Option<Vec<String>> {
        Some(ids.iter().map(|&id| id.to_owned()).collect())
    }

    fn marks(work: Option<Work>) -> Vec<String> {
        work.map(|work| work.marks).unwrap_or_default()
    }

    #[test]
    fn a_claude_chat_has_work_while_it_works_or_a_background_task_runs() {
        let claude = |now, tasks| work_of(3, Runs::Program, now, tasks, never);

        assert_eq!(claude(said(TabState::Working), ids(&[])), Some(working(3)));
        assert_eq!(
            claude(said(TabState::Idle), ids(&["a", "b"])),
            Some(Work {
                chat: None,
                tasks: 2,
                marks: vec!["task a".to_owned(), "task b".to_owned()],
                ..working(3)
            })
        );
        let limited = TabState::Limited { resets_at: None };
        assert_eq!(claude(said(limited), ids(&["a"])).map(|w| w.tasks), Some(1));
        assert_eq!(claude(said(TabState::Idle), ids(&[])), None);
        assert_eq!(claude(Now::default(), None), None);
    }

    #[test]
    fn a_chat_whose_tasks_are_not_reported_says_so() {
        let work = work_of(3, Runs::Program, said(TabState::Working), None, never);

        assert_eq!(
            work,
            Some(Work {
                unseen: true,
                ..working(3)
            })
        );
    }

    #[test]
    fn a_command_a_claude_chat_left_running_counts_once() {
        let left = Now {
            left_command: true,
            ..said(TabState::Idle)
        };
        let claude = |tasks| work_of(3, Runs::Program, left, tasks, never);

        assert_eq!(
            claude(ids(&["a"])).map(|w| (w.tasks, w.unseen)),
            Some((1, false))
        );
        assert_eq!(claude(ids(&["a", "b", "c"])).map(|w| w.tasks), Some(3));
        let cards_off = claude(None).map(|w| (w.tasks, w.unseen));
        assert_eq!(cards_off, Some((1, true)));

        let next = Now {
            turns: left.turns + 1,
            ..left
        };
        let later = work_of(3, Runs::Program, next, None, never).unwrap();
        let agreed = claude(None).unwrap();
        assert!(agreed.within(&agreed));
        assert!(!later.within(&agreed), "maybe another command");
    }

    #[test]
    fn a_claude_chat_that_asks_has_work() {
        let work = work_of(3, Runs::Program, said(TabState::Asking), ids(&[]), never);

        assert_eq!(work.and_then(|w| w.chat), Some(Busy::Asking));
    }

    #[test]
    fn an_antigravity_chat_has_work_while_it_asks_or_its_commands_run() {
        let agy = |state, commands| {
            let now = Now {
                commands: Some(commands),
                ..said(state)
            };
            work_of(4, Runs::Program, now, ids(&[]), never)
        };

        assert_eq!(
            agy(TabState::Asking, 0).and_then(|w| w.chat),
            Some(Busy::Asking)
        );
        assert_eq!(agy(TabState::Idle, 2).map(|w| w.tasks), Some(2));
        assert_eq!(agy(TabState::Idle, 0), None);

        let two = agy(TabState::Idle, 2).unwrap();
        assert!(agy(TabState::Idle, 1).unwrap().within(&two));
        assert!(!agy(TabState::Idle, 3).unwrap().within(&two));
    }

    #[test]
    fn a_shell_has_work_while_a_command_runs_in_it() {
        let shell = |commands| work_of(5, Runs::Shell, Now::default(), ids(&[]), || commands);

        assert_eq!(
            shell(Some(vec![70])),
            Some(Work {
                chat: None,
                command: true,
                marks: vec!["command 70".to_owned()],
                ..working(5)
            })
        );
        assert_eq!(shell(Some(Vec::new())), None);
    }

    #[test]
    fn a_loop_agreed_to_stays_agreed_until_something_is_typed() {
        let at = |line, commands: &[u32]| Work {
            line,
            ..running(5, commands)
        };
        let agreed = at(Some((1, 8)), &[70]);

        assert!(
            at(Some((1, 8)), &[71, 72]).within(&agreed),
            "the next round"
        );
        assert!(!at(Some((1, 9)), &[71]).within(&agreed), "another command");
        assert!(
            at(Some((1, 9)), &[70]).within(&agreed),
            "the same program, typed in"
        );
        assert!(!at(Some((2, 8)), &[71]).within(&agreed), "another shell");
        assert!(!at(None, &[71]).within(&at(None, &[70])), "can't tell");
        let chat = Work {
            line: agreed.line,
            ..working(5)
        };
        assert!(!chat.within(&agreed), "a chat's turn is no command");
    }

    #[test]
    fn a_shell_whose_commands_can_not_be_read_is_not_taken_for_idle() {
        let work = work_of(5, Runs::Shell, Now::default(), None, || None).unwrap();

        assert!(work.unchecked);
        assert!(!work.command);
        assert!(!work.within(&running(5, &[70])), "nor for what was agreed");
    }

    #[test]
    fn a_chat_typed_in_a_shell_counts_as_a_chat_and_not_as_a_command() {
        let doings = Doings::default();
        let doing = doings.started(5);
        doing.chat_started(true);
        doing.state(TabState::Idle);
        assert_eq!(
            work_of(5, Runs::Shell, doings.of(5), ids(&[]), never),
            None,
            "an idle chat is no work"
        );

        doing.state(TabState::Working);
        assert_eq!(
            work_of(5, Runs::Shell, doings.of(5), ids(&[]), never),
            Some(working(5))
        );

        doing.chat_ended();
        assert_eq!(
            work_of(5, Runs::Shell, doings.of(5), ids(&[]), || Some(Vec::new())),
            None
        );
    }

    #[test]
    fn a_turn_keeps_its_mark_until_it_ends_and_the_next_has_its_own() {
        let doing = Doing::default();
        doing.chat_started(true);
        let turn = |state| {
            doing.state(state);
            marks(work_of(5, Runs::Shell, *doing.now(), ids(&[]), never))
        };

        let first = turn(TabState::Working);
        assert_eq!(turn(TabState::Asking), first);
        assert_eq!(turn(TabState::Working), first);
        assert!(turn(TabState::Idle).is_empty());
        let second = turn(TabState::Working);
        assert_ne!(second, first);

        doing.chat_started(true);
        let another = turn(TabState::Working);
        assert!(another != first && another != second, "another chat's turn");
    }

    #[test]
    fn a_late_word_from_the_last_program_says_nothing_about_the_new_one() {
        let doings = Doings::default();
        let before = doings.started(6);
        doings.started(6);

        before.state(TabState::Asking);

        assert!(doings.of(6).state.is_none());
        assert!(!doings.asks(6));
    }
}
