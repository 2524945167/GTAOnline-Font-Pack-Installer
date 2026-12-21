use std::{
    cmp::Ordering,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering as AtomicOrdering},
    },
};

use crate::{
    apply::{DirectLauncher, apply_plan, cleanup_previous_update, undo_plan},
    cache::build_update_plan,
    download::{UpdatePlan, download_all},
    error::UpdateError,
    http::HttpTransport,
    manifest::{compare_versions, parse_and_validate_manifest, verify_manifest_signature},
    state::{
        DownloadProgress, RestartLauncher, StateCallback, UpdateConfig, UpdatePhase, UpdateStatus,
    },
};

struct ActiveCancel {
    flag: Arc<AtomicBool>,
    user_initiated: AtomicBool,
}

struct UpdaterInner {
    status: UpdateStatus,
    plan: Option<UpdatePlan>,
    cancel: Option<Arc<ActiveCancel>>,
}

const BLOCKED: &str =
    "新版本没能启动，已还原成旧版本。可能是安全软件拦截了，请把安装器所在的文件夹加入信任后重试";

/// Self-contained updater implementing check, resumable download, cancel, atomic apply, and restart.
pub struct Updater {
    config: UpdateConfig,
    stage: PathBuf,
    hash_file: PathBuf,
    clean_file: PathBuf,
    transport: HttpTransport,
    launcher: Arc<dyn RestartLauncher>,
    inner: Mutex<UpdaterInner>,
}

impl Updater {
    /// Creates an updater and runs best-effort startup cleanup for prior `.recode-old` artifacts.
    pub fn new(config: UpdateConfig) -> Result<Self, UpdateError> {
        let stage = config.home.join(".update");
        let hash_file = stage.join("hashes.json");
        let clean_file = stage.join("cleanup.json");
        cleanup_previous_update(&config.home, &stage);

        let transport = HttpTransport::new(
            &config.current_version,
            config.allow_http(),
            config.connect_timeout,
            config.idle_timeout,
            config.retry_delays.clone(),
        )?;
        let launcher = config
            .restart_launcher
            .clone()
            .unwrap_or_else(|| Arc::new(DirectLauncher));
        let status = UpdateStatus::idle(config.current_version.clone(), config.repo.clone());

        Ok(Self {
            config,
            stage,
            hash_file,
            clean_file,
            transport,
            launcher,
            inner: Mutex::new(UpdaterInner {
                status,
                plan: None,
                cancel: None,
            }),
        })
    }

    /// Returns a snapshot of the current externally visible update status (`GET /api/update`).
    pub fn state(&self) -> UpdateStatus {
        self.inner
            .lock()
            .map(|g| g.status.clone())
            .unwrap_or_else(|_| {
                UpdateStatus::idle(
                    self.config.current_version.clone(),
                    self.config.repo.clone(),
                )
            })
    }

    /// Returns the GitHub releases URL for the current tag (or releases root if unchecked).
    pub fn releases_page_url(&self) -> String {
        match self.state().tag {
            Some(t) if !t.is_empty() => {
                format!("https://github.com/{}/releases/tag/{t}", self.config.repo)
            }
            _ => format!("https://github.com/{}/releases", self.config.repo),
        }
    }

    /// Checks for a signed release update and builds a differential download plan (`POST /api/update/check`).
    pub fn check(&self) -> UpdateStatus {
        let started = {
            let Ok(mut guard) = self.inner.lock() else {
                return self.state();
            };
            if matches!(
                guard.status.state,
                UpdatePhase::Checking
                    | UpdatePhase::Downloading
                    | UpdatePhase::Applying
                    | UpdatePhase::Ready
            ) {
                return guard.status.clone();
            }
            guard.status.state = UpdatePhase::Checking;
            guard.status.error = None;
            guard.status.clone()
        };
        self.emit(&started);

        match self.run_check() {
            Ok((status, plan)) => self.commit_state(status, Some(plan)),
            Err(err) => self.update_state(|st, _| {
                st.state = UpdatePhase::Error;
                st.error = Some(err.to_string());
                st.where_failed = Some("check".to_string());
            }),
        }
    }

    /// Downloads all missing/changed files in the current plan (`POST /api/update/download`).
    pub fn download(&self) -> UpdateStatus {
        self.download_with_progress(None)
    }

