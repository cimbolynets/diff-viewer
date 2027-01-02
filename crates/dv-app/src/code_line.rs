//! A line of the diff, or both sides of a split one, painted as one element: a window full of them is
//! most of a frame, and each is a few rectangles and short texts whose places are known without
//! laying them out.

use crate::theme::*;
use gpui::{
    App, Bounds, ContentMask, CursorStyle, Element, ElementId, GlobalElementId, Hitbox, HitboxBehavior, Hsla, InspectorElementId, IntoElement, LayoutId, Pixels, Position,
    LineLayout, ShapedLine, SharedString, Size, Style, Styled, TextAlign, TextRun, Window, canvas, fill, point, px, size,
};
use smallvec::SmallVec;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// Where a line is: in what is around it already, or by itself in its file's card.
#[derive(Clone, Copy)]
pub enum Place {
    /// All of its parent.
    Within,
    /// `top` below its parent's, `inset` from its sides; in a `card`, inside of the line around that.
    By { top: f32, inset: f32, h: f32, card: bool },
}

/// A row of a line's code, as wide as it wraps.
pub struct Piece {
    pub text: SharedString,
    pub runs: Vec<TextRun>,
    /// How far in it starts.
    pub hang: f32,
}

/// One side of a line, or the one column of it.
#[derive(Default)]
pub struct LineCell {
    /// Nothing is on this side: what it is filled with.
    pub empty: Option<Hsla>,
    pub bg: Option<Hsla>,
    /// A line along its left edge, under [`Self::edges`].
    pub bar: Option<Hsla>,
    /// 0 is none.
    pub numbers: SmallVec<[u32; 2]>,
    pub number_color: Hsla,
    pub number_bg: Option<Hsla>,
    pub sign: &'static str,
    pub sign_color: Hsla,
    pub code: Vec<Piece>,
    /// How far the code is scrolled sideways.
    pub x: f32,
    /// Lines along its left edge, each over the one before.
    pub edges: SmallVec<[Hsla; 2]>,
}

/// The texts of the lines drawn, as they were shaped. GPUI finds those that are held again: a tab
/// that holds its own shapes nothing anew when it is gone back to.
pub type Held = Rc<RefCell<Vec<Arc<LineLayout>>>>;

pub struct CodeLine {
    held: Held,
    place: Place,
    /// Where its row is in the diff.
    row_top: f32,
    cells: SmallVec<[LineCell; 2]>,
}

/// A text, and the box it is in.
struct Placed {
    line: ShapedLine,
    at: Bounds<Pixels>,
}

pub struct Drawn {
    cell: Bounds<Pixels>,
    code: Bounds<Pixels>,
    numbers: SmallVec<[(Bounds<Pixels>, Option<Placed>); 2]>,
    sign: Option<Placed>,
    pieces: SmallVec<[Placed; 1]>,
    over_code: Hitbox,
}

impl CodeLine {
    pub fn new(held: Held, place: Place, row_top: f32, cells: impl IntoIterator<Item = LineCell>) -> CodeLine {
        CodeLine { held, place, row_top, cells: cells.into_iter().collect() }
    }

    /// Where its cells are in its box.
    fn inner(&self, all: Bounds<Pixels>) -> Bounds<Pixels> {
        match self.place {
            Place::By { card: true, .. } => {
                let line = px(hairline_w());
                Bounds::new(all.origin + point(line, px(0.)), all.size - size(line * 2., px(0.)))
            }
            _ => all,
        }
    }

    /// The boxes of its cells in `all`, their corners not on whole pixels of the screen yet. The left
    /// one of two has the [`middle_line`] besides its half.
    fn boxes(&self, all: Bounds<Pixels>) -> SmallVec<[Bounds<Pixels>; 2]> {
        if self.cells.len() < 2 {
            return SmallVec::from_iter([all]);
        }
        let middle = all.left() + (all.size.width + px(hairline_w())) / 2.;
        SmallVec::from_iter([Bounds::from_corners(all.origin, point(middle, all.bottom())), Bounds::from_corners(point(middle, all.top()), all.bottom_right())])
    }
}

