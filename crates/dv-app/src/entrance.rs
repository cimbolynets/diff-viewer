//! How the window comes up: in one piece. It stays off the screen until what it opens with is
//! there (the background, the diff with its commits and comments, the sidebar), or for
//! [`PATIENCE`], and fades in with what there is by then. What comes later fades in on its own
//! ([`Arrival`]), also in tabs opened afterwards.

use crate::workspace::Workspace;
use gpui::{App, Entity, Global, Window};
use std::time::{Duration, Instant};

/// How long the window waits for a slow diff.
const PATIENCE: Duration = Duration::from_millis(500);
/// And for its background, which is quick to draw: nothing may keep the window away.
const LAST: Duration = Duration::from_millis(1500);
const FADE: Duration = Duration::from_millis(160);
/// How long a tab keeps the look of the one whose place it took while it comes: after that it is
/// shown as it comes.
pub const HOLD: Duration = Duration::from_millis(300);
/// What one frame measures is laid out in the next: text wraps to the width it has, comments
/// get their height, and a line asked for is gone to.
const FRAMES: usize = 4;

/// When the window was shown; none while it isn't yet.
struct Shown(Option<Instant>);

impl Global for Shown {}

pub fn opening(cx: &App) -> bool {
    cx.try_global::<Shown>().is_some_and(|s| s.0.is_none())
}

/// Whether the window is coming up: what it shows was read just now.
pub fn just_opened(cx: &App) -> bool {
    cx.try_global::<Shown>().is_some_and(|s| s.0.is_none_or(|at| at.elapsed() < Duration::from_secs(1)))
}

/// Brings up `window`, which was opened without being shown. A scripted run's stays hidden
/// (`background`), and only goes through the same steps.
pub fn begin(ws: Entity<Workspace>, background: bool, window: &mut Window, cx: &mut App) {
    cx.set_global(Shown(None));
    window
        .spawn(cx, async move |cx| {
            let opened = cx.background_executor().now();
            // Looked at again and again instead of told: whatever goes wrong, it ends.
            loop {
                let waited = cx.background_executor().now() - opened;
                let there = cx.update(|_, cx| {
                    let drawn = !crate::backdrop::drawing(cx);
                    let settled = ws.update(cx, |ws, cx| ws.settle(cx));
                    drawn && (settled || waited >= PATIENCE)
                });
                if waited >= LAST || there.unwrap_or(true) {
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(8)).await;
            }
            let shown = cx.update(|window, cx| {
                // A window off the screen gets no frames: they are drawn here.
                for _ in 0..FRAMES {
                    window.refresh();
                    window.draw(cx).clear(cx);
                }
                window.refresh();
                cx.set_global(Shown(Some(Instant::now())));
                (crate::os::shower(window), cx.reduce_motion())
            });
            // Not while the app is borrowed: the system calls back into it.
            if let Ok((show, still)) = shown
                && !background
            {
                show(if still { Duration::ZERO } else { FADE });
            }
        })
        .detach();
}

/// When something came that the window was already waiting for: it fades in.
#[derive(Default)]
pub struct Arrival(Option<Instant>);

impl Arrival {
    pub fn now() -> Arrival {
        Arrival(Some(Instant::now()))
    }

    /// Whether it is fading in still.
    #[cfg(test)]
    pub fn fading(&self) -> bool {
        self.0.is_some()
    }

    /// How much of it shows in this frame (and asks for the next one until it all does).
    pub fn opacity(&mut self, window: &Window, cx: &App) -> f32 {
        let Some(came) = self.0 else { return 1. };
        let t = came.elapsed().as_secs_f32() / FADE.as_secs_f32();
        // The window fades in with it.
        if t >= 1. || opening(cx) || cx.reduce_motion() {
            self.0 = None;
            return 1.;
        }
        window.request_animation_frame();
        // Quick at first, then settling.
        1. - (1. - t) * (1. - t)
    }
}
