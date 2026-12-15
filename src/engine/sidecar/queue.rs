//! Queued sidecar writes. Background saves land on a dedicated writer thread,
//! while reads see the latest queued sidecar until it commits. `flush` drains
//! the queue on the calling thread instead of parking it behind the lower-QoS
//! writer.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

use super::{Sidecar, remove_temp, to_json, write_temp};

#[derive(Clone)]
struct Job {
    seq: u64,
    sidecar: Arc<Sidecar>,
}

struct State {
    next_seq: u64,
    /// Latest uncommitted write per sidecar path.
    pending: BTreeMap<PathBuf, Job>,
    /// Highest sequence already renamed into place per path.
    committed: BTreeMap<PathBuf, u64>,
}

impl State {
    const fn new() -> Self {
        Self {
            next_seq: 0,
            pending: BTreeMap::new(),
            committed: BTreeMap::new(),
        }
    }
}

static STATE: Mutex<State> = Mutex::new(State::new());
static READY: Condvar = Condvar::new();
static WORKER: OnceLock<()> = OnceLock::new();
static COMMIT_LOCK: Mutex<()> = Mutex::new(());
static SAVE_ERRORS: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Number of pending jobs, so `cached` can skip the mutex while idle.
static PENDING: AtomicUsize = AtomicUsize::new(0);

fn lock_state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn ensure_worker() {
    WORKER.get_or_init(|| {
        std::thread::Builder::new()
            .name("sidecar-writer".into())
            .spawn(writer_loop)
            .expect("spawn sidecar writer");
    });
}

/// Queue `sidecar` for `path`; the caller's thread only clones and enqueues,
/// while JSON serialization and the disk write run on the background writer.
pub(super) fn save(path: PathBuf, sidecar: Arc<Sidecar>) {
    save_many(vec![(path, sidecar)]);
}

/// Queue several sidecars at once: one lock and one writer wake-up.
pub(super) fn save_many(items: Vec<(PathBuf, Arc<Sidecar>)>) {
    if items.is_empty() {
        return;
    }
    ensure_worker();
    let mut st = lock_state();
    for (path, sidecar) in items {
        let seq = st.next_seq;
        st.next_seq += 1;
        if st.pending.insert(path, Job { seq, sidecar }).is_none() {
            PENDING.fetch_add(1, Ordering::Release);
        }
    }
    drop(st);
    READY.notify_one();
}

/// Latest queued sidecar for `path`, until its write commits to disk.
pub(super) fn cached(path: &Path) -> Option<Arc<Sidecar>> {
    if PENDING.load(Ordering::Acquire) == 0 {
        return None;
    }
    lock_state()
        .pending
        .get(path)
        .map(|job| job.sidecar.clone())
}

/// Write every queued sidecar on the calling thread, so transitions and
/// shutdown never wait on the lower-QoS background writer.
pub(super) fn flush() {
    let jobs: Vec<(PathBuf, Job)> = lock_state()
        .pending
        .iter()
        .map(|(path, job)| (path.clone(), job.clone()))
        .collect();
    for (path, job) in jobs {
        write_job(&path, job);
    }
}

pub(super) fn take_errors() -> Vec<String> {
    std::mem::take(&mut *SAVE_ERRORS.lock().unwrap_or_else(|e| e.into_inner()))
}

fn writer_loop() {
    loop {
        let next = {
            let mut st = lock_state();
            while st.pending.is_empty() {
                st = READY.wait(st).unwrap_or_else(|e| e.into_inner());
            }
            let (path, job) = st
                .pending
                .iter()
                .next()
                .map(|(p, j)| (p.clone(), j.clone()))
                .expect("pending is non-empty");
            (path, job)
        };
        write_job(&next.0, next.1);
    }
}

fn write_job(path: &Path, job: Job) {
    // Skip serializing a job already superseded by a newer save.
    if !is_current(path, &job) {
        return;
    }
    let json = match to_json(&job.sidecar) {
        Ok(json) => json,
        Err(e) => return fail(path, &job, e),
    };
    if !is_current(path, &job) {
        return;
    }
    let tmp = match write_temp(path, &json) {
        Ok(tmp) => tmp,
        Err(e) => return fail(path, &job, e),
    };
    let _commit = COMMIT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if !is_current(path, &job) {
        let _ = remove_temp(&tmp);
        return;
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = remove_temp(&tmp);
        drop(_commit);
        return fail(path, &job, e.into());
    }
    let mut st = lock_state();
    st.committed.insert(path.to_path_buf(), job.seq);
    if st.pending.get(path).is_some_and(|p| p.seq == job.seq) {
        st.pending.remove(path);
        PENDING.fetch_sub(1, Ordering::Release);
    }
}

fn is_current(path: &Path, job: &Job) -> bool {
    let st = lock_state();
    st.pending.get(path).is_some_and(|p| p.seq == job.seq)
        && st.committed.get(path).copied().unwrap_or(0) < job.seq
}

fn fail(path: &Path, job: &Job, e: anyhow::Error) {
    let mut st = lock_state();
    if st.pending.get(path).map(|p| p.seq) != Some(job.seq) {
        return;
    }
    st.pending.remove(path);
    PENDING.fetch_sub(1, Ordering::Release);
    drop(st);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    SAVE_ERRORS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(format!("Could not save settings {name}: {e:#}"));
}
