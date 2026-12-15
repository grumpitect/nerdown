use nerdown::app;

fn main() -> eframe::Result {
    app::mark_start();
    // One window at a time: a second start exits at once, the running app picks up the inbox.
    let Some(_instance) = nerdown::inbox::try_lock_app() else { return Ok(()) };
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Nerdown")
            .with_icon(app_icon())
            .with_fullsize_content_view(true)
            .with_title_shown(false)
            .with_titlebar_shown(false)
            .with_inner_size([900.0, 700.0])
            .with_min_inner_size([640.0, 400.0]),
        persist_window: true,
        ..Default::default()
    };
    eframe::run_native(
        "Nerdown",
        options,
        Box::new(|cc| Ok(app::start(cc))),
    )
}

/// The window and Dock icon. Without this eframe puts its own default icon over the bundle's.
fn app_icon() -> eframe::egui::IconData {
    let (rgba, width, height) = nerdown::dock::decode_png(include_bytes!("../assets/icon-256.png"));
    eframe::egui::IconData { rgba, width, height }
}
