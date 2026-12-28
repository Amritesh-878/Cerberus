//! A repo's worktrees for the Changes card: which are stale, and removing them without losing work.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::panel::gh::{Pr, PrState};
use crate::panel::git::{Branch, Git, Loose, Removal};
use crate::saved::TabId;

/// A written file's folder is asked of git again after this, in case it became or stopped being a repo.
const ROOT_EVERY: Duration = Duration::from_secs(60);
/// Folders remembered at most; past it the memory starts over.
const MOST_ROOTS: usize = 512;
/// `git status` runs this many at once, one per worktree.
const AT_ONCE: usize = 8;
/// Ignored files the question names, before it only counts.
const NAMED: usize = 5;

/// A worktree as `git worktree list --porcelain -z` names it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listed {
    pub path: PathBuf,
    /// The full commit id it is on.
    pub head: Option<String>,
    pub branch: Option<String>,
    pub bare: bool,
    pub locked: bool,
    /// Git's record of it remains while its folder is gone.
    pub prunable: bool,
}

/// Fields end in NUL, and an empty field ends a worktree.
pub fn parse(out: &str) -> Vec<Listed> {
    let mut all = Vec::new();
    let mut current: Option<Listed> = None;
    for field in out.split('\0') {
        if field.is_empty() {
            all.extend(current.take());
            continue;
        }
        let (key, value) = field.split_once(' ').unwrap_or((field, ""));
        if key == "worktree" {
            all.extend(current.take());
            current = Some(Listed {
                path: PathBuf::from(value),
                ..Listed::default()
            });
            continue;
        }
        let Some(listed) = current.as_mut() else {
            continue;
        };
        match key {
            "HEAD" => listed.head = Some(value.to_owned()),
            "branch" => listed.branch = value.strip_prefix("refs/heads/").map(str::to_owned),
            "bare" => listed.bare = true,
            "locked" => listed.locked = true,
            "prunable" => listed.prunable = true,
            _ => {}
        }
    }
    all.extend(current);
    all
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrMark {
    pub number: u64,
    pub state: PrState,
}

/// Why a worktree is not removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Refusal {
    /// The repo's own folder, which `git worktree remove` never removes.
    Main,
    Locked,
    /// Uncommitted or untracked files, which removing it would lose.
    Dirty,
    /// It is on commits that no branch or tag leads to, which removing it would lose.
    Unnamed,
    /// Git could not say whether it is clean, or whether a branch has its commits.
    Unread,
    /// A tab's folder, or a folder added to one, is inside it.
    InUse,
    /// A saved service's folder is inside it.
    Service,
    /// A project's folder is inside it.
    Project,
    /// Not one of this repo's worktrees.
    Unknown,
    /// Git refused or failed to remove it, and all of it is still there.
    Failed,
    /// Its files are deleted, but its folder could not be.
    Emptied,
    /// Some of its files may be deleted, and git can't finish.
    Partly,
    /// Its branch has a commit after the one its PR merged.
    Moved,
    /// It has ignored files that nobody was asked about.
    Ignored,
    /// The saved tabs or services could not be read, so it can't be shown to be out of use.
    NoTabs,
}

/// A worktree to remove and, for an automatic removal, the commit its branch must still be on.
pub struct Wanted {
    pub path: PathBuf,
    pub tip: Option<String>,
    /// The `Ignored::list` the user agreed to lose; `None` when nobody was asked or there was nothing to name.
    pub ignored: Option<String>,
}

/// The git-ignored files that go with a worktree and can't be made again, for the question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ignored {
    pub names: Vec<String>,
    /// How many more there are than `names`.
    pub more: usize,
    /// Stands for the whole list, so a removal goes ahead only for the files that were shown.
    pub list: String,
}

impl Ignored {
    fn of(files: &[String]) -> Option<Self> {
        if files.is_empty() {
            return None;
        }
        let mut hash = DefaultHasher::new();
        files.hash(&mut hash);
        Some(Self {
            names: files.iter().take(NAMED).cloned().collect(),
            more: files.len().saturating_sub(NAMED),
            list: format!("{:016x}", hash.finish()),
        })
    }
}

/// One row of the Worktrees list, decided in the core.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Worktree {
    pub path: String,
    pub name: String,
    /// `None` when detached; `commit` names it then.
    pub branch: Option<String>,
    pub commit: Option<String>,
    pub main: bool,
    pub dirty: bool,
    pub missing: bool,
    pub locked: bool,
    pub pr: Option<PrMark>,
    /// Its branch tracked a remote branch that is gone.
    pub gone: bool,
    #[serde(flatten)]
    pub users: Users,
    pub stale: bool,
    pub refusal: Option<Refusal>,
    /// The git-ignored files a removal deletes; never a refusal by itself, since the user can agree.
    pub ignored: Option<Ignored>,
    #[serde(skip)]
    head: Option<String>,
    #[serde(skip)]
    loose: Option<Loose>,
}

impl Worktree {
    /// The commit its branch is on.
    pub fn tip(&self) -> Option<&str> {
        self.head.as_deref()
    }
}

/// What keeps a folder in use, whether it runs now or not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Holder {
    Tab(TabId),
    Service(String),
    Project(String),
}

/// The folders something uses: a tab's own and those added to it, a service's or a project's.
#[derive(Debug, Clone)]
pub struct Held {
    pub by: Holder,
    pub folders: Vec<PathBuf>,
}

/// What is inside one worktree.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Users {
    pub tabs: Vec<TabId>,
    /// By name, running or not.
    pub services: Vec<String>,
    pub projects: Vec<String>,
}

