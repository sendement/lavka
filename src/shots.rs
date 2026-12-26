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
        if h.state().cat.is_some() && !h.state().installed.is_empty() {
            break;
        }
    }
    assert!(h.state().cat.is_some(), "this machine has no catalogue");
    snap(&mut h, "01-home");
    // Two into the basket, one opened.
    press(&mut h, &[Right, Select, Down, Down, Right, Right, Select]);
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
    snap(&mut h, "20-empty");
    assert!(h.state().shelves.iter().all(Vec::is_empty) && h.state().flatpak == Some(true));
    press(&mut h, &[Accept]);
    let t = std::time::Instant::now();
    while !h.state().idle() && t.elapsed() < Duration::from_secs(80) {
        settle(&mut h, 5);
    }
    println!("catalogue in {:?}: {:?}", t.elapsed(), h.state().fetch_error);
    snap(&mut h, "21-filled");
    assert!(h.state().cat.as_ref().unwrap().all.len() > 1000);
}
