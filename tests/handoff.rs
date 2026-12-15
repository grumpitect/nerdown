//! The Chrome helper end to end: native messages in, inbox files out, app started when closed.

use nerdload::inbox;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn frame(json: &str) -> Vec<u8> {
    let mut v = (json.len() as u32).to_le_bytes().to_vec();
    v.extend_from_slice(json.as_bytes());
    v
}

/// Send messages to a fresh helper process, return its replies as text.
fn talk(home: &std::path::Path, app: &std::path::Path, messages: &[&str]) -> Vec<String> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_nerdload-host"))
        .env("NERDLOAD_HOME", home)
        .env("NERDLOAD_APP", app)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    for m in messages {
        stdin.write_all(&frame(m)).unwrap();
    }
    drop(stdin);
    let mut out = Vec::new();
    child.stdout.take().unwrap().read_to_end(&mut out).unwrap();
    child.wait().unwrap();
    let mut replies = Vec::new();
    let mut i = 0;
    while i + 4 <= out.len() {
        let n = u32::from_le_bytes(out[i..i + 4].try_into().unwrap()) as usize;
        replies.push(String::from_utf8(out[i + 4..i + 4 + n].to_vec()).unwrap());
        i += 4 + n;
    }
    replies
}

#[test]
fn helper_queues_jobs_and_starts_the_closed_app() {
    let home = std::env::temp_dir().join(format!("nerdload-handoff-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    // The helper and this test share one data folder through NERDLOAD_HOME.
    unsafe { std::env::set_var("NERDLOAD_HOME", &home) };

    // A stand-in "app" that only leaves a marker, so we can see it was started.
    let marker = home.join("started");
    let fake = home.join("fake-app.sh");
    std::fs::write(&fake, format!("#!/bin/sh\necho started > '{}'\n", marker.display())).unwrap();
    std::fs::set_permissions(&fake, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();

    // App closed: the job is queued with its headers and the app is started.
    let r = talk(
        &home,
        &fake,
        &[
            r#"{"url":"https://example.com/big.zip","referrer":"https://example.com/page","cookies":"a=1; b=2","user_agent":"UA/1"}"#,
            r#"{"url":"file:///etc/passwd"}"#,
            r#"{"nonsense":true}"#,
        ],
    );
    assert_eq!(r[0], r#"{"ok":true}"#);
    assert!(r[1].contains(r#""ok":false"#), "file links are refused: {}", r[1]);
    assert!(r[2].contains(r#""ok":false"#));
    let t = Instant::now();
    while !marker.exists() && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(marker.exists(), "closed app was not started");

    let jobs = inbox::drain();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].url, "https://example.com/big.zip");
    assert_eq!(jobs[0].cookies.as_deref(), Some("a=1; b=2"));
    assert_eq!(jobs[0].user_agent.as_deref(), Some("UA/1"));
    assert!(inbox::drain().is_empty(), "a job is taken once");

    // App running (we hold its lock): the job is queued, nothing is started again.
    std::fs::remove_file(&marker).unwrap();
    let lock = inbox::try_lock_app().expect("lock is free after the helper's check");
    assert!(inbox::app_running(), "our lock shows as a running app");
    let r = talk(&home, &fake, &[r#"{"url":"https://example.com/two.zip"}"#]);
    assert_eq!(r[0], r#"{"ok":true}"#);
    std::thread::sleep(Duration::from_millis(500));
    assert!(!marker.exists(), "running app must not be started again");
    assert_eq!(inbox::drain().len(), 1);
    drop(lock);
    std::fs::remove_dir_all(&home).unwrap();
}
