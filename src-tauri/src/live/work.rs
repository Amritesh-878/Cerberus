//! A tab's chat's written files and background tasks, from its hooks.

use std::collections::{BTreeMap, VecDeque};
use std::path::Path;

use serde::Serialize;

use crate::live::agy_work::{Said, What};
use crate::live::event::{Subagent, Task, TaskKind, Tasks, Wrote};

/// The Outputs card lists the newest of these.
const MOST_OUTPUTS: usize = 50;
/// Finished task ids kept so a late list cannot show one as running again.
const MOST_DONE: usize = 256;
/// Finished tasks the card lists, newest first.
const MOST_RECENT: usize = 20;
/// More counted commands than this in one chat is not a real count.
const MOST_COUNTED: usize = 64;
/// The status line can still count a command this long after its hook said it ended.
const COUNT_LATE_MS: u64 = 3_000;
/// The status line shows a new subagent well within this.
const SHOWN_WITHIN_MS: u64 = 5_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Output {
    /// The file's name, for the row.
    pub name: String,
    /// Its folder, relative to the tab's when inside it.
    pub folder: String,
    pub path: String,
    pub at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Running {
    pub id: String,
    pub kind: TaskKind,
    /// `shell`, or the subagent's type.
    pub label: String,
    /// Claude Code's short summary of it, in memory only.
    pub description: Option<String>,
    /// Milliseconds since the Unix epoch when Cerberus first saw it; Claude Code gives no start time.
    pub since: u64,
    /// When it was seen to finish, in the same clock; `None` while it runs.
    pub ended: Option<u64>,
    /// Its exit code, which only Antigravity gives.
    pub exit: Option<i32>,
}

#[derive(Debug, Default)]
pub struct Work {
    outputs: VecDeque<(String, u64)>,
    running: BTreeMap<String, Running>,
    /// When each running subagent's own hook said it started, which only a later report can undo.
    started: BTreeMap<String, u64>,
    /// Finished ids and when each finished.
    done: VecDeque<(String, u64)>,
    recent: VecDeque<Running>,
    finished: u32,
    /// The newest list's time: hooks run side by side, so an older one can arrive after it.
    listed_at: u64,
    counted: Counted,
}

/// Antigravity's running commands, of which it gives only the number.
#[derive(Debug, Default)]
struct Counted {
    /// When each was first counted, oldest first, with a number of its own.
    since: Vec<(u64, u64)>,
    next: u64,
    said: u32,
    /// Ends the count may not show yet.
    late: Vec<u64>,
    /// Rows the count took off before any hook said which command ended, and when.
    dropped: Vec<((u64, u64), u64)>,
}

impl Counted {
    fn hear(&mut self, said: u32, at: u64) {
        if said == self.said {
            self.late.retain(|ended| at < ended + COUNT_LATE_MS);
        } else {
            self.late.clear();
        }
        self.said = said;
        let said = usize::try_from(said).unwrap_or(usize::MAX);
        let now = said.saturating_sub(self.late.len()).min(MOST_COUNTED);
        while self.since.len() < now {
            self.next += 1;
            self.since.push((at, self.next));
        }
        let gone = self.since.len() - now;
        let gone = self.since.drain(..gone).map(|row| (row, at));
        self.dropped.extend(gone);
        let old = self.dropped.len().saturating_sub(MOST_COUNTED);
        self.dropped.drain(..old);
    }

    /// Takes off the one that started nearest to `since`, and says when that was first counted.
    fn ended(&mut self, since: Option<u64>, at: u64) -> Option<u64> {
        let near = |(first, _): &(u64, u64)| since.map_or(*first, |since| first.abs_diff(since));
        let recent = |(_, gone): &&((u64, u64), u64)| gone.abs_diff(at) < COUNT_LATE_MS;
        // The count already shows this end, so the rows only have to be the right ones.
        if let Some(&last) = self.dropped.iter().rfind(recent) {
            let gone = self.dropped.iter().filter(recent).map(|(row, _)| *row);
            let ended = gone.chain(self.since.iter().copied()).min_by_key(near)?;
            if self.dropped.iter().any(|(row, _)| *row == ended) {
                self.dropped.retain(|(row, _)| *row != ended);
            } else {
                self.dropped.retain(|dropped| *dropped != last);
                self.since.retain(|row| *row != ended);
                self.since.push(last.0);
                self.since.sort_unstable();
            }
            return Some(ended.0);
        }
        self.late.push(at);
        let place = (0..self.since.len()).min_by_key(|&i| near(&self.since[i]))?;
        Some(self.since.remove(place).0)
    }

    fn rows(&self) -> impl Iterator<Item = Running> + '_ {
        self.since.iter().map(|(since, number)| Running {
            id: format!("counted-{number}"),
            kind: TaskKind::Unnamed,
            label: "shell".to_owned(),
            description: None,
            since: *since,
            ended: None,
            exit: None,
        })
    }
}

