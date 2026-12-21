// FluxTunnel Desktop — native desktop client (pure Rust, egui/eframe; no WebView).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;

mod app;
mod engine;
mod net;
mod state;
mod sysproxy;
mod theme;

fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "han-regular".to_owned(),
        egui::FontData::from_static(include_bytes!("../assets/SourceHanSansCN-Regular.otf")),
    );
    fonts.font_data.insert(
        "han-bold".to_owned(),
        egui::FontData::from_static(include_bytes!("../assets/SourceHanSansCN-Bold.otf")),
    );
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, "han-regular".to_owned());
    fonts
        .families
        .entry(egui::FontFamily::Monospace)
        .or_default()
        .push("han-regular".to_owned());
    let bold = fonts
        .families
        .entry(egui::FontFamily::Name("bold".into()))
        .or_default();
    bold.insert(0, "han-bold".to_owned());
    bold.push("han-regular".to_owned());
    ctx.set_fonts(fonts);
}

fn load_icon() -> egui::IconData {
    let fallback = egui::IconData {
        rgba: vec![255; 4],
        width: 1,
        height: 1,
    };
    let Ok(img) = image::load_from_memory(include_bytes!("../assets/icon.png")) else {
        return fallback;
    };
    let img = img.to_rgba8();
    let (width, height) = img.dimensions();
    egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1020.0, 700.0])
            .with_min_inner_size([900.0, 600.0])
            .with_title(format!("FluxTunnel v{}", state::APP_VERSION))
            .with_app_id("flux-desktop")
            .with_icon(load_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "FluxTunnel",
        options,
        Box::new(|cc| {
            setup_fonts(&cc.egui_ctx);
            Ok(Box::new(app::FluxApp::new(cc)))
        }),
    )
}