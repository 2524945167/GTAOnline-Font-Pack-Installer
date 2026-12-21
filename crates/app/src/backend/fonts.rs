//! Custom-font requests (`fontCustomRoutes191`): one at a time, never during an install.

use features::font_custom::{self, FontCustom, GlyphRequest, PlanRequest, Recipe, RemoveRequest};
use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::{Backend, Reply, raw, state::recipe_font_ids};

impl Backend {
    pub fn font_custom_glyphs(&self, body: &Value) -> Reply {
        let request: GlyphRequest = parse(body)?;
        let _guard = self.jobs.font_task()?;
        raw(&self
            .font_custom()?
            .glyphs(&request)
            .map_err(|e| e.to_string())?)
    }

    pub fn font_custom_plan(&self, body: &Value) -> Reply {
        let request: PlanRequest = parse(body)?;
        let _guard = self.jobs.font_task()?;
        raw(&self
            .font_custom()?
            .plan(&request)
            .map_err(|e| e.to_string())?)
    }

    pub fn font_custom_import(&self, body: &Value) -> Reply {
        if body.as_object().is_none_or(|o| !o.is_empty()) {
            return Err("Font import requires an empty request and a local file selection".into());
        }
        let _guard = self.jobs.font_task()?;
        let picked = self.host.pick_file(
            "选择 TTF 或 OTF 字体",
            "Font files (*.ttf;*.otf)",
            &["ttf", "otf"],
            None,
        );
        let Some(file) = picked else {
            return raw(&json!({ "cancelled": true }));
        };
        raw(&font_custom::import(&self.backup_dir(), &file).map_err(|e| e.to_string())?)
    }

    pub fn font_custom_remove(&self, body: &Value) -> Reply {
        let request: RemoveRequest = parse(body)?;
        let _guard = self.jobs.font_task()?;
        let installed = self.installed_recipe();
        let removed = font_custom::remove(&self.backup_dir(), &request, installed.as_ref());
        raw(&removed.map_err(|e| e.to_string())?)
    }

    /// The session resolver. It hashes the vanilla backup itself unless the installer's recorded
    /// stamp still matches, which is the same trust the installer gives its own backups.
    fn font_custom(&self) -> Result<Arc<FontCustom>, String> {
        let keys = self.keys()?;
        let font = Arc::clone(self.lock().font.get_or_insert_with(|| {
            Arc::new(FontCustom::new(self.backup_dir(), self.kits_dir(), keys))
        }));
        if let Some(identity) = self.recorded_backup() {
            font.trust_baseline(identity);
        }
        Ok(font)
    }

    /// `update.rpf` in the backup when its stamp matches the one `state.json` recorded after hashing.
    fn recorded_backup(&self) -> Option<install::FileIdentity> {
        let backup = self.backup_dir();
        let state = install::load_state(&backup);
        if install::load_settings(self.home()).1 && !state.base_is_vanilla("update.rpf") {
            return None;
        }
        let (update_ok, _) = install::backup_summary(&backup, &state);
        update_ok
            .then(|| install::FileIdentity::from_path(&backup.join("update.rpf")).ok())
            .flatten()
            .flatten()
    }

    /// The recipe of an installed `base-custom`, which protects its imported fonts from removal.
    fn installed_recipe(&self) -> Option<Recipe> {
        let game_dir = self.lock().game_dir.clone()?;
        let saved = install::load_state(&self.backup_dir());
        let detected = self.detect(Some(&game_dir), &saved);
        if !detected.installed.iter().any(|id| id == "base-custom") {
            return None;
        }
        let recipe = detected.params?.remove("font_custom")?;
        if recipe_font_ids(&recipe).is_empty() {
            return None;
        }
        serde_json::from_value(recipe).ok()
    }
}

/// Opens the vanilla archive in the background at startup so the first preview is not the one
/// that pays for it. Skipped without a recorded backup, where opening would mean hashing 3 GB.
pub(super) fn warm_fonts(backend: &Arc<Backend>) {
    if backend.recorded_backup().is_none() {
        return;
    }
    let backend = Arc::clone(backend);
    std::thread::spawn(move || {
        if let Ok(font) = backend.font_custom() {
            let _ = font.warm();
        }
    });
}

fn parse<T: DeserializeOwned>(body: &Value) -> Result<T, String> {
    if !body.is_object() {
        return Err("Invalid custom font request".into());
    }
    serde_json::from_value(body.clone()).map_err(|e| e.to_string())
}
