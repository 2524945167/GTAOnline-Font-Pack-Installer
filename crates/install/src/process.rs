use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

use crate::game::GAME_EXE_NAME;

/// Default UI polling cache TTL matching Node `runningUi191` (~750 ms).
pub const PROCESS_CACHE_TTL: Duration = Duration::from_millis(750);

const LAUNCHER_NAMES: &[&str] = &["launcher.exe", "launcherpatcher.exe", "rockstarservice.exe"];
const PLAY_GTAV_NAMES: &[&str] = &["playgtav.exe"];
const BATTLEYE_NAMES: &[&str] = &["beservice.exe", "beservice_x64.exe", "gta5_enhanced_be.exe"];

/// Extended snapshot of game and companion processes for clearer user prompts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelatedProcesses {
    pub game: bool,
    pub launcher: bool,
    pub play_gtav: bool,
    pub battleye: bool,
    pub matched: Vec<String>,
}

impl RelatedProcesses {
    pub fn any_running(&self) -> bool {
        self.game || self.launcher || self.play_gtav || self.battleye
    }
}

struct CachedRunState {
    system: System,
    last_check: Option<Instant>,
    game_running: bool,
}

/// Safe-Rust process inspector backed by `sysinfo`, providing both 750 ms cached UI checks
/// (`runningUi191`) and fresh pre-install checks (`Mr`) plus companion-process detection.
pub struct ProcessChecker {
    ttl: Duration,
    inner: Mutex<CachedRunState>,
}

impl Default for ProcessChecker {
    fn default() -> Self {
        Self::new(PROCESS_CACHE_TTL)
    }
}

impl ProcessChecker {
    pub fn new(ttl: Duration) -> Self {
        Self {
            ttl,
            inner: Mutex::new(CachedRunState {
                system: System::new(),
                last_check: None,
                game_running: false,
            }),
        }
    }

    /// Returns whether `GTA5_Enhanced.exe` is running, caching results for `ttl` (~750 ms).
    pub fn is_game_running_cached(&self) -> bool {
        let Ok(mut state) = self.inner.lock() else {
            return false;
        };
        let now = Instant::now();
        if let Some(prev) = state.last_check
            && now.duration_since(prev) <= self.ttl
        {
            return state.game_running;
        }
        let running = refresh_and_scan(&mut state.system).game;
        state.last_check = Some(now);
        state.game_running = running;
        running
    }

    /// Immediately refreshes process table and checks whether `GTA5_Enhanced.exe` is running (`Mr`).
    pub fn is_game_running_fresh(&self) -> bool {
        let Ok(mut state) = self.inner.lock() else {
            return false;
        };
        let running = refresh_and_scan(&mut state.system).game;
        state.last_check = Some(Instant::now());
        state.game_running = running;
        running
    }

    /// Immediately inspects game, Rockstar Launcher, PlayGTAV, and BattlEye service processes.
    pub fn check_related_processes(&self) -> RelatedProcesses {
        let Ok(mut state) = self.inner.lock() else {
            return RelatedProcesses::default();
        };
        let snapshot = refresh_and_scan(&mut state.system);
        state.last_check = Some(Instant::now());
        state.game_running = snapshot.game;
        snapshot
    }
}

fn refresh_and_scan(system: &mut System) -> RelatedProcesses {
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let names = system
        .processes()
        .values()
        .map(|proc| proc.name().to_string_lossy().into_owned());
    classify_process_names(names)
}

/// Pure classifier over process image names (exposed for deterministic unit testing).
pub fn classify_process_names<I, S>(names: I) -> RelatedProcesses
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut out = RelatedProcesses::default();
    let game_lower = GAME_EXE_NAME.to_ascii_lowercase();

    for raw in names {
        let name = raw.as_ref();
        let lower = name.to_ascii_lowercase();
        let mut hit = false;
        if lower == game_lower {
            out.game = true;
            hit = true;
        }
        if LAUNCHER_NAMES.contains(&lower.as_str()) {
            out.launcher = true;
            hit = true;
        }
        if PLAY_GTAV_NAMES.contains(&lower.as_str()) {
            out.play_gtav = true;
            hit = true;
        }
        if BATTLEYE_NAMES.contains(&lower.as_str()) {
            out.battleye = true;
            hit = true;
        }
        if hit && !out.matched.iter().any(|m| m.eq_ignore_ascii_case(name)) {
            out.matched.push(name.to_string());
        }
    }
    out.matched.sort();
    out
}