impl Users {
    fn of(held: &[Held], worktree: &Path) -> Self {
        let mut users = Self::default();
        let here = |h: &&Held| h.folders.iter().any(|f| inside(f, worktree));
        for held in held.iter().filter(here) {
            match &held.by {
                Holder::Tab(tab) => users.tabs.push(*tab),
                Holder::Service(name) => users.services.push(name.clone()),
                Holder::Project(name) => users.projects.push(name.clone()),
            }
        }
        users
    }

    fn refusal(&self) -> Option<Refusal> {
        if !self.tabs.is_empty() {
            Some(Refusal::InUse)
        } else if !self.services.is_empty() {
            Some(Refusal::Service)
        } else {
            (!self.projects.is_empty()).then_some(Refusal::Project)
        }
    }
}

/// What came of removing one worktree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Removed {
    pub path: String,
    pub name: String,
    /// Why it is still there; `None` once removed.
    pub refusal: Option<Refusal>,
    /// What uses it, for a refusal that names it.
    #[serde(flatten)]
    pub users: Users,
    pub branch: Option<String>,
    /// Deleted only when merged, and never on the remote.
    pub branch_deleted: bool,
}

/// The path with the platform's own separators, as a tab's folder is written.
pub fn native(path: &Path) -> PathBuf {
    path.components().collect()
}

// Case is ignored everywhere, so a doubtful match counts as in use rather than free.
fn key(path: &Path) -> Vec<String> {
    path.components()
        .filter(|c| !matches!(c, Component::CurDir))
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .collect()
}

