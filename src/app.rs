//! The desktop window: merged toolbar, the download grid, status bar and dialogs.
//! Layout numbers come from docs/mockups/option-a-spec.md. What a row says lives in view.rs.
#![allow(deprecated)]

use crate::engine::{self, Gone, Item, Shared, State};
use crate::icons::{self, Icon};
use crate::inbox;
use crate::store::{self, Saved, Settings, Theme};
use crate::urls::parse_urls;
use crate::view::{self, Act, ClipFill, Counts, Dot};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

/// Remember when the process began, so `NERDOWN_TIMING=1` can print time to first frame.
pub fn mark_start() {
    let _ = START.set(Instant::now());
}

const ROW_H: f32 = 64.0;
const PAD: f32 = 20.0;

// ---------------------------------------------------------------- colours

/// The colour tokens of the spec, section 20.
#[derive(Clone, Copy)]
pub struct Tok {
    pub bg: Color32,
    pub bg2: Color32,
    pub bg3: Color32,
    pub btn: Color32,
    pub bline: Color32,
    pub line: Color32,
    pub hair: Color32,
    pub text: Color32,
    pub weak: Color32,
    pub accent: Color32,
    pub onaccent: Color32,
    pub paused: Color32,
    pub done: Color32,
    pub fail: Color32,
    pub fail_soft: Color32,
    pub fail_ink: Color32,
    pub accent_soft: Color32,
    pub sel: Color32,
    pub hover: Color32,
    pub track: Color32,
    pub stripe: Color32,
    pub field: Color32,
}

const fn c(h: u32) -> Color32 {
    Color32::from_rgb((h >> 16) as u8, (h >> 8) as u8, h as u8)
}

pub fn tok(dark: bool) -> Tok {
    if dark {
        Tok {
            bg: c(0x1E1E20), bg2: c(0x252528), bg3: c(0x323236), btn: c(0x2A2A2E), bline: c(0x7C7C84), line: c(0x3A3A3F),
            hair: c(0x2E2E32), text: c(0xECECEF), weak: c(0xA6A6AE), accent: c(0x5AA9FF), onaccent: c(0x08182B),
            paused: c(0xE5B550), done: c(0x5CC98A), fail: c(0xFF7B72), fail_soft: c(0x3F2422), fail_ink: c(0xFF9189),
            accent_soft: c(0x1D3249), sel: c(0x233244), hover: c(0x26262A), track: c(0x3A3A40), stripe: c(0x55555C), field: c(0x161618),
        }
    } else {
        Tok {
            bg: c(0xFFFFFF), bg2: c(0xF5F5F7), bg3: c(0xE6E6EB), btn: c(0xF5F5F7), bline: c(0x888892), line: c(0xD6D6DC),
            hair: c(0xE9E9ED), text: c(0x1D1D1F), weak: c(0x575761), accent: c(0x1A63C2), onaccent: c(0xFFFFFF),
            paused: c(0x875A00), done: c(0x17773A), fail: c(0xC4202B), fail_soft: c(0xFDEDEC), fail_ink: c(0xA01A24),
            accent_soft: c(0xE8F1FC), sel: c(0xEDF3FC), hover: c(0xF6F6F8), track: c(0xE1E1E7), stripe: c(0xB9B9C1), field: c(0xFFFFFF),
        }
    }
}

/// Fonts sizes, spacing and colours for both themes, set once.
pub fn apply_style(ctx: &egui::Context) {
    use egui::{FontFamily::Proportional, FontFamily::Monospace, TextStyle};
    for (theme, dark) in [(egui::Theme::Dark, true), (egui::Theme::Light, false)] {
        let t = tok(dark);
        ctx.style_mut_of(theme, |s| {
            s.text_styles = [
                (TextStyle::Body, FontId::new(13.0, Proportional)),
                (TextStyle::Button, FontId::new(13.0, Proportional)),
                (TextStyle::Small, FontId::new(11.0, Proportional)),
                (TextStyle::Heading, FontId::new(15.0, Proportional)),
                (TextStyle::Monospace, FontId::new(12.0, Monospace)),
            ]
            .into();
            s.spacing.button_padding = vec2(14.0, 3.0);
            s.spacing.interact_size.y = 24.0;
            s.spacing.interact_size.x = 80.0; // Apple's minimum push button width
            s.spacing.item_spacing = vec2(12.0, 8.0);
            s.spacing.scroll = egui::style::ScrollStyle::floating();
            let v = &mut s.visuals;
            v.panel_fill = t.bg;
            v.window_fill = t.bg;
            v.extreme_bg_color = t.field;
            v.faint_bg_color = t.bg2;
            v.window_stroke = Stroke::new(1.0, t.line);
            v.window_corner_radius = 12.0.into();
            v.menu_corner_radius = 10.0.into();
            v.hyperlink_color = t.accent;
            v.weak_text_color = Some(t.weak);
            v.selection.bg_fill = t.accent_soft;
            v.selection.stroke = Stroke::new(1.0, t.accent);
            for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
                w.corner_radius = 7.0.into();
                w.fg_stroke.color = t.text;
            }
            v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, t.hair);
            v.widgets.inactive.weak_bg_fill = t.btn;
            v.widgets.inactive.bg_fill = t.btn;
            v.widgets.inactive.bg_stroke = Stroke::new(1.0, t.bline);
            v.widgets.hovered.weak_bg_fill = t.bg3;
            v.widgets.hovered.bg_fill = t.bg3;
            v.widgets.hovered.bg_stroke = Stroke::new(1.0, t.bline);
            v.widgets.active.weak_bg_fill = t.line;
            v.widgets.active.bg_fill = t.line;
            v.widgets.active.bg_stroke = Stroke::new(1.0, t.bline);
        });
    }
}

// ---------------------------------------------------------------- state

struct Entry {
    item: Shared,
    stop: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
}

impl Entry {
    fn new(item: Item) -> Self {
        Entry { item: Arc::new(Mutex::new(item)), stop: Arc::new(AtomicBool::new(false)), alive: Arc::new(AtomicBool::new(false)) }
    }
}

#[derive(Default)]
struct AddDialog {
    text: String,
    clip_status: String,
    clip_ok: bool,
    notice: String,
    focus_done: bool,
}

/// Which things in the machine around the window the app may touch. Tests swap these,
/// so no test ever reads the real clipboard or opens a real file.
pub struct Env {
    pub clipboard: Box<dyn Fn() -> Option<String> + Send + Sync>,
    pub open: Box<dyn Fn(&Path) -> bool + Send + Sync>,
    pub reveal: Box<dyn Fn(&Path) -> bool + Send + Sync>,
    pub pick_folder: Box<dyn Fn(&Path) -> Option<PathBuf> + Send + Sync>,
    /// Start download threads for queued items.
    pub run_workers: bool,
    /// Take jobs from the browser inbox.
    pub read_inbox: bool,
    /// Tell the user about a finished or failed download (title, body).
    pub notify: Box<dyn Fn(&str, &str) + Send + Sync>,
    /// Whether a finished file is still on disk (tests say yes without looking).
    pub probe: Box<dyn Fn(&Path) -> Probe + Send + Sync>,
    /// The Dock icon's bar changed: draw it.
    pub dock: Box<dyn Fn(crate::dock::Look) + Send + Sync>,
    /// Number on the Dock icon.
    pub badge: Box<dyn Fn(usize) + Send + Sync>,
    /// Called once for every download the browser adds (the Dock icon bounces).
    pub bounce: Box<dyn Fn() + Send + Sync>,
    /// Really hold the Mac awake (a helper process); tests only look at `awake_wanted`.
    pub hold_awake: bool,
}

impl Env {
    pub fn real() -> Env {
        Env {
            clipboard: Box::new(|| arboard::Clipboard::new().and_then(|mut c| c.get_text()).ok()),
            open: Box::new(|p| open::that(p).is_ok()),
            reveal: Box::new(|p| std::process::Command::new("/usr/bin/open").arg("-R").arg(p).status().is_ok()),
            pick_folder: Box::new(|dir| rfd::FileDialog::new().set_directory(dir).pick_folder()),
            run_workers: true,
            read_inbox: true,
            probe: Box::new(probe_disk),
            dock: Box::new(|look| {
                let (base, w, h) = crate::dock::decode_png(include_bytes!("../assets/icon-base-512.png"));
                let img = crate::dock::render(&base, w, h, look);
                crate::platform::set_dock_icon(&crate::dock::encode_png(&img, w, h));
            }),
            notify: Box::new(crate::platform::notify),
            badge: Box::new(crate::platform::set_badge),
            bounce: Box::new(crate::platform::bounce_dock),
            hold_awake: true,
        }
    }

