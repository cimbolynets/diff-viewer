//! What the app needs of the operating system where GPUI has a part in it: an interface for each
//! purpose, and an implementation of each for every system. The rest of the app asks for an
//! interface ([`desktop`], [`editors`], ...) and never names a system. What needs no GPUI is in
//! [`dv_platform`].

// The one place that picks the system.
#[cfg_attr(target_os = "macos", path = "macos/mod.rs")]
#[cfg_attr(target_os = "linux", path = "linux/mod.rs")]
mod current;

// What needs nothing of its system is tested on every one.
#[cfg(all(test, not(target_os = "linux")))]
#[path = "linux/entries.rs"]
#[allow(dead_code)]
mod entries;

mod keys;

use crate::editor::Editor;
use crate::fonts::CodeFont;
use current::System;
pub use keys::Keys;
#[cfg(test)]
pub use keys::{Mac, Pc};
#[cfg(all(test, feature = "dev-tools"))]
pub use keys::pressed;
use gpui::{App, Image, Pixels, Point, TextRenderingMode, TitlebarOptions, Window, WindowButton};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

#[cfg(test)]
pub use current::{instructions, renderer};

pub fn desktop() -> &'static dyn Desktop {
    &System
}

pub fn editors() -> &'static dyn Editors {
    #[cfg(test)]
    if let Some(of) = EDITORS.get() {
        return of;
    }
    &System
}

#[cfg(test)]
thread_local! {
    /// In place of the system's, in a test that says which are installed.
    pub static EDITORS: std::cell::Cell<Option<&'static dyn Editors>> = const { std::cell::Cell::new(None) };
}

pub fn frame() -> &'static dyn Frame {
    &System
}

pub fn fonts() -> &'static dyn Fonts {
    &System
}

pub fn keys() -> &'static dyn Keys {
    // Scripted runs can show another system's.
    #[cfg(feature = "dev-tools")]
    if let Some(of) = std::env::var_os("DV_KEYS") {
        return if of == "pc" { &keys::Pc } else { &keys::Mac };
    }
    &current::KEYS
}

/// The desktop: what the user has set for all apps, and its windows and wheel, beyond what GPUI has.
pub trait Desktop: Sync {
    /// The user's setting to see less through windows.
    fn reduce_transparency(&self) -> bool;

    /// Whether the desktop is blurred behind a window that is see-through: text over it can't be read
    /// otherwise.
    fn blurs_desktop(&self) -> bool;

    /// The user's setting to see less move.
    fn reduce_motion(&self) -> bool;

    /// The app is about to show itself: what the desktop has to know of it by then.
    fn app_starts(&self);

    /// Why no window can be opened, for the user, where GPUI's reason is `e`.
    fn why_no_window(&self, e: &str) -> String;

    /// Tells the user `why` there is no window, in the desktop's own way, once the app's loop has ended. Waits until it is told.
    fn say_without_window(&self, why: &str);

    /// Shows `window`, opened without being shown, fading in over the time given if the system can:
    /// to be called once the app isn't borrowed any more, as the system may call back into it.
    fn shower(&self, window: &Window) -> Box<dyn FnOnce(Duration)>;

    /// Keeps a scripted run's window out of the user's way: not seen, nor clicked, nor switched to.
    /// Whether it is.
    #[cfg(feature = "dev-tools")]
    fn hide(&self, window: &Window) -> bool;

    /// How long ago the wheel event being handled happened, if the system says.
    fn wheel_age(&self) -> Option<Duration>;

    /// The wheel event being handled, `lines` by GPUI, in clicks of the wheel: before the system makes
    /// more or less of them. `None` if it isn't a notched wheel's event (but a trackpad's, a script's),
    /// or the system doesn't say.
    fn wheel_clicks(&self, lines: Point<f32>) -> Option<Point<f32>>;

    /// What the system counts as this process's own memory, as it writes it.
    #[cfg(feature = "dev-tools")]
    fn memory(&self) -> Option<String>;
}

/// The installed apps that edit code. Finding them can take long: it can be done on any thread.
pub trait Editors: Sync {
    /// The command that opens a file in its default app.
    fn default_command(&self) -> &'static str;

    /// The app at `path`, whatever it is.
    fn at(&self, path: PathBuf) -> Option<Editor>;

    /// The installed app that the system knows as `id`.
    fn find(&self, id: &str) -> Option<Editor>;

    /// The editors installed here, by name: known ones, and any built on VS Code.
    fn installed(&self) -> Vec<Editor>;

    fn icon(&self, editor: &Editor) -> Option<Arc<Image>>;

    /// The command that opens `file` at `line` in the app; at its start if the app has no known way to
    /// be told the line.
    fn command(&self, editor: &Editor, file: &Path, line: u32) -> Vec<String>;
}

/// The window's frame, whose title bar the app draws itself.
pub trait Frame: Sync {
    fn title_bar(&self) -> TitlebarOptions;

    /// The room that the system's own buttons take at the left of the title bar, with the space around
    /// them.
    fn left(&self) -> f32;

    /// The window's buttons that are the app's to draw, as the system draws none: at the left end of
    /// the title bar, and at the right.
    fn buttons(&self, window: &Window, cx: &App) -> [Vec<WindowButton>; 2];

    /// How round the window's corners are, where the app draws them.
    fn radius(&self) -> f32;

    /// What a double-click on the title bar does.
    fn double_clicked(&self, window: &Window);

    /// What a click with the right button does.
    fn right_clicked(&self, at: Point<Pixels>, window: &Window);
}

/// The fonts there are without the app bringing them.
pub trait Fonts: Sync {
    /// The interface's.
    fn text(&self) -> &'static str;

    /// Code in the interface.
    fn mono(&self) -> &'static str;

    /// How the user has the edges of characters smoothed.
    fn smoothing(&self) -> TextRenderingMode;

    /// The code's, until another is chosen.
    fn code(&self) -> CodeFont;

    /// A text system apart from the app's, with the installed fonts.
    fn text_system(&self) -> Arc<dyn gpui::PlatformTextSystem>;
}
