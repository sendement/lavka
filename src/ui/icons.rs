//! Icons of the panel: Lucide (ISC, see assets/icons/LICENSE), drawn white
//! and tinted.

use egui::{Color32, Painter, Pos2, Rect, TextureHandle, TextureOptions, pos2, vec2};

macro_rules! icons {
    ($($name:ident $file:literal)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Ic { $($name),* }
        const SVG: &[&str] = &[$(include_str!(concat!("../../assets/icons/", $file, ".svg"))),*];
    };
}

icons! {
    Home "layout-grid" Updates "circle-arrow-up" Installed "package-check" Basket "shopping-basket" Work "download"
    Settings "settings" Search "search" Back "arrow-left" Games "gamepad-2" Emulators "joystick" Web "globe"
    Talk "message-circle" Films "clapperboard" Paint "palette" Office "file-text" Code "code-xml" Files "folder-lock"
    System "wrench" Learn "graduation-cap" Fold "chevron-up" Clean "brush-cleaning"
}

/// In the order of `picks::SHELVES`.
pub const SHELVES: [Ic; 11] = [Ic::Games, Ic::Emulators, Ic::Web, Ic::Talk, Ic::Films, Ic::Paint, Ic::Office, Ic::Code, Ic::Files, Ic::System, Ic::Learn];

pub fn icon(p: &Painter, c: Pos2, size: f32, i: Ic, color: Color32) {
    let px = (size * p.ctx().pixels_per_point()).round().max(8.0) as u32;
    let id = egui::Id::new(("lucide", i as usize, px));
    let tex: Option<TextureHandle> = p.ctx().data(|d| d.get_temp(id));
    let tex = tex.or_else(|| {
        let img = crate::images::svg(SVG[i as usize].replace("currentColor", "#fff").as_bytes(), px)?;
        let t = p.ctx().load_texture("lucide", img, TextureOptions::LINEAR);
        p.ctx().data_mut(|d| d.insert_temp(id, t.clone()));
        Some(t)
    });
    if let Some(t) = tex {
        p.image(t.id(), Rect::from_center_size(c, vec2(size, size)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), color);
    }
}

#[test]
fn all_are_drawn() {
    assert_eq!(SHELVES.len(), crate::picks::SHELVES.len());
    for s in SVG {
        let img = crate::images::svg(s.replace("currentColor", "#fff").as_bytes(), 24).expect("an icon");
        assert!(img.pixels.iter().any(|c| c.a() > 200));
    }
}
