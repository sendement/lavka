//! What the program knows and what each button does; `ui` draws it.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};

use crate::catalog::{self, Art, Catalog, Offer, Pkg, Source};
use crate::i18n::{self, t};
use crate::images::Images;
use crate::input::{Action, Input, PadKind};
use crate::osk::Osk;
use crate::pacman::{self, New, Own, Plan};
use crate::work::{self, Op, Stage, Step};
use crate::{desktop, flatpak, picks, search};

/// An installed one, of whatever store.
#[derive(Clone, Debug, Default)]
pub struct Installed {
    pub name: String,
    pub about: String,
    pub version: String,
    pub size: String,
    /// Flatpak: for everyone on this computer.
    pub system: bool,
    /// The user asked for it (else it came with another).
    pub chosen: bool,
    /// Started from the menu.
    pub launcher: Option<PathBuf>,
    pub icon: Option<Art>,
}

type InstalledBy = HashMap<String, Installed>;

/// What the computer has for installing programs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stores {
    pub pacman: bool,
    pub flatpak: bool,
}

/// To be done to one program: its card, from which store, what.
#[derive(Clone, Debug, PartialEq)]
pub struct Want {
    pub id: String,
    pub source: Source,
    pub op: Op,
}

pub enum Msg {
    Stores(Stores),
    Catalog(Catalog),
    Installed(Source, InstalledBy),
    Updates(Option<Vec<String>>),
    News(Option<Vec<New>>),
    Sizes(String, Option<(String, String)>),
    /// The catalogue is being fetched, or how that ended.
    Fetch(Option<Result<(), String>>),
    /// What would go, for the question of this number.
    Plan(u64, Result<Plan, String>),
    Began(Vec<u64>),
    Step(Vec<u64>, Step),
    Ended(Vec<u64>, Result<(), String>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Waiting,
    Going(Step),
    Done,
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct Job {
    pub n: u64,
    pub id: String,
    pub source: Source,
    pub op: Op,
    pub state: State,
}

impl Job {
    pub fn active(&self) -> bool {
        matches!(self.state, State::Waiting | State::Going(_))
    }
}

/// The card of the system's own update.
pub const SYSTEM: &str = "system";

/// Of pacman's a few go in one: one password, one transaction.
struct Order {
    jobs: Vec<u64>,
    source: Source,
    op: Op,
    /// As the store calls them, from where, for everyone.
    what: Vec<(String, String, bool)>,
}

/// A scrolled place: where it is and where it goes.
#[derive(Clone, Debug, Default)]
pub struct Scroll {
    pub at: f32,
    pub to: f32,
    /// The chosen thing is to be brought into view (moved by buttons, not
    /// by the wheel).
    pub follow: bool,
}

#[derive(Clone, Debug)]
pub enum View {
    /// The shelves.
    Home { row: usize, cols: Vec<usize>, down: Scroll, side: Vec<Scroll> },
    /// Everything of a shelf.
    Shelf { n: usize, ids: Vec<String>, sel: usize, down: Scroll },
    /// `sel` None: the field.
    Search { sel: Option<usize>, down: Scroll },
    /// `sel` None: "Update all".
    Installed { sel: Option<usize>, down: Scroll },
    Basket { sel: usize, down: Scroll },
    /// row 0: buttons, 1: screenshots, 2: the text.
    Page { id: String, row: usize, btn: usize, shot: usize, down: Scroll, side: Scroll },
    Shot { id: String, n: usize },
}

impl View {
    pub fn page(id: &str) -> View {
        View::Page { id: id.into(), row: 0, btn: 0, shot: 0, down: Scroll::default(), side: Scroll::default() }
    }
}

pub const HOME: usize = 0;
pub const SEARCH: usize = 1;
#[cfg(test)]
pub const INSTALLED: usize = 2;
pub const BASKET: usize = 3;

/// A question before something is done.
pub struct Ask {
    pub n: u64,
    pub title: String,
    pub text: String,
    pub yes: &'static str,
    pub on_yes: bool,
    /// Still finding out what it leads to.
    pub wait: bool,
    /// It cannot be done: only to be read.
    pub no: bool,
    /// In red: what it may break.
    pub warn: String,
    then: Vec<Want>,
    /// It is about connecting Flathub.
    flathub: bool,
}

/// What a page's button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    Install,
    Update,
    Open,
    Remove,
    Basket,
    Stop,
    Site,
    /// The other store it can be taken from.
    Other,
}

/// Lines of the basket's screen.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Apply,
    Want(String),
    Job(u64),
    Clear,
}

pub struct App {
    pub ctx: egui::Context,
    pub tx: Sender<Msg>,
    rx: Receiver<Msg>,
    pad: Receiver<Input>,
    orders: Sender<Order>,
    pub images: Images,

    pub stores: Option<Stores>,
    pub cat: Option<Arc<Catalog>>,
    /// Fetching the catalogue; how it failed.
    pub fetching: bool,
    freshened: bool,
    pub fetch_error: Option<String>,
    pub shelves: Vec<Vec<String>>,
    pub installed: HashMap<Source, InstalledBy>,
    /// Installed ones that no catalogue has.
    extra: HashMap<String, Arc<Pkg>>,
    /// Flatpak's with something newer.
    pub updates: Vec<String>,
    /// The system's packages with something newer.
    pub news: Vec<New>,
    /// Packages too, not only programs.
    pub all: bool,
    /// The store chosen on a program's page.
    picked: HashMap<String, Source>,
    own: Vec<String>,
    /// Stores asked for updates that have not answered yet.
    pub checking: u8,
    pub sizes: HashMap<String, Option<(String, String)>>,
    sizes_asked: HashSet<String>,

    pub basket: Vec<Want>,
    pub jobs: Vec<Job>,
    /// Numbers for jobs and questions.
    next: u64,

