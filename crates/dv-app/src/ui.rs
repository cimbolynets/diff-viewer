//! Shared pieces: tooltips, the error panel, and the widths of the resizable panels.

use crate::review::app_icon;
use crate::glass::{self, Glass};
use crate::theme::*;
use gpui::{
    AnyElement, App, AppContext, Context, FontWeight, Global, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use std::time::Duration;

const TIP_DELAY: Duration = Duration::from_millis(300);

/// A tooltip: what the control does, and its shortcut.
pub struct Tip {
    label: SharedString,
    keys: Option<SharedString>,
}

impl Render for Tip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        // The outer padding keeps the card off the pointer.
        div().pl(px(10.)).pt(px(14.)).child(
            glass::bar(div()
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(24.))
                .px(px(8.))
                .font_family(UI_FONT)
                .text_size(tx(12.))
                .text_color(c(FG))
                .whitespace_nowrap()
                .child(self.label.clone())
                .when_some(self.keys.clone(), |d, k| d.child(div().text_color(c(FG_DIM)).child(k)))),
        )
    }
}

pub trait TipExt: StatefulInteractiveElement + Sized {
    /// A tooltip shown after a short hover.
    fn tip(self, label: impl Into<SharedString>) -> Self {
        self.tip_keys(label, None)
    }

    /// A tooltip with the shortcut beside the label.
    fn tip_keys(self, label: impl Into<SharedString>, keys: Option<&'static str>) -> Self {
        let label = label.into();
        let keys = keys.map(SharedString::from);
        self.tooltip_show_delay(TIP_DELAY)
            .tooltip(move |_, cx| cx.new(|_| Tip { label: label.clone(), keys: keys.clone() }).into())
    }
}

impl<T: StatefulInteractiveElement> TipExt for T {}

