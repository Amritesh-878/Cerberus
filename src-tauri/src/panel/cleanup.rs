//! Removes the worktrees whose PR merged, for projects that asked, through the same checks as Remove.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use crate::panel::gh::{Pr, PrState};
use crate::panel::git::Git;
use crate::panel::worktrees::{self, Held, Refusal, Wanted, Worktree};

/// How often the projects that asked are swept, besides at start.
pub const EVERY: Duration = Duration::from_secs(60 * 60);
/// The most removal lines a repo's list keeps.
const MOST_LINES: usize = 20;

/// The lines automatic removals leave in each repo's Worktrees list, oldest first, by the repo's main folder.
#[derive(Default)]
pub struct CleanLog {
    lines: Mutex<HashMap<String, Vec<String>>>,
    /// Held for a whole sweep, so the timed one and a switch turned on take turns.
    turn: Mutex<()>,
}

impl CleanLog {
    pub fn add(&self, repo: &str, lines: Vec<String>) {
        if lines.is_empty() {
            return;
        }
        // A panic elsewhere leaves the map whole, so poisoning is no reason to lose lines.
        let mut all = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
        let kept = all.entry(repo.to_owned()).or_default();
        // One that can't go is tried every hour, and says so once.
        kept.retain(|line| !lines.contains(line));
        kept.extend(lines);
        let over = kept.len().saturating_sub(MOST_LINES);
        kept.drain(..over);
    }

    pub fn lines(&self, repo: &str) -> Vec<String> {
        let all = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
        all.get(repo).cloned().unwrap_or_default()
    }
}

/// Worktrees stale because their PR merged at the commit their branch is still on, with that PR's number and commit.
pub fn merged_ones(rows: &[Worktree], prs: &[Pr]) -> Vec<(PathBuf, u64, String)> {
    rows.iter()
        // Nobody is asked here, so files that git ignores and can't be made again keep it.
        .filter(|w| w.stale && !w.main && w.ignored.is_none())
        .filter_map(|w| {
            let mark = w.pr.filter(|pr| pr.state == PrState::Merged)?;
            // A commit after the merge is work the PR doesn't hold, so its worktree stays.
            let pr = prs.iter().find(|pr| pr.number == mark.number)?;
            (w.tip() == Some(pr.head_ref_oid.as_str()))
                .then(|| (PathBuf::from(&w.path), mark.number, pr.head_ref_oid.clone()))
        })
        .collect()
}

/// Sweeps each folder's repo once, holding the log's turn throughout, and keeps the lines.
pub fn sweep_all(
    log: &CleanLog,
    git: &Git,
    folders: &[PathBuf],
    prs_of: impl Fn(&Path) -> Vec<Pr>,
    tabs: &dyn Fn() -> Option<Vec<Held>>,
) {
    let _turn = log.turn.lock().unwrap_or_else(PoisonError::into_inner);
    let mut swept: Vec<String> = Vec::new();
    for folder in folders {
        // Two projects in one repo sweep it once.
        let Some(main) = worktrees::main_of(git, folder) else {
            continue;
        };
        if swept.contains(&main) {
            continue;
        }
        swept.push(main);
        if let Some((repo, lines)) = sweep(git, folder, &prs_of(folder), tabs) {
            log.add(&repo, lines);
        }
    }
}

