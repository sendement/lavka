//! What nobody needs any more: pacman's packages that came along and were
//! left, Flatpak's unused runtimes, NixOS's old versions. It is only listed
//! here; what goes is marked by the user.

use std::collections::HashSet;
use std::process::{Command, Stdio};

use crate::catalog::Source;
use crate::i18n::t;
use crate::pacman::{self, Plan};
use crate::work::{Op, Step, dry, pretend};
use crate::{flatpak, nix};

#[derive(Clone, Debug, PartialEq)]
pub struct Junk {
    pub source: Source,
    /// A package; "id//branch"; a version's number, or `nix::REST`.
    pub id: String,
    pub name: String,
    /// What it is, or why it is not marked.
    pub note: String,
    /// 0: not known by itself.
    pub bytes: u64,
    /// Flatpak: for everyone.
    pub system: bool,
    pub on: bool,
}

/// Reads only.
pub fn find(pacman: bool, flatpak: bool, nix: bool) -> Vec<Junk> {
    std::thread::scope(|x| {
        let p = x.spawn(|| if pacman { orphans() } else { Vec::new() });
        let f = x.spawn(|| if flatpak { flatpak::unused() } else { Vec::new() });
        let n = if nix { nix::old() } else { Vec::new() };
        [p.join().unwrap_or_default(), f.join().unwrap_or_default(), n].concat()
    })
}

/// Pacman does not know if the user has come to use a thing that once came
/// along, so what can be used by itself is not marked, and it is told why.
fn orphans() -> Vec<Junk> {
    let names = pacman::orphans();
    let own = pacman::installed();
    let files = pacman::files(&names);
    let ours = built_with();
    names
        .into_iter()
        .filter_map(|n| {
            let i = &own.get(&n)?.info;
            let used = files.get(&n).and_then(|f| use_of(f));
            let ours = ours.contains(&n);
            let note = match (ours, used) {
                (true, _) => t("Only needed for building from the AUR", "Нужен был только для сборки из AUR").to_owned(),
                (_, Some(u)) => format!("{}: {}", u, i.about),
                _ => i.about.clone(),
            };
            Some(Junk { source: Source::Pacman, name: n.clone(), note, bytes: pacman::bytes(&i.size), system: true, on: (ours || used.is_none()) && !pacman::serious(&n), id: n })
        })
        .collect()
}

/// How it may be of use though no package needs it.
fn use_of(files: &[String]) -> Option<&'static str> {
    let any = |f: &dyn Fn(&str) -> bool| files.iter().any(|x| !x.ends_with('/') && f(x));
    if any(&|f| f.starts_with("/usr/share/applications/")) {
        Some(t("A program", "Программа"))
    } else if any(&|f| f.starts_with("/usr/bin/")) {
        Some(t("Has a command", "Есть своя команда"))
    } else if any(&|f| ["/qml/", "/plugins/", "/site-packages/", "/systemd/", "/modules/"].iter().any(|k| f.contains(k))) {
        Some(t("Others may load it", "Могут подгружать другие"))
    } else if any(&|f| f.ends_with(".so") || f.contains(".so.")) {
        // What was built by hand pacman knows nothing of.
        Some(t("A library: programs built by hand may need it", "Библиотека, может быть нужна собранному вручную"))
    } else {
        None
    }
}

fn record() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME").map(Into::into).or_else(|| Some(std::path::PathBuf::from(std::env::var_os("HOME")?).join(".local/share")))?;
    Some(base.join("lavka/for-builds"))
}

fn built_with() -> HashSet<String> {
    record().and_then(|f| std::fs::read_to_string(f).ok()).map(|s| s.lines().map(str::to_owned).collect()).unwrap_or_default()
}

/// These were put in for a build; whether something needs them later,
/// pacman knows.
pub fn remember(names: impl Iterator<Item = String>) {
    let Some(f) = record() else { return };
    let mut all = built_with();
    all.extend(names);
    let mut all: Vec<String> = all.into_iter().collect();
    all.sort();
    let _ = f.parent().map(std::fs::create_dir_all);
    let _ = std::fs::write(f, all.join("\n") + "\n");
}

/// What goes with the marked ones, and how much is freed.
pub fn plan(all: &[Junk]) -> Result<Plan, String> {
    let of = |s: Source| all.iter().filter(move |j| j.source == s && j.on);
    let names: Vec<String> = of(Source::Pacman).map(|j| j.id.clone()).collect();
    let mut p = if names.is_empty() { Plan::default() } else { pacman::plan(&names)? };
    p.bytes += of(Source::Flatpak).map(|j| j.bytes).sum::<u64>();
    if of(Source::Nix).next().is_some() {
        p.bytes += nix::frees(&of(Source::Nix).filter_map(|j| j.id.parse().ok()).collect::<Vec<_>>());
    }
    Ok(p)
}

/// `what`: names as in `Junk`, and if for everyone. Only what still is
/// unneeded goes: the list may be old by now.
pub fn run(source: Source, what: &[(String, String, bool)], tell: &mut dyn FnMut(Step)) -> Result<Option<String>, String> {
    if dry() {
        pretend(tell);
        return Ok(None);
    }
    match source {
        Source::Pacman | Source::Aur => {
            let now = pacman::orphans();
            let names: Vec<String> = what.iter().map(|w| w.0.clone()).filter(|n| now.contains(n)).collect();
            if !names.is_empty() {
                pacman::run(Op::Remove, &names, tell)?;
            }
            Ok(None)
        }
        Source::Flatpak => {
            let now = flatpak::unused();
            for system in [false, true] {
                let ids: Vec<&str> = what.iter().filter(|w| w.2 == system && now.iter().any(|j| j.id == w.0 && j.system == system)).map(|w| w.0.as_str()).collect();
                if !ids.is_empty() {
                    flatpak::drop_unused(&ids, system, tell)?;
                }
            }
            Ok(None)
        }
        Source::Nix => nix::clean(&what.iter().filter_map(|w| w.0.parse().ok()).collect::<Vec<_>>(), tell),
    }
}

/// Out of the listing without asking anything of its own.
pub fn quiet(cmd: &str, args: &[&str]) -> Command {
    let mut c = Command::new(cmd);
    c.args(args).env("LC_ALL", "C.UTF-8").env("LANGUAGE", "C").stdin(Stdio::null()).stderr(Stdio::null());
    c
}

#[test]
fn of_use_by_itself() {
    let f = |s: &[&str]| use_of(&s.iter().map(|x| x.to_string()).collect::<Vec<_>>()).is_some();
    assert!(f(&["/usr/bin/", "/usr/bin/konsole", "/usr/share/applications/org.kde.konsole.desktop"]));
    assert!(f(&["/usr/bin/", "/usr/bin/go"]));
    assert!(f(&["/usr/lib/qt6/qml/org/kde/x/libx.so"]));
    assert!(f(&["/usr/lib/", "/usr/lib/libmng.so.2", "/usr/include/libmng.h"]));
    assert!(!f(&["/usr/", "/usr/bin/", "/usr/include/CLI/CLI.hpp"]));
}
