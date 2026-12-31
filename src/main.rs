// No console window next to the overlay in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(windows))]
compile_error!("tft-lite-overlay supports Windows only");

mod art;
mod bench;
mod board;
mod capture;
mod coach;
mod frame;
mod hints;
mod hotkey;
mod hud;
mod icons;
mod lang;
mod marks;
mod model;
mod ocr;
mod odds;
mod preview;
mod sources;
mod store;
mod suggest;
mod trainer;
mod ui;
mod update;

use eframe::egui::{ViewportBuilder, vec2};

fn main() -> eframe::Result {
    let tab = ui::Tab::from_args(std::env::args().skip(1));
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
        .expect("the bundled icon is a valid PNG");
    let store = store::Store::load();
    let place = store.settings.window;
    // The start screen is small; anything to browse opens the large window.
    let (size, smallest) = if tab.is_large() {
        let size = place.size.map_or(ui::SIZE, |[width, height]| {
            vec2(width, height).max(ui::MIN_SIZE)
        });
        (size, ui::MIN_SIZE)
    } else {
        (ui::NOW_SIZE, ui::NOW_MIN)
    };
    let mut viewport = ViewportBuilder::default();
    if let Some(corner) = place.full.filter(|at| capture::on_a_screen(*at)) {
        viewport = viewport.with_position(corner);
    }
    let options = eframe::NativeOptions {
        viewport: viewport
            .with_title(capture::WINDOW_TITLE)
            .with_icon(icon)
            .with_inner_size(size)
            .with_min_inner_size(smallest)
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top(),
        ..Default::default()
    };
    let closed = eframe::run_native(
        "tft-lite-overlay",
        options,
        Box::new(move |cc| Ok(Box::new(ui::App::new(cc, store, tab)))),
    );
    update::restart();
    closed
}
