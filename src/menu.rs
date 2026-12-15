//! The native macOS menu bar. Every command is also reachable in the window; the menu
//! lists them with their shortcuts and routes them to the same jobs.
//!
//! Keys that act while text is being typed (Space, Backspace, the arrows, ⌘C and ⌘V) are
//! left out on purpose: a menu key equivalent would be swallowed before the text field
//! sees it. Those keys stay handled inside the window.

use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAction {
    AddDownloads,
    Settings,
    Filter,
    ShowInFinder,
    PauseAll,
    ResumeAll,
    RedownloadMissing,
    Quit,
}

static PENDING: Mutex<Vec<MenuAction>> = Mutex::new(Vec::new());

/// For tests: choose a menu command as if it came from the menu bar.
pub fn push_for_test(a: MenuAction) {
    PENDING.lock().unwrap_or_else(|e| e.into_inner()).push(a);
}

/// Menu commands chosen since the last call.
pub fn drain() -> Vec<MenuAction> {
    std::mem::take(&mut *PENDING.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Keeps the menu alive for as long as the app runs.
pub struct MenuBar {
    #[cfg(target_os = "macos")]
    _menu: muda::Menu,
}

#[cfg(target_os = "macos")]
pub fn install(on_event: impl Fn() + Send + Sync + 'static) -> Option<MenuBar> {
    use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu, accelerator::Accelerator};
    use std::sync::Arc;

    let item = |id: &str, text: &str, accel: Option<&str>| {
        MenuItem::with_id(id, text, true, accel.and_then(|a| a.parse::<Accelerator>().ok()))
    };
    let sep = PredefinedMenuItem::separator;
    let settings = item("settings", "Settings…", Some("cmd+,"));
    let quit = item("quit", "Quit nerdload", Some("cmd+q"));
    let add = item("add", "Add Downloads…", Some("cmd+n"));
    let filter = item("filter", "Filter", Some("cmd+f"));
    let reveal = item("reveal", "Show in Finder", Some("shift+cmd+r"));
    let pause_all = item("pause_all", "Pause All", Some("shift+cmd+p"));
    let resume_all = item("resume_all", "Resume All", Some("shift+cmd+u"));
    let redownload_missing = item("redownload_missing", "Redownload Missing Files", None);

    let menu = Menu::new();
    let app = Submenu::with_items(
        "nerdload",
        true,
        &[
            &PredefinedMenuItem::about(None, None),
            &sep(),
            &settings,
            &sep(),
            &PredefinedMenuItem::hide(None),
            &PredefinedMenuItem::hide_others(None),
            &PredefinedMenuItem::show_all(None),
            &sep(),
            &quit,
        ],
    )
    .ok()?;
    let file = Submenu::with_items("File", true, &[&add, &sep(), &PredefinedMenuItem::close_window(None)]).ok()?;
    let view = Submenu::with_items("View", true, &[&filter]).ok()?;
    let download = Submenu::with_items("Download", true, &[&reveal, &sep(), &pause_all, &resume_all, &sep(), &redownload_missing]).ok()?;
    let window = Submenu::with_items("Window", true, &[&PredefinedMenuItem::minimize(None), &PredefinedMenuItem::maximize(None)]).ok()?;
    menu.append_items(&[&app, &file, &view, &download, &window]).ok()?;
    menu.init_for_nsapp();
    window.set_as_windows_menu_for_nsapp();

    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
        let action = match e.id().0.as_str() {
            "settings" => MenuAction::Settings,
            "quit" => MenuAction::Quit,
            "add" => MenuAction::AddDownloads,
            "filter" => MenuAction::Filter,
            "reveal" => MenuAction::ShowInFinder,
            "pause_all" => MenuAction::PauseAll,
            "resume_all" => MenuAction::ResumeAll,
            "redownload_missing" => MenuAction::RedownloadMissing,
            _ => return,
        };
        PENDING.lock().unwrap_or_else(|e| e.into_inner()).push(action);
        on_event();
    })));
    Some(MenuBar { _menu: menu })
}

#[cfg(not(target_os = "macos"))]
pub fn install(_on_event: impl Fn() + Send + Sync + 'static) -> Option<MenuBar> {
    None
}
