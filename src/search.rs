//! Finding by what was typed: every word must be somewhere, the name counts
//! most, and of alike ones the well-known go first.

use crate::catalog::{Catalog, Pkg};
use crate::picks;

const MOST: usize = 240;

/// `all`: packages too, not only programs; one called just so is there anyway.
pub fn find(c: &Catalog, typed: &str, all: bool) -> Vec<String> {
    let typed = typed.trim().to_lowercase();
    let words: Vec<&str> = typed.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(i32, String, &std::sync::Arc<Pkg>)> = c
        .all
        .iter()
        .filter(|p| p.program || all || p.name == typed)
        .filter_map(|p| {
            let name = p.name.to_lowercase();
            let mut sum = if picks::known(&p.id) { 25 } else if p.program { 0 } else { -30 };
            if name == typed {
                sum += 200;
            }
            for w in &words {
                sum += score(p, &name, w)?;
            }
            Some((sum, name, p))
        })
        .collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    hits.truncate(MOST);
    hits.into_iter().map(|h| h.2.id.clone()).collect()
}

/// How well one word fits; None: not at all.
fn score(p: &Pkg, name: &str, w: &str) -> Option<i32> {
    let begins = |text: &str| text.split(|c: char| !c.is_alphanumeric()).any(|x| x.starts_with(w));
    let long = w.chars().count();
    let named = if name.starts_with(w) {
        120
    } else if begins(name) {
        90
    } else if name.contains(w) {
        60
    } else {
        0
    };
    // "browser": the well-known browsers before what is only called so.
    let kind = if long > 2 && picks::words(p).any(begins) { 100 } else { 0 };
    let best = if named.max(kind) > 0 {
        named.max(kind)
    } else if begins(&p.words) {
        40
    } else if long > 2 && p.words.contains(w) {
        15
    } else if long > 3 && p.about.iter().any(|a| begins(&a.to_lowercase())) {
        5
    } else {
        return None;
    };
    Some(best)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{Offer, Source};

    fn pkg(id: &str, name: &str, summary: &str, cats: &[&str]) -> Pkg {
        Pkg {
            id: id.into(),
            offers: vec![Offer { source: Source::Flatpak, id: id.into(), from: "flathub".into(), version: String::new(), sizes: None }],
            program: !id.starts_with("pacman/"),
            name: name.into(),
            summary: summary.into(),
            about: vec!["Made with love for penguins".into()],
            developer: String::new(),
            license: String::new(),
            home: String::new(),
            icon: None,
            shots: vec![],
            cats: cats.iter().map(|c| c.to_string()).collect(),
            words: format!("{name} {summary} {id}").to_lowercase(),
        }
    }

    #[test]
    fn the_name_first_then_the_known() {
        let c = Catalog::new(vec![
            pkg("a.Tool", "Mirror", "Firefox theme maker", &[]),
            pkg("org.mozilla.firefox", "Firefox", "Web browser", &["WebBrowser"]),
            pkg("b.Other", "Browse", "Yet another one", &["WebBrowser"]),
            pkg("d.Logs", "Браузер журналов", "Logs", &[]),
            pkg("c.Fire", "Fire Fox Fan", "A game", &["Game"]),
        ]);
        assert_eq!(find(&c, "Firefox", false), ["org.mozilla.firefox", "a.Tool"]);
        assert_eq!(find(&c, "браузер", false), ["org.mozilla.firefox", "d.Logs", "b.Other"]);
        assert_eq!(find(&c, "fire game", false), ["c.Fire"]);
        assert_eq!(find(&c, "penguins", false).len(), 5);
        let c = Catalog::new(vec![pkg("pacman/btop", "btop", "Monitor", &[]), pkg("pacman/btop-x", "btop-x", "Theme", &[]), pkg("x.Btop", "Btop skins", "", &[])]);
        assert_eq!(find(&c, "btop", false), ["pacman/btop", "x.Btop"]);
        assert_eq!(find(&c, "btop", true).len(), 3);
        assert!(find(&c, "zzz", false).is_empty() && find(&c, "  ", false).is_empty());
    }
}
