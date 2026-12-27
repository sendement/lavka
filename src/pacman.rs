//! Arch and its kin by pacman: reading needs nobody's leave; changing goes
//! through pkexec, so the desktop's own window asks for the password.

use std::collections::HashMap;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::boot;
use crate::i18n::t;
use crate::work::{Op, Stage, Step, bare, dry, on_terminal, pretend};

/// A package of the repositories.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub name: String,
    pub repo: String,
    pub version: String,
    pub about: String,
    pub url: String,
    pub license: String,
    pub download: String,
    pub size: String,
}

/// An installed one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Own {
    pub info: Info,
    /// Asked for by the user, not brought along by another.
    pub chosen: bool,
}

fn ask(cmd: &str, args: &[&str]) -> Option<(bool, String, String)> {
    let out = Command::new(cmd).args(args).env("LC_ALL", "C.UTF-8").env("LANGUAGE", "C").stdin(Stdio::null()).output().ok()?;
    let s = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    Some((out.status.success(), s(&out.stdout), s(&out.stderr)))
}

fn lines(cmd: &str, args: &[&str]) -> Vec<String> {
    ask(cmd, args).map(|o| o.1.lines().map(str::to_owned).collect()).unwrap_or_default()
}

/// Not on SteamOS: its system is read-only and put anew by each update.
pub fn there() -> bool {
    let os = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    Path::new("/usr/bin/pacman").is_file() && Path::new("/var/lib/pacman/local").is_dir() && usable(&os)
}

fn usable(os_release: &str) -> bool {
    !os_release.lines().any(|l| matches!(l.trim(), "ID=steamos" | "ID=\"steamos\""))
}

pub fn is_name(s: &str) -> bool {
    !s.is_empty() && !s.starts_with(['-', '.']) && s.chars().all(|c| c.is_ascii_alphanumeric() || "@._+-".contains(c))
}

/// Every package once: of the repository that comes first, as pacman takes it.
pub fn all() -> Vec<Info> {
    let mut seen = std::collections::HashSet::new();
    ask("pacman", &["-Si"]).map(|o| blocks(&o.1)).unwrap_or_default().into_iter().map(|b| b.0).filter(|i| seen.insert(i.name.clone())).collect()
}

pub fn installed() -> HashMap<String, Own> {
    let all = ask("pacman", &["-Qi"]).map(|o| blocks(&o.1)).unwrap_or_default();
    all.into_iter().map(|(info, chosen)| (info.name.clone(), Own { chosen, info })).collect()
}

