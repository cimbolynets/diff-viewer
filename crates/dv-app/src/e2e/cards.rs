//! The diff's cards on the screen, pixel by pixel: each is a whole card, also where the view ends in it, and
//! around them there is only the background, under soft shadows.

use super::*;
use crate::diff_pane::{CARD_GAP, CARD_INSET, CARD_RADIUS};
use crate::ruler::{RULER_INSET, RULER_W};
use crate::theme::{PANEL_FOOT, STATUS_BAR_H, radius};
use crate::test_render::{Renderer, renderers};
use gpui::{AppContext, HeadlessAppContext, IntoElement, ParentElement, Render, Styled, Window, WindowHandle, div};
use image::RgbaImage;
use std::sync::Arc;

const WINDOW: [f32; 2] = [1000., 640.];
const THEMES: [&str; 3] = ["default", "mural", "spotlight"];

/// The app in a window whose pixels can be read.
struct Screen {
    over: Over,
    cx: HeadlessAppContext,
    window: WindowHandle<Desktop>,
    app: Entity<Workspace>,
    review: Entity<Review>,
}

/// The app over what is behind its window, which is one color everywhere.
struct Desktop {
    color: gpui::Hsla,
    app: Entity<Workspace>,
}

impl Render for Desktop {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div().size_full().bg(self.color).child(self.app.clone())
    }
}

/// What the app's background is.
#[derive(Clone, Copy, PartialEq)]
enum Over {
    Picture,
    Desktop,
}

/// A box with round corners, in points: from the left, the top, the right and the bottom.
#[derive(Clone, Copy, Debug)]
struct Pane {
    sides: [f32; 4],
    round: f32,
}

impl Pane {
    /// From where to where it is at the height `y`, with `more` around it. Lower than two of its corners, it is
    /// what is inside all of them.
    fn across(&self, y: f32, more: f32) -> Option<[f32; 2]> {
        let ([left, top, right, bottom], r) = (self.sides, self.round + more);
        let into_corner = (top - more + r - y).max(y - (bottom + more - r)).max(0.);
        let inset = r - (r * r - into_corner * into_corner).max(0.).sqrt() - more;
        (y > top - more && y < bottom + more && left + inset < right - inset).then_some([left + inset, right - inset])
    }
}

fn card_round() -> f32 {
    f32::from(radius(CARD_RADIUS))
}

/// The most that a step from one pixel to the next is off from those around it, of 255.
const MOST: f32 = 3.;

/// How far apart two colors are, in the channel that they differ most in.
fn apart(a: [u8; 4], b: [u8; 4]) -> i32 {
    (0..3).map(|k| (i32::from(a[k]) - i32::from(b[k])).abs()).max().unwrap()
}

impl Screen {
    /// The diff of `repo` in a theme and a look, over a picture that is the same everywhere.
    fn open(repo: &Fixture, theme: &str, light: bool) -> Screen {
        Screen::open_over(Over::Picture, crate::system::renderer, repo, theme, light)
    }

