pub mod agy;
mod cleanup;
mod gh;
pub(crate) mod git;
mod mcp;
mod plugins;
mod remote;
pub(crate) mod reveal;
mod skills;
pub(crate) mod vscode;
mod worktrees;

use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::{Deserialize, Serialize, Serializer};
use tauri::{AppHandle, Manager};

use crate::accounts::{AccountId, Accounts, AccountsError};
use crate::blocking::blocking;
use crate::bridge::Bridge;
use crate::live::Live;
use crate::programs::Finder;
use crate::pty::PtyManager;
use crate::saved::{ProjectId, Saved, SavedTab, SavedTree, TabId};
use crate::services::Services;

pub use crate::panel::cleanup::CleanLog;
pub use crate::panel::gh::PrCache;
use crate::panel::gh::{Pr, PrRow};
use crate::panel::git::Git;
use crate::panel::git::Head;
use crate::panel::mcp::Connectors;
use crate::panel::remote::Pulls;
use crate::panel::skills::Skill;
pub use crate::panel::worktrees::Roots;
use crate::panel::worktrees::{Held, Holder, Removed, Wanted, Worktree};

#[derive(Debug, thiserror::Error)]
pub enum PanelError {
    #[error(transparent)]
    Accounts(#[from] AccountsError),
    #[error("folder not found")]
    NoFolder,
    #[error("that pull request is not known for this folder yet")]
    NoPr,
    #[error("that pull request is not a draft")]
    NotDraft,
    #[error("this folder's pull requests now come from another repo; try again")]
    RepoChanged,
    #[error("gh could not mark #{0} ready for review; check `gh auth status` in a shell")]
    NotReady(u64),
    #[error("VS Code was not found")]
    NoVsCode,
    #[error("could not open it: {0}")]
    Open(#[from] std::io::Error),
    #[error("that folder is not one of this tab's")]
    NotTabs,
    #[error("the saved tabs or services could not be read, so nothing was removed")]
    NoTabs,
    #[error("git could not list the worktrees")]
    NoWorktrees,
}

impl Serialize for PanelError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

/// What the Changes card and the branch row show for a folder.
#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Changes {
    NoGit,
    NotRepo,
    #[serde(rename_all = "camelCase")]
    Repo {
        name: String,
        /// The repo's top folder, so folders in one repo list its PRs once.
        root: String,
        branch: Option<String>,
        commit: Option<String>,
        base: Option<String>,
        added: u64,
        removed: u64,
        /// Whether Create PR has a `gh` to type for.
        gh: bool,
        /// The GitHub repo its PRs are listed from and Create PR targets, or why there is none.
        pulls: Pulls,
        /// Whether Open in VS Code has an editor to start.
        vscode: bool,
    },
}

fn folder(folder: &Path) -> Result<&Path, PanelError> {
    if folder.is_absolute() && folder.is_dir() {
        Ok(folder)
    } else {
        Err(PanelError::NoFolder)
    }
}

fn git() -> Option<Git> {
    Finder::from_env().find("git").map(Git::new)
}

fn changes_of(git: &Git, folder: &Path) -> Changes {
    let Some(repo) = git.repo(folder) else {
        return Changes::NotRepo;
    };
    let name = repo
        .root
        .file_name()
        .map_or_else(|| repo.root.to_string_lossy(), |n| n.to_string_lossy())
        .into_owned();
    let pulls = remote::pulls(git, folder, repo.branch.as_deref(), &name);
    Changes::Repo {
        name,
        pulls,
        root: repo.root.to_string_lossy().into_owned(),
        branch: repo.branch,
        commit: repo.commit,
        base: repo.base,
        added: repo.added,
        removed: repo.removed,
        gh: Finder::from_env().find("gh").is_some(),
        vscode: vscode::find().is_some(),
    }
}

#[tauri::command]
pub async fn panel_changes(folder: PathBuf) -> Result<Changes, PanelError> {
    blocking(move || {
        let folder = self::folder(&folder)?;
        let Some(git) = git() else {
            return Ok(Changes::NoGit);
        };
        Ok(changes_of(&git, folder))
    })
    .await
}

/// A repo the tab's chat wrote into, with its folder in the platform's own form for adding to the tab.
#[derive(Debug, Serialize)]
pub struct Written {
    pub folder: String,
    pub changes: Changes,
}

// Only from files the tab's own hooks reported, never from a path the webview names.
fn written_roots(app: &AppHandle, git: &Git, tab: TabId) -> Vec<PathBuf> {
    let files = app.state::<Live>().written(tab);
    let roots = app.state::<Roots>();
    let now = Instant::now();
    worktrees::written_roots(&files, |folder| {
        if !folder.is_dir() {
            return None;
        }
        roots.get(folder, now, || git.toplevel(folder))
    })
}

/// The repos the tab's chat wrote into this session, each read like a folder of the tab.
#[tauri::command]
pub async fn panel_written(app: AppHandle, tab: TabId) -> Result<Vec<Written>, PanelError> {
    blocking(move || {
        let Some(git) = git() else {
            return Ok(Vec::new());
        };
        Ok(written_roots(&app, &git, tab)
            .into_iter()
            .map(|root| Written {
                changes: changes_of(&git, &root),
                folder: root.to_string_lossy().into_owned(),
            })
            .collect())
    })
    .await
}

/// The folder, if it is the tab's own, one added to it, or a repo its chat wrote into.
fn tabs_folder(
    app: &AppHandle,
    git: &Git,
    tab: TabId,
    folder: &Path,
) -> Result<PathBuf, PanelError> {
    let folder = self::folder(folder)?;
    let saved = app.state::<Saved>().tab(tab);
    if is_tabs(saved.as_ref(), || written_roots(app, git, tab), folder) {
        Ok(folder.to_path_buf())
    } else {
        Err(PanelError::NotTabs)
    }
}

fn is_tabs(
    saved: Option<&SavedTab>,
    written: impl FnOnce() -> Vec<PathBuf>,
    folder: &Path,
) -> bool {
    let own = saved.is_some_and(|saved| {
        saved.cwd.as_deref().map(Path::new) == Some(folder)
            || saved.dirs.iter().any(|d| Path::new(d) == folder)
    });
    own || written().iter().any(|r| r == folder)
}

/// The folders that saved tabs, services and projects use, for which worktrees are in use.
struct Holders {
    held: Vec<Held>,
    /// Whether all of them could be read.
    whole: bool,
}

/// `None` for what could not be read; the rest still counts.
fn holders(tree: Option<SavedTree>, services: Option<Vec<(String, PathBuf)>>) -> Holders {
    let whole = tree.is_some() && services.is_some();
    let tree = tree.unwrap_or_default();
    let tabs = tree.tabs.iter().map(|t| Held {
        by: Holder::Tab(t.id),
        folders: t.cwd.iter().chain(&t.dirs).map(PathBuf::from).collect(),
    });
    let services = services.into_iter().flatten().map(|(name, folder)| Held {
        by: Holder::Service(name),
        folders: vec![folder],
    });
    let projects = tree.projects.iter().map(|p| Held {
        by: Holder::Project(p.name.clone()),
        folders: vec![PathBuf::from(&p.folder)],
    });
    Holders {
        held: tabs.chain(services).chain(projects).collect(),
        whole,
    }
}

fn read_holders(app: &AppHandle) -> Holders {
    let tree = app.state::<Saved>().load().ok().map(|loaded| loaded.tree);
    holders(tree, app.state::<Services>().folders())
}

/// All of the holders, for a removal; an error when any could not be read.
fn held_folders(app: &AppHandle) -> Result<Vec<Held>, PanelError> {
    let holders = read_holders(app);
    holders
        .whole
        .then_some(holders.held)
        .ok_or(PanelError::NoTabs)
}

/// The folders in use before or after `settle`, which can take seconds in which a tab opens or closes one.
fn held_around(read: impl Fn() -> Option<Vec<Held>>, settle: impl FnOnce()) -> Option<Vec<Held>> {
    let mut held = read()?;
    settle();
    held.extend(read()?);
    Some(held)
}

/// The folder's repo and branch, and the GitHub repo its PRs are on; `None` when its push remote is missing or not GitHub.
fn github_head(git: &Git, folder: &Path) -> Option<(Head, String)> {
    let head = git.head(folder)?;
    let repo = remote::github(git, folder, head.branch.as_deref())?;
    Some((head, repo))
}

// The panel's own PR list for the repo, so `gh` still runs at most once a minute per repo.
fn prs_of(app: &AppHandle, git: &Git, folder: &Path) -> Vec<Pr> {
    let (Some(gh), Some((_, repo))) = (Finder::from_env().find("gh"), github_head(git, folder))
    else {
        return Vec::new();
    };
    app.state::<PrCache>()
        .get(&repo, Instant::now(), || gh::list(&gh, folder, &repo))
}

/// A repo's Worktrees list, ready to draw.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeView {
    pub rows: Vec<Worktree>,
    /// What automatic removals did here, oldest first.
    pub cleaned: Vec<String>,
    /// The repo is the tab's project's, the one its automatic removal setting covers.
    pub project_repo: bool,
}

