//! Lavka: a store of programs for a gamepad, a keyboard and a mouse alike.

mod app;
mod aur;
mod boot;
mod catalog;
mod clean;
mod config;
mod desktop;
mod flatpak;
mod fonts;
mod i18n;
mod images;
#[allow(dead_code)]
mod input;
#[allow(dead_code)]
mod keyboard;
mod nix;
mod osk;
mod pacman;
mod picks;
mod search;
mod shell_keys;
#[cfg(test)]
mod shots;
mod ui;
mod work;

fn main() -> eframe::Result {
    config::Config::load().apply();
    osk::choose_layouts();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Lavka")
            .with_app_id("lavka")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([560.0, 400.0]),
        // No waiting for the display: on Wayland a window that is not seen
        // gets no frame callbacks, the wait never ended and the desktop took
        // Lavka for hung. Frames are paced in App::ui.
        glow_options: eframe::egui_glow::GlowConfiguration { vsync: false, ..Default::default() },
        ..Default::default()
    };
    eframe::run_native(
        "lavka",
        options,
        Box::new(|cc| {
            fonts::install(&cc.egui_ctx);
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            Ok(Box::new(app::App::new(cc.egui_ctx.clone())))
        }),
    )
}
