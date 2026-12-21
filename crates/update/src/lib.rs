//! Release manifests, signature verification, resumable downloads, and atomic updates.
//! No workspace dependencies. Only app and cli consume this crate.

mod apply;
mod cache;
mod download;
mod error;
mod http;
mod license;
mod manifest;
mod progress;
mod proxy;
mod state;
mod updater;

pub use apply::{AFTER_UPDATE, DirectLauncher, wait_for_previous};
pub use error::UpdateError;
pub use license::License;
pub use manifest::{
    DEFAULT_PUBLIC_KEY_B64, DEFAULT_REPO, DEFAULT_VERSION, Manifest, ManifestFile,
    compare_versions, decode_spki_public_key, encode_spki_public_key, is_safe_rel_path,
    is_valid_sha256, is_valid_version, parse_and_validate_manifest, resolve_home_path,
    resolve_target_path, sha256_bytes, sha256_file, verify_manifest_signature,
};
pub use state::{
    DEFAULT_CONNECT_TIMEOUT, DEFAULT_IDLE_TIMEOUT, DEFAULT_PROGRESS_INTERVAL, DEFAULT_RETRY_DELAYS,
    DownloadProgress, RestartLauncher, StateCallback, UpdateConfig, UpdatePhase, UpdateStatus,
};
pub use updater::Updater;
