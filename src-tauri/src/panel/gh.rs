use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::run::run;

const TIMEOUT: Duration = Duration::from_secs(15);
const READY_TIMEOUT: Duration = Duration::from_secs(30);
/// GitHub is asked about a repo at most this often, however many tabs or refreshes want it.
pub const EVERY: Duration = Duration::from_secs(60);
// Each list is capped at 100, and open PRs and drafts are asked for on their own so old merged ones never push them out.
const MOST_PRS: usize = 100;

/// One PR as `gh pr list --json` gives it; other fields are ignored.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pr {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub state: String,
    pub is_draft: bool,
    pub updated_at: String,
    /// The branch it merges from, which the worktree list matches a worktree's branch against.
    #[serde(default)]
    pub head_ref_name: String,
    /// The branch's commit when the PR last changed, so a merged one tells whether a local branch has more.
    #[serde(default)]
    pub head_ref_oid: String,
    /// From a fork, whose branch names say nothing about this repo's branches.
    #[serde(default)]
    pub is_cross_repository: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PrState {
    Draft,
    Open,
    Merged,
    Closed,
}

/// What the webview shows; the URL stays in the core, which opens or copies it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PrRow {
    pub number: u64,
    pub title: String,
    pub state: PrState,
    /// `owner/repo#n`, which a dismissal is saved under.
    pub key: String,
    /// Changes whenever the PR does, so a dismissed one comes back.
    pub updated: String,
}

impl Pr {
    /// `None` for a state this app does not know.
    pub fn shown_state(&self) -> Option<PrState> {
        match (self.state.as_str(), self.is_draft) {
            ("OPEN", true) => Some(PrState::Draft),
            ("OPEN", false) => Some(PrState::Open),
            ("MERGED", _) => Some(PrState::Merged),
            ("CLOSED", _) => Some(PrState::Closed),
            _ => None,
        }
    }
}

impl PrRow {
    fn from(pr: &Pr) -> Option<Self> {
        let state = pr.shown_state()?;
        Some(Self {
            number: pr.number,
            title: pr.title.clone(),
            state,
            key: format!("{}#{}", repo_of(&pr.url)?, pr.number),
            updated: pr.updated_at.clone(),
        })
    }
}

/// `owner/repo` from `https://<host>/<owner>/<repo>/pull/<n>`.
fn repo_of(url: &str) -> Option<String> {
    let mut parts = url.strip_prefix("https://")?.split('/');
    let (_host, owner, repo, pull) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    (pull == "pull" && !owner.is_empty() && !repo.is_empty()).then(|| format!("{owner}/{repo}"))
}

struct Asked {
    at: Instant,
    prs: Vec<Pr>,
    /// PRs made ready here and when, so a list asked for before that cannot show them as drafts again.
    readied: Vec<(u64, Instant)>,
    /// The first ask for this repo is still out, so there is no list to give yet.
    first_out: bool,
}

/// The last list per repo, so `gh` runs once a minute per repo at most.
#[derive(Default)]
pub struct PrCache {
    /// Keyed by GitHub `owner/name`, so every clone and worktree of one repo shares its minute.
    repos: Mutex<HashMap<String, Asked>>,
    answered: Condvar,
}

impl PrCache {
    /// The repo's PRs; within a minute of the last ask the kept list, and a failed ask keeps the last one.
    pub fn get(&self, repo: &str, now: Instant, ask: impl FnOnce() -> Option<Vec<Pr>>) -> Vec<Pr> {
        {
            let Ok(repos) = self.repos.lock() else {
                return Vec::new();
            };
            // A caller during the first ask waits for its list, which an empty one would hide for a minute.
            let first_out =
                |repos: &mut HashMap<String, Asked>| repos.get(repo).is_some_and(|a| a.first_out);
            let Ok((mut repos, _)) =
                self.answered
                    .wait_timeout_while(repos, 2 * TIMEOUT, first_out)
            else {
                return Vec::new();
            };
            if let Some(last) = repos.get(repo)
                && now.saturating_duration_since(last.at) < EVERY
            {
                return last.prs.clone();
            }
            // Taken before asking, so a second caller meanwhile waits for the next minute.
            repos
                .entry(repo.to_owned())
                .or_insert(Asked {
                    at: now,
                    prs: Vec::new(),
                    readied: Vec::new(),
                    first_out: true,
                })
                .at = now;
        }
        let asked = ask();
        let Ok(mut repos) = self.repos.lock() else {
            return asked.unwrap_or_default();
        };
        let Some(last) = repos.get_mut(repo) else {
            return asked.unwrap_or_default();
        };
        last.first_out = false;
        self.answered.notify_all();
        if let Some(mut prs) = asked
            && last.at == now
        {
            for pr in &mut prs {
                if last
                    .readied
                    .iter()
                    .any(|&(number, at)| number == pr.number && at > now)
                {
                    pr.is_draft = false;
                }
            }
            last.prs = prs;
            // A list asked for after a Ready already shows it.
            last.readied.retain(|&(_, at)| at > now);
        }
        last.prs.clone()
    }

