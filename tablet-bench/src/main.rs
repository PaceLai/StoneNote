#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod analysis;
mod app;
mod buttons;
mod experiment;
mod export;
mod input;
mod mapping;
mod sample;
mod ui;
use eframe::egui;
fn main() -> eframe::Result {
    eframe::run_native(
        "Tablet Bench",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1100., 820.])
                .with_min_inner_size([800., 660.]),
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(app::App::new(cc)?))),
    )
}
