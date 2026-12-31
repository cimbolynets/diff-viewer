//! How the window comes up: with its diff, where it was read, and with the comments on it, which
//! would push the code down if they came later. It stays off the screen until that is there, but no
//! longer than [`PATIENCE`] and then [`REST`], and fades in with what there is by then. What comes
//! later (the sidebar's repositories, a background drawn for the first time, a slow diff) takes its
//! place on its own ([`Arrival`]), also in tabs opened afterwards.

use crate::workspace::Workspace;
use gpui::{App, Entity, Global, Window};
use std::time::{Duration, Instant};

/// How long the window waits for a slow diff: nothing may keep it away.
const PATIENCE: Duration = Duration::from_millis(300);
/// How long a diff that is there isn't shown yet, for what would still change the code in view.
pub const REST: Duration = Duration::from_millis(800);
const FADE: Duration = Duration::from_millis(160);
/// How long a tab keeps the look of the one whose place it took while its diff comes: after that it
/// is shown as it comes.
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
            let mut came = None;
            // Looked at again and again instead of told: whatever goes wrong, it ends.
            loop {
                let waited = cx.background_executor().now() - opened;
                let come = cx.update(|_, cx| {
                    let (read, whole) = ws.update(cx, |ws, cx| (ws.settle(cx), ws.is_whole(cx)));
                    (read && crate::backdrop::is_there(cx), whole)
                });
                let (there, whole) = come.unwrap_or((true, true));
                if there {
                    came.get_or_insert(waited);
                }
                if came.map_or(waited >= PATIENCE, |at| whole || waited - at >= REST) {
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
                (crate::system::desktop().shower(window), cx.reduce_motion())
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
pub struct Arrival {
    came: Option<Instant>,
    /// It isn't seen yet, for what is still to come in it.
    waits: bool,
}

impl Arrival {
    pub fn now(cx: &App) -> Arrival {
        Arrival { came: Some(cx.background_executor().now()), waits: false }
    }

    /// It came, but is seen only once it is [`whole`](Arrival::opacity), or after [`REST`].
    pub fn in_one_piece(cx: &App) -> Arrival {
        Arrival { waits: true, ..Arrival::now(cx) }
    }

    /// Whether it is fading in still.
    #[cfg(test)]
    pub fn fading(&self) -> bool {
        self.came.is_some()
    }

    /// Whether it isn't seen yet.
    pub fn waits(&self) -> bool {
        self.waits
    }

    /// How much of it shows in this frame (and asks for the next one until it all does). `whole`:
    /// nothing is still to come that would change what is seen of it.
    pub fn opacity(&mut self, whole: bool, window: &Window, cx: &App) -> f32 {
        let Some(came) = self.came else { return 1. };
        let mut since = cx.background_executor().now() - came;
        if self.waits && !opening(cx) {
            if !whole && since < REST {
                window.request_animation_frame();
                return 0.;
            }
            (*self, since) = (Arrival::now(cx), Duration::ZERO);
        }
        let t = since.as_secs_f32() / FADE.as_secs_f32();
        // The window fades in with it.
        if t >= 1. || opening(cx) || cx.reduce_motion() {
            *self = Arrival::default();
            return 1.;
        }
        window.request_animation_frame();
        // Quick at first, then settling.
        1. - (1. - t) * (1. - t)
    }
}
