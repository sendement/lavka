//! What can be installed: programs as their stores describe them. Flatpak
//! keeps every remote's catalogue (AppStream) and its icons on the disk, so
//! it opens without the network.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use quick_xml::events::Event;

use crate::pacman::Info;

/// Which store a program is from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Source {
    Pacman,
    Nix,
    Flatpak,
    /// Scripts by anybody, built here.
    Aur,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::Pacman => "pacman",
            Source::Nix => "Nix",
            Source::Flatpak => "Flatpak",
            Source::Aur => "AUR",
        }
    }
}

/// Where a program can be taken from.
#[derive(Clone, Debug)]
pub struct Offer {
    pub source: Source,
    /// As it is called there: org.videolan.VLC, vlc.
    pub id: String,
    /// Flatpak's remote, pacman's repository.
    pub from: String,
    pub version: String,
    /// To download and to keep, if the catalogue tells.
    pub sizes: Option<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Art {
    File(PathBuf),
    Url(String),
}

#[derive(Clone, Debug)]
pub struct Shot {
    pub small: String,
    pub full: String,
}

#[derive(Clone, Debug)]
pub struct Pkg {
    /// Flathub's name for it, if it is there (org.videolan.VLC), else
    /// "pacman/name".
    pub id: String,
    /// The one to take, unless told otherwise, first.
    pub offers: Vec<Offer>,
    /// Something people start, not a library or a part of another.
    pub program: bool,
    pub name: String,
    pub summary: String,
    /// Paragraphs; a list's items begin with "• ".
    pub about: Vec<String>,
    pub developer: String,
    pub license: String,
    pub home: String,
    pub icon: Option<Art>,
    pub shots: Vec<Shot>,
    pub cats: Vec<String>,
    /// Lower case, for the search.
    pub words: String,
}

impl Pkg {
    pub fn offer(&self, s: Source) -> Option<&Offer> {
        self.offers.iter().find(|o| o.source == s)
    }
}

#[derive(Default)]
pub struct Catalog {
    pub all: Vec<Arc<Pkg>>,
    by_id: HashMap<String, usize>,
}

impl Catalog {
    pub fn new(all: Vec<Pkg>) -> Self {
        let mut by_id: HashMap<String, usize> = all.iter().enumerate().map(|(i, p)| (p.id.clone(), i)).collect();
        for (i, p) in all.iter().enumerate() {
            for o in &p.offers {
                by_id.entry(key(o.source, &o.id)).or_insert(i);
            }
        }
        // The shelves name programs as Flathub does.
        let arch = crate::picks::ALIKE.iter().map(|(id, n)| (id, key(Source::Pacman, n)));
        let nix = crate::picks::ALIKE_NIX.iter().map(|(id, n)| (id, key(Source::Nix, n)));
        for (id, name) in arch.chain(nix) {
            if !by_id.contains_key(*id)
                && let Some(&i) = by_id.get(&name)
            {
                by_id.insert(id.to_string(), i);
            }
        }
        Catalog { all: all.into_iter().map(Arc::new).collect(), by_id }
    }

    /// The shelves' programs that pacman lacks and the AUR has.
    pub fn with_aur(&self, l: &crate::aur::List) -> Catalog {
        let mut all: Vec<Pkg> = self.all.iter().map(|p| (**p).clone()).collect();
        for (id, name) in crate::picks::ALIKE {
            if let Some(&i) = self.by_id.get(*id)
                && all[i].offers.iter().all(|o| o.source == Source::Flatpak)
                && let Some(o) = l.offer(name)
            {
                all[i].offers.push(o);
            }
        }
        Catalog::new(all)
    }

