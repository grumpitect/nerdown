mod app;

fn main() -> eframe::Result {
    app::mark_start();
    // One window at a time: a second start exits at once, the running app picks up the inbox.
    let Some(_instance) = nerdload::inbox::try_lock_app() else { return Ok(()) };
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("nerdload")
            .with_inner_size([900.0, 560.0])
            .with_min_inner_size([640.0, 400.0]),
        persist_window: true,
        ..Default::default()
    };
    eframe::run_native(
        "nerdload",
        options,
        Box::new(|cc| Ok(app::start(cc))),
    )
}
