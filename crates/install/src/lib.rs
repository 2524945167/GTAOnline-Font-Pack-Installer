//! Game discovery, state persistence, baseline verification, installation transactions,
//! incremental append & crash recovery, reuse cache, restore, and `.gtakit` import.

mod baseline;
mod cache;
mod catalog;
mod detect;
mod error;
mod game;
mod import;
mod io;
mod license;
mod process;
mod settings;
mod state;
pub mod studio;
mod transaction;

pub use baseline::{
    BaselineInputs, backup_summary, ensure_vanilla_backups, hash_file_sha256, hash_files_parallel,
    validate_font_baseline,
};
pub use cache::{CacheStats, DEFAULT_CACHE_MAX_BYTES, DiskCache};
pub use catalog::{KEY_FILES, kit_text, load_keys, load_kits};
pub use detect::{
    DetectSource, DetectedInstall, InstallMarker, InstallStatus, MARKER_NAME, MarkerKit,
    detect_installation, detect_installation_with_marker, read_install_marker,
};
pub use engine::baseline::{
    FileIdentity, FileStamp, FontBaselineCache, GAME_BUILD, VANILLA_ASSETS, VanillaAsset,
    floor_unix_millis,
};
pub use error::InstallError;
pub use game::{
    ExeCheckResult, GAME_EXE_NAME, GAME_EXE_SHAS, GAME_EXE_SIZE, cached_game_exe_matches,
    detect_steam_game_dir, has_game_exe, normalize_game_dir, parse_steam_library_paths,
    resolve_game_dir, verify_game_exe, verify_game_exe_cached,
};
pub use import::{
    GtakitPreview, ImportOutcome, ImportProgress, LARGE_STORED_THRESHOLD, PatchImportOutcome,
    PatchImportRequest, apply_gtakit_patch, import_gtakit, inspect_gtakit,
};
pub use io::{write_bytes_durably, write_json_durably};
pub use license::{
    LICENSE_FILE, SESSION_LOCK, is_restricted, load_license, needs_session_lock, unlocked,
};
pub use process::{PROCESS_CACHE_TTL, ProcessChecker, RelatedProcesses, classify_process_names};
pub use rage::rpf::CrashPoint;
pub use settings::{
    Language, LanguageChoice, LanguageMode, ResolvedLanguage, language_from_locale_tag,
    load_language, load_red_mode, load_settings, set_language, set_red_mode, system_language,
    update_settings,
};
pub use state::{
    GameAssetRecord, InstallCacheState, InstallerState, RootManagedState, Update2CacheRecord,
    load_state, load_state_file, save_state,
};
pub use transaction::{
    BaselineTimings, CommitTimings, DEFAULT_PRODUCT_VERSION, INSTALL_REUSE_VERSION,
    IncrementalJournal, InstallOutcome, InstallProgress, InstallRequest, JournalRpfCache,
    RestoreOutcome, RestoreRequest, TransactionTimings, UPDATE_LAYOUT_VERSION, UpdateLayoutFile,
    compute_inputs_key, compute_outputs_stamps, finish_incremental, install, is_install_unchanged,
    journal_path, keep_rpf_cache, layout_path, load_valid_update_layout, place_file,
    recover_incremental, remove_update_layout, restore, save_update_layout, sync_root_files,
    write_incremental_journal,
};
