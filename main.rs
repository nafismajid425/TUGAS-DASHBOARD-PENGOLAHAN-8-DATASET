#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod app;
mod components;
mod export_panel;
mod icons;
mod theme;

fn main() -> eframe::Result {
    eframe::run_native(
        "E-Nose Signal Variations",
        eframe::NativeOptions {
            viewport: eframe::egui::ViewportBuilder::default()
                .with_inner_size([1324., 700.])
                .with_min_inner_size([950., 620.]),
            ..Default::default()
        },
        Box::new(|cc| {
            theme::configure(&cc.egui_ctx);
            Ok(Box::new(app::LabApp::default()))
        }),
    )
}