    pub tab: usize,
    /// Each tab's own way in: its first screen, then what was opened.
    pub tabs: [Vec<View>; 4],
    pub query: String,
    pub hits: Vec<String>,
    pub osk: Option<Osk>,
    pub ask: Option<Ask>,
    pub kind: PadKind,
    /// The last thing used was a gamepad: its hints, its keyboard.
    pub by_pad: bool,
    pub note: Option<(String, Instant)>,
    /// How many columns a grid has now, for the buttons to walk by.
    pub columns: usize,
    /// A page's text goes on below the screen by so much.
    pub below: f32,
    pub fullscreen: bool,
}

impl App {
    pub fn new(ctx: egui::Context) -> App {
        let (tx, rx) = unbounded();
        let (pad_tx, pad) = unbounded();
        let c = ctx.clone();
        crate::input::spawn_gamepad(pad_tx, move || c.request_repaint());
        let (orders, todo) = unbounded::<Order>();
        let (jtx, c) = (tx.clone(), ctx.clone());
        std::thread::spawn(move || work(todo, jtx, c));
        let app = App {
            images: Images::new(ctx.clone()),
            tx,
            rx,
            pad,
            orders,
            ctx,
            stores: None,
            cat: None,
            fetching: false,
            freshened: false,
            fetch_error: None,
            shelves: Vec::new(),
            installed: HashMap::new(),
            extra: HashMap::new(),
            updates: Vec::new(),
            news: Vec::new(),
            all: false,
            picked: HashMap::new(),
            own: Vec::new(),
            checking: 0,
            sizes: HashMap::new(),
            sizes_asked: HashSet::new(),
            basket: Vec::new(),
            jobs: Vec::new(),
            next: 1,
            tab: HOME,
            tabs: [
                vec![View::Home { row: 0, cols: vec![0; picks::SHELVES.len()], down: Scroll::default(), side: vec![Scroll::default(); picks::SHELVES.len()] }],
                vec![View::Search { sel: None, down: Scroll::default() }],
                vec![View::Installed { sel: None, down: Scroll::default() }],
                vec![View::Basket { sel: 0, down: Scroll::default() }],
            ],
            query: String::new(),
            hits: Vec::new(),
            osk: None,
            ask: None,
            kind: PadKind::default(),
            by_pad: false,
            note: None,
            columns: 3,
            below: 0.0,
            fullscreen: false,
        };
        app.read_all();
        app
    }