    fn find<T>(&self, repo: &str, number: u64, read: impl FnOnce(&mut Pr) -> T) -> Option<T> {
        let mut repos = self.repos.lock().ok()?;
        let pr = repos
            .get_mut(repo)?
            .prs
            .iter_mut()
            .find(|pr| pr.number == number)?;
        Some(read(pr))
    }

    pub fn url(&self, repo: &str, number: u64) -> Option<String> {
        self.find(repo, number, |pr| pr.url.clone())
    }

    pub fn is_draft(&self, repo: &str, number: u64) -> bool {
        self.find(repo, number, |pr| pr.state == "OPEN" && pr.is_draft)
            .unwrap_or(false)
    }

    /// Shows the PR as open at once, without asking GitHub again before the minute is up.
    pub fn made_ready(&self, repo: &str, number: u64, at: Instant) {
        let Ok(mut repos) = self.repos.lock() else {
            return;
        };
        let Some(last) = repos.get_mut(repo) else {
            return;
        };
        last.readied.push((number, at));
        if let Some(pr) = last.prs.iter_mut().find(|pr| pr.number == number) {
            pr.is_draft = false;
        }
    }
}

// Every `gh pr` command names its repo and host, so neither the remotes nor `GH_HOST` can point `gh` elsewhere.
fn pr_command(gh: &Path, folder: &Path, repo: &str, args: &[&str]) -> Command {
    let mut command = crate::user_env::command(gh);
    let repo = format!("github.com/{repo}");
    command
        .current_dir(folder)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("NO_COLOR", "1")
        .arg("pr")
        .args(args)
        .args(["--repo", &repo]);
    command
}

fn list_command(gh: &Path, folder: &Path, repo: &str, state: &str) -> Command {
    pr_command(
        gh,
        folder,
        repo,
        &[
            "list",
            &format!("--state={state}"),
            "--json=number,title,url,state,isDraft,updatedAt,headRefName,headRefOid,isCrossRepository",
            &format!("--limit={MOST_PRS}"),
        ],
    )
}

fn list_state(gh: &Path, folder: &Path, repo: &str, state: &str) -> Option<Vec<Pr>> {
    let ran = run(list_command(gh, folder, repo, state), TIMEOUT)
        .ok()
        .filter(|ran| ran.success)?;
    parse(&ran.stdout)
}

/// Up to 100 open PRs and drafts plus the newest 100 of any state of `repo` (`owner/name`), or `None` when `gh` is missing, signed out or offline.
pub fn list(gh: &Path, folder: &Path, repo: &str) -> Option<Vec<Pr>> {
    let recent = list_state(gh, folder, repo, "all")?;
    let open = list_state(gh, folder, repo, "open")?;
    Some(merged(recent, open))
}

/// Both lists as one, newest first, each PR once.
fn merged(recent: Vec<Pr>, open: Vec<Pr>) -> Vec<Pr> {
    let mut all = recent;
    for pr in open {
        if !all.iter().any(|known| known.number == pr.number) {
            all.push(pr);
        }
    }
    all.sort_by_key(|pr| std::cmp::Reverse(pr.number));
    all
}

fn ready_command(gh: &Path, folder: &Path, repo: &str, number: u64) -> Command {
    pr_command(gh, folder, repo, &["ready", &number.to_string()])
}

/// Marks a draft ready for review; the number is one argument, never part of a command line.
pub fn ready(gh: &Path, folder: &Path, repo: &str, number: u64) -> bool {
    run(ready_command(gh, folder, repo, number), READY_TIMEOUT).is_ok_and(|ran| ran.success)
}

/// Newest first; PRs whose link is not an https GitHub pull link are dropped.
fn parse(stdout: &[u8]) -> Option<Vec<Pr>> {
    let mut prs: Vec<Pr> = serde_json::from_slice(stdout).ok()?;
    prs.retain(|pr| PrRow::from(pr).is_some());
    prs.sort_by_key(|pr| std::cmp::Reverse(pr.number));
    Some(prs)
}

pub fn rows(prs: &[Pr]) -> Vec<PrRow> {
    prs.iter().filter_map(PrRow::from).collect()
}

