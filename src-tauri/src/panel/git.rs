use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::live::files::is_private;
use crate::run::run;

const TIMEOUT: Duration = Duration::from_secs(5);
// Removing a worktree deletes its ignored files too, such as a large `node_modules`.
const REMOVE_TIMEOUT: Duration = Duration::from_secs(180);
// Untracked files count by their lines up to these limits, so a stray build folder costs little.
const UNTRACKED_FILES: usize = 200;
const UNTRACKED_BYTES: u64 = 1 << 20;

pub struct Head {
    pub root: PathBuf,
    /// `None` when HEAD is detached; `commit` names it then.
    pub branch: Option<String>,
    pub commit: Option<String>,
    /// `false` before the first commit.
    born: bool,
}

/// A folder's repo as the Changes card shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    pub root: PathBuf,
    /// `None` when HEAD is detached; `commit` names it then.
    pub branch: Option<String>,
    pub commit: Option<String>,
    /// What the counts are measured against, such as `origin/main`; `None` counts uncommitted work only.
    pub base: Option<String>,
    pub added: u64,
    pub removed: u64,
}

/// A local branch as the worktree list needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    pub tip: String,
    /// It tracked a remote branch that no longer exists there.
    pub gone: bool,
}

/// What a worktree's folder holds that no commit does.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Loose {
    /// Uncommitted or untracked files.
    pub dirty: bool,
    /// Files and folders git ignores, but for those a build or an install makes again.
    pub ignored: Vec<String>,
    /// It has an ignored folder, which git names without the files in it.
    pub folders: bool,
}

/// How `git worktree remove` ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removal {
    Done,
    /// Git answered that it did not, or not all of it.
    Refused,
    /// Git was stopped or gave no answer, so it may have been half way.
    Unfinished,
}

/// Folders that only an install or a run writes in, so all in them is made again.
const TOOLS_OWN: [&str; 5] = ["node_modules", ".venv", "__pycache__", ".next", ".turbo"];
/// Folders that a build makes again when git ignores them whole; one that a project keeps files in can hold the user's own.
const BUILT: [&str; 4] = ["target", "dist", "build", "coverage"];

/// Whether what git lists as ignored, with `/` after a folder, can be made again.
fn made_again(path: &str) -> bool {
    let (folders, file) = path.rsplit_once('/').unwrap_or(("", path));
    let named = folders.rsplit('/').next().unwrap_or(folders);
    folders.split('/').any(|name| TOOLS_OWN.contains(&name))
        || (file.is_empty() && BUILT.contains(&named))
}

/// Reads `git status --porcelain -z --ignored`.
fn loose(out: &str) -> Loose {
    let mut found = Loose::default();
    for entry in out.split('\0').filter(|entry| !entry.is_empty()) {
        let ignored = entry.strip_prefix("!! ");
        found.folders |= ignored.is_some_and(|path| path.ends_with('/'));
        match ignored {
            Some(path) if made_again(path) => {}
            Some(path) => found.ignored.push(path.to_owned()),
            None => found.dirty = true,
        }
    }
    found
}

pub struct Git {
    program: PathBuf,
}

impl Git {
    pub fn new(program: PathBuf) -> Self {
        Self { program }
    }

    /// Runs in `folder` with no shell and no prompt; `None` for any failure, which callers read as "not known".
    fn output(&self, folder: &Path, args: &[&str]) -> Option<String> {
        let ran = run(self.command(folder, args), TIMEOUT).ok()?;
        // Only line ends go, since a record can end in a tab-separated empty field.
        ran.success.then(|| {
            String::from_utf8_lossy(&ran.stdout)
                .trim_end_matches(['\r', '\n'])
                .to_owned()
        })
    }

    fn command(&self, folder: &Path, args: &[&str]) -> Command {
        let mut command = crate::user_env::command(&self.program);
        command
            .args(args)
            .current_dir(folder)
            // Read-only callers must not take the index lock a commit in a terminal is waiting for.
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_TERMINAL_PROMPT", "0");
        command
    }

