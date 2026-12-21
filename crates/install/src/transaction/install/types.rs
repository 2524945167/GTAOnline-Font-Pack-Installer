use std::{collections::BTreeMap, path::PathBuf};

use engine::{
    compose::ComposeTimings,
    kit::{Kit, Locale},
};
use rage::rpf::CrashPoint;
use serde_json::Value;

use super::super::timings::TransactionTimings;
use crate::cache::CacheStats;

/// Progress event emitted during an installation transaction for UI or CLI reporting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallProgress {
    pub stage: &'static str,
    pub message: String,
    pub percent: Option<u8>,
}

/// Request payload for `install` (maps 1:1 to `/api/install` and CLI `--install`).
#[derive(Debug, Clone)]
pub struct InstallRequest {
    pub home_dir: PathBuf,
    pub game_dir: PathBuf,
    pub kit_ids: Vec<String>,
    pub extra_kits: Vec<Kit>,
    pub params: BTreeMap<String, Value>,
    pub locale: Locale,
    pub vanilla_dir: Option<PathBuf>,
    pub key_container: Option<PathBuf>,
    pub product_version: Option<String>,
    pub skip_process_check: bool,
    pub verify_game_files: bool,
    pub crash_point: Option<CrashPoint>,
}

/// Result returned after a successful installation transaction.
#[derive(Debug, Clone)]
pub struct InstallOutcome {
    pub unchanged: bool,
    pub incremental: bool,
    pub incremental_fallback: Option<String>,
    pub update2_reused: bool,
    pub update2_generated: bool,
    pub recovered_journal: bool,
    pub installed_ids: Vec<String>,
    pub warnings: Vec<String>,
    pub readback_problems: Vec<(String, usize)>,
    pub cache_stats: CacheStats,
    pub timings: ComposeTimings,
    pub transaction_timings: TransactionTimings,
}
