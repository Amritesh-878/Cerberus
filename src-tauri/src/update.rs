//! Updates from this repo's GitHub releases, checked when the user presses Check for updates, or on start once they said yes.

use std::ffi::OsStr;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use semver::Version;
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_updater::{Error as PluginError, Update, UpdaterExt};
use tokio::sync::Notify;

use crate::accounts::{Accounts, AccountsError};
use crate::blocking::blocking;
use crate::cli_link;
use crate::pty::{PtyManager, SessionId};
use crate::quit;
use crate::services::store::ServiceId;
use crate::services::{Services, View};
use crate::work::{self, Work};

/// `latest.json` is a few KB, so a longer wait means the connection is dead.
const CHECK_LIMIT: Duration = Duration::from_secs(30);
/// The least time between two checks on start, in seconds.
const START_CHECK_EVERY_S: u64 = 24 * 60 * 60;
/// How long a download may bring nothing; a slow one that still moves is left alone.
const STALL_LIMIT: Duration = Duration::from_secs(60);

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct About {
    pub version: String,
    pub package_managed: bool,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Checked {
    UpToDate,
    Available { version: String, notes: String },
}

/// What a start of Cerberus has to say about updates.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum OnStart {
    /// Whether to check on start has never been answered.
    Ask,
    Nothing,
    Available {
        version: String,
        notes: String,
    },
}

#[derive(Debug, PartialEq, Eq)]
enum StartStep {
    Ask,
    Check,
    Nothing,
}

/// `answer` and `last` as saved; a last check in the future means the clock was set back, so it doesn't count.
fn start_step(answer: Option<bool>, last: Option<u64>, now: u64) -> StartStep {
    let due = last.is_none_or(|at| at > now || now - at >= START_CHECK_EVERY_S);
    match answer {
        None => StartStep::Ask,
        Some(true) if due => StartStep::Check,
        Some(_) => StartStep::Nothing,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunningService {
    id: ServiceId,
    name: String,
}

/// What a restart would end: the webview shows it, and sends it back as what the user agreed to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Running {
    /// One per program start, so a tab started again counts as new.
    tabs: Vec<SessionId>,
    services: Vec<RunningService>,
    /// What the tabs have under way, such as background tasks.
    work: Vec<Work>,
}

impl Running {
    fn new(tabs: Vec<SessionId>, services: View, work: Vec<Work>) -> Self {
        Self {
            tabs,
            services: services
                .services
                .into_iter()
                .filter(|s| s.phase.is_on())
                .map(|s| RunningService {
                    id: s.id,
                    name: s.name,
                })
                .collect(),
            work,
        }
    }

    fn now(app: &AppHandle) -> Self {
        Self::new(
            app.state::<PtyManager>().running(),
            app.state::<Services>().view(),
            work::under_way(app, None),
        )
    }

    /// Whether everything here was already running in `agreed`; what ended since doesn't matter.
    fn within(&self, agreed: &Self) -> bool {
        self.tabs.iter().all(|tab| agreed.tabs.contains(tab))
            && self
                .services
                .iter()
                .all(|s| agreed.services.iter().any(|a| a.id == s.id))
            && self
                .work
                .iter()
                .all(|w| agreed.work.iter().any(|a| w.within(a)))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("installed by your package manager. Update it there")]
    PackageManaged,
    #[error(
        "this copy of Cerberus was built without an update key. Download the new version from GitHub"
    )]
    NoKey,
    #[error("check for updates first")]
    NotChecked,
    #[error("an update is already downloading or installing")]
    Installing,
    #[error("GitHub has no update information for Cerberus yet")]
    NoRelease,
    #[error("couldn't reach GitHub ({0})")]
    Network(String),
    #[error("GitHub didn't answer within {} seconds", CHECK_LIMIT.as_secs())]
    NoAnswer,
    #[error("the download stopped: nothing arrived for {} seconds", STALL_LIMIT.as_secs())]
    Stalled,
    #[error("only http and https links open")]
    Link,
    #[error("the download failed its signature check, so nothing was installed. {0}")]
    Signature(String),
    #[error("the update has no download for this system")]
    NoDownload,
    #[error(transparent)]
    Accounts(#[from] AccountsError),
    #[error("{0}")]
    Other(String),
}

impl serde::Serialize for UpdateError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl From<PluginError> for UpdateError {
    fn from(error: PluginError) -> Self {
        match error {
            PluginError::ReleaseNotFound => Self::NoRelease,
            PluginError::Reqwest(e) => Self::Network(with_causes(&e)),
            PluginError::Network(e) => Self::Network(e),
            PluginError::Minisign(_)
            | PluginError::Base64(_)
            | PluginError::SignatureUtf8(_)
            | PluginError::SignedVersionMismatch { .. }
            | PluginError::MissingSignedVersion => Self::Signature(error.to_string()),
            PluginError::TargetNotFound(_) | PluginError::TargetsNotFound(_) => Self::NoDownload,
            other => Self::Other(other.to_string()),
        }
    }
}

// reqwest's own message names only the URL; the reason is in its sources.
fn with_causes(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

/// The update the last check found, kept for Update and restart.
#[derive(Default)]
pub struct Found {
    update: Mutex<Option<Update>>,
    /// The checked download, kept while the user is asked again before the restart.
    downloaded: Mutex<Option<Vec<u8>>>,
    wound_down: Arc<AtomicBool>,
    installing: AtomicBool,
    /// Set by the first check from Settings, whose answer a check on start never replaces.
    by_hand: AtomicBool,
}

/// Held from the download to the restart, so a reopened Settings can't start a second install over the first.
struct Installing<'a>(&'a AtomicBool);

impl Installing<'_> {
    /// The install got as far as the restart, which nothing may overlap.
    fn keep(self) {
        std::mem::forget(self);
    }
}

impl Drop for Installing<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl Found {
    fn start_install(&self) -> Result<Installing<'_>, UpdateError> {
        self.installing
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .map(|_| Installing(&self.installing))
            .map_err(|_| UpdateError::Installing)
    }

    fn is_installing(&self) -> bool {
        self.installing.load(Ordering::SeqCst)
    }

    fn keep(&self, update: Option<Update>) {
        self.keep_download(None);
        *self.update.lock().unwrap_or_else(PoisonError::into_inner) = update;
    }

    fn begin_by_hand(&self) {
        // Under the lock, so a check on start either keeps its answer before this or not at all.
        let _update = self.update.lock().unwrap_or_else(PoisonError::into_inner);
        self.by_hand.store(true, Ordering::SeqCst);
    }

    /// Keeps what a check on start found, unless the user has checked by hand since.
    fn keep_from_start(&self, found: Option<Update>) -> bool {
        let mut update = self.update.lock().unwrap_or_else(PoisonError::into_inner);
        if self.by_hand.load(Ordering::SeqCst) {
            return false;
        }
        *update = found;
        true
    }

    fn get(&self) -> Option<Update> {
        self.update
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn keep_download(&self, bytes: Option<Vec<u8>>) {
        *self
            .downloaded
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = bytes;
    }

    fn take_download(&self) -> Option<Vec<u8>> {
        self.downloaded
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }
}

/// Runs `work` to its end, or gives up once `heard` has been silent for `limit`.
async fn unless_silent<T>(
    work: impl Future<Output = T>,
    heard: &Notify,
    limit: Duration,
) -> Option<T> {
    let mut work = pin!(work);
    loop {
        tokio::select! {
            biased;
            done = &mut work => return Some(done),
            () = heard.notified() => {}
            () = tokio::time::sleep(limit) => return None,
        }
    }
}

fn is_web_link(url: &str) -> bool {
    tauri::Url::parse(url).is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
}

