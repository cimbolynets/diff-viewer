//! Linux: what the app asks of the desktop, whichever it is.

mod editors;
mod entries;

use super::{Desktop, Fonts, Frame};
use crate::fonts::CodeFont;
use ashpd::desktop::settings::{ReducedMotion, Settings};
use gpui::{App, Decorations, Pixels, Point, TitlebarOptions, Window, WindowButton, WindowButtonLayout};
use std::sync::{OnceLock, mpsc};
use std::time::Duration;

pub struct System;

pub static KEYS: super::keys::Pc = super::keys::Pc;

/// GPUI makes this many lines of a click of the wheel, and of a part of one the same part.
const LINES_PER_CLICK: f32 = 3.;

/// How long the window waits for the desktop to say what the user has set.
const PATIENCE: Duration = Duration::from_millis(150);

impl Desktop for System {
    /// Desktops have no such setting.
    fn reduce_transparency(&self) -> bool {
        false
    }

    /// As it was when first asked for.
    fn reduce_motion(&self) -> bool {
        static REDUCED: OnceLock<bool> = OnceLock::new();
        *REDUCED.get_or_init(|| {
            let (tell, told) = mpsc::channel();
            std::thread::spawn(move || tell.send(futures::executor::block_on(motion_is_reduced())));
            told.recv_timeout(PATIENCE).ok().flatten().unwrap_or(false)
        })
    }

    fn app_starts(&self) {}

    /// GPUI's windows are seen as soon as they are open.
    fn shower(&self, _window: &Window) -> Box<dyn FnOnce(Duration)> {
        Box::new(|_| {})
    }

    #[cfg(feature = "dev-tools")]
    fn hide(&self, _window: &Window) -> bool {
        false
    }

    fn wheel_age(&self) -> Option<Duration> {
        None
    }

    fn wheel_clicks(&self, lines: Point<f32>) -> Option<Point<f32>> {
        Some(lines.map(|n| n / LINES_PER_CLICK))
    }

    #[cfg(feature = "dev-tools")]
    fn memory(&self) -> Option<String> {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        status.lines().find_map(|l| l.strip_prefix("RssAnon:")).map(|used| used.trim().to_owned())
    }
}

/// What the desktop says, by the setting that all have or else by GNOME's own.
async fn motion_is_reduced() -> Option<bool> {
    let settings = Settings::new().await.ok()?;
    if let Ok(motion) = settings.reduced_motion().await {
        return Some(motion == ReducedMotion::ReducedMotion);
    }
    settings.read::<bool>("org.gnome.desktop.interface", "enable-animations").await.ok().map(|on| !on)
}

impl Frame for System {
    fn title_bar(&self) -> TitlebarOptions {
        // Shown where windows are listed.
        TitlebarOptions { title: Some("Diff Viewer".into()), appears_transparent: true, traffic_light_position: None }
    }

    fn left(&self) -> f32 {
        12.
    }

    /// As the desktop's settings have them. None where the desktop draws a title bar of its own.
    fn buttons(&self, window: &Window, cx: &App) -> [Vec<WindowButton>; 2] {
        if matches!(window.window_decorations(), Decorations::Server) || window.is_fullscreen() {
            return Default::default();
        }
        let can = window.window_controls();
        let there = |b: &WindowButton| match b {
            WindowButton::Minimize => can.minimize,
            WindowButton::Maximize => can.maximize,
            WindowButton::Close => true,
        };
        let layout = cx.button_layout().unwrap_or_else(WindowButtonLayout::linux_default);
        [layout.left, layout.right].map(|side| side.into_iter().flatten().filter(there).collect())
    }

    /// GNOME's.
    fn radius(&self) -> f32 {
        12.
    }

    fn double_clicked(&self, window: &Window) {
        window.zoom_window();
    }

    fn right_clicked(&self, at: Point<Pixels>, window: &Window) {
        window.show_window_menu(at);
    }
}

impl Fonts for System {
    fn text(&self) -> &'static str {
        ".SystemUIFont"
    }

    fn mono(&self) -> &'static str {
        CodeFont::JetBrainsMono.family()
    }

    fn code(&self) -> &'static [CodeFont] {
        &[CodeFont::JetBrainsMono, CodeFont::CascadiaCode, CodeFont::FiraCode]
    }
}

/// None: Linux counts instructions only for administrators.
#[cfg(test)]
pub fn instructions() -> u64 {
    0
}

/// The text system, without a window.
#[cfg(test)]
pub fn text_system() -> std::sync::Arc<dyn gpui::PlatformTextSystem> {
    std::sync::Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new("DejaVu Sans"))
}

/// The renderer, without a window.
#[cfg(test)]
pub fn renderer() -> Box<dyn gpui::PlatformHeadlessRenderer> {
    Box::new(gpui_renderer_wgpu::WgpuHeadlessRenderer::new().unwrap())
}