    /// For tests: nothing leaves the process. The clipboard is empty, nothing opens.
    pub fn test() -> Env {
        Env {
            clipboard: Box::new(|| Some(String::new())),
            open: Box::new(|_| true),
            reveal: Box::new(|_| true),
            pick_folder: Box::new(|_| None),
            run_workers: false,
            read_inbox: false,
            probe: Box::new(|_| Probe::Unchecked),
            dock: Box::new(|_| {}),
            notify: Box::new(|_, _| {}),
            badge: Box::new(|_| {}),
            bounce: Box::new(|| {}),
            hold_awake: false,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Pick {
    Act(Act),
    CopyLink,
    CopyPath,
    Remove,
    NewLink,
    Verify,
}

/// What the disk says about a finished file's place.
#[derive(Clone, Debug, PartialEq)]
pub enum Probe {
    /// Tests: do not look.
    Unchecked,
    /// The file is there (length, inode).
    Present(u64, u64),
    NoFile,
    NoFolder,
    /// The path is on a drive that is not connected (its name).
    Offline(String),
}

/// Look at the real disk for the file at `path`.
pub fn probe_disk(path: &Path) -> Probe {
    use std::os::unix::fs::MetadataExt;
    if let Ok(m) = std::fs::metadata(path) {
        return Probe::Present(m.len(), m.ino());
    }
    let mut comps = path.components();
    if let (Some(_), Some(c1), Some(c2)) = (comps.next(), comps.next(), comps.next())
        && c1.as_os_str() == "Volumes"
    {
        let vol = Path::new("/Volumes").join(c2.as_os_str());
        if !vol.exists() {
            return Probe::Offline(c2.as_os_str().to_string_lossy().into_owned());
        }
    }
    if path.parent().is_some_and(|d| d.exists()) { Probe::NoFile } else { Probe::NoFolder }
}

/// The "New link" and "Verify checksum" dialogs.
struct NewLink {
    id: u64,
    text: String,
}

struct Verify {
    id: u64,
    text: String,
    result: Arc<Mutex<Option<Result<(bool, String), String>>>>,
    running: bool,
}

pub struct App {
    entries: Vec<Entry>,
    settings: Settings,
    next_id: u64,
    state_path: PathBuf,
    pub env: Env,
    add: Option<AddDialog>,
    settings_open: bool,
    /// A cancel or delete waiting for the user's answer: row id.
    confirm: Option<(u64, Act)>,
    selected: Option<u64>,
    filter: String,
    focus_filter: bool,
    /// Row menu: row id and where it opened.
    menu: Option<(u64, Pos2)>,
    menu_frame: u64,
    message: Option<(String, Instant)>,
    last_save: Instant,
    dirty_hash: String,
    last_sig: Vec<(u64, u8, String, bool)>,
    last_inbox: Option<Instant>,
    /// Space left of the toolbar for the window buttons (78 when the title bar is merged in).
    pub toolbar_inset: f32,
    cut_cache: HashMap<(String, u32), String>,
    scroll_y: f32,
    view_h: f32,
    scroll_to: Option<usize>,
    /// The quit question is open (⌘Q or the close button while downloads are active).
    quit_confirm: bool,
    /// The user said Quit: let the close go through.
    quit_now: bool,
    new_link: Option<NewLink>,
    verify: Option<Verify>,
    limiter: Arc<engine::Limiter>,
    awake: Option<crate::platform::AwakeLock>,
    /// Ids already reported as finished or failed (None until the first look, so old rows stay quiet).
    reported: Option<std::collections::HashSet<(u64, bool)>>,
    badge_shown: usize,
    last_file_check: Option<Instant>,
    bulk_redownload: bool,
    dock_batch: crate::dock::Batch,
    dock_look: Option<crate::dock::Look>,
    last_dock: Option<Instant>,
    focused: bool,
}

fn dark_of(ui: &egui::Ui) -> bool {
    ui.visuals().dark_mode
}

impl App {
    /// The real app: state from disk, real clipboard and Finder.
    pub fn new(ctx: &egui::Context) -> Self {
        if std::env::var_os("NERDOWN_TIMING").is_some() {
            eprintln!("app new at {} ms", START.get().map_or(0, |t| t.elapsed().as_millis()));
        }
        let state_path = store::default_path();
        let saved = store::load(&state_path);
        Self::with(ctx, state_path, saved, Env::real())
    }

    pub fn with(ctx: &egui::Context, state_path: PathBuf, saved: Saved, env: Env) -> Self {
        let app = App {
            entries: saved.items.into_iter().map(Entry::new).collect(),
            settings: saved.settings,
            next_id: saved.next_id.max(1),
            state_path,
            env,
            add: None,
            settings_open: false,
            confirm: None,
            selected: None,
            filter: String::new(),
            focus_filter: false,
            menu: None,
            menu_frame: 0,
            message: None,
            last_save: Instant::now(),
            dirty_hash: String::new(),
            last_sig: Vec::new(),
            last_inbox: None,
            toolbar_inset: PAD,
            cut_cache: HashMap::new(),
            scroll_y: 0.0,
            view_h: 400.0,
            scroll_to: None,
            quit_confirm: false,
            quit_now: false,
            new_link: None,
            verify: None,
            limiter: Arc::new(engine::Limiter::default()),
            awake: None,
            reported: None,
            badge_shown: 0,
            last_file_check: None,
            bulk_redownload: false,
            dock_batch: crate::dock::Batch::default(),
            dock_look: None,
            last_dock: None,
            focused: true,
        };
        apply_style(ctx);
        app.apply_theme(ctx);
        app
    }

    fn apply_theme(&self, ctx: &egui::Context) {
        ctx.set_theme(match self.settings.theme {
            Theme::System => egui::ThemePreference::System,
            Theme::Light => egui::ThemePreference::Light,
            Theme::Dark => egui::ThemePreference::Dark,
        });
    }

    // ------------------------------------------------------------ test and tool helpers

    pub fn push_item(&mut self, item: Item) {
        self.next_id = self.next_id.max(item.id + 1);
        self.entries.push(Entry::new(item));
    }

    pub fn items(&self) -> Vec<Item> {
        self.entries.iter().map(|e| e.item.lock().unwrap().clone()).collect()
    }

    /// For tests: set a row's state directly, as a worker thread would.
    pub fn set_item_state(&mut self, id: u64, state: State) {
        if let Some(e) = self.entries.iter().find(|e| e.item.lock().unwrap().id == id) {
            e.item.lock().unwrap().state = state;
        }
    }

    /// For tests: change every row, as a worker thread would.
    pub fn items_mut_for_test(&mut self, f: impl Fn(&mut Item)) {
        for e in &self.entries {
            f(&mut e.item.lock().unwrap());
        }
    }

    pub fn settings_mut(&mut self) -> &mut Settings {
        &mut self.settings
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn is_add_open(&self) -> bool {
        self.add.is_some()
    }

    pub fn add_text(&self) -> Option<String> {
        self.add.as_ref().map(|d| d.text.clone())
    }

    pub fn filter_text(&self) -> &str {
        &self.filter
    }

    pub fn open_add(&mut self) {
        let mut d = AddDialog::default();
        if self.settings.read_clipboard_on_add {
            let text = (self.env.clipboard)();
            let fill = view::classify_clipboard(text.as_deref());
            let (kind, msg) = view::clip_status(&fill);
            d.clip_ok = kind == "ok";
            d.clip_status = msg;
            if let ClipFill::Links(v) = fill {
                d.text = v.join("\n");
            }
        }
        self.add = Some(d);
    }

    fn snapshot(&self) -> Saved {
        Saved { settings: self.settings.clone(), items: self.items(), next_id: self.next_id }
    }

    fn save_if_changed(&mut self, force: bool) {
        if !force && self.last_save.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.last_save = Instant::now();
        let snap = self.snapshot();
        let Ok(json) = serde_json::to_string(&snap) else { return };
        if json != self.dirty_hash {
            let _ = store::save(&self.state_path, &snap);
            self.dirty_hash = json;
        }
    }

    fn add_links(&mut self, links: &[String]) -> (usize, usize) {
        let (mut added, mut skipped) = (0, 0);
        for l in links {
            let Ok(url) = url::Url::parse(l) else { continue };
            if self.entries.iter().any(|e| e.item.lock().unwrap().url == url.as_str()) {
                skipped += 1;
                continue;
            }
            let item = Item::new(self.next_id, &url, self.settings.download_dir.clone());
            self.next_id += 1;
            self.entries.insert(0, Entry::new(item));
            added += 1;
        }
        (added, skipped)
    }

    /// A download the browser handed over (through the inbox). Same link already
    /// in progress is skipped; a finished one may be downloaded again.
    fn add_job(&mut self, job: inbox::Job) -> Result<String, String> {
        let url = job.valid_url().ok_or_else(String::new)?;
        let busy = self.entries.iter().any(|e| {
            let it = e.item.lock().unwrap();
            it.url == url.as_str() && it.state != State::Done
        });
        if busy {
            return Err(engine::Item::new(0, &url, PathBuf::new()).filename);
        }
        let mut item = Item::new(self.next_id, &url, self.settings.download_dir.clone());
        item.referer = job.referrer;
        item.cookie = job.cookies;
        item.user_agent = job.user_agent;
        let name = item.filename.clone();
        self.next_id += 1;
        self.entries.insert(0, Entry::new(item));
        Ok(name)
    }

    /// Hand jobs to the app as the inbox would (tests).
    pub fn take_jobs_for_test(&mut self, jobs: Vec<inbox::Job>) {
        self.take_jobs(jobs);
    }

    /// Take jobs the browser queued, about four times a second.
    fn read_inbox(&mut self) {
        if !self.env.read_inbox || self.last_inbox.is_some_and(|t| t.elapsed() < Duration::from_millis(250)) {
            return;
        }
        self.last_inbox = Some(Instant::now());
        self.take_jobs(inbox::drain());
    }

    /// Add the downloads a browser handed over. Each new one bounces the Dock icon once.
    fn take_jobs(&mut self, jobs: Vec<inbox::Job>) {
        let (mut names, mut dups) = (Vec::new(), Vec::new());
        for j in jobs {
            match self.add_job(j) {
                Ok(n) => {
                    names.push(n);
                    (self.env.bounce)();
                }
                Err(n) if !n.is_empty() => dups.push(n),
                Err(_) => {}
            }
        }
        if names.is_empty()
            && let Some(first) = dups.first()
        {
            self.flash(format!("Already in the list: {first}"));
        }
        if let Some(first) = names.first() {
            self.flash(if names.len() == 1 { format!("Added from the browser: {first}") } else { format!("Added {} downloads from the browser", names.len()) });
            self.save_if_changed(true);
        }
    }

    /// Save at once when a download is added, changes state or learns its name,
    /// so a crash right after loses nothing.
    fn save_on_change(&mut self) {
        let sig: Vec<(u64, u8, String, bool)> = self
            .entries
            .iter()
            .map(|e| {
                let it = e.item.lock().unwrap();
                let d = match it.state {
                    State::Queued => 0,
                    State::Downloading => 1,
                    State::Paused => 2,
                    State::Done => 3,
                    State::Failed(_) => 4,
                };
                (it.id, d, it.filename.clone(), it.etag.is_some() || it.last_modified.is_some())
            })
            .collect();
        if sig != self.last_sig {
            self.last_sig = sig;
            self.save_if_changed(true);
        }
    }

    fn find(&self, id: u64) -> Option<Item> {
        self.entries.iter().find_map(|e| {
            let it = e.item.lock().unwrap();
            (it.id == id).then(|| it.clone())
        })
    }

    fn set_state(&self, id: u64, state: State) {
        if let Some(e) = self.entries.iter().find(|e| e.item.lock().unwrap().id == id) {
            let mut it = e.item.lock().unwrap();
            if matches!(state, State::Paused) {
                e.stop.store(true, Ordering::Relaxed);
                it.speed = 0.0;
            }
            // A manual resume or retry starts the automatic retries over, with no wait.
            it.retries = 0;
            it.retry_at = None;
            it.need_space = None;
            it.state = state;
        }
    }

    fn pause(&self, id: u64) {
        self.set_state(id, State::Paused);
    }

    fn resume(&self, id: u64) {
        self.set_state(id, State::Queued);
    }

    /// Stop the download and delete its partial file; the row goes away.
    fn cancel(&mut self, id: u64) {
        if let Some(pos) = self.entries.iter().position(|e| e.item.lock().unwrap().id == id) {
            let e = self.entries.remove(pos);
            e.stop.store(true, Ordering::Relaxed);
            let part = e.item.lock().unwrap().part_path();
            let alive = e.alive.clone();
            std::thread::spawn(move || {
                while alive.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(100));
                }
                let _ = std::fs::remove_file(part);
            });
        }
    }

    fn remove(&mut self, id: u64) {
        self.entries.retain(|e| {
            let it = e.item.lock().unwrap();
            !(it.id == id && matches!(it.state, State::Done | State::Failed(_)))
        });
    }

    fn final_path(it: &Item) -> PathBuf {
        it.dir.join(&it.filename)
    }

    /// Look at whether finished files are still there (every 2 seconds, not every frame).
    fn check_files(&mut self) {
        if self.last_file_check.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
            return;
        }
        self.last_file_check = Some(Instant::now());
        for e in &self.entries {
            let mut it = e.item.lock().unwrap();
            if it.state != State::Done {
                it.gone = Gone::No;
                continue;
            }
            it.gone = match (self.env.probe)(&Self::final_path(&it)) {
                Probe::Unchecked => Gone::No,
                Probe::Present(len, ino) => match it.file_id {
                    Some((l, i)) if l != len || i != ino => Gone::Replaced,
                    _ => Gone::No,
                },
                Probe::NoFile => Gone::File,
                Probe::NoFolder => Gone::Folder,
                Probe::Offline(d) => Gone::Offline(d),
            };
        }
    }

    /// Download a finished download again from the start (its file is gone).
    pub fn redownload(&mut self, id: u64) {
        if let Some(e) = self.entries.iter().find(|e| e.item.lock().unwrap().id == id) {
            let mut it = e.item.lock().unwrap();
            if !it.gone.is_missing() {
                return;
            }
            let _ = std::fs::remove_file(it.part_path());
            it.reverify = it.verified.is_some() && it.checksum.is_some();
            it.state = State::Queued;
            it.gone = Gone::No;
            it.again = true;
            it.renamed = false;
            it.downloaded = 0;
            it.total = None;
            it.segments.clear();
            it.etag = None;
            it.last_modified = None;
            it.finished_at = None;
            it.file_id = None;
            it.verified = None;
            it.retries = 0;
            it.retry_at = None;
            it.note = None;
        }
    }

    /// The menu item: one missing file downloads again at once, several ask first, none says so.
    pub fn redownload_missing(&mut self) {
        let ids: Vec<u64> = self
            .entries
            .iter()
            .filter_map(|e| {
                let it = e.item.lock().unwrap();
                (it.state == State::Done && it.gone.is_missing()).then_some(it.id)
            })
            .collect();
        match ids.len() {
            0 => self.flash("No files are missing."),
            1 => self.redownload(ids[0]),
            _ => self.bulk_redownload = true,
        }
    }

    /// A redownloaded file that was verified before is checked again against the stored checksum.
    fn reverify_finished(&mut self, items: &[Item]) {
        for it in items.iter().filter(|i| i.state == State::Done && i.reverify) {
            let Some((hex, algo)) = it.checksum.as_deref().and_then(crate::verify::parse) else { continue };
            let path = Self::final_path(it);
            if let Some(e) = self.entries.iter().find(|e| e.item.lock().unwrap().id == it.id) {
                e.item.lock().unwrap().reverify = false;
                let slot = e.item.clone();
                std::thread::spawn(move || {
                    let ok = crate::verify::hash_file(&path, algo).is_ok_and(|got| got == hex);
                    slot.lock().unwrap().verified = Some(if ok { format!("ok {}", algo.name()) } else { format!("bad {}", algo.name()) });
                });
            }
        }
    }

    /// How many finished files are missing, and their total size.
    pub fn missing_summary(&self) -> (usize, u64) {
        self.entries.iter().fold((0, 0), |(n, b), e| {
            let it = e.item.lock().unwrap();
            if it.state == State::Done && it.gone.is_missing() { (n + 1, b + it.total.unwrap_or(it.downloaded)) } else { (n, b) }
        })
    }

    fn flash(&mut self, text: impl Into<String>) {
        self.message = Some((text.into(), Instant::now()));
    }

    /// Start queued downloads while there are free slots.
    fn schedule(&mut self, ctx: &egui::Context) {
        self.limiter.set(self.settings.speed_limit_mbps as u64 * 1_000_000);
        if !self.env.run_workers {
            return;
        }
        let running = self
            .entries
            .iter()
            .filter(|e| e.alive.load(Ordering::Relaxed) && e.item.lock().unwrap().state == State::Downloading)
            .count();
        let mut free = self.settings.max_concurrent.saturating_sub(running);
        for e in self.entries.iter().rev() {
            if free == 0 {
                break;
            }
            if e.alive.load(Ordering::Relaxed) {
                continue;
            }
            let due = {
                let it = e.item.lock().unwrap();
                it.state == State::Queued && it.retry_at.is_none_or(|t| Instant::now() >= t)
            };
            if due {
                {
                    let mut it = e.item.lock().unwrap();
                    it.state = State::Downloading;
                    it.retry_at = None;
                    it.connections = self.settings.connections.clamp(1, 16);
                    it.limiter = Some(self.limiter.clone());
                }
                e.stop.store(false, Ordering::Relaxed);
                e.alive.store(true, Ordering::Relaxed);
                let (item, stop, alive, ctx) = (e.item.clone(), e.stop.clone(), e.alive.clone(), ctx.clone());
                std::thread::spawn(move || {
                    engine::run(item, stop);
                    alive.store(false, Ordering::Relaxed);
                    ctx.request_repaint();
                });
                free -= 1;
            }
        }
    }

    /// Ids of the rows the filter lets through, in list order.
    fn visible_ids(&self) -> Vec<u64> {
        self.entries
            .iter()
            .filter_map(|e| {
                let it = e.item.lock().unwrap();
                (self.filter.trim().is_empty() || view::matches_filter(&it, &self.filter)).then_some(it.id)
            })
            .collect()
    }

    fn pause_ids(&self, ids: &[u64]) {
        for id in ids {
            if self.find(*id).is_some_and(|it| matches!(it.state, State::Downloading | State::Queued)) {
                self.pause(*id);
            }
        }
    }

    fn resume_ids(&self, ids: &[u64]) {
        for id in ids {
            if self.find(*id).is_some_and(|it| matches!(it.state, State::Paused | State::Failed(_))) {
                self.resume(*id);
            }
        }
    }

    fn clear_finished(&mut self, ids: &[u64]) {
        self.entries.retain(|e| {
            let it = e.item.lock().unwrap();
            !(it.state == State::Done && ids.contains(&it.id))
        });
    }

    // ------------------------------------------------------------ drawing helpers

    fn cut_name(&mut self, ui: &egui::Ui, name: &str, max_w: f32) -> String {
        let key = (name.to_string(), max_w as u32);
        if let Some(s) = self.cut_cache.get(&key) {
            return s.clone();
        }
        let font = FontId::proportional(13.0);
        let p = ui.painter();
        let out = view::middle_cut(name, |s| p.layout_no_wrap(s.to_string(), font.clone(), Color32::WHITE).size().x <= max_w);
        if self.cut_cache.len() > 4000 {
            self.cut_cache.clear();
        }
        self.cut_cache.insert(key, out.clone());
        out
    }

    fn do_act(&mut self, act: Act, id: u64) {
        let Some(it) = self.find(id) else { return };
        match act {
            Act::Pause => self.pause(id),
            Act::Resume | Act::Retry => self.resume(id),
            Act::Remove => self.remove(id),
            Act::Redownload => self.redownload(id),
            Act::NewLink => self.new_link = Some(NewLink { id, text: String::new() }),
            Act::Cancel | Act::Delete => self.confirm = Some((id, act)),
            Act::Open | Act::ShowInFinder => {
                if let Gone::Offline(d) = &it.gone {
                    self.flash(format!("Connect \"{d}\" to open this file."));
                    return;
                }
                let p = Self::final_path(&it);
                let shown = if it.state == State::Done { p.clone() } else { it.part_path() };
                if !shown.exists() {
                    self.flash("File not found. It may have been moved or deleted.");
                } else if act == Act::Open {
                    if !(self.env.open)(&p) {
                        self.flash("Could not open the file.");
                    }
                } else if !(self.env.reveal)(&shown) {
                    self.flash("Could not open Finder.");
                }
            }
        }
    }

    // ------------------------------------------------------------ toolbar

    fn toolbar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.spacing_mut().interact_size.y = 28.0;
        let t = tok(dark_of(ui));
        let vis = self.visible_ids();
        let filtering = !self.filter.trim().is_empty();
        let items: Vec<Item> = vis.iter().filter_map(|i| self.find(*i)).collect();
        let can_pause = items.iter().any(|i| matches!(i.state, State::Downloading | State::Queued));
        let can_resume = items.iter().any(|i| matches!(i.state, State::Paused | State::Failed(_)));
        let can_clear = items.iter().any(|i| i.state == State::Done);
        let empty = self.entries.is_empty();
        let narrow = ui.available_width() < 860.0;
        let scope = if filtering { "Shown" } else { "All" };
        let (missing_n, _) = self.missing_summary();
        let redo_l = format!("Redownload Missing ({missing_n})");
        let (pause_l, resume_l, clear_l) = (format!("Pause {scope}"), format!("Resume {scope}"), "Clear Finished".to_string());
        let mut actions: Vec<&'static str> = Vec::new();
        ui.horizontal_centered(|ui| {
            ui.add_space(self.toolbar_inset);
            let r = icon_btn(ui, ctx, &t, vec2(32.0, 28.0), Icon::Plus, IconKind::Accent, "Add Downloads…");
            if r.on_hover_text("Add downloads (⌘N)").clicked() {
                self.open_add();
            }
            // Filter field
            let fw = if narrow || filtering { 160.0 } else { 200.0 };
            let filter_id = egui::Id::new("filter");
            ui.scope(|ui| {
                let focused = ctx.memory(|m| m.has_focus(filter_id));
                let v = ui.visuals_mut();
                v.extreme_bg_color = t.bg2;
                v.widgets.inactive.bg_stroke = Stroke::new(1.0, if filtering || focused { t.accent } else { t.bline });
                let r = ui.add_enabled(
                    !empty,
                    egui::TextEdit::singleline(&mut self.filter)
                        .id(filter_id)
                        .hint_text("Filter")
                        .desired_width(fw)
                        .align(egui::Align2::LEFT_CENTER)
                        .margin(egui::Margin { left: 28, right: 26, top: 4, bottom: 4 }),
                );
                // A drawn magnifier, and a soft ring while the field has focus.
                {
                    let ink = if focused || filtering { t.text } else { t.weak };
                    let c0 = Pos2::new(r.rect.left() + 16.0, r.rect.center().y - 1.0);
                    ui.painter().circle_stroke(c0, 4.5, Stroke::new(1.5, ink));
                    ui.painter().line_segment([c0 + vec2(3.3, 3.3), c0 + vec2(7.0, 7.0)], Stroke::new(1.5, ink));
                    if r.has_focus() {
                        ui.painter().rect_stroke(r.rect.expand(2.0), 9.0, Stroke::new(2.0, t.accent.gamma_multiply(0.4)), egui::StrokeKind::Outside);
                    }
                }
                name_node(ctx, &r, egui::accesskit::Role::SearchInput, "Filter");
                if filtering {
                    let cr = Rect::from_center_size(Pos2::new(r.rect.right() - 14.0, r.rect.center().y), vec2(20.0, 20.0));
                    let b = ui.put(cr, egui::Button::new("").frame(false));
                    let (c, ink) = (cr.center(), Stroke::new(1.5, t.weak));
                    ui.painter().line_segment([c + vec2(-3.0, -3.0), c + vec2(3.0, 3.0)], ink);
                    ui.painter().line_segment([c + vec2(-3.0, 3.0), c + vec2(3.0, -3.0)], ink);
                    name_node(ctx, &b, egui::accesskit::Role::Button, "Clear filter");
                    if b.clicked() {
                        self.filter.clear();
                    }
                }
            });
            if self.focus_filter {
                self.focus_filter = false;
                ctx.memory_mut(|m| m.request_focus(filter_id));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(PAD);
                let g = settings_button(ui, ctx, &t, self.settings_open);
                if g.on_hover_text("Settings (⌘,)").clicked() {
                    self.settings_open = true;
                }
                ui.add_space(4.0);
                // Right to left: Clear stays a word (as in Safari's Downloads), then Resume and Pause as icons.
                let clear = ui.add_enabled(can_clear && !empty, egui::Button::new("Clear").min_size(vec2(BTN_W, 24.0)));
                name_node(ctx, &clear, egui::accesskit::Role::Button, &clear_l);
                if clear.on_hover_text("Remove finished downloads from the list. Files stay on disk.").clicked() {
                    actions.push("clear");
                }
                let mut globals = vec![
                    (&resume_l, "resume", can_resume, Icon::ResumeAll, "Resume paused and failed downloads (⇧⌘U)"),
                    (&pause_l, "pause", can_pause, Icon::PauseAll, "Pause active downloads (⇧⌘P)"),
                ];
                if missing_n >= 2 {
                    globals.push((&redo_l, "redownload", true, Icon::Redownload, "Download every missing file again from its original link"));
                }
                for (label, tag, on, icon, tip) in globals {
                    let r = ui.add_enabled_ui(on && !empty, |ui| icon_btn(ui, ctx, &t, vec2(32.0, 28.0), icon, IconKind::Bordered, label)).inner;
                    if r.on_hover_text(tip).clicked() {
                        actions.push(tag);
                    }
                }
            });
        });
        for a in actions {
            match a {
                "pause" => self.pause_ids(&vis),
                "resume" => self.resume_ids(&vis),
                "redownload" => self.bulk_redownload = true,
                _ => self.clear_finished(&vis),
            }
        }
    }

    // ------------------------------------------------------------ list

    fn list(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = tok(dark_of(ui));
        if self.entries.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space((ui.available_height() / 3.0).max(20.0));
                ui.label(RichText::new("No downloads yet").size(20.0).color(t.text));
                ui.add_space(6.0);
                ui.label(RichText::new("Copy a link, then press ⌘N.").color(t.weak));
                ui.add_space(14.0);
                let b = ui.add_sized([180.0, 36.0], egui::Button::new(RichText::new("+ Add Downloads…").color(t.onaccent)).fill(t.accent).stroke(Stroke::NONE));
                name_node(ctx, &b, egui::accesskit::Role::Button, "Add Downloads…");
                if b.clicked() {
                    self.open_add();
                }
            });
            return;
        }
        let vis = self.visible_ids();
        if vis.is_empty() {
            let q = self.filter.trim().to_string();
            ui.vertical_centered(|ui| {
                ui.add_space((ui.available_height() / 3.0).max(20.0));
                ui.label(RichText::new(format!("No downloads match “{q}”.")).size(16.0).color(t.text));
                ui.add_space(12.0);
                let b = ui.add(egui::Button::new("Clear Filter").min_size(vec2(BTN_W, 24.0)));
                if b.clicked() {
                    self.filter.clear();
                }
            });
            return;
        }
        let w = ui.available_width();
        let g = Grid::new(w);
        let mut act: Option<(Act, u64)> = None;
        let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
        if let Some(i) = self.scroll_to.take() {
            let top = i as f32 * ROW_H;
            if top < self.scroll_y {
                area = area.vertical_scroll_offset(top);
            } else if top + ROW_H > self.scroll_y + self.view_h {
                area = area.vertical_scroll_offset(top + ROW_H - self.view_h);
            }
        }
        let out = area.show_rows(ui, ROW_H, vis.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for i in range {
                let Some(it) = self.find(vis[i]) else { continue };
                self.row(ui, ctx, &t, &g, &it, &mut act);
            }
        });
        self.scroll_y = out.state.offset().y;
        self.view_h = out.inner_rect.height();
        if let Some((a, id)) = act {
            self.selected = Some(id);
            self.do_act(a, id);
        }
    }

    fn row(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, t: &Tok, g: &Grid, it: &Item, act: &mut Option<(Act, u64)>) {
        let (rect, resp) = ui.allocate_exact_size(vec2(g.w, ROW_H), Sense::hover());
        let x0 = rect.left();
        let y0 = rect.top();
        let sel = self.selected == Some(it.id);
        let menu_open = self.menu.is_some_and(|(id, _)| id == it.id);
        let v = view::describe(it, Instant::now(), g.fold);
        let p = ui.painter().clone();

        // Background. The row is not clickable as a whole (a click area over it would swallow
        // the buttons' clicks); the pointer is read below instead.
        let row_rect = Rect::from_min_size(rect.min, vec2(g.w, ROW_H - 1.0));
        let hovered = ui.rect_contains_pointer(rect);
        if sel {
            p.rect_filled(row_rect, 0.0, t.sel);
            p.rect_filled(Rect::from_min_size(rect.min, vec2(3.0, ROW_H - 1.0)), 0.0, t.accent);
        } else if hovered {
            p.rect_filled(row_rect, 0.0, t.hover);
        }
        if menu_open {
            p.rect_stroke(row_rect.shrink(1.0), 0.0, Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
        }
        p.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, t.hair));

        // Status column: dot and word.
        let state_col = match v.dot {
            Dot::Accent | Dot::AccentRing => t.accent,
            Dot::WeakRing => t.weak,
            Dot::Paused => t.paused,
            Dot::Done => t.done,
            Dot::Fail => t.fail,
        };
        let cy = y0 + (ROW_H - 1.0) / 2.0;
        let dot_c = Pos2::new(x0 + PAD + 4.0, cy);
        if matches!(v.dot, Dot::AccentRing | Dot::WeakRing) {
            p.circle_stroke(dot_c, 3.0, Stroke::new(2.0, state_col));
        } else {
            p.circle_filled(dot_c, 4.0, state_col);
        }
        // The status is the dot alone; its word is the hover tip (and part of the row's accessible summary).
        ui.interact(Rect::from_center_size(dot_c, vec2(22.0, 22.0)), egui::Id::new(("dot", it.id)), Sense::hover()).on_hover_text(v.status);

        // Name column: name line, bar, detail line, as one block centred in the row.
        let has_bar = v.bar.is_some() || v.unknown_size || matches!(v.dot, Dot::WeakRing);
        let block_h = if it.state == State::Done { 20.0 + 4.0 + 17.0 } else { 20.0 + 7.0 + 4.0 + 6.0 + 17.0 };
        let top = y0 + ((ROW_H - 1.0) - block_h) / 2.0;
        let nx = x0 + g.name_x;
        let mut chips: Vec<(String, &str)> = Vec::new();
        if let Some(tg) = view::risk_tag(&it.filename) {
            chips.push((tg.to_string(), "Installs or runs software. Check where it came from before opening."));
        }
        if it.state == State::Downloading && !it.segments.is_empty() && it.connections > 1 {
            chips.push((format!("{}x", it.connections), "This download uses several connections at once."));
        }
        let tag_w: f32 = chips.iter().map(|(c, _)| p.layout_no_wrap(c.clone(), FontId::proportional(10.5), t.weak).size().x + 16.0 + 8.0).sum();
        let name = self.cut_name(ui, &it.filename, g.name_w - tag_w);
        let name_galley = p.layout_no_wrap(name.clone(), FontId::proportional(13.0), t.text);
        let name_end = nx + name_galley.size().x;
        p.galley(Pos2::new(nx, top + 10.0 - name_galley.size().y / 2.0), name_galley, t.text);
        let mut cx = name_end + 8.0;
        for (i, (label, tip)) in chips.iter().enumerate() {
            let g2 = p.layout_no_wrap(label.clone(), FontId::proportional(10.5), t.weak);
            let cr = Rect::from_min_size(Pos2::new(cx, top + 10.0 - 9.0), vec2(g2.size().x + 16.0, 18.0));
            p.rect_filled(cr, 9.0, t.bg3);
            p.galley(Pos2::new(cr.left() + 8.0, cr.center().y - g2.size().y / 2.0 - 0.5), g2, t.weak);
            ui.interact(cr, egui::Id::new(("chip", it.id, i)), Sense::hover()).on_hover_text(*tip);
            cx = cr.right() + 8.0;
        }
        let mut dy = top + 20.0;
        if it.state == State::Done {
            dy += 4.0;
        } else {
            dy += 7.0;
            if has_bar {
                let track = Rect::from_min_size(Pos2::new(nx, dy), vec2(g.name_w, 4.0));
                p.rect_filled(track, 2.0, t.track);
                if let Some(f) = v.bar {
                    let fill = if it.state == State::Paused { t.paused } else { t.accent };
                    if f > 0.0 {
                        p.rect_filled(Rect::from_min_size(track.min, vec2((g.name_w * f).max(4.0), 4.0)), 2.0, fill);
                    }
                } else if v.unknown_size {
                    let mut sx = track.left() - 4.0;
                    while sx < track.right() {
                        let a = Pos2::new(sx.max(track.left()), track.bottom());
                        let b = Pos2::new((sx + 4.0).min(track.right()), track.top());
                        p.line_segment([a, b], Stroke::new(1.5, t.stripe));
                        sx += 8.0;
                    }
                }
            }
            dy += 4.0 + 6.0;
        }
        let dfont = FontId::proportional(11.0);
        let dcol = match (&it.state, v.problem) {
            (State::Failed(_), _) => t.fail,
            _ if v.warn => t.paused,
            _ => t.weak,
        };
        let detail = {
            let font = dfont.clone();
            view::cut_end(&v.detail, |s| p.layout_no_wrap(s.to_string(), font.clone(), Color32::WHITE).size().x <= g.name_w)
        };
        p.text(Pos2::new(nx, dy + 8.5), Align2::LEFT_CENTER, &detail, dfont, dcol);

        // Size column (wide layout): two right aligned lines.
        if !g.fold && (!v.size1.is_empty()) {
            let mono = FontId::monospace(12.5);
            let r = x0 + g.size_r;
            if v.size2.is_empty() {
                p.text(Pos2::new(r, cy), Align2::RIGHT_CENTER, &v.size1, mono, t.text);
            } else {
                p.text(Pos2::new(r, cy - 9.0), Align2::RIGHT_CENTER, &v.size1, mono.clone(), t.text);
                p.text(Pos2::new(r, cy + 9.0), Align2::RIGHT_CENTER, &v.size2, mono, t.weak);
            }
        }

        // Buttons, always visible: three 28 point icon slots at fixed x positions, the same on every row.
        let by = y0 + (ROW_H - 1.0 - 28.0) / 2.0;
        let file = it.filename.as_str();
        let slot = |x: f32| Rect::from_min_size(Pos2::new(x0 + x, by), vec2(28.0, 28.0));
        let (pr, sr, mr) = (slot(g.prim_x), slot(g.sec_x), slot(g.more_x));
        let press = |ui: &mut egui::Ui, n: u8, r: Rect, icon: Icon, kind: IconKind, danger: bool, name: String, tip: &str, on: bool| -> bool {
            let resp = ui.interact(r, egui::Id::new(("rowbtn", it.id, n)), Sense::click());
            paint_icon_btn(ui, t, &resp, r, icon, kind, danger, on, sel);
            name_node(ctx, &resp, egui::accesskit::Role::Button, &name);
            resp.on_hover_text(tip).clicked()
        };
        if press(ui, 0, pr, act_icon(v.primary), IconKind::Bordered, false, v.primary.accessible(file), v.primary.tip(), false) {
            *act = Some((v.primary, it.id));
        }
        if let Some(sec) = v.secondary
            && press(ui, 1, sr, act_icon(sec), IconKind::Quiet, matches!(sec, Act::Cancel | Act::Delete), sec.accessible(file), sec.tip(), false)
        {
            *act = Some((sec, it.id));
        }
        let more_clicked = press(ui, 2, mr, Icon::More, IconKind::Quiet, false, format!("More actions for {file}"), "More actions", menu_open);
        if more_clicked {
            self.selected = Some(it.id);
            self.menu = Some((it.id, Pos2::new(mr.right() - 250.0, mr.bottom() + 4.0)));
            self.menu_frame = ctx.cumulative_pass_nr();
        }

        // The row's one summary label (what a screen reader reads, and what tests look for).
        let label = view::summary(it, &v);
        ctx.accesskit_node_builder(resp.id, |n| {
            n.set_role(egui::accesskit::Role::ListItem);
            n.set_label(label.clone());
        });

        // Pointer: select on a click anywhere on the row that is not a button; secondary click opens the menu.
        if hovered && act.is_none() && !more_clicked {
            let (primary, secondary, double, pos) = ctx.input(|i| {
                (i.pointer.primary_clicked(), i.pointer.secondary_clicked(), i.pointer.button_double_clicked(egui::PointerButton::Primary), i.pointer.interact_pos())
            });
            let on_button = pos.is_some_and(|p| [pr, sr, mr].iter().any(|b| b.contains(p)));
            if (primary || secondary) && !on_button && self.menu.is_none() {
                self.selected = Some(it.id);
            }
            if secondary && !on_button && let Some(p) = pos {
                self.menu = Some((it.id, p));
                self.menu_frame = ctx.cumulative_pass_nr();
            }
            if double && !on_button && it.state == State::Done {
                *act = Some((Act::Open, it.id));
            }
        }
    }

    /// The menu of one row (from "…" or a right click). Items that do not apply are left out.
    fn row_menu(&mut self, ctx: &egui::Context) {
        let Some((id, pos)) = self.menu else { return };
        let Some(it) = self.find(id) else {
            self.menu = None;
            return;
        };
        let t = tok(ctx.global_style().visuals.dark_mode);
        let v = view::describe(&it, Instant::now(), false);
        let mut pick: Option<Pick> = None;
        let area = egui::Area::new(egui::Id::new("row_menu")).order(egui::Order::Foreground).fixed_pos(pos).constrain(true).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).fill(t.bg2).stroke(Stroke::new(1.0, t.line)).corner_radius(10.0).inner_margin(6.0).show(ui, |ui| {
                ui.set_width(238.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                // Items are flat until hovered, then fill with the selection colour (a frame-less button never would).
                {
                    let w = &mut ui.visuals_mut().widgets;
                    w.inactive.weak_bg_fill = Color32::TRANSPARENT;
                    w.inactive.bg_stroke = Stroke::NONE;
                    for st in [&mut w.hovered, &mut w.active] {
                        st.weak_bg_fill = t.accent_soft;
                        st.bg_stroke = Stroke::NONE;
                        st.corner_radius = 6.0.into();
                    }
                    w.inactive.corner_radius = 6.0.into();
                }
                ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                    let mut item = |ui: &mut egui::Ui, label: &str, short: &str, p: Pick, danger: bool| {
                        let mut text = RichText::new(label);
                        if danger {
                            text = text.color(t.fail);
                        }
                        let mut b = egui::Button::new(text).min_size(vec2(0.0, 24.0));
                        if !short.is_empty() {
                            b = b.shortcut_text(RichText::new(short).color(t.weak));
                        }
                        if ui.add(b).clicked() {
                            pick = Some(p);
                        }
                    };
                    let prim_short = match v.primary {
                        Act::Pause | Act::Resume => "Space",
                        Act::Open => "⌘O",
                        _ => "",
                    };
                    item(ui, v.primary.label(), prim_short, Pick::Act(v.primary), false);
                    if it.gone == Gone::No && (v.primary != Act::ShowInFinder && v.secondary != Some(Act::ShowInFinder) || it.state != State::Done) {
                        item(ui, "Show in Finder", "⇧⌘R", Pick::Act(Act::ShowInFinder), false);
                    } else if v.primary != Act::ShowInFinder && it.gone == Gone::No {
                        item(ui, "Show in Finder", "⇧⌘R", Pick::Act(Act::ShowInFinder), false);
                    }
                    item(ui, "Copy Link", "", Pick::CopyLink, false);
                    item(ui, "Copy File Path", "", Pick::CopyPath, false);
                    if matches!(&it.state, State::Failed(e) if view::link_expired(e)) || (it.gone.is_missing() && it.handoff) {
                        item(ui, "New Link…", "", Pick::NewLink, false);
                    }
                    if it.state == State::Done && it.gone == Gone::No {
                        item(ui, "Verify Checksum…", "", Pick::Verify, false);
                    }
                    ui.separator();
                    if matches!(it.state, State::Done | State::Failed(_)) {
                        item(ui, "Remove from List", "⌫", Pick::Remove, false);
                    }
                    match v.secondary {
                        Some(Act::Cancel) => item(ui, "Cancel…", "", Pick::Act(Act::Cancel), true),
                        Some(Act::Delete) => item(ui, "Delete…", "", Pick::Act(Act::Delete), true),
                        None if matches!(it.state, State::Paused | State::Queued | State::Downloading) => item(ui, "Cancel…", "", Pick::Act(Act::Cancel), true),
                        _ => {}
                    }
                });
            });
        });
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let outside = ctx.cumulative_pass_nr() != self.menu_frame
            && ctx.input(|i| i.pointer.any_pressed())
            && !ctx.input(|i| i.pointer.interact_pos()).is_some_and(|p| area.response.rect.contains(p));
        if let Some(p) = pick {
            self.menu = None;
            match p {
                Pick::Act(a) => self.do_act(a, id),
                Pick::CopyLink => ctx.copy_text(it.url.clone()),
                Pick::CopyPath => ctx.copy_text(Self::final_path(&it).display().to_string()),
                Pick::Remove => self.remove(id),
                Pick::NewLink => self.new_link = Some(NewLink { id, text: String::new() }),
                Pick::Verify => self.verify = Some(Verify { id, text: it.checksum.clone().unwrap_or_default(), result: Arc::new(Mutex::new(None)), running: false }),
            }
        } else if esc || outside {
            self.menu = None;
        }
    }

    // ------------------------------------------------------------ dialogs

    fn add_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.add.take() else { return };
        let t = tok(ctx.global_style().visuals.dark_mode);
        let parsed = parse_urls(&d.text);
        let invalid = !d.text.trim().is_empty() && parsed.is_none();
        let n = parsed.as_ref().map_or(0, |v| v.len());
        let mut close = false;
        let mut confirm = false;
        let mut to_settings = false;
        let modal = egui::Modal::new(egui::Id::new("add")).frame(dialog_frame(ctx)).show(ctx, |ui| {
            ui.set_width(560.0);
            ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
            dialog_node(ctx, ui, "Add Downloads");
            ui.label(RichText::new("Add Downloads").size(15.0).color(t.text));
            ui.add_space(4.0);
            let font = FontId::proportional(13.0);
            let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, _wrap: f32| {
                ui.fonts_mut(|f| f.layout_job(egui::text::LayoutJob::simple(text.as_str().to_string(), font.clone(), t.text, f32::INFINITY)))
            };
            let id = egui::Id::new("add_links");
            let out = egui::ScrollArea::both().max_height(ADD_BOX_H).min_scrolled_height(ADD_BOX_H).auto_shrink([false, false]).show(ui, |ui| {
                egui::TextEdit::multiline(&mut d.text)
                    .id(id)
                    .layouter(&mut layouter)
                    .desired_rows(8)
                    .margin(egui::Margin::symmetric(TEXT_PAD_X, 10))
                    .desired_width(f32::INFINITY)
                    .hint_text("Paste or type links, one per line.")
                    .show(ui)
            });
            name_node(ctx, &out.inner.response, egui::accesskit::Role::MultilineTextInput, "Links");
            if !d.focus_done {
                d.focus_done = true;
                ctx.memory_mut(|m| m.request_focus(id));
                let mut st = out.inner.state.clone();
                let end = d.text.chars().count();
                st.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(end))));
                st.store(ctx, id);
            }
            ui.add_space(2.0);
            if invalid {
                let bad = view::first_bad_word(&d.text).unwrap_or_default();
                ui.label(RichText::new(format!("⚠ “{bad}” is not a link. Use only http or https links.")).size(11.0).color(t.fail));
            } else if !d.notice.is_empty() {
                ui.label(RichText::new(&d.notice).size(11.0).color(t.weak));
            } else if !d.clip_status.is_empty() && d.text.trim().is_empty() == !d.clip_ok {
                let col = if d.clip_ok { t.done } else { t.weak };
                let glyph = if d.clip_ok { "✓ " } else { "" };
                ui.label(RichText::new(format!("{glyph}{}", d.clip_status)).size(11.0).color(col));
            } else if n > 0 {
                ui.label(RichText::new(if n == 1 { "1 link ready".to_string() } else { format!("{n} links ready") }).size(11.0).color(t.weak));
            } else {
                ui.label(RichText::new(" ").size(11.0)); // keep the line, so the footer never jumps while typing
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(RichText::new("Saving to:").size(11.0).color(t.weak));
                let dir = home_short(&self.settings.download_dir);
                let shown = view::cut_end(&dir, |s| s.chars().count() <= 34);
                let l = ui.link(RichText::new(&shown).size(11.0));
                name_node(ctx, &l, egui::accesskit::Role::Link, &format!("Saving to {dir}, change in Settings"));
                if l.clicked() {
                    to_settings = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = match n {
                        0 => "Add Downloads".to_string(),
                        1 => "Add 1 download".to_string(),
                        n => format!("Add {n} downloads"),
                    };
                    let b = egui::Button::new(RichText::new(&label).color(if n > 0 { t.onaccent } else { t.weak })).min_size(vec2(BTN_W, 24.0)).fill(if n > 0 { t.accent } else { t.bg3 }).stroke(Stroke::NONE);
                    let r = ui.add_enabled(n > 0, b);
                    name_node(ctx, &r, egui::accesskit::Role::Button, &label);
                    if r.clicked() {
                        confirm = true;
                    }
                    if ui.add(egui::Button::new("Cancel").min_size(vec2(BTN_W, 24.0))).clicked() {
                        close = true;
                    }
                });
            });
        });
        if modal.should_close() && !modal.backdrop_response.clicked() {
            close = true;
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter)) && n > 0 {
            confirm = true;
        }
        if to_settings {
            self.settings_open = true;
        }
        if confirm {
            let links: Vec<String> = parsed.unwrap_or_default().iter().map(|u| u.to_string()).collect();
            let (added, skipped) = self.add_links(&links);
            if added == 0 && skipped > 0 {
                d.notice = "All these links are already in your list.".into();
            } else {
                if skipped == 1 {
                    self.flash("1 link was already in your list and was skipped");
                } else if skipped > 1 {
                    self.flash(format!("{skipped} links were already in your list and were skipped"));
                }
                return;
            }
        } else if close {
            return;
        }
        self.add = Some(d);
    }

    /// Settings: a grouped form in a dialog over the window. (A separate OS window was tried: egui
    /// does not expose a second window to screen readers, so every control would be invisible to
    /// VoiceOver. The dialog keeps them named.) Changes apply at once; Done or Esc closes it.
    fn settings_dialog(&mut self, ctx: &egui::Context) {
        let t = tok(ctx.global_style().visuals.dark_mode);
        let mut done = false;
        let mut changed = false;
        let modal = egui::Modal::new(egui::Id::new("settings")).frame(dialog_frame(ctx).fill(t.bg2)).show(ctx, |ui| {
            ui.set_width(500.0);
            dialog_node(ctx, ui, "Settings");
            ui.label(RichText::new("Settings").size(15.0).color(t.text));
            egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 170.0).max(140.0)).auto_shrink([false, true]).show(ui, |ui| {
                changed |= self.settings_form(ctx, ui, &t);
            });
            ui.add_space(16.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(egui::Button::new(RichText::new("Done").color(t.onaccent)).min_size(vec2(BTN_W, 24.0)).fill(t.accent).stroke(Stroke::NONE)).clicked() {
                    done = true;
                }
            });
        });
        if changed {
            self.apply_theme(ctx);
        }
        if done || modal.should_close() {
            self.settings_open = false;
        }
    }

    /// The grouped form. Returns true when the theme changed.
    fn settings_form(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, t: &Tok) -> bool {
        let mut theme_changed = false;
        ui.spacing_mut().item_spacing = vec2(10.0, 0.0);
        let dark = ctx.global_style().visuals.dark_mode;
        let box_fill = if dark { c(0x2A2A2E) } else { t.bg };

        let caption = |ui: &mut egui::Ui, text: &str| {
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.add_space(13.0);
                ui.label(RichText::new(text).size(11.0).color(t.weak));
            });
            ui.add_space(6.0);
        };
        // One rounded box of rows, 36 pt or taller, a hairline between them.
        let group = |ui: &mut egui::Ui, rows: Vec<Box<dyn FnOnce(&mut egui::Ui) + '_>>| {
            egui::Frame::new().fill(box_fill).stroke(Stroke::new(1.0, t.line)).corner_radius(10.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let n = rows.len();
                for (i, row) in rows.into_iter().enumerate() {
                    ui.allocate_ui_with_layout(vec2(ui.available_width(), 36.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_min_height(36.0);
                        ui.add_space(12.0);
                        row(ui);
                    });
                    if i + 1 < n {
                        let y = ui.cursor().top();
                        let r = ui.max_rect();
                        ui.painter().hline((r.left() + 12.0)..=r.right(), y, Stroke::new(1.0, t.hair));
                    }
                }
            });
        };
        // Label on the left, the control on the right.
        fn split(ui: &mut egui::Ui, label: &str, right: impl FnOnce(&mut egui::Ui)) {
            ui.label(label);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(12.0);
                right(ui);
            });
        }

        let s = &mut self.settings;
        let pick = &self.env.pick_folder;
        caption(ui, "DOWNLOADS");
        group(ui, vec![
            Box::new(|ui| {
                split(ui, "Download folder", |ui| {
                    if ui.add(egui::Button::new("Choose…").min_size(vec2(BTN_W, 24.0))).clicked()
                        && let Some(p) = pick(&s.download_dir)
                    {
                        s.download_dir = p;
                    }
                    ui.label(RichText::new({ let full = home_short(&s.download_dir); let n = full.chars().count(); if n > 30 { format!("…{}", full.chars().skip(n - 29).collect::<String>()) } else { full } }).color(t.weak));
                });
            }),
        ]);
        ui.add_space(8.0);
        let (conc, conns) = (&mut s.max_concurrent, &mut s.connections);
        group(ui, vec![
            Box::new(|ui| split(ui, "Downloads at once", |ui| stepper(ctx, ui, t, "Downloads at once", conc, 1, 8))),
            Box::new(|ui| {
                split(ui, "Connections per download", |ui| {
                    let mut v = *conns as usize;
                    stepper(ctx, ui, t, "Connections per download", &mut v, 1, 16);
                    *conns = v as u8;
                })
            }),
        ]);
        caption(ui, "SPEED");
        let limit = &mut s.speed_limit_mbps;
        group(ui, vec![Box::new(|ui| {
            split(ui, "Speed limit (all downloads)", |ui| {
                // The segmented control is added first so it stays pinned right when the number appears.
                let mut on = *limit > 0;
                if segmented(ctx, ui, t, &mut on, &[(false, "Off"), (true, "Limit")], "Speed limit") {
                    *limit = if on { 5 } else { 0 };
                }
                if *limit > 0 {
                    let r = ui.add(egui::DragValue::new(limit).range(1..=1000).suffix(" MB/s"));
                    name_node(ctx, &r, egui::accesskit::Role::SpinButton, "Speed limit in megabytes per second");
                }
            });
        })]);
        caption(ui, "BEHAVIOUR");
        let (a, b, cc, d) = (&mut s.read_clipboard_on_add, &mut s.resume_on_start, &mut s.notify_on_finish, &mut s.keep_awake);
        group(ui, vec![
            Box::new(|ui| { ui.checkbox(a, "Fill in links from the clipboard when adding"); }),
            Box::new(|ui| { ui.checkbox(b, "Resume unfinished downloads at start"); }),
            Box::new(|ui| { ui.checkbox(cc, "Notify me when a download finishes"); }),
            Box::new(|ui| { ui.checkbox(d, "Keep the Mac awake while downloading"); }),
        ]);
        caption(ui, "APPEARANCE");
        let theme = &mut s.theme;
        group(ui, vec![Box::new(|ui| {
            split(ui, "Theme", |ui| {
                if segmented(ctx, ui, t, theme, &[(Theme::System, "System"), (Theme::Light, "Light"), (Theme::Dark, "Dark")], "Theme") {
                    theme_changed = true;
                }
            });
        })]);
        theme_changed
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some((id, act)) = self.confirm else { return };
        let Some(it) = self.find(id) else {
            self.confirm = None;
            return;
        };
        let t = tok(ctx.global_style().visuals.dark_mode);
        let mut result: Option<bool> = None;
        let cancel = act == Act::Cancel;
        let heading = if cancel { "Cancel this download?" } else { "Delete this download?" };
        let modal = egui::Modal::new(egui::Id::new("confirm")).frame(dialog_frame(ctx)).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
            dialog_node(ctx, ui, heading);
            ui.label(RichText::new(heading).size(15.0).color(t.text));
            ui.add_space(4.0);
            ui.label(if cancel { "The partly downloaded file will be deleted." } else { "The partial file will be deleted and the row removed." });
            let prog = match it.total {
                Some(tot) => format!("{}, {} of {}", it.filename, view::fmt_bytes(it.downloaded as f64), view::fmt_bytes(tot as f64)),
                None => format!("{}, {}", it.filename, view::fmt_bytes(it.downloaded as f64)),
            };
            ui.label(RichText::new(prog).size(11.0).color(t.weak));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let keep = if cancel && !matches!(it.state, State::Paused) { "Keep Downloading" } else { "Keep" };
                    if ui.add(egui::Button::new(RichText::new(keep).color(t.onaccent)).min_size(vec2(BTN_W, 24.0)).fill(t.accent).stroke(Stroke::NONE)).clicked() {
                        result = Some(false);
                    }
                    let del = egui::Button::new(RichText::new("Delete Partial File").color(t.fail_ink)).min_size(vec2(BTN_W, 24.0)).fill(t.fail_soft).stroke(Stroke::new(1.0, t.fail));
                    if ui.add(del).clicked() {
                        result = Some(true);
                    }
                });
            });
        });
        if modal.should_close() || ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
            result = Some(false); // Return takes the safe default, never the delete
        }
        match result {
            Some(true) => {
                self.cancel(id);
                self.confirm = None;
            }
            Some(false) => self.confirm = None,
            None => {}
        }
    }

    fn bulk_dialog(&mut self, ctx: &egui::Context) {
        if !self.bulk_redownload {
            return;
        }
        let (n, bytes) = self.missing_summary();
        if n < 2 {
            self.bulk_redownload = false;
            return;
        }
        let t = tok(ctx.global_style().visuals.dark_mode);
        let heading = format!("Redownload {n} missing files?");
        let (mut go, mut cancel) = (false, false);
        let modal = egui::Modal::new(egui::Id::new("bulk_redownload")).frame(dialog_frame(ctx)).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
            dialog_node(ctx, ui, &heading);
            ui.label(RichText::new(&heading).size(15.0).color(t.text));
            ui.add_space(4.0);
            ui.label(format!("They download again from their original links ({} total).", view::fmt_bytes(bytes as f64)));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new(format!("Redownload {n}")).color(t.onaccent)).min_size(vec2(BTN_W, 24.0)).fill(t.accent).stroke(Stroke::NONE)).clicked() {
                        go = true;
                    }
                    if ui.add(egui::Button::new("Cancel").min_size(vec2(BTN_W, 24.0))).clicked() {
                        cancel = true;
                    }
                });
            });
        });
        if go || ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
            let ids: Vec<u64> = self.entries.iter().filter_map(|e| {
                let it = e.item.lock().unwrap();
                (it.state == State::Done && it.gone.is_missing()).then_some(it.id)
            }).collect();
            for id in ids {
                self.redownload(id);
            }
            self.bulk_redownload = false;
        } else if cancel || modal.should_close() {
            self.bulk_redownload = false;
        }
    }

    fn small_dialog_open(&self) -> bool {
        self.new_link.is_some() || self.verify.is_some() || self.bulk_redownload
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, KeyboardShortcut as K, Modifiers as M};
        let pressed = |m: M, k: Key| ctx.input_mut(|i| i.consume_shortcut(&K::new(m, k)));
        if self.add.is_some() || self.settings_open || self.confirm.is_some() || self.small_dialog_open() {
            return;
        }
        if pressed(M::COMMAND, Key::N) {
            self.open_add();
        }
        if pressed(M::COMMAND, Key::Comma) {
            self.settings_open = true;
        }
        if pressed(M::COMMAND, Key::F) {
            self.focus_filter = true;
        }
        let vis = self.visible_ids();
        if pressed(M::COMMAND | M::SHIFT, Key::P) {
            self.pause_ids(&vis);
        }
        if pressed(M::COMMAND | M::SHIFT, Key::U) {
            self.resume_ids(&vis);
        }
        let filter_focused = ctx.memory(|m| m.has_focus(egui::Id::new("filter")));
        if filter_focused && ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.filter.clear();
            ctx.memory_mut(|m| m.surrender_focus(egui::Id::new("filter")));
        }
        let wants_text = ctx.egui_wants_keyboard_input();
        if let (Some(id), false) = (self.selected, wants_text) {
            let state = self.find(id).map(|i| i.state);
            if pressed(M::NONE, Key::Space) {
                match state {
                    Some(State::Downloading | State::Queued) => self.pause(id),
                    Some(State::Paused | State::Failed(_)) => self.resume(id),
                    _ => {}
                }
            }
            if pressed(M::COMMAND, Key::O) {
                self.do_act(Act::Open, id);
            }
            if pressed(M::COMMAND | M::SHIFT, Key::R) {
                self.do_act(Act::ShowInFinder, id);
            }
            if pressed(M::NONE, Key::Delete) || pressed(M::NONE, Key::Backspace) {
                self.remove(id);
            }
        }
        if !wants_text && !vis.is_empty() {
            let cur = self.selected.and_then(|s| vis.iter().position(|i| *i == s));
            if pressed(M::NONE, Key::ArrowDown) {
                let n = cur.map_or(0, |c| (c + 1).min(vis.len() - 1));
                self.selected = Some(vis[n]);
                self.scroll_to = Some(n);
            }
            if pressed(M::NONE, Key::ArrowUp) {
                let n = cur.map_or(0, |c| c.saturating_sub(1));
                self.selected = Some(vis[n]);
                self.scroll_to = Some(n);
            }
        }
    }

    // ------------------------------------------------------------ new link and checksum

    /// Continue a download from a fresh link (the old one expired). The part file stays; the
    /// engine checks the validators and size, and starts over if the file is not the same.
    pub fn replace_url(&mut self, id: u64, url: &str) -> bool {
        let Ok(u) = url::Url::parse(url) else { return false };
        if !matches!(u.scheme(), "http" | "https") {
            return false;
        }
        if self.find(id).is_some_and(|i| i.state == State::Done) {
            self.redownload(id);
        }
        if let Some(e) = self.entries.iter().find(|e| e.item.lock().unwrap().id == id) {
            let mut it = e.item.lock().unwrap();
            if it.state == State::Done {
                return false;
            }
            it.url = u.to_string();
            it.retries = 0;
            it.retry_at = None;
            it.note = None;
            it.cookie = None;
            it.state = State::Queued;
            return true;
        }
        false
    }

    fn new_link_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.new_link.take() else { return };
        let Some(it) = self.find(d.id) else { return };
        let t = tok(ctx.global_style().visuals.dark_mode);
        let valid = url::Url::parse(d.text.trim()).is_ok_and(|u| matches!(u.scheme(), "http" | "https"));
        let (mut go, mut cancel) = (false, false);
        let modal = egui::Modal::new(egui::Id::new("new_link")).frame(dialog_frame(ctx)).show(ctx, |ui| {
            ui.set_width(480.0);
            ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
            dialog_node(ctx, ui, "New link");
            ui.label(RichText::new("New link").size(15.0).color(t.text));
            ui.add_space(4.0);
            let blurb = if it.state == State::Done {
                format!("Paste a new link to download {} again.", it.filename)
            } else {
                format!("Paste a fresh link for {}. The part already downloaded is kept when it is the same file.", it.filename)
            };
            ui.label(RichText::new(blurb).color(t.weak));
            let r = ui.add(egui::TextEdit::singleline(&mut d.text).hint_text("https://").margin(egui::Margin::symmetric(TEXT_PAD_X, 6)).desired_width(f32::INFINITY).align(egui::Align2::LEFT_CENTER));
            name_node(ctx, &r, egui::accesskit::Role::TextInput, "New link address");
            r.request_focus();
            ui.add_space(8.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(valid, egui::Button::new(RichText::new("Continue Download").color(t.onaccent)).min_size(vec2(BTN_W, 24.0)).fill(t.accent).stroke(Stroke::NONE)).clicked() {
                    go = true;
                }
                if ui.add(egui::Button::new("Cancel").min_size(vec2(BTN_W, 24.0))).clicked() {
                    cancel = true;
                }
            });
        });
        let enter = valid && ctx.input(|i| i.key_pressed(egui::Key::Enter));
        if go || enter {
            self.replace_url(d.id, d.text.trim());
        } else if cancel || modal.should_close() {
        } else {
            self.new_link = Some(d);
        }
    }

    fn verify_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.verify.take() else { return };
        let Some(it) = self.find(d.id) else { return };
        let t = tok(ctx.global_style().visuals.dark_mode);
        let parsed = crate::verify::parse(&d.text);
        let outcome = d.result.lock().unwrap().clone();
        if let Some(r) = &outcome {
            d.running = false;
            if let Some(e) = self.entries.iter().find(|e| e.item.lock().unwrap().id == d.id) {
                let mut g = e.item.lock().unwrap();
                g.checksum = parsed.as_ref().map(|(h, _)| h.clone());
                g.verified = match (r, &parsed) {
                    (Ok((true, _)), Some((_, a))) => Some(format!("ok {}", a.name())),
                    _ => None,
                };
            }
        }
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::new("verify")).frame(dialog_frame(ctx)).show(ctx, |ui| {
            ui.set_width(480.0);
            ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
            dialog_node(ctx, ui, "Verify checksum");
            ui.label(RichText::new("Verify checksum").size(15.0).color(t.text));
            ui.add_space(4.0);
            ui.label(RichText::new(format!("Paste the SHA-256, SHA-1 or MD5 checksum published for {}.", it.filename)).color(t.weak));
            let r = ui.add(egui::TextEdit::singleline(&mut d.text).hint_text("Checksum").font(egui::TextStyle::Monospace).margin(egui::Margin::symmetric(TEXT_PAD_X, 6)).desired_width(f32::INFINITY).align(egui::Align2::LEFT_CENTER));
            name_node(ctx, &r, egui::accesskit::Role::TextInput, "Checksum");
            if !d.running {
                r.request_focus();
            }
            if r.changed() {
                *d.result.lock().unwrap() = None;
            }
            let status = match (&outcome, d.running, &parsed) {
                (_, true, _) => ("Checking the file…".to_string(), t.weak),
                (Some(Ok((true, a))), _, _) => (format!("✓ The file matches ({a})."), t.done),
                (Some(Ok((false, _))), _, _) => ("✗ Does not match. The file may be damaged, or it is not the file this checksum belongs to.".to_string(), t.fail),
                (Some(Err(e)), _, _) => (format!("Could not read the file: {e}"), t.fail),
                (None, _, None) if !d.text.trim().is_empty() => ("That is not a SHA-256, SHA-1 or MD5 checksum.".to_string(), t.fail),
                _ => (String::new(), t.weak),
            };
            let sr = ui.label(RichText::new(&status.0).color(status.1));
            if !status.0.is_empty() {
                name_node(ctx, &sr, egui::accesskit::Role::Label, &status.0);
            }
            ui.add_space(8.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(parsed.is_some() && !d.running, egui::Button::new(RichText::new("Verify").color(t.onaccent)).min_size(vec2(BTN_W, 24.0)).fill(t.accent).stroke(Stroke::NONE)).clicked() {
                    let (hex, algo) = parsed.clone().unwrap();
                    let path = Self::final_path(&it);
                    let slot = d.result.clone();
                    let ctx2 = ctx.clone();
                    d.running = true;
                    *slot.lock().unwrap() = None;
                    std::thread::spawn(move || {
                        let r = crate::verify::hash_file(&path, algo).map(|got| (got == hex, algo.name().to_string())).map_err(|e| e.to_string());
                        *slot.lock().unwrap() = Some(r);
                        ctx2.request_repaint();
                    });
                }
                if ui.add(egui::Button::new("Close").min_size(vec2(BTN_W, 24.0))).clicked() {
                    close = true;
                }
            });
        });
        if running_or_open(close, modal.should_close(), d.running) {
            self.verify = Some(d);
        }
    }

    // ------------------------------------------------------------ keep awake, notifications, badge

    /// The Mac should stay awake: the setting is on and something is downloading.
    pub fn awake_wanted(&self) -> bool {
        self.settings.keep_awake && self.entries.iter().any(|e| e.item.lock().unwrap().state == State::Downloading)
    }

    fn update_awake(&mut self) {
        let want = self.awake_wanted() && self.env.hold_awake;
        if want && self.awake.is_none() {
            self.awake = crate::platform::AwakeLock::take();
        } else if !want && self.awake.is_some() {
            self.awake = None;
        }
    }

    /// Notify about downloads that finished or failed since the last look, and keep the Dock
    /// badge at the number of active downloads. Runs on the main thread (the badge needs it).
    fn watch_states(&mut self) {
        let items = self.items();
        let now: std::collections::HashSet<(u64, bool)> =
            items.iter().filter_map(|i| match i.state { State::Done => Some((i.id, true)), State::Failed(_) => Some((i.id, false)), _ => None }).collect();
        if let Some(prev) = &self.reported {
            if self.settings.notify_on_finish {
                for it in items.iter().filter(|i| now.contains(&(i.id, matches!(i.state, State::Done))) && !prev.contains(&(i.id, matches!(i.state, State::Done)))) {
                    match &it.state {
                        State::Done => (self.env.notify)("Download finished", &format!("{}, {}", it.filename, view::fmt_bytes(it.downloaded as f64))),
                        State::Failed(e) => (self.env.notify)("Download failed", &format!("{}. {}", it.filename, view::failure(e, false))),
                        _ => {}
                    }
                }
            }
        }
        self.reported = Some(now);
        self.reverify_finished(&items);
        if self.last_dock.is_none_or(|t| t.elapsed() >= Duration::from_millis(500)) {
            self.last_dock = Some(Instant::now());
            let look = self.dock_batch.look(&items, Instant::now(), self.focused);
            if self.dock_look != Some(look) {
                self.dock_look = Some(look);
                (self.env.dock)(look);
            }
        }
        let active = Counts::of(items.iter()).active();
        if active != self.badge_shown {
            self.badge_shown = active;
            (self.env.badge)(active);
        }
    }

    // ------------------------------------------------------------ menu bar and quitting

    /// Downloads that would be interrupted by quitting.
    pub fn active_count(&self) -> usize {
        Counts::of(self.items().iter()).active()
    }

    /// Ask the quit question, or tell the caller to quit at once when nothing is active.
    /// Returns true when the app may close now.
    pub fn request_quit(&mut self) -> bool {
        if self.quit_now || self.active_count() == 0 {
            return true;
        }
        self.quit_confirm = true;
        false
    }

    fn close_request(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.request_quit() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
    }

    fn menu_actions(&mut self, ctx: &egui::Context) {
        use crate::menu::MenuAction;
        for a in crate::menu::drain() {
            let dialog_open = self.add.is_some() || self.settings_open || self.confirm.is_some() || self.quit_confirm || self.small_dialog_open();
            match a {
                MenuAction::Quit => {
                    if self.request_quit() {
                        self.quit_now = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                _ if dialog_open => {}
                MenuAction::AddDownloads => self.open_add(),
                MenuAction::Settings => self.settings_open = true,
                MenuAction::Filter => self.focus_filter = true,
                MenuAction::PauseAll => self.pause_ids(&self.visible_ids()),
                MenuAction::ResumeAll => self.resume_ids(&self.visible_ids()),
                MenuAction::RedownloadMissing => self.redownload_missing(),
                MenuAction::ShowInFinder => {
                    if let Some(id) = self.selected {
                        self.do_act(Act::ShowInFinder, id);
                    }
                }
            }
        }
    }

    fn quit_dialog(&mut self, ctx: &egui::Context) {
        if !self.quit_confirm {
            return;
        }
        let t = tok(ctx.global_style().visuals.dark_mode);
        let n = self.active_count();
        let mut result: Option<bool> = None;
        let modal = egui::Modal::new(egui::Id::new("quit")).frame(dialog_frame(ctx)).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
            dialog_node(ctx, ui, "Quit Nerdown?");
            ui.label(RichText::new("Quit Nerdown?").size(15.0).color(t.text));
            ui.add_space(4.0);
            ui.label(if n == 1 { "1 download will pause and resume next time.".to_string() } else { format!("{n} downloads will pause and resume next time.") });
            ui.add_space(8.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(egui::Button::new(RichText::new("Keep Downloading").color(t.onaccent)).min_size(vec2(BTN_W, 24.0)).fill(t.accent).stroke(Stroke::NONE)).clicked() {
                    result = Some(false);
                }
                if ui.add(egui::Button::new("Quit").min_size(vec2(BTN_W, 24.0))).clicked() {
                    result = Some(true);
                }
            });
        });
        if modal.should_close() {
            result = Some(false);
        }
        match result {
            Some(true) => {
                self.quit_confirm = false;
                self.quit_now = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Some(false) => self.quit_confirm = false,
            None => {}
        }
    }

    pub fn is_quit_open(&self) -> bool {
        self.quit_confirm
    }

    // ------------------------------------------------------------ frame

    /// One frame of the whole window. Public so tests can drive it.
    pub fn ui_frame(&mut self, root: &mut egui::Ui) {
        let ctx = &root.ctx().clone();
        if std::env::var_os("NERDOWN_TIMING").is_some() {
            static FIRST: std::sync::Once = std::sync::Once::new();
            FIRST.call_once(|| {
                if let Some(t) = START.get() {
                    eprintln!("first frame after {} ms", t.elapsed().as_millis());
                }
            });
        }
        self.menu_actions(ctx);
        self.focused = ctx.input(|i| i.focused);
        self.check_files();
        self.watch_states();
        self.close_request(ctx);
        self.shortcuts(ctx);
        self.read_inbox();
        self.schedule(ctx);
        let t = tok(root.visuals().dark_mode);
        crate::platform::center_window_buttons(52.0);
        egui::Panel::top("toolbar")
            .exact_size(52.0)
            .frame(egui::Frame::new().fill(t.bg).inner_margin(egui::Margin::symmetric(0, 0)))
            .show(root, |ui| {
                self.toolbar(ui, ctx);
                let r = ui.max_rect();
                ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, t.hair));
            });
        egui::Panel::bottom("status")
            .exact_size(34.0)
            .frame(egui::Frame::new().fill(t.bg))
            .show(root, |ui| {
                let r = ui.max_rect();
                ui.painter().hline(r.x_range(), r.top() + 0.5, Stroke::new(1.0, t.hair));
                self.status_bar(ui, &t);
            });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(t.bg)).show(root, |ui| self.list(ui, ctx));
        self.row_menu(ctx);
        self.add_dialog(ctx);
        if self.settings_open {
            self.settings_dialog(ctx);
        }
        self.confirm_dialog(ctx);
        self.bulk_dialog(ctx);
        self.new_link_dialog(ctx);
        self.verify_dialog(ctx);
        self.quit_dialog(ctx);
        self.save_on_change();
        self.save_if_changed(false);
        // Fast while something moves, slow when idle (the background pump does the real work).
        let busy = self.entries.iter().any(|e| matches!(e.item.lock().unwrap().state, State::Downloading | State::Queued));
        ctx.request_repaint_after(Duration::from_millis(if busy { 250 } else { 1000 }));
    }

    fn status_bar(&mut self, ui: &mut egui::Ui, t: &Tok) {
        let all: Vec<Item> = self.items();
        let vis = self.visible_ids();
        let counts = Counts::of(all.iter());
        if self.message.as_ref().is_some_and(|(_, at)| at.elapsed() > Duration::from_secs(5)) {
            self.message = None;
        }
        let short = ui.available_width() < 860.0;
        let mut left = if let Some((m, _)) = &self.message { m.clone() } else { counts.text(short) };
        if !self.filter.trim().is_empty() && self.message.is_none() {
            left = format!("{} of {} shown · {left}", vis.len(), all.len());
        }
        let r = ui.max_rect();
        let cy = r.center().y + 0.5;
        let font = FontId::proportional(11.0);
        let galley = ui.painter().layout_no_wrap(left.clone(), font, t.weak);
        let lr = Rect::from_min_size(Pos2::new(r.left() + PAD, cy - galley.size().y / 2.0), galley.size());
        ui.painter().galley(lr.min, galley, t.weak);
        // Painted text has no accessibility node of its own, so each piece gets one.
        let lresp = ui.interact(lr, egui::Id::new("status_left"), Sense::hover());
        name_node(&ui.ctx().clone(), &lresp, egui::accesskit::Role::Label, &left);
        let mut right = r.right() - PAD;
        if counts.downloading > 0 {
            let sp = view::fmt_speed(counts.speed);
            let g = ui.painter().layout_no_wrap(sp.clone(), FontId::monospace(12.5), t.text);
            let sr = Rect::from_min_size(Pos2::new(right - g.size().x, cy - g.size().y / 2.0), g.size());
            right = sr.left() - 16.0;
            ui.painter().galley(sr.min, g, t.text);
            let sresp = ui.interact(sr, egui::Id::new("status_speed"), Sense::hover());
            name_node(&ui.ctx().clone(), &sresp, egui::accesskit::Role::Label, &format!("Total speed {sp}"));
        }
        if self.settings.speed_limit_mbps > 0 && !short {
            let text = format!("Limited to {} MB/s", self.settings.speed_limit_mbps);
            let g = ui.painter().layout_no_wrap(text.clone(), FontId::proportional(11.0), t.weak);
            let lr = Rect::from_min_size(Pos2::new(right - g.size().x, cy - g.size().y / 2.0), g.size());
            right = lr.left() - 16.0;
            ui.painter().galley(lr.min, g, t.weak);
            let lresp = ui.interact(lr, egui::Id::new("status_limit"), Sense::hover());
            name_node(&ui.ctx().clone(), &lresp, egui::accesskit::Role::Label, &text);
            lresp.on_hover_text("All downloads together stay under this speed. Change it in Settings.");
        }
        if self.awake_wanted() && !short {
            let g = ui.painter().layout_no_wrap("☀ Keeping Mac awake".to_string(), FontId::proportional(11.0), t.weak);
            let ar = Rect::from_min_size(Pos2::new(right - g.size().x, cy - g.size().y / 2.0), g.size());
            ui.painter().galley(ar.min, g, t.weak);
            let aresp = ui.interact(ar, egui::Id::new("status_awake"), Sense::hover());
            name_node(&ui.ctx().clone(), &aresp, egui::accesskit::Role::Label, "Keeping Mac awake");
            aresp.on_hover_text("Nerdown is keeping your Mac awake while it downloads. Turn this off in Settings.");
        }
    }

    pub fn shutdown(&mut self) {
        for e in &self.entries {
            e.stop.store(true, Ordering::Relaxed);
        }
        self.save_if_changed(true);
    }

    /// The work that must go on whether or not the window is drawn: take jobs from the
    /// browser, start queued downloads, save. macOS stops drawing a window that is hidden
    /// behind others, so none of this can wait for a frame.
    pub fn pump(&mut self, ctx: &egui::Context) {
        let before = self.entries.len();
        self.read_inbox();
        self.schedule(ctx);
        self.update_awake();
        self.check_files();
        self.save_on_change();
        self.save_if_changed(false);
        if self.entries.len() != before {
            ctx.request_repaint();
        }
    }
}

