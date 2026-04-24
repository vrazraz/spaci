#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(not(feature = "dhat-profile"))]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[cfg(feature = "dhat-profile")]
#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

mod disks;
mod i18n;
mod ops;
mod scan;
mod theme;
mod ui;

use eframe::NativeOptions;

fn main() -> eframe::Result<()> {
    #[cfg(feature = "dhat-profile")]
    let _profiler = dhat::Profiler::new_heap();

    let options = NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 760.0])
            .with_min_inner_size([760.0, 520.0])
            .with_title("Spaci")
            .with_drag_and_drop(true),
        ..Default::default()
    };

    eframe::run_native(
        "Spaci",
        options,
        Box::new(|cc| Ok(Box::new(ui::SpaciApp::new(cc)))),
    )
}
