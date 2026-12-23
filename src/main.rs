#![cfg_attr(windows, windows_subsystem = "windows")]
//! Chromabi: a Mabinogi dye helper.

mod gui {
    pub mod app;
    pub mod demo;
    pub mod runner;
    pub mod theme;
}

use eframe::egui;

fn native_options() -> eframe::NativeOptions {
    let icon = image::load_from_memory(include_bytes!("../assets/icon.png"))
        .ok()
        .map(|i| {
            let rgba = i.into_rgba8();
            egui::IconData {
                width: rgba.width(),
                height: rgba.height(),
                rgba: rgba.into_raw(),
            }
        });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Chromabi")
        .with_inner_size([600., 780.])
        .with_min_inner_size([520., 560.]);
    if let Some(icon) = icon {
        viewport = viewport.with_icon(icon);
    }
    eframe::NativeOptions {
        viewport,
        #[cfg(windows)]
        renderer: eframe::Renderer::Wgpu,
        #[cfg(not(windows))]
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    }
}

fn main() -> eframe::Result {
    #[cfg(windows)]
    chromabi::win::init_dpi();
    let mut options = gui::app::Options::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--e2e-demo" => options.e2e_report = args.next().map(Into::into),
            "--capture" => options.capture_dir = args.next().map(Into::into),
            _ => {}
        }
    }
    let result = eframe::run_native(
        "Chromabi",
        native_options(),
        Box::new(move |cc| Ok(Box::new(gui::app::App::new(cc, options)))),
    );
    #[cfg(windows)]
    if let Err(e) = &result {
        chromabi::win::show_error(&format!("Chromabi couldn't start: {e}"));
    }
    result
}
