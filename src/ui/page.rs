//! A program's own page and its screenshots.

use egui::{Color32, Id, Rect, Sense, Ui, pos2, vec2};

use super::draw::*;
use super::{PAD, Scroll};
use crate::app::{App, Do, State};
use crate::catalog::{Art, Source};
use crate::i18n::t;
use crate::work::Op;

const SHOT_H: f32 = 236.0;

fn label(d: Do, wanted: bool) -> &'static str {
    match d {
        Do::Install => t("Install", "Установить"),
        Do::Update => t("Update", "Обновить"),
        Do::Open => t("Open", "Открыть"),
        Do::Remove => t("Remove", "Удалить"),
        Do::Basket if wanted => t("Out of the basket", "Из корзины"),
        Do::Basket => t("To the basket", "В корзину"),
        Do::Stop => t("Stop", "Остановить"),
        Do::From(s) => s.name(),
        Do::Try => t("Try it", "Попробовать"),
        Do::Site => t("Web site", "Сайт"),
    }
}

impl App {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn page(&mut self, ui: &mut Ui, area: Rect, id: &str, row: &mut usize, btn: &mut usize, shot: &mut usize, down: &mut Scroll, side: &mut Scroll) {
        let Some(k) = self.pkg(id) else { return };
        let dt = ui.input(|i| i.stable_dt).min(0.05);
        Self::drag(ui, area, down);
        let p = ui.painter().clone();
        let x = area.left() + PAD;
        let w = area.width() - 2.0 * PAD;
        let top = area.top() + 24.0 - down.at;
        // Who it is.
        self.icon(&p, Rect::from_min_size(pos2(x, top), vec2(112.0, 112.0)), id);
        let tx = x + 136.0;
        let tw = w - 136.0;
        let mut y = top + text(&p, pos2(tx, top - 4.0), &k.name, 32.0, TEXT, tw, 1).y;
        if !k.developer.is_empty() {
            y += text(&p, pos2(tx, y), &k.developer, 16.0, accent(), tw, 1).y + 4.0;
        }
        text(&p, pos2(tx, y), &k.summary, 18.0, DIM, tw, 2);
        // What to do with it.
        let mut y = top + 132.0;
        let buttons = self.buttons(id);
        *btn = (*btn).min(buttons.len().saturating_sub(1));
        let mut bx = x;
        let mut pressed = None;
        let taken = self.offer(id).map(|o| o.source);
        for (i, b) in buttons.iter().enumerate() {
            let name = label(*b, self.wanted(id).is_some());
            let from = matches!(b, Do::From(_));
            let r = Rect::from_min_size(pos2(bx, y), vec2(button_width(&p, name) - if from { 6.0 } else { 0.0 }, 46.0));
            // Too narrow for all of them: they go on below.
            let r = if r.right() > area.right() - PAD && bx > x {
                y += 54.0;
                Rect::from_min_size(pos2(x, y), r.size())
            } else {
                r
            };
            // The stores stand together, as one thing to choose.
            bx = r.right() + if from && matches!(buttons.get(i + 1), Some(Do::From(_))) { 4.0 } else { 12.0 };
            let resp = ui.interact(r, Id::new(("do", id, i)), Sense::click());
            button(&p, r, name, matches!(b, Do::Install | Do::Open | Do::Update) && i == 0, *row == 0 && *btn == i && self.side.is_none(), resp.hovered());
            if matches!(b, Do::From(s) if Some(*s) == taken) {
                p.rect_stroke(r, 10.0, egui::Stroke::new(1.5, accent()), egui::StrokeKind::Inside);
                p.circle_filled(pos2(r.left() + 12.0, r.center().y), 3.5, accent());
            }
            if resp.clicked() {
                (*row, *btn) = (0, i);
                pressed = Some(*b);
            }
        }
        if let Some(j) = self.job(id).cloned() {
            let bar = Rect::from_min_size(pos2(bx + 10.0, y + 30.0), vec2((area.right() - PAD - bx - 10.0).clamp(80.0, 460.0), 8.0));
            line(&p, pos2(bar.left(), y + 14.0), &self.job_words(&j), 16.0, TEXT, bar.width());
            let part = if let State::Going(s) = &j.state { s.percent } else { Some(0) };
            progress(&p, bar, part.filter(|_| j.op != Op::Remove || j.source != Source::Flatpak).map(|n| n as f32 / 100.0), ui.input(|i| i.time));
        } else if let Some(State::Failed(e)) = self.jobs.iter().rev().find(|j| j.id == id).map(|j| &j.state) {
            text(&p, pos2(bx + 10.0, y + 13.0), e, 16.0, BAD, area.right() - PAD - bx - 10.0, 2);
        }
        y += 48.0 + 18.0;
        // In short.
        let Some(o) = self.offer(id) else { return };
        let mut facts: Vec<(&str, String)> = Vec::new();
        facts.push((t("From", "Откуда"), if o.from.is_empty() { o.source.name().into() } else { format!("{} · {}", o.source.name(), o.from) }));
        let here = self.here(id, o.source).cloned();
        let version = here.as_ref().map(|i| i.version.clone()).filter(|v| !v.is_empty()).unwrap_or(o.version.clone());
        if !version.is_empty() {
            facts.push((t("Version", "Версия"), version));
        }
        if let Some(n) = self.news.iter().find(|n| o.source == Source::Pacman && n.name == o.id) {
            facts.push((t("Newer, comes with the system", "Новее, придёт с системой"), n.to.clone()));
        }
        if let Some(n) = self.aur_news.iter().find(|n| o.source == Source::Aur && n.name == o.id) {
            facts.push((t("Newer", "Новее"), n.to.clone()));
        }
        if let Some(e) = self.aur.as_ref().filter(|_| o.source == Source::Aur).and_then(|l| l.get(&o.id)) {
            facts.push((t("Votes", "Голосов"), e.num_votes.to_string()));
            if e.maintainer.is_none() {
                facts.push((t("Nobody looks after it", "Никто не следит"), "!".into()));
            }
            if e.out_of_date.is_some() {
                facts.push((t("Marked as old", "Помечена"), t("out of date", "устаревшей").into()));
            }
        }
        match (&here, o.sizes.as_ref().or_else(|| self.sizes.get(&o.id)?.as_ref())) {
            (Some(i), _) if !i.size.is_empty() => facts.push((t("Takes", "Занимает"), units(&i.size))),
            (None, Some((d, i))) => {
                facts.push((t("Download", "Скачать"), units(d)));
                facts.push((t("Will take", "Займёт"), units(i)));
            }
            _ => {}
        }
        if let Some(l) = licence(&k.license) {
            facts.push((t("Licence", "Лицензия"), l));
        }
        let mut fx = x;
        for (name, v) in facts {
            let a = lay(&p, name, 14.0, DIM, 200.0, 1);
            let b = lay(&p, &v, 16.0, TEXT, 300.0, 1);
            let fw = a.size().x.max(b.size().x) + 28.0;
            if fx + fw > area.right() - PAD {
                break;
            }
            let r = Rect::from_min_size(pos2(fx, y), vec2(fw, 52.0));
            p.rect_filled(r, 10.0, CARD);
            p.galley(r.min + vec2(14.0, 6.0), a, DIM);
            p.galley(r.min + vec2(14.0, 25.0), b, TEXT);
            fx = r.right() + 10.0;
        }
        y += 52.0 + 20.0;
        if o.source == Source::Aur {
            let s = t(
                "From the AUR: a script that anybody may have written. It is shown to you before it is built.",
                "Из AUR: скрипт сборки мог написать кто угодно. Перед сборкой я покажу его вам.",
            );
            y += text(&p, pos2(x, y - 6.0), s, 16.0, accent(), w, 3).y + 10.0;
        }
        if here.is_some() && !self.ours(&o) {
            let s = t("It is from your own configuration of the system: Lavka does not remove it.", "Она из ваших собственных настроек системы: Lavka её не убирает.");
            y += text(&p, pos2(x, y - 6.0), s, 16.0, DIM, w, 3).y + 10.0;
        }
        // How it looks.
        let n = k.shots.len();
        *shot = (*shot).min(n.saturating_sub(1));
        if n > 0 {
            let mut widths = Vec::new();
            for s in &k.shots {
                let tex = self.images.get(&Art::Url(s.small.clone()), 1000);
                let gone = tex.is_none() && self.images.failed(&Art::Url(s.small.clone()), 1000);
                widths.push((tex.as_ref().map_or(SHOT_H * 1.6, |t| SHOT_H * t.size_vec2().x / t.size_vec2().y.max(1.0)), tex, gone));
            }
            let from: f32 = widths[..*shot].iter().map(|s| s.0 + 14.0).sum();
            side.show(from, from + widths[*shot].0, w);
            let strip = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), SHOT_H));
            let along = ui.input(|i| i.smooth_scroll_delta.x);
            if along != 0.0 && ui.rect_contains_pointer(strip) {
                side.to -= along;
                side.follow = false;
            }
            let whole: f32 = widths.iter().map(|s| s.0 + 14.0).sum::<f32>() - 14.0;
            if side.step(whole - w, dt) {
                ui.ctx().request_repaint();
            }
            let mut sx = x - side.at;
            for (i, (sw, tex, gone)) in widths.iter().enumerate() {
                let r = Rect::from_min_size(pos2(sx, y), vec2(*sw, SHOT_H));
                sx += sw + 14.0;
                match tex {
                    Some(tex) => {
                        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                        p.add(egui::epaint::RectShape::filled(r, 12.0, Color32::WHITE).with_texture(tex.id(), uv));
                    }
                    None => {
                        p.rect_filled(r, 12.0, CARD);
                        if *gone {
                            let g = lay(&p, t("The picture did not load", "Снимок не загрузился"), 15.0, DIM, sw - 20.0, 2);
                            p.galley(r.center() - g.size() / 2.0, g, DIM);
                        }
                    }
                }
                if *row == 1 && *shot == i && self.side.is_none() {
                    focus(&p, r, 12.0);
                }
                if ui.interact(r, Id::new(("shot", id, i)), Sense::click()).clicked() {
                    self.by_pad = false;
                    (*row, *shot) = (1, i);
                    let tab = self.tab;
                    self.tabs[tab].push(crate::app::View::Shot { id: id.into(), n: i });
                }
            }
            y += SHOT_H + 22.0;
        }
        // What it is.
        let read = w.min(900.0);
        for a in &k.about {
            let pad = if a.starts_with('•') { 16.0 } else { 0.0 };
            y += text(&p, pos2(x + pad, y), a, 17.5, TEXT, read - pad, 200).y + if pad > 0.0 { 6.0 } else { 12.0 };
        }
        let whole = y + down.at - area.top() + 20.0;
        let most = (whole - area.height()).max(0.0);
        self.below = (most - down.to).max(0.0);
        if down.follow {
            down.to = if *row == 0 { 0.0 } else { (286.0f32 + SHOT_H + 20.0 - area.height()).max(0.0) };
        }
        if down.step(most, dt) {
            ui.ctx().request_repaint();
        }
        if let Some(b) = pressed {
            self.by_pad = false;
            self.press(id, b);
        }
    }

    pub(super) fn shot(&mut self, ui: &mut Ui, area: Rect, id: &str, n: &mut usize) {
        let Some(k) = self.pkg(id) else { return };
        let Some(s) = k.shots.get(*n) else { return };
        let p = ui.painter().clone();
        let room = area.shrink(16.0);
        // The small one until the big one is here.
        let tex = self.images.get(&Art::Url(s.full.clone()), 2000).or_else(|| self.images.get(&Art::Url(s.small.clone()), 1000));
        if let Some(tex) = tex {
            let z = tex.size_vec2();
            let r = Rect::from_center_size(room.center(), z * (room.width() / z.x).min(room.height() / z.y));
            p.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        let c = format!("{} / {}", *n + 1, k.shots.len());
        let g = lay(&p, &c, 15.0, TEXT, 200.0, 1);
        let r = Rect::from_center_size(pos2(area.center().x, area.bottom() - 26.0), g.size() + vec2(24.0, 10.0));
        p.rect_filled(r, 12.0, Color32::from_black_alpha(170));
        p.galley(r.center() - g.size() / 2.0, g, TEXT);
        let resp = ui.interact(area, Id::new("big-shot"), Sense::click());
        if resp.clicked() {
            self.by_pad = false;
            // The left and right thirds turn over, the middle closes.
            let at = resp.interact_pointer_pos().map_or(0.5, |q| (q.x - area.left()) / area.width());
            if at < 0.33 && *n > 0 {
                *n -= 1;
            } else if at > 0.67 && *n + 1 < k.shots.len() {
                *n += 1;
            } else {
                let tab = self.tab;
                self.tabs[tab].pop();
            }
        }
    }
}

