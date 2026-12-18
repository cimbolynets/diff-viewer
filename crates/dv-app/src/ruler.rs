//! Overview ruler beside the diff: added and removed lines, search matches and the
//! viewport, for the whole diff (or the one file shown). Click or drag to jump.

use crate::review::Review;
use crate::theme::*;
use crate::vlist::Layout;
use dv_core::doc::NO_ROW;
use dv_core::model::LineKind;
use dv_core::search::SearchResult;
use dv_core::{DiffDocument, RowKind};
use gpui::{
    Bounds, Context, InteractiveElement, IntoElement, MouseButton, MouseMoveEvent, ParentElement, Pixels, Styled,
    canvas, div, fill, point, px, size,
};
use std::cell::Cell;
use std::rc::Rc;

pub const RULER_W: f32 = 14.;
/// Pixels per bucket.
const BUCKET: f32 = 2.;
const ADD: u8 = 1;
const DEL: u8 = 2;
const HIT: u8 = 4;

/// Change and match marks per bucket, rebuilt when what they summarize changes.
#[derive(Default)]
pub struct Ruler {
    key: (usize, u32, u32, usize, usize),
    buckets: Rc<Vec<u8>>,
    pub bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub dragging: bool,
}

impl Ruler {
    pub fn update(&mut self, doc: &DiffDocument, layout: &Layout, height: f32, search: &SearchResult) {
        let key = (doc.rows.len(), layout.total().to_bits(), height.to_bits(), search.matches.len(), search.files.len());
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

impl Review {
    pub fn render_ruler(&mut self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let height = self.viewport_height();
        if let Some(doc) = &self.doc {
            self.ruler.update(doc, &self.layout, height, &self.search);
        }
        let buckets = self.ruler.buckets.clone();
        let bounds_cell = self.ruler.bounds.clone();
        let total = self.layout.total().max(1.);
        let view = (self.scroll_y() / total, (height / total).min(1.));
        div()
            .id("ruler")
            .w(px(RULER_W))
            .flex_none()
            .h_full()
            .bg(c(FIELD_BG))
            .border_l_1()
            .border_color(c(TITLE_BG))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                    this.ruler.dragging = true;
                    this.ruler_jump(ev.position.y, cx);
                }),
            )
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
                                    window.paint_quad(fill(Bounds::new(point(x, y), size(half, h)), ca(0x5fd17acc)));
                                    window.paint_quad(fill(Bounds::new(point(x + half, y), size(half, h)), ca(0xff8a80cc)));
                                }
                                (true, false) => window.paint_quad(fill(Bounds::new(point(x, y), size(w, h)), ca(0x5fd17acc))),
                                (false, true) => window.paint_quad(fill(Bounds::new(point(x, y), size(w, h)), ca(0xff8a80cc))),
                                _ => {}
                            }
                            if b & HIT != 0 {
                                window.paint_quad(fill(Bounds::new(point(bounds.origin.x + px(1.), y), size(bounds.size.width - px(2.), px(3.))), c(0xff9f0a)));
                            }
                        }
                        // The viewport.
                        let top = bounds.origin.y + bounds.size.height * view.0;
                        let vh = (bounds.size.height * view.1).max(px(6.));
                        let band = Bounds::new(point(bounds.origin.x, top), size(bounds.size.width, vh));
                        window.paint_quad(fill(band, ca(0xffffff12)));
                        window.paint_quad(fill(Bounds::new(band.origin, size(band.size.width, px(1.))), ca(0xffffff4d)));
                        window.paint_quad(fill(
                            Bounds::new(point(band.origin.x, band.origin.y + vh - px(1.)), size(band.size.width, px(1.))),
                            ca(0xffffff4d),
                        ));
                    },
                )
                .size_full(),
            )
            .into_any_element()
    }

    /// Centers the viewport on the part of the diff at window y `y` of the ruler.
    pub fn ruler_jump(&mut self, y: Pixels, cx: &mut Context<Self>) {
        let Some(b) = self.ruler.bounds.get() else { return };
        let frac = (f32::from(y - b.origin.y) / f32::from(b.size.height).max(1.)).clamp(0., 1.);
        let target = frac * self.layout.total() - self.viewport_height() / 2.;
        self.set_scroll_y(target);
        cx.notify();
    }

    pub fn ruler_drag(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.ruler.dragging {
            if ev.dragging() {
                self.ruler_jump(ev.position.y, cx);
            } else {
                self.ruler.dragging = false;
            }
        }
    }
}
