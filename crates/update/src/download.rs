use std::{
    collections::{BTreeMap, VecDeque},
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use reqwest::{StatusCode, header::CONTENT_RANGE};

use crate::{
    error::UpdateError,
    http::{HttpTransport, status_error},
    manifest::{ManifestFile, sha256_file},
    progress::ProgressTracker,
    proxy::RouteUsed,
    state::DownloadProgress,
};

const MAX_CONCURRENCY: usize = 3;

/// Planned download target derived during `check()`.
#[derive(Debug, Clone)]
pub(crate) struct PlannedFile {
    pub file: ManifestFile,
    pub dest: PathBuf,
}

/// Complete update plan produced by `check()` and consumed by `download()` and `apply()`.
#[derive(Debug, Clone)]
pub(crate) struct UpdatePlan {
    pub version: String,
    pub need: Vec<PlannedFile>,
    pub remove: Vec<PathBuf>,
}

struct DownloadJob {
    file: ManifestFile,
    count: u64,
}

/// Downloads all deduplicated blobs in `plan` into `stage` with up to 3 concurrent workers.
pub(crate) fn download_all(
    plan: &UpdatePlan,
    stage: &Path,
    transport: &HttpTransport,
    cancel: &AtomicBool,
    progress_interval: Duration,
    emit: &(dyn Fn(DownloadProgress, bool) + Send + Sync),
) -> Result<u64, UpdateError> {
    fs::create_dir_all(stage)?;
    let total: u64 = plan.need.iter().map(|p| p.file.size).sum();
    let jobs = deduplicate_jobs(&plan.need);
    let queue = Mutex::new(jobs);
    let failure: Mutex<Option<UpdateError>> = Mutex::new(None);
    let tracker = ProgressTracker::new(total, progress_interval, emit);

    let worker_count = queue.lock().map_or(0, |q| q.len()).min(MAX_CONCURRENCY);
    thread::scope(|scope| {
        for _ in 0..worker_count {
            scope.spawn(|| {
                run_worker(&queue, &failure, stage, transport, cancel, &tracker);
            });
        }
    });

    if let Ok(mut guard) = failure.lock()
        && let Some(err) = guard.take()
    {
        return Err(err);
    }
    if cancel.load(Ordering::Acquire) {
        return Err(UpdateError::Cancelled);
    }
    tracker.flush();
    Ok(total)
}

fn deduplicate_jobs(need: &[PlannedFile]) -> VecDeque<DownloadJob> {
    let mut by_sha: BTreeMap<String, usize> = BTreeMap::new();
    let mut list: Vec<DownloadJob> = Vec::new();
    for item in need {
        if let Some(&idx) = by_sha.get(&item.file.sha256) {
            list[idx].count += 1;
        } else {
            let idx = list.len();
            by_sha.insert(item.file.sha256.clone(), idx);
            list.push(DownloadJob {
                file: item.file.clone(),
                count: 1,
            });
        }
    }
    VecDeque::from(list)
}

fn run_worker(
    queue: &Mutex<VecDeque<DownloadJob>>,
    failure: &Mutex<Option<UpdateError>>,
    stage: &Path,
    transport: &HttpTransport,
    cancel: &AtomicBool,
    tracker: &ProgressTracker<'_>,
) {
    loop {
        if cancel.load(Ordering::Acquire) {
            break;
        }
        let job = {
            let Ok(mut q) = queue.lock() else { break };
            q.pop_front()
        };
        let Some(job) = job else { break };
        if let Err(err) = download_one(&job, stage, transport, cancel, tracker) {
            if !cancel.load(Ordering::Acquire) {
                if let Ok(mut guard) = failure.lock()
                    && guard.is_none()
                {
                    *guard = Some(err);
                }
                cancel.store(true, Ordering::Release);
            }
            break;
        }
    }
}

fn download_one(
    job: &DownloadJob,
    stage: &Path,
    transport: &HttpTransport,
    cancel: &AtomicBool,
    tracker: &ProgressTracker<'_>,
) -> Result<(), UpdateError> {
    let out = stage.join(&job.file.sha256);
    if is_valid_cached_blob(&out, &job.file) {
        tracker.adjust(i128::from(job.file.size) * i128::from(job.count), false);
        return Ok(());
    }

    let part = stage.join(format!("{}.part", job.file.sha256));
    let mut current_len: u64 = 0;

    let res = transport.retry(
        Some(cancel),
        || tracker.set_retrying(&job.file.sha256, true),
        || {
            attempt_blob(
                job,
                &part,
                &out,
                &mut current_len,
                transport,
                cancel,
                tracker,
            )
        },
    );
    tracker.set_retrying(&job.file.sha256, false);
    res
}

fn attempt_blob(
    job: &DownloadJob,
    part: &Path,
    out: &Path,
    current_len: &mut u64,
    transport: &HttpTransport,
    cancel: &AtomicBool,
    tracker: &ProgressTracker<'_>,
) -> Result<(), (UpdateError, Option<RouteUsed>)> {
    let disk_len = part_file_size(part).map_err(|e| (UpdateError::Io(e), None))?;
    advance_len(current_len, disk_len, job.count, tracker);

    if *current_len > job.file.size {
        reset_part(part, current_len, job.count, tracker);
    }
    if *current_len > 0 && *current_len == job.file.size {
        return verify_and_commit(job, part, out, current_len, cancel, tracker)
            .map_err(|e| (e, None));
    }

    let opened = transport.open(&job.file.url, *current_len, Some(cancel))?;
    check_resume_status(job, &opened.response, part, current_len, tracker)?;
    stream_to_part(
        job,
        part,
        opened.response,
        opened.route.clone(),
        transport,
        current_len,
        cancel,
        tracker,
    )?;
    if *current_len != job.file.size {
        return Err((
            UpdateError::IncompleteDownload(job.file.path.clone()),
            opened.route,
        ));
    }
    verify_and_commit(job, part, out, current_len, cancel, tracker).map_err(|e| (e, None))
}

fn check_resume_status(
    job: &DownloadJob,
    response: &reqwest::Response,
    part: &Path,
    current_len: &mut u64,
    tracker: &ProgressTracker<'_>,
) -> Result<(), (UpdateError, Option<RouteUsed>)> {
    let status = response.status();
    if status == StatusCode::PARTIAL_CONTENT && *current_len > 0 {
        let header = response
            .headers()
            .get(CONTENT_RANGE)
            .and_then(|v| v.to_str().ok());
        if !validate_content_range(header, *current_len, job.file.size) {
            reset_part(part, current_len, job.count, tracker);
            return Err((UpdateError::InvalidContentRange, None));
        }
        return Ok(());
    }
    if status == StatusCode::OK {
        advance_len(current_len, 0, job.count, tracker);
        return Ok(());
    }
    if status == StatusCode::RANGE_NOT_SATISFIABLE && *current_len > 0 {
        reset_part(part, current_len, job.count, tracker);
    }
    Err((status_error(status), None))
}

#[allow(clippy::too_many_arguments)]
fn stream_to_part(
    job: &DownloadJob,
    part: &Path,
    mut response: reqwest::Response,
    route: Option<RouteUsed>,
    transport: &HttpTransport,
    current_len: &mut u64,
    cancel: &AtomicBool,
    tracker: &ProgressTracker<'_>,
) -> Result<(), (UpdateError, Option<RouteUsed>)> {
    let mut file = if *current_len > 0 {
        OpenOptions::new().append(true).open(part)
    } else {
        File::create(part)
    }
    .map_err(|e| (UpdateError::Io(e), None))?;

    while let Some(chunk) = transport.next_chunk(&mut response, route.clone(), Some(cancel))? {
        let next = *current_len + chunk.len() as u64;
        if next > job.file.size {
            drop(file);
            reset_part(part, current_len, job.count, tracker);
            return Err((UpdateError::OversizeDownload(job.file.path.clone()), None));
        }
        file.write_all(&chunk)
            .map_err(|e| (UpdateError::Io(e), None))?;
        advance_len(current_len, next, job.count, tracker);
    }
    Ok(())
}

fn verify_and_commit(
    job: &DownloadJob,
    part: &Path,
    out: &Path,
    current_len: &mut u64,
    cancel: &AtomicBool,
    tracker: &ProgressTracker<'_>,
) -> Result<(), UpdateError> {
    let digest = sha256_file(part)?;
    if digest != job.file.sha256 {
        reset_part(part, current_len, job.count, tracker);
        return Err(UpdateError::HashMismatch(job.file.path.clone()));
    }
    if cancel.load(Ordering::Acquire) {
        return Err(UpdateError::Cancelled);
    }
    if out.exists() {
        let _ = fs::remove_file(out);
    }
    fs::rename(part, out)?;
    Ok(())
}

fn is_valid_cached_blob(path: &Path, file: &ManifestFile) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    meta.is_file() && meta.len() == file.size && sha256_file(path).is_ok_and(|h| h == file.sha256)
}

