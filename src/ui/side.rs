//! The panel at the left: sections, the shelves as categories, settings at
//! the bottom. In a narrow window only icons, until it is in use.

use egui::{Align2, Color32, FontId, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::draw::*;
use super::icons::{self, Ic, icon};
use crate::app::{App, BASKET, HOME, INSTALLED, Job, SETTINGS, Side, State, UPDATES, WORK};
use crate::i18n::t;
use crate::picks;

pub const FOLDED: f32 = 68.0;
pub const WIDE: f32 = 236.0;
const ROW: f32 = 42.0;
const STEP: f32 = ROW + 4.0;
const LOW: f32 = 35.0;

pub fn title(tab: usize) -> &'static str {
    match tab {
        HOME => t("Shelves", "Подборки"),
        UPDATES => t("Updates", "Обновления"),
        INSTALLED => t("Installed", "Установлено"),
        BASKET => t("Basket", "Корзина"),
        WORK => t("Progress", "Ход работ"),
        SETTINGS => t("Settings", "Настройки"),
        _ => t("Search", "Поиск"),
    }
}

impl App {
    /// The room it takes from the rest.
    pub(super) fn side_room(&self, all: Rect) -> f32 {
        let wide = match self.cfg.side {
            1 => true,
            2 => false,
            _ => all.width() >= 1080.0,
        };
        if wide { WIDE } else { FOLDED }
    }

    pub(super) fn side_panel(&mut self, ui: &mut Ui, all: Rect) {
        let room = self.side_room(all);
        let id = Id::new("side");
        // Folded, it opens over the rest while it is in use.
        let was = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
        let over = Rect::from_min_size(all.min, vec2(if was { WIDE } else { room }, all.height()));
        let hovered = !self.by_pad && ui.rect_contains_pointer(over) && ui.input(|i| i.pointer.has_pointer() && !i.any_touches());
        let open = room == WIDE || self.side.is_some() || hovered && self.ask.is_none();
        ui.data_mut(|d| d.insert_temp(id, open));
        let k = if room == WIDE { 1.0 } else { ui.ctx().animate_bool_with_time(id.with("k"), open, 0.14) };
        let w = FOLDED + (WIDE - FOLDED) * k;
        let r = Rect::from_min_size(all.min, vec2(w, all.height()));
        let p = ui.painter_at(r);
        p.rect_filled(r, 0.0, if room == WIDE { BACK } else { mix(BACK, BAR, k) });
        if room != WIDE && k > 0.0 {
            // Over the rest: apart from it.
            p.line_segment([r.right_top(), r.right_bottom()], Stroke::new(2.0, CARD));
            ui.interact(r, id.with("back"), Sense::click());
        }
        let words = ((k - 0.4) / 0.6).clamp(0.0, 1.0);
        // The mark.
        let mark = Rect::from_center_size(pos2(r.left() + FOLDED / 2.0, r.top() + 33.0), vec2(30.0, 30.0));
        gradient(&p, mark, 8.0, accent(), accent2());
        icon(&p, mark.center(), 19.0, Ic::Basket, Color32::WHITE);
        p.text(pos2(mark.right() + 12.0, mark.center().y), Align2::LEFT_CENTER, "Lavka", FontId::proportional(21.0), TEXT.gamma_multiply(words));

        let items = self.side_items();
        let now = self.side_now();
        let main = items.iter().filter(|i| matches!(i, Side::Tab(n) if *n != SETTINGS)).count();
        let shelves = items.len() - main - 1;
        let top = r.top() + 70.0;
        let bottom = r.bottom() - ROW - 14.0;
        let head = if shelves > 0 { 34.0 } else { 0.0 };
        // The shelves scroll when the window is low; the rest stays.
        let from = top + main as f32 * STEP + head;
        let view = Rect::from_min_max(pos2(r.left(), from), pos2(r.right(), bottom - 8.0));
        let most = (shelves as f32 * LOW - view.height()).max(0.0);
        let sel = self.side.or_else(|| items.iter().position(|i| *i == now));
        if let Some(s) = sel.filter(|s| self.side_seen != Some(*s) && *s >= main && *s + 1 < items.len()) {
            let y = (s - main) as f32 * LOW;
            self.side_scroll = self.side_scroll.clamp((y + LOW - view.height()).max(0.0), y.max(0.0));
        }
        self.side_seen = sel;
        if ui.rect_contains_pointer(view) {
            self.side_scroll -= ui.input(|i| i.smooth_scroll_delta.y);
        }
        self.side_scroll = self.side_scroll.clamp(0.0, most);
        if shelves > 0 {
            let y = from - 13.0;
            if words > 0.0 {
                p.text(pos2(r.left() + 20.0, y), Align2::LEFT_CENTER, t("Categories", "Категории"), FontId::proportional(13.5), DIM.gamma_multiply(words * 0.8));
            }
            if words < 1.0 {
                p.line_segment([pos2(r.left() + 20.0, y), pos2(r.left() + FOLDED - 20.0, y)], Stroke::new(1.0, CARD_ON.gamma_multiply(1.0 - words)));
            }
        }
        let mut pressed = None;
        for (i, it) in items.iter().enumerate() {
            let (y, h, clip) = match it {
                Side::Tab(SETTINGS) => (bottom, ROW, r),
                Side::Tab(_) => (top + i as f32 * STEP, ROW, r),
                Side::Shelf(_) => (from + (i - main) as f32 * LOW - self.side_scroll, LOW - 3.0, view),
            };
            let b = Rect::from_min_size(pos2(r.left() + 10.0, y), vec2(w - 20.0, h));
            if !clip.intersects(b) {
                continue;
            }
            let p = p.with_clip_rect(clip.expand2(vec2(0.0, 2.0)));
            let resp = ui.interact(b.intersect(clip), id.with(i), Sense::click());
            let (on, focused) = (*it == now, self.side == Some(i));
            if on {
                p.rect_filled(b, 10.0, tint(BACK, 0.30));
            } else if resp.hovered() {
                p.rect_filled(b, 10.0, BAR);
            }
            if focused {
                p.rect_stroke(b, 10.0, Stroke::new(2.0, accent()), StrokeKind::Inside);
            }
            let color = if on || focused { TEXT } else { DIM };
            let (pic, name, size) = match it {
                Side::Tab(n) => (pic(*n), title(*n), 17.0),
                Side::Shelf(n) => (icons::SHELVES[*n], picks::SHELVES[*n].title(), 15.0),
            };
            icon(&p, pos2(r.left() + FOLDED / 2.0, b.center().y), size + 3.5, pic, if on { bright() } else { color });
            let mark = self.side_mark(*it);
            if words > 0.0 {
                line(&p, pos2(r.left() + FOLDED - 8.0, b.center().y), name, size, color.gamma_multiply(words), WIDE - FOLDED - 14.0 - if mark > 0 { 34.0 } else { 0.0 });
            }
            if mark > 0 {
                let s = mark.to_string();
                let wide = 22.0 + (s.len() as f32 - 1.0) * 6.0;
                // Folded: over the icon's corner.
                let c = pos2(egui::lerp(r.left() + FOLDED / 2.0 + 13.0..=b.right() - 8.0 - wide / 2.0, k), b.center().y - 10.0 * (1.0 - k));
                let z = egui::lerp(0.72..=1.0, k);
                let fill = if *it == Side::Tab(UPDATES) { GOOD } else { bright() };
                p.rect_filled(Rect::from_center_size(c, vec2(wide, 21.0) * z), 11.0 * z, fill);
                p.text(c, Align2::CENTER_CENTER, s, FontId::proportional(13.0 * z), BACK);
            }
            if resp.clicked() {
                pressed = Some(*it);
            }
        }
        for (more, y) in [(self.side_scroll > 1.0, view.top()), (self.side_scroll < most - 1.0, view.bottom())] {
            if more {
                p.line_segment([pos2(r.left() + 14.0, y), pos2(r.right() - 14.0, y)], Stroke::new(1.0, CARD_ON));
            }
        }
        if let Some(it) = pressed {
            self.by_pad = false;
            self.go_side(it);
        }
    }

