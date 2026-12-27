//! NixOS. What Lavka installs is written into a file of its own,
//! /etc/nixos/lavka.nix, that the user's configuration imports; no other
//! file there is touched, save flake.lock when the system is updated.
//! Rights are asked for by run0: NixOS has no working pkexec by default.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::catalog::{Offer, Source};
use crate::clean::{Junk, quiet};
use crate::i18n::t;
use crate::work::{Ended, Stage, Step, bare, dry, on_terminal, pretend};

const DIR: &str = "/etc/nixos";
const FILE: &str = "/etc/nixos/lavka.nix";
const BEFORE: &str = "/etc/nixos/lavka.nix.before";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Entry {
    /// kdePackages.kdenlive
    pub attr: String,
    pub version: String,
    pub about: String,
    pub home: String,
    pub license: String,
    /// It has something to start.
    pub main: bool,
    pub unfree: bool,
}

#[derive(Default, Serialize, Deserialize)]
pub struct List {
    pub release: String,
    pub all: Vec<Entry>,
    #[serde(skip)]
    by_attr: HashMap<String, u32>,
}

impl List {
    pub fn new(release: String, all: Vec<Entry>) -> List {
        let by_attr = all.iter().enumerate().map(|(i, e)| (e.attr.clone(), i as u32)).collect();
        List { release, all, by_attr }
    }

    pub fn get(&self, attr: &str) -> Option<&Entry> {
        self.by_attr.get(attr).map(|i| &self.all[*i as usize])
    }

    pub fn offer(&self, e: &Entry) -> Offer {
        Offer { source: Source::Nix, id: e.attr.clone(), from: format!("nixos-{}", self.release), version: e.version.clone(), sizes: None }
    }

    /// By the name a package has in the store: "kdenlive" is
    /// kdePackages.kdenlive.
    pub fn attr(&self, name: &str) -> Option<&Entry> {
        self.get(name).or_else(|| self.get(&format!("kdePackages.{name}")))
    }
}

pub fn last(attr: &str) -> &str {
    attr.rsplit('.').next().unwrap_or(attr)
}

fn release() -> Option<String> {
    let os = std::fs::read_to_string("/etc/os-release").ok()?;
    let v = os.lines().find_map(|l| l.strip_prefix("VERSION_ID="))?.trim_matches('"').to_owned();
    (!v.is_empty() && v.chars().all(|c| c.is_ascii_digit() || c == '.')).then_some(v)
}

pub fn there() -> bool {
    Path::new("/etc/NIXOS").exists() && release().is_some()
}

/// An attribute's path, nothing that could be more than a name.
pub fn is_attr(s: &str) -> bool {
    !s.is_empty() && s.split('.').all(|p| !p.is_empty() && !p.starts_with('-') && p.chars().all(|c| c.is_ascii_alphanumeric() || "_-+".contains(c)))
}

fn root_dir() -> Option<PathBuf> {
    Some(crate::images::cache_root()?.join("nix"))
}

/// The list as it was kept; `fresh`: made anew when older than three days.
/// Whole it is 400 MB of text, so only what is needed is kept.
pub fn list(fresh: bool) -> Option<List> {
    let v = release()?;
    let f = root_dir()?.join(format!("list-{v}.json.gz"));
    if !fresh {
        let mut l: List = serde_json::from_reader(std::io::BufReader::new(flate2::read::GzDecoder::new(std::fs::File::open(&f).ok()?))).ok()?;
        l = List::new(l.release, l.all);
        return Some(l);
    }
    let age = std::fs::metadata(&f).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    if age.is_some_and(|t| t < Duration::from_secs(3 * 24 * 3600)) {
        return None;
    }
    let raw = crate::images::get(&format!("https://channels.nixos.org/nixos-{v}/packages.json.br"), 64 * 1024 * 1024)?;
    let l = List::new(v, read(&raw)?);
    std::fs::create_dir_all(f.parent()?).ok()?;
    let part = f.with_extension("part");
    let mut z = flate2::write::GzEncoder::new(std::fs::File::create(&part).ok()?, flate2::Compression::fast());
    serde_json::to_writer(std::io::BufWriter::with_capacity(1 << 16, &mut z), &l).ok()?;
    z.finish().ok()?;
    std::fs::rename(&part, &f).ok()?;
    Some(l)
}

fn read(br: &[u8]) -> Option<Vec<Entry>> {
    let s = std::io::BufReader::with_capacity(1 << 20, brotli_decompressor::Decompressor::new(br, 1 << 16));
    serde_json::from_reader::<_, Whole>(s).ok().map(|w| w.packages.0)
}

#[derive(Deserialize)]
struct Whole {
    packages: Kept,
}

#[cfg(test)]
pub fn whole(file: &str) -> List {
    List::new("26.11".into(), read(&std::fs::read(file).unwrap()).unwrap())
}

