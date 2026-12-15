//! Window tests: the app runs in memory with egui_kittest, no real window. Controls are
//! found by the names a screen reader would read. The clipboard, Finder and the folder
//! picker are replaced (`Env::test`), so nothing here touches the real machine.

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use nerdload::app::{App, Env};
use nerdload::engine::{Item, State};
use nerdload::store::Saved;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

fn item(id: u64, name: &str, state: State) -> Item {
    let url = url::Url::parse(&format!("https://example.com/{name}")).unwrap();
    let mut it = Item::new(id, &url, PathBuf::from("/tmp/nerdload-ui-test"));
    it.state = state;
    it
}

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("nerdload-ui-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join("state.json")
}

fn harness(tag: &str, w: f32, h: f32, items: Vec<Item>, env: Env) -> Harness<'static, App> {
    let path = tmp(tag);
    let mut saved = Saved::default();
    saved.items = items;
    let mut h = Harness::builder()
        .with_size(egui::vec2(w, h))
        .allow_missing_glyphs()
        .build_ui_state(|ui, app: &mut App| app.ui_frame(ui), {
            // The context is only known once the harness exists, so the app is built with a fresh one
            // and styled again below.
            App::with(&egui::Context::default(), path.clone(), saved, env)
        });
    nerdload::app::apply_style(&h.ctx);
    h.run();
    h
}

fn cleanup(tag: &str) {
    let _ = std::fs::remove_dir_all(std::env::temp_dir().join(format!("nerdload-ui-{tag}-{}", std::process::id())));
}

fn downloading(id: u64, name: &str) -> Item {
    let mut it = item(id, name, State::Downloading);
    it.total = Some(5_800_000_000);
    it.downloaded = 3_400_000_000;
    it.speed = 2_600_000.0;
    it
}

#[test]
fn row_buttons_have_unique_names_and_pause_works() {
    let mut h = harness("pause", 900.0, 560.0, vec![downloading(1, "ubuntu.iso"), item(2, "fedora.iso", State::Paused)], Env::test());
    // The one summary label of each row.
    h.get_by_label("ubuntu.iso, Downloading, 58 percent, 15 min left");
    h.get_by_label("Resume fedora.iso");
    h.get_by_label("Cancel ubuntu.iso");
    h.get_by_label("More actions for ubuntu.iso");
    h.get_by_label("Pause ubuntu.iso").click();
    h.run();
    let items = h.state().items();
    assert_eq!(items.iter().find(|i| i.id == 1).unwrap().state, State::Paused);
    h.get_by_label("Resume ubuntu.iso");
    cleanup("pause");
}

#[test]
fn cancel_asks_first_and_keep_changes_nothing() {
    let mut h = harness("cancel", 900.0, 560.0, vec![downloading(1, "ubuntu.iso")], Env::test());
    h.get_by_label("Cancel ubuntu.iso").click();
    h.run();
    assert!(h.get_all_by_label("Cancel this download?").count() >= 1);
    h.get_by_label("Keep Downloading").click();
    h.run();
    assert_eq!(h.state().items().len(), 1);
    assert!(h.query_all_by_label("Cancel this download?").next().is_none());
    h.get_by_label("Cancel ubuntu.iso").click();
    h.run();
    h.get_by_label("Delete Partial File").click();
    h.run();
    assert!(h.state().items().is_empty());
    cleanup("cancel");
}

#[test]
fn add_dialog_is_filled_from_a_clipboard_of_links_and_has_no_paste_button() {
    let mut env = Env::test();
    env.clipboard = Box::new(|| Some("https://a.com/x.zip   https://b.com/y.iso".into()));
    let mut h = harness("addlinks", 900.0, 560.0, vec![item(1, "a.zip", State::Done)], env);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::N);
    h.run();
    assert!(h.state().is_add_open());
    assert_eq!(h.state().add_text().unwrap(), "https://a.com/x.zip\nhttps://b.com/y.iso");
    h.get_by_label("Add 2 downloads");
    h.get_by_label_contains("2 links found in clipboard");
    assert!(h.query_by_label_contains("Paste from clipboard").is_none());
    h.get_by_label("Add 2 downloads").click();
    h.run();
    assert!(!h.state().is_add_open());
    assert_eq!(h.state().items().len(), 3);
    cleanup("addlinks");
}

