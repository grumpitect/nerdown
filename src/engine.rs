//! Download engine: one blocking worker per download, resumable via HTTP Range.

use crate::urls::{filename_from_disposition, filename_from_url};
use reqwest::StatusCode;
use reqwest::blocking::Client;
use reqwest::header::{
    CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, COOKIE, ETAG, IF_RANGE, LAST_MODIFIED, RANGE, REFERER, USER_AGENT,
};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum State {
    Queued,
    Downloading,
    Paused,
    Done,
    Failed(String),
}

/// Why a finished download's file is not where it was saved (found by the app's 2 second check).
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Gone {
    #[default]
    No,
    /// The file is not there but its folder is.
    File,
    /// The whole folder is gone.
    Folder,
    /// The file lives on a drive that is not connected (the drive's name).
    Offline(String),
    /// A different file now has this name (other size or identity).
    Replaced,
}

impl Gone {
    /// Counts as a missing file that can be downloaded again (an unplugged drive does not).
    pub fn is_missing(&self) -> bool {
        matches!(self, Gone::File | Gone::Folder | Gone::Replaced)
    }
}

/// One piece of a multi-connection download: bytes `start..end` of the file, filled up to `pos`.
/// Saved with the item, so a crash or `kill -9` resumes each piece where it stopped.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Seg {
    pub start: u64,
    pub end: u64,
    pub pos: u64,
}

/// One global speed limit shared by every connection of every download (bytes a second, 0 = none).
#[derive(Debug, Default)]
pub struct Limiter {
    bps: std::sync::atomic::AtomicU64,
    next: Mutex<Option<Instant>>,
}

impl Limiter {
    pub fn set(&self, bytes_per_sec: u64) {
        self.bps.store(bytes_per_sec, Ordering::Relaxed);
    }
    pub fn get(&self) -> u64 {
        self.bps.load(Ordering::Relaxed)
    }
    /// Call after reading `n` bytes: sleeps long enough to keep the total under the limit.
    pub fn take(&self, n: usize) {
        let bps = self.get();
        if bps == 0 {
            return;
        }
        let wait = {
            let mut next = self.next.lock().unwrap_or_else(|e| e.into_inner());
            let now = Instant::now();
            let at = next.map_or(now, |t| t.max(now));
            *next = Some(at + Duration::from_secs_f64(n as f64 / bps as f64));
            at.saturating_duration_since(now)
        };
        if !wait.is_zero() {
            std::thread::sleep(wait.min(Duration::from_secs(2)));
        }
    }
}

/// Files smaller than this always use one connection; pieces are never smaller.
pub const SEG_MIN: u64 = 256 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Item {
    pub id: u64,
    pub url: String,
    pub filename: String,
    pub dir: PathBuf,
    pub total: Option<u64>,
    pub downloaded: u64,
    pub state: State,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    /// Sent by the browser hand-off, so downloads behind a login still work.
    /// The cookie is dropped once the download is done.
    #[serde(default)]
    pub referer: Option<String>,
    #[serde(default)]
    pub cookie: Option<String>,
    #[serde(default)]
    pub user_agent: Option<String>,
    /// When it finished, in seconds since 1970 (shown as "Today 14:02").
    #[serde(default)]
    pub finished_at: Option<u64>,
    /// Pieces of a multi-connection download (empty for a single connection).
    #[serde(default)]
    pub segments: Vec<Seg>,
    /// What the user pasted to check the finished file against, and the outcome.
    #[serde(default)]
    pub checksum: Option<String>,
    #[serde(default)]
    pub verified: Option<String>,
    /// Connections to use (set by the app from Settings; 1 means one).
    #[serde(skip)]
    pub connections: u8,
    #[serde(skip)]
    pub limiter: Option<Arc<Limiter>>,
    #[serde(skip)]
    pub speed: f64,
    /// Set when the download paused because the disk is full: how many more bytes it needs.
    /// Whether the finished file is still where it was saved (checked by the app every 2 seconds).
    #[serde(skip)]
    pub gone: Gone,
    /// Length and inode of the file when it finished, to tell a restored file from a different one.
    #[serde(default)]
    pub file_id: Option<(u64, u64)>,
    /// It came from the browser hand-off, so its link may need a sign-in to work again.
    #[serde(default)]
    pub handoff: bool,
    /// The name was taken, so the file was saved under another one ("name (1).ext").
    #[serde(default)]
    pub renamed: bool,
    /// It is being downloaded again after its file went missing.
    #[serde(skip)]
    pub again: bool,
    /// Re-check the stored checksum when this download finishes (it was verified before).
    #[serde(skip)]
    pub reverify: bool,
    #[serde(skip)]
    pub need_space: Option<u64>,
    /// Tests only: insist on this much more free space, to fake a full disk.
    #[serde(skip)]
    pub extra_free_required: u64,
    /// When a download that lost its connection may start again, and how many times it did.
    /// It waits as Queued, so it does not hold a download slot.
    #[serde(skip)]
    pub retry_at: Option<Instant>,
    #[serde(skip)]
    pub retries: u32,
    /// Short status note shown under the name (retry countdown, restart notice).
    #[serde(skip)]
    pub note: Option<String>,
}

