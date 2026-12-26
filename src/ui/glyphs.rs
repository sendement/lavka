//! The buttons' pictures for the hints (from Lenta, MIT, same author).

use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, vec2};

use crate::input::PadKind;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Btn {
    A,
    B,
    X,
    Y,
    LB,
    #[allow(dead_code)]
    LT,
    View,
    Menu,
    Dpad,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Glyphs {
    Pad(PadKind),
    Keys,
}

fn key_name(b: Btn) -> &'static str {
    match b {
        Btn::A => "Enter",
        Btn::B => "Esc",
        Btn::X => "Ins",
        Btn::Y => "Ctrl+F",
        Btn::LB => "Tab",
        Btn::LT => "PgUp / PgDn",
        Btn::View => "View",
        Btn::Menu => "F2",
        Btn::Dpad => "↑↓←→",
    }
}

/// The button's glyph, `h` tall, from `left`; returns its width.
pub fn glyph(p: &Painter, left: Pos2, h: f32, b: Btn, g: Glyphs) -> f32 {
    let text = Color32::from_gray(235);
    let dark = Color32::from_rgba_unmultiplied(255, 255, 255, 34);
    let pill = |label: &str, p: &Painter| -> f32 {
        let font = FontId::proportional(h * 0.5);
        let w = p
            .layout_no_wrap(label.to_string(), font.clone(), text)
            .size()
            .x
            + h * 0.6;
        let w = w.max(h);
        let r = Rect::from_min_size(left, vec2(w, h));
        p.rect(
            r,
            h * 0.3,
            dark,
            Stroke::new(1.0, Color32::from_gray(150)),
            StrokeKind::Inside,
        );
        p.text(r.center(), Align2::CENTER_CENTER, label, font, text);
        w
    };
    let face = |p: &Painter, fill: Color32| -> Pos2 {
        let c = left + vec2(h / 2.0, h / 2.0);
        p.circle_filled(c, h / 2.0, fill);
        c
    };
    match g {
        Glyphs::Keys => pill(key_name(b), p),
        Glyphs::Pad(kind) => match b {
            Btn::A | Btn::B | Btn::X | Btn::Y => {
                match kind {
                    PadKind::Xbox => {
                        let (fill, l) = match b {
                            Btn::A => (Color32::from_rgb(0x3d, 0xa0, 0x4a), "A"),
                            Btn::B => (Color32::from_rgb(0xd0, 0x3b, 0x3b), "B"),
                            Btn::X => (Color32::from_rgb(0x2f, 0x6f, 0xd6), "X"),
                            _ => (Color32::from_rgb(0xe0, 0xb0, 0x2a), "Y"),
                        };
                        let c = face(p, fill);
                        p.text(
                            c,
                            Align2::CENTER_CENTER,
                            l,
                            FontId::proportional(h * 0.58),
                            Color32::WHITE,
                        );
                    }
                    PadKind::PlayStation => {
                        let c = face(p, Color32::from_gray(30));
                        let r = h * 0.24;
                        let st = |col: Color32| Stroke::new(h * 0.08, col);
                        match b {
                            Btn::A => {
                                let s = st(Color32::from_rgb(0x8f, 0xa8, 0xff));
                                p.line_segment([c + vec2(-r, -r), c + vec2(r, r)], s);
                                p.line_segment([c + vec2(-r, r), c + vec2(r, -r)], s);
                            }
                            Btn::B => {
                                p.circle_stroke(c, r, st(Color32::from_rgb(0xff, 0x6b, 0x6b)));
                            }
                            Btn::X => {
                                p.rect_stroke(
                                    Rect::from_center_size(c, Vec2::splat(r * 1.8)),
                                    0.0,
                                    st(Color32::from_rgb(0xf0, 0x8c, 0xd0)),
                                    StrokeKind::Middle,
                                );
                            }
                            _ => {
                                let pts = vec![
                                    c + vec2(0.0, -r * 1.05),
                                    c + vec2(r * 1.0, r * 0.75),
                                    c + vec2(-r * 1.0, r * 0.75),
                                ];
                                p.add(Shape::closed_line(
                                    pts,
                                    st(Color32::from_rgb(0x4f, 0xd6, 0xb4)),
                                ));
                            }
                        }
                    }
                }
                h
            }
            Btn::LB | Btn::LT => {
                let l = match (kind, b) {
                    (PadKind::PlayStation, Btn::LB) => "L1 / R1",
                    (PadKind::PlayStation, Btn::LT) => "L2 / R2",
                    (PadKind::PlayStation, _) => "R2",
                    (_, Btn::LB) => "LB / RB",
                    (_, Btn::LT) => "LT / RT",
                    _ => "RT",
                };
                pill(l, p)
            }
            Btn::View | Btn::Menu => {
                let w = h * 1.3;
                let r = Rect::from_min_size(left, vec2(w, h));
                p.rect(
                    r,
                    h * 0.5,
                    dark,
                    Stroke::new(1.0, Color32::from_gray(150)),
                    StrokeKind::Inside,
                );
                let c = r.center();
                let s = Stroke::new(h * 0.07, text);
                if b == Btn::Menu {
                    for k in [-1.0, 0.0, 1.0] {
                        p.line_segment(
                            [
                                c + vec2(-h * 0.22, k * h * 0.15),
                                c + vec2(h * 0.22, k * h * 0.15),
                            ],
                            s,
                        );
                    }
                } else {
                    let a = Rect::from_center_size(
                        c + vec2(-h * 0.06, -h * 0.06),
                        Vec2::splat(h * 0.3),
                    );
                    p.rect_stroke(a, 1.0, s, StrokeKind::Middle);
                    p.rect_stroke(
                        a.translate(vec2(h * 0.13, h * 0.13)),
                        1.0,
                        s,
                        StrokeKind::Middle,
                    );
                }
                w
            }
            Btn::Dpad => {
                let c = left + vec2(h / 2.0, h / 2.0);
                let a = h * 0.17;
                let l = h * 0.48;
                let fill = Color32::from_gray(210);
                p.rect_filled(Rect::from_center_size(c, vec2(2.0 * a, 2.0 * l)), 2.0, fill);
                p.rect_filled(Rect::from_center_size(c, vec2(2.0 * l, 2.0 * a)), 2.0, fill);
                h
            }
        },
    }
}