    fn bg(&self, f: impl FnOnce(&dyn Fn(Msg)) + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            f(&|m| {
                let _ = tx.send(m);
                ctx.request_repaint();
            })
        });
    }

    fn read_all(&self) {
        self.bg(|say| {
            let stores = Stores { pacman: pacman::there(), flatpak: flatpak::there() };
            say(Msg::Stores(stores));
            say(Msg::Catalog(read_catalogue(stores)));
        });
        std::thread::spawn(crate::images::tidy);
    }

    fn read_installed(&self, s: Source) {
        self.bg(move |say| say(Msg::Installed(s, read_installed(s))));
    }

    pub fn check_updates(&mut self) {
        let Some(s) = self.stores.filter(|_| self.checking == 0) else { return };
        if s.flatpak {
            self.checking += 1;
            self.bg(|say| say(Msg::Updates(flatpak::updates())));
        }
        if s.pacman {
            self.checking += 1;
            self.bg(|say| say(Msg::News(pacman::updates())));
        }
    }

    pub fn fetch(&mut self) {
        let Some(stores) = self.stores.filter(|s| s.flatpak && !self.fetching) else { return };
        self.fetching = true;
        self.fetch_error = None;
        self.bg(move |say| {
            let r = flatpak::fetch_catalogue(&mut |_| {});
            if r.is_ok() {
                say(Msg::Catalog(read_catalogue(stores)));
            }
            say(Msg::Fetch(Some(r)));
        });
    }

    /// Once a run, behind the scenes: a catalogue older than a day.
    fn freshen(&mut self) {
        if self.freshened || self.cat.is_none() || !self.stores.is_some_and(|s| s.flatpak) {
            return;
        }
        self.freshened = true;
        let without = self.cat.as_ref().is_some_and(|c| !c.all.is_empty() && !c.all.iter().any(|p| p.offer(Source::Flatpak).is_some()));
        if without {
            return self.offer_flathub();
        }
        if !work::dry() && catalog::stale(Duration::from_secs(24 * 3600)) {
            self.fetch();
        }
    }

    /// Flatpak is there, but nothing to take by it. Asked once a month.
    fn offer_flathub(&mut self) {
        let Some(f) = crate::images::cache_root().map(|d| d.join("flathub-asked")) else { return };
        let asked = std::fs::metadata(&f).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        if asked.is_some_and(|t| t < Duration::from_secs(30 * 24 * 3600)) {
            return;
        }
        let _ = std::fs::create_dir_all(f.parent().unwrap_or(&f));
        let _ = std::fs::write(&f, "");
        let n = self.number();
        let text = t(
            "It has three thousand programs more. Lavka will connect it for you alone, without a password, and download its list.",
            "Там ещё около трёх тысяч программ. Lavka подключит его только для вас, без пароля, и скачает список.",
        );
        self.ask = Some(Ask { n, title: t("Connect Flathub?", "Подключить Flathub?").into(), text: text.into(), yes: t("Connect", "Подключить"), on_yes: true, wait: false, no: false, warn: String::new(), then: vec![], flathub: true });
    }

    // ------------------------------------------------------ what is known

    pub fn pkg(&self, id: &str) -> Option<Arc<Pkg>> {
        self.cat.as_ref().and_then(|c| c.get(id)).or_else(|| self.extra.get(id)).cloned()
    }

    pub fn name(&self, id: &str) -> String {
        if id == SYSTEM {
            return t("System update", "Обновление системы").into();
        }
        self.pkg(id).map_or_else(|| id.to_owned(), |p| p.name.clone())
    }

    pub fn wanted(&self, id: &str) -> Option<Op> {
        self.basket.iter().find(|b| b.id == id).map(|b| b.op)
    }

    /// Its work that waits or goes on.
    pub fn job(&self, id: &str) -> Option<&Job> {
        self.jobs.iter().rev().find(|j| j.id == id && j.active())
    }

    pub fn here(&self, id: &str, s: Source) -> Option<&Installed> {
        self.installed.get(&s)?.get(&self.pkg(id)?.offer(s)?.id)
    }

    pub fn is_here(&self, id: &str) -> bool {
        self.pkg(id).is_some_and(|p| p.offers.iter().any(|o| self.installed.get(&o.source).is_some_and(|i| i.contains_key(&o.id))))
    }

    /// The store its page is about: as chosen, else where it is installed
    /// from, else the first.
    pub fn offer(&self, id: &str) -> Option<Offer> {
        let p = self.pkg(id)?;
        let picked = self.picked.get(id).and_then(|s| p.offer(*s));
        let own = || p.offers.iter().find(|o| self.installed.get(&o.source).is_some_and(|i| i.contains_key(&o.id)));
        picked.or_else(own).or(p.offers.first()).cloned()
    }

    pub fn has_update(&self, id: &str) -> bool {
        self.pkg(id).is_some_and(|p| {
            p.offers.iter().any(|o| match o.source {
                Source::Flatpak => self.updates.contains(&o.id),
                Source::Pacman => self.news.iter().any(|n| n.name == o.id),
            })
        })
    }

    /// How many the button "update all" is about.
    pub fn newer(&self) -> usize {
        self.updates.len() + self.news.len()
    }

    /// The installed ones: with updates first, then by name.
    pub fn installed_ids(&self) -> &[String] {
        &self.own
    }

    fn list_own(&mut self) {
        let mut v: Vec<(bool, String, String)> = Vec::new();
        let mut seen = HashSet::new();
        for (s, all) in &self.installed {
            for (name, i) in all {
                let key = if *s == Source::Pacman { format!("pacman/{name}") } else { name.clone() };
                let Some(p) = self.pkg(&key) else { continue };
                let shown = *s == Source::Flatpak || (p.program || i.launcher.is_some()) && (i.chosen || self.all) || i.chosen && self.all;
                if shown && seen.insert(p.id.clone()) {
                    v.push((!self.has_update(&p.id), p.name.to_lowercase(), p.id.clone()));
                }
            }
        }
        v.sort();
        self.own = v.into_iter().map(|x| x.2).collect();
    }

    pub fn toggle_all(&mut self) {
        self.all = !self.all;
        self.list_own();
        self.find();
    }

    pub fn buttons(&self, id: &str) -> Vec<Do> {
        let mut v = Vec::new();
        let (Some(p), Some(o)) = (self.pkg(id), self.offer(id)) else { return v };
        if self.job(id).is_some() {
            v.push(Do::Stop);
        } else if let Some(i) = self.here(id, o.source) {
            if o.source == Source::Flatpak || i.launcher.is_some() {
                v.push(Do::Open);
            }
            // Pacman's go with the whole system only.
            if self.updates.contains(&o.id) && o.source == Source::Flatpak {
                v.push(Do::Update);
            }
            v.push(Do::Remove);
        } else {
            v.extend([Do::Install, Do::Basket]);
        }
        if p.offers.len() > 1 && self.job(id).is_none() {
            v.push(Do::Other);
        }
        if !p.home.is_empty() {
            v.push(Do::Site);
        }
        v
    }

    pub fn lines(&self) -> Vec<Line> {
        let mut v = Vec::new();
        if !self.basket.is_empty() {
            v.push(Line::Apply);
            v.extend(self.basket.iter().map(|b| Line::Want(b.id.clone())));
        }
        v.extend(self.jobs.iter().rev().map(|j| Line::Job(j.n)));
        if self.jobs.iter().any(|j| !j.active()) {
            v.push(Line::Clear);
        }
        v
    }

    pub fn view(&self) -> &View {
        self.tabs[self.tab].last().expect("a tab has its first screen")
    }

    pub fn view_mut(&mut self) -> &mut View {
        self.tabs[self.tab].last_mut().expect("a tab has its first screen")
    }

    pub fn say(&mut self, s: impl Into<String>) {
        self.note = Some((s.into(), Instant::now()));
    }

    // ------------------------------------------------------ what comes in

    pub fn pump(&mut self) {
        self.images.pump();
        while let Ok(m) = self.rx.try_recv() {
            self.hear(m);
        }
        while let Ok(i) = self.pad.try_recv() {
            match i {
                Input::Pad(k) => self.kind = k,
                Input::Press(a) => {
                    // Not while another window is in front.
                    if self.ctx.input(|i| i.focused) {
                        self.by_pad = true;
                        self.handle(a);
                    }
                }
                Input::Release(_) | Input::Lean(..) => {}
            }
        }
        if self.note.as_ref().is_some_and(|n| n.1.elapsed() > Duration::from_secs(4)) {
            self.note = None;
        }
    }

    pub fn hear(&mut self, m: Msg) {
        match m {
            Msg::Stores(s) => {
                self.stores = Some(s);
                if s.flatpak {
                    self.read_installed(Source::Flatpak);
                }
                if s.pacman {
                    self.read_installed(Source::Pacman);
                }
                self.check_updates();
            }
            Msg::Catalog(c) => {
                self.shelves = picks::SHELVES
                    .iter()
                    .map(|s| {
                        let mut v = s.chosen(&c);
                        if v.len() < 8 {
                            v = s.members(&c);
                        }
                        v.truncate(16);
                        v
                    })
                    .collect();
                self.cat = Some(Arc::new(c));
                self.freshen();
                // One more look; the place in it stays.
                let at = self.tabs[SEARCH][0].clone();
                self.find();
                if let View::Search { sel, down } = at {
                    let sel = sel.filter(|s| *s < self.hits.len());
                    self.tabs[SEARCH][0] = View::Search { sel, down };
                }
                self.extras();
                // Shelves may have become shorter.
                if let View::Home { cols, .. } = &mut self.tabs[HOME][0] {
                    for (c, s) in cols.iter_mut().zip(&self.shelves) {
                        *c = (*c).min(s.len());
                    }
                }
            }
            Msg::Installed(s, m) => {
                self.installed.insert(s, m);
                self.extras();
            }
            Msg::Updates(u) => {
                self.checking = self.checking.saturating_sub(1);
                if let Some(u) = u {
                    self.updates = u;
                    self.list_own();
                }
            }
            Msg::News(n) => {
                self.checking = self.checking.saturating_sub(1);
                if let Some(n) = n {
                    self.news = n;
                    self.list_own();
                }
            }
            Msg::Plan(n, r) => self.planned(n, r),
            Msg::Sizes(id, s) => {
                self.sizes.insert(id, s);
            }
            Msg::Fetch(r) => {
                self.fetching = false;
                if let Some(Err(e)) = &r {
                    self.say(format!("Flathub: {e}"));
                }
                self.fetch_error = r.and_then(Result::err);
            }
            Msg::Began(n) => n.iter().for_each(|n| self.set(*n, State::Going(Step::default()))),
            Msg::Step(n, s) => n.iter().for_each(|n| self.set(*n, State::Going(s.clone()))),
            Msg::Ended(all, r) => self.ended(all, r),
        }
    }

    fn ended(&mut self, all: Vec<u64>, r: Result<(), String>) {
        let jobs: Vec<Job> = self.jobs.iter().filter(|j| all.contains(&j.n)).cloned().collect();
        let Some(first) = jobs.first().cloned() else { return };
        let names = jobs.iter().map(|j| self.name(&j.id)).collect::<Vec<_>>().join(", ");
        for n in all {
            self.set(n, r.clone().map_or_else(State::Failed, |_| State::Done));
        }
        match r {
            Ok(()) => {
                self.updates.retain(|u| !jobs.iter().any(|j| j.source == Source::Flatpak && j.id == *u));
                if first.op == Op::System && !work::dry() {
                    self.news.clear();
                }
                self.say(match first.op {
                    Op::Install => format!("{}: {names}", t("Installed", "Установлено")),
                    Op::Update => format!("{}: {names}", t("Updated", "Обновлено")),
                    Op::Remove => format!("{}: {names}", t("Removed", "Удалено")),
                    Op::System if pacman::restart_wanted() => t("The system is updated. Restart the computer: the kernel is new", "Система обновлена. Перезагрузите компьютер: сменилось ядро").into(),
                    Op::System => t("The system is updated", "Система обновлена").into(),
                });
            }
            Err(e) => self.say(format!("{names}: {e}")),
        }
        if !work::dry() {
            self.read_installed(first.source);
            // The versions on offer are others now.
            if first.op == Op::System
                && let Some(s) = self.stores
            {
                self.bg(move |say| say(Msg::Catalog(read_catalogue(s))));
            }
        }
    }

    fn set(&mut self, n: u64, s: State) {
        if let Some(j) = self.jobs.iter_mut().find(|j| j.n == n) {
            j.state = s;
        }
    }

    /// Something to show for the installed that no catalogue knows.
    fn extras(&mut self) {
        self.extra.clear();
        for (s, all) in &self.installed {
            for (name, i) in all {
                let id = if *s == Source::Pacman { format!("pacman/{name}") } else { name.clone() };
                if self.cat.as_ref().is_some_and(|c| c.get(&id).is_some()) {
                    continue;
                }
                let from = if *s == Source::Pacman { t("AUR or by hand", "AUR или вручную") } else { "" };
                let p = Pkg {
                    offers: vec![Offer { source: *s, id: name.clone(), from: from.into(), version: i.version.clone(), sizes: None }],
                    program: i.launcher.is_some() || *s == Source::Flatpak,
                    name: if i.name.is_empty() { name.clone() } else { i.name.clone() },
                    summary: if i.about.is_empty() { t("Not from the store", "Не из магазина").into() } else { i.about.clone() },
                    about: vec![],
                    developer: String::new(),
                    license: String::new(),
                    home: String::new(),
                    icon: i.icon.clone(),
                    shots: vec![],
                    cats: vec![],
                    words: String::new(),
                    id: id.clone(),
                };
                self.extra.insert(id, Arc::new(p));
            }
        }
        self.list_own();
    }

    pub fn find(&mut self) {
        self.hits = self.cat.as_ref().map(|c| search::find(c, &self.query, self.all)).unwrap_or_default();
        if let Some(View::Search { sel, down }) = self.tabs[SEARCH].first_mut() {
            *sel = None;
            *down = Scroll::default();
        }
    }

    // -------------------------------------------------------- doing things

    fn number(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// Sends the wishes to work: each of Flatpak's by itself, pacman's
    /// together.
    pub fn go(&mut self, all: Vec<Want>) {
        let mut packs: Vec<Order> = Vec::new();
        for w in all {
            self.basket.retain(|b| b.id != w.id);
            if self.job(&w.id).is_some() {
                continue;
            }
            let what = if w.op == Op::System {
                None
            } else {
                let Some(o) = self.pkg(&w.id).and_then(|p| p.offer(w.source).cloned()) else { continue };
                let there = self.here(&w.id, w.source);
                // Already so: nothing to do.
                if (w.op == Op::Install) == there.is_some() {
                    continue;
                }
                let system = there.is_some_and(|i| i.system);
                Some((o.id, o.from, system))
            };
            let n = self.number();
            self.jobs.push(Job { n, id: w.id, source: w.source, op: w.op, state: State::Waiting });
            match packs.iter_mut().find(|p| p.source == Source::Pacman && w.source == Source::Pacman && p.op == w.op) {
                Some(p) => {
                    p.jobs.push(n);
                    p.what.extend(what);
                }
                None => packs.push(Order { jobs: vec![n], source: w.source, op: w.op, what: what.into_iter().collect() }),
            }
        }
        for p in packs {
            let _ = self.orders.send(p);
        }
    }

    fn want(&self, id: &str, op: Op) -> Option<Want> {
        Some(Want { id: id.into(), source: self.offer(id)?.source, op })
    }

    pub fn toggle_basket(&mut self, id: &str) {
        if let Some(i) = self.basket.iter().position(|b| b.id == id) {
            self.basket.remove(i);
            return;
        }
        let Some(o) = self.offer(id).filter(|_| self.job(id).is_none()) else { return };
        let op = match (self.here(id, o.source).is_some(), o.source == Source::Flatpak && self.updates.contains(&o.id)) {
            (false, _) => Op::Install,
            (true, true) => Op::Update,
            (true, false) => Op::Remove,
        };
        self.basket.extend(self.want(id, op));
    }

    fn apply(&mut self) {
        let all = self.basket.clone();
        if all.iter().any(|b| b.op == Op::Remove) { self.ask_removal(all) } else { self.go(all) }
    }

    /// Asks about what goes, and with pacman first finds out what goes along.
    fn ask_removal(&mut self, then: Vec<Want>) {
        let gone: Vec<Want> = then.iter().filter(|w| w.op == Op::Remove).cloned().collect();
        let n = self.number();
        let title = match (&gone[..], then.len()) {
            ([one], 1) => format!("{} {}?", t("Remove", "Удалить"), self.name(&one.id)),
            _ => t("Remove these too?", "Среди них есть удаление").into(),
        };
        let mut text = String::new();
        if then.len() > 1 {
            let names: Vec<String> = gone.iter().map(|w| self.name(&w.id)).collect();
            text = format!("{}: {}. ", t("Will be removed", "Будет удалено"), names.join(", "));
        }
        text += t("Settings and files of yours stay.", "Ваши настройки и файлы останутся.");
        let names: Vec<String> = gone.iter().filter(|w| w.source == Source::Pacman).filter_map(|w| Some(self.pkg(&w.id)?.offer(w.source)?.id.clone())).collect();
        let wait = !names.is_empty();
        if wait {
            self.bg(move |say| say(Msg::Plan(n, pacman::plan(&names))));
        }
        self.ask = Some(Ask { n, title, text, yes: t("Remove", "Удалить"), on_yes: false, wait, no: false, warn: String::new(), then, flathub: false });
    }

    fn planned(&mut self, n: u64, r: Result<Plan, String>) {
        let Some(q) = self.ask.as_mut().filter(|q| q.n == n) else { return };
        q.wait = false;
        match r {
            Err(e) => {
                q.no = true;
                q.on_yes = false;
                q.text = e;
            }
            Ok(p) => {
                if !p.along.is_empty() {
                    let more = if p.along.len() > 12 { format!(" {} {}", t("and more:", "и ещё"), p.along.len() - 12) } else { String::new() };
                    q.text += &format!("\n{}: {}{more}.", t("No longer needed, go along", "Вместе уйдёт ненужное другим"), p.along[..p.along.len().min(12)].join(", "));
                }
                q.text += &format!("\n{}: {}.", t("Frees", "Освободится"), human(p.bytes));
                if !p.serious.is_empty() {
                    q.warn = format!("{}: {}", t("The desktop, sound or network may stop working", "Может перестать работать рабочий стол, звук или сеть"), p.serious.join(", "));
                }
            }
        }
    }

    /// Everything with something newer: the system whole, Flatpak's.
    pub fn ask_updates(&mut self) {
        if self.newer() == 0 {
            return self.check_updates();
        }
        let mut then: Vec<Want> = self.updates.iter().filter_map(|u| Some(Want { id: self.pkg(u)?.id.clone(), source: Source::Flatpak, op: Op::Update })).collect();
        if self.news.is_empty() {
            return self.go(then);
        }
        then.insert(0, Want { id: SYSTEM.into(), source: Source::Pacman, op: Op::System });
        let mut text = format!("{}: {}.", t("Packages of the system", "Пакетов системы"), self.news.len());
        if !self.updates.is_empty() {
            text += &format!(" Flatpak: {}.", self.updates.len());
        }
        if self.news.iter().any(|n| n.name.starts_with("linux-cachyos") || matches!(n.name.as_str(), "linux" | "linux-lts" | "linux-zen")) {
            text += t("\nThe kernel is among them: restart after it.", "\nСреди них ядро: после обновления нужна перезагрузка.");
        }
        text += t("\nDo not switch the computer off while it goes on.", "\nНе выключайте компьютер, пока оно идёт.");
        let n = self.number();
        self.ask = Some(Ask { n, title: t("Update everything?", "Обновить всё?").into(), text, yes: t("Update", "Обновить"), on_yes: false, wait: false, no: false, warn: String::new(), then, flathub: false });
    }

    pub fn press(&mut self, id: &str, what: Do) {
        match what {
            Do::Install => self.go(self.want(id, Op::Install).into_iter().collect()),
            Do::Update => self.go(self.want(id, Op::Update).into_iter().collect()),
            Do::Open => {
                let Some(o) = self.offer(id) else { return };
                match self.here(id, o.source).and_then(|i| i.launcher.clone()) {
                    _ if work::dry() => {}
                    Some(f) => desktop::start(&f),
                    None => flatpak::start(&o.id),
                }
                self.say(format!("{} {}…", t("Starting", "Запускаю"), self.name(id)));
            }
            Do::Remove => self.ask_removal(self.want(id, Op::Remove).into_iter().collect()),
            Do::Other => {
                if let (Some(p), Some(o)) = (self.pkg(id), self.offer(id)) {
                    let at = p.offers.iter().position(|x| x.source == o.source).unwrap_or(0);
                    self.picked.insert(id.into(), p.offers[(at + 1) % p.offers.len()].source);
                    // What was marked was of the other store.
                    self.basket.retain(|b| b.id != id);
                    self.ask_sizes(id);
                    let at = self.buttons(id).iter().position(|b| *b == Do::Other).unwrap_or(0);
                    if let View::Page { btn, .. } = self.view_mut() {
                        *btn = at;
                    }
                }
                return;
            }
            Do::Basket => self.toggle_basket(id),
            Do::Stop => self.halt(id),
            Do::Site => {
                if let Some(p) = self.pkg(id).filter(|p| p.home.starts_with("http"))
                    && !work::dry()
                    && let Ok(mut c) = std::process::Command::new("xdg-open").arg(&p.home).spawn()
                {
                    std::thread::spawn(move || c.wait());
                }
            }
        }
        if let View::Page { btn, .. } = self.view_mut() {
            *btn = 0;
        }
    }

    /// The one at work is stopped; one that waits is only taken off.
    fn halt(&mut self, id: &str) {
        match self.job(id).cloned() {
            // Cut short here a system may be left in halves.
            Some(Job { source: Source::Pacman, state: State::Going(Step { stage: Stage::Apply, .. }), .. }) => {
                self.say(t("It is being put into the system: too late to stop", "Уже ставится в систему: прерывать нельзя"))
            }
            Some(Job { state: State::Going(_), .. }) => work::stop(),
            Some(j) => {
                SKIP.lock().unwrap().insert(j.n);
                self.set(j.n, State::Failed(t("Taken off", "Снято с очереди").into()));
            }
            None => {}
        }
    }

    pub fn open(&mut self, id: &str) {
        if self.pkg(id).is_none() {
            return;
        }
        self.osk = None;
        self.tabs[self.tab].push(View::page(id));
        self.ask_sizes(id);
    }

    fn ask_sizes(&mut self, id: &str) {
        let Some(o) = self.offer(id).filter(|o| o.source == Source::Flatpak && o.sizes.is_none()) else { return };
        if self.here(id, o.source).is_some() || work::dry() || !self.sizes_asked.insert(o.id.clone()) {
            return;
        }
        self.bg(move |say| say(Msg::Sizes(o.id.clone(), flatpak::sizes(&o.from, &o.id))));
    }

    pub fn to_tab(&mut self, n: usize) {
        self.osk = None;
        self.tab = n;
        if n == SEARCH && self.by_pad && self.query.is_empty() && self.tabs[SEARCH].len() == 1 {
            self.type_query();
        }
    }

    /// The field, and with a gamepad the keyboard on the screen.
    pub fn type_query(&mut self) {
        self.tab = SEARCH;
        self.tabs[SEARCH].truncate(1);
        if let View::Search { sel, .. } = self.view_mut() {
            *sel = None;
        }
        self.osk = self.by_pad.then(Osk::new);
    }

    fn typed(&mut self, before: &str) {
        if before != self.query {
            self.find();
        }
    }

    /// Letters of a real keyboard: they are always for the search.
    pub fn text(&mut self, s: &str) {
        if self.ask.is_some() || matches!(self.view(), View::Shot { .. }) {
            return;
        }
        let s: String = s.chars().filter(|c| !c.is_control()).collect();
        if s.is_empty() || (self.query.is_empty() && s.trim().is_empty()) || self.query.chars().count() > 100 {
            return;
        }
        self.by_pad = false;
        self.type_query();
        self.query.push_str(&s);
        self.find();
    }

    pub fn erase(&mut self) {
        if self.tab == SEARCH && self.tabs[SEARCH].len() == 1 && self.query.pop().is_some() {
            self.find();
        }
    }

    // ------------------------------------------------------------ buttons

    pub fn handle(&mut self, a: Action) {
        if let Some(q) = &mut self.ask {
            match a {
                Action::Left | Action::Right | Action::Up | Action::Down => q.on_yes = !q.on_yes && !q.no,
                Action::Accept => self.answer(None),
                Action::Back => self.ask = None,
                _ => {}
            }
            return;
        }
        if let Some(o) = &mut self.osk {
            let before = self.query.clone();
            if !o.input(a, &mut self.query) {
                self.osk = None;
                if a != Action::Back && !self.hits.is_empty() {
                    if let View::Search { sel, down } = self.view_mut() {
                        *sel = Some(0);
                        down.follow = true;
                    }
                    return;
                }
            }
            self.typed(&before);
            return;
        }
        match a {
            Action::PrevTab => return self.to_tab((self.tab + 3) % 4),
            Action::NextTab => return self.to_tab((self.tab + 1) % 4),
            Action::Actions => return self.type_query(),
            Action::Menu => return self.to_tab(BASKET),
            Action::View if matches!(self.view(), View::Search { .. } | View::Installed { .. }) => return self.toggle_all(),
            Action::Back => return self.back(),
            _ => {}
        }
        self.walk(a);
    }

    pub fn answer(&mut self, yes: Option<bool>) {
        // It is not known yet what is agreed to.
        if self.ask.as_ref().is_some_and(|q| q.wait && yes.unwrap_or(q.on_yes)) {
            return;
        }
        if let Some(q) = self.ask.take()
            && yes.unwrap_or(q.on_yes)
            && !q.no
        {
            if q.flathub {
                return self.fetch();
            }
            self.go(q.then);
        }
    }

    fn back(&mut self) {
        if self.tabs[self.tab].len() > 1 {
            self.tabs[self.tab].pop();
        } else if self.tab == SEARCH && !self.query.is_empty() {
            self.query.clear();
            self.find();
        } else {
            self.tab = HOME;
        }
    }

    /// What the chosen card is, on a screen with cards.
    pub fn chosen(&self) -> Option<String> {
        match self.view() {
            View::Home { row, cols, .. } => self.shelves.get(*row)?.get(*cols.get(*row)?).cloned(),
            View::Shelf { ids, sel, .. } => ids.get(*sel).cloned(),
            View::Search { sel, .. } => self.hits.get((*sel)?).cloned(),
            View::Installed { sel, .. } => self.installed_ids().get((*sel)?).cloned(),
            View::Basket { sel, .. } => match self.lines().get(*sel)? {
                Line::Want(id) => Some(id.clone()),
                Line::Job(n) => self.jobs.iter().find(|j| j.n == *n).map(|j| j.id.clone()),
                _ => None,
            },
            View::Page { id, .. } | View::Shot { id, .. } => Some(id.clone()),
        }
    }

    fn walk(&mut self, a: Action) {
        let chosen = self.chosen();
        let cols = self.columns.max(1);
        // Screens that need to know something else first.
        let lens: Vec<usize> = self.shelves.iter().map(Vec::len).collect();
        let (hits, own, lines) = (self.hits.len(), self.own.len(), self.lines());
        let below = self.below;
        let (buttons, shots) = match self.view() {
            View::Page { id, .. } | View::Shot { id, .. } => (self.buttons(id), self.pkg(id).map_or(0, |p| p.shots.len())),
            _ => (Vec::new(), 0),
        };
        match self.view_mut() {
            View::Home { row, cols, down, side } => {
                if lens.iter().all(|l| *l == 0) {
                    if a == Action::Accept {
                        self.fetch();
                    }
                    return;
                }
                match a {
                    Action::Up => *row = row.saturating_sub(1),
                    Action::Down => *row = (*row + 1).min(lens.len() - 1),
                    Action::LeftTrigger => *row = row.saturating_sub(3),
                    Action::RightTrigger => *row = (*row + 3).min(lens.len() - 1),
                    Action::Left => cols[*row] = cols[*row].saturating_sub(1),
                    // One past the last: "All".
                    Action::Right => cols[*row] = (cols[*row] + 1).min(lens[*row]),
                    Action::Accept if cols[*row] == lens[*row] => {
                        let n = *row;
                        return self.open_shelf(n);
                    }
                    _ => {}
                }
                down.follow = true;
                side[*row].follow = true;
            }
            View::Shelf { ids, sel, down, .. } => {
                *sel = grid(a, *sel, ids.len(), cols).unwrap_or(*sel);
                down.follow = true;
            }
            View::Search { sel, down } => {
                match (*sel, a) {
                    (None, Action::Accept) => return self.type_query(),
                    (None, Action::Down) if hits > 0 => *sel = Some(0),
                    (None, _) => {}
                    (Some(s), _) => *sel = grid(a, s, hits, cols),
                }
                down.follow = true;
            }
            View::Installed { sel, down } => {
                match (*sel, a) {
                    (None, Action::Accept) => return self.ask_updates(),
                    (None, Action::Down) if own > 0 => *sel = Some(0),
                    (None, _) => {}
                    (Some(s), _) => *sel = grid(a, s, own, cols),
                }
                down.follow = true;
            }
            View::Basket { sel, down } => {
                let last = lines.len().saturating_sub(1);
                match a {
                    Action::Up => *sel = sel.saturating_sub(1),
                    Action::Down => *sel = (*sel + 1).min(last),
                    _ => {}
                }
                *sel = (*sel).min(last);
                down.follow = true;
                let line = lines.get(*sel).cloned();
                match (line, a) {
                    (Some(Line::Apply), Action::Accept) => return self.apply(),
                    (Some(Line::Clear), Action::Accept) => return self.jobs.retain(Job::active),
                    (Some(Line::Job(_)), Action::Select) => {
                        if let Some(id) = chosen {
                            self.halt(&id);
                        }
                        return;
                    }
                    _ => {}
                }
            }
            View::Page { row, btn, shot, down, side, .. } => {
                match (*row, a) {
                    (0, Action::Left) => *btn = btn.saturating_sub(1),
                    (0, Action::Right) => *btn = (*btn + 1).min(buttons.len().saturating_sub(1)),
                    (1, Action::Left) => *shot = shot.saturating_sub(1),
                    (1, Action::Right) => *shot = (*shot + 1).min(shots.saturating_sub(1)),
                    (0, Action::Down) => *row = if shots > 0 { 1 } else { 2 },
                    (1, Action::Down) => *row = 2,
                    (1, Action::Up) => *row = 0,
                    // The text: read down, and up again to the buttons.
                    (2, Action::Down) if below > 0.0 => down.to += 120.0f32.min(below),
                    (2, Action::Up) if down.to > 0.0 => down.to = (down.to - 120.0).max(0.0),
                    (2, Action::Up) => *row = if shots > 0 { 1 } else { 0 },
                    _ => {}
                }
                down.follow = *row < 2;
                side.follow = *row == 1;
                let (row, btn, shot) = (*row, *btn, *shot);
                match (a, chosen) {
                    (Action::Accept, Some(id)) if row == 0 => {
                        if let Some(b) = buttons.get(btn) {
                            self.press(&id, *b);
                        }
                    }
                    (Action::Accept, Some(id)) if row == 1 => self.tabs[self.tab].push(View::Shot { id, n: shot }),
                    (Action::Select, Some(id)) => self.toggle_basket(&id),
                    _ => {}
                }
                return;
            }
            View::Shot { n, .. } => {
                match a {
                    Action::Left => *n = n.saturating_sub(1),
                    Action::Right => *n = (*n + 1).min(shots.saturating_sub(1)),
                    Action::Accept => return self.back(),
                    _ => {}
                }
                return;
            }
        }
        // On a card: open it, or put it into the basket.
        match (a, chosen) {
            (Action::Accept, Some(id)) => self.open(&id),
            (Action::Select, Some(id)) => self.toggle_basket(&id),
            _ => {}
        }
    }

    pub fn open_shelf(&mut self, n: usize) {
        let (Some(c), Some(s)) = (&self.cat, picks::SHELVES.get(n)) else { return };
        let ids = s.members(c);
        self.tabs[self.tab].push(View::Shelf { n, ids, sel: 0, down: Scroll::default() });
    }
}

