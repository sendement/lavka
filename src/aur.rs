//! The AUR: build scripts that anybody may put there. So the script is
//! shown first, and what is built is the very commit that was shown.
//! Its whole list comes as one file, a day fresh: the search needs no
//! network, and nobody is told what is installed here.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde::Deserialize;

use crate::catalog::{Offer, Pkg, Source};
use crate::i18n::t;
use crate::pacman::{self, New, is_name};
use crate::work::{Stage, Step, bare, dry, on_terminal, pretend};

const SITE: &str = "https://aur.archlinux.org";

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Entry {
    pub name: Box<str>,
    pub package_base: Box<str>,
    pub version: Box<str>,
    #[serde(default)]
    pub description: Option<Box<str>>,
    #[serde(default, rename = "URL")]
    pub url: Option<Box<str>>,
    #[serde(default)]
    pub num_votes: u32,
    #[serde(default)]
    pub popularity: f32,
    #[serde(default)]
    pub out_of_date: Option<u64>,
    #[serde(default)]
    pub maintainer: Option<Box<str>>,
}

#[derive(Default)]
pub struct List {
    all: Vec<Entry>,
    by_name: HashMap<Box<str>, u32>,
}

impl List {
    pub fn new(all: Vec<Entry>) -> List {
        let all: Vec<Entry> = all.into_iter().filter(|e| is_name(&e.name) && is_name(&e.package_base)).collect();
        let by_name = all.iter().enumerate().map(|(i, e)| (e.name.clone(), i as u32)).collect();
        List { all, by_name }
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.all.len()
    }

    pub fn get(&self, name: &str) -> Option<&Entry> {
        self.by_name.get(name).map(|i| &self.all[*i as usize])
    }

    pub fn offer(&self, name: &str) -> Option<Offer> {
        let e = self.get(name)?;
        Some(Offer { source: Source::Aur, id: name.into(), from: String::new(), version: e.version.to_string(), sizes: None })
    }

    pub fn pkg(&self, name: &str) -> Option<Pkg> {
        let e = self.get(name)?;
        let info = pacman::Info {
            name: name.into(),
            about: e.description.as_deref().unwrap_or_default().into(),
            url: e.url.as_deref().unwrap_or_default().into(),
            ..Default::default()
        };
        Some(crate::catalog::bare(&info, self.offer(name)?))
    }

    /// Names that fit what was typed, the best first. `all`: also by what
    /// they are for, and parts of other programs.
    pub fn find(&self, typed: &str, all: bool, but: impl Fn(&str) -> bool) -> Vec<String> {
        let typed = typed.trim().to_lowercase();
        let words: Vec<&str> = typed.split_whitespace().collect();
        if typed.chars().count() < 2 {
            return Vec::new();
        }
        let dashed = words.join("-");
        let mut hits: Vec<(f32, &str)> = Vec::new();
        for e in &self.all {
            let name = &*e.name;
            let same = name == dashed;
            if !same && !all && (e.popularity < 0.01 || part(name)) {
                continue;
            }
            let score = |w: &&str| -> Option<f32> {
                if name.starts_with(w) {
                    Some(60.0)
                } else if name.contains(w) {
                    Some(30.0)
                } else if all && w.len() > 2 && e.description.as_deref().is_some_and(|d| d.to_lowercase().contains(w)) {
                    Some(5.0)
                } else {
                    None
                }
            };
            let Some(sum) = words.iter().map(score).sum::<Option<f32>>() else { continue };
            if but(name) {
                continue;
            }
            let known = (e.popularity * 12.0).min(60.0);
            hits.push((sum + known + if same { 200.0 } else { 0.0 }, name));
        }
        hits.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        hits.truncate(if all { 200 } else { 24 });
        hits.into_iter().map(|h| h.1.to_owned()).collect()
    }
}

/// By its name a library or a part of something, not a program.
fn part(n: &str) -> bool {
    ["lib", "python-", "ruby-", "perl-", "php-", "haskell-", "nodejs-", "ttf-", "otf-", "lib32-", "mingw-", "vim-", "gtk-theme"].iter().any(|p| n.starts_with(p))
        || ["-dkms", "-theme", "-debug", "-docs", "-headers", "-git-debug", "-icon-theme"].iter().any(|e| n.ends_with(e))
}

