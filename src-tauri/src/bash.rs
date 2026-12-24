//! bash tabs: the user's own startup files as a login bash runs them, then Cerberus's `claude` and `agy` first on PATH.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::suggestions::Setup;

const FILE: &str = "start.bash";
/// The user's own `ENV`, which this start borrows and the script gives back.
const USER_ENV: &str = "CERBERUS_USER_ENV";

/// In POSIX mode bash runs the file `ENV` names in place of every startup file, and it stays a login shell.
const SCRIPT: &str = r#"# Written by Cerberus for its bash tabs: runs your own startup files as a login bash does.
builtin unset ENV
if [[ -n ${CERBERUS_USER_ENV+x} ]]; then
  builtin export ENV="$CERBERUS_USER_ENV"
  builtin unset CERBERUS_USER_ENV
fi
builtin set +o posix
builtin shopt -u inherit_errexit 2>/dev/null
if [[ ${HISTFILE-} == ~/.sh_history ]]; then
  HISTFILE=~/.bash_history
fi
if [[ -r /etc/profile ]]; then
  builtin source /etc/profile
fi
if [[ -r ~/.bash_profile ]]; then
  builtin source ~/.bash_profile
elif [[ -r ~/.bash_login ]]; then
  builtin source ~/.bash_login
elif [[ -r ~/.profile ]]; then
  builtin source ~/.profile
fi
# After your files, which may put another `claude` or `agy` first.
if [[ -n ${CERBERUS_BIN-} ]]; then
  if [[ $OSTYPE == msys* || $OSTYPE == cygwin* ]]; then
    PATH="$(cygpath -u "$CERBERUS_BIN"):$PATH"
  else
    PATH="$CERBERUS_BIN:$PATH"
  fi
fi
"#;

/// What a bash tab starts with instead; `None` starts it as asked, for another program or one that runs a script.
pub fn for_tab(
    app_data_dir: &Path,
    program: &str,
    args: &[String],
    own_var: impl Fn(&str) -> Option<OsString>,
    mut inherited: impl Iterator<Item = OsString>,
) -> Option<Setup> {
    if !is_bash(program) || is_apples(program) || !is_plain_login(args) {
        return None;
    }
    // Options asked for through these would be lost when the script leaves POSIX mode.
    if ["POSIXLY_CORRECT", "BASHOPTS", "SHELLOPTS"]
        .iter()
        .any(|name| own_var(name).is_some())
        || inherited.any(|name| posix_refuses(&name.to_string_lossy()))
    {
        return None;
    }
    // The tab still opens, only with its own PATH order.
    let file = write_script(app_data_dir)
        .inspect_err(|e| eprintln!("could not set up bash tabs: {e}"))
        .ok()?;
    let mut all = vec!["--posix".to_owned()];
    all.extend_from_slice(args);
    let mut env = vec![("ENV", file.into_os_string())];
    env.extend(own_var("ENV").map(|own| (USER_ENV, own)));
    Some(Setup { args: all, env })
}

