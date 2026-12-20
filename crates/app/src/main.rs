//! slater-app: the Slater window. All PDF behaviour lives in slater-core.

// A release build on Windows is a window app: no console flashes behind it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod icons;
mod theme;

use std::path::PathBuf;

fn main() -> eframe::Result {
    // `slater-app FILE` opens FILE at start.
    let path = std::env::args_os().nth(1).map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Slater")
            .with_inner_size([1200.0, 800.0])
            .with_min_inner_size([640.0, 400.0]),
        ..Default::default()
    };
    eframe::run_native("Slater", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, path)))))
}