// ---------------------------------------------------------------- grid and small helpers

/// The three looks of an icon button: a bordered square (the row primary, toolbar actions), a quiet
/// one that shows a fill only under the pointer, and the accent fill of Add Downloads.
#[derive(Clone, Copy, PartialEq)]
enum IconKind {
    Bordered,
    Quiet,
    Accent,
}

/// The glyph for a row action.
fn act_icon(a: Act) -> Icon {
    match a {
        Act::Pause => Icon::Pause,
        Act::Resume => Icon::Play,
        Act::Retry => Icon::Retry,
        Act::Open => Icon::Open,
        Act::Cancel => Icon::Cancel,
        Act::Delete => Icon::Trash,
        Act::ShowInFinder => Icon::Reveal,
        Act::Redownload => Icon::Redownload,
        Act::Remove => Icon::Remove,
        Act::NewLink => Icon::NewLink,
    }
}

/// Paint one icon button over `rect` for the response `r`. Hover and press fill, a focus ring, a soft red
/// for destructive glyphs under the pointer or focus, and a dimmed look when disabled.
fn paint_icon_btn(ui: &egui::Ui, t: &Tok, r: &egui::Response, rect: Rect, icon: Icon, kind: IconKind, danger: bool, on: bool, row_selected: bool) {
    let enabled = ui.is_enabled();
    let hot = enabled && (r.hovered() || r.has_focus());
    let down = enabled && r.is_pointer_button_down_on();
    let danger_hot = danger && hot;
    let fill = match kind {
        _ if danger_hot => t.fail_soft,
        IconKind::Accent if down => t.accent.gamma_multiply(0.8),
        IconKind::Accent if hot => t.accent.lerp_to_gamma(Color32::WHITE, 0.12),
        IconKind::Accent => t.accent,
        IconKind::Bordered if down => t.line,
        IconKind::Bordered if hot => t.bg3,
        IconKind::Bordered => t.btn,
        IconKind::Quiet if down || on => t.line,
        IconKind::Quiet if hot => t.bg3,
        IconKind::Quiet => Color32::TRANSPARENT,
    };
    let mut ink = match kind {
        _ if danger_hot => t.fail_ink,
        IconKind::Accent => t.onaccent,
        IconKind::Bordered => t.text,
        IconKind::Quiet if hot || on || row_selected => t.text,
        IconKind::Quiet => t.weak,
    };
    let mut border = if kind == IconKind::Bordered { Stroke::new(1.0, t.bline) } else { Stroke::NONE };
    if !enabled {
        ink = ink.gamma_multiply(0.4);
        border.color = border.color.gamma_multiply(0.4);
    }
    let p = ui.painter();
    p.rect_filled(rect, 6.0, fill);
    if border.width > 0.0 {
        p.rect_stroke(rect, 6.0, border, egui::StrokeKind::Inside);
    }
    if r.has_focus() {
        p.rect_stroke(rect.expand(2.0), 8.0, Stroke::new(2.0, t.accent.gamma_multiply(0.55)), egui::StrokeKind::Outside);
    }
    icons::draw(p, rect.center(), icons::glyph_size(rect.size()), icon, ink);
}

