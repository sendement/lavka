//! Scripts of the AUR, to be read before they are built.

use egui::{Color32, FontId, Id, Rect, Sense, Ui, pos2, vec2};

use super::draw::*;
use super::{PAD, Scroll};
use crate::app::App;
use crate::aur::{Review, odd};
use crate::i18n::t;

const LINE: f32 = 21.0;
const SIZE: f32 = 14.5;

enum Row {
    Base(String),
    Fact(String, Color32),
    File(String),
    Code(String, Color32),
}

/// Everything in rows of one height; long lines are broken, never cut:
/// what is not seen must not be there.
fn rows(r: &Review, wide: usize) -> Vec<Row> {
    let mut v = Vec::new();
    let fact = |v: &mut Vec<Row>, s: String, color: Color32| {
        let mut l = String::new();
        for w in s.split(' ') {
            if !l.is_empty() && l.chars().count() + w.chars().count() > wide.max(20) {
                v.push(Row::Fact(std::mem::take(&mut l), color));
            }
            l += w;
            l.push(' ');
        }
        v.push(Row::Fact(l, color));
    };
    let code = |v: &mut Vec<Row>, l: &str, color: Color32| {
        let l = l.replace('\t', "    ");
        // Marks that would hide or turn text around are shown as such.
        let l: Vec<char> = l.chars().map(|c| if c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}') { '�' } else { c }).collect();
        let color = if odd(&l.iter().collect::<String>()) || l.contains(&'�') { BAD } else { color };
        if l.is_empty() {
            v.push(Row::Code(String::new(), color));
        }
        v.extend(l.chunks(wide.max(20)).map(|c| Row::Code(c.iter().collect(), color)));
    };
    if !r.repo.is_empty() {
        fact(&mut v, format!("{}: {}", t("Will come from pacman", "Придут из pacman"), r.repo.join(", ")), DIM);
    }
    for b in &r.bases {
        v.push(Row::Base(if b.along { format!("{} ({})", b.name, t("needed by it", "нужна для сборки или работы")) } else { b.name.clone() }));
        if !b.hosts.is_empty() {
            fact(&mut v, format!("{}: {}", t("Downloads from", "Скачивает с"), b.hosts.join(", ")), DIM);
        }
        if b.orphan {
            v.push(Row::Fact(t("Nobody looks after this script now", "За этим скриптом сейчас никто не следит").into(), BAD));
        }
        if b.old {
            v.push(Row::Fact(t("Marked as out of date", "Помечен как устаревший").into(), accent()));
        }
        if b.votes < 5 {
            v.push(Row::Fact(format!("{}: {}", t("Few have voted for it", "За него мало кто голосовал"), b.votes), accent()));
        }
        if let Some(d) = &b.diff {
            if d.trim().is_empty() {
                v.push(Row::Fact(t("Not changed since you built it last", "Не менялся с прошлой сборки").into(), GOOD));
            } else {
                v.push(Row::File(t("What changed since you built it last", "Что изменилось с прошлой сборки").into()));
                for l in d.lines() {
                    let c = match l.chars().next() {
                        Some('+') => GOOD,
                        Some('-') => DIM,
                        _ => TEXT,
                    };
                    code(&mut v, l, c);
                }
            }
        }
        for (name, s) in &b.files {
            v.push(Row::File(name.clone()));
            match s {
                Some(s) => s.lines().for_each(|l| code(&mut v, l, if l.trim_start().starts_with('#') { DIM } else { TEXT })),
                None => v.push(Row::Fact(t("Not a text: it cannot be shown", "Не текст: показать нельзя").into(), BAD)),
            }
        }
    }
    v
}