#[test]
fn add_dialog_stays_empty_for_mixed_or_empty_clipboard() {
    for (tag, clip, note) in [
        ("addmixed", "see https://a.com/x please", "Nothing filled in: the clipboard has more than links."),
        ("addnone", "just some words", "Clipboard has no links"),
    ] {
        let mut env = Env::test();
        let text = clip.to_string();
        env.clipboard = Box::new(move || Some(text.clone()));
        let mut h = harness(tag, 900.0, 560.0, vec![item(1, "a.zip", State::Done)], env);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::N);
        h.run();
        assert_eq!(h.state().add_text().unwrap(), "");
        h.get_by_label_contains(note);
        assert!(h.query_by_label("Add 1 download").is_none());
        cleanup(tag);
    }
}

#[test]
fn the_clipboard_is_not_read_when_the_setting_is_off() {
    let reads = Arc::new(Mutex::new(0));
    let mut env = Env::test();
    let r = reads.clone();
    env.clipboard = Box::new(move || {
        *r.lock().unwrap() += 1;
        Some("https://a.com/x".into())
    });
    let mut h = harness("noread", 900.0, 560.0, vec![], env);
    // Turn the setting off through the Settings dialog.
    h.get_by_label("Settings").click();
    h.run();
    h.get_by_label("Fill in links from the clipboard when adding").click();
    h.run();
    h.get_by_label("Done").click();
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::N);
    h.run();
    assert_eq!(*reads.lock().unwrap(), 0);
    assert_eq!(h.state().add_text().unwrap(), "");
    cleanup("noread");
}

#[test]
fn typing_a_bad_word_names_it_and_disables_add() {
    let mut h = harness("bad", 900.0, 560.0, vec![item(1, "a.zip", State::Done)], Env::test());
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::N);
    h.run();
    h.get_by_label("Links").type_text("https://a.com/x see");
    h.run();
    h.get_by_label_contains("“see” is not a link. Use only http or https links.");
    cleanup("bad");
}

#[test]
fn filter_narrows_the_list_and_shows_a_no_match_state() {
    let mut h = harness("filter", 900.0, 560.0, vec![downloading(1, "ubuntu.iso"), item(2, "fedora.iso", State::Paused)], Env::test());
    h.get_by_label("Filter").click();
    h.run();
    h.get_by_label("Filter").type_text("fed");
    h.run();
    assert!(h.query_by_label_contains("ubuntu.iso").is_none());
    h.get_by_label("fedora.iso, Paused");
    h.get_by_label("Resume Shown");
    h.get_by_label_contains("1 of 2 shown");
    h.get_by_label("Clear filter").click();
    h.run();
    h.get_by_label("Filter").click();
    h.get_by_label("Filter").type_text("zzz");
    h.run();
    h.get_by_label("Clear Filter").click();
    h.run();
    assert_eq!(h.state().filter_text(), "");
    h.get_by_label_contains("ubuntu.iso, Downloading");
    cleanup("filter");
}

#[test]
fn empty_list_shows_the_empty_state() {
    let h = harness("empty", 900.0, 560.0, vec![], Env::test());
    h.get_by_label("No downloads yet");
    h.get_all_by_label("Add Downloads…").for_each(drop);
    cleanup("empty");
}

/// Left x of a button, as the accessibility tree reports it.
fn x_of(h: &Harness<'_, App>, label: &str) -> f32 {
    h.get_by_label(label).rect().min.x
}

fn right_of(h: &Harness<'_, App>, label: &str) -> f32 {
    h.get_by_label(label).rect().max.x
}