impl Item {
    pub fn new(id: u64, url: &url::Url, dir: PathBuf) -> Self {
        Item {
            id,
            url: url.to_string(),
            filename: filename_from_url(url),
            dir,
            total: None,
            downloaded: 0,
            state: State::Queued,
            etag: None,
            last_modified: None,
            referer: None,
            cookie: None,
            user_agent: None,
            finished_at: None,
            segments: Vec::new(),
            checksum: None,
            verified: None,
            connections: 1,
            limiter: None,
            speed: 0.0,
            gone: Gone::No,
            file_id: None,
            handoff: false,
            again: false,
            renamed: false,
            reverify: false,
            need_space: None,
            extra_free_required: 0,
            retry_at: None,
            retries: 0,
            note: None,
        }
    }

    /// Partial file path while the download is unfinished. Unique per item, so two
    /// downloads with the same name, or a stale file, never share bytes.
    pub fn part_path(&self) -> PathBuf {
        self.dir.join(format!("{}.{}.part", self.filename, self.id))
    }
}

pub type Shared = Arc<Mutex<Item>>;

/// Longest wait for the server (headers, or the next chunk of body). The blocking
/// client applies this to each operation, not to the whole transfer.
/// Keep this much free beyond the file itself; below it a download pauses instead of failing.
pub const MIN_FREE: u64 = 64 * 1024 * 1024;

pub const STALL_TIMEOUT: Duration = Duration::from_secs(30);