fn checked(update: Option<(&str, Option<&str>)>) -> Checked {
    match update {
        None => Checked::UpToDate,
        Some((version, notes)) => Checked::Available {
            version: version.to_owned(),
            notes: notes.unwrap_or_default().trim().to_owned(),
        },
    }
}

fn has_key(updater: Option<&serde_json::Value>) -> bool {
    updater
        .and_then(|u| u.get("pubkey"))
        .and_then(serde_json::Value::as_str)
        .is_some_and(|key| !key.trim().is_empty())
}

fn package_managed() -> bool {
    std::env::current_exe().is_ok_and(|exe| cli_link::packaged(&exe))
}

/// The download's progress line, sent only when it reads differently from the last one.
#[derive(Default)]
struct Meter {
    done: u64,
    shown: String,
}

impl Meter {
    fn add(&mut self, chunk: usize, total: Option<u64>) -> Option<String> {
        self.done += u64::try_from(chunk).unwrap_or(u64::MAX);
        let line = match total {
            Some(total) => format!("Downloading: {} of {} MB", mb(self.done), mb(total)),
            None => format!("Downloading: {} MB", mb(self.done)),
        };
        (line != self.shown).then(|| {
            self.shown.clone_from(&line);
            line
        })
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "an installer's size is far below 2^52 bytes"
)]
fn mb(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / 1_000_000.0)
}

#[tauri::command]
pub async fn update_about(app: AppHandle) -> About {
    About {
        version: app.package_info().version.to_string(),
        package_managed: blocking(package_managed).await,
    }
}

#[tauri::command]
pub async fn update_check(app: AppHandle, found: State<'_, Found>) -> Result<Checked, UpdateError> {
    found.begin_by_hand();
    let update = look(&app, &found).await?;
    let answer = checked(described(update.as_ref()));
    found.keep(update);
    Ok(answer)
}

fn now_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// `updates_itself` is false for a .deb or AUR install and a build with no update key, which are never asked either.
fn begin_start(
    accounts: &Accounts,
    updates_itself: bool,
    clock: impl Fn() -> u64,
) -> Result<StartStep, AccountsError> {
    if !updates_itself {
        return Ok(StartStep::Nothing);
    }
    let profiles = accounts.load()?;
    let mut step = start_step(profiles.check_updates, profiles.updates_checked, clock());
    if step == StartStep::Check {
        // Decided again inside the one write, so of two starts at once only the first checks.
        accounts.update(|p| {
            // Read again too: a clock read before another start noted its check would seem set back.
            let now = clock();
            step = start_step(p.check_updates, p.updates_checked, now);
            if step == StartStep::Check {
                // Noted before GitHub is asked, so a check that fails uses up its day too.
                p.updates_checked = Some(now);
            }
            Ok(())
        })?;
    }
    Ok(step)
}

/// Whether this is the first start of `running` after an older version, noted at once so it is said once.
fn just_updated(accounts: &Accounts, running: &Version) -> Result<bool, AccountsError> {
    let version = running.to_string();
    if accounts.load()?.last_version.as_ref() == Some(&version) {
        return Ok(false);
    }
    let mut updated = false;
    accounts.update(|p| {
        updated = match p.last_version.replace(version) {
            Some(last) => Version::parse(&last).is_ok_and(|last| last < *running),
            // Versions before this was noted left nothing, and only a finished setup tells them from a first install.
            None => p.setup.is_none(),
        };
        Ok(())
    })?;
    Ok(updated)
}

/// The running version on the first start after an update to it, however it was installed. No network.
#[tauri::command]
pub async fn update_just_done(app: AppHandle) -> Result<Option<String>, UpdateError> {
    let version = app.package_info().version.clone();
    let running = version.to_string();
    let updated = blocking(move || just_updated(&app.state::<Accounts>(), &version)).await?;
    Ok(updated.then_some(running))
}

