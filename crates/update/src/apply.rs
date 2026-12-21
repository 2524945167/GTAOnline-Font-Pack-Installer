use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::Duration,
};

use crate::{download::UpdatePlan, manifest::is_valid_sha256, state::RestartLauncher};

pub(crate) struct MovedRecord {
    dest: PathBuf,
    old: Option<PathBuf>,
    is_remove: bool,
}

/// Best-effort startup cleanup matching `update-1914.js`:
/// removes `.recode-old` paths recorded in `cleanup.json`, prunes empty parent dirs under `home/kits`,
/// removes `cleanup.json`, and deletes completed 64-hex blob files in `stage`.
pub(crate) fn cleanup_previous_update(home: &Path, stage: &Path) {
    let clean_file = stage.join("cleanup.json");
    if let Ok(text) = fs::read_to_string(&clean_file)
        && let Ok(paths) = serde_json::from_str::<Vec<PathBuf>>(&text)
    {
        let kits_root = home.join("kits");
        for path in paths {
            remove_any(&path);
            prune_empty_kit_parents(&path, &kits_root);
        }
        let _ = fs::remove_file(&clean_file);
    }

    if let Ok(entries) = fs::read_dir(stage) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str()
                && is_valid_sha256(name)
            {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

/// Replaces planned files and removes obsolete files using `.recode-old` staging,
/// rolling back in reverse order on any error and writing `cleanup.json` on success.
pub(crate) fn apply_plan(
    plan: &UpdatePlan,
    stage: &Path,
    clean_file: &Path,
) -> Result<Vec<MovedRecord>, String> {
    let mut moved: Vec<MovedRecord> = Vec::new();
    let mut olds: Vec<PathBuf> = Vec::new();

    if let Err(err) = execute_replacements(plan, stage, &mut moved, &mut olds) {
        rollback(&moved);
        return Err(format!("替换文件失败，已还原：{err}"));
    }

    if let Some(parent) = clean_file.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let payload = serde_json::to_string(&olds).unwrap_or_else(|_| "[]".to_string());
    if let Err(err) = fs::write(clean_file, payload) {
        return Err(format!("写入清理清单失败：{err}"));
    }
    Ok(moved)
}

/// Puts the previous version back after a successful [`apply_plan`].
pub(crate) fn undo_plan(moved: &[MovedRecord], clean_file: &Path) {
    rollback(moved);
    let _ = fs::remove_file(clean_file);
}

fn execute_replacements(
    plan: &UpdatePlan,
    stage: &Path,
    moved: &mut Vec<MovedRecord>,
    olds: &mut Vec<PathBuf>,
) -> std::io::Result<()> {
    for item in &plan.need {
        if let Some(parent) = item.dest.parent() {
            fs::create_dir_all(parent)?;
        }
        let old = append_suffix(&item.dest, ".recode-old");
        if item.dest.exists() {
            remove_any(&old);
            fs::rename(&item.dest, &old)?;
            olds.push(old.clone());
            moved.push(MovedRecord {
                dest: item.dest.clone(),
                old: Some(old),
                is_remove: false,
            });
        } else {
            moved.push(MovedRecord {
                dest: item.dest.clone(),
                old: None,
                is_remove: false,
            });
        }
        let blob = stage.join(&item.file.sha256);
        fs::copy(blob, &item.dest)?;
    }

    for target in &plan.remove {
        if !target.exists() {
            continue;
        }
        let old = append_suffix(target, ".recode-old");
        remove_any(&old);
        fs::rename(target, &old)?;
        olds.push(old.clone());
        moved.push(MovedRecord {
            dest: target.clone(),
            old: Some(old),
            is_remove: true,
        });
    }
    Ok(())
}

fn rollback(moved: &[MovedRecord]) {
    for record in moved.iter().rev() {
        if !record.is_remove {
            remove_any(&record.dest);
        }
        if let Some(old) = &record.old {
            let _ = fs::rename(old, &record.dest);
        }
    }
}

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os: OsString = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

fn remove_any(path: &Path) {
    if path.is_dir() {
        let _ = fs::remove_dir_all(path);
    } else {
        let _ = fs::remove_file(path);
    }
}

fn prune_empty_kit_parents(path: &Path, kits_root: &Path) {
    let mut cur = path.parent();
    while let Some(dir) = cur {
        if dir == kits_root || !dir.starts_with(kits_root) {
            break;
        }
        if fs::remove_dir(dir).is_err() {
            break;
        }
        cur = dir.parent();
    }
}

/// Argument of a copy started by an update, which must call [`wait_for_previous`] first.
pub const AFTER_UPDATE: &str = "--after-update";
/// Security software steps in within about half a second of the start.
const START_CHECK: Duration = Duration::from_secs(2);

/// Starts the new version directly. A hidden PowerShell did this up to 1.4.3, which looks like
/// malware: some security software deleted the freshly installed exe for it.
#[derive(Debug, Default, Clone, Copy)]
pub struct DirectLauncher;

impl RestartLauncher for DirectLauncher {
    fn launch_restart(&self, gui_exe: &Path) -> bool {
        let Ok(mut child) = Command::new(gui_exe)
            .arg(AFTER_UPDATE)
            .current_dir(gui_exe.parent().unwrap_or(Path::new(".")))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            return false;
        };
        // The pipe then closes when this process exits.
        std::mem::forget(child.stdin.take());
        thread::sleep(START_CHECK);
        if matches!(child.try_wait(), Ok(None)) && gui_exe.exists() {
            return true;
        }
        let _ = child.kill();
        let _ = child.wait();
        false
    }
}

/// Returns once the version that started this one has exited and its web view has let go.
pub fn wait_for_previous() {
    let _ = io::copy(&mut io::stdin(), &mut io::sink());
    thread::sleep(Duration::from_millis(400));
}