/// "58.1 MB" → "58.1 МБ".
pub(super) fn units(s: &str) -> String {
    let s = &s.replace("KiB", "kB").replace("MiB", "MB").replace("GiB", "GB");
    if !crate::i18n::ru() {
        return s.clone();
    }
    [("B/s", "Б/с"), ("bytes/s", "байт/с"), ("kБ/с", "КБ/с"), ("MБ/с", "МБ/с"), (" bytes", " байт"), (" kB", " КБ"), (" MB", " МБ"), (" GB", " ГБ")].iter().fold(s.to_owned(), |s, (a, b)| s.replace(a, b))
}

/// A licence's name for a chip: the closed ones come as a long reference.
fn licence(s: &str) -> Option<String> {
    let s = s.trim();
    if s.is_empty() {
        None
    } else if s.starts_with("LicenseRef-proprietary") || s.to_lowercase().contains("proprietary") {
        Some(t("closed", "закрытая").into())
    } else if s.starts_with("LicenseRef") {
        Some(t("its own", "своя").into())
    } else {
        Some(s.to_owned())
    }
}

#[test]
fn chips() {
    crate::i18n::set_ru(true);
    assert_eq!(units("149.8 MB"), "149.8 МБ");
    assert_eq!((units("6.0 MB/s"), units("12 kB/s")), ("6.0 МБ/с".into(), "12 КБ/с".into()));
    assert_eq!(licence("LicenseRef-proprietary=https://x"), Some("закрытая".into()));
    assert_eq!(licence("GPL-2.0+"), Some("GPL-2.0+".into()));
    assert_eq!(licence(" "), None);
}
