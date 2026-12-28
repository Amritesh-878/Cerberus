//! Which services a tab's chat may see, by where they run.

use std::fs;
use std::path::{Path, PathBuf};

use crate::accounts::plain;

/// A tab's folders as they are saved; `None` for its own is the home folder.
#[derive(Debug, Clone, Default)]
pub struct TabFolders {
    pub own: Option<PathBuf>,
    /// Its project's folder, and the folders added to the tab.
    pub others: Vec<PathBuf>,
}

/// The same, found on disk, so links, `..` and letter case make no difference.
pub struct Reach {
    home: PathBuf,
    own: Option<PathBuf>,
    others: Vec<PathBuf>,
}

/// A service's folder as a chat was let into it: as it is saved, and where that led at that moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub saved: Option<PathBuf>,
    pub real: PathBuf,
}

/// The folder on disk; `None` when it isn't there, and a relative path is nobody's.
pub fn real(folder: &Path) -> Option<PathBuf> {
    folder
        .is_absolute()
        .then(|| fs::canonicalize(folder).ok())?
        .map(plain)
}

impl Reach {
    pub fn new(tab: &TabFolders, home: &Path) -> Self {
        Self {
            own: real(tab.own.as_deref().unwrap_or(home)),
            others: tab.others.iter().filter_map(|f| real(f)).collect(),
            home: real(home).unwrap_or_else(|| home.to_path_buf()),
        }
    }

    pub fn own(&self) -> Option<&Path> {
        self.own.as_deref()
    }

    pub fn is_home(&self, real: &Path) -> bool {
        same(real, &self.home)
    }

    /// Whether a service that runs in `folder` is this tab's to see; `None` is the home folder.
    #[cfg(test)]
    pub fn sees(&self, folder: Option<&Path>) -> bool {
        real(folder.unwrap_or(&self.home)).is_some_and(|folder| self.holds(&folder))
    }

    /// The same for a folder already found on disk.
    pub fn holds(&self, folder: &Path) -> bool {
        // Most programs start in the home folder, so a service there belongs to no project.
        let others = if self.is_home(folder) {
            &[]
        } else {
            self.others.as_slice()
        };
        self.own
            .iter()
            .chain(others)
            .any(|root| self.reaches(root, folder))
    }

    /// Below a drive's root, the home folder or one above it lies every project, so only that very folder counts.
    fn reaches(&self, root: &Path, folder: &Path) -> bool {
        if root.parent().is_none() || inside(&self.home, root) {
            same(folder, root)
        } else {
            inside(folder, root)
        }
    }
}

fn inside(folder: &Path, root: &Path) -> bool {
    folder.ancestors().any(|above| same(above, root))
}

#[cfg(windows)]
fn same(a: &Path, b: &Path) -> bool {
    a == b
}