/// Asks GitHub only after the user's yes, and at most once a day.
#[tauri::command]
pub async fn update_on_start(
    app: AppHandle,
    found: State<'_, Found>,
) -> Result<OnStart, UpdateError> {
    let keyed = has_key(app.config().plugins.0.get("updater"));
    let handle = app.clone();
    let begin = move || {
        let updates_itself = keyed && !package_managed();
        begin_start(&handle.state::<Accounts>(), updates_itself, now_s)
    };
    match blocking(begin).await? {
        StartStep::Ask => return Ok(OnStart::Ask),
        StartStep::Nothing => return Ok(OnStart::Nothing),
        StartStep::Check => {}
    }
    // The user has just looked, so there is nothing to tell.
    if found.by_hand.load(Ordering::SeqCst) {
        return Ok(OnStart::Nothing);
    }
    let update = look(&app, &found).await?;
    let answer = checked(described(update.as_ref()));
    if !found.keep_from_start(update) {
        return Ok(OnStart::Nothing);
    }
    Ok(match answer {
        Checked::UpToDate => OnStart::Nothing,
        Checked::Available { version, notes } => OnStart::Available { version, notes },
    })
}

fn described(update: Option<&Update>) -> Option<(&str, Option<&str>)> {
    update.map(|u| (u.version.as_str(), u.body.as_deref()))
}

async fn look(app: &AppHandle, found: &Found) -> Result<Option<Update>, UpdateError> {
    if blocking(package_managed).await {
        return Err(UpdateError::PackageManaged);
    }
    if !has_key(app.config().plugins.0.get("updater")) {
        return Err(UpdateError::NoKey);
    }
    // A check would replace the update an install is using.
    if found.is_installing() {
        return Err(UpdateError::Installing);
    }
    let wound_down = Arc::clone(&found.wound_down);
    let handle = app.clone();
    // Windows runs this just before it starts the installer and exits, which skips the app's own exit.
    let updater = app
        .updater_builder()
        .on_before_exit(move || {
            wound_down.store(true, Ordering::SeqCst);
            crate::wind_down(&handle);
            crate::job::start_outside_job();
        })
        .build()?;
    let update = tokio::time::timeout(CHECK_LIMIT, updater.check())
        .await
        .map_err(|_| UpdateError::NoAnswer)??;
    Ok(update)
}

#[tauri::command]
pub async fn update_running(app: AppHandle) -> Running {
    blocking(move || Running::now(&app)).await
}

/// Opens a link from the release notes in the browser.
#[tauri::command]
pub async fn update_open_link(url: String) -> Result<(), UpdateError> {
    if !is_web_link(&url) {
        return Err(UpdateError::Link);
    }
    blocking(move || crate::panel::reveal::open(OsStr::new(&url)))
        .await
        .map_err(|e| UpdateError::Other(format!("could not open the link: {e}")))
}

async fn download(update: &Update, progress: &Channel<String>) -> Result<Vec<u8>, UpdateError> {
    let mut meter = Meter::default();
    let heard = Notify::new();
    let download = update.download(
        |chunk, total| {
            heard.notify_one();
            // A closed page only loses the progress line; the update goes on.
            if let Some(line) = meter.add(chunk, total) {
                let _ = progress.send(line);
            }
        },
        || {},
    );
    unless_silent(download, &heard, STALL_LIMIT)
        .await
        .ok_or(UpdateError::Stalled)?
        .map_err(UpdateError::from)
}

/// Downloads, then restarts into the update; with anything running that isn't in `agreed`, returns it to ask again instead.
#[tauri::command]
pub async fn update_install(
    app: AppHandle,
    found: State<'_, Found>,
    agreed: Running,
    progress: Channel<String>,
) -> Result<Option<Running>, UpdateError> {
    let installing = found.start_install()?;
    let update = found.get().ok_or(UpdateError::NotChecked)?;
    let bytes = match found.take_download() {
        Some(bytes) => bytes,
        None => download(&update, &progress).await?,
    };
    let handle = app.clone();
    let running = blocking(move || {
        // Here, since on Windows the installer ends the app by itself.
        quit::save_typed(&handle);
        Running::now(&handle)
    })
    .await;
    if !running.within(&agreed) {
        found.keep_download(Some(bytes));
        return Ok(Some(running));
    }
    let _ = progress.send("Installing…".to_owned());
    let installed = blocking(move || update.install(bytes)).await;
    match installed {
        Ok(()) => {
            installing.keep();
            restart(app).await;
            Ok(None)
        }
        Err(e) => {
            // The tabs already ended for an installer that then failed to start, so the old version starts again to bring them back.
            if found.wound_down.load(Ordering::SeqCst) {
                installing.keep();
                restart(app).await;
            }
            Err(e.into())
        }
    }
}

