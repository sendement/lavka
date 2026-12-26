//! Screens in rows: what is newer, and the settings.

use egui::{Align2, Color32, FontId, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::draw::*;
use super::{PAD, Scroll};
use crate::app::{App, Set};
use crate::i18n::{count, t};

impl App {
    /// A section's name and its main button; true when that is pressed.
    pub(super) fn heading(&mut self, ui: &mut Ui, area: Rect, title: &str, what: Option<(&str, bool, bool)>) -> bool {
        let p = ui.painter().clone();
        let y = area.top() + 36.0;
        let Some((s, strong, on)) = what else {
            line(&p, pos2(area.left() + PAD, y), title, 23.0, TEXT, area.width() - 2.0 * PAD);
            return false;
        };
        let w = button_width(&p, s);
        let b = Rect::from_min_size(pos2(area.right() - PAD - w, y - 21.0), vec2(w, 42.0));
        line(&p, pos2(area.left() + PAD, y), title, 23.0, TEXT, b.left() - area.left() - PAD - 12.0);
        let resp = ui.interact(b, Id::new("main"), Sense::click());
        button(&p, b, s, strong, on, resp.hovered());
        if resp.clicked() {
            self.by_pad = false;
        }
        resp.clicked()
    }

    pub(super) fn updates_view(&mut self, ui: &mut Ui, area: Rect, sel: &mut Option<usize>, down: &mut Scroll) -> Option<String> {
        let ups = self.ups();
        let what = if self.newer() > 0 {
            t("Update all", "Обновить всё")
        } else if self.checking > 0 {
            t("Looking…", "Ищу…")
        } else {
            t("Look again", "Проверить")
        };
        let title = if ups.is_empty() { t("Updates", "Обновления").to_owned() } else { format!("{}  ·  {}", t("Updates", "Обновления"), ups.len()) };
        if self.heading(ui, area, &title, Some((what, self.newer() > 0, sel.is_none() && self.side.is_none()))) {
            *sel = None;
            self.ask_updates();
        }
        let rest = Rect::from_min_max(pos2(area.left(), area.top() + 70.0), area.max);
        let p = ui.painter().with_clip_rect(rest);
        if ups.is_empty() {
            let s = if self.checking > 0 { t("Asking the stores…", "Спрашиваю магазины…") } else { t("Everything is up to date", "Всё свежее") };
            let g = lay(&p, s, 19.0, DIM, rest.width() - 2.0 * PAD, 2);
            p.galley(pos2(rest.center().x - g.size().x / 2.0, rest.top() + rest.height() * 0.3), g, DIM);
            return None;
        }
        *sel = sel.map(|s| s.min(ups.len() - 1));
        let h = 58.0;
        Self::drag(ui, rest, down);
        let at = sel.unwrap_or(0) as f32 * h;
        down.show(at, at + h, rest.height() - 12.0);
        if down.step(ups.len() as f32 * h + 12.0 - rest.height(), ui.input(|i| i.stable_dt).min(0.05)) {
            ui.ctx().request_repaint();
        }
        let mut opened = None;
        let first = (down.at / h) as usize;
        for (i, u) in ups.iter().enumerate().skip(first) {
            let y = rest.top() + 4.0 + i as f32 * h - down.at;
            if y > rest.bottom() {
                break;
            }
            let r = Rect::from_min_size(pos2(rest.left() + PAD, y), vec2(rest.width() - 2.0 * PAD, h - 6.0));
            let on = *sel == Some(i) && self.side.is_none();
            let resp = ui.interact(r.intersect(rest), Id::new(("up", i)), Sense::click());
            p.rect_filled(r, 10.0, card_fill(on, resp.hovered()));
            let icon = Rect::from_min_size(r.min + vec2(10.0, 8.0), vec2(36.0, 36.0));
            match &u.id {
                Some(id) => self.icon(&p, icon, id),
                None => letter(&p, icon, &u.name, &u.name),
            }
            let versions = if u.from.is_empty() { u.to.clone() } else { format!("{}  →  {}", u.from, u.to) };
            let half = r.width() * 0.46;
            line(&p, pos2(icon.right() + 14.0, r.center().y), &u.name, 16.5, TEXT, half - 70.0);
            line(&p, pos2(r.left() + half, r.center().y), &versions, 14.5, DIM, r.width() - half - 90.0);
            p.text(pos2(r.right() - 16.0, r.center().y), Align2::RIGHT_CENTER, u.source.name(), FontId::proportional(13.0), DIM);
            if on {
                focus(&p, r, 10.0);
            }
            if resp.clicked() {
                self.by_pad = false;
                *sel = Some(i);
                opened = u.id.clone();
            }
        }
        opened
    }

    pub(super) fn settings(&mut self, ui: &mut Ui, area: Rect, sel: &mut usize, down: &mut Scroll) {
        self.heading(ui, area, t("Settings", "Настройки"), None);
        let rest = Rect::from_min_max(pos2(area.left(), area.top() + 70.0), area.max);
        let p = ui.painter().with_clip_rect(rest);
        let rows = self.sets();
        let h = 70.0;
        *sel = (*sel).min(rows.len() - 1);
        Self::drag(ui, rest, down);
        down.show(*sel as f32 * h, (*sel + 1) as f32 * h, rest.height());
        if down.step(rows.len() as f32 * h + 90.0 - rest.height(), ui.input(|i| i.stable_dt).min(0.05)) {
            ui.ctx().request_repaint();
        }
        let w = (rest.width() - 2.0 * PAD).min(900.0);
        let mut chosen = None;
        for (i, (set, at)) in rows.iter().enumerate() {
            let r = Rect::from_min_size(pos2(rest.left() + PAD, rest.top() + 4.0 + i as f32 * h - down.at), vec2(w, h - 10.0));
            if !r.intersects(rest) {
                continue;
            }
            let on = *sel == i && self.side.is_none();
            p.rect_filled(r, 10.0, card_fill(on, false));
            if on {
                focus(&p, r, 10.0);
            }
            let names = set.values();
            let size = 15.0;
            // From the right: all there is to choose from.
            let widths: Vec<f32> = names.iter().map(|n| if *set == Set::Accent { 34.0 } else { lay(&p, n, size, TEXT, 260.0, 1).size().x + 26.0 }).collect();
            let whole: f32 = widths.iter().sum();
            let mut x = r.right() - 14.0 - whole;
            line(&p, pos2(r.left() + 18.0, r.center().y), set.title(), 17.0, TEXT, x - r.left() - 30.0);
            let strip = Rect::from_min_size(pos2(x, r.center().y - 17.0), vec2(whole, 34.0));
            if *set != Set::Accent {
                p.rect_filled(strip, 9.0, BACK);
            }
            for (k, (name, cw)) in names.iter().zip(&widths).enumerate() {
                let c = Rect::from_min_size(pos2(x, strip.top()), vec2(*cw, 34.0));
                x += cw;
                let resp = ui.interact(c.intersect(rest), Id::new(("set", i, k)), Sense::click());
                if *set == Set::Accent {
                    p.circle_filled(c.center(), 11.0, ACCENTS[k].0);
                    if *at == k {
                        p.circle_stroke(c.center(), 14.5, Stroke::new(2.0, TEXT));
                    }
                } else {
                    if *at == k && names.len() > 1 {
                        p.rect_filled(c.shrink(2.0), 8.0, tint(CARD, 0.5));
                        p.rect_stroke(c.shrink(2.0), 8.0, Stroke::new(1.0, accent()), StrokeKind::Inside);
                    } else if resp.hovered() {
                        p.rect_filled(c.shrink(2.0), 8.0, CARD_ON);
                    }
                    let g = lay(&p, name, size, if *at == k { TEXT } else { DIM }, 260.0, 1);
                    p.galley(c.center() - g.size() / 2.0, g, Color32::WHITE);
                }
                if resp.clicked() {
                    self.by_pad = false;
                    *sel = i;
                    chosen = Some((*set, k));
                }
            }
        }
        let y = rest.top() + rows.len() as f32 * h + 14.0 - down.at;
        let s = self.stores.unwrap_or_default();
        let mut from: Vec<&str> = [(s.pacman, "pacman"), (s.pacman && self.aur.is_some(), "AUR"), (s.nix, "Nix"), (s.flatpak, "Flatpak")].iter().filter(|x| x.0).map(|x| x.1).collect();
        if from.is_empty() {
            from.push("—");
        }
        let n = self.cat.as_ref().map_or(0, |c| c.all.iter().filter(|p| p.program).count());
        let about = format!("Lavka {}  ·  {}: {}  ·  {}", env!("CARGO_PKG_VERSION"), t("takes from", "берёт из"), from.join(", "), count(n, ("program", "programs"), ("программа", "программы", "программ")));
        text(&p, pos2(rest.left() + PAD + 4.0, y), &about, 14.5, DIM, w, 2);
        if let Some((set, k)) = chosen {
            self.set_to(set, k);
        }
    }
}
