use std::{
    collections::BTreeMap,
    env,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::manifest::{DEFAULT_PUBLIC_KEY_B64, DEFAULT_REPO, DEFAULT_VERSION, Manifest};

/// Default connect/header timeout (20 seconds, matching Node `CONNECT_TIMEOUT191`).
pub const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(20);

/// Default body idle read timeout (25 seconds, matching Node `BODY_IDLE_TIMEOUT191`).
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(25);

/// Default retry backoff delays (1s, 2s, 4s, matching Node `RETRY_DELAYS191`).
pub const DEFAULT_RETRY_DELAYS: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
];

/// Default progress callback throttle interval (~120 ms).
pub const DEFAULT_PROGRESS_INTERVAL: Duration = Duration::from_millis(120);

/// Callback invoked whenever the updater state transitions or download progress ticks.
pub type StateCallback = Arc<dyn Fn(&UpdateStatus) + Send + Sync>;

/// Starts the updated exe; `false` when it did not stay up.
pub trait RestartLauncher: Send + Sync {
    fn launch_restart(&self, gui_exe: &Path) -> bool;
}

/// Configuration for `Updater::new`.
pub struct UpdateConfig {
    pub home: PathBuf,
    pub gui_exe: Option<PathBuf>,
    pub current_version: String,
    pub repo: String,
    pub public_key_b64: String,
    pub base_url: Option<String>,
    pub connect_timeout: Duration,
    pub idle_timeout: Duration,
    pub retry_delays: Vec<Duration>,
    pub progress_interval: Duration,
    pub on_state: Option<StateCallback>,
    pub restart_launcher: Option<Arc<dyn RestartLauncher>>,
}

impl UpdateConfig {
    /// Creates a production-ready config rooted at `home`, reading `RUST_UPDATE_BASE` if set.
    pub fn new(home: impl Into<PathBuf>, gui_exe: Option<PathBuf>) -> Self {
        let env_base = env::var("RUST_UPDATE_BASE")
            .ok()
            .filter(|v| !v.trim().is_empty());
        Self {
            home: home.into(),
            gui_exe,
            current_version: DEFAULT_VERSION.to_string(),
            repo: DEFAULT_REPO.to_string(),
            public_key_b64: DEFAULT_PUBLIC_KEY_B64.to_string(),
            base_url: env_base,
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
            retry_delays: DEFAULT_RETRY_DELAYS.to_vec(),
            progress_interval: DEFAULT_PROGRESS_INTERVAL,
            on_state: None,
            restart_launcher: None,
        }
    }

    pub fn resolved_base_url(&self) -> String {
        let raw = self.base_url.clone().unwrap_or_else(|| {
            format!("https://github.com/{}/releases/latest/download/", self.repo)
        });
        if raw.ends_with('/') {
            raw
        } else {
            format!("{raw}/")
        }
    }

    pub fn allow_http(&self) -> bool {
        self.base_url.is_some()
    }
}

/// Lifecycle phase of the updater state machine, matching Node `update-1914.js`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdatePhase {
    Idle,
    Checking,
    None,
    Available,
    Downloading,
    Error,
    Ready,
    Applying,
    Restarting,
}

/// Download byte progress and smoothed speed in bytes/sec.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DownloadProgress {
    pub done: u64,
    pub total: u64,
    pub speed: f64,
}

/// Externally visible updater state serialized identically to Node `pub()`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdateStatus {
    pub state: UpdatePhase,
    pub current: String,
    pub repo: String,
    pub retrying: bool,
    pub required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<BTreeMap<String, Vec<String>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exe: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<DownloadProgress>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(rename = "where", skip_serializing_if = "Option::is_none")]
    pub where_failed: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restart: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

impl UpdateStatus {
    pub fn idle(current: String, repo: String) -> Self {
        Self {
            state: UpdatePhase::Idle,
            current,
            repo,
            retrying: false,
            required: false,
            latest: None,
            notes: None,
            date: None,
            tag: None,
            checked: None,
            files: None,
            bytes: None,
            exe: None,
            progress: None,
            error: None,
            where_failed: None,
            restart: None,
            version: None,
        }
    }

    pub(crate) fn apply_manifest_info(&mut self, manifest: &Manifest) {
        self.latest = Some(manifest.version.clone());
        self.notes = Some(manifest.notes.clone());
        self.date = manifest.date.clone();
        self.required = manifest.required;
        self.tag = Some(
            manifest
                .tag
                .clone()
                .unwrap_or_else(|| format!("v{}", manifest.version)),
        );
        self.checked = Some(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64),
        );
    }
}
