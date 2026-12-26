//! Drawing helpers: texts that fit, buttons, bars, a program's icon.

use std::sync::Arc;

use egui::text::{LayoutJob, TextWrapping};
use egui::{Align2, Color32, FontId, Galley, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};

pub const BACK: Color32 = Color32::from_rgb(19, 19, 21);
/// Where the content lies, and windows over it.
pub const BAR: Color32 = Color32::from_rgb(28, 28, 31);
pub const CARD: Color32 = Color32::from_rgb(38, 38, 42);
pub const CARD_ON: Color32 = Color32::from_rgb(52, 52, 58);

/// Two of each, for what goes from one to the other (orange is Lavka's own,
/// the rest as in Lenta).
pub const ACCENTS: [(Color32, Color32); 6] = [
    (Color32::from_rgb(255, 146, 50), Color32::from_rgb(236, 92, 74)),
    (Color32::from_rgb(26, 159, 255), Color32::from_rgb(26, 88, 214)),
    (Color32::from_rgb(61, 224, 176), Color32::from_rgb(18, 132, 140)),
    (Color32::from_rgb(176, 92, 255), Color32::from_rgb(96, 70, 224)),
    (Color32::from_rgb(255, 95, 143), Color32::from_rgb(190, 50, 120)),
    (Color32::from_rgb(150, 160, 178), Color32::from_rgb(96, 106, 126)),
];

static CHOSEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub fn set_accent(n: usize) {
    CHOSEN.store(n.min(ACCENTS.len() - 1), std::sync::atomic::Ordering::Relaxed);
}

pub fn accent() -> Color32 {
    ACCENTS[CHOSEN.load(std::sync::atomic::Ordering::Relaxed)].0
}

pub fn accent2() -> Color32 {
    ACCENTS[CHOSEN.load(std::sync::atomic::Ordering::Relaxed)].1
}

/// The accent for words and small pictures on the dark.
pub fn bright() -> Color32 {
    mix(accent(), Color32::WHITE, 0.18)
}

/// A colour with a share of the accent in it.
pub fn tint(c: Color32, share: f32) -> Color32 {
    mix(c, mix(accent(), accent2(), 0.35), share * 0.85)
}

pub fn card_fill(on: bool, hover: bool) -> Color32 {
    if on { tint(CARD, 0.24) } else if hover { CARD_ON } else { CARD }
}

pub const GOOD: Color32 = Color32::from_rgb(92, 205, 138);
pub const BAD: Color32 = Color32::from_rgb(255, 118, 118);
pub const TEXT: Color32 = Color32::from_rgb(236, 236, 239);
pub const DIM: Color32 = Color32::from_rgb(163, 163, 171);

/// Laid out within `w`, at most so many lines, "…" where it was cut.
pub fn lay(p: &Painter, s: &str, size: f32, color: Color32, w: f32, rows: usize) -> Arc<Galley> {
    let mut job = LayoutJob::simple(s.to_owned(), FontId::proportional(size), color, w.max(1.0));
    job.wrap = TextWrapping { max_width: w.max(1.0), max_rows: rows, break_anywhere: rows == 1, overflow_character: Some('…') };
    p.layout_job(job)
}

/// Written from its top left corner; its size.
pub fn text(p: &Painter, at: Pos2, s: &str, size: f32, color: Color32, w: f32, rows: usize) -> egui::Vec2 {
    let g = lay(p, s, size, color, w, rows);
    let r = g.size();
    p.galley(at, g, color);
    r
}

