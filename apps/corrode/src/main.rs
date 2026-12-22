//! Corrode: a small native window onto the Codex app-server.
//!
//! Two threads:
//! - the main thread runs the egui window (`app.rs`); GUI toolkits want the
//!   main thread, macOS insists on it,
//! - a background thread runs a tokio runtime that talks to the app-server
//!   (`backend.rs`).

mod app;
mod backend;
mod codex_path;
mod fonts;
mod ghost_ui;
mod icons;
mod markdown;
mod theme;
mod widgets;

use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Corrode")
            .with_inner_size([1100.0, 760.0])
            .with_min_inner_size([640.0, 420.0])
            // The ghost is the app icon, in the Dock too.
            .with_icon(std::sync::Arc::new(ghost_ui::icon())),
        // Show each frame as soon as it's ready instead of queueing two:
        // scrolling follows the fingers one frame sooner.
        wgpu_options: eframe::egui_wgpu::WgpuConfiguration {
            surface: eframe::egui_wgpu::SurfaceConfig::LOW_LATENCY,
            ..Default::default()
        },
        ..Default::default()
    };
    eframe::run_native(
        "Corrode",
        options,
        // Runs once the window exists. `cc.egui_ctx` is a handle the
        // background thread uses to ask for a redraw.
        Box::new(|cc| Ok(Box::new(app::CorrodeApp::new(cc.egui_ctx.clone())))),
    )
}