/// The line between the halves of a split row, which `all` is inside of its card.
fn middle_line(all: Bounds<Pixels>, window: &Window) -> Bounds<Pixels> {
    let line = px(hairline_w());
    let left = window.pixel_snap(all.left() + (all.size.width - line) / 2.);
    Bounds::new(point(left, all.top()), size(line, all.size.height))
}

/// The same over what else is in such a row, which fills its parent.
pub fn middle() -> impl IntoElement {
    canvas(|_, _, _| (), |all, _, window, _| window.paint_quad(fill(middle_line(all, window), ca(HAIRLINE)))).absolute().inset_0()
}

impl Element for CodeLine {
    type RequestLayoutState = ();
    type PrepaintState = SmallVec<[Option<Drawn>; 2]>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let mut style = Style::default();
        match self.place {
            Place::Within => style.size = Size::full(),
            Place::By { top, inset, h, .. } => {
                style.position = Position::Absolute;
                style.inset.top = px(top).into();
                style.inset.left = px(inset).into();
                style.inset.right = px(inset).into();
                style.size.height = px(h).into();
            }
        }
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, _: &mut App) -> Self::PrepaintState {
        let m = metrics();
        let inner = self.inner(bounds);
        // As exact as the row's place in the diff: its corners were put on whole pixels.
        let y = bounds.top() + px(self.row_top) - window.pixel_snap(px(self.row_top));
        let style = window.text_style();
        let line_h = window.pixel_snap(style.line_height.to_pixels(px(m.code).into(), window.rem_size()));
        let snapped = |b: Bounds<Pixels>, window: &Window| Bounds::from_corners(window.pixel_snap_point(b.origin), window.pixel_snap_point(b.bottom_right()));
        // In the row `k` of the cell, `line_h` high in the middle of it.
        let text = |text: SharedString, runs: &[TextRun], k: usize, x: &dyn Fn(Pixels) -> Pixels, window: &Window| {
            let line = window.text_system().shape_line(text, px(m.code), runs, None);
            self.held.borrow_mut().push(Arc::clone(&line));
            let w = line.width().ceil();
            let at = Bounds::new(point(x(w), y + px(k as f32 * m.line_h) + (px(m.line_h) - line_h) / 2.), size(w, line_h));
            Placed { line, at: snapped(at, window) }
        };
        let mono = code_font();
        let plain = |len: usize, color: Hsla| [TextRun { len, font: mono.clone(), color, background_color: None, underline: None, strikethrough: None }];
        let boxes = self.boxes(inner);
        let split = boxes.len() > 1;
        self.cells
            .iter_mut()
            .zip(boxes)
            .enumerate()
            .map(|(i, (cell, at))| {
                // The line between the sides is the left one's.
                let right = at.right() - px(if split && i == 0 { 1. } else { 0. });
                let mut x = at.left();
                let mut next = |w: f32| {
                    let b = Bounds::from_corners(point(x, at.top()), point(x + px(w), at.bottom()));
                    x += px(w);
                    b
                };
                if cell.empty.is_some() {
                    return None;
                }
                let numbers = cell
                    .numbers
                    .iter()
                    .map(|&n| {
                        let b = next(m.gutter_w);
                        let shown = (n > 0).then(|| {
                            let s = SharedString::from(n.to_string());
                            let len = s.len();
                            text(s, &plain(len, cell.number_color), 0, &|w| b.right() - px(8.) - w, window)
                        });
                        (snapped(b, window), shown)
                    })
                    .collect();
                let b = next(m.sign_w);
                let sign = (!cell.sign.is_empty()).then(|| text(cell.sign.into(), &plain(cell.sign.len(), cell.sign_color), 0, &|w| b.left() + (b.size.width - w) / 2., window));
                let code = snapped(Bounds::from_corners(point(b.right(), at.top()), point(right, at.bottom())), window);
                let pieces = std::mem::take(&mut cell.code);
                let pieces = pieces.into_iter().enumerate().map(|(k, p)| text(p.text, &p.runs, k, &|_| b.right() + px(p.hang - cell.x), window)).collect();
                let over_code = window.insert_hitbox(code, HitboxBehavior::Normal);
                Some(Drawn { cell: snapped(Bounds::from_corners(at.origin, point(right, at.bottom())), window), code, numbers, sign, pieces, over_code })
            })
            .collect()
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), drawn: &mut Self::PrepaintState, window: &mut Window, cx: &mut App) {
        let line_h = drawn.iter().flatten().find_map(|d| d.pieces.first()).map_or(px(0.), |p| p.at.size.height);
        let all = self.inner(bounds);
        let boxes = self.boxes(all);
        let line = (boxes.len() > 1).then(|| middle_line(all, window));
        for ((i, cell), (drawn, at)) in self.cells.iter().enumerate().zip(drawn.iter().zip(&boxes)) {
            if let Some(color) = cell.empty {
                let right = line.filter(|_| i == 0).map_or(at.right(), |line| line.left());
                window.paint_quad(fill(Bounds::from_corners(at.origin, point(right, at.bottom())), color));
            }
            let Some(drawn) = drawn else { continue };
            window.with_content_mask(Some(ContentMask { bounds: drawn.cell }), |window| {
                if let Some(bg) = cell.bg {
                    window.paint_quad(fill(drawn.cell, bg));
                }
                for (b, number) in &drawn.numbers {
                    if let Some(bg) = cell.number_bg {
                        window.paint_quad(fill(*b, bg));
                    }
                    paint(number.as_ref(), window, cx);
                }
                paint(drawn.sign.as_ref(), window, cx);
                window.with_content_mask(Some(ContentMask { bounds: drawn.code }), |window| {
                    for p in &drawn.pieces {
                        p.line.paint_background(p.at.origin, line_h, TextAlign::Left, None, window, cx).ok();
                        paint(Some(p), window, cx);
                    }
                });
                window.set_cursor_style(CursorStyle::IBeam, &drawn.over_code);
                for &color in cell.bar.iter().chain(&cell.edges) {
                    window.paint_quad(fill(Bounds::new(drawn.cell.origin, size(px(3.), drawn.cell.size.height)), color));
                }
            });
        }
        if let Some(line) = line {
            window.paint_quad(fill(line, ca(HAIRLINE)));
        }
    }
}

