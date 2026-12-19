//! Window chrome shared by both shells.
//!
//! A titled macOS window keeps the system corner radius. Both shells therefore
//! use a borderless transparent window and clip the content view to
//! [`crate::common::style::WINDOW_RADIUS`].

pub fn apply_corner_radius(window: &dyn raw_window_handle::HasWindowHandle, radius: f32) {
    #[cfg(target_os = "macos")]
    macos::apply(window, radius);
    #[cfg(not(target_os = "macos"))]
    let _ = (window, radius);
}

/// Horizontal shake used when LOGIN is pressed with an empty password.
pub fn shake(window: &dyn raw_window_handle::HasWindowHandle) {
    #[cfg(target_os = "macos")]
    macos::shake(window);
    #[cfg(not(target_os = "macos"))]
    let _ = window;
}

#[cfg(target_os = "macos")]
mod macos {
    use objc2::rc::Retained;
    use objc2_app_kit::{NSColor, NSView, NSWindowStyleMask};
    use objc2_quartz_core::kCACornerCurveCircular;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    pub fn apply(window: &dyn HasWindowHandle, radius: f32) {
        let Ok(handle) = window.window_handle() else {
            return;
        };
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
            return;
        };
        // SAFETY: the handle comes from the live window on the main thread.
        let Some(view) = (unsafe { Retained::retain(handle.ns_view.as_ptr().cast::<NSView>()) })
        else {
            return;
        };
        let Some(ns_window) = view.window() else {
            return;
        };
        ns_window.setStyleMask(NSWindowStyleMask::Borderless);
        ns_window.setOpaque(false);
        ns_window.setBackgroundColor(Some(&NSColor::clearColor()));
        ns_window.setHasShadow(true);
        clip(&view, radius);
        if let Some(content) = ns_window.contentView() {
            clip(&content, radius);
        }
        ns_window.invalidateShadow();
        // Changing the style mask resigns key status and first responder.
        // Restore both, and give keyboard input back to the handle view.
        // gpui routes keyDown and insertText through GPUIView, which is a
        // subview of the content view; iced receives keys on the handle view.
        ns_window.makeKeyAndOrderFront(None);
        let _ = ns_window.makeFirstResponder(Some(&view));
    }

    use std::sync::atomic::{AtomicBool, Ordering};

    use dispatch2::{DispatchQueue, DispatchTime};
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;

    const OFFSETS: [f64; 6] = [4.0, -3.0, 2.0, -1.5, 1.0, 0.0];
    const STEP_NS: i64 = 45_000_000;
    static SHAKING: AtomicBool = AtomicBool::new(false);

    pub fn shake(window: &dyn HasWindowHandle) {
        let Some(ns_window) = ns_window(window) else {
            return;
        };
        if SHAKING.swap(true, Ordering::SeqCst) {
            return;
        }
        let origin = ns_window.frame().origin;
        step(ns_window.windowNumber(), origin.x, origin.y, 0);
    }

    fn step(number: isize, origin_x: f64, origin_y: f64, index: usize) {
        if index >= OFFSETS.len() {
            SHAKING.store(false, Ordering::SeqCst);
            return;
        }
        move_window(number, origin_x + OFFSETS[index], origin_y);
        let when = DispatchTime::NOW.time(STEP_NS);
        let _ = DispatchQueue::main().after(when, move || {
            step(number, origin_x, origin_y, index + 1);
        });
    }

    fn move_window(number: isize, x: f64, y: f64) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let Some(window) = NSApplication::sharedApplication(mtm).windowWithWindowNumber(number)
        else {
            return;
        };
        let mut origin = window.frame().origin;
        origin.x = x;
        origin.y = y;
        window.setFrameOrigin(origin);
    }

    fn ns_window(window: &dyn HasWindowHandle) -> Option<Retained<objc2_app_kit::NSWindow>> {
        let handle = window.window_handle().ok()?;
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
            return None;
        };
        // SAFETY: the handle comes from the live window on the main thread.
        let view = unsafe { Retained::retain(handle.ns_view.as_ptr().cast::<NSView>()) }?;
        view.window()
    }

    fn clip(view: &NSView, radius: f32) {
        view.setWantsLayer(true);
        let Some(layer) = view.layer() else {
            return;
        };
        layer.setCornerRadius(f64::from(radius));
        // SAFETY: AppKit exposes this curve name as an immutable string constant.
        layer.setCornerCurve(unsafe { kCACornerCurveCircular });
        layer.setMasksToBounds(true);
    }
}