    /// The file's committed version, raw; `None` outside a repo, for an untracked file, over `most` bytes, or on any failure.
    pub fn show_head(&self, file: &Path, most: u64) -> Option<Vec<u8>> {
        let folder = file.parent()?;
        let name = file.file_name()?.to_str()?;
        // `./` makes the path relative to the file's own folder, so no repo root has to be worked out.
        let listed = self.in_folder(
            folder,
            &["ls-tree", "-l", "HEAD", "--", &format!("./{name}")],
        )?;
        let listed = String::from_utf8(listed).ok()?;
        let mut fields = listed.split_whitespace();
        let (_mode, kind, id, size) = (
            fields.next()?,
            fields.next()?,
            fields.next()?,
            fields.next()?,
        );
        // The size comes first, so a huge committed version is never read; the id names exactly that blob.
        if kind != "blob" || size.parse::<u64>().ok()? > most {
            return None;
        }
        self.in_folder(folder, &["cat-file", "blob", id])
    }

    fn in_folder(&self, folder: &Path, args: &[&str]) -> Option<Vec<u8>> {
        let ran = run(self.command(folder, args), TIMEOUT).ok()?;
        ran.success.then_some(ran.stdout)
    }

    /// The repo holding `folder` and its branch, or `None` when it is not in one.
    pub fn head(&self, folder: &Path) -> Option<Head> {
        if let Some(out) = self.output(
            folder,
            &[
                "rev-parse",
                "--show-toplevel",
                "--symbolic-full-name",
                "HEAD",
            ],
        ) {
            let mut lines = out.lines();
            let root = PathBuf::from(lines.next().filter(|r| !r.is_empty())?);
            let branch = lines
                .next()
                .and_then(|full| full.strip_prefix("refs/heads/"))
                .map(str::to_owned);
            let commit = if branch.is_none() {
                self.output(folder, &["rev-parse", "--short", "HEAD"])
            } else {
                None
            };
            return Some(Head {
                root,
                branch,
                commit,
                born: true,
            });
        }
        // A repo with no commits fails the line above but still has a root and a branch name.
        let root = self.output(folder, &["rev-parse", "--show-toplevel"])?;
        Some(Head {
            root: PathBuf::from(root),
            branch: self.output(folder, &["symbolic-ref", "-q", "--short", "HEAD"]),
            commit: None,
            born: false,
        })
    }

    pub fn repo(&self, folder: &Path) -> Option<Repo> {
        let head = self.head(folder)?;
        let base = self.base(folder);
        let against_base = base
            .as_deref()
            .and_then(|b| self.output(folder, &["diff", "--numstat", "--merge-base", b]));
        let (base, diff) = match against_base {
            Some(diff) => (base, diff),
            // No base or no common history: uncommitted work only, against an empty tree before the first commit.
            None => {
                let from = if head.born {
                    "HEAD".to_owned()
                } else {
                    self.output(folder, &["hash-object", "-t", "tree", "--stdin"])?
                };
                (None, self.output(folder, &["diff", "--numstat", &from])?)
            }
        };
        let (mut added, removed) = numstat(&diff);
        added += self.untracked_lines(folder, &head.root);
        Some(Repo {
            root: head.root,
            branch: head.branch,
            commit: head.commit,
            base,
            added,
            removed,
        })
    }