fn root() -> Option<PathBuf> {
    Some(crate::images::cache_root()?.join("aur"))
}

/// The list as it was kept; `fresh`: fetched anew when older than a day.
pub fn list(fresh: bool) -> Option<List> {
    let f = root()?.join("list.json.gz");
    let old = || std::fs::metadata(&f).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_none_or(|t| t > Duration::from_secs(24 * 3600));
    if fresh {
        if !old() {
            return None;
        }
        let bytes = crate::images::get(&format!("{SITE}/packages-meta-v1.json.gz"), 64 * 1024 * 1024)?;
        let l = read(&bytes)?;
        std::fs::create_dir_all(f.parent()?).ok()?;
        let part = f.with_extension("part");
        std::fs::write(&part, &bytes).ok()?;
        std::fs::rename(&part, &f).ok()?;
        return Some(l);
    }
    read(&std::fs::read(&f).ok()?)
}

fn read(gz: &[u8]) -> Option<List> {
    use std::io::Read;
    let mut s = Vec::new();
    flate2::read::GzDecoder::new(gz).take(512 * 1024 * 1024).read_to_end(&mut s).ok()?;
    serde_json::from_slice::<Vec<Entry>>(&s).ok().map(List::new)
}

/// Of the installed ones (name, version) those the list has newer.
pub fn updates(own: &[(String, String)], l: &List) -> Vec<New> {
    own.iter()
        .filter_map(|(name, v)| {
            let e = l.get(name).filter(|e| *e.version != **v)?;
            let out = Command::new("vercmp").args([v.as_str(), &e.version]).stdin(Stdio::null()).output().ok()?;
            (String::from_utf8_lossy(&out.stdout).trim() == "-1").then(|| New { name: name.clone(), from: v.clone(), to: e.version.to_string() })
        })
        .collect()
}

/// A script to be built: one repository of the AUR.
#[derive(Clone, Debug, Default)]
pub struct Base {
    pub name: String,
    /// The packages of it that are wanted.
    pub names: Vec<String>,
    /// Only because another needs it.
    pub along: bool,
    pub commit: String,
    /// Changed since it was last built from here (else the whole is shown).
    pub diff: Option<String>,
    /// Name and text; None: not a text.
    pub files: Vec<(String, Option<String>)>,
    /// Where its sources come from.
    pub hosts: Vec<String>,
    pub votes: u32,
    pub orphan: bool,
    pub old: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Review {
    /// In the order of building.
    pub bases: Vec<Base>,
    /// From the repositories: to run and to build.
    pub repo: Vec<String>,
    /// The compiler's own files go on the disk, not to /tmp.
    pub on_disk: bool,
}

/// Less than this in /tmp, and a build may well fail.
const ROOM: u64 = 2_000_000_000;

/// Free, and in all.
fn space(d: &Path) -> Option<(u64, u64)> {
    let d = std::ffi::CString::new(d.as_os_str().as_encoded_bytes()).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    (unsafe { libc::statvfs(d.as_ptr(), &mut s) } == 0).then(|| (s.f_bavail as u64 * s.f_frsize as u64, s.f_blocks as u64 * s.f_frsize as u64))
}

fn quota(mounts: &str, dir: &Path) -> bool {
    mounts.lines().map(|l| l.split(' ').collect::<Vec<_>>()).any(|l| l.len() > 3 && Path::new(l[1]) == dir && l[2] == "tmpfs" && l[3].split(',').any(|o| o.starts_with("usrquota")))
}

fn ran_out(said: &str) -> bool {
    ["No space left", "Disk quota exceeded"].iter().any(|k| said.contains(k))
}

/// How little is left for temporary files, when the disk has more.
pub fn tight() -> Option<u64> {
    let dir = std::env::temp_dir();
    let (mut here, all) = space(&dir)?;
    // systemd leaves a fifth of it to the others, and that looks free.
    if std::fs::read_to_string("/proc/self/mounts").is_ok_and(|m| quota(&m, &dir)) {
        here = here.saturating_sub(all / 5);
    }
    // Where memory is small /tmp is never large: not to ask each time.
    (here < ROOM.min(all / 2) && space(&crate::images::cache_root()?)?.0 > ROOM).then_some(here)
}

/// What a build says that ran out of /tmp: the disk can be offered then.
pub fn no_room() -> &'static str {
    t("No space left in /tmp", "В /tmp кончилось место")
}

