//! What is done to programs, and running a store's command on a terminal of
//! its own: only there it shows how far it is.

use std::io::{Read, Write};
use std::os::fd::{FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Op {
    Install,
    Update,
    Remove,
    /// All of the system's packages at once.
    System,
    /// NixOS: the programs as they were before the last change.
    Back,
    /// NixOS: started without installing.
    Try,
    /// What nobody needs any more.
    Clean,
    /// The boot images anew, after they came out broken.
    Mend,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Ready,
    Download,
    /// From a script, with the user's own rights.
    Build,
    /// The system is being changed: not to be cut short.
    Apply,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Step {
    pub stage: Stage,
    /// 0 to 100; None: not known.
    pub percent: Option<u8>,
    /// "3.8 MB/s".
    pub speed: String,
    /// Which one of how many (others come along).
    pub part: Option<(u32, u32)>,
    /// What it is at, in words, when there is nothing to count.
    pub note: String,
}

/// For tests and trying the look: nothing is really done.
pub fn dry() -> bool {
    std::env::var_os("LAVKA_DRY_RUN").is_some()
}

/// As if it was done.
pub fn pretend(tell: &mut dyn FnMut(Step)) {
    for i in 0..=20u8 {
        let stage = if i < 15 { Stage::Download } else { Stage::Apply };
        tell(Step { stage, percent: Some(i * 5), speed: "3.8 MB/s".into(), part: Some((1, 1)), ..Default::default() });
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
}

/// The terminal of what runs now, to press Ctrl+C there: that reaches it
/// even when it runs as root.
static SCREEN: Mutex<Option<std::fs::File>> = Mutex::new(None);
static STOPPED: AtomicBool = AtomicBool::new(false);

pub fn stop() {
    if let Some(f) = SCREEN.lock().unwrap().as_mut() {
        STOPPED.store(true, Ordering::SeqCst);
        let _ = f.write_all(b"\x03");
    }
}

pub struct Ended {
    pub ok: bool,
    pub code: Option<i32>,
    pub stopped: bool,
    /// What it wrote last, without colours.
    pub said: String,
}

pub fn on_terminal(mut c: Command, read: fn(&str) -> Option<Step>, tell: &mut dyn FnMut(Step)) -> Result<Ended, String> {
    let (mut a, mut b) = (0, 0);
    let mut size = libc::winsize { ws_row: 50, ws_col: 200, ws_xpixel: 0, ws_ypixel: 0 };
    // SAFETY: openpty fills both; a failure is looked at, then they are ours.
    let (ours, theirs) = unsafe {
        if libc::openpty(&mut a, &mut b, std::ptr::null_mut(), std::ptr::null_mut(), &mut size) != 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        libc::fcntl(a, libc::F_SETFD, libc::FD_CLOEXEC);
        libc::fcntl(b, libc::F_SETFD, libc::FD_CLOEXEC);
        (OwnedFd::from_raw_fd(a), OwnedFd::from_raw_fd(b))
    };
    let end = |fd: &OwnedFd| fd.try_clone().map(Stdio::from).map_err(|e| e.to_string());
    c.env("TERM", "xterm-256color").stdin(end(&theirs)?).stdout(end(&theirs)?).stderr(end(&theirs)?);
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
    let mut screen = std::fs::File::from(ours);
    STOPPED.store(false, Ordering::SeqCst);
    *SCREEN.lock().unwrap() = screen.try_clone().ok();
    let mut said = String::new();
    let mut buf = [0u8; 8192];
    let mut rest = Vec::new();
    let mut last = Step::default();
    while let Ok(n @ 1..) = screen.read(&mut buf) {
        rest.extend_from_slice(&buf[..n]);
        // A letter may be cut in two: the tail waits for the next piece.
        let good = match std::str::from_utf8(&rest) {
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            _ => rest.len(),
        };
        let text = String::from_utf8_lossy(&rest[..good]).into_owned();
        rest.drain(..good);
        // It asks where the cursor is, and would wait for the answer.
        if text.contains("\x1b[6n") {
            let _ = screen.write_all(b"\x1b[1;1R");
        }
        if let Some(s) = read(&text)
            && s != last
        {
            last = s.clone();
            tell(s);
        }
        said.push_str(&text);
        if said.len() > 128 * 1024 {
            let cut = said.ceil_char_boundary(said.len() - 64 * 1024);
            said.drain(..cut);
        }
    }
    *SCREEN.lock().unwrap() = None;
    let done = child.wait().map_err(|e| e.to_string())?;
    Ok(Ended { ok: done.success(), code: done.code(), stopped: STOPPED.load(Ordering::SeqCst), said: bare(&said) })
}

/// Without the colours and marks for a terminal; moves to another line
/// become line ends.
pub fn bare(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\x1b' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('[') => {
                for c in it.by_ref() {
                    if ('@'..='~').contains(&c) {
                        if matches!(c, 'A'..='H') {
                            out.push('\n');
                        }
                        break;
                    }
                }
            }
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

#[test]
fn a_terminal_of_its_own() {
    let sh = |s: &str| {
        let mut c = Command::new("sh");
        c.args(["-c", s]);
        c
    };
    let e = on_terminal(sh("test -t 1 && printf '\\033[1mbold\\033[0m\\033[2Aup' && exit 3"), |_| None, &mut |_| {}).unwrap();
    assert_eq!((e.ok, e.code, e.stopped, e.said.as_str()), (false, Some(3), false, "bold\nup"));
    // Stopped from outside, as by Ctrl+C.
    let e = on_terminal(sh("echo go; sleep 20; echo late"), |s| s.contains("go").then(|| Step { percent: Some(1), ..Default::default() }), &mut |_| stop()).unwrap();
    assert!(!e.ok && e.stopped && !e.said.contains("late"));
}