/// An icon button laid out by `ui` (the toolbar). Returns its response; the caller names it for screen readers.
fn icon_btn(ui: &mut egui::Ui, ctx: &egui::Context, t: &Tok, size: egui::Vec2, icon: Icon, kind: IconKind, name: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    paint_icon_btn(ui, t, &resp, rect, icon, kind, false, false, false);
    name_node(ctx, &resp, egui::accesskit::Role::Button, name);
    resp
}

/// Column positions for one list width, shared by every row (spec section 7). All x values
/// are measured from the left edge of the list.
struct Grid {
    w: f32,
    /// Below 860: the size column folds into the detail line.
    fold: bool,
    name_x: f32,
    name_w: f32,
    size_r: f32,
    /// Left edges of the three 28 point icon slots (primary, secondary, More), 6 points apart.
    prim_x: f32,
    sec_x: f32,
    more_x: f32,
}

impl Grid {
    fn new(w: f32) -> Grid {
        let fold = w < 860.0;
        let more_x = w - PAD - 28.0;
        let sec_x = more_x - 6.0 - 28.0;
        let prim_x = sec_x - 6.0 - 28.0;
        // The status is a dot only, so the name starts right after it.
        let name_x = PAD + 26.0;
        let (size_r, name_r) = if fold { (0.0, prim_x - 16.0) } else { (prim_x - 20.0, prim_x - 20.0 - 148.0 - 16.0) };
        Grid { w, fold, name_x, name_w: (name_r - name_x).max(60.0), size_r, prim_x, sec_x, more_x }
    }
}