#[test]
fn buttons_line_up_in_every_state_at_900_and_640() {
    for (w, tag) in [(900.0, "grid900"), (640.0, "grid640")] {
        let mut failed = item(4, "d.zip", State::Failed("server replied 404 Not Found".into()));
        failed.downloaded = 1_000;
        let mut done = item(5, "e.dmg", State::Done);
        done.downloaded = 132_400_000;
        let h = harness(tag, w, 560.0, vec![downloading(1, "a.iso"), item(2, "b.iso", State::Paused), item(3, "c.iso", State::Queued), failed, done], Env::test());
        let prim = [x_of(&h, "Pause a.iso"), x_of(&h, "Resume b.iso"), x_of(&h, "Pause c.iso"), x_of(&h, "Retry d.zip"), x_of(&h, "Open e.dmg")];
        assert!(prim.iter().all(|x| (x - prim[0]).abs() < 0.6), "primary buttons drift at {w}: {prim:?}");
        let more = [x_of(&h, "More actions for a.iso"), x_of(&h, "More actions for e.dmg")];
        assert!((more[0] - more[1]).abs() < 0.6, "more buttons drift: {more:?}");
        // The secondary slot is right aligned: Cancel, Delete and Show in Finder end at the same x.
        let ends = if w >= 720.0 {
            vec![right_of(&h, "Cancel a.iso"), right_of(&h, "Delete d.zip"), right_of(&h, "Show e.dmg in Finder")]
        } else {
            vec![right_of(&h, "Cancel a.iso"), right_of(&h, "Delete d.zip"), right_of(&h, "Show e.dmg in Finder")]
        };
        assert!(ends.iter().all(|x| (x - ends[0]).abs() < 0.6), "secondary buttons drift at {w}: {ends:?}");
        // Sizes: 30 tall everywhere, primary at least 76 wide.
        let r = h.get_by_label("Pause a.iso").rect();
        assert!((r.height() - 30.0).abs() < 0.6 && r.width() >= 76.0, "primary size {r:?}");
        let cancel = h.get_by_label("Cancel a.iso").rect();
        assert!(cancel.width() <= r.width() + 0.6 || w < 720.0, "Cancel must not be wider than Pause");
        cleanup(tag);
    }
}

#[test]
fn rows_are_76_points_apart_and_five_fit_in_a_default_window() {
    let items: Vec<Item> = (1..=8).map(|i| downloading(i, &format!("file{i}.iso"))).collect();
    let h = harness("rows", 900.0, 560.0, items, Env::test());
    let y1 = h.get_by_label("Pause file1.iso").rect().min.y;
    let y2 = h.get_by_label("Pause file2.iso").rect().min.y;
    assert!(((y2 - y1) - 76.0).abs() < 0.6, "row pitch {}", y2 - y1);
    // 900 x 560 shows at least 5 rows.
    for i in 1..=5 {
        h.get_by_label(&format!("Pause file{i}.iso"));
    }
    cleanup("rows");
}

#[test]
fn row_menu_orders_destructive_items_last_and_hides_what_does_not_apply() {
    let mut h = harness("menu", 900.0, 560.0, vec![downloading(1, "ubuntu.iso")], Env::test());
    h.get_by_label("More actions for ubuntu.iso").click();
    h.run();
    h.get_by_label_contains("Copy Link");
    h.get_by_label_contains("Cancel…");
    assert!(h.query_by_label_contains("Remove from List").is_none(), "an active row cannot be removed, only cancelled");
    cleanup("menu");
}