/// The entries worth keeping, picked while they are read.
struct Kept(Vec<Entry>);

#[derive(Deserialize)]
struct Raw {
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    meta: Option<Meta>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Meta {
    available: bool,
    broken: bool,
    insecure: bool,
    unsupported: bool,
    unfree: bool,
    description: Option<String>,
    homepage: Option<serde_json::Value>,
    license: Option<serde_json::Value>,
    main_program: Option<String>,
}

impl<'de> Deserialize<'de> for Kept {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = Kept;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("packages by name")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut m: A) -> Result<Kept, A::Error> {
                let mut out = Vec::new();
                while let Some(attr) = m.next_key::<String>()? {
                    // Other sets are parts for programming languages, editors…
                    let wanted = is_attr(&attr) && (!attr.contains('.') || attr.starts_with("kdePackages."));
                    if !wanted {
                        m.next_value::<serde::de::IgnoredAny>()?;
                        continue;
                    }
                    let r: Raw = m.next_value()?;
                    let k = r.meta.unwrap_or_default();
                    if k.broken || k.insecure || k.unsupported || !(k.available || k.unfree) {
                        continue;
                    }
                    let first = |v: serde_json::Value| if let serde_json::Value::Array(a) = v { a.into_iter().next() } else { Some(v) };
                    let license = k.license.and_then(first).and_then(|l| ["spdxId", "shortName"].iter().find_map(|f| l.get(*f)?.as_str().map(str::to_owned)).or_else(|| l.as_str().map(str::to_owned)));
                    out.push(Entry {
                        attr,
                        version: r.version.unwrap_or_default(),
                        about: k.description.unwrap_or_default(),
                        home: k.homepage.and_then(first).and_then(|h| h.as_str().map(str::to_owned)).unwrap_or_default(),
                        license: license.unwrap_or_default(),
                        main: k.main_program.is_some(),
                        unfree: k.unfree,
                    });
                }
                Ok(Kept(out))
            }
        }
        d.deserialize_map(V)
    }
}

/// Programs that are more than a package: their module sets up the rest
/// (rights, services, 32-bit libraries).
pub const SPECIAL: &[(&str, &[&str])] = &[
    ("steam", &["programs.steam.enable = true;"]),
    ("gamemode", &["programs.gamemode.enable = true;"]),
    ("gamescope", &["programs.gamescope.enable = true;"]),
    ("docker", &["virtualisation.docker.enable = true;"]),
    ("podman", &["virtualisation.podman.enable = true;"]),
    ("waydroid", &["virtualisation.waydroid.enable = true;"]),
    ("virt-manager", &["programs.virt-manager.enable = true;", "virtualisation.libvirtd.enable = true;"]),
    ("flatpak", &["services.flatpak.enable = true;"]),
    ("sunshine", &["services.sunshine.enable = true;", "services.sunshine.capSysAdmin = true;"]),
    ("localsend", &["programs.localsend.enable = true;"]),
    ("tailscale", &["services.tailscale.enable = true;"]),
    ("wireshark", &["programs.wireshark.enable = true;"]),
];

pub fn special(attr: &str) -> Option<&'static [&'static str]> {
    SPECIAL.iter().find(|s| s.0 == attr).map(|s| s.1)
}

/// The file for these: name, and whether its licence is a closed one.
pub fn write(all: &BTreeMap<String, bool>) -> String {
    let mut s = String::from(
        "# Written by Lavka: programs installed with it. Your own settings belong\n# into your own files: this one is written anew each time.\n{ pkgs, ... }:\n{\n  environment.systemPackages = [\n",
    );
    for a in all.keys().filter(|a| special(a).is_none()) {
        let path: String = a.split('.').map(|p| if p.starts_with(|c: char| c.is_ascii_digit()) || p.contains('+') { format!(".\"{p}\"") } else { format!(".{p}") }).collect();
        s += &format!("    pkgs{path}\n");
    }
    s += "  ];\n";
    for a in all.keys() {
        for l in special(a).unwrap_or_default() {
            s += &format!("  {l} # lavka: {a}\n");
        }
    }
    if all.values().any(|u| *u) {
        s += "  # Some of them are not free software.\n  nixpkgs.config.allowUnfree = true;\n";
    }
    s + "}\n"
}

/// What is in such a file.
pub fn parse(s: &str) -> BTreeSet<String> {
    s.lines()
        .filter_map(|l| {
            let l = l.trim();
            let a = l.rsplit_once("# lavka: ").map(|x| x.1.to_owned()).or_else(|| Some(l.strip_prefix("pkgs.")?.replace('"', "")))?;
            is_attr(&a).then_some(a)
        })
        .collect()
}

pub fn chosen() -> BTreeSet<String> {
    std::fs::read_to_string(FILE).map(|s| parse(&s)).unwrap_or_default()
}

