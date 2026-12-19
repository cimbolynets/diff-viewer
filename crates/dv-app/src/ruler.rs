//! Overview ruler beside the diff, and its scrollbar: added and removed lines, search
//! matches and the viewport (the thumb), for the whole diff (or the one file shown).
//! Drag the thumb to scroll; click elsewhere to jump there.

use crate::review::Review;
use crate::glass;
use crate::theme::*;
use crate::vlist::Layout;
use dv_core::doc::NO_ROW;
use dv_core::model::LineKind;
use dv_core::search::SearchResult;
use dv_core::{DiffDocument, RowKind};
use gpui::{
    AppContext, Bounds, Context, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels,
    StatefulInteractiveElement, Styled, canvas, div, fill, point, px, size,
};
use std::cell::Cell;
use std::rc::Rc;

pub const RULER_W: f32 = 14.;
/// Between the ruler and the window's edge.
const RULER_INSET: f32 = 4.;
/// Pixels per bucket.
const BUCKET: f32 = 2.;
const ADD: u8 = 1;
const DEL: u8 = 2;
const HIT: u8 = 4;

/// Change and match marks per bucket, rebuilt when what they summarize changes.
#[derive(Default)]
pub struct Ruler {
    key: (usize, u32, u32, u64),
    buckets: Rc<Vec<u8>>,
    pub bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// While dragging: where in the thumb it was grabbed (pixels from its top).
    pub grab: Option<f32>,
    hovered: bool,
}

/// A drag of the ruler's thumb (draws nothing; the thumb moves).
pub struct RulerDrag;

impl Ruler {
    /// Marks for `doc` laid out as `layout`, and `search`'s matches; `results` names those
    /// matches (it changes whenever they do).
    pub fn update(&mut self, doc: &DiffDocument, layout: &Layout, height: f32, search: &SearchResult, results: u64) {
        let key = (doc.rows.len(), layout.total().to_bits(), height.to_bits(), results);
        if key == self.key && !self.buckets.is_empty() {
            return;
        }
        self.key = key;
        let n = (height / BUCKET).ceil().max(1.) as usize;
        let mut buckets = vec![0u8; n];
        let total = layout.total().max(1.);
        let at = |y: f32| ((y / total * n as f32) as usize).min(n - 1);
        // Every bucket a row covers, so a short diff fills its ruler.
        let span = |ix: usize| at(layout.top(ix))..=at(layout.top(ix) + layout.height(ix) - 0.01);
        for (ix, row) in doc.rows.iter().enumerate() {
            if row.kind != RowKind::Line || layout.height(ix) == 0. {
                continue;
            }
            // Both sides of a split row.
            let kind = |l: u32| if l == NO_ROW { None } else { Some(doc.diff.lines[l as usize].kind) };
            let bit = [kind(row.index), kind(row.right)].into_iter().fold(0, |b, k| match k {
                Some(LineKind::Added) => b | ADD,
                Some(LineKind::Removed) => b | DEL,
                _ => b,
            });
            if bit == 0 {
                continue;
            }
            for b in span(ix) {
                buckets[b] |= bit;
            }
        }
        for m in &search.matches {
            if let Some(r) = doc.line_row(m.line)
                && layout.height(r as usize) > 0.
            {
                buckets[at(layout.top(r as usize))] |= HIT;
            }
        }
        self.buckets = Rc::new(buckets);
    }
}

/// The thumb's top and height in a ruler `height` tall, for content `content` tall of
/// which `viewport` is in view from `y`: as tall as the share in view, but at least 20 px
/// (so it can be grabbed), and at the bottom when the view is at the end.
fn thumb(height: f32, content: f32, viewport: f32, y: f32) -> (f32, f32) {
    let h = (height * (viewport / content.max(1.)).min(1.)).max(20.).min(height);
    let end = (content - viewport).max(0.);
    let top = if end > 0. { (height - h) * (y / end).clamp(0., 1.) } else { 0. };
    (top, h)
}

/// Where to scroll for the thumb's top to be at `top` (the inverse of [`thumb`]).
fn scroll_for(height: f32, content: f32, viewport: f32, top: f32) -> f32 {
    let (_, h) = thumb(height, content, viewport, 0.);
    let travel = height - h;
    if travel <= 0. { 0. } else { (top / travel).clamp(0., 1.) * (content - viewport).max(0.) }
}