impl Work {
    /// A written file goes to the top; one written again moves up rather than listing twice.
    pub fn wrote(&mut self, wrote: &Wrote) {
        let known = self.outputs.iter().find(|(path, _)| path == &wrote.path);
        let at = known.map_or(wrote.at, |(_, at)| wrote.at.max(*at));
        self.outputs.retain(|(path, _)| path != &wrote.path);
        let place = self.outputs.iter().take_while(|(_, other)| *other > at);
        let place = place.count();
        self.outputs.insert(place, (wrote.path.clone(), at));
        self.outputs.truncate(MOST_OUTPUTS);
    }

    /// The list as a turn ended: new running tasks join, and any that left it finished.
    pub fn listed(&mut self, tasks: &Tasks) {
        if tasks.at < self.listed_at {
            return;
        }
        self.listed_at = tasks.at;
        let gone: Vec<String> = self
            .running
            .keys()
            .filter(|id| !tasks.tasks.iter().any(|t| &t.id == *id && t.running))
            .filter(|id| !self.started_after(id, tasks.at))
            .cloned()
            .collect();
        for id in gone {
            self.finish(&id, tasks.at);
        }
        for task in tasks.tasks.iter().filter(|t| t.running) {
            self.start(task, tasks.at);
            // A subagent's own start hook has no description; the turn's list fills it in.
            if let (Some(row), Some(description)) =
                (self.running.get_mut(&task.id), &task.description)
            {
                row.description.get_or_insert_with(|| description.clone());
            }
        }
    }

    pub fn subagent(&mut self, event: &Subagent) {
        if event.started {
            let task = Task {
                id: event.id.clone(),
                kind: TaskKind::Subagent,
                running: true,
                agent_type: event.agent_type.clone(),
                description: None,
            };
            self.started_again(&event.id, event.at);
            self.start(&task, event.at);
            if self.running.contains_key(&event.id) {
                let started = self.started.entry(event.id.clone()).or_default();
                *started = event.at.max(*started);
            }
        } else if !self.started_after(&event.id, event.at) {
            self.finish(&event.id, event.at);
        }
    }

    fn started_after(&self, id: &str, at: u64) -> bool {
        self.started.get(id).is_some_and(|&started| started > at)
    }

    /// A chat can continue a finished subagent under its old id, which only a start newer than its finish shows.
    fn started_again(&mut self, id: &str, at: u64) {
        self.done.retain(|(done, ended)| done != id || *ended >= at);
        if self.started.get(id).is_some_and(|&started| started < at)
            && let Some(row) = self.running.get_mut(id)
        {
            row.since = at;
        }
    }

    fn is_done(&self, id: &str) -> bool {
        self.done.iter().any(|(done, _)| done == id)
    }

