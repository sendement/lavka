//! The user's own settings: ~/.config/lavka/config.json.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Which of `draw::ACCENTS`.
    pub accent: usize,
    /// The side panel: 0 by the window's width, 1 with names, 2 only icons.
    pub side: u8,
    /// In percent.
    pub scale: u16,
    /// 0 the system's, 1 English, 2 Russian.
    pub lang: u8,
    /// The AUR's packages are shown.
    pub aur: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config { accent: 0, side: 0, scale: 100, lang: 0, aur: true }
    }
}

pub const SCALES: [u16; 5] = [80, 90, 100, 115, 130];

fn file() -> Option<PathBuf> {
    // Tests neither read the user's nor write there.
    if cfg!(test) { None } else { Some(dirs::config_dir()?.join("lavka/config.json")) }
}

impl Config {
    pub fn load() -> Config {
        file().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        let (Some(f), Ok(s)) = (file(), serde_json::to_vec_pretty(self)) else { return };
        let _ = std::fs::create_dir_all(f.parent().unwrap_or(&f));
        let part = f.with_extension("part");
        if std::fs::write(&part, s).is_ok() {
            let _ = std::fs::rename(&part, &f);
        }
    }

    pub fn apply(&self) {
        crate::ui::draw::set_accent(self.accent);
        match self.lang {
            0 => crate::i18n::detect(),
            n => crate::i18n::set_ru(n == 2),
        }
    }
}

#[test]
fn an_older_file_is_read() {
    let c: Config = serde_json::from_str(r#"{"accent":3,"gone":1}"#).unwrap();
    assert_eq!(c, Config { accent: 3, ..Default::default() });
}