/// "Name            : firefox" by blocks; and if it was asked for by the user.
fn blocks(s: &str) -> Vec<(Info, bool)> {
    let mut out: Vec<(Info, bool)> = Vec::new();
    let mut at = (Info::default(), false);
    for l in s.lines().chain([""]) {
        if l.is_empty() {
            let done = std::mem::take(&mut at);
            if is_name(&done.0.name) {
                out.push(done);
            }
            continue;
        }
        // The next lines of a long list are set in.
        let Some((k, v)) = l.split_once(" : ").filter(|_| !l.starts_with(' ')) else { continue };
        let v = if v == "None" { "" } else { v };
        let to = match k.trim_end() {
            "Name" => &mut at.0.name,
            "Repository" => &mut at.0.repo,
            "Version" => &mut at.0.version,
            "Description" => &mut at.0.about,
            "URL" => &mut at.0.url,
            "Licenses" => &mut at.0.license,
            "Download Size" => &mut at.0.download,
            "Installed Size" => &mut at.0.size,
            "Install Reason" => {
                at.1 = v.starts_with("Explicitly");
                continue;
            }
            _ => continue,
        };
        *to = v.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    out
}

/// Which package each program's launcher is of.
pub fn launchers() -> Vec<(String, String)> {
    let mut files: Vec<String> = std::fs::read_dir("/usr/share/applications")
        .into_iter()
        .flatten()
        .flatten()
        .map(|f| f.path().to_string_lossy().into_owned())
        .filter(|f| f.ends_with(".desktop"))
        .collect();
    files.sort();
    let args: Vec<&str> = ["-Qo", "--"].into_iter().chain(files.iter().map(String::as_str)).collect();
    // "/usr/share/applications/a b.desktop is owned by name 1.0-1"
    lines("pacman", &args)
        .iter()
        .filter_map(|l| {
            let (file, who) = l.rsplit_once(" is owned by ")?;
            Some((who.split(' ').next()?.to_owned(), file.to_owned()))
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct New {
    pub name: String,
    pub from: String,
    pub to: String,
}

/// What is newer in the repositories, asked over the network into a list of
/// our own: the system's stays as it is, or installing one program would
/// need all the others to be updated. None: could not tell.
pub fn updates() -> Option<Vec<New>> {
    let db = crate::images::cache_root()?.join("pacman");
    std::fs::create_dir_all(&db).ok()?;
    let local = db.join("local");
    if !local.exists() {
        std::os::unix::fs::symlink("/var/lib/pacman/local", &local).ok()?;
    }
    let path = db.to_str()?;
    // Without the user it downloads as: only a real root may change to it.
    let conf = db.join("pacman.conf");
    let text = std::fs::read_to_string("/etc/pacman.conf").ok()?;
    std::fs::write(&conf, text.lines().filter(|l| !l.trim_start().starts_with("DownloadUser")).fold(String::new(), |s, l| s + l + "\n")).ok()?;
    let sync = ["pacman", "--config", conf.to_str()?, "-Sy", "--disable-sandbox-filesystem", "--logfile", "/dev/null", "--dbpath", path];
    // One left by a check cut short.
    let _ = std::fs::remove_file(db.join("db.lck"));
    // It wants to be root, if only in name. One of the two is there.
    let done = |cmd: &str, first: &str| ask(cmd, &[&[first], &sync[..]].concat()).is_some_and(|o| o.0);
    if !done("fakeroot", "--") && !done("unshare", "-r") {
        return None;
    }
    Some(news(&ask("pacman", &["-Qu", "--dbpath", path])?.1))
}

/// "name 1.0-1 -> 1.1-1", those held back by the user marked "[ignored]".
fn news(s: &str) -> Vec<New> {
    s.lines()
        .filter(|l| !l.ends_with("[ignored]"))
        .filter_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            let [name, from, "->", to] = w[..] else { return None };
            Some(New { name: name.into(), from: from.into(), to: to.into() })
        })
        .collect()
}

/// Came along with others and are needed by none now, not even as an option.
pub fn orphans() -> Vec<String> {
    lines("pacman", &["-Qdtq"]).into_iter().filter(|n| is_name(n) && !NEVER.contains(&n.as_str()) && !kernel(n)).collect()
}

pub fn files(names: &[String]) -> HashMap<String, Vec<String>> {
    let mut all: HashMap<String, Vec<String>> = HashMap::new();
    if !names.is_empty() {
        let args: Vec<&str> = ["-Ql", "--"].into_iter().chain(names.iter().map(String::as_str)).collect();
        for l in lines("pacman", &args) {
            if let Some((n, f)) = l.split_once(' ') {
                all.entry(n.into()).or_default().push(f.into());
            }
        }
    }
    all
}

/// "12.34 MiB", "469.9 MB".
pub fn bytes(s: &str) -> u64 {
    let s = s.replace('\u{a0}', " ");
    let mut w = s.split_whitespace();
    let (Some(Ok(n)), Some(u)) = (w.next().map(|n| n.replace(',', ".").parse::<f64>()), w.next()) else { return 0 };
    let base: f64 = if u.contains('i') { 1024.0 } else { 1000.0 };
    let up = "BKMGT".find(u.to_uppercase().chars().next().unwrap_or('B')).unwrap_or(0);
    (n * base.powi(up as i32)) as u64
}

pub fn serious(n: &str) -> bool {
    SERIOUS.contains(&n) || n.contains("nvidia")
}

/// What goes when these go.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// What only they needed.
    pub along: Vec<String>,
    pub bytes: u64,
    /// Of these the desktop may be made.
    pub serious: Vec<String>,
}

/// Without these the system does not start, or there is no way back.
const NEVER: &[&str] = &[
    "base", "bash", "coreutils", "dbus", "device-mapper", "filesystem", "gcc-libs", "glibc", "linux-firmware", "mkinitcpio", "pacman", "pam", "polkit",
    "shadow", "sudo", "systemd", "systemd-libs", "util-linux",
];
/// Without these there may be no picture, sound or network.
const SERIOUS: &[&str] = &[
    "bluez", "gdm", "hyprland", "gnome-shell", "gamescope", "inputplumber", "iwd", "kwin", "mesa", "networkmanager", "pad-shell", "pipewire", "plasma-desktop",
    "plasma-workspace", "sddm", "sway", "wireplumber", "wpa_supplicant", "xorg-xwayland",
];

fn kernel(n: &str) -> bool {
    n == "linux" || ["linux-cachyos", "linux-lts", "linux-zen", "linux-hardened", "linux-rt"].iter().any(|k| n.starts_with(k)) && !n.ends_with("-headers")
}

/// Err: why they cannot go.
pub fn plan(names: &[String]) -> Result<Plan, String> {
    if names.iter().any(|n| !is_name(n)) {
        return Err(t("A wrong name", "Неправильное имя").into());
    }
    let args: Vec<&str> = ["-Rsp", "--print-format", "%n %s", "--"].into_iter().chain(names.iter().map(String::as_str)).collect();
    let (ok, out, err) = ask("pacman", &args).ok_or_else(|| t("pacman did not start", "pacman не запустился").to_owned())?;
    if !ok {
        return Err(plainly(&format!("{out}\n{err}")));
    }
    weigh(names, &out)
}

fn weigh(names: &[String], out: &str) -> Result<Plan, String> {
    let mut p = Plan::default();
    for l in out.lines() {
        let Some((n, size)) = l.split_once(' ') else { continue };
        if NEVER.contains(&n) || kernel(n) {
            return Err(format!("{}: {n}", t("The system will not work without it", "Без этого система не будет работать")));
        }
        p.bytes += size.trim().parse::<u64>().unwrap_or(0);
        if serious(n) {
            p.serious.push(n.into());
        }
        if !names.iter().any(|x| x == n) {
            p.along.push(n.into());
        }
    }
    Ok(p)
}

pub fn run(op: Op, names: &[String], tell: &mut dyn FnMut(Step)) -> Result<(), String> {
    if names.iter().any(|n| !is_name(n)) {
        return Err(t("A wrong name", "Неправильное имя").into());
    }
    if dry() {
        pretend(tell);
        return Ok(());
    }
    let what: &[&str] = match op {
        Op::Install => &["-S", "--needed", "--noconfirm", "--"],
        // Looked at once more: it may have changed since the question.
        Op::Remove => {
            plan(names)?;
            &["-Rs", "--noconfirm", "--"]
        }
        Op::System => &["-Syu", "--noconfirm"],
        // Of one alone Arch may break.
        Op::Back | Op::Try | Op::Clean | Op::Mend => return Err(String::new()),
        Op::Update => return Err(t("It is updated with the system", "Обновляется вместе с системой").into()),
    };
    root(what, if op == Op::System { &[] } else { names }, tell)
}

/// Pacman as root, after the desktop's own window has asked for the password.
/// `what`: ends with "--" where names or files follow.
pub fn root(what: &[&str], names: &[String], tell: &mut dyn FnMut(Step)) -> Result<(), String> {
    let mut c = Command::new("pkexec");
    c.arg("--disable-internal-agent");
    // pkexec lets no variables through.
    // What is removed makes room itself.
    let dir = boot::elsewhere().or_else(|e| if what[0] == "-Rs" { Ok(Some(boot::DISK)) } else { Err(e) })?;
    if let Some(d) = dir {
        c.args(["/usr/bin/env", &format!("TMPDIR={d}")]);
    }
    let from = boot::mark();
    c.arg("/usr/bin/pacman").args(what).args(names).env("LC_ALL", "C.UTF-8").env("LANGUAGE", "C");
    // Beside the bar of all there are bars of each: those are not told.
    let mut all = false;
    let mut calm = |s: Step| {
        all |= s.stage == Stage::Download && s.part.is_some();
        if !(all && s.stage == Stage::Download && s.part.is_none()) {
            tell(s);
        }
    };
    let e = on_terminal(c, progress, &mut calm)?;
    // However it ended: it may have been after the images.
    boot::check(from, &e.said);
    if e.ok {
        return Ok(());
    }
    if e.stopped {
        return Err(t("Stopped", "Остановлено").into());
    }
    Err(refused(e.code).unwrap_or_else(|| plainly(&e.said)))
}

/// pkexec's own: 126 when the window was closed, 127 when it may not ask.
pub fn refused(code: Option<i32>) -> Option<String> {
    match code {
        Some(126) => Some(t("The password was not given", "Пароль не введён").into()),
        Some(127) => Some(t("Not allowed, or there is no window to ask for the password", "Нет разрешения или нет окна, чтобы спросить пароль").into()),
        _ => None,
    }
}

/// The newest of the bars:
/// " Total (3/12)   88.2 MiB  12.3 MiB/s 00:07 [###---]  45%" while it
/// downloads, "(3/12) installing kodi   [###---]  45%" after.
fn progress(s: &str) -> Option<Step> {
    let s = bare(s);
    let mut best: Option<Step> = None;
    let mut total = false;
    for l in s.split(['\n', '\r']) {
        let l = l.trim();
        let Some(n) = l.strip_suffix('%').and_then(|l| l.rsplit(|c: char| !c.is_ascii_digit()).next()?.parse::<u32>().ok()).filter(|n| *n <= 100) else { continue };
        let part = |s: &str| {
            let (a, b) = s.split_once(')')?.0.split_once('/')?;
            Some((a.trim().parse::<u32>().ok()?, b.trim().parse::<u32>().ok()?))
        };
        if let Some(r) = l.strip_prefix('(') {
            // Checks of keys and files before it, and hooks after: the same
            // bars, all of them the later part of the work.
            let Some((a, b)) = part(r) else { continue };
            let whole = (a.saturating_sub(1) * 100 + n) / b.max(1);
            let real = ["installing", "upgrading", "removing", "reinstalling", "downgrading"].iter().any(|w| r.contains(w));
            total = false;
            best = Some(Step { stage: if real { Stage::Apply } else { Stage::Ready }, percent: real.then_some(whole.min(100) as u8), speed: String::new(), part: (real && b > 1).then_some((a, b)), ..Default::default() });
        } else {
            let all = l.starts_with("Total");
            // One package has its own line only.
            if total && !all {
                continue;
            }
            total = all;
            let w: Vec<&str> = l.split_whitespace().collect();
            let speed = w.iter().position(|w| w.ends_with("B/s")).and_then(|i| Some(format!("{} {}", w.get(i.checked_sub(1)?)?, w[i].replace('i', "")))).unwrap_or_default();
            let part = l.split_once('(').filter(|_| all).and_then(|x| part(x.1)).map(|(a, b)| ((a + 1).min(b), b));
            best = Some(Step { stage: Stage::Download, percent: Some(n as u8), speed, part, ..Default::default() });
        }
    }
    best
}

/// What went wrong, for a person.
fn plainly(said: &str) -> String {
    let low = said.to_lowercase();
    let has = |k: &[&str]| k.iter().any(|k| low.contains(k));
    // ":: removing a breaks dependency 'a' required by b"
    let mut need: Vec<&str> = said.lines().filter(|l| l.contains("breaks dependency")).filter_map(|l| l.rsplit_once("required by ")).map(|l| l.1.trim()).collect();
    need.sort();
    need.dedup();
    if !need.is_empty() {
        let more = if need.len() > 6 { "…" } else { "" };
        need.truncate(6);
        return format!("{}: {}{more}", t("These will not work without it", "Без этого не смогут работать"), need.join(", "));
    }
    if let Some(l) = said.lines().find(|l| l.contains(" are in conflict")) {
        let l = l.trim_start_matches([':', ' ']).split(" are in conflict").next().unwrap_or_default();
        return format!("{}: {}", t("These cannot be together", "Не уживаются вместе"), l.replace(" and ", ", "));
    }
    if has(&["unable to lock database"]) {
        t("Another package manager is at work now", "Сейчас работает другой менеджер пакетов").into()
    } else if has(&["not enough free disk space", "no space left"]) {
        t("Not enough space on the disk", "Не хватает места на диске").into()
    } else if has(&["requested url returned error: 404"]) {
        t("The list of packages is old: update the system first", "Список пакетов устарел: сначала обновите систему").into()
    } else if has(&["could not resolve host", "failed to connect", "connection timed out", "operation too slow", "failed retrieving file"]) {
        t("No connection to the store", "Нет связи с хранилищем").into()
    } else if has(&["exists in filesystem"]) {
        t("Files of another program are in its place", "Его место занято чужими файлами").into()
    } else if has(&["invalid or corrupted package", "signature from", "unknown trust"]) {
        t("The package's signature did not check out: update the system first", "Подпись пакета не сошлась: сначала обновите систему").into()
    } else if has(&["interrupt signal"]) {
        t("Stopped", "Остановлено").into()
    } else if let Some(l) = said.lines().map(str::trim).rev().find(|l| l.starts_with("error:")) {
        l.trim_start_matches("error:").trim().to_owned()
    } else {
        t("pacman gave no reason", "pacman не назвал причину").into()
    }
}

/// The kernel that runs is no longer on the disk: new devices will not work
/// until a restart.
pub fn restart_wanted() -> bool {
    let run = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    !run.trim().is_empty() && !Path::new("/usr/lib/modules").join(run.trim()).is_dir()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_pacman_tells() {
        let s = "Repository      : extra\nName            : kodi\nVersion         : 21-1\nDescription     : A media  center\nURL             : https://kodi.tv\nLicenses        : GPL-2.0  MIT\nGroups          : None\nOptional Deps   : a: b : c\n                  Name : x\nDownload Size   : 34.49 MiB\n\nName            : zsh\nInstall Reason  : Explicitly installed\nURL             : None\n\n";
        let b = blocks(s);
        assert_eq!(b.len(), 2);
        assert_eq!((b[0].0.name.as_str(), b[0].0.about.as_str(), b[0].0.license.as_str(), b[0].0.download.as_str(), b[0].1), ("kodi", "A media center", "GPL-2.0 MIT", "34.49 MiB", false));
        assert_eq!((b[1].0.name.as_str(), b[1].0.url.as_str(), b[1].1), ("zsh", "", true));
        let n = news("a 1-1 -> 2-1\nb 1-1 -> 2-1 [ignored]\nrubbish\n");
        assert_eq!(n, [New { name: "a".into(), from: "1-1".into(), to: "2-1".into() }]);
    }

    #[test]
    fn sizes() {
        assert_eq!((bytes("2.00 MiB"), bytes("470.0\u{a0}MB"), bytes("12 B"), bytes("1.5 kB"), bytes("")), (2 << 20, 470_000_000, 12, 1500, 0));
    }

    #[test]
    fn bars() {
        let two = " kodi-21-1-x86_64      34.5 MiB  10.0 MiB/s 00:03 [###---]  30%\x1b[1B\r Total ( 3/12)      88.2 MiB  12.3 MiB/s 00:07 [#######-----]  45%\x1b[1A\r";
        assert_eq!(progress(two), Some(Step { stage: Stage::Download, percent: Some(45), speed: "12.3 MB/s".into(), part: Some((4, 12)), ..Default::default() }));
        assert_eq!(progress(" kodi-21-1-x86_64      34.5 MiB  10.0 MiB/s 00:03 [###---]  30%").unwrap().percent, Some(30));
        assert_eq!(progress("(2/4) installing kodi      [###---]  50%"), Some(Step { stage: Stage::Apply, percent: Some(37), speed: String::new(), part: Some((2, 4)), ..Default::default() }));
        assert_eq!(progress("(2/4) checking keys in keyring      [###---]  50%").unwrap().percent, None);
        assert_eq!(progress("Packages (3) a b c\n"), None);
    }

    #[test]
    fn reasons() {
        crate::i18n::set_ru(true);
        let e = "error: failed to prepare transaction (could not satisfy dependencies)\n:: removing qt6-base breaks dependency 'qt6-base' required by dolphin\n:: removing qt6-base breaks dependency 'qt6-base>=6' required by vlc\n";
        assert_eq!(plainly(e), "Без этого не смогут работать: dolphin, vlc");
        assert_eq!(plainly(":: a-1 and b-2 are in conflict. Remove b? [y/N]\nerror: unresolvable package conflicts detected\n"), "Не уживаются вместе: a-1, b-2");
        assert!(plainly("error: failed retrieving file 'x' from y : The requested URL returned error: 404").contains("устарел"));
        assert_eq!(plainly("error: odd thing\n"), "odd thing");
    }

    #[test]
    fn what_must_stay() {
        let n = |s: &str| vec![s.to_owned()];
        let p = weigh(&n("kodi"), "tinyxml 100\nkodi 50\n").unwrap();
        assert_eq!((p.along, p.bytes), (vec!["tinyxml".to_owned()], 150));
        for bad in ["x 1\nsystemd 5", "linux-cachyos-deckify 5", "linux 1"] {
            assert!(weigh(&n("x"), bad).is_err(), "{bad}");
        }
        assert!(weigh(&n("linux-headers"), "linux-headers 5").is_ok() && weigh(&n("linuxsampler"), "linuxsampler 5").is_ok());
        assert_eq!(weigh(&n("hyprland"), "hyprland 5").unwrap().serious, ["hyprland"]);
        assert!(!usable("NAME=x\nID=steamos\n") && usable("ID=cachyos\nID_LIKE=arch\n"));
        assert!(is_name("gtk4") && is_name("libc++") && !is_name("-Syu") && !is_name("a b") && !is_name("../x"));
    }
}
