//! Launchers of installed programs: their name, icon, and starting them.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Launcher {
    pub file: PathBuf,
    pub name: String,
    pub about: String,
    pub icon: String,
    /// Not for the menu.
    pub hidden: bool,
}

pub fn read(file: &str, lang: &str) -> Option<Launcher> {
    let l = parse(&std::fs::read_to_string(file).ok()?, lang)?;
    Some(Launcher { file: file.into(), ..l })
}

fn parse(s: &str, lang: &str) -> Option<Launcher> {
    let mut l = Launcher::default();
    let (name, about) = (format!("Name[{lang}]"), format!("Comment[{lang}]"));
    let mut own = (false, false);
    for line in s.lines().skip_while(|l| l.trim() != "[Desktop Entry]").skip(1).take_while(|l| !l.starts_with('[')) {
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim();
        match k.trim() {
            k if k == name => (l.name, own.0) = (v.into(), true),
            k if k == about => (l.about, own.1) = (v.into(), true),
            "Name" if !own.0 => l.name = v.into(),
            "Comment" if !own.1 => l.about = v.into(),
            "Icon" => l.icon = v.into(),
            "NoDisplay" | "Hidden" if v == "true" => l.hidden = true,
            "Type" if v != "Application" => return None,
            _ => {}
        }
    }
    (!l.name.is_empty()).then_some(l)
}

pub fn icon(name: &str) -> Option<PathBuf> {
    if name.starts_with('/') {
        return Some(PathBuf::from(name)).filter(|f| f.is_file());
    }
    if name.is_empty() || name.contains('/') {
        return None;
    }
    let sizes = ["256x256", "128x128", "scalable", "512x512", "96x96", "64x64", "48x48"];
    let user = PathBuf::from("/etc/profiles/per-user").join(std::env::var("USER").unwrap_or_default()).join("share");
    let tops = [PathBuf::from("/usr/share"), PathBuf::from("/run/current-system/sw/share"), user];
    let dirs = tops.iter().flat_map(|t| sizes.map(|s| t.join("icons/hicolor").join(s).join("apps"))).collect::<Vec<_>>();
    let all = dirs.iter().chain([&PathBuf::from("/usr/share/pixmaps")]).flat_map(|d| ["png", "svg"].map(|e| d.join(format!("{name}.{e}")))).collect::<Vec<_>>();
    all.into_iter().find(|f| f.is_file())
}

pub fn start(file: &Path) {
    use std::os::unix::process::CommandExt;
    let mut c = Command::new("gio");
    c.arg("launch").arg(file).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
    if let Ok(mut child) = c.spawn() {
        std::thread::spawn(move || child.wait());
    }
}

#[test]
fn a_launcher() {
    let s = "[Desktop Entry]\nType=Application\nName[ru]=Полка\nName=Polka\nComment=Files\nIcon=polka\nNoDisplay=false\n[Desktop Action x]\nName=New window\n";
    let l = parse(s, "ru").unwrap();
    assert_eq!((l.name.as_str(), l.about.as_str(), l.icon.as_str(), l.hidden), ("Полка", "Files", "polka", false));
    assert_eq!(parse(s, "en").unwrap().name, "Polka");
    assert!(parse("[Desktop Entry]\nType=Link\nName=x\n", "en").is_none());
}