    // The remote's default branch, else a usual name for one, local as a last resort; one git call.
    pub(crate) fn base(&self, folder: &Path) -> Option<String> {
        let listed = self.output(
            folder,
            &[
                "for-each-ref",
                "--format=%(refname)%09%(symref)",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/main",
                "refs/remotes/origin/master",
                "refs/heads/main",
                "refs/heads/master",
            ],
        )?;
        let refs: Vec<(&str, &str)> = listed.lines().filter_map(|l| l.split_once('\t')).collect();
        let default = refs
            .iter()
            .find(|(name, target)| *name == "refs/remotes/origin/HEAD" && !target.is_empty())
            .map(|(_, target)| *target);
        default
            .or_else(|| {
                [
                    "refs/remotes/origin/main",
                    "refs/remotes/origin/master",
                    "refs/heads/main",
                    "refs/heads/master",
                ]
                .into_iter()
                .find(|want| refs.iter().any(|(name, _)| name == want))
            })
            .map(|full| {
                full.trim_start_matches("refs/remotes/")
                    .trim_start_matches("refs/heads/")
                    .to_owned()
            })
    }

    /// The folder's repo's top folder, a linked worktree's own included; `None` outside a repo.
    pub fn toplevel(&self, folder: &Path) -> Option<PathBuf> {
        self.output(folder, &["rev-parse", "--show-toplevel"])
            .filter(|root| !root.is_empty())
            .map(PathBuf::from)
    }

    /// The `branch.<name>.remote` and `remote.pushDefault` settings as `git config -z` lists them; empty when none is set.
    pub fn push_settings(&self, folder: &Path) -> String {
        self.output(
            folder,
            &[
                "config",
                "-z",
                "--get-regexp",
                r"^(branch\..*\.(remote|pushremote)|remote\.pushdefault)$",
            ],
        )
        .unwrap_or_default()
    }

    /// The remote's URL with `insteadOf` rules applied; `None` when the repo has no such remote.
    pub fn remote_url(&self, folder: &Path, remote: &str) -> Option<String> {
        self.output(folder, &["remote", "get-url", "--", remote])
            .filter(|url| !url.is_empty())
    }

    /// Every worktree of the folder's repo, the main one first, as `git worktree list --porcelain -z` gives them.
    pub fn worktrees(&self, folder: &Path) -> Option<String> {
        self.output(folder, &["worktree", "list", "--porcelain", "-z"])
    }

    /// What removing the worktree would delete that no commit has; `None` when git cannot tell.
    pub fn loose(&self, worktree: &Path) -> Option<Loose> {
        self.output(
            worktree,
            &[
                "status",
                "--porcelain",
                "-z",
                "--untracked-files=normal",
                "--ignored=matching",
            ],
        )
        .map(|out| loose(&out))
    }

    /// Each local branch's tip and whether the remote branch it tracked is gone.
    pub fn branches(&self, folder: &Path) -> Vec<Branch> {
        let Some(listed) = self.output(
            folder,
            &[
                "for-each-ref",
                "--format=%(refname)%09%(objectname)%09%(upstream)%09%(upstream:track)",
                "refs/heads",
            ],
        ) else {
            return Vec::new();
        };
        listed
            .lines()
            .filter_map(|line| {
                let mut fields = line.split('\t');
                let name = fields.next()?.strip_prefix("refs/heads/")?;
                let tip = fields.next()?;
                let upstream = fields.next().unwrap_or("");
                let track = fields.next().unwrap_or("");
                Some(Branch {
                    name: name.to_owned(),
                    tip: tip.to_owned(),
                    gone: !upstream.is_empty() && track == "[gone]",
                })
            })
            .collect()
    }

    /// Whether `commit` is already part of `base`'s history.
    pub fn contains(&self, folder: &Path, base: &str, commit: &str) -> bool {
        self.output(folder, &["merge-base", "--is-ancestor", commit, base])
            .is_some()
    }

    /// Whether a branch, here or fetched, or a tag leads to `commit`; `None` when git cannot tell.
    pub fn is_named(&self, folder: &Path, commit: &str) -> Option<bool> {
        self.output(
            folder,
            &[
                "for-each-ref",
                "--count=1",
                "--format=%(refname)",
                "--contains",
                commit,
                "refs/heads",
                "refs/remotes",
                "refs/tags",
            ],
        )
        .map(|out| !out.is_empty())
    }

