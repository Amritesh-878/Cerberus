//! Updates from this repo's GitHub releases, checked only when the user presses Check for updates.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, State};
use tauri_plugin_updater::{Error as PluginError, Update, UpdaterExt};

use crate::blocking::blocking;
use crate::cli_link;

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
    #[error("the download failed its signature check, so nothing was installed. {0}")]
    Signature(String),
    #[error("the update has no download for this system")]
    NoDownload,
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
    wound_down: Arc<AtomicBool>,
    installing: AtomicBool,
}

/// Held from the download to the restart, so a reopened Accounts can't start a second install over the first.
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
        *self.update.lock().unwrap_or_else(PoisonError::into_inner) = update;
    }

    fn get(&self) -> Option<Update> {
        self.update
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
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
    let update = updater.check().await?;
    let answer = checked(
        update
            .as_ref()
            .map(|u| (u.version.as_str(), u.body.as_deref())),
    );
    found.keep(update);
    Ok(answer)
}

#[tauri::command]
pub async fn update_install(
    app: AppHandle,
    found: State<'_, Found>,
    progress: Channel<String>,
) -> Result<(), UpdateError> {
    let installing = found.start_install()?;
    let update = found.get().ok_or(UpdateError::NotChecked)?;
    let mut meter = Meter::default();
    // A closed page only loses the progress line; the update goes on.
    let bytes = update
        .download(
            |chunk, total| {
                if let Some(line) = meter.add(chunk, total) {
                    let _ = progress.send(line);
                }
            },
            || {},
        )
        .await?;
    let _ = progress.send("Installing…".to_owned());
    let installed = blocking(move || update.install(bytes)).await;
    match installed {
        Ok(()) => {
            installing.keep();
            app.request_restart();
            Ok(())
        }
        Err(e) => {
            // The tabs already ended for an installer that then failed to start, so the old version starts again to bring them back.
            if found.wound_down.load(Ordering::SeqCst) {
                installing.keep();
                app.request_restart();
            }
            Err(e.into())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use serde_json::json;

    use super::*;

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

    // The check is the user's button alone: nothing at start or on a timer may build an updater.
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