/// What "as it was before" would put in and take away.
pub fn back() -> Option<(Vec<String>, Vec<String>)> {
    let (was, now) = (parse(&std::fs::read_to_string(BEFORE).ok()?), chosen());
    if was == now {
        return None;
    }
    Some((was.difference(&now).cloned().collect(), now.difference(&was).cloned().collect()))
}

/// Something in /etc/nixos names our file.
pub fn joined() -> bool {
    fn look(d: &Path, deep: u8) -> bool {
        std::fs::read_dir(d).into_iter().flatten().flatten().any(|f| {
            let p = f.path();
            if p.is_dir() {
                return deep > 0 && !f.file_name().to_string_lossy().starts_with('.') && look(&p, deep - 1);
            }
            p.extension().is_some_and(|e| e == "nix")
                && p != Path::new(FILE)
                && std::fs::read_to_string(&p).is_ok_and(|s| s.lines().any(|l| l.split('#').next().unwrap_or_default().contains("lavka.nix")))
        })
    }
    look(Path::new(DIR), 2)
}

/// Where the line belongs, and the line.
pub fn how_to_join() -> String {
    let file = if Path::new(DIR).join("configuration.nix").is_file() { "configuration.nix" } else { "flake.nix" };
    if file == "flake.nix" {
        format!("{} {DIR}/flake.nix:\n\n    ./lavka.nix\n\n{}", t("Add to the list of modules in", "Добавьте в список modules в файле"), t("Lavka makes the file itself.", "Сам файл Lavka создаст."))
    } else {
        format!("{} {DIR}/configuration.nix:\n\n    ./lavka.nix\n\n{}", t("Add to the list imports = [ … ] in", "Добавьте в список imports = [ … ] в файле"), t("Lavka makes the file itself.", "Сам файл Lavka создаст."))
    }
}

/// Programs in the system's menu, whoever put them there: the package's
/// name, its version, the launcher.
pub fn launchers() -> Vec<(String, String, PathBuf)> {
    let user = std::env::var("USER").unwrap_or_default();
    let mut dirs = vec![PathBuf::from("/run/current-system/sw/share/applications"), PathBuf::from("/etc/profiles/per-user").join(user).join("share/applications")];
    dirs.extend(dirs::home_dir().map(|h| h.join(".nix-profile/share/applications")));
    let mut out = Vec::new();
    for d in dirs {
        for f in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = f.path();
            if p.extension().is_none_or(|e| e != "desktop") {
                continue;
            }
            // /nix/store/<32 letters>-vlc-3.0.24/share/applications/…
            let Ok(real) = p.canonicalize() else { continue };
            if let Some((n, v)) = real.components().nth(3).and_then(|c| named(&c.as_os_str().to_string_lossy())) {
                out.push((n, v, p));
            }
        }
    }
    out
}

/// "hash-name-1.2" → name, 1.2.
fn named(s: &str) -> Option<(String, String)> {
    let s = s.get(33..)?;
    let s = s.strip_suffix(".desktop").unwrap_or(s);
    let at = s.match_indices('-').find(|(i, _)| s[i + 1..].starts_with(|c: char| c.is_ascii_digit())).map(|m| m.0);
    Some(at.map_or((s.to_owned(), String::new()), |i| (s[..i].to_owned(), s[i + 1..].to_owned())))
}

/// The commit the system is made of and the channel's newest differ.
pub fn newer() -> Option<(String, String)> {
    let v = release()?;
    let os = std::fs::read_to_string("/etc/os-release").ok()?;
    let own = os.lines().find_map(|l| l.strip_prefix("BUILD_ID="))?.trim_matches('"').to_owned();
    let got = crate::images::get(&format!("https://channels.nixos.org/nixos-{v}/git-revision"), 1000)?;
    let new = String::from_utf8(got).ok()?.trim().to_owned();
    // "26.11.20261220.1fbe61b"
    let short = own.rsplit('.').next()?;
    (short.len() >= 7 && new.len() == 40 && !new.starts_with(short)).then(|| (own.clone(), new[..7].to_owned()))
}

/// Of a flake: which of its systems this one is.
fn flake() -> Result<Option<String>, String> {
    if !Path::new(DIR).join("flake.nix").is_file() {
        return Ok(None);
    }
    let dir = Path::new(DIR).canonicalize().map_err(|e| e.to_string())?;
    let out = nix().args(["eval", "--no-write-lock-file", "--json", &format!("path:{}#nixosConfigurations", dir.display()), "--apply", "builtins.attrNames"]).output().map_err(|e| e.to_string())?;
    let names: Vec<String> = serde_json::from_slice(&out.stdout).map_err(|_| reason(&String::from_utf8_lossy(&out.stderr)))?;
    let host = std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
    match (names.iter().find(|n| **n == host.trim()), &names[..]) {
        (Some(n), _) | (None, [n]) if is_attr(n) => Ok(Some(n.clone())),
        _ => Err(format!("{}: {}", t("The flake has a few systems, and none is named as this computer", "Во flake несколько систем, и ни одна не названа как этот компьютер"), names.join(", "))),
    }
}