/// One line in the middle of a height, from the left; its width.
pub fn line(p: &Painter, left: Pos2, s: &str, size: f32, color: Color32, w: f32) -> f32 {
    let g = lay(p, s, size, color, w, 1);
    let r = g.size();
    p.galley(pos2(left.x, left.y - r.y / 2.0), g, color);
    r.x
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t.clamp(0.0, 1.0)) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// Filled from the one colour to the other, left to right.
pub fn gradient(p: &Painter, r: Rect, round: f32, a: Color32, b: Color32) {
    use std::f32::consts::FRAC_PI_2;
    let rad = round.min(r.width() / 2.0).min(r.height() / 2.0).max(0.0);
    let corners = [
        (pos2(r.right() - rad, r.bottom() - rad), 0.0),
        (pos2(r.left() + rad, r.bottom() - rad), FRAC_PI_2),
        (pos2(r.left() + rad, r.top() + rad), 2.0 * FRAC_PI_2),
        (pos2(r.right() - rad, r.top() + rad), 3.0 * FRAC_PI_2),
    ];
    let color = |x: f32| mix(a, b, (x - r.left()) / r.width().max(1.0));
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(r.center(), color(r.center().x));
    let mut edge = Vec::new();
    for (c, from) in corners {
        for k in 0..=8 {
            let v = egui::Vec2::angled(from + FRAC_PI_2 * k as f32 / 8.0);
            edge.push((c + v * rad, v));
        }
    }
    edge.iter().for_each(|(q, _)| mesh.colored_vertex(*q, color(q.x)));
    // A pixel of nothing around: a smooth edge.
    edge.iter().for_each(|(q, v)| mesh.colored_vertex(*q + *v, Color32::TRANSPARENT));
    let n = edge.len() as u32;
    for i in 0..n {
        let j = (i + 1) % n;
        mesh.add_triangle(0, 1 + i, 1 + j);
        mesh.add_triangle(1 + i, 1 + n + i, 1 + n + j);
        mesh.add_triangle(1 + i, 1 + n + j, 1 + j);
    }
    p.add(mesh);
}

pub fn focus(p: &Painter, r: Rect, round: f32) {
    p.rect_stroke(r, round, Stroke::new(2.0, bright()), StrokeKind::Inside);
}

/// How wide a button with this text is.
pub fn button_width(p: &Painter, s: &str) -> f32 {
    (lay(p, s, 17.0, TEXT, 600.0, 1).size().x + 44.0).max(110.0)
}

/// `strong`: the one to press most likely.
pub fn button(p: &Painter, r: Rect, s: &str, strong: bool, on: bool, hover: bool) {
    if strong {
        gradient(p, r, 10.0, accent(), accent2());
    } else {
        p.rect_filled(r, 10.0, card_fill(on, hover));
    }
    let g = lay(p, s, 17.0, if strong { Color32::WHITE } else { TEXT }, r.width() - 16.0, 1);
    p.galley(r.center() - g.size() / 2.0, g, TEXT);
    if on && strong {
        // Its own colour would not be seen on it.
        p.rect_stroke(r, 10.0, Stroke::new(2.5, Color32::WHITE), StrokeKind::Inside);
    } else if on {
        focus(p, r, 10.0);
    }
}

pub fn progress(p: &Painter, r: Rect, part: Option<f32>, time: f64) {
    p.rect_filled(r, r.height() / 2.0, Color32::from_white_alpha(26));
    let bar = match part {
        Some(f) => Rect::from_min_size(r.min, vec2((r.width() * f).max(r.height()), r.height())),
        // Getting ready: a piece runs to and fro.
        None => {
            let w = r.width() * 0.25;
            let x = (time * 1.6).sin() as f32 * 0.5 + 0.5;
            Rect::from_min_size(pos2(r.left() + x * (r.width() - w), r.top()), vec2(w, r.height()))
        }
    };
    gradient(p, bar, r.height() / 2.0, accent(), accent2());
}

/// Where a program has no icon: its first letter on a colour of its own.
pub fn letter(p: &Painter, r: Rect, name: &str, id: &str) {
    let h = id.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    let hue = |d: f32| egui::ecolor::Hsva::new((h % 360) as f32 / 360.0 + d, 0.55, 0.72, 1.0).into();
    gradient(p, r, r.width() * 0.24, hue(0.0), hue(0.09));
    let c: String = name.chars().find(|c| c.is_alphanumeric()).unwrap_or('?').to_uppercase().collect();
    p.text(r.center(), Align2::CENTER_CENTER, c, FontId::proportional(r.height() * 0.52), Color32::WHITE);
}

pub fn tick(p: &Painter, c: Pos2, size: f32, color: Color32) {
    p.circle_filled(c, size, color);
    let s = Stroke::new(size * 0.26, BACK);
    let (a, b, d) = (c + vec2(-0.42, 0.02) * size, c + vec2(-0.1, 0.36) * size, c + vec2(0.46, -0.32) * size);
    p.line_segment([a, b], s);
    p.line_segment([b, d], s);
}
