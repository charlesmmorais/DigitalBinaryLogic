//! Digital Binary Logic: a logic simulator where NAND is the only gate.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod canvas;
mod circuits;
mod demo;
mod editor;
mod menus;
mod sim_runner;
mod theme;

fn main() -> eframe::Result {
    // DBL_WINDOW=WIDTHxHEIGHT sets the initial size (handy for checking layouts).
    let size = std::env::var("DBL_WINDOW")
        .ok()
        .and_then(|v| {
            v.split_once('x')
                .and_then(|(w, h)| Some([w.parse().ok()?, h.parse().ok()?]))
        })
        .unwrap_or([1280.0, 800.0]);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Digital Binary Logic")
            .with_inner_size(size)
            .with_min_inner_size([800.0, 500.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Digital Binary Logic",
        options,
        Box::new(|cc| Ok(Box::new(app::DblApp::new(cc)))),
    )
}