/// Give a widget the name a screen reader (and a test) should use instead of its drawn text.
fn name_node(ctx: &egui::Context, r: &egui::Response, role: egui::accesskit::Role, name: &str) {
    ctx.accesskit_node_builder(r.id, |n| {
        n.set_role(role);
        // A plain text node is named by its value, everything else by its label.
        if role == egui::accesskit::Role::Label {
            n.set_value(name.to_string());
        } else {
            n.set_label(name.to_string());
        }
    });
}

/// The least width of a push button, so a short word like Cancel is never a sliver.
const BTN_W: f32 = 80.0;
/// Width of a stepper's minus and plus buttons: wide enough to press, never a sliver.
const STEP_W: f32 = 36.0;
/// Height of the add dialog's link box: eight lines plus the padding, so the bottom edge is never cut.
const ADD_BOX_H: f32 = 156.0;
/// Left and right room between a text box's edge and its text.
const TEXT_PAD_X: i8 = 10;

/// A number with minus and plus buttons (macOS stepper).
fn stepper(ctx: &egui::Context, ui: &mut egui::Ui, t: &Tok, name: &str, v: &mut usize, min: usize, max: usize) {
    // Laid out right to left: plus, then the number, then minus. Ids are named, so two steppers never share one.
    let id = egui::Id::new(name);
    let plus = ui.push_id((id, "plus"), |ui| ui.add_sized([STEP_W, 24.0], egui::Button::new("+"))).inner;
    name_node(ctx, &plus, egui::accesskit::Role::Button, &format!("Increase {name}"));
    // The number has a fixed cell, so one and two digits never move the minus button.
    let val = ui.push_id((id, "value"), |ui| ui.add_sized([28.0, 22.0], egui::Label::new(RichText::new(v.to_string()).color(t.text)))).inner;
    name_node(ctx, &val, egui::accesskit::Role::Label, &format!("{name}: {v}"));
    let minus = ui.push_id((id, "minus"), |ui| ui.add_sized([STEP_W, 24.0], egui::Button::new("−"))).inner;
    name_node(ctx, &minus, egui::accesskit::Role::Button, &format!("Decrease {name}"));
    if plus.clicked() && *v < max {
        *v += 1;
    }
    if minus.clicked() && *v > min {
        *v -= 1;
    }
}