    fn side_mark(&self, it: Side) -> usize {
        match it {
            Side::Tab(UPDATES) => self.newer(),
            Side::Tab(BASKET) => self.basket.len(),
            Side::Tab(WORK) => self.jobs.iter().filter(|j| j.active()).count(),
            _ => 0,
        }
    }

    /// The field, a way back, and what goes on now.
    pub(super) fn head(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        let mut x = r.left() + 4.0;
        // For a mouse or a finger; the buttons have their own.
        if self.tabs[self.tab].len() > 1 {
            let b = Rect::from_center_size(pos2(x + 21.0, r.center().y), vec2(42.0, 42.0));
            let resp = ui.interact(b, Id::new("back"), Sense::click());
            if resp.hovered() {
                p.rect_filled(b, 10.0, CARD);
            }
            icon(&p, b.center(), 22.0, Ic::Back, TEXT);
            if resp.clicked() {
                self.by_pad = false;
                self.handle(crate::input::Action::Back);
            }
            x = b.right() + 8.0;
        }
        let going = self.jobs.iter().find_map(|j| if let State::Going(s) = &j.state { Some((j.clone(), s.clone())) } else { None });
        let mut right = r.right() - 12.0;
        if let Some((j, s)) = going.filter(|_| right - x > 560.0) {
            let left = self.jobs.iter().filter(|j| j.active()).count();
            let b = Rect::from_min_size(pos2(right - 230.0, r.center().y - 21.0), vec2(230.0, 42.0));
            let more = if left > 1 { format!("  +{}", left - 1) } else { String::new() };
            line(&p, pos2(b.left(), b.top() + 13.0), &format!("{}{more}", self.name(&j.id)), 14.5, TEXT, 180.0);
            let part = part(&j, s.percent);
            p.text(pos2(b.right(), b.top() + 13.0), Align2::RIGHT_CENTER, part.map_or(String::new(), |n| format!("{:.0}%", n * 100.0)), FontId::proportional(14.0), DIM);
            progress(&p, Rect::from_min_size(pos2(b.left(), b.bottom() - 11.0), vec2(b.width(), 6.0)), part, ui.input(|i| i.time));
            if ui.interact(b, Id::new("going"), Sense::click()).clicked() {
                self.to_tab(WORK);
            }
            right = b.left() - 20.0;
        }
        self.field(ui, Rect::from_min_max(pos2(x, r.center().y - 22.0), pos2(right, r.center().y + 22.0)));
    }
}

/// How far a job is; None: it does not say.
pub(super) fn part(j: &Job, percent: Option<u8>) -> Option<f32> {
    use crate::{catalog::Source, work::Op};
    percent.filter(|_| j.op != Op::Remove || j.source != Source::Flatpak).map(|n| n as f32 / 100.0)
}

fn pic(tab: usize) -> Ic {
    match tab {
        UPDATES => Ic::Updates,
        INSTALLED => Ic::Installed,
        BASKET => Ic::Basket,
        WORK => Ic::Work,
        SETTINGS => Ic::Settings,
        _ => Ic::Home,
    }
}
