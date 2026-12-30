pub mod carry;
pub mod hold;
mod limit;
#[cfg(windows)]
pub mod msys;
pub mod procs;
pub mod shell;
mod watch;

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::pty::Exit;

pub use crate::sessions::watch::{TabState, Watched, watch};

// Claude Code shortens a longer slug and appends a hash of the full path.
pub const SLUG_MAX: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Busy,
    Idle,
    /// The turn is over and a background command still runs.
    Shell,
    /// A prompt is open for the user since then, in milliseconds since 1970.
    Waiting {
        since: Option<u64>,
    },
    Unknown,
}

/// The fields Cerberus uses from `<config dir>/sessions/<pid>.json`; every other field is ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionFile {
    pub session_id: Option<String>,
    pub cwd: Option<String>,
    pub status: Status,
    /// When the process started, in milliseconds since 1970.
    pub started_at: Option<u64>,
    /// False for a session no one types into, such as `claude -p`; a file from an older CLI that does not say counts as one.
    pub interactive: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawSessionFile {
    session_id: Option<String>,
    cwd: Option<String>,
    status: Option<String>,
    status_updated_at: Option<f64>,
    waiting_for: Option<String>,
    started_at: Option<f64>,
    kind: Option<String>,
    entrypoint: Option<String>,
}

// A menu the user opened, such as `/model`; any other reason is Claude asking.
const OWN_DIALOG: &str = "dialog open";

fn millis(ms: Option<f64>) -> Option<u64> {
    ms.filter(|ms| ms.is_finite() && *ms >= 0.0)
        .map(|ms| ms as u64)
}

/// `None` for a file that is not a session object; a field that is missing or odd reads as unknown.
pub fn parse_session_file(bytes: &[u8]) -> Option<SessionFile> {
    let raw: RawSessionFile = serde_json::from_slice(bytes).ok()?;
    Some(SessionFile {
        session_id: raw.session_id.filter(|id| is_session_id(id)),
        cwd: raw.cwd,
        status: match raw.status.as_deref() {
            Some("busy") => Status::Busy,
            Some("shell") => Status::Shell,
            Some("idle") => Status::Idle,
            Some("waiting") if raw.waiting_for.as_deref() != Some(OWN_DIALOG) => Status::Waiting {
                since: millis(raw.status_updated_at),
            },
            _ => Status::Unknown,
        },
        started_at: millis(raw.started_at),
        // `claude -p` registers as kind "interactive" with entrypoint "sdk-cli" (2.1.319), so both are read.
        interactive: raw.kind.as_deref().is_none_or(|kind| kind == "interactive")
            && raw
                .entrypoint
                .as_deref()
                .is_none_or(|entry| !entry.starts_with("sdk")),
    })
}

/// A session id goes into a file name and a command line, so only UUID characters pass.
pub fn is_session_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && !id.starts_with('-')
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// A CLI whose chats Cerberus resumes by id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Cli {
    Claude,
    /// Antigravity CLI.
    Agy,
}

impl Cli {
    /// The name saved beside a chat's id, which is also its program id.
    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Agy => "agy",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        [Self::Claude, Self::Agy]
            .into_iter()
            .find(|cli| cli.name() == name)
    }

    /// The CLI a program's file name says it is.
    pub fn of_program(program: &str) -> Option<Self> {
        let stem = Path::new(program).file_stem()?.to_str()?;
        Self::named(&stem.to_ascii_lowercase())
    }
}

/// A chat and the CLI it belongs to, so one CLI's id is never looked for among another's chats.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ChatId {
    pub cli: Cli,
    pub id: String,
}

impl ChatId {
    pub fn new(cli: Cli, id: &str) -> Self {
        Self {
            cli,
            id: id.to_owned(),
        }
    }

    pub fn is(&self, other: &Self) -> bool {
        self.cli == other.cli && self.id.eq_ignore_ascii_case(&other.id)
    }
}

pub fn is_claude(program: &str) -> bool {
    Path::new(program)
        .file_stem()
        .is_some_and(|stem| stem.eq_ignore_ascii_case("claude"))
}

