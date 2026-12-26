//! A restart on a Mac that keeps one Dock icon: Tauri's own opens the new copy while the old one still runs, and the Dock gives it a second.

use std::ffi::OsStr;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// How many times the old process is looked for, 0.1 s apart, before the new copy starts beside it.
#[cfg(target_os = "macos")]
const LOOKS: u32 = 100;

// Every value comes in as an argument, so no path is ever read as shell code.
const WAIT_THEN_OPEN: &str = r#"
old=$1 looks=$2 open=$3 bundle=$4 binary=$5
shift 5
ended=yes
while kill -0 "$old" 2>/dev/null; do
  if [ "$looks" -le 0 ]; then ended=no; break; fi
  looks=$((looks - 1))
  sleep 0.1
done
# Without -n a process that hangs would only be brought to the front.
if [ "$ended" = yes ] && "$open" "$bundle" --args "$@"; then exit 0; fi
if "$open" -n "$bundle" --args "$@"; then exit 0; fi
exec "$binary" "$@"
"#;

/// The app as Finder sees it, and the program inside it.
#[derive(Debug, PartialEq, Eq)]
struct Installed {
    bundle: PathBuf,
    binary: PathBuf,
}

impl Installed {
    /// `None` for a program outside an `.app`, such as a dev build, which has no Dock icon of its own to keep.
    fn of(binary: &Path) -> Option<Self> {
        let folder = binary.parent().filter(|f| f.ends_with("Contents/MacOS"))?;
        let bundle = folder.ancestors().nth(2)?;
        bundle.extension().filter(|e| *e == "app")?;
        Some(Self {
            bundle: bundle.to_owned(),
            binary: binary.to_owned(),
        })
    }

    /// Starts a shell that outlives this process and opens the app once `old` has ended.
    fn open_after(
        &self,
        old: u32,
        looks: u32,
        open: &Path,
        args: &[impl AsRef<OsStr>],
    ) -> io::Result<Child> {
        Command::new("/bin/sh")
            .args(["-c", WAIT_THEN_OPEN, "cerberus-relaunch"])
            .args([old.to_string(), looks.to_string()])
            .args([open, &self.bundle, &self.binary])
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // macOS ends what is left of an app's process group when the app exits.
            .process_group(0)
            .spawn()
    }
}