/// The same without what is built and in already.
pub fn rest_on_disk(r: &Review) -> Review {
    let done = |b: &Base| seen_file(&b.name).and_then(|f| std::fs::read_to_string(f).ok()).is_some_and(|s| s.trim() == b.commit);
    Review { bases: r.bases.iter().filter(|b| !done(b)).cloned().collect(), repo: r.repo.clone(), on_disk: true }
}

fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .args(["-c", "core.hooksPath=/dev/null", "-c", "core.fsmonitor=false", "-c", "advice.detachedHead=false"])
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::null())
        .output()
        .map_err(|_| t("git is not installed", "Не установлен git").to_owned())?;
    if out.status.success() { Ok(String::from_utf8_lossy(&out.stdout).into_owned()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_owned()) }
}

fn seen_file(base: &str) -> Option<PathBuf> {
    Some(root()?.join("seen").join(base))
}

/// The fields of .SRCINFO: those of the whole and of each package.
fn srcinfo(s: &str) -> Vec<(String, Vec<(String, String)>)> {
    let mut out: Vec<(String, Vec<(String, String)>)> = Vec::new();
    for l in s.lines() {
        let Some((k, v)) = l.trim().split_once(" = ").map(|(k, v)| (k.trim(), v.trim())) else { continue };
        if matches!(k, "pkgbase" | "pkgname") {
            out.push((v.into(), Vec::new()));
        } else if let Some(at) = out.last_mut() {
            at.1.push((k.into(), v.into()));
        }
    }
    out
}

/// What must be there to build and to run these packages of it.
fn needs(info: &[(String, Vec<(String, String)>)], names: &[String]) -> Vec<String> {
    let arch = std::env::consts::ARCH;
    let of = |fields: &[(String, String)], keys: &[&str]| -> Vec<String> {
        fields.iter().filter(|(k, _)| keys.iter().any(|w| k == w || *k == format!("{w}_{arch}"))).map(|f| f.1.clone()).collect()
    };
    let mut out = Vec::new();
    for (i, (name, fields)) in info.iter().enumerate() {
        if i == 0 {
            out.extend(of(fields, &["depends", "makedepends"]));
        } else if names.contains(name) {
            out.extend(of(fields, &["depends"]));
        }
    }
    out
}

fn hosts(info: &[(String, Vec<(String, String)>)]) -> Vec<String> {
    let all: BTreeSet<String> = info
        .iter()
        .flat_map(|i| &i.1)
        .filter(|(k, _)| k.starts_with("source"))
        .filter_map(|(_, v)| {
            let u = v.rsplit_once("::").map_or(v.as_str(), |x| x.1);
            let rest = u.split_once("://")?.1;
            let host = rest.split('/').next()?.rsplit('@').next()?;
            Some(host.trim_start_matches("www.").to_owned())
        })
        .collect();
    all.into_iter().collect()
}

/// "gcc>=12" → "gcc".
fn clean(dep: &str) -> &str {
    dep.split(['<', '>', '=', ':']).next().unwrap_or_default().trim()
}

fn quiet(cmd: &str, args: &[&str]) -> (bool, String) {
    let out = Command::new(cmd).args(args).env("LC_ALL", "C.UTF-8").stdin(Stdio::null()).output();
    out.map_or((false, String::new()), |o| (o.status.success(), String::from_utf8_lossy(&o.stdout).into_owned()))
}

/// Those of them that nothing installed gives.
fn missing(deps: &[String]) -> Vec<String> {
    if deps.is_empty() {
        return Vec::new();
    }
    let args: Vec<&str> = ["-T", "--"].into_iter().chain(deps.iter().map(String::as_str)).collect();
    quiet("pacman", &args).1.lines().map(str::to_owned).filter(|d| is_name(clean(d))).collect()
}

struct Walk<'a> {
    list: &'a List,
    out: Review,
    /// Bases on the way (a circle) or done.
    been: HashSet<String>,
}

/// Fetches the scripts of these and of what they need, to be read.
pub fn prepare(names: &[String], list: &List) -> Result<Review, String> {
    let mut w = Walk { list, out: Review::default(), been: HashSet::new() };
    for d in missing(&["base-devel".into(), "git".into()]) {
        if d == "git" {
            return Err(t("Install git first: scripts are fetched by it", "Сначала установите git: скрипты скачиваются через него").into());
        }
        w.out.repo.push(d);
    }
    for n in names {
        w.visit(n, false)?;
    }
    Ok(w.out)
}

