//! What a row says, in words and numbers. Pure functions, no drawing: the window code
//! only lays this out, and the tests check it without a window.

use crate::engine::{Gone, Item, RETRY_DELAYS, State};
use crate::urls::parse_urls;
use std::time::Instant;

/// "5.8 GB", "132.4 MB", "12 B". Above 1000 GB it counts in TB.
pub fn fmt_bytes(b: f64) -> String {
    let (v, u) = unit(b);
    if u == "B" { format!("{v:.0} B") } else { format!("{v:.1} {u}") }
}

fn unit(b: f64) -> (f64, &'static str) {
    if b >= 1e12 {
        (b / 1e12, "TB")
    } else if b >= 1e9 {
        (b / 1e9, "GB")
    } else if b >= 1e6 {
        (b / 1e6, "MB")
    } else if b >= 1e3 {
        (b / 1e3, "kB")
    } else {
        (b, "B")
    }
}

/// "3.4 / 5.8 GB": the unit is written once when both numbers share it.
pub fn fmt_pair(done: u64, total: u64) -> String {
    let (d, du) = unit(done as f64);
    let (t, tu) = unit(total as f64);
    if du == tu && du != "B" {
        format!("{d:.1} / {t:.1} {tu}")
    } else {
        format!("{} / {}", fmt_bytes(done as f64), fmt_bytes(total as f64))
    }
}

pub fn fmt_speed(s: f64) -> String {
    format!("{}/s", fmt_bytes(s))
}

pub fn fmt_eta(secs: u64) -> String {
    if secs < 60 {
        format!("{secs} s left")
    } else if secs < 3600 {
        format!("{} min left", secs / 60)
    } else {
        format!("{} h {} min left", secs / 3600, (secs % 3600) / 60)
    }
}