    pub fn get(&self, id: &str) -> Option<&Arc<Pkg>> {
        self.by_id.get(id).map(|&i| &self.all[i])
    }
}

/// One element with what is in it.
#[derive(Default)]
struct Node {
    name: String,
    attrs: Vec<(String, String)>,
    text: String,
    kids: Vec<Node>,
}

impl Node {
    fn attr(&self, k: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.0 == k).map(|a| a.1.as_str())
    }
    fn lang(&self) -> Option<&str> {
        self.attr("xml:lang")
    }
    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> {
        self.kids.iter().filter(move |k| k.name == name)
    }
    fn one(&self, name: &str) -> Option<&Node> {
        self.kids.iter().find(|k| k.name == name)
    }
    /// The text in this language, else the untranslated one.
    fn local(&self, name: &str, lang: &str) -> String {
        let of = |l: Option<&str>| self.all(name).find(|k| k.lang() == l).map(|k| k.text.trim().to_owned());
        of(Some(lang)).filter(|s| !s.is_empty()).or_else(|| of(None)).unwrap_or_default()
    }
}

/// Reads a catalogue. `icons`: the folder with 128x128 and 64x64.
pub fn parse(xml: impl BufRead, remote: &str, icons: &Path, lang: &str) -> Vec<Pkg> {
    let mut r = quick_xml::Reader::from_reader(xml);
    let mut out = Vec::new();
    let mut buf = Vec::new();
    // Open elements, from <component> on.
    let mut open: Vec<Node> = Vec::new();
    let node = |e: &quick_xml::events::BytesStart| Node {
        name: String::from_utf8_lossy(e.name().as_ref()).into_owned(),
        attrs: e
            .attributes()
            .flatten()
            .map(|a| (String::from_utf8_lossy(a.key.as_ref()).into_owned(), a.unescape_value().unwrap_or_default().into_owned()))
            .collect(),
        ..Default::default()
    };
    loop {
        buf.clear();
        match r.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                if !open.is_empty() || e.name().as_ref() == b"component" {
                    open.push(node(&e));
                }
            }
            Ok(Event::Empty(e)) => {
                if let Some(up) = open.last_mut() {
                    up.kids.push(node(&e));
                }
            }
            Ok(Event::Text(s)) => {
                if let Some(up) = open.last_mut() {
                    up.text.push_str(&s.decode().unwrap_or_default());
                }
            }
            Ok(Event::CData(s)) => {
                if let Some(up) = open.last_mut() {
                    up.text.push_str(&String::from_utf8_lossy(&s));
                }
            }
            // &amp; and the like come by themselves.
            Ok(Event::GeneralRef(g)) => {
                if let Some(up) = open.last_mut() {
                    let name = String::from_utf8_lossy(&g).into_owned();
                    match g.resolve_char_ref() {
                        Ok(Some(c)) => up.text.push(c),
                        _ => up.text.push_str(quick_xml::escape::resolve_predefined_entity(&name).unwrap_or_default()),
                    }
                }
            }
            Ok(Event::End(_)) => {
                let Some(done) = open.pop() else { continue };
                match open.last_mut() {
                    // Within a sentence: its text goes on.
                    Some(up) if matches!(done.name.as_str(), "em" | "code") => up.text.push_str(&done.text),
                    Some(up) => up.kids.push(done),
                    None => out.extend(program(&done, remote, icons, lang)),
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

/// A component that is a program people start.
fn program(c: &Node, remote: &str, icons: &Path, lang: &str) -> Option<Pkg> {
    if !matches!(c.attr("type"), Some("desktop-application" | "desktop" | "console-application")) {
        return None;
    }
    // The component's own id may end with .desktop: the ref is what counts.
    // Arch's names a package instead.
    let flat = c.all("bundle").find_map(|b| b.text.trim().strip_prefix("app/")?.split('/').next().map(str::to_owned));
    let (source, at) = match flat {
        Some(f) => (Source::Flatpak, f),
        None => (Source::Pacman, c.one("pkgname").map(|p| p.text.trim().to_owned()).filter(|p| !p.is_empty())?),
    };
    let id = if source == Source::Flatpak { at.clone() } else { c.local("id", lang).trim_end_matches(".desktop").to_owned() };
    let name = c.local("name", lang);
    if name.is_empty() {
        return None;
    }
    let cached = |size: &str| {
        let icon = c.all("icon").find(|i| i.attr("type") == Some("cached") && i.attr("width") == Some(size))?;
        let f = icons.join(format!("{size}x{size}")).join(icon.text.trim());
        // Only a file of that very folder.
        (!icon.text.contains('/') && f.is_file()).then_some(Art::File(f))
    };
    let remote_icon = || {
        let i = c.all("icon").filter(|i| i.attr("type") == Some("remote")).max_by_key(|i| i.attr("width").and_then(|w| w.parse::<u32>().ok()))?;
        web(&i.text).map(Art::Url)
    };
    let shots = c.one("screenshots").map_or(Vec::new(), |s| s.all("screenshot").filter_map(|s| shot(s, lang)).collect());
    let list = |name: &str, item: &str| -> Vec<String> {
        c.all(name).flat_map(|k| k.all(item)).map(|k| k.text.trim().to_owned()).filter(|s| !s.is_empty()).collect()
    };
    let cats = list("categories", "category");
    let summary = c.local("summary", lang);
    let plain = |tag: &str| c.all(tag).find(|k| k.lang().is_none()).map(|k| k.text.trim()).unwrap_or_default().to_owned();
    let words = [plain("name"), plain("summary"), summary.clone(), list("keywords", "keyword").join(" "), id.clone()].join(" ").to_lowercase();
    Some(Pkg {
        offers: vec![Offer {
            source,
            id: at,
            from: remote.to_owned(),
            version: c.one("releases").and_then(|r| r.one("release")).and_then(|r| r.attr("version")).unwrap_or_default().to_owned(),
            sizes: None,
        }],
        program: true,
        about: about(c, lang),
        developer: c.one("developer").map(|d| d.local("name", lang)).filter(|d| !d.is_empty()).unwrap_or_else(|| c.local("developer_name", lang)),
        license: plain("project_license"),
        home: c.all("url").find(|u| u.attr("type") == Some("homepage")).and_then(|u| web(&u.text)).unwrap_or_default(),
        icon: cached("128").or_else(|| cached("64")).or_else(remote_icon),
        name,
        summary,
        shots,
        cats,
        words,
        id,
    })
}

fn web(s: &str) -> Option<String> {
    let s = s.trim();
    (s.starts_with("https://") || s.starts_with("http://")).then(|| s.to_owned())
}

/// A small picture for the strip, a big one for the whole screen.
fn shot(s: &Node, lang: &str) -> Option<Shot> {
    let own = s.all("image").any(|i| i.lang() == Some(lang));
    let of: Vec<(u32, String)> = s
        .all("image")
        .filter(|i| i.lang() == own.then_some(lang))
        .filter_map(|i| Some((i.attr("width").and_then(|w| w.parse().ok()).unwrap_or(0), web(&i.text)?)))
        .collect();
    let near = |w: u32| of.iter().min_by_key(|i| i.0.abs_diff(w)).map(|i| i.1.clone());
    Some(Shot { small: near(624)?, full: near(1504)? })
}

/// The description's paragraphs: in the language, if it was translated.
fn about(c: &Node, lang: &str) -> Vec<String> {
    let whole = |l: Option<&str>| c.all("description").find(|d| d.lang() == l);
    let Some(d) = whole(Some(lang)).or_else(|| whole(None)) else { return Vec::new() };
    let mut all: Vec<(Option<&str>, String)> = Vec::new();
    for k in &d.kids {
        match k.name.as_str() {
            "p" => all.push((k.lang(), squeeze(k))),
            "ul" | "ol" => {
                for li in k.all("li") {
                    all.push((li.lang().or(k.lang()), format!("• {}", squeeze(li))));
                }
            }
            _ => {}
        }
    }
    let want = all.iter().any(|a| a.0 == Some(lang)).then_some(lang);
    all.into_iter().filter(|a| a.0 == want && a.1.chars().any(char::is_alphanumeric)).map(|a| a.1).collect()
}

/// Its spaces and line ends one space.
fn squeeze(n: &Node) -> String {
    // Some write Markdown there, which nobody draws.
    n.text.split_whitespace().collect::<Vec<_>>().join(" ").replace("**", "")
}

/// Flatpak's folders: the user's own first.
pub fn flatpak_dirs() -> Vec<PathBuf> {
    let own = std::env::var_os("FLATPAK_USER_DIR").map(PathBuf::from).or_else(|| Some(dirs::data_dir()?.join("flatpak")));
    let all = std::env::var_os("FLATPAK_SYSTEM_DIR").map_or_else(|| PathBuf::from("/var/lib/flatpak"), PathBuf::from);
    own.into_iter().chain([all]).collect()
}

/// The user's own Flathub catalogue was looked at longer ago than this.
pub fn stale(than: std::time::Duration) -> bool {
    let at = |d: &PathBuf| d.join("appstream/flathub").join(std::env::consts::ARCH).join(".timestamp");
    flatpak_dirs().first().and_then(|d| std::fs::metadata(at(d)).ok()?.modified().ok()?.elapsed().ok()).is_some_and(|t| t > than)
}

/// The icon an installed program brought with it.
pub fn own_icon(id: &str) -> Option<Art> {
    let sizes = ["256x256", "128x128", "scalable", "512x512", "64x64", "48x48"];
    flatpak_dirs()
        .iter()
        .flat_map(|d| sizes.map(|s| d.join("exports/share/icons/hicolor").join(s).join("apps")))
        .flat_map(|d| ["png", "svg"].map(|e| d.join(format!("{id}.{e}"))))
        .find(|f| f.is_file())
        .map(Art::File)
}

/// Every remote's catalogue in these folders. Of one program in a few of
/// them, the newer catalogue's; Flathub before the rest.
pub fn load(dirs: &[PathBuf], lang: &str) -> Vec<Pkg> {
    let mut found: Vec<(String, PathBuf, std::time::SystemTime)> = Vec::new();
    for d in dirs {
        for r in std::fs::read_dir(d.join("appstream")).into_iter().flatten().flatten() {
            let at = r.path().join(std::env::consts::ARCH).join("active");
            let file = ["appstream.xml.gz", "appstream.xml"].iter().map(|f| at.join(f)).find(|f| f.is_file());
            // The file itself is dated 1970: the folder tells when it came.
            if let Some(f) = file
                && let Ok(when) = std::fs::metadata(at.join(".")).and_then(|m| m.modified())
            {
                found.push((r.file_name().to_string_lossy().into_owned(), f, when));
            }
        }
    }
    found.sort_by_key(|(name, _, when)| (name != "flathub", std::cmp::Reverse(*when)));
    let mut all: Vec<Pkg> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut read = std::collections::HashSet::new();
    for (remote, f, _) in found {
        if !read.insert(remote.clone()) {
            continue;
        }
        let Ok(file) = std::fs::File::open(&f) else { continue };
        let xml: Box<dyn Read> = if f.extension().is_some_and(|e| e == "gz") { Box::new(flate2::read::GzDecoder::new(file)) } else { Box::new(file) };
        let icons = f.with_file_name("icons");
        for p in parse(BufReader::with_capacity(1 << 18, xml), &remote, &icons, lang) {
            if seen.insert(p.id.clone()) {
                all.push(p);
            }
        }
    }
    all
}

/// What Arch's package archlinux-appstream-data tells of its programs.
pub fn arch(lang: &str) -> Vec<Pkg> {
    let top = Path::new("/usr/share/swcatalog");
    let mut files: Vec<PathBuf> = std::fs::read_dir(top.join("xml")).into_iter().flatten().flatten().map(|f| f.path()).collect();
    files.sort();
    let mut out = Vec::new();
    for f in files {
        let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let Some(repo) = name.strip_suffix(".xml.gz") else { continue };
        let Ok(file) = std::fs::File::open(&f) else { continue };
        let icons = top.join("icons").join(format!("archlinux-arch-{repo}"));
        out.extend(parse(BufReader::with_capacity(1 << 18, flate2::read::GzDecoder::new(file)), repo, &icons, lang));
    }
    out
}

/// Flathub's descriptions where there is no Flatpak: names, texts and
/// pictures for what other stores have. `fetch`: anew after a week.
pub fn flathub_words(lang: &str, fetch: bool) -> Vec<Pkg> {
    let Some(f) = crate::images::cache_root().map(|d| d.join("flathub.xml.gz")) else { return Vec::new() };
    let age = std::fs::metadata(&f).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    let arch = std::env::consts::ARCH;
    if fetch
        && age.is_none_or(|t| t > std::time::Duration::from_secs(7 * 24 * 3600))
        && let Some(b) = crate::images::get(&format!("https://dl.flathub.org/repo/appstream/{arch}/appstream.xml.gz"), 64 * 1024 * 1024)
    {
        let _ = std::fs::create_dir_all(f.parent().unwrap_or(&f));
        let part = f.with_extension("part");
        if std::fs::write(&part, b).is_ok() {
            let _ = std::fs::rename(&part, &f);
        }
    }
    let Ok(file) = std::fs::File::open(&f) else { return Vec::new() };
    let mut all = parse(BufReader::with_capacity(1 << 18, flate2::read::GzDecoder::new(file)), "flathub", Path::new("/nonexistent"), lang);
    for p in &mut all {
        p.icon = Some(Art::Url(format!("https://dl.flathub.org/repo/appstream/{arch}/icons/128x128/{}.png", p.id)));
    }
    all
}

/// Without what cannot be installed here: Flatpak's offers, and the cards
/// that have no other.
pub fn only_words(c: Catalog) -> Catalog {
    let all = c.all.into_iter().filter(|p| p.offers.iter().any(|o| o.source != Source::Flatpak)).map(|p| {
        let mut p = Arc::unwrap_or_clone(p);
        p.offers.retain(|o| o.source != Source::Flatpak);
        p
    });
    Catalog::new(all.collect())
}

/// Only letters and digits, small: "OBS Studio" and "obs-studio" are alike.
fn plain(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// A package's name without what only tells of the build.
fn stem(name: &str) -> String {
    let mut n = name;
    while let Some(s) = ["-desktop", "-bin", "-git", "-fresh", "-gtk", "-qt", "-client", "-studio-bin"].iter().find_map(|e| n.strip_suffix(e)) {
        n = s;
    }
    plain(n)
}

/// The place of a site; on a forge with the project's path.
fn site(url: &str) -> String {
    let u = url.trim().trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("www.").to_lowercase();
    let (host, path) = u.split_once('/').unwrap_or((&u, ""));
    let shared = ["git", "code", "sourceforge.net", "apps.", "gnome.org", "kde.org", "elementary.io", "launchpad", "pypi", "freedesktop"].iter().any(|k| host.contains(k));
    if shared && !path.is_empty() { format!("{host}/{}", path.trim_end_matches('/').trim_end_matches(".git")) } else { host.to_owned() }
}

/// One card for each program: Flathub's (or another remote's) and pacman's
/// of the same are put together. `parts`: Arch's descriptions.
pub fn merge(flat: Vec<Pkg>, parts: Vec<Pkg>, infos: Vec<Info>) -> Catalog {
    if infos.is_empty() {
        return Catalog::new(flat);
    }
    let offers = infos
        .into_iter()
        .map(|i| {
            let o = Offer { source: Source::Pacman, id: i.name.clone(), from: i.repo.clone(), version: i.version.clone(), sizes: Some((i.download.clone(), i.size.clone())) };
            (i, o)
        })
        .collect();
    join(flat, parts, offers, crate::picks::ALIKE)
}

/// The same with Nix's: they have no descriptions but Flathub's.
pub fn merge_nix(flat: Vec<Pkg>, l: &crate::nix::List) -> Catalog {
    let offers = l
        .all
        .iter()
        .map(|e| {
            let i = Info { name: crate::nix::last(&e.attr).into(), version: e.version.clone(), about: e.about.clone(), url: e.home.clone(), license: e.license.clone(), ..Default::default() };
            (i, l.offer(e))
        })
        .collect();
    join(flat, Vec::new(), offers, crate::picks::ALIKE_NIX)
}

/// How a card is called that Flathub has no name for.
pub fn key(s: Source, id: &str) -> String {
    match s {
        Source::Flatpak => id.to_owned(),
        Source::Nix => format!("nix/{id}"),
        Source::Pacman | Source::Aur => format!("pacman/{id}"),
    }
}

fn join(mut flat: Vec<Pkg>, parts: Vec<Pkg>, mut infos: Vec<(Info, Offer)>, alike: &[(&str, &str)]) -> Catalog {
    let mut by_id: HashMap<String, usize> = HashMap::new();
    let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, p) in flat.iter().enumerate() {
        by_id.entry(p.id.to_lowercase()).or_insert(i);
        by_name.entry(plain(&p.name)).or_default().push(i);
    }
    let sure: HashMap<&str, &str> = alike.iter().map(|(id, name)| (*name, *id)).collect();
    let mut descr: HashMap<String, Vec<Pkg>> = HashMap::new();
    for p in parts {
        descr.entry(p.offers[0].id.clone()).or_default().push(p);
    }
    // The plain ones first: "lutris-git" must not take the place of "lutris".
    infos.sort_by_key(|(i, o)| if sure.contains_key(o.id.as_str()) { 0 } else { 1 + (stem(&i.name) != plain(&i.name)) as u8 });
    let mut own = Vec::new();
    for (i, offer) in infos {
        let mut mine = descr.remove(&i.name).unwrap_or_default();
        let many = mine.len() > 1;
        // Of a package with a few programs the one it is named after.
        let near = |p: &Pkg| {
            let (n, s) = (plain(&p.name), stem(&i.name));
            (n == s) as u8 * 4 + p.id.to_lowercase().ends_with(&i.name) as u8 * 2 + by_id.contains_key(&p.id.to_lowercase()) as u8
        };
        mine.sort_by_key(|p| std::cmp::Reverse(near(p)));
        let part = mine.into_iter().next();
        let clear = part.as_ref().is_some_and(|p| !many || near(p) > 0);
        let home = part.as_ref().map(|p| p.home.clone()).filter(|h| !h.is_empty()).unwrap_or(i.url.clone());
        let same = sure
            .get(offer.id.as_str())
            .and_then(|id| by_id.get(&id.to_lowercase()).copied())
            .or_else(|| part.as_ref().filter(|_| clear).and_then(|p| by_id.get(&p.id.to_lowercase()).copied()))
            .or_else(|| {
                let s = stem(&i.name);
                let names = [part.as_ref().filter(|_| clear).map(|p| plain(&p.name)), Some(s.clone())];
                names.into_iter().flatten().flat_map(|n| by_name.get(&n).into_iter().flatten().map(move |f| (n.clone(), *f))).find_map(|(n, f)| {
                    let there = [&home, &i.url].iter().any(|h| !h.is_empty() && site(h) == site(&flat[f].home));
                    // Not by a common word alone: there are ten Calendars.
                    let named = part.is_some() && s == n && n.len() > 3 && flat[f].id.to_lowercase().contains(&n) && !COMMON.contains(&n.as_str());
                    (there || named).then_some(f)
                })
            })
            .filter(|f| flat[*f].offer(offer.source).is_none());
        if let Some(f) = same {
            let p = &mut flat[f];
            p.words += &format!(" {}", i.name);
            p.offers.insert(0, offer);
            continue;
        }
        own.push(match part.filter(|_| clear) {
            Some(p) => Pkg { id: key(offer.source, &offer.id), offers: vec![offer], words: format!("{} {}", p.words, i.name), home, ..p },
            None => bare(&i, offer),
        });
    }
    flat.append(&mut own);
    Catalog::new(flat)
}

/// Names that many programs have.
const COMMON: &[&str] = &["calculator", "calendar", "camera", "music", "videos", "video", "photos", "tasks", "notes", "files", "terminal", "screenshot", "editor", "texteditor", "weather", "clock", "clocks", "maps", "contacts", "mines", "chess", "resources", "agenda", "mail"];

/// A package nobody has described as a program.
pub fn bare(i: &Info, offer: Offer) -> Pkg {
    Pkg {
        id: key(offer.source, &offer.id),
        program: false,
        name: i.name.clone(),
        summary: i.about.clone(),
        about: vec![],
        developer: String::new(),
        license: i.license.clone(),
        offers: vec![offer],
        home: web(&i.url).unwrap_or_default(),
        icon: None,
        shots: vec![],
        cats: vec![],
        words: format!("{} {}", i.name, i.about).to_lowercase(),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const XML: &str = r#"<?xml version="1.0"?><components version="0.8">
<component type="desktop-application"><id>org.videolan.VLC</id><name>VLC</name><name xml:lang="ru">Плеер VLC</name>
 <summary>Media &amp; player</summary><description><p>Plays <em>all</em>
   files.</p><p xml:lang="ru">Играет всё.</p><ul><li>One</li><li xml:lang="ru">Один</li></ul></description>
 <developer id="x"><name>VideoLAN</name></developer><project_license>GPL-2.0+</project_license>
 <icon type="cached" width="64" height="64">../../etc/passwd</icon><icon type="remote" width="128" height="128">https://x.org/i.png</icon>
 <url type="homepage">https://www.videolan.org/</url><url type="bugtracker">https://b/</url>
 <categories><category>AudioVideo</category><category>Player</category></categories><keywords><keyword>Movie</keyword></keywords>
 <screenshots><screenshot type="default"><image type="source" width="1600">https://x.org/big.png</image><image type="thumbnail" width="624">https://x.org/small.png</image></screenshot></screenshots>
 <releases><release version="3.0.21" timestamp="1"/><release version="3.0.20"/></releases>
 <bundle type="flatpak">app/org.videolan.VLC/x86_64/stable</bundle></component>
<component type="desktop-application"><id>org.kde.okular.desktop</id><name>Okular</name><summary>Documents</summary>
 <description><p>Reader</p></description><bundle type="flatpak">app/org.kde.okular/x86_64/stable</bundle></component>
<component type="runtime"><id>org.x.Platform</id><name>X</name><bundle type="flatpak">runtime/org.x.Platform/x86_64/1</bundle></component>
<component type="addon"><id>a</id><name>A</name><bundle type="flatpak">runtime/a/x86_64/1</bundle></component>
</components>"#;

    fn read(lang: &str) -> Vec<Pkg> {
        parse(XML.as_bytes(), "flathub", Path::new("/nowhere"), lang)
    }

    #[test]
    fn programs_only_by_their_ref() {
        let v = read("en");
        assert_eq!(v.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["org.videolan.VLC", "org.kde.okular"]);
        let p = &v[0];
        assert_eq!((p.name.as_str(), p.summary.as_str()), ("VLC", "Media & player"));
        assert_eq!(p.about, ["Plays all files.", "• One"]);
        assert_eq!((p.developer.as_str(), p.offers[0].version.as_str(), p.license.as_str()), ("VideoLAN", "3.0.21", "GPL-2.0+"));
        assert_eq!(p.home, "https://www.videolan.org/");
        // An icon's path never leads out of its folder.
        assert_eq!(p.icon, Some(Art::Url("https://x.org/i.png".into())));
        assert_eq!((p.shots[0].small.as_str(), p.shots[0].full.as_str()), ("https://x.org/small.png", "https://x.org/big.png"));
        assert!(p.words.contains("movie"));
    }

    #[test]
    fn translated_where_it_is() {
        let v = read("ru");
        assert_eq!(v[0].name, "Плеер VLC");
        assert_eq!(v[0].about, ["Играет всё.", "• Один"]);
        // Found by the name it has everywhere, too.
        assert!(v[0].words.contains("vlc"));
        assert_eq!(v[1].about, ["Reader"]);
    }

    #[test]
    fn one_card_for_one_program() {
        let info = |n: &str, url: &str| Info { name: n.into(), repo: "extra".into(), version: "1-1".into(), url: url.into(), ..Default::default() };
        let card = |source, at: &str, id: &str, name: &str, home: &str| {
            let o = Offer { source, id: at.into(), from: String::new(), version: String::new(), sizes: None };
            Pkg { id: id.into(), name: name.into(), program: true, home: home.into(), ..bare(&info("x", ""), o) }
        };
        let flat = |id: &str, name: &str, home: &str| card(Source::Flatpak, id, id, name, home);
        let part = |pkg: &str, id: &str, name: &str| card(Source::Pacman, pkg, id, name, "");
        let c = merge(
            vec![
                flat("org.videolan.VLC", "VLC", "https://videolan.org"),
                flat("org.gnome.Calendar", "Calendar", "https://apps.gnome.org/Calendar/"),
                flat("net.sf.Geany", "Geany", "https://geany.org"),
                flat("x.Nvtop", "nvtop", "https://github.com/a/nvtop"),
                flat("y.Dup", "Dup", "https://github.com/b/dup"),
            ],
            vec![part("geany", "geany", "Geany"), part("pantheon-calendar", "io.elementary.calendar", "Calendar"), part("puzzles", "puzzles-map", "Map"), part("puzzles", "puzzles-net", "Net")],
            vec![
                info("vlc-git", "https://www.videolan.org/vlc/"),
                info("geany-git", "https://geany.org"),
                info("vlc", "https://www.videolan.org/vlc/"),
                info("geany", ""),
                info("pantheon-calendar", "https://github.com/elementary/calendar"),
                info("puzzles", ""),
                info("nvtop", "https://github.com/a/nvtop.git"),
                info("dup", "https://github.com/other/dup"),
            ],
        );
        let offers = |id: &str| c.get(id).unwrap().offers.iter().map(|o| o.id.as_str()).collect::<Vec<_>>();
        assert_eq!(offers("org.videolan.VLC"), ["vlc", "org.videolan.VLC"]);
        assert_eq!(c.get("pacman/vlc").unwrap().id, "org.videolan.VLC");
        assert_eq!(offers("net.sf.Geany")[0], "geany");
        assert_eq!(c.get("pacman/vlc-git").unwrap().id, "pacman/vlc-git");
        assert_eq!((offers("net.sf.Geany").len(), offers("x.Nvtop").len()), (2, 2));
        // Alike only by a common name, or another project of that name.
        assert_eq!((offers("org.gnome.Calendar").len(), offers("y.Dup").len()), (1, 1));
        assert_eq!(c.get("pacman/pantheon-calendar").unwrap().name, "Calendar");
        // Forty games in a package are not one of them.
        assert_eq!(c.get("pacman/puzzles").unwrap().name, "puzzles");
        // The shelves without Flathub.
        let c = merge(vec![], vec![], vec![info("steam", "")]);
        assert_eq!(c.get("com.valvesoftware.Steam").unwrap().id, "pacman/steam");
    }

    /// This machine's real catalogue: `cargo test real -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_catalogue() {
        let t = std::time::Instant::now();
        let (flat, parts, infos) = (load(&flatpak_dirs(), "ru"), arch("ru"), crate::pacman::all());
        println!("read in {:?}: {} {} {}", t.elapsed(), flat.len(), parts.len(), infos.len());
        let only = merge(Vec::new(), arch("ru"), infos.clone());
        for s in crate::picks::SHELVES {
            println!("  without Flathub {}: {} chosen", s.en, s.chosen(&only).len());
        }
        let t = std::time::Instant::now();
        let c = merge(flat, parts, infos);
        println!("merged in {:?}", t.elapsed());
        let two: Vec<_> = c.all.iter().filter(|p| p.offers.len() > 1).collect();
        println!("{} in both; {} programs of pacman only", two.len(), c.all.iter().filter(|p| p.program && p.offers.len() == 1 && p.offers[0].source == Source::Pacman).count());
        let odd: Vec<_> = two.iter().filter(|p| plain(&p.name) != stem(&p.offers[0].id)).map(|p| format!("{}={}", p.id, p.offers[0].id)).collect();
        let git: Vec<_> = two.iter().filter(|p| ["-git", "-bin"].iter().any(|e| p.offers[0].id.ends_with(e))).map(|p| p.offers[0].id.as_str()).collect();
        println!("builds: {git:?}");
        println!("named otherwise {}: {}", odd.len(), odd.join(" "));
        println!("{} programs in {:?}", c.all.len(), t.elapsed());
        println!("without an icon: {}, a summary: {}", c.all.iter().filter(|p| p.icon.is_none()).count(), c.all.iter().filter(|p| p.summary.is_empty()).count());
        for s in crate::picks::SHELVES {
            let gone: Vec<_> = s.ids.iter().filter(|i| c.get(i).is_none()).collect();
            println!("{}: {} of {}, not there: {gone:?}; all in it: {}", s.en, s.ids.len() - gone.len(), s.ids.len(), s.members(&c).len());
        }
    }
}