fn client(stall: Duration) -> Result<Client, String> {
    Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .timeout(stall)
        .user_agent(concat!("nerdload/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())
}

/// Waits (seconds) before each automatic retry of a lost connection.
pub const RETRY_DELAYS: &[u64] = &[5, 15, 45, 120, 300];

/// Run one attempt of a download: to completion, pause (`stop` set) or failure.
/// A lost connection puts the item back to Queued with `retry_at` set (the scheduler
/// starts it again when due), until `delays` is used up. A set `stop` flag leaves the
/// state to the caller.
pub fn run(item: Shared, stop: Arc<AtomicBool>) {
    run_with(item, stop, RETRY_DELAYS, STALL_TIMEOUT);
}

pub fn run_with(item: Shared, stop: Arc<AtomicBool>, delays: &[u64], stall: Duration) {
    let result = download(&item, &stop, stall);
    let stopped = stop.load(Ordering::Relaxed);
    let mut it = item.lock().unwrap();
    it.speed = 0.0;
    it.note = None;
    match result {
        Ok(true) => {
            it.state = State::Done;
            it.again = false;
            it.handoff |= it.cookie.is_some();
            it.cookie = None;
            it.finished_at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs());
            it.retry_at = None;
        }
        Ok(false) => {} // stopped by the user; the caller already set the state
        Err(_) if stopped => {}
        Err(e) if e.starts_with("disk full: ") => {
            it.need_space = e[11..].parse().ok().or(Some(MIN_FREE));
            it.state = State::Paused;
        }
        Err(e) if is_transient(&e) && (it.retries as usize) < delays.len() => {
            let wait = delays[it.retries as usize];
            it.retries += 1;
            it.retry_at = Some(Instant::now() + Duration::from_secs(wait));
            it.state = State::Queued;
        }
        Err(e) => {
            it.retry_at = None;
            it.state = State::Failed(e);
        }
    }
}

/// Failures worth trying again (network trouble), as opposed to a server saying no.
pub fn is_transient(e: &str) -> bool {
    e.starts_with("request failed")
        || e.starts_with("read failed")
        || e.starts_with("connection ended early")
        || e.starts_with("server replied 5")
        || e.starts_with("server replied 429")
        || e.starts_with("server replied 408")
}

/// Ok(true) = finished, Ok(false) = stopped.
fn download(item: &Shared, stop: &AtomicBool, stall: Duration) -> Result<bool, String> {
    let client = client(stall)?;
    let (url, dir, referer, cookie, agent) = {
        let it = item.lock().unwrap();
        (it.url.clone(), it.dir.clone(), it.referer.clone(), it.cookie.clone(), it.user_agent.clone())
    };
    fs::create_dir_all(&dir).map_err(|e| format!("cannot create folder: {e}"))?;

    let mut restarted = false;
    loop {
        if !item.lock().unwrap().segments.is_empty() {
            return multi(item, stop, &client);
        }
        let (part, mut existing, etag, lm, total_before) = {
            let it = item.lock().unwrap();
            (it.part_path(), 0u64, it.etag.clone(), it.last_modified.clone(), it.total)
        };
        if let Ok(m) = fs::metadata(&part) {
            existing = m.len();
        }
        let mut req = client.get(&url);
        if let Some(v) = &referer {
            req = req.header(REFERER, v);
        }
        if let Some(v) = &cookie {
            req = req.header(COOKIE, v);
        }
        if let Some(v) = &agent {
            req = req.header(USER_AGENT, v);
        }
        if existing > 0 {
            req = req.header(RANGE, format!("bytes={existing}-"));
            if let Some(v) = etag.as_ref().or(lm.as_ref()) {
                req = req.header(IF_RANGE, v);
            }
        }
        let resp = req.send().map_err(|e| format!("request failed: {e}"))?;
        let status = resp.status();

        if status == StatusCode::RANGE_NOT_SATISFIABLE {
            let total = item.lock().unwrap().total;
            if total == Some(existing) {
                return finish(item, &part).map(|_| true);
            }
            let _ = fs::remove_file(&part);
            if restarted {
                return Err("server rejected range request".into());
            }
            restarted = true;
            continue;
        }
        if !status.is_success() {
            return Err(format!("server replied {status}"));
        }

        item.lock().unwrap().retries = 0; // the server answered: the retry budget starts over
        let h = resp.headers();
        let resumed = status == StatusCode::PARTIAL_CONTENT && existing > 0;
        let (start, total) = if resumed {
            let total = h
                .get(CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.rsplit('/').next())
                .and_then(|v| v.parse::<u64>().ok());
            // Without a validator, a changed total size is the only sign the file changed.
            if let (Some(before), Some(now)) = (total_before, total)
                && before != now
            {
                drop(resp);
                let _ = fs::remove_file(&part);
                if restarted {
                    return Err("the file changed on the server".into());
                }
                restarted = true;
                continue;
            }
            (existing, total)
        } else {
            (0, h.get(CONTENT_LENGTH).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok()))
        };

        {
            let mut it = item.lock().unwrap();
            if !resumed {
                // Fresh start (or server ignored our range): validators and name may change.
                it.etag = h.get(ETAG).and_then(|v| v.to_str().ok()).map(String::from);
                it.last_modified = h.get(LAST_MODIFIED).and_then(|v| v.to_str().ok()).map(String::from);
                if existing == 0
                    && let Some(n) = h
                        .get(CONTENT_DISPOSITION)
                        .and_then(|v| v.to_str().ok())
                        .and_then(filename_from_disposition)
                {
                    it.filename = n;
                }
            }
            it.note = if !resumed && existing > 0 {
                Some("Server could not resume. Started again from the beginning.".into())
            } else {
                None
            };
            it.total = total;
            it.downloaded = start;
        }
        let part = item.lock().unwrap().part_path();
        let conns = item.lock().unwrap().connections as u64;
        let ranges_ok = h.get(reqwest::header::ACCEPT_RANGES).and_then(|v| v.to_str().ok()).is_some_and(|v| v.contains("bytes"));
        if let Some(t) = total
            && !resumed
            && existing == 0
            && conns > 1
            && ranges_ok
            && t >= SEG_MIN * 2
        {
            drop(resp);
            if let Some(free) = crate::safety::free_space(&dir) {
                let need = t + MIN_FREE + item.lock().unwrap().extra_free_required;
                if free < need {
                    return Err(format!("disk full: {}", need - free));
                }
            }
            let size = (t / (conns * 4)).max(SEG_MIN);
            let mut segs = Vec::new();
            let mut at = 0;
            while at < t {
                let end = (at + size).min(t);
                segs.push(Seg { start: at, end, pos: at });
                at = end;
            }
            item.lock().unwrap().segments = segs;
            return multi(item, stop, &client);
        }
        // Not enough room: pause with a plain message instead of failing half way.
        if let Some(free) = crate::safety::free_space(&dir) {
            let need = total.map_or(0, |t| t.saturating_sub(start)) + MIN_FREE + item.lock().unwrap().extra_free_required;
            if free < need {
                return Err(format!("disk full: {}", need - free));
            }
        }

        let mut file = if resumed {
            OpenOptions::new().append(true).open(&part)
        } else {
            File::create(&part)
        }
        .map_err(|e| format!("cannot open file: {e}"))?;

        return stream(item, stop, resp, &mut file, start).and_then(|done| {
            if !done {
                return Ok(false);
            }
            drop(file);
            let (dl, total) = {
                let it = item.lock().unwrap();
                (it.downloaded, it.total)
            };
            if let Some(t) = total
                && dl != t
            {
                return Err(format!("connection ended early ({dl} of {t} bytes); resume to continue"));
            }
            finish(item, &part).map(|_| true)
        });
    }
}

