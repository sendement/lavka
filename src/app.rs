//! What the program knows and what each button does; `ui` draws it.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};

use crate::catalog::{self, Catalog, Pkg, Source};
use crate::flatpak::{self, Installed, Op, Step};
use crate::i18n::{self, t};
use crate::images::Images;
use crate::input::{Action, Input, PadKind};
use crate::osk::Osk;
use crate::{picks, search};

pub enum Msg {
    Flatpak(bool),
    Catalog(Catalog),
    Installed(HashMap<String, Installed>),
    Updates(Option<Vec<String>>),
    Sizes(String, Option<(String, String)>),
    /// The catalogue is being fetched, or how that ended.
    Fetch(Option<Result<(), String>>),
    Began(u64),
    Step(u64, Step),
    Ended(u64, Result<(), String>),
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
    pub op: Op,
    pub state: State,
}

impl Job {
    pub fn active(&self) -> bool {
        matches!(self.state, State::Waiting | State::Going(_))
    }
}

struct Order {
    n: u64,
    id: String,
    op: Op,
    remote: String,
    system: bool,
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
    pub title: String,
    pub text: String,
    pub yes: &'static str,
    pub on_yes: bool,
    pub then: Vec<(String, Op)>,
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

    pub flatpak: Option<bool>,
    pub cat: Option<Arc<Catalog>>,
    /// Fetching the catalogue; how it failed.
    pub fetching: bool,
    freshened: bool,
    pub fetch_error: Option<String>,
    pub shelves: Vec<Vec<String>>,
    pub installed: HashMap<String, Installed>,
    /// Installed ones that no catalogue has.
    extra: HashMap<String, Arc<Pkg>>,
    pub updates: Vec<String>,
    pub checking: bool,
    pub sizes: HashMap<String, Option<(String, String)>>,
    sizes_asked: HashSet<String>,