/// The worktrees of a repo the tab shows, with which are stale and why any cannot be removed.
#[tauri::command]
pub async fn panel_worktrees(
    app: AppHandle,
    tab: TabId,
    folder: PathBuf,
) -> Result<WorktreeView, PanelError> {
    blocking(move || {
        let git = git().ok_or(PanelError::NoWorktrees)?;
        let folder = tabs_folder(&app, &git, tab, &folder)?;
        let holders = read_holders(&app);
        let prs = prs_of(&app, &git, &folder);
        let mut rows =
            worktrees::list(&git, &folder, &prs, &holders.held).ok_or(PanelError::NoWorktrees)?;
        if !holders.whole {
            worktrees::none_free(&mut rows);
        }
        let repo = rows.first().map(|w| w.path.clone()).unwrap_or_default();
        let project_repo = project_of_tab(&app, tab)
            .and_then(|folder| worktrees::main_of(&git, &folder))
            .is_some_and(|main| main == repo);
        Ok(WorktreeView {
            cleaned: app.state::<CleanLog>().lines(&repo),
            rows,
            project_repo,
        })
    })
    .await
}

/// The folder of the project the tab belongs to.
fn project_of_tab(app: &AppHandle, tab: TabId) -> Option<PathBuf> {
    let loaded = app.state::<Saved>().load().ok()?;
    let project = loaded.tree.tabs.iter().find(|t| t.id == tab)?.project_id;
    loaded
        .tree
        .projects
        .iter()
        .find(|p| p.id == project)
        .map(|p| PathBuf::from(&p.folder))
}