fn nix() -> Command {
    let mut c = Command::new("nix");
    c.args(["--extra-experimental-features", "nix-command flakes"]).env("LC_ALL", "C.UTF-8").stdin(Stdio::null());
    c
}

#[derive(Clone, Debug, PartialEq)]
pub enum Work {
    /// Put these in, take these away.
    Change { add: Vec<(String, bool)>, gone: Vec<String> },
    /// The list as it was before the last change.
    Back,
    /// The newest of the channel, for the whole system.
    Update,
}

/// Root's part. The new file is first built into a system; should that
/// fail, the old one comes back, so the next rebuild is never broken by us.
/// Ends with 10: not built, nothing changed; 20: built and switched to, but
/// some service did not start.
const SCRIPT: &str = r#"
d=$(realpath /etc/nixos) && cd "$d" || exit 11
[ -r /etc/set-environment ] && . /etc/set-environment
export LC_ALL=C.UTF-8
what=$1 flake=$2
keep() { rm -f "$1.lavka-old"; [ -e "$1" ] && cp -p "$1" "$1.lavka-old"; return 0; }
undo() { if [ -e "$1.lavka-old" ]; then mv -f "$1.lavka-old" "$1"; else rm -f "$1"; fi; }
keep lavka.nix; keep flake.lock
trap 'undo lavka.nix; undo flake.lock; exit 10' INT TERM HUP
case $what in
  change) printf %s "$3" > lavka.nix ;;
  back) cp -f lavka.nix.before lavka.nix || exit 11 ;;
esac
# A flake in git sees only what git knows; its index stays its owner's.
[ -d .git ] && runuser -u "$(stat -c %U .git)" -- git -C "$d" add -N lavka.nix 2>/dev/null
ok=1
if [ -n "$flake" ]; then
  [ "$what" = update ] && { nix --extra-experimental-features 'nix-command flakes' flake update --flake "path:$d" || ok=; }
  [ -n "$ok" ] && { nixos-rebuild boot --flake "path:$d#$flake" || ok=; }
else
  [ "$what" = update ] && { nix-channel --update || ok=; }
  [ -n "$ok" ] && { nixos-rebuild boot || ok=; }
fi
if [ -z "$ok" ]; then
  [ "$what" = update ] && [ -z "$flake" ] && nix-channel --rollback
  undo lavka.nix; undo flake.lock; exit 10
fi
trap '' INT TERM HUP
echo "lavka: switching"
if [ "$what" != update ]; then
  if [ -e lavka.nix.lavka-old ]; then mv -f lavka.nix.lavka-old lavka.nix.before; else printf '{ }\n' > lavka.nix.before; fi
fi
rm -f lavka.nix.lavka-old flake.lock.lavka-old
# In the user's own folder they are the user's too.
for f in lavka.nix lavka.nix.before flake.lock; do [ -e "$f" ] && chown --reference=. "$f"; done
/nix/var/nix/profiles/system/bin/switch-to-configuration test || exit 20
"#;

/// Ok: with a word about what did not go quite well, if anything.
pub fn run(w: &Work, tell: &mut dyn FnMut(Step)) -> Result<Option<String>, String> {
    if dry() {
        pretend(tell);
        return Ok(None);
    }
    if !joined() {
        return Err(t("Lavka is not joined to the system's configuration yet", "Lavka ещё не подключена к настройкам системы").into());
    }
    let flake = flake()?.unwrap_or_default();
    let (what, text) = match w {
        Work::Back => ("back", String::new()),
        Work::Update => ("update", String::new()),
        Work::Change { add, gone } => {
            // Of those there already it is not known if they are closed: the
            // line for it stays.
            let closed = std::fs::read_to_string(FILE).is_ok_and(|s| s.contains("allowUnfree = true"));
            let mut all: BTreeMap<String, bool> = chosen().into_iter().map(|a| (a, closed)).collect();
            all.retain(|a, _| !gone.contains(a));
            all.extend(add.iter().filter(|a| is_attr(&a.0)).cloned());
            ("change", write(&all))
        }
    };
    let mut far = Far::default();
    let e = as_root(SCRIPT, &[what, &flake, &text], &mut |s| far.see(s), tell)?;
    match e.code {
        _ if e.ok => Ok(None),
        Some(20) => Ok(Some(t("Done, but some service did not start: a restart may help", "Готово, но какая-то служба не запустилась: может помочь перезагрузка").into())),
        _ if e.stopped => Err(t("Stopped, nothing has changed", "Остановлено, ничего не изменилось").into()),
        _ => Err(reason(&e.said)),
    }
}

