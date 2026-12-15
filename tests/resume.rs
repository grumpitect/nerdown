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

// ---------------------------------------------------------------- multi connection

fn big_body() -> Vec<u8> {
    (0..3_000_000u32).map(|i| ((i * 7 + i / 251) % 253) as u8).collect()
}

/// A server that honours `Range: bytes=a-b`, counts requests and can throttle each response.
fn range_server(gap_ms: u64) -> (u16, Arc<Mutex<Vec<String>>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let log = Arc::new(Mutex::new(Vec::new()));
    let lg = log.clone();
    std::thread::spawn(move || {
        let data = Arc::new(big_body());
        for s in l.incoming() {
            let mut s = s.unwrap();
            let data = data.clone();
            let lg = lg.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let range = req.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("range: bytes=").map(String::from));
                lg.lock().unwrap().push(range.clone().unwrap_or_else(|| "none".into()));
                let total = data.len();
                let (st, en) = match &range {
                    Some(r) => {
                        let (a, b) = r.trim().split_once('-').unwrap();
                        (a.parse::<usize>().unwrap(), if b.is_empty() { total - 1 } else { b.parse().unwrap() })
                    }
                    None => (0, total - 1),
                };
                let head = if range.is_some() {
                    format!("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {st}-{en}/{total}\r\nContent-Length: {}\r\nETag: \"v1\"\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n", en - st + 1)
                } else {
                    format!("HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nETag: \"v1\"\r\nAccept-Ranges: bytes\r\nContent-Disposition: attachment; filename=\"f.bin\"\r\nConnection: close\r\n\r\n")
                };
                if s.write_all(head.as_bytes()).is_err() {
                    return;
                }
                if range.is_none() {
                    return; // the client only wanted the headers
                }
                for chunk in data[st..=en].chunks(65_536) {
                    if s.write_all(chunk).is_err() {
                        return;
                    }
                    if gap_ms > 0 {
                        std::thread::sleep(std::time::Duration::from_millis(gap_ms));
                    }
                }
            });
        }
    });
    (port, log)
}

fn multi_item(port: u16, dir: &std::path::Path, conns: u8) -> Arc<Mutex<Item>> {
    let it = item(port, dir);
    it.lock().unwrap().connections = conns;
    it
}

