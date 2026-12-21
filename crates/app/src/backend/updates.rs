//! In-app updates (`update191`): state changes go out as `update` events.

use std::{sync::Arc, time::Duration};

use update::{UpdateConfig, UpdateError, UpdatePhase, UpdateStatus, Updater};

use super::{Backend, Host, Options, Reply, empty, raw};

const BUSY_POLL: Duration = Duration::from_secs(1);
const RESTART_DELAY: Duration = Duration::from_millis(500);

pub(super) fn create(options: &Options, host: &Arc<dyn Host>) -> Option<Updater> {
    let mut config = UpdateConfig::new(&options.home, options.gui_exe.clone());
    let host = Arc::clone(host);
    config.on_state = Some(Arc::new(move |status| {
        if let Ok(payload) = raw(status) {
            host.emit("update", payload);
        }
    }));
    Updater::new(config).ok()
}

fn download_failed(status: &UpdateStatus) -> bool {
    status.state == UpdatePhase::Error && status.where_failed.as_deref() == Some("download")
}

fn update_found(status: &UpdateStatus) -> bool {
    use UpdatePhase::{Applying, Available, Downloading, Ready, Restarting};
    matches!(
        status.state,
        Available | Downloading | Ready | Applying | Restarting
    ) || download_failed(status)
}

/// A required update blocks everything once found, an optional one only while it is going in.
fn blocks_jobs(status: &UpdateStatus) -> bool {
    use UpdatePhase::{Applying, Downloading, Ready, Restarting};
    let installing = status.error.is_none()
        && matches!(status.state, Downloading | Ready | Applying | Restarting);
    installing || status.required && update_found(status)
}

impl Backend {
    fn updater(&self) -> Result<&Updater, String> {
        self.updater
            .as_ref()
            .ok_or_else(|| "更新组件初始化失败".to_owned())
    }

    pub fn update_state(&self) -> Reply {
        raw(&self.updater()?.state())
    }

    /// Looks for a release, and installs it at once when it is required. An optional one waits for
    /// the next call, which also retries whatever failed. Returns at once; every stage arrives as
    /// an `update` event.
    pub fn update_run(&self) -> Reply {
        let status = self.updater()?.state();
        if let Some(backend) = self.me.upgrade() {
            std::thread::spawn(move || {
                if let Ok(updater) = backend.updater() {
                    backend.install_update(updater);
                }
            });
        }
        raw(&status)
    }

    fn install_update(&self, updater: &Updater) {
        let mut status = updater.state();
        // Once a new version is known, a retry goes on from there; a new check could fail and
        // open the window again.
        if !update_found(&status) {
            status = updater.check();
            if !status.required {
                return;
            }
        }
        if status.state == UpdatePhase::Available || download_failed(&status) {
            status = updater.download();
        }
        if status.state != UpdatePhase::Ready {
            return;
        }
        loop {
            match updater.apply(|| self.busy()) {
                // A running install must finish first.
                Err(UpdateError::Busy) => std::thread::sleep(BUSY_POLL),
                Ok(status) if status.restart == Some(true) => {
                    std::thread::sleep(RESTART_DELAY);
                    return self.host.quit();
                }
                _ => return,
            }
        }
    }

    pub(super) fn update_required(&self) -> bool {
        self.updater
            .as_ref()
            .is_some_and(|updater| blocks_jobs(&updater.state()))
    }

    pub fn update_page(&self) -> Reply {
        self.host.open_url(&self.updater()?.releases_page_url());
        empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_required_update_blocks_before_it_is_started() {
        let mut status = UpdateStatus::idle("1.0".into(), "repo".into());
        assert!(!blocks_jobs(&status));
        status.state = UpdatePhase::Available;
        assert!(!blocks_jobs(&status));
        status.required = true;
        assert!(blocks_jobs(&status));
        status.required = false;
        status.state = UpdatePhase::Downloading;
        assert!(blocks_jobs(&status));
        status.state = UpdatePhase::Error;
        status.error = Some("offline".into());
        status.where_failed = Some("download".into());
        assert!(!blocks_jobs(&status));
    }
}
