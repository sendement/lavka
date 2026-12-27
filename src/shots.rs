//! Walks through the real program with buttons, drawn off the screen, and
//! keeps pictures: LAVKA_SHOTS=dir cargo test walk -- --ignored --nocapture

use std::path::PathBuf;
use std::time::Duration;

use egui_kittest::Harness;

use crate::app::{App, BASKET, HOME, INSTALLED, Line, SEARCH, SETTINGS, Side, State, UPDATES, View, WORK};
use crate::input::Action::{self, *};

type H = Harness<'static, App>;

fn settle(h: &mut H, n: usize) {
    for _ in 0..n {
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn snap(h: &mut H, name: &str) {
    settle(h, 45);
    if let Some(d) = std::env::var_os("LAVKA_SHOTS").map(PathBuf::from) {
        std::fs::create_dir_all(&d).unwrap();
        h.render().unwrap().save(d.join(format!("{name}.png"))).unwrap();
    }
}

fn press(h: &mut H, keys: &[Action]) {
    for a in keys {
        h.state_mut().by_pad = true;
        h.state_mut().handle(*a);
        h.step();
    }
}

#[test]
#[ignore]
fn walk() {
    // Before any other thread is there: nothing is really installed, no pad.
    unsafe {
        std::env::set_var("LAVKA_DRY_RUN", "1");
        std::env::set_var("LAVKA_NO_GAMEPAD", "1");
    }
    crate::i18n::set_ru(true);
    crate::osk::choose_layouts();
    let size = if std::env::var_os("LAVKA_SMALL").is_some() { [640.0, 720.0] } else { [1280.0, 800.0] };
    let mut h: H = Harness::builder().with_size(size).with_step_dt(0.05).wgpu().build_eframe(|cc| {
        crate::fonts::install(&cc.egui_ctx);
        App::new(cc.egui_ctx.clone())
    });
    for _ in 0..400 {
        settle(&mut h, 1);
        if h.state().cat.is_some() && h.state().installed.len() == 2 {
            break;
        }
    }
    assert!(h.state().cat.is_some(), "this machine has no catalogue");
    snap(&mut h, "01-home");
    // Two into the basket, one opened.
    // (not installed ones: another would be asked about)
    let new = |h: &H, row: usize| {
        let a = h.state();
        a.shelves[row].iter().position(|i| !a.is_here(i)).unwrap()
    };
    // To a program of a shelf, unfolding it when it is hidden.
    let stand = |h: &mut H, shelf: usize, n: usize| {
        let hidden = n + 1 >= h.state().columns * 2;
        if let View::Home { row, at, open, down } = &mut h.state_mut().tabs[HOME][0] {
            (*row, *at, open[shelf], down.follow) = (shelf, n, hidden, true);
        }
        settle(h, 2);
    };
    let (one, two) = (new(&h, 0), new(&h, 2));
    stand(&mut h, 0, one);
    press(&mut h, &[Select]);
    stand(&mut h, 2, two);
    press(&mut h, &[Select]);
    assert_eq!(h.state().basket.len(), 2);
    snap(&mut h, "02-home-basket");
    press(&mut h, &[Accept]);
    assert!(matches!(h.state().view(), View::Page { .. }));
    settle(&mut h, 60);
    snap(&mut h, "03-page");
    press(&mut h, &[Down, Right, Accept]);
    settle(&mut h, 60);
    snap(&mut h, "04-shot");
    press(&mut h, &[Back, Down, Down, Down]);
    snap(&mut h, "05-page-text");
    press(&mut h, &[Back]);
    assert!(matches!(h.state().view(), View::Home { row: 2, .. }), "back to the same place");
    // All of a shelf.
    // Unfolded by its last tile, folded by B and by "Fold".
    let folded = |h: &H| matches!(h.state().view(), View::Home { row: 2, open, .. } if !open[2]);
    if !folded(&h) {
        press(&mut h, &[Back]);
    }
    assert!(folded(&h) && h.state().side.is_none());
    let more = h.state().columns * 2 - 1;
    stand(&mut h, 2, 0);
    press(&mut h, &[Down]);
    press(&mut h, &vec![Right; more]);
    assert!(h.state().chosen().is_none(), "the tile");
    snap(&mut h, "06-folded");
    press(&mut h, &[Accept]);
    assert!(!folded(&h) && h.state().chosen().as_ref() == h.state().shelves[2].get(more));
    snap(&mut h, "06-unfolded");
    press(&mut h, &[Back]);
    assert!(folded(&h) && h.state().side.is_none());
    press(&mut h, &[Accept]);
    let end = h.state().shelves[2].len();
    if let View::Home { at, .. } = &mut h.state_mut().tabs[HOME][0] {
        *at = end + 1;
    }
    snap(&mut h, "06-unfolded-end");
    press(&mut h, &[Accept]);
    assert!(folded(&h));
    press(&mut h, &[Accept]);
    if let View::Home { at, .. } = &mut h.state_mut().tabs[HOME][0] {
        *at = end;
    }
    press(&mut h, &[Accept, Down, Down, Down, Right]);
    assert!(matches!(h.state().view(), View::Shelf { n: 2, .. }));
    snap(&mut h, "06-shelf");
    // The search by the keyboard on the screen: "vlc" by its keys.
    press(&mut h, &[Actions]);
    assert!(h.state().osk.is_some() && h.state().tab == SEARCH);
    {
        let a = h.state_mut();
        let mut q = String::new();
        for c in "vlc".chars() {
            a.osk.as_mut().unwrap().press(crate::keyboard::OskKey::Char(c), &mut q);
        }
        a.query = q;
        a.find();
    }
    snap(&mut h, "07-search-osk");
    press(&mut h, &[Menu]);
    assert!(h.state().osk.is_none());
    assert_eq!(h.state().chosen().as_deref(), Some("org.videolan.VLC"));
    press(&mut h, &[Back]);
    assert_eq!((h.state().tab, h.state().query.as_str()), (HOME, ""), "back to where it was called");
    // By a real keyboard, from any screen.
    h.state_mut().text("браузер");
    assert_eq!(h.state().tab, SEARCH);
    snap(&mut h, "08-search-keys");
    h.state_mut().tab = HOME;
    // Installed.
    h.state_mut().to_tab(INSTALLED);
    snap(&mut h, "09-installed");
    let few = h.state().installed_ids().len();
    press(&mut h, &[View]);
    assert!(h.state().installed_ids().len() >= few);
    snap(&mut h, "09-packages");
    press(&mut h, &[View]);
    // Broken boot images are told of at once, and before the next update.
    if h.state().stores.is_some_and(|s| s.pacman) {
        let f = crate::images::cache_root().unwrap().join("boot-broken");
        let start = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap();
        std::fs::write(&f, format!("{} space", start.trim())).unwrap();
        h.state_mut().ask_updates();
        assert!(h.state().ask.as_ref().is_some_and(|q| q.on_yes));
        snap(&mut h, "09-boot-broken");
        press(&mut h, &[Back]);
        // One of an earlier start: the computer has started since.
        std::fs::write(&f, "another space").unwrap();
        assert_eq!(crate::boot::broken(), None);
        std::fs::remove_file(&f).unwrap();
    }
    // What nobody needs: only looked at, and the question about it.
    press(&mut h, &[Home, Up]);
    h.state_mut().head = h.state().heads().len() - 1;
    press(&mut h, &[Accept]);
    assert!(matches!(h.state().view(), View::Clean { .. }));
    for _ in 0..200 {
        settle(&mut h, 2);
        if h.state().junk.is_some() {
            break;
        }
    }
    let marks = |h: &H| h.state().junk.as_ref().unwrap().iter().filter(|j| j.on).count();
    for j in h.state().junk.as_ref().unwrap() {
        println!("{:?} {} {} {}", j.source, j.name, j.on, j.note);
    }
    snap(&mut h, "09-clean");
    if !h.state().junk.as_ref().unwrap().is_empty() {
        let all = h.state().junk.as_ref().unwrap().len();
        press(&mut h, &[View]);
        let one = marks(&h);
        press(&mut h, &[View]);
        assert_eq!((one.max(marks(&h)), one.min(marks(&h))), (all, 0), "all and none");
        if marks(&h) == 0 {
            press(&mut h, &[View]);
        }
        press(&mut h, &[Up, Up, Accept]);
        assert!(h.state().ask.is_some());
        while h.state().ask.as_ref().unwrap().wait {
            settle(&mut h, 2);
        }
        snap(&mut h, "09-clean-ask");
        press(&mut h, &[Back]);
    }
    press(&mut h, &[Back]);
    // The panel, by the buttons: from the left edge into it, to a category.
    h.state_mut().to_tab(HOME);
    h.state_mut().tabs[HOME].truncate(1);
    press(&mut h, &[Left; 30]);
    assert_eq!(h.state().side, Some(0));
    press(&mut h, &[Down; 7]);
    snap(&mut h, "18-panel");
    let it = h.state().side_items()[7];
    press(&mut h, &[Accept]);
    assert!(matches!(it, Side::Shelf(2)) && h.state().side_now() == it && h.state().side.is_none());
    snap(&mut h, "19-category");
    // Out of the category, the shelf folded, then the panel.
    press(&mut h, &[Back]);
    assert!(h.state().unfolded());
    press(&mut h, &[Back, Back]);
    assert!(h.state().side.is_some());
    press(&mut h, &[Right]);
    // Settings: a colour there and back, never leaving by itself.
    h.state_mut().to_tab(SETTINGS);
    press(&mut h, &[Right, Down, Down]);
    assert_eq!(h.state().cfg.accent, 1);
    snap(&mut h, "19-settings");
    press(&mut h, &[Up, Up, Left]);
    assert_eq!((h.state().cfg.accent, h.state().side), (0, None));
    press(&mut h, &[Left]);
    assert!(h.state().side.is_some());
    // Updating everything is asked about first.
    h.state_mut().to_tab(UPDATES);
    settle(&mut h, 5);
    if !h.state().news.is_empty() {
        assert!(h.state().ups().len() >= h.state().news.len());
        snap(&mut h, "09-updates");
        press(&mut h, &[Accept]);
        assert!(h.state().ask.is_some() && h.state().jobs.is_empty());
        snap(&mut h, "09-update");
        press(&mut h, &[Back]);
    }
    // The basket is done.
    h.state_mut().to_tab(HOME);
    press(&mut h, &[Menu]);
    assert_eq!((h.state().tab, h.state().lines()[0].clone()), (BASKET, Line::Apply));
    snap(&mut h, "10-basket");
    press(&mut h, &[Accept]);
    settle(&mut h, 14);
    if let Some(d) = std::env::var_os("LAVKA_SHOTS").map(PathBuf::from) {
        h.render().unwrap().save(d.join("11-going.png")).unwrap();
    }
    assert!(h.state().basket.is_empty() && h.state().jobs.len() == 2 && h.state().tab == WORK);
    for _ in 0..200 {
        settle(&mut h, 1);
        if h.state().jobs.iter().all(|j| j.state == State::Done) {
            break;
        }
    }
    snap(&mut h, "12-done");
    assert!(h.state().jobs.iter().all(|j| j.state == State::Done), "{:?}", h.state().jobs);
    // From the AUR: found, and its script shown before it is built.
    for _ in 0..600 {
        if h.state().aur.is_some() || !h.state().stores.is_some_and(|s| s.pacman) {
            break;
        }
        settle(&mut h, 1);
    }
    if h.state().aur.is_some() {
        let a = h.state_mut();
        a.query = "visual studio code".into();
        a.find();
        a.to_tab(SEARCH);
        assert!(a.hits.len() > 1);
        snap(&mut h, "14-aur-search");
        let a = h.state_mut();
        a.osk = None;
        a.open("pacman/visual-studio-code-bin");
        a.press("pacman/visual-studio-code-bin", crate::app::Do::From(crate::catalog::Source::Aur));
        assert_eq!(a.offer("pacman/visual-studio-code-bin").unwrap().source, crate::catalog::Source::Aur);
        snap(&mut h, "15-aur-page");
        let before = h.state().jobs.len();
        h.state_mut().press("pacman/visual-studio-code-bin", crate::app::Do::Install);
        assert!(matches!(h.state().view(), View::Review { .. }) && h.state().jobs.len() == before);
        for _ in 0..900 {
            settle(&mut h, 1);
            if h.state().reading.as_ref().is_some_and(|r| r.got.is_some()) {
                break;
            }
        }
        snap(&mut h, "16-review");
        press(&mut h, &[RightTrigger, RightTrigger, RightTrigger]);
        snap(&mut h, "17-review-down");
        // "Cancel" is chosen at first.
        press(&mut h, &[Accept]);
        assert!(h.state().reading.is_none() && h.state().jobs.len() == before && matches!(h.state().view(), View::Page { .. }));
        press(&mut h, &[Back]);
    }
    // Removing asks first, and "No" is chosen.
    let id = h.state().installed_ids()[0].clone();
    h.state_mut().open(&id);
    let n = h.state().buttons(&id).iter().position(|b| *b == crate::app::Do::Remove).unwrap();
    press(&mut h, &vec![Right; n]);
    press(&mut h, &[Accept]);
    assert!(h.state().ask.is_some());
    snap(&mut h, "13-remove");
    press(&mut h, &[Accept]);
    assert!(h.state().ask.is_none() && h.state().jobs.len() == 2);
}

/// The very first start, on a system without any catalogue, and then one
/// program put in, by the buttons: all really done, in throwaway folders.
/// FLATPAK_USER_DIR=… FLATPAK_SYSTEM_DIR=… cargo test first_start -- --ignored
#[test]
#[ignore]
fn first_start() {
    for v in ["FLATPAK_USER_DIR", "FLATPAK_SYSTEM_DIR"] {
        assert!(std::env::var(v).is_ok_and(|d| d.contains("lavka-dev")), "a throwaway {v}");
    }
    unsafe { std::env::set_var("LAVKA_NO_GAMEPAD", "1") };
    crate::i18n::set_ru(true);
    crate::osk::choose_layouts();
    let mut h: H = Harness::builder().with_size([1280.0, 800.0]).with_step_dt(0.05).wgpu().build_eframe(|cc| {
        crate::fonts::install(&cc.egui_ctx);
        App::new(cc.egui_ctx.clone())
    });
    for _ in 0..200 {
        settle(&mut h, 1);
        if h.state().cat.is_some() {
            break;
        }
    }
    snap(&mut h, "20-empty");
    // With pacman there is something to show, and Flathub is asked about.
    let pacman = h.state().stores.is_some_and(|s| s.pacman);
    assert_eq!((h.state().shelves.iter().all(Vec::is_empty), h.state().ask.is_some()), (!pacman, pacman));
    press(&mut h, &[Accept]);
    let t = std::time::Instant::now();
    while !h.state().idle() && t.elapsed() < Duration::from_secs(80) {
        settle(&mut h, 5);
    }
    println!("catalogue in {:?}: {:?}", t.elapsed(), h.state().fetch_error);
    snap(&mut h, "21-filled");
    let flat = h.state().cat.as_ref().unwrap().all.iter().filter(|p| p.offer(crate::catalog::Source::Flatpak).is_some()).count();
    assert!(flat > 1000, "{flat}");
}

/// Pacman for real, only in a throwaway virtual machine (one with the file
/// /etc/lavka-vm, where polkit lets the user): cargo test real_pacman.
#[test]
#[ignore]
fn real_pacman() {
    use crate::app::Do;
    use crate::catalog::Source;
    assert!(std::path::Path::new("/etc/lavka-vm").exists(), "only in the virtual machine");
    unsafe { std::env::set_var("LAVKA_NO_GAMEPAD", "1") };
    crate::i18n::set_ru(true);
    let mut a = App::new(egui::Context::default());
    let mut seen: Vec<String> = Vec::new();
    let mut wait = |a: &mut App, what: &str, done: &dyn Fn(&App) -> bool| {
        let t = std::time::Instant::now();
        while !done(a) {
            a.pump();
            for j in &a.jobs {
                let s = format!("{} {:?} {:?}", j.id, j.op, j.state);
                if !seen.contains(&s) {
                    println!("  {s}");
                    seen.push(s);
                }
            }
            assert!(t.elapsed() < Duration::from_secs(400), "{what}: waited too long");
            std::thread::sleep(Duration::from_millis(10));
        }
        println!("{what}: {:?}, {:?}", t.elapsed(), a.note.as_ref().map(|n| &n.0));
    };
    wait(&mut a, "read", &|a| a.cat.is_some() && a.installed.contains_key(&Source::Pacman) && a.checking == 0);
    println!("{:?}, news {}, own {:?}", a.stores, a.news.len(), a.installed_ids());
    let id = |a: &App, n: &str| a.pkg(&format!("pacman/{n}")).unwrap_or_else(|| panic!("no {n}")).id.clone();
    let quiet = |a: &App| a.idle();
    // Two by the basket: one transaction.
    let names = std::env::var("LAVKA_TRY").unwrap_or_else(|_| "geany btop".into());
    let ids: Vec<String> = names.split(' ').map(|n| id(&a, n)).collect();
    ids.iter().for_each(|i| a.toggle_basket(i));
    a.to_tab(BASKET);
    a.handle(Accept);
    wait(&mut a, "install", &quiet);
    wait(&mut a, "seen as installed", &|a| ids.iter().all(|i| a.is_here(i)) || a.jobs.iter().any(|j| matches!(j.state, State::Failed(_))));
    println!("{:?} {:?}", a.jobs, a.buttons(&ids[0]));
    if std::env::var_os("LAVKA_ONLY").is_some() {
        return;
    }
    assert!(a.buttons(&ids[0]).starts_with(&[Do::Open]));
    // What must stay stays.
    for n in ["pacman", "glibc", "zlib"] {
        let i = id(&a, n);
        a.press(&i, Do::Remove);
        wait(&mut a, n, &|a| a.ask.as_ref().is_some_and(|q| !q.wait));
        let q = a.ask.as_ref().unwrap();
        println!("{n}: {}", q.text);
        assert!(q.no);
        a.handle(Right);
        a.handle(Accept);
        assert!(a.ask.is_none() && a.idle());
    }
    a.press(&ids[0], Do::Remove);
    wait(&mut a, "plan", &|a| a.ask.as_ref().is_some_and(|q| !q.wait));
    println!("{}", a.ask.as_ref().unwrap().text);
    a.handle(Right);
    a.handle(Accept);
    wait(&mut a, "remove", &quiet);
    wait(&mut a, "gone", &|a| !a.is_here(&ids[0]));
    assert!(a.is_here(&ids[1]));
    // Stopped while it downloads.
    let big = id(&a, "blender");
    a.press(&big, Do::Install);
    wait(&mut a, "downloads", &|a| matches!(&a.jobs.last().unwrap().state, State::Going(s) if s.percent.is_some()));
    let tab = a.tab;
    a.press(&big, Do::Stop);
    a.tab = tab;
    wait(&mut a, "stop", &quiet);
    println!("{:?}", a.jobs.last());
    assert!(matches!(a.jobs.last().unwrap().state, State::Failed(_)));
    assert!(!std::path::Path::new("/var/lib/pacman/db.lck").exists());
    if !a.news.is_empty() {
        a.ask_updates();
        println!("{}", a.ask.as_ref().unwrap().text);
        a.handle(Right);
        a.handle(Accept);
        wait(&mut a, "system", &quiet);
        println!("{:?}", a.jobs.last());
        assert_eq!(a.jobs.last().unwrap().state, State::Done);
    }
}

/// Building from the AUR for real, in the virtual machine only.
#[test]
#[ignore]
fn real_aur() {
    use crate::app::Do;
    use crate::catalog::Source;
    assert!(std::path::Path::new("/etc/lavka-vm").exists(), "only in the virtual machine");
    unsafe { std::env::set_var("LAVKA_NO_GAMEPAD", "1") };
    crate::i18n::set_ru(true);
    let mut a = App::new(egui::Context::default());
    let mut seen: Vec<String> = Vec::new();
    let mut wait = |a: &mut App, what: &str, done: &dyn Fn(&App) -> bool| {
        let t = std::time::Instant::now();
        while !done(a) {
            a.pump();
            for j in &a.jobs {
                let s = format!("{} {:?} {:?}", j.id, j.op, j.state);
                if !seen.contains(&s) {
                    println!("  {s}");
                    seen.push(s);
                }
            }
            assert!(t.elapsed() < Duration::from_secs(400), "{what}: waited too long");
            std::thread::sleep(Duration::from_millis(10));
        }
        println!("{what}: {:?}, {:?}", t.elapsed(), a.note.as_ref().map(|n| &n.0));
    };
    wait(&mut a, "read", &|a| a.cat.is_some() && a.aur.is_some() && a.installed.contains_key(&Source::Pacman));
    println!("{} in the AUR", a.aur.as_ref().unwrap().len());
    for name in std::env::var("LAVKA_TRY").expect("LAVKA_TRY=names").split(' ') {
        let id = format!("pacman/{name}");
        println!("== {name}");
        a.open(&id);
        wait(&mut a, "newer looked for", &|a| !a.is_here(&id) || a.has_update(&id));
        let what = if a.is_here(&id) { Do::Update } else { Do::Install };
        a.press(&id, what);
        wait(&mut a, "scripts", &|a| a.reading.as_ref().is_some_and(|r| r.got.is_some()));
        match a.reading.as_ref().unwrap().got.as_ref().unwrap() {
            Ok(r) => println!("repo {:?}; {:?}", r.repo, r.bases.iter().map(|b| (&b.name, &b.names, b.along, b.diff.as_ref().map(String::len), b.files.len(), &b.hosts)).collect::<Vec<_>>()),
            Err(e) => {
                println!("cannot: {e}");
                a.handle(Back);
                continue;
            }
        }
        a.handle(Right);
        a.handle(Accept);
        // Little room in /tmp: asked before, or after it ran out.
        for _ in 0..2 {
            if let Some(q) = &a.ask {
                println!("{} {}", q.title, q.text);
                a.handle(Accept);
            }
            wait(&mut a, "build", &|a| a.idle());
        }
        let j = a.jobs.last().unwrap().clone();
        println!("{:?}", j.state);
        if j.state == State::Done {
            wait(&mut a, "seen as installed", &|a| a.is_here(&id));
            println!("{:?} {:?}", a.buttons(&id), a.offer(&id));
        }
    }
}

/// NixOS for real, in the virtual machine only: installing two by one
/// rebuild, trying one, removing, the step back.
#[test]
#[ignore]
fn real_nix() {
    use crate::app::Do;
    use crate::catalog::Source;
    assert!(std::path::Path::new("/etc/lavka-vm").exists(), "only in the virtual machine");
    unsafe { std::env::set_var("LAVKA_NO_GAMEPAD", "1") };
    crate::i18n::set_ru(true);
    let mut a = App::new(egui::Context::default());
    let mut seen: Vec<String> = Vec::new();
    let mut wait = |a: &mut App, what: &str, done: &dyn Fn(&App) -> bool| {
        let t = std::time::Instant::now();
        while !done(a) {
            a.pump();
            for j in &a.jobs {
                let s = format!("{} {:?} {:?}", j.id, j.op, j.state);
                if !seen.contains(&s) {
                    println!("  {s}");
                    seen.push(s);
                }
            }
            assert!(t.elapsed() < Duration::from_secs(500), "{what}: waited too long");
            std::thread::sleep(Duration::from_millis(10));
        }
        println!("{what}: {:?}, {:?}", t.elapsed(), a.note.as_ref().map(|n| &n.0));
    };
    wait(&mut a, "read", &|a| a.nix.is_some() && a.cat.as_ref().is_some_and(|c| c.all.len() > 1000) && a.installed.contains_key(&Source::Nix) && a.checking == 0 && !a.fetching);
    println!("{:?}, news {:?}", a.stores, a.news);
    println!("own {:?}", a.installed_ids().iter().map(|i| (i, a.buttons(i))).collect::<Vec<_>>());
    let names = std::env::var("LAVKA_TRY").unwrap_or_else(|_| "geany kdePackages.kcalc".into());
    let ids: Vec<String> = names.split(' ').map(|n| a.pkg(&format!("nix/{n}")).unwrap_or_else(|| panic!("no {n}")).id.clone()).collect();
    println!("{ids:?}: {:?}", a.buttons(&ids[0]));
    let only = std::env::var("LAVKA_ONLY").unwrap_or_default();
    let on = |s: &str| only.is_empty() || only.split(' ').any(|o| o == s);
    let last = |a: &App| println!("{:?}", a.jobs.last().map(|j| (&j.id, &j.state)));
    if on("try") {
        a.press(&ids[0], Do::Try);
        wait(&mut a, "try", &|a| a.idle());
        last(&a);
    }
    if on("install") {
        ids.iter().for_each(|i| a.toggle_basket(i));
        a.to_tab(BASKET);
        a.handle(Accept);
        if let Some(q) = &a.ask {
            println!("{}\n{}", q.title, q.text);
            return;
        }
        wait(&mut a, "install", &|a| a.idle());
        last(&a);
        if !matches!(a.jobs.last().unwrap().state, State::Done) {
            return;
        }
        wait(&mut a, "seen as installed", &|a| ids.iter().all(|i| a.is_here(i)));
        println!("{:?} back {:?}", a.buttons(&ids[0]), a.before);
    }
    if on("remove") {
        a.press(&ids[0], Do::Remove);
        println!("{}", a.ask.as_ref().unwrap().text);
        a.handle(Right);
        a.handle(Accept);
        wait(&mut a, "remove", &|a| a.idle());
        last(&a);
        wait(&mut a, "gone", &|a| !a.is_here(&ids[0]));
    }
    if on("back") {
        assert!(a.can_undo());
        a.ask_back();
        println!("{}", a.ask.as_ref().unwrap().text);
        a.handle(Right);
        a.handle(Accept);
        wait(&mut a, "back", &|a| a.idle());
        last(&a);
        wait(&mut a, "here again", &|a| a.is_here(&ids[0]));
    }
    if on("stop") {
        let big = a.pkg("nix/blender").unwrap().id.clone();
        a.press(&big, Do::Install);
        wait(&mut a, "downloads", &|a| matches!(&a.jobs.last().unwrap().state, State::Going(s) if s.part.is_some_and(|p| p.0 > 0)));
        a.press(&big, Do::Stop);
        wait(&mut a, "stop", &|a| a.idle());
        last(&a);
        assert!(!a.is_here(&big));
    }
    if on("update") {
        // The newest is here already: a rebuild is tried all the same.
        a.news = vec![crate::pacman::New { name: "NixOS".into(), from: "1".into(), to: "2".into() }];
        a.ask_updates();
        println!("{:?}", a.ask.as_ref().map(|q| &q.text));
        a.handle(Right);
        a.handle(Accept);
        wait(&mut a, "update", &|a| a.idle());
        last(&a);
    }
}

/// How it looks on NixOS, drawn anywhere: LAVKA_NIX=packages.json.br.
#[test]
#[ignore]
fn nix_look() {
    use crate::app::{Do, Installed, Msg, Stores};
    use crate::catalog::{self, Source};
    unsafe {
        std::env::set_var("LAVKA_DRY_RUN", "1");
        std::env::set_var("LAVKA_NO_GAMEPAD", "1");
    }
    crate::i18n::set_ru(true);
    let mut h: H = Harness::builder().with_size([1280.0, 800.0]).with_step_dt(0.05).wgpu().build_eframe(|cc| {
        crate::fonts::install(&cc.egui_ctx);
        App::new(cc.egui_ctx.clone())
    });
    while h.state().cat.is_none() || h.state().checking > 0 || h.state().installed.len() < 2 || h.state().aur.is_none() {
        settle(&mut h, 5);
    }
    settle(&mut h, 40);
    let l = crate::nix::whole(&std::env::var("LAVKA_NIX").expect("LAVKA_NIX=packages.json.br"));
    let c = catalog::only_words(catalog::merge_nix(catalog::load(&catalog::flatpak_dirs(), "ru"), &l));
    let a = h.state_mut();
    (a.aur, a.updates, a.aur_news) = (None, vec![], vec![]);
    a.installed.clear();
    a.stores = Some(Stores { nix: true, ..Default::default() });
    let one = |chosen, s: &str| (s.to_owned(), Installed { chosen, system: true, launcher: Some("/x.desktop".into()), ..Default::default() });
    a.hear(Msg::Nix(l));
    a.hear(Msg::Catalog(c));
    a.hear(Msg::Installed(Source::Nix, [one(true, "krita"), one(true, "kcalc"), one(false, "vlc"), one(false, "foot")].into()));
    a.hear(Msg::News(Some(vec![crate::pacman::New { name: "NixOS".into(), from: "26.11.3221.1fbe61b".into(), to: "a70507a".into() }])));
    a.before = Some((vec!["gimp".into()], vec!["krita".into()]));
    settle(&mut h, 60);
    snap(&mut h, "30-nix-home");
    for (id, name) in [("org.inkscape.Inkscape", "31-nix-page"), ("org.videolan.VLC", "32-nix-own")] {
        h.state_mut().open(id);
        settle(&mut h, 60);
        snap(&mut h, name);
        press(&mut h, &[Back]);
    }
    assert!(!h.state().buttons("org.videolan.VLC").contains(&Do::Remove));
    h.state_mut().to_tab(crate::app::INSTALLED);
    settle(&mut h, 30);
    snap(&mut h, "33-nix-installed");
    {
        use crate::clean::Junk;
        let a = h.state_mut();
        let of = |id: &str, name: &str, note: &str, bytes, on| Junk { source: Source::Nix, id: id.into(), name: name.into(), note: note.into(), bytes, system: true, on };
        a.junk = Some(vec![
            of("41", "Версия системы 41  ·  26.12.2026 18:43", "NixOS 26.11.3221", 0, false),
            of("40", "Версия системы 40  ·  20.12.2026 18:20", "NixOS 26.11.3107", 0, true),
            of(crate::nix::REST, "Остатки", "Удалённые и попробованные программы, материалы сборок", 3_000_000_000, true),
        ]);
        a.tabs[INSTALLED].push(View::Clean { sel: Some(1), down: Default::default() });
        // A version cannot go without the leftovers.
        a.mark(2);
        assert!(a.junk.iter().flatten().all(|j| !j.on));
        a.mark(1);
        assert!(a.junk.as_ref().unwrap()[2].on);
    }
    snap(&mut h, "33-nix-clean");
    h.state_mut().tabs[INSTALLED].truncate(1);
    h.state_mut().to_tab(UPDATES);
    press(&mut h, &[Accept]);
    snap(&mut h, "34-nix-update");
    press(&mut h, &[Back]);
    h.state_mut().ask_to_join();
    settle(&mut h, 5);
    snap(&mut h, "35-nix-join");
    press(&mut h, &[Accept]);
    h.state_mut().to_tab(INSTALLED);
    settle(&mut h, 10);
    press(&mut h, &[Up, Up, Accept]);
    assert!(h.state().ask.is_some());
    snap(&mut h, "36-nix-back");
}

/// The tidying for real, only in a throwaway virtual machine: everything
/// that is offered goes. cargo test real_clean -- --ignored --nocapture
#[test]
#[ignore]
fn real_clean() {
    assert!(std::path::Path::new("/etc/lavka-vm").exists(), "only in the virtual machine");
    crate::i18n::set_ru(true);
    let mut a = App::new(egui::Context::default());
    let wait = |a: &mut App, done: &dyn Fn(&App) -> bool| {
        let t = std::time::Instant::now();
        let mut last = String::new();
        while !done(a) {
            a.pump();
            if let Some(State::Going(s)) = a.jobs.last().map(|j| &j.state) {
                let s = format!("{:?} {}", s.stage, s.note.split(':').next().unwrap_or(""));
                if s != last {
                    println!("  {s}");
                    last = s;
                }
            }
            assert!(t.elapsed() < Duration::from_secs(200), "waited too long");
            std::thread::sleep(Duration::from_millis(5));
        }
        println!("{:?}, {:?}", t.elapsed(), a.note.as_ref().map(|n| &n.0));
    };
    wait(&mut a, &|a| a.stores.is_some());
    a.to_tab(INSTALLED);
    let look = |a: &mut App| {
        wait(a, &|a| a.junk.is_some());
        for j in a.junk.as_ref().unwrap() {
            println!("  [{}] {:?} {} | {} | {}", if j.on { "x" } else { " " }, j.source, j.name, j.note, j.bytes);
        }
    };
    a.press_head(a.heads().len() - 1);
    look(&mut a);
    if a.junk.as_ref().unwrap().iter().any(|j| !j.on) {
        a.mark_all();
    }
    a.ask_clean();
    wait(&mut a, &|a| a.ask.as_ref().is_some_and(|q| !q.wait));
    println!("{}", a.ask.as_ref().unwrap().text);
    a.answer(Some(true));
    assert_eq!(a.tab, WORK);
    wait(&mut a, &|a| a.idle());
    println!("{:?}", a.jobs);
    assert!(a.jobs.iter().all(|j| j.state == State::Done));
    a.pump();
    look(&mut a);
    assert!(!a.junk.as_ref().unwrap().iter().any(|j| j.on), "nothing is left to remove");
}

/// Pictures for the README, with a made-up list of what is installed:
/// LAVKA_SHOTS=docs cargo test readme -- --ignored
#[test]
#[ignore]
fn readme() {
    use crate::app::{Installed, Msg};
    use crate::catalog::Source;
    unsafe {
        std::env::set_var("LAVKA_DRY_RUN", "1");
        std::env::set_var("LAVKA_NO_GAMEPAD", "1");
    }
    crate::i18n::set_ru(false);
    let mut h: H = Harness::builder().with_size([1280.0, 800.0]).with_step_dt(0.05).wgpu().build_eframe(|cc| {
        crate::fonts::install(&cc.egui_ctx);
        App::new(cc.egui_ctx.clone())
    });
    while h.state().cat.is_none() || h.state().checking > 0 || h.state().installed.len() < 2 || h.state().aur.is_none() {
        settle(&mut h, 5);
    }
    settle(&mut h, 40);
    let a = h.state_mut();
    let own = |names: &[&str]| names.iter().map(|n| (n.to_string(), Installed { chosen: true, system: true, version: "1.0".into(), ..Default::default() })).collect();
    a.hear(Msg::Installed(Source::Pacman, own(&["steam", "firefox", "vlc"])));
    a.hear(Msg::Installed(Source::Flatpak, own(&["com.usebottles.bottles"])));
    a.hear(Msg::Updates(Some(vec![])));
    a.hear(Msg::News(Some(vec![])));
    a.hear(Msg::AurNews(vec![]));
    a.by_pad = true;
    a.note = None;
    snap(&mut h, "home");
    let id = h.state().shelves[4].iter().find(|i| i.contains("krita") || i.contains("kdenlive") || i.contains("obs")).cloned().unwrap_or_else(|| h.state().shelves[4][0].clone());
    h.state_mut().open(&id);
    settle(&mut h, 120);
    snap(&mut h, "page");
}

/// The system's own update with too little room in /tmp, only in a throwaway
/// virtual machine: cargo test real_boot -- --ignored --nocapture
#[test]
#[ignore]
fn real_boot() {
    assert!(std::path::Path::new("/etc/lavka-vm").exists(), "only in the virtual machine");
    crate::i18n::set_ru(true);
    let mut a = App::new(egui::Context::default());
    let wait = |a: &mut App, done: &dyn Fn(&App) -> bool| {
        let t = std::time::Instant::now();
        while !done(a) {
            a.pump();
            assert!(t.elapsed() < Duration::from_secs(500), "waited too long");
            std::thread::sleep(Duration::from_millis(10));
        }
        println!("{:?}, {:?}", t.elapsed(), a.note.as_ref().map(|n| &n.0));
    };
    let asked = |a: &App| println!("ASK {:?}", a.ask.as_ref().map(|q| (&q.title, &q.text, &q.warn)));
    wait(&mut a, &|a| a.stores.is_some() && a.cat.is_some() && a.checking == 0 && !a.news.is_empty());
    println!("{} newer", a.news.len());
    a.ask = None;
    a.ask_updates();
    asked(&a);
    a.answer(Some(true));
    wait(&mut a, &|a| a.idle() && !a.jobs.is_empty());
    println!("{:?}", a.jobs.last().map(|j| (&j.id, &j.state)));
    if a.ask.is_some() {
        asked(&a);
        // Another start of Lavka asks the same.
        let mut b = App::new(egui::Context::default());
        wait(&mut b, &|a| a.ask.is_some());
        a.answer(Some(true));
        wait(&mut a, &|a| a.idle());
        println!("{:?}", a.jobs.last().map(|j| (&j.id, &j.state)));
    }
    println!("broken: {:?}", crate::boot::broken());
}
