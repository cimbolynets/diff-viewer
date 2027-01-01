//! Overview ruler beside the diff, and its scrollbar: added and removed lines, search
//! matches and the viewport (the thumb), for the whole diff (or the one file shown).
//! Drag the thumb to scroll; click elsewhere to jump there.

use crate::comments::{CardId, Comments};
use crate::review::Review;
use crate::previews::OfDiff;
use crate::selection::SelSide;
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

pub const RULER_W: f32 = 20.;
/// On both sides of the marks, where the thumb shows whatever they are.
const MARKS_INSET: f32 = 5.;
/// Over and under them, where the ruler is round.
const ENDS: f32 = 7.;
/// Around the thumb, whose own round ends are over and under what is in view.
const THUMB_INSET: f32 = 1.;
/// The thumb is never shorter between its ends, so it can be seen and grabbed.
const THUMB_MIN: f32 = 24.;
/// Between the ruler and the window's edge.
pub const RULER_INSET: f32 = 4.;
/// Pixels per bucket.
const BUCKET: f32 = 2.;
const ADD: u8 = 1;
const DEL: u8 = 2;
const HIT: u8 = 4;
/// An open comment.
const NOTE: u8 = 8;
/// A pin's height, without the ring that sets it off from the marks under it.
const PIN_H: f32 = 10.;
const PIN_RING: f32 = 1.5;

/// Change and match marks per bucket, rebuilt when what they summarize changes.
#[derive(Default)]
pub struct Ruler {
    key: (usize, u32, u32, u64, u64, u64),
    buckets: Rc<Vec<u8>>,
    /// The buckets of the comments with answers not seen yet, in order.
    pins: Rc<Vec<usize>>,
    /// Where the marks are, from one side of the ruler to the other.
    pub bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// While dragging: where in the thumb it was grabbed (pixels from its top).
    pub grab: Option<f32>,
    hovered: bool,
}

/// A drag of the ruler's thumb (draws nothing; the thumb moves).
pub struct RulerDrag;

impl Ruler {
    pub fn invalidate(&mut self) {
        self.key = Default::default();
    }

    /// Marks for `doc` laid out as `layout` (and `end` more pixels after it), `search`'s
    /// matches and the open comments; `results` names those matches (it changes whenever they
    /// do).
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        doc: &DiffDocument,
        layout: &Layout,
        previews: &OfDiff,
        end: f32,
        height: f32,
        search: &SearchResult,
        results: u64,
        notes: &Comments,
        pins: (u64, impl FnOnce() -> Vec<f32>),
    ) {
        let key = (doc.rows.len(), (layout.total() + end).to_bits(), height.to_bits(), results, notes.serial, pins.0);
        if key == self.key && !self.buckets.is_empty() {
            return;
        }
        self.key = key;
        let n = (height / BUCKET).ceil().max(1.) as usize;
        let mut buckets = vec![0u8; n];
        let total = (layout.total() + end).max(1.);
        let at = |y: f32| ((y / total * n as f32) as usize).min(n - 1);
        // Every bucket a row covers, so a short diff fills its ruler.
        let span = |ix: usize| {
            let h = layout.height(ix) - notes.slot(ix).map_or(0., |s| s.h);
            at(layout.top(ix))..=at(layout.top(ix) + h.max(0.02) - 0.01)
        };
        for (ix, row) in doc.rows.iter().enumerate() {
            if !matches!(row.kind, RowKind::Line | RowKind::Read) || layout.height(ix) == 0. {
                continue;
            }
            if previews.flowing(row) {
                for (side, bit) in [(SelSide::Old, DEL), (SelSide::New, ADD)] {
                    if let Some((dy, h)) = previews.cell(row, side) {
                        let top = layout.top(ix) + dy;
                        for bucket in &mut buckets[at(top)..=at(top + h - 0.01)] {
                            *bucket |= bit;
                        }
                    }
                }
                continue;
            }
            // Both sides of a split row.
            let kind = |l: u32| if l == NO_ROW { None } else { Some(doc.diff.lines[l as usize].kind) };
            let read = doc.read_row(ix).map(|r| if r.added { ADD } else { 0 } | if r.removed { DEL } else { 0 });
            let lines = if read.is_some() { [None, None] } else { [kind(row.index), kind(row.right)] };
            let bit = lines.into_iter().fold(0, |b, k| match k {
                Some(LineKind::Added) => b | ADD,
                Some(LineKind::Removed) => b | DEL,
                _ => b,
            }) | read.unwrap_or(0);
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
                let dy = previews.cell(&doc.rows[r as usize], doc.diff.lines[m.line as usize].kind.into()).map_or(0., |rect| rect.0);
                buckets[at(layout.top(r as usize) + dy)] |= HIT;
            }
        }
        for s in &notes.slots {
            if layout.height(s.row as usize) == 0. {
                continue;
            }
            let is_open = |c: &&CardId| matches!(c, CardId::Thread(id) if notes.thread(*id).is_some_and(|s| s.thread.is_open()));
            for &card in s.cards.iter().filter(is_open) {
                let dy = previews.cell(&doc.rows[s.row as usize], notes.side(card).into()).map_or(0., |rect| rect.0);
                buckets[at(layout.top(s.row as usize) + dy)] |= NOTE;
            }
        }
        self.buckets = Rc::new(buckets);
        let mut pins: Vec<usize> = (pins.1)().into_iter().map(at).collect();
        pins.dedup();
        self.pins = Rc::new(pins);
    }
}

