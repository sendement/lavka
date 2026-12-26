//! The screens.

pub mod draw;
mod glyphs;
mod page;
mod review;

use egui::{Align2, Color32, FontId, Id, Painter, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::app::{App, SYSTEM, BASKET, Job, Line, Scroll, State, View};
use crate::catalog::Source;
use crate::i18n::{programs, t};
use crate::input::Action;
use crate::keyboard::{self, OskKey, Slot};
use crate::picks;
use crate::work::{Op, Stage};
use draw::*;
use glyphs::{Btn, Glyphs, glyph};

const PAD: f32 = 40.0;
const GAP: f32 = 16.0;
const CARD_H: f32 = 112.0;
const SHELF_H: f32 = 46.0 + CARD_H + 26.0;
const TOP: f32 = 68.0;
const HINTS: f32 = 48.0;

impl Scroll {
    /// One frame on the way; true while it moves.
    fn step(&mut self, most: f32, dt: f32) -> bool {
        self.to = self.to.clamp(0.0, most.max(0.0));
        let d = self.to - self.at;
        if d.abs() < 0.5 {
            self.at = self.to;
            return false;
        }
        self.at += d * (1.0 - (-dt * 16.0).exp());
        true
    }

    /// Brings from..to of the content into a window of `h`.
    fn show(&mut self, from: f32, to: f32, h: f32) {
        if self.follow {
            if from < self.to {
                self.to = from;
            } else if to > self.to + h {
                self.to = to - h;
            }
        }
    }
}

/// How the interface is enlarged over the system's own scale, for a window
/// of so many points: there is always room, and on a TV it is not tiny.
fn zoom(points: egui::Vec2) -> f32 {
    let fits = |w: f32, h: f32| (points.x / w).min(points.y / h);
    if fits(900.0, 600.0) < 1.0 { fits(900.0, 600.0).max(0.5) } else { fits(1720.0, 968.0).clamp(1.0, 2.5) }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.pump();
        self.keys(&ctx);
        if ctx.input(|i| i.viewport().close_requested()) && !self.may_close() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        let all = ctx.content_rect();
        let want = zoom(all.size() * ctx.zoom_factor());
        if (want - ctx.zoom_factor()).abs() > 0.01 {
            ctx.set_zoom_factor(want);
            ctx.request_repaint();
        }
        ui.painter().rect_filled(all, 0.0, BACK);
        let mut keep = all;
        keep.min.y += TOP;
        keep.max.y -= HINTS;
        if self.osk.is_some() {
            keep.max.y = self.keyboard(ui, all);
        }
        self.content(ui, keep);
        self.top(ui, all);
        if self.osk.is_none() {
            self.hints(ui, all);
        }
        self.toast(ui, all);
        self.question(ui, all);
        if self.jobs.iter().any(Job::active) || self.fetching {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        } else if self.note.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }
    }
}

impl App {
    /// There is a store with more than programs.
    fn packages(&self) -> bool {
        self.stores.is_some_and(|s| s.pacman)
    }

    fn keys(&mut self, ctx: &egui::Context) {
        use egui::{Event, Key};
        for e in ctx.input(|i| i.events.clone()) {
            match e {
                Event::Text(s) => self.text(&s),
                Event::Paste(s) => self.text(s.lines().next().unwrap_or_default()),
                Event::Key { key, pressed: true, modifiers, .. } => {
                    let a = match key {
                        Key::ArrowUp => Action::Up,
                        Key::ArrowDown => Action::Down,
                        Key::ArrowLeft => Action::Left,
                        Key::ArrowRight => Action::Right,
                        Key::Enter => Action::Accept,
                        Key::Escape => Action::Back,
                        Key::Insert => Action::Select,
                        Key::F if modifiers.command => Action::Actions,
                        Key::F2 => Action::Menu,
                        Key::F3 => Action::View,
                        Key::Tab if modifiers.shift => Action::PrevTab,
                        Key::Tab => Action::NextTab,
                        Key::PageUp => Action::LeftTrigger,
                        Key::PageDown => Action::RightTrigger,
                        Key::Home => Action::Home,
                        Key::End => Action::End,
                        Key::Backspace => {
                            self.erase();
                            continue;
                        }
                        Key::F11 => {
                            self.fullscreen = !self.fullscreen;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
                            continue;
                        }
                        _ => continue,
                    };
                    self.by_pad = false;
                    self.handle(a);
                }
                _ => {}
            }
        }
    }

    fn glyphs(&self) -> Glyphs {
        if self.by_pad { Glyphs::Pad(self.kind) } else { Glyphs::Keys }
    }

    // ---------------------------------------------------------------- top