/// Removes merged worktrees in each project that asked, or in `only` when the user just turned it on.
fn sweep_projects(app: &AppHandle, only: Option<ProjectId>) {
    let Some(git) = git() else { return };
    let Ok(loaded) = app.state::<Saved>().load() else {
        return;
    };
    let folders: Vec<PathBuf> = loaded
        .tree
        .projects
        .iter()
        .filter(|p| only.map_or(p.tasks.clean_merged, |id| id == p.id))
        .map(|p| PathBuf::from(&p.folder))
        .filter(|folder| folder.is_dir())
        .collect();
    let log = app.state::<CleanLog>();
    // Read at each step; without the saved tabs nothing can be shown to be out of use, so nothing goes.
    // Nobody waits for a sweep, so closed tabs' programs keep their time and it goes after them.
    let settle = || app.state::<PtyManager>().wait_closing();
    let held = || held_around(|| held_folders(app).ok(), settle);
    cleanup::sweep_all(&log, &git, &folders, |f| prs_of(app, &git, f), &held);
}

/// Sweeps the projects that asked now and then hourly, on a thread of its own.
pub fn start_cleanup(app: AppHandle) {
    let started = std::thread::Builder::new().spawn(move || {
        loop {
            sweep_projects(&app, None);
            std::thread::sleep(cleanup::EVERY);
        }
    });
    if let Err(e) = started {
        eprintln!("merged worktrees won't be removed automatically: {e}");
    }
}

/// Sweeps one project at once, for a setting just turned on.
#[tauri::command]
pub async fn panel_clean_merged(app: AppHandle, project: ProjectId) {
    blocking(move || sweep_projects(&app, Some(project))).await;
}

/// A worktree the user confirmed, and which ignored files the question named for it.
#[derive(Debug, Deserialize)]
pub struct Agreed {
    path: PathBuf,
    ignored: Option<String>,
}

