//! Saved state: settings and the download list, one JSON file in the app data folder.

use crate::engine::{Item, State};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Theme {
    System,
    Light,
    Dark,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub download_dir: PathBuf,
    pub max_concurrent: usize,
    pub read_clipboard_on_add: bool,
    pub resume_on_start: bool,
    pub theme: Theme,
    /// Tell me when a download finishes or fails.
    pub notify_on_finish: bool,
    /// Keep the Mac awake while downloading.
    pub keep_awake: bool,
    /// One limit for all downloads together, in MB a second (0 = no limit).
    pub speed_limit_mbps: u32,
    /// Connections used for one download when the server allows it (1 to 16).
    pub connections: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            download_dir: dirs::download_dir().unwrap_or_else(|| PathBuf::from(".")),
            max_concurrent: 3,
            read_clipboard_on_add: true,
            resume_on_start: true,
            theme: Theme::System,
            notify_on_finish: true,
            keep_awake: true,
            speed_limit_mbps: 0,
            connections: 8,
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub settings: Settings,
    pub items: Vec<Item>,
    pub next_id: u64,
}

/// The app data folder. `NERDOWN_HOME` overrides it (tests, and a second profile).
pub fn data_dir() -> PathBuf {
    match std::env::var_os("NERDOWN_HOME") {
        Some(p) => PathBuf::from(p),
        None => {
            let base = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
            migrate_old_name(&base);
            base.join("nerdown")
        }
    }
}

/// The app used to be called nerdload. If its data folder is there and the new one is not,
/// move it over so the list, settings and partial downloads carry on. Never overwrites.
pub fn migrate_old_name(base: &Path) {
    let (old, new) = (base.join("nerdload"), base.join("nerdown"));
    if old.is_dir() && !new.exists() {
        let _ = std::fs::rename(&old, &new);
    }
}

pub fn default_path() -> PathBuf {
    data_dir().join("state.json")
}

pub fn load(path: &Path) -> Saved {
    let mut saved: Saved = std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    for it in &mut saved.items {
        let part_len = std::fs::metadata(it.part_path()).map(|m| m.len()).unwrap_or(0);
        match it.state {
            State::Downloading | State::Queued => {
                it.state = if saved.settings.resume_on_start { State::Queued } else { State::Paused };
            }
            // A network failure may be gone after a restart or reboot: try once more.
            State::Failed(ref e) if saved.settings.resume_on_start && crate::engine::is_transient(e) => {
                it.state = State::Queued;
            }
            _ => {}
        }
        if it.state != State::Done {
            it.downloaded = part_len;
        }
    }
    saved.next_id = saved.next_id.max(saved.items.iter().map(|i| i.id + 1).max().unwrap_or(1));
    saved
}

pub fn save(path: &Path, saved: &Saved) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    {
        use std::io::Write;
        // Download cookies live in this file, so keep it private to the user.
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
        let mut f = opts.open(&tmp)?;
        f.write_all(&serde_json::to_vec_pretty(saved).map_err(std::io::Error::other)?)?;
        // Sync before the rename, so a crash never leaves an empty state file.
        f.sync_all()?;
    }
    std::fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_data_folder_moves_to_the_new_name_once() {
        let base = std::env::temp_dir().join(format!("nerdown-migrate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("nerdload")).unwrap();
        std::fs::write(base.join("nerdload/state.json"), "old").unwrap();
        migrate_old_name(&base);
        assert_eq!(std::fs::read_to_string(base.join("nerdown/state.json")).unwrap(), "old");
        assert!(!base.join("nerdload").exists());
        // A second old folder never overwrites a folder that already exists under the new name.
        std::fs::create_dir_all(base.join("nerdload")).unwrap();
        migrate_old_name(&base);
        assert!(base.join("nerdload").exists() && base.join("nerdown/state.json").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn round_trip_and_restart_states() {
        let dir = std::env::temp_dir().join(format!("nerdown-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("state.json");
        let u = url::Url::parse("https://a.com/f.zip").unwrap();
        let mut a = Item::new(1, &u, dir.clone());
        a.state = State::Downloading;
        let mut b = Item::new(2, &u, dir.clone());
        b.state = State::Paused;
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(a.part_path(), vec![0u8; 10]).unwrap();
        let mut c = Item::new(3, &u, dir.clone());
        c.state = State::Failed("read failed: timed out".into());
        let mut d = Item::new(4, &u, dir.clone());
        d.state = State::Failed("server replied 404 Not Found".into());
        let saved = Saved { items: vec![a, b, c, d], next_id: 5, ..Default::default() };
        save(&path, &saved).unwrap();
        let back = load(&path);
        assert_eq!(back.items[0].state, State::Queued);
        assert_eq!(back.items[0].downloaded, 10);
        assert_eq!(back.items[1].state, State::Paused);
        assert_eq!(back.items[2].state, State::Queued, "network failure is tried again after a restart");
        assert!(matches!(back.items[3].state, State::Failed(_)), "a server refusal stays failed");
        assert_eq!(back.next_id, 5);
        assert_eq!(load(&dir.join("missing.json")).items.len(), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
