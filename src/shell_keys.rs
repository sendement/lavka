//! The desktop's own keyboard on the screen, where there is one that can be
//! asked for: pad-shell's. It types into the window in front like a real
//! one, and holds the gamepad meanwhile.

use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

const LAYER: &str = "pad-shell-keyboard";

fn socket() -> Option<PathBuf> {
    // Tests press nothing in the user's own desktop.
    if cfg!(test) { None } else { Some(PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join("pad-shell.sock")) }
}

/// The file outlives a shell that fell: only an answer counts.
pub fn there() -> bool {
    socket().is_some_and(|s| UnixStream::connect(s).is_ok())
}

fn shown() -> bool {
    let out = Command::new("hyprctl").args(["layers", "-j"]).output();
    out.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains(LAYER))
}

/// One word turns it on and off, so it is said only when it helps.
fn turn(on: bool) -> bool {
    if shown() == on {
        return true;
    }
    if !socket().and_then(|s| UnixStream::connect(s).ok()).is_some_and(|mut s| s.write_all(b"keyboard").is_ok()) {
        return false;
    }
    (0..12).any(|_| {
        std::thread::sleep(Duration::from_millis(60));
        shown() == on
    })
}

/// False: it did not come.
pub fn call() -> bool {
    turn(true)
}

pub fn dismiss() {
    turn(false);
}
