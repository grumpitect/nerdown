//! The desktop window: toolbar, download list, Add and Settings dialogs.
#![allow(deprecated)]

use eframe::egui::{self, Color32, RichText};
use nerdload::engine::{self, Item, Shared, State};
use nerdload::inbox;
use nerdload::store::{self, Saved, Settings, Theme};
use nerdload::urls::parse_urls;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

/// Remember when the process began, so `NERDLOAD_TIMING=1` can print time to first frame.
pub fn mark_start() {
    let _ = START.set(Instant::now());
}

struct Entry {
    item: Shared,
    stop: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
}

#[derive(Default)]
struct AddDialog {
    text: String,
    clip_status: String,
    notice: String,
}

pub struct App {
    entries: Vec<Entry>,
    settings: Settings,
    next_id: u64,
    state_path: PathBuf,
    add: Option<AddDialog>,
    settings_open: bool,
    cancel_confirm: Option<u64>,
    selected: Option<u64>,
    message: Option<(String, Instant)>,
    last_save: Instant,
    dirty_hash: String,
    last_sig: Vec<(u64, u8, String, bool)>,
    last_inbox: Option<Instant>,
}

fn fmt_bytes(b: f64) -> String {
    let (v, u) = if b >= 1e9 { (b / 1e9, "GB") } else if b >= 1e6 { (b / 1e6, "MB") } else if b >= 1e3 { (b / 1e3, "kB") } else { (b, "B") };
    if u == "B" { format!("{v:.0} B") } else { format!("{v:.1} {u}") }
}

fn fmt_eta(secs: u64) -> String {
    if secs < 60 { format!("{secs} s left") } else if secs < 3600 { format!("{} min left", secs / 60) } else { format!("{} h {} min left", secs / 3600, (secs % 3600) / 60) }
}

fn color(dark: bool, kind: &str) -> Color32 {
    match (kind, dark) {
        ("accent", true) => Color32::from_rgb(0x5A, 0xA9, 0xFF),
        ("accent", false) => Color32::from_rgb(0x1F, 0x6F, 0xD1),
        ("paused", true) => Color32::from_rgb(0xE5, 0xB5, 0x50),
        ("paused", false) => Color32::from_rgb(0x9A, 0x67, 0x00),
        ("done", true) => Color32::from_rgb(0x5C, 0xC9, 0x8A),
        ("done", false) => Color32::from_rgb(0x1A, 0x7F, 0x37),
        (_, true) => Color32::from_rgb(0xFF, 0x7B, 0x72),
        (_, false) => Color32::from_rgb(0xCF, 0x22, 0x2E),
    }
}

/// Secondary text. egui's default grey is under 3:1 on both themes; this one is over 4.5:1.
fn weak(dark: bool) -> Color32 {
    if dark { Color32::from_rgb(0xA6, 0xA6, 0xAE) } else { Color32::from_rgb(0x5A, 0x5A, 0x64) }
}

/// A failure in plain words. The raw text stays in the hover tip.
fn friendly(e: &str) -> String {
    if let Some(rest) = e.strip_prefix("server replied ") {
        let code = rest.split_whitespace().next().unwrap_or("");
        return if code.starts_with('5') {
            format!("The server had a problem (HTTP {code}). Try again later.")
        } else {
            format!("The server refused the download (HTTP {code}).")
        };
    }
    if e.starts_with("request failed") {
        "Could not reach the server. Check your connection.".into()
    } else if e.starts_with("read failed") || e.starts_with("connection ended early") {
        "The connection was interrupted.".into()
    } else if e.starts_with("cannot ") || e.starts_with("write failed") {
        "Could not save the file. Check the folder and free space.".into()
    } else if e == "the file changed on the server" {
        "The file changed on the server. Cancel and add it again.".into()
    } else if e.starts_with("server rejected") {
        "The server would not let the download continue. Cancel and add it again.".into()
    } else {
        e.to_string()
    }
}