/// Claude Code's folder name for a cwd under `projects/`: every UTF-16 unit that is not an ASCII letter or digit becomes `-`.
pub fn slug(cwd: &str) -> String {
    cwd.chars()
        .flat_map(|c| {
            let kept = c.is_ascii_alphanumeric().then_some(c);
            let dashes = if kept.is_some() { 0 } else { c.len_utf16() };
            kept.into_iter().chain(std::iter::repeat_n('-', dashes))
        })
        .collect()
}

/// Whether `project`, a folder's name under `projects/`, is where Claude Code keeps the chats of `cwd`.
pub fn is_project_of(project: &str, cwd: &str) -> bool {
    // Claude Code slugs the folder in the case it was started with, which a case-blind file system lets differ.
    let project = project.to_ascii_lowercase();
    let slug = slug(cwd).to_ascii_lowercase();
    if slug.len() <= SLUG_MAX {
        project == slug
    } else {
        project.starts_with(&format!("{}-", &slug[..SLUG_MAX]))
    }
}

/// The chat's transcript, or `None` when it is gone and `--resume` would fail.
pub fn transcript(config_dir: &Path, cwd: &str, session_id: &str) -> Option<PathBuf> {
    if !is_session_id(session_id) {
        return None;
    }
    let projects = config_dir.join("projects");
    let file = format!("{session_id}.jsonl");
    let slug = slug(cwd);
    if slug.len() <= SLUG_MAX {
        let exact = projects.join(&slug).join(&file);
        if exact.is_file() {
            return Some(exact);
        }
    }
    fs::read_dir(&projects)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| is_project_of(&entry.file_name().to_string_lossy(), cwd))
        .map(|entry| entry.path().join(&file))
        .find(|p| p.is_file())
}

/// The size of the chat's file in bytes, from its metadata alone, so nothing of it is read.
pub fn chat_size(config_dir: &Path, cwd: &str, session_id: &str) -> Option<u64> {
    let file = transcript(config_dir, cwd, session_id)?;
    fs::metadata(file).ok().map(|m| m.len())
}

/// Every copy of the chat in the account, one per project it has been in.
pub fn copies(config_dir: &Path, session_id: &str) -> Vec<PathBuf> {
    if !is_session_id(session_id) {
        return Vec::new();
    }
    let file = format!("{session_id}.jsonl");
    fs::read_dir(config_dir.join("projects"))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path().join(&file))
        .filter(|p| p.is_file())
        .collect()
}

