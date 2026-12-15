//! The few things that need macOS itself: notifications, the Dock badge, keeping the Mac
//! awake. Everything is a no-op outside an installed app bundle, so `cargo run` and tests
//! never touch the real system.

use std::process::{Child, Command};

/// True when running from inside an .app bundle (notifications need one).
pub fn in_bundle() -> bool {
    std::env::current_exe().map(|p| p.to_string_lossy().contains(".app/Contents/MacOS/")).unwrap_or(false)
}

/// Ask for notification permission once, at start.
#[cfg(target_os = "macos")]
pub fn init_notifications() {
    use block2::RcBlock;
    use objc2::runtime::Bool;
    use objc2_foundation::NSError;
    use objc2_user_notifications::{UNAuthorizationOptions, UNUserNotificationCenter};
    if !in_bundle() {
        return;
    }
    let center = UNUserNotificationCenter::currentNotificationCenter();
    let done = RcBlock::new(|_granted: Bool, _err: *mut NSError| {});
    center.requestAuthorizationWithOptions_completionHandler(UNAuthorizationOptions::Alert | UNAuthorizationOptions::Badge, &done);
}

#[cfg(not(target_os = "macos"))]
pub fn init_notifications() {}

/// Show a notification (title and body). Silent when not in a bundle or not allowed.
#[cfg(target_os = "macos")]
pub fn notify(title: &str, body: &str) {
    use objc2::rc::Retained;
    use objc2_foundation::NSString;
    use objc2_user_notifications::{UNMutableNotificationContent, UNNotificationRequest, UNUserNotificationCenter};
    if !in_bundle() {
        return;
    }
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(title));
    content.setBody(&NSString::from_str(body));
    let id = NSString::from_str(&format!("nerdown-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)));
    let req: Retained<UNNotificationRequest> = UNNotificationRequest::requestWithIdentifier_content_trigger(&id, &content, None);
    UNUserNotificationCenter::currentNotificationCenter().addNotificationRequest_withCompletionHandler(&req, None);
}

#[cfg(not(target_os = "macos"))]
pub fn notify(_title: &str, _body: &str) {}

/// The number on the Dock icon; 0 clears it. Must run on the main thread.
#[cfg(target_os = "macos")]
pub fn set_badge(n: usize) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    use objc2_foundation::NSString;
    let Some(mtm) = MainThreadMarker::new() else { return };
    let tile = NSApplication::sharedApplication(mtm).dockTile();
    if n == 0 {
        tile.setBadgeLabel(None);
    } else {
        tile.setBadgeLabel(Some(&NSString::from_str(&n.to_string())));
    }
}

#[cfg(not(target_os = "macos"))]
pub fn set_badge(_n: usize) {}

/// Bounce the Dock icon once, as feedback for a download the browser just handed over. macOS ignores the
/// request while the app is the active one, which is right: the new row is in front of the user then.
/// Safe from any thread: the request is queued to the main thread, never waited for (the caller may hold the app lock).
#[cfg(target_os = "macos")]
pub fn bounce_dock() {
    dispatch2::DispatchQueue::main().exec_async(|| {
        use objc2::MainThreadMarker;
        use objc2_app_kit::{NSApplication, NSRequestUserAttentionType};
        let Some(mtm) = MainThreadMarker::new() else { return };
        NSApplication::sharedApplication(mtm).requestUserAttention(NSRequestUserAttentionType::InformationalRequest);
    });
}

#[cfg(not(target_os = "macos"))]
pub fn bounce_dock() {}

/// Holds the Mac awake (idle sleep only; the screen may still turn off) while it lives.
pub struct AwakeLock(Child);

impl AwakeLock {
    /// Uses the system's own `caffeinate`, tied to this process so it ends if we crash.
    pub fn take() -> Option<AwakeLock> {
        Command::new("/usr/bin/caffeinate").arg("-i").arg("-w").arg(std::process::id().to_string()).spawn().ok().map(AwakeLock)
    }
}

impl Drop for AwakeLock {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Replace the Dock icon picture (PNG bytes). Must run on the main thread; no-op outside a bundle.
#[cfg(target_os = "macos")]
pub fn set_dock_icon(png: &[u8]) {
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;
    if !in_bundle() {
        return;
    }
    let Some(mtm) = MainThreadMarker::new() else { return };
    let data = NSData::with_bytes(png);
    if let Some(img) = NSImage::initWithData(NSImage::alloc(), &data) {
        unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(&img)) };
    }
}

#[cfg(not(target_os = "macos"))]
pub fn set_dock_icon(_png: &[u8]) {}

/// Put the three window buttons on the toolbar's centre line (the toolbar is custom, taller than a
/// standard title bar). Safe to call every frame: it only moves what is off. No-op outside a bundle.
#[cfg(target_os = "macos")]
pub fn center_window_buttons(toolbar_h: f64) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSWindowButton};
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    if !in_bundle() {
        return;
    }
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    let windows = app.windows();
    let Some(win) = windows.iter().find(|w| w.isVisible() && w.standardWindowButton(NSWindowButton::CloseButton).is_some()) else { return };
    let Some(close) = win.standardWindowButton(NSWindowButton::CloseButton) else { return };
    // Grow the title bar strip to the toolbar's height, kept at the window's top edge.
    if let Some(strip) = unsafe { close.superview().and_then(|s| s.superview()) } {
        let want_h = toolbar_h;
        let top = win.frame().size.height;
        let f = strip.frame();
        if (f.size.height - want_h).abs() > 0.5 || (f.origin.y - (top - want_h)).abs() > 0.5 {
            strip.setFrame(NSRect::new(NSPoint::new(f.origin.x, top - want_h), NSSize::new(f.size.width, want_h)));
        }
    }
    for kind in [NSWindowButton::CloseButton, NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton] {
        if let Some(b) = win.standardWindowButton(kind) {
            let f = b.frame();
            let sup_h = unsafe { b.superview() }.map_or(toolbar_h, |s| s.frame().size.height);
            let y = ((sup_h - f.size.height) / 2.0).round();
            if (f.origin.y - y).abs() > 0.5 {
                b.setFrameOrigin(NSPoint::new(f.origin.x, y));
            }
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn center_window_buttons(_toolbar_h: f64) {}