/// A script as root, after the desktop's own window has asked for the
/// password; `see` tells what its words mean.
fn as_root(script: &str, args: &[&str], see: &mut dyn FnMut(&str) -> Option<Step>, tell: &mut dyn FnMut(Step)) -> Result<Ended, String> {
    let mut c = Command::new("run0");
    c.args(["--background=", "--pty", "--description", "Lavka", "--", "/run/current-system/sw/bin/bash", "-c", script, "lavka"]).args(args);
    let mut nobody = false;
    let e = on_terminal(c, raw, &mut |s| {
        // No window for the password: it is asked for here, where nobody is.
        if s.note.contains("==== AUTHENTICATING") {
            nobody = true;
            crate::work::stop();
        }
        if let Some(s) = see(&s.note) {
            tell(s);
        }
    })?;
    if nobody {
        return Err(reason("Not authorized"));
    }
    if let Some(l) = root_dir().map(|d| d.join("last.log")) {
        let _ = std::fs::create_dir_all(l.parent().unwrap_or(&l));
        let _ = std::fs::write(l, &e.said);
    }
    Ok(e)
}

const PROFILES: &str = "/nix/var/nix/profiles";
/// The line of `old` for everything that no version holds.
pub const REST: &str = "rest";
/// So many of the newest versions are not offered to go by themselves.
const KEEP: usize = 3;

/// Versions of the system, the newest first: number, where it lies, since
/// when.
fn versions() -> Vec<(u32, PathBuf, std::time::SystemTime)> {
    let mut all: Vec<_> = std::fs::read_dir(PROFILES)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_str()?.strip_prefix("system-")?.strip_suffix("-link")?.parse().ok()?;
            Some((n, std::fs::canonicalize(e.path()).ok()?, e.path().symlink_metadata().ok()?.modified().ok()?))
        })
        .collect();
    all.sort_by_key(|v| std::cmp::Reverse(v.0));
    all
}

/// What the computer runs, was started with, and will start with.
fn in_use() -> Vec<PathBuf> {
    [&format!("{PROFILES}/system"), "/run/current-system", "/run/booted-system"].iter().filter_map(|p| std::fs::canonicalize(p).ok()).collect()
}

/// Versions that can go (those in use are not among them), and the rest.
pub fn old() -> Vec<Junk> {
    let used = in_use();
    let mut all = Vec::new();
    for (i, (n, dir, when)) in versions().into_iter().enumerate() {
        if used.contains(&dir) {
            continue;
        }
        let version = std::fs::read_to_string(dir.join("nixos-version")).unwrap_or_default();
        let since = quiet("date", &["-d", &format!("@{}", when.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())), "+%d.%m.%Y %H:%M"]).output();
        let since = since.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned()).unwrap_or_default();
        let name = format!("{} {n}  ·  {since}", t("System version", "Версия системы"));
        all.push(Junk { source: Source::Nix, id: n.to_string(), name, note: format!("NixOS {}", version.trim()), bytes: 0, system: true, on: i >= KEEP });
    }
    let bytes = dead();
    if bytes > 1_000_000 || !all.is_empty() {
        let (name, note) = (t("Leftovers", "Остатки"), t("Removed programs, tried ones, what builds needed", "Удалённые и попробованные программы, материалы сборок"));
        all.push(Junk { source: Source::Nix, id: REST.into(), name: name.into(), note: note.into(), bytes, system: true, on: bytes > 1_000_000 || all.iter().any(|j| j.on) });
    }
    all
}

/// "/nix/store/…  12345" of each.
fn weights(s: &str) -> HashMap<String, u64> {
    s.lines().filter_map(|l| Some((l.split_whitespace().next()?.to_owned(), l.split_whitespace().last()?.parse().ok()?))).collect()
}

/// How much nothing holds even now.
fn dead() -> u64 {
    let Ok(out) = quiet("nix-store", &["--gc", "--print-dead"]).output() else { return 0 };
    // Asked about one by one a path that is not whole would spoil the answer.
    let mut c = nix();
    c.args(["path-info", "--all", "-s"]).stderr(Stdio::null());
    let all = c.output().map(|o| weights(&String::from_utf8_lossy(&o.stdout))).unwrap_or_default();
    String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| all.get(l.trim())).sum()
}

/// What goes when these versions do, the leftovers too.
pub fn frees(gone: &[u32]) -> u64 {
    let of = |v: Vec<PathBuf>| {
        if v.is_empty() {
            return HashMap::new();
        }
        let mut c = nix();
        c.args(["path-info", "-r", "-s"]).args(v).stderr(Stdio::null());
        c.output().map(|o| weights(&String::from_utf8_lossy(&o.stdout))).unwrap_or_default()
    };
    let (go, stay): (Vec<_>, Vec<_>) = versions().into_iter().partition(|v| gone.contains(&v.0));
    let stay = of(stay.into_iter().map(|v| v.1).chain(in_use()).collect());
    dead() + of(go.into_iter().map(|v| v.1).collect()).iter().filter(|p| !stay.contains_key(p.0)).map(|p| p.1).sum::<u64>()
}

