//! slater-app: the Slater window. All PDF behaviour lives in slater-core.

// A release build on Windows is a window app: no console flashes behind it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod cache;
mod find;
mod home;
mod icons;
mod log;
mod ocr_job;
mod pages;
mod panel;
mod recent;
mod settings;
mod settings_keys;
mod store;
mod tab;
mod theme;

use std::path::PathBuf;

fn main() -> eframe::Result {
    // `slater-app FILE` opens FILE at start.
    let path = std::env::args_os().nth(1).map(PathBuf::from);
    log::install_panic_hook();
    log::line(&format!("start slater {} log {}", env!("CARGO_PKG_VERSION"), log::location()));
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Slater")
            .with_icon(window_icon())
            .with_inner_size([1200.0, 800.0])
            .with_min_inner_size([640.0, 400.0]),
        ..Default::default()
    };
    eframe::run_native("Slater", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, path)))))
}

/// The window and taskbar icon: the 256 px Slater icon from branding/.
fn window_icon() -> eframe::egui::IconData {
    let bytes = include_bytes!("../../../branding/slate-256.png");
    let mut reader = png::Decoder::new(std::io::Cursor::new(&bytes[..]))
        .read_info()
        .expect("branding/slate-256.png is a valid PNG");
    let mut rgba = vec![0; reader.output_buffer_size().expect("icon size")];
    let info = reader.next_frame(&mut rgba).expect("icon decodes");
    rgba.truncate(info.buffer_size());
    eframe::egui::IconData { rgba, width: info.width, height: info.height }
}