    fn start(&mut self, task: &Task, at: u64) {
        if self.running.contains_key(&task.id) || self.is_done(&task.id) {
            return;
        }
        let label = match task.kind {
            TaskKind::Shell | TaskKind::Unnamed => "shell".to_owned(),
            TaskKind::Subagent => task
                .agent_type
                .clone()
                .unwrap_or_else(|| "subagent".to_owned()),
        };
        self.running.insert(
            task.id.clone(),
            Running {
                id: task.id.clone(),
                kind: task.kind,
                label,
                description: task.description.clone(),
                since: at,
                ended: None,
                exit: None,
            },
        );
    }

    fn finish(&mut self, id: &str, at: u64) {
        if let Some((_, ended)) = self.done.iter_mut().find(|(done, _)| done == id) {
            *ended = at.max(*ended);
            return;
        }
        self.started.remove(id);
        if let Some(mut row) = self.running.remove(id) {
            row.ended = Some(at.max(row.since));
            self.recent.push_front(row);
            self.recent.truncate(MOST_RECENT);
            // Only a task that had a row counts: compacting's own subagent reports a stop and no start.
            self.finished = self.finished.saturating_add(1);
        }
        self.done.push_back((id.to_owned(), at));
        if self.done.len() > MOST_DONE {
            self.done.pop_front();
        }
    }

    /// The chat ended at `at`, so whatever was running ended with it.
    pub fn ended(&mut self, at: u64) {
        let ids: Vec<String> = self.running.keys().cloned().collect();
        for id in ids {
            self.finish(&id, at);
        }
        self.counted = Counted::default();
    }

    /// What one of Antigravity's hooks said, from the chat itself or one of its subagents.
    pub fn agy(&mut self, said: &Said) {
        let at = said.at;
        match &said.what {
            What::Wrote { path } => self.wrote(&Wrote {
                at,
                tool: "Write".to_owned(),
                path: path.clone(),
            }),
            What::Ran {
                id,
                summary,
                exit,
                ms,
            } => self.ran(id, summary.as_deref(), *exit, (at, *ms)),
            What::Called { id, name } => self.called(id, name.as_deref(), at),
            What::Began { first } => {
                if let (true, Some(id)) = (*first, &said.by) {
                    self.subagent(&subagent(id, at, true));
                }
            }
            // One with a command still running wakes again when that ends.
            What::Stopped { idle } => {
                if let (true, Some(id)) = (*idle, &said.by) {
                    self.subagent(&subagent(id, at, false));
                }
            }
        }
    }

    /// How many commands Antigravity says run in the background; none of them has a name until it ends.
    pub fn counted(&mut self, commands: u32, at: u64) {
        self.counted.hear(commands, at);
    }

    /// One of the counted commands ended, and only now is it known which.
    pub fn ran(
        &mut self,
        id: &str,
        summary: Option<&str>,
        exit: Option<i32>,
        (at, ms): (u64, Option<u64>),
    ) {
        if self.is_done(id) {
            return;
        }
        let since = ms.map(|ms| at.saturating_sub(ms));
        let seen = self.counted.ended(since, at);
        let row = Running {
            id: id.to_owned(),
            kind: summary.map_or(TaskKind::Unnamed, |_| TaskKind::Shell),
            label: "shell".to_owned(),
            description: summary.map(str::to_owned),
            since: since.or(seen).unwrap_or(at),
            ended: None,
            exit,
        };
        self.running.insert(id.to_owned(), row);
        self.finish(id, at);
    }

    /// Antigravity names a subagent only after it may already have started, or even ended.
    pub fn called(&mut self, id: &str, name: Option<&str>, at: u64) {
        if !self.is_done(id) {
            let started = self.started.entry(id.to_owned()).or_insert(at);
            *started = at.max(*started);
            self.start(
                &Task {
                    id: id.to_owned(),
                    kind: TaskKind::Subagent,
                    running: true,
                    agent_type: None,
                    description: None,
                },
                at,
            );
        }
        let recent = self.recent.iter_mut().find(|row| row.id == id);
        if let (Some(row), Some(name)) = (self.running.get_mut(id).or(recent), name) {
            row.description = Some(name.to_owned());
        }
    }