fn paint(text: Option<&Placed>, window: &mut Window, cx: &mut App) {
    if let Some(p) = text {
        p.line.paint(p.at.origin, p.at.size.height, TextAlign::Left, None, window, cx).ok();
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Font, FontRun, FontStyle, FontWeight, font, px};

    /// Lines are shaped on several threads, whatever is drawn meanwhile.
    #[test]
    fn a_line_is_shaped_the_same_beside_others() {
        let shaped = |threads: usize| -> Vec<String> {
            let system = crate::system::fonts().text_system();
            crate::fonts::register(&gpui::TextSystem::new(system.clone()));
            let family = crate::fonts::CodeFont::default().family();
            let fonts = [font(family), Font { weight: FontWeight::BOLD, ..font(family) }, Font { style: FontStyle::Italic, ..font(family) }];
            let shape = |i: usize| {
                let text = format!("let\tvalue_{i} = \"čaj – 茶 🫖\" != {i}; // {}", "words ".repeat(i % 7));
                let cut = text.find('=').unwrap();
                let runs = [(cut, i), (text.len() - cut, i + 1)].map(|(len, f)| FontRun { len, font_id: system.font_id(&fonts[f % 3]).unwrap() });
                let line = system.layout_line(&text, px(12. + (i % 5) as f32), &runs);
                let glyphs = line.runs.iter().flat_map(|r| &r.glyphs).map(|g| (g.id, g.position, g.index, g.is_emoji));
                format!("{:?} {:?} {:?} {:?}", line.width, line.ascent, line.descent, glyphs.collect::<Vec<_>>())
            };
            let shape = &shape;
            std::thread::scope(|s| {
                let parts: Vec<_> = (0..threads).map(|t| s.spawn(move || (t..600).step_by(threads).map(|i| (i, shape(i))).collect::<Vec<_>>())).collect();
                let mut all: Vec<_> = parts.into_iter().flat_map(|p| p.join().unwrap()).collect();
                all.sort_unstable_by_key(|l| l.0);
                all.into_iter().map(|l| l.1).collect()
            })
        };
        assert_eq!(shaped(8), shaped(1));
    }
}