/// Why something couldn't be shown: a title, git's (or the system's) message, and actions.
pub fn error_panel(title: impl Into<SharedString>, detail: impl Into<SharedString>, actions: Vec<AnyElement>) -> gpui::Div {
    let detail: SharedString = detail.into();
    div().size_full().flex().items_center().justify_center().p(px(24.)).child(
        div()
            .max_w(px(560.))
            .flex()
            .gap(px(12.))
            .p(px(16.))
            .rounded(px(14.))
            .border_1()
            .border_color(ca(ERROR_BORDER))
            .bg(c(TOAST_BG))
            .child(app_icon("triangle-alert").size(px(18.)).flex_none().text_color(c(ERROR_FG)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(div().text_size(tx(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(c(FG)).child(title.into()))
                    .when(!detail.is_empty(), |d| {
                        d.child(div().font_family(MONO_FONT).text_size(tx(12.)).text_color(c(FG_MUTED)).child(detail))
                    })
                    .when(!actions.is_empty(), |d| d.child(div().flex().gap(px(8.)).pt(px(6.)).children(actions))),
            ),
    )
}

/// A small text button for panels and toasts.
pub fn text_button(id: impl Into<gpui::ElementId>, label: impl Into<SharedString>) -> gpui::Stateful<gpui::Div> {
    plain_button(id, label).hover(|s| s.bg(ca(GLASS_BUTTON_HOVER)))
}

/// The one that does what is asked about.
pub fn main_button(id: impl Into<gpui::ElementId>, label: impl Into<SharedString>) -> gpui::Stateful<gpui::Div> {
    plain_button(id, label).bg(c(ACCENT)).border_color(c(ICON_ACTIVE)).text_color(c(ON_ACCENT)).hover(|s| s.opacity(0.9))
}

fn plain_button(id: impl Into<gpui::ElementId>, label: impl Into<SharedString>) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id.into())
        .h(px(26.))
        .px(px(10.))
        .flex()
        .items_center()
        .glass_button()
        .text_size(tx(12.))
        .text_color(c(FG))
        .cursor_pointer()
        .child(label.into())
}

/// A transient message above the status bar, with a close button.
pub fn toast(text: SharedString, on_close: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .max_w(px(640.))
        .pl(px(12.))
        .pr(px(6.))
        .py(px(6.))
        .rounded(px(18.))
        .border_1()
        .border_color(ca(TOAST_BORDER))
        .bg(c(TOAST_BG))
        .shadow(glass::card_shadow())
        .text_size(tx(12.5))
        .text_color(c(FG))
        .child(app_icon("triangle-alert").size(px(15.)).flex_none().text_color(c(ERROR_FG)))
        .child(div().min_w_0().child(text))
        .child(
            div()
                .id("toast-close")
                .size(px(22.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .text_color(c(FG_DIM))
                .cursor_pointer()
                .hover(|s| s.bg(ca(HOVER_STRONG)))
                .child(gpui_component::Icon::new(gpui_component::IconName::Close).size(px(12.)))
                .on_click(on_close),
        )
}

// ---- scrollbars -----------------------------------------------------------------------

/// Top and height of a scrollbar thumb in a track `track` tall, for a list `content` tall
/// scrolled to `y` with `view` of it visible; at least 24 px so it can be grabbed.
/// A list's scrollbar thumb is never shorter than this, so a long list's stays easy to grab.
pub const THUMB_MIN: f32 = 40.;

pub fn thumb(track: f32, view: f32, content: f32, y: f32) -> (f32, f32) {
    let h = (track * view / content.max(1.)).clamp(THUMB_MIN.min(track), track);
    let max = (content - view).max(0.);
    let top = if max > 0. { (y / max).clamp(0., 1.) * (track - h) } else { 0. };
    (top, h)
}

/// The scroll position that puts the thumb's top at `top` (inverse of [`thumb`]).
pub fn thumb_scroll(track: f32, view: f32, content: f32, h: f32, top: f32) -> f32 {
    let max = (content - view).max(0.);
    if track - h <= 0. { 0. } else { (top / (track - h)).clamp(0., 1.) * max }
}

/// A drag of a list's scrollbar thumb. Every scrollbar on screen sees every such drag
/// (GPUI's drag-move fires everywhere), so each one acts only on its own `id`.
pub struct ScrollDrag {
    id: &'static str,
    handle: gpui::ScrollHandle,
}

thread_local! {
    /// Where in the thumb the current drag took it. The scrollbar is rebuilt every frame
    /// (the press itself re-renders it), so this can't live in the element; one drag at a time.
    static GRAB: std::cell::Cell<f32> = const { std::cell::Cell::new(0.) };
}

/// A thin scrollbar over the right edge of the list `handle` scrolls (put it in a
/// `relative` parent beside the scrolling element). Nothing when the list fits.
pub fn scrollbar(id: &'static str, handle: &gpui::ScrollHandle) -> AnyElement {
    let b = handle.bounds();
    let view = f32::from(b.size.height);
    let max = f32::from(handle.max_offset().y);
    if max < 1. || view < 1. {
        return div().into_any_element();
    }
    let content = max + view;
    let y = (-f32::from(handle.offset().y)).clamp(0., max);
    let (top, h) = thumb(view, view, content, y);
    let group: SharedString = format!("{id}-group").into();
    let press = {
        let handle = handle.clone();
        move |ev: &gpui::MouseDownEvent, window: &mut Window, cx: &mut App| {
            cx.stop_propagation();
            let b = handle.bounds();
            let at = f32::from(ev.position.y - b.origin.y);
            let g = if (top..=top + h).contains(&at) { at - top } else { h / 2. };
            GRAB.set(g);
            let y = thumb_scroll(view, view, content, h, at - g);
            handle.set_offset(gpui::point(px(0.), px(-y)));
            window.refresh();
        }
    };
    div()
        .id(id)
        .group(group.clone())
        .absolute()
        .top_0()
        .bottom_0()
        .right_0()
        .w(px(14.))
        .on_mouse_down(gpui::MouseButton::Left, press)
        .on_drag(ScrollDrag { id, handle: handle.clone() }, |_, _, _, cx| cx.new(|_| Nothing))
        .on_drag_move(move |ev: &gpui::DragMoveEvent<ScrollDrag>, window, cx| {
            let d = ev.drag(cx);
            if d.id != id {
                return;
            }
            let b = d.handle.bounds();
            let at = f32::from(ev.event.position.y - b.origin.y);
            let y = thumb_scroll(view, view, content, h, at - GRAB.get());
            d.handle.set_offset(gpui::point(px(0.), px(-y)));
            window.refresh();
        })
        .child(
            div()
                .absolute()
                .top(px(top))
                .right(px(3.))
                .w(px(6.))
                .h(px(h))
                .rounded(px(5.))
                .bg(ca(THUMB))
                .group_hover(group, |s| s.w(px(10.)).bg(ca(THUMB_HOVER))),
        )
        .into_any_element()
}

// ---- panel widths ---------------------------------------------------------------------

pub const SIDEBAR_W: f32 = 256.;
pub const SIDE_PANEL_W: f32 = 300.;
const SIDEBAR_MIN: f32 = 180.;
const SIDEBAR_MAX: f32 = 520.;
const SIDE_PANEL_MIN: f32 = 200.;
const SIDE_PANEL_MAX: f32 = 720.;
/// What the diff keeps when the panels grow.
const DIFF_MIN: f32 = 320.;

/// Widths of the workspace sidebar and the Files/Commits panel, shared by every tab.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panels {
    pub sidebar_open: bool,
    pub sidebar_w: f32,
    pub side_w: f32,
    pub side_open: bool,
}

impl Default for Panels {
    fn default() -> Panels {
        Panels { sidebar_open: true, sidebar_w: SIDEBAR_W, side_w: SIDE_PANEL_W, side_open: true }
    }
}

impl Global for Panels {}

pub fn panels(cx: &App) -> Panels {
    cx.try_global::<Panels>().copied().unwrap_or_default()
}

pub fn set_panels(cx: &mut App, f: impl FnOnce(&mut Panels)) {
    let mut p = panels(cx);
    f(&mut p);
    cx.set_global(p);
}

/// Which edge a resize handle drags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Sidebar,
    SidePanel,
}

/// The drag of a resize handle (GPUI needs a view to draw; it draws nothing).
pub struct Resize(pub Edge);

pub struct Nothing;

impl Render for Nothing {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// A handle on the right edge of a panel (which must be `relative`); double-click resets it.
pub fn resize_handle(edge: Edge) -> gpui::Stateful<gpui::Div> {
    let id = match edge {
        Edge::Sidebar => "resize-sidebar",
        Edge::SidePanel => "resize-side-panel",
    };
    div()
        .id(id)
        .absolute()
        .top_0()
        .bottom_0()
        .right(px(-3.))
        .w(px(6.))
        .cursor_col_resize()
        .hover(|s| s.bg(ca(RESIZE_HOVER)))
        .on_drag(Resize(edge), |_, _, _, cx| cx.new(|_| Nothing))
        .on_click(move |ev, _, cx| {
            if ev.click_count() == 2 {
                set_panels(cx, |p| match edge {
                    Edge::Sidebar => p.sidebar_w = SIDEBAR_W,
                    Edge::SidePanel => p.side_w = SIDE_PANEL_W,
                });
            }
        })
}

/// New widths after dragging `edge` to window x `x`; `left` is where its panel starts.
pub fn resized(p: Panels, edge: Edge, x: f32, left: f32, window_w: f32) -> Panels {
    let mut p = p;
    match edge {
        Edge::Sidebar => {
            let others = if p.side_open { p.side_w } else { 0. };
            p.sidebar_w = (x - left).clamp(SIDEBAR_MIN, SIDEBAR_MAX.min(window_w - others - DIFF_MIN).max(SIDEBAR_MIN));
        }
        Edge::SidePanel => {
            p.side_w = (x - left).clamp(SIDE_PANEL_MIN, SIDE_PANEL_MAX.min(window_w - left - DIFF_MIN).max(SIDE_PANEL_MIN));
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumb_follows_the_scroll_and_maps_back() {
        // 400 px of a 2,000 px list in a 400 px track.
        assert_eq!(thumb(400., 400., 2000., 0.), (0., 80.));
        assert_eq!(thumb(400., 400., 2000., 1600.), (320., 80.), "at the end");
        assert_eq!(thumb(400., 400., 2000., 800.), (160., 80.));
        assert_eq!(thumb(400., 400., 100_000., 0.).1, THUMB_MIN, "never shorter than THUMB_MIN");
        assert_eq!(THUMB_MIN, 40.);
        assert_eq!(thumb_scroll(400., 400., 2000., 80., 160.), 800.);
        assert_eq!(thumb_scroll(400., 400., 2000., 80., 999.), 1600., "clamped");
        assert_eq!(thumb_scroll(400., 400., 2000., 80., -5.), 0.);
    }

    #[test]
    fn resizing_stays_within_limits_and_leaves_room_for_the_diff() {
        let p = Panels::default();
        assert_eq!(resized(p, Edge::SidePanel, 256. + 410., 256., 1600.).side_w, 410.);
        assert_eq!(resized(p, Edge::SidePanel, 256. + 50., 256., 1600.).side_w, SIDE_PANEL_MIN);
        assert_eq!(resized(p, Edge::SidePanel, 1500., 256., 1600.).side_w, SIDE_PANEL_MAX);
        // A narrow window: the diff keeps DIFF_MIN.
        assert_eq!(resized(p, Edge::SidePanel, 900., 256., 1000.).side_w, 1000. - 256. - DIFF_MIN);
        assert_eq!(resized(p, Edge::Sidebar, 330., 0., 1600.).sidebar_w, 330.);
        assert_eq!(resized(p, Edge::Sidebar, 90., 0., 1600.).sidebar_w, SIDEBAR_MIN);
    }
}