    /// The status line at `at` shows no subagent, so one that never said it ended was stopped.
    pub fn no_subagents(&mut self, at: u64) {
        let gone: Vec<String> = self
            .running
            .values()
            .filter(|row| row.kind == TaskKind::Subagent)
            .filter(|row| {
                self.started
                    .get(&row.id)
                    .is_none_or(|s| s + SHOWN_WITHIN_MS <= at)
            })
            .map(|row| row.id.clone())
            .collect();
        for id in gone {
            self.finish(&id, at);
        }
    }

    /// Finished tasks, newest first.
    pub fn recent(&self) -> Vec<Running> {
        self.recent.iter().cloned().collect()
    }

    pub fn outputs(&self, tab_folder: &Path) -> Vec<Output> {
        self.outputs
            .iter()
            .map(|(path, at)| shown(path, *at, tab_folder))
            .collect()
    }

    /// Oldest first, as they started.
    pub fn running(&self) -> Vec<Running> {
        let mut all: Vec<Running> = self.running.values().cloned().collect();
        all.extend(self.counted.rows());
        all.sort_by(|a, b| a.since.cmp(&b.since).then_with(|| a.id.cmp(&b.id)));
        all
    }

    pub fn finished(&self) -> u32 {
        self.finished
    }

    /// Every file written, newest first, as the hooks reported them.
    pub fn paths(&self) -> Vec<String> {
        self.outputs.iter().map(|(path, _)| path.clone()).collect()
    }

    pub fn has_output(&self, path: &str) -> bool {
        self.outputs.iter().any(|(p, _)| p == path)
    }
}

fn subagent(id: &str, at: u64, started: bool) -> Subagent {
    Subagent {
        at,
        id: id.to_owned(),
        agent_type: None,
        started,
    }
}