    pub basket: Vec<(String, Op)>,
    pub jobs: Vec<Job>,
    next_job: u64,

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
            flatpak: None,
            cat: None,
            fetching: false,
            freshened: false,
            fetch_error: None,
            shelves: Vec::new(),
            installed: HashMap::new(),
            extra: HashMap::new(),
            updates: Vec::new(),
            checking: false,
            sizes: HashMap::new(),
            sizes_asked: HashSet::new(),
            basket: Vec::new(),
            jobs: Vec::new(),
            next_job: 1,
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
        let lang = if i18n::ru() { "ru" } else { "en" };
        self.bg(move |say| say(Msg::Catalog(catalog::load(&catalog::flatpak_dirs(), lang))));
        self.bg(|say| {
            let there = flatpak::there();
            say(Msg::Flatpak(there));
            if there {
                say(Msg::Installed(flatpak::installed()));
                say(Msg::Updates(flatpak::updates()));
            }
        });
        std::thread::spawn(crate::images::tidy);
    }

    pub fn check_updates(&mut self) {
        if !self.checking {
            self.checking = true;
            self.bg(|say| say(Msg::Updates(flatpak::updates())));
        }
    }

    pub fn fetch(&mut self) {
        if self.fetching || self.flatpak != Some(true) {
            return;
        }
        self.fetching = true;
        self.fetch_error = None;
        let lang = if i18n::ru() { "ru" } else { "en" };
        self.bg(move |say| {
            let r = flatpak::fetch_catalogue(&mut |_| {});
            if r.is_ok() {
                say(Msg::Catalog(catalog::load(&catalog::flatpak_dirs(), lang)));
            }
            say(Msg::Fetch(Some(r)));
        });
    }

    /// Once a run, behind the scenes: a catalogue older than a day.
    fn freshen(&mut self) {
        if self.freshened || self.cat.is_none() || self.flatpak != Some(true) {
            return;
        }
        self.freshened = true;
        if !flatpak::dry() && catalog::stale(Duration::from_secs(24 * 3600)) {
            self.fetch();
        }
    }

    // ------------------------------------------------------ what is known

    pub fn pkg(&self, id: &str) -> Option<Arc<Pkg>> {
        self.cat.as_ref().and_then(|c| c.get(id)).or_else(|| self.extra.get(id)).cloned()
    }

    pub fn name(&self, id: &str) -> String {
        self.pkg(id).map_or_else(|| id.to_owned(), |p| p.name.clone())
    }

    pub fn wanted(&self, id: &str) -> Option<Op> {
        self.basket.iter().find(|b| b.0 == id).map(|b| b.1)
    }

    /// Its work that waits or goes on.
    pub fn job(&self, id: &str) -> Option<&Job> {
        self.jobs.iter().rev().find(|j| j.id == id && j.active())
    }

    pub fn has_update(&self, id: &str) -> bool {
        self.updates.binary_search_by(|u| u.as_str().cmp(id)).is_ok()
    }

    /// The installed ones: with updates first, then by name.
    pub fn installed_ids(&self) -> Vec<String> {
        let mut v: Vec<(bool, String, String)> =
            self.installed.keys().map(|id| (!self.has_update(id), self.name(id).to_lowercase(), id.clone())).collect();
        v.sort();
        v.into_iter().map(|x| x.2).collect()
    }

    pub fn buttons(&self, id: &str) -> Vec<Do> {
        let mut v = Vec::new();
        if self.job(id).is_some() {
            v.push(Do::Stop);
        } else if self.installed.contains_key(id) {
            v.push(Do::Open);
            if self.has_update(id) {
                v.push(Do::Update);
            }
            v.push(Do::Remove);
        } else {
            v.extend([Do::Install, Do::Basket]);
        }
        if self.pkg(id).is_some_and(|p| !p.home.is_empty()) {
            v.push(Do::Site);
        }
        v
    }

    pub fn lines(&self) -> Vec<Line> {
        let mut v = Vec::new();
        if !self.basket.is_empty() {
            v.push(Line::Apply);
            v.extend(self.basket.iter().map(|b| Line::Want(b.0.clone())));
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
            Msg::Flatpak(b) => {
                self.flatpak = Some(b);
                self.freshen();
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
            Msg::Installed(m) => {
                self.installed = m;
                self.updates.retain(|u| self.installed.contains_key(u));
                self.extras();
            }
            Msg::Updates(u) => {
                self.checking = false;
                if let Some(mut u) = u {
                    u.retain(|u| self.installed.contains_key(u));
                    self.updates = u;
                }
            }
            Msg::Sizes(id, s) => {
                self.sizes.insert(id, s);
            }
            Msg::Fetch(r) => {
                self.fetching = false;
                self.fetch_error = r.and_then(Result::err);
            }
            Msg::Began(n) => self.set(n, State::Going(Step::default())),
            Msg::Step(n, s) => self.set(n, State::Going(s)),
            Msg::Ended(n, r) => {
                let Some(j) = self.jobs.iter().find(|j| j.n == n).cloned() else { return };
                match r {
                    Ok(()) => {
                        self.set(n, State::Done);
                        let name = self.name(&j.id);
                        self.updates.retain(|u| *u != j.id);
                        self.say(match j.op {
                            Op::Install => format!("{}: {name}", t("Installed", "Установлено")),
                            Op::Update => format!("{}: {name}", t("Updated", "Обновлено")),
                            Op::Remove => format!("{}: {name}", t("Removed", "Удалено")),
                        });
                    }
                    Err(e) => {
                        self.say(format!("{}: {e}", self.name(&j.id)));
                        self.set(n, State::Failed(e));
                    }
                }
                if !flatpak::dry() {
                    self.bg(|say| say(Msg::Installed(flatpak::installed())));
                }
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
        self.extra = self
            .installed
            .iter()
            .filter(|(id, _)| self.cat.as_ref().is_none_or(|c| c.get(id).is_none()))
            .map(|(id, i)| {
                let p = Pkg {
                    id: id.clone(),
                    source: Source::Flatpak,
                    remote: String::new(),
                    name: if i.name.is_empty() { id.clone() } else { i.name.clone() },
                    summary: t("Not from the store", "Не из магазина").into(),
                    about: vec![],
                    developer: String::new(),
                    license: String::new(),
                    home: String::new(),
                    version: i.version.clone(),
                    icon: catalog::own_icon(id),
                    shots: vec![],
                    cats: vec![],
                    words: String::new(),
                };
                (id.clone(), Arc::new(p))
            })
            .collect();
    }

    pub fn find(&mut self) {
        self.hits = self.cat.as_ref().map(|c| search::find(c, &self.query)).unwrap_or_default();
        if let Some(View::Search { sel, down }) = self.tabs[SEARCH].first_mut() {
            *sel = None;
            *down = Scroll::default();
        }
    }

    // -------------------------------------------------------- doing things

    pub fn order(&mut self, id: &str, op: Op) {
        if self.job(id).is_some() {
            return;
        }
        let there = self.installed.get(id);
        // Already so: nothing to do.
        if (op == Op::Install) == there.is_some() {
            return;
        }
        let Some(p) = self.pkg(id) else { return };
        let n = self.next_job;
        self.next_job += 1;
        self.jobs.push(Job { n, id: id.into(), op, state: State::Waiting });
        let system = there.is_some_and(|i| i.system);
        let _ = self.orders.send(Order { n, id: id.into(), op, remote: p.remote.clone(), system });
    }

    pub fn toggle_basket(&mut self, id: &str) {
        if let Some(i) = self.basket.iter().position(|b| b.0 == id) {
            self.basket.remove(i);
            return;
        }
        if self.job(id).is_some() {
            return;
        }
        let op = match (self.installed.contains_key(id), self.has_update(id)) {
            (false, _) => Op::Install,
            (true, true) => Op::Update,
            (true, false) => Op::Remove,
        };
        self.basket.push((id.into(), op));
    }

    fn apply(&mut self) {
        let all = std::mem::take(&mut self.basket);
        let gone: Vec<String> = all.iter().filter(|b| b.1 == Op::Remove).map(|b| self.name(&b.0)).collect();
        if gone.is_empty() {
            self.go(all);
        } else {
            self.basket = all.clone();
            self.ask = Some(Ask {
                title: t("Remove these too?", "Среди них есть удаление").into(),
                text: format!("{}: {}", t("Will be removed", "Будет удалено"), gone.join(", ")),
                yes: t("Go on", "Продолжить"),
                on_yes: false,
                then: all,
            });
        }
    }

    pub fn go(&mut self, all: Vec<(String, Op)>) {
        for (id, op) in all {
            self.basket.retain(|b| b.0 != id);
            self.order(&id, op);
        }
    }

    pub fn press(&mut self, id: &str, what: Do) {
        match what {
            Do::Install => self.go(vec![(id.into(), Op::Install)]),
            Do::Update => self.go(vec![(id.into(), Op::Update)]),
            Do::Open => {
                flatpak::start(id);
                self.say(format!("{} {}…", t("Starting", "Запускаю"), self.name(id)));
            }
            Do::Remove => {
                self.ask = Some(Ask {
                    title: format!("{} {}?", t("Remove", "Удалить"), self.name(id)),
                    text: t("Its settings and files stay.", "Настройки и файлы программы останутся.").into(),
                    yes: t("Remove", "Удалить"),
                    on_yes: false,
                    then: vec![(id.into(), Op::Remove)],
                })
            }
            Do::Basket => self.toggle_basket(id),
            Do::Stop => self.halt(id),
            Do::Site => {
                if let Some(p) = self.pkg(id).filter(|p| p.home.starts_with("http"))
                    && !flatpak::dry()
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
        match self.job(id).map(|j| (j.n, j.state.clone())) {
            Some((_, State::Going(_))) => flatpak::stop(),
            Some((n, _)) => {
                SKIP.lock().unwrap().insert(n);
                self.set(n, State::Failed(t("Taken off", "Снято с очереди").into()));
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
        let Some(p) = self.pkg(id) else { return };
        if self.installed.contains_key(id) || flatpak::dry() || !self.sizes_asked.insert(id.into()) {
            return;
        }
        self.bg(move |say| say(Msg::Sizes(p.id.clone(), flatpak::sizes(&p.remote, &p.id))));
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
                Action::Left | Action::Right | Action::Up | Action::Down => q.on_yes = !q.on_yes,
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
            Action::Back => return self.back(),
            _ => {}
        }
        self.walk(a);
    }

    pub fn answer(&mut self, yes: Option<bool>) {
        if let Some(q) = self.ask.take()
            && yes.unwrap_or(q.on_yes)
        {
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
        let (hits, own, lines) = (self.hits.len(), self.installed.len(), self.lines());
        let updates = !self.updates.is_empty();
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
                    (None, Action::Accept) => {
                        if updates {
                            let all = self.updates.iter().map(|u| (u.clone(), Op::Update)).collect();
                            return self.go(all);
                        }
                        return self.check_updates();
                    }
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

/// One at a time: flatpak would wait for itself anyway.
fn work(todo: Receiver<Order>, tx: Sender<Msg>, ctx: egui::Context) {
    for o in todo {
        if SKIP.lock().unwrap().remove(&o.n) {
            continue;
        }
        let say = |m| {
            let _ = tx.send(m);
            ctx.request_repaint();
        };
        say(Msg::Began(o.n));
        let r = flatpak::run(o.op, &o.remote, &o.id, o.system, &mut |s| say(Msg::Step(o.n, s)));
        say(Msg::Ended(o.n, r));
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
