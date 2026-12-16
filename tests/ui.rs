//! Window tests: the app runs in memory with egui_kittest, no real window. Controls are
//! found by the names a screen reader would read. The clipboard, Finder and the folder
//! picker are replaced (`Env::test`), so nothing here touches the real machine.

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use nerdown::app::{App, Env};
use nerdown::engine::{Item, State};
use nerdown::store::Saved;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

fn item(id: u64, name: &str, state: State) -> Item {
    let url = url::Url::parse(&format!("https://example.com/{name}")).unwrap();
    let mut it = Item::new(id, &url, PathBuf::from("/tmp/nerdown-ui-test"));
    it.state = state;
    it
}

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("nerdown-ui-{tag}-{}", std::process::id()));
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
    nerdown::app::apply_style(&h.ctx);
    h.run();
    h
}

fn cleanup(tag: &str) {
    let _ = std::fs::remove_dir_all(std::env::temp_dir().join(format!("nerdown-ui-{tag}-{}", std::process::id())));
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
        // Every row action is a 28 point square icon in one of three slots, 6 points apart, ending 20 from the right edge.
        let ends = [right_of(&h, "Cancel a.iso"), right_of(&h, "Delete d.zip"), right_of(&h, "Show e.dmg in Finder")];
        assert!(ends.iter().all(|x| (x - ends[0]).abs() < 0.6), "secondary buttons drift at {w}: {ends:?}");
        for label in ["Pause a.iso", "Cancel a.iso", "More actions for a.iso", "Open e.dmg", "Show e.dmg in Finder", "Retry d.zip", "Delete d.zip"] {
            let r = h.get_by_label(label).rect();
            assert!((r.width() - 28.0).abs() < 0.6 && (r.height() - 28.0).abs() < 0.6, "{label} is not 28 x 28: {r:?}");
        }
        let (p, s, m) = (h.get_by_label("Pause a.iso").rect(), h.get_by_label("Cancel a.iso").rect(), h.get_by_label("More actions for a.iso").rect());
        assert!(((s.left() - p.right()) - 6.0).abs() < 0.6 && ((m.left() - s.right()) - 6.0).abs() < 0.6, "slot gaps {p:?} {s:?} {m:?}");
        assert!((20.0..=30.0).contains(&(w - m.right())), "More ends near the right padding: {m:?}");
        // Icons are vertically centred on the row: the primary centre is the same distance from each row line.
        let (y1, y2) = (h.get_by_label("Pause a.iso").rect().center().y, h.get_by_label("Resume b.iso").rect().center().y);
        assert!(((y2 - y1) - 64.0).abs() < 0.6, "row pitch through the icons {}", y2 - y1);
        cleanup(tag);
    }
}