/// The boot menu is made anew before anything is erased, so it never names
/// what is not there. Versions in use are looked at once more.
const CLEAN: &str = r#"
cd /nix/var/nix/profiles || exit 11
[ -r /etc/set-environment ] && . /etc/set-environment
export LC_ALL=C.UTF-8
trap '' INT TERM HUP
gone=
for n in "$@"; do
  case $n in ''|*[!0-9]*) continue ;; esac
  l=$(readlink -e "system-$n-link") || continue
  for k in system /run/current-system /run/booted-system; do [ "$l" = "$(readlink -f "$k")" ] && continue 2; done
  gone="$gone $n"
done
if [ -n "$gone" ]; then
  nix-env -p /nix/var/nix/profiles/system --delete-generations $gone || exit 12
  /nix/var/nix/profiles/system/bin/switch-to-configuration boot || exit 13
fi
trap - INT TERM HUP
echo "lavka: cleaning"
exec nix-store --gc
"#;

/// Ok: how much was freed, in words.
pub fn clean(gone: &[u32], tell: &mut dyn FnMut(Step)) -> Result<Option<String>, String> {
    let args: Vec<String> = gone.iter().map(u32::to_string).collect();
    let (mut n, mut rest, mut cleaning) = (0, String::new(), false);
    let mut see = |s: &str| {
        rest += &bare(s);
        let cut = rest.rfind('\n')? + 1;
        for l in rest.drain(..cut).collect::<String>().lines() {
            cleaning |= l.trim() == "lavka: cleaning";
            n += u32::from(l.trim_start().starts_with("deleting '/nix/store/"));
        }
        let note = match n {
            0 if cleaning => t("Looking for what is not needed", "Ищу ненужное").to_owned(),
            0 => t("Putting the boot menu in order", "Привожу в порядок меню загрузки").to_owned(),
            n => format!("{}: {n}", t("Erased", "Удалено")),
        };
        // The erasing may be cut short, what comes before may not.
        Some(Step { stage: if cleaning { Stage::Build } else { Stage::Apply }, note, ..Default::default() })
    };
    let e = as_root(CLEAN, &args.iter().map(String::as_str).collect::<Vec<_>>(), &mut see, tell)?;
    match e.code {
        _ if e.ok => Ok(freed(&bare(&e.said)).map(|b| format!("{}: {}", t("Cleaned up, freed", "Ненужное убрано, освобождено"), crate::app::human(b)))),
        Some(13) => Err(t("The old versions are out of the list, but the boot menu was not made anew: nothing is erased", "Старые версии убраны из списка, но меню загрузки не обновилось: с диска ничего не удалено").into()),
        _ if e.stopped => Err(t("Stopped: what is left goes the next time", "Остановлено: остальное уберётся в следующий раз").into()),
        _ => Err(reason(&e.said)),
    }
}

/// "123 store paths deleted, 456.7 MiB freed"
fn freed(said: &str) -> Option<u64> {
    let l = said.lines().rev().find(|l| l.contains("store paths deleted"))?;
    Some(crate::pacman::bytes(l.split_once("deleted,")?.1))
}

/// The text as it is: what it means depends on what was before.
fn raw(s: &str) -> Option<Step> {
    Some(Step { note: s.to_owned(), ..Default::default() })
}

/// How far a rebuild is: it says how many there are, then each.
#[derive(Default)]
struct Far {
    rest: String,
    paths: u32,
    builds: u32,
    done: u32,
    switching: bool,
}

impl Far {
    fn see(&mut self, s: &str) -> Option<Step> {
        self.rest += &bare(s);
        let cut = self.rest.rfind('\n')? + 1;
        let lines: String = self.rest.drain(..cut).collect();
        for l in lines.lines().map(str::trim) {
            // "these 12 paths will be fetched (3.4 MiB download, …):"
            let n = || l.split_whitespace().find_map(|w| w.parse::<u32>().ok()).unwrap_or(1);
            if l.contains("will be fetched") {
                self.paths += n();
            } else if l.contains("will be built") {
                self.builds += n();
            } else if l.starts_with("copying path") || l.starts_with("building '") {
                self.done += 1;
            } else if l == "lavka: switching" {
                self.switching = true;
            }
        }
        let all = self.paths + self.builds;
        Some(if self.switching {
            Step { stage: Stage::Apply, note: t("Switching the system over", "Переключаю систему").into(), ..Default::default() }
        } else if all > 0 {
            let done = self.done.min(all);
            Step { stage: Stage::Build, percent: Some((done * 100 / all) as u8), part: Some((done, all)), note: t("Downloading and putting together", "Скачиваю и собираю").into(), ..Default::default() }
        } else {
            Step { stage: Stage::Build, note: t("Working out what is needed", "Считаю, что понадобится").into(), ..Default::default() }
        })
    }
}

