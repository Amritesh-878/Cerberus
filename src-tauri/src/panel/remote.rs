use std::path::Path;

use serde::Serialize;

use crate::panel::git::Git;

const DEFAULT_REMOTE: &str = "origin";

/// Where a repo's pull requests come from, as the Changes card shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Pulls {
    /// `repo` is `owner/name`; `label` is what each PR row shows before its number.
    #[serde(rename = "github")]
    GitHub {
        repo: String,
        label: String,
    },
    /// The remote the branch pushes to is not in the repo.
    NoRemote {
        remote: String,
    },
    NotGitHub {
        remote: String,
    },
    /// The branch only tracks `remote`, which is not origin, so its PRs could be another repo's.
    Tracks {
        remote: String,
        /// `owner/name` when the remote is on GitHub.
        repo: Option<String>,
    },
}

/// Where the push remote came from: set for pushing, the branch's upstream, or origin by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Chosen {
    ForPush,
    Upstream,
    Default,
}

/// The remote `branch` pushes to, in git's order: `branch.<name>.pushRemote`, `remote.pushDefault`, its upstream, origin.
fn push_remote(settings: &str, branch: Option<&str>) -> (String, Chosen) {
    let mut push = None;
    let mut upstream = None;
    let mut push_default = None;
    for entry in settings.split('\0').filter(|e| !e.is_empty()) {
        // A key set with no value lists no line break; it still replaces an earlier value.
        let (key, value) = entry.split_once('\n').unwrap_or((entry, ""));
        // Git keeps the last of repeated settings, so the last one listed wins here too.
        if key == "remote.pushdefault" {
            push_default = Some(value);
            continue;
        }
        let Some(name) = branch else { continue };
        // Git lowercases the last part of a key, never the branch name in the middle.
        match key.strip_prefix("branch.").and_then(|k| k.rsplit_once('.')) {
            Some((b, "pushremote")) if b == name => push = Some(value),
            Some((b, "remote")) if b == name => upstream = Some(value),
            _ => {}
        }
    }
    // Only once the last value is known: `.` is a local upstream, not a remote.
    fn remote(value: Option<&str>) -> Option<&str> {
        value.filter(|v| !v.is_empty() && *v != ".")
    }
    let (name, chosen) = if let Some(r) = remote(push).or(remote(push_default)) {
        (r, Chosen::ForPush)
    } else if let Some(r) = remote(upstream) {
        (r, Chosen::Upstream)
    } else {
        (DEFAULT_REMOTE, Chosen::Default)
    };
    (name.to_owned(), chosen)
}

/// `owner/name` of a github.com remote in https, ssh or scp form, with or without `.git`; `None` for any other host.
pub fn github_repo(url: &str) -> Option<String> {
    let url = url.trim();
    let (authority, path) = match url.split_once("://") {
        Some((scheme, rest)) => {
            let scheme = scheme.to_ascii_lowercase();
            if !matches!(
                scheme.as_str(),
                "https" | "http" | "ssh" | "git" | "git+ssh"
            ) {
                return None;
            }
            rest.split_once('/')?
        }
        // The scp form, `[user@]host:owner/name`.
        None => url.split_once(':')?,
    };
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = host.split_once(':').map_or(host, |(host, _port)| host);
    if !matches!(
        host.to_ascii_lowercase().as_str(),
        "github.com" | "www.github.com" | "ssh.github.com"
    ) {
        return None;
    }
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, name) = path.split_once('/')?;
    // Only GitHub's own name characters, so the name is safe to type into any shell unquoted.
    let owner_ok =
        !owner.is_empty() && owner.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    let name_ok = !name.is_empty()
        && name != "."
        && name != ".."
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    (owner_ok && name_ok).then(|| format!("{owner}/{name}"))
}

// The folder's name when it is the repo's, so a PR from any other repo shows where it is from.
fn label(repo: &str, folder_name: &str) -> String {
    match repo.split_once('/') {
        Some((_, name)) if name.eq_ignore_ascii_case(folder_name) => folder_name.to_owned(),
        _ => repo.to_owned(),
    }
}

