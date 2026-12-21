use std::time::Instant;

#[derive(Debug, Clone, Copy, Default)]
pub struct TransactionTimings {
    pub process_and_recovery_ms: u64,
    pub prepare_ms: u64,
    pub reuse_check_ms: u64,
    pub baseline: BaselineTimings,
    pub compose_setup_ms: u64,
    pub font_schedule_ms: u64,
    pub commit: CommitTimings,
    pub cleanup_ms: u64,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct BaselineTimings {
    pub exe_ms: u64,
    pub game_assets_ms: u64,
    pub backups_ms: u64,
    pub state_ms: u64,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CommitTimings {
    pub state_ms: u64,
    pub root_files_ms: u64,
    pub place_update_ms: u64,
    pub place_update2_ms: u64,
    pub place_cache_ms: u64,
    pub save_layout_ms: u64,
}

pub(crate) fn elapsed_ms(start: Instant) -> u64 {
    start.elapsed().as_millis() as u64
}

pub(crate) fn measure<T>(elapsed: &mut u64, run: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let result = run();
    *elapsed += elapsed_ms(start);
    result
}