fn stream(
    item: &Shared,
    stop: &AtomicBool,
    mut resp: reqwest::blocking::Response,
    file: &mut File,
    start: u64,
) -> Result<bool, String> {
    let mut buf = vec![0u8; 64 * 1024];
    let mut got = start;
    let mut win_start = Instant::now();
    let mut win_bytes = 0u64;
    let mut last_sync = Instant::now();
    loop {
        if stop.load(Ordering::Relaxed) {
            file.flush().ok();
            return Ok(false);
        }
        let n = resp.read(&mut buf).map_err(|e| format!("read failed: {e}"))?;
        if n == 0 {
            file.flush().map_err(|e| format!("write failed: {e}"))?;
            file.sync_data().ok();
            return Ok(true);
        }
        if let Err(e) = file.write_all(&buf[..n]) {
            return Err(if e.raw_os_error() == Some(28) { format!("disk full: {MIN_FREE}") } else { format!("write failed: {e}") });
        }
        if last_sync.elapsed() >= Duration::from_secs(5) {
            let dir = item.lock().unwrap().dir.clone();
            if crate::safety::free_space(&dir).is_some_and(|f| f < MIN_FREE / 2) {
                file.sync_data().ok();
                return Err(format!("disk full: {}", MIN_FREE / 2));
            }
            // Keep the bytes on disk even if the machine loses power.
            file.sync_data().ok();
            last_sync = Instant::now();
        }
        got += n as u64;
        win_bytes += n as u64;
        let limiter = item.lock().unwrap().limiter.clone();
        if let Some(l) = limiter {
            l.take(n);
        }
        let el = win_start.elapsed().as_secs_f64();
        let mut it = item.lock().unwrap();
        it.downloaded = got;
        if el >= 0.5 {
            it.speed = win_bytes as f64 / el;
            win_start = Instant::now();
            win_bytes = 0;
        }
    }
}