/// By identity too, since a Mac's disk may ignore case and keep both spellings.
#[cfg(unix)]
fn same(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let id = |p: &Path| fs::metadata(p).ok().map(|m| (m.dev(), m.ino()));
    a == b || id(a).is_some_and(|a| id(b) == Some(a))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::testdir::TestDir;

    struct Disk(TestDir);

    impl Disk {
        fn new() -> Self {
            let dir = TestDir::new();
            for folder in ["home/web/app", "home/web2", "home/api", "work/tool"] {
                fs::create_dir_all(dir.path().join(folder)).unwrap();
            }
            Self(dir)
        }

        fn at(&self, folder: &str) -> PathBuf {
            self.0.path().join(folder)
        }

        fn reach(&self, own: Option<&str>, others: &[&str]) -> Reach {
            let tab = TabFolders {
                own: own.map(|f| self.at(f)),
                others: others.iter().map(|f| self.at(f)).collect(),
            };
            Reach::new(&tab, &self.at("home"))
        }

        fn seen(&self, reach: &Reach) -> Vec<&'static str> {
            [
                "home/web/app",
                "home/web",
                "home/web2",
                "home/api",
                "home",
                "work",
                "work/tool",
            ]
            .into_iter()
            .filter(|f| reach.sees(Some(&self.at(f))))
            .collect()
        }
    }

    #[test]
    fn a_tab_sees_its_own_its_projects_and_its_added_folders_and_what_is_inside() {
        let disk = Disk::new();

        assert_eq!(
            disk.seen(&disk.reach(Some("home/web"), &[])),
            ["home/web/app", "home/web"]
        );
        assert_eq!(
            disk.seen(&disk.reach(Some("home/web/app"), &["home/web", "work"])),
            ["home/web/app", "home/web", "work", "work/tool"]
        );
    }

    #[test]
    fn from_the_home_folder_or_above_only_that_very_folder_counts() {
        let disk = Disk::new();

        assert_eq!(disk.seen(&disk.reach(None, &[])), ["home"]);
        assert_eq!(disk.seen(&disk.reach(Some("home"), &[])), ["home"]);
        assert!(disk.reach(None, &[]).sees(None));
        assert!(disk.seen(&disk.reach(Some(""), &[])).is_empty());
        let root = disk.at("home").ancestors().last().unwrap().to_path_buf();
        let tab = TabFolders {
            own: Some(root),
            others: vec![],
        };
        assert!(disk.seen(&Reach::new(&tab, &disk.at("home"))).is_empty());
    }

    #[test]
    fn a_service_in_the_home_folder_is_not_reached_through_a_project() {
        let disk = Disk::new();
        let reach = disk.reach(Some("home/web"), &["home"]);

        assert!(!reach.sees(None));
        assert_eq!(disk.seen(&reach), ["home/web/app", "home/web"]);
    }

    #[test]
    fn dots_are_resolved_and_a_folder_that_is_gone_is_nobodys() {
        let disk = Disk::new();
        let reach = disk.reach(Some("home/api/../web"), &[]);

        assert!(reach.sees(Some(&disk.at("home/api/../web/app"))));
        assert!(!reach.sees(Some(&disk.at("home/web/../api"))));
        assert!(!reach.sees(Some(&disk.at("home/web/gone"))));
        assert!(!reach.sees(Some(Path::new("app"))));
    }

    #[cfg(windows)]
    #[test]
    fn case_makes_no_difference_on_windows() {
        let disk = Disk::new();
        let typed = PathBuf::from(disk.at("home/web").to_string_lossy().to_uppercase());
        let tab = TabFolders {
            own: Some(typed),
            others: vec![],
        };
        let reach = Reach::new(&tab, &disk.at("home"));

        assert!(reach.sees(Some(&disk.at("home/web/app"))));
        assert!(!reach.sees(Some(&disk.at("home/web2"))));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_counts_where_it_leads() {
        let disk = Disk::new();
        std::os::unix::fs::symlink(disk.at("home/api"), disk.at("home/web/link")).unwrap();
        std::os::unix::fs::symlink(disk.at("home/web"), disk.at("short")).unwrap();

        assert!(
            !disk
                .reach(Some("home/web"), &[])
                .sees(Some(&disk.at("home/web/link")))
        );
        assert!(
            disk.reach(Some("short"), &[])
                .sees(Some(&disk.at("home/web/app")))
        );
    }

    /// A junction, which needs no rights a link would.
    #[cfg(windows)]
    #[test]
    fn a_link_counts_where_it_leads() {
        let disk = Disk::new();
        let link = |at: &str, to: &str| {
            let made = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .arg(disk.at(at).to_string_lossy().replace('/', "\\"))
                .arg(disk.at(to).to_string_lossy().replace('/', "\\"))
                .output()
                .unwrap();
            assert!(made.status.success());
        };
        link("home/web/link", "home/api");
        link("short", "home/web");

        assert!(
            !disk
                .reach(Some("home/web"), &[])
                .sees(Some(&disk.at("home/web/link")))
        );
        assert!(
            disk.reach(Some("short"), &[])
                .sees(Some(&disk.at("home/web/app")))
        );
    }
}