fn clipboard_links() -> Result<Vec<String>, ()> {
    let text = arboard::Clipboard::new().and_then(|mut c| c.get_text()).map_err(|_| ())?;
    Ok(parse_urls(&text).map(|v| v.iter().map(|u| u.to_string()).collect()).unwrap_or_default())
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        if std::env::var_os("NERDLOAD_TIMING").is_some() {
            eprintln!("app new at {} ms", START.get().map_or(0, |t| t.elapsed().as_millis()));
        }
        let state_path = store::default_path();
        let saved = store::load(&state_path);
        let entries = saved
            .items
            .into_iter()
            .map(|i| Entry { item: Arc::new(Mutex::new(i)), stop: Arc::new(AtomicBool::new(false)), alive: Arc::new(AtomicBool::new(false)) })
            .collect();
        let app = App {
            entries,
            settings: saved.settings,
            next_id: saved.next_id.max(1),
            state_path,
            add: None,
            settings_open: false,
            cancel_confirm: None,
            selected: None,
            message: None,
            last_save: Instant::now(),
            dirty_hash: String::new(),
            last_sig: Vec::new(),
            last_inbox: None,
        };
        app.apply_theme(&cc.egui_ctx);
        app
    }

    fn apply_theme(&self, ctx: &egui::Context) {
        ctx.set_theme(match self.settings.theme {
            Theme::System => egui::ThemePreference::System,
            Theme::Light => egui::ThemePreference::Light,
            Theme::Dark => egui::ThemePreference::Dark,
        });
    }

    fn snapshot(&self) -> Saved {
        Saved {
            settings: self.settings.clone(),
            items: self.entries.iter().map(|e| e.item.lock().unwrap().clone()).collect(),
            next_id: self.next_id,
        }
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
            self.entries.insert(
                0,
                Entry { item: Arc::new(Mutex::new(item)), stop: Arc::new(AtomicBool::new(false)), alive: Arc::new(AtomicBool::new(false)) },
            );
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
        self.entries.insert(0, Entry { item: Arc::new(Mutex::new(item)), stop: Arc::new(AtomicBool::new(false)), alive: Arc::new(AtomicBool::new(false)) });
        Ok(name)
    }

    /// Take jobs the browser queued, about four times a second.
    fn read_inbox(&mut self) {
        if self.last_inbox.is_some_and(|t| t.elapsed() < Duration::from_millis(250)) {
            return;
        }
        self.last_inbox = Some(Instant::now());
        let (mut names, mut dups) = (Vec::new(), Vec::new());
        for j in inbox::drain() {
            match self.add_job(j) {
                Ok(n) => names.push(n),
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
            it.state = state;
        }
    }

    fn pause(&self, id: u64) {
        self.set_state(id, State::Paused);
    }

    fn resume(&self, id: u64) {
        self.set_state(id, State::Queued);
    }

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

    fn flash(&mut self, text: impl Into<String>) {
        self.message = Some((text.into(), Instant::now()));
    }

    /// Start queued downloads while there are free slots.
    fn schedule(&mut self, ctx: &egui::Context) {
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

    fn open_add(&mut self) {
        let mut d = AddDialog::default();
        if self.settings.read_clipboard_on_add {
            Self::read_clip_into(&mut d);
        }
        self.add = Some(d);
    }

    fn read_clip_into(d: &mut AddDialog) {
        match clipboard_links() {
            Err(()) => d.clip_status = "Could not read the clipboard".into(),
            Ok(links) if links.is_empty() => d.clip_status = "Clipboard has no links".into(),
            Ok(links) => {
                let mut existing: Vec<String> = d.text.split_whitespace().map(String::from).collect();
                for l in &links {
                    if !existing.contains(l) {
                        existing.push(l.clone());
                    }
                }
                d.text = existing.join("\n");
                d.clip_status = if links.len() == 1 { "1 link found in clipboard".into() } else { format!("{} links found in clipboard", links.len()) };
            }
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let any = |f: &dyn Fn(&State) -> bool, s: &App| s.entries.iter().any(|e| f(&e.item.lock().unwrap().state));
        let can_pause = any(&|s| matches!(s, State::Downloading | State::Queued), self);
        let can_resume = any(&|s| matches!(s, State::Paused | State::Failed(_)), self);
        let can_clear = any(&|s| matches!(s, State::Done), self);
        ui.horizontal(|ui| {
            if ui.button("+ Add downloads").on_hover_text("Add downloads (Cmd+N)").clicked() {
                self.open_add();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Settings").on_hover_text("Settings (Cmd+,)").clicked() {
                    self.settings_open = true;
                }
                if ui.add_enabled(can_clear, egui::Button::new("Clear finished")).on_hover_text("Remove finished downloads from the list. Files stay on disk.").clicked() {
                    self.entries.retain(|e| e.item.lock().unwrap().state != State::Done);
                }
                if ui.add_enabled(can_resume, egui::Button::new("Resume all")).on_hover_text("Resume every paused or failed download (Cmd+Shift+U)").clicked() {
                    self.resume_all();
                }
                if ui.add_enabled(can_pause, egui::Button::new("Pause all")).on_hover_text("Pause every active download (Cmd+Shift+P)").clicked() {
                    self.pause_all();
                }
            });
        });
    }

    fn pause_all(&self) {
        let ids: Vec<u64> = self
            .entries
            .iter()
            .filter_map(|e| {
                let it = e.item.lock().unwrap();
                matches!(it.state, State::Downloading | State::Queued).then_some(it.id)
            })
            .collect();
        ids.into_iter().for_each(|i| self.pause(i));
    }

    fn resume_all(&self) {
        let ids: Vec<u64> = self
            .entries
            .iter()
            .filter_map(|e| {
                let it = e.item.lock().unwrap();
                matches!(it.state, State::Paused | State::Failed(_)).then_some(it.id)
            })
            .collect();
        ids.into_iter().for_each(|i| self.resume(i));
    }

    fn list(&mut self, ui: &mut egui::Ui) {
        if self.entries.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(ui.available_height() / 3.0);
                ui.heading("No downloads yet");
                ui.label("Copy a link, then press Cmd+N.");
                ui.add_space(8.0);
                if ui.button("+ Add downloads").clicked() {
                    self.open_add();
                }
            });
            return;
        }
        let dark = ui.visuals().dark_mode;
        let snapshot: Vec<Item> = self.entries.iter().map(|e| e.item.lock().unwrap().clone()).collect();
        let mut act: Option<(&'static str, u64)> = None;
        // Every row gets the same fixed width, so rows never drift or grow with long names.
        const MARGIN_X: i8 = 10;
        let row_w = (ui.available_width() - 14.0).max(300.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for it in &snapshot {
                let sel = self.selected == Some(it.id);
                let resp = egui::Frame::new()
                    .fill(if sel { ui.visuals().faint_bg_color } else { Color32::TRANSPARENT })
                    .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::symmetric(MARGIN_X, 8))
                    .show(ui, |ui| {
                        // Buttons first, on the right. The text column gets what is left, so a long
                        // name is cut with "..." instead of pushing the buttons out of the window.
                        // A fixed row height: a right to left layout would otherwise take all the height.
                        let inner_w = row_w - 2.0 * MARGIN_X as f32 - 2.0;
                        // Text on the left in a column of one fixed width, buttons right aligned in the
                        // rest, so every row lines up and a long name is cut with "..." instead of
                        // pushing the buttons out. A fixed row height keeps the layouts from growing.
                        let btn_w = 252.0_f32.min(inner_w * 0.5);
                        let col_w = inner_w - btn_w - 8.0;
                        ui.allocate_ui_with_layout(egui::vec2(inner_w, 50.0), egui::Layout::left_to_right(egui::Align::Min), |ui| {
                            ui.allocate_ui_with_layout(egui::vec2(col_w, 50.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                                ui.set_width(col_w);
                                {
                                    let waiting = it.state == State::Queued && it.retry_at.is_some();
                                    let (label, c) = match &it.state {
                                        State::Queued if waiting => ("Retrying", ui.visuals().weak_text_color()),
                                        State::Queued => ("Queued", weak(dark)),
                                        State::Downloading => ("Downloading", color(dark, "accent")),
                                        State::Paused => ("Paused", color(dark, "paused")),
                                        State::Done => ("Done", color(dark, "done")),
                                        State::Failed(_) => ("Failed", color(dark, "fail")),
                                    };
                                    let c = if waiting { weak(dark) } else { c };
                                    ui.horizontal(|ui| {
                                        let name_w = (ui.available_width() - 110.0).max(60.0);
                                        ui.scope(|ui| {
                                            ui.set_max_width(name_w);
                                            ui.add(egui::Label::new(RichText::new(&it.filename).strong()).truncate())
                                                .on_hover_text(format!("{}\n{}", it.filename, it.url));
                                        });
                                        ui.label(RichText::new(label).color(c));
                                    });
                                    let frac = match (it.total, &it.state) {
                                        (_, State::Done) => 1.0,
                                        (Some(t), _) if t > 0 => (it.downloaded as f32 / t as f32).clamp(0.0, 1.0),
                                        _ => 0.0,
                                    };
                                    // Unknown size: a faint full bar says "in progress" without a false percentage.
                                    let unknown = it.total.is_none() && it.state == State::Downloading;
                                    let bar = egui::ProgressBar::new(if unknown { 1.0 } else { frac })
                                        .desired_height(6.0)
                                        .fill(if unknown { c.gamma_multiply(0.35) } else { c });
                                    ui.add(bar);
                                    let detail = match &it.state {
                                        State::Failed(e) => friendly(e),
                                        State::Queued if waiting => {
                                            let left = it.retry_at.map_or(0, |t| t.saturating_duration_since(Instant::now()).as_secs() + 1);
                                            format!("Connection lost. Trying again in {left} s ({} of {})", it.retries, engine::RETRY_DELAYS.len())
                                        }
                                        State::Queued => "Waiting for a free slot".into(),
                                        _ => {
                                            let mut s = match it.total {
                                                Some(t) if it.state != State::Done => format!("{} of {}", fmt_bytes(it.downloaded as f64), fmt_bytes(t as f64)),
                                                _ => fmt_bytes(it.downloaded as f64),
                                            };
                                            if it.state == State::Downloading && it.speed > 0.0 {
                                                s += &format!(" · {}/s", fmt_bytes(it.speed));
                                                if let Some(t) = it.total {
                                                    s += &format!(" · {}", fmt_eta(((t.saturating_sub(it.downloaded)) as f64 / it.speed) as u64));
                                                }
                                            }
                                            s
                                        }
                                    };
                                    let detail = it.note.clone().map(|n| format!("{n} · {detail}")).unwrap_or(detail);
                                    let r = ui.add(egui::Label::new(RichText::new(&detail).monospace().size(12.0).color(weak(dark))).truncate());
                                    if let State::Failed(e) = &it.state {
                                        r.on_hover_text(e);
                                    } else {
                                        r.on_hover_text(&detail);
                                    }
                                }
                            });
                            ui.allocate_ui_with_layout(egui::vec2(btn_w, 50.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let mut b = |ui: &mut egui::Ui, text: &str, tip: &str, tag: &'static str| {
                                if ui.button(text).on_hover_text(tip).clicked() {
                                    act = Some((tag, it.id));
                                }
                            };
                            match &it.state {
                                State::Done => {
                                    b(ui, "Remove", "Remove from list. The file stays on disk.", "remove");
                                    b(ui, "Show in folder", "Show in folder (Cmd+Shift+R)", "reveal");
                                    b(ui, "Open", "Open file (Cmd+O)", "open");
                                }
                                State::Failed(_) => {
                                    b(ui, "Remove", "Remove from list. The file stays on disk.", "remove");
                                    b(ui, "Cancel", "Cancel and delete the partial file", "cancel");
                                    b(ui, "Retry", "Retry from where it stopped", "resume");
                                }
                                State::Paused => {
                                    b(ui, "Cancel", "Cancel and delete the partial file", "cancel");
                                    b(ui, "Resume", "Resume (Space)", "resume");
                                }
                                _ => {
                                    b(ui, "Cancel", "Cancel and delete the partial file", "cancel");
                                    b(ui, "Pause", "Pause (Space)", "pause");
                                }
                            }
                            });
                        });
                    })
                    .response;
                // Read clicks on the row from the pointer instead of laying a click area over
                // it: an overlay would sit on top of the buttons and swallow their clicks.
                if act.is_none() && ui.rect_contains_pointer(resp.rect) {
                    let (clicked, double) = ui.input(|i| (i.pointer.primary_clicked(), i.pointer.button_double_clicked(egui::PointerButton::Primary)));
                    if clicked {
                        self.selected = Some(it.id);
                    }
                    if double && it.state == State::Done {
                        act = Some(("open", it.id));
                    }
                }
                ui.add_space(4.0);
            }
        });
        if let Some((tag, id)) = act {
            self.do_action(tag, id);
        }
    }

    fn do_action(&mut self, tag: &str, id: u64) {
        let Some(it) = self.entries.iter().find(|e| e.item.lock().unwrap().id == id).map(|e| e.item.lock().unwrap().clone()) else { return };
        match tag {
            "pause" => self.pause(id),
            "resume" => self.resume(id),
            "cancel" => self.cancel_confirm = Some(id),
            "remove" => self.remove(id),
            "open" | "reveal" => {
                let p = Self::final_path(&it);
                if !p.exists() {
                    self.flash("File not found. It may have been moved or deleted.");
                } else if tag == "open" {
                    let _ = open::that(&p);
                } else if std::process::Command::new("/usr/bin/open").arg("-R").arg(&p).status().is_err() {
                    self.flash("Could not open the folder.");
                }
            }
            _ => {}
        }
    }

    fn add_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.add.take() else { return };
        let parsed = parse_urls(&d.text);
        let invalid = !d.text.trim().is_empty() && parsed.is_none();
        let n = parsed.as_ref().map_or(0, |v| v.len());
        let mut close = false;
        let mut confirm = false;
        let modal = egui::Modal::new(egui::Id::new("add")).show(ctx, |ui| {
            ui.set_width(560.0);
            ui.heading("Add downloads");
            ui.add(
                egui::TextEdit::multiline(&mut d.text)
                    .desired_rows(6)
                    .desired_width(f32::INFINITY)
                    .font(egui::TextStyle::Monospace)
                    .hint_text("Paste or type links, one per line or separated by spaces"),
            );
            if !d.clip_status.is_empty() {
                ui.label(RichText::new(&d.clip_status).small());
            }
            if invalid {
                ui.label(RichText::new("Some text is not a link. Use only http or https links, separated by spaces or new lines.").color(color(ui.visuals().dark_mode, "fail")));
            }
            if !d.notice.is_empty() {
                ui.label(&d.notice);
            }
            ui.horizontal(|ui| {
                if ui.button("Paste from clipboard").on_hover_text("Add links from the clipboard").clicked() {
                    Self::read_clip_into(&mut d);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = match n {
                        0 => "Add downloads".to_string(),
                        1 => "Add 1 download".to_string(),
                        n => format!("Add {n} downloads"),
                    };
                    if ui.add_enabled(n > 0, egui::Button::new(label)).clicked() {
                        confirm = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
            ui.label(RichText::new(format!("Saving to: {}", self.settings.download_dir.display())).small());
        });
        // Escape closes the dialog; a stray click on the dimmed backdrop must not throw away typed links.
        if modal.should_close() && !modal.backdrop_response.clicked() {
            close = true;
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter)) && n > 0 {
            confirm = true;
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

    fn settings_dialog(&mut self, ctx: &egui::Context) {
        let mut done = false;
        let mut changed = false;
        let modal = egui::Modal::new(egui::Id::new("settings")).show(ctx, |ui| {
            ui.set_width(480.0);
            ui.heading("Settings");
            ui.label("Download folder");
            ui.horizontal(|ui| {
                ui.monospace(self.settings.download_dir.display().to_string());
                if ui.button("Choose folder…").clicked()
                    && let Some(p) = rfd::FileDialog::new().set_directory(&self.settings.download_dir).pick_folder()
                {
                    self.settings.download_dir = p;
                }
            });
            ui.horizontal(|ui| {
                ui.label("Downloads at the same time");
                ui.add(egui::Slider::new(&mut self.settings.max_concurrent, 1..=8));
            });
            ui.checkbox(&mut self.settings.read_clipboard_on_add, "Read links from the clipboard when adding downloads");
            ui.checkbox(&mut self.settings.resume_on_start, "Resume unfinished downloads when nerdload starts");
            ui.horizontal(|ui| {
                ui.label("Theme");
                for (t, name) in [(Theme::System, "System"), (Theme::Light, "Light"), (Theme::Dark, "Dark")] {
                    if ui.radio_value(&mut self.settings.theme, t, name).changed() {
                        changed = true;
                    }
                }
            });
            if ui.button("Done").clicked() {
                done = true;
            }
        });
        if changed {
            self.apply_theme(ctx);
        }
        if done || modal.should_close() {
            self.settings_open = false;
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, KeyboardShortcut as K, Modifiers as M};
        let pressed = |m: M, k: Key| ctx.input_mut(|i| i.consume_shortcut(&K::new(m, k)));
        if self.add.is_none() && !self.settings_open && self.cancel_confirm.is_none() {
            if pressed(M::COMMAND, Key::N) {
                self.open_add();
            }
            if pressed(M::COMMAND, Key::Comma) {
                self.settings_open = true;
            }
            if pressed(M::COMMAND | M::SHIFT, Key::P) {
                self.pause_all();
            }
            if pressed(M::COMMAND | M::SHIFT, Key::U) {
                self.resume_all();
            }
            let wants_text = ctx.egui_wants_keyboard_input();
            if let (Some(id), false) = (self.selected, wants_text) {
                let state = self.entries.iter().find_map(|e| {
                    let it = e.item.lock().unwrap();
                    (it.id == id).then(|| it.state.clone())
                });
                if pressed(M::NONE, Key::Space) {
                    match state {
                        Some(State::Downloading | State::Queued) => self.pause(id),
                        Some(State::Paused | State::Failed(_)) => self.resume(id),
                        _ => {}
                    }
                }
                if pressed(M::COMMAND, Key::O) {
                    self.do_action("open", id);
                }
                if pressed(M::COMMAND | M::SHIFT, Key::R) {
                    self.do_action("reveal", id);
                }
                if pressed(M::NONE, Key::Delete) || pressed(M::NONE, Key::Backspace) {
                    self.remove(id);
                }
            }
            if !wants_text && !self.entries.is_empty() {
                let ids: Vec<u64> = self.entries.iter().map(|e| e.item.lock().unwrap().id).collect();
                let cur = self.selected.and_then(|s| ids.iter().position(|i| *i == s));
                if pressed(M::NONE, Key::ArrowDown) {
                    self.selected = Some(ids[cur.map_or(0, |c| (c + 1).min(ids.len() - 1))]);
                }
                if pressed(M::NONE, Key::ArrowUp) {
                    self.selected = Some(ids[cur.map_or(0, |c| c.saturating_sub(1))]);
                }
            }
        }
    }

    fn cancel_popup(&mut self, ctx: &egui::Context) {
        let Some(id) = self.cancel_confirm else { return };
        let mut result: Option<bool> = None;
        let modal = egui::Modal::new(egui::Id::new("cancel")).show(ctx, |ui| {
            ui.heading("Cancel this download?");
            ui.label("The partly downloaded file will be deleted.");
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Delete partial file").color(color(ui.visuals().dark_mode, "fail"))).clicked() {
                    result = Some(true);
                }
                if ui.button("Keep").clicked() {
                    result = Some(false);
                }
            });
        });
        if modal.should_close() {
            result = Some(false);
        }
        match result {
            Some(true) => {
                self.cancel(id);
                self.cancel_confirm = None;
            }
            Some(false) => self.cancel_confirm = None,
            None => {}
        }
    }
}

