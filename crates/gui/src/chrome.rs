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
        ns_window.makeKeyAndOrderFront(None);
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
