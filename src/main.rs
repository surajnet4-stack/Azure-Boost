#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod cleaner;
mod companion;
#[cfg(any(windows, test))]
mod gpu;
mod model;
mod platform;
#[cfg(any(windows, test))]
mod temperature;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Azure Boost")
            .with_inner_size([1000.0, 690.0])
            .with_min_inner_size([840.0, 580.0]),
        vsync: true,
        ..Default::default()
    };

    eframe::run_native(
        "Azure Boost",
        options,
        Box::new(|cc| Ok(Box::new(app::AzureBoostApp::new(cc)))),
    )
}