/// Cut a name in the middle until `fits` says it is short enough. The last 14
/// characters always stay (so ".osm.pbf" and ".tar.xz" survive) and the cut is
/// marked with the single character "…".
pub fn middle_cut(name: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(name) {
        return name.to_string();
    }
    let chars: Vec<char> = name.chars().collect();
    let keep_tail = 14.min(chars.len());
    let tail: String = chars[chars.len() - keep_tail..].iter().collect();
    let head_chars = &chars[..chars.len() - keep_tail];
    // Longest head that still fits, by bisection (fits is monotonic in the head length).
    let (mut lo, mut hi) = (0usize, head_chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let head: String = head_chars[..mid].iter().collect();
        if fits(&format!("{head}…{tail}")) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let head: String = head_chars[..lo].iter().collect();
    format!("{head}…{tail}")
}

/// Cut the end of a line with "…" until `fits` says it is short enough.
pub fn cut_end(s: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(s) {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let head: String = chars[..mid].iter().collect();
        if fits(&format!("{}…", head.trim_end())) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let head: String = chars[..lo].iter().collect();
    format!("{}…", head.trim_end())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dot {
    Accent,
    AccentRing,
    WeakRing,
    Paused,
    Done,
    Fail,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Pause,
    Resume,
    Retry,
    Open,
    Cancel,
    Delete,
    ShowInFinder,
    Redownload,
    Remove,
    NewLink,
}

/// Marks a hover tip, so the feature map can find every one.
macro_rules! tip {
    ($s:literal) => {
        $s
    };
}

impl Act {
    pub fn label(self) -> &'static str {
        match self {
            Act::Pause => "Pause",
            Act::Resume => "Resume",
            Act::Retry => "Retry",
            Act::Open => "Open",
            Act::Cancel => "Cancel",
            Act::Delete => "Delete…",
            Act::ShowInFinder => "Show in Finder",
            Act::Redownload => "Redownload",
            Act::Remove => "Remove",
            Act::NewLink => "New Link…",
        }
    }

    /// The accessible name: the label and the file, so every name in the list is unique.
    pub fn accessible(self, file: &str) -> String {
        match self {
            Act::Delete => format!("Delete {file}"),
            Act::ShowInFinder => format!("Show {file} in Finder"),
            a => format!("{} {file}", a.label()),
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Act::Pause => tip!("Pause (Space)"),
            Act::Resume => tip!("Resume (Space)"),
            Act::Retry => tip!("Retry from where it stopped"),
            Act::Open => tip!("Open the file (⌘O)"),
            Act::Cancel => tip!("Cancel and delete the partial file"),
            Act::Delete => tip!("Delete the partial file and remove from list"),
            Act::ShowInFinder => tip!("Show in Finder (⇧⌘R)"),
            Act::Redownload => tip!("Download the file again"),
            Act::Remove => tip!("Remove from the list"),
            Act::NewLink => tip!("Paste a fresh link for this file"),
        }
    }
}

/// Everything the window needs to draw one row.
#[derive(Clone, Debug)]
pub struct RowView {
    pub status: &'static str,
    pub dot: Dot,
    pub primary: Act,
    pub secondary: Option<Act>,
    /// The line under the name (and bar).
    pub detail: String,
    /// Size column: first and second line (wide layout).
    pub size1: String,
    pub size2: String,
    /// Bar fill 0..=1, or None when there is no bar to draw.
    pub bar: Option<f32>,
    pub unknown_size: bool,
    /// Detail line is a problem message (drawn in the state colour).
    pub problem: bool,
    /// Detail line is a warning (drawn in the paused colour), such as a full disk.
    pub warn: bool,
    pub percent: Option<u32>,
}

fn is_waiting(it: &Item) -> bool {
    it.state == State::Queued && it.retry_at.is_some()
}

/// Plain words for a failure. `narrow` gives the short copy for the 640 point layout.
pub fn failure(e: &str, narrow: bool) -> String {
    let pick = |wide: &str, short: &str| if narrow { short.to_string() } else { wide.to_string() };
    if let Some(rest) = e.strip_prefix("server replied ") {
        let code: u16 = rest.split_whitespace().next().and_then(|c| c.parse().ok()).unwrap_or(0);
        return match code {
            404 => pick("The file is no longer on the server.", "File not on the server."),
            401 | 403 | 410 => pick("The server refused the link. It may have expired.", "Link refused. It may have expired."),
            429 => pick("The server is busy. Try again later.", "Server busy. Try later."),
            500..=599 => pick("The server had a problem. Try again later.", "Server problem. Try later."),
            c => pick(&format!("The server refused the download (HTTP {c})."), &format!("Server refused (HTTP {c}).")),
        };
    }
    if e.contains("timed out") {
        pick("The server stopped sending data.", "Server stopped sending.")
    } else if e.starts_with("request failed") {
        pick("Could not reach the server.", "Server not reachable.")
    } else if e.starts_with("read failed") || e.starts_with("connection ended early") {
        pick("Connection lost. Retry when you are back online.", "Connection lost. Retry later.")
    } else if e.starts_with("cannot create folder") {
        pick("Could not create the download folder.", "Could not create the folder.")
    } else if e.starts_with("cannot ") || e.starts_with("write failed") {
        pick("Could not write the file. Check the disk.", "Could not write the file.")
    } else if e == "the file changed on the server" || e.starts_with("server rejected") {
        pick("The file changed on the server. Retry starts over.", "File changed. Retry starts over.")
    } else {
        e.to_string()
    }
}

/// "Today 14:02", "Yesterday 09:15" or "Dec 3, 14:02", from seconds since 1970.
pub fn fmt_when(secs: u64) -> String {
    use chrono::{Local, TimeZone};
    let Some(t) = Local.timestamp_opt(secs as i64, 0).single() else { return String::new() };
    let days = (Local::now().date_naive() - t.date_naive()).num_days();
    match days {
        0 => format!("Today {}", t.format("%H:%M")),
        1 => format!("Yesterday {}", t.format("%H:%M")),
        _ => t.format("%b %-d, %H:%M").to_string(),
    }
}

fn home_short(p: &std::path::Path) -> String {
    match dirs::home_dir() {
        Some(h) => match p.strip_prefix(&h) {
            Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => p.display().to_string(),
        },
        None => p.display().to_string(),
    }
}

pub fn describe(it: &Item, now: Instant, narrow: bool) -> RowView {
    let waiting = is_waiting(it);
    let known = it.total.filter(|t| *t > 0);
    let frac = known.map(|t| (it.downloaded as f32 / t as f32).clamp(0.0, 1.0));
    let percent = frac.map(|f| (f * 100.0).floor() as u32);
    let mut v = RowView {
        status: "",
        dot: Dot::Accent,
        primary: Act::Pause,
        secondary: Some(Act::Cancel),
        detail: String::new(),
        size1: String::new(),
        size2: String::new(),
        bar: frac,
        unknown_size: false,
        problem: false,
        warn: false,
        percent,
    };
    let progress_size = |v: &mut RowView| match known {
        Some(t) => {
            v.size1 = fmt_pair(it.downloaded, t);
            v.size2 = format!("{}%", percent.unwrap_or(0));
        }
        None => {
            v.size1 = fmt_bytes(it.downloaded as f64);
        }
    };
    match &it.state {
        State::Downloading => {
            v.status = "Downloading";
            progress_size(&mut v);
            if it.speed > 0.0 {
                v.size2 = fmt_speed(it.speed);
            }
            match known {
                Some(t) => {
                    v.detail = if it.speed > 0.0 {
                        fmt_eta((t.saturating_sub(it.downloaded) as f64 / it.speed) as u64)
                    } else {
                        "Waiting for data".into()
                    };
                    if narrow {
                        v.detail = format!("{} · {}{}", v.size1, if it.speed > 0.0 { format!("{} · ", fmt_speed(it.speed)) } else { String::new() }, v.detail);
                    }
                }
                None => {
                    v.unknown_size = true;
                    v.bar = None;
                    v.detail = if narrow {
                        format!("{} · {}Size unknown", v.size1, if it.speed > 0.0 { format!("{} · ", fmt_speed(it.speed)) } else { String::new() })
                    } else {
                        "Size unknown".into()
                    };
                }
            }
        }
        State::Queued if waiting => {
            v.status = "Retrying";
            v.dot = Dot::AccentRing;
            let left = it.retry_at.map_or(0, |t| t.saturating_duration_since(now).as_secs() + 1);
            let verb = if narrow { "Retry" } else { "Trying again" };
            v.detail = format!("Connection lost. {verb} in {left} s ({} of {})", it.retries, RETRY_DELAYS.len());
            progress_size(&mut v);
            v.size2.clear();
        }
        State::Queued => {
            v.status = "Queued";
            v.dot = Dot::WeakRing;
            v.detail = if it.again { "Downloading again".into() } else { "Waiting for a free slot".into() };
            v.size1 = known.map_or(String::new(), |t| fmt_bytes(t as f64));
            v.bar = None;
        }
        State::Paused => {
            v.status = "Paused";
            v.dot = Dot::Paused;
            v.primary = Act::Resume;
            v.detail = match known {
                Some(t) => format!("{} of {}", fmt_bytes(it.downloaded as f64), fmt_bytes(t as f64)),
                None => fmt_bytes(it.downloaded as f64),
            };
            if let Some(n) = it.need_space {
                v.warn = true;
                let free = fmt_bytes(n as f64);
                v.detail = if narrow { format!("Disk full. Free {free}, then Resume.") } else { format!("Not enough disk space. Free {free} to resume.") };
            }
            progress_size(&mut v);
        }
        State::Failed(e) => {
            v.status = "Failed";
            v.dot = Dot::Fail;
            // A redownload whose link has expired cannot be retried: it needs a new link.
            v.primary = if it.again && link_expired(e) { Act::NewLink } else { Act::Retry };
            v.secondary = Some(Act::Delete);
            v.detail = failure(e, narrow);
            v.problem = true;
            progress_size(&mut v);
            v.size2.clear();
        }
        State::Done => {
            v.status = "Done";
            v.dot = Dot::Done;
            v.primary = Act::Open;
            v.secondary = Some(Act::ShowInFinder);
            v.bar = None;
            match &it.gone {
                Gone::No => {}
                Gone::Offline(_) => {
                    v.status = "Offline";
                    v.dot = Dot::WeakRing;
                    v.primary = Act::Open;
                    v.secondary = None; // one button per row; Remove lives in the ... menu
                    v.warn = true;
                }
                _ => {
                    v.status = "Missing";
                    v.dot = Dot::Paused;
                    v.primary = Act::Redownload;
                    v.secondary = None; // one button per row; Remove lives in the ... menu
                    v.warn = true;
                }
            }
            let size = fmt_bytes(it.downloaded.max(it.total.unwrap_or(0)) as f64);
            v.size1 = size.clone();
            let when = it.finished_at.map(fmt_when).filter(|w| !w.is_empty());
            v.detail = if narrow {
                match &when {
                    Some(w) => format!("{size} · {w}"),
                    None => size,
                }
            } else {
                match &when {
                    Some(w) => format!("{w} · {}", home_short(&it.dir)),
                    None => home_short(&it.dir),
                }
            };
            let verified_note = match it.verified.as_deref() {
                Some(v) if v.starts_with("bad") => Some("Does not match the checksum".to_string()),
                _ => None,
            };
            let saved_as = if it.renamed && !narrow { format!(" · Saved as {}", it.filename) } else { String::new() };
            let signin = if it.handoff && !narrow { " · May need a sign-in" } else { "" };
            if it.gone != Gone::No {
                v.detail = match &it.gone {
                    Gone::File if narrow => "File missing.".to_string(),
                    Gone::File => format!("The file is no longer in {}.{signin}", home_short(&it.dir)),
                    Gone::Folder if narrow => "Folder missing.".to_string(),
                    Gone::Folder => format!("The folder {} no longer exists.{signin}", home_short(&it.dir)),
                    Gone::Offline(_) if narrow => "Drive not connected.".to_string(),
                    Gone::Offline(d) => format!("On \"{d}\", which is not connected."),
                    Gone::Replaced if narrow => "File replaced.".to_string(),
                    _ => format!("A different file now has this name.{signin}"),
                };
            } else if !saved_as.is_empty() && verified_note.is_none() {
                v.detail = format!("{}{saved_as}", v.detail);
            } else if let Some(bad) = verified_note {
                v.detail = format!("{} · {bad}", v.detail);
                v.warn = true;
            } else if let Some(ok) = it.verified.as_deref().filter(|v| v.starts_with("ok")) {
                v.detail = format!("{} · {}", v.detail, ok.replace("ok ", "Verified "));
            }
        }
    }
    if let Some(n) = &it.note
        && !v.problem
    {
        v.detail = format!("{} · {n}", v.detail);
    }
    v
}

/// Whether a failure means the link itself has gone bad (a new link can continue the file).
pub fn link_expired(e: &str) -> bool {
    ["401", "403", "410"].iter().any(|c| e.starts_with(&format!("server replied {c}")))
}

/// A small grey tag for files that install or run software.
pub fn risk_tag(name: &str) -> Option<&'static str> {
    let lower = name.to_lowercase();
    if lower.ends_with(".dmg") || lower.ends_with(".pkg") || lower.ends_with(".mpkg") {
        Some("installer")
    } else if lower.ends_with(".app") || lower.ends_with(".command") || lower.ends_with(".app.zip") {
        Some("app")
    } else {
        None
    }
}

/// The one label a screen reader gets for a row (and the tests look for).
pub fn summary(it: &Item, v: &RowView) -> String {
    match (&it.state, v.percent) {
        (State::Downloading, Some(p)) => {
            let eta = if v.detail.ends_with("left") { format!(", {}", v.detail.rsplit(" · ").next().unwrap_or("")) } else { String::new() };
            format!("{}, Downloading, {p} percent{eta}", it.filename)
        }
        (State::Downloading, None) => format!("{}, Downloading, size unknown", it.filename),
        (State::Paused, Some(p)) => format!("{}, Paused, {p} percent", it.filename),
        (State::Failed(_), _) => format!("{}, Failed, {}", it.filename, v.detail),
        (State::Done, _) if it.gone != Gone::No || it.renamed => format!("{}, {}, {}", it.filename, v.status, v.detail),
        _ => format!("{}, {}", it.filename, v.status),
    }
}

/// What the Add dialog does with the clipboard when it opens.
#[derive(Debug, PartialEq)]
pub enum ClipFill {
    /// Only http or https links: put them in the box.
    Links(Vec<String>),
    /// Links mixed with other text: leave the box empty.
    Mixed,
    NoLinks,
    Unreadable,
}

pub fn classify_clipboard(text: Option<&str>) -> ClipFill {
    let Some(text) = text else { return ClipFill::Unreadable };
    if let Some(v) = parse_urls(text) {
        return ClipFill::Links(v.iter().map(|u| u.to_string()).collect());
    }
    let has_link = text.split_whitespace().any(|w| parse_urls(w).is_some());
    if has_link { ClipFill::Mixed } else { ClipFill::NoLinks }
}

/// The first word of `text` that is not an http or https link.
pub fn first_bad_word(text: &str) -> Option<String> {
    text.split_whitespace().find(|w| parse_urls(w).is_none()).map(String::from)
}

pub fn clip_status(fill: &ClipFill) -> (&'static str, String) {
    match fill {
        ClipFill::Links(v) if v.len() == 1 => ("ok", "1 link found in clipboard".into()),
        ClipFill::Links(v) => ("ok", format!("{} links found in clipboard", v.len())),
        ClipFill::Mixed => ("info", "Nothing filled in: the clipboard has more than links.".into()),
        ClipFill::NoLinks => ("info", "Clipboard has no links".into()),
        ClipFill::Unreadable => ("info", "Could not read the clipboard".into()),
    }
}

/// Filter box: every word must appear in the name or the link, ignoring case.
pub fn matches_filter(it: &Item, q: &str) -> bool {
    let name = it.filename.to_lowercase();
    let url = it.url.to_lowercase();
    q.to_lowercase().split_whitespace().all(|w| name.contains(w) || url.contains(w) || (w == "missing" && it.gone.is_missing()))
}

#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct Counts {
    pub downloading: usize,
    pub retrying: usize,
    pub queued: usize,
    pub paused: usize,
    pub failed: usize,
    pub done: usize,
    pub missing: usize,
    pub speed: f64,
}