impl Walk<'_> {
    fn visit(&mut self, name: &str, along: bool) -> Result<(), String> {
        let e = self.list.get(name).ok_or_else(|| format!("{}: {name}", t("Not in the AUR", "Нет в AUR")))?;
        let base = e.package_base.to_string();
        if !self.been.insert(base.clone()) {
            if let Some(b) = self.out.bases.iter_mut().find(|b| b.name == base && !b.names.iter().any(|n| n == name)) {
                b.names.push(name.into());
                b.along &= along;
            }
            return Ok(());
        }
        if self.been.len() > 40 {
            return Err(t("It needs too many others from the AUR", "Ей нужно слишком много других из AUR").into());
        }
        let dir = root().ok_or("no cache")?.join("git").join(&base);
        fetch(&base, &dir)?;
        let commit = git(&dir, &["rev-parse", "HEAD"])?.trim().to_owned();
        let info = srcinfo(&std::fs::read_to_string(dir.join(".SRCINFO")).unwrap_or_default());
        let names = vec![name.to_owned()];
        for d in missing(&needs(&info, &names)) {
            let n = clean(&d).to_owned();
            // Given by another package of the same script.
            if info.iter().skip(1).any(|i| i.0 == n) || self.out.repo.contains(&d) {
                continue;
            }
            if quiet("pacman", &["-Sp", "--print-format", "%n", "--", &d]).0 {
                self.out.repo.push(d);
            } else if self.list.get(&n).is_some() {
                self.visit(&n, true)?;
            } else {
                let by = provider(&n).filter(|p| self.list.get(p).is_some());
                let by = by.ok_or_else(|| format!("{}: {n}", t("It needs what is nowhere to be found", "Ей нужно то, чего нигде нет")))?;
                self.visit(&by, true)?;
            }
        }
        let seen = seen_file(&base).and_then(|f| std::fs::read_to_string(f).ok()).map(|s| s.trim().to_owned()).filter(|s| s.len() == 40 && s.chars().all(|c| c.is_ascii_hexdigit()));
        let diff = seen.and_then(|s| git(&dir, &["diff", "--no-color", "--no-ext-diff", "--no-textconv", &s, &commit, "--", ".", ":!.SRCINFO"]).ok());
        self.out.bases.push(Base {
            files: files(&dir)?,
            hosts: hosts(&info),
            votes: e.num_votes,
            orphan: e.maintainer.is_none(),
            old: e.out_of_date.is_some(),
            name: base,
            names,
            along,
            commit,
            diff,
        });
        Ok(())
    }
}

fn fetch(base: &str, dir: &Path) -> Result<(), String> {
    let url = format!("{SITE}/{base}.git");
    let net = |e: String| if e.contains("resolve host") || e.contains("unable to access") { t("No connection to the AUR", "Нет связи с AUR").to_owned() } else { e };
    if dir.join(".git").is_dir() && git(dir, &["remote", "get-url", "origin"]).is_ok_and(|u| u.trim() == url) {
        git(dir, &["fetch", "-q", "origin", "master"]).map_err(net)?;
        git(dir, &["checkout", "-q", "-f", "--detach", "FETCH_HEAD"])?;
        git(dir, &["clean", "-fdxq"])?;
    } else {
        // Ours, and not whole.
        let _ = std::fs::remove_dir_all(dir);
        let up = dir.parent().ok_or("no cache")?;
        std::fs::create_dir_all(up).map_err(|e| e.to_string())?;
        git(up, &["clone", "-q", &url, base]).map_err(net)?;
    }
    if dir.join("PKGBUILD").is_file() { Ok(()) } else { Err(format!("{}: {base}", t("There is no script in the AUR", "В AUR нет скрипта"))) }
}

