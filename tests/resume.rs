use nerdload::engine::{Item, State, run, run_with};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

fn body() -> Vec<u8> {
    (0..500_000u32).map(|i| (i % 251) as u8).collect()
}

/// Tiny HTTP server. `ranges`: honour Range headers or ignore them.
fn serve(ranges: bool) -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let data = body();
        for s in l.incoming() {
            let mut s = s.unwrap();
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let start = req
                .lines()
                .find_map(|l| l.to_ascii_lowercase().strip_prefix("range: bytes=").map(|v| v.trim_end_matches('-').to_string()))
                .and_then(|v| v.parse::<usize>().ok())
                .filter(|_| ranges);
            let head = match start {
                Some(st) => format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {st}-{}/{}\r\nContent-Length: {}\r\nETag: \"v1\"\r\nConnection: close\r\n\r\n",
                    data.len() - 1, data.len(), data.len() - st
                ),
                None => format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nETag: \"v1\"\r\nContent-Disposition: attachment; filename=\"f.bin\"\r\nConnection: close\r\n\r\n",
                    data.len()
                ),
            };
            // The client may hang up early (a changed file makes it start over): not an error here.
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(&data[start.unwrap_or(0)..]);
        }
    });
    port
}

fn tmpdir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("nerdload-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn item(port: u16, dir: &std::path::Path) -> Arc<Mutex<Item>> {
    let u = url::Url::parse(&format!("http://127.0.0.1:{port}/f.bin")).unwrap();
    Arc::new(Mutex::new(Item::new(1, &u, dir.to_path_buf())))
}

#[test]
fn fresh_download() {
    let dir = tmpdir("fresh");
    let it = item(serve(true), &dir);
    run(it.clone(), Arc::new(AtomicBool::new(false)));
    assert_eq!(it.lock().unwrap().state, State::Done);
    assert_eq!(std::fs::read(dir.join("f.bin")).unwrap(), body());
    assert!(!dir.join("f.bin.1.part").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn resumes_partial_file() {
    let dir = tmpdir("resume");
    let it = item(serve(true), &dir);
    std::fs::write(dir.join("f.bin.1.part"), &body()[..123_456]).unwrap();
    run(it.clone(), Arc::new(AtomicBool::new(false)));
    assert_eq!(it.lock().unwrap().state, State::Done);
    assert_eq!(std::fs::read(dir.join("f.bin")).unwrap(), body());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn restarts_when_server_ignores_range() {
    let dir = tmpdir("norange");
    let it = item(serve(false), &dir);
    std::fs::write(dir.join("f.bin.1.part"), &body()[..1000]).unwrap();
    run(it.clone(), Arc::new(AtomicBool::new(false)));
    assert_eq!(it.lock().unwrap().state, State::Done);
    assert_eq!(std::fs::read(dir.join("f.bin")).unwrap(), body());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn stop_flag_keeps_part_file() {
    let dir = tmpdir("stop");
    let it = item(serve(true), &dir);
    run(it.clone(), Arc::new(AtomicBool::new(true)));
    assert!(dir.join("f.bin.1.part").exists());
    assert!(!dir.join("f.bin").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn stop_keeps_paused_state() {
    let dir = tmpdir("paused");
    let it = item(serve(true), &dir);
    it.lock().unwrap().state = State::Paused;
    run(it.clone(), Arc::new(AtomicBool::new(true)));
    assert_eq!(it.lock().unwrap().state, State::Paused);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn same_name_downloads_do_not_share_files() {
    let dir = tmpdir("samename");
    let port = serve(true);
    let mk = |id: u64, path: &str| {
        let u = url::Url::parse(&format!("http://127.0.0.1:{port}/{path}/f.bin")).unwrap();
        Arc::new(Mutex::new(Item::new(id, &u, dir.clone())))
    };
    let (a, b) = (mk(1, "x"), mk(2, "y"));
    let hs: Vec<_> = [a.clone(), b.clone()]
        .into_iter()
        .map(|i| std::thread::spawn(move || run(i, Arc::new(AtomicBool::new(false)))))
        .collect();
    hs.into_iter().for_each(|h| h.join().unwrap());
    assert_eq!(a.lock().unwrap().state, State::Done);
    assert_eq!(b.lock().unwrap().state, State::Done);
    assert_eq!(std::fs::read(dir.join("f.bin")).unwrap(), body());
    assert_eq!(std::fs::read(dir.join("f (1).bin")).unwrap(), body());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Server sends `chunks` pieces `gap_ms` apart, then optionally stalls forever.
fn slow_server(chunks: usize, gap_ms: u64, stall_forever: bool) -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let mut s = s.unwrap();
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                let _ = s.read(&mut buf);
                let total = chunks * 10 + if stall_forever { 1000 } else { 0 };
                let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n").as_bytes());
                for _ in 0..chunks {
                    let _ = s.write_all(&[7u8; 10]);
                    let _ = s.flush();
                    std::thread::sleep(std::time::Duration::from_millis(gap_ms));
                }
                if stall_forever {
                    std::thread::sleep(std::time::Duration::from_secs(60));
                }
            });
        }
    });
    port
}

#[test]
fn stalled_connection_times_out_and_fails() {
    let dir = tmpdir("stall");
    let it = item(slow_server(2, 50, true), &dir);
    let started = std::time::Instant::now();
    run_with(it.clone(), Arc::new(AtomicBool::new(false)), &[], std::time::Duration::from_millis(500));
    assert!(matches!(it.lock().unwrap().state, State::Failed(_)), "{:?}", it.lock().unwrap().state);
    assert!(started.elapsed().as_secs() < 10);
    assert!(!dir.join("f.bin").exists());
    assert!(dir.join("f.bin.1.part").exists(), "partial bytes are kept for resume");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn slow_but_steady_download_is_not_cut_off() {
    let dir = tmpdir("steady");
    // 8 chunks 250 ms apart = 2 s total, with a 1 s per-read timeout: must finish.
    let it = item(slow_server(8, 250, false), &dir);
    run_with(it.clone(), Arc::new(AtomicBool::new(false)), &[], std::time::Duration::from_secs(1));
    assert_eq!(it.lock().unwrap().state, State::Done);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A server that answers 503 every time.
fn broken_server() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let mut s = s.unwrap();
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf);
            let _ = s.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
    });
    port
}