/// An install can take a while, so what was typed during it is saved first.
async fn restart(app: AppHandle) {
    blocking(move || {
        quit::save_typed(&app);
        app.request_restart();
    })
    .await;
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use serde_json::json;

    use super::*;
    use crate::accounts::SetupStep;
    use crate::accounts::testdir::TestDir;
    use crate::services::{Phase, ServiceView};

    #[test]
    fn no_update_is_up_to_date_and_one_found_brings_its_version_and_notes() {
        assert_eq!(checked(None), Checked::UpToDate);
        assert_eq!(
            checked(Some(("1.1.3", Some("\n* fix(live): a fix\n")))),
            Checked::Available {
                version: "1.1.3".to_owned(),
                notes: "* fix(live): a fix".to_owned(),
            }
        );
        assert_eq!(
            checked(Some(("1.1.3", None))),
            Checked::Available {
                version: "1.1.3".to_owned(),
                notes: String::new(),
            }
        );
    }

    #[test]
    fn a_second_install_is_refused_until_the_first_fails_or_restarts() {
        let found = Found::default();

        let first = found.start_install().unwrap();
        assert!(found.is_installing());
        assert!(matches!(
            found.start_install(),
            Err(UpdateError::Installing)
        ));

        drop(first);
        assert!(!found.is_installing());

        found.start_install().unwrap().keep();
        assert!(matches!(
            found.start_install(),
            Err(UpdateError::Installing)
        ));
    }

    fn service(id: ServiceId, phase: Phase) -> ServiceView {
        ServiceView {
            id,
            name: format!("service {id}"),
            phase,
            url: None,
            folder: None,
            shell: None,
            start_with_app: false,
            restart: false,
            small: false,
            problem: None,
        }
    }

    fn running(tabs: &[SessionId], services: &[(ServiceId, Phase)]) -> Running {
        let services = services.iter().map(|(id, phase)| service(*id, *phase));
        Running::new(
            tabs.to_vec(),
            View {
                folded: false,
                services: services.collect(),
            },
            Vec::new(),
        )
    }

    #[test]
    fn a_restart_asks_again_only_for_what_started_since() {
        let agreed = running(&[1, 2], &[(0, Phase::Running)]);

        assert!(running(&[1, 2], &[(0, Phase::Restarting)]).within(&agreed));
        assert!(running(&[2], &[]).within(&agreed), "what ended is no news");
        assert!(!running(&[1, 2, 3], &[]).within(&agreed), "a new tab");
        assert!(
            !running(&[], &[(1, Phase::Starting)]).within(&agreed),
            "a new service"
        );
    }

    #[test]
    fn a_restart_asks_again_for_a_tab_that_began_work_since() {
        let with = |tabs: &[u32]| Running {
            work: tabs.iter().map(|&tab| work::working(tab)).collect(),
            ..running(&[1, 2], &[])
        };

        assert!(with(&[7]).within(&with(&[7, 8])));
        assert!(!with(&[7, 8]).within(&with(&[7])));
    }

    #[test]
    fn a_restart_asks_again_for_a_new_command_in_a_tab_already_agreed_to() {
        let with = |commands: &[u32]| Running {
            work: vec![work::running(7, commands)],
            ..running(&[1], &[])
        };

        assert!(with(&[70]).within(&with(&[70])));
        assert!(with(&[70]).within(&with(&[70, 71])), "one ended");
        assert!(
            !with(&[72]).within(&with(&[70])),
            "ended, and another began"
        );
        assert!(!with(&[70, 71]).within(&with(&[70])));
    }

    #[test]
    fn a_stopped_or_crashed_service_is_not_running() {
        let now = running(&[], &[(0, Phase::Stopped), (1, Phase::Crashed)]);

        assert_eq!(now, Running::default());
    }

    #[test]
    fn a_new_check_drops_the_old_download() {
        let found = Found::default();
        found.keep_download(Some(vec![1]));

        found.keep(None);

        assert_eq!(found.take_download(), None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_download_that_goes_silent_fails_and_a_slow_one_does_not() {
        let limit = Duration::from_secs(60);
        let heard = Notify::new();
        let slow = async {
            for _ in 0..5 {
                tokio::time::sleep(Duration::from_secs(50)).await;
                heard.notify_one();
            }
            "done"
        };
        assert_eq!(unless_silent(slow, &heard, limit).await, Some("done"));

        let stalls = async {
            heard.notify_one();
            std::future::pending::<()>().await;
        };
        let began = tokio::time::Instant::now();
        assert_eq!(unless_silent(stalls, &heard, limit).await, None);
        assert_eq!(began.elapsed(), limit);
    }

    #[test]
    fn a_start_checks_only_after_a_yes_and_once_a_day() {
        let now = 10 * START_CHECK_EVERY_S;
        let day_ago = Some(now - START_CHECK_EVERY_S);

        assert_eq!(start_step(None, None, now), StartStep::Ask);
        assert_eq!(start_step(Some(false), None, now), StartStep::Nothing);
        assert_eq!(start_step(Some(true), None, now), StartStep::Check);
        assert_eq!(start_step(Some(true), day_ago, now), StartStep::Check);
        assert_eq!(
            start_step(Some(true), Some(now - 60), now),
            StartStep::Nothing
        );
        assert_eq!(
            start_step(Some(true), Some(now + 60), now),
            StartStep::Check
        );
    }

    #[test]
    fn a_check_uses_up_its_day_before_it_asks_and_nothing_is_noted_without_a_yes() {
        let dir = TestDir::new();
        let accounts = Accounts::new(dir.path(), dir.path().to_path_buf());
        let now = 10 * START_CHECK_EVERY_S;
        let begin = |at| begin_start(&accounts, true, || at).unwrap();

        assert_eq!(begin(now), StartStep::Ask);
        assert_eq!(begin(now), StartStep::Ask, "no answer is not a yes");
        assert_eq!(accounts.load().unwrap().updates_checked, None);

        accounts.set_check_updates(true).unwrap();
        assert_eq!(begin(now), StartStep::Check);
        // Whether or not that one was answered.
        assert_eq!(begin(now + 60), StartStep::Nothing);
        assert_eq!(begin(now + START_CHECK_EVERY_S), StartStep::Check);

        accounts.set_check_updates(false).unwrap();
        assert_eq!(begin(now + 9 * START_CHECK_EVERY_S), StartStep::Nothing);
    }

    #[test]
    fn a_check_on_start_never_replaces_what_one_by_hand_found() {
        let found = Found::default();
        assert!(found.keep_from_start(None));

        found.begin_by_hand();
        found.keep(None);
        found.keep_download(Some(vec![1]));

        assert!(!found.keep_from_start(None));
        assert_eq!(found.take_download(), Some(vec![1]));
    }

    #[test]
    fn starts_at_the_same_moment_share_one_check() {
        let dir = TestDir::new();
        let accounts = Accounts::new(dir.path(), dir.path().to_path_buf());
        accounts.set_check_updates(true).unwrap();
        for day in 1..=20 {
            let now = 10 * day * START_CHECK_EVERY_S;
            let gate = std::sync::Barrier::new(4);
            let begin = || {
                gate.wait();
                begin_start(&accounts, true, || now).unwrap()
            };
            let steps: Vec<StartStep> = std::thread::scope(|scope| {
                let all: Vec<_> = (0..4).map(|_| scope.spawn(begin)).collect();
                all.into_iter().map(|t| t.join().unwrap()).collect()
            });
            let checks = steps.iter().filter(|s| **s == StartStep::Check).count();
            assert_eq!(checks, 1, "day {day}: {steps:?}");
        }
    }

    #[test]
    fn a_start_overtaken_by_a_later_one_does_not_check_too() {
        let dir = TestDir::new();
        let accounts = Accounts::new(dir.path(), dir.path().to_path_buf());
        accounts.set_check_updates(true).unwrap();
        let now = 10 * START_CHECK_EVERY_S;
        let overtaken = std::cell::Cell::new(false);
        let clock = || {
            if overtaken.replace(true) {
                return now + 2;
            }
            // Another start reads the clock after this one, and notes its check first.
            let other = begin_start(&accounts, true, || now + 1).unwrap();
            assert_eq!(other, StartStep::Check);
            now
        };

        let step = begin_start(&accounts, true, clock).unwrap();

        assert_eq!(step, StartStep::Nothing);
        assert_eq!(accounts.load().unwrap().updates_checked, Some(now + 1));
    }

    #[test]
    fn an_install_that_cant_update_itself_is_never_asked_and_never_checks() {
        let dir = TestDir::new();
        let accounts = Accounts::new(dir.path(), dir.path().to_path_buf());
        let now = 10 * START_CHECK_EVERY_S;
        let begin = || begin_start(&accounts, false, || now).unwrap();

        assert_eq!(begin(), StartStep::Nothing);
        accounts.set_check_updates(true).unwrap();
        assert_eq!(begin(), StartStep::Nothing);
        assert_eq!(accounts.load().unwrap().updates_checked, None);
    }

    fn accounts_in(dir: &TestDir) -> Accounts {
        Accounts::new(dir.path(), dir.path().to_path_buf())
    }

    fn started(accounts: &Accounts, version: &str) -> bool {
        just_updated(accounts, &Version::parse(version).unwrap()).unwrap()
    }

    #[test]
    fn a_newer_version_says_so_on_its_first_start_only() {
        let dir = TestDir::new();
        // As 1.1.8 leaves it: setup finished, and no word on which version ran.
        let file = dir.path().join("profiles.json");
        std::fs::write(
            &file,
            r#"{"version":3,"nextId":0,"accounts":[],"defaultAccount":null,
            "shell":null,"startFolder":null}"#,
        )
        .unwrap();

        assert!(started(&accounts_in(&dir), "1.2.0"));
        assert!(!started(&accounts_in(&dir), "1.2.0"), "after a restart");
        assert!(started(&accounts_in(&dir), "1.10.0"));
        assert!(!started(&accounts_in(&dir), "1.9.0"), "an older version");
        assert!(!started(&accounts_in(&dir), "1.9.0"));

        let raw = std::fs::read_to_string(file).unwrap();
        assert!(raw.contains(r#""version": 3"#), "{raw}");
        assert!(raw.contains(r#""lastVersion": "1.9.0""#), "{raw}");
    }

    #[test]
    fn a_first_install_never_says_it_was_updated() {
        let dir = TestDir::new();
        let accounts = accounts_in(&dir);

        accounts
            .set_setup(Some(SetupStep::Accounts), "1.2.0")
            .unwrap();
        assert_eq!(accounts.load().unwrap().last_version, None);
        accounts.set_setup(None, "1.2.0").unwrap();

        assert!(!started(&accounts, "1.2.0"));
        assert!(started(&accounts, "1.2.1"));
    }

    #[test]
    fn an_update_that_starts_in_setup_is_said_once_setup_ends() {
        let dir = TestDir::new();
        let accounts = accounts_in(&dir);
        accounts.set_setup(None, "1.2.0").unwrap();
        accounts
            .set_setup(Some(SetupStep::Install), "1.2.0")
            .unwrap();

        accounts.set_setup(None, "1.2.1").unwrap();

        assert!(started(&accounts, "1.2.1"));
    }

    #[test]
    fn only_web_links_open() {
        assert!(is_web_link("https://github.com/a/b/pull/1"));
        assert!(is_web_link("http://localhost:3000"));
        for refused in [
            "file:///C:/Windows/System32/calc.exe",
            "javascript:alert(1)",
            "ms-settings:",
            r"C:\Windows\System32\calc.exe",
            "calc.exe",
            "",
        ] {
            assert!(!is_web_link(refused), "{refused}");
        }
    }

    #[test]
    fn a_build_without_a_public_key_does_not_check() {
        assert!(has_key(Some(&json!({ "pubkey": "dW50cnVzdGVk" }))));
        assert!(!has_key(Some(&json!({ "pubkey": "" }))));
        assert!(!has_key(Some(&json!({ "pubkey": "  " }))));
        assert!(!has_key(Some(&json!({}))));
        assert!(!has_key(None));
    }

    #[test]
    fn the_progress_line_changes_once_per_tenth_of_a_megabyte() {
        let mut meter = Meter::default();
        let total = Some(9_800_000);

        assert_eq!(
            meter.add(100_000, total).as_deref(),
            Some("Downloading: 0.1 of 9.8 MB")
        );
        assert_eq!(meter.add(16_000, total), None);
        assert_eq!(
            meter.add(100_000, total).as_deref(),
            Some("Downloading: 0.2 of 9.8 MB")
        );

        let mut no_size = Meter::default();
        assert_eq!(
            no_size.add(2_500_000, None).as_deref(),
            Some("Downloading: 2.5 MB")
        );
    }

    #[test]
    fn plugin_errors_read_as_reasons() {
        let reason = |e: PluginError| UpdateError::from(e).to_string();

        assert_eq!(
            reason(PluginError::ReleaseNotFound),
            "GitHub has no update information for Cerberus yet"
        );
        assert_eq!(
            reason(PluginError::Network(
                "Download request failed with status: 404 Not Found".to_owned()
            )),
            "couldn't reach GitHub (Download request failed with status: 404 Not Found)"
        );
        assert_eq!(
            reason(PluginError::TargetsNotFound(vec![
                "linux-x86_64".to_owned()
            ])),
            "the update has no download for this system"
        );
        assert!(
            reason(PluginError::MissingSignedVersion)
                .starts_with("the download failed its signature check, so nothing was installed. ")
        );
    }

    fn sources(dir: &Path, found: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).unwrap().map(Result::unwrap) {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, found);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                found.push((name, std::fs::read_to_string(&path).unwrap()));
            }
        }
    }

    // Only these commands ask GitHub: the button's, and the one on start, which `start_step` holds to the user's yes.
    #[test]
    fn only_the_update_commands_reach_the_updater() {
        let mut found = Vec::new();
        sources(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut found,
        );
        let reaching: Vec<&str> = found
            .iter()
            .filter(|(_, source)| {
                source.contains("UpdaterExt") || source.contains("updater_builder")
            })
            .map(|(name, _)| name.as_str())
            .collect();

        assert_eq!(reaching, ["update.rs"]);
    }

    #[test]
    fn the_webview_has_no_updater_permission_and_the_endpoint_is_this_repos_releases() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let capabilities = std::fs::read_to_string(root.join("capabilities/default.json")).unwrap();
        let config: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(root.join("tauri.conf.json")).unwrap())
                .unwrap();
        let updater = &config["plugins"]["updater"];

        assert!(!capabilities.contains("updater:"));
        assert_eq!(
            updater["endpoints"],
            json!([
                "https://github.com/Amritesh-878/Cerberus/releases/latest/download/latest.json"
            ])
        );
        assert_eq!(updater.get("dangerousInsecureTransportProtocol"), None);
        assert_eq!(updater["requireSignedVersion"], json!(true));
    }
}