/// A segmented control (macOS style): a rounded track with the chosen segment raised.
/// Laid out right to left, so the options are added in reverse. Returns true when the choice changed.
fn segmented<T: PartialEq + Copy>(ctx: &egui::Context, ui: &mut egui::Ui, t: &Tok, value: &mut T, options: &[(T, &str)], name: &str) -> bool {
    let dark = ctx.global_style().visuals.dark_mode;
    let mut changed = false;
    let font = FontId::proportional(13.0);
    let widths: Vec<f32> = options.iter().map(|(_, l)| (ui.painter().layout_no_wrap(l.to_string(), font.clone(), t.text).size().x + 28.0).max(56.0)).collect();
    let total: f32 = widths.iter().sum::<f32>() + 4.0;
    let (track, _) = ui.allocate_exact_size(vec2(total, 24.0), Sense::hover());
    ui.painter().rect_filled(track, 6.0, t.bg3);
    let mut x = track.left() + 2.0;
    for ((opt, label), w) in options.iter().zip(widths) {
        let seg = Rect::from_min_size(Pos2::new(x, track.top() + 2.0), vec2(w, 20.0));
        let r = ui.interact(seg, egui::Id::new((name, *label)), Sense::click());
        let on = *opt == *value;
        if on {
            ui.painter().rect_filled(seg, 5.0, if dark { c(0x636366) } else { t.bg });
            ui.painter().rect_stroke(seg, 5.0, Stroke::new(1.0, t.line), egui::StrokeKind::Inside);
        } else if r.hovered() {
            ui.painter().rect_filled(seg, 5.0, t.hover);
        }
        ui.painter().text(seg.center(), Align2::CENTER_CENTER, label, font.clone(), if on { t.text } else { t.weak });
        name_node(ctx, &r, egui::accesskit::Role::RadioButton, &format!("{name}: {label}"));
        if r.clicked() && !on {
            *value = *opt;
            changed = true;
        }
        x += w;
    }
    changed
}