    fn open_over(over: Over, renderer: Renderer, repo: &Fixture, theme: &str, light: bool) -> Screen {
        let state = repo.path.join(".git/dv-state");
        std::fs::create_dir_all(&state).unwrap();
        let look = if light { "light" } else { "dark" };
        // No file has this name, so none is drawn.
        let background = if over == Over::Desktop { r#""desktop""# } else { r#"{"image":"none"}"# };
        std::fs::write(state.join("settings.json"), format!(r#"{{"theme":"{theme}","appearance":"{look}","background_light":{background},"background_dark":{background}}}"#)).unwrap();
        let mut cx = crate::test_render::context_with(renderer, Arc::new(crate::assets::Assets));
        cx.update(|cx| set_up(&repo.path, cx));
        let spec = TabSpec { path: repo.path.clone(), explicit: Some(DiffSpec::merge_base("main", "feature")), ..TabSpec::default() };
        let [w, h] = WINDOW.map(px);
        // The lighter a background is, the more of the shadows is seen. It isn't to be as light as a page, though.
        let grays: [u8; 3] = if light { [190, 228, 250] } else { [250, 60, 20] };
        let window = cx.open_window(size(w, h), |window, cx| {
            let app = cx.new(|cx| Workspace::new(State::default(), Some(spec), window, cx));
            cx.new(|_| Desktop { color: gpui::hsla(0., 0., f32::from(grays[0]) / 255., 1.), app })
        }).unwrap();
        cx.run_until_parked();
        if over == Over::Picture {
            cx.update(|cx| crate::backdrop::show_plain(grays, cx));
        }
        let app = cx.update(|cx| window.read(cx).unwrap().app.clone());
        let review = cx.update(|cx| app.read(cx).active_review().cloned().unwrap());
        let mut screen = Screen { over, cx, window, app, review };
        screen.settle();
        screen
    }

    /// Until all has loaded and faded in.
    fn settle(&mut self) {
        for _ in 0..3 {
            self.cx.advance_clock(std::time::Duration::from_secs(1));
            self.cx.update(|cx| self.window.update(cx, |_, window, cx| {
                window.simulate_next_frame(cx);
                window.refresh();
            })).unwrap();
            self.cx.run_until_parked();
        }
    }

    fn read<T>(&mut self, f: impl FnOnce(&Review) -> T) -> T {
        let review = self.review.clone();
        self.cx.update(|cx| f(review.read(cx)))
    }

    fn change(&mut self, f: impl FnOnce(&mut Review, &mut gpui::Context<Review>)) {
        let review = self.review.clone();
        self.cx.update(|cx| review.update(cx, |r, cx| {
            f(r, cx);
            cx.notify();
        }));
        self.cx.run_until_parked();
    }

    /// The window with the diff scrolled to `y`.
    fn at(&mut self, y: f32) -> RgbaImage {
        self.change(|r, _| r.set_scroll_y(y));
        self.cx.capture_screenshot(self.window.into()).unwrap()
    }

    /// Where the cards were drawn in the window, each as far as it is in view.
    fn cards(&mut self) -> Vec<Pane> {
        let round = card_round();
        self.read(|r| r.cards.seen().into_iter().map(|b| Pane { sides: [b.left(), b.top(), b.right(), b.bottom()].map(f32::from), round }).collect())
    }

    /// Where the files' cards are to be by the layout of the diff.
    fn laid_out(&mut self) -> Vec<[f32; 4]> {
        self.read(|r| {
            let (area, y) = (r.diff_scroll.bounds(), r.scroll_y());
            let [left, top, right, bottom] = [area.left(), area.top(), area.right(), area.bottom()].map(f32::from);
            let doc = r.shown.doc.as_ref().unwrap();
            let (pinned, push) = r.sticky_header();
            let of = |file: usize| {
                let span = crate::diff_pane::file_span(doc, file);
                let (mut from, to) = (r.shown.layout.top(span.start) + CARD_GAP - y, r.shown.layout.top(span.end) - y);
                if file == pinned {
                    from = from.max(push + CARD_GAP);
                }
                let (from, to) = (from.max(0.), to.min(bottom - top));
                (to > from).then_some([left + CARD_INSET, top + from, right - CARD_INSET, top + to])
            };
            (0..doc.diff.files.len()).filter_map(of).collect()
        })
    }

    /// All that lies on the background beside and under the diff, and over it; and from where down there is
    /// nothing else.
    fn panes(&mut self) -> (Vec<Pane>, f32) {
        let mut panes = self.cards();
        let (area, whole) = self.read(|r| (r.diff_scroll.bounds(), r.file.is_some()));
        let panels = self.cx.update(|cx| crate::ui::panels(cx));
        // A file's own tab is one card, and the area of its lines is in that.
        let edge = if whole { f32::from(area.right()) + 1. + CARD_INSET } else { f32::from(area.right()) };
        let (top, bottom) = (if whole { panes[0].sides[1] - CARD_GAP } else { f32::from(area.top()) }, WINDOW[1] - STATUS_BAR_H - PANEL_FOOT);
        assert!(panels.sidebar_open && panels.side_open);
        panes.push(Pane { sides: [0., 0., panels.sidebar_w + panels.side_w, bottom], round: card_round() });
        // With no file of the diff shown, there is nothing beside the cards.
        if edge >= WINDOW[0] {
            return (panes, top);
        }
        assert!((edge + RULER_W + RULER_INSET - WINDOW[0]).abs() < 1.1, "{edge}");
        panes.push(Pane { sides: [edge, top + CARD_GAP, edge + RULER_W, bottom], round: RULER_W / 2. });
        if !whole {
            // The buttons over the diff's corner.
            panes.push(Pane { sides: [edge - 110., bottom - 60., edge - 24., bottom], round: 0. });
        }
        (panes, top)
    }

    /// The places around the panes where the background bends, as where a shadow is cut off, or where something
    /// lies that isn't to be there.
    fn steps(&mut self, image: &RgbaImage) -> Vec<String> {
        let (panes, top) = self.panes();
        let scale = image.width() as f32 / WINDOW[0];
        let from = |p: f32| (p * scale).ceil() as u32;
        let left = panes[0].sides[0] - CARD_INSET - CARD_RADIUS;
        // Also a little over the view, where what is in it isn't to end.
        let (left, top, bottom) = (from(left), from(top - 4.), ((WINDOW[1] - STATUS_BAR_H) * scale) as u32);
        // Which pixels of each row are the background's: none at an edge, where there may be a line.
        let free: Vec<Vec<[u32; 2]>> = (top..bottom).map(|y| {
            let mut taken: Vec<[u32; 2]> = panes.iter().filter_map(|p| p.across((y as f32 + 0.5) / scale, 1.5)).map(|[a, b]| [(a * scale).floor().max(0.) as u32, (b * scale).ceil() as u32]).collect();
            taken.sort_unstable();
            let (mut free, mut x) = (Vec::new(), left);
            for [from, to] in taken {
                if from > x {
                    free.push([x, from]);
                }
                x = x.max(to);
            }
            free.push([x, image.width().max(x)]);
            free
        }).collect();
        let wide = image.width() as usize;
        let mut light = vec![None; wide * free.len()];
        for (row, spans) in free.iter().enumerate() {
            for x in spans.iter().flat_map(|&[from, to]| from..to) {
                let [r, g, b, _] = image.get_pixel(x, top + row as u32).0.map(i32::from);
                light[row * wide + x as usize] = Some(r + g + b);
            }
        }
        // A shadow gets darker evenly: a step that is far from the three before it and the three after is where
        // something ends. Told from eight pixels along that end, as each layer's colors are rounded.
        let mut found = Vec::new();
        for (across, along) in [(1, wide), (wide, 1)] {
            let step = |at: usize| {
                let mut p = [0; 8];
                for (k, p) in p.iter_mut().enumerate() {
                    *p = (*light.get(at + k * across)?)?;
                }
                Some((p[4] - p[3]) as f32 - (p[3] - p[0] + p[7] - p[4]) as f32 / 6.)
            };
            let mut seen = vec![false; light.len()];
            for at in 0..light.len() {
                if light[at].is_none() || seen[at] {
                    continue;
                }
                // All of a run of free pixels at once.
                let run: Vec<f32> = (0..).map(|k| at + k * along).take_while(|&a| a < light.len()).map_while(|a| {
                    seen[a] = true;
                    step(a)
                }).collect();
                found.extend(run.windows(8).enumerate().map(|(k, w)| (w.iter().sum::<f32>().abs() / 24., at + k * along + 3 * across)));
            }
        }
        found.retain(|(by, _)| *by > MOST);
        found.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        let of = found.len();
        found.into_iter().take(3).map(|(by, at)| format!("a step of {by:.1} at {}, {} ({of} such)", (at % wide) as f32 / scale, (top as usize + at / wide) as f32 / scale)).collect()
    }

    /// What is missing at the lower ends of the cards that show some of their lines there: what they are filled
    /// with has to go up to the line around them, round the corners too.
    fn open_ends(&mut self, image: &RgbaImage) -> Vec<String> {
        let scale = image.width() as f32 / WINDOW[0];
        let at = |x: f32, y: f32| image.get_pixel((x * scale) as u32, (y * scale) as u32).0;
        // Neither its head nor the band under that: the line on a band can have the band's color.
        let m = crate::theme::metrics();
        let lines = m.file_h + m.hunk_h + card_round();
        let mut found = Vec::new();
        for card in self.cards() {
            let [left, top, _, bottom] = card.sides;
            if bottom - top < lines {
                continue;
            }
            // Not where the corner is so flat that what is beside it is a line around the card.
            for row in (scale * 1.5) as usize..(card.round * scale) as usize {
                let y = bottom - (row as f32 + 0.5) / scale;
                let Some([from, to]) = card.across(y, 0.) else { continue };
                for (side, edge, inwards) in [("left", from, 1.), ("right", to, -1.)] {
                    // More than one: text can have the color of what is outside.
                    let outside = at(edge - 2. * inwards, y);
                    if [2.5, 3.5, 4.5].iter().all(|by| apart(at(edge + by * inwards, y), outside) < 12) {
                        found.push(format!("nothing in the lower {side} corner at {edge}, {y}"));
                    }
                }
            }
            for x in [left + card.round + 4., left + card.round + 9.] {
                let (line, over) = (at(x, bottom - 0.25), at(x, bottom - 2.25));
                if apart(line, over) < 4 {
                    found.push(format!("no line at the lower end at {x}, {bottom}: {line:?} under {over:?}"));
                }
            }
            // Where the corner is as far from its own sides as it gets.
            let of = |by: f32| at(left + card.round - by * 0.707, bottom - card.round + by * 0.707);
            if apart(of(card.round - 0.5), of(card.round - 3.)) < 4 {
                found.push(format!("no line around the lower left corner at {left}, {bottom}"));
            }
        }
        found
    }

    /// The cards that aren't at the whole pixels of the screen nearest to their places.
    fn misplaced(&mut self) -> Vec<String> {
        let (cards, laid_out) = (self.cards(), self.laid_out());
        assert_eq!(cards.len(), laid_out.len());
        let off = |(card, to_be): (&Pane, &[f32; 4])| {
            let to_be = to_be.map(crate::theme::snap);
            (0..4).any(|k| (card.sides[k] - to_be[k]).abs() > 0.01).then(|| format!("a card is at {:?}, not {to_be:?}", card.sides))
        };
        cards.iter().zip(&laid_out).filter_map(off).collect()
    }

    /// The sides of the cards along which the page shows between their lines and the line around the card. All the
    /// lines have to have a color of their own.
    fn open_sides(&mut self, image: &RgbaImage) -> Vec<String> {
        let (scale, m) = (image.width() as f32 / WINDOW[0], crate::theme::metrics());
        let pixels = |p: f32| (p * scale).round() as i64;
        let (line, mut found) = (pixels(crate::theme::hairline_w()), Vec::new());
        for card in self.cards() {
            let [left, top, right, bottom] = card.sides.map(pixels);
            let rows = top + pixels(m.file_h + m.hunk_h)..bottom - pixels(card.round);
            for (side, edge, inwards) in [("left", left + line, 1), ("right", right - line - 1, -1)] {
                let at = |x: i64, y: i64| image.get_pixel(x as u32, y as u32).0;
                // Only some of them where that is a letter.
                let open = rows.clone().filter(|&y| apart(at(edge, y), at(edge + 3 * inwards, y)) > 3).count();
                if open * 2 > rows.clone().count() {
                    found.push(format!("the page shows along the {side} side of the card from {top} to {bottom}"));
                }
            }
        }
        found
    }

    /// The heads of files that their card's shadow shows through. Over the desktop a head is one color where nothing
    /// is written in it: along its lower and its upper edge. Over a picture there is light at its ends and above.
    fn uneven_heads(&mut self, image: &RgbaImage) -> Vec<String> {
        let scale = image.width() as f32 / WINDOW[0];
        let at = |x: f32, y: f32| image.get_pixel((x * scale) as u32, (y * scale) as u32).0;
        let (high, plain) = (crate::theme::metrics().file_h, self.over == Over::Desktop);
        let heads = self.laid_out().into_iter().filter(|[_, top, _, bottom]| bottom - top > high);
        heads.filter_map(|[left, top, right, _]| {
            let (middle, lower) = ((left + right) / 2., top + high - 3.);
            let line = |from: f32, y: f32| (0..).map(move |k| (from + k as f32 / scale, y)).take_while(move |p| p.0 < middle);
            let edges = line(left + if plain { 3. } else { 20. }, lower).chain(line(if plain { left + card_round() } else { middle }, top + 3.));
            let by = edges.map(|(x, y)| apart(at(x, y), at(middle, lower))).max()?;
            (by > MOST as i32).then(|| format!("the head at {top} differs by {by} along its edges"))
        }).collect()
    }

    /// What isn't as it is to be with the diff scrolled to `y`.
    fn wrong_at(&mut self, what: &str, y: f32) -> Vec<String> {
        let image = self.at(y);
        if let Some(dir) = std::env::var_os("DV_CARDS") {
            image.save(std::path::Path::new(&dir).join(format!("{}.png", what.replace([' ', ',', '.', '\''], "-")))).unwrap();
        }
        let heads = if self.read(|r| r.file.is_some()) { Vec::new() } else { self.uneven_heads(&image) };
        let (steps, ends) = (self.steps(&image), self.open_ends(&image));
        steps.into_iter().chain(ends).chain(heads).map(|s| format!("{what}: {s}")).collect()
    }
}

/// Files of added lines: one longer than the view, one shorter, and another long one.
fn added() -> Fixture {
    let text = |n: usize| lines(n, |i| format!("new line {i} {}", "goes on and on to the other side ".repeat(i % 9)));
    Fixture::new(&[("a.ts", "old\n".into(), text(60)), ("b.ts", "old\n".into(), text(12)), ("c.ts", "old\n".into(), text(60))])
}

/// Scroll positions at which the view begins or ends in different parts of a card.
fn positions(screen: &mut Screen) -> Vec<(String, f32)> {
    screen.read(|r| {
        let (h, head) = (r.viewport_height(), r.head_h());
        let top = |file: usize| r.shown.layout.top(r.shown.doc.as_ref().unwrap().file_rows[file] as usize);
        let mut all = vec![("at the top".to_owned(), 0.), ("lines at both ends".to_owned(), 133.)];
        // The end of the first card, and the second one's head coming into view.
        all.extend([-20., -3., 4., 12., 17., 25., 60.].map(|by| (format!("{by} of the second row in view"), top(1) + by - h)));
        // The card of the pinned head ends under it, and then the next one pushes it up.
        all.extend([-36., -12., -5., 3., 12., 21., 40.].map(|by| (format!("the next card {by} over the pinned head"), top(2) - head + by)));
        all.push(("at the end".to_owned(), r.max_scroll()));
        all
    })
}

type Test = Box<dyn FnOnce() -> Vec<String> + Send>;

/// Runs them all at the same time, each in an app of its own.
fn at_once(tests: Vec<Test>) {
    let wrong: Vec<String> = std::thread::scope(|s| {
        let running: Vec<_> = tests.into_iter().map(|t| s.spawn(t)).collect();
        running.into_iter().flat_map(|t| t.join().expect("says what is wrong over this")).collect()
    });
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// In each theme, drawn by each of the renderers.
fn everywhere(over: Over, light: bool) {
    at_once(renderers().into_iter().enumerate().flat_map(|(by, renderer)| THEMES.map(|theme| Box::new(move || {
        let repo = added();
        let mut screen = Screen::open_over(over, renderer, &repo, theme, light);
        let look = if light { "light" } else { "dark" };
        let over = if over == Over::Desktop { "desktop" } else { "picture" };
        positions(&mut screen).into_iter().flat_map(|(what, y)| {
            let wrong = screen.wrong_at(&format!("{theme}, {look}, {over}, renderer {by}, {what}"), y);
            wrong.into_iter().chain(screen.misplaced().into_iter().map(|m| format!("{what}: {m}"))).collect::<Vec<_>>()
        }).collect()
    }) as Test)).collect());
}

#[test]
fn the_cards_are_whole_and_only_the_background_is_around_them_in_the_light() {
    everywhere(Over::Picture, true);
}

#[test]
fn the_cards_are_whole_and_only_the_background_is_around_them_in_the_dark() {
    everywhere(Over::Picture, false);
}

/// There what is under the head of a card shows through it.
#[test]
fn the_cards_are_whole_over_the_desktop() {
    everywhere(Over::Desktop, true);
    everywhere(Over::Desktop, false);
}

/// The same with the diff shown in other ways.
#[test]
fn the_cards_are_whole_however_the_diff_is_shown() {
    let split = || {
        let repo = added();
        let mut screen = Screen::open(&repo, "mural", true);
        screen.change(|r, cx| r.set_split(true, cx));
        positions(&mut screen).into_iter().step_by(3).flat_map(|(what, y)| screen.wrong_at(&format!("split, {what}"), y)).collect()
    };
    let one_file = || {
        let repo = added();
        let mut screen = Screen::open(&repo, "spotlight", false);
        screen.change(|r, cx| r.set_one_file(true, cx));
        let end = screen.read(|r| r.max_scroll());
        [0., 133., end].into_iter().flat_map(|y| screen.wrong_at(&format!("one file, {y}"), y)).collect()
    };
    // The bar of a file's long lines at its end is in the card's corner.
    let sideways = || {
        let repo = added();
        let mut screen = Screen::open(&repo, "mural", false);
        screen.change(|r, _| (0..3).for_each(|f| r.set_file_x(f, 1e6)));
        positions(&mut screen).into_iter().skip(1).step_by(3).flat_map(|(what, y)| screen.wrong_at(&format!("sideways, {what}"), y)).collect()
    };
    at_once(vec![Box::new(split), Box::new(one_file), Box::new(sideways)]);
}

/// The same on screens with other numbers of pixels for a point, on which neither a line nor a step of the wheel is
/// whole pixels.
#[test]
fn the_cards_are_whole_on_every_screen() {
    at_once([1., 1.25, 1.5, 1.75].map(|scale| Box::new(move || {
        let repo = added();
        let mut screen = Screen::open(&repo, "default", true);
        screen.cx.simulate_window_scale_factor_change(screen.window.into(), scale);
        screen.settle();
        let end = screen.read(|r| r.max_scroll());
        let steps = (0..).map(|k| 50. + 150. * k as f32).take_while(|y| *y < end).map(|y| (format!("scrolled by {y}"), y));
        // Also in the middle of a pixel, as by a trackpad.
        let all: Vec<_> = positions(&mut screen).into_iter().skip(1).step_by(4).chain(steps).chain([133.5, 133.5 / scale].map(|y| (format!("scrolled by {y}"), y))).collect();
        all.into_iter().flat_map(|(what, y)| {
            let what = format!("{scale} pixels to a point, {what}");
            let mut wrong = screen.wrong_at(&what, y);
            let image = screen.at(y);
            wrong.extend(screen.misplaced().into_iter().chain(screen.open_sides(&image)).map(|w| format!("{what}: {w}")));
            wrong
        }).collect()
    }) as Test).into());
}

/// The line between the halves of a split diff is as wide as the one around the card, and in one place: beside code,
/// comments and what reads as a document.
#[test]
fn the_line_in_the_middle_is_one_line_on_every_screen() {
    at_once([1., 1.25, 1.5, 1.75, 2.].map(|scale| Box::new(move || {
        let code = |new: &str| lines(9, |i| format!("{new} {i}"));
        let text = |new: &str| format!("# Title\n\nA text\n\n{new}\n\n{}- and\n- a list\n", if new == "new" { "More\n\nof it\n\n" } else { "" });
        let repo = Fixture::new(&[("a.ts", code("old"), code("new")), ("b.md", text("old"), text("new"))]);
        super::comments::leave(&repo, "a.ts", dv_core::comments::Side::New, (3, 3), "why?");
        let mut screen = Screen::open(&repo, "default", true);
        screen.change(|r, cx| r.set_split(true, cx));
        screen.cx.simulate_window_scale_factor_change(screen.window.into(), scale);
        screen.settle();
        let image = screen.at(0.);
        let pixels = |p: f32| (p * scale).round() as u32;
        let (cards, m, line) = (screen.cards(), crate::theme::metrics(), pixels(crate::theme::hairline_w()));
        assert_eq!(cards.len(), 2);
        let middle = (pixels(cards[0].sides[0]) + pixels(cards[0].sides[2])) / 2;
        // From where to where it is at the height `y`: what has neither the color on its left nor the one on its right.
        let wide = |y: u32| {
            let (from, to) = (middle - 4, middle + 5);
            let at = |x: u32| image.get_pixel(x, y).0;
            let on: Vec<u32> = (from..to).filter(|&x| apart(at(x), at(from)) > 6 && apart(at(x), at(to)) > 6).collect();
            (on.first().copied(), on.len() as u32)
        };
        let rows = cards.iter().zip([m.hunk_h, 0.]).flat_map(|(card, above)| {
            let [_, top, _, bottom] = card.sides;
            pixels(top + m.file_h + above) + 2..pixels(bottom - card_round())
        });
        let rows: Vec<_> = rows.map(|y| (y, wide(y))).collect();
        let first = rows[0].1.0;
        let off: Vec<_> = rows.iter().filter(|(_, (x, n))| *n != line || *x != first).collect();
        if off.is_empty() { Vec::new() } else { vec![format!("{scale} pixels to a point: in {} of {} rows it isn't {line} wide at {first:?}: {:?}", off.len(), rows.len(), off[0])] }
    }) as Test).into());
}

/// Lines of code are as far from each other as they are high, wherever the diff is scrolled to.
#[test]
fn lines_are_evenly_spaced_on_every_screen() {
    at_once([1., 1.25, 1.5, 1.75, 2.].map(|scale| Box::new(move || {
        let repo = Fixture::new(&[("a.txt", "H\n".into(), "HHHH\n".repeat(90))]);
        let mut screen = Screen::open(&repo, "default", true);
        screen.cx.simulate_window_scale_factor_change(screen.window.into(), scale);
        screen.settle();
        let pixels = |p: f32| (p * scale).round() as u32;
        let left = pixels(screen.read(|r| f32::from(r.diff_scroll.bounds().left()) + r.code_left(0, crate::selection::SelSide::Unified)));
        let mut wrong = Vec::new();
        for y in (0..24).map(|k| 50. * k as f32).chain([33.3, 133.5, 700. / scale]) {
            let image = screen.at(y);
            let (m, [_, top, _, bottom]) = (crate::theme::metrics(), screen.cards()[0].sides);
            // Every line begins with the same letter.
            let inked = |y: u32| (left..left + pixels(m.char_w)).any(|x| image.get_pixel(x, y).0[..3].iter().all(|c| *c < 110));
            let rows = pixels(top + m.file_h + m.hunk_h)..pixels(bottom - card_round());
            let begin: Vec<u32> = rows.filter(|&y| inked(y) && !inked(y - 1)).collect();
            assert!(begin.len() > 10, "{begin:?}");
            let steps: Vec<u32> = begin.windows(2).map(|w| w[1] - w[0]).collect();
            if steps.iter().any(|s| *s != pixels(m.line_h)) {
                wrong.push(format!("{scale} pixels to a point, scrolled by {y}: lines are {} high, and begin {steps:?} after another", pixels(m.line_h)));
            }
        }
        wrong
    }) as Test).into());
}

/// Long enough for a card of it to be higher than the view.
fn long_comment() -> String {
    lines(40, |i| format!("- a point number {i}"))
}

/// The same where comments are in the cards, and where they are cards of their own after the diff.
#[test]
fn the_cards_are_whole_with_comments() {
    let in_lines = || {
        let repo = added();
        super::comments::leave(&repo, "a.ts", dv_core::comments::Side::New, (20, 22), &long_comment());
        let mut screen = Screen::open(&repo, "mural", true);
        let from = screen.read(|r| r.shown.layout.top(r.comments.slots[0].row as usize) - r.viewport_height());
        (1..8).map(|k| from + k as f32 * 97.).flat_map(|y| screen.wrong_at(&format!("a comment in view, {y}"), y)).collect()
    };
    // Being written, on files that are as they were by then.
    let after = |hidden: bool| move || {
        let repo = Fixture::new(&[("a.ts", "old\n".into(), lines(12, |i| format!("new {i}"))), ("d.ts", "d\n".into(), "d, new\n".into()), ("e.ts", "e\n".into(), "e, new\n".into())]);
        let mut screen = Screen::open(&repo, "default", !hidden);
        for file in [1, 2] {
            let review = screen.review.clone();
            screen.cx.update(|cx| screen.window.update(cx, |_, window, cx| review.update(cx, |r, cx| {
                r.comment_on(file, dv_core::comments::Side::New, 1, 1, window, cx);
                let field = r.comments.drafts.last().unwrap().input.clone();
                field.update(cx, |field, cx| field.set_value(long_comment(), window, cx));
            }))).unwrap();
            screen.settle();
        }
        git(&repo.path, &["checkout", "-q", "main", "--", "d.ts", "e.ts"]);
        git(&repo.path, &["commit", "-qam", "as they were"]);
        screen.change(|r, cx| r.refresh(cx));
        if hidden {
            screen.cx.update(|cx| crate::settings::update(cx, |s| s.hidden_files = vec![crate::file_mark::Kind::Code]));
        }
        screen.settle();
        // From where what is said of hidden files is out of view.
        let (after, room, from, end) = screen.read(|r| (r.end_height(), r.viewport_height(), r.hidden_message_h(), r.max_scroll()));
        assert!(after > room, "{after}");
        (0..=12).map(|k| from + k as f32 * (end - from) / 12.).flat_map(|y| screen.wrong_at(&format!("comments after the diff, files hidden {hidden}, {y:.0}"), y)).collect()
    };
    at_once(vec![Box::new(in_lines), Box::new(after(false)), Box::new(after(true))]);
}

/// The frame around a file that only what is new is shown of goes round the corners too.
#[test]
fn the_frame_of_what_is_new_is_around_a_whole_card() {
    let text = |new: &str| lines(80, |i| if i % 2 == 0 { format!("{new} {i}") } else { format!("line {i}") });
    let repo = Fixture::new(&[("a.ts", text("old"), text("new")), ("b.ts", text("old"), text("new"))]);
    at_once(vec![Box::new(move || {
        let mut screen = Screen::open(&repo, "mural", true);
        screen.change(|r, cx| r.toggle_viewed(0, cx));
        super::comments::write(&repo, "a.ts", &text("newer"));
        git(&repo.path, &["commit", "-qam", "more"]);
        screen.change(|r, cx| r.refresh(cx));
        screen.change(|r, cx| {
            if r.shown.doc.as_ref().unwrap().diff.files[0].since_viewed.is_none() {
                r.toggle_since_viewed(0, cx);
            }
        });
        screen.settle();
        let head = screen.read(|r| {
            assert!(r.shown.doc.as_ref().unwrap().diff.files[0].since_viewed.is_some());
            let top = r.shown.layout.top(r.shown.doc.as_ref().unwrap().file_rows[1] as usize);
            (top, r.head_h())
        });
        let mut wrong = Vec::new();
        for (what, y) in [("a frame at the top", 0.), ("a frame round a card that goes on both ways", 300.), ("a frame over a pinned head", head.0 - head.1 - 9.), ("a frame pushed up", head.0 - head.1 + 15.)] {
            wrong.extend(screen.wrong_at(what, y));
            let (image, card) = (screen.at(y), screen.cards()[0]);
            let scale = image.width() as f32 / WINDOW[0];
            let at = |x: f32, y: f32| image.get_pixel((x * scale) as u32, (y * scale) as u32).0;
            let [left, top, right, bottom] = card.sides;
            // Half a point outside of each side, and of a corner.
            let (x, y, by) = ((left + right) / 2., (top + bottom) / 2., (card.round + 0.5) * 0.707);
            let on = [(left - 0.5, y), (right + 0.5, y), (x, bottom + 0.5), (left + card.round - by, bottom - card.round + by)];
            let frame = at(left - 0.5, y);
            wrong.extend(on.iter().filter(|&&(x, y)| apart(at(x, y), frame) > 40 || apart(at(x, y), at(left - 4., (top + bottom) / 2.)) < 40).map(|p| format!("{what}: no frame at {p:?}")));
        }
        wrong
    })]);
}

/// A file's own tab is one card.
#[test]
fn a_files_own_tab_is_a_whole_card() {
    at_once(THEMES.map(|theme| Box::new(move || {
        let repo = added();
        let light = theme == "mural";
        let mut screen = Screen::open(&repo, theme, light);
        screen.change(|r, cx| r.open_file(0, None, cx));
        screen.settle();
        screen.review = screen.cx.update(|cx| screen.app.read(cx).active_review().cloned().unwrap());
        let end = screen.read(|r| {
            assert!(r.file.is_some());
            r.max_scroll()
        });
        [0., 133., end].into_iter().flat_map(|y| screen.wrong_at(&format!("{theme}, a file's own tab, {y:.0}"), y)).collect()
    }) as Test).into());
}
