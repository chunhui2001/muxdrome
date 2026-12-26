//! Window chrome shared by both shells.
//!
//! A titled macOS window keeps the system corner radius. Both shells therefore
//! use a borderless transparent window and clip the content view to
//! [`crate::common::style::WINDOW_RADIUS`].

pub fn apply_corner_radius(window: &dyn raw_window_handle::HasWindowHandle, radius: f32) {
    #[cfg(target_os = "macos")]
    macos::apply(window, radius, false, None);
    #[cfg(not(target_os = "macos"))]
    let _ = (window, radius);
}

/// Rounded clip plus `Borderless | Resizable`, so the Logs window can be
/// dragged from the custom edge strips. Does not change the main window.
pub fn apply_log_window_chrome(
    window: &dyn raw_window_handle::HasWindowHandle,
    radius: f32,
    min_width: f32,
    min_height: f32,
) {
    #[cfg(target_os = "macos")]
    macos::apply(window, radius, true, Some((min_width, min_height)));
    #[cfg(not(target_os = "macos"))]
    let _ = (window, radius, min_width, min_height);
}

/// Horizontal shake used when LOGIN is pressed with an empty password.
pub fn shake(window: &dyn raw_window_handle::HasWindowHandle) {
    #[cfg(target_os = "macos")]
    macos::shake(window);
    #[cfg(not(target_os = "macos"))]
    let _ = window;
}

/// Which edge or corner the Logs window should resize from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResizeEdge {
    North,
    South,
    East,
    West,
    NorthEast,
    NorthWest,
    SouthEast,
    SouthWest,
}

/// Begin an interactive resize. winit/gpui do not implement this on macOS,
/// so chrome tracks the mouse and updates the NSWindow frame itself.
pub fn start_resize(window: &dyn raw_window_handle::HasWindowHandle, edge: ResizeEdge) {
    #[cfg(target_os = "macos")]
    macos::start_resize(window, edge);
    #[cfg(not(target_os = "macos"))]
    let _ = (window, edge);
}

/// True while the Logs window is in the native mouse-tracking resize loop.
pub fn is_resizing() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos::is_resizing()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

fn resize_rect(start: Rect, dx: f64, dy: f64, edge: ResizeEdge, min_w: f64, min_h: f64) -> Rect {
    let mut frame = start;
    let north = matches!(
        edge,
        ResizeEdge::North | ResizeEdge::NorthEast | ResizeEdge::NorthWest
    );
    let south = matches!(
        edge,
        ResizeEdge::South | ResizeEdge::SouthEast | ResizeEdge::SouthWest
    );
    let east = matches!(
        edge,
        ResizeEdge::East | ResizeEdge::NorthEast | ResizeEdge::SouthEast
    );
    let west = matches!(
        edge,
        ResizeEdge::West | ResizeEdge::NorthWest | ResizeEdge::SouthWest
    );
    if east {
        frame.w = (start.w + dx).max(min_w);
    }
    if west {
        let width = (start.w - dx).max(min_w);
        frame.x = start.x + start.w - width;
        frame.w = width;
    }
    if north {
        frame.h = (start.h + dy).max(min_h);
    }
    if south {
        let height = (start.h - dy).max(min_h);
        frame.y = start.y + start.h - height;
        frame.h = height;
    }
    frame
}

