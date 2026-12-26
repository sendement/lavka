//! The keyboard on the screen, for a gamepad: Polka's and Lenta's keys and
//! layouts (`keyboard`), docked at the bottom, what is found above it.

use crate::i18n;
use crate::input::Action;
use crate::keyboard::{self, OskKey, Slot};

pub struct Osk {
    pub row: usize,
    pub col: usize,
    pub layout: usize,
    pub shift: bool,
    pub caps: bool,
    prev: Option<char>,
}

impl Osk {
    pub fn new() -> Osk {
        // On "q", or that key in its layout.
        Osk { row: 1, col: 1, layout: keyboard::last_layout(), shift: false, caps: false, prev: None }
    }

    pub fn key(&self, row: usize, col: usize) -> OskKey {
        match keyboard::row(row).get(col).map(|k| k.0) {
            Some(Slot::Ch(i)) => OskKey::Char(keyboard::char_at(self.layout, row, i, self.shift, self.caps).unwrap_or(' ')),
            Some(Slot::Key(k)) => k,
            None => OskKey::Ok,
        }
    }

    /// False: done with it.
    pub fn input(&mut self, a: Action, text: &mut String) -> bool {
        let rows = keyboard::ROWS;
        let len = keyboard::row(self.row).len();
        match a {
            Action::Up | Action::Down => {
                // The key under the same spot, as on a real keyboard.
                let x = keyboard::center(self.row, self.col);
                self.row = (self.row + if a == Action::Up { rows - 1 } else { 1 }) % rows;
                self.col = keyboard::nearest(self.row, x);
            }
            Action::Left => self.col = (self.col + len - 1) % len,
            Action::Right => self.col = (self.col + 1) % len,
            Action::Accept => return self.press(self.key(self.row, self.col), text),
            Action::Select => return self.press(OskKey::Backspace, text),
            Action::Actions => return self.press(OskKey::Space, text),
            Action::LeftTrigger => return self.press(OskKey::Shift, text),
            Action::View => return self.press(OskKey::Lang, text),
            Action::Back | Action::Menu | Action::RightTrigger => return false,
            _ => {}
        }
        true
    }

    pub fn press(&mut self, key: OskKey, text: &mut String) -> bool {
        match key {
            OskKey::Shift => self.shift = !self.shift,
            OskKey::Caps => self.caps = !self.caps,
            OskKey::Lang => {
                self.layout = keyboard::next_layout(self.layout);
                keyboard::set_last_layout(self.layout);
                self.prev = None;
            }
            OskKey::Char(_) | OskKey::Space => {
                let c = if let OskKey::Char(c) = key { c } else { ' ' };
                let before = text.chars().last();
                let whole = self.prev.filter(|p| before == Some(*p)).and_then(|p| keyboard::compose(self.layout, p, c));
                match whole {
                    Some(w) => {
                        text.pop();
                        text.push_str(&w);
                    }
                    None if text.chars().count() < 100 => text.push(c),
                    None => {}
                }
                self.prev = text.chars().last();
                self.shift = false;
            }
            OskKey::Backspace => {
                text.pop();
                self.prev = None;
            }
            OskKey::Enter | OskKey::Ok => return false,
            _ => {}
        }
        true
    }
}

/// English and the interface's own; opened in the latter.
pub fn choose_layouts() {
    keyboard::set_enabled(&keyboard::default_codes(if i18n::ru() { "ru" } else { "en" }));
}

#[test]
fn typing_with_a_pad() {
    let mut o = Osk::new();
    let mut s = String::new();
    assert!(o.input(Action::Accept, &mut s) && o.input(Action::Right, &mut s) && o.input(Action::Accept, &mut s));
    assert_eq!(s, "qw");
    assert!(o.input(Action::Select, &mut s) && o.input(Action::LeftTrigger, &mut s) && o.input(Action::Accept, &mut s));
    assert_eq!(s, "qW");
    assert!(!o.input(Action::Back, &mut s));
}
