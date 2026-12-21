//! Everything behind the window's commands, independent of Tauri so it can be tested directly.
//! Each command method only parses its body, calls install/features/update and shapes the reply.

mod catalogs;
mod dispatch;
mod exe;
mod fonts;
mod game;
mod jobs;
mod kits;
mod state;
mod studio;
mod updates;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, Weak},
};

use install::ProcessChecker;
use rage::crypto::NgKeys;
use serde::Serialize;
use serde_json::{Value, value::RawValue};

pub use jobs::{Job, Jobs};

const RUNNING_POLL: std::time::Duration = std::time::Duration::from_millis(1500);
pub use kits::Pending;

/// Raw JSON reply; keeps the key order of `features.json` that a `serde_json::Value` would sort.
pub type Reply = Result<Box<RawValue>, String>;

/// What the backend needs from the window shell.
pub trait Host: Send + Sync {
    fn emit(&self, event: &str, payload: Box<RawValue>);
    /// Native open-file dialog; `None` when cancelled.
    fn pick_file(
        &self,
        title: &str,
        filter: &str,
        extensions: &[&str],
        start: Option<&Path>,
    ) -> Option<PathBuf>;
    fn pick_files(&self, _title: &str, _filter: &str, _extensions: &[&str]) -> Vec<PathBuf> {
        Vec::new()
    }
    fn save_file(
        &self,
        _title: &str,
        _default_name: &str,
        _extensions: &[&str],
    ) -> Option<PathBuf> {
        None
    }
    fn open_path(&self, path: &Path);
    fn open_url(&self, url: &str);
    /// Closes the app so an applied update can restart it.
    fn quit(&self);
}

/// Where the installer keeps its data and how it was started.
#[derive(Debug, Clone)]
pub struct Options {
    pub home: PathBuf,
    /// The window executable; `None` in development, which disables file association and restart.
    pub gui_exe: Option<PathBuf>,
    /// File holding the NG keys, when not next to `home`.
    pub key_container: Option<PathBuf>,
    pub vanilla_dir: Option<PathBuf>,
    /// `.gtakit` passed on the command line.
    pub open_file: Option<PathBuf>,
    pub check_updates: bool,
}

#[derive(Default)]
struct Inner {
    game_dir: Option<PathBuf>,
    pending: Option<Pending>,
    notice: Option<String>,
    exe: exe::ExeCheck,
    marker: Option<(PathBuf, install::FileStamp, Option<install::InstallMarker>)>,
    assoc: Option<Value>,
    sizes: HashMap<String, u64>,
    uploads: Vec<PathBuf>,
    metadata: state::MetadataStamp,
    keys: Option<Arc<NgKeys>>,
    /// Kept for the whole session: it caches the opened backup archive and donor fonts, so only
    /// the first preview pays for reading them.
    font: Option<Arc<features::font_custom::FontCustom>>,
}

pub struct Backend {
    me: Weak<Backend>,
    options: Options,
    host: Arc<dyn Host>,
    steam: Option<PathBuf>,
    inner: Mutex<Inner>,
    jobs: Jobs,
    glyphs: Mutex<features::StyleGlyphs>,
    process: ProcessChecker,
    updater: Option<update::Updater>,
}

impl Backend {
    pub fn new(options: Options, host: Arc<dyn Host>) -> Arc<Self> {
        // Rebuilding from components gives one separator style, as Node's `path.resolve` does.
        let options = Options {
            home: options.home.components().collect(),
            ..options
        };
        let steam = install::detect_steam_game_dir();
        let saved = install::load_state(&options.home.join("backup")).game_dir;
        let game_dir = saved.map(PathBuf::from).or_else(|| steam.clone());
        let updater = updates::create(&options, &host);
        let backend = Arc::new_cyclic(|me| Self {
            me: me.clone(),
            steam,
            inner: Mutex::new(Inner {
                game_dir,
                ..Inner::default()
            }),
            jobs: Jobs::default(),
            glyphs: Mutex::default(),
            process: ProcessChecker::new(std::time::Duration::from_millis(750)),
            updater,
            host,
            options,
        });
        if let Some(file) = backend.options.open_file.clone()
            && let Err(error) = backend.set_pending(&file, false)
        {
            backend.lock().notice = Some(error);
        }
        if backend.options.check_updates {
            let _ = backend.update_run();
        }
        watch_running(&backend);
        fonts::warm_fonts(&backend);
        backend
    }

    pub fn home(&self) -> &Path {
        &self.options.home
    }
    fn kits_dir(&self) -> PathBuf {
        self.options.home.join("kits")
    }
    fn backup_dir(&self) -> PathBuf {
        self.options.home.join("backup")
    }
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// True while an install, restore, import or custom-font task runs; the window must stay open.
    pub fn busy(&self) -> bool {
        self.jobs.running() || self.jobs.font_busy()
    }

    fn emit<T: Serialize>(&self, event: &str, payload: &T) {
        if let Ok(raw) = raw(payload) {
            self.host.emit(event, raw);
        }
    }

    /// Pushes a fresh `state` event; a failure goes out as `fatal`, like the Node event stream.
    fn push_state(&self) {
        match self.state() {
            Ok(state) => self.host.emit("state", state),
            Err(error) => self.emit("fatal", &error),
        }
    }

    fn keys(&self) -> Result<Arc<NgKeys>, String> {
        if let Some(keys) = self.lock().keys.clone() {
            return Ok(keys);
        }
        let keys = install::load_keys(&self.options.home, self.options.key_container.as_deref())
            .map_err(|e| e.to_string())?;
        self.lock().keys = Some(keys.clone());
        Ok(keys)
    }

    fn kits(&self) -> Result<Vec<engine::kit::Kit>, String> {
        install::load_kits(&self.kits_dir()).map_err(|e| e.to_string())
    }
}

/// Pushes a new state when the game starts or stops, so the window can lock or unlock installing.
fn watch_running(backend: &Arc<Backend>) {
    let weak = Arc::downgrade(backend);
    std::thread::spawn(move || {
        let mut last = None;
        while let Some(backend) = weak.upgrade() {
            let running = backend.process.is_game_running_fresh();
            if last.is_some_and(|was| was != running) {
                backend.push_state();
            }
            last = Some(running);
            drop(backend);
            std::thread::sleep(RUNNING_POLL);
        }
    });
}

/// Serializes a reply body.
pub fn raw<T: Serialize + ?Sized>(value: &T) -> Reply {
    serde_json::value::to_raw_value(value).map_err(|e| e.to_string())
}

fn empty() -> Reply {
    raw(&serde_json::json!({}))
}

fn str_field<'a>(body: &'a Value, name: &str) -> Option<&'a str> {
    body.get(name).and_then(Value::as_str)
}