#[cfg(target_os = "macos")]
mod macos {
    use super::{resize_rect, Rect, ResizeEdge};
    use objc2::rc::Retained;
    use objc2_app_kit::{
        NSApplication, NSColor, NSEvent, NSEventMask, NSEventTrackingRunLoopMode, NSEventType,
        NSView, NSWindowStyleMask,
    };
    use objc2_foundation::NSDate;
    use objc2_quartz_core::kCACornerCurveCircular;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    pub fn apply(
        window: &dyn HasWindowHandle,
        radius: f32,
        resizable: bool,
        min_size: Option<(f32, f32)>,
    ) {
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
        let mask = if resizable {
            NSWindowStyleMask::Borderless.union(NSWindowStyleMask::Resizable)
        } else {
            NSWindowStyleMask::Borderless
        };
        ns_window.setStyleMask(mask);
        ns_window.setOpaque(false);
        ns_window.setBackgroundColor(Some(&NSColor::clearColor()));
        ns_window.setHasShadow(true);
        if let Some((min_width, min_height)) = min_size {
            let mut size = ns_window.minSize();
            size.width = f64::from(min_width);
            size.height = f64::from(min_height);
            ns_window.setMinSize(size);
        }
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

    const OFFSETS: [f64; 6] = [4.0, -3.0, 2.0, -1.5, 1.0, 0.0];
    const STEP_NS: i64 = 45_000_000;
    static SHAKING: AtomicBool = AtomicBool::new(false);
    static RESIZING: AtomicBool = AtomicBool::new(false);

    pub fn is_resizing() -> bool {
        RESIZING.load(Ordering::SeqCst)
    }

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

    pub fn start_resize(window: &dyn HasWindowHandle, edge: ResizeEdge) {
        let Some(ns_window) = ns_window(window) else {
            return;
        };
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        if RESIZING.swap(true, Ordering::SeqCst) {
            return;
        }
        let app = NSApplication::sharedApplication(mtm);
        let start_mouse = NSEvent::mouseLocation();
        let start = ns_window.frame();
        let min = ns_window.minSize();
        let start_rect = Rect {
            x: start.origin.x,
            y: start.origin.y,
            w: start.size.width,
            h: start.size.height,
        };
        let mask = NSEventMask::LeftMouseDragged.union(NSEventMask::LeftMouseUp);
        loop {
            let Some(event) = app.nextEventMatchingMask_untilDate_inMode_dequeue(
                mask,
                Some(&NSDate::distantFuture()),
                // SAFETY: AppKit exposes this run-loop mode as an immutable string constant.
                unsafe { NSEventTrackingRunLoopMode },
                true,
            ) else {
                break;
            };
            if event.r#type() == NSEventType::LeftMouseUp {
                break;
            }
            let mouse = NSEvent::mouseLocation();
            let next = resize_rect(
                start_rect,
                mouse.x - start_mouse.x,
                mouse.y - start_mouse.y,
                edge,
                min.width,
                min.height,
            );
            let mut frame = start;
            frame.origin.x = next.x;
            frame.origin.y = next.y;
            frame.size.width = next.w;
            frame.size.height = next.h;
            ns_window.setFrame_display(frame, true);
        }
        RESIZING.store(false, Ordering::SeqCst);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn start() -> Rect {
        Rect {
            x: 100.0,
            y: 200.0,
            w: 400.0,
            h: 300.0,
        }
    }

    #[test]
    fn is_resizing_is_false_outside_the_drag_loop() {
        assert!(!is_resizing());
    }

    #[test]
    fn east_grows_width() {
        let next = resize_rect(start(), 40.0, 0.0, ResizeEdge::East, 360.0, 200.0);
        assert_eq!(
            next,
            Rect {
                x: 100.0,
                y: 200.0,
                w: 440.0,
                h: 300.0
            }
        );
    }

    #[test]
    fn west_moves_origin_and_clamps() {
        let next = resize_rect(start(), 80.0, 0.0, ResizeEdge::West, 360.0, 200.0);
        assert_eq!(next.w, 360.0);
        assert_eq!(next.x, 140.0);
    }

    #[test]
    fn north_east_grows_both() {
        let next = resize_rect(start(), 10.0, 20.0, ResizeEdge::NorthEast, 360.0, 200.0);
        assert_eq!(
            next,
            Rect {
                x: 100.0,
                y: 200.0,
                w: 410.0,
                h: 320.0
            }
        );
    }

    #[test]
    fn south_west_clamps_to_min() {
        // Positive dx/dy pull the west and south edges inward on AppKit's
        // bottom-left origin, then clamp to the minimum size.
        let next = resize_rect(start(), 200.0, 200.0, ResizeEdge::SouthWest, 360.0, 200.0);
        assert_eq!(next.w, 360.0);
        assert_eq!(next.h, 200.0);
        assert_eq!(next.x, 140.0);
        assert_eq!(next.y, 300.0);
    }
}