/// Where the PRs of the repo holding `folder` come from; `folder_name` is its top folder's name.
pub fn pulls(git: &Git, folder: &Path, branch: Option<&str>, folder_name: &str) -> Pulls {
    let (remote, chosen) = push_remote(&git.push_settings(folder), branch);
    let Some(url) = git.remote_url(folder, &remote) else {
        return Pulls::NoRemote { remote };
    };
    // A scaffold's `template` remote is tracked, never pushed to on purpose: its PRs are not this repo's.
    if chosen == Chosen::Upstream && remote != DEFAULT_REMOTE {
        return Pulls::Tracks {
            repo: github_repo(&url),
            remote,
        };
    }
    match github_repo(&url) {
        Some(repo) => Pulls::GitHub {
            label: label(&repo, folder_name),
            repo,
        },
        None => Pulls::NotGitHub { remote },
    }
}

/// The GitHub repo `gh` is asked about for the folder, or `None` when there is none to ask.
pub fn github(git: &Git, folder: &Path, branch: Option<&str>) -> Option<String> {
    match pulls(git, folder, branch, "") {
        Pulls::GitHub { repo, .. } => Some(repo),
        Pulls::NoRemote { .. } | Pulls::NotGitHub { .. } | Pulls::Tracks { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::accounts::testdir::TestDir;
    use crate::panel::git::tests::{git, sh};

    fn repo_with(dir: &TestDir, remotes: &[(&str, &str)]) -> std::path::PathBuf {
        let repo = dir.path().join("AI-Interview");
        fs::create_dir_all(&repo).unwrap();
        sh(&repo, &["init", "-q"]);
        fs::write(repo.join("a.txt"), "a\n").unwrap();
        sh(&repo, &["add", "a.txt"]);
        sh(&repo, &["commit", "-q", "-m", "first"]);
        for (name, url) in remotes {
            sh(&repo, &["remote", "add", name, url]);
        }
        repo
    }

    fn pulls_of(repo: &Path) -> Pulls {
        let head = git().head(repo).unwrap();
        pulls(&git(), repo, head.branch.as_deref(), "AI-Interview")
    }

    #[test]
    fn https_ssh_and_scp_urls_name_their_repo_with_or_without_git() {
        for url in [
            "https://github.com/owner/name.git",
            "https://github.com/owner/name",
            "https://github.com/owner/name/",
            "http://www.github.com/owner/name.git",
            "https://user:FAKE-token@github.com/owner/name.git",
            "git@github.com:owner/name.git",
            "git@github.com:owner/name",
            "ssh://git@github.com/owner/name.git",
            "ssh://git@ssh.github.com:443/owner/name",
            "git://github.com/owner/name.git",
            "  https://GitHub.com/owner/name.git\n",
        ] {
            assert_eq!(github_repo(url).as_deref(), Some("owner/name"), "{url}");
        }
        assert_eq!(
            github_repo("https://github.com/my-org/my_repo.v2.git").as_deref(),
            Some("my-org/my_repo.v2")
        );
    }

    #[test]
    fn other_hosts_local_paths_and_odd_names_are_not_github() {
        for url in [
            "https://gitlab.com/owner/name.git",
            "git@gitlab.com:owner/name.git",
            "https://github.com.evil.example/owner/name",
            "https://example.com/github.com/owner/name",
            "C:/repos/name",
            "/srv/git/name.git",
            "file:///srv/git/name.git",
            "https://github.com/owner",
            "https://github.com/owner/name/extra",
            "https://github.com/owner/..",
            "https://github.com/ow ner/name",
            "git@github.com:owner/na$me.git",
            "",
        ] {
            assert_eq!(github_repo(url), None, "{url}");
        }
    }

    #[test]
    fn push_settings_come_first_then_the_upstream_then_origin_as_git_pushes() {
        let settings = "branch.feat.x.remote\nupstream\0remote.pushdefault\nfork\0branch.main.remote\norigin\0";
        let pushed = |r: &str| (r.to_owned(), Chosen::ForPush);
        let tracked = |r: &str| (r.to_owned(), Chosen::Upstream);

        assert_eq!(push_remote(settings, Some("feat.x")), pushed("fork"));
        assert_eq!(push_remote(settings, None), pushed("fork"));
        assert_eq!(
            push_remote("branch.feat.x.remote\nupstream\0", Some("feat.x")),
            tracked("upstream")
        );
        assert_eq!(
            push_remote(
                "branch.main.pushremote\nmine\0remote.pushdefault\nfork\0",
                Some("main")
            ),
            pushed("mine")
        );
        // Another branch's push setting is not this one's.
        assert_eq!(
            push_remote("branch.dev.pushremote\nmine\0", Some("main")),
            ("origin".to_owned(), Chosen::Default)
        );
        assert_eq!(
            push_remote("", Some("main")),
            ("origin".to_owned(), Chosen::Default)
        );
        // A local upstream or an empty value is no remote.
        assert_eq!(
            push_remote("branch.main.remote\n.\0", Some("main")),
            ("origin".to_owned(), Chosen::Default)
        );
        assert_eq!(
            push_remote("branch.main.remote\0", Some("main")),
            ("origin".to_owned(), Chosen::Default)
        );
        assert_eq!(
            push_remote("remote.pushdefault\na\0remote.pushdefault\nb\0", None),
            pushed("b")
        );
        // A later local or empty value replaces an earlier remote, so the next fallback applies.
        let replaced =
            "branch.main.pushremote\nmine\0branch.main.remote\nup\0branch.main.pushremote\n.\0";
        assert_eq!(push_remote(replaced, Some("main")), tracked("up"));
        let emptied = "branch.main.remote\nupstream\0branch.main.remote\0";
        assert_eq!(
            push_remote(emptied, Some("main")),
            ("origin".to_owned(), Chosen::Default)
        );
    }

    #[test]
    fn a_repo_with_only_a_template_remote_has_no_prs() {
        let dir = TestDir::new();
        let repo = repo_with(
            &dir,
            &[("template", "https://github.com/example/prompts.git")],
        );

        assert_eq!(
            pulls_of(&repo),
            Pulls::NoRemote {
                remote: "origin".to_owned()
            }
        );
        assert_eq!(github(&git(), &repo, Some("main")), None);
    }

    #[test]
    fn origin_wins_over_a_template_remote_and_a_differing_name_labels_the_repo() {
        let dir = TestDir::new();
        let repo = repo_with(
            &dir,
            &[
                ("template", "https://github.com/example/prompts.git"),
                ("origin", "git@github.com:example/ai-interview.git"),
            ],
        );

        assert_eq!(
            pulls_of(&repo),
            Pulls::GitHub {
                repo: "example/ai-interview".to_owned(),
                label: "AI-Interview".to_owned()
            }
        );
        sh(
            &repo,
            &[
                "remote",
                "set-url",
                "origin",
                "https://github.com/example/interview-app",
            ],
        );
        assert_eq!(
            pulls_of(&repo),
            Pulls::GitHub {
                repo: "example/interview-app".to_owned(),
                label: "example/interview-app".to_owned()
            }
        );
    }

    #[test]
    fn a_branch_that_only_tracks_a_template_remote_lists_no_prs_and_says_why() {
        let dir = TestDir::new();
        let repo = repo_with(
            &dir,
            &[("template", "https://github.com/example/prompts.git")],
        );
        sh(&repo, &["config", "branch.main.remote", "template"]);

        assert_eq!(
            pulls_of(&repo),
            Pulls::Tracks {
                remote: "template".to_owned(),
                repo: Some("example/prompts".to_owned())
            }
        );
        assert_eq!(github(&git(), &repo, Some("main")), None);
        // Even with an origin beside it: the branch would still push to template.
        sh(
            &repo,
            &[
                "remote",
                "add",
                "origin",
                "https://github.com/example/AI-Interview.git",
            ],
        );
        assert!(matches!(pulls_of(&repo), Pulls::Tracks { .. }));
        // A remote chosen for pushing is asked, since the user picked it.
        sh(&repo, &["config", "branch.main.pushRemote", "template"]);
        assert_eq!(
            github(&git(), &repo, Some("main")).as_deref(),
            Some("example/prompts")
        );
        // A tracked remote that is gone gets no PRs, not origin's.
        sh(&repo, &["config", "--unset", "branch.main.pushRemote"]);
        sh(&repo, &["remote", "remove", "template"]);
        sh(&repo, &["config", "branch.main.remote", "template"]);
        assert_eq!(
            pulls_of(&repo),
            Pulls::NoRemote {
                remote: "template".to_owned()
            }
        );
    }

    #[test]
    fn a_fork_whose_branch_pushes_to_origin_lists_the_forks_prs() {
        let dir = TestDir::new();
        let repo = repo_with(
            &dir,
            &[
                ("origin", "https://github.com/me/AI-Interview.git"),
                ("upstream", "https://github.com/team/AI-Interview.git"),
            ],
        );
        // Tracking origin, the common fork setup.
        sh(&repo, &["config", "branch.main.remote", "origin"]);
        assert_eq!(
            github(&git(), &repo, Some("main")).as_deref(),
            Some("me/AI-Interview")
        );
        // Tracking upstream but pushing to origin, the triangular setup.
        sh(&repo, &["config", "branch.main.remote", "upstream"]);
        sh(&repo, &["config", "remote.pushDefault", "origin"]);
        assert_eq!(
            github(&git(), &repo, Some("main")).as_deref(),
            Some("me/AI-Interview")
        );
        // Tracking upstream alone: its PRs are the original's, so none are shown.
        sh(&repo, &["config", "--unset", "remote.pushDefault"]);
        assert_eq!(
            pulls_of(&repo),
            Pulls::Tracks {
                remote: "upstream".to_owned(),
                repo: Some("team/AI-Interview".to_owned())
            }
        );
    }

    #[test]
    fn push_default_names_the_remote_when_the_branch_tracks_none() {
        let dir = TestDir::new();
        let repo = repo_with(
            &dir,
            &[
                ("origin", "https://github.com/example/AI-Interview.git"),
                ("mine", "https://github.com/me/AI-Interview.git"),
            ],
        );
        sh(&repo, &["config", "remote.pushDefault", "mine"]);

        assert_eq!(
            github(&git(), &repo, Some("main")).as_deref(),
            Some("me/AI-Interview")
        );
    }

    #[test]
    fn a_remote_off_github_lists_nothing() {
        let dir = TestDir::new();
        let repo = repo_with(
            &dir,
            &[("origin", "git@gitlab.com:example/AI-Interview.git")],
        );

        assert_eq!(
            pulls_of(&repo),
            Pulls::NotGitHub {
                remote: "origin".to_owned()
            }
        );
        assert_eq!(github(&git(), &repo, Some("main")), None);
    }

    #[test]
    fn the_card_reads_the_kind_and_the_fields_it_shows() {
        let shown = serde_json::to_value(Pulls::GitHub {
            repo: "o/n".to_owned(),
            label: "o/n".to_owned(),
        })
        .unwrap();
        assert_eq!(
            shown,
            serde_json::json!({"kind": "github", "repo": "o/n", "label": "o/n"})
        );
        let none = serde_json::to_value(Pulls::NoRemote {
            remote: "origin".to_owned(),
        })
        .unwrap();
        assert_eq!(
            none,
            serde_json::json!({"kind": "noRemote", "remote": "origin"})
        );
        let other = serde_json::to_value(Pulls::NotGitHub {
            remote: "origin".to_owned(),
        })
        .unwrap();
        assert_eq!(
            other,
            serde_json::json!({"kind": "notGitHub", "remote": "origin"})
        );
        let tracks = serde_json::to_value(Pulls::Tracks {
            remote: "template".to_owned(),
            repo: Some("o/n".to_owned()),
        })
        .unwrap();
        assert_eq!(
            tracks,
            serde_json::json!({"kind": "tracks", "remote": "template", "repo": "o/n"})
        );
    }
}