/// Runs `git worktree remove` (never forced) for each listed worktree the user confirmed, checked again first.
#[tauri::command]
pub async fn panel_remove_worktrees(
    app: AppHandle,
    tab: TabId,
    folder: PathBuf,
    agreed: Vec<Agreed>,
) -> Result<Vec<Removed>, PanelError> {
    blocking(move || {
        let git = git().ok_or(PanelError::NoWorktrees)?;
        let folder = tabs_folder(&app, &git, tab, &folder)?;
        // Without the saved tabs nothing can be shown to be out of use, so nothing goes.
        held_folders(&app)?;
        let prs = prs_of(&app, &git, &folder);
        let wanted: Vec<Wanted> = agreed
            .into_iter()
            .map(|Agreed { path, ignored }| Wanted {
                path,
                tip: None,
                ignored,
            })
            .collect();
        // Read again before each removal, so a tab opened meanwhile keeps its worktree.
        // A program that a closed tab left would keep the folder half removed.
        let settle = || app.state::<PtyManager>().end_closing();
        let held = || held_around(|| held_folders(&app).ok(), settle);
        worktrees::remove(&git, &folder, &wanted, &prs, &held).ok_or(PanelError::NoWorktrees)
    })
    .await
}

// The folder's GitHub repo, only while it is still the one the card showed, so no list or action crosses to another repo.
fn still_shown(git: &Git, folder: &Path, shown: &str) -> Result<String, PanelError> {
    let (_, repo) = github_head(git, folder).ok_or(PanelError::NoPr)?;
    if repo == shown {
        Ok(repo)
    } else {
        Err(PanelError::RepoChanged)
    }
}

/// Every PR of the GitHub repo the card shows for the folder, asked of `gh` at most once a minute per repo; none once the folder's repo is another.
#[tauri::command]
pub async fn panel_prs(
    app: AppHandle,
    folder: PathBuf,
    repo: String,
) -> Result<Vec<PrRow>, PanelError> {
    blocking(move || {
        let prs = app.state::<PrCache>();
        let folder = self::folder(&folder)?;
        let (Some(git), Some(gh)) = (git(), Finder::from_env().find("gh")) else {
            return Ok(Vec::new());
        };
        // The next poll reads the folder's repo again and lists its PRs under its own label.
        let Ok(repo) = still_shown(&git, folder, &repo) else {
            return Ok(Vec::new());
        };
        let found = prs.get(&repo, Instant::now(), || gh::list(&gh, folder, &repo));
        Ok(gh::rows(&found))
    })
    .await
}

/// The link of the PR made from the folder's branch, through the same once-a-minute list as the Changes card.
pub fn branch_pr(prs: &PrCache, folder: &Path) -> Option<String> {
    let folder = self::folder(folder).ok()?;
    let (git, gh) = (git()?, Finder::from_env().find("gh")?);
    let (head, repo) = github_head(&git, folder)?;
    let branch = head.branch?;
    let found = prs.get(&repo, Instant::now(), || gh::list(&gh, folder, &repo));
    gh::for_branch(&found, &branch).map(|pr| pr.url.clone())
}

// Looked up under the repo the row was shown for, so only a link `gh` gave for that repo comes back.
fn pr_url(prs: &PrCache, folder: &Path, repo: &str, number: u64) -> Result<String, PanelError> {
    self::folder(folder)?;
    prs.url(repo, number).ok_or(PanelError::NoPr)
}

#[tauri::command]
pub async fn panel_open_pr(
    app: AppHandle,
    folder: PathBuf,
    repo: String,
    number: u64,
) -> Result<(), PanelError> {
    blocking(move || {
        let prs = app.state::<PrCache>();
        let url = pr_url(&prs, &folder, &repo, number)?;
        Ok(reveal::open(url.as_ref())?)
    })
    .await
}

/// The PR's link for the clipboard; only a link `gh` gave for this repo is handed out.
#[tauri::command]
pub async fn panel_pr_link(
    app: AppHandle,
    folder: PathBuf,
    repo: String,
    number: u64,
) -> Result<String, PanelError> {
    blocking(move || {
        let prs = app.state::<PrCache>();
        pr_url(&prs, &folder, &repo, number)
    })
    .await
}

