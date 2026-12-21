use std::{
    collections::{BTreeSet, VecDeque},
    sync::Mutex,
    time::{Duration, Instant},
};

use crate::state::DownloadProgress;

const SPEED_WINDOW: Duration = Duration::from_secs(3);

struct ProgressInner {
    done: u64,
    total: u64,
    last_emit: Option<Instant>,
    marks: VecDeque<(Instant, u64)>,
    retries: BTreeSet<String>,
}

/// Thread-safe byte progress accumulator with ~120 ms throttling and a 3-second speed window.
pub(crate) struct ProgressTracker<'a> {
    inner: Mutex<ProgressInner>,
    interval: Duration,
    emit: &'a (dyn Fn(DownloadProgress, bool) + Send + Sync),
}

impl<'a> ProgressTracker<'a> {
    pub fn new(
        total: u64,
        interval: Duration,
        emit: &'a (dyn Fn(DownloadProgress, bool) + Send + Sync),
    ) -> Self {
        let mut marks = VecDeque::new();
        marks.push_back((Instant::now(), 0));
        Self {
            inner: Mutex::new(ProgressInner {
                done: 0,
                total,
                last_emit: None,
                marks,
                retries: BTreeSet::new(),
            }),
            interval,
            emit,
        }
    }

    pub fn adjust(&self, delta: i128, force: bool) {
        let snapshot = {
            let Ok(mut st) = self.inner.lock() else {
                return;
            };
            st.done = if delta >= 0 {
                st.done.saturating_add(delta as u64)
            } else {
                st.done.saturating_sub(delta.unsigned_abs() as u64)
            };
            self.maybe_snapshot(&mut st, force)
        };
        if let Some((prog, retrying)) = snapshot {
            (self.emit)(prog, retrying);
        }
    }

    pub fn set_retrying(&self, sha: &str, active: bool) {
        let snapshot = {
            let Ok(mut st) = self.inner.lock() else {
                return;
            };
            let changed = if active {
                st.retries.insert(sha.to_string())
            } else {
                st.retries.remove(sha)
            };
            if changed {
                self.maybe_snapshot(&mut st, true)
            } else {
                None
            }
        };
        if let Some((prog, retrying)) = snapshot {
            (self.emit)(prog, retrying);
        }
    }

    pub fn flush(&self) {
        self.adjust(0, true);
    }

    fn maybe_snapshot(
        &self,
        st: &mut ProgressInner,
        force: bool,
    ) -> Option<(DownloadProgress, bool)> {
        let now = Instant::now();
        if !force
            && let Some(prev) = st.last_emit
            && now.duration_since(prev) < self.interval
        {
            return None;
        }
        st.last_emit = Some(now);
        st.marks.push_back((now, st.done));
        while st.marks.len() > 2
            && let Some(&(oldest, _)) = st.marks.front()
            && now.duration_since(oldest) > SPEED_WINDOW
        {
            st.marks.pop_front();
        }
        let speed = match (st.marks.front(), st.marks.back()) {
            (Some(&(t0, b0)), Some(&(t1, b1))) if t1 > t0 && b1 >= b0 => {
                (b1 - b0) as f64 / t1.duration_since(t0).as_secs_f64()
            }
            _ => 0.0,
        };
        Some((
            DownloadProgress {
                done: st.done,
                total: st.total,
                speed,
            },
            !st.retries.is_empty(),
        ))
    }
}