/// Fetches one without installing it; then it can be started.
pub fn fetch(attr: &str, tell: &mut dyn FnMut(Step)) -> Result<(), String> {
    if !is_attr(attr) {
        return Err(t("A wrong name", "Неправильное имя").into());
    }
    if dry() {
        pretend(tell);
        return Ok(());
    }
    let mut c = nix();
    c.args(["build", "--impure", "--no-link", "-L", "-v", "-f", "<nixpkgs>", attr]).env("NIXPKGS_ALLOW_UNFREE", "1");
    let mut far = Far::default();
    let e = on_terminal(c, raw, &mut |s| {
        if let Some(s) = far.see(&s.note) {
            tell(s);
        }
    })?;
    if e.stopped {
        return Err(t("Stopped", "Остановлено").into());
    }
    if e.ok { Ok(()) } else { Err(reason(&e.said)) }
}

/// Starts its main program from the store.
pub fn start(attr: &str) {
    use std::os::unix::process::CommandExt;
    if dry() || !is_attr(attr) {
        return;
    }
    let mut c = nix();
    c.args(["run", "--impure", "-f", "<nixpkgs>", attr]).env("NIXPKGS_ALLOW_UNFREE", "1").env_remove("LC_ALL").stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
    if let Ok(mut child) = c.spawn() {
        std::thread::spawn(move || child.wait());
    }
}