/// Download the pieces of `item.segments` with several connections, each writing at its own
/// offset of one preallocated file. Returns like `download`: Ok(true) done, Ok(false) stopped.
fn multi(item: &Shared, stop: &AtomicBool, client: &Client) -> Result<bool, String> {
    use std::os::unix::fs::FileExt;
    let (url, part, referer, cookie, agent, etag, lm, total, limiter, conns, dir) = {
        let it = item.lock().unwrap();
        (
            it.url.clone(), it.part_path(), it.referer.clone(), it.cookie.clone(), it.user_agent.clone(),
            it.etag.clone(), it.last_modified.clone(), it.total.unwrap_or(0), it.limiter.clone(), it.connections.max(1) as usize,
            it.dir.clone(),
        )
    };
    // A missing or wrong-sized part file means the saved positions mean nothing.
    let len_ok = fs::metadata(&part).map(|m| m.len() == total).unwrap_or(false);
    if !len_ok {
        for s in item.lock().unwrap().segments.iter_mut() {
            s.pos = s.start;
        }
    }
    let file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&part).map_err(|e| format!("cannot open file: {e}"))?;
    if !len_ok {
        file.set_len(total).map_err(|e| if e.raw_os_error() == Some(28) { format!("disk full: {MIN_FREE}") } else { format!("cannot open file: {e}") })?;
    }
    item.lock().unwrap().retries = 0;
    let n = item.lock().unwrap().segments.len();
    let claimed: Vec<AtomicBool> = (0..n).map(|_| AtomicBool::new(false)).collect();
    let local_stop = AtomicBool::new(false);
    let error: Mutex<Option<String>> = Mutex::new(None);
    let should_stop = || stop.load(Ordering::Relaxed) || local_stop.load(Ordering::Relaxed);
    let fail = |e: String| {
        let mut g = error.lock().unwrap();
        if g.is_none() {
            *g = Some(e);
        }
        local_stop.store(true, Ordering::Relaxed);
    };

    std::thread::scope(|sc| {
        let mut handles = Vec::new();
        for _ in 0..conns.min(n).max(1) {
            handles.push(sc.spawn(|| {
                let mut buf = vec![0u8; 64 * 1024];
                let mut last_sync = Instant::now();
                loop {
                    if should_stop() {
                        return;
                    }
                    // Take the next piece nobody has and that is not finished.
                    let Some(i) = (0..n).find(|&i| {
                        let done = { let it = item.lock().unwrap(); it.segments[i].pos >= it.segments[i].end };
                        !done && claimed[i].compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed).is_ok()
                    }) else { return };
                    let (pos, end) = { let it = item.lock().unwrap(); (it.segments[i].pos, it.segments[i].end) };
                    let mut req = client.get(&url).header(RANGE, format!("bytes={pos}-{}", end - 1));
                    if let Some(v) = &referer { req = req.header(REFERER, v); }
                    if let Some(v) = &cookie { req = req.header(COOKIE, v); }
                    if let Some(v) = &agent { req = req.header(USER_AGENT, v); }
                    if let Some(v) = etag.as_ref().or(lm.as_ref()) { req = req.header(IF_RANGE, v); }
                    let mut resp = match req.send() {
                        Ok(r) => r,
                        Err(e) => return fail(format!("request failed: {e}")),
                    };
                    if resp.status() != StatusCode::PARTIAL_CONTENT {
                        return fail(if resp.status().is_success() { "the file changed on the server".into() } else { format!("server replied {}", resp.status()) });
                    }
                    let mut at = pos;
                    while at < end {
                        if should_stop() {
                            file.sync_data().ok();
                            return;
                        }
                        let want = ((end - at) as usize).min(buf.len());
                        let got = match resp.read(&mut buf[..want]) {
                            Ok(0) => return fail(format!("connection ended early ({at} of {end} bytes); resume to continue")),
                            Ok(g) => g,
                            Err(e) => return fail(format!("read failed: {e}")),
                        };
                        if let Err(e) = file.write_all_at(&buf[..got], at) {
                            return fail(if e.raw_os_error() == Some(28) { format!("disk full: {MIN_FREE}") } else { format!("write failed: {e}") });
                        }
                        at += got as u64;
                        item.lock().unwrap().segments[i].pos = at;
                        if let Some(l) = &limiter { l.take(got); }
                        if last_sync.elapsed() >= Duration::from_secs(5) {
                            file.sync_data().ok();
                            last_sync = Instant::now();
                            if crate::safety::free_space(&dir).is_some_and(|f| f < MIN_FREE / 2) {
                                return fail(format!("disk full: {}", MIN_FREE / 2));
                            }
                        }
                    }
                }
            }));
        }
        // Report progress until every connection has finished.
        let mut win = (Instant::now(), 0u64);
        while handles.iter().any(|h| !h.is_finished()) {
            std::thread::sleep(Duration::from_millis(100));
            let mut it = item.lock().unwrap();
            let got: u64 = it.segments.iter().map(|s| s.pos - s.start).sum();
            it.downloaded = got;
            let el = win.0.elapsed().as_secs_f64();
            if el >= 0.5 {
                it.speed = (got - win.1) as f64 / el;
                win = (Instant::now(), got);
            }
        }
    });
    file.sync_data().ok();
    let got: u64 = item.lock().unwrap().segments.iter().map(|s| s.pos - s.start).sum();
    item.lock().unwrap().downloaded = got;
    if let Some(e) = error.into_inner().unwrap() {
        if e == "the file changed on the server" {
            // The saved pieces belong to an older file: start over next time.
            item.lock().unwrap().segments.clear();
            let _ = fs::remove_file(&part);
        }
        return Err(e);
    }
    if stop.load(Ordering::Relaxed) {
        return Ok(false);
    }
    if got != total {
        return Err(format!("connection ended early ({got} of {total} bytes); resume to continue"));
    }
    drop(file);
    item.lock().unwrap().segments.clear();
    finish(item, &part).map(|_| true)
}