fn shown(path: &str, at: u64, tab_folder: &Path) -> Output {
    let full = Path::new(path);
    let name = full
        .file_name()
        .map_or_else(|| path.to_owned(), |n| n.to_string_lossy().into_owned());
    let parent = full.parent().unwrap_or(full);
    let folder = match parent.strip_prefix(tab_folder) {
        Ok(inside) if inside.as_os_str().is_empty() => String::new(),
        Ok(inside) => inside.to_string_lossy().into_owned(),
        Err(_) => parent.to_string_lossy().into_owned(),
    };
    Output {
        name,
        folder,
        path: path.to_owned(),
        at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::testdir::native;

    fn wrote(path: &str, at: u64) -> Wrote {
        Wrote {
            at,
            tool: "Write".into(),
            path: native(path).to_string_lossy().into_owned(),
        }
    }

    fn task(id: &str, kind: TaskKind, running: bool) -> Task {
        Task {
            id: id.into(),
            kind,
            running,
            agent_type: (kind == TaskKind::Subagent).then(|| "general-purpose".into()),
            description: Some(format!("about {id}")),
        }
    }

    fn listed(at: u64, tasks: Vec<Task>) -> Tasks {
        Tasks {
            at,
            tasks,
            reply: None,
            chat: None,
        }
    }

    #[test]
    fn outputs_come_newest_first_once_each_with_folders_inside_the_tab_shortened() {
        let mut work = Work::default();
        work.wrote(&wrote(r"C:\work\src\app.ts", 1));
        work.wrote(&wrote(r"C:\work\readme.md", 2));
        work.wrote(&wrote(r"C:\elsewhere\notes.txt", 3));
        work.wrote(&wrote(r"C:\work\src\app.ts", 4));

        let shown = work.outputs(&native(r"C:\work"));

        let rows: Vec<(&str, String)> = shown
            .iter()
            .map(|o| (o.name.as_str(), o.folder.replace('\\', "/")))
            .collect();
        assert_eq!(
            rows,
            [
                ("app.ts", "src".to_owned()),
                (
                    "notes.txt",
                    native(r"C:\elsewhere").to_string_lossy().replace('\\', "/")
                ),
                ("readme.md", String::new()),
            ]
        );
        assert!(work.has_output(&native(r"C:\work\readme.md").to_string_lossy()));
        assert!(!work.has_output(&native(r"C:\work\other.md").to_string_lossy()));
        let slashed = |p: &str| native(p).to_string_lossy().replace('\\', "/");
        let paths: Vec<String> = work.paths().iter().map(|p| p.replace('\\', "/")).collect();
        assert_eq!(
            paths,
            [
                slashed(r"C:\work\src\app.ts"),
                slashed(r"C:\elsewhere\notes.txt"),
                slashed(r"C:\work\readme.md"),
            ]
        );
    }

    #[test]
    fn only_the_newest_fifty_outputs_are_kept() {
        let mut work = Work::default();
        for i in 0..60 {
            work.wrote(&wrote(&format!(r"C:\work\f{i}.txt"), i));
        }

        let shown = work.outputs(&native(r"C:\work"));

        assert_eq!(shown.len(), MOST_OUTPUTS);
        assert_eq!(shown[0].name, "f59.txt");
    }

    #[test]
    fn a_task_runs_from_when_first_seen_until_it_leaves_the_list() {
        let mut work = Work::default();
        work.listed(&listed(10, vec![task("b1", TaskKind::Shell, true)]));
        work.listed(&listed(
            20,
            vec![
                task("b1", TaskKind::Shell, true),
                task("b2", TaskKind::Shell, true),
            ],
        ));

        let running = work.running();
        assert_eq!(running.len(), 2);
        assert_eq!((running[0].id.as_str(), running[0].since), ("b1", 10));
        assert_eq!(running[0].label, "shell");

        work.listed(&listed(30, vec![task("b2", TaskKind::Shell, false)]));
        assert!(work.running().is_empty());
        assert_eq!(work.finished(), 2);
        let recent = work.recent();
        let done: Vec<(&str, Option<&str>, u64, Option<u64>)> = recent
            .iter()
            .map(|r| (r.id.as_str(), r.description.as_deref(), r.since, r.ended))
            .collect();
        assert_eq!(
            done,
            [
                ("b2", Some("about b2"), 20, Some(30)),
                ("b1", Some("about b1"), 10, Some(30)),
            ]
        );
    }

    /// The rows as `<name> <since>-<ended> <exit code>`.
    fn rows(rows: &[Running]) -> Vec<String> {
        let said = |n: Option<String>| n.unwrap_or_default();
        rows.iter()
            .map(|r| {
                let name = r.description.as_deref().unwrap_or(&r.label);
                let ended = said(r.ended.map(|at| at.to_string()));
                let exit = said(r.exit.map(|code| format!(" exit {code}")));
                format!("{name} {}-{ended}{exit}", r.since)
            })
            .collect()
    }

    #[test]
    fn a_counted_command_gets_its_name_and_exit_code_when_it_ends() {
        let mut work = Work::default();
        work.counted(1, 10_000);
        work.counted(2, 20_000);
        assert_eq!(rows(&work.running()), ["shell 10000-", "shell 20000-"]);
        assert_eq!(work.running()[0].kind, TaskKind::Unnamed);

        work.ran(
            "t1",
            Some("Running the tests"),
            Some(3),
            (25_000, Some(5_000)),
        );
        assert_eq!(
            rows(&work.running()),
            ["shell 10000-"],
            "the one that ran 5 s"
        );
        assert_eq!(
            rows(&work.recent()),
            ["Running the tests 20000-25000 exit 3"]
        );
        work.counted(2, 25_400);
        assert_eq!(
            rows(&work.running()),
            ["shell 10000-"],
            "a line that still counts it"
        );
        work.counted(1, 25_900);
        assert_eq!(rows(&work.running()), ["shell 10000-"]);

        work.counted(0, 40_000);
        assert!(
            work.running().is_empty(),
            "stopped, and no hook said what it was"
        );
        assert_eq!(work.finished(), 1);
        work.ran("t1", Some("Running the tests"), Some(3), (41_000, None));
        assert_eq!(work.finished(), 1, "told once");
    }

    #[test]
    fn the_command_that_runs_on_keeps_its_start_whether_the_count_or_the_hook_comes_first() {
        // Which of the two ended, how long it ran, and the row that has to stay.
        for (ran, ended, stays) in [
            (15_000, "done 10000-25000 exit 0", "shell 20000-"),
            (5_000, "done 20000-25000 exit 0", "shell 10000-"),
        ] {
            for count_first in [true, false] {
                let mut work = Work::default();
                work.counted(1, 10_000);
                work.counted(2, 20_000);
                if count_first {
                    work.counted(1, 24_900);
                }
                work.ran("t1", Some("done"), Some(0), (25_000, Some(ran)));
                assert_eq!(rows(&work.running()), [stays], "{count_first}");
                assert_eq!(rows(&work.recent()), [ended]);

                for at in [25_300, 29_000] {
                    work.counted(1, at);
                    assert_eq!(rows(&work.running()), [stays], "{count_first} at {at}");
                }
                work.ran("t2", Some("done"), Some(0), (40_000, None));
                assert!(
                    work.running().is_empty(),
                    "an old drop answers for no other"
                );
            }
        }
    }

    #[test]
    fn a_count_that_stays_wrong_is_believed_after_a_while() {
        let mut work = Work::default();
        work.counted(1, 10_000);
        work.ran("t1", None, Some(0), (12_000, Some(2_000)));

        // Another command started as the first ended, so the number never changed.
        work.counted(1, 12_500);
        assert!(work.running().is_empty());
        work.counted(1, 15_000);
        assert_eq!(rows(&work.running()), ["shell 15000-"]);
        assert_eq!(rows(&work.recent()), ["shell 10000-12000 exit 0"]);
        assert_eq!(
            work.recent()[0].kind,
            TaskKind::Unnamed,
            "it had no summary"
        );
    }

    #[test]
    fn a_subagent_is_named_whenever_its_name_comes_and_ends_when_none_runs() {
        let mut work = Work::default();
        work.subagent(&subagent("s1", 1_000, true));
        work.called("s1", Some("research"), 1_100);
        work.subagent(&subagent("s2", 1_200, true));
        work.subagent(&subagent("s2", 1_300, false));
        work.called("s2", Some("self"), 1_400);
        work.called("s3", None, 5_000);
        assert_eq!(rows(&work.running()), ["research 1000-", "subagent 5000-"]);
        assert_eq!(rows(&work.recent()), ["self 1200-1300"]);
        assert_eq!(work.recent()[0].label, "subagent", "its name is said once");

        work.no_subagents(6_500);
        assert_eq!(
            rows(&work.running()),
            ["subagent 5000-"],
            "too new for the line"
        );
        work.no_subagents(10_000);
        assert!(work.running().is_empty());
        assert_eq!(work.finished(), 3);
    }

    #[test]
    fn only_the_last_twenty_finished_tasks_are_listed_and_a_subagent_gets_its_description_later() {
        let mut work = Work::default();
        for i in 0..25 {
            let id = format!("s{i}");
            work.listed(&listed(i, vec![task(&id, TaskKind::Shell, true)]));
            work.listed(&listed(i, vec![]));
        }
        assert_eq!(work.recent().len(), MOST_RECENT);
        assert_eq!(work.recent()[0].id, "s24");

        work.subagent(&Subagent {
            at: 100,
            id: "a9".into(),
            agent_type: None,
            started: true,
        });
        assert_eq!(work.running()[0].description, None);
        work.listed(&listed(101, vec![task("a9", TaskKind::Subagent, true)]));
        assert_eq!(work.running()[0].description.as_deref(), Some("about a9"));
        work.ended(150);
        assert_eq!(work.recent()[0].ended, Some(150));
    }

    fn agent(started: bool, at: u64) -> Subagent {
        Subagent {
            at,
            id: "a1".into(),
            agent_type: Some("general-purpose".into()),
            started,
        }
    }

    #[test]
    fn a_list_from_before_a_subagent_started_does_not_finish_it() {
        let mut work = Work::default();
        work.subagent(&agent(true, 20));
        work.listed(&listed(10, vec![]));

        assert_eq!(work.running().len(), 1);
        assert_eq!(work.finished(), 0);
    }

    #[test]
    fn an_older_list_neither_ends_nor_revives_what_a_newer_one_said() {
        let mut work = Work::default();
        work.listed(&listed(20, vec![task("b2", TaskKind::Shell, true)]));
        work.listed(&listed(10, vec![task("b1", TaskKind::Shell, true)]));

        let running: Vec<String> = work.running().into_iter().map(|r| r.id).collect();
        assert_eq!(running, ["b2"]);
        assert_eq!(work.finished(), 0);
    }

    #[test]
    fn a_subagent_that_starts_again_shows_as_running() {
        let mut work = Work::default();
        work.subagent(&agent(true, 1));
        work.subagent(&agent(false, 2));
        work.subagent(&agent(true, 3));

        assert_eq!(work.running().len(), 1);
        assert_eq!(work.running()[0].since, 3);

        work.subagent(&agent(false, 4));
        assert!(work.running().is_empty());
        assert_eq!(work.finished(), 2);
    }

    #[test]
    fn the_last_runs_stop_arriving_after_the_next_start_ends_nothing() {
        let mut work = Work::default();
        work.subagent(&agent(true, 1));
        work.subagent(&agent(true, 3));
        work.subagent(&agent(false, 2));

        assert_eq!(work.running().len(), 1);
    }

    #[test]
    fn an_older_start_never_moves_a_running_subagents_own_back() {
        let mut work = Work::default();
        work.subagent(&agent(true, 5));
        work.subagent(&agent(true, 1));
        work.subagent(&agent(false, 3));

        assert_eq!(work.running().len(), 1, "that stop was an earlier run's");
    }

    #[test]
    fn a_second_stop_moves_the_finish_on_without_counting_twice() {
        let mut work = Work::default();
        work.subagent(&agent(true, 1));
        work.subagent(&agent(false, 2));
        work.subagent(&agent(false, 6));
        work.subagent(&agent(true, 4));

        assert!(
            work.running().is_empty(),
            "it stopped again after that start"
        );
        assert_eq!(work.finished(), 1);
    }

    #[test]
    fn a_start_arriving_after_its_own_stop_shows_nothing_running() {
        let mut work = Work::default();
        work.subagent(&agent(false, 2));
        work.subagent(&agent(true, 1));

        assert!(work.running().is_empty());
        assert_eq!(
            work.finished(),
            0,
            "a finish with no known task counts none"
        );
    }

    #[test]
    fn an_older_write_never_goes_above_a_newer_one() {
        let mut work = Work::default();
        work.wrote(&wrote(r"C:\work\new.ts", 5));
        work.wrote(&wrote(r"C:\work\old.ts", 4));

        assert_eq!(work.outputs(&native(r"C:\work"))[0].name, "new.ts");
    }

    #[test]
    fn a_subagent_starts_and_stops_by_its_own_hooks_and_a_late_list_cannot_revive_it() {
        let mut work = Work::default();
        let agent = |started, at| Subagent {
            at,
            id: "a1".into(),
            agent_type: Some("general-purpose".into()),
            started,
        };

        work.subagent(&agent(true, 5));
        assert_eq!(work.running()[0].label, "general-purpose");
        work.subagent(&agent(false, 6));
        // Claude Code's SubagentStop can still list it as running.
        work.listed(&listed(7, vec![task("a1", TaskKind::Subagent, true)]));
        work.subagent(&agent(false, 8));

        assert!(work.running().is_empty());
        assert_eq!(work.finished(), 1);
    }
}
