//! macOS: what the app asks of AppKit itself.

mod editors;

use super::{Desktop, Fonts, Frame};
use crate::fonts::CodeFont;
use gpui::{App, Pixels, Point, TextRenderingMode, TitlebarOptions, Window, WindowButton, point, px};
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSEvent, NSEventType, NSView, NSWorkspace};
use objc2_foundation::{MainThreadMarker, NSProcessInfo};
use std::time::Duration;

pub struct System;

pub static KEYS: super::keys::Mac = super::keys::Mac;

impl Desktop for System {
    fn reduce_transparency(&self) -> bool {
        NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceTransparency()
    }

    fn blurs_desktop(&self) -> bool {
        true
    }

    fn reduce_motion(&self) -> bool {
        NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
    }

    fn app_starts(&self) {
        dock_icon_from_bundle();
    }

    fn why_no_window(&self, e: &str) -> String {
        e.to_owned()
    }

    /// Not needed: what draws windows comes with the system.
    fn say_without_window(&self, _why: &str) {}

    fn shower(&self, window: &Window) -> Box<dyn FnOnce(Duration)> {
        Box::new(shower(window))
    }

    #[cfg(feature = "dev-tools")]
    fn hide(&self, window: &Window) -> bool {
        hide(window)
    }

    fn wheel_age(&self) -> Option<Duration> {
        let ev = NSApplication::sharedApplication(MainThreadMarker::new()?).currentEvent()?;
        let age = NSProcessInfo::processInfo().systemUptime() - ev.timestamp();
        (ev.r#type() == NSEventType::ScrollWheel && (0.0..0.1).contains(&age)).then(|| Duration::from_secs_f64(age))
    }

    /// Before macOS's acceleration, which shrinks slow clicks and grows a fast spin's.
    fn wheel_clicks(&self, _lines: gpui::Point<f32>) -> Option<gpui::Point<f32>> {
        clicks(&*NSApplication::sharedApplication(MainThreadMarker::new()?).currentEvent()?)
    }

    #[cfg(feature = "dev-tools")]
    fn memory(&self) -> Option<String> {
        let pid = std::process::id().to_string();
        let out = std::process::Command::new("/usr/bin/footprint").args(["-p", &pid]).output().ok()?;
        let out = String::from_utf8_lossy(&out.stdout).into_owned();
        out.lines().find_map(|l| l.trim().strip_prefix("phys_footprint:")).map(|used| used.trim().to_owned())
    }
}

impl Frame for System {
    fn title_bar(&self) -> TitlebarOptions {
        TitlebarOptions { title: None, appears_transparent: true, traffic_light_position: Some(point(px(18.), px(18.))) }
    }

    fn left(&self) -> f32 {
        86.
    }

    fn buttons(&self, _window: &Window, _cx: &App) -> [Vec<WindowButton>; 2] {
        Default::default()
    }

    /// The system cuts them.
    fn radius(&self) -> f32 {
        0.
    }

    fn double_clicked(&self, window: &Window) {
        window.titlebar_double_click();
    }

    fn right_clicked(&self, _at: Point<Pixels>, _window: &Window) {}
}

impl Fonts for System {
    fn text(&self) -> &'static str {
        ".SystemUIFont"
    }

    fn mono(&self) -> &'static str {
        "Menlo"
    }

    fn smoothing(&self) -> TextRenderingMode {
        TextRenderingMode::PlatformDefault
    }

    /// macOS's first, then those that come with the app.
    fn code(&self) -> &'static [CodeFont] {
        &[CodeFont::Menlo, CodeFont::Monaco, CodeFont::PtMono, CodeFont::CascadiaCode, CodeFont::FiraCode, CodeFont::JetBrainsMono]
    }
}

/// How many instructions this process has run.
#[cfg(test)]
pub fn instructions() -> Option<u64> {
    // SAFETY: it only fills the struct it is given, which is that of this version.
    unsafe {
        let mut usage: libc::rusage_info_v4 = std::mem::zeroed();
        let to = (&raw mut usage).cast();
        assert_eq!(libc::proc_pid_rusage(std::process::id().cast_signed(), libc::RUSAGE_INFO_V4, to), 0);
        Some(usage.ri_instructions)
    }
}

/// The text system, without a window.
#[cfg(test)]
pub fn text_system() -> std::sync::Arc<dyn gpui::PlatformTextSystem> {
    std::sync::Arc::new(gpui_platform_apple::AppleTextSystem::new())
}

/// The renderer, without a window.
#[cfg(test)]
pub fn renderer() -> Box<dyn gpui::PlatformHeadlessRenderer> {
    Box::new(gpui_platform_apple::metal_renderer::MetalHeadlessRenderer::new().unwrap())
}

/// The Dock shows the icon in the bundle, not one macOS cached for an earlier build.
fn dock_icon_from_bundle() {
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

/// [`Desktop::shower`].
fn shower(window: &Window) -> impl FnOnce(Duration) + use<> {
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

/// Makes `window` transparent, click-through, behind every other window and out of window cycling.
#[cfg(feature = "dev-tools")]
fn hide(window: &Window) -> bool {
    use objc2_app_kit::NSWindowCollectionBehavior;
    let Some(w) = view(window).and_then(|v| v.window()) else { return false };
    w.setAlphaValue(0.);
    w.setHasShadow(false);
    w.setIgnoresMouseEvents(true);
    w.setCollectionBehavior(NSWindowCollectionBehavior::Transient | NSWindowCollectionBehavior::IgnoresCycle);
    w.orderBack(None);
    true
}

/// [`Desktop::wheel_clicks`] of `ev`.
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