/// Move the finished `.part` file to its final, non-colliding name.
fn finish(item: &Shared, part: &Path) -> Result<(), String> {
    // One finisher at a time, so two downloads never pick the same final name.
    static FINISH: Mutex<()> = Mutex::new(());
    let _guard = FINISH.lock().unwrap_or_else(|e| e.into_inner());
    let mut it = item.lock().unwrap();
    let dest = unique_path(&it.dir, &it.filename);
    fs::rename(part, &dest).map_err(|e| format!("cannot finalize file: {e}"))?;
    crate::safety::mark_downloaded(&dest, &it.url, it.referer.as_deref());
    if let Some(n) = dest.file_name() {
        let n = n.to_string_lossy().into_owned();
        it.renamed = n != it.filename;
        it.filename = n;
    }
    #[cfg(unix)]
    if let Ok(m) = fs::metadata(&dest) {
        use std::os::unix::fs::MetadataExt;
        it.file_id = Some((m.len(), m.ino()));
    }
    it.downloaded = fs::metadata(&dest).map(|m| m.len()).unwrap_or(it.downloaded);
    it.total = Some(it.downloaded);
    Ok(())
}

pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let p = Path::new(name);
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (1..)
        .map(|i| dir.join(format!("{stem} ({i}){ext}")))
        .find(|c| !c.exists())
        .unwrap()
}
