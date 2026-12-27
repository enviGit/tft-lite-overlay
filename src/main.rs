// No console window next to the overlay in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(windows))]
compile_error!("tft-lite-overlay supports Windows only");

mod bench;
mod board;
mod capture;
mod hotkey;
mod icons;
mod lang;
mod model;
mod ocr;
mod sources;
mod store;
mod suggest;
mod ui;

use eframe::egui::{ViewportBuilder, vec2};

fn main() -> eframe::Result {
    let tab = ui::Tab::from_args(std::env::args().skip(1));
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
        .expect("the bundled icon is a valid PNG");
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title(capture::WINDOW_TITLE)
            .with_icon(icon)
            // Wide enough for all 16 champions of cost 3 in one row.
            .with_inner_size(vec2(530.0, 620.0))
            .with_min_inner_size(vec2(380.0, 300.0))
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top(),
        ..Default::default()
    };
    eframe::run_native(
        "tft-lite-overlay",
        options,
        Box::new(move |cc| Ok(Box::new(ui::App::new(cc, store::Store::load(), tab)))),
    )
}
