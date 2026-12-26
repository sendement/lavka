//! Flatpak by its own command: what is installed, what has updates, and
//! installing with the progress it shows on a terminal.

use std::collections::HashMap;
use std::io::Read;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use crate::i18n::t;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Installed {
    pub name: String,
    pub version: String,
    pub size: String,
    /// For everyone on this computer, not only for the user.
    pub system: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Op {
    Install,
    Update,
    Remove,
}

/// For tests and trying the look: nothing is really done.
pub fn dry() -> bool {
    std::env::var_os("LAVKA_DRY_RUN").is_some()
}

fn flatpak() -> Command {
    let mut c = Command::new("flatpak");
    // Its words are read here. UTF-8: names in the lists are not all Latin.
    c.env("LC_ALL", "C.UTF-8").env("LANGUAGE", "C").stdin(Stdio::null());
    c
}

fn ask(args: &[&str]) -> Option<String> {
    let out = flatpak().args(args).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn there() -> bool {
    ask(&["--version"]).is_some()
}

/// A program's id, not an option or a path.
pub fn is_id(s: &str) -> bool {
    !s.is_empty() && s.contains('.') && !s.starts_with(['-', '.']) && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

pub fn installed() -> HashMap<String, Installed> {
    ask(&["list", "--app", "--columns=application,name,version,size,installation"]).map(|s| parse_list(&s)).unwrap_or_default()
}

fn parse_list(s: &str) -> HashMap<String, Installed> {
    let mut out: HashMap<String, Installed> = HashMap::new();
    for l in s.lines() {
        let f: Vec<&str> = l.split('\t').map(str::trim).collect();
        let [id, name, version, size, place] = f[..] else { continue };
        if !is_id(id) {
            continue;
        }
        let it = Installed { name: name.into(), version: version.into(), size: size.replace('\u{a0}', " "), system: place != "user" };
        // In both places: the user's own is the one that starts.
        if !it.system || !out.contains_key(id) {
            out.insert(id.into(), it);
        }
    }
    out
}

/// Programs with something newer (asks the network); None: could not tell.
pub fn updates() -> Option<Vec<String>> {
    let s = ask(&["remote-ls", "--updates", "--app", "--columns=application"])?;
    let mut v: Vec<String> = s.lines().map(str::trim).filter(|l| is_id(l)).map(str::to_owned).collect();
    v.sort();
    v.dedup();
    Some(v)
}

/// How much will be downloaded and how much it takes, as flatpak puts it.
pub fn sizes(remote: &str, id: &str) -> Option<(String, String)> {
    if !is_id(id) || remote.starts_with('-') {
        return None;
    }
    // Of a remote in both places it would ask which.
    let place = if has_remote(remote, "--user") { "--user" } else { "--system" };
    let s = ask(&["remote-info", place, remote, id])?;
    let of = |k: &str| s.lines().find_map(|l| l.trim().strip_prefix(k)).map(|v| v.trim().replace('\u{a0}', " "));
    Some((of("Download Size:")?, of("Installed Size:")?))
}

pub fn start(id: &str) {
    if dry() || !is_id(id) {
        return;
    }
    let mut c = Command::new("flatpak");
    c.args(["run", id]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
    if let Ok(mut child) = c.spawn() {
        std::thread::spawn(move || child.wait());
    }
}

fn has_remote(name: &str, place: &str) -> bool {
    ask(&["remotes", place, "--columns=name"]).is_some_and(|s| s.lines().any(|l| l.trim() == name))
}

/// Flathub for this user: installing from it asks no password.
fn own_flathub() -> Result<(), String> {
    if has_remote("flathub", "--user") {
        return Ok(());
    }
    let out = flatpak()
        .args(["remote-add", "--user", "--if-not-exists", "flathub", "https://dl.flathub.org/repo/flathub.flatpakrepo"])
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(plainly(&String::from_utf8_lossy(&out.stderr))) }
}

/// Fetches the catalogue, with Flathub in it.
pub fn fetch_catalogue(tell: &mut dyn FnMut(Step)) -> Result<(), String> {
    if dry() {
        return Ok(());
    }
    own_flathub()?;
    on_terminal(&["update", "--appstream", "--user"], tell)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Step {
    /// 0 to 100; None: getting ready.
    pub percent: Option<u8>,
    /// "3.8 MB/s".
    pub speed: String,
    /// Which part of how many (a runtime comes along).
    pub part: Option<(u32, u32)>,
}

/// The one at work, to stop it.
static CHILD: AtomicI32 = AtomicI32::new(0);
static STOPPED: AtomicBool = AtomicBool::new(false);

/// Asks the running flatpak to stop, as Ctrl+C would.
pub fn stop() {
    let pid = CHILD.load(Ordering::SeqCst);
    if pid > 0 {
        STOPPED.store(true, Ordering::SeqCst);
        // SAFETY: a signal to our own child, which is not reaped yet.
        unsafe { libc::kill(pid, libc::SIGINT) };
    }
}

pub fn run(op: Op, remote: &str, id: &str, system: bool, tell: &mut dyn FnMut(Step)) -> Result<(), String> {
    if !is_id(id) || remote.starts_with('-') {
        return Err(t("A wrong name", "Неправильное имя").into());
    }
    if dry() {
        for i in 0..=20u8 {
            tell(Step { percent: Some(i * 5), speed: "3.8 MB/s".into(), part: Some((1, 1)) });
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        return Ok(());
    }
    let mut system = system;
    if op == Op::Install {
        if remote == "flathub" {
            own_flathub()?;
        }
        system = !has_remote(remote, "--user");
    }
    let place = if system { "--system" } else { "--user" };
    match op {
        Op::Install => on_terminal(&["install", "-y", place, remote, id], tell),
        Op::Update => on_terminal(&["update", "-y", place, id], tell),
        Op::Remove => on_terminal(&["uninstall", "-y", place, id], tell),
    }
}

/// Runs it on a terminal of its own: only there it shows progress.
fn on_terminal(args: &[&str], tell: &mut dyn FnMut(Step)) -> Result<(), String> {
    let (mut a, mut b) = (0, 0);
    let mut size = libc::winsize { ws_row: 30, ws_col: 200, ws_xpixel: 0, ws_ypixel: 0 };
    // SAFETY: openpty fills both; a failure is looked at, then they are ours.
    let (ours, theirs) = unsafe {
        if libc::openpty(&mut a, &mut b, std::ptr::null_mut(), std::ptr::null_mut(), &mut size) != 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        libc::fcntl(a, libc::F_SETFD, libc::FD_CLOEXEC);
        (OwnedFd::from_raw_fd(a), OwnedFd::from_raw_fd(b))
    };
    let end = |fd: &OwnedFd| fd.try_clone().map(Stdio::from).map_err(|e| e.to_string());
    let mut c = flatpak();
    c.args(args).env("TERM", "xterm-256color").stdin(end(&theirs)?).stdout(end(&theirs)?).stderr(end(&theirs)?);
    // SAFETY: only async-signal-safe calls between fork and exec.
    unsafe {
        c.pre_exec(|| {
            if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY, 0) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = c.spawn().map_err(|e| e.to_string())?;
    // Ours of the far end must go, or its end is never seen.
    drop(c);
    drop(theirs);
    STOPPED.store(false, Ordering::SeqCst);
    CHILD.store(child.id() as i32, Ordering::SeqCst);
    let mut screen = std::fs::File::from(ours);
    let mut said = String::new();
    let mut buf = [0u8; 8192];
    let mut rest = Vec::new();
    let mut last = Step::default();
    while let Ok(n @ 1..) = screen.read(&mut buf) {
        rest.extend_from_slice(&buf[..n]);
        // A letter may be cut in two: the tail waits for the next piece.
        let good = match std::str::from_utf8(&rest) {
            Ok(_) => rest.len(),
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            Err(_) => rest.len(),
        };
        let text = String::from_utf8_lossy(&rest[..good]).into_owned();
        rest.drain(..good);
        // It asks where the cursor is, and would wait for the answer.
        if text.contains("\x1b[6n") {
            // SAFETY: writes a constant to our own descriptor.
            unsafe { libc::write(screen.as_raw_fd(), b"\x1b[1;1R".as_ptr().cast(), 6) };
        }
        if let Some(s) = progress(&text)
            && s != last
        {
            last = s.clone();
            tell(s);
        }
        said.push_str(&text);
        if said.len() > 64 * 1024 {
            let cut = said.ceil_char_boundary(said.len() - 32 * 1024);
            said.drain(..cut);
        }
    }
    CHILD.store(0, Ordering::SeqCst);
    let done = child.wait().map_err(|e| e.to_string())?;
    if done.success() {
        Ok(())
    } else if STOPPED.load(Ordering::SeqCst) {
        Err(t("Stopped", "Остановлено").into())
    } else {
        Err(plainly(&said))
    }
}

/// The newest progress in what was written: the percent comes as a mark for
/// the terminal's own bar (OSC 9;4;1;N).
fn progress(s: &str) -> Option<Step> {
    let at = s.rfind("\x1b]9;4;1;")?;
    let percent: String = s[at + 8..].chars().take_while(char::is_ascii_digit).collect();
    let line = s[..at].rsplit(['\r', '\n']).next().unwrap_or_default();
    let words: Vec<&str> = line.split(|c: char| c.is_whitespace()).filter(|w| !w.is_empty()).collect();
    let speed = words.iter().position(|w| w.ends_with("B/s") || *w == "bytes/s").and_then(|i| Some(format!("{} {}", words.get(i.checked_sub(1)?)?, words[i])));
    // "Installing 1/3…"
    let part = words.iter().find_map(|w| {
        let (a, b) = w.trim_end_matches('…').split_once('/')?;
        Some((a.parse().ok()?, b.parse().ok()?))
    });
    Some(Step { percent: Some(percent.parse::<u8>().ok()?.min(100)), speed: speed.filter(|s| !s.starts_with("0 ")).unwrap_or_default(), part })
}

/// Without the colours and marks for a terminal.
fn bare(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\x1b' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('[') => while it.next().is_some_and(|c| !('@'..='~').contains(&c)) {},
            Some(']') => {
                while let Some(c) = it.next() {
                    if c == '\x07' || c == '\x1b' && it.next_if_eq(&'\\').is_some() {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// What went wrong, for a person.
fn plainly(said: &str) -> String {
    let said = bare(said);
    let line = said.lines().rev().map(str::trim).find(|l| l.to_lowercase().starts_with("error:")).unwrap_or_default();
    let line = line.split_once(':').map_or("", |l| l.1).trim();
    let low = line.to_lowercase();
    let has = |k: &[&str]| k.iter().any(|k| low.contains(k));
    if has(&["min-free-space", "no space left", "not enough disk space"]) {
        t("Not enough space on the disk", "Не хватает места на диске").into()
    } else if has(&["resolve host", "resolving", "unable to connect", "could not connect", "network is unreachable", "timed out", "timeout"]) {
        t("No connection to the store", "Нет связи с хранилищем").into()
    } else if has(&["not allowed for user", "not authorized", "permission denied"]) {
        t("Not allowed: the password was not given", "Нет разрешения: пароль не введён").into()
    } else if has(&["aborted", "cancelled", "canceled", "interrupted"]) {
        t("Stopped", "Остановлено").into()
    } else if line.is_empty() {
        t("Flatpak gave no reason", "Flatpak не назвал причину").into()
    } else {
        line.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_as_flatpak_writes_it() {
        let one = "\rInstalling… \x1b[2m███\x1b[22m    17%  1.3\u{a0}MB/s\x1b]9;4;1;17\x1b\\";
        assert_eq!(progress(one), Some(Step { percent: Some(17), speed: "1.3 MB/s".into(), part: None }));
        let two = format!("{one}\x1b[6n\rInstalling 2/3… \x1b[2m█\x1b[22m  40%  00:05\x1b]9;4;1;40\x1b\\");
        assert_eq!(progress(&two), Some(Step { percent: Some(40), speed: String::new(), part: Some((2, 3)) }));
        assert_eq!(progress("Looking for matches…\r\n\x1b]9;4;0\x1b\\"), None);
    }

    #[test]
    fn reasons_in_plain_words() {
        crate::i18n::set_ru(true);
        let full = "\x1b]9;4;0\x1b\\\x1b[?25h\x1b[31m\x1b[1merror: \x1b[22m\x1b[0mFailed to install \x1b[1mx.Y\x1b[22m: While pulling: min-free-space-size 500MB would be exceeded\r\n";
        assert_eq!(plainly(full), "Не хватает места на диске");
        assert_eq!(plainly("error: x: [6] Could not resolve hostname"), "Нет связи с хранилищем");
        assert_eq!(plainly("error: Something odd: here\r\n"), "Something odd: here");
        assert_eq!(plainly("Warning\n"), "Flatpak не назвал причину");
    }

    #[test]
    fn the_list() {
        let l = "org.a.B\tAb\t1.0\t28.2\u{a0}MB\tsystem\norg.a.B\tAb\t1.1\t30 MB\tuser\norg.c.D\tЦэ\t\t1 GB\tsystem\nApplication\tName\n--x.y\ta\tb\tc\tuser\n";
        let m = parse_list(l);
        assert_eq!(m.len(), 2);
        assert_eq!(m["org.a.B"], Installed { name: "Ab".into(), version: "1.1".into(), size: "30 MB".into(), system: false });
        assert!(m["org.c.D"].system);
    }

    #[test]
    fn ids() {
        assert!(is_id("org.videolan.VLC") && is_id("ai.lmstudio.lm-studio"));
        for bad in ["", "--user", "a b.c", "../x.y", "vlc", "x.y;z"] {
            assert!(!is_id(bad), "{bad}");
        }
    }

    /// A real small program, into a throwaway folder only:
    /// FLATPAK_USER_DIR=… cargo test real_install -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_install() {
        let dir = std::env::var("FLATPAK_USER_DIR").expect("a throwaway FLATPAK_USER_DIR");
        assert!(dir.contains("lavka-dev"));
        let id = "com.adilhanney.super_nonogram";
        let mut seen = Vec::new();
        run(Op::Install, "flathub", id, false, &mut |s| seen.push(s)).unwrap();
        println!("{} steps, {:?} … {:?}", seen.len(), seen.first(), seen.last());
        assert!(seen.iter().any(|s| s.percent > Some(20)));
        assert!(!installed()[id].system);
        run(Op::Remove, "flathub", id, false, &mut |_| {}).unwrap();
        assert!(!installed().contains_key(id));
        // Stopped half-way: said so, and nothing is left.
        let r = run(Op::Install, "flathub", id, false, &mut |s| if s.percent > Some(5) { stop() });
        println!("stopped: {r:?}");
        assert!(r.is_err() && !installed().contains_key(id));
        println!("no such one: {:?}", run(Op::Install, "flathub", "org.no.Such", false, &mut |_| {}));
        println!("sizes: {:?}", sizes("flathub", "org.videolan.VLC"));
    }
}
