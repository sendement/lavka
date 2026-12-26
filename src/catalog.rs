//! What can be installed: programs as their stores describe them. Flatpak
//! keeps every remote's catalogue (AppStream) and its icons on the disk, so
//! it opens without the network.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use quick_xml::events::Event;

/// Which store a program is from. Nix comes next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Flatpak,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::Flatpak => "Flatpak",
        }
    }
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
    /// As its store calls it: org.videolan.VLC.
    pub id: String,
    pub source: Source,
    /// Flatpak's remote.
    pub remote: String,
    pub name: String,
    pub summary: String,
    /// Paragraphs; a list's items begin with "• ".
    pub about: Vec<String>,
    pub developer: String,
    pub license: String,
    pub home: String,
    pub version: String,
    pub icon: Option<Art>,
    pub shots: Vec<Shot>,
    pub cats: Vec<String>,
    /// Lower case, for the search.
    pub words: String,
}

#[derive(Default)]
pub struct Catalog {
    pub all: Vec<Arc<Pkg>>,
    by_id: HashMap<String, usize>,
}

impl Catalog {
    pub fn new(all: Vec<Pkg>) -> Self {
        let by_id = all.iter().enumerate().map(|(i, p)| (p.id.clone(), i)).collect();
        Catalog { all: all.into_iter().map(Arc::new).collect(), by_id }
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
    let id = c.all("bundle").find_map(|b| b.text.trim().strip_prefix("app/")?.split('/').next().map(str::to_owned))?;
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
        source: Source::Flatpak,
        remote: remote.to_owned(),
        about: about(c, lang),
        developer: c.one("developer").map(|d| d.local("name", lang)).filter(|d| !d.is_empty()).unwrap_or_else(|| c.local("developer_name", lang)),
        license: plain("project_license"),
        home: c.all("url").find(|u| u.attr("type") == Some("homepage")).and_then(|u| web(&u.text)).unwrap_or_default(),
        version: c.one("releases").and_then(|r| r.one("release")).and_then(|r| r.attr("version")).unwrap_or_default().to_owned(),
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
pub fn load(dirs: &[PathBuf], lang: &str) -> Catalog {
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
    Catalog::new(all)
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
        assert_eq!((p.developer.as_str(), p.version.as_str(), p.license.as_str()), ("VideoLAN", "3.0.21", "GPL-2.0+"));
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

    /// This machine's real catalogue: `cargo test real -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_catalogue() {
        let t = std::time::Instant::now();
        let c = load(&flatpak_dirs(), "ru");
        println!("{} programs in {:?}", c.all.len(), t.elapsed());
        println!("without an icon: {}, a summary: {}", c.all.iter().filter(|p| p.icon.is_none()).count(), c.all.iter().filter(|p| p.summary.is_empty()).count());
        for s in crate::picks::SHELVES {
            let gone: Vec<_> = s.ids.iter().filter(|i| c.get(i).is_none()).collect();
            println!("{}: {} of {}, not there: {gone:?}; all in it: {}", s.en, s.ids.len() - gone.len(), s.ids.len(), s.members(&c).len());
        }
    }
}