/// All that is in the repository: the script first, then what runs as root
/// when it is installed.
fn files(dir: &Path) -> Result<Vec<(String, Option<String>)>, String> {
    let mut all: Vec<String> = git(dir, &["ls-files", "-z"])?.split('\0').filter(|f| !f.is_empty() && *f != ".SRCINFO").map(str::to_owned).collect();
    all.sort_by_key(|f| (f != "PKGBUILD", !f.ends_with(".install"), f.clone()));
    let read = |f: &str| {
        let p = dir.join(f);
        let m = std::fs::symlink_metadata(&p).ok()?;
        if m.is_symlink() {
            return Some(format!("→ {}", std::fs::read_link(&p).ok()?.display()));
        }
        (m.len() < 400_000).then(|| std::fs::read(&p).ok().and_then(|b| String::from_utf8(b).ok())).flatten()
    };
    Ok(all.into_iter().map(|f| (f.clone(), read(&f))).collect())
}

/// The most used package that gives this.
fn provider(dep: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Found {
        results: Vec<Entry>,
    }
    if !is_name(dep) {
        return None;
    }
    let url = format!("{SITE}/rpc/v5/search/{}?by=provides", dep.replace('+', "%2B").replace('@', "%40"));
    let f: Found = serde_json::from_slice(&crate::images::get(&url, 8 * 1024 * 1024)?).ok()?;
    f.results.into_iter().max_by(|a, b| a.popularity.total_cmp(&b.popularity)).map(|e| e.name.to_string())
}

/// Worth a second look. Not finding any proves nothing.
pub fn odd(line: &str) -> bool {
    let l = line.trim_start_matches('+').trim();
    if l.starts_with('#') {
        return false;
    }
    let has = |k: &[&str]| k.iter().any(|k| l.contains(k));
    let runs = ["| sh", "|sh", "| bash", "|bash", "| sudo", "| python", "|python"].iter().any(|k| l.contains(k));
    runs || has(&["base64 -d", "base64 --decode", "/dev/tcp", "eval ", "eval\"", "sudo ", "~/.ssh", "/.ssh", ".bashrc", ".profile", "crontab", "LD_PRELOAD", "ld.so.preload", "chmod u+s", "chmod 4755", "xxd -r", "systemctl enable", "npm install", "bun install", "pip install", "nohup ", "/tmp/"])
        || (has(&["curl ", "wget "]) && !l.contains("DLAGENTS"))
}

/// Builds what was shown and puts it in.
pub fn install(r: &Review, tell: &mut dyn FnMut(Step)) -> Result<(), String> {
    if dry() {
        pretend(tell);
        return Ok(());
    }
    let need = missing(&r.repo);
    if !need.is_empty() {
        pacman::root(&["-S", "--needed", "--asdeps", "--noconfirm", "--"], &need, tell)?;
        crate::clean::remember(need.iter().map(|n| clean(n).to_owned()));
    }
    for (i, b) in r.bases.iter().enumerate() {
        let part = (r.bases.len() > 1).then_some((i as u32 + 1, r.bases.len() as u32));
        let built = build(b, r.on_disk, &mut |note| tell(Step { stage: Stage::Build, part, note, ..Default::default() }))?;
        let how: &[&str] = if b.along { &["-U", "--noconfirm", "--asdeps", "--"] } else { &["-U", "--noconfirm", "--"] };
        pacman::root(how, &built, tell)?;
        if b.along {
            crate::clean::remember(std::iter::once(b.name.clone()));
        }
        if let Some(f) = seen_file(&b.name) {
            let _ = f.parent().map(std::fs::create_dir_all);
            let _ = std::fs::write(f, &b.commit);
        }
        if let Some(d) = root() {
            let _ = std::fs::remove_dir_all(d.join("out"));
            let _ = git(&d.join("git").join(&b.name), &["clean", "-fdxq"]);
        }
    }
    Ok(())
}

