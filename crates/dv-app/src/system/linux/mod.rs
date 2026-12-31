//! Linux: what the app asks of the desktop, whichever it is.

mod editors;
mod entries;

use super::{Desktop, Fonts, Frame};
use crate::fonts::CodeFont;
use ashpd::desktop::settings::{ReducedMotion, Settings};
use ashpd::zbus;
use ashpd::zvariant::Value;
use gpui::{App, Decorations, Pixels, Point, TextRenderingMode, TitlebarOptions, Window, WindowButton, WindowButtonLayout};
use std::collections::HashMap;
use std::sync::{OnceLock, mpsc};
use std::time::Duration;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum};
use wayland_protocols::ext::background_effect::v1::client::ext_background_effect_manager_v1::{Capability, Event, ExtBackgroundEffectManagerV1};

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

    /// Only some desktops do, and only on Wayland: GNOME doesn't.
    fn blurs_desktop(&self) -> bool {
        static BLURS: OnceLock<bool> = OnceLock::new();
        *BLURS.get_or_init(|| ask_for_blur().unwrap_or(false))
    }

    fn reduce_motion(&self) -> bool {
        set().still
    }

    fn app_starts(&self) {}

    /// The display answers by then, so it is most likely the driver.
    fn why_no_window(&self, e: &str) -> String {
        format!("there seems to be no graphics driver for Vulkan or OpenGL, such as Mesa's ({})", e.trim_end_matches(": {}"))
    }

    /// As a notification.
    fn say_without_window(&self, why: &str) {
        let why = why.to_owned();
        let (tell, told) = mpsc::channel();
        std::thread::spawn(move || tell.send(futures::executor::block_on(notify(&why)).inspect_err(|e| eprintln!("dv: can't notify: {e}")).is_ok()));
        told.recv_timeout(Duration::from_secs(3)).ok();
    }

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

/// Has the desktop show `text`. It isn't told of which app: GNOME removes what an app has said when that ends.
async fn notify(text: &str) -> zbus::Result<()> {
    const NAME: &str = "org.freedesktop.Notifications";
    let app = dv_platform::app();
    let title = format!("{} can't open a window", app.title);
    let text = text.get(..1).map_or_else(String::new, str::to_uppercase) + text.get(1..).unwrap_or(text);
    // Beside the program where the script has installed it; the package has it where icons are.
    let beside = std::env::current_exe().map(|exe| exe.with_file_name(format!("{}.png", app.name))).ok().filter(|p| p.exists());
    let icon = beside.map_or_else(|| app.name.to_owned(), |p| p.display().to_string());
    let (replaces, actions, hints, stays) = (0u32, Vec::<&str>::new(), HashMap::<&str, Value>::new(), 0i32);
    let shown = (app.title, replaces, icon, title, text, actions, hints, stays);
    zbus::Connection::session().await?.call_method(Some(NAME), "/org/freedesktop/Notifications", Some(NAME), "Notify", &shown).await?;
    Ok(())
}

/// What the user has set for all apps.
#[derive(Clone, Copy)]
struct Set {
    still: bool,
    smoothing: TextRenderingMode,
}

/// As it was when first asked for.
fn set() -> Set {
    static SET: OnceLock<Set> = OnceLock::new();
    *SET.get_or_init(|| {
        let (tell, told) = mpsc::channel();
        std::thread::spawn(move || tell.send(futures::executor::block_on(ask())));
        told.recv_timeout(PATIENCE).ok().flatten().unwrap_or(Set { still: false, smoothing: TextRenderingMode::PlatformDefault })
    })
}

/// GNOME's settings, which other desktops answer for too.
const GNOME: &str = "org.gnome.desktop.interface";

async fn ask() -> Option<Set> {
    let settings = Settings::new().await.ok()?;
    let still = match settings.reduced_motion().await {
        Ok(motion) => motion == ReducedMotion::ReducedMotion,
        Err(_) => settings.read::<bool>(GNOME, "enable-animations").await.is_ok_and(|on| !on),
    };
    let smoothing = settings.read::<String>(GNOME, "font-antialiasing").await.map_or(TextRenderingMode::PlatformDefault, |by| smoothed(&by));
    Some(Set { still, smoothing })
}

/// By GNOME's name for it. There is always some smoothing, also with "none".
fn smoothed(by: &str) -> TextRenderingMode {
    if by == "rgba" { TextRenderingMode::Subpixel } else { TextRenderingMode::Grayscale }
}

/// Whether the desktop blurs what is behind a window, by one of the protocols that GPUI tells it with.
/// KDE's own is there only while it does. The other one says so itself: it can be there without.
fn ask_for_blur() -> Option<bool> {
    struct Told(bool);
    impl Dispatch<WlRegistry, GlobalListContents> for Told {
        fn event(_: &mut Self, _: &WlRegistry, _: <WlRegistry as Proxy>::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
    }
    impl Dispatch<ExtBackgroundEffectManagerV1, ()> for Told {
        fn event(told: &mut Self, _: &ExtBackgroundEffectManagerV1, event: Event, (): &(), _: &Connection, _: &QueueHandle<Self>) {
            if let Event::Capabilities { flags: WEnum::Value(can) } = event {
                told.0 = can.contains(Capability::Blur);
            }
        }
    }
    let desktop = Connection::connect_to_env().ok()?;
    let (all, mut events) = registry_queue_init::<Told>(&desktop).ok()?;
    let mut told = Told(all.contents().with_list(|all| all.iter().any(|one| one.interface == "org_kde_kwin_blur_manager")));
    if !told.0 && all.bind::<ExtBackgroundEffectManagerV1, _, _>(&events.handle(), 1..=1, ()).is_ok() {
        events.roundtrip(&mut told).ok()?;
    }
    Some(told.0)
}

impl Frame for System {
    fn title_bar(&self) -> TitlebarOptions {
        // Shown where windows are listed.
        TitlebarOptions { title: Some(dv_platform::app().title.into()), appears_transparent: true, traffic_light_position: None }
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

    fn smoothing(&self) -> TextRenderingMode {
        set().smoothing
    }

    fn code(&self) -> &'static [CodeFont] {
        &[CodeFont::JetBrainsMono, CodeFont::CascadiaCode, CodeFont::FiraCode]
    }
}

/// Linux counts instructions only for administrators.
#[cfg(test)]
pub fn instructions() -> Option<u64> {
    None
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_smoothed_as_gnome_is_set_to() {
        let modes = ["rgba", "grayscale", "none"].map(smoothed);
        assert_eq!(modes, [TextRenderingMode::Subpixel, TextRenderingMode::Grayscale, TextRenderingMode::Grayscale]);
    }
}