/// An exported function, such as `foo-bar`, that bash takes in only outside POSIX mode.
fn posix_refuses(variable: &str) -> bool {
    let Some(name) = variable.strip_prefix("BASH_FUNC_") else {
        return false;
    };
    let name = name.trim_end_matches("%%");
    name.starts_with(|c: char| c.is_ascii_digit())
        || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_bash(program: &str) -> bool {
    Path::new(program)
        .file_stem()
        .is_some_and(|stem| stem.eq_ignore_ascii_case("bash"))
}

/// macOS's own bash 3.2 is built to ignore `ENV`, so in POSIX mode it would run none of the user's files.
fn is_apples(program: &str) -> bool {
    cfg!(target_os = "macos")
        && fs::canonicalize(program).is_ok_and(|real| real == Path::new("/bin/bash"))
}

fn is_plain_login(args: &[String]) -> bool {
    let login = |a: &String| a == "-l" || a == "--login";
    args.iter().any(login) && args.iter().all(|a| login(a) || a == "-i")
}

fn write_script(app_data_dir: &Path) -> io::Result<PathBuf> {
    let file = app_data_dir.join("shell").join("bash").join(FILE);
    crate::live::settings::write_whole(&file, SCRIPT.as_bytes())?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::testdir::TestDir;

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|&a| a.to_owned()).collect()
    }

    #[test]
    fn only_a_plain_login_bash_gets_the_script_and_an_env_of_its_own_is_passed_on() {
        let data = TestDir::new();
        let with = |name: &'static str, program: &str, args: &[&str], own: Option<&str>| {
            for_tab(
                data.path(),
                program,
                &strings(args),
                |asked| own.filter(|_| asked == name).map(OsString::from),
                std::iter::empty(),
            )
        };
        let of = |program: &str, args: &[&str], own: Option<&str>| with("ENV", program, args, own);
        let file = data.path().join("shell").join("bash").join(FILE);

        let setup = of("bash", &["-l"], None).unwrap();
        assert_eq!(setup.args, ["--posix", "-l"]);
        assert_eq!(setup.env, [("ENV", file.clone().into_os_string())]);
        assert_eq!(fs::read_to_string(&file).unwrap(), SCRIPT);
        let git = of("bash.exe", &["--login", "-i"], Some("mine")).unwrap();
        assert_eq!(git.args, ["--posix", "--login", "-i"]);
        assert_eq!(git.env[1], (USER_ENV, OsString::from("mine")));

        for options in ["POSIXLY_CORRECT", "BASHOPTS", "SHELLOPTS"] {
            assert_eq!(with(options, "bash", &["-l"], Some("x")), None, "{options}");
        }
        let inherits = |name: &str| {
            let names = [OsString::from("PATH"), OsString::from(name)];
            for_tab(
                data.path(),
                "bash",
                &strings(&["-l"]),
                |_| None,
                names.into_iter(),
            )
        };
        assert_eq!(inherits("BASH_FUNC_foo-bar%%"), None);
        assert!(inherits("BASH_FUNC_foo_bar%%").is_some());
        assert_eq!(of("bash", &["-l", "build.sh"], None), None);
        assert_eq!(of("bash", &["-c", "ls"], None), None);
        assert_eq!(of("bash", &[], None), None);
        assert_eq!(of("/bin/zsh", &["-l"], None), None);
        assert_eq!(of("/bin/sh", &["-l"], None), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macoss_own_bash_starts_as_before() {
        let data = TestDir::new();

        let setup = for_tab(
            data.path(),
            "/bin/bash",
            &strings(&["-l"]),
            |_| None,
            std::iter::empty(),
        );

        assert_eq!(setup, None);
    }

    /// Runs a real login, interactive bash and gives back what `report` prints in it, apart from what a system prints at login.
    #[cfg(target_os = "linux")]
    fn say(home: &Path, setup: Option<&Setup>, bin: &Path, report: &str) -> String {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let plain = strings(&["-l"]);
        let mut child = Command::new("bash")
            .args(setup.map_or(&plain, |s| &s.args))
            .arg("-i")
            .env_clear()
            .env("HOME", home)
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env("TERM", "xterm-256color")
            .env("CERBERUS_BIN", bin)
            .envs(setup.map(|s| s.env.clone()).unwrap_or_default())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        writeln!(input, "{{ {report}; }} > ~/said; exit").unwrap();
        drop(input);
        assert!(child.wait().unwrap().success());
        fs::read_to_string(home.join("said")).unwrap()
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_real_bash_runs_your_files_as_before_then_has_the_wrapper_first() {
        use std::os::unix::fs::PermissionsExt;
        let root = TestDir::new();
        let home = root.path().join("home");
        // A space, as in a folder a user may have named.
        let bin = root.path().join("app data").join("bin");
        let own = home.join(".local").join("bin");
        for dir in [&bin, &own] {
            fs::create_dir_all(dir).unwrap();
            let agy = dir.join("agy");
            fs::write(&agy, "#!/bin/sh\n").unwrap();
            fs::set_permissions(&agy, fs::Permissions::from_mode(0o755)).unwrap();
        }
        fs::write(
            home.join(".profile"),
            ". ~/.bashrc\nPATH=\"$HOME/.local/bin:$PATH\"\nshopt -q login_shell && USER_LOGIN=1\n",
        )
        .unwrap();
        fs::write(home.join(".bashrc"), "USER_RC=1\nalias ll='ls -l'\n").unwrap();
        fs::write(home.join(".bash_logout"), "echo goodbye >> ~/said\n").unwrap();
        let setup = for_tab(
            root.path(),
            "bash",
            &strings(&["-l"]),
            |_| None,
            std::iter::empty(),
        )
        .unwrap();

        let which = "command -v agy";
        let before = say(&home, None, &bin, which);
        assert!(before.starts_with(own.to_str().unwrap()), "{before}");
        let after = say(&home, Some(&setup), &bin, which);
        assert!(after.starts_with(bin.to_str().unwrap()), "{after}");

        let state = "shopt; set -o; alias; declare -F; \
            echo \"$USER_RC $USER_LOGIN $HISTFILE $- ${ENV-none} ${POSIXLY_CORRECT-none}\"";
        let plain = say(&home, None, &bin, state);
        assert!(
            plain.contains("goodbye") && plain.contains("1 1 "),
            "{plain}"
        );
        assert_eq!(say(&home, Some(&setup), &bin, state), plain);
    }
}