#[test]
fn lost_connection_waits_as_queued_then_fails_when_retries_run_out() {
    let dir = tmpdir("retry");
    let it = item(broken_server(), &dir);
    let stop = Arc::new(AtomicBool::new(false));
    // First attempt: a 503 is temporary, so the item goes back to Queued with a retry time
    // (it must not hold a download slot while it waits).
    run_with(it.clone(), stop.clone(), &[1, 1], std::time::Duration::from_secs(2));
    {
        let i = it.lock().unwrap();
        assert_eq!(i.state, State::Queued);
        assert_eq!(i.retries, 1);
        assert!(i.retry_at.is_some());
    }
    run_with(it.clone(), stop.clone(), &[1, 1], std::time::Duration::from_secs(2));
    assert_eq!(it.lock().unwrap().state, State::Queued);
    assert_eq!(it.lock().unwrap().retries, 2);
    // Retries used up: now it is Failed, with the server's answer.
    run_with(it.clone(), stop, &[1, 1], std::time::Duration::from_secs(2));
    let i = it.lock().unwrap();
    assert!(matches!(&i.state, State::Failed(e) if e.contains("503")), "{:?}", i.state);
    assert!(i.retry_at.is_none());
    drop(i);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn resume_restarts_when_total_size_changed() {
    let dir = tmpdir("changed");
    let port = serve(true);
    let it = item(port, &dir);
    // A leftover part file from a file that was 999 bytes long (no ETag known).
    {
        let mut i = it.lock().unwrap();
        i.total = Some(999);
        i.etag = None;
        std::fs::write(i.part_path(), vec![7u8; 100]).unwrap();
    }
    run(it.clone(), Arc::new(AtomicBool::new(false)));
    assert_eq!(it.lock().unwrap().state, State::Done);
    let got = std::fs::read(dir.join("f.bin")).unwrap();
    assert_eq!(got, body(), "old bytes must not be spliced into the new file");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
fn finished_file_is_quarantined_and_remembers_where_it_came_from() {
    let dir = tmpdir("quarantine");
    let it = item(serve(true), &dir);
    run(it.clone(), Arc::new(AtomicBool::new(false)));
    let f = dir.join("f.bin");
    let q = xattr::get(&f, "com.apple.quarantine").unwrap().expect("quarantine flag");
    assert!(String::from_utf8_lossy(&q).starts_with("0083;") && String::from_utf8_lossy(&q).contains("nerdload"));
    let from = xattr::get(&f, "com.apple.metadata:kMDItemWhereFroms").unwrap().expect("where from");
    let urls: Vec<String> = plist::from_bytes(&from).unwrap();
    assert!(urls[0].starts_with("http://127.0.0.1:") && urls[0].ends_with("/f.bin"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_full_disk_pauses_the_download_instead_of_failing_it() {
    let dir = tmpdir("diskfull");
    let it = item(serve(true), &dir);
    // Insist on far more free space than any disk has.
    it.lock().unwrap().extra_free_required = u64::MAX / 4;
    run(it.clone(), Arc::new(AtomicBool::new(false)));
    let g = it.lock().unwrap();
    assert_eq!(g.state, State::Paused, "must pause, not fail");
    assert!(g.need_space.unwrap() > 1_000_000_000);
    assert!(!dir.join("f.bin").exists());
    drop(g);
    std::fs::remove_dir_all(&dir).unwrap();
}
