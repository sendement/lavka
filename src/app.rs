//! What the program knows and what each button does; `ui` draws it.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};

use crate::clean::{self, Junk};
use crate::boot;
use crate::catalog::{self, Art, Catalog, Offer, Pkg, Source};
use crate::config::{self, Config};
use crate::i18n::{self, t};
use crate::images::Images;
use crate::input::{Action, Input, PadKind};
use crate::osk::Osk;
use crate::shell_keys;
use crate::pacman::{self, New, Own, Plan};
use crate::work::{self, Op, Stage, Step};
use crate::{aur, desktop, flatpak, nix, picks, search};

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
    pub nix: bool,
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
    Aur(aur::List),
    Nix(nix::List),
    AurNews(Vec<New>),
    Review(u64, Result<aur::Review, String>),
    Sizes(String, Option<(String, String)>),
    /// The catalogue is being fetched, or how that ended.
    Fetch(Option<Result<(), String>>),
    /// What nobody needs.
    Junk(Vec<Junk>),
    /// What would go, for the question of this number.
    Plan(u64, Result<Plan, String>),
    Began(Vec<u64>),
    Step(Vec<u64>, Step),
    Ended(Vec<u64>, Result<(), String>),
    /// Something to be told besides.
    Hint(String),
    /// The desktop's keyboard came, or did not.
    Keys(bool),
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
/// "clean/pacman": the tidying of a store.
pub const CLEAN: &str = "clean/";
/// The boot images.
pub const BOOT: &str = "boot";

/// Of pacman's a few go in one: one password, one transaction.
struct Order {
    jobs: Vec<u64>,
    source: Source,
    op: Op,
    /// As the store calls them, from where, for everyone.
    what: Vec<(String, String, bool)>,
    review: Option<Arc<aur::Review>>,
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
    /// `sel` None: "Update all".
    Updates { sel: Option<usize>, down: Scroll },
    /// What nobody needs; `sel` None: "Remove the marked".
    Clean { sel: Option<usize>, down: Scroll },
    /// What goes on and is done.
    Work { sel: usize, down: Scroll },
    Settings { sel: usize, down: Scroll },
    /// The shelves: the chosen cell `at` of the shelf `row`, and which are
    /// unfolded.
    Home { row: usize, at: usize, open: Vec<bool>, down: Scroll },
    /// Everything of a shelf.
    Shelf { n: usize, ids: Vec<String>, sel: usize, down: Scroll },
    /// `sel` None: the field.
    Search { sel: Option<usize>, down: Scroll },
    /// `sel` None: the button over them.
    Installed { sel: Option<usize>, down: Scroll },
    Basket { sel: usize, down: Scroll },
    /// row 0: buttons, 1: screenshots, 2: the text.
    Page { id: String, row: usize, btn: usize, shot: usize, down: Scroll, side: Scroll },
    Shot { id: String, n: usize },
    /// Scripts of the AUR to be read before they are built.
    Review { yes: bool, down: Scroll },
}

impl View {
    pub fn page(id: &str) -> View {
        View::Page { id: id.into(), row: 0, btn: 0, shot: 0, down: Scroll::default(), side: Scroll::default() }
    }
}

pub const HOME: usize = 0;
pub const SEARCH: usize = 1;
pub const INSTALLED: usize = 2;
pub const BASKET: usize = 3;
pub const UPDATES: usize = 4;
pub const WORK: usize = 5;
pub const SETTINGS: usize = 6;
/// As they go in the panel. The search is not there: it is over all.
const MAIN: [usize; 6] = [HOME, UPDATES, INSTALLED, BASKET, WORK, SETTINGS];

/// A line of the panel at the left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Tab(usize),
    /// A shelf as a category.
    Shelf(usize),
}

/// A thing to set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Set {
    Accent,
    Panel,
    Scale,
    Lang,
    Aur,
    Refresh,
}

impl Set {
    pub fn title(self) -> &'static str {
        match self {
            Set::Accent => t("Colour", "Цвет"),
            Set::Panel => t("Side panel", "Боковая панель"),
            Set::Scale => t("Size of everything", "Размер интерфейса"),
            Set::Lang => t("Language", "Язык"),
            Set::Aur => t("Programs from the AUR", "Программы из AUR"),
            Set::Refresh => t("List of programs", "Каталог программ"),
        }
    }

    pub fn values(self) -> Vec<String> {
        let own = |v: &[&str]| v.iter().map(|s| s.to_string()).collect();
        match self {
            Set::Accent => vec![String::new(); crate::ui::draw::ACCENTS.len()],
            Set::Panel => own(&[t("By the window", "По окну"), t("With names", "С названиями"), t("Icons", "Значки")]),
            Set::Scale => config::SCALES.iter().map(|s| format!("{s}%")).collect(),
            Set::Lang => own(&[t("As the system", "Как в системе"), "English", "Русский"]),
            Set::Aur => own(&[t("Hide", "Скрыть"), t("Show", "Показывать")]),
            Set::Refresh => own(&[t("Refresh", "Обновить")]),
        }
    }
}

/// Something newer: a line of that screen.
pub struct Up {
    pub id: Option<String>,
    pub name: String,
    pub from: String,
    pub to: String,
    pub source: Source,
}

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
    /// It is about where a build keeps its temporary files.
    disk: Option<Disk>,
}

enum Disk {
    /// What has been read just now.
    First,
    /// What ran out of room.
    Again(Vec<Want>, Arc<aur::Review>),
}

/// A button over the installed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Head {
    Undo,
    Clean,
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
    /// Of a few stores: this one.
    From(Source),
    /// Started without installing.
    Try,
}

/// Lines of the basket's screen.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Apply,
    Want(String),
    Job(u64),
    Clear,
}

