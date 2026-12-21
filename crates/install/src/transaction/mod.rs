//! Installation transactions, crash-recovery journal, loose root-file sync, reuse cache, and restore.

mod commit;
mod external;
mod install;
mod journal;
mod restore;
mod reuse;
pub(crate) mod root;
mod targets;
pub(crate) mod timings;

pub(crate) use commit::load_keys;
pub use install::{InstallOutcome, InstallProgress, InstallRequest, install};
pub use journal::{
    IncrementalJournal, JournalRpfCache, UPDATE_LAYOUT_VERSION, UpdateLayoutFile,
    finish_incremental, journal_path, keep_rpf_cache, layout_path, load_valid_update_layout,
    recover_incremental, remove_update_layout, save_update_layout, write_incremental_journal,
};
pub use restore::{RestoreOutcome, RestoreRequest, restore};
pub use reuse::{
    DEFAULT_PRODUCT_VERSION, INSTALL_REUSE_VERSION, compute_inputs_key, compute_outputs_stamps,
    is_install_unchanged,
};
pub use root::{place_file, sync_root_files};
pub use timings::{BaselineTimings, CommitTimings, TransactionTimings};

pub(crate) fn check_game_not_running(skip: bool) -> Result<(), crate::error::InstallError> {
    if !skip && crate::process::ProcessChecker::default().is_game_running_fresh() {
        return Err(crate::error::InstallError::GameRunning(vec![
            crate::game::GAME_EXE_NAME.to_owned(),
        ]));
    }
    Ok(())
}