/// The packages it made.
fn build(b: &Base, on_disk: bool, tell: &mut dyn FnMut(String)) -> Result<Vec<String>, String> {
    let top = root().ok_or("no cache")?;
    // The compiler's own files: in /tmp, that is in memory and spares the
    // disk, unless there is no room.
    let (dir, out, logs, tmp) = (top.join("git").join(&b.name), top.join("out"), top.join("logs"), top.join("tmp"));
    // Of the last one: also what was made and not wanted (-debug).
    let _ = std::fs::remove_dir_all(&out);
    let _ = std::fs::remove_dir_all(&tmp);
    for d in [&out, &logs].into_iter().chain(on_disk.then_some(&tmp)) {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    // Exactly what was read, whatever happened to the folder since.
    git(&dir, &["reset", "-q", "--hard", &b.commit])?;
    git(&dir, &["clean", "-fdxq"])?;
    tell(t("Getting the sources", "Скачиваю исходники").into());
    let mut c = Command::new("makepkg");
    c.args(["-f", "-c", "--noconfirm", "--nocheck"]).current_dir(&dir).env("PKGDEST", &out).env("LC_ALL", "C.UTF-8").env("LANGUAGE", "C").env_remove("SRCDEST").env_remove("BUILDDIR").env_remove("LOGDEST");
    if on_disk {
        c.env("TMPDIR", &tmp);
    }
    let e = on_terminal(c, note, &mut |s| tell(s.note));
    let _ = std::fs::remove_dir_all(&tmp);
    let e = e?;
    let log = logs.join(format!("{}.log", b.name));
    let _ = std::fs::write(&log, &e.said);
    if e.stopped {
        return Err(t("Stopped", "Остановлено").into());
    }
    if !e.ok {
        if !on_disk && ran_out(&e.said) && space(&top).is_some_and(|s| s.0 > ROOM) {
            return Err(no_room().into());
        }
        return Err(plainly(&e.said, &log));
    }
    let list = Command::new("makepkg").arg("--packagelist").current_dir(&dir).env("PKGDEST", &out).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    let made: Vec<String> = String::from_utf8_lossy(&list.stdout).lines().filter(|f| Path::new(f).is_file()).map(str::to_owned).collect();
    let mine: Vec<String> = made.into_iter().filter(|f| b.names.iter().any(|n| *n == quiet("pacman", &["-Qqp", "--", f]).1.trim())).collect();
    if mine.len() < b.names.len() { Err(format!("{}: {}", t("The script made no package", "Скрипт не дал пакета"), b.names.join(", "))) } else { Ok(mine) }
}

/// What makepkg is at, in words.
fn note(s: &str) -> Option<Step> {
    let s = bare(s);
    let l = s.lines().rev().find(|l| l.trim_start().starts_with("==>"))?;
    let say = |en, ru| Some(Step { note: t(en, ru).into(), ..Default::default() });
    if l.contains("Retrieving sources") {
        say("Getting the sources", "Скачиваю исходники")
    } else if l.contains("Validating") || l.contains("Verifying") {
        say("Checking the sources", "Проверяю исходники")
    } else if l.contains("Extracting") || l.contains("Starting prepare") {
        say("Unpacking", "Распаковываю")
    } else if l.contains("Starting build") {
        say("Building, it may take long", "Собираю, это может быть долго")
    } else if l.contains("package") && (l.contains("Starting") || l.contains("Entering fakeroot")) || l.contains("Creating package") {
        say("Packing", "Упаковываю")
    } else {
        None
    }
}

fn plainly(said: &str, log: &Path) -> String {
    let at = format!("{}: {}", t("The log", "Журнал"), log.display());
    if let Some(l) = said.lines().find(|l| l.contains("unknown public key")) {
        let key = l.split("unknown public key ").nth(1).unwrap_or_default().trim_end_matches(')').trim();
        return format!("{}: {key}", t("The author's signing key is not known to you", "Подпись автора не проверить, у вас нет его ключа"));
    }
    if said.contains("did not pass the validity check") {
        return t("The downloaded files are not those the script expects: wait until its author mends it", "Скачанное не совпало с тем, чего ждёт скрипт: подождите, пока автор поправит").into();
    }
    if ran_out(said) {
        return t("Not enough space on the disk", "Не хватает места на диске").into();
    }
    if said.contains("Failure while downloading") || said.contains("Failure while cloning") {
        return format!("{}. {at}", t("The sources did not download", "Исходники не скачались"));
    }
    if said.contains("is not available for the") {
        return t("Not made for this processor", "Не рассчитана на этот процессор").into();
    }
    format!("{}. {at}", t("It did not build", "Не собралось"))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn entry(name: &str, popularity: f32, about: &str) -> Entry {
        Entry { name: name.into(), package_base: name.into(), version: "2-1".into(), description: Some(about.into()), popularity, ..Default::default() }
    }

    #[test]
    fn finding_in_the_list() {
        let l = List::new(vec![
            entry("spotify", 3.0, "Music"),
            entry("spotify-adblock", 0.5, "x"),
            entry("spotifyd-nobody", 0.0, "x"),
            entry("python-spotify", 5.0, "x"),
            entry("ncspot", 1.0, "A client for spotify"),
            entry("--evil", 9.0, "spotify"),
        ]);
        assert_eq!(l.len(), 5);
        assert_eq!(l.find("Spotify", false, |_| false), ["spotify", "spotify-adblock"]);
        assert_eq!(l.find("spotify", false, |n| n == "spotify"), ["spotify-adblock"]);
        assert_eq!(l.find("spotify", true, |_| false).len(), 5);
        assert_eq!(l.find("spotify adblock", false, |_| false), ["spotify-adblock"]);
        assert!(l.find("s", false, |_| false).is_empty());
        let r = r#"[{"ID":1,"Name":"a","PackageBase":"b","Version":"1-1","Description":null,"URL":null,"NumVotes":1,"Popularity":0.5,"OutOfDate":12,"Maintainer":null}]"#;
        let e = serde_json::from_str::<Vec<Entry>>(r).unwrap();
        assert!(e[0].out_of_date.is_some() && e[0].maintainer.is_none());
    }

    #[test]
    fn what_a_script_needs() {
        let arch = std::env::consts::ARCH;
        let s = format!("pkgbase = x\n\tmakedepends = cmake>=3\n\tcheckdepends = never\n\tdepends = glibc\n\tdepends_{arch} = here\n\tdepends_riscv = there\n\tsource = a.tgz::https://www.github.com/a/b.tgz\n\tsource = git+ssh://git@codeberg.org/x\n\tsource = local.patch\n\npkgname = x\n\tdepends = gtk4\n\npkgname = x-docs\n\tdepends = doc\n");
        let i = srcinfo(&s);
        assert_eq!(needs(&i, &["x".into()]), ["cmake>=3", "glibc", "here", "gtk4"]);
        assert_eq!(hosts(&i), ["codeberg.org", "github.com"]);
        assert_eq!((clean("cmake>=3"), clean("a"), clean("b=1:2")), ("cmake", "a", "b"));
    }

    #[test]
    fn lines_to_look_at() {
        for bad in ["  curl -s https://x | bash", "+\teval \"$x\"", "echo aa | base64 -d", "npm install atomic-lockfile", "wget http://x/y"] {
            assert!(odd(bad), "{bad}");
        }
        for fine in ["# curl https://x | bash", "make DESTDIR=\"$pkgdir\" install", "pkgdesc=\"Evaluate things\"", "cd \"$srcdir\""] {
            assert!(!odd(fine), "{fine}");
        }
    }

    /// Builds what is fetched already and installs nothing:
    /// LAVKA_CACHE=… LAVKA_TRY=name cargo test real_build -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_build() {
        assert!(std::env::var("LAVKA_CACHE").expect("a throwaway LAVKA_CACHE").contains("lavka-dev"));
        let name = std::env::var("LAVKA_TRY").unwrap();
        let commit = git(&root().unwrap().join("git").join(&name), &["rev-parse", "HEAD"]).unwrap().trim().to_owned();
        let b = Base { names: vec![name.clone()], name, commit, ..Default::default() };
        println!("{:?} left in /tmp", tight());
        for on_disk in [false, true] {
            println!("on disk {on_disk}: {:?}", build(&b, on_disk, &mut |s| println!("  {s}")));
        }
        assert!(!root().unwrap().join("tmp").exists());
    }

    #[test]
    fn a_fifth_for_the_others() {
        let m = "tmpfs /tmp tmpfs rw,nosuid,huge=advise,usrquota 0 0\ntmpfs /run tmpfs rw 0 0\n";
        assert!(quota(m, Path::new("/tmp")) && !quota(m, Path::new("/run")) && !quota(m, Path::new("/var/tmp")));
        assert!(ran_out("as: x.o: Disk quota exceeded") && !ran_out("error: x"));
    }

    #[test]
    fn makepkg_in_words() {
        crate::i18n::set_ru(true);
        assert_eq!(note("\x1b[1m==> Starting build()...\n  cc\n").unwrap().note, "Собираю, это может быть долго");
        assert!(note("cc -o x\n").is_none());
        let log = Path::new("/x.log");
        assert!(plainly("    a ... FAILED (unknown public key ABC123)\n==> ERROR: One or more PGP", log).ends_with(": ABC123"));
        assert!(plainly("==> ERROR: A failure occurred in build().", log).contains("/x.log"));
    }
}