/// Removes the folder's repo's merged worktrees; the repo's main folder and a line for each that went or was tried, or `None` when git can't list them or the tabs can't be read.
pub fn sweep(
    git: &Git,
    folder: &Path,
    prs: &[Pr],
    tabs: &dyn Fn() -> Option<Vec<Held>>,
) -> Option<(String, Vec<String>)> {
    let rows = worktrees::list(git, folder, prs, &tabs()?)?;
    let repo = rows.first()?.path.clone();
    let wanted = merged_ones(&rows, prs);
    if wanted.is_empty() {
        return Some((repo, Vec::new()));
    }
    let asked: Vec<Wanted> = wanted
        .iter()
        .map(|(path, _, tip)| Wanted {
            path: path.clone(),
            tip: Some(tip.clone()),
            ignored: None,
        })
        .collect();
    // `remove` reads the tabs and lists again before each one, and keeps any now in use, changed or moved on.
    let removed = worktrees::remove(git, folder, &asked, prs, tabs)?;
    let lines = removed
        .iter()
        .filter_map(|r| {
            let number = wanted
                .iter()
                .find(|(path, _, _)| Path::new(&r.path) == path.as_path())
                .map(|(_, n, _)| *n)?;
            let name = &r.name;
            let why = match r.refusal {
                None => return Some(format!("Removed {name}, merged in #{number}")),
                Some(Refusal::Emptied) => {
                    "its files were deleted, but the folder could not be removed"
                }
                Some(Refusal::Partly) => {
                    "git stopped half way, so some of its files may be deleted"
                }
                Some(Refusal::Failed) => "git could not remove it",
                // Kept as it was, since it came into use or got new work a moment ago.
                Some(_) => return None,
            };
            Some(format!("{name}, merged in #{number}: {why}"))
        })
        .collect();
    Some((repo, lines))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::process::Command;

    use super::*;
    use crate::accounts::testdir::TestDir;
    use crate::panel::git::tests::{git, sh};
    use crate::panel::worktrees::Holder;

    fn pr(number: u64, state: &str, branch: &str, oid: &str) -> Pr {
        Pr {
            number,
            title: format!("PR {number}"),
            url: format!("https://github.com/example/repo/pull/{number}"),
            state: state.to_owned(),
            is_draft: false,
            updated_at: "u".to_owned(),
            head_ref_name: branch.to_owned(),
            head_ref_oid: oid.to_owned(),
            is_cross_repository: false,
        }
    }

    fn commit(folder: &Path, file: &str) {
        fs::write(folder.join(file), format!("{file}\n")).unwrap();
        sh(folder, &["add", "."]);
        sh(folder, &["commit", "-q", "-m", file]);
    }

    fn tip(folder: &Path) -> String {
        let out = Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(folder)
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }

    fn no_tabs() -> Option<Vec<Held>> {
        Some(Vec::new())
    }

    /// A repo with a worktree per name beside it, each on its own branch with one commit.
    fn repo_with(dir: &TestDir, names: &[&str]) -> PathBuf {
        let repo = dir.path().join("repo");
        fs::create_dir(&repo).unwrap();
        sh(&repo, &["init", "-q"]);
        commit(&repo, "base.txt");
        for name in names {
            let path = dir.path().join(name);
            sh(
                &repo,
                &["worktree", "add", "-q", "-b", name, path.to_str().unwrap()],
            );
            commit(&path, &format!("{name}.txt"));
        }
        repo
    }

    #[test]
    fn only_merged_worktrees_with_nothing_to_lose_or_interrupt_go_and_each_says_so() {
        let dir = TestDir::new();
        let names = ["merged", "dirty", "in_tab", "closed", "open"];
        let repo = repo_with(&dir, &names);
        let at = |name: &str| dir.path().join(name);
        fs::write(at("dirty").join("notes.txt"), "not committed").unwrap();
        let prs = [
            pr(11, "MERGED", "merged", &tip(&at("merged"))),
            pr(12, "MERGED", "dirty", &tip(&at("dirty"))),
            pr(13, "MERGED", "in_tab", &tip(&at("in_tab"))),
            pr(14, "CLOSED", "closed", ""),
            pr(15, "OPEN", "open", ""),
        ];
        let tabs = [Held {
            by: Holder::Tab(4),
            folders: vec![at("in_tab")],
        }];

        let (main, lines) = sweep(&git(), &repo, &prs, &|| Some(tabs.to_vec())).unwrap();

        assert_eq!(lines, ["Removed merged, merged in #11"]);
        assert!(!at("merged").exists());
        for kept in ["dirty", "in_tab", "closed", "open"] {
            assert!(at(kept).is_dir(), "{kept} was removed");
        }
        let names: Vec<String> = git().branches(&repo).into_iter().map(|b| b.name).collect();
        assert!(
            !names.contains(&"merged".to_owned()),
            "its PR merged at its tip, so the local branch went: {names:?}"
        );
        assert!(Path::new(&main).ends_with("repo"));
        assert_eq!(
            worktrees::main_of(&git(), &at("open")),
            Some(main),
            "a worktree names the same main folder, so its list finds the lines"
        );
    }

    #[test]
    fn a_branch_with_a_commit_after_its_merged_pr_keeps_its_worktree() {
        let dir = TestDir::new();
        let repo = repo_with(&dir, &["moved_on"]);
        let at = dir.path().join("moved_on");
        let merged_at = tip(&at);
        commit(&at, "after.txt");

        let (_, lines) = sweep(
            &git(),
            &repo,
            &[pr(31, "MERGED", "moved_on", &merged_at)],
            &no_tabs,
        )
        .unwrap();

        assert!(lines.is_empty());
        assert!(
            at.is_dir(),
            "the commit after the merge is still checked out there"
        );
    }

    #[test]
    fn a_merged_worktree_with_an_ignored_file_stays_and_one_with_only_built_folders_goes() {
        let dir = TestDir::new();
        let repo = repo_with(&dir, &["env", "built"]);
        let (env, built) = (dir.path().join("env"), dir.path().join("built"));
        fs::write(
            repo.join(".git").join("info").join("exclude"),
            ".env.local\nnode_modules/\ntarget/\n",
        )
        .unwrap();
        fs::write(env.join(".env.local"), "KEY=fake").unwrap();
        for folder in ["node_modules", "target"] {
            fs::create_dir(built.join(folder)).unwrap();
            fs::write(built.join(folder).join("made"), "x").unwrap();
        }
        let prs = [
            pr(1, "MERGED", "env", &tip(&env)),
            pr(2, "MERGED", "built", &tip(&built)),
        ];

        let (_, lines) = sweep(&git(), &repo, &prs, &no_tabs).unwrap();

        assert_eq!(lines, ["Removed built, merged in #2"]);
        assert_eq!(
            fs::read_to_string(env.join(".env.local")).unwrap(),
            "KEY=fake"
        );
    }

    #[test]
    fn an_ignored_file_made_between_the_listings_keeps_its_worktree() {
        let dir = TestDir::new();
        let repo = repo_with(&dir, &["merged"]);
        let at = dir.path().join("merged");
        fs::write(repo.join(".git").join("info").join("exclude"), "*.db\n").unwrap();
        let reads = std::cell::Cell::new(0);
        let tabs = || {
            reads.set(reads.get() + 1);
            if reads.get() == 2 {
                fs::write(at.join("app.db"), "x").unwrap();
            }
            Some(Vec::new())
        };

        let prs = [pr(1, "MERGED", "merged", &tip(&at))];
        let (_, lines) = sweep(&git(), &repo, &prs, &tabs).unwrap();

        assert!(lines.is_empty());
        assert!(at.join("app.db").is_file());
    }

    #[test]
    fn a_service_in_a_merged_worktree_keeps_it() {
        let dir = TestDir::new();
        let repo = repo_with(&dir, &["merged"]);
        let at = dir.path().join("merged");
        let held = [Held {
            by: Holder::Service("web".to_owned()),
            folders: vec![at.clone()],
        }];

        let prs = [pr(1, "MERGED", "merged", &tip(&at))];
        let (_, lines) = sweep(&git(), &repo, &prs, &|| Some(held.to_vec())).unwrap();

        assert!(lines.is_empty());
        assert!(at.join("merged.txt").is_file());
    }

    // Only Windows keeps a folder that a program has as its working folder.
    #[cfg(windows)]
    #[test]
    fn a_merged_worktree_that_a_program_runs_in_is_told_as_half_removed() {
        let dir = TestDir::new();
        let repo = repo_with(&dir, &["merged"]);
        let at = dir.path().join("merged");
        let mut program = Command::new("ping")
            .args(["-n", "60", "127.0.0.1"])
            .current_dir(&at)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();

        let prs = [pr(1, "MERGED", "merged", &tip(&at))];
        let swept = sweep(&git(), &repo, &prs, &no_tabs);
        program.kill().unwrap();
        program.wait().unwrap();

        assert_eq!(
            swept.unwrap().1,
            ["merged, merged in #1: its files were deleted, but the folder could not be removed"]
        );
    }

    #[test]
    fn a_tab_opened_while_git_lists_keeps_its_worktree() {
        let dir = TestDir::new();
        let repo = repo_with(&dir, &["merged"]);
        let at = dir.path().join("merged");
        let reads = std::cell::Cell::new(0);
        // Empty at the first read, then a tab in the worktree, as if it opened in between.
        let tabs = || {
            reads.set(reads.get() + 1);
            Some(if reads.get() == 1 {
                Vec::new()
            } else {
                vec![Held {
                    by: Holder::Tab(9),
                    folders: vec![at.clone()],
                }]
            })
        };

        let (_, lines) = sweep(
            &git(),
            &repo,
            &[pr(41, "MERGED", "merged", &tip(&at))],
            &tabs,
        )
        .unwrap();

        assert!(lines.is_empty());
        assert!(at.is_dir());
        assert_eq!(reads.get(), 2, "the tabs were read again before removing");
    }

    #[test]
    fn a_commit_made_between_the_listings_keeps_its_worktree() {
        let dir = TestDir::new();
        let repo = repo_with(&dir, &["merged"]);
        let at = dir.path().join("merged");
        let merged_at = tip(&at);
        let reads = std::cell::Cell::new(0);
        // The first read is the sweep's listing; the commit lands before the read for the removal.
        let tabs = || {
            reads.set(reads.get() + 1);
            if reads.get() == 2 {
                commit(&at, "late.txt");
            }
            Some(Vec::new())
        };

        let (_, lines) = sweep(
            &git(),
            &repo,
            &[pr(61, "MERGED", "merged", &merged_at)],
            &tabs,
        )
        .unwrap();

        assert!(lines.is_empty());
        assert!(at.is_dir(), "the late commit is still checked out there");
    }

    #[test]
    fn a_tab_opened_between_two_removals_keeps_the_second_worktree() {
        let dir = TestDir::new();
        let repo = repo_with(&dir, &["one", "two"]);
        let (one, two) = (dir.path().join("one"), dir.path().join("two"));
        let prs = [
            pr(71, "MERGED", "one", &tip(&one)),
            pr(72, "MERGED", "two", &tip(&two)),
        ];
        let reads = std::cell::Cell::new(0);
        // Reads: the sweep's listing, the first removal, then the second, by when a tab runs in both.
        let tabs = || {
            reads.set(reads.get() + 1);
            Some(if reads.get() < 3 {
                Vec::new()
            } else {
                vec![Held {
                    by: Holder::Tab(9),
                    folders: vec![one.clone(), two.clone()],
                }]
            })
        };

        let (_, lines) = sweep(&git(), &repo, &prs, &tabs).unwrap();

        assert_eq!(reads.get(), 3, "the tabs were read again for each removal");
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert_eq!(
            [one.is_dir(), two.is_dir()]
                .iter()
                .filter(|kept| **kept)
                .count(),
            1,
            "the one asked about after the tab opened stays"
        );
    }

    #[test]
    fn without_the_saved_tabs_nothing_is_swept() {
        let dir = TestDir::new();
        let repo = repo_with(&dir, &["merged"]);
        let at = dir.path().join("merged");

        let swept = sweep(
            &git(),
            &repo,
            &[pr(51, "MERGED", "merged", &tip(&at))],
            &|| None,
        );

        assert_eq!(swept, None);
        assert!(at.is_dir());
    }

    #[test]
    fn a_repo_with_nothing_merged_is_left_alone() {
        let dir = TestDir::new();
        let repo = repo_with(&dir, &["working"]);

        let (_, lines) = sweep(&git(), &repo, &[pr(3, "OPEN", "working", "")], &no_tabs).unwrap();

        assert!(lines.is_empty());
        assert!(dir.path().join("working").is_dir());
    }

    #[test]
    fn a_folder_outside_any_repo_sweeps_nothing() {
        let dir = TestDir::new();

        assert_eq!(sweep(&git(), dir.path(), &[], &no_tabs), None);
    }

    #[test]
    fn two_projects_in_one_repo_sweep_it_once_and_keep_its_line() {
        let dir = TestDir::new();
        let repo = repo_with(&dir, &["merged", "other"]);
        let merged_tip = tip(&dir.path().join("merged"));
        let asked = std::cell::Cell::new(0);
        let log = CleanLog::default();

        sweep_all(
            &log,
            &git(),
            &[repo.clone(), dir.path().join("other")],
            |_| {
                asked.set(asked.get() + 1);
                vec![pr(21, "MERGED", "merged", &merged_tip)]
            },
            &no_tabs,
        );

        assert_eq!(
            asked.get(),
            1,
            "the second project's repo was not swept again"
        );
        let main = worktrees::main_of(&git(), &repo).unwrap();
        assert_eq!(log.lines(&main), ["Removed merged, merged in #21"]);
    }

    #[test]
    fn a_sweep_waits_for_the_one_already_running() {
        let dir = TestDir::new();
        let repo = repo_with(&dir, &["merged"]);
        let log = std::sync::Arc::new(CleanLog::default());
        let (entered, first_in) = std::sync::mpsc::channel();
        let (release, held) = std::sync::mpsc::channel::<()>();
        let first = {
            let (log, repo) = (std::sync::Arc::clone(&log), repo.clone());
            std::thread::spawn(move || {
                sweep_all(
                    &log,
                    &git(),
                    &[repo],
                    |_| {
                        entered.send("first").unwrap();
                        held.recv().unwrap();
                        Vec::new()
                    },
                    &no_tabs,
                );
            })
        };
        assert_eq!(first_in.recv().unwrap(), "first");
        let (entered, second_in) = std::sync::mpsc::channel();
        let second = {
            let log = std::sync::Arc::clone(&log);
            std::thread::spawn(move || {
                sweep_all(
                    &log,
                    &git(),
                    &[repo],
                    |_| {
                        entered.send("second").unwrap();
                        Vec::new()
                    },
                    &no_tabs,
                );
            })
        };

        assert!(
            second_in.recv_timeout(Duration::from_millis(500)).is_err(),
            "the second sweep began while the first held its turn"
        );
        release.send(()).unwrap();
        first.join().unwrap();
        assert_eq!(
            second_in.recv_timeout(Duration::from_secs(20)).unwrap(),
            "second"
        );
        second.join().unwrap();
    }

    #[test]
    fn each_repo_keeps_its_latest_lines() {
        let log = CleanLog::default();

        log.add("a", (0..25).map(|n| format!("line {n}")).collect());
        log.add("b", Vec::new());

        let kept = log.lines("a");
        assert_eq!(kept.len(), MOST_LINES);
        assert_eq!(kept[0], "line 5");
        assert!(log.lines("b").is_empty());
        log.add("a", vec!["line 7".to_owned()]);
        assert_eq!(log.lines("a").len(), MOST_LINES, "said once");
        assert_eq!(log.lines("a").last().unwrap(), "line 7");
    }
}
