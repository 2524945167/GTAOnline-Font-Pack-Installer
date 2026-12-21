//! The state object the window renders (`Ce` in Node). Same fields as Node except `appVersion`.

use engine::kit::LocalizedText;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
};

use engine::kit::{self, Kit, Locale, Ordered};
use install::{DetectedInstall, InstallStatus, ResolvedLanguage};
use serde::Serialize;
use serde_json::{Value, json};

use super::{Backend, Job, Reply, raw};

/// Bumps `metadataRevision` whenever kits or `features.json` change, as Node does on re-reading them.
#[derive(Default)]
pub(super) struct MetadataStamp {
    hash: Option<u64>,
    revision: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct State {
    version: &'static str,
    app_version: &'static str,
    build: &'static str,
    language: &'static str,
    language_mode: &'static str,
    verify_game_files: bool,
    /// The backup is the player's pre-existing files rather than vanilla, so restoring returns to them.
    backup_custom: bool,
    /// Id of the authorization token, when this home has one.
    license: Option<String>,
    /// Installed kits that need red mode or a token, while this home has neither.
    locked: Vec<String>,
    red_mode: bool,
    /// The next install adds the session lock.
    session_lock: bool,
    test: bool,
    kits_dir: String,
    features: Option<Ordered>,
    features_error: Option<String>,
    metadata_revision: u64,
    game: Value,
    keys: Value,
    backup: Value,
    detected: DetectedInstall,
    selection: Vec<String>,
    params: BTreeMap<String, Value>,
    font_custom_installed: Option<Value>,
    kits: Vec<Value>,
    job: Option<Job>,
    pending: Option<Value>,
    assoc: Value,
    notice: Option<String>,
}

impl Backend {
    pub fn state(&self) -> Reply {
        let (language, verify_game_files) = install::load_settings(self.home());
        let locale = Locale::parse(language.language.as_str()).unwrap_or_default();
        let kits = self.kits()?;
        let license = install::load_license(self.home()).map(|l| l.id);
        let saved = install::load_state(&self.backup_dir());
        let game_dir = self.lock().game_dir.clone();
        let game_ok = game_dir.as_deref().is_some_and(install::has_game_exe);
        let mut detected = self.detect(game_dir.as_deref().filter(|_| game_ok), &saved);
        migrate_installed(&kits, &mut detected);
        let selection = kit::select_gui(&kits, &detected.installed)
            .into_iter()
            .map(|k| k.id.clone())
            .collect();
        let mut params = saved.params.clone();
        params.extend(detected.params.clone().unwrap_or_default());
        let (features, features_error) =
            kit::features_for_ui(&self.home().join("features.json"), &kits, locale);
        let placement_layout = self.placement_layout(&kits);
        let (update_ok, cache_ok) = install::backup_summary(&self.backup_dir(), &saved);
        // Each guard must end before the next lookup locks again.
        let pending = self.lock().pending.as_ref().map(|p| p.info.clone());
        let notice = self.lock().notice.take();
        let state = State {
            version: kit::INSTALLER_COMPAT_VERSION,
            app_version: update::DEFAULT_VERSION,
            build: install::GAME_BUILD,
            language: language.language.as_str(),
            language_mode: mode(&language),
            verify_game_files,
            backup_custom: !saved.base_vanilla.is_empty(),
            locked: locked(&detected.installed, install::unlocked(self.home())),
            red_mode: install::load_red_mode(self.home()),
            session_lock: install::needs_session_lock(self.home()),
            license,
            test: false,
            kits_dir: self.kits_dir().display().to_string(),
            metadata_revision: self.metadata_revision(&kits, features.as_ref()),
            features,
            features_error,
            game: self.game_info(game_dir.as_deref(), game_ok, &saved),
            keys: json!({ "ok": self.keys().is_ok(), "dirs": [], "files": install::KEY_FILES }),
            backup: json!({ "update.rpf": update_ok, "rpf.cache": cache_ok }),
            font_custom_installed: self
                .font_custom_installed(&detected.installed, detected.params.as_ref()),
            detected,
            selection,
            params,
            kits: kits
                .iter()
                .map(|k| self.kit_entry(k, locale, placement_layout.as_ref()))
                .collect(),
            job: self.jobs.snapshot(),
            pending,
            assoc: self.assoc_status(),
            notice,
        };
        raw(&state)
    }

    /// The pages kits can be placed on; read only when one asks for a place.
    fn placement_layout(&self, kits: &[Kit]) -> Option<kit::Features> {
        kits.iter().find(|kit| kit.placement.is_some())?;
        let raw = fs::read_to_string(self.home().join("features.json")).ok()?;
        serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok()
    }

    fn game_info(&self, dir: Option<&Path>, ok: bool, saved: &install::InstallerState) -> Value {
        json!({
            "dir": dir.map(|d| d.display().to_string()),
            "ok": ok,
            "exe": if ok { self.exe_status(dir, saved) } else { "missing" },
            "running": self.process.is_game_running_cached(),
            "steam": self.steam.as_ref().map(|d| d.display().to_string()),
        })
    }

    /// `Jn`: what is installed in the game directory; `missing` without one.
    pub(super) fn detect(
        &self,
        game_dir: Option<&Path>,
        saved: &install::InstallerState,
    ) -> DetectedInstall {
        let Some(game_dir) = game_dir else {
            return DetectedInstall {
                status: InstallStatus::Missing,
                installed: Vec::new(),
                source: None,
                versions: None,
                params: None,
                by: None,
                time: None,
            };
        };
        // A running install keeps its journal on disk while it appends; only a journal left with
        // no task running is a crash leftover. Node never hits this because its append blocks
        // every request.
        if !self.jobs.running()
            && install::journal_path(&self.backup_dir()).exists()
            && !self.process.is_game_running_fresh()
        {
            let _ = install::recover_incremental(&self.backup_dir());
        }
        install::detect_installation_with_marker(
            game_dir,
            &self.backup_dir(),
            Some(saved),
            |path, stamp| self.cached_marker(path, stamp),
        )
    }

