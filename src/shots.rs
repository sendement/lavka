//! Walks through the real program with buttons, drawn off the screen, and
//! keeps pictures: LAVKA_SHOTS=dir cargo test walk -- --ignored --nocapture

use std::path::PathBuf;
use std::time::Duration;

use egui_kittest::Harness;

use crate::app::{App, BASKET, HOME, INSTALLED, Line, SEARCH, State, View};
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
    let (one, two) = (new(&h, 0), new(&h, 2));
    press(&mut h, &vec![Right; one]);
    press(&mut h, &[Select, Down, Down]);
    press(&mut h, &vec![Right; two]);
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
    press(&mut h, &[Right; 20]);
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
    press(&mut h, &[Back, Back]);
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
    // Updating everything is asked about first.
    if !h.state().news.is_empty() {
        press(&mut h, &[Accept]);
        assert!(h.state().ask.is_some() && h.state().jobs.is_empty());
        snap(&mut h, "09-update");
        press(&mut h, &[Back]);
    }
    // The basket is done.
    press(&mut h, &[Menu]);
    assert_eq!((h.state().tab, h.state().lines()[0].clone()), (BASKET, Line::Apply));
    snap(&mut h, "10-basket");
    press(&mut h, &[Accept]);
    settle(&mut h, 14);
    if let Some(d) = std::env::var_os("LAVKA_SHOTS").map(PathBuf::from) {
        h.render().unwrap().save(d.join("11-going.png")).unwrap();
    }
    assert!(h.state().basket.is_empty() && h.state().jobs.len() == 2);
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
        while a.offer("pacman/visual-studio-code-bin").unwrap().source != crate::catalog::Source::Aur {
            a.press("pacman/visual-studio-code-bin", crate::app::Do::Other);
        }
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
        wait(&mut a, "build", &|a| a.idle());
        let j = a.jobs.last().unwrap().clone();
        println!("{:?}", j.state);
        if j.state == State::Done {
            wait(&mut a, "seen as installed", &|a| a.is_here(&id));
            println!("{:?} {:?}", a.buttons(&id), a.offer(&id));
        }
    }
}
