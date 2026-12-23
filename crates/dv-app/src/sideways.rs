//! Lines of code in a card that are wider than it: they scroll sideways together, by a swipe, a wheel
//! with shift or the bar under them.

use crate::diff_pane::HBAR_H;
use crate::review::Review;
use crate::theme::*;
use gpui::{AnyElement, AppContext, Context, InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString, StatefulInteractiveElement, Styled, div, px};

/// Whose lines they are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CodeOf {
    /// The definition's that shows beside a name.
    Definition,
    /// A comment's.
    Comment(u32),
}

/// How far the lines of a card are scrolled.
#[derive(Clone, Default)]
pub struct Sideways {
    pub x: f32,
    /// Where in its bar's thumb a drag took it.
    grab: f32,
}

/// A card's lines wider than it, and the bar under them: where that is (from the card's left edge),
/// how long, and what of how much it shows.
#[derive(Clone, Copy)]
pub struct CodeBar {
    of: CodeOf,
    left: f32,
    track: f32,
    view: f32,
    content: f32,
}

impl CodeBar {
    /// For a card without lines of code.
    pub const NONE: CodeBar = CodeBar { of: CodeOf::Definition, left: 0., track: 0., view: 0., content: 0. };

    /// For lines `content` wide, seen through a `view` from `left`.
    pub fn new(of: CodeOf, left: f32, view: f32, content: f32) -> CodeBar {
        CodeBar { of, left, track: view - 6., view, content }
    }

    fn thumb(&self, x: f32) -> (f32, f32) {
        crate::ui::thumb(self.track, self.view, self.content, x)
    }
}

/// Over what this fills, a wheel that goes sideways is the card's, before what is in it or under it
/// has it: a list takes one with shift (no sideways in it) for down.
pub fn sideways_first(review: gpui::WeakEntity<Review>, bar: CodeBar) -> impl IntoElement {
    let area = |bounds, window: &mut gpui::Window, _: &mut gpui::App| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal);
    let listen = move |_: gpui::Bounds<gpui::Pixels>, area: gpui::Hitbox, window: &mut gpui::Window, _: &mut gpui::App| {
        window.on_mouse_event(move |ev: &gpui::ScrollEvent, phase, window, cx| {
            if phase == gpui::DispatchPhase::Capture && area.should_handle_scroll(window)
                && let Some(dx) = crate::smooth::sideways(ev)
            {
                cx.stop_propagation();
                review.update(cx, |this, cx| this.scroll_code(bar, this.code_x(bar.of) - dx, cx)).ok();
            }
        });
    };
    gpui::canvas(area, listen).absolute().inset_0()
}

impl Review {
    fn code_x(&self, of: CodeOf) -> f32 {
        match of {
            CodeOf::Definition => self.nav.beside.as_ref().map_or(0., |b| b.view.code.x),
            CodeOf::Comment(id) => self.comments.code.get(&id).map_or(0., |c| c.x),
        }
    }

    /// How far the lines of `bar` are scrolled: no further than their end.
    pub fn code_x_in(&self, bar: CodeBar) -> f32 {
        self.code_x(bar.of).min(bar.content - bar.view)
    }

    fn code_mut(&mut self, of: CodeOf) -> Option<&mut Sideways> {
        match of {
            CodeOf::Definition => self.nav.beside.as_mut().map(|b| &mut b.view.code),
            CodeOf::Comment(id) => Some(self.comments.code.entry(id).or_default()),
        }
    }

    /// Scrolls the lines of `bar` sideways to `x` (clamped).
    fn scroll_code(&mut self, bar: CodeBar, x: f32, cx: &mut Context<Self>) {
        let x = x.clamp(0., (bar.content - bar.view).max(0.));
        if let Some(code) = self.code_mut(bar.of)
            && code.x != x
        {
            code.x = x;
            cx.notify();
        }
    }

    /// Under a card's lines wider than it: how far they are scrolled sideways, and a thumb to drag (a
    /// press beside it takes it there).
    pub fn code_bar(&self, bar: CodeBar, cx: &mut Context<Self>) -> AnyElement {
        let (start, thumb) = bar.thumb(self.code_x_in(bar));
        let name: SharedString = match bar.of {
            CodeOf::Definition => "peek-hbar".into(),
            CodeOf::Comment(id) => format!("comment-hbar-{id}").into(),
        };
        let (group, selector) = (name.clone(), name.to_string());
        let at = crate::ui::Bounds::default();
        let press = at.clone();
        div()
            .id(name.clone())
            .debug_selector(move || selector)
            .group(name)
            .absolute()
            .bottom_0()
            .left(px(bar.left))
            .w(px(bar.track))
            .h(px(HBAR_H))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if let Some(track) = press.get() {
                        this.code_bar_to(bar, f32::from(ev.position.x - track.left()), true, cx);
                    }
                }),
            )
            .on_drag(bar, |_, _, _, cx| cx.new(|_| crate::ui::Nothing))
            .on_drag_move(cx.listener(move |this, ev: &gpui::DragMoveEvent<CodeBar>, _, cx| {
                // Every bar is told of every drag.
                let dragged = *ev.drag(cx);
                if dragged.of == bar.of {
                    this.code_bar_to(dragged, f32::from(ev.event.position.x - ev.bounds.left()), false, cx);
                }
            }))
            .child(gpui::canvas(move |bounds, _, _| at.set(Some(bounds)), |_, _, _, _| ()).absolute().inset_0())
            .child(
                div()
                    .absolute()
                    .left(px(start))
                    .w(px(thumb))
                    .bottom(px(2.))
                    .h(px(6.))
                    .rounded(px(5.))
                    .bg(ca(THUMB))
                    .group_hover(group, |s| s.h(px(9.)).bg(ca(THUMB_HOVER))),
            )
            .into_any_element()
    }

    /// The pointer, `at` along the bar, pressed (`press`) or dragged it.
    fn code_bar_to(&mut self, bar: CodeBar, at: f32, press: bool, cx: &mut Context<Self>) {
        let (start, thumb) = bar.thumb(self.code_x_in(bar));
        let Some(code) = self.code_mut(bar.of) else { return };
        if press {
            code.grab = if (start..=start + thumb).contains(&at) { at - start } else { thumb / 2. };
        }
        let to = at - code.grab;
        self.scroll_code(bar, crate::ui::thumb_scroll(bar.track, bar.view, bar.content, thumb, to), cx);
    }
}
