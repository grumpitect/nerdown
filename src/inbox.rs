//! Hand-off from the browser: a folder of job files and a lock the running app holds.
//!
//! The Chrome helper (`nerdload-host`) drops one JSON file per download into the inbox,
//! then starts the app if the lock is free. The app takes the lock first thing, reads the
//! inbox at start and keeps reading it while it runs. A file is removed only after it was
//! read, so a job is never lost between the two programs.

use crate::store::data_dir;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// One download the browser wants nerdload to take over.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Job {
    pub url: String,
    pub referrer: Option<String>,
    pub cookies: Option<String>,
    pub user_agent: Option<String>,
}

impl Job {
    /// The job's URL, only if it is a plain http or https link.
    pub fn valid_url(&self) -> Option<url::Url> {
        let u = url::Url::parse(self.url.trim()).ok()?;
        (matches!(u.scheme(), "http" | "https") && u.host_str().is_some()).then_some(u)
    }
}

pub fn dir() -> PathBuf {
    data_dir().join("inbox")
}

fn lock_path() -> PathBuf {
    data_dir().join("app.lock")
}

/// Take the single-instance lock. `Some` means no other nerdload runs: keep the file
/// alive for as long as the app runs. The lock goes away with the process, even on a crash.
pub fn try_lock_app() -> Option<File> {
    fs::create_dir_all(data_dir()).ok()?;
    let f = OpenOptions::new().create(true).write(true).truncate(false).open(lock_path()).ok()?;
    f.try_lock().ok().map(|_| f)
}

/// Is the app running right now?
pub fn app_running() -> bool {
    try_lock_app().is_none()
}

/// Queue a job for the app. The file appears whole or not at all.
pub fn enqueue(job: &Job) -> io::Result<()> {
    static N: AtomicU64 = AtomicU64::new(0);
    let d = dir();
    fs::create_dir_all(&d)?;
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|t| t.as_millis()).unwrap_or(0);
    let name = format!("{ms:016}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed));
    let tmp = d.join(format!("{name}.tmp"));
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let mut f = opts.open(&tmp)?;
    f.write_all(&serde_json::to_vec(job).map_err(io::Error::other)?)?;
    f.sync_all()?;
    fs::rename(tmp, d.join(format!("{name}.json")))
}

/// Take every queued job, oldest first. Files that cannot be read are discarded.
pub fn drain() -> Vec<Job> {
    let Ok(rd) = fs::read_dir(dir()) else { return Vec::new() };
    let mut files: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    files.sort();
    let mut jobs = Vec::new();
    for p in files {
        if let Some(job) = fs::read(&p).ok().and_then(|b| serde_json::from_slice::<Job>(&b).ok()) {
            jobs.push(job);
        }
        let _ = fs::remove_file(&p);
    }
    jobs
}