/// The PR made from `branch` in this repo: an open one first, else the newest; a fork's same-named branch is not it.
pub fn for_branch<'a>(prs: &'a [Pr], branch: &str) -> Option<&'a Pr> {
    let mut mine = prs
        .iter()
        .filter(|pr| !pr.is_cross_repository && pr.head_ref_name == branch);
    let newest = mine.clone().max_by_key(|pr| pr.number);
    mine.find(|pr| pr.state == "OPEN").or(newest)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    fn pr(number: u64, state: &str, is_draft: bool) -> Pr {
        Pr {
            number,
            title: format!("PR {number}"),
            url: format!("https://github.com/example/repo/pull/{number}"),
            state: state.to_owned(),
            is_draft,
            updated_at: "2026-01-02T03:04:05Z".to_owned(),
            head_ref_name: format!("branch-{number}"),
            head_ref_oid: String::new(),
            is_cross_repository: false,
        }
    }

    #[test]
    fn a_branchs_pr_is_its_open_one_else_its_newest_and_never_a_forks() {
        let on = |number, state: &str, branch: &str, fork: bool| Pr {
            head_ref_name: branch.to_owned(),
            is_cross_repository: fork,
            ..pr(number, state, false)
        };
        let prs = [
            on(9, "OPEN", "feat/x", true),
            on(7, "MERGED", "feat/x", false),
            on(5, "OPEN", "feat/x", false),
            on(4, "CLOSED", "feat/y", false),
            on(3, "MERGED", "feat/y", false),
        ];

        assert_eq!(for_branch(&prs, "feat/x").map(|p| p.number), Some(5));
        assert_eq!(for_branch(&prs, "feat/y").map(|p| p.number), Some(4));
        assert_eq!(for_branch(&prs, "main").map(|p| p.number), None);
    }

    #[test]
    fn gh_runs_once_a_minute_per_repo() {
        let cache = PrCache::default();
        let asks = Cell::new(0);
        let ask = |n| {
            asks.set(asks.get() + 1);
            Some(vec![pr(n, "OPEN", false)])
        };
        let start = Instant::now();
        let repo = "example/one";

        assert_eq!(cache.get(repo, start, || ask(1))[0].number, 1);
        let soon = start + Duration::from_secs(59);
        assert_eq!(cache.get(repo, soon, || ask(2))[0].number, 1);
        // Another repo has its own minute.
        assert_eq!(cache.get("example/two", soon, || ask(3))[0].number, 3);
        let later = start + EVERY;
        assert_eq!(cache.get(repo, later, || ask(4))[0].number, 4);
        assert_eq!(asks.get(), 3);
    }

    #[test]
    fn a_caller_during_the_first_ask_gets_its_list_not_an_empty_one() {
        let cache = PrCache::default();
        let repo = "example/one";
        let (asking, asked) = std::sync::mpsc::channel();
        let (answer, answered) = std::sync::mpsc::channel();

        std::thread::scope(|scope| {
            let cache = &cache;
            let first = scope.spawn(move || {
                cache.get(repo, Instant::now(), || {
                    asking.send(()).unwrap();
                    answered.recv().unwrap();
                    Some(vec![pr(7, "OPEN", false)])
                })
            });
            asked.recv().unwrap();
            let second = scope.spawn(|| cache.get(repo, Instant::now(), || None));
            // Time for the second caller to reach the cache while the first ask is still out.
            std::thread::sleep(Duration::from_millis(200));
            answer.send(()).unwrap();

            assert_eq!(second.join().unwrap(), [pr(7, "OPEN", false)]);
            assert_eq!(first.join().unwrap(), [pr(7, "OPEN", false)]);
        });
    }

    #[test]
    fn a_failed_ask_keeps_the_last_list() {
        let cache = PrCache::default();
        let start = Instant::now();
        let repo = "example/one";
        cache.get(repo, start, || Some(vec![pr(1, "OPEN", false)]));

        let after = cache.get(repo, start + EVERY, || None);

        assert_eq!(after, [pr(1, "OPEN", false)]);
    }

    #[test]
    fn the_list_is_read_strictly_newest_first_with_every_state() {
        let out = br#"[
            {"number":3,"title":"merged","url":"https://github.com/a/b/pull/3","state":"MERGED","isDraft":false,"updatedAt":"u3","x":1},
            {"number":9,"title":"draft","url":"https://github.com/a/b/pull/9","state":"OPEN","isDraft":true,"updatedAt":"u9"},
            {"number":5,"title":"open","url":"https://github.com/a/b/pull/5","state":"OPEN","isDraft":false,"updatedAt":"u5"},
            {"number":4,"title":"closed","url":"https://github.com/a/b/pull/4","state":"CLOSED","isDraft":false,"updatedAt":"u4"},
            {"number":7,"title":"odd link","url":"file:///c:/x","state":"OPEN","isDraft":false,"updatedAt":"u7"},
            {"number":8,"title":"odd state","url":"https://github.com/a/b/pull/8","state":"LOCKED","isDraft":false,"updatedAt":"u8"}
        ]"#;

        let rows = rows(&parse(out).unwrap());

        let shown: Vec<_> = rows.iter().map(|r| (r.number, r.state)).collect();
        assert_eq!(
            shown,
            [
                (9, PrState::Draft),
                (5, PrState::Open),
                (4, PrState::Closed),
                (3, PrState::Merged)
            ]
        );
        assert_eq!(rows[0].key, "a/b#9");
        assert_eq!(rows[0].updated, "u9");
        assert_eq!(parse(b"not json"), None);
        assert_eq!(parse(b"[]"), Some(Vec::new()));
    }

    #[test]
    fn the_url_is_kept_for_opening_and_never_sent_with_the_row() {
        let cache = PrCache::default();
        let repo = "example/one";
        let found = cache.get(repo, Instant::now(), || Some(vec![pr(7, "OPEN", true)]));

        let row = serde_json::to_string(&rows(&found)).unwrap();

        assert!(!row.contains("https://"), "{row}");
        assert_eq!(
            cache.url(repo, 7).as_deref(),
            Some("https://github.com/example/repo/pull/7")
        );
        assert_eq!(cache.url(repo, 8), None);
    }

    #[test]
    fn only_a_known_draft_can_be_made_ready_and_then_shows_open() {
        let cache = PrCache::default();
        let repo = "example/one";
        let now = Instant::now();
        cache.get(repo, now, || {
            Some(vec![
                pr(7, "OPEN", true),
                pr(6, "OPEN", false),
                pr(5, "MERGED", true),
            ])
        });

        assert!(cache.is_draft(repo, 7));
        assert!(!cache.is_draft(repo, 6));
        assert!(!cache.is_draft(repo, 5));
        assert!(!cache.is_draft(repo, 99));
        cache.made_ready(repo, 7, now);
        let row = &rows(&cache.get(repo, now + Duration::from_secs(1), || None))[0];
        assert_eq!(row.state, PrState::Open);
    }

    #[test]
    fn every_gh_command_names_its_repo() {
        let gh = Path::new("gh");
        let folder = Path::new(".");
        let commands = [
            list_command(gh, folder, "example/one", "all"),
            list_command(gh, folder, "example/one", "open"),
            ready_command(gh, folder, "example/one", 7),
        ];

        for command in commands {
            let args: Vec<_> = command
                .get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            assert_eq!(args[0], "pr");
            assert_eq!(
                args[args.len() - 2..],
                ["--repo", "github.com/example/one"],
                "{args:?}"
            );
        }
    }

    #[test]
    fn a_missing_gh_is_no_list_and_no_ready() {
        assert_eq!(list(Path::new("/no/such/gh"), Path::new("."), "o/n"), None);
        assert!(!ready(Path::new("/no/such/gh"), Path::new("."), "o/n", 1));
    }

    #[test]
    fn a_list_asked_for_before_a_ready_cannot_show_it_as_a_draft_again() {
        let cache = PrCache::default();
        let repo = "example/one";
        let start = Instant::now();
        cache.get(repo, start, || Some(vec![pr(7, "OPEN", true)]));
        let asked = start + EVERY;

        // The next list is asked for, then Ready lands before that stale answer does.
        let shown = cache.get(repo, asked, || {
            cache.made_ready(repo, 7, asked + Duration::from_secs(1));
            Some(vec![pr(7, "OPEN", true)])
        });

        assert!(!shown[0].is_draft);
        assert!(!cache.is_draft(repo, 7));
        // A list asked for after the Ready is trusted as it is.
        let later = cache.get(repo, asked + EVERY, || Some(vec![pr(7, "OPEN", true)]));
        assert!(later[0].is_draft);
    }
    #[test]
    fn an_old_open_pr_beyond_the_recent_list_is_still_listed_once() {
        let recent = vec![pr(90, "MERGED", false), pr(80, "OPEN", false)];
        let open = vec![pr(80, "OPEN", false), pr(3, "OPEN", true)];

        let numbers: Vec<_> = merged(recent, open).iter().map(|p| p.number).collect();

        assert_eq!(numbers, [90, 80, 3]);
    }
}