    fn top(&mut self, ui: &mut Ui, all: Rect) {
        let r = Rect::from_min_size(all.min, vec2(all.width(), TOP));
        let p = ui.painter().clone();
        p.rect_filled(r, 0.0, BAR);
        let y = r.center().y;
        let mut x = r.left() + PAD;
        x += line(&p, pos2(x, y), "Lavka", 26.0, ACCENT, 200.0) + 30.0;
        let names = [t("Shelves", "Подборки"), t("Search", "Поиск"), t("Installed", "Установлено"), t("Basket", "Корзина")];
        let marks = [0, 0, self.newer(), self.basket.len()];
        for (i, name) in names.into_iter().enumerate() {
            let on = self.tab == i;
            let g = lay(&p, name, 18.0, if on { TEXT } else { DIM }, 300.0, 1);
            let mark = marks[i];
            let w = g.size().x + 36.0 + if mark > 0 { 34.0 } else { 0.0 };
            let b = Rect::from_min_size(pos2(x, y - 21.0), vec2(w, 42.0));
            let resp = ui.interact(b, Id::new(("tab", i)), Sense::click());
            if on || resp.hovered() {
                p.rect_filled(b, 21.0, if on { CARD_ON } else { CARD });
            }
            p.galley(pos2(b.left() + 18.0, y - g.size().y / 2.0), g, TEXT);
            if mark > 0 {
                let c = pos2(b.right() - 26.0, y);
                let wide = 24.0 + (mark.to_string().len() as f32 - 1.0) * 5.0;
                p.rect_filled(Rect::from_center_size(c, vec2(wide, 24.0)), 12.0, if i == BASKET { ACCENT } else { GOOD });
                p.text(c, Align2::CENTER_CENTER, mark.to_string(), FontId::proportional(14.0), BACK);
            }
            if resp.clicked() {
                self.by_pad = false;
                if on {
                    self.tabs[i].truncate(1);
                }
                self.to_tab(i);
            }
            x = b.right() + 6.0;
        }
        // What goes on now, at the right.
        let going = self.jobs.iter().find_map(|j| if let State::Going(s) = &j.state { Some((j.id.clone(), j.op, s.clone())) } else { None });
        let left = self.jobs.iter().filter(|j| j.active()).count();
        if let Some((id, op, s)) = going {
            let w = (r.right() - PAD - x - 30.0).min(330.0);
            if w > 120.0 {
                let b = Rect::from_min_size(pos2(r.right() - PAD - w, r.top() + 12.0), vec2(w, 44.0));
                let more = if left > 1 { format!("  +{}", left - 1) } else { String::new() };
                line(&p, pos2(b.left(), b.top() + 12.0), &format!("{}{more}", self.name(&id)), 15.0, TEXT, w - 60.0);
                let pc = s.percent.map_or(String::new(), |n| format!("{n}%"));
                p.text(pos2(b.right(), b.top() + 12.0), Align2::RIGHT_CENTER, pc, FontId::proportional(15.0), DIM);
                let bar = Rect::from_min_size(pos2(b.left(), b.bottom() - 12.0), vec2(w, 7.0));
                progress(&p, bar, s.percent.filter(|_| op != Op::Remove).map(|n| n as f32 / 100.0), ui.input(|i| i.time));
                if ui.interact(b, Id::new("going"), Sense::click()).clicked() {
                    self.to_tab(BASKET);
                }
            }
        }
    }

    fn hints(&self, ui: &Ui, all: Rect) {
        let r = Rect::from_min_max(pos2(all.left(), all.bottom() - HINTS), all.max);
        let p = ui.painter();
        p.rect_filled(r, 0.0, BAR);
        let mut v: Vec<(Btn, &str)> = Vec::new();
        let id = self.chosen();
        let basket = |id: &str| if self.wanted(id).is_some() { t("Out of the basket", "Из корзины") } else { t("To the basket", "В корзину") };
        match self.view() {
            View::Review { .. } => v.extend([(Btn::Dpad, t("Read", "Читать")), (Btn::LT, t("By pages", "Страницами")), (Btn::A, t("Press", "Нажать"))]),
            View::Shot { .. } => v.push((Btn::Dpad, t("Others", "Другие"))),
            View::Page { .. } => {
                v.push((Btn::A, t("Press", "Нажать")));
                if let Some(id) = id.as_deref().filter(|i| self.job(i).is_none()) {
                    v.push((Btn::X, basket(id)));
                }
            }
            View::Search { sel: None, .. } => v.push((Btn::A, t("Type", "Ввести"))),
            _ => {
                v.push((Btn::A, if id.is_some() { t("Open", "Открыть") } else { t("Press", "Нажать") }));
                match id.as_deref() {
                    Some(i) if self.job(i).is_some() => v.push((Btn::X, t("Stop", "Остановить"))),
                    Some(i) => v.push((Btn::X, basket(i))),
                    None => {}
                }
            }
        }
        // Only the basket's lines are stopped by X.
        if !matches!(self.view(), View::Basket { .. }) {
            v.retain(|h| h.1 != t("Stop", "Остановить"));
        }
        if self.tab != 0 || self.tabs[self.tab].len() > 1 {
            v.push((Btn::B, t("Back", "Назад")));
        }
        if matches!(self.view(), View::Search { .. } | View::Installed { .. }) && self.packages() {
            v.push((Btn::View, if self.all { t("Programs only", "Только программы") } else { t("Packages too", "И пакеты") }));
        }
        v.push((Btn::Y, t("Search", "Поиск")));
        if self.tab != BASKET {
            v.push((Btn::Menu, t("Basket", "Корзина")));
        }
        v.push((Btn::LB, t("Sections", "Разделы")));
        let g = self.glyphs();
        let mut x = r.left() + PAD;
        for (b, name) in v {
            // A narrow window: the last ones are left out, not cut.
            if x + 40.0 + lay(p, name, 15.0, DIM, 260.0, 1).size().x > r.right() - 10.0 {
                break;
            }
            x += glyph(p, pos2(x, r.center().y - 12.0), 24.0, b, g) + 8.0;
            x += line(p, pos2(x, r.center().y), name, 15.0, DIM, 260.0) + 24.0;
        }
    }

    fn toast(&self, ui: &Ui, all: Rect) {
        let Some((s, _)) = &self.note else { return };
        let p = ui.painter();
        let g = lay(p, s, 16.0, TEXT, 700.0, 2);
        let bottom = if self.osk.is_some() { all.top() + TOP + 60.0 } else { all.bottom() - HINTS - 16.0 };
        let r = Rect::from_center_size(pos2(all.center().x, bottom - g.size().y / 2.0 - 10.0), g.size() + vec2(40.0, 20.0));
        p.rect_filled(r, 14.0, CARD_ON);
        p.galley(r.min + vec2(20.0, 10.0), g, TEXT);
    }

    // ------------------------------------------------------------ content

