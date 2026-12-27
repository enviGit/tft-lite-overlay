// No console window next to the overlay in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(windows))]
compile_error!("tft-lite-overlay supports Windows only");

mod capture;
mod hotkey;
mod model;
mod ocr;
mod store;
mod ui;

use eframe::egui::{ViewportBuilder, vec2};

fn main() -> eframe::Result {
    let tab = ui::Tab::from_args(std::env::args().skip(1));
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("TFT Lite Overlay")
            .with_inner_size(vec2(440.0, 600.0))
            .with_min_inner_size(vec2(380.0, 300.0))
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top(),
        ..Default::default()
    };
    eframe::run_native(
        "tft-lite-overlay",
        options,
        Box::new(move |cc| {
            Ok(Box::new(ui::App::new(
                &cc.egui_ctx,
                store::Store::load(),
                tab,
            )))
        }),
    )
}