/// What is read before building.
pub struct Reading {
    n: u64,
    pub wants: Vec<Want>,
    /// None: still being fetched.
    pub got: Option<Result<Arc<aur::Review>, String>>,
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
    /// How many programs their categories have in all.
    pub whole: Vec<usize>,
    pub installed: HashMap<Source, InstalledBy>,
    /// Installed ones that no catalogue has.
    extra: HashMap<String, Arc<Pkg>>,
    /// Flatpak's with something newer.
    pub updates: Vec<String>,
    /// The system's packages with something newer.
    pub news: Vec<New>,
    pub nix: Option<Arc<nix::List>>,
    /// NixOS: what the step back would bring and take.
    pub before: Option<(Vec<String>, Vec<String>)>,
    pub aur: Option<Arc<aur::List>>,
    /// Those from the AUR with something newer.
    pub aur_news: Vec<New>,
    pub reading: Option<Reading>,
    /// What was last sent to be built, to be tried once more.
    built: Option<(Vec<Want>, Arc<aur::Review>)>,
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
    pub tabs: [Vec<View>; 7],
    /// Where the search was called from.
    came: usize,
    /// The panel is walked: which line.
    pub side: Option<usize>,
    pub side_scroll: f32,
    pub side_seen: Option<usize>,
    pub cfg: Config,
    pub query: String,
    pub hits: Vec<String>,
    pub osk: Option<Osk>,
    /// The desktop's keyboard is asked to type into the field.
    pub typing: bool,
    pub ask: Option<Ask>,
    pub kind: PadKind,
    /// The last thing used was a gamepad: its hints, its keyboard.
    pub by_pad: bool,
    /// What is being handled came from the gamepad itself.
    pressed_pad: bool,
    pub note: Option<(String, Instant)>,
    /// None: still looking.
    pub junk: Option<Vec<Junk>>,
    /// Which of the buttons over the installed.
    pub head: usize,
    /// When the last frame began (paced by hand: no vsync, see main.rs).
    pub last_frame: Option<Instant>,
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
            whole: Vec::new(),
            installed: HashMap::new(),
            extra: HashMap::new(),
            updates: Vec::new(),
            news: Vec::new(),
            nix: None,
            before: None,
            aur: None,
            aur_news: Vec::new(),
            reading: None,
            built: None,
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
                vec![View::Home { row: 0, at: 0, open: vec![false; picks::SHELVES.len()], down: Scroll::default() }],
                vec![View::Search { sel: None, down: Scroll::default() }],
                vec![View::Installed { sel: Some(0), down: Scroll::default() }],
                vec![View::Basket { sel: 0, down: Scroll::default() }],
                vec![View::Updates { sel: None, down: Scroll::default() }],
                vec![View::Work { sel: 0, down: Scroll::default() }],
                vec![View::Settings { sel: 0, down: Scroll::default() }],
            ],
            came: HOME,
            side: None,
            side_scroll: 0.0,
            side_seen: None,
            cfg: Config::load(),
            query: String::new(),
            hits: Vec::new(),
            osk: None,
            typing: false,
            ask: None,
            kind: PadKind::default(),
            by_pad: false,
            pressed_pad: false,
            note: None,
            columns: 3,
            junk: None,
            head: 0,
            last_frame: None,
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
            let stores = Stores { pacman: pacman::there(), nix: nix::there(), flatpak: flatpak::there() };
            say(Msg::Stores(stores));
            tell_catalogue(stores, false, say);
            if stores.nix {
                freshen_nix(stores, say);
            }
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
        if s.nix {
            self.checking += 1;
            self.bg(|say| say(Msg::News(Some(nix::newer().map(|(from, to)| New { name: "NixOS".into(), from, to }).into_iter().collect()))));
        }
    }

    pub fn fetch(&mut self) {
        let Some(stores) = self.stores.filter(|s| (s.flatpak || s.nix) && !self.fetching) else { return };
        self.fetching = true;
        self.fetch_error = None;
        self.bg(move |say| {
            if !stores.flatpak {
                return freshen_nix(stores, say);
            }
            let r = flatpak::fetch_catalogue(&mut |_| {});
            if r.is_ok() {
                tell_catalogue(stores, false, say);
            }
            say(Msg::Fetch(Some(r)));
        });
    }

    /// The AUR's list: the kept one at once, then a fresh one.
    fn read_aur(&self) {
        self.bg(|say| {
            for fresh in [false, true] {
                if let Some(l) = aur::list(fresh) {
                    say(Msg::Aur(l));
                }
            }
        });
    }

    /// Which of the installed that no repository has are newer in the AUR.
    fn check_aur(&self) {
        let (Some(l), Some(c), Some(own)) = (self.aur.clone(), &self.cat, self.installed.get(&Source::Pacman)) else { return };
        let mine: Vec<(String, String)> = own
            .iter()
            .filter(|(n, _)| c.get(&format!("pacman/{n}")).is_none_or(|p| p.offer(Source::Pacman).is_none()))
            .map(|(n, i)| (n.clone(), i.version.clone()))
            .collect();
        self.bg(move |say| say(Msg::AurNews(aur::updates(&mine, &l))));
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
    /// The computer may not start again: said until it is mended.
    pub fn offer_mend(&mut self) {
        let Some(space) = boot::broken() else { return };
        let mut text = String::new();
        if space {
            text += t("There was no room in /tmp while they were put together. ", "Пока он собирался, в /tmp кончилось место. ");
        }
        text += t("After a restart the computer may not start.", "После перезагрузки компьютер может не запуститься.");
        let can = boot::can_mend();
        text += if can {
            t("\nBuild them anew now? It takes about a minute and asks for the password.", "\nПересобрать сейчас? Это около минуты, понадобится пароль.")
        } else {
            t("\nBuild the initramfs anew with your system's own tool before you restart.", "\nДо перезагрузки пересоберите initramfs средствами вашей системы.")
        };
        let then = vec![Want { id: BOOT.into(), source: Source::Pacman, op: Op::Mend }];
        let n = self.number();
        self.ask = Some(Ask { n, title: t("The boot images came out broken", "Загрузочный образ собрался с ошибками").into(), text, yes: t("Build anew", "Пересобрать"), on_yes: can, wait: false, no: !can, warn: t("Do not restart or switch off before that.", "До этого не перезагружайте и не выключайте.").into(), then, flathub: false, disk: None });
    }

    fn offer_flathub(&mut self) {
        if self.ask.is_some() {
            return;
        }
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
        self.ask = Some(Ask { n, title: t("Connect Flathub?", "Подключить Flathub?").into(), text: text.into(), yes: t("Connect", "Подключить"), on_yes: true, wait: false, no: false, warn: String::new(), then: vec![], flathub: true, disk: None });
    }

    // ------------------------------------------------------ what is known

    pub fn pkg(&self, id: &str) -> Option<Arc<Pkg>> {
        let known = self.cat.as_ref().and_then(|c| c.get(id)).or_else(|| self.extra.get(id)).cloned();
        known.or_else(|| Some(Arc::new(self.aur.as_ref()?.pkg(id.strip_prefix("pacman/")?)?)))
    }

    pub fn name(&self, id: &str) -> String {
        if id == SYSTEM {
            return t("System update", "Обновление системы").into();
        }
        if id == BOOT {
            return t("Boot images", "Загрузочный образ").into();
        }
        if let Some(s) = id.strip_prefix(CLEAN) {
            return format!("{}: {s}", t("Not needed", "Ненужное"));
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

    /// The installed one an offer is of; the AUR's become pacman's.
    fn own_of(&self, o: &Offer) -> Option<&Installed> {
        let s = if o.source == Source::Aur { Source::Pacman } else { o.source };
        self.installed.get(&s)?.get(&o.id)
    }

    /// May be removed here: on NixOS only what Lavka itself has put in.
    pub fn ours(&self, o: &Offer) -> bool {
        o.source != Source::Nix || self.own_of(o).is_some_and(|i| i.chosen)
    }

    /// Installed ones of NixOS by the names its list has for them.
    fn nix_names(&mut self) {
        let (Some(l), Some(all)) = (&self.nix, self.installed.get_mut(&Source::Nix)) else { return };
        for (name, i) in std::mem::take(all) {
            let attr = l.attr(&name).map_or(name, |e| e.attr.clone());
            let e = all.entry(attr).or_default();
            // Named in Lavka's file and seen in the menu: one of both.
            let chosen = e.chosen || i.chosen;
            if e.launcher.is_none() {
                *e = i;
            }
            e.chosen = chosen;
        }
        self.extras();
    }

    pub fn here(&self, id: &str, s: Source) -> Option<&Installed> {
        self.own_of(self.pkg(id)?.offer(s)?)
    }

    pub fn is_here(&self, id: &str) -> bool {
        self.pkg(id).is_some_and(|p| p.offers.iter().any(|o| self.own_of(o).is_some()))
    }

    /// The store its page is about: as chosen, else where it is installed
    /// from, else the first.
    pub fn offer(&self, id: &str) -> Option<Offer> {
        let p = self.pkg(id)?;
        let picked = self.picked.get(id).and_then(|s| p.offer(*s));
        let own = || p.offers.iter().find(|o| self.own_of(o).is_some());
        picked.or_else(own).or(p.offers.first()).cloned()
    }

    pub fn has_update(&self, id: &str) -> bool {
        self.pkg(id).is_some_and(|p| {
            p.offers.iter().any(|o| match o.source {
                Source::Flatpak => self.updates.contains(&o.id),
                Source::Nix => false,
                Source::Pacman => self.news.iter().any(|n| n.name == o.id),
                Source::Aur => self.aur_news.iter().any(|n| n.name == o.id),
            })
        })
    }

    /// How many the button "update all" is about.
    pub fn newer(&self) -> usize {
        self.updates.len() + self.news.len() + self.aur_news.len()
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
                let key = catalog::key(*s, name);
                let Some(p) = self.pkg(&key) else { continue };
                let shown = *s == Source::Flatpak || *s == Source::Nix && (i.chosen || i.launcher.is_some()) || (p.program || i.launcher.is_some()) && (i.chosen || self.all) || i.chosen && self.all;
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
            if o.source != Source::Pacman && self.has_update(id) {
                v.push(Do::Update);
            }
            if self.ours(&o) {
                v.push(Do::Remove);
            }
        } else {
            v.extend([Do::Install, Do::Basket]);
            // What needs more than itself would not work so.
            if o.source == Source::Nix && nix::special(&o.id).is_none() && self.nix.as_ref().and_then(|l| l.get(&o.id)).is_some_and(|e| e.main) {
                v.push(Do::Try);
            }
        }
        if p.offers.len() > 1 && self.job(id).is_none() {
            v.extend(p.offers.iter().map(|o| Do::From(o.source)));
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
        v
    }

    pub fn work_lines(&self) -> Vec<Line> {
        // What goes on, what waits in its order, then the done, newest first.
        let mut all: Vec<(u8, i64, u64)> = self
            .jobs
            .iter()
            .map(|j| match j.state {
                State::Going(_) => (0, j.n as i64, j.n),
                State::Waiting => (1, j.n as i64, j.n),
                _ => (2, -(j.n as i64), j.n),
            })
            .collect();
        all.sort();
        let mut v: Vec<Line> = all.into_iter().map(|x| Line::Job(x.2)).collect();
        if self.jobs.iter().any(|j| !j.active()) {
            v.push(Line::Clear);
        }
        v
    }

    /// NixOS, and nothing goes on: the last change can be undone.
    pub fn can_undo(&self) -> bool {
        self.before.is_some() && !self.jobs.iter().any(Job::active)
    }

    /// All that is newer, line by line.
    pub fn ups(&self) -> Vec<Up> {
        let known = |key: String| self.pkg(&key).map(|p| (p.id.clone(), p.name.clone()));
        let pack = |n: &New, source| {
            let k = known(catalog::key(source, &n.name));
            Up { name: k.as_ref().map_or_else(|| n.name.clone(), |k| k.1.clone()), id: k.map(|k| k.0), from: n.from.clone(), to: n.to.clone(), source }
        };
        let system = if self.stores.is_some_and(|s| s.nix) { Source::Nix } else { Source::Pacman };
        let mut v: Vec<Up> = self
            .updates
            .iter()
            .map(|u| {
                let p = self.pkg(u);
                let from = self.installed.get(&Source::Flatpak).and_then(|m| m.get(u)).map(|i| i.version.clone()).unwrap_or_default();
                let to = p.as_ref().and_then(|p| p.offer(Source::Flatpak)).map(|o| o.version.clone()).unwrap_or_default();
                // The same number: only what it is built of is newer.
                let to = if to == from || to.is_empty() { t("a newer build", "новая сборка").into() } else { to };
                Up { name: p.as_ref().map_or_else(|| u.clone(), |p| p.name.clone()), id: p.map(|p| p.id.clone()), from, to, source: Source::Flatpak }
            })
            .collect();
        v.extend(self.aur_news.iter().map(|n| pack(n, Source::Aur)));
        // Programs before what only belongs to the system.
        let mut rest: Vec<Up> = self.news.iter().map(|n| pack(n, system)).collect();
        rest.sort_by_key(|u| !u.id.as_ref().and_then(|i| self.pkg(i)).is_some_and(|p| p.program));
        v.extend(rest);
        v
    }

    // ---------------------------------------------------------- the panel

    pub fn side_items(&self) -> Vec<Side> {
        let mut v: Vec<Side> = MAIN[..5].iter().map(|n| Side::Tab(*n)).collect();
        v.extend(self.shelves.iter().enumerate().filter(|s| !s.1.is_empty()).map(|s| Side::Shelf(s.0)));
        v.push(Side::Tab(SETTINGS));
        v
    }

    pub fn side_now(&self) -> Side {
        match self.tabs[HOME].get(1) {
            Some(View::Shelf { n, .. }) if self.tab == HOME => Side::Shelf(*n),
            _ => Side::Tab(self.tab),
        }
    }

    pub fn go_side(&mut self, it: Side) {
        self.side = None;
        match it {
            Side::Tab(n) => {
                // Once more on the same: to its beginning.
                if self.tab == n {
                    self.tabs[n].truncate(1);
                }
                self.to_tab(n);
            }
            Side::Shelf(n) => {
                self.to_tab(HOME);
                self.tabs[HOME].truncate(1);
                self.open_shelf(n);
            }
        }
    }

    fn enter_side(&mut self) {
        let now = self.side_now();
        self.osk = None;
        self.side = Some(self.side_items().iter().position(|i| *i == now).unwrap_or(0));
    }

    fn walk_side(&mut self, at: usize, a: Action) {
        let items = self.side_items();
        let last = items.len() - 1;
        match a {
            Action::Up => self.side = Some(at.saturating_sub(1)),
            Action::Down => self.side = Some((at + 1).min(last)),
            Action::Home | Action::LeftTrigger => self.side = Some(0),
            Action::End | Action::RightTrigger => self.side = Some(last),
            Action::Accept | Action::Right => {
                let it = items[at.min(last)];
                if it == self.side_now() && a == Action::Right { self.side = None } else { self.go_side(it) }
            }
            Action::Back => {
                self.side = None;
                if self.tab != HOME {
                    self.to_tab(HOME);
                }
            }
            _ => {}
        }
    }

    /// Nothing more at the left: the panel is next.
    fn at_left(&self) -> bool {
        let first = |sel: &Option<usize>| sel.is_none_or(|s| s % self.columns.max(1) == 0);
        match self.view() {
            View::Home { at: sel, .. } | View::Shelf { sel, .. } => sel % self.columns.max(1) == 0,
            View::Installed { sel: None, .. } => self.head == 0,
            View::Search { sel, .. } | View::Installed { sel, .. } => first(sel),
            View::Clean { .. } | View::Updates { .. } | View::Basket { .. } | View::Work { .. } => true,
            View::Page { row, btn, shot, .. } => match row {
                0 => *btn == 0,
                1 => *shot == 0,
                _ => true,
            },
            View::Review { yes, .. } => !yes,
            View::Settings { .. } | View::Shot { .. } => false,
        }
    }

    // ------------------------------------------------------- the settings

    pub fn sets(&self) -> Vec<(Set, usize)> {
        let c = &self.cfg;
        let mut v = vec![
            (Set::Accent, c.accent),
            (Set::Panel, c.side as usize),
            (Set::Scale, config::SCALES.iter().position(|s| *s == c.scale).unwrap_or(2)),
            (Set::Lang, c.lang as usize),
        ];
        if self.stores.is_some_and(|s| s.pacman) {
            v.push((Set::Aur, c.aur as usize));
        }
        v.push((Set::Refresh, 0));
        v
    }

    pub fn set_to(&mut self, s: Set, n: usize) {
        let was = self.cfg.clone();
        match s {
            Set::Accent => self.cfg.accent = n,
            Set::Panel => self.cfg.side = n as u8,
            Set::Scale => self.cfg.scale = config::SCALES[n.min(config::SCALES.len() - 1)],
            Set::Lang => self.cfg.lang = n as u8,
            Set::Aur => self.cfg.aur = n == 1,
            Set::Refresh => {
                self.say(t("Refreshing the list…", "Обновляю каталог…"));
                self.fetch();
                return self.check_updates();
            }
        }
        if self.cfg == was {
            return;
        }
        self.cfg.apply();
        self.cfg.save();
        let Some(stores) = self.stores else { return };
        if s == Set::Lang || s == Set::Aur && !self.cfg.aur {
            if !self.cfg.aur {
                self.aur = None;
                self.aur_news.clear();
            }
            self.bg(move |say| tell_catalogue(stores, false, say));
            for (on, s) in [(stores.pacman, Source::Pacman), (stores.nix, Source::Nix), (stores.flatpak, Source::Flatpak)] {
                if on {
                    self.read_installed(s);
                }
            }
        } else if s == Set::Aur {
            self.read_aur();
        }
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
                        self.pressed_pad = true;
                        self.handle(a);
                        self.pressed_pad = false;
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
            Msg::Keys(true) => {}
            // The desktop has something else open: then Lavka's own.
            Msg::Keys(false) => {
                if std::mem::take(&mut self.typing) && self.in_field() {
                    self.osk = Some(Osk::new());
                }
            }
            Msg::Stores(s) => {
                self.stores = Some(s);
                if s.flatpak {
                    self.read_installed(Source::Flatpak);
                }
                if s.pacman {
                    self.offer_mend();
                    self.read_installed(Source::Pacman);
                    if self.cfg.aur {
                        self.read_aur();
                    }
                }
                if s.nix {
                    self.read_installed(Source::Nix);
                }
                self.check_updates();
            }
            Msg::Catalog(c) => {
                let c = self.aur.as_ref().map(|l| c.with_aur(l)).unwrap_or(c);
                (self.shelves, self.whole) = picks::SHELVES
                    .iter()
                    .map(|s| {
                        let (all, mut v) = (s.members(&c), s.chosen(&c));
                        let n = all.len();
                        if v.len() < 8 {
                            v = all;
                        }
                        v.truncate(16);
                        (v, n)
                    })
                    .unzip();
                self.cat = Some(Arc::new(c));
                self.freshen();
                self.find_again();
                self.extras();
                self.check_aur();
            }
            Msg::Nix(l) => {
                self.nix = Some(Arc::new(l));
                self.nix_names();
            }
            Msg::Installed(s, m) => {
                self.installed.insert(s, m);
                if s == Source::Nix {
                    self.before = nix::back();
                    self.nix_names();
                }
                self.extras();
                if s == Source::Pacman {
                    self.check_aur();
                }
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
            // Turned off while it was read.
            Msg::Aur(_) if !self.cfg.aur => {}
            Msg::Aur(l) => {
                self.aur = Some(Arc::new(l));
                if let Some(c) = &self.cat {
                    self.cat = Some(Arc::new(c.with_aur(self.aur.as_ref().unwrap())));
                }
                self.find_again();
                self.extras();
                self.check_aur();
            }
            Msg::AurNews(n) => {
                self.aur_news = n;
                self.list_own();
            }
            Msg::Review(n, r) => {
                if let Some(x) = self.reading.as_mut().filter(|x| x.n == n) {
                    x.got = Some(r.map(Arc::new));
                }
            }
            Msg::Sizes(id, s) => {
                self.sizes.insert(id, s);
            }
            Msg::Fetch(r) => {
                self.fetching = r.is_none();
                if let Some(Err(e)) = &r {
                    self.say(format!("Flathub: {e}"));
                }
                self.fetch_error = r.and_then(Result::err);
            }
            Msg::Junk(j) => self.junk = Some(j),
            Msg::Began(n) => n.iter().for_each(|n| self.set(*n, State::Going(Step::default()))),
            Msg::Step(n, s) => n.iter().for_each(|n| self.set(*n, State::Going(s.clone()))),
            Msg::Ended(all, r) => self.ended(all, r),
            Msg::Hint(s) => self.say(s),
        }
    }

    fn ended(&mut self, all: Vec<u64>, r: Result<(), String>) {
        let jobs: Vec<Job> = self.jobs.iter().filter(|j| all.contains(&j.n)).cloned().collect();
        let Some(first) = jobs.first().cloned() else { return };
        let names = jobs.iter().map(|j| self.name(&j.id)).collect::<Vec<_>>().join(", ");
        // Pacman ends well even when the computer will not start afterwards.
        let ill = !work::dry() && matches!(first.source, Source::Pacman | Source::Aur) && boot::broken().is_some();
        let r = if ill && first.op != Op::Mend { r.and(Err(t("The packages are in, but the boot images came out broken: do not restart", "Пакеты встали, но загрузочный образ собрался с ошибками: не перезагружайте").into())) } else { r };
        for n in all {
            self.set(n, r.clone().map_or_else(State::Failed, |_| State::Done));
        }
        match r {
            Ok(()) => {
                self.updates.retain(|u| !jobs.iter().any(|j| j.source == Source::Flatpak && j.id == *u));
                let built: Vec<String> = jobs.iter().filter(|j| j.source == Source::Aur).map(|j| j.id.clone()).collect();
                let done: HashSet<String> = built.iter().filter_map(|i| Some(self.pkg(i)?.offer(Source::Aur)?.id.clone())).collect();
                self.aur_news.retain(|n| !done.contains(&n.name));
                if first.op == Op::System && !work::dry() {
                    self.news.clear();
                }
                if first.op == Op::Try
                    && let Some(o) = self.pkg(&first.id).and_then(|p| p.offer(Source::Nix).cloned())
                {
                    nix::start(&o.id);
                }
                self.say(match first.op {
                    Op::Install => format!("{}: {names}", t("Installed", "Установлено")),
                    Op::Update => format!("{}: {names}", t("Updated", "Обновлено")),
                    Op::Remove => format!("{}: {names}", t("Removed", "Удалено")),
                    Op::Mend => t("The boot images are whole, the computer can be restarted", "Загрузочный образ собран, можно перезагружать").into(),
                    Op::Clean => t("What was not needed is gone", "Ненужное убрано").into(),
                    Op::Back => t("Programs are as they were before", "Программы как были до этого").into(),
                    Op::Try => format!("{}: {names}", t("Starting without installing", "Запускаю без установки")),
                    Op::System if first.source == Source::Nix => t("The system is updated. A new kernel, if any, works after a restart", "Система обновлена. Новое ядро, если оно было, заработает после перезагрузки").into(),
                    Op::System if pacman::restart_wanted() => t("The system is updated. Restart the computer: the kernel is new", "Система обновлена. Перезагрузите компьютер: сменилось ядро").into(),
                    Op::System => t("The system is updated", "Система обновлена").into(),
                });
            }
            Err(e) => {
                if first.source == Source::Aur
                    && e == aur::no_room()
                    && self.ask.is_none()
                    && let Some((wants, r)) = self.built.take()
                {
                    let text = format!("{names}: {}. {}", t("/tmp ran out of room in the middle of the build", "посреди сборки в /tmp кончилось место"), t("Build it again with temporary files on the disk? They are erased afterwards.", "Собрать заново с временными файлами на диске? Потом они удалятся."));
                    self.offer_disk(text, Disk::Again(wants, r));
                }
                self.say(format!("{names}: {e}"))
            }
        }
        if ill {
            self.offer_mend();
            self.check_updates();
        }
        if !work::dry() {
            self.read_installed(if first.source == Source::Aur { Source::Pacman } else { first.source });
            if first.op == Op::Clean {
                self.look_for_junk();
            }
            // The versions on offer are others now.
            if first.op == Op::System
                && let Some(s) = self.stores
            {
                self.bg(move |say| tell_catalogue(s, false, say));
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
                let id = catalog::key(*s, name);
                if self.cat.as_ref().is_some_and(|c| c.get(&id).is_some()) {
                    continue;
                }
                let aur = self.aur.as_ref().filter(|_| *s == Source::Pacman).and_then(|l| l.offer(name));
                let from = if *s == Source::Pacman { t("by hand or by hand", "вручную") } else { "" };
                let p = Pkg {
                    offers: vec![aur.unwrap_or(Offer { source: *s, id: name.clone(), from: from.into(), version: i.version.clone(), sizes: None })],
                    program: i.launcher.is_some() || *s == Source::Flatpak,
                    name: if i.name.is_empty() { name.clone() } else { i.name.clone() },
                    summary: if i.about.is_empty() { t("Not from the store", "Не из магазина").into() } else { i.about.clone() },
                    about: vec![],
                    developer: String::new(),
                    license: String::new(),
                    home: self.aur.as_ref().and_then(|l| l.get(name)?.url.as_deref().map(str::to_owned)).filter(|u| u.starts_with("http")).unwrap_or_default(),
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

    /// One more look for the same; the place in it stays.
    fn find_again(&mut self) {
        let at = self.tabs[SEARCH][0].clone();
        self.find();
        if let View::Search { sel, down } = at {
            let sel = sel.filter(|s| *s < self.hits.len());
            self.tabs[SEARCH][0] = View::Search { sel, down };
        }
    }

    pub fn find(&mut self) {
        self.hits = self.cat.as_ref().map(|c| search::find(c, &self.query, self.all)).unwrap_or_default();
        // The AUR's after them, unless one is called just so.
        if let (Some(l), Some(c)) = (&self.aur, &self.cat) {
            let more = l.find(&self.query, self.all, |n| c.get(&format!("pacman/{n}")).is_some());
            let exact = more.first().is_some_and(|n| *n == self.query.trim().to_lowercase());
            let mut more: Vec<String> = more.into_iter().map(|n| format!("pacman/{n}")).collect();
            if exact && !self.hits.first().is_some_and(|h| self.name(h).to_lowercase() == self.query.trim().to_lowercase()) {
                self.hits.insert(0, more.remove(0));
            }
            self.hits.extend(more);
        }
        if let Some(View::Search { sel, down }) = self.tabs[SEARCH].first_mut() {
            *sel = None;
            *down = Scroll::default();
        }
    }

    // -------------------------------------------------------- doing things

    /// Not while the system is being changed: with the window its terminal
    /// goes, and pacman would be cut off half-way. The rest is stopped.
    pub fn may_close(&mut self) -> bool {
        let going = |j: &Job| match &j.state {
            State::Going(s) => Some((j.source, s.stage)),
            _ => None,
        };
        match self.jobs.iter().find_map(going) {
            Some((Source::Pacman | Source::Aur | Source::Nix, Stage::Apply)) => {
                self.say(t("The system is being changed: wait a little and close me then", "Система сейчас меняется: подождите немного и закройте меня потом"));
                false
            }
            Some(_) => {
                work::stop();
                true
            }
            None => true,
        }
    }

    fn number(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// Sends the wishes to work: each of Flatpak's by itself, pacman's
    /// together.
    pub fn go(&mut self, all: Vec<Want>) {
        if all.iter().any(|w| w.source == Source::Nix && !matches!(w.op, Op::Try | Op::Clean)) && !work::dry() && !nix::joined() {
            return self.ask_to_join();
        }
        let mut packs: Vec<Order> = Vec::new();
        // Scripts are read first.
        let (read, all): (Vec<Want>, Vec<Want>) = all.into_iter().partition(|w| w.source == Source::Aur && matches!(w.op, Op::Install | Op::Update));
        self.read(read);
        for mut w in all {
            self.basket.retain(|b| b.id != w.id);
            if self.job(&w.id).is_some() {
                continue;
            }
            if w.op == Op::Clean {
                let what = self.junk.iter().flatten().filter(|j| j.on && j.source == w.source).map(|j| (j.id.clone(), String::new(), j.system)).collect();
                let n = self.number();
                self.jobs.push(Job { n, id: w.id, source: w.source, op: w.op, state: State::Waiting });
                packs.push(Order { jobs: vec![n], source: w.source, op: w.op, what, review: None });
                continue;
            }
            let what = if matches!(w.op, Op::System | Op::Back | Op::Mend) {
                None
            } else {
                let Some(o) = self.pkg(&w.id).and_then(|p| p.offer(w.source).cloned()) else { continue };
                let there = self.own_of(&o);
                // Already so: nothing to do.
                if (w.op == Op::Install) == there.is_some() && w.op != Op::Try || w.op == Op::Remove && !self.ours(&o) {
                    continue;
                }
                let system = there.is_some_and(|i| i.system);
                // What is Nix's is told about it here: if it is closed, and
                // if it goes.
                if w.source == Source::Nix {
                    let closed = self.nix.as_ref().and_then(|l| l.get(&o.id)).is_some_and(|e| e.unfree);
                    let n = self.number();
                    self.jobs.push(Job { n, id: w.id, source: w.source, op: w.op, state: State::Waiting });
                    let what = (o.id, if closed { "closed".to_owned() } else { String::new() }, w.op == Op::Remove);
                    // All of them by one rebuild, with one password.
                    match packs.iter_mut().find(|p| p.source == Source::Nix && matches!(p.op, Op::Install | Op::Remove) && w.op != Op::Try) {
                        Some(p) => {
                            p.jobs.push(n);
                            p.what.push(what);
                        }
                        None => packs.push(Order { jobs: vec![n], source: w.source, op: w.op, what: vec![what], review: None }),
                    }
                    continue;
                }
                if w.source == Source::Aur {
                    w.source = Source::Pacman;
                }
                Some((o.id, o.from, system))
            };
            let n = self.number();
            self.jobs.push(Job { n, id: w.id, source: w.source, op: w.op, state: State::Waiting });
            match packs.iter_mut().find(|p| p.source == Source::Pacman && w.source == Source::Pacman && p.op == w.op) {
                Some(p) => {
                    p.jobs.push(n);
                    p.what.extend(what);
                }
                None => packs.push(Order { jobs: vec![n], source: w.source, op: w.op, what: what.into_iter().collect(), review: None }),
            }
        }
        for p in packs {
            let _ = self.orders.send(p);
        }
    }

    /// Fetches the scripts of these and shows them.
    fn read(&mut self, wants: Vec<Want>) {
        let wants: Vec<Want> = wants.into_iter().filter(|w| self.job(&w.id).is_none()).collect();
        let names: Vec<String> = wants.iter().filter_map(|w| Some(self.pkg(&w.id)?.offer(Source::Aur)?.id.clone())).collect();
        let Some(l) = self.aur.clone().filter(|_| !names.is_empty()) else { return };
        let n = self.number();
        self.reading = Some(Reading { n, wants, got: None });
        self.osk = None;
        self.tabs[self.tab].retain(|v| !matches!(v, View::Review { .. }));
        self.tabs[self.tab].push(View::Review { yes: false, down: Scroll::default() });
        self.bg(move |say| say(Msg::Review(n, aur::prepare(&names, &l))));
    }

    /// Read, and agreed to.
    pub fn build(&mut self) {
        if let Some(left) = aur::tight().filter(|_| !work::dry() && matches!(&self.reading, Some(Reading { got: Some(Ok(_)), .. }))) {
            let text = format!("{} {}. {}", t("/tmp, where builds keep temporary files, has only", "В /tmp, где сборка держит временные файлы, свободно всего"), human(left), t("They can go on the disk this time; they are erased after the build.", "В этот раз их можно положить на диск, после сборки они удалятся."));
            return self.offer_disk(text, Disk::First);
        }
        self.build_there(false);
    }

    fn offer_disk(&mut self, text: String, disk: Disk) {
        let n = self.number();
        self.ask = Some(Ask { n, title: t("Build on the disk?", "Собрать на диске?").into(), text, yes: t("On the disk", "На диске"), on_yes: true, wait: false, no: false, warn: String::new(), then: vec![], flathub: false, disk: Some(disk) });
    }

    fn build_there(&mut self, on_disk: bool) {
        let Some(Reading { wants, got: Some(Ok(r)), .. }) = self.reading.take_if(|x| matches!(x.got, Some(Ok(_)))) else { return };
        let r = if on_disk { Arc::new(aur::Review { on_disk, ..(*r).clone() }) } else { r };
        self.order_build(wants, r);
        self.back();
    }

    fn order_build(&mut self, wants: Vec<Want>, r: Arc<aur::Review>) {
        self.built = Some((wants.clone(), r.clone()));
        let mut jobs = Vec::new();
        for w in wants {
            self.basket.retain(|b| b.id != w.id);
            let n = self.number();
            jobs.push(n);
            self.jobs.push(Job { n, id: w.id, source: Source::Aur, op: w.op, state: State::Waiting });
        }
        let _ = self.orders.send(Order { jobs, source: Source::Aur, op: Op::Install, what: vec![], review: Some(r) });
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
        if self.here(id, o.source).is_some() && !self.ours(&o) {
            return self.say(t("It is from your own configuration: remove it there", "Она из ваших настроек системы: убирается там же"));
        }
        let op = match (self.here(id, o.source).is_some(), o.source != Source::Pacman && self.has_update(id)) {
            (false, _) => Op::Install,
            (true, true) => Op::Update,
            (true, false) => Op::Remove,
        };
        self.basket.extend(self.want(id, op));
    }

    fn apply(&mut self) {
        let all = self.basket.clone();
        if all.iter().any(|b| b.op == Op::Remove) {
            self.ask_removal(all)
        } else {
            self.go(all);
            self.see_work();
        }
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
        let names: Vec<String> = gone.iter().filter(|w| matches!(w.source, Source::Pacman | Source::Aur)).filter_map(|w| Some(self.pkg(&w.id)?.offer(w.source)?.id.clone())).collect();
        let wait = !names.is_empty();
        if wait {
            self.bg(move |say| say(Msg::Plan(n, pacman::plan(&names))));
        }
        self.ask = Some(Ask { n, title, text, yes: t("Remove", "Удалить"), on_yes: false, wait, no: false, warn: String::new(), then, flathub: false, disk: None });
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
                if p.bytes > 0 {
                    q.text += &format!("\n{}: {}.", t("Frees", "Освободится"), human(p.bytes));
                }
                if !p.along.is_empty() {
                    q.text += &format!("\n{}: {}.", t("No longer needed, go along", "Вместе уйдёт ненужное другим"), some_of(&p.along));
                }
                if !p.serious.is_empty() {
                    q.warn = format!("{}: {}", t("The desktop, sound or network may stop working", "Может перестать работать рабочий стол, звук или сеть"), p.serious.join(", "));
                }
            }
        }
    }

    /// Everything with something newer: the system whole, Flatpak's.
    pub fn ask_updates(&mut self) {
        if boot::broken().is_some() {
            return self.offer_mend();
        }
        if self.newer() == 0 {
            return self.check_updates();
        }
        let mut then: Vec<Want> = self.updates.iter().filter_map(|u| Some(Want { id: self.pkg(u)?.id.clone(), source: Source::Flatpak, op: Op::Update })).collect();
        let scripts: Vec<Want> = self.aur_news.iter().filter_map(|n| Some(Want { id: self.pkg(&format!("pacman/{}", n.name))?.id.clone(), source: Source::Aur, op: Op::Update })).collect();
        let count = scripts.len();
        then.extend(scripts);
        if self.news.is_empty() {
            return self.go(then);
        }
        if self.stores.is_some_and(|s| s.nix) {
            return self.ask_nixos(then);
        }
        then.insert(0, Want { id: SYSTEM.into(), source: Source::Pacman, op: Op::System });
        let mut text = format!("{}: {}.", t("Packages of the system", "Пакетов системы"), self.news.len());
        if !self.updates.is_empty() {
            text += &format!(" Flatpak: {}.", self.updates.len());
        }
        if count > 0 {
            text += &format!(" AUR: {count}, {}.", t("their scripts are shown first", "сначала покажу их скрипты"));
        }
        if self.news.iter().any(|n| n.name.starts_with("linux-cachyos") || matches!(n.name.as_str(), "linux" | "linux-lts" | "linux-zen")) {
            text += t("\nThe kernel is among them: restart after it.", "\nСреди них ядро: после обновления нужна перезагрузка.");
        }
        text += t("\nDo not switch the computer off while it goes on.", "\nНе выключайте компьютер, пока оно идёт.");
        let n = self.number();
        self.ask = Some(Ask { n, title: t("Update everything?", "Обновить всё?").into(), text, yes: t("Update", "Обновить"), on_yes: false, wait: false, no: false, warn: String::new(), then, flathub: false, disk: None });
    }

    /// NixOS: the whole system goes to the channel's newest.
    fn ask_nixos(&mut self, mut then: Vec<Want>) {
        then.insert(0, Want { id: SYSTEM.into(), source: Source::Nix, op: Op::System });
        let mut text = format!("NixOS: {} → {}.", self.news[0].from, self.news[0].to);
        if !self.updates.is_empty() {
            text += &format!(" Flatpak: {}.", self.updates.len());
        }
        text += t(
            "\nThe whole system is built anew from its channel, with all that your configuration names. If it does not come together, nothing changes; the old version stays in the boot menu.",
            "\nВся система соберётся заново из своего канала, со всем, что названо в ваших настройках. Не соберётся — ничего не изменится; прежняя версия останется в меню загрузки.",
        );
        let n = self.number();
        self.ask = Some(Ask { n, title: t("Update everything?", "Обновить всё?").into(), text, yes: t("Update", "Обновить"), on_yes: false, wait: false, no: false, warn: String::new(), then, flathub: false, disk: None });
    }

    /// Lavka's file is not named in the user's configuration, and that one
    /// is theirs to change.
    pub fn ask_to_join(&mut self) {
        let n = self.number();
        let text = format!("{}\n\n{}", t("Lavka keeps its programs in a file of its own and does not touch yours, so one line is needed from you.", "Lavka держит свои программы в отдельном файле и ваши не трогает, поэтому нужна одна строчка от вас."), nix::how_to_join());
        self.ask = Some(Ask { n, title: t("One line, once", "Одна строчка, один раз").into(), text, yes: "", on_yes: false, wait: false, no: true, warn: String::new(), then: vec![], flathub: false, disk: None });
    }

    /// NixOS: the programs as before the last change.
    pub fn ask_back(&mut self) {
        let Some((come, gone)) = self.before.clone() else { return };
        let list = |v: &[String]| v.iter().map(|a| self.name(&self.pkg(&catalog::key(Source::Nix, a)).map_or_else(|| a.clone(), |p| p.id.clone()))).collect::<Vec<_>>().join(", ");
        let mut text = Vec::new();
        if !come.is_empty() {
            text.push(format!("{}: {}.", t("Will come back", "Вернутся"), list(&come)));
        }
        if !gone.is_empty() {
            text.push(format!("{}: {}.", t("Will be removed", "Уйдут"), list(&gone)));
        }
        let then = vec![Want { id: SYSTEM.into(), source: Source::Nix, op: Op::Back }];
        let n = self.number();
        self.ask = Some(Ask { n, title: t("Undo the last change?", "Отменить последнее изменение?").into(), text: text.join("\n"), yes: t("Undo", "Вернуть"), on_yes: false, wait: false, no: false, warn: String::new(), then, flathub: false, disk: None });
    }

    /// Buttons over the installed.
    pub fn heads(&self) -> Vec<Head> {
        let undo = self.can_undo().then_some(Head::Undo);
        undo.into_iter().chain([Head::Clean]).collect()
    }

    pub fn press_head(&mut self, n: usize) {
        match self.heads().get(n) {
            Some(Head::Undo) => self.ask_back(),
            Some(Head::Clean) => {
                self.look_for_junk();
                self.tabs[self.tab].push(View::Clean { sel: None, down: Scroll::default() });
            }
            None => {}
        }
    }

    fn look_for_junk(&mut self) {
        self.junk = None;
        let Some(s) = self.stores else { return };
        self.bg(move |say| say(Msg::Junk(clean::find(s.pacman, s.flatpak, s.nix))));
    }

    /// Marks one or takes the mark off. With an old version of the system
    /// always go the leftovers: else it would free nothing.
    pub fn mark(&mut self, n: usize) {
        let Some(all) = &mut self.junk else { return };
        let Some(j) = all.get_mut(n) else { return };
        j.on = !j.on;
        let (on, source, rest) = (j.on, j.source, j.id == nix::REST);
        if source == Source::Nix && on != rest {
            for j in all.iter_mut().filter(|j| j.source == Source::Nix && (j.id == nix::REST) != rest) {
                j.on = on;
            }
        }
    }

    /// All of them, or none when all are.
    pub fn mark_all(&mut self) {
        if let Some(all) = &mut self.junk {
            let on = all.iter().any(|j| !j.on);
            all.iter_mut().for_each(|j| j.on = on);
        }
    }

    pub fn ask_clean(&mut self) {
        let all: Vec<Junk> = self.junk.iter().flatten().filter(|j| j.on).cloned().collect();
        if all.is_empty() {
            return;
        }
        let mut then: Vec<Want> = Vec::new();
        let mut text = Vec::new();
        for s in [Source::Pacman, Source::Flatpak, Source::Nix] {
            let names: Vec<&str> = all.iter().filter(|j| j.source == s).map(|j| if s == Source::Nix && j.id != nix::REST { j.id.as_str() } else { j.name.as_str() }).collect();
            if names.is_empty() {
                continue;
            }
            let what = if s == Source::Nix { t("Versions of NixOS", "Версии NixOS") } else { s.name() };
            text.push(format!("{what}: {}.", some_of(&names)));
            then.push(Want { id: format!("{CLEAN}{}", s.name()), source: s, op: Op::Clean });
        }
        if all.iter().any(|j| j.source == Source::Nix && j.id != nix::REST) {
            text.push(t("They leave the boot menu too. The one in use stays.", "Из меню загрузки они тоже уйдут. Та, что работает сейчас, останется.").into());
        }
        let n = self.number();
        self.bg(move |say| say(Msg::Plan(n, clean::plan(&all))));
        self.ask = Some(Ask { n, title: t("Remove the marked?", "Убрать отмеченное?").into(), text: text.join("\n"), yes: t("Remove", "Убрать"), on_yes: false, wait: true, no: false, warn: String::new(), then, flathub: false, disk: None });
    }

    pub fn press(&mut self, id: &str, what: Do) {
        match what {
            Do::Try => self.go(vec![Want { id: id.into(), source: Source::Nix, op: Op::Try }]),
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
            Do::From(s) => {
                if self.offer(id).is_some_and(|o| o.source != s) {
                    self.picked.insert(id.into(), s);
                    // What was marked was of the other store.
                    self.basket.retain(|b| b.id != id);
                    self.ask_sizes(id);
                    let at = self.buttons(id).iter().position(|b| *b == what).unwrap_or(0);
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
            Some(Job { source: Source::Pacman | Source::Aur | Source::Nix, state: State::Going(Step { stage: Stage::Apply, .. }), .. }) => {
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
        self.side = None;
        self.tab = n;
    }

    /// The field, and with a gamepad the keyboard on the screen.
    pub fn type_query(&mut self) {
        if self.tab != SEARCH {
            self.came = self.tab;
            // The last one is not seen from elsewhere: a new one begins.
            self.query.clear();
            self.find();
        }
        self.side = None;
        self.tab = SEARCH;
        self.tabs[SEARCH].truncate(1);
        if let View::Search { sel, .. } = self.view_mut() {
            *sel = None;
        }
        self.osk = None;
        if self.by_pad && shell_keys::there() {
            self.typing = true;
            self.bg(|say| say(Msg::Keys(shell_keys::call())));
        } else if self.by_pad {
            self.osk = Some(Osk::new());
        }
    }

    pub fn in_field(&self) -> bool {
        self.tab == SEARCH && self.tabs[SEARCH].len() == 1 && self.side.is_none() && matches!(self.view(), View::Search { sel: None, .. })
    }

    /// The field was left: the desktop's keyboard goes.
    pub fn typed_out(&mut self) {
        if self.typing && !self.in_field() {
            self.typing = false;
            self.bg(|_| shell_keys::dismiss());
        }
    }

    fn typed(&mut self, before: &str) {
        if before != self.query {
            self.find();
        }
    }

    /// Letters of a real keyboard: they are always for the search.
    pub fn text(&mut self, s: &str) {
        if self.ask.is_some() || matches!(self.view(), View::Shot { .. } | View::Review { .. }) {
            return;
        }
        let s: String = s.chars().filter(|c| !c.is_control()).collect();
        if s.is_empty() || (self.query.is_empty() && s.trim().is_empty()) || self.query.chars().count() > 100 {
            return;
        }
        // The desktop's keyboard types like a real one.
        if !(self.typing && self.in_field()) {
            self.by_pad = false;
            self.type_query();
        }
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
            Action::PrevTab | Action::NextTab => {
                let at = MAIN.iter().position(|n| *n == self.tab).unwrap_or(0);
                return self.to_tab(MAIN[(at + if a == Action::NextTab { 1 } else { MAIN.len() - 1 }) % MAIN.len()]);
            }
            Action::Actions => return self.type_query(),
            Action::Menu => return self.to_tab(BASKET),
            Action::View if matches!(self.view(), View::Clean { .. }) => return self.mark_all(),
            Action::View if matches!(self.view(), View::Search { .. } | View::Installed { .. }) => return self.toggle_all(),
            _ => {}
        }
        if let Some(at) = self.side {
            return self.walk_side(at, a);
        }
        match a {
            Action::Back => return self.back(),
            Action::Left if self.at_left() => return self.enter_side(),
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
            match q.disk {
                Some(Disk::First) => return self.build_there(true),
                Some(Disk::Again(wants, r)) => {
                    self.order_build(wants, Arc::new(aur::rest_on_disk(&r)));
                    return self.see_work();
                }
                None => {}
            }
            let clean = q.then.iter().any(|w| matches!(w.op, Op::Clean | Op::Mend));
            self.go(q.then);
            if self.tab == BASKET || self.tab == UPDATES || clean {
                self.see_work();
            }
        }
    }

    /// What was just begun, unless something is to be read or told first.
    fn see_work(&mut self) {
        if self.ask.is_none() && self.reading.is_none() && self.jobs.iter().any(Job::active) {
            self.to_tab(WORK);
            self.tabs[WORK] = vec![View::Work { sel: 0, down: Scroll::default() }];
        }
    }

    fn home_cells(&self, n: usize, open: bool) -> Vec<Cell> {
        self.shelves.get(n).map_or(Vec::new(), |s| cells(s.len(), self.whole[n], self.columns.max(1), open))
    }

    /// The shelf stood on is unfolded: B folds it first.
    pub fn unfolded(&self) -> bool {
        matches!(self.view(), View::Home { row, open, .. } if self.home_cells(*row, open[*row]).contains(&Cell::Less))
    }

    fn back(&mut self) {
        if self.unfolded() {
            // Drawing brings the chosen cell back to what is left.
            if let View::Home { row, open, down, .. } = self.view_mut() {
                open[*row] = false;
                down.follow = true;
            }
        } else if self.tabs[self.tab].len() > 1 {
            if let Some(View::Review { .. }) = self.tabs[self.tab].pop() {
                self.reading = None;
            }
        } else if self.tab == SEARCH {
            self.query.clear();
            self.find();
            self.to_tab(self.came);
        } else {
            self.enter_side();
        }
    }

    /// What the chosen card is, on a screen with cards.
    pub fn chosen(&self) -> Option<String> {
        match self.view() {
            View::Home { row, at, open, .. } => match self.home_cells(*row, open[*row]).get(*at)? {
                Cell::Card(n) => self.shelves[*row].get(*n).cloned(),
                _ => None,
            },
            View::Shelf { ids, sel, .. } => ids.get(*sel).cloned(),
            View::Search { sel, .. } => self.hits.get((*sel)?).cloned(),
            View::Installed { sel, .. } => self.installed_ids().get((*sel)?).cloned(),
            View::Updates { sel, .. } => self.ups().into_iter().nth((*sel)?)?.id,
            View::Settings { .. } | View::Clean { .. } => None,
            View::Basket { sel, .. } => match self.lines().get(*sel)? {
                Line::Want(id) => Some(id.clone()),
                _ => None,
            },
            View::Work { sel, .. } => match self.work_lines().get(*sel)? {
                Line::Job(n) => self.jobs.iter().find(|j| j.n == *n).map(|j| j.id.clone()),
                _ => None,
            },
            View::Page { id, .. } | View::Shot { id, .. } => Some(id.clone()),
            View::Review { .. } => None,
        }
    }

    fn walk(&mut self, a: Action) {
        let chosen = self.chosen();
        let entered = self.typing && !self.pressed_pad;
        let cols = self.columns.max(1);
        // Screens that need to know something else first.
        let shelves = match self.view() {
            View::Home { open, .. } => (0..self.shelves.len()).map(|i| self.home_cells(i, open[i])).collect(),
            _ => Vec::new(),
        };
        let (hits, own, lines) = (self.hits.len(), self.own.len(), if self.tab == WORK { self.work_lines() } else { self.lines() });
        let ups = if self.tab == UPDATES { self.ups().len() } else { 0 };
        let sets = self.sets();
        let heads = self.heads().len();
        let junk = self.junk.as_ref().map_or(0, Vec::len);
        let below = self.below;
        let (buttons, shots) = match self.view() {
            View::Page { id, .. } | View::Shot { id, .. } => (self.buttons(id), self.pkg(id).map_or(0, |p| p.shots.len())),
            _ => (Vec::new(), 0),
        };
        match self.view_mut() {
            View::Home { row, at, open, down } => {
                let lens: Vec<usize> = shelves.iter().map(Vec::len).collect();
                if lens.iter().all(|l| *l == 0) {
                    if a == Action::Accept {
                        self.fetch();
                    }
                    return;
                }
                down.follow = true;
                let n = *row;
                match (a, shelves[n].get(*at)) {
                    // The first of the unfolded ones takes the button's place.
                    (Action::Accept, Some(Cell::More(_))) => open[n] = true,
                    (Action::Accept, Some(Cell::Less)) => open[n] = false,
                    (Action::Accept, Some(Cell::All)) => return self.open_shelf(n),
                    _ => (*row, *at) = step_home(a, n, *at, &lens, cols),
                }
            }
            View::Shelf { ids, sel, down, .. } => {
                *sel = grid(a, *sel, ids.len(), cols).unwrap_or(*sel);
                down.follow = true;
            }
            View::Search { sel, down } => {
                match (*sel, a) {
                    // Enter of the desktop's keyboard: done with typing.
                    (None, Action::Accept) if entered => {
                        if hits > 0 {
                            *sel = Some(0);
                        }
                    }
                    (None, Action::Accept) => return self.type_query(),
                    (None, Action::Down) if hits > 0 => *sel = Some(0),
                    (None, _) => {}
                    (Some(s), _) => *sel = grid(a, s, hits, cols),
                }
                down.follow = true;
            }
            View::Installed { sel, down } => {
                match (*sel, a) {
                    (None, Action::Accept) => return self.press_head(self.head),
                    (None, Action::Left) => return self.head = self.head.saturating_sub(1),
                    (None, Action::Right) => return self.head = (self.head + 1).min(heads - 1),
                    (None, Action::Down) if own > 0 => *sel = Some(0),
                    (None, _) => {}
                    (Some(s), _) => *sel = grid(a, s, own, cols),
                }
                down.follow = true;
            }
            View::Clean { sel, down } => {
                down.follow = true;
                match (*sel, a) {
                    (None, Action::Accept) => return self.ask_clean(),
                    (None, Action::Down) if junk > 0 => *sel = Some(0),
                    (None, _) => {}
                    (Some(s), Action::Accept | Action::Select) => return self.mark(s),
                    (Some(s), _) => *sel = grid(a, s, junk, 1),
                }
                return;
            }
            View::Updates { sel, down } => {
                match (*sel, a) {
                    (None, Action::Accept) => return self.ask_updates(),
                    (None, Action::Down) if ups > 0 => *sel = Some(0),
                    (None, _) => {}
                    (Some(s), _) => *sel = grid(a, s, ups, 1),
                }
                down.follow = true;
            }
            View::Settings { sel, down } => {
                *sel = grid(a, *sel, sets.len(), 1).unwrap_or(0);
                down.follow = true;
                let (s, at) = sets[*sel];
                let n = s.values().len();
                match a {
                    Action::Accept => self.set_to(s, (at + 1) % n),
                    Action::Right if at + 1 < n => self.set_to(s, at + 1),
                    Action::Left if at > 0 => self.set_to(s, at - 1),
                    Action::Left => self.enter_side(),
                    _ => {}
                }
                return;
            }
            View::Basket { sel, down } | View::Work { sel, down } => {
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
            View::Review { yes, down } => {
                let page = 420.0;
                down.follow = false;
                match a {
                    Action::Up => down.to -= 90.0,
                    Action::Down => down.to += 90.0,
                    Action::LeftTrigger => down.to -= page,
                    Action::RightTrigger => down.to += page,
                    Action::Home => down.to = 0.0,
                    Action::End => down.to = f32::MAX,
                    Action::Left => *yes = false,
                    Action::Right => *yes = true,
                    Action::Accept if *yes => return self.build(),
                    Action::Accept => return self.back(),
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

/// What stands on a shelf of the first page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Card(usize),
    /// Unfolds; so many are hidden.
    More(usize),
    /// Everything of the category.
    All,
    Less,
}

/// A shelf of `len` programs, its category having `whole`: two rows, and
/// the rest when `open`.
pub fn cells(len: usize, whole: usize, cols: usize, open: bool) -> Vec<Cell> {
    let fit = (cols * 2).max(2);
    if len <= fit {
        return (0..len).map(Cell::Card).collect();
    }
    if !open {
        return (0..fit - 1).map(Cell::Card).chain([Cell::More(len + 1 - fit)]).collect();
    }
    let all = (whole > len).then_some(Cell::All);
    (0..len).map(Cell::Card).chain(all).chain([Cell::Less]).collect()
}

/// A step over the shelves of the first page, from the cell `at` of `row`.
fn step_home(a: Action, row: usize, at: usize, lens: &[usize], cols: usize) -> (usize, usize) {
    let col = at % cols;
    let next = |from: usize| (from + 1..lens.len()).find(|i| lens[*i] > 0);
    let prev = |from: usize| (0..from).rev().find(|i| lens[*i] > 0);
    let first = |i: usize| (i, col.min(lens[i] - 1));
    match a {
        Action::Down if at / cols == lens[row].saturating_sub(1) / cols => next(row).map_or((row, at), first),
        Action::Up if at < cols => prev(row).map_or((row, at), |i| (i, ((lens[i] - 1) / cols * cols + col).min(lens[i] - 1))),
        Action::RightTrigger => next(row).map_or((row, at), first),
        // To the shelf's beginning, then to the one above.
        Action::LeftTrigger if at < cols => prev(row).map_or((row, at), first),
        Action::LeftTrigger => (row, col),
        Action::Home => (next(0).filter(|_| lens[0] == 0).unwrap_or(0), 0),
        Action::End => prev(lens.len()).map_or((row, at), |i| (i, lens[i] - 1)),
        _ => (row, grid(a, at, lens[row], cols).unwrap_or(at)),
    }
}

#[test]
fn shelves_fold() {
    use Cell::*;
    assert_eq!(cells(5, 9, 3, false), [Card(0), Card(1), Card(2), Card(3), Card(4)]);
    assert_eq!(cells(6, 6, 3, true).len(), 6, "all fit: nothing to fold");
    assert_eq!(cells(16, 90, 3, false)[4..], [Card(4), More(11)]);
    assert_eq!(cells(16, 90, 3, true)[15..], [Card(15), All, Less]);
    assert_eq!(cells(7, 7, 3, true)[6..], [Card(6), Less]);
    assert_eq!(cells(3, 3, 1, false), [Card(0), More(2)]);
    let lens = [6, 0, 5, 18];
    let go = |a, row, at| step_home(a, row, at, &lens, 3);
    assert_eq!(go(Action::Down, 0, 2), (0, 5));
    assert_eq!(go(Action::Down, 0, 5), (2, 2), "over the empty one");
    assert_eq!(go(Action::Down, 2, 2), (2, 4), "under a short row: its last");
    assert_eq!(go(Action::Up, 2, 2), (0, 5));
    assert_eq!(go(Action::Up, 3, 2), (2, 4));
    assert_eq!(go(Action::Up, 0, 1), (0, 1));
    assert_eq!(go(Action::Down, 3, 17), (3, 17));
    assert_eq!(go(Action::Right, 0, 2), (0, 2));
    assert_eq!(go(Action::LeftTrigger, 3, 10), (3, 1));
    assert_eq!(go(Action::End, 0, 0), (3, 17));
    assert_eq!(go(Action::Home, 3, 9), (0, 0));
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
            if o.source != Source::Aur && o.op != Op::Clean {
                o.what.retain(|_| *keep.next().unwrap_or(&true));
            }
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
        let mut hint = None;
        let r = match o.source {
            _ if o.op == Op::Mend => boot::mend(&mut tell),
            _ if o.op == Op::Clean => clean::run(o.source, &o.what, &mut tell).map(|word| hint = word),
            Source::Pacman => {
                let names: Vec<String> = o.what.iter().map(|w| w.0.clone()).collect();
                pacman::run(o.op, &names, &mut tell)
            }
            Source::Nix => {
                let names = |gone: bool| o.what.iter().filter(move |w| w.2 == gone);
                let work = match o.op {
                    Op::Try => None,
                    Op::System => Some(nix::Work::Update),
                    Op::Back => Some(nix::Work::Back),
                    _ => Some(nix::Work::Change { add: names(false).map(|w| (w.0.clone(), !w.1.is_empty())).collect(), gone: names(true).map(|w| w.0.clone()).collect() }),
                };
                match work {
                    None => o.what.iter().try_for_each(|w| nix::fetch(&w.0, &mut tell)),
                    Some(w) => nix::run(&w, &mut tell).map(|word| hint = word),
                }
            }
            Source::Aur => o.review.as_ref().map_or(Ok(()), |r| aur::install(r, &mut tell)),
            Source::Flatpak => o.what.iter().try_for_each(|(id, from, system)| flatpak::run(o.op, from, id, *system, &mut tell)),
        };
        say(Msg::Ended(o.jobs.clone(), r));
        if let Some(h) = hint {
            say(Msg::Hint(h));
        }
    }
}

fn lang() -> &'static str {
    if i18n::ru() { "ru" } else { "en" }
}

/// Reads all there is of the lists and tells it.
fn tell_catalogue(s: Stores, words: bool, say: &dyn Fn(Msg)) {
    std::thread::scope(|x| {
        let flat = x.spawn(|| if s.flatpak { catalog::load(&catalog::flatpak_dirs(), lang()) } else { Vec::new() });
        let parts = x.spawn(|| if s.pacman { catalog::arch(lang()) } else { Vec::new() });
        let list = if s.nix { nix::list(false) } else { None };
        let infos = if s.pacman { pacman::all() } else { Vec::new() };
        let mut flat = flat.join().unwrap_or_default();
        let Some(l) = list else {
            return say(Msg::Catalog(catalog::merge(flat, parts.join().unwrap_or_default(), infos)));
        };
        // Without Flathub there still are its words and pictures.
        let bare = flat.is_empty();
        if bare {
            flat = catalog::flathub_words(lang(), words);
        }
        let c = catalog::merge_nix(flat, &l);
        say(Msg::Nix(l));
        say(Msg::Catalog(if bare { catalog::only_words(c) } else { c }));
    })
}

/// A newer list of Nix's; the first one is waited for on the screen.
fn freshen_nix(s: Stores, say: &dyn Fn(Msg)) {
    let first = nix::list(false).is_none();
    if first {
        say(Msg::Fetch(None));
    }
    let got = nix::list(true).is_some();
    if got || !first {
        tell_catalogue(s, true, say);
    }
    if first {
        say(Msg::Fetch(Some(if got { Ok(()) } else { Err(t("The list did not download: is there a network?", "Список не скачался: есть ли сеть?").into()) })));
    }
}

fn read_installed(s: Source) -> InstalledBy {
    match s {
        Source::Aur => InstalledBy::new(),
        Source::Nix => {
            let blank = |name: &String| (name.clone(), Installed { system: true, chosen: true, ..Default::default() });
            let mut all: InstalledBy = nix::chosen().iter().map(blank).collect();
            for (who, version, f) in nix::launchers() {
                let Some(l) = desktop::read(&f.to_string_lossy(), lang()).filter(|l| !l.hidden) else { continue };
                let name = all.keys().find(|k| nix::last(k) == who).cloned().unwrap_or(who.clone());
                let i = all.entry(name).or_insert_with(|| Installed { system: true, ..Default::default() });
                // Of a few the one called most like the package.
                let fit = |f: &std::path::Path| (!f.to_string_lossy().contains(&who), f.as_os_str().len());
                if i.launcher.as_ref().is_some_and(|had| fit(had) <= fit(&f)) {
                    continue;
                }
                (i.name, i.about, i.version) = (l.name, l.about, version);
                i.icon = desktop::icon(&l.icon).map(Art::File);
                i.launcher = Some(f);
            }
            all
        }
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

/// The first of them, and how many more: a question has little room.
fn some_of<S: AsRef<str>>(all: &[S]) -> String {
    const N: usize = 8;
    let s = all.iter().take(N).map(S::as_ref).collect::<Vec<_>>().join(", ");
    if all.len() > N { format!("{s} {} {}", t("and more:", "и ещё"), all.len() - N) } else { s }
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
    fn not_closed_half_way() {
        let mut a = App::new(egui::Context::default());
        assert!(a.may_close());
        let step = |stage| State::Going(Step { stage, ..Default::default() });
        a.jobs.push(Job { n: 1, id: SYSTEM.into(), source: Source::Pacman, op: Op::System, state: step(Stage::Apply) });
        assert!(!a.may_close() && a.note.is_some());
        for ok in [step(Stage::Download), State::Waiting, State::Done] {
            a.jobs[0].state = ok;
            assert!(a.may_close());
        }
    }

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