    /// The wheel and a finger's drag; how high the content may still go.
    fn drag(ui: &Ui, area: Rect, s: &mut Scroll) {
        let over = ui.rect_contains_pointer(area);
        let d = ui.input(|i| i.smooth_scroll_delta.y);
        if over && d != 0.0 {
            s.to -= d;
            s.at = s.to;
            s.follow = false;
        }
        let pulled = ui.interact(area, Id::new("content"), Sense::drag());
        if pulled.dragged() {
            s.to -= pulled.drag_delta().y;
            s.at = s.to;
            s.follow = false;
        }
    }

    fn content(&mut self, ui: &mut Ui, area: Rect) {
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(area));
        ui.set_clip_rect(area);
        let ui = &mut ui;
        // Taken out while it is drawn, put back with its new scroll.
        let depth = self.tabs[self.tab].len();
        let tab = self.tab;
        let mut v = self.view().clone();
        let mut opened: Option<String> = None;
        match &mut v {
            View::Home { .. } if self.shelves.iter().all(Vec::is_empty) => self.empty_store(ui, area),
            View::Home { row, cols, down, side } => opened = self.home(ui, area, row, cols, down, side),
            View::Shelf { n, ids, sel, down } => {
                let title = picks::SHELVES[*n].title();
                let head = format!("{title}  ·  {}", programs(ids.len()));
                let mut at = Some(*sel);
                opened = self.cards(ui, area, &head, ids, &mut at, down);
                *sel = at.unwrap_or(0);
            }
            View::Search { sel, down } => {
                let field = Rect::from_min_size(area.min + vec2(PAD, 18.0), vec2(area.width() - 2.0 * PAD, 54.0));
                self.field(ui, field, sel.is_none());
                let rest = Rect::from_min_max(pos2(area.left(), field.bottom() + 6.0), area.max);
                let hits = std::mem::take(&mut self.hits);
                if hits.is_empty() {
                    let s = if self.query.trim().is_empty() {
                        t("Type a name or what it is for: “browser”, “torrent”, “photo”", "Введите название или для чего программа: «браузер», «торрент», «фото»")
                    } else {
                        t("Nothing found", "Ничего не нашлось")
                    };
                    let g = lay(ui.painter(), s, 19.0, DIM, rest.width() - 2.0 * PAD, 2);
                    ui.painter().galley(pos2(rest.center().x - g.size().x / 2.0, rest.top() + (rest.height() * 0.3).min(160.0)), g, DIM);
                } else {
                    let head = format!("{}: {}", t("Found", "Нашлось"), hits.len());
                    opened = self.cards(ui, rest, &head, &hits, sel, down);
                }
                self.hits = hits;
                if self.packages() {
                    let at = field.bottom() + 6.0 + 28.0 - if self.hits.is_empty() { 0.0 } else { down.at };
                    let clip = ui.clip_rect();
                    ui.set_clip_rect(rest);
                    let was = self.all;
                    self.packages_button(ui, pos2(area.right() - PAD, at));
                    ui.set_clip_rect(clip);
                    if self.all != was {
                        (*sel, *down) = (None, Scroll::default());
                    }
                }
            }
            View::Installed { sel, down } => opened = self.own(ui, area, sel, down),
            View::Basket { sel, down } => opened = self.basket_view(ui, area, sel, down),
            View::Page { id, row, btn, shot, down, side } => {
                let id = id.clone();
                self.page(ui, area, &id, row, btn, shot, down, side);
            }
            View::Review { yes, down } => self.review(ui, area, yes, down),
            View::Shot { id, n } => {
                let id = id.clone();
                self.shot(ui, area, &id, n);
            }
        }
        // Unless a click has just led elsewhere.
        if self.tab == tab && self.tabs[tab].len() == depth {
            *self.view_mut() = v;
        } else if let Some(at) = self.tabs[tab].get_mut(depth - 1) {
            *at = v;
        }
        if let Some(id) = opened {
            self.open(&id);
        }
    }

    /// No catalogue: what is to be done about it.
    fn empty_store(&mut self, ui: &mut Ui, area: Rect) {
        let p = ui.painter().clone();
        let c = area.center();
        let say = |y: f32, s: &str, size: f32, color: Color32| {
            let g = lay(&p, s, size, color, area.width().min(860.0) - 40.0, 4);
            p.galley(pos2(c.x - g.size().x / 2.0, y), g, color);
        };
        let time = ui.input(|i| i.time);
        if self.cat.is_none() || self.stores.is_none() {
            say(c.y - 40.0, t("Reading the catalogue…", "Читаю каталог…"), 22.0, DIM);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        } else if !self.stores.is_some_and(|s| s.flatpak || s.nix) {
            say(c.y - 70.0, t("Flatpak is not installed", "Flatpak не установлен"), 28.0, TEXT);
            say(
                c.y - 20.0,
                t(
                    "Programs come through it for now. Install it with your system's package manager and open Lavka again.",
                    "Программы пока ставятся через него. Установите его менеджером пакетов своей системы и откройте Lavka снова.",
                ),
                18.0,
                DIM,
            );
        } else {
            say(c.y - 110.0, t("The catalogue is not here yet", "Каталога пока нет"), 28.0, TEXT);
            let nix = t("Lavka will download the list of NixOS's programs, about 10 MB.", "Lavka скачает список программ NixOS, около 10 МБ.");
            let about = t(
                "Lavka will connect Flathub for you alone, without a password, and download its list of programs.",
                "Lavka подключит Flathub только для вас, без пароля, и скачает список программ.",
            );
            let about = if self.stores.is_some_and(|s| s.flatpak) { about } else { nix };
            say(c.y - 62.0, about, 18.0, DIM);
            if self.fetching {
                progress(&p, Rect::from_center_size(pos2(c.x, c.y + 30.0), vec2(320.0, 8.0)), None, time);
            } else {
                let r = Rect::from_center_size(pos2(c.x, c.y + 26.0), vec2(260.0, 48.0));
                let resp = ui.interact(r, Id::new("fetch"), Sense::click());
                button(&p, r, t("Get the catalogue", "Скачать каталог"), true, true, resp.hovered());
                if resp.clicked() {
                    self.fetch();
                }
            }
            if let Some(e) = &self.fetch_error {
                say(c.y + 72.0, e, 17.0, BAD);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn home(&mut self, ui: &mut Ui, area: Rect, row: &mut usize, cols: &mut [usize], down: &mut Scroll, side: &mut [Scroll]) -> Option<String> {
        let dt = ui.input(|i| i.stable_dt).min(0.05);
        // The wheel goes down, and with Shift along the shelf.
        let along = ui.input(|i| i.smooth_scroll_delta.x);
        Self::drag(ui, area, down);
        let n = self.shelves.len();
        let whole = 14.0 + n as f32 * SHELF_H;
        let top = 14.0 + *row as f32 * SHELF_H;
        down.show(top - 14.0, top + SHELF_H, area.height());
        let mut moving = down.step(whole - area.height(), dt);
        let w = ((area.width() - 2.0 * PAD - 3.0 * GAP) / 4.0).clamp(270.0, 380.0);
        let mut opened = None;
        for i in 0..n {
            let y = area.top() + 14.0 + i as f32 * SHELF_H - down.at;
            if y > area.bottom() || y + SHELF_H < area.top() {
                continue;
            }
            let ids = self.shelves[i].clone();
            let p = ui.painter().clone();
            line(&p, pos2(area.left() + PAD, y + 22.0), picks::SHELVES[i].title(), 21.0, if *row == i { TEXT } else { DIM }, 600.0);
            let s = &mut side[i];
            let strip = Rect::from_min_size(pos2(area.left(), y + 42.0), vec2(area.width(), CARD_H + 10.0));
            if along != 0.0 && ui.rect_contains_pointer(strip) {
                s.to -= along;
                s.at = s.to;
                s.follow = false;
            }
            let len = ids.len() as f32 * (w + GAP) + 190.0;
            let view = area.width() - 2.0 * PAD;
            let from = cols[i] as f32 * (w + GAP);
            s.show(from, from + if cols[i] == ids.len() { 190.0 } else { w }, view);
            moving |= s.step(len - view, dt);
            for k in 0..=ids.len() {
                let x = area.left() + PAD + k as f32 * (w + GAP) - s.at;
                if x > area.right() || x + w < area.left() {
                    continue;
                }
                let on = *row == i && cols[i] == k;
                if let Some(id) = ids.get(k) {
                    let r = Rect::from_min_size(pos2(x, y + 46.0), vec2(w, CARD_H));
                    if self.card(ui, r, id, on) {
                        (*row, cols[i]) = (i, k);
                        opened = Some(id.clone());
                    }
                } else {
                    let r = Rect::from_min_size(pos2(x, y + 46.0), vec2(190.0, CARD_H));
                    let resp = ui.interact(r, Id::new(("all", i)), Sense::click());
                    button(&p, r, t("See all", "Показать все"), false, on, resp.hovered());
                    if resp.clicked() {
                        (*row, cols[i]) = (i, k);
                        self.by_pad = false;
                        self.open_shelf(i);
                    }
                }
            }
        }
        if moving {
            ui.ctx().request_repaint();
        }
        opened
    }

    /// A grid of programs; the one clicked.
    fn cards(&mut self, ui: &mut Ui, area: Rect, head: &str, ids: &[String], sel: &mut Option<usize>, down: &mut Scroll) -> Option<String> {
        let dt = ui.input(|i| i.stable_dt).min(0.05);
        ui.set_clip_rect(area);
        Self::drag(ui, area, down);
        let room = area.width() - 2.0 * PAD;
        let cols = (((room + GAP) / (330.0 + GAP)) as usize).max(1);
        self.columns = cols;
        let w = (room - (cols - 1) as f32 * GAP) / cols as f32;
        let head_h = 52.0;
        let pitch = CARD_H + GAP;
        let whole = head_h + ids.len().div_ceil(cols) as f32 * pitch + 6.0;
        if let Some(s) = *sel {
            let r = (s / cols) as f32;
            let from = if r == 0.0 { 0.0 } else { head_h + r * pitch - 12.0 };
            down.show(from, head_h + (r + 1.0) * pitch, area.height());
        } else {
            down.show(0.0, 0.0, area.height());
        }
        if down.step(whole - area.height(), dt) {
            ui.ctx().request_repaint();
        }
        let p = ui.painter().clone();
        line(&p, pos2(area.left() + PAD, area.top() + 28.0 - down.at), head, 21.0, TEXT, room);
        let first = (((down.at - head_h) / pitch).max(0.0) as usize) * cols;
        let mut opened = None;
        for (i, id) in ids.iter().enumerate().skip(first) {
            let at = pos2(area.left() + PAD + (i % cols) as f32 * (w + GAP), area.top() + head_h + (i / cols) as f32 * pitch - down.at);
            if at.y > area.bottom() {
                break;
            }
            if self.card(ui, Rect::from_min_size(at, vec2(w, CARD_H)), id, *sel == Some(i)) {
                *sel = Some(i);
                opened = Some(id.clone());
            }
        }
        opened
    }

    pub(super) fn icon(&mut self, p: &Painter, r: Rect, id: &str) {
        let Some(k) = self.pkg(id) else { return letter(p, r, id, id) };
        let px = if r.width() > 80.0 { 256 } else { 128 };
        // What no catalogue has a picture of may have brought one along.
        let own = || k.offers.iter().find_map(|o| self.installed.get(&o.source)?.get(&o.id)?.icon.clone());
        match &k.icon.clone().or_else(own) {
            Some(a) => match self.images.get(a, px) {
                Some(tex) => {
                    let s = tex.size_vec2();
                    let fit = Rect::from_center_size(r.center(), s * (r.width() / s.x.max(s.y)));
                    p.image(tex.id(), fit, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                None if self.images.failed(a, px) => letter(p, r, &k.name, id),
                None => {
                    p.rect_filled(r, r.width() * 0.24, Color32::from_white_alpha(10));
                }
            },
            None => letter(p, r, &k.name, id),
        }
    }

    /// One program; true when clicked.
    fn card(&mut self, ui: &mut Ui, r: Rect, id: &str, on: bool) -> bool {
        let Some(k) = self.pkg(id) else { return false };
        let resp = ui.interact(r, ui.id().with(("card", id, r.min.x as i32 / 40, self.tab)), Sense::click());
        let p = ui.painter().clone();
        p.rect_filled(r, 16.0, if on || resp.hovered() { CARD_ON } else { CARD });
        let icon = Rect::from_min_size(r.min + vec2(16.0, 20.0), vec2(72.0, 72.0));
        self.icon(&p, icon, id);
        let x = icon.right() + 14.0;
        let w = r.right() - x - 14.0;
        let mark = self.wanted(id).is_some() || self.is_here(id);
        let h = text(&p, pos2(x, r.top() + 14.0), &k.name, 18.0, TEXT, w - if mark { 26.0 } else { 0.0 }, 1).y;
        let job = self.job(id).cloned();
        match job {
            Some(j) => {
                let s = self.job_words(&j);
                text(&p, pos2(x, r.top() + 18.0 + h), &s, 14.5, DIM, w, 2);
                let part = if let State::Going(s) = &j.state { s.percent } else { Some(0) };
                let bar = Rect::from_min_size(pos2(x, r.bottom() - 22.0), vec2(w, 7.0));
                progress(&p, bar, part.filter(|_| j.op != Op::Remove || j.source != Source::Flatpak).map(|n| n as f32 / 100.0), ui.input(|i| i.time));
            }
            None => {
                text(&p, pos2(x, r.top() + 18.0 + h), &k.summary, 14.5, DIM, w, 2);
                let from = k.offers.iter().map(|o| o.source.name()).collect::<Vec<_>>().join(" · ");
                line(&p, pos2(x, r.bottom() - 15.0), &from, 12.5, Color32::from_rgb(112, 120, 142), w);
            }
        }
        let c = pos2(r.right() - 24.0, r.top() + 26.0);
        if let Some(op) = self.wanted(id) {
            p.circle_filled(c, 10.0, if op == Op::Remove { BAD } else { ACCENT });
            let s = Stroke::new(2.4, BACK);
            p.line_segment([c - vec2(5.0, 0.0), c + vec2(5.0, 0.0)], s);
            if op != Op::Remove {
                p.line_segment([c - vec2(0.0, 5.0), c + vec2(0.0, 5.0)], s);
            }
        } else if self.has_update(id) {
            p.circle_filled(c, 10.0, GOOD);
            let s = Stroke::new(2.4, BACK);
            p.line_segment([c + vec2(0.0, 5.0), c - vec2(0.0, 5.0)], s);
            p.line_segment([c - vec2(4.0, 1.0), c - vec2(0.0, 5.0)], s);
            p.line_segment([c - vec2(-4.0, 1.0), c - vec2(0.0, 5.0)], s);
        } else if self.is_here(id) {
            tick(&p, c, 9.0, GOOD);
        }
        if on {
            focus(&p, r, 16.0);
        }
        if resp.clicked() {
            self.by_pad = false;
        }
        resp.clicked()
    }

    pub(super) fn job_words(&self, j: &Job) -> String {
        match &j.state {
            State::Waiting => t("Waits for its turn", "Ждёт очереди").into(),
            State::Going(s) if !s.note.is_empty() => {
                let of = s.part.map_or(String::new(), |(a, b)| format!(" · {a}/{b}"));
                format!("{}{of}", s.note)
            }
            State::Going(s) => {
                let what = match j.op {
                    _ if j.source != Source::Flatpak && s.stage == Stage::Ready => t("Getting ready", "Подготовка"),
                    _ if j.source != Source::Flatpak && s.stage == Stage::Download => t("Downloading", "Скачиваю"),
                    Op::System => t("Updating", "Обновляю"),
                    Op::Install => t("Installing", "Устанавливаю"),
                    Op::Update => t("Updating", "Обновляю"),
                    Op::Remove => t("Removing", "Удаляю"),
                    Op::Back => t("Undoing", "Возвращаю"),
                    Op::Try => t("Getting ready", "Подготовка"),
                };
                let mut out = what.to_owned();
                if let Some((a, b)) = s.part.filter(|p| p.1 > 1) {
                    out += &format!(" {a}/{b}");
                }
                if let Some(n) = s.percent.filter(|_| j.op != Op::Remove || j.source != Source::Flatpak) {
                    out += &format!(" · {n}%");
                }
                if !s.speed.is_empty() {
                    out += &format!(" · {}", page::units(&s.speed));
                }
                out
            }
            State::Done => match j.op {
                Op::Install => t("Installed", "Установлено"),
                Op::Update | Op::System => t("Updated", "Обновлено"),
                Op::Remove => t("Removed", "Удалено"),
                Op::Back => t("As it was", "Возвращено"),
                Op::Try => t("Started without installing", "Запущено без установки"),
            }
            .into(),
            State::Failed(e) => e.clone(),
        }
    }

    // ------------------------------------------------------------- search

    fn field(&mut self, ui: &mut Ui, r: Rect, on: bool) {
        let p = ui.painter().clone();
        let resp = ui.interact(r, Id::new("field"), Sense::click());
        p.rect_filled(r, 16.0, CARD);
        if on {
            p.rect_stroke(r, 16.0, Stroke::new(2.0, ACCENT), StrokeKind::Inside);
        }
        let c = pos2(r.left() + 30.0, r.center().y);
        p.circle_stroke(c - vec2(2.0, 2.0), 8.0, Stroke::new(2.2, DIM));
        p.line_segment([c + vec2(4.0, 4.0), c + vec2(10.0, 10.0)], Stroke::new(2.2, DIM));
        let x = r.left() + 56.0;
        let room = r.width() - 80.0;
        let g = p.layout_no_wrap(self.query.clone(), FontId::proportional(21.0), TEXT);
        let w = g.size().x;
        // A long one is seen by its end.
        let from = x - (w - room).max(0.0);
        let clip = p.with_clip_rect(Rect::from_min_max(pos2(x, r.top()), pos2(x + room + 6.0, r.bottom())));
        clip.galley(pos2(from, r.center().y - g.size().y / 2.0), g, TEXT);
        if on && ui.input(|i| i.time * 1.6).fract() < 0.6 {
            clip.line_segment([pos2(from + w + 2.0, r.top() + 14.0), pos2(from + w + 2.0, r.bottom() - 14.0)], Stroke::new(2.0, TEXT));
        }
        if on {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
        if self.query.is_empty() {
            line(&p, pos2(x + 8.0, r.center().y), t("Search", "Поиск"), 21.0, DIM, room);
        }
        if resp.clicked() {
            // Touched on a tablet: no other keyboard may be there.
            self.by_pad = ui.input(|i| i.any_touches());
            self.type_query();
        }
    }

    /// Drawn from the bottom; where it begins.
    fn keyboard(&mut self, ui: &mut Ui, all: Rect) -> f32 {
        let unit = ((all.width() - 2.0 * PAD) / 15.0).min(66.0);
        let h = (unit * 0.78).min(48.0);
        let gap = 6.0;
        let top = all.bottom() - HINTS - 20.0 - keyboard::ROWS as f32 * (h + gap);
        let back = Rect::from_min_max(pos2(all.left(), top), all.max);
        let p = ui.painter().clone();
        p.rect_filled(back, 0.0, BAR);
        ui.interact(back, Id::new("osk"), Sense::click());
        let mut pressed = None;
        let Some(o) = &self.osk else { return top };
        for r in 0..keyboard::ROWS {
            let mut x = all.center().x - 7.5 * unit;
            let y = top + 14.0 + r as f32 * (h + gap);
            for (c, (slot, w)) in keyboard::row(r).into_iter().enumerate() {
                let k = Rect::from_min_size(pos2(x + gap / 2.0, y), vec2(w * unit - gap, h));
                x += w * unit;
                let key = o.key(r, c);
                let resp = ui.interact(k, Id::new(("key", r, c)), Sense::click());
                let special = matches!(slot, Slot::Key(_));
                let lit = key == OskKey::Shift && o.shift || key == OskKey::Caps && o.caps;
                let none = matches!(key, OskKey::Ctrl | OskKey::Alt | OskKey::Tab | OskKey::Paste | OskKey::Up | OskKey::Down | OskKey::Left | OskKey::Right);
                let on = (r, c) == (o.row, o.col);
                if key == OskKey::Ok {
                    gradient(&p, k, 10.0, ACCENT, ACCENT2);
                } else {
                    p.rect_filled(k, 10.0, if lit || resp.hovered() || on { CARD_ON } else if special { BACK } else { CARD });
                }
                let name = match key {
                    OskKey::Char(c) => c.to_string(),
                    OskKey::Backspace => "⌫".into(),
                    OskKey::Tab => "Tab".into(),
                    OskKey::Caps => "Caps".into(),
                    OskKey::Enter => "Enter".into(),
                    OskKey::Shift => "Shift".into(),
                    OskKey::Ctrl => "Ctrl".into(),
                    OskKey::Alt => "Alt".into(),
                    OskKey::Lang => format!("⇄ {}", keyboard::LAYOUTS[keyboard::next_layout(o.layout)].name),
                    OskKey::Space => t("Space", "Пробел").into(),
                    OskKey::Left => "←".into(),
                    OskKey::Up => "↑".into(),
                    OskKey::Down => "↓".into(),
                    OskKey::Right => "→".into(),
                    OskKey::Paste => String::new(),
                    OskKey::Ok => t("Done", "Готово").into(),
                };
                let color = if none { Color32::from_gray(80) } else { TEXT };
                let g = lay(&p, &name, if special { 15.0 } else { 20.0 }, color, k.width() - 6.0, 1);
                p.galley(k.center() - g.size() / 2.0, g, color);
                if on {
                    focus(&p, k, 10.0);
                }
                if resp.clicked() {
                    pressed = Some((r, c, key));
                }
            }
        }
        let g = self.glyphs();
        let mut x = all.left() + PAD;
        let y = all.bottom() - HINTS / 2.0 - 2.0;
        for (b, name) in [(Btn::X, t("Erase", "Стереть")), (Btn::Y, t("Space", "Пробел")), (Btn::View, t("Layout", "Раскладка")), (Btn::Menu, t("To what is found", "К найденному")), (Btn::B, t("Hide", "Скрыть"))] {
            x += glyph(&p, pos2(x, y - 12.0), 24.0, b, g) + 8.0;
            x += line(&p, pos2(x, y), name, 15.0, DIM, 260.0) + 24.0;
        }
        if let Some((r, c, key)) = pressed
            && let Some(o) = &mut self.osk
        {
            (o.row, o.col) = (r, c);
            let before = self.query.clone();
            let more = o.press(key, &mut self.query);
            if !more {
                self.osk = None;
            }
            if before != self.query {
                self.find();
            }
        }
        top
    }

    // ------------------------------------------------- installed, basket

    fn own(&mut self, ui: &mut Ui, area: Rect, sel: &mut Option<usize>, down: &mut Scroll) -> Option<String> {
        let n = self.newer();
        let (what, strong) = if n > 0 {
            (format!("{} ({n})", t("Update all", "Обновить всё")), true)
        } else if self.checking > 0 {
            (t("Looking for updates…", "Ищу обновления…").to_owned(), false)
        } else {
            (t("Look for updates", "Проверить обновления").to_owned(), false)
        };
        let p = ui.painter().clone();
        let r = Rect::from_min_size(area.min + vec2(PAD, 18.0), vec2(button_width(&p, &what), 46.0));
        let resp = ui.interact(r, Id::new("update-all"), Sense::click());
        button(&p, r, &what, strong, sel.is_none(), resp.hovered());
        if resp.clicked() {
            self.by_pad = false;
            *sel = None;
            self.ask_updates();
        }
        if self.packages() {
            self.packages_button(ui, pos2(area.right() - PAD, r.center().y));
        }
        let rest = Rect::from_min_max(pos2(area.left(), r.bottom() + 6.0), area.max);
        let ids = self.installed_ids().to_vec();
        let head = if self.all { format!("{}: {}", t("In all", "Всего"), ids.len()) } else { programs(ids.len()) };
        self.cards(ui, rest, &head, &ids, sel, down)
    }

    /// "Packages too", from its right end.
    fn packages_button(&mut self, ui: &mut Ui, right: egui::Pos2) {
        let p = ui.painter().clone();
        let s = if self.all { t("Packages too", "И пакеты") } else { t("Programs only", "Только программы") };
        let w = lay(&p, s, 15.0, TEXT, 300.0, 1).size().x + 58.0;
        let b = Rect::from_min_size(pos2(right.x - w, right.y - 17.0), vec2(w, 34.0));
        let resp = ui.interact(b, Id::new("packages"), Sense::click());
        p.rect_filled(b, 17.0, if resp.hovered() { CARD_ON } else { CARD });
        let c = pos2(b.left() + 20.0, right.y);
        p.circle_stroke(c, 7.0, Stroke::new(2.0, if self.all { ACCENT } else { DIM }));
        if self.all {
            p.circle_filled(c, 3.5, ACCENT);
        }
        line(&p, pos2(b.left() + 36.0, right.y), s, 15.0, TEXT, w);
        if resp.clicked() {
            self.by_pad = false;
            self.toggle_all();
        }
    }

    fn basket_view(&mut self, ui: &mut Ui, area: Rect, sel: &mut usize, down: &mut Scroll) -> Option<String> {
        let lines = self.lines();
        let p = ui.painter().clone();
        if lines.is_empty() {
            let g = lay(&p, t("The basket is empty", "Корзина пуста"), 24.0, TEXT, 600.0, 1);
            p.galley(pos2(area.center().x - g.size().x / 2.0, area.center().y - 60.0), g, TEXT);
            let s = t("Mark a few programs and install them in one go", "Отметьте несколько программ и поставьте их одним разом");
            let g = lay(&p, s, 18.0, DIM, 700.0, 2);
            p.galley(pos2(area.center().x - g.size().x / 2.0, area.center().y - 18.0), g, DIM);
            return None;
        }
        *sel = (*sel).min(lines.len() - 1);
        Self::drag(ui, area, down);
        let height = |l: &Line| if matches!(l, Line::Apply | Line::Clear | Line::Back) { 70.0 } else { 84.0 };
        let from: f32 = 16.0 + lines[..*sel].iter().map(height).sum::<f32>();
        down.show(from - 16.0, from + height(&lines[*sel]), area.height());
        let whole = 26.0 + lines.iter().map(height).sum::<f32>();
        if down.step(whole - area.height(), ui.input(|i| i.stable_dt).min(0.05)) {
            ui.ctx().request_repaint();
        }
        let mut y = area.top() + 16.0 - down.at;
        let w = (area.width() - 2.0 * PAD).min(980.0);
        let x = area.center().x - w / 2.0;
        let mut opened = None;
        for (i, l) in lines.iter().enumerate() {
            let on = i == *sel;
            let h = height(l);
            let r = Rect::from_min_size(pos2(x, y), vec2(w, h - 12.0));
            y += h;
            if r.bottom() < area.top() || r.top() > area.bottom() {
                continue;
            }
            match l {
                Line::Apply | Line::Clear | Line::Back => {
                    let s = match l {
                        Line::Apply => self.sum(),
                        Line::Back => t("Undo the last change", "Отменить последнее изменение").to_owned(),
                        _ => t("Clear what is done", "Убрать завершённые").to_owned(),
                    };
                    let b = Rect::from_min_size(r.min, vec2(button_width(&p, &s), 48.0));
                    let resp = ui.interact(b, Id::new(("line", i)), Sense::click());
                    button(&p, b, &s, *l == Line::Apply, on, resp.hovered());
                    if resp.clicked() {
                        self.by_pad = false;
                        *sel = i;
                        if let Some(View::Basket { sel: s, .. }) = self.tabs[BASKET].last_mut() {
                            *s = i;
                        }
                        self.handle(Action::Accept);
                        return None;
                    }
                }
                Line::Want(id) => {
                    let op = self.wanted(id);
                    let (s, c) = match op {
                        Some(Op::Remove) => (t("Will be removed", "Будет удалена"), BAD),
                        Some(Op::Update) => (t("Will be updated", "Будет обновлена"), GOOD),
                        _ => (t("Will be installed", "Будет установлена"), ACCENT),
                    };
                    if self.row(ui, r, id, s, c, on, None) {
                        *sel = i;
                        opened = Some(id.clone());
                    }
                }
                Line::Job(n) => {
                    let Some(j) = self.jobs.iter().find(|j| j.n == *n).cloned() else { continue };
                    let (c, part) = match &j.state {
                        State::Waiting => (DIM, None),
                        State::Going(s) => (TEXT, Some(s.percent.filter(|_| j.op != Op::Remove || j.source != Source::Flatpak).map(|n| n as f32 / 100.0))),
                        State::Done => (GOOD, None),
                        State::Failed(_) => (BAD, None),
                    };
                    if self.row(ui, r, &j.id, &self.job_words(&j), c, on, part) {
                        *sel = i;
                        opened = Some(j.id.clone());
                    }
                }
            }
        }
        opened
    }

    /// "Установить 3, удалить 1".
    fn sum(&self) -> String {
        let n = |op: Op| self.basket.iter().filter(|b| b.op == op).count();
        let parts = [(Op::Install, t("Install", "Установить")), (Op::Update, t("update", "обновить")), (Op::Remove, t("remove", "удалить"))];
        let s = parts.iter().filter(|x| n(x.0) > 0).map(|x| format!("{} {}", x.1, n(x.0))).collect::<Vec<_>>().join(", ");
        let mut c = s.chars();
        c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
    }

    #[allow(clippy::too_many_arguments)]
    fn row(&mut self, ui: &mut Ui, r: Rect, id: &str, note: &str, color: Color32, on: bool, bar: Option<Option<f32>>) -> bool {
        let resp = ui.interact(r, Id::new(("row", id, r.top() as i32)), Sense::click());
        let p = ui.painter().clone();
        p.rect_filled(r, 14.0, if on || resp.hovered() { CARD_ON } else { CARD });
        let at = Rect::from_min_size(r.min + vec2(14.0, 11.0), vec2(50.0, 50.0));
        if id == SYSTEM { letter(&p, at, "↻", id) } else { self.icon(&p, at, id) }
        let x = r.left() + 80.0;
        line(&p, pos2(x, r.top() + 24.0), &self.name(id), 18.0, TEXT, r.width() - 100.0);
        let w = if bar.is_some() { r.width() * 0.45 } else { r.width() - 100.0 };
        line(&p, pos2(x, r.top() + 50.0), note, 15.0, color, w);
        if let Some(part) = bar {
            let b = Rect::from_min_max(pos2(r.right() - r.width() * 0.4, r.top() + 46.0), pos2(r.right() - 20.0, r.top() + 54.0));
            progress(&p, b, part, ui.input(|i| i.time));
        }
        if on {
            focus(&p, r, 14.0);
        }
        if resp.clicked() {
            self.by_pad = false;
        }
        resp.clicked()
    }

    // ----------------------------------------------------------- question

    fn question(&mut self, ui: &mut Ui, all: Rect) {
        let Some(q) = &self.ask else { return };
        let layer = egui::LayerId::new(egui::Order::Foreground, Id::new("question"));
        let top = ui.new_child(egui::UiBuilder::new().layer_id(layer).max_rect(all));
        let p = top.painter().clone();
        p.rect_filled(all, 0.0, Color32::from_black_alpha(170));
        let veil = top.interact(all, Id::new("veil"), Sense::click());
        let w = 560.0f32.min(all.width() - 60.0);
        let title = lay(&p, &q.title, 24.0, TEXT, w - 56.0, 2);
        let words = if q.wait { format!("{}\n{}", q.text, t("Looking what goes along…", "Смотрю, что уйдёт вместе…")) } else { q.text.clone() };
        let body = lay(&p, &words, 17.0, DIM, w - 56.0, 9);
        let warn = lay(&p, &q.warn, 17.0, BAD, w - 56.0, 4);
        let wh = if q.warn.is_empty() { 0.0 } else { warn.size().y + 10.0 };
        let h = 28.0 + title.size().y + 12.0 + body.size().y + wh + 26.0 + 48.0 + 26.0;
        let r = Rect::from_center_size(all.center(), vec2(w, h));
        p.rect_filled(r, 20.0, BAR);
        let mut y = r.top() + 28.0;
        let th = title.size().y;
        p.galley(pos2(r.left() + 28.0, y), title, TEXT);
        y += th + 12.0;
        let bh = body.size().y;
        p.galley(pos2(r.left() + 28.0, y), body, DIM);
        if wh > 0.0 {
            p.galley(pos2(r.left() + 28.0, y + bh + 10.0), warn, BAD);
        }
        let y = r.bottom() - 74.0;
        let bw = (w - 56.0 - 14.0) / 2.0;
        let mut said = None;
        let names = if q.no { vec![t("I see", "Понятно")] } else { vec![t("Cancel", "Отмена"), q.yes] };
        for (i, name) in names.into_iter().enumerate() {
            let b = Rect::from_min_size(pos2(r.left() + 28.0 + i as f32 * (bw + 14.0), y), vec2(bw, 48.0));
            let resp = top.interact(b, Id::new(("answer", i)), Sense::click());
            button(&p, b, name, false, q.on_yes == (i == 1), resp.hovered());
            if resp.clicked() {
                said = Some(i == 1);
            }
        }
        if let Some(s) = said {
            self.answer(Some(s));
        } else if veil.clicked() && !r.contains(ui.input(|i| i.pointer.interact_pos()).unwrap_or(r.center())) {
            self.ask = None;
        }
    }
}

#[test]
fn enlarged_only_where_there_is_room() {
    // A handheld at its scale, a laptop, a TV at 4K without any scale.
    assert_eq!(zoom(vec2(1280.0, 720.0)), 1.0);
    assert_eq!(zoom(vec2(1600.0, 900.0)), 1.0);
    assert!(zoom(vec2(3840.0, 2160.0)) > 2.0);
    // Half a small screen: smaller, but all of it is there.
    assert!(zoom(vec2(640.0, 720.0)) < 0.75);
}
