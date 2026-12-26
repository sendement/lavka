//! The system's font for the interface (by fontconfig), one with the rare
//! signs and one with Chinese, Japanese and Korean after it.

use std::sync::Arc;

fn matched(pattern: &str) -> Option<egui::FontData> {
    let out = std::process::Command::new("fc-match").args(["-f", "%{file}\n%{index}", pattern]).output().ok()?;
    let s = String::from_utf8(out.stdout).ok()?;
    let (file, index) = s.split_once('\n')?;
    if !["ttf", "otf", "ttc", "otc"].iter().any(|e| file.to_lowercase().ends_with(e)) {
        return None;
    }
    let mut font = egui::FontData::from_owned(std::fs::read(file).ok()?);
    font.index = face(index);
    Some(font)
}

/// The face's number in its file: fontconfig keeps a variable font's named
/// style in the upper half, and egui panics on such a number.
fn face(index: &str) -> u32 {
    index.trim().parse::<u32>().unwrap_or(0) & 0xffff
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let list = [("sans", "sans-serif"), ("signs", "sans-serif:charset=2039 203a 21bb 2022 21e7 232b 21c4 23ce 2713"), ("cjk", "sans-serif:lang=ja")];
    for (i, (name, pattern)) in list.into_iter().enumerate() {
        if let Some(f) = matched(pattern) {
            fonts.font_data.insert(name.into(), Arc::new(f));
            let family = fonts.families.entry(egui::FontFamily::Proportional).or_default();
            family.insert(i.min(family.len()), name.into());
        }
    }
    ctx.set_fonts(fonts);
}

#[test]
fn a_named_style_is_not_a_face() {
    assert_eq!((face("0"), face("2"), face("262145"), face("")), (0, 2, 1, 0));
}
