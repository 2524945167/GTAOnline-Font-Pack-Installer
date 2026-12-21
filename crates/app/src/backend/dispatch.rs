//! Single command table shared by every shell (Tauri IPC and local HTTP).

use std::sync::Arc;

use engine::kit::ParamType;
use serde_json::Value;

use super::{Backend, Reply};

impl Backend {
    /// Dispatches a JSON command by name; raw-byte `kit_upload` stays separate.
    pub fn dispatch(self: &Arc<Self>, name: &str, body: &Value) -> Reply {
        match name {
            "state" => self.state(),
            "settings" => self.settings(body),
            "pick_game" => self.pick_game(),
            "install" => self.install(body),
            "restore" => self.restore(),
            "job_clear" => self.job_clear(),
            "kit_pick" => self.kit_pick(),
            "kit_open" => self.kit_open(body),
            "kit_import" => self.kit_import(),
            "kit_discard" => self.kit_discard(),
            "reveal" => self.reveal(body),
            "assoc" => self.assoc(body),
            "glyphs" => self.glyphs(body),
            "font_custom_catalog" => self.font_custom_catalog(),
            "font_custom_glyphs" => self.font_custom_glyphs(body),
            "font_custom_plan" => self.font_custom_plan(body),
            "font_custom_import" => self.font_custom_import(body),
            "font_custom_remove" => self.font_custom_remove(body),
            "vehicles" => self.vehicles(),
            "vehicle_appearance" => self.vehicle_appearance(),
            "vehicle_handling" => self.stat_catalog(ParamType::VehicleHandling),
            "weapon_stats" => self.stat_catalog(ParamType::WeaponStats),
            "ammo_stats" => self.stat_catalog(ParamType::AmmoStats),
            "update" => self.update_state(),
            "update_run" => self.update_run(),
            "update_page" => self.update_page(),
            "op_catalog" => self.op_catalog(body),
            "studio_list" => self.studio_list(body),
            "studio_create" => self.studio_create(body),
            "studio_get" => self.studio_get(body),
            "studio_save" => self.studio_save(body),
            "studio_delete" => self.studio_delete(body),
            "studio_add_files" => self.studio_add_files(body),
            "studio_remove_file" => self.studio_remove_file(body),
            "game_search" => self.game_search(body),
            "game_read" => self.game_read(body),
            "studio_extract" => self.studio_extract(body),
            "studio_test" => self.studio_test(body),
            "studio_export" => self.studio_export(body),
            "kit_import_install" => self.kit_import_install(body),
            _ => Err(format!("未知命令：{name}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        path::{Path, PathBuf},
        sync::Arc,
    };

    use serde_json::{json, value::RawValue};

    use crate::backend::{Backend, Host, Options};

    struct NoopHost;

    impl Host for NoopHost {
        fn emit(&self, _event: &str, _payload: Box<RawValue>) {}
        fn pick_file(
            &self,
            _title: &str,
            _filter: &str,
            _extensions: &[&str],
            _start: Option<&Path>,
        ) -> Option<PathBuf> {
            None
        }
        fn open_path(&self, _path: &Path) {}
        fn open_url(&self, _url: &str) {}
        fn quit(&self) {}
    }

    #[test]
    fn unknown_command_returns_error() {
        let dir = PathBuf::from(r"D:\AI-Outputs\_tmp\studio-b\dispatch-test");
        let _ = std::fs::create_dir_all(&dir);
        let options = Options {
            home: dir,
            gui_exe: None,
            key_container: None,
            vanilla_dir: None,
            open_file: None,
            check_updates: false,
        };
        let backend = Backend::new(options, Arc::new(NoopHost));
        let err = backend.dispatch("no_such_cmd", &json!({})).err();
        assert_eq!(err.as_deref(), Some("未知命令：no_such_cmd"));
    }
}
