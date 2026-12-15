//! Chrome native messaging helper. Chrome starts it, sends one JSON message per
//! download (4 byte little-endian length, then JSON) and reads one reply the same way.
//! It queues the job in the inbox and starts nerdload if it is not running.
//! It never opens a window and never touches the network, so it answers in milliseconds.

use nerdload::inbox::{self, Job};
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

const MAX_MESSAGE: usize = 1024 * 1024;

fn read_message(r: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut len = [0u8; 4];
    match r.read_exact(&mut len) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_MESSAGE {
        return Err(io::Error::other("message too large"));
    }
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf)?;
    Ok(Some(buf))
}

fn reply(w: &mut impl Write, ok: bool, error: &str) -> io::Result<()> {
    let body = if ok { r#"{"ok":true}"#.to_string() } else { serde_json::json!({ "ok": false, "error": error }).to_string() };
    w.write_all(&(body.len() as u32).to_le_bytes())?;
    w.write_all(body.as_bytes())?;
    w.flush()
}

/// Where the app lives: `NERDLOAD_APP` if set, else the bundle this helper sits in,
/// else the `nerdload` program next to it.
fn app_target() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("NERDLOAD_APP") {
        return Some(PathBuf::from(p));
    }
    let exe = std::env::current_exe().ok()?;
    let macos = exe.parent()?;
    if macos.ends_with("Contents/MacOS") {
        return macos.parent()?.parent().map(PathBuf::from);
    }
    Some(macos.join("nerdload"))
}

fn start_app() {
    let Some(target) = app_target() else { return };
    let mut cmd = if target.extension().is_some_and(|e| e == "app") {
        // Through Launch Services, so the app is not a child that dies with Chrome's helper.
        let mut c = Command::new("/usr/bin/open");
        c.arg(&target);
        c
    } else {
        let mut c = Command::new(&target);
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut c, 0);
        c
    };
    let _ = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}

fn main() {
    let (mut stdin, mut stdout) = (io::stdin().lock(), io::stdout().lock());
    let mut started = false;
    loop {
        let msg = match read_message(&mut stdin) {
            Ok(Some(m)) => m,
            Ok(None) => return,
            Err(e) => {
                let _ = reply(&mut stdout, false, &format!("bad message: {e}"));
                return;
            }
        };
        let outcome = serde_json::from_slice::<Job>(&msg)
            .map_err(|_| "not a download request".to_string())
            .and_then(|job| job.valid_url().map(|_| job).ok_or_else(|| "not an http or https link".to_string()))
            .and_then(|job| inbox::enqueue(&job).map_err(|e| format!("could not queue: {e}")));
        if outcome.is_ok() && !started && !inbox::app_running() {
            start_app();
            started = true;
        }
        if reply(&mut stdout, outcome.is_ok(), outcome.as_ref().err().map_or("", |s| s)).is_err() {
            return;
        }
    }
}
