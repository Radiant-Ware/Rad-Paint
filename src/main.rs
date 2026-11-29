use std::path::PathBuf;
use std::sync::Arc;

use rad_paint::{PaintApp, app_icon};

fn main() -> eframe::Result {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    let initial_path = std::env::args_os().nth(1).map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Rad Paint")
            .with_inner_size([1280.0, 880.0])
            .with_min_inner_size([900.0, 620.0])
            .with_icon(Arc::new(app_icon())),
        centered: true,
        ..Default::default()
    };

    eframe::run_native(
        "Rad Paint",
        options,
        Box::new(move |cc| Ok(Box::new(PaintApp::new(cc, initial_path)))),
    )
}