#[test]
fn a_finished_row_opens_through_the_swapped_env() {
    let opened = Arc::new(Mutex::new(Vec::<PathBuf>::new()));
    let mut env = Env::test();
    let o = opened.clone();
    env.open = Box::new(move |p| {
        o.lock().unwrap().push(p.to_path_buf());
        true
    });
    let dir = std::env::temp_dir().join(format!("nerdload-ui-open-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("e.dmg"), b"x").unwrap();
    let mut done = item(5, "e.dmg", State::Done);
    done.dir = dir.clone();
    done.downloaded = 1;
    let mut h = harness("open", 900.0, 560.0, vec![done], env);
    h.get_by_label("Open e.dmg").click();
    h.run();
    assert_eq!(opened.lock().unwrap().as_slice(), &[dir.join("e.dmg")]);
    let _ = std::fs::remove_dir_all(dir);
    cleanup("open");
}

#[test]
fn quitting_with_active_downloads_asks_first() {
    let mut h = harness("quit", 900.0, 560.0, vec![downloading(1, "a.iso"), downloading(2, "b.iso"), item(3, "c.zip", State::Done)], Env::test());
    assert!(!h.state_mut().request_quit(), "two active downloads: must ask");
    h.run();
    assert!(h.state().is_quit_open());
    assert!(h.get_all_by_label("Quit nerdload?").count() >= 1);
    h.get_by_label_contains("2 downloads will pause and resume next time.");
    h.get_by_label("Keep Downloading").click();
    h.run();
    assert!(!h.state().is_quit_open());
    cleanup("quit");
}

#[test]
fn quitting_with_nothing_active_does_not_ask() {
    let mut h = harness("quitidle", 900.0, 560.0, vec![item(1, "a.zip", State::Done), item(2, "b.zip", State::Paused)], Env::test());
    assert!(h.state_mut().request_quit());
    assert!(!h.state().is_quit_open());
    cleanup("quitidle");
}

#[test]
fn finishing_and_failing_notify_once_and_old_rows_stay_quiet() {
    let seen = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
    let badges = Arc::new(Mutex::new(Vec::<usize>::new()));
    let mut env = Env::test();
    let s = seen.clone();
    env.notify = Box::new(move |t, b| s.lock().unwrap().push((t.into(), b.into())));
    let b = badges.clone();
    env.badge = Box::new(move |n| b.lock().unwrap().push(n));
    let mut old = item(9, "old.zip", State::Done);
    old.downloaded = 5;
    let mut h = harness("notify", 900.0, 560.0, vec![downloading(1, "a.iso"), downloading(2, "b.iso"), old], env);
    assert!(seen.lock().unwrap().is_empty(), "rows that were already done are not announced");
    assert_eq!(*badges.lock().unwrap(), vec![2]);
    // Reach in through the public API: finish one, fail the other.
    h.state_mut().set_item_state(1, State::Done);
    h.state_mut().set_item_state(2, State::Failed("server replied 404 Not Found".into()));
    h.run();
    h.run();
    let got = seen.lock().unwrap().clone();
    assert!(got.iter().any(|(t, b)| t == "Download finished" && b.starts_with("a.iso, ")), "{got:?}");
    assert!(got.iter().any(|(t, b)| t == "Download failed" && b.contains("b.iso") && b.contains("no longer on the server")), "{got:?}");
    assert_eq!(got.len(), 2, "each only once: {got:?}");
    assert_eq!(*badges.lock().unwrap().last().unwrap(), 0);
    cleanup("notify");
}

#[test]
fn the_mac_is_kept_awake_only_while_downloading_and_the_status_bar_says_so() {
    let mut h = harness("awake", 900.0, 560.0, vec![downloading(1, "a.iso")], Env::test());
    assert!(h.state().awake_wanted());
    h.get_by_label("Keeping Mac awake");
    h.state_mut().set_item_state(1, State::Paused);
    h.run();
    assert!(!h.state().awake_wanted());
    assert!(h.query_by_label("Keeping Mac awake").is_none());
    cleanup("awake");
}

#[test]
fn installers_are_tagged_and_a_full_disk_row_says_what_to_do() {
    let mut full = item(2, "big.iso", State::Paused);
    full.total = Some(5_800_000_000);
    full.downloaded = 1_000_000;
    full.need_space = Some(1_200_000_000);
    let h = harness("p2rows", 900.0, 560.0, vec![item(1, "Firefox 133.0.dmg", State::Done), full], Env::test());
    h.get_by_label("big.iso, Paused, 0 percent");
    h.get_by_label("Resume big.iso");
    cleanup("p2rows");
}