impl Review {
    pub fn render_ruler(&mut self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let height = self.viewport_height();
        if let Some(doc) = &self.doc {
            let shown = match &self.find {
                Some(f) if !f.query.is_empty() => &f.result,
                _ => &self.search,
            };
            let results = (self.results_serial << 1) | u64::from(!std::ptr::eq(shown, &self.search));
            self.ruler.update(doc, &self.layout, height, shown, results);
        }
        let buckets = self.ruler.buckets.clone();
        let bounds_cell = self.ruler.bounds.clone();
        let (content, y) = (self.content_height(), self.scroll_y());
        let strong = self.ruler.hovered || self.ruler.grab.is_some();
        div()
            .id("ruler")
            .w(px(RULER_W))
            .flex_none()
            .mt(px(glass::GAP))
            .mb(px(PANEL_FOOT))
            .mr(px(RULER_INSET))
            .rounded(px(5.))
            .bg(ca(GLASS_TRACK))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.ruler.hovered = *hovered;
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.ruler_press(ev.position.y, cx);
                }),
            )
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.ruler.grab = None;
                cx.notify();
            }))
            .on_drag(RulerDrag, |_, _, _, cx| cx.new(|_| crate::ui::Nothing))
            .child(
                canvas(
                    move |bounds, _, _| bounds_cell.set(Some(bounds)),
                    move |bounds, _, window, _| {
                        let n = buckets.len().max(1) as f32;
                        let bh = f32::from(bounds.size.height) / n;
                        let x = bounds.origin.x + px(3.);
                        let w = bounds.size.width - px(6.);
                        for (i, &b) in buckets.iter().enumerate() {
                            if b == 0 {
                                continue;
                            }
                            let y = bounds.origin.y + px(i as f32 * bh);
                            let h = px(bh.max(2.));
                            match (b & ADD != 0, b & DEL != 0) {
                                (true, true) => {
                                    let half = w / 2.;
                                    window.paint_quad(fill(Bounds::new(point(x, y), size(half, h)), ca(RULER_ADD)));
                                    window.paint_quad(fill(Bounds::new(point(x + half, y), size(half, h)), ca(RULER_DEL)));
                                }
                                (true, false) => window.paint_quad(fill(Bounds::new(point(x, y), size(w, h)), ca(RULER_ADD))),
                                (false, true) => window.paint_quad(fill(Bounds::new(point(x, y), size(w, h)), ca(RULER_DEL))),
                                _ => {}
                            }
                            if b & HIT != 0 {
                                window.paint_quad(fill(Bounds::new(point(bounds.origin.x + px(1.), y), size(bounds.size.width - px(2.), px(3.))), c(MATCH_EDGE)));
                            }
                        }
                        // The viewport: the thumb.
                        let (top, vh) = thumb(f32::from(bounds.size.height), content, height, y);
                        let band = Bounds::new(point(bounds.origin.x + px(1.), bounds.origin.y + px(top)), size(bounds.size.width - px(2.), px(vh)));
                        window.paint_quad(
                            fill(band, ca(if strong { t(0xffffff38, 0x1a304530) } else { t(0xffffff1f, 0x1a30451a) }))
                                .corner_radii(px(3.))
                                .border_widths(px(1.))
                                .border_color(ca(if strong { t(0xffffff73, 0x1a3045c0) } else { t(0xffffff47, 0x1a304599) })),
                        );
                    },
                )
                .size_full(),
            )
            .into_any_element()
    }

    /// The thumb's top and height in the ruler, as now.
    fn ruler_thumb(&self) -> Option<(Bounds<Pixels>, f32, f32)> {
        let b = self.ruler.bounds.get()?;
        let (top, h) = thumb(f32::from(b.size.height), self.content_height(), self.viewport_height(), self.scroll_y());
        Some((b, top, h))
    }

    /// A press at window y `y`: on the thumb it grabs it; elsewhere the thumb jumps there
    /// (centred) and is grabbed in its middle.
    pub fn ruler_press(&mut self, y: Pixels, cx: &mut Context<Self>) {
        let Some((b, top, h)) = self.ruler_thumb() else { return };
        let at = f32::from(y - b.origin.y);
        let grab = if (top..=top + h).contains(&at) { at - top } else { h / 2. };
        self.ruler.grab = Some(grab);
        self.ruler_drag_to(y, cx);
    }

    /// Moves the grabbed thumb so the grab point is at window y `y`.
    pub fn ruler_drag_to(&mut self, y: Pixels, cx: &mut Context<Self>) {
        let (Some(grab), Some(b)) = (self.ruler.grab, self.ruler.bounds.get()) else { return };
        let top = f32::from(y - b.origin.y) - grab;
        self.set_scroll_y(scroll_for(f32::from(b.size.height), self.content_height(), self.viewport_height(), top));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{scroll_for, thumb};

    #[test]
    fn thumb_is_grabbable_and_stays_inside() {
        // A ruler 1000 px tall; content 10,000 px, 1,000 in view: the thumb is 100 px.
        assert_eq!(thumb(1000., 10_000., 1_000., 0.), (0., 100.));
        assert_eq!(thumb(1000., 10_000., 1_000., 4_500.), (450., 100.));
        assert_eq!(thumb(1000., 10_000., 1_000., 9_000.), (900., 100.), "at the end, at the bottom");
        let (top, h) = thumb(1000., 1_000_000., 1_000., 999_000.);
        assert_eq!((top, h), (980., 20.), "never thinner than 20 px, and still at the bottom");
        assert_eq!(thumb(1000., 500., 1_000., 0.), (0., 1000.), "all of it in view");
    }

    #[test]
    fn grabbing_the_thumb_leaves_the_view_where_it_is() {
        for (content, y) in [(10_000., 0.), (10_000., 4_500.), (10_000., 9_000.), (1_000_000., 999_000.), (1_000_000., 500_000.)] {
            let (top, _) = thumb(1000., content, 1_000., y);
            assert!((scroll_for(1000., content, 1_000., top) - y).abs() < 0.5, "{content} at {y}");
        }
    }
}