/// A step in a grid; None: up and out of it.
fn grid(a: Action, at: usize, len: usize, cols: usize) -> Option<usize> {
    let last = len.checked_sub(1)?;
    let at = at.min(last);
    Some(match a {
        Action::Left if at % cols > 0 => at - 1,
        Action::Right if at % cols + 1 < cols => (at + 1).min(last),
        Action::Up if at < cols => return None,
        Action::Up => at - cols,
        // Under a short last row: its last one.
        Action::Down if at / cols < last / cols => (at + cols).min(last),
        Action::LeftTrigger => at.saturating_sub(cols * 4),
        Action::RightTrigger => (at + cols * 4).min(last),
        Action::Home => 0,
        Action::End => last,
        _ => at,
    })
}

#[cfg(test)]
impl App {
    pub fn idle(&self) -> bool {
        !self.fetching && !self.jobs.iter().any(Job::active)
    }
}

/// Orders taken off before their turn.
static SKIP: std::sync::Mutex<std::collections::BTreeSet<u64>> = std::sync::Mutex::new(std::collections::BTreeSet::new());

/// One at a time: they would wait for each other anyway.
fn work(todo: Receiver<Order>, tx: Sender<Msg>, ctx: egui::Context) {
    for mut o in todo {
        {
            let mut skip = SKIP.lock().unwrap();
            let left: Vec<bool> = o.jobs.iter().map(|n| !skip.remove(n)).collect();
            let mut keep = left.iter();
            o.jobs.retain(|_| *keep.next().unwrap_or(&true));
            let mut keep = left.iter();
            o.what.retain(|_| *keep.next().unwrap_or(&true));
        }
        if o.jobs.is_empty() {
            continue;
        }
        let say = |m| {
            let _ = tx.send(m);
            ctx.request_repaint();
        };
        say(Msg::Began(o.jobs.clone()));
        let mut tell = |s| say(Msg::Step(o.jobs.clone(), s));
        let r = match o.source {
            Source::Pacman => {
                let names: Vec<String> = o.what.iter().map(|w| w.0.clone()).collect();
                pacman::run(o.op, &names, &mut tell)
            }
            Source::Flatpak => o.what.iter().try_for_each(|(id, from, system)| flatpak::run(o.op, from, id, *system, &mut tell)),
        };
        say(Msg::Ended(o.jobs.clone(), r));
    }
}