impl App {
    fn ui_frame(&mut self, root: &mut egui::Ui) {
        let ctx = &root.ctx().clone();
        if std::env::var_os("NERDLOAD_TIMING").is_some() {
            static FIRST: std::sync::Once = std::sync::Once::new();
            FIRST.call_once(|| {
                if let Some(t) = START.get() {
                    eprintln!("first frame after {} ms", t.elapsed().as_millis());
                }
            });
        }
        self.shortcuts(ctx);
        self.read_inbox();
        self.schedule(ctx);
        egui::Panel::top("toolbar").show(root, |ui| {
            ui.add_space(6.0);
            self.toolbar(ui);
            ui.add_space(6.0);
        });
        egui::Panel::bottom("status").show(root, |ui| {
            let (mut a, mut q, mut p, mut f, mut d, mut speed) = (0, 0, 0, 0, 0, 0.0);
            for e in &self.entries {
                let it = e.item.lock().unwrap();
                match it.state {
                    State::Downloading => {
                        a += 1;
                        speed += it.speed;
                    }
                    State::Queued => q += 1,
                    State::Paused => p += 1,
                    State::Failed(_) => f += 1,
                    State::Done => d += 1,
                }
            }
            if self.message.as_ref().is_some_and(|(_, t)| t.elapsed() > Duration::from_secs(5)) {
                self.message = None;
            }
            if let Some((m, _)) = &self.message {
                ui.label(m);
            } else if !self.entries.is_empty() {
                let mut parts = Vec::new();
                for (n, w) in [(a, "downloading"), (q, "queued"), (p, "paused"), (f, "failed")] {
                    if n > 0 {
                        parts.push(format!("{n} {w}"));
                    }
                }
                let mut text = if parts.is_empty() { format!("{d} finished") } else { parts.join(", ") };
                if a > 0 {
                    text += &format!(" · {}/s total", fmt_bytes(speed));
                }
                ui.label(text);
            } else {
                ui.label("");
            }
        });
        egui::CentralPanel::default().show(root, |ui| self.list(ui));
        self.add_dialog(ctx);
        if self.settings_open {
            self.settings_dialog(ctx);
        }
        self.cancel_popup(ctx);
        self.save_on_change();
        self.save_if_changed(false);
        // Fast while something moves, slow when idle (the background pump does the real work).
        let busy = self.entries.iter().any(|e| matches!(e.item.lock().unwrap().state, State::Downloading | State::Queued));
        ctx.request_repaint_after(Duration::from_millis(if busy { 250 } else { 1000 }));
    }

    fn shutdown(&mut self) {
        for e in &self.entries {
            e.stop.store(true, Ordering::Relaxed);
        }
        self.save_if_changed(true);
    }

    /// The work that must go on whether or not the window is drawn: take jobs from the
    /// browser, start queued downloads, save. macOS stops drawing a window that is hidden
    /// behind others, so none of this can wait for a frame.
    fn pump(&mut self, ctx: &egui::Context) {
        let before = self.entries.len();
        self.read_inbox();
        self.schedule(ctx);
        self.save_on_change();
        self.save_if_changed(false);
        if self.entries.len() != before {
            ctx.request_repaint();
        }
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
    let app = Arc::new(Mutex::new(App::new(cc)));
    let (worker, ctx) = (app.clone(), cc.egui_ctx.clone());
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(200));
            worker.lock().unwrap_or_else(|e| e.into_inner()).pump(&ctx);
        }
    });
    Box::new(Shell(app))
}