/// Whether the account has a copy of the chat in any project; an error when its folder is there and can't be read.
pub fn has_copy(config_dir: &Path, session_id: &str) -> io::Result<bool> {
    if !is_session_id(session_id) {
        return Ok(false);
    }
    let file = format!("{session_id}.jsonl");
    let entries = match fs::read_dir(config_dir.join("projects")) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    for entry in entries {
        if entry?.path().join(&file).try_exists()? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The chat's transcript in the one project of the account that holds its id, for a move that only needs the file.
pub fn find_chat(config_dir: &Path, session_id: &str) -> Option<PathBuf> {
    let mut found = copies(config_dir, session_id).into_iter();
    let only = found.next()?;
    // A move to another folder leaves the older copy behind, and nothing says which one the tab continued.
    found.next().is_none().then_some(only)
}

/// Sorts the copies of one chat, the newest last. Search and resume both go by it, or they could pick different ones.
/// A copy keeps its source's time on Windows and a Mac, so until it is written in, only when it was made tells the two apart.
pub fn copy_order(copy: &Path) -> (Option<SystemTime>, Option<SystemTime>, &Path) {
    let info = copy.metadata().ok();
    let modified = info.as_ref().and_then(|m| m.modified().ok());
    (modified, info.and_then(|m| m.created().ok()), copy)
}

/// The chat's newest copy in any project of the account, since a move leaves the older one behind.
pub fn newest_chat(config_dir: &Path, session_id: &str) -> Option<PathBuf> {
    copies(config_dir, session_id)
        .into_iter()
        .max_by(|a, b| copy_order(a).cmp(&copy_order(b)))
}

/// A folder as the disk spells it, each part in its real case; anything that isn't there stays as given.
pub fn on_disk_case(folder: &str) -> String {
    // Only Windows and macOS file systems ignore case, so only there can a typed case differ from the disk's.
    if cfg!(target_os = "linux") {
        return folder.to_owned();
    }
    let mut real = PathBuf::new();
    for part in Path::new(folder).components() {
        let std::path::Component::Normal(name) = part else {
            real.push(part.as_os_str());
            continue;
        };
        let found = fs::read_dir(&real).ok().and_then(|entries| {
            spelled(
                entries
                    .filter_map(Result::ok)
                    .map(|entry| entry.file_name()),
                name,
            )
        });
        match found {
            Some(found) => real.push(found),
            // A short 8.3 name or a missing part isn't listed under its own spelling, so it stays as typed.
            None => real.push(name),
        }
    }
    let real = real.to_string_lossy().into_owned();
    // Only a change of case is taken; a different spelling of separators keeps the folder as it was saved.
    if real.to_lowercase() == folder.to_lowercase() {
        real
    } else {
        folder.to_owned()
    }
}

/// The listed name that is `name`: its exact spelling if listed, since a case-sensitive folder can hold both, else one differing only in case.
fn spelled(names: impl Iterator<Item = OsString>, name: &OsStr) -> Option<OsString> {
    let wanted = name.to_string_lossy().to_lowercase();
    let mut other_case = None;
    for found in names {
        if found == name {
            return Some(found);
        }
        if other_case.is_none() && found.to_string_lossy().to_lowercase() == wanted {
            other_case = Some(found);
        }
    }
    other_case
}

pub fn resume_args(args: &[String], session_id: &str) -> Vec<String> {
    let mut resumed = args.to_vec();
    resumed.extend(["--resume".to_owned(), session_id.to_owned()]);
    resumed
}

/// The tab's extra folders as `--add-dir=<folder>`; a folder that is gone or not absolute is left out so the chat still starts.
pub fn add_dir_args(args: &[String], dirs: &[String], cwd: &str) -> Vec<String> {
    let mut with = args.to_vec();
    let mut seen = vec![cwd];
    for dir in dirs {
        if seen.contains(&dir.as_str()) || !Path::new(dir).is_absolute() || !Path::new(dir).is_dir()
        {
            continue;
        }
        seen.push(dir);
        // The `=` form, since `--add-dir` takes several values and would swallow what follows.
        with.push(format!("--add-dir={dir}"));
    }
    with
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Resume {
    New,
    Resuming,
    /// The tab had a chat whose transcript is gone, so it starts a new one.
    Missing,
    /// The tab's chat ended by itself, so it runs the shell until Resume chat.
    Ended,
}

/// A Claude chat ends only when `claude` exits by itself; Cerberus stopping it, to close, reload or move, never counts.
/// `ran`: its session file was seen, so a `claude` that failed as it started has no chat to end.
pub fn chat_ended(runs_claude: bool, exit: Exit, ran: bool) -> bool {
    runs_claude && exit.by_itself && ran
}

/// What an Antigravity tab starts: its saved chat by id, unless the start asked for the folder's newest one.
pub fn plan_agy(args: &[String], saved: Option<&str>, ended: bool) -> (Vec<String>, Resume) {
    let mut args = args.to_vec();
    if ended {
        return (args, Resume::Ended);
    }
    match saved {
        Some(id) if !agy_continues(&args) => {
            args.push(format!("--conversation={id}"));
            (args, Resume::Resuming)
        }
        _ => (args, Resume::New),
    }
}

/// Opens the folder's newest chat, whichever tab had it.
pub const AGY_CONTINUE: &str = "--continue";

/// Whether these arguments ask for the folder's newest chat; after `--` stand words to search for.
pub fn agy_continues(args: &[String]) -> bool {
    args.iter()
        .take_while(|a| *a != "--")
        .any(|a| a == AGY_CONTINUE)
}

pub fn plan_resume(
    args: &[String],
    config_dir: &Path,
    cwd: &str,
    saved: Option<&str>,
    ended: bool,
) -> (Vec<String>, Resume) {
    if ended {
        return (args.to_vec(), Resume::Ended);
    }
    match saved {
        None => (args.to_vec(), Resume::New),
        Some(id) if transcript(config_dir, cwd, id).is_some() => {
            (resume_args(args, id), Resume::Resuming)
        }
        Some(_) => (args.to_vec(), Resume::Missing),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::accounts::testdir::TestDir;

    const SESSION: &str = "0f6c3a52-7d1e-4b8a-9c2f-5e4d3b2a1f00";

    #[test]
    fn a_busy_session_file_gives_its_id_cwd_and_status() {
        let file = br#"{"pid":4242,"sessionId":"0f6c3a52-7d1e-4b8a-9c2f-5e4d3b2a1f00",
            "cwd":"C:\\work\\app","status":"busy","name":"fake chat","updatedAt":1}"#;

        assert_eq!(
            parse_session_file(file),
            Some(SessionFile {
                session_id: Some(SESSION.to_owned()),
                cwd: Some(r"C:\work\app".to_owned()),
                status: Status::Busy,
                started_at: None,
                interactive: true,
            })
        );
    }

    #[test]
    fn an_idle_session_file_reads_as_idle() {
        let file = br#"{"sessionId":"abc-123","status":"idle"}"#;

        assert_eq!(parse_session_file(file).unwrap().status, Status::Idle);
    }

    #[test]
    fn a_prompt_reads_as_waiting_and_the_users_own_menu_as_unknown() {
        let status = |file: &[u8]| parse_session_file(file).unwrap().status;

        for asks in ["permission prompt", "input needed", "a reason to come"] {
            let file =
                format!(r#"{{"status":"waiting","waitingFor":"{asks}","statusUpdatedAt":7}}"#);
            assert_eq!(
                status(file.as_bytes()),
                Status::Waiting { since: Some(7) },
                "{asks}"
            );
        }
        assert_eq!(
            status(br#"{"status":"waiting"}"#),
            Status::Waiting { since: None }
        );
        assert_eq!(
            status(br#"{"status":"waiting","waitingFor":"dialog open"}"#),
            Status::Unknown
        );
        assert_eq!(status(br#"{"status":"shell"}"#), Status::Shell);
    }

    #[test]
    fn a_chats_copy_is_found_in_any_project_and_a_folder_that_cannot_be_read_is_no_answer() {
        let dir = TestDir::new();
        assert!(!has_copy(dir.path(), SESSION).unwrap(), "no projects yet");
        let project = dir.path().join("projects").join("C--work-other");
        fs::create_dir_all(&project).unwrap();
        assert!(!has_copy(dir.path(), SESSION).unwrap());

        fs::write(project.join(format!("{SESSION}.jsonl")), "").unwrap();
        assert!(has_copy(dir.path(), SESSION).unwrap());
        assert!(!has_copy(dir.path(), r"..\C--work-other\x").unwrap());

        let file = dir.path().join("account");
        fs::create_dir(&file).unwrap();
        fs::write(file.join("projects"), "not a folder").unwrap();
        assert!(has_copy(&file, SESSION).is_err());
    }

    #[test]
    fn missing_or_new_fields_read_as_unknown() {
        let file = br#"{"status":"thinking-hard","extra":[1,2]}"#;

        assert_eq!(
            parse_session_file(file),
            Some(SessionFile {
                session_id: None,
                cwd: None,
                status: Status::Unknown,
                started_at: None,
                interactive: true,
            })
        );
    }

    #[test]
    fn the_start_time_is_read_whole_or_fractional() {
        let whole = br#"{"status":"idle","startedAt":1793286414170}"#;
        let fractional = br#"{"status":"idle","startedAt":1793286414170.5}"#;

        assert_eq!(
            parse_session_file(whole).unwrap().started_at,
            Some(1_793_286_414_170)
        );
        assert_eq!(
            parse_session_file(fractional).unwrap().started_at,
            Some(1_793_286_414_170)
        );
    }

    #[test]
    fn a_print_run_or_another_kind_is_not_interactive_and_an_older_file_is() {
        let typed = br#"{"status":"idle","kind":"interactive","entrypoint":"cli"}"#;
        let print = br#"{"status":"busy","kind":"interactive","entrypoint":"sdk-cli"}"#;
        let other = br#"{"status":"busy","kind":"background","entrypoint":"cli"}"#;
        let older = br#"{"status":"idle"}"#;

        assert!(parse_session_file(typed).unwrap().interactive);
        assert!(!parse_session_file(print).unwrap().interactive);
        assert!(!parse_session_file(other).unwrap().interactive);
        assert!(parse_session_file(older).unwrap().interactive);
    }

    #[test]
    fn garbage_is_not_a_session_file() {
        assert_eq!(parse_session_file(b""), None);
        assert_eq!(parse_session_file(b"{\"sessionId\":"), None);
        assert_eq!(parse_session_file(b"[1,2,3]"), None);
        assert_eq!(parse_session_file(br#"{"status":7}"#), None);
    }

    #[test]
    fn a_session_id_that_is_not_uuid_shaped_is_dropped() {
        let file = br#"{"sessionId":"..\\..\\secrets","status":"idle"}"#;

        assert_eq!(parse_session_file(file).unwrap().session_id, None);
        assert!(!is_session_id("--print"));
        assert!(!is_session_id(""));
        assert!(!is_session_id(&"a".repeat(65)));
        assert!(is_session_id(SESSION));
    }

    #[test]
    fn the_slug_matches_claude_codes_folder_names() {
        assert_eq!(slug(r"C:\Users\u\desktop"), "C--Users-u-desktop");
        assert_eq!(
            slug(r"C:\Users\u\My Work\app_v2.1"),
            "C--Users-u-My-Work-app-v2-1"
        );
        assert_eq!(slug("D:/é"), "D---");
        assert_eq!(slug("C:\\😀"), "C----");
    }

    #[test]
    fn a_nested_cwd_with_dots_and_spaces_slugs_every_separator() {
        assert_eq!(
            slug(r"C:\Users\u\My Work\app.v2\sub dir\deep"),
            "C--Users-u-My-Work-app-v2-sub-dir-deep"
        );
    }

    #[test]
    fn a_tab_folder_in_another_case_still_finds_the_chat_and_moves_find_it_by_id() {
        let dir = TestDir::new();
        let folder = dir
            .path()
            .join("projects")
            .join("C--Users-u-Desktop-Cerberus-Code");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(format!("{SESSION}.jsonl")), "{}\n").unwrap();
        let file = Some(folder.join(format!("{SESSION}.jsonl")));

        // A case-blind disk may answer in the asked-for case, so the paths compare without case.
        let lower = |p: Option<PathBuf>| p.map(|p| p.to_string_lossy().to_lowercase());
        assert_eq!(
            lower(transcript(
                dir.path(),
                r"C:\Users\u\Desktop\Cerberus\code",
                SESSION
            )),
            lower(file.clone())
        );
        assert_eq!(find_chat(dir.path(), SESSION), file);
        assert_eq!(find_chat(dir.path(), "a1b2"), None);
    }

    #[test]
    fn a_chat_copied_into_two_projects_is_not_found_by_id_alone() {
        let dir = TestDir::new();
        for project in ["C--work-old", "C--work-new"] {
            let folder = dir.path().join("projects").join(project);
            fs::create_dir_all(&folder).unwrap();
            fs::write(
                folder.join(format!("{SESSION}.jsonl")),
                "{}
",
            )
            .unwrap();
        }

        assert_eq!(find_chat(dir.path(), SESSION), None);
    }

    #[test]
    fn an_exact_name_wins_over_a_sibling_that_differs_only_in_case() {
        let names = || ["Repo", "repo", "Other"].map(OsString::from).into_iter();

        assert_eq!(
            spelled(names(), OsStr::new("repo")).as_deref(),
            Some(OsStr::new("repo"))
        );
        assert_eq!(
            spelled(names(), OsStr::new("OTHER")).as_deref(),
            Some(OsStr::new("Other"))
        );
        assert_eq!(spelled(names(), OsStr::new("gone")), None);
    }

    // Only Windows and macOS let a folder be named in another case.
    #[cfg(not(target_os = "linux"))]
    #[test]
    fn a_folder_typed_in_another_case_is_kept_as_the_disk_spells_it() {
        let dir = TestDir::new();
        let real = dir.path().join("Cerberus").join("Code");
        fs::create_dir_all(&real).unwrap();
        let typed = dir.path().join("cerberus").join("CODE");
        let missing = dir.path().join("cerberus").join("GONE");

        let found = on_disk_case(&typed.to_string_lossy());

        // The test folder itself may hold a short 8.3 name, which also stays as typed.
        assert_eq!(found, real.to_string_lossy());
        assert_eq!(
            on_disk_case(&missing.to_string_lossy()),
            dir.path().join("Cerberus").join("GONE").to_string_lossy(),
            "a part that isn't there stays as typed, the rest takes the disk's case"
        );
    }

    #[test]
    fn the_transcript_is_found_under_the_cwds_slug() {
        let dir = TestDir::new();
        let folder = dir.path().join("projects").join("C--work-app");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(format!("{SESSION}.jsonl")), "{}\n").unwrap();

        assert_eq!(
            transcript(dir.path(), r"C:\work\app", SESSION),
            Some(folder.join(format!("{SESSION}.jsonl")))
        );
        assert_eq!(transcript(dir.path(), r"C:\work\other", SESSION), None);
        assert_eq!(transcript(dir.path(), r"C:\work\app", "a1b2"), None);
    }

    #[test]
    fn a_long_cwd_finds_its_hashed_folder() {
        let dir = TestDir::new();
        let cwd = format!(r"C:\{}", "deep\\".repeat(50));
        let shortened = format!("{}-1x2y3z", &slug(&cwd)[..SLUG_MAX]);
        let folder = dir.path().join("projects").join(shortened);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(format!("{SESSION}.jsonl")), "{}\n").unwrap();

        assert_eq!(
            transcript(dir.path(), &cwd, SESSION),
            Some(folder.join(format!("{SESSION}.jsonl")))
        );
    }

    #[test]
    fn resuming_adds_the_session_after_the_programs_own_args() {
        assert_eq!(
            resume_args(&["--verbose".to_owned()], SESSION),
            ["--verbose", "--resume", SESSION]
        );
    }

    #[test]
    fn a_saved_chat_resumes_only_while_its_transcript_exists() {
        let dir = TestDir::new();
        let folder = dir.path().join("projects").join("C--work-app");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(format!("{SESSION}.jsonl")), "{}\n").unwrap();
        let gone = "a1b2c3d4-0000-4000-8000-000000000001";

        assert_eq!(
            plan_resume(&[], dir.path(), r"C:\work\app", None, false),
            (Vec::new(), Resume::New)
        );
        assert_eq!(
            plan_resume(&[], dir.path(), r"C:\work\app", Some(SESSION), false),
            (resume_args(&[], SESSION), Resume::Resuming)
        );
        assert_eq!(
            plan_resume(&[], dir.path(), r"C:\work\app", Some(gone), false),
            (Vec::new(), Resume::Missing)
        );
    }

    #[test]
    fn an_antigravity_tab_resumes_its_own_chat_by_id() {
        let resumed = (vec![format!("--conversation={SESSION}")], Resume::Resuming);
        assert_eq!(plan_agy(&[], Some(SESSION), false), resumed);
        assert_eq!(plan_agy(&[], None, false), (Vec::new(), Resume::New));
        assert_eq!(
            plan_agy(&[], Some(SESSION), true),
            (Vec::new(), Resume::Ended)
        );
        let newest = [AGY_CONTINUE.to_owned()];
        assert_eq!(
            plan_agy(&newest, Some(SESSION), false),
            (newest.to_vec(), Resume::New)
        );
    }

    #[test]
    fn only_a_flag_asks_for_the_newest_chat_and_not_a_word_to_search_for() {
        let args = |all: &[&str]| all.iter().map(|&a| a.to_owned()).collect::<Vec<_>>();
        assert!(agy_continues(&args(&["--mode", "plan", AGY_CONTINUE])));
        assert!(!agy_continues(&args(&["agentview", "--", AGY_CONTINUE])));
        assert!(!agy_continues(&[]));
    }

    #[test]
    fn a_program_names_its_cli_and_only_those_with_chats() {
        assert_eq!(Cli::of_program("/u/.local/bin/agy"), Some(Cli::Agy));
        assert_eq!(Cli::of_program("CLAUDE.cmd"), Some(Cli::Claude));
        assert_eq!(Cli::of_program("codex.exe"), None);
        assert_eq!(Cli::of_program("agy-helper"), None);
    }

    #[test]
    fn a_chats_size_comes_from_its_file_and_none_without_one() {
        let dir = TestDir::new();
        let folder = dir.path().join("projects").join("C--work-app");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(format!("{SESSION}.jsonl")), "x".repeat(1234)).unwrap();

        assert_eq!(chat_size(dir.path(), r"C:\work\app", SESSION), Some(1234));
        assert_eq!(chat_size(dir.path(), r"C:\work\other", SESSION), None);
    }

    #[test]
    fn only_claude_exiting_by_itself_ends_a_chat() {
        let by_itself = Exit {
            code: Some(0),
            by_itself: true,
        };
        let stopped = Exit {
            code: None,
            by_itself: false,
        };

        assert!(chat_ended(true, by_itself, true));
        assert!(!chat_ended(true, stopped, true));
        assert!(!chat_ended(false, by_itself, true));
    }

    #[test]
    fn a_claude_that_fails_as_it_starts_ends_no_chat() {
        let by_itself = Exit {
            code: Some(1),
            by_itself: true,
        };

        assert!(!chat_ended(true, by_itself, false));
    }

    #[test]
    fn an_ended_chat_is_not_resumed_even_with_its_transcript() {
        let dir = TestDir::new();
        let folder = dir.path().join("projects").join("C--work-app");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(format!("{SESSION}.jsonl")), "{}\n").unwrap();

        assert_eq!(
            plan_resume(&[], dir.path(), r"C:\work\app", Some(SESSION), true),
            (Vec::new(), Resume::Ended)
        );
    }

    #[cfg(windows)]
    #[test]
    fn claude_is_known_by_its_file_name() {
        assert!(is_claude(r"C:\Users\u\.local\bin\claude.exe"));
        assert!(is_claude(r"C:\npm\CLAUDE.cmd"));
        assert!(!is_claude(
            r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"
        ));
        assert!(!is_claude(r"C:\tools\claude-helper.exe"));
    }

    #[cfg(unix)]
    #[test]
    fn claude_is_known_by_its_file_name() {
        assert!(is_claude("/Users/u/.local/bin/claude"));
        assert!(is_claude("/opt/homebrew/bin/claude"));
        assert!(!is_claude("/bin/zsh"));
        assert!(!is_claude("/usr/local/bin/claude-helper"));
    }

    #[test]
    fn extra_folders_follow_the_arguments_once_each_and_missing_ones_are_left_out() {
        let dir = TestDir::new();
        let plans = dir.path().join("plans");
        let docs = dir.path().join("my docs");
        fs::create_dir_all(&plans).unwrap();
        fs::create_dir_all(&docs).unwrap();
        let text = |p: &Path| p.to_string_lossy().into_owned();
        let cwd = text(dir.path());
        let dirs = [
            text(&plans),
            text(&docs),
            text(&plans),
            cwd.clone(),
            text(&dir.path().join("gone")),
            "relative".to_owned(),
        ];
        let resumed = resume_args(&[], SESSION);

        let args = add_dir_args(&resumed, &dirs, &cwd);

        assert_eq!(
            args,
            [
                "--resume".to_owned(),
                SESSION.to_owned(),
                format!("--add-dir={}", text(&plans)),
                format!("--add-dir={}", text(&docs)),
            ]
        );
    }
}
