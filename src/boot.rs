//! Room for temporary files, and the images the computer starts from.
//! mkinitcpio puts them together in /tmp; with no room there it writes them
//! all the same, without the disk's own driver, and pacman still ends well.
//! Then the computer does not start again. So the room is looked at before,
//! and what was said about the images after.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::i18n::t;
use crate::work::{Stage, Step, on_terminal};

/// Less than this in /tmp, and what is put together there may fail.
pub const ROOM: u64 = 2_000_000_000;
/// On the disk, by every system kept out of memory.
pub const DISK: &str = "/var/tmp";
const LOG: &str = "/var/log/pacman.log";

/// Free, and in all.
pub fn space(d: &Path) -> Option<(u64, u64)> {
    let d = std::ffi::CString::new(d.as_os_str().as_encoded_bytes()).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    (unsafe { libc::statvfs(d.as_ptr(), &mut s) } == 0).then(|| (s.f_bavail as u64 * s.f_frsize as u64, s.f_blocks as u64 * s.f_frsize as u64))
}

fn quota(mounts: &str, dir: &Path) -> bool {
    mounts.lines().map(|l| l.split(' ').collect::<Vec<_>>()).any(|l| l.len() > 3 && Path::new(l[1]) == dir && l[2] == "tmpfs" && l[3].split(',').any(|o| o.starts_with("usrquota")))
}

pub fn ran_out(said: &str) -> bool {
    ["No space left", "Disk quota exceeded"].iter().any(|k| said.contains(k))
}

/// How much is left for temporary files, when that is little.
pub fn short(dir: &Path) -> Option<u64> {
    let (mut here, all) = space(dir)?;
    // systemd leaves a fifth of it to the others, and that looks free.
    if std::fs::read_to_string("/proc/self/mounts").is_ok_and(|m| quota(&m, dir)) {
        here = here.saturating_sub(all / 5);
    }
    // Where memory is small /tmp is never large: not to complain each time.
    (here < ROOM.min(all / 2)).then_some(here)
}

/// Where root's work keeps its temporary files, if not in /tmp. Err: there
/// is no room anywhere, and nothing is to be begun.
pub fn elsewhere() -> Result<Option<&'static str>, String> {
    if short(Path::new("/tmp")).is_none() {
        return Ok(None);
    }
    if space(Path::new(DISK)).is_some_and(|s| s.0 > ROOM / 2) {
        return Ok(Some(DISK));
    }
    Err(t("Too little room in /tmp and on the disk: make some first, or the system may not start afterwards", "Мало места и в /tmp, и на диске: сначала освободите его, иначе система может потом не запуститься").into())
}

/// Where pacman's log ends now; for `check`.
pub fn mark() -> u64 {
    std::fs::metadata(LOG).map_or(0, |m| m.len())
}

/// What was said about the images since `from`, on the screen and in the
/// log (the screen's text is kept only in part). Bad: it is remembered.
pub fn check(from: u64, said: &str) {
    let mut log = String::new();
    if let Ok(mut f) = std::fs::File::open(LOG)
        && f.seek(SeekFrom::Start(from)).is_ok()
    {
        let mut b = Vec::new();
        let _ = f.read_to_end(&mut b);
        log = String::from_utf8_lossy(&b).into_owned();
    }
    if let Some(space) = bad(&log).or_else(|| bad(said)) {
        remember(space);
    }
}

/// Some image did not come out whole; true: for want of room.
fn bad(said: &str) -> Option<bool> {
    let broken = said.lines().any(|l| {
        l.contains("The image may not be complete") || l.contains("image generation FAILED") || l.contains("dracut") && (l.contains("FAILED") || l.contains("[F]"))
    });
    broken.then(|| ran_out(said))
}

fn note() -> Option<PathBuf> {
    Some(crate::images::cache_root()?.join("boot-broken"))
}

/// Changes with each start.
fn this_start() -> String {
    std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default().trim().into()
}

fn remember(space: bool) {
    let Some(f) = note() else { return };
    let _ = f.parent().map(std::fs::create_dir_all);
    let _ = std::fs::write(f, format!("{} {}", this_start(), if space { "space" } else { "other" }));
}

/// The images are not whole and were not mended; true: for want of room.
/// Once the computer has started from them they are.
pub fn broken() -> Option<bool> {
    let s = std::fs::read_to_string(note()?).ok()?;
    let (start, why) = s.split_once(' ')?;
    (start == this_start()).then_some(why == "space")
}

pub fn can_mend() -> bool {
    Path::new("/usr/bin/mkinitcpio").is_file()
}

/// All of the images anew, never by way of /tmp.
pub fn mend(tell: &mut dyn FnMut(Step)) -> Result<(), String> {
    if crate::work::dry() {
        crate::work::pretend(tell);
        return Ok(());
    }
    if space(Path::new(DISK)).is_some_and(|s| s.0 < ROOM / 2) {
        return Err(t("Too little room on the disk", "На диске мало места").into());
    }
    let mut c = Command::new("pkexec");
    c.args(["--disable-internal-agent", "/usr/bin/env", &format!("TMPDIR={DISK}"), "/usr/bin/mkinitcpio", "-P"]).env("LC_ALL", "C.UTF-8").env("LANGUAGE", "C");
    let e = on_terminal(c, building, tell)?;
    if e.ok && bad(&e.said).is_none() {
        if let Some(f) = note() {
            let _ = std::fs::remove_file(f);
        }
        return Ok(());
    }
    if let Some(why) = crate::pacman::refused(e.code) {
        return Err(why);
    }
    let why = e.said.lines().find(|l| l.contains("ERROR") || ran_out(l)).map(|l| l.trim_start_matches(['=', '>', ' ']).trim().chars().take(160).collect::<String>()).unwrap_or_default();
    Err(format!("{} {why}", t("The boot images are still not whole: do not restart.", "Загрузочный образ всё ещё не собран: не перезагружайте.")))
}

fn building(s: &str) -> Option<Step> {
    s.contains("==>").then(|| Step { stage: Stage::Apply, note: t("Building the boot images", "Собираю загрузочный образ").into(), ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fifth_for_the_others() {
        let m = "tmpfs /tmp tmpfs rw,nosuid,huge=advise,usrquota 0 0\ntmpfs /run tmpfs rw 0 0\n";
        assert!(quota(m, Path::new("/tmp")) && !quota(m, Path::new("/run")) && !quota(m, Path::new("/var/tmp")));
        assert!(ran_out("as: x.o: Disk quota exceeded") && !ran_out("error: x"));
    }

    /// As it was on 27 December, when a laptop did not start afterwards.
    #[test]
    fn images_not_whole() {
        let good = "[ALPM-SCRIPTLET] ==> WARNING: Possibly missing firmware for module: 'nvidia'\n[ALPM-SCRIPTLET] ==> Initcpio image generation successful\n";
        let ill = "[ALPM-SCRIPTLET] cp: error writing '/tmp/mkinitcpio.gyRZea/root/lib/modules/x/nvme.ko.zst': No space left on device\n[ALPM-SCRIPTLET] ==> WARNING: errors were encountered during the build. The image may not be complete.\n[ALPM] running 'x.hook'...\n";
        assert_eq!((bad(good), bad(ill)), (None, Some(true)));
        assert_eq!(bad("==> ERROR: module not found: 'x'\n==> WARNING: errors were encountered during the build. The image may not be complete.\n"), Some(false));
        assert_eq!(bad("dracut: FAILED: /usr/lib/dracut/dracut-install -D /x\n"), Some(false));
        assert_eq!(bad("dracut: *** Creating initramfs image file done ***\n"), None);
    }
}