/// Runs `gh pr ready` for a draft the list showed, after the user confirmed it in the panel.
#[tauri::command]
pub async fn panel_pr_ready(
    app: AppHandle,
    folder: PathBuf,
    repo: String,
    number: u64,
) -> Result<(), PanelError> {
    blocking(move || {
        let prs = app.state::<PrCache>();
        let folder = self::folder(&folder)?;
        let git = git().ok_or(PanelError::NoPr)?;
        let repo = still_shown(&git, folder, &repo)?;
        if !prs.is_draft(&repo, number) {
            return Err(PanelError::NotDraft);
        }
        let gh = Finder::from_env()
            .find("gh")
            .ok_or(PanelError::NotReady(number))?;
        if !gh::ready(&gh, folder, &repo, number) {
            return Err(PanelError::NotReady(number));
        }
        prs.made_ready(&repo, number, Instant::now());
        Ok(())
    })
    .await
}

/// Opens the folder in VS Code, whose Source Control view shows the diff.
#[tauri::command]
pub async fn panel_open_vscode(folder: PathBuf) -> Result<(), PanelError> {
    blocking(move || {
        let folder = self::folder(&folder)?;
        let code = vscode::find().ok_or(PanelError::NoVsCode)?;
        Ok(vscode::open(&code, folder)?)
    })
    .await
}

#[tauri::command]
pub async fn panel_open_folder(folder: PathBuf) -> Result<(), PanelError> {
    blocking(move || Ok(reveal::open(self::folder(&folder)?.as_os_str())?)).await
}

// Claude Code keeps its settings file in the config dir when one is set, else in the home folder.
fn account_config(
    accounts: &Accounts,
    account: Option<AccountId>,
) -> Result<PathBuf, AccountsError> {
    Ok(accounts.config_file(&accounts.claude_home(account)?))
}

#[tauri::command]
pub async fn panel_connectors(
    app: AppHandle,
    account: Option<AccountId>,
    folder: Option<PathBuf>,
    tab: Option<TabId>,
) -> Result<Connectors, PanelError> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        let bridge = app.state::<Bridge>();
        let config = account_config(&accounts, account)?;
        let folder = folder.as_deref().map(self::folder).transpose()?;
        let plugins = plugins::enabled(&accounts.claude_home(account)?, folder);
        // Whether this tab's running chat was given the server when it started, without reading the file it names.
        let app_server = tab.is_some_and(|tab| bridge.linked(tab));
        let mut found = mcp::read(&config, folder, &plugins.plugins, app_server);
        found.unreadable.extend(plugins.unreadable);
        Ok(found)
    })
    .await
}

#[tauri::command]
pub async fn panel_skills(
    app: AppHandle,
    account: Option<AccountId>,
    folder: Option<PathBuf>,
) -> Result<Vec<Skill>, PanelError> {
    blocking(move || {
        let accounts = app.state::<Accounts>();
        let home = accounts.claude_home(account)?;
        let signed_in = skills::account(&account_config(&accounts, account)?);
        let folder = folder.as_deref().map(self::folder).transpose()?;
        let plugins = plugins::enabled(&home, folder).plugins;
        Ok(skills::read(folder, &home, &plugins, &signed_in))
    })
    .await
}

#[cfg(test)]
mod tests {
    use tauri::async_runtime::block_on;

    use super::*;
    use crate::accounts::testdir::TestDir;

    #[test]
    fn a_folder_taken_or_left_during_the_wait_counts_as_in_use() {
        let now = std::cell::Cell::new(Some("/p/left"));
        let read = || {
            let folders = vec![PathBuf::from(now.get()?)];
            let by = Holder::Tab(4);
            Some(vec![Held { by, folders }])
        };

        let held = held_around(read, || now.set(Some("/p/taken"))).unwrap();
        let folders: Vec<_> = held.into_iter().flat_map(|held| held.folders).collect();
        assert_eq!(folders, ["/p/left", "/p/taken"].map(PathBuf::from));

        assert!(held_around(read, || now.set(None)).is_none());
    }

