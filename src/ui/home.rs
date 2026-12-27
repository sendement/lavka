//! The shelves one under another: two rows of each, the rest on demand.

use super::*;
use crate::app::{Cell, cells};

const HEAD: f32 = 46.0;
const UNDER: f32 = 18.0;
const PITCH: f32 = CARD_H + GAP;

fn height(cells: usize, cols: usize) -> f32 {
    if cells == 0 { 0.0 } else { HEAD + cells.div_ceil(cols) as f32 * PITCH + UNDER }
}

impl App {
    pub(super) fn home(&mut self, ui: &mut Ui, area: Rect, row: &mut usize, at: &mut usize, open: &mut [bool], down: &mut Scroll) -> Option<String> {
        let dt = ui.input(|i| i.stable_dt).min(0.05);
        Self::drag(ui, area, down);
        let (cols, w) = columns(area);
        self.columns = cols;
        let all: Vec<Vec<Cell>> = (0..self.shelves.len()).map(|i| cells(self.shelves[i].len(), self.whole[i], cols, open[i])).collect();
        // The window may have become narrower, a shelf shorter.
        if all[*row].is_empty() {
            *row = all.iter().position(|c| !c.is_empty()).unwrap_or(0);
        }
        *at = (*at).min(all[*row].len().saturating_sub(1));
        let tops: Vec<f32> = all
            .iter()
            .scan(14.0, |y, c| {
                let top = *y;
                *y += height(c.len(), cols);
                Some(top)
            })
            .collect();
        let whole = tops.last().map_or(0.0, |t| t + height(all[all.len() - 1].len(), cols));
        // A folded shelf is shown whole, an unfolded one by its rows.
        let (top, line_no) = (tops[*row], (*at / cols) as f32);
        let from = if line_no == 0.0 { top - 14.0 } else { top + HEAD + line_no * PITCH - 12.0 };
        let to = if open[*row] { top + HEAD + (line_no + 1.0) * PITCH } else { top + height(all[*row].len(), cols) - UNDER };
        down.show(if open[*row] { from } else { top - 14.0 }, to, area.height());
        if down.step(whole - area.height(), dt) {
            ui.ctx().request_repaint();
        }
        let mut opened = None;
        let mut hit = None;
        for (i, list) in all.iter().enumerate() {
            let y = area.top() + tops[i] - down.at;
            if list.is_empty() || y > area.bottom() || y + height(list.len(), cols) < area.top() {
                continue;
            }
            // A program may stand on two shelves.
            let mut ui = ui.new_child(egui::UiBuilder::new().id_salt(("shelf", i)).max_rect(area));
            let ui = &mut ui;
            let p = ui.painter().clone();
            line(&p, pos2(area.left() + PAD, y + 22.0), picks::SHELVES[i].title(), 21.0, if *row == i { TEXT } else { DIM }, 600.0);
            for (k, cell) in list.iter().enumerate() {
                let r = Rect::from_min_size(pos2(area.left() + PAD + (k % cols) as f32 * (w + GAP), y + HEAD + (k / cols) as f32 * PITCH), vec2(w, CARD_H));
                if r.top() > area.bottom() || r.bottom() < area.top() {
                    continue;
                }
                let on = *row == i && *at == k;
                if let Cell::Card(n) = cell {
                    let id = self.shelves[i][*n].clone();
                    if self.card(ui, r, &id, on) {
                        (*row, *at) = (i, k);
                        opened = Some(id);
                    }
                } else if self.tile(ui, r, i, *cell, on) {
                    hit = Some((i, k, *cell));
                }
            }
        }
        if let Some((i, k, cell)) = hit {
            (*row, *at) = (i, k);
            self.by_pad = false;
            down.follow = true;
            match cell {
                Cell::More(_) => open[i] = true,
                Cell::Less => open[i] = false,
                Cell::All => self.open_shelf(i),
                Cell::Card(_) => {}
            }
        }
        opened
    }

    /// "11 more", "The whole category", "Fold"; true when clicked.
    fn tile(&mut self, ui: &mut Ui, r: Rect, shelf: usize, cell: Cell, on: bool) -> bool {
        let on = on && self.side.is_none();
        let what = std::mem::discriminant(&cell);
        let resp = ui.interact(r, ui.id().with(("tile", what)), Sense::click());
        let p = ui.painter().clone();
        p.rect_filled(r, 12.0, card_fill(on, resp.hovered()));
        let pic = Rect::from_min_size(r.min + vec2(16.0, 20.0), vec2(72.0, 72.0));
        let (name, about) = match cell {
            Cell::More(n) => {
                let ids: Vec<String> = self.shelves[shelf].iter().rev().take(n).rev().cloned().collect();
                for (k, id) in ids.iter().take(4).enumerate() {
                    let at = pic.min + vec2((k % 2) as f32 * 38.0, (k / 2) as f32 * 38.0);
                    self.icon(&p, Rect::from_min_size(at, vec2(34.0, 34.0)), id);
                }
                let names: Vec<String> = ids.iter().take(4).filter_map(|i| Some(self.pkg(i)?.name.clone())).collect();
                (if crate::i18n::ru() { format!("Ещё {n}") } else { format!("{n} more") }, names.join(", "))
            }
            Cell::All => {
                icons::icon(&p, pic.center(), 34.0, icons::SHELVES[shelf], bright());
                (t("The whole category", "Вся категория").into(), programs(self.whole[shelf]))
            }
            _ => {
                icons::icon(&p, pic.center(), 34.0, icons::Ic::Fold, bright());
                (t("Fold", "Свернуть").into(), String::new())
            }
        };
        let x = pic.right() + 14.0;
        let room = r.right() - x - 14.0;
        if about.is_empty() {
            line(&p, pos2(x, r.center().y), &name, 18.0, TEXT, room);
        } else {
            let h = text(&p, pos2(x, r.top() + 20.0), &name, 18.0, TEXT, room, 1).y;
            text(&p, pos2(x, r.top() + 24.0 + h), &about, 14.5, DIM, room, 2);
        }
        if on {
            focus(&p, r, 12.0);
        }
        resp.clicked()
    }
}
