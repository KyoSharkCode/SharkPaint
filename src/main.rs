// Release builds on Windows run without a console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod brushes;
mod dpi_fix;
mod icons;
mod settings;
mod theme;
mod view;
mod widgets;

/// Tells Windows which app this process is, with the identifier its shortcuts
/// carry, so the window and a pinned shortcut share one button in the task bar.
#[cfg(windows)]
fn identify() {
    use windows_sys::core::w;
    use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
    // SAFETY: the identifier is a constant, NUL-terminated wide string.
    unsafe {
        SetCurrentProcessExplicitAppUserModelID(w!("KyoSumiVT.SharkPaint"));
    }
}

fn main() -> eframe::Result {
    #[cfg(windows)]
    identify();
    // Before anything is named: the first layer, the brushes of a new library.
    sharkpaint::i18n::set_language(settings::Settings::load().language.language());
    // A project path as the first argument opens it (e.g. "Abrir con" in Explorer).
    let open_path = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icons/sharkpaint.png"))
        .expect("icono incrustado válido");
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("SharkPaint")
            .with_icon(icon)
            .with_inner_size([1400.0, 900.0])
            .with_min_inner_size([800.0, 500.0]),
        ..Default::default()
    };
    eframe::run_native(
        "SharkPaint",
        options,
        Box::new(move |cc| Ok(Box::new(app::SharkPaintApp::new(cc, open_path)))),
    )
}