#[test]
fn several_connections_fetch_pieces_in_parallel_and_the_file_is_exact() {
    let dir = tmpdir("multi");
    let (port, log) = range_server(0);
    let it = multi_item(port, &dir, 4);
    run(it.clone(), Arc::new(AtomicBool::new(false)));
    assert_eq!(it.lock().unwrap().state, State::Done);
    assert_eq!(std::fs::read(dir.join("f.bin")).unwrap(), big_body());
    let ranged = log.lock().unwrap().iter().filter(|r| *r != "none").count();
    assert!(ranged >= 4, "expected several ranged requests, got {:?}", log.lock().unwrap());
    assert!(it.lock().unwrap().segments.is_empty(), "pieces are forgotten once done");
    assert!(!dir.join("f.bin.1.part").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_stopped_multi_download_resumes_from_saved_pieces_even_after_a_crash() {
    let dir = tmpdir("multikill");
    let (port, _log) = range_server(40);
    let it = multi_item(port, &dir, 4);
    let stop = Arc::new(AtomicBool::new(false));
    let (i2, s2) = (it.clone(), stop.clone());
    let h = std::thread::spawn(move || run(i2, s2));
    // Let it get part way, then cut it off like a kill: no tidy-up.
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        let g = it.lock().unwrap();
        if g.segments.iter().map(|s| s.pos - s.start).sum::<u64>() > 600_000 {
            break;
        }
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    h.join().unwrap();
    let saved = serde_json::to_string(&*it.lock().unwrap()).unwrap();
    let mut back: Item = serde_json::from_str(&saved).unwrap();
    assert!(!back.segments.is_empty() && back.segments.iter().any(|s| s.pos > s.start), "progress is saved with the item");
    // A save made a moment earlier than the last write is behind the file, never ahead: step one piece back.
    if let Some(s) = back.segments.iter_mut().find(|s| s.pos > s.start + 1000) {
        s.pos -= 1000;
    }
    assert!(back.segments.iter().all(|s| s.pos <= s.end));
    back.state = State::Queued;
    back.connections = 4;
    let it2 = Arc::new(Mutex::new(back));
    run(it2.clone(), Arc::new(AtomicBool::new(false)));
    assert_eq!(it2.lock().unwrap().state, State::Done);
    assert_eq!(std::fs::read(dir.join("f.bin")).unwrap(), big_body(), "bytes identical after resume");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_speed_limit_slows_every_connection_together() {
    let dir = tmpdir("limit");
    let (port, _) = range_server(0);
    let it = multi_item(port, &dir, 4);
    let lim = Arc::new(nerdload::engine::Limiter::default());
    lim.set(2_000_000); // 3 MB at 2 MB/s: about 1.5 s, not instant
    it.lock().unwrap().limiter = Some(lim);
    let t = std::time::Instant::now();
    run(it.clone(), Arc::new(AtomicBool::new(false)));
    let took = t.elapsed().as_secs_f64();
    assert_eq!(it.lock().unwrap().state, State::Done);
    assert!(took > 1.0 && took < 6.0, "took {took}s");
    assert_eq!(std::fs::read(dir.join("f.bin")).unwrap(), big_body());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_file_that_changes_under_a_multi_download_starts_over_instead_of_mixing_bytes() {
    let dir = tmpdir("multichange");
    let (port, _) = range_server(0);
    let it = multi_item(port, &dir, 4);
    {
        // Pretend an older run saved pieces for a different file: wrong validator, so the server (which
        // answers 206 only when it likes) is not the issue; a wrong-size part file resets the pieces.
        let mut g = it.lock().unwrap();
        g.total = Some(3_000_000);
        g.segments = vec![nerdload::engine::Seg { start: 0, end: 3_000_000, pos: 1_500_000 }];
    }
    std::fs::write(dir.join("f.bin.1.part"), b"short").unwrap();
    run(it.clone(), Arc::new(AtomicBool::new(false)));
    assert_eq!(it.lock().unwrap().state, State::Done);
    assert_eq!(std::fs::read(dir.join("f.bin")).unwrap(), big_body());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The child half of the kill -9 test: downloads slowly and saves its item to a file every 50 ms,
/// like the app does. Only runs when the parent sets NL_CHILD_DIR; otherwise it does nothing.
#[test]
fn kill9_child() {
    let Ok(dir) = std::env::var("NL_CHILD_DIR") else { return };
    let port: u16 = std::env::var("NL_CHILD_PORT").unwrap().parse().unwrap();
    let dir = std::path::PathBuf::from(dir);
    let it = multi_item(port, &dir, 4);
    let saver = it.clone();
    let state = dir.join("state.json");
    std::thread::spawn(move || loop {
        let json = serde_json::to_string(&*saver.lock().unwrap()).unwrap();
        let tmp = state.with_extension("tmp");
        std::fs::write(&tmp, json).unwrap();
        std::fs::rename(&tmp, &state).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
    });
    run(it, Arc::new(AtomicBool::new(false)));
}

#[test]
fn a_real_kill_minus_9_loses_nothing_and_the_resumed_file_is_exact() {
    let dir = tmpdir("kill9");
    let (port, _) = range_server(30);
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["kill9_child", "--exact", "--nocapture", "--test-threads=1"])
        .env("NL_CHILD_DIR", &dir)
        .env("NL_CHILD_PORT", port.to_string())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let state = dir.join("state.json");
    let mut got = 0;
    for _ in 0..300 {
        std::thread::sleep(std::time::Duration::from_millis(30));
        if let Ok(j) = std::fs::read_to_string(&state)
            && let Ok(it) = serde_json::from_str::<Item>(&j)
        {
            got = it.segments.iter().map(|s| s.pos - s.start).sum::<u64>();
            if got > 700_000 {
                break;
            }
        }
    }
    assert!(got > 700_000, "child made no progress ({got})");
    let kill = std::process::Command::new("kill").args(["-9", &child.id().to_string()]).status().unwrap();
    assert!(kill.success());
    let _ = child.wait();
    assert!(!dir.join("f.bin").exists(), "killed before finishing");
    let mut back: Item = serde_json::from_str(&std::fs::read_to_string(&state).unwrap()).unwrap();
    assert!(back.segments.iter().any(|s| s.pos > s.start), "pieces were saved before the kill");
    back.state = State::Queued;
    back.connections = 4;
    let it = Arc::new(Mutex::new(back));
    run(it.clone(), Arc::new(AtomicBool::new(false)));
    assert_eq!(it.lock().unwrap().state, State::Done);
    assert_eq!(std::fs::read(dir.join("f.bin")).unwrap(), big_body(), "identical bytes after kill -9 and resume");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_taken_name_is_remembered_as_saved_under_another_name() {
    let dir = tmpdir("renamed");
    let port = serve(true);
    std::fs::write(dir.join("f.bin"), b"someone else's file").unwrap();
    let u = url::Url::parse(&format!("http://127.0.0.1:{port}/f.bin")).unwrap();
    let it = Arc::new(Mutex::new(Item::new(1, &u, dir.clone())));
    run(it.clone(), Arc::new(AtomicBool::new(false)));
    let i = it.lock().unwrap();
    assert_eq!((i.state.clone(), i.filename.as_str(), i.renamed), (State::Done, "f (1).bin", true));
    assert_eq!(std::fs::read(dir.join("f.bin")).unwrap(), b"someone else's file", "the other file is untouched");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_free_name_is_not_marked_renamed() {
    let dir = tmpdir("notrenamed");
    let port = serve(true);
    let u = url::Url::parse(&format!("http://127.0.0.1:{port}/g.bin")).unwrap();
    let it = Arc::new(Mutex::new(Item::new(1, &u, dir.clone())));
    run(it.clone(), Arc::new(AtomicBool::new(false)));
    assert!(!it.lock().unwrap().renamed);
    std::fs::remove_dir_all(&dir).unwrap();
}
