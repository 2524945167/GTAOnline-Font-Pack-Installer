use std::path::Path;

use super::Backend;

/// Cached result of hashing `GTA5_Enhanced.exe`, keyed by path, size and modification time.
#[derive(Default)]
pub(super) struct ExeCheck {
    key: String,
    status: &'static str,
}

impl Backend {
    /// `ok`, `bad`, or `checking` while the exe is hashed in the background (`q` in Node).
    pub(super) fn exe_status(
        &self,
        dir: Option<&Path>,
        saved: &install::InstallerState,
    ) -> &'static str {
        let Some(dir) = dir else { return "missing" };
        let exe = dir.join(install::GAME_EXE_NAME);
        let Ok(Some(identity)) = install::FileIdentity::from_path(&exe) else {
            return "missing";
        };
        if identity.size != install::GAME_EXE_SIZE {
            return "bad";
        }
        if let Some(matched) = install::cached_game_exe_matches(&exe, &identity, saved) {
            return if matched { "ok" } else { "bad" };
        }
        let key = format!("{}|{identity}", exe.display());
        let mut inner = self.lock();
        if inner.exe.key == key {
            return inner.exe.status;
        }
        if self.jobs.running() {
            return "checking";
        }
        inner.exe = ExeCheck {
            key: key.clone(),
            status: "checking",
        };
        if let Some(backend) = self.me.upgrade() {
            let dir = dir.to_owned();
            std::thread::spawn(move || backend.finish_exe_check(&key, &dir));
        }
        "checking"
    }

    fn finish_exe_check(&self, key: &str, dir: &Path) {
        let backup = self.backup_dir();
        let mut checked = install::load_state(&backup);
        let status = match install::verify_game_exe_cached(dir, &mut checked) {
            Ok(result) if result.matched => "ok",
            _ => "bad",
        };
        let mut inner = self.lock();
        if inner.exe.key == key && inner.game_dir.as_deref() == Some(dir) {
            inner.exe.status = status;
            if !self.jobs.running() {
                let mut current = install::load_state(&backup);
                if checked.exe.is_some() && current.exe != checked.exe {
                    current.exe = checked.exe;
                    let _ = install::save_state(&backup, &current);
                }
            }
            drop(inner);
            self.push_state();
        }
    }
}