    /// Downloads planned files while forwarding throttled (~120 ms) progress to `on_progress`.
    pub fn download_with_progress(&self, on_progress: Option<StateCallback>) -> UpdateStatus {
        let Some((plan, cancel_handle)) = self.begin_download(on_progress.as_ref()) else {
            return self.state();
        };

        let result = download_all(
            &plan,
            &self.stage,
            &self.transport,
            &cancel_handle.flag,
            self.config.progress_interval,
            &|progress, retrying| {
                let snap = self.update_state_silent(|st| {
                    st.state = UpdatePhase::Downloading;
                    st.retrying = retrying;
                    st.progress = Some(progress.clone());
                });
                self.emit_with(&snap, on_progress.as_ref());
            },
        );
        self.finish_download(result, &cancel_handle, on_progress.as_ref())
    }

    /// Cancels an in-flight download, keeping `.part` files on disk for later resume (`POST /api/update/cancel`).
    pub fn cancel(&self) -> UpdateStatus {
        if let Ok(guard) = self.inner.lock() {
            if let Some(cancel) = &guard.cancel {
                cancel.user_initiated.store(true, AtomicOrdering::Release);
                cancel.flag.store(true, AtomicOrdering::Release);
            }
            return guard.status.clone();
        }
        self.state()
    }

    /// Applies the downloaded update atomically with rollback on failure (`POST /api/update/apply`).
    /// Returns `Err(UpdateError::NotReady | UpdateError::Busy)` if preconditions are not met.
    pub fn apply(&self, is_busy: impl FnOnce() -> bool) -> Result<UpdateStatus, UpdateError> {
        let (plan, started) = {
            let Ok(mut guard) = self.inner.lock() else {
                return Err(UpdateError::NotReady);
            };
            if guard.status.state != UpdatePhase::Ready {
                return Err(UpdateError::NotReady);
            }
            if is_busy() {
                return Err(UpdateError::Busy);
            }
            let Some(plan) = guard.plan.clone() else {
                return Err(UpdateError::NotReady);
            };
            guard.status.state = UpdatePhase::Applying;
            guard.status.error = None;
            (plan, guard.status.clone())
        };
        self.emit(&started);

        let moved = match apply_plan(&plan, &self.stage, &self.clean_file) {
            Ok(moved) => moved,
            Err(error) => return Ok(self.back_to_ready(&error)),
        };
        let gui_exe = self.config.gui_exe.as_deref();
        if gui_exe.is_some_and(|exe| !self.launcher.launch_restart(exe)) {
            undo_plan(&moved, &self.clean_file);
            return Ok(self.back_to_ready(BLOCKED));
        }

        Ok(self.update_state(|st, _| {
            st.state = UpdatePhase::Restarting;
            st.restart = Some(gui_exe.is_some());
            st.version = Some(plan.version.clone());
        }))
    }

    fn back_to_ready(&self, error: &str) -> UpdateStatus {
        self.update_state(|st, _| {
            st.state = UpdatePhase::Ready;
            st.error = Some(error.to_owned());
        })
    }

    fn begin_download(
        &self,
        on_progress: Option<&StateCallback>,
    ) -> Option<(UpdatePlan, Arc<ActiveCancel>)> {
        let (plan, handle, snap) = {
            let mut guard = self.inner.lock().ok()?;
            let allowed = guard.status.state == UpdatePhase::Available
                || (guard.status.state == UpdatePhase::Error
                    && guard.status.where_failed.as_deref() == Some("download")
                    && guard.plan.is_some());
            if !allowed {
                return None;
            }
            let plan = guard.plan.clone()?;
            let total: u64 = plan.need.iter().map(|p| p.file.size).sum();
            let handle = Arc::new(ActiveCancel {
                flag: Arc::new(AtomicBool::new(false)),
                user_initiated: AtomicBool::new(false),
            });
            guard.cancel = Some(handle.clone());
            guard.status.state = UpdatePhase::Downloading;
            guard.status.error = None;
            guard.status.retrying = false;
            guard.status.progress = Some(DownloadProgress {
                done: 0,
                total,
                speed: 0.0,
            });
            (plan, handle, guard.status.clone())
        };
        self.emit_with(&snap, on_progress);
        Some((plan, handle))
    }

