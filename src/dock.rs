//! The Dock icon shows real progress: the monogram's bar under the "n" is a track with a fill.
//! `Batch` decides what to show (pure, tested); `render` draws it over the base picture.

use crate::engine::{Item, State};
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// What the bar looks like.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    /// Empty track: nothing in progress.
    Idle,
    /// Amber fill at a whole percent: downloading.
    Amber(u8),
    /// Full dim amber: downloading, sizes unknown.
    Dim,
    /// Grey fill: paused, or only waiting to retry.
    Grey(u8),
    /// Red fill: something failed (held until the window is looked at).
    Red(u8),
    /// Full red: the disk is full.
    RedFull,
    /// Full green: the batch just finished.
    Green,
}

impl Look {
    /// Fill colour and how much of the track it covers (0.0 to 1.0), or None for an empty track.
    pub fn fill(self) -> Option<([u8; 3], f32)> {
        const AMBER: [u8; 3] = [0xE5, 0xB5, 0x50];
        const GREY: [u8; 3] = [0x8E, 0x8E, 0x93];
        const RED: [u8; 3] = [0xE5, 0x48, 0x4D];
        match self {
            Look::Idle => None,
            Look::Amber(p) => Some((AMBER, p as f32 / 100.0)),
            Look::Dim => Some(([0x6E, 0x5A, 0x2A], 1.0)),
            Look::Grey(p) => Some((GREY, p as f32 / 100.0)),
            Look::Red(p) => Some((RED, p as f32 / 100.0)),
            Look::RedFull => Some((RED, 1.0)),
            Look::Green => Some(([0x30, 0xD1, 0x58], 1.0)),
        }
    }
}

/// Remembers which downloads belong to the current batch (everything active since the Dock was
/// last idle), so the bar never steps back when one of them finishes.
#[derive(Default)]
pub struct Batch {
    ids: HashSet<u64>,
    green_until: Option<Instant>,
    red_hold: Option<u8>,
}

impl Batch {
    /// `focused`: the window has the user's attention, which clears a held failure.
    pub fn look(&mut self, items: &[Item], now: Instant, focused: bool) -> Look {
        let active = |i: &Item| matches!(i.state, State::Downloading | State::Queued | State::Paused);
        if items.iter().any(|i| active(i) && i.need_space.is_some()) {
            return Look::RedFull;
        }
        for i in items.iter().filter(|i| active(i)) {
            self.ids.insert(i.id);
        }
        let batch: Vec<&Item> = items.iter().filter(|i| self.ids.contains(&i.id)).collect();
        let pct = |batch: &[&Item]| -> Option<u8> {
            let (mut done, mut total) = (0u64, 0u64);
            for i in batch {
                if let Some(t) = i.total.filter(|t| *t > 0) {
                    total += t;
                    done += if i.state == State::Done { t } else { i.downloaded.min(t) };
                }
            }
            (total > 0).then(|| ((done as f64 / total as f64) * 100.0).floor().min(100.0) as u8)
        };
        if items.iter().any(active) {
            self.green_until = None;
            self.red_hold = None;
            let transferring = items.iter().any(|i| i.state == State::Downloading);
            let waiting_only_retry = !transferring && items.iter().any(|i| i.state == State::Queued && i.retry_at.is_some());
            let p = pct(&batch);
            return match (transferring, p) {
                (true, Some(p)) => Look::Amber(p),
                (true, None) => Look::Dim,
                (false, Some(p)) if waiting_only_retry || items.iter().all(|i| !active(i) || i.state == State::Paused) => Look::Grey(p),
                (false, _) => Look::Idle,
            };
        }
        // Nothing active any more: show how the batch ended, then go idle.
        if let Some(p) = self.red_hold {
            if focused {
                self.red_hold = None;
                self.ids.clear();
            } else {
                return Look::Red(p);
            }
        }
        if let Some(t) = self.green_until {
            if now < t {
                return Look::Green;
            }
            self.green_until = None;
            self.ids.clear();
            return Look::Idle;
        }
        if !batch.is_empty() {
            if batch.iter().any(|i| matches!(i.state, State::Failed(_))) && !focused {
                let p = pct(&batch).unwrap_or(0);
                self.red_hold = Some(p);
                return Look::Red(p);
            }
            if batch.iter().any(|i| i.state == State::Done) {
                self.green_until = Some(now + Duration::from_secs(3));
                return Look::Green;
            }
            self.ids.clear();
        }
        Look::Idle
    }
}

/// Decode a PNG into (rgba, width, height).
pub fn decode_png(bytes: &[u8]) -> (Vec<u8>, u32, u32) {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().expect("png");
    let mut buf = vec![0; reader.output_buffer_size().expect("png size")];
    let info = reader.next_frame(&mut buf).expect("png frame");
    buf.truncate(info.buffer_size());
    (buf, info.width, info.height)
}

pub fn encode_png(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().and_then(|mut w| w.write_image_data(rgba)).expect("png write");
    out
}

/// Signed coverage (0..1) of a pixel centre by a rounded rect (x, y, w, h, r) with soft edges.
fn rrect(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let (qx, qy) = ((px - cx).abs() - (w / 2.0 - r), (py - cy).abs() - (h / 2.0 - r));
    let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
    (0.5 - d).clamp(0.0, 1.0)
}

fn over(dst: &mut [u8], rgb: [u8; 3], a: f32) {
    if a <= 0.0 {
        return;
    }
    let da = dst[3] as f32 / 255.0;
    let oa = a + da * (1.0 - a);
    for k in 0..3 {
        let s = rgb[k] as f32 * a + dst[k] as f32 * da * (1.0 - a);
        dst[k] = (s / oa).round() as u8;
    }
    dst[3] = (oa * 255.0).round() as u8;
}