/// What went wrong, for a person.
fn reason(said: &str) -> String {
    let said = bare(said);
    let has = |k: &[&str]| k.iter().any(|k| said.contains(k));
    if has(&["No space left on device"]) {
        return t("Not enough space on the disk", "Не хватает места на диске").into();
    }
    if has(&["Could not resolve host", "Couldn't resolve host", "Timeout was reached", "unable to download"]) {
        return t("No connection to the store", "Нет связи с хранилищем").into();
    }
    if has(&["Access denied", "Interactive authentication required", "Permission denied", "Not authorized", "Authentication required", "Failed to start transient"]) {
        return t("Not allowed: the password was not given, or there is no window to ask for it", "Нет разрешения: пароль не введён или нет окна, чтобы его спросить").into();
    }
    if has(&["has an unfree license"]) {
        return t("Not free software: your configuration forbids it", "Закрытая программа: ваши настройки её запрещают").into();
    }
    if has(&["collision between"]) {
        return t("Two programs bring the same file: remove one of them", "Две программы несут один и тот же файл: уберите одну из них").into();
    }
    if let Some(l) = said.lines().find(|l| l.contains("undefined variable") || l.contains("' missing") && l.contains("attribute '")) {
        let name = l.split('\'').nth(1).unwrap_or_default();
        // Not in our file: the user's own is wrong, and where.
        let at = said.lines().filter_map(|l| l.trim().strip_prefix("at /")?.split(".nix:").next().map(|f| (f.to_owned(), l))).rfind(|x| !["/nixos/modules/", "/nixos/lib/", "/pkgs/", "-source/lib/", "/nixos/lib/"].iter().any(|own| x.0.contains(own)));
        if !said.contains("lavka.nix:")
            && let Some((f, l)) = at
        {
            let n: String = l.split(".nix:").nth(1).unwrap_or_default().chars().take_while(char::is_ascii_digit).collect();
            let f = f.rsplit('/').next().unwrap_or_default();
            return format!("{} {f}.nix:{n}: {name}", t("Your own configuration has an unknown name,", "В ваших собственных настройках неизвестное имя,"));
        }
        return format!("{}: {name}", t("Your version of the system has no such program: update it first", "В вашей версии системы такой программы нет: сначала обновите систему"));
    }
    let last = said.lines().map(str::trim).rfind(|l| l.starts_with("error:") && l.len() > 8);
    last.map_or_else(|| t("The system was not built", "Система не собралась").into(), |l| l.trim_start_matches("error:").trim().chars().take(300).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_file_there_and_back() {
        let all: BTreeMap<String, bool> = [("vlc", false), ("kdePackages.kdenlive", false), ("steam", true), ("7zz-x", false), ("virt-manager", false)].map(|(a, u)| (a.to_owned(), u)).into();
        let s = write(&all);
        assert!(s.contains("    pkgs.vlc\n") && s.contains("    pkgs.\"7zz-x\"\n") && s.contains("programs.steam.enable = true; # lavka: steam"));
        assert!(s.contains("allowUnfree") && !s.contains("pkgs.steam"));
        assert_eq!(parse(&s), all.keys().cloned().collect());
        let none = write(&BTreeMap::new());
        assert!(parse(&none).is_empty() && !none.contains("allowUnfree"));
        for bad in ["a b", "x;y", "", "a..b", "$(x)", "-a", "\"", "a\nb"] {
            assert!(!is_attr(bad), "{bad}");
        }
    }

    #[test]
    fn picking_from_the_whole_list() {
        let j = r#"{"version":2,"packages":{"vlc":{"meta":{"available":true,"description":"Player","homepage":["https://v.org","x"],"license":[{"spdxId":"GPL-2.0"}],"mainProgram":"vlc","platforms":[]},"version":"3","name":"x"},
"python3Packages.a":{"meta":{"available":true}},"bad":{"meta":{"available":true,"broken":true}},"zoom":{"meta":{"available":false,"unfree":true,"license":{"shortName":"unfree"},"homepage":null}},"kdePackages.ark":{"meta":{"available":true}},"nometa":{}}}"#;
        let k = serde_json::from_str::<Whole>(j).unwrap().packages.0;
        assert_eq!(k.iter().map(|e| e.attr.as_str()).collect::<Vec<_>>(), ["vlc", "zoom", "kdePackages.ark"]);
        assert_eq!((k[0].home.as_str(), k[0].license.as_str(), k[0].main, k[1].unfree), ("https://v.org", "GPL-2.0", true, true));
    }

    #[test]
    fn what_was_freed() {
        assert_eq!(freed("deleting unused links...\n12 store paths deleted, 1.50 GiB freed\n"), Some(1_610_612_736));
        assert_eq!(freed("error: x"), None);
        assert_eq!(weights("/nix/store/a-b \t 120\n/nix/store/c 7\n").values().sum::<u64>(), 127);
    }

    #[test]
    fn how_far_it_is() {
        crate::i18n::set_ru(true);
        let mut f = Far::default();
        assert_eq!(f.see("building the system configuration...\n").unwrap().percent, None);
        assert_eq!(f.see("these 3 paths will be fetched (1.0 MiB download, 2 MiB unpacked):\n  /nix/a\nthis derivation will be built:\n  /nix/b.drv\n").unwrap().percent, Some(0));
        assert!(f.see("copying path '/nix/a' fr").is_none());
        let s = f.see("om 'https://x'...\nbuilding '/nix/b.drv'...\n").unwrap();
        assert_eq!((s.percent, s.part), (Some(50), Some((2, 4))));
        assert_eq!(f.see("lavka: switching\n").unwrap().stage, Stage::Apply);
    }

    #[test]
    fn names_and_reasons() {
        crate::i18n::set_ru(true);
        let h = "0123456789abcdef0123456789abcdef";
        assert_eq!(named(&format!("{h}-obs-studio-32.0.1")), Some(("obs-studio".into(), "32.0.1".into())));
        assert_eq!(named(&format!("{h}-desktops")), Some(("desktops".into(), String::new())));
        assert!(reason("error: attribute 'foo' missing\n").ends_with(": foo"));
        assert!(reason("error:\n  … while\n  error: undefined variable 'bar'").ends_with(": bar"));
        assert_eq!(reason("error: odd\n"), "odd");
        assert_eq!(reason("error: undefined variable 'gitt'\n  at /x/nixos/modules/system/top-level.nix:64:1:\n  at /etc/nixos/configuration.nix:14:3:\n"), "В ваших собственных настройках неизвестное имя, configuration.nix:14: gitt");
        assert!(reason("error: attribute 'foo' missing\n  at /etc/nixos/lavka.nix:6:5:\n").starts_with("В вашей версии"));
    }

    /// The channel's whole list: cargo test nix_whole -- --ignored --nocapture
    #[test]
    #[ignore]
    fn nix_whole() {
        let f = std::env::var("LAVKA_NIX").expect("LAVKA_NIX=packages.json.br");
        let t = std::time::Instant::now();
        let l = List::new("26.11".into(), read(&std::fs::read(f).unwrap()).unwrap());
        println!("{} in {:?}", l.all.len(), t.elapsed());
        assert!(l.all.len() > 20000 && l.get("kdePackages.kdenlive").is_some());
        let flat = crate::catalog::load(&crate::catalog::flatpak_dirs(), "ru");
        let t = std::time::Instant::now();
        let c = crate::catalog::merge_nix(flat, &l);
        let two: Vec<_> = c.all.iter().filter(|p| p.offers.len() > 1).collect();
        println!("{} in both, {:?}", two.len(), t.elapsed());
        let odd: Vec<_> = two.iter().map(|p| format!("{}={}", p.id, p.offers[0].id)).collect();
        println!("{}", odd.join(" "));
        for s in crate::picks::SHELVES {
            let gone: Vec<_> = s.ids.iter().filter(|i| c.get(i).is_none_or(|p| p.offer(Source::Nix).is_none())).collect();
            println!("{}: without Nix {gone:?}", s.en);
        }
    }
}