    #[test]
    fn unread_services_leave_the_tabs_and_projects_that_were_read() {
        let tree: SavedTree = serde_json::from_value(serde_json::json!({
            "projects": [{ "id": 1, "name": "app", "folder": "/p" }],
            "tabs": [{ "id": 4, "projectId": 1, "title": "coder", "program": "claude", "cwd": "/p/wt" }],
            "nextId": 5,
        }))
        .unwrap();
        let by = |holders: &Holders| {
            holders
                .held
                .iter()
                .map(|h| h.by.clone())
                .collect::<Vec<_>>()
        };

        let part = holders(Some(tree.clone()), None);
        let all = holders(Some(tree), Some(vec![("web".to_owned(), "/p".into())]));

        assert!(!part.whole);
        assert_eq!(
            by(&part),
            [Holder::Tab(4), Holder::Project("app".to_owned())]
        );
        assert!(all.whole);
        assert_eq!(all.held.len(), 3);
        assert!(!holders(None, Some(Vec::new())).whole);
    }

    #[test]
    fn a_folder_outside_any_repo_says_so_without_an_error() {
        let dir = TestDir::new();

        let changes = block_on(panel_changes(dir.path().to_path_buf())).unwrap();

        assert_eq!(
            serde_json::to_string(&changes).unwrap(),
            r#"{"kind":"notRepo"}"#
        );
    }

    #[test]
    fn a_list_or_ready_for_a_repo_the_folder_no_longer_pushes_to_is_refused() {
        use crate::panel::git::tests::{git, sh};
        let dir = TestDir::new();
        let repo = dir.path().join("app");
        std::fs::create_dir_all(&repo).unwrap();
        sh(&repo, &["init", "-q"]);
        sh(
            &repo,
            &["remote", "add", "origin", "https://github.com/team/a.git"],
        );
        sh(
            &repo,
            &["remote", "add", "other", "https://github.com/team/b.git"],
        );

        assert_eq!(still_shown(&git(), &repo, "team/a").unwrap(), "team/a");
        sh(&repo, &["config", "remote.pushDefault", "other"]);
        assert!(matches!(
            still_shown(&git(), &repo, "team/a"),
            Err(PanelError::RepoChanged)
        ));
        assert_eq!(still_shown(&git(), &repo, "team/b").unwrap(), "team/b");
    }

    #[test]
    fn a_missing_or_relative_folder_is_refused() {
        let dir = TestDir::new();

        assert!(matches!(
            block_on(panel_changes(dir.path().join("gone"))),
            Err(PanelError::NoFolder)
        ));
        assert!(matches!(
            block_on(panel_open_folder(PathBuf::from("relative"))),
            Err(PanelError::NoFolder)
        ));
    }

    #[test]
    fn worktrees_are_read_only_for_the_tabs_folders_and_the_repos_its_chat_wrote_into() {
        let tab = SavedTab {
            id: 3,
            project_id: 1,
            parent_id: None,
            title: "coder".into(),
            program: "claude".into(),
            cwd: Some(r"C:\code\app".into()),
            account: None,
            dirs: vec![r"C:\code\plans".into()],
            handoff: None,
        };
        let written = || vec![PathBuf::from("C:/code/app-worktree")];

        assert!(is_tabs(Some(&tab), written, Path::new(r"C:\code\app")));
        assert!(is_tabs(Some(&tab), written, Path::new(r"C:\code\plans")));
        assert!(is_tabs(None, written, Path::new("C:/code/app-worktree")));
        assert!(!is_tabs(Some(&tab), written, Path::new(r"C:\code\other")));
        assert!(!is_tabs(None, Vec::new, Path::new(r"C:\code\app")));
    }

    #[test]
    fn the_default_account_reads_the_settings_file_in_the_home_folder() {
        let dir = TestDir::new();
        let home = dir.path().to_path_buf();
        let accounts = Accounts::new(&home.join("app"), home.clone());
        let profiles = accounts.add("work", home.join(".claude-work")).unwrap();
        let work = profiles.accounts[0].id;
        accounts.add("main", home.join(".claude")).unwrap();
        let main = accounts.load().unwrap().accounts[1].id;

        assert_eq!(
            account_config(&accounts, Some(work)).unwrap(),
            home.join(".claude-work").join(".claude.json")
        );
        assert_eq!(
            account_config(&accounts, Some(main)).unwrap(),
            home.join(".claude.json")
        );
        assert_eq!(
            account_config(&accounts, None).unwrap(),
            home.join(".claude.json")
        );
    }
}