    /// `git worktree remove` without `--force`, so git itself also refuses a dirty or locked one.
    pub fn remove_worktree(&self, from: &Path, worktree: &Path) -> Removal {
        let path = worktree.to_string_lossy();
        let command = self.command(from, &["worktree", "remove", "--", &path]);
        match run(command, REMOVE_TIMEOUT) {
            Ok(ran) if ran.success => Removal::Done,
            Ok(_) => Removal::Refused,
            Err(_) => Removal::Unfinished,
        }
    }

    /// Deletes a local branch only while it still points at `tip`, then its tracking settings.
    pub fn delete_branch(&self, from: &Path, branch: &str, tip: &str) -> bool {
        let deleted = self
            .output(
                from,
                &["update-ref", "-d", &format!("refs/heads/{branch}"), tip],
            )
            .is_some();
        if deleted {
            // A branch with no upstream has no section, so a failure here means nothing was left.
            let _ = self.output(
                from,
                &["config", "--remove-section", &format!("branch.{branch}")],
            );
        }
        deleted
    }

    fn untracked_lines(&self, folder: &Path, root: &Path) -> u64 {
        let Some(listed) = self.output(
            folder,
            &[
                "ls-files",
                "--others",
                "--exclude-standard",
                "--full-name",
                "-z",
                ":/",
            ],
        ) else {
            return 0;
        };
        listed
            .split('\0')
            .filter(|path| !path.is_empty())
            .take(UNTRACKED_FILES)
            .map(|path| text_lines(&root.join(path)))
            .sum()
    }
}

fn numstat(diff: &str) -> (u64, u64) {
    diff.lines().fold((0, 0), |(added, removed), line| {
        let mut fields = line.split('\t');
        // Binary files show `-` and count as no lines.
        let count = |field: Option<&str>| field.and_then(|f| f.parse::<u64>().ok()).unwrap_or(0);
        (added + count(fields.next()), removed + count(fields.next()))
    })
}

// Binary and oversized files count as none, as git's own numstat counts binaries.
fn text_lines(path: &Path) -> u64 {
    // Opened through the resolved path, so the file checked is the file read.
    let Ok(real) = std::fs::canonicalize(path) else {
        return 0;
    };
    // Never opened, not even to count lines, as in the file pane.
    if is_private(path) || is_private(&real) {
        return 0;
    }
    let Ok(file) = File::open(&real) else {
        return 0;
    };
    if file
        .metadata()
        .map_or(true, |m| !m.is_file() || m.len() > UNTRACKED_BYTES)
    {
        return 0;
    }
    let mut bytes = Vec::new();
    if file.take(UNTRACKED_BYTES).read_to_end(&mut bytes).is_err() || bytes.contains(&0) {
        return 0;
    }
    let newlines = bytes.iter().filter(|&&b| b == b'\n').count() as u64;
    newlines + u64::from(bytes.last().is_some_and(|&b| b != b'\n'))
}

#[cfg(test)]
pub(crate) mod tests {
    use std::fs;

    use super::*;
    use crate::accounts::testdir::TestDir;
    use crate::programs::Finder;

    pub(crate) fn git() -> Git {
        Git::new(Finder::from_env().find("git").expect("git is installed"))
    }

