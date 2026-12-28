// No console window next to the overlay in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(windows))]
compile_error!("tft-lite-overlay supports Windows only");

mod bench;
mod board;
mod capture;
mod hotkey;
mod hud;
mod icons;
mod lang;
mod model;
mod ocr;
mod odds;
mod preview;
mod sources;
mod store;
mod suggest;
mod ui;
mod update;

use eframe::egui::ViewportBuilder;

fn main() -> eframe::Result {
    let tab = ui::Tab::from_args(std::env::args().skip(1));
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
        .expect("the bundled icon is a valid PNG");
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title(capture::WINDOW_TITLE)
            .with_icon(icon)
            .with_inner_size(ui::SIZE)
            .with_min_inner_size(ui::MIN_SIZE)
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top(),
        ..Default::default()
    };
    let closed = eframe::run_native(
        "tft-lite-overlay",
        options,
        Box::new(move |cc| Ok(Box::new(ui::App::new(cc, store::Store::load(), tab)))),
    );
    update::restart();
    closed
}