impl App {
    pub(super) fn review(&mut self, ui: &mut Ui, area: Rect, yes: &mut bool, down: &mut Scroll) {
        let Some(x) = &self.reading else { return };
        let p = ui.painter().clone();
        let left = area.left() + PAD;
        let w = area.width() - 2.0 * PAD;
        let names: Vec<String> = x.wants.iter().map(|w| self.name(&w.id)).collect();
        let r = match &x.got {
            None => {
                let c = area.center();
                let g = lay(&p, t("Fetching the scripts…", "Скачиваю скрипты сборки…"), 22.0, DIM, w, 1);
                p.galley(pos2(c.x - g.size().x / 2.0, c.y - 50.0), g, DIM);
                progress(&p, Rect::from_center_size(c, vec2(320.0, 8.0)), None, ui.input(|i| i.time));
                return ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
            }
            Some(Err(e)) => {
                let g = lay(&p, e, 20.0, BAD, w.min(800.0), 6);
                p.galley(area.center() - g.size() / 2.0, g, BAD);
                return;
            }
            Some(Ok(r)) => r.clone(),
        };
        let mut y = area.top() + 18.0;
        y += text(&p, pos2(left, y), &format!("{}: {}", t("Read before building", "Прочитайте перед сборкой"), names.join(", ")), 23.0, TEXT, w, 1).y + 4.0;
        let about = t(
            "The script runs with your rights, and the package is put in as root. Lines worth a look are red, but the rest is not promised to be safe.",
            "Скрипт выполнится с вашими правами, а пакет установится от root. Подозрительные строки красные, но и остальные не обязательно безопасны.",
        );
        y += text(&p, pos2(left, y), about, 15.0, DIM, w, 2).y + 12.0;
        let mut bx = left;
        let mut pressed = None;
        for (i, name) in [t("Cancel", "Отмена"), t("Build and install", "Собрать и установить")].into_iter().enumerate() {
            let b = Rect::from_min_size(pos2(bx, y), vec2(button_width(&p, name), 44.0));
            bx = b.right() + 12.0;
            let resp = ui.interact(b, Id::new(("review", i)), Sense::click());
            button(&p, b, name, i == 1, *yes == (i == 1), resp.hovered());
            if resp.clicked() {
                pressed = Some(i == 1);
            }
        }
        let body = Rect::from_min_max(pos2(area.left(), y + 58.0), area.max);
        Self::drag(ui, body, down);
        let font = FontId::monospace(SIZE);
        let one = p.layout_no_wrap("mmmmmmmmmm".into(), font.clone(), TEXT).size().x / 10.0;
        let rows = rows(&r, ((w - 24.0) / one) as usize);
        let tall = |r: &Row| if matches!(r, Row::Base(_)) { 44.0 } else if matches!(r, Row::File(_)) { 34.0 } else { LINE };
        let whole: f32 = rows.iter().map(tall).sum::<f32>() + 30.0;
        if down.step(whole - body.height(), ui.input(|i| i.stable_dt).min(0.05)) {
            ui.ctx().request_repaint();
        }
        let q = p.with_clip_rect(body);
        q.rect_filled(body, 0.0, Color32::from_rgb(10, 10, 11));
        let mut y = body.top() + 8.0 - down.at;
        for r in &rows {
            let h = tall(r);
            if y + h > body.top() && y < body.bottom() {
                match r {
                    Row::Base(s) => {
                        line(&q, pos2(left, y + 24.0), s, 21.0, accent(), w);
                    }
                    Row::Fact(s, c) => {
                        line(&q, pos2(left, y + LINE / 2.0), s, 15.0, *c, w);
                    }
                    Row::File(s) => {
                        q.rect_filled(Rect::from_min_size(pos2(left - 8.0, y + 6.0), vec2(w + 16.0, 24.0)), 6.0, CARD);
                        line(&q, pos2(left, y + 18.0), s, 15.0, TEXT, w);
                    }
                    Row::Code(s, c) => {
                        let g = q.layout_no_wrap(s.clone(), font.clone(), *c);
                        q.galley(pos2(left, y + 1.0), g, *c);
                    }
                }
            }
            y += h;
        }
        let most = whole - body.height();
        if most > 0.0 {
            let th = (body.height() * body.height() / whole).max(30.0);
            let ty = body.top() + (body.height() - th) * (down.at / most).clamp(0.0, 1.0);
            q.rect_filled(Rect::from_min_size(pos2(area.right() - 12.0, ty), vec2(5.0, th)), 2.5, CARD_ON);
        }
        if let Some(b) = pressed {
            self.by_pad = false;
            if b { self.build() } else { self.handle(crate::input::Action::Back) }
        }
    }
}

#[test]
fn nothing_is_hidden() {
    use crate::aur::Base;
    let long = "x".repeat(90) + "curl";
    let b = Base { name: "a".into(), files: vec![("PKGBUILD".into(), Some(format!("ok\n{long}\n\u{202e}evil\n"))), ("bin".into(), None)], votes: 9, ..Default::default() };
    let v = rows(&Review { bases: vec![b], repo: vec![], ..Default::default() }, 40);
    let all: String = v.iter().map(|r| if let Row::Code(s, _) = r { s.as_str() } else { "" }).collect();
    assert_eq!(all, format!("ok{long}�evil"));
    assert!(v.iter().any(|r| matches!(r, Row::Code(s, c) if s.contains("evil") && *c == BAD)));
    assert!(v.iter().any(|r| matches!(r, Row::Fact(_, c) if *c == BAD)));
}