    fn finish_download(
        &self,
        result: Result<u64, UpdateError>,
        cancel_handle: &ActiveCancel,
        on_progress: Option<&StateCallback>,
    ) -> UpdateStatus {
        let user_cancelled = cancel_handle.user_initiated.load(AtomicOrdering::Acquire);
        let final_snap = self.update_state(|st, inner_cancel| {
            *inner_cancel = None;
            if user_cancelled {
                st.state = UpdatePhase::Available;
                st.retrying = false;
                st.progress = None;
            } else {
                match &result {
                    Ok(total) => {
                        st.state = UpdatePhase::Ready;
                        st.error = None;
                        st.retrying = false;
                        st.progress = Some(DownloadProgress {
                            done: *total,
                            total: *total,
                            speed: 0.0,
                        });
                    }
                    Err(err) => {
                        st.state = UpdatePhase::Error;
                        st.error = Some(err.to_string());
                        st.where_failed = Some("download".to_string());
                        st.retrying = false;
                    }
                }
            }
        });
        if let Some(cb) = on_progress {
            cb(&final_snap);
        }
        final_snap
    }

    fn run_check(&self) -> Result<(UpdateStatus, Option<UpdatePlan>), UpdateError> {
        let base = self.config.resolved_base_url();
        let manifest_url = format!("{base}update.json");
        let sig_url = format!("{base}update.sig");

        let (manifest_bytes, sig_bytes) = std::thread::scope(|scope| {
            let m = scope.spawn(|| self.transport.fetch_bytes(&manifest_url));
            let s = scope.spawn(|| self.transport.fetch_bytes(&sig_url));
            let m_res = m
                .join()
                .map_err(|_| UpdateError::Network("清单下载线程异常".to_string()))?;
            let s_res = s
                .join()
                .map_err(|_| UpdateError::Network("签名下载线程异常".to_string()))?;
            Ok::<_, UpdateError>((m_res?, s_res?))
        })?;

        let sig_text =
            std::str::from_utf8(&sig_bytes).map_err(|_| UpdateError::InvalidSignature)?;
        verify_manifest_signature(&manifest_bytes, sig_text, &self.config.public_key_b64)?;
        let manifest = parse_and_validate_manifest(&manifest_bytes, self.config.allow_http())?;

        let mut next = self.state();
        next.apply_manifest_info(&manifest);

        if compare_versions(&manifest.version, &self.config.current_version) != Ordering::Greater {
            next.state = UpdatePhase::None;
            next.error = None;
            return Ok((next, None));
        }

        let plan = build_update_plan(
            &self.config.home,
            self.config.gui_exe.as_deref(),
            &self.stage,
            &self.hash_file,
            &manifest,
        )?;
        next.state = UpdatePhase::Available;
        next.error = None;
        next.files = Some(plan.need.len());
        next.bytes = Some(plan.need.iter().map(|p| p.file.size).sum());
        next.exe = Some(plan.need.iter().any(|p| p.file.is_exe()));
        Ok((next, Some(plan)))
    }

    fn commit_state(
        &self,
        status: UpdateStatus,
        plan_update: Option<Option<UpdatePlan>>,
    ) -> UpdateStatus {
        if let Ok(mut guard) = self.inner.lock() {
            guard.status = status.clone();
            if let Some(plan) = plan_update {
                guard.plan = plan;
            }
        }
        self.emit(&status);
        status
    }

    fn update_state(
        &self,
        f: impl FnOnce(&mut UpdateStatus, &mut Option<Arc<ActiveCancel>>),
    ) -> UpdateStatus {
        let snap = if let Ok(mut guard) = self.inner.lock() {
            let UpdaterInner { status, cancel, .. } = &mut *guard;
            f(status, cancel);
            status.clone()
        } else {
            self.state()
        };
        self.emit(&snap);
        snap
    }

    fn update_state_silent(&self, f: impl FnOnce(&mut UpdateStatus)) -> UpdateStatus {
        if let Ok(mut guard) = self.inner.lock() {
            f(&mut guard.status);
            guard.status.clone()
        } else {
            self.state()
        }
    }

    fn emit(&self, status: &UpdateStatus) {
        if let Some(cb) = &self.config.on_state {
            cb(status);
        }
    }

    fn emit_with(&self, status: &UpdateStatus, extra: Option<&StateCallback>) {
        self.emit(status);
        if let Some(cb) = extra {
            cb(status);
        }
    }
}