/// The folder as the file system names it, so a link or a short name matches the path git prints.
/// A part that does not exist yet is kept as written on top of its nearest existing parent.
fn real(path: &Path) -> PathBuf {
    let mut missing = Vec::new();
    let mut at = path;
    loop {
        if let Ok(resolved) = std::fs::canonicalize(at) {
            let mut found = plain(resolved);
            found.extend(missing.iter().rev());
            return found;
        }
        match (at.parent(), at.file_name()) {
            (Some(parent), Some(name)) => {
                missing.push(name.to_os_string());
                at = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

// Windows answers `\\?\C:\…`, which would never match a plain `C:\…` of a folder that is gone.
fn plain(resolved: PathBuf) -> PathBuf {
    match resolved.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => resolved,
    }
}

fn inside(path: &Path, folder: &Path) -> bool {
    key(path).starts_with(&key(folder))
}

fn same(a: &Path, b: &Path) -> bool {
    key(a) == key(b)
}

fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.to_string_lossy().into_owned(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// The branch's PR: an open one if there is one, else its newest; PRs from forks never match.
fn pr_for<'a>(prs: &'a [Pr], branch: &str) -> Option<&'a Pr> {
    let mine = || {
        prs.iter()
            .filter(move |pr| !pr.is_cross_repository && pr.head_ref_name == branch)
    };
    mine()
        .filter(|pr| pr.state == "OPEN")
        .max_by_key(|pr| pr.number)
        .or_else(|| mine().max_by_key(|pr| pr.number))
}

fn refusal(main: bool, locked: bool, held: &Contents, users: &Users) -> Option<Refusal> {
    if main {
        Some(Refusal::Main)
    } else if locked {
        Some(Refusal::Locked)
    } else {
        match (held.loose.as_ref().map(|l| l.dirty), held.named) {
            (Some(true), _) => Some(Refusal::Dirty),
            (_, Some(false)) => Some(Refusal::Unnamed),
            (None, _) | (_, None) => Some(Refusal::Unread),
            (Some(false), Some(true)) => users.refusal(),
        }
    }
}

/// What a worktree holds that removing it could lose; `None` where git could not tell.
struct Contents {
    loose: Option<Loose>,
    /// Its branch, or another one or a tag, leads to its commit.
    named: Option<bool>,
}

impl Contents {
    fn of(git: &Git, repo: &Path, main: bool, w: &Listed) -> Self {
        // A bare repo has no files, and a gone folder has none left to lose.
        let loose = if w.bare || w.prunable || !w.path.is_dir() {
            Some(Loose::default())
        } else {
            git.loose(&w.path)
        };
        let named = match &w.head {
            Some(head) if !main && !w.bare && w.branch.is_none() => git.is_named(repo, head),
            _ => Some(true),
        };
        Self { loose, named }
    }
}

/// Stale: its work is over (PR merged or closed, remote branch gone, or folder gone) and nothing would be lost or interrupted.
fn is_stale(pr: Option<PrState>, gone: bool, missing: bool, refused: bool) -> bool {
    let over = matches!(pr, Some(PrState::Merged | PrState::Closed)) || gone || missing;
    over && !refused
}

fn row(
    main: bool,
    listed: &Listed,
    contents: &Contents,
    branches: &[Branch],
    prs: &[Pr],
    held: &[Held],
) -> Worktree {
    let missing = !listed.bare && (listed.prunable || !listed.path.is_dir());
    let pr = listed.branch.as_deref().and_then(|b| pr_for(prs, b));
    let mark = pr.and_then(|pr| {
        pr.shown_state().map(|state| PrMark {
            number: pr.number,
            state,
        })
    });
    let gone = listed
        .branch
        .as_deref()
        .is_some_and(|b| branches.iter().any(|known| known.name == b && known.gone));
    let users = Users::of(held, &real(&listed.path));
    let refused = refusal(main, listed.locked, contents, &users);
    let path = native(&listed.path);
    Worktree {
        name: name_of(&path),
        path: path.to_string_lossy().into_owned(),
        branch: listed.branch.clone(),
        commit: listed
            .head
            .as_deref()
            .filter(|_| listed.branch.is_none())
            .map(|h| h.chars().take(7).collect()),
        main,
        dirty: contents.loose.as_ref().is_some_and(|l| l.dirty),
        missing,
        locked: listed.locked,
        pr: mark,
        gone,
        stale: is_stale(mark.map(|m| m.state), gone, missing, refused.is_some()),
        users,
        refusal: refused,
        ignored: contents
            .loose
            .as_ref()
            .filter(|_| !main)
            .and_then(|l| Ignored::of(&l.ignored)),
        head: listed.head.clone(),
        loose: contents.loose.clone(),
    }
}

/// Every worktree of the folder's repo, the main one first, with what decides whether it can go.
pub fn list(git: &Git, folder: &Path, prs: &[Pr], held: &[Held]) -> Option<Vec<Worktree>> {
    rows_where(git, folder, prs, held, |_| true)
}

/// For when not all that could use a worktree was read: none can be shown to be out of use, so none is stale.
pub fn none_free(rows: &mut [Worktree]) {
    for row in rows {
        row.stale = false;
        row.refusal.get_or_insert(Refusal::NoTabs);
    }
}

/// The worktrees `wanted` picks by folder, read as `list` reads them; git checks the files of those alone.
fn rows_where(
    git: &Git,
    folder: &Path,
    prs: &[Pr],
    held: &[Held],
    wanted: impl Fn(&Path) -> bool,
) -> Option<Vec<Worktree>> {
    let listed: Vec<(bool, Listed)> = parse(&git.worktrees(folder)?)
        .into_iter()
        .enumerate()
        .map(|(i, w)| (i == 0, w))
        .filter(|(_, w)| wanted(&native(&w.path)))
        .collect();
    // Resolved once here, so each worktree compares against them without asking the disk again.
    let held: Vec<Held> = held
        .iter()
        .map(|h| Held {
            by: h.by.clone(),
            folders: h.folders.iter().map(|f| real(f)).collect(),
        })
        .collect();
    let held = held.as_slice();
    let branches = git.branches(folder);
    let mut contents = Vec::with_capacity(listed.len());
    for chunk in listed.chunks(AT_ONCE) {
        std::thread::scope(|scope| {
            let asks: Vec<_> = chunk
                .iter()
                .map(|(main, w)| scope.spawn(move || Contents::of(git, folder, *main, w)))
                .collect();
            contents.extend(asks.into_iter().map(|ask| {
                ask.join().unwrap_or(Contents {
                    loose: None,
                    named: None,
                })
            }));
        });
    }
    Some(
        listed
            .iter()
            .zip(&contents)
            .map(|((main, w), contents)| row(*main, w, contents, &branches, prs, held))
            .collect(),
    )
}

/// The repo's main folder as `list` names it, which keys its removal lines.
pub fn main_of(git: &Git, folder: &Path) -> Option<String> {
    let listed = parse(&git.worktrees(folder)?);
    let main = listed.first()?;
    Some(native(&main.path).to_string_lossy().into_owned())
}

/// Merged into the default branch's history, or its PR merged at exactly this commit (a squash merge leaves no history link).
fn merged(
    branch: &str,
    tip: &str,
    base: Option<&str>,
    pr: Option<&Pr>,
    in_base: impl FnOnce(&str) -> bool,
) -> bool {
    let base_branch = base.map(|b| b.strip_prefix("origin/").unwrap_or(b));
    if base_branch == Some(branch) {
        return false;
    }
    let by_pr = pr.is_some_and(|pr| pr.state == "MERGED" && pr.head_ref_oid == tip);
    by_pr || base.is_some_and(in_base)
}

/// Removes each asked-for worktree the list allows, each checked just before it goes; the local branch goes only if merged.
pub fn remove(
    git: &Git,
    folder: &Path,
    wanted: &[Wanted],
    prs: &[Pr],
    held: &dyn Fn() -> Option<Vec<Held>>,
) -> Option<Vec<Removed>> {
    // Git runs from the main worktree, never from inside the one it removes.
    let from = PathBuf::from(main_of(git, folder)?);
    let base = git.base(&from);
    let mut done = Vec::new();
    for want in wanted {
        let refused = |refusal: Refusal| Removed {
            path: want.path.to_string_lossy().into_owned(),
            name: name_of(&want.path),
            refusal: Some(refusal),
            users: Users::default(),
            branch: None,
            branch_deleted: false,
        };
        // Read again for each one, so a tab opened or a commit made since the last removal counts.
        let Some(held_now) = held() else {
            done.push(refused(Refusal::NoTabs));
            continue;
        };
        let want_real = real(&want.path);
        // Only this worktree's files are checked, not every worktree's once per removal.
        let Some(rows) = rows_where(git, folder, prs, &held_now, |path| {
            same(&real(path), &want_real)
        }) else {
            done.push(refused(Refusal::Unread));
            continue;
        };
        let Some(row) = rows.first() else {
            done.push(refused(Refusal::Unknown));
            continue;
        };
        let moved = want
            .tip
            .as_deref()
            .is_some_and(|tip| row.head.as_deref() != Some(tip));
        let unasked = row
            .ignored
            .as_ref()
            .is_some_and(|now| want.ignored.as_ref() != Some(&now.list));
        let mut result = Removed {
            path: row.path.clone(),
            name: row.name.clone(),
            refusal: row
                .refusal
                .or(moved.then_some(Refusal::Moved))
                .or(unasked.then_some(Refusal::Ignored)),
            users: row.users.clone(),
            branch: row.branch.clone(),
            branch_deleted: false,
        };
        if result.refusal.is_none() {
            let ended = git.remove_worktree(&from, Path::new(&row.path));
            if ended != Removal::Done {
                result.refusal = what_is_left(git, &from, row, ended);
            }
        }
        if result.refusal.is_none()
            && let (Some(branch), Some(tip)) = (row.branch.as_deref(), row.head.as_deref())
        {
            result.branch_deleted =
                merged(branch, tip, base.as_deref(), pr_for(prs, branch), |b| {
                    git.contains(&from, b, tip)
                }) && !checked_out(git, &from, branch)
                    && git.delete_branch(&from, branch, tip);
        }
        done.push(result);
    }
    Some(done)
}

/// What a removal that failed left, as git and the disk say now; `None` when the worktree is gone after all.
fn what_is_left(git: &Git, from: &Path, row: &Worktree, ended: Removal) -> Option<Refusal> {
    let path = Path::new(&row.path);
    let wanted = real(path);
    let listed = git.worktrees(from).map(|out| {
        let mut all = parse(&out).into_iter();
        all.find(|w| same(&real(&w.path), &wanted))
    });
    if matches!(path.try_exists(), Ok(false)) {
        // Still listed, or no answer, means git's record of it is not known to be gone.
        return (listed != Some(None)).then_some(Refusal::Partly);
    }
    if !holds_a_file(path) {
        return Some(Refusal::Emptied);
    }
    // Git checks before it deletes anything, so one that answered and left all as it was only refused.
    // Files gone from an ignored folder don't show in its answer, so such a worktree is never known to be whole.
    let whole = ended == Removal::Refused
        && listed.flatten().is_some_and(|w| !w.prunable)
        && row.loose.as_ref().is_some_and(|l| !l.folders)
        && git.loose(path) == row.loose;
    Some(if whole {
        Refusal::Failed
    } else {
        Refusal::Partly
    })
}

/// Whether anything but folders is in `folder`; what can't be read counts as a file.
fn holds_a_file(folder: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return true;
    };
    entries.into_iter().any(|entry| {
        entry.map_or(true, |entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => holds_a_file(&entry.path()),
            _ => true,
        })
    })
}

