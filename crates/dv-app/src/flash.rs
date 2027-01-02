//! What is gone to, a file or a message of a comment, is outlined for a moment, so that the eye
//! finds it: the outline, always right on its edge, shrinks from thick to thin while the view
//! glides there, stays until the eye has caught up, then fades.

use crate::diff_pane::{CARD_GAP, CARD_INSET, CARD_RADIUS, file_span};
use crate::review::Review;
use crate::smooth::GLIDE;
use crate::theme::*;
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, Task, Window, div, px};
use std::time::{Duration, Instant};

/// Until it begins to fade: the view moved first, and the eye followed it.
const STAYS: Duration = GLIDE.saturating_add(Duration::from_millis(650));
const FADE: Duration = Duration::from_millis(400);
pub const LASTS: Duration = STAYS.saturating_add(FADE);
/// How thick the outline is at first, and once it has shrunk.
const THICK: f32 = 4.;
const THIN: f32 = 2.;
/// It also covers the card's own border: nothing shows between them.
const OVER: f32 = 1.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
    File(usize),
    /// A message of a comment, by their numbers.
    Message(u32, u32),
}

pub struct Flash {
    pub on: On,
    /// When it was first drawn.
    began: Option<Instant>,
    /// Wakes it to fade: until then it stands still, and no frame is asked for.
    wakes: Option<Task<()>>,
    fades: bool,
    /// How thick the outline is in this frame, and how much of it shows.
    now: (f32, f32),
}

impl Flash {
    pub fn file(file: usize) -> Flash {
        Flash::on(On::File(file))
    }

    pub fn message(thread: u32, message: u32) -> Flash {
        Flash::on(On::Message(thread, message))
    }

    fn on(on: On) -> Flash {
        Flash { on, began: None, wakes: None, fades: false, now: (0., 0.) }
    }

    /// Whether it was drawn.
    #[cfg(test)]
    pub fn has_begun(&self) -> bool {
        self.began.is_some()
    }

    /// The outline over a message of a comment, inside its edges: the card cuts off the rest.
    pub fn around_message(&self, thread: u32, message: u32) -> Option<AnyElement> {
        let (thick, opacity) = self.now;
        (self.on == On::Message(thread, message) && opacity > 0.)
            .then(|| div().absolute().inset_0().rounded(px(crate::glass::ROW_RADIUS)).border(px(thick)).border_color(c(ACCENT)).opacity(opacity).into_any_element())
    }
}

/// How thick the outline is, and how much of it shows, `t` after it began; `None` once it is
/// over.
fn at(t: Duration) -> Option<(f32, f32)> {
    let part = |t: Duration, of: Duration| (t.as_secs_f32() / of.as_secs_f32()).min(1.);
    let left = (1. - part(t, GLIDE)).powi(3);
    let fade = part(t.saturating_sub(STAYS), FADE);
    (t < LASTS).then_some((THIN + (THICK - THIN) * left, 1. - fade * fade))
}

impl Review {
    /// The outline as of this frame (asks for the next one while it changes): a file's. A
    /// message's is drawn with it.
    pub fn render_flash(&mut self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let flash = self.shown.flash.as_mut()?;
        let shown = match flash.on {
            On::File(file) => self.shown.doc.as_ref().is_some_and(|d| d.is_shown(file)) && (!self.one_file || file == self.shown.view_file),
            On::Message(..) => true,
        };
        if !shown || self.file.is_some() {
            self.shown.flash = None;
            return None;
        }
        // Nobody sees the window yet: it begins with it.
        if crate::entrance::opening(cx) {
            return None;
        }
        let t = flash.began.get_or_insert_with(Instant::now).elapsed();
        let Some((thick, opacity)) = at(t) else {
            self.shown.flash = None;
            return None;
        };
        if flash.wakes.is_none() {
            let stays = cx.background_executor().timer(STAYS);
            flash.wakes = Some(cx.spawn(async move |this, cx| {
                stays.await;
                this.update(cx, |this, cx| {
                    if let Some(flash) = &mut this.shown.flash {
                        flash.fades = true;
                    }
                    cx.notify();
                })
                .ok();
            }));
        }
        if t < GLIDE || flash.fades {
            window.request_animation_frame();
        }
        let thick = if cx.reduce_motion() { THIN } else { thick };
        flash.now = (thick, opacity);
        let On::File(file) = flash.on else { return None };
        let (y, h) = (self.scroll_y(), self.viewport_height());
        let (pinned, push) = self.sticky_header();
        let doc = self.shown.doc.as_ref()?;
        let mut top = self.shown.layout.top(doc.file_rows[file] as usize) + snap(CARD_GAP) - y;
        if pinned == file {
            top = top.max(push + snap(CARD_GAP));
        }
        let bottom = self.shown.layout.top(file_span(doc, file).end) - y;
        if bottom < 0. || top > h {
            return None;
        }
        // Out of view the edges needn't be where they are.
        let (top, bottom) = (top.max(-50.) - thick, bottom.min(h + 50.) + thick);
        Some(
            div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .opacity(opacity)
                .child(
                    div()
                        .absolute()
                        .top(px(top))
                        .h(px(bottom - top))
                        .left(px(CARD_INSET - thick))
                        .right(px(CARD_INSET - thick))
                        .rounded(radius(CARD_RADIUS + thick))
                        .border(px(thick + OVER))
                        .border_color(c(ACCENT)),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinks_stays_then_fades() {
        assert_eq!(at(Duration::ZERO), Some((THICK, 1.)));
        let (thick, opacity) = at(GLIDE / 2).unwrap();
        assert!(thick > THIN && thick < THICK && opacity == 1., "{thick} {opacity}");
        assert_eq!(at(GLIDE), Some((THIN, 1.)));
        // Long enough to be found after the view stopped moving.
        assert_eq!(at(GLIDE + Duration::from_millis(600)), Some((THIN, 1.)));
        let (thick, opacity) = at(LASTS - FADE / 2).unwrap();
        assert!(thick == THIN && opacity > 0. && opacity < 1., "{thick} {opacity}");
        assert_eq!(at(LASTS), None);
        assert!(LASTS < Duration::from_millis(1500));
    }
}