fn lang() -> &'static str {
    if i18n::ru() { "ru" } else { "en" }
}

fn read_catalogue(s: Stores) -> Catalog {
    std::thread::scope(|x| {
        let flat = x.spawn(|| if s.flatpak { catalog::load(&catalog::flatpak_dirs(), lang()) } else { Vec::new() });
        let parts = x.spawn(|| if s.pacman { catalog::arch(lang()) } else { Vec::new() });
        let infos = if s.pacman { pacman::all() } else { Vec::new() };
        catalog::merge(flat.join().unwrap_or_default(), parts.join().unwrap_or_default(), infos)
    })
}

fn read_installed(s: Source) -> InstalledBy {
    match s {
        Source::Flatpak => flatpak::installed()
            .into_iter()
            .map(|(id, i)| {
                let icon = catalog::own_icon(&id);
                (id, Installed { name: i.name, version: i.version, size: i.size, system: i.system, chosen: true, icon, ..Default::default() })
            })
            .collect(),
        Source::Pacman => {
            let mut files: HashMap<String, Vec<desktop::Launcher>> = HashMap::new();
            for (who, f) in pacman::launchers() {
                files.entry(who).or_default().extend(desktop::read(&f, lang()).filter(|l| !l.hidden));
            }
            pacman::installed()
                .into_iter()
                .map(|(name, Own { info, chosen })| {
                    // Of a few the one called most like the package.
                    let l = files.remove(&name).and_then(|v| v.into_iter().min_by_key(|l| (!l.file.to_string_lossy().contains(&name), l.file.as_os_str().len())));
                    let i = Installed {
                        name: l.as_ref().map(|l| l.name.clone()).unwrap_or_default(),
                        about: l.as_ref().map(|l| l.about.clone()).filter(|a| !a.is_empty()).unwrap_or(info.about),
                        version: info.version,
                        size: info.size,
                        system: true,
                        chosen,
                        icon: l.as_ref().and_then(|l| desktop::icon(&l.icon)).map(Art::File),
                        launcher: l.map(|l| l.file),
                    };
                    (name, i)
                })
                .collect()
        }
    }
}

/// "120 МБ".
pub fn human(bytes: u64) -> String {
    let (kb, mb, gb) = if i18n::ru() { ("КБ", "МБ", "ГБ") } else { ("kB", "MB", "GB") };
    let b = bytes as f64;
    if b >= 1e9 {
        format!("{:.1} {gb}", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.0} {mb}", b / 1e6)
    } else {
        format!("{:.0} {kb}", b / 1e3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walking_a_grid() {
        use Action::*;
        // 0 1 2 / 3 4 5 / 6
        for (a, at, want) in [
            (Right, 2, Some(2)),
            (Left, 3, Some(3)),
            (Down, 5, Some(6)),
            (Down, 6, Some(6)),
            (Up, 1, None),
            (Up, 6, Some(3)),
            (Right, 6, Some(6)),
            (RightTrigger, 0, Some(6)),
            (Accept, 9, Some(6)),
        ] {
            assert_eq!(grid(a, at, 7, 3), want, "{a:?} from {at}");
        }
        assert_eq!(grid(Down, 0, 0, 3), None);
    }
}