impl Counts {
    pub fn of<'a>(items: impl Iterator<Item = &'a Item>) -> Counts {
        let mut c = Counts::default();
        for it in items {
            match &it.state {
                State::Downloading => {
                    c.downloading += 1;
                    c.speed += it.speed;
                }
                State::Queued if is_waiting(it) => c.retrying += 1,
                State::Queued => c.queued += 1,
                State::Paused => c.paused += 1,
                State::Failed(_) => c.failed += 1,
                State::Done => {
                    c.done += 1;
                    if it.gone.is_missing() {
                        c.missing += 1;
                    }
                }
            }
        }
        c
    }

    pub fn active(&self) -> usize {
        self.downloading + self.retrying + self.queued
    }

    /// "4 downloading, 1 retrying, 2 paused" (zeros left out), or "12 finished" when idle.
    /// `short` gives "4 active, 2 paused, 1 failed" for the narrow layout.
    pub fn text(&self, short: bool) -> String {
        let mut parts = Vec::new();
        if short {
            if self.active() > 0 {
                parts.push(format!("{} active", self.active()));
            }
        } else {
            for (n, w) in [(self.downloading, "downloading"), (self.retrying, "retrying"), (self.queued, "queued")] {
                if n > 0 {
                    parts.push(format!("{n} {w}"));
                }
            }
        }
        for (n, w) in [(self.paused, "paused"), (self.failed, "failed"), (self.missing, "missing")] {
            if n > 0 {
                parts.push(format!("{n} {w}"));
            }
        }
        if parts.is_empty() { if self.done > 0 { format!("{} finished", self.done) } else { String::new() } } else { parts.join(", ") }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::Duration;

    fn item(name: &str, state: State) -> Item {
        let url = url::Url::parse(&format!("https://example.com/{name}")).unwrap();
        let mut it = Item::new(1, &url, PathBuf::from("/tmp/dl"));
        it.state = state;
        it
    }

    #[test]
    fn sizes_use_one_unit_and_tb() {
        assert_eq!(fmt_pair(3_400_000_000, 5_800_000_000), "3.4 / 5.8 GB");
        assert_eq!(fmt_pair(900_000, 5_800_000_000), "900.0 kB / 5.8 GB");
        assert_eq!(fmt_bytes(1_234_000_000_000.0), "1.2 TB");
        assert_eq!(fmt_bytes(999_900_000_000.0), "999.9 GB");
        assert_eq!(fmt_bytes(12.0), "12 B");
    }

    #[test]
    fn middle_cut_keeps_the_extension() {
        let name = "openstreetmap-iran-latest-with-a-very-long-name.osm.pbf";
        let cut = middle_cut(name, |s| s.chars().count() <= 30);
        assert!(cut.chars().count() <= 30);
        assert!(cut.ends_with(".osm.pbf"));
        assert!(cut.contains('…') && !cut.contains("..."));
        assert_eq!(middle_cut("short.zip", |s| s.len() <= 30), "short.zip");
        // Even when nothing fits, the tail stays.
        assert!(middle_cut(name, |_| false).ends_with(".osm.pbf"));
    }

    #[test]
    fn failure_texts_match_the_spec() {
        assert_eq!(failure("server replied 404 Not Found", false), "The file is no longer on the server.");
        assert_eq!(failure("server replied 403 Forbidden", true), "Link refused. It may have expired.");
        assert_eq!(failure("server replied 503 Service Unavailable", false), "The server had a problem. Try again later.");
        assert_eq!(failure("server replied 418 I'm a teapot", false), "The server refused the download (HTTP 418).");
        assert_eq!(failure("read failed: operation timed out", false), "The server stopped sending data.");
        assert_eq!(failure("request failed: dns error", true), "Server not reachable.");
        assert_eq!(failure("cannot create folder: denied", false), "Could not create the download folder.");
    }

    #[test]
    fn a_downloading_row_reads_like_the_spec() {
        let mut it = item("ubuntu-24.04.iso", State::Downloading);
        it.total = Some(5_800_000_000);
        it.downloaded = 3_400_000_000;
        it.speed = 2_600_000.0;
        let v = describe(&it, Instant::now(), false);
        assert_eq!((v.status, v.primary, v.secondary), ("Downloading", Act::Pause, Some(Act::Cancel)));
        assert_eq!(v.size1, "3.4 / 5.8 GB");
        assert_eq!(v.size2, "2.6 MB/s");
        assert_eq!(v.detail, "15 min left");
        assert_eq!(summary(&it, &v), "ubuntu-24.04.iso, Downloading, 58 percent, 15 min left");
        let n = describe(&it, Instant::now(), true);
        assert_eq!(n.detail, "3.4 / 5.8 GB · 2.6 MB/s · 15 min left");
    }

    #[test]
    fn unknown_size_has_no_percent_and_no_eta() {
        let mut it = item("stream.bin", State::Downloading);
        it.downloaded = 12_400_000;
        it.speed = 3_100_000.0;
        let v = describe(&it, Instant::now(), false);
        assert!(v.unknown_size && v.bar.is_none());
        assert_eq!((v.size1.as_str(), v.size2.as_str(), v.detail.as_str()), ("12.4 MB", "3.1 MB/s", "Size unknown"));
        assert_eq!(summary(&it, &v), "stream.bin, Downloading, size unknown");
        assert!(!describe(&it, Instant::now(), true).detail.ends_with(" · "));
    }

    #[test]
    fn retrying_counts_down_and_failed_offers_retry_and_delete() {
        let mut it = item("a.zip", State::Queued);
        it.retry_at = Some(Instant::now() + Duration::from_secs(11));
        it.retries = 2;
        let v = describe(&it, Instant::now(), false);
        assert_eq!((v.status, v.dot), ("Retrying", Dot::AccentRing));
        assert!(v.detail.starts_with("Connection lost. Trying again in 1") && v.detail.ends_with("(2 of 5)"), "{}", v.detail);
        assert!(describe(&it, Instant::now(), true).detail.starts_with("Connection lost. Retry in "));
        let f = describe(&item("b.zip", State::Failed("server replied 410 Gone".into())), Instant::now(), false);
        assert_eq!((f.primary, f.secondary), (Act::Retry, Some(Act::Delete)));
        // A redownload whose link has expired needs a new link, not a retry.
        let mut again = item("b.zip", State::Failed("server replied 403 Forbidden".into()));
        again.again = true;
        assert_eq!(describe(&again, Instant::now(), false).primary, Act::NewLink);
        again.state = State::Failed("request failed: dns".into());
        assert_eq!(describe(&again, Instant::now(), false).primary, Act::Retry, "only an expired link asks for a new one");
        assert!(f.problem && f.detail.contains("may have expired"));
    }

    #[test]
    fn paused_and_done_rows() {
        let mut p = item("c.iso", State::Paused);
        p.total = Some(5_800_000_000);
        p.downloaded = 3_400_000_000;
        let v = describe(&p, Instant::now(), false);
        assert_eq!((v.primary, v.detail.as_str()), (Act::Resume, "3.4 GB of 5.8 GB"));
        let mut d = item("d.dmg", State::Done);
        d.downloaded = 132_400_000;
        let v = describe(&d, Instant::now(), false);
        assert_eq!((v.primary, v.secondary, v.bar), (Act::Open, Some(Act::ShowInFinder), None));
    }

    #[test]
    fn a_finished_download_whose_file_is_gone_says_so_and_offers_a_redownload() {
        let mut d = item("a.iso", State::Done);
        d.gone = Gone::File;
        let v = describe(&d, Instant::now(), false);
        assert_eq!((v.status, v.primary, v.secondary, v.warn), ("Missing", Act::Redownload, None, true));
        assert!(v.detail.starts_with("The file is no longer in"), "{}", v.detail);
        assert_eq!(describe(&d, Instant::now(), true).detail, "File missing.");
        assert_eq!(Act::Redownload.accessible("a.iso"), "Redownload a.iso");
    }

    #[test]
    fn expired_links_are_recognised_and_verified_rows_say_so() {
        assert!(link_expired("server replied 403 Forbidden") && link_expired("server replied 410 Gone"));
        assert!(!link_expired("server replied 404 Not Found") && !link_expired("request failed: dns"));
        let mut d = item("a.iso", State::Done);
        d.verified = Some("ok SHA-256".into());
        assert!(describe(&d, Instant::now(), false).detail.ends_with("Verified SHA-256"));
    }

    #[test]
    fn installers_get_a_tag_and_a_full_disk_reads_plainly() {
        assert_eq!(risk_tag("Firefox 133.0.dmg"), Some("installer"));
        assert_eq!(risk_tag("tool.PKG"), Some("installer"));
        assert_eq!(risk_tag("run.command"), Some("app"));
        assert_eq!(risk_tag("movie.mkv"), None);
        let mut p = item("big.iso", State::Paused);
        p.need_space = Some(1_200_000_000);
        let v = describe(&p, Instant::now(), false);
        assert!(v.warn && v.detail == "Not enough disk space. Free 1.2 GB to resume.", "{}", v.detail);
        assert_eq!(describe(&p, Instant::now(), true).detail, "Disk full. Free 1.2 GB, then Resume.");
    }

    #[test]
    fn accessible_names_are_unique_per_file() {
        assert_eq!(Act::Pause.accessible("a.iso"), "Pause a.iso");
        assert_eq!(Act::ShowInFinder.accessible("a.iso"), "Show a.iso in Finder");
        assert_eq!(Act::Delete.accessible("a.iso"), "Delete a.iso");
    }

    #[test]
    fn clipboard_cases() {
        assert_eq!(classify_clipboard(Some("https://a.com/x  https://b.com/y")), ClipFill::Links(vec!["https://a.com/x".into(), "https://b.com/y".into()]));
        assert_eq!(classify_clipboard(Some("see https://a.com/x please")), ClipFill::Mixed);
        assert_eq!(classify_clipboard(Some("just words")), ClipFill::NoLinks);
        assert_eq!(classify_clipboard(Some("")), ClipFill::NoLinks);
        assert_eq!(classify_clipboard(None), ClipFill::Unreadable);
        assert_eq!(first_bad_word("https://a.com/x see https://b.com/y"), Some("see".into()));
        assert_eq!(clip_status(&ClipFill::Mixed).1, "Nothing filled in: the clipboard has more than links.");
    }

    #[test]
    fn filter_and_counts() {
        let a = item("Ubuntu.iso", State::Downloading);
        let b = item("fedora.iso", State::Paused);
        let c = item("x.zip", State::Done);
        assert!(matches_filter(&a, "ubun iso") && !matches_filter(&b, "ubuntu"));
        let counts = Counts::of([&a, &b, &c].into_iter());
        assert_eq!(counts.text(false), "1 downloading, 1 paused");
        assert_eq!(counts.text(true), "1 active, 1 paused");
        assert_eq!(Counts::of([&c].into_iter()).text(false), "1 finished");
        assert_eq!(Counts::default().text(false), "");
    }
}