fn part_file_size(path: &Path) -> std::io::Result<u64> {
    match fs::metadata(path) {
        Ok(meta) => Ok(meta.len()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(err) => Err(err),
    }
}

fn advance_len(current: &mut u64, next: u64, count: u64, tracker: &ProgressTracker<'_>) {
    if next != *current {
        let delta = (i128::from(next) - i128::from(*current)) * i128::from(count);
        *current = next;
        tracker.adjust(delta, false);
    }
}

fn reset_part(part: &Path, current: &mut u64, count: u64, tracker: &ProgressTracker<'_>) {
    let _ = fs::remove_file(part);
    advance_len(current, 0, count, tracker);
}

/// Validates `Content-Range: bytes <start>-<end>/<total>` for an exact suffix resume.
pub(crate) fn validate_content_range(header: Option<&str>, offset: u64, total: u64) -> bool {
    let Some(raw) = header.and_then(|s| s.strip_prefix("bytes ")) else {
        return false;
    };
    let Some((span, full)) = raw.split_once('/') else {
        return false;
    };
    let Some((start, end)) = span.split_once('-') else {
        return false;
    };
    let (Ok(s), Ok(e), Ok(t)) = (
        start.parse::<u64>(),
        end.parse::<u64>(),
        full.parse::<u64>(),
    ) else {
        return false;
    };
    total > 0 && s == offset && e == total - 1 && t == total
}
