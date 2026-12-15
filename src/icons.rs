//! The icon set: glyphs drawn with the painter on a 16 point grid, shaped after the SF Symbols that
//! macOS itself uses (the font cannot supply them, and font glyphs sit off the line). Lines, circles,
//! arcs and rounded rectangles only, stroke 1.5 with round ends, so every glyph is crisp at 16 to 20 points.

use eframe::egui::{Color32, Painter, Pos2, Rect, Stroke, Vec2, epaint::PathShape, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// pause.fill
    Pause,
    /// play.fill
    Play,
    /// arrow.clockwise
    Retry,
    /// arrow.up.forward.app
    Open,
    /// xmark.circle
    Cancel,
    /// trash
    Trash,
    /// magnifyingglass.circle (Safari's "show in Finder")
    Reveal,
    /// arrow.down.circle
    Redownload,
    /// minus.circle
    Remove,
    /// link.badge.plus
    NewLink,
    /// ellipsis
    More,
    /// plus
    Plus,
    /// pause.circle
    PauseAll,
    /// play.circle
    ResumeAll,
    /// gearshape
    Gear,
}

const GEAR: [(f32, f32); 32] = [
    (6.75, 3.00), (7.05, 1.22), (8.95, 1.22), (9.25, 3.00), (10.65, 3.59), (12.12, 2.53), (13.47, 3.88), (12.41, 5.35),
    (13.00, 6.75), (14.78, 7.05), (14.78, 8.95), (13.00, 9.25), (12.41, 10.65), (13.47, 12.12), (12.12, 13.47), (10.65, 12.41),
    (9.25, 13.00), (8.95, 14.78), (7.05, 14.78), (6.75, 13.00), (5.35, 12.41), (3.88, 13.47), (2.53, 12.12), (3.59, 10.65),
    (3.00, 9.25), (1.22, 8.95), (1.22, 7.05), (3.00, 6.75), (3.59, 5.35), (2.53, 3.88), (3.88, 2.53), (5.35, 3.59),
];

/// Points on a circle arc, angles in degrees, measured clockwise on screen from 3 o'clock. `a1` may be below `a0`.
fn arc(c: (f32, f32), r: f32, a0: f32, a1: f32) -> Vec<(f32, f32)> {
    let steps = (((a1 - a0).abs() / 12.0).ceil() as usize).max(2);
    (0..=steps)
        .map(|i| {
            let a = (a0 + (a1 - a0) * i as f32 / steps as f32).to_radians();
            (c.0 + r * a.cos(), c.1 + r * a.sin())
        })
        .collect()
}

/// A capsule outline (a chain link): centre, length, width, angle in degrees.
fn capsule(c: (f32, f32), len: f32, w: f32, deg: f32) -> Vec<(f32, f32)> {
    let (r, h) = (w / 2.0, len / 2.0 - w / 2.0);
    let mut p = arc((h, 0.0), r, -90.0, 90.0);
    p.extend(arc((-h, 0.0), r, 90.0, 270.0));
    p.push(p[0]);
    let (s, co) = deg.to_radians().sin_cos();
    p.into_iter().map(|(x, y)| (c.0 + x * co - y * s, c.1 + x * s + y * co)).collect()
}