/// Draw the track and fill (1024 grid: x 280, y 740, 464 x 88, radius 44) over the base picture.
pub fn render(base: &[u8], w: u32, h: u32, look: Look) -> Vec<u8> {
    let mut img = base.to_vec();
    let k = w as f32 / 1024.0;
    let (x, y, tw, th, r) = (280.0 * k, 740.0 * k, 464.0 * k, 88.0 * k, 44.0 * k);
    let fill = look.fill();
    for py in (y.floor() as u32).saturating_sub(1)..((y + th).ceil() as u32 + 1).min(h) {
        for px in (x.floor() as u32).saturating_sub(1)..((x + tw).ceil() as u32 + 1).min(w) {
            let (fx, fy) = (px as f32 + 0.5, py as f32 + 0.5);
            let track = rrect(fx, fy, x, y, tw, th, r);
            if track <= 0.0 {
                continue;
            }
            let at = (py * w + px) as usize * 4;
            over(&mut img[at..at + 4], [0x3A, 0x3A, 0x3F], track);
            if let Some((rgb, frac)) = fill {
                let right = x + tw * frac;
                let cover = (right - fx + 0.5).clamp(0.0, 1.0);
                over(&mut img[at..at + 4], rgb, track * cover);
            }
        }
    }
    img
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn it(id: u64, state: State, total: u64, done: u64) -> Item {
        let u = url::Url::parse(&format!("https://e.com/{id}")).unwrap();
        let mut i = Item::new(id, &u, PathBuf::from("/tmp"));
        i.state = state;
        i.total = Some(total);
        i.downloaded = done;
        i
    }

    #[test]
    fn progress_is_weighted_by_bytes_and_never_steps_back_when_one_finishes() {
        let mut b = Batch::default();
        let t = Instant::now();
        let a = vec![it(1, State::Downloading, 100, 50), it(2, State::Downloading, 300, 0)];
        assert_eq!(b.look(&a, t, true), Look::Amber(12));
        // The small one finishes: its bytes stay in the sums.
        let a = vec![it(1, State::Done, 100, 100), it(2, State::Downloading, 300, 100)];
        assert_eq!(b.look(&a, t, true), Look::Amber(50));
    }

    #[test]
    fn idle_paused_unknown_and_full_disk_never_lie() {
        let mut b = Batch::default();
        let t = Instant::now();
        assert_eq!(b.look(&[], t, true), Look::Idle);
        assert_eq!(b.look(&[it(1, State::Paused, 100, 40)], t, true), Look::Grey(40));
        let mut unknown = it(2, State::Downloading, 0, 5);
        unknown.total = None;
        assert_eq!(Batch::default().look(&[unknown], t, true), Look::Dim);
        let mut full = it(3, State::Paused, 100, 10);
        full.need_space = Some(1);
        assert_eq!(Batch::default().look(&[full], t, true), Look::RedFull);
    }

    #[test]
    fn a_finished_batch_is_green_for_three_seconds_then_idle() {
        let mut b = Batch::default();
        let t = Instant::now();
        b.look(&[it(1, State::Downloading, 100, 90)], t, true);
        let done = vec![it(1, State::Done, 100, 100)];
        assert_eq!(b.look(&done, t, true), Look::Green);
        assert_eq!(b.look(&done, t + Duration::from_secs(2), true), Look::Green);
        assert_eq!(b.look(&done, t + Duration::from_secs(4), true), Look::Idle);
        assert_eq!(b.look(&done, t + Duration::from_secs(5), true), Look::Idle, "old finished rows do not start a new batch");
    }

    #[test]
    fn a_failure_stays_red_until_the_window_is_looked_at() {
        let mut b = Batch::default();
        let t = Instant::now();
        b.look(&[it(1, State::Downloading, 100, 30)], t, false);
        let failed = vec![it(1, State::Failed("x".into()), 100, 30)];
        assert_eq!(b.look(&failed, t, false), Look::Red(30));
        assert_eq!(b.look(&failed, t + Duration::from_secs(60), false), Look::Red(30));
        assert_eq!(b.look(&failed, t + Duration::from_secs(61), true), Look::Idle);
    }

    #[test]
    fn the_drawn_bar_has_an_empty_track_and_a_fill_that_grows() {
        let (base, w, h) = decode_png(include_bytes!("../assets/icon-base-512.png"));
        let at = |img: &[u8], x: u32, y: u32| {
            let i = ((y * w + x) * 4) as usize;
            [img[i], img[i + 1], img[i + 2]]
        };
        let (y, left, mid, right) = (h * 784 / 1024, w * 300 / 1024, w * 512 / 1024, w * 720 / 1024);
        let idle = render(&base, w, h, Look::Idle);
        assert_eq!(at(&idle, mid, y), [0x3A, 0x3A, 0x3F], "idle is an empty track");
        let half = render(&base, w, h, Look::Amber(50));
        assert_eq!(at(&half, left, y), [0xE5, 0xB5, 0x50]);
        assert_eq!(at(&half, right, y), [0x3A, 0x3A, 0x3F], "past the fill stays track");
        let full = render(&base, w, h, Look::Green);
        assert_eq!(at(&full, right, y), [0x30, 0xD1, 0x58]);
        // The "n" is never touched.
        assert_eq!(at(&full, w * 342 / 1024, h * 500 / 1024), at(&base, w * 342 / 1024, h * 500 / 1024));
    }
}