/// Where a pin over the marks from `first` to `last` (their middles) is in a ruler `height` tall,
/// its top and height: on the ruler whole, moved in from either end.
fn pin_span(first: f32, last: f32, height: f32) -> (f32, f32) {
    let reach = PIN_H + 2. * PIN_RING;
    let h = (last - first + reach).min(height);
    ((first - reach / 2.).clamp(0., (height - h).max(0.)), h)
}

/// What of `ruler` has the marks, as wide as it.
fn between_ends(ruler: Bounds<Pixels>) -> Bounds<Pixels> {
    let ends = px(ENDS).min(ruler.size.height / 2.);
    Bounds::new(point(ruler.origin.x, ruler.origin.y + ends), size(ruler.size.width, ruler.size.height - ends * 2.))
}

/// The thumb with its ends, `h` tall between them and `top` under the first of the `marks`.
fn whole_thumb(marks: Bounds<Pixels>, top: f32, h: f32) -> Bounds<Pixels> {
    let (x, ends) = (px(THUMB_INSET), px(ENDS - THUMB_INSET));
    Bounds::new(marks.origin + point(x, px(top) - ends), size(marks.size.width - x * 2., px(h) + ends * 2.))
}

/// The thumb's top and height between its ends, in a ruler with marks `height` tall, for content `content` tall of
/// which `viewport` is in view from `y`: as tall as the share in view, but at least
/// [`THUMB_MIN`], and at the bottom when the view is at the end.
fn thumb(height: f32, content: f32, viewport: f32, y: f32) -> (f32, f32) {
    let h = (height * (viewport / content.max(1.)).min(1.)).max(THUMB_MIN).min(height);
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

/// The room beside what has no ruler, as wide as one.
pub fn ruler_space() -> impl IntoElement {
    div().w(px(RULER_W)).flex_none().mr(px(RULER_INSET))
}

impl Review {
    pub fn render_ruler(&mut self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let height = self.viewport_height();
        let mut ruler = std::mem::take(&mut self.ruler);
        if let Some(doc) = &self.shown.doc {
            let results = (self.results_serial << 1) | u64::from(self.finding());
            ruler.update(doc, &self.shown.layout, &self.shown.previews, self.end_height(), height - 2. * ENDS, self.highlights().0, results, &self.comments, (self.unseen_serial, || self.pins()));
        }
        self.ruler = ruler;
        let (buckets, pins) = (self.ruler.buckets.clone(), self.ruler.pins.clone());
        let bounds_cell = self.ruler.bounds.clone();
        let (content, y) = (self.content_height(), self.scroll_y());
        let strong = self.ruler.hovered || self.ruler.grab.is_some();
        let ruler = div()
            .id("ruler")
            .w(px(RULER_W))
            .flex_none()
            .mt(px(glass::GAP))
            .mb(px(PANEL_FOOT))
            .mr(px(RULER_INSET))
            .rounded(px(RULER_W / 2.))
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
                    move |bounds, _, _| {
                        let marks = between_ends(bounds);
                        bounds_cell.set(Some(marks));
                        marks
                    },
                    // Only quads, in paint order. They can share one position in
                    // the scene instead of ordering every mark against the window.
                    move |_, bounds, window, _| window.paint_layer(|window| {
                        let n = buckets.len().max(1) as f32;
                        let bh = f32::from(bounds.size.height) / n;
                        let x = bounds.origin.x + px(MARKS_INSET);
                        let w = bounds.size.width - px(2. * MARKS_INSET);
                        let at = |i: usize| bounds.origin.y + px(i as f32 * bh);
                        let mut i = 0;
                        while i < buckets.len() {
                            let b = buckets[i];
                            let y = at(i);
                            i += 1;
                            if b == 0 {
                                continue;
                            }
                            // One that notes and search hits are drawn over is by itself: they go over each other in order.
                            while b & (NOTE | HIT) == 0 && buckets.get(i) == Some(&b) {
                                i += 1;
                            }
                            // It ends where the next one starts: translucent, they are darker where they overlap.
                            let next = buckets.get(i).is_some_and(|&b| b & (ADD | DEL) != 0);
                            let bottom = window.pixel_snap(if next { at(i) } else { at(i - 1) + px(bh.max(2.)) });
                            let mark_y = window.pixel_snap(y);
                            let h = bottom - mark_y;
                            match (b & ADD != 0, b & DEL != 0) {
                                (true, true) => {
                                    let half = w / 2.;
                                    window.paint_quad(fill(Bounds::new(point(x, mark_y), size(half, h)), ca(RULER_ADD)));
                                    window.paint_quad(fill(Bounds::new(point(x + half, mark_y), size(half, h)), ca(RULER_DEL)));
                                }
                                (true, false) => window.paint_quad(fill(Bounds::new(point(x, mark_y), size(w, h)), ca(RULER_ADD))),
                                (false, true) => window.paint_quad(fill(Bounds::new(point(x, mark_y), size(w, h)), ca(RULER_DEL))),
                                _ => {}
                            }
                            if b & NOTE != 0 {
                                let mark = Bounds::new(point(bounds.origin.x + px(1.), y - px(1.)), size(bounds.size.width - px(2.), px(5.)));
                                window.paint_quad(fill(mark, c(RULER_NOTE)).corner_radii(px(2.5)));
                            }
                            if b & HIT != 0 {
                                window.paint_quad(fill(Bounds::new(point(bounds.origin.x + px(1.), y), size(bounds.size.width - px(2.), px(3.))), c(MATCH_EDGE)));
                            }
                        }
                        // A comment with answers not seen yet: its mark grows to a pin, ringed in the
                        // code's colour, under the thumb as every mark is. Pins that would overlap
                        // make one, as long as they reach.
                        let reach = PIN_H + 2. * PIN_RING;
                        let mut spans: Vec<(f32, f32)> = Vec::new();
                        for &i in pins.iter() {
                            // In the middle of the comment's mark.
                            let y = i as f32 * bh + 1.5;
                            match spans.last_mut() {
                                Some(span) if y < span.1 + reach => span.1 = y,
                                _ => spans.push((y, y)),
                            }
                        }
                        for (first, last) in spans {
                            let (top, h) = pin_span(first, last, f32::from(bounds.size.height));
                            let pin = Bounds::new(point(bounds.origin.x, bounds.origin.y + px(top)), size(bounds.size.width, px(h)));
                            window.paint_quad(fill(pin, c(RULER_NOTE)).corner_radii(px(reach / 2.)).border_widths(px(PIN_RING)).border_color(c(CARD_BG)));
                            // Matches stay in sight over it, as over the other marks.
                            let under = ((top - 3.) / bh).max(0.) as usize..(((top + h) / bh).ceil() as usize).min(buckets.len());
                            for i in under.filter(|&i| buckets[i] & HIT != 0) {
                                let y = bounds.origin.y + px(i as f32 * bh);
                                window.paint_quad(fill(Bounds::new(point(bounds.origin.x + px(1.), y), size(bounds.size.width - px(2.), px(3.))), c(MATCH_EDGE)));
                            }
                        }
                        // The viewport: the thumb.
                        let (top, vh) = thumb(f32::from(bounds.size.height), content, height, y);
                        window.paint_quad(
                            fill(whole_thumb(bounds, top, vh), ca(if strong { RULER_THUMB_HOVER } else { RULER_THUMB }))
                                .corner_radii(px(RULER_W / 2. - THUMB_INSET))
                                .border_widths(px(1.))
                                .border_color(ca(if strong { RULER_EDGE_HOVER } else { RULER_EDGE })),
                        );
                    }),
                )
                .size_full(),
            );
        glass::capsule(ruler).into_any_element()
    }

    /// Where the marks are, and the thumb's top and height among them, as now.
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
        let whole = whole_thumb(b, top, h);
        let grab = if (whole.top()..=whole.bottom()).contains(&y) { at - top } else { h / 2. };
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
    use super::*;

    #[test]
    fn a_pin_stays_on_the_ruler() {
        let reach = PIN_H + 2. * PIN_RING;
        // Around its mark.
        assert_eq!(pin_span(100., 100., 500.), (100. - reach / 2., reach));
        // At either end, moved in.
        assert_eq!(pin_span(1.5, 1.5, 500.), (0., reach));
        assert_eq!(pin_span(499.5, 499.5, 500.), (500. - reach, reach));
        // Several in one: as far as they reach, the ruler at most.
        assert_eq!(pin_span(100., 140., 500.), (100. - reach / 2., 40. + reach));
        assert_eq!(pin_span(0., 600., 500.), (0., 500.));
    }

    #[test]
    fn thumb_is_grabbable_and_stays_inside() {
        // A ruler 1000 px tall; content 10,000 px, 1,000 in view: the thumb is 100 px.
        assert_eq!(thumb(1000., 10_000., 1_000., 0.), (0., 100.));
        assert_eq!(thumb(1000., 10_000., 1_000., 4_500.), (450., 100.));
        assert_eq!(thumb(1000., 10_000., 1_000., 9_000.), (900., 100.), "at the end, at the bottom");
        let (top, h) = thumb(1000., 1_000_000., 1_000., 999_000.);
        assert_eq!((top, h), (1000. - THUMB_MIN, THUMB_MIN), "never shorter than it can be, and still at the bottom");
        assert_eq!(thumb(1000., 500., 1_000., 0.), (0., 1000.), "all of it in view");
    }

    #[test]
    fn the_thumb_is_around_the_marks_in_view_and_inside_the_ruler() {
        let ruler = Bounds::new(point(px(50.), px(100.)), size(px(RULER_W), px(800.)));
        let marks = between_ends(ruler);
        let height = f32::from(marks.size.height);
        for (content, y) in [(2_000., 0.), (2_000., 1_200.), (9_000., 4_000.), (500., 0.), (1_000_000., 0.), (1_000_000., 999_200.)] {
            let (top, h) = thumb(height, content, 800., y);
            let whole = whole_thumb(marks, top, h);
            assert!(whole.top() >= ruler.top() + px(THUMB_INSET - 0.01) && whole.bottom() <= ruler.bottom() - px(THUMB_INSET - 0.01), "{whole:?} of {content} at {y}");
            let at = |y: f32| marks.top() + px(height * (y / content).min(1.));
            assert!(whole.top() < at(y) && at(y + 800.) < whole.bottom(), "{whole:?} of {content} at {y}");
        }
    }

    #[test]
    fn grabbing_the_thumb_leaves_the_view_where_it_is() {
        for (content, y) in [(10_000., 0.), (10_000., 4_500.), (10_000., 9_000.), (1_000_000., 999_000.), (1_000_000., 500_000.)] {
            let (top, _) = thumb(1000., content, 1_000., y);
            assert!((scroll_for(1000., content, 1_000., top) - y).abs() < 0.5, "{content} at {y}");
        }
    }
}