/// Draw `icon` centred on `c`, `size` points square (the grid is 16, so 16 draws it 1:1).
pub fn draw(p: &Painter, c: Pos2, size: f32, icon: Icon, col: Color32) {
    let k = size / 16.0;
    let o = c - vec2(8.0, 8.0) * k;
    let pt = |x: f32, y: f32| o + vec2(x, y) * k;
    let st = Stroke::new(1.5, col);
    let line = |pts: &[(f32, f32)]| {
        let v: Vec<Pos2> = pts.iter().map(|&(x, y)| pt(x, y)).collect();
        p.add(PathShape::line(v, st));
    };
    let circle = |cx: f32, cy: f32, r: f32| {
        p.circle_stroke(pt(cx, cy), r * k, st);
    };
    let fill_poly = |pts: &[(f32, f32)]| {
        let v: Vec<Pos2> = pts.iter().map(|&(x, y)| pt(x, y)).collect();
        p.add(PathShape::convex_polygon(v, col, Stroke::new(1.2, col)));
    };
    let bar = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        p.rect_filled(Rect::from_min_max(pt(x0, y0), pt(x1, y1)), r * k, col);
    };
    match icon {
        Icon::Pause => {
            bar(4.2, 3.0, 6.9, 13.0, 0.9);
            bar(9.1, 3.0, 11.8, 13.0, 0.9);
        }
        Icon::Play => fill_poly(&[(5.3, 3.9), (12.2, 8.0), (5.3, 12.1)]),
        Icon::Retry => {
            line(&arc((8.0, 8.3), 5.0, -41.0, 270.0));
            line(&[(6.3, 1.5), (8.1, 3.3), (6.3, 5.1)]);
        }
        Icon::Open => {
            let mut v = vec![(7.0, 2.8), (4.6, 2.8)];
            v.extend(arc((4.6, 4.6), 1.8, -90.0, -180.0));
            v.extend(arc((4.6, 11.4), 1.8, 180.0, 90.0));
            v.extend(arc((11.4, 11.4), 1.8, 90.0, 0.0));
            v.push((13.2, 9.0));
            line(&v);
            line(&[(8.0, 8.0), (13.0, 3.0)]);
            line(&[(9.4, 3.0), (13.0, 3.0), (13.0, 6.6)]);
        }
        Icon::Cancel => {
            circle(8.0, 8.0, 6.5);
            line(&[(5.9, 5.9), (10.1, 10.1)]);
            line(&[(10.1, 5.9), (5.9, 10.1)]);
        }
        Icon::Trash => {
            line(&[(2.8, 4.3), (13.2, 4.3)]);
            let mut h = vec![(6.2, 4.3), (6.2, 3.1)];
            h.extend(arc((7.0, 3.1), 0.8, 180.0, 270.0));
            h.extend(arc((9.0, 3.1), 0.8, 270.0, 360.0));
            h.push((9.8, 4.3));
            line(&h);
            let mut b = vec![(4.2, 4.3), (4.8, 12.8)];
            b.extend(arc((5.8, 12.8), 1.0, 180.0, 90.0));
            b.extend(arc((10.2, 12.8), 1.0, 90.0, 0.0));
            b.push((11.8, 4.3));
            line(&b);
            line(&[(6.8, 6.8), (6.8, 11.3)]);
            line(&[(9.2, 6.8), (9.2, 11.3)]);
        }
        Icon::Reveal => {
            circle(8.0, 8.0, 6.5);
            circle(7.4, 7.4, 2.4);
            line(&[(9.2, 9.2), (11.1, 11.1)]);
        }
        Icon::Redownload => {
            circle(8.0, 8.0, 6.5);
            line(&[(8.0, 4.7), (8.0, 11.1)]);
            line(&[(5.4, 8.6), (8.0, 11.2), (10.6, 8.6)]);
        }
        Icon::Remove => {
            circle(8.0, 8.0, 6.5);
            line(&[(5.2, 8.0), (10.8, 8.0)]);
        }
        Icon::NewLink => {
            line(&capsule((5.0, 10.9), 5.8, 3.4, -45.0));
            line(&capsule((8.2, 7.7), 5.8, 3.4, -45.0));
            line(&[(12.6, 1.4), (12.6, 6.0)]);
            line(&[(10.3, 3.7), (14.9, 3.7)]);
        }
        Icon::More => {
            for x in [3.4, 8.0, 12.6] {
                p.circle_filled(pt(x, 8.0), 1.25 * k, col);
            }
        }
        Icon::Plus => {
            line(&[(8.0, 3.0), (8.0, 13.0)]);
            line(&[(3.0, 8.0), (13.0, 8.0)]);
        }
        Icon::PauseAll => {
            circle(8.0, 8.0, 6.5);
            line(&[(6.5, 5.6), (6.5, 10.4)]);
            line(&[(9.5, 5.6), (9.5, 10.4)]);
        }
        Icon::ResumeAll => {
            circle(8.0, 8.0, 6.5);
            fill_poly(&[(6.9, 5.9), (10.6, 8.0), (6.9, 10.1)]);
        }
        Icon::Gear => {
            let mut v: Vec<(f32, f32)> = GEAR.to_vec();
            v.push(GEAR[0]);
            p.add(PathShape::line(v.iter().map(|&(x, y)| pt(x, y)).collect(), Stroke::new(1.35, col)));
            circle(8.0, 8.0, 2.2);
        }
    }
}

/// How big the glyph is drawn inside a button of `button` size: 16 points in a 28 point button.
pub fn glyph_size(button: Vec2) -> f32 {
    if button.y >= 28.0 { 16.0 } else { 14.0 }
}
