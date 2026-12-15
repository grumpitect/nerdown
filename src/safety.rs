//! What a finished file carries, so macOS treats it like a browser download.

use std::path::Path;

/// Mark the file as downloaded from the internet: the quarantine flag (Gatekeeper asks
/// before an app runs) and "Where from" (shown in Finder's Get Info). Best effort.
pub fn mark_downloaded(path: &Path, url: &str, referrer: Option<&str>) {
    #[cfg(target_os = "macos")]
    {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let q = format!("0083;{secs:x};nerdload;");
        let _ = xattr::set(path, "com.apple.quarantine", q.as_bytes());
        let mut froms = vec![url.to_string()];
        if let Some(r) = referrer.filter(|r| !r.is_empty()) {
            froms.push(r.to_string());
        }
        let mut buf = Vec::new();
        if plist::to_writer_binary(&mut buf, &froms).is_ok() {
            let _ = xattr::set(path, "com.apple.metadata:kMDItemWhereFroms", &buf);
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (path, url, referrer);
}

/// Free space on the disk holding `dir`, in bytes.
pub fn free_space(dir: &Path) -> Option<u64> {
    fs2::available_space(dir).ok()
}
