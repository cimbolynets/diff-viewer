//! What the app asks of macOS itself, beyond what GPUI has. Another system needs a module with the
//! same functions.

pub mod editors;

use gpui::Window;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSEvent, NSEventType, NSView, NSWorkspace};
use objc2_foundation::{MainThreadMarker, NSProcessInfo};
use std::time::Duration;

/// The user's setting to see less through windows.
pub fn reduce_transparency() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceTransparency()
}

/// The user's setting to see less move.
pub fn reduce_motion() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

/// The Dock shows the icon in the bundle, not one macOS cached for an earlier build.
pub fn dock_icon_from_bundle() {
    use objc2::AnyThread;
    use objc2_app_kit::NSImage;
    use objc2_foundation::{NSBundle, NSString};
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some(path) = NSBundle::mainBundle().pathForResource_ofType(Some(&NSString::from_str("AppIcon")), Some(&NSString::from_str("icns"))) else {
        return;
    };
    let Some(image) = NSImage::initWithContentsOfFile(NSImage::alloc(), &path) else { return };
    // SAFETY: on the main thread, with a valid image.
    unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(&image)) };
}

/// The native view GPUI draws in.
fn view(window: &Window) -> Option<Retained<NSView>> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let RawWindowHandle::AppKit(h) = HasWindowHandle::window_handle(window).ok()?.as_raw() else { return None };
    // SAFETY: GPUI's AppKit handle points at the window's live NSView, used on the main thread.
    unsafe { Retained::retain(h.ns_view.as_ptr().cast()) }
}

/// Shows `window`, opened without being shown, fading in over the time given: to be called once the
/// app isn't borrowed any more, as macOS calls back into it.
pub fn shower(window: &Window) -> impl FnOnce(Duration) + use<> {
    use objc2_app_kit::{NSAnimatablePropertyContainer, NSAnimationContext, NSWindowAnimationBehavior};
    let view = view(window);
    move |fade| {
        let Some((view, w)) = view.and_then(|v| Some((v.clone(), v.window()?))) else { return };
        // macOS's own way of bringing up a window comes on top otherwise.
        w.setAnimationBehavior(NSWindowAnimationBehavior::None);
        w.setAlphaValue(0.);
        view.setNeedsDisplay(true);
        w.makeKeyAndOrderFront(None);
        NSAnimationContext::beginGrouping();
        NSAnimationContext::currentContext().setDuration(fade.as_secs_f64());
        w.animator().setAlphaValue(1.);
        NSAnimationContext::endGrouping();
        w.setAnimationBehavior(NSWindowAnimationBehavior::Default);
    }
}

/// Keeps a scripted run's window out of the user's way: transparent, click-through, behind every
/// other window and out of window cycling. Whether it is.
#[cfg(feature = "dev-tools")]
pub fn hide(window: &Window) -> bool {
    use objc2_app_kit::NSWindowCollectionBehavior;
    let Some(w) = view(window).and_then(|v| v.window()) else { return false };
    w.setAlphaValue(0.);
    w.setHasShadow(false);
    w.setIgnoresMouseEvents(true);
    w.setCollectionBehavior(NSWindowCollectionBehavior::Transient | NSWindowCollectionBehavior::IgnoresCycle);
    w.orderBack(None);
    true
}

/// How long ago the wheel event being handled happened.
pub fn wheel_age() -> Option<Duration> {
    let ev = NSApplication::sharedApplication(MainThreadMarker::new()?).currentEvent()?;
    let age = NSProcessInfo::processInfo().systemUptime() - ev.timestamp();
    (ev.r#type() == NSEventType::ScrollWheel && (0.0..0.1).contains(&age)).then(|| Duration::from_secs_f64(age))
}

/// The wheel event being handled, in clicks of the wheel (before macOS's acceleration,
/// which shrinks slow clicks and grows a fast spin's). `None` if it isn't a notched
/// wheel's event: a trackpad's, a script's.
pub fn wheel_clicks() -> Option<gpui::Point<f32>> {
    clicks(&*NSApplication::sharedApplication(MainThreadMarker::new()?).currentEvent()?)
}

/// [`wheel_clicks`] of `ev`.
fn clicks(ev: &NSEvent) -> Option<gpui::Point<f32>> {
    use objc2_core_graphics::{CGEvent, CGEventField};
    if ev.r#type() != NSEventType::ScrollWheel || ev.hasPreciseScrollingDeltas() {
        return None;
    }
    let cg = ev.CGEvent()?;
    let field = |f| CGEvent::integer_value_field(Some(&cg), f) as f32;
    Some(gpui::point(field(CGEventField::ScrollWheelEventDeltaAxis2), field(CGEventField::ScrollWheelEventDeltaAxis1)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::smooth::per_click;
    use gpui::point;

    #[test]
    fn clicks_are_read_before_acceleration() {
        use objc2_core_graphics::{CGEvent, CGEventField, CGScrollEventUnit};
        let wheel = |units, axis1: i32| CGEvent::new_scroll_wheel_event2(None, units, 1, axis1, 0, 0).unwrap();
        // A click down the wheel that macOS's acceleration made a tenth of a line.
        let cg = wheel(CGScrollEventUnit::Line, -1);
        CGEvent::set_double_value_field(Some(&cg), CGEventField::ScrollWheelEventFixedPtDeltaAxis1, -0.1);
        let ev = NSEvent::eventWithCGEvent(&cg).unwrap();
        assert!((ev.scrollingDeltaY() + 0.1).abs() < 1e-3, "{}", ev.scrollingDeltaY());
        assert_eq!(clicks(&ev), Some(point(0., -1.)));
        assert_eq!(per_click(point(0., ev.scrollingDeltaY() as f32), clicks(&ev).unwrap()), point(0., -1.));
        // A trackpad's pixels have no clicks.
        let ev = NSEvent::eventWithCGEvent(&wheel(CGScrollEventUnit::Pixel, 12)).unwrap();
        assert!(ev.hasPreciseScrollingDeltas());
        assert_eq!(clicks(&ev), None);
    }
}
