//! The single task slot shared by install, restore and import (`Ze` in Node), plus the busy flag of
//! custom-font requests. Guards release both on every exit path.

use std::{
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use serde::Serialize;
use serde_json::Value;

use super::{Backend, Reply, empty};

const KEEP_LOG: usize = 600;
const STATE_LOG: usize = 200;
const PROGRESS_INTERVAL_MS: u128 = 120;

#[derive(Debug, Clone, Serialize)]
pub struct Step {
    pub label: String,
    pub state: &'static str,
    pub pct: Option<u8>,
    pub t0: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Job {
    pub kind: &'static str,
    pub title: String,
    pub status: &'static str,
    pub steps: Vec<Step>,
    pub notes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log: Option<Vec<String>>,
    pub t0: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub touched: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ms: Option<u64>,
}

#[derive(Default)]
pub struct Jobs {
    job: Mutex<Option<Job>>,
    font: AtomicBool,
    last_emit: Mutex<Option<Instant>>,
}

/// Held while a custom-font request runs.
pub struct FontGuard<'a>(&'a AtomicBool);

impl Drop for FontGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl Jobs {
    fn slot(&self) -> MutexGuard<'_, Option<Job>> {
        self.job.lock().unwrap_or_else(PoisonError::into_inner)
    }
    pub fn running(&self) -> bool {
        self.slot().as_ref().is_some_and(|j| j.status == "running")
    }
    pub fn font_busy(&self) -> bool {
        self.font.load(Ordering::SeqCst)
    }
    /// Snapshot for the state object: the last 200 log lines.
    pub fn snapshot(&self) -> Option<Job> {
        self.slot().clone().map(|mut job| {
            let log = job.log.take().unwrap_or_default();
            job.log = Some(log[log.len().saturating_sub(STATE_LOG)..].to_vec());
            job
        })
    }
    pub fn clear(&self) {
        let mut slot = self.slot();
        if slot.as_ref().is_some_and(|j| j.status != "running") {
            *slot = None;
        }
    }
    pub fn font_task(&self) -> Result<FontGuard<'_>, String> {
        if self.running() || self.font.swap(true, Ordering::SeqCst) {
            return Err("Another custom font or installation task is running".into());
        }
        Ok(FontGuard(&self.font))
    }
}

/// What a running task can report.
pub struct JobContext {
    backend: Arc<Backend>,
}

impl JobContext {
    /// Runs one named step; a failing step is marked as such and the error passes through.
    pub fn step<T>(
        &self,
        label: &str,
        work: impl FnOnce(&Self) -> Result<T, String>,
    ) -> Result<T, String> {
        let index = self.update(true, |job| {
            job.steps.push(Step {
                label: label.into(),
                state: "run",
                pct: None,
                t0: now_ms(),
                ms: None,
            });
            job.steps.len() - 1
        });
        let result = work(self);
        let ok = result.is_ok();
        self.update(true, |job| {
            if let Some(step) = index.and_then(|i| job.steps.get_mut(i)) {
                step.state = if ok { "done" } else { "error" };
                step.ms = ok.then(|| now_ms().saturating_sub(step.t0));
            }
        });
        result
    }

    /// Opens a step named `label` for work reported as a stream of stages, closing the previous one.
    pub fn begin_step(&self, label: &str) {
        self.finish_step(true);
        self.update(true, |job| {
            job.steps.push(Step {
                label: label.into(),
                state: "run",
                pct: None,
                t0: now_ms(),
                ms: None,
            });
        });
    }

    /// Closes the step left open by `begin_step`.
    pub fn finish_step(&self, ok: bool) {
        self.update(true, |job| {
            if let Some(step) = job.steps.iter_mut().rev().find(|s| s.state == "run") {
                step.state = if ok { "done" } else { "error" };
                step.ms = ok.then(|| now_ms().saturating_sub(step.t0));
            }
        });
    }

    /// Progress of the step that is currently running.
    pub fn progress(&self, done: u64, total: u64) {
        let pct = (done.saturating_mul(100) / total.max(1)).min(100) as u8;
        self.update(false, |job| {
            if let Some(step) = job.steps.last_mut() {
                step.pct = Some(pct);
            }
        });
    }

    pub fn warnings(&self, warnings: &[String]) {
        if !warnings.is_empty() {
            self.update(true, |job| job.notes.extend_from_slice(warnings));
            for warning in warnings {
                self.log(warning);
            }
        }
    }

    pub fn log(&self, line: impl Into<String>) {
        let line = line.into();
        self.update_quiet(|job| {
            let log = job.log.get_or_insert_with(Vec::new);
            log.push(line.clone());
            if log.len() > KEEP_LOG {
                log.remove(0);
            }
        });
        self.backend.emit("log", &line);
    }

    fn update<R>(&self, force: bool, change: impl FnOnce(&mut Job) -> R) -> Option<R> {
        let (result, job) = self.update_quiet(|job| (change(job), job.clone()))?;
        let mut last = self
            .backend
            .jobs
            .last_emit
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if force || last.is_none_or(|t| t.elapsed().as_millis() > PROGRESS_INTERVAL_MS) {
            *last = Some(Instant::now());
            drop(last);
            self.backend.emit("job", &Job { log: None, ..job });
        }
        Some(result)
    }

    fn update_quiet<R>(&self, change: impl FnOnce(&mut Job) -> R) -> Option<R> {
        self.backend.jobs.slot().as_mut().map(change)
    }
}

impl Backend {
    pub fn job_clear(&self) -> Reply {
        self.jobs.clear();
        empty()
    }

    /// Starts `work` on a background thread unless another task holds the slot (`Ze`).
    pub(super) fn start_job<F>(
        self: &Arc<Self>,
        kind: &'static str,
        title: String,
        work: F,
    ) -> Reply
    where
        F: FnOnce(&JobContext) -> Result<Value, String> + Send + 'static,
    {
        if self.update_required() {
            return Err("有新版本，请先完成更新".into());
        }
        if self.jobs.font_busy() {
            return Err("A custom font task is running".into());
        }
        {
            let _guard = self.lock();
            let mut slot = self.jobs.slot();
            if slot.as_ref().is_some_and(|j| j.status == "running") {
                return Err("另一项任务还在进行中".into());
            }
            *slot = Some(Job {
                kind,
                title,
                status: "running",
                steps: Vec::new(),
                notes: Vec::new(),
                log: Some(Vec::new()),
                t0: now_ms(),
                result: None,
                message: None,
                touched: None,
                ms: None,
            });
        }
        let context = JobContext {
            backend: Arc::clone(self),
        };
        std::thread::spawn(move || {
            let outcome = work(&context);
            context.update(true, |job| {
                match outcome {
                    Ok(result) => {
                        job.result = Some(result);
                        job.status = "done";
                    }
                    Err(message) => {
                        job.status = "error";
                        job.message = Some(message);
                        job.touched = Some(job.steps.iter().any(|s| {
                            s.label == "写入游戏目录" || s.label.starts_with("还原原版 ")
                        }));
                    }
                }
                job.ms = Some(now_ms().saturating_sub(job.t0));
            });
            context.backend.push_state();
        });
        empty()
    }
}

pub(super) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}