    // Identity and signing come from the command line, so the machine's own git config cannot fail a commit.
    pub(crate) fn sh(folder: &Path, args: &[&str]) {
        let status = Command::new("git")
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "init.defaultBranch=main",
                "-c",
                "core.autocrlf=false",
            ])
            .args(args)
            .current_dir(folder)
            .output()
            .unwrap();
        assert!(status.status.success(), "git {args:?}: {status:?}");
    }

    pub(crate) fn lines(n: usize, word: &str) -> String {
        (0..n).map(|i| format!("{word} {i}\n")).collect()
    }

    #[test]
    fn the_head_version_is_found_for_tracked_files_only() {
        let dir = TestDir::new();
        let repo = dir.path().join("repo");
        fs::create_dir_all(repo.join("src")).unwrap();
        sh(&repo, &["init", "-q"]);
        fs::write(repo.join("src/app.ts"), "one\n").unwrap();
        fs::write(repo.join("gone.ts"), "kept\n").unwrap();
        sh(&repo, &["add", "."]);
        sh(&repo, &["commit", "-q", "-m", "first"]);
        fs::write(repo.join("src/app.ts"), "two\n").unwrap();
        fs::write(repo.join("src/new.ts"), "fresh\n").unwrap();
        fs::remove_file(repo.join("gone.ts")).unwrap();
        let outside = dir.path().join("loose.txt");
        fs::write(&outside, "x\n").unwrap();
        let app = repo.join("src/app.ts");

        assert_eq!(git().show_head(&app, 100).as_deref(), Some(&b"one\n"[..]));
        assert_eq!(
            git().show_head(&repo.join("src/new.ts"), 100),
            None,
            "untracked"
        );
        assert_eq!(
            git().show_head(&repo.join("gone.ts"), 100).as_deref(),
            Some(&b"kept\n"[..]),
            "deleted"
        );
        assert_eq!(git().show_head(&outside, 100), None, "outside a repo");
        assert_eq!(
            git().show_head(&app, 4).as_deref(),
            Some(&b"one\n"[..]),
            "at the limit"
        );
        assert_eq!(
            git().show_head(&app, 3),
            None,
            "over the limit, so never read"
        );
    }

    #[test]
    fn a_branch_counts_its_commits_and_uncommitted_work_against_the_remote_default() {
        let dir = TestDir::new();
        let upstream = dir.path().join("upstream");
        fs::create_dir(&upstream).unwrap();
        sh(&upstream, &["init", "-q"]);
        fs::write(upstream.join("app.txt"), lines(10, "base")).unwrap();
        sh(&upstream, &["add", "."]);
        sh(&upstream, &["commit", "-q", "-m", "first"]);
        sh(dir.path(), &["clone", "-q", "upstream", "work"]);
        let work = dir.path().join("work");
        sh(&work, &["checkout", "-q", "-b", "feature"]);
        fs::write(work.join("new.txt"), lines(3, "feature")).unwrap();
        sh(&work, &["add", "."]);
        sh(&work, &["commit", "-q", "-m", "feature"]);
        // The default branch moves on; its commit must not count against the feature.
        fs::write(upstream.join("later.txt"), lines(50, "later")).unwrap();
        sh(&upstream, &["add", "."]);
        sh(&upstream, &["commit", "-q", "-m", "later"]);
        sh(&work, &["fetch", "-q"]);
        // Uncommitted: one line changed, two added untracked, one staged.
        let app = lines(10, "base").replacen("base 0", "edited 0", 1);
        fs::write(work.join("app.txt"), app).unwrap();
        fs::write(work.join("untracked.txt"), "one\ntwo").unwrap();
        fs::write(work.join("staged.txt"), "staged\n").unwrap();
        sh(&work, &["add", "staged.txt"]);
        fs::create_dir(work.join("sub")).unwrap();

        let repo = git().repo(&work.join("sub")).unwrap();

        assert_eq!(repo.branch.as_deref(), Some("feature"));
        assert_eq!(repo.base.as_deref(), Some("origin/main"));
        assert_eq!((repo.added, repo.removed), (3 + 1 + 2 + 1, 1));
        assert_eq!(repo.commit, None);
    }

    #[test]
    fn a_local_only_branch_counts_its_commits_against_local_main() {
        let dir = TestDir::new();
        sh(dir.path(), &["init", "-q"]);
        fs::write(dir.path().join("a.txt"), lines(5, "a")).unwrap();
        sh(dir.path(), &["add", "."]);
        sh(dir.path(), &["commit", "-q", "-m", "a"]);
        sh(dir.path(), &["checkout", "-q", "-b", "feature"]);
        fs::write(dir.path().join("b.txt"), lines(4, "b")).unwrap();
        sh(dir.path(), &["add", "."]);
        sh(dir.path(), &["commit", "-q", "-m", "b"]);

        let repo = git().repo(dir.path()).unwrap();

        assert_eq!(repo.base.as_deref(), Some("main"));
        assert_eq!((repo.added, repo.removed), (4, 0));
    }

    #[test]
    fn a_repo_with_no_remote_or_commits_counts_its_files() {
        let dir = TestDir::new();
        sh(dir.path(), &["init", "-q"]);
        fs::write(dir.path().join("a.txt"), lines(4, "a")).unwrap();
        fs::write(dir.path().join("bin.dat"), [0u8, 1, 2, b'\n']).unwrap();

        let repo = git().repo(dir.path()).unwrap();

        assert_eq!(repo.branch.as_deref(), Some("main"));
        assert_eq!(repo.base, None);
        assert_eq!((repo.added, repo.removed), (4, 0));
    }

    #[test]
    fn an_untracked_credentials_or_history_file_is_never_counted() {
        let dir = TestDir::new();
        sh(dir.path(), &["init", "-q"]);
        fs::write(dir.path().join("a.txt"), lines(2, "a")).unwrap();
        fs::write(dir.path().join(".credentials.json"), lines(5, "c")).unwrap();
        fs::create_dir(dir.path().join("old")).unwrap();
        fs::write(dir.path().join("old").join("History.JSONL"), lines(7, "h")).unwrap();

        let repo = git().repo(dir.path()).unwrap();

        assert_eq!((repo.added, repo.removed), (2, 0));
    }

    #[test]
    fn a_detached_head_names_its_commit() {
        let dir = TestDir::new();
        sh(dir.path(), &["init", "-q"]);
        fs::write(dir.path().join("a.txt"), "a\n").unwrap();
        sh(dir.path(), &["add", "."]);
        sh(dir.path(), &["commit", "-q", "-m", "a"]);
        sh(dir.path(), &["checkout", "-q", "--detach"]);

        let repo = git().repo(dir.path()).unwrap();

        assert_eq!(repo.branch, None);
        assert!(repo.commit.is_some_and(|c| c.len() >= 7));
        assert_eq!((repo.added, repo.removed), (0, 0));
    }

    #[test]
    fn a_folder_outside_any_repo_is_none() {
        let dir = TestDir::new();

        assert_eq!(git().repo(dir.path()), None);
        assert!(git().head(dir.path()).is_none());
    }

    #[test]
    fn ignored_files_are_told_from_changes_and_from_what_can_be_made_again() {
        let out = "!! .env.local\0!! data/\0!! dist/\0!! node_modules/\0!! pkg/node_modules/\0\
                   !! logs/build\0!! my target/x\0!! app/target/\0!! app/.venv/lib/\0\
                   !! src/__pycache__/a.pyc\0!! build/.env\0!! target/data/\0";

        let found = loose(out);

        assert!(!found.dirty);
        assert_eq!(
            found.ignored,
            [
                ".env.local",
                "data/",
                "logs/build",
                "my target/x",
                "build/.env",
                "target/data/"
            ],
            "a file only named like such a folder counts too, and one in a folder that isn't ignored itself"
        );
        assert!(loose("R  new.txt\0old.txt\0").dirty);
        assert!(loose("?? new.txt\0!! .env\0").dirty);
        assert_eq!(loose(""), Loose::default());
    }

    #[test]
    fn numstat_sums_text_and_skips_binaries() {
        assert_eq!(
            numstat("3\t1\ta.txt\n-\t-\tlogo.png\n10\t0\tb => c\n"),
            (13, 1)
        );
        assert_eq!(numstat(""), (0, 0));
    }
}