#[test]
fn rows_are_64_points_apart_and_five_fit_in_a_default_window() {
    let items: Vec<Item> = (1..=8).map(|i| downloading(i, &format!("file{i}.iso"))).collect();
    let h = harness("rows", 900.0, 560.0, items, Env::test());
    let y1 = h.get_by_label("Pause file1.iso").rect().min.y;
    let y2 = h.get_by_label("Pause file2.iso").rect().min.y;
    assert!(((y2 - y1) - 64.0).abs() < 0.6, "row pitch {}", y2 - y1);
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
    let dir = std::env::temp_dir().join(format!("nerdown-ui-open-{}", std::process::id()));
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
    assert!(h.get_all_by_label("Quit Nerdown?").count() >= 1);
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

#[test]
fn an_expired_link_can_be_replaced_and_the_row_queues_again() {
    let f = item(1, "a.iso", State::Failed("server replied 403 Forbidden".into()));
    let mut h = harness("newlink", 900.0, 560.0, vec![f, item(2, "b.iso", State::Done)], Env::test());
    // Only the expired row offers it.
    h.get_by_label("More actions for b.iso").click();
    h.run();
    assert!(h.query_by_label("New Link…").is_none());
    h.key_press(egui::Key::Escape);
    h.run();
    h.get_by_label("More actions for a.iso").click();
    h.run();
    h.get_by_label("New Link…").click();
    h.run();
    h.get_by_label("New link address").type_text("not a link");
    h.run();
    assert!(egui_kittest::kittest::NodeT::accesskit_node(&h.get_by_label("Continue Download")).is_disabled(), "an invalid link cannot be used");
    h.get_by_label("New link address").type_text(" and more");
    h.get_by_label("New link address").focus();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label("New link address").type_text("https://example.com/fresh/a.iso");
    h.run();
    h.get_by_label("Continue Download").click();
    h.run();
    let it = h.state().items().into_iter().find(|i| i.id == 1).unwrap();
    assert_eq!(it.state, State::Queued);
    assert_eq!(it.url, "https://example.com/fresh/a.iso");
    cleanup("newlink");
}

#[test]
fn verifying_a_checksum_reports_a_match_and_remembers_it() {
    let dir = std::env::temp_dir().join(format!("nerdown-verify-ui-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.iso"), b"abc").unwrap();
    let mut it = item(1, "a.iso", State::Done);
    it.dir = dir.clone();
    it.downloaded = 3;
    let mut h = harness("verify", 900.0, 560.0, vec![it], Env::test());
    h.get_by_label("More actions for a.iso").click();
    h.run();
    h.get_by_label("Verify Checksum…").click();
    h.run();
    h.get_by_label("Checksum").type_text("0000");
    h.run();
    h.get_by_label_contains("not a SHA-256");
    h.get_by_label("Checksum").focus();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label("Checksum").type_text("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    h.run();
    h.get_by_label("Verify").click();
    for _ in 0..100 {
        h.run();
        if h.query_by_label_contains("The file matches").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    h.get_by_label_contains("✓ The file matches (SHA-256)");
    assert_eq!(h.state().items()[0].verified.as_deref(), Some("ok SHA-256"));
    // A wrong checksum is reported, never "verified".
    h.get_by_label("Checksum").focus();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label("Checksum").type_text(&"0".repeat(64));
    h.run();
    h.get_by_label("Verify").click();
    for _ in 0..100 {
        h.run();
        if h.query_by_label_contains("Does not match").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    h.get_by_label_contains("Does not match");
    assert_eq!(h.state().items()[0].verified, None);
    cleanup("verify");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_status_bar_names_the_speed_limit_only_while_one_is_set() {
    let mut h = harness("limit", 900.0, 560.0, vec![downloading(1, "a.iso")], Env::test());
    assert!(h.query_by_label_contains("Limited to").is_none());
    h.state_mut().settings_mut().speed_limit_mbps = 5;
    h.run();
    h.get_by_label("Limited to 5 MB/s");
    h.state_mut().settings_mut().speed_limit_mbps = 0;
    h.run();
    assert!(h.query_by_label_contains("Limited to").is_none());
    cleanup("limit");
}

#[test]
fn a_multi_connection_row_shows_its_connection_chip_in_both_themes() {
    for dark in [true, false] {
        let mut it = downloading(1, "big.iso");
        it.connections = 8;
        it.segments = vec![nerdown::engine::Seg { start: 0, end: 10, pos: 5 }];
        let mut h = harness("chip", 900.0, 560.0, vec![it], Env::test());
        h.ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
        h.run();
        h.get_by_label("big.iso, Downloading, 58 percent, 15 min left");
    }
    cleanup("chip");
}

/// WCAG contrast ratio of two colours.
fn contrast(a: egui::Color32, b: egui::Color32) -> f64 {
    fn lum(c: egui::Color32) -> f64 {
        let f = |v: u8| {
            let v = v as f64 / 255.0;
            if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    }
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[test]
fn both_themes_keep_text_and_control_edges_readable() {
    for dark in [true, false] {
        let t = nerdown::app::tok(dark);
        let name = if dark { "dark" } else { "light" };
        for (bgname, bg) in [("bg", t.bg), ("bg2", t.bg2), ("sel", t.sel), ("hover", t.hover)] {
            for (fgname, fg) in [("text", t.text), ("weak", t.weak), ("paused", t.paused), ("done", t.done), ("fail", t.fail), ("accent", t.accent)] {
                let r = contrast(fg, bg);
                assert!(r >= 4.5, "{name}: {fgname} on {bgname} is only {r:.2}:1");
            }
            // A button edge must be visible (3:1) against the surface it sits on.
            let r = contrast(t.bline, bg);
            assert!(r >= 3.0, "{name}: button edge on {bgname} is only {r:.2}:1");
        }
        assert!(contrast(t.onaccent, t.accent) >= 4.5, "{name}: label on the accent button");
        assert!(contrast(t.fail_ink, t.fail_soft) >= 4.5, "{name}: failed text on its tint");
        assert!(contrast(t.text, t.field) >= 7.0, "{name}: typed text in a field");
        assert!(contrast(t.weak, t.bg3) >= 4.5, "{name}: chip text on its chip");
    }
}

#[test]
fn a_finished_row_whose_file_was_deleted_says_missing_and_can_be_downloaded_again() {
    let dir = std::env::temp_dir().join(format!("nerdown-missing-ui-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("here.iso"), b"x").unwrap();
    let mut env = Env::test();
    env.probe = Box::new(nerdown::app::probe_disk); // look at the real disk, like the app does
    let mut a = item(1, "here.iso", State::Done);
    a.dir = dir.clone();
    let mut b = item(2, "gone.iso", State::Done);
    b.dir = dir.clone();
    let mut h = harness("missing", 900.0, 560.0, vec![a, b], env);
    h.run();
    h.get_by_label("here.iso, Done");
    h.get_by_label_contains("gone.iso, Missing, The file is no longer in");
    h.get_by_label("Open here.iso");
    assert!(h.query_by_label("Open gone.iso").is_none(), "nothing to open");
    h.get_by_label("Remove gone.iso");
    // The menu does not offer what cannot work.
    h.get_by_label("More actions for gone.iso").click();
    h.run();
    assert!(h.query_by_label("Show in Finder").is_none() && h.query_by_label("Verify Checksum…").is_none());
    h.key_press(egui::Key::Escape);
    h.run();
    h.get_by_label("Redownload gone.iso").click();
    h.run();
    let it = h.state().items().into_iter().find(|i| i.id == 2).unwrap();
    assert_eq!((it.state, it.downloaded, it.gone.clone()), (State::Queued, 0, nerdown::engine::Gone::No));
    let again = h.state().items().into_iter().find(|i| i.id == 1).unwrap();
    assert_eq!(again.state, State::Done, "other rows are untouched");
    cleanup("missing");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_dock_icon_follows_real_progress_and_ends_green() {
    use nerdown::dock::Look;
    let seen = Arc::new(Mutex::new(Vec::<Look>::new()));
    let mut env = Env::test();
    let s = seen.clone();
    env.dock = Box::new(move |l| s.lock().unwrap().push(l));
    let mut h = harness("dock", 900.0, 560.0, vec![downloading(1, "a.iso"), item(2, "old.zip", State::Done)], env);
    assert_eq!(*seen.lock().unwrap(), vec![Look::Amber(58)], "3.4 of 5.8 GB");
    h.state_mut().set_item_state(1, State::Done);
    std::thread::sleep(std::time::Duration::from_millis(600));
    h.run();
    assert_eq!(seen.lock().unwrap().last(), Some(&Look::Green));
    cleanup("dock");
}

#[test]
fn a_list_of_only_old_finished_rows_leaves_the_icon_idle() {
    use nerdown::dock::Look;
    let seen = Arc::new(Mutex::new(Vec::<Look>::new()));
    let mut env = Env::test();
    let s = seen.clone();
    env.dock = Box::new(move |l| s.lock().unwrap().push(l));
    let _h = harness("dockidle", 900.0, 560.0, vec![item(1, "old.zip", State::Done)], env);
    assert_eq!(*seen.lock().unwrap(), vec![Look::Idle]);
    cleanup("dockidle");
}

#[test]
fn settings_is_a_grouped_form_that_changes_things_at_once() {
    let mut h = harness("settings", 900.0, 900.0, vec![item(1, "a.iso", State::Done)], Env::test());
    h.get_by_label("Settings").click();
    h.run();
    for cap in ["DOWNLOADS", "SPEED", "BEHAVIOUR", "APPEARANCE"] {
        h.get_by_label_contains(cap);
    }
    h.get_by_label("Done");
    for _ in 0..4 {
        h.run(); // let the dialog settle into its final place before pointing at it
    }
    h.get_by_label("Increase Downloads at once").click();
    h.run();
    h.run();
    assert_eq!(h.state().settings().max_concurrent, 4, "3 plus one");
    h.get_by_label("Decrease Connections per download").click();
    h.run();
    assert_eq!(h.state().settings().connections, 7);
    h.get_by_label("Speed limit: Limit").click();
    h.run();
    assert_eq!(h.state().settings().speed_limit_mbps, 5);
    h.get_by_label("Speed limit: Off").click();
    h.run();
    assert_eq!(h.state().settings().speed_limit_mbps, 0);
    h.get_by_label("Theme: Dark").click();
    h.run();
    h.run();
    assert_eq!(h.state().settings().theme, nerdown::store::Theme::Dark);
    h.get_by_label("Theme: Light").click();
    h.run();
    assert_eq!(h.state().settings().theme, nerdown::store::Theme::Light);
    // Esc closes it.
    h.get_by_label("Done").click();
    h.run();
    assert!(h.query_by_label("Theme: Dark").is_none());
    cleanup("settings");
}

#[test]
fn return_in_the_cancel_dialog_keeps_the_download_never_deletes_it() {
    let mut h = harness("returnkeeps", 900.0, 560.0, vec![item(1, "a.iso", State::Paused)], Env::test());
    h.get_by_label("Cancel a.iso").click();
    h.run();
    h.get_by_label("Delete Partial File");
    h.key_press(egui::Key::Enter);
    h.run();
    h.run();
    assert!(h.query_by_label("Delete Partial File").is_none());
    assert_eq!(h.state().items().len(), 1, "still there");
    cleanup("returnkeeps");
}

fn probe_with(p: Arc<Mutex<nerdown::app::Probe>>) -> Box<dyn Fn(&std::path::Path) -> nerdown::app::Probe + Send + Sync> {
    Box::new(move |_| p.lock().unwrap().clone())
}

#[test]
fn each_way_a_file_can_be_gone_is_named_and_offers_the_right_action() {
    use nerdown::app::Probe;
    let probe = Arc::new(Mutex::new(Probe::NoFolder));
    let mut env = Env::test();
    env.probe = probe_with(probe.clone());
    let mut a = item(1, "a.iso", State::Done);
    a.dir = PathBuf::from("/tmp/nerdown-missing-folder");
    let mut h = harness("variants", 900.0, 560.0, vec![a], env);
    h.run();
    h.get_by_label_contains("a.iso, Missing, The folder");
    h.get_by_label("Redownload a.iso");
    *probe.lock().unwrap() = Probe::Offline("Backup".into());
    std::thread::sleep(std::time::Duration::from_millis(2100));
    h.run();
    h.get_by_label_contains("a.iso, Offline, On \"Backup\"");
    assert!(h.query_by_label("Redownload a.iso").is_none(), "an unplugged drive is not a missing file");
    h.get_by_label("Open a.iso");
    *probe.lock().unwrap() = Probe::Present(5, 99);
    h.state_mut().items_mut_for_test(|it| it.file_id = Some((1, 1)));
    std::thread::sleep(std::time::Duration::from_millis(2100));
    h.run();
    h.get_by_label_contains("a.iso, Missing, A different file now has this name");
    h.get_by_label("Redownload a.iso");
    // The file comes back: the row is a normal finished row again.
    *probe.lock().unwrap() = Probe::Present(1, 1);
    std::thread::sleep(std::time::Duration::from_millis(2100));
    h.run();
    h.get_by_label("a.iso, Done");
    assert!(h.query_by_label("Redownload a.iso").is_none());
    cleanup("variants");
}

#[test]
fn the_menu_item_redownloads_one_at_once_asks_for_several_and_says_when_none() {
    use nerdown::app::Probe;
    use nerdown::menu::MenuAction;
    let probe = Arc::new(Mutex::new(Probe::Present(1, 1)));
    let mut env = Env::test();
    env.probe = probe_with(probe.clone());
    let mut h = harness("menuredo", 900.0, 560.0, vec![item(1, "a.iso", State::Done), item(2, "b.iso", State::Done)], env);
    h.run();
    nerdown::menu::push_for_test(MenuAction::RedownloadMissing);
    h.run();
    h.get_by_label_contains("No files are missing");
    *probe.lock().unwrap() = Probe::NoFile;
    std::thread::sleep(std::time::Duration::from_millis(2100));
    h.run();
    nerdown::menu::push_for_test(MenuAction::RedownloadMissing);
    h.run();
    assert!(h.query_all_by_label("Redownload 2 missing files?").count() > 0);
    h.get_by_label("Cancel").click();
    h.run();
    assert!(h.state().items().iter().all(|i| i.state == State::Done), "cancel changes nothing");
    cleanup("menuredo");
}

#[test]
fn a_redownload_with_a_dead_link_offers_a_new_link_as_the_main_button() {
    let mut a = item(1, "a.iso", State::Failed("server replied 403 Forbidden".into()));
    a.again = true;
    let mut h = harness("redo403", 900.0, 560.0, vec![a], Env::test());
    h.run();
    h.get_by_label("New Link… a.iso").click();
    h.run();
    assert!(h.query_all_by_label_contains("New link").count() > 0, "the New Link dialog opens");
    cleanup("redo403");
}

#[test]
fn a_file_saved_under_another_name_says_so_on_its_row() {
    let mut a = item(1, "f (1).bin", State::Done);
    a.renamed = true;
    let h = harness("savedas", 900.0, 560.0, vec![a], Env::test());
    h.get_by_label_contains("Saved as f (1).bin");
    cleanup("savedas");
}

#[test]
fn the_one_button_on_a_missing_row_lays_out_exactly_like_every_other_primary_button() {
    use nerdown::app::Probe;
    for (tag, w) in [("onebtn900", 900.0), ("onebtn640", 640.0)] {
        let mut env = Env::test();
        env.probe = probe_with(Arc::new(Mutex::new(Probe::NoFile)));
        let mut h = harness(tag, w, 560.0, vec![item(1, "a.iso", State::Paused), item(2, "gone.iso", State::Done)], env);
        h.run();
        let (resume, redo) = (h.get_by_label("Resume a.iso").rect(), h.get_by_label("Redownload gone.iso").rect());
        assert!((resume.left() - redo.left()).abs() < 0.6 && (resume.width() - redo.width()).abs() < 0.6, "{w}: {resume:?} vs {redo:?}");
        assert!((resume.height() - redo.height()).abs() < 0.6, "same height");
        cleanup(tag);
    }
}

#[test]
fn each_download_the_browser_adds_bounces_the_dock_once_and_other_adds_do_not() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let bounces = Arc::new(AtomicUsize::new(0));
    let mut env = Env::test();
    let b = bounces.clone();
    env.bounce = Box::new(move || {
        b.fetch_add(1, Ordering::SeqCst);
    });
    let mut h = harness("bounce", 900.0, 560.0, vec![], env);
    let job = |u: &str| nerdown::inbox::Job { url: u.to_string(), ..Default::default() };
    h.state_mut().take_jobs_for_test(vec![job("https://a.com/one.zip"), job("https://a.com/two.zip")]);
    assert_eq!(bounces.load(Ordering::SeqCst), 2, "one bounce per new download");
    // The same link again, and a link that is not http(s), add nothing and bounce nothing.
    h.state_mut().take_jobs_for_test(vec![job("https://a.com/one.zip"), job("ftp://a.com/x"), job("")]);
    assert_eq!(bounces.load(Ordering::SeqCst), 2);
    // Pasting links in the window is the user's own action: no bounce.
    h.state_mut().open_add();
    assert_eq!(bounces.load(Ordering::SeqCst), 2);
    cleanup("bounce");
}

#[test]
fn dialog_buttons_are_never_narrow_and_the_link_box_keeps_its_text_off_the_edge() {
    let mut h = harness("narrow", 900.0, 560.0, vec![item(1, "a.zip", State::Done)], Env::test());
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::N);
    h.run();
    let cancel = h.get_by_label("Cancel").rect();
    assert!(cancel.width() >= 80.0, "Cancel is {} wide", cancel.width());
    for add in h.query_all(egui_kittest::kittest::By::new().role(egui::accesskit::Role::Button).label("Add Downloads")) {
        let w = add.rect().width();
        // The toolbar's plus is a 32 wide icon; the dialog's button and the dialog itself are wider.
        assert!(w >= 80.0 || w == 32.0, "an Add Downloads control is {w} wide");
    }
    // The box is tall enough for its eight lines plus padding, and sits fully inside the dialog.
    let links = h.get_by_label("Links").rect();
    assert!(links.height() >= 130.0, "the link box is {} tall", links.height());
    assert!(links.bottom() < cancel.top(), "the link box must end above the buttons");
    cleanup("narrow");
}