/// The Settings button: the gear macOS itself uses, 28 points, quiet, filled while Settings is open.
fn settings_button(ui: &mut egui::Ui, ctx: &egui::Context, t: &Tok, open: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    paint_icon_btn(ui, t, &resp, rect, Icon::Gear, IconKind::Quiet, false, open, false);
    name_node(ctx, &resp, egui::accesskit::Role::Button, "Settings");
    resp
}

/// The frame of every dialog: 24 points of room on all sides (spec section 6).
fn dialog_frame(ctx: &egui::Context) -> egui::Frame {
    egui::Frame::popup(&ctx.global_style()).inner_margin(egui::Margin::same(24))
}

/// Keep a dialog open unless it was closed (a running check keeps it open).
fn running_or_open(close: bool, esc: bool, running: bool) -> bool {
    !(close || esc) || running
}

fn dialog_node(ctx: &egui::Context, ui: &egui::Ui, name: &str) {
    ctx.accesskit_node_builder(ui.id(), |n| {
        n.set_role(egui::accesskit::Role::Dialog);
        n.set_label(name.to_string());
    });
}

fn home_short(p: &Path) -> String {
    match dirs::home_dir() {
        Some(h) => match p.strip_prefix(&h) {
            Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => p.display().to_string(),
        },
        None => p.display().to_string(),
    }
}

/// The app as eframe sees it. The state sits behind a lock so a background thread can
/// keep the downloads going while the window is not being drawn.
struct Shell(Arc<Mutex<App>>);

impl eframe::App for Shell {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).ui_frame(root);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).shutdown();
    }
}

pub fn start(cc: &eframe::CreationContext<'_>) -> Box<dyn eframe::App> {
    let mut app = App::new(&cc.egui_ctx);
    app.toolbar_inset = 92.0;
    crate::platform::init_notifications();
    let menu_ctx = cc.egui_ctx.clone();
    let menu = crate::menu::install(move || menu_ctx.request_repaint());
    std::mem::forget(menu); // the menu lives as long as the process
    let app = Arc::new(Mutex::new(app));
    let (worker, ctx) = (app.clone(), cc.egui_ctx.clone());
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(200));
            worker.lock().unwrap_or_else(|e| e.into_inner()).pump(&ctx);
        }
    });
    Box::new(Shell(app))
}
