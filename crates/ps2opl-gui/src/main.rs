#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod theme;
mod views;

use eframe::egui;

fn main() -> eframe::Result<()> {
    let icon = theme::build_window_icon();

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PS2 OPL Server v2.0 — UDPFS & SMBv1 para PlayStation 2 · by Vlaeminck")
            .with_inner_size([1180.0, 790.0])
            .with_min_inner_size([960.0, 660.0])
            .with_icon(icon),
        ..Default::default()
    };

    eframe::run_native(
        "PS2 OPL Server",
        native_options,
        Box::new(|cc| {
            theme::apply_ps2_dark_theme(&cc.egui_ctx);
            Ok(Box::new(app::Ps2OplApp::new()))
        }),
    )
}
