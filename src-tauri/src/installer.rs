//! Runs the installer's own PATH scripts, as written in `windows/hooks.nsh`, on a throwaway registry key.

use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::run::CREATE_NO_WINDOW;

const HOOKS: &str = include_str!("../windows/hooks.nsh");
/// The key the scripts name; no test may reach it.
const REAL: &str = r"HKCU:\Environment";
const FOLDER: &str = r"C:\Apps\Cerberus";

/// A key of this test alone, removed after.
struct Key(String);

impl Key {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let key = Self(format!(
            r"HKCU:\Software\CerberusInstallerTest-{}-{next}",
            std::process::id()
        ));
        key.powershell(&format!("New-Item '{}' | Out-Null", key.0));
        key
    }

    fn powershell(&self, script: &str) -> (bool, String) {
        use std::os::windows::process::CommandExt;
        assert!(!script.contains(REAL), "a test must not reach the real key");
        let out = Command::new("powershell.exe")
            .creation_flags(CREATE_NO_WINDOW)
            // Raw and in quotes, as the installer's own command line has it.
            .raw_arg(format!(
                "-NoProfile -NonInteractive -ExecutionPolicy Bypass -Command \"{script}\""
            ))
            .env("CERBERUS_DIR", FOLDER)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        (out.status.success(), text)
    }

    fn set_path(&self, path: &str) {
        let (ok, _) = self.powershell(&format!(
            "New-ItemProperty '{}' -Name Path -Value '{path}' -PropertyType ExpandString | Out-Null",
            self.0
        ));
        assert!(ok);
    }

    /// Its kind and its text with every variable as written, or "none".
    fn path(&self) -> String {
        self.powershell(&format!(
            "$k = Get-Item '{}'; if ($k.Property -contains 'Path') {{ [string]$k.GetValueKind('Path') + ' ' + $k.GetValue('Path', '', 'DoNotExpandEnvironmentNames') }} else {{ 'none' }}",
            self.0
        ))
        .1
    }

    /// Runs one of the installer's scripts on this key; `first` goes in front of it.
    fn run(&self, script: &str, first: &str) -> bool {
        let ours = script.replace(REAL, &self.0);
        assert_eq!(
            ours.matches(&self.0).count(),
            2,
            "it reads one and writes one"
        );
        self.powershell(&format!("{first}{ours}")).0
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        self.powershell(&format!("Remove-Item '{}' -Recurse", self.0));
    }
}

/// The scripts for installing and for uninstalling, as PowerShell gets them.
fn scripts() -> [String; 2] {
    let found: Vec<String> = HOOKS
        .lines()
        .filter_map(|line| {
            line.trim()
                .strip_prefix("nsExec::ExecToLog `powershell.exe ")
        })
        .map(|line| {
            let script = line.split_once("-Command \"").unwrap().1;
            script.strip_suffix("\"`").unwrap().replace("$$", "$")
        })
        .collect();
    found.try_into().unwrap()
}

#[test]
fn the_folder_goes_on_the_path_once_and_off_it_again() {
    let [install, uninstall] = scripts();
    let key = Key::new();
    key.set_path(r"%USERPROFILE%\bin;C:\Tools");

    assert!(key.run(&install, ""));
    assert!(key.run(&install, ""), "as an update does");
    assert_eq!(
        key.path(),
        format!(r"ExpandString %USERPROFILE%\bin;C:\Tools;{FOLDER}")
    );
    assert!(key.run(&uninstall, ""));
    assert_eq!(key.path(), r"ExpandString %USERPROFILE%\bin;C:\Tools");
}

#[test]
fn an_empty_or_missing_path_still_gets_the_folder() {
    let [install, uninstall] = scripts();
    for empty in [true, false] {
        let key = Key::new();
        if empty {
            key.set_path("");
        }
        assert!(key.run(&install, ""));
        assert_eq!(key.path(), format!("ExpandString {FOLDER}"));
        assert!(key.run(&uninstall, ""));
        assert_eq!(key.path(), "ExpandString");
    }
}

#[test]
fn a_path_that_cant_be_read_is_left_as_it_is() {
    // Windows sets this mode by policy on managed computers; it forbids the call that reads the value.
    const RESTRICTED: &str =
        "$ExecutionContext.SessionState.LanguageMode = 'ConstrainedLanguage'; ";
    let key = Key::new();
    key.set_path(r"%USERPROFILE%\bin;C:\Tools");

    for script in scripts() {
        assert!(!key.run(&script, RESTRICTED), "it stops at the failed read");
        assert_eq!(key.path(), r"ExpandString %USERPROFILE%\bin;C:\Tools");
    }
}