    fn cached_marker(
        &self,
        path: &Path,
        stamp: install::FileStamp,
    ) -> Option<install::InstallMarker> {
        if let Some((last_path, last_stamp, marker)) = &self.lock().marker
            && last_path == path
            && *last_stamp == stamp
        {
            return marker.clone();
        }
        let keys = self.keys().ok();
        let marker = install::read_install_marker(path, keys.clone());
        if marker.is_some() || keys.is_some() {
            self.lock().marker = Some((path.to_owned(), stamp, marker.clone()));
        }
        marker
    }

    fn kit_entry(&self, kit: &Kit, locale: Locale, layout: Option<&kit::Features>) -> Value {
        let placement_problem = kit
            .placement
            .as_ref()
            .and_then(|position| position.problem(layout));
        json!({
            "id": kit.id,
            "name": kit.resolve_name(locale),
            "desc": (kit.desc != LocalizedText::Missing).then(|| kit.resolve_desc(locale)),
            "version": kit.version,
            "group": kit.group,
            "order": kit.order,
            "required": kit.required,
            "external": kit.external,
            "exclusive": kit.exclusive,
            "conflicts": kit.conflicts,
            "shell": kit.is_shell(),
            "default": kit.default,
            "params": kit::params_for_ui(kit, locale),
            "problem": kit.problem.as_ref().or(placement_problem.as_ref()),
            "placementProblem": placement_problem,
            "format": kit.format,
            "autoInstall": kit.auto_install,
            "placement": kit.placement,
            "tags": kit.tags,
            "online": kit.online,
            "size": self.kit_size(kit),
        })
    }

    fn kit_size(&self, kit: &Kit) -> u64 {
        if let Some(size) = self.lock().sizes.get(&kit.id) {
            return *size;
        }
        let size = dir_size(&kit.dir);
        self.lock().sizes.insert(kit.id.clone(), size);
        size
    }

    fn metadata_revision(&self, kits: &[Kit], features: Option<&Ordered>) -> u64 {
        let mut hasher = DefaultHasher::new();
        format!("{kits:?}").hash(&mut hasher);
        serde_json::to_string(&features)
            .unwrap_or_default()
            .hash(&mut hasher);
        let hash = hasher.finish();
        let mut inner = self.lock();
        if inner.metadata.hash != Some(hash) {
            inner.metadata.hash = Some(hash);
            inner.metadata.revision += 1;
        }
        inner.metadata.revision
    }

    /// The installed custom-font recipe and which of its imported fonts are gone (`fontCustomApplied191`).
    fn font_custom_installed(
        &self,
        installed: &[String],
        params: Option<&BTreeMap<String, Value>>,
    ) -> Option<Value> {
        let recipe = params?.get("font_custom")?;
        if !installed.iter().any(|id| id == "base-custom") {
            return None;
        }
        let font_ids = recipe_font_ids(recipe);
        let imported: BTreeSet<String> = features::font_custom::list_imports(&self.backup_dir())
            .into_iter()
            .map(|f| f.font_id)
            .collect();
        let missing: Vec<&String> = font_ids
            .iter()
            .filter(|id| !imported.contains(*id))
            .collect();
        Some(json!({ "recipe": recipe, "fontIds": font_ids, "missingFontIds": missing }))
    }
}

fn locked(installed: &[String], unlocked: bool) -> Vec<String> {
    installed
        .iter()
        .filter(|id| !unlocked && install::is_restricted(id))
        .cloned()
        .collect()
}

/// Applies `replaces` migrations and fills versions for migrated kits (`Kn` and the loop in `Ce`).
fn migrate_installed(kits: &[Kit], detected: &mut DetectedInstall) {
    if detected.installed.is_empty() {
        return;
    }
    detected.installed = kit::migrate_replaces(kits, &detected.installed);
    for kit in kits
        .iter()
        .filter(|k| !k.replaces.is_empty() && detected.installed.contains(&k.id))
    {
        let versions = detected.versions.get_or_insert_with(BTreeMap::new);
        versions.entry(kit.id.clone()).or_insert(kit.version);
    }
}

pub(super) fn recipe_font_ids(recipe: &Value) -> Vec<String> {
    let mut ids = BTreeSet::new();
    if let Some(Value::Object(positions)) = recipe.get("positions") {
        for choice in positions.values() {
            if let Some(id) = choice.get("fontId").and_then(Value::as_str)
                && is_font_id(id)
            {
                ids.insert(id.to_owned());
            }
        }
    }
    ids.into_iter().collect()
}

fn is_font_id(id: &str) -> bool {
    id.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

fn mode(language: &ResolvedLanguage) -> &'static str {
    match language.language_mode {
        install::LanguageMode::Auto => "auto",
        install::LanguageMode::Manual => "manual",
    }
}

fn dir_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir).map_or(0, |entries| {
        entries
            .flatten()
            .map(|e| match e.file_type() {
                Ok(t) if t.is_dir() => dir_size(&e.path()),
                Ok(t) if t.is_file() => e.metadata().map_or(0, |m| m.len()),
                _ => 0,
            })
            .sum()
    })
}