/// Ends this process with the new copy to follow; it returns only when that can't be set up, and Tauri's restart then runs.
#[cfg(target_os = "macos")]
pub fn exit_then_open(app: &tauri::AppHandle) {
    use tauri::Manager;

    let env = app.env();
    let installed = match tauri::process::current_binary(&env) {
        Ok(binary) => Installed::of(&binary),
        Err(e) => {
            eprintln!("the app's own path is unknown, so the restart may add a Dock icon: {e}");
            None
        }
    };
    let Some(installed) = installed else {
        return;
    };
    let args = env.args_os.get(1..).unwrap_or_default();
    match installed.open_after(std::process::id(), LOOKS, Path::new("/usr/bin/open"), args) {
        Ok(_) => {
            app.cleanup_before_exit();
            std::process::exit(0);
        }
        Err(e) => eprintln!("the restart may add a Dock icon: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::accounts::testdir::TestDir;

    /// More looks than any test needs before its old process has ended.
    const PLENTY: u32 = 600;

    /// Written by a shell, so no other test's child can hold the file open for writing as it runs.
    fn script(path: &Path, body: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let made = Command::new("/bin/sh")
            .args([
                "-c",
                r#"printf '#!/bin/sh\n%s\n' "$2" > "$1" && chmod +x "$1""#,
                "sh",
            ])
            .arg(path)
            .arg(body)
            .status()
            .unwrap();
        assert!(made.success());
    }

    struct World {
        dir: TestDir,
        old: Child,
        installed: Installed,
    }

    impl World {
        /// `refuses` is a shell test on the opener's arguments: where it holds, the opener fails.
        fn new(refuses: &str) -> Self {
            let dir = TestDir::new();
            let old = Command::new("sleep").arg("120").spawn().unwrap();
            let log = dir.path().join("log");
            let note = |who: &str| {
                format!(
                    "kill -0 {} 2>/dev/null && old=running || old=ended\n\
                     {{ printf '%s' \"{who} $old\"; printf '|%s' \"$@\"; echo; }} >> '{}'",
                    old.id(),
                    log.display()
                )
            };
            script(
                &dir.path().join("open"),
                &format!("{}\nif {refuses}; then exit 1; fi", note("open")),
            );
            let binary = dir
                .path()
                .join("My $(exit) \"Apps\"/Cerberus.app/Contents/MacOS/cerberus");
            script(&binary, &note("binary"));
            let installed = Installed::of(&binary).unwrap();
            Self {
                dir,
                old,
                installed,
            }
        }

        fn restart(&self, looks: u32) -> Child {
            self.installed
                .open_after(
                    self.old.id(),
                    looks,
                    &self.dir.path().join("open"),
                    &["open", "a folder; exit"],
                )
                .unwrap()
        }

        fn end_old(&mut self) {
            self.old.kill().unwrap();
            self.old.wait().unwrap();
        }

        fn log(&self) -> Vec<String> {
            std::fs::read_to_string(self.dir.path().join("log"))
                .unwrap_or_default()
                .lines()
                .map(|l| l.replace(&self.installed.bundle.display().to_string(), "APP"))
                .collect()
        }
    }

    impl Drop for World {
        fn drop(&mut self) {
            let _ = self.old.kill();
            let _ = self.old.wait();
        }
    }

    const PLAIN: &str = "open ended|APP|--args|open|a folder; exit";
    const NEW_COPY: &str = "open ended|-n|APP|--args|open|a folder; exit";

    #[test]
    fn the_new_copy_opens_once_the_old_process_has_ended_and_not_as_a_second_one() {
        let mut world = World::new("false");
        let mut waiter = world.restart(PLENTY);

        std::thread::sleep(Duration::from_millis(500));
        assert!(world.log().is_empty(), "nothing opens beside the old copy");
        assert!(waiter.try_wait().unwrap().is_none());

        world.end_old();
        assert!(waiter.wait().unwrap().success());
        assert_eq!(world.log(), [PLAIN]);
    }

    #[test]
    fn an_old_process_that_never_ends_gets_a_new_copy_beside_it() {
        let world = World::new("false");

        assert!(world.restart(2).wait().unwrap().success());
        assert_eq!(
            world.log(),
            ["open running|-n|APP|--args|open|a folder; exit"]
        );
    }

    #[test]
    fn an_open_that_fails_is_tried_as_a_new_copy() {
        let mut world = World::new("[ \"$1\" != -n ]");
        world.end_old();

        assert!(world.restart(PLENTY).wait().unwrap().success());
        assert_eq!(world.log(), [PLAIN, NEW_COPY]);
    }

    #[test]
    fn the_program_itself_starts_when_nothing_opens() {
        let mut world = World::new("true");
        world.end_old();

        assert!(world.restart(PLENTY).wait().unwrap().success());
        assert_eq!(
            world.log(),
            [PLAIN, NEW_COPY, "binary ended|open|a folder; exit"]
        );
    }

    #[test]
    fn the_waiter_is_not_in_the_apps_process_group() {
        let mut world = World::new("false");
        let mut waiter = world.restart(PLENTY);
        let pid = libc::pid_t::try_from(waiter.id()).unwrap();
        // SAFETY: a plain call on a child that has not been waited for.
        let group = unsafe { libc::getpgid(pid) };

        world.end_old();
        waiter.wait().unwrap();
        assert_eq!(group, pid);
    }

    #[test]
    fn only_a_program_inside_an_app_is_opened_this_way() {
        let found = Installed::of(Path::new(
            "/Applications/Cerberus.app/Contents/MacOS/cerberus",
        ));
        assert_eq!(
            found.map(|i| i.bundle),
            Some(PathBuf::from("/Applications/Cerberus.app"))
        );
        for other in [
            "/code/target/debug/cerberus",
            "/Applications/Cerberus.app/Contents/Resources/cerberus",
            "/code/Contents/MacOS/cerberus",
            "/Contents/MacOS/cerberus",
        ] {
            assert_eq!(Installed::of(Path::new(other)), None, "{other}");
        }
    }
}