// A branch another worktree still has checked out is never deleted; an unreadable list counts as checked out.
fn checked_out(git: &Git, from: &Path, branch: &str) -> bool {
    git.worktrees(from).is_none_or(|out| {
        parse(&out)
            .iter()
            .any(|w| w.branch.as_deref() == Some(branch))
    })
}

/// Each written file's repo top folder, newest first and once each; files outside any repo add none.
pub fn written_roots(
    files: &[String],
    mut root_of: impl FnMut(&Path) -> Option<PathBuf>,
) -> Vec<PathBuf> {
    let mut folders: Vec<&Path> = Vec::new();
    for file in files {
        if let Some(parent) = Path::new(file).parent()
            && !folders.contains(&parent)
        {
            folders.push(parent);
        }
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    for folder in folders {
        if let Some(root) = root_of(folder).map(|r| native(&r))
            && !roots.contains(&root)
        {
            roots.push(root);
        }
    }
    roots
}

/// Which repo each written file's folder is in, asked of git once a minute per folder.
#[derive(Default)]
pub struct Roots {
    known: Mutex<HashMap<PathBuf, (Instant, Option<PathBuf>)>>,
}

impl Roots {
    pub fn get(
        &self,
        folder: &Path,
        now: Instant,
        ask: impl FnOnce() -> Option<PathBuf>,
    ) -> Option<PathBuf> {
        if let Ok(known) = self.known.lock()
            && let Some((at, root)) = known.get(folder)
            && now.saturating_duration_since(*at) < ROOT_EVERY
        {
            return root.clone();
        }
        let root = ask();
        if let Ok(mut known) = self.known.lock() {
            if known.len() >= MOST_ROOTS {
                known.clear();
            }
            known.insert(folder.to_path_buf(), (now, root.clone()));
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::fs;

    use super::*;
    use crate::accounts::testdir::TestDir;
    use crate::panel::git::tests::{git, sh};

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

    fn tip(folder: &Path, rev: &str) -> String {
        let out = std::process::Command::new("git")
            .args(["rev-parse", rev])
            .current_dir(folder)
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }

    /// A repo with `main` and a worktree per name beside it, each on its own branch with one commit.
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

    /// Has git ignore `patterns` in the whole repo of `folder`, with nothing to commit.
    fn ignore(folder: &Path, patterns: &str) {
        let common = std::process::Command::new("git")
            .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
            .current_dir(folder)
            .output()
            .unwrap();
        let common = String::from_utf8(common.stdout).unwrap();
        let info = Path::new(common.trim()).join("info");
        fs::create_dir_all(&info).unwrap();
        fs::write(info.join("exclude"), patterns).unwrap();
    }

    /// Removes as the manual Remove does: no expected tip, the tabs as given.
    fn remove_now(repo: &Path, paths: &[PathBuf], prs: &[Pr], tabs: &[Held]) -> Vec<Removed> {
        let wanted: Vec<Wanted> = paths
            .iter()
            .map(|path| Wanted {
                path: path.clone(),
                tip: None,
                ignored: None,
            })
            .collect();
        remove(&git(), repo, &wanted, prs, &|| Some(tabs.to_vec())).unwrap()
    }

    fn find<'a>(rows: &'a [Worktree], name: &str) -> &'a Worktree {
        rows.iter()
            .find(|r| r.name == name)
            .unwrap_or_else(|| panic!("no {name} in {rows:?}"))
    }

    #[test]
    fn the_porcelain_list_is_read_with_branches_detached_locked_prunable_and_bare() {
        let out = "worktree C:/code/repo\0HEAD 1111111111\0branch refs/heads/main\0\0\
                   worktree C:/code/feat\0HEAD 2222222222\0branch refs/heads/feat/x\0locked why not\0\0\
                   worktree C:/code/gone\0HEAD 3333333333\0detached\0prunable gitdir file points to non-existent location\0\0\
                   worktree /srv/bare.git\0bare\0\0";

        let listed = parse(out);

        assert_eq!(listed.len(), 4);
        assert_eq!(listed[0].path, PathBuf::from("C:/code/repo"));
        assert_eq!(listed[0].branch.as_deref(), Some("main"));
        assert_eq!(listed[0].head.as_deref(), Some("1111111111"));
        assert_eq!(listed[1].branch.as_deref(), Some("feat/x"));
        assert!(listed[1].locked && !listed[1].prunable);
        assert_eq!(listed[2].branch, None);
        assert!(listed[2].prunable && !listed[2].locked);
        assert!(listed[3].bare);
        assert_eq!(parse(""), []);
    }

    #[test]
    fn a_written_files_repo_is_its_worktree_or_repo_once_and_none_outside_a_repo() {
        let dir = TestDir::new();
        let repo = repo_with(&dir, &["wt"]);
        let deep = dir.path().join("wt").join("src").join("deep");
        fs::create_dir_all(&deep).unwrap();
        fs::create_dir_all(repo.join("docs")).unwrap();
        let loose = dir.path().join("loose");
        fs::create_dir(&loose).unwrap();
        let file = |p: PathBuf| p.to_string_lossy().into_owned();
        let files = [
            file(deep.join("a.rs")),
            file(repo.join("docs").join("b.md")),
            file(loose.join("c.txt")),
            file(dir.path().join("wt").join("d.txt")),
        ];

        let roots = written_roots(&files, |f| git().toplevel(f));

        let canonical = |p: PathBuf| fs::canonicalize(p).unwrap();
        let found: Vec<PathBuf> = roots.into_iter().map(canonical).collect();
        assert_eq!(
            found,
            [canonical(dir.path().join("wt")), canonical(repo)],
            "the worktree, then the main repo, each once, and nothing for the loose file"
        );
    }

    #[test]
    fn a_folders_repo_is_asked_of_git_once_a_minute() {
        let roots = Roots::default();
        let asks = Cell::new(0);
        let ask = || {
            asks.set(asks.get() + 1);
            Some(PathBuf::from("/r"))
        };
        let start = Instant::now();
        let folder = Path::new("/r/src");

        roots.get(folder, start, ask);
        roots.get(folder, start + Duration::from_secs(59), ask);
        assert_eq!(asks.get(), 1);
        roots.get(folder, start + ROOT_EVERY, ask);
        assert_eq!(asks.get(), 2);
    }

    #[test]
    fn the_stale_rule_needs_finished_work_and_nothing_to_lose_or_interrupt() {
        let dir = TestDir::new();
        let names = [
            "merged", "closed", "open", "dirty", "used", "fresh", "pushed",
        ];
        let repo = repo_with(&dir, &names);
        fs::write(dir.path().join("dirty").join("new.txt"), "x").unwrap();
        // "pushed" tracked a remote branch that was then deleted on the remote.
        let remote = dir.path().join("remote.git");
        sh(dir.path(), &["init", "-q", "--bare", "remote.git"]);
        sh(
            &repo,
            &["remote", "add", "origin", remote.to_str().unwrap()],
        );
        sh(
            &dir.path().join("pushed"),
            &["push", "-q", "-u", "origin", "pushed"],
        );
        sh(&repo, &["push", "-q", "origin", "--delete", "pushed"]);
        let prs = [
            pr(1, "MERGED", "merged", ""),
            pr(2, "CLOSED", "closed", ""),
            pr(3, "OPEN", "open", ""),
            pr(4, "MERGED", "open", ""),
            pr(5, "MERGED", "dirty", ""),
            pr(6, "MERGED", "used", ""),
        ];
        let tabs = [Held {
            by: Holder::Tab(9),
            folders: vec![
                dir.path().join("elsewhere"),
                dir.path().join("used").join("src"),
            ],
        }];

        let rows = list(&git(), &repo, &prs, &tabs).unwrap();

        assert_eq!(rows.len(), names.len() + 1);
        assert!(rows[0].main && !rows[0].stale);
        assert_eq!(rows[0].refusal, Some(Refusal::Main));
        let merged = find(&rows, "merged");
        assert!(merged.stale && merged.refusal.is_none());
        assert_eq!(
            merged.pr,
            Some(PrMark {
                number: 1,
                state: PrState::Merged
            })
        );
        assert!(find(&rows, "closed").stale);
        let open = find(&rows, "open");
        assert!(!open.stale, "an open PR wins over an older merged one");
        assert_eq!(open.pr.map(|p| p.state), Some(PrState::Open));
        let dirty = find(&rows, "dirty");
        assert!(!dirty.stale && dirty.dirty);
        assert_eq!(dirty.refusal, Some(Refusal::Dirty));
        let used = find(&rows, "used");
        assert!(!used.stale);
        assert_eq!(
            (used.refusal, used.users.tabs.as_slice()),
            (Some(Refusal::InUse), &[9][..])
        );
        let fresh = find(&rows, "fresh");
        assert!(!fresh.stale && fresh.refusal.is_none() && fresh.pr.is_none());
        let pushed = find(&rows, "pushed");
        assert!(pushed.gone && pushed.stale);
    }

    #[test]
    fn a_worktree_whose_folder_is_gone_is_stale_and_its_record_removed() {
        let dir = TestDir::new();
        let repo = repo_with(&dir, &["lost"]);
        fs::remove_dir_all(dir.path().join("lost")).unwrap();

        let rows = list(&git(), &repo, &[], &[]).unwrap();
        let lost = find(&rows, "lost");
        assert!(lost.missing && lost.stale);
        let removed = remove_now(&repo, &[PathBuf::from(&lost.path)], &[], &[]);

        assert_eq!(removed[0].refusal, None);
        assert_eq!(list(&git(), &repo, &[], &[]).unwrap().len(), 1);
    }

    #[test]
    fn remove_refuses_dirty_in_use_main_locked_and_unknown_folders_and_keeps_them() {
        let dir = TestDir::new();
        let repo = repo_with(&dir, &["dirty", "used", "locked"]);
        fs::write(dir.path().join("dirty").join("new.txt"), "x").unwrap();
        sh(
            &repo,
            &[
                "worktree",
                "lock",
                dir.path().join("locked").to_str().unwrap(),
            ],
        );
        let tabs = [Held {
            by: Holder::Tab(4),
            folders: vec![dir.path().join("used")],
        }];
        let wanted = [
            dir.path().join("dirty"),
            dir.path().join("used"),
            repo.clone(),
            dir.path().join("locked"),
            dir.path().join("elsewhere"),
        ];

        let removed = remove_now(&repo, &wanted, &[], &tabs);

        let refusals: Vec<Option<Refusal>> = removed.iter().map(|r| r.refusal).collect();
        assert_eq!(
            refusals,
            [
                Some(Refusal::Dirty),
                Some(Refusal::InUse),
                Some(Refusal::Main),
                Some(Refusal::Locked),
                Some(Refusal::Unknown),
            ]
        );
        for kept in &wanted[..4] {
            assert!(kept.is_dir(), "{} was removed", kept.display());
        }
        assert_eq!(list(&git(), &repo, &[], &tabs).unwrap().len(), 4);
    }

    #[test]
    fn a_service_or_a_project_in_a_worktree_keeps_it_and_is_named() {
        let dir = TestDir::new();
        let repo = repo_with(&dir, &["served", "opened", "free"]);
        let at = |name: &str| dir.path().join(name);
        fs::create_dir(at("served").join("web")).unwrap();
        let held = [
            Held {
                by: Holder::Service("dev server".to_owned()),
                folders: vec![at("served").join("web")],
            },
            Held {
                by: Holder::Project("opened".to_owned()),
                folders: vec![at("opened")],
            },
            Held {
                by: Holder::Project("repo".to_owned()),
                folders: vec![repo.clone()],
            },
        ];

        let removed = remove_now(&repo, &[at("served"), at("opened"), at("free")], &[], &held);

        assert_eq!(removed[0].refusal, Some(Refusal::Service));
        assert_eq!(removed[0].users.services, ["dev server"]);
        assert_eq!(removed[1].refusal, Some(Refusal::Project));
        assert_eq!(removed[1].users.projects, ["opened"]);
        assert_eq!(
            removed[2].refusal, None,
            "the main folder's project is not in it"
        );
        assert!(at("served").join("served.txt").is_file());
        assert!(at("opened").join("opened.txt").is_file());
    }

    /// A program with `folder` as its working folder, ended on drop.
    #[cfg(windows)]
    struct Program(std::process::Child);

    #[cfg(windows)]
    impl Program {
        fn in_folder(folder: &Path) -> Self {
            let child = std::process::Command::new("ping")
                .args(["-n", "60", "127.0.0.1"])
                .current_dir(folder)
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap();
            Self(child)
        }
    }

    #[cfg(windows)]
    impl Drop for Program {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    // Only Windows keeps a folder that a program has as its working folder.
    #[cfg(windows)]
    #[test]
    fn a_folder_a_program_runs_in_is_told_as_emptied() {
        let dir = TestDir::new();
        let repo = repo_with(&dir, &["top", "below"]);
        let (top, below) = (dir.path().join("top"), dir.path().join("below"));
        // Git stops at the first folder it can't delete, with `z.txt` still to come.
        fs::create_dir(below.join("web")).unwrap();
        commit(&below, "z.txt");
        let _programs = [
            Program::in_folder(&top),
            Program::in_folder(&below.join("web")),
        ];

        let removed = remove_now(&repo, &[top.clone(), below.clone()], &[], &[]);

        assert_eq!(removed[0].refusal, Some(Refusal::Emptied));
        assert!(!top.join("top.txt").exists() && top.is_dir());
        assert!(!removed[0].branch_deleted);
        assert_eq!(removed[1].refusal, Some(Refusal::Partly));
        assert!(!below.join("below.txt").exists() && below.join("z.txt").is_file());
    }

    #[test]
    fn what_a_failed_removal_left_is_read_from_git_and_the_disk() {
        let dir = TestDir::new();
        let repo = repo_with(
            &dir,
            &["whole", "cut", "hidden", "stopped", "gone", "listed"],
        );
        let at = |name: &str| dir.path().join(name);
        let rows = list(&git(), &repo, &[], &[]).unwrap();
        fs::remove_file(at("cut").join("cut.txt")).unwrap();
        fs::remove_file(at("hidden").join(".git")).unwrap();
        sh(&repo, &["worktree", "remove", at("gone").to_str().unwrap()]);
        fs::remove_dir_all(at("listed")).unwrap();
        let left = |name, ended| what_is_left(&git(), &repo, find(&rows, name), ended);

        assert_eq!(left("whole", Removal::Refused), Some(Refusal::Failed));
        assert_eq!(left("cut", Removal::Refused), Some(Refusal::Partly));
        assert_eq!(left("hidden", Removal::Refused), Some(Refusal::Partly));
        assert_eq!(
            left("stopped", Removal::Unfinished),
            Some(Refusal::Partly),
            "git was stopped, so nobody knows what it had deleted"
        );
        assert_eq!(left("gone", Removal::Unfinished), None);
        assert_eq!(
            left("listed", Removal::Refused),
            Some(Refusal::Partly),
            "git still has its record"
        );
    }

    #[test]
    fn nothing_is_stale_while_not_every_holder_was_read() {
        let dir = TestDir::new();
        let repo = repo_with(&dir, &["free", "used"]);
        fs::remove_dir_all(dir.path().join("free")).unwrap();
        let held = [Held {
            by: Holder::Tab(4),
            folders: vec![dir.path().join("used")],
        }];
        let mut rows = list(&git(), &repo, &[], &held).unwrap();
        assert!(find(&rows, "free").stale);

        none_free(&mut rows);

        assert!(rows.iter().all(|row| !row.stale));
        assert_eq!(find(&rows, "free").refusal, Some(Refusal::NoTabs));
        assert_eq!(find(&rows, "used").refusal, Some(Refusal::InUse));
        assert_eq!(find(&rows, "used").users.tabs, [4]);
        assert_eq!(rows[0].refusal, Some(Refusal::Main));
    }

    #[test]
    fn files_gone_from_an_ignored_folder_are_never_called_untouched() {
        let dir = TestDir::new();
        let repo = repo_with(&dir, &["data", "made", "file"]);
        let at = |name: &str| dir.path().join(name);
        ignore(&at("data"), "data/\n*.db\nnode_modules/\n");
        for (tree, folder) in [("data", "data"), ("made", "node_modules")] {
            fs::create_dir(at(tree).join(folder)).unwrap();
            fs::write(at(tree).join(folder).join("a.db"), "x").unwrap();
            fs::write(at(tree).join(folder).join("b.db"), "x").unwrap();
        }
        fs::write(at("file").join("only.db"), "x").unwrap();
        let rows = list(&git(), &repo, &[], &[]).unwrap();
        // Git names only the folder, so its answer stays the same.
        fs::remove_file(at("data").join("data").join("a.db")).unwrap();
        fs::remove_file(at("made").join("node_modules").join("a.db")).unwrap();
        let left = |name| what_is_left(&git(), &repo, find(&rows, name), Removal::Refused);

        assert_eq!(left("data"), Some(Refusal::Partly));
        assert_eq!(left("made"), Some(Refusal::Partly));
        assert_eq!(left("file"), Some(Refusal::Failed), "each file is named");
    }

    #[test]
    fn a_worktree_on_commits_no_branch_has_stays_until_something_names_them() {
        let dir = TestDir::new();
        let repo = repo_with(&dir, &["loose", "reached", "lost"]);
        let at = |name: &str| dir.path().join(name);
        for name in ["loose", "reached", "lost"] {
            sh(&at(name), &["checkout", "-q", "--detach"]);
        }
        commit(&at("loose"), "only-here.txt");
        commit(&at("lost"), "only-there.txt");
        fs::remove_dir_all(at("lost")).unwrap();
        let wanted = [at("loose"), at("reached"), at("lost")];

        let removed = remove_now(&repo, &wanted, &[], &[]);

        let refusals: Vec<Option<Refusal>> = removed.iter().map(|r| r.refusal).collect();
        assert_eq!(
            refusals,
            [Some(Refusal::Unnamed), None, Some(Refusal::Unnamed)],
            "one whose folder is gone still leads to its commits"
        );
        assert!(at("loose").join("only-here.txt").is_file());
        sh(&at("loose"), &["tag", "keep"]);
        assert_eq!(remove_now(&repo, &wanted[..1], &[], &[])[0].refusal, None);
    }

    #[test]
    fn a_commit_git_does_not_know_is_no_answer() {
        let dir = TestDir::new();
        let repo = repo_with(&dir, &[]);

        assert_eq!(git().is_named(&repo, &"1".repeat(40)), None);
        assert_eq!(git().is_named(&repo, &tip(&repo, "HEAD")), Some(true));
    }

    #[test]
    fn ignored_files_go_only_when_the_list_shown_named_them() {
        let dir = TestDir::new();
        let repo = repo_with(&dir, &["wt"]);
        let at = dir.path().join("wt");
        ignore(&at, "*.local\nnode_modules/\n");
        for n in 0..7 {
            fs::write(at.join(format!("{n}.local")), "x").unwrap();
        }
        fs::create_dir(at.join("node_modules")).unwrap();
        fs::write(at.join("node_modules").join("a.js"), "x").unwrap();
        let agreed = |ignored: Option<String>| {
            let wanted = Wanted {
                path: at.clone(),
                tip: None,
                ignored,
            };
            remove(&git(), &repo, &[wanted], &[], &|| Some(Vec::new())).unwrap()[0].refusal
        };

        let rows = list(&git(), &repo, &[], &[]).unwrap();
        let shown = find(&rows, "wt").ignored.clone().unwrap();
        assert_eq!(
            shown.names,
            ["0.local", "1.local", "2.local", "3.local", "4.local"]
        );
        assert_eq!(shown.more, 2, "and node_modules is not one of them");
        assert_eq!(find(&rows, "wt").refusal, None, "the user may still agree");
        assert_eq!(rows[0].ignored, None);

        assert_eq!(agreed(None), Some(Refusal::Ignored));
        fs::write(at.join("late.local"), "x").unwrap();
        assert_eq!(
            agreed(Some(shown.list)),
            Some(Refusal::Ignored),
            "one more came after the question"
        );
        assert!(at.join("0.local").is_file());

        let now = list(&git(), &repo, &[], &[]).unwrap();
        let now = find(&now, "wt").ignored.clone().unwrap();
        assert_eq!(agreed(Some(now.list)), None);
        assert!(!at.exists());
    }

    #[test]
    fn the_local_branch_goes_only_when_merged_and_never_on_the_remote() {
        let dir = TestDir::new();
        let repo = repo_with(&dir, &["ancestor", "squashed", "closed", "moved_on"]);
        let remote = dir.path().join("remote.git");
        sh(dir.path(), &["init", "-q", "--bare", "remote.git"]);
        sh(
            &repo,
            &["remote", "add", "origin", remote.to_str().unwrap()],
        );
        sh(&repo, &["push", "-q", "-u", "origin", "main"]);
        sh(
            &dir.path().join("squashed"),
            &["push", "-q", "-u", "origin", "squashed"],
        );
        // "ancestor" is merged into main in history; "squashed" only by its PR at its tip.
        sh(&repo, &["merge", "-q", "--ff-only", "ancestor"]);
        sh(&repo, &["push", "-q", "origin", "main"]);
        sh(&repo, &["fetch", "-q"]);
        let squashed_tip = tip(&dir.path().join("squashed"), "HEAD");
        let moved_old = tip(&dir.path().join("moved_on"), "HEAD");
        // "moved_on" got a commit after its PR merged, so its local branch has unmerged work.
        commit(&dir.path().join("moved_on"), "later.txt");
        let prs = [
            pr(1, "MERGED", "squashed", &squashed_tip),
            pr(2, "CLOSED", "closed", ""),
            pr(3, "MERGED", "moved_on", &moved_old),
        ];
        let wanted: Vec<PathBuf> = ["ancestor", "squashed", "closed", "moved_on"]
            .iter()
            .map(|n| dir.path().join(n))
            .collect();

        let removed = remove_now(&repo, &wanted, &prs, &[]);

        let fates: Vec<(&str, Option<Refusal>, bool)> = removed
            .iter()
            .map(|r| (r.name.as_str(), r.refusal, r.branch_deleted))
            .collect();
        assert_eq!(
            fates,
            [
                ("ancestor", None, true),
                ("squashed", None, true),
                ("closed", None, false),
                ("moved_on", None, false),
            ]
        );
        for gone in &wanted {
            assert!(!gone.exists(), "{} is still there", gone.display());
        }
        let local = git().branches(&repo);
        let names: Vec<&str> = local.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["closed", "main", "moved_on"]);
        assert_eq!(
            tip(&remote, "refs/heads/squashed"),
            squashed_tip,
            "the remote branch is untouched"
        );
    }

    #[test]
    fn the_default_branch_and_a_branch_checked_out_elsewhere_are_never_deleted() {
        assert!(!merged("main", "abc", Some("origin/main"), None, |_| true));
        assert!(!merged("master", "abc", Some("master"), None, |_| true));
        assert!(merged("feat", "abc", Some("origin/main"), None, |_| true));
        assert!(!merged("feat", "abc", None, None, |_| true));

        let dir = TestDir::new();
        let repo = repo_with(&dir, &["one"]);
        assert!(checked_out(&git(), &repo, "one"));
        assert!(!checked_out(&git(), &repo, "other"));
    }

    // A junction needs no special rights on Windows, unlike a symlink.
    fn link(target: &Path, link: &Path) {
        #[cfg(windows)]
        {
            let made = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(link)
                .arg(target)
                .output()
                .unwrap();
            assert!(made.status.success(), "{made:?}");
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, link).unwrap();
    }

    #[test]
    fn a_tab_or_a_removal_naming_a_worktree_through_a_link_still_finds_it() {
        let dir = TestDir::new();
        let repo = repo_with(&dir, &["linked", "spare"]);
        let alias = dir.path().join("alias");
        let spare = dir.path().join("spare-alias");
        link(&dir.path().join("linked"), &alias);
        link(&dir.path().join("spare"), &spare);
        // A folder not made yet, behind the link, still counts.
        let tabs = [Held {
            by: Holder::Tab(7),
            folders: vec![alias.join("src").join("later")],
        }];

        let rows = list(&git(), &repo, &[], &tabs).unwrap();
        let removed = remove_now(&repo, &[alias, spare], &[], &tabs);

        assert_eq!(find(&rows, "linked").users.tabs, [7]);
        let refusals: Vec<Option<Refusal>> = removed.iter().map(|r| r.refusal).collect();
        assert_eq!(refusals, [Some(Refusal::InUse), None]);
        assert!(dir.path().join("linked").is_dir());
        assert!(!dir.path().join("spare").exists());
    }

    #[test]
    fn paths_match_across_separators_and_case_for_in_use() {
        assert!(inside(Path::new("C:/Code/Wt/src"), Path::new("c:/code/wt")));
        assert!(!inside(Path::new("C:/code/wt2"), Path::new("C:/code/wt")));
        assert!(same(Path::new("/a/b/./c"), Path::new("/a/b/c")));
    }

    /// Times removing 5 of 20 worktrees in one call; prints it.
    #[test]
    #[ignore = "benchmark: cargo test --release --lib bench_ -- --ignored --nocapture"]
    fn bench_remove_five_of_twenty() {
        let dir = TestDir::new();
        let names: Vec<String> = (0..20).map(|n| format!("wt{n}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let repo = repo_with(&dir, &names);
        let gone: Vec<PathBuf> = names[..5].iter().map(|n| dir.path().join(n)).collect();
        let started = std::time::Instant::now();
        let removed = remove_now(&repo, &gone, &[], &[]);
        println!("remove 5 of 20 worktrees: {:?}", started.elapsed());
        assert!(removed.iter().all(|r| r.refusal.is_none()));
    }
}
