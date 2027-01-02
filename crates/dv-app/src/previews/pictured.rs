//! Picture files: in the diff both versions of one, side by side or one over the other, and whole in a
//! tab of their own.

use super::*;
use crate::diff_pane::CARD_FOOT;
use crate::ui::{Nothing, SMALL_ICON, TAG_RADIUS, busy, later, segment, segments, spinner};
use futures::StreamExt;
use gpui::{AppContext, FontWeight, ObjectFit, Pixels, Point, StyledImage, img};

/// Around the pictures of a file.
const ROUND: f32 = 24.;
/// Between its two versions.
const BETWEEN: f32 = 28.;
/// From a picture to what is said under it.
const TO_CAPTION: f32 = 10.;
const CAPTION_H: f32 = 18.;
/// Less wide than this, a caption leaves out how many bytes a picture has: the name of its version goes first.
const NARROW_CAPTION: f32 = 200.;
/// No picture is higher than this in the diff: what is around it is in view too.
const HIGHEST: f32 = 520.;
/// The room of a version that can't be drawn.
const BROKEN: (f32, f32) = (240., 135.);
/// The knob of a swipe, and the smallest picture that has one on it.
const KNOB: f32 = 28.;
const KNOB_FROM: f32 = 72.;
/// The squares behind a picture that can be seen through.
const SQUARE: f32 = 8.;
/// From this width on, a header has room for the two ways to show a changed picture.
const WAYS_FROM: f32 = 480.;

/// Pixels kept of a picture in the diff, which is never drawn larger, and of a whole one: no more than a
/// window can draw at once.
const IN_DIFF: (u32, u32) = (3200, 1200);
const WHOLE: (u32, u32) = (8192, 8192);
/// So many files are read together.
pub(super) const FILES_AT_ONCE: usize = 8;
/// For how long the pictures of a diff are read before it is shown.
pub(super) const READ_FOR: Duration = Duration::from_millis(50);

/// How soon to look whether a moment was drawn: at first, and in a window that isn't.
const SOON: Duration = Duration::from_millis(5);
const LATER: Duration = Duration::from_millis(500);

/// How the reader looks at pictures.
#[derive(Default)]
pub(super) struct Ways {
    /// The files whose versions are over one another, by path, and where the line between them is, from
    /// the left edge (0) to the right one (1).
    swiped: HashSet<String>,
    lines: HashMap<String, f32>,
    /// A whole one as large as it is, not as large as fits.
    full: bool,
    /// Where a whole one was taken to be moved, and how it was scrolled.
    taken: Option<(Point<Pixels>, f32, f32)>,
    /// The ones that move, on screen, each with what plays it: that ends with it.
    playing: Vec<(Picture, gpui::Task<()>)>,
}

impl Ways {
    pub(super) fn is_swiped(&self, path: &str) -> bool {
        self.swiped.contains(path)
    }

    fn line(&self, path: &str) -> f32 {
        self.lines.get(path).copied().unwrap_or(0.5)
    }
}

/// The line of file `.0` is dragged; or a whole picture is.
struct LineDrag(usize);
struct Pan;

/// What a picture can take.
pub(super) struct Room {
    w: f32,
    h: f32,
    /// In a tab of its own; `Some(true)`: as large as it is.
    whole: Option<bool>,
}

/// How many times as large as they are the versions are drawn, and how high the row is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Placed {
    scale: f32,
    pub(super) h: f32,
}

/// Each version's blob, which says what is in it without reading it; and whether it is read from disk,
/// where it can become another.
fn blobs(f: &FileDiff, sides: &Sides) -> Option<Texts> {
    // Shown since it was viewed, a file has another old version.
    let (old, new) = f.index.as_deref().filter(|_| f.since_viewed.is_none())?.split_once("..")?;
    let of = |base: bool, blob: &str| match path_on(f, base) {
        // One that git didn't look at.
        Some(_) if blob.bytes().all(|b| b == b'0') => None,
        Some(path) => Some(Some(hash_of(&(path, blob, !base && sides.new.is_none())))),
        None => Some(None),
    };
    Some([of(true, old)?, of(false, new)?])
}

fn hash_of(it: &impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    it.hash(&mut hasher);
    hasher.finish()
}

impl Reader {
    /// Reads how large the pictures of `files` are, in as much time as there is `for_`: some, at least. A
    /// whole one is drawn too.
    pub(super) fn read_pictures(&self, repo: &Repo, diff: &Diff, files: &[usize], sides: &Sides, for_: Option<Duration>) -> Previewed {
        let until = for_.map(|t| Instant::now() + t);
        #[cfg(test)]
        let until = if NO_TIME.get() { for_.map(|_| Instant::now()) } else { until };
        let mut read = Previewed::new();
        let known = |i: usize| self.documents.get(&blobs(&diff.files[i], sides).filter(|_| !sides.whole)?);
        let (there, new): (Vec<usize>, Vec<usize>) = files.iter().partition(|&&i| known(i).is_some());
        for i in there {
            if let Some((passages, blobs)) = known(i).zip(blobs(&diff.files[i], sides)) {
                read.insert(i, Preview::of_picture(blobs, passages.clone()));
            }
        }
        for some in new.chunks(FILES_AT_ONCE) {
            read.extend(self.read_some(repo, diff, some, sides));
            if until.is_some_and(|until| Instant::now() > until) {
                break;
            }
        }
        read
    }

    fn read_some(&self, repo: &Repo, diff: &Diff, files: &[usize], sides: &Sides) -> Vec<(usize, Preview)> {
        let revs = [sides.old.as_deref(), sides.new.as_deref()];
        // A file in its own tab is that of one version.
        let path = |i: usize, side: usize| path_on(&diff.files[i], side == 0).filter(|_| side == 1 || revs[0].is_some() && !sides.whole);
        let in_git = pictures::each(&[0, 1], 2, |&side| {
            let paths: Vec<String> = files.iter().filter(|&&i| diff.files[i].since_viewed.is_none()).filter_map(|&i| path(i, side)).map(str::to_owned).collect();
            Some(texts(repo, pictures::MOST_BYTES as u64, revs[side], &paths))
        });
        let in_git: Vec<_> = in_git.into_iter().map(Option::unwrap_or_default).collect();
        let versions: Vec<(usize, usize)> = files.iter().flat_map(|&i| [(i, 0), (i, 1)]).collect();
        let at_once = std::thread::available_parallelism().map_or(2, |n| n.get().div_ceil(2));
        let most = if sides.whole { WHOLE } else { IN_DIFF };
        let read = pictures::each(&versions, at_once, |&(i, side)| {
            let (f, path) = (&diff.files[i], path(i, side)?);
            let since = f.since_viewed.as_ref().map(|s| if side == 0 { s.was.as_bytes() } else { s.now.as_bytes() });
            let bytes = since.or_else(|| in_git[side].get(path).map(Vec::as_slice));
            // What was viewed is in no revision that is compared.
            let at = since.is_none().then_some((repo, revs[side]));
            let picture = bytes.and_then(|bytes| Picture::of_file(path, bytes, at, most, &self.known, &self.svg));
            if sides.whole && let Some(p) = picture.as_ref().filter(|p| p.ask()) {
                p.draw(&self.svg);
            }
            Some((Block::of_file(path, picture), bytes.map(|b| hash_of(&b))))
        });
        let mut read = read.into_iter();
        let one = |&i: &usize| {
            let (old, new) = (read.next()?, read.next()?);
            let texts = blobs(&diff.files[i], sides).unwrap_or([&old, &new].map(|v| v.as_ref().and_then(|v| v.1)));
            let shown = match (old.map(|v| v.0), new.map(|v| v.0)) {
                (Some(old), Some(new)) => Shown::Changed { one: None, old: Box::new(old), new, rows: Vec::new() },
                (None, Some(new)) if sides.whole => Shown::Same { old: None, new },
                (None, Some(new)) => Shown::Added(new),
                (Some(old), None) => Shown::Removed(old),
                (None, None) => return None,
            };
            let passage = Passage { old: (0, 0), new: (0, 0), shown, renumbered: false, group: 0 };
            // With nothing to draw, it is shown as any other file.
            let any = passage.blocks().any(|b| b.picture().is_some());
            any.then(|| (i, Preview::of_picture(texts, Arc::new(vec![passage]))))
        };
        files.iter().map(one).collect::<Vec<_>>().into_iter().flatten().collect()
    }
}

impl Preview {
    fn of_picture(blobs: Texts, passages: Arc<Vec<Passage>>) -> Preview {
        Preview { pictured: true, ..Preview::of(blobs, passages) }
    }

    /// Its old version and its new one, those there are; one that can't be read is none in it.
    fn versions_of_picture(&self) -> [Option<Option<&Picture>>; 2] {
        match &self.passages[0].shown {
            Shown::Same { new, .. } | Shown::Added(new) => [None, Some(new.picture())],
            Shown::Removed(old) => [Some(old.picture()), None],
            Shown::Changed { old, new, .. } => [Some(old.picture()), Some(new.picture())],
        }
    }

    /// Whether there are two pictures to look at.
    fn has_two(&self) -> bool {
        self.versions_of_picture().iter().all(|v| v.flatten().is_some())
    }

    #[cfg(test)]
    pub fn says_of_picture(&self) -> [Option<String>; 2] {
        self.versions_of_picture().map(|v| v.flatten().map(Picture::says))
    }

    #[cfg(test)]
    pub fn held(&self) -> usize {
        self.versions_of_picture()[1].flatten().map_or(0, Picture::held)
    }

    /// How many pixels wide each version is drawn.
    #[cfg(test)]
    pub fn drawn_widths(&self) -> [Option<i32>; 2] {
        self.versions_of_picture().map(|v| Some(v.flatten()?.data()?.size(0).width.0))
    }

    /// What is drawn of its new version.
    #[cfg(test)]
    pub fn drawn_of_picture(&self) -> Option<gpui::ImageId> {
        self.versions_of_picture()[1].flatten()?.data().map(|d| d.id)
    }

    pub(super) fn picture_row(&self) -> ReadRow {
        let [old, new] = self.versions_of_picture().map(|v| v.is_some());
        let change = self.passages[0].is_change();
        ReadRow { removed: old && change, added: new && change, ..ReadRow::default() }
    }

    /// How its versions are placed in `room`: both as many times as large as they are.
    pub(super) fn placed(&self, room: &Room, swiped: bool) -> Placed {
        let there = self.versions_of_picture().into_iter().flatten().map(|p| p.map_or(BROKEN, Picture::size)).collect::<Vec<_>>();
        let (w, h) = there.iter().fold((1f32, 1f32), |(w, h), s| (w.max(s.0), h.max(s.1)));
        let fit = |to: (f32, f32)| (to.0.max(1.) / w).min(to.1.max(1.) / h).min(1.);
        match room.whole {
            Some(full) => {
                let scale = if full { 1. } else { fit((room.w - 2. * ROUND, room.h - 2. * ROUND)) };
                Placed { scale, h: ((h * scale).round() + 2. * ROUND).max(room.h) }
            }
            None => {
                let columns = if there.len() == 2 && !(swiped && self.has_two()) { 2. } else { 1. };
                let scale = fit(((room.w - 2. * ROUND - (columns - 1.) * BETWEEN) / columns, HIGHEST));
                Placed { scale, h: snap(2. * ROUND - CARD_FOOT + (h * scale).round().max(1.) + TO_CAPTION + ux(CAPTION_H)) }
            }
        }
    }
}

fn scaled((w, h): (f32, f32), scale: f32) -> (f32, f32) {
    ((w * scale).round().max(1.), (h * scale).round().max(1.))
}

/// `picture` in its room; none: it can't be read.
fn frame(id: String, picture: Option<&Picture>, (w, h): (f32, f32)) -> gpui::Div {
    let round = px(TAG_RADIUS.min(w / 4.));
    let room = div().relative().flex_none().w(px(w)).h(px(h)).rounded(round).overflow_hidden();
    let quiet = |d: gpui::Div| d.flex().items_center().justify_center().bg(ca(NUMBER_BG)).text_size(tx(SECONDARY)).text_color(c(FG_DIM));
    match picture {
        Some(p) if let Some(data) = p.data() => room
            .when(p.is_clear(), |d| d.bg(ca(NUMBER_BG)).child(div().absolute().inset_0().bg(gpui::checkerboard(ca(NUMBER_BG), SQUARE))))
            .child(img(data).size_full().rounded(round).object_fit(ObjectFit::Fill)),
        Some(p) if !p.is_broken() => quiet(room).child(later(id, spinner())),
        _ => quiet(room).child("Can't be shown"),
    }
}

/// Around a picture, for one as light or as dark as what it is on.
fn edge(w: f32) -> gpui::Div {
    div().absolute().inset_0().rounded(px(TAG_RADIUS.min(w / 4.))).border_1().border_color(ca(HAIRLINE))
}

/// Paints a picture that is `at` some place, as much of it as `view` has, which has round corners below.
fn paint_in(view: gpui::Bounds<Pixels>, at: gpui::Bounds<Pixels>, data: Arc<RenderImage>, clear: bool, window: &mut gpui::Window) {
    let shown = view.intersect(&at);
    let own = px(TAG_RADIUS);
    let below = |cut: bool| if cut { px(CARD_FOOT - 1.) } else { own };
    let above = |cut: bool| if cut { px(0.) } else { own };
    let (left, right, top, bottom) = (at.left() < view.left(), at.right() > view.right(), at.top() < view.top(), at.bottom() > view.bottom());
    let corners = gpui::Corners { top_left: above(left || top), top_right: above(right || top), bottom_left: below(left || bottom), bottom_right: below(right || bottom) };
    if clear {
        window.paint_quad(gpui::fill(shown, ca(NUMBER_BG)).corner_radii(corners));
        window.paint_quad(gpui::fill(shown, gpui::checkerboard(ca(NUMBER_BG), SQUARE)).corner_radii(corners));
    }
    window.paint_image(shown, at, corners, data, 0, false).ok();
}

impl Review {
    pub(super) fn picture_room(&self) -> Room {
        Room { w: self.row_w(), h: self.viewport_height(), whole: self.file.is_some().then_some(self.previews.pictured.full) }
    }

    /// Whether file `file` is shown as a picture.
    pub(crate) fn is_pictured(&self, file: usize) -> bool {
        self.shown.previews.read.get(&file).is_some_and(|p| p.pictured)
    }

    /// The picture that fills this tab.
    pub(crate) fn whole_picture(&self) -> Option<&Preview> {
        self.file.as_ref()?;
        self.shown.previews.read.get(&0).filter(|p| p.pictured)
    }

    /// Whether a file can be opened in a tab of its own.
    pub(crate) fn opens_whole(&self, file: usize) -> bool {
        self.is_pictured(file) || self.shown.doc.as_ref().and_then(|d| d.diff.files.get(file)).is_some_and(|f| !f.binary)
    }

    /// How far a picture can be scrolled sideways: a whole one, wider than its tab.
    pub(crate) fn picture_max_x(&self) -> f32 {
        let Some(p) = self.whole_picture() else { return 0. };
        let (room, size) = (self.picture_room(), p.versions_of_picture()[1].flatten().map_or(BROKEN, Picture::size));
        (scaled(size, p.placed(&room, false).scale).0 + 2. * ROUND - room.w).max(0.)
    }

    /// What is in the place of file `file`'s card while its picture is read.
    pub(crate) fn picture_on_its_way(&self, file: usize) -> Option<AnyElement> {
        let waits = self.shown.doc.as_ref().is_some_and(|d| d.diff.files[file].binary) && self.is_previewed(file) && !self.is_pictured(file);
        waits.then(|| busy(format!("picture-reading-{file}"), "Loading picture…").into_any_element())
    }

    /// Row `row`, which is the picture that file `file` is.
    pub(super) fn render_pictured(&self, row: usize, p: &Preview, cx: &mut Context<Self>) -> AnyElement {
        let Some(doc) = &self.shown.doc else { return div().into_any_element() };
        let file = doc.rows[row].file as usize;
        let path = doc.diff.files[file].path().to_owned();
        let room = self.picture_room();
        let swiped = self.previews.pictured.is_swiped(&path) && p.has_two();
        let placed = p.placed(&room, swiped);
        if room.whole.is_some() {
            return self.render_whole_picture(p, &room, placed, cx);
        }
        let versions = p.versions_of_picture();
        let since = doc.diff.files[file].since_viewed.is_some();
        let caption = |side: usize, w: f32| {
            let picture = versions[side].flatten();
            let label = match side {
                0 if since => "viewed".to_owned(),
                _ => self.version(side == 0).map_or_else(String::new, |v| v.label),
            };
            div()
                .debug_selector(move || format!("picture-says-{file}-{side}"))
                .h(px(ux(CAPTION_H)))
                .max_w(px(w))
                .flex()
                .items_center()
                .gap(px(8.))
                .whitespace_nowrap()
                .text_size(tx(SECONDARY))
                .text_color(c(FG_DIM))
                .child(div().min_w_0().overflow_hidden().text_ellipsis().font_weight(FontWeight::SEMIBOLD).text_color(c(if side == 0 { STATUS_DELETED } else { STATUS_ADDED })).child(label))
                .children(picture.map(|p| div().flex_none().child(if w < ux(NARROW_CAPTION) { p.says_pixels() } else { p.says() })))
        };
        let size = |side: usize| scaled(versions[side].flatten().map_or(BROKEN, Picture::size), placed.scale);
        let one = |side: usize, w: f32| {
            let (id, size) = (format!("picture-{file}-{side}"), size(side));
            let picture = frame(id.clone(), versions[side].flatten(), size).child(edge(size.0)).debug_selector(move || id);
            div().flex().flex_col().items_center().justify_end().gap(px(TO_CAPTION)).child(picture).child(caption(side, w))
        };
        let source = self.source_of_match(row);
        let all = div().relative().size_full().flex().justify_center().pt(px(ROUND)).gap(px(BETWEEN)).when_some(source, |d, source| {
            d.child(div().id(("source-hit", row)).absolute().inset_0().border_2().border_color(ca(MATCH_CURRENT_BG)).tip(source))
        });
        if swiped {
            let (a, b) = (size(0), size(1));
            let (w, h) = (a.0.max(b.0), a.1.max(b.1));
            // Under a small picture, both captions still have room.
            let below = w.max((room.w - 2. * ROUND).min(ux(440.)));
            let under = div().w(px(below)).flex().justify_between().gap(px(12.)).child(caption(0, below / 2. - 6.)).child(caption(1, below / 2. - 6.));
            return all.child(div().flex().flex_col().items_center().gap(px(TO_CAPTION)).child(self.render_swipe(file, &path, versions.map(Option::flatten), [a, b], (w, h), cx)).child(under)).into_any_element();
        }
        let there: Vec<usize> = (0..2).filter(|&side| versions[side].is_some()).collect();
        let column = (room.w - 2. * ROUND - (there.len() as f32 - 1.) * BETWEEN) / there.len() as f32;
        all.children(there.into_iter().map(|side| one(side, column))).into_any_element()
    }

    /// Both versions in one place: the old one up to the line, and the new one from there on.
    fn render_swipe(&self, file: usize, path: &str, versions: [Option<&Picture>; 2], sizes: [(f32, f32); 2], (w, h): (f32, f32), cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let line = (w * self.previews.pictured.line(path)).round();
        let at = crate::ui::Bounds::default();
        let press = at.clone();
        let version = |side: usize| frame(format!("swiped-{file}-{side}"), versions[side], sizes[side]).child(edge(sizes[side].0)).absolute().top_0();
        div()
            .id(eid("swipe", file))
            .debug_selector(move || format!("swipe-{file}"))
            .relative()
            .flex_none()
            .w(px(w))
            .h(px(h))
            .cursor_col_resize()
            .child(div().absolute().top_0().bottom_0().left_0().w(px(line)).overflow_hidden().child(version(0).left_0()))
            .child(div().absolute().top_0().bottom_0().left(px(line)).right_0().overflow_hidden().child(version(1).left(px(-line))))
            .child(div().absolute().top_0().bottom_0().left(px(line - 1.)).w(px(2.)).bg(c(ON_ACCENT)).shadow_md())
            .when(w.min(h) >= KNOB_FROM, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(((h - KNOB) / 2.).round()))
                        .left(px(line - KNOB / 2.))
                        .size(px(KNOB))
                        .rounded_full()
                        .bg(c(ON_ACCENT))
                        .shadow_md()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(app_icon("arrow-left-right").size(px(SMALL_ICON)).text_color(c(ON_KNOB))),
                )
            })
            .child(gpui::canvas(move |bounds, _, _| at.set(Some(bounds)), |_, _, _, _| ()).absolute().inset_0())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.diff_focus, cx);
                    if let Some(at) = press.get() {
                        this.swipe_to(file, (ev.position.x - at.left()) / at.size.width, cx);
                    }
                }),
            )
            .on_drag(LineDrag(file), |_, _, _, cx| cx.new(|_| Nothing))
            .on_drag_move(cx.listener(move |this, ev: &gpui::DragMoveEvent<LineDrag>, _, cx| {
                // Every one is told of every drag.
                if ev.drag(cx).0 == file {
                    this.swipe_to(file, (ev.event.position.x - ev.bounds.left()) / ev.bounds.size.width, cx);
                }
            }))
    }

    /// Where the line between the versions of file `file` is.
    #[cfg(test)]
    pub fn swipe_line(&self, file: usize) -> f32 {
        self.previews.pictured.line(self.shown.doc.as_ref().unwrap().diff.files[file].path())
    }

    fn swipe_to(&mut self, file: usize, to: f32, cx: &mut Context<Self>) {
        if let Some(f) = self.shown.doc.as_ref().and_then(|d| d.diff.files.get(file)) {
            self.previews.pictured.lines.insert(f.path().to_owned(), to.clamp(0., 1.));
            cx.notify();
        }
    }

    /// The picture that this tab's file is, in the middle of it.
    fn render_whole_picture(&self, p: &Preview, room: &Room, placed: Placed, cx: &mut Context<Self>) -> AnyElement {
        let picture = p.versions_of_picture()[1].flatten();
        let (w, h) = scaled(picture.map_or(BROKEN, Picture::size), placed.scale);
        let more = self.picture_max_x();
        let left = if more > 0. { ROUND - self.file_x(0) } else { ((room.w - w) / 2.).round() };
        let moves = more > 0. || self.max_scroll() > 0.;
        let frame = match picture.and_then(|p| Some((p.data()?, p.is_clear()))) {
            // Cut off by the card, it has the card's round corners there.
            Some((data, clear)) if moves => {
                let view = self.diff_scroll.clone();
                let paint = move |at, _, window: &mut gpui::Window, _: &mut gpui::App| paint_in(view.bounds(), at, data, clear, window);
                div().w(px(w)).h(px(h)).child(gpui::canvas(|_, _, _| (), paint).size_full())
            }
            _ => frame("picture-whole".into(), picture, (w, h)).child(edge(w)),
        };
        let frame = frame.absolute().left(px(left)).top(px(((placed.h - h) / 2.).round())).debug_selector(|| "picture-whole".into());
        div()
            .id("whole-picture")
            .relative()
            .size_full()
            .overflow_hidden()
            .child(frame)
            .when(moves, |d| {
                d.cursor_grab()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, ev: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            window.focus(&this.diff_focus, cx);
                            this.previews.pictured.taken = Some((ev.position, this.file_x(0), this.scroll_y()));
                        }),
                    )
                    .on_drag(Pan, |_, _, _, cx| cx.new(|_| Nothing))
                    .on_drag_move(cx.listener(|this, ev: &gpui::DragMoveEvent<Pan>, _, cx| {
                        if let Some((from, x, y)) = this.previews.pictured.taken {
                            let by = ev.event.position - from;
                            this.set_file_x(0, x - f32::from(by.x));
                            this.set_scroll_y(y - f32::from(by.y));
                            cx.notify();
                        }
                    }))
            })
            .into_any_element()
    }

    /// In the header of a changed picture: how its two versions are shown.
    pub(crate) fn picture_ways(&self, id: &'static str, file: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let swiped = self.previews.pictured.is_swiped(self.shown.doc.as_ref()?.diff.files.get(file)?.path());
        let has_two = self.shown.previews.read.get(&file).is_some_and(|p| p.pictured && p.has_two());
        (has_two && self.row_w() >= ux(WAYS_FROM)).then(|| {
            let way = |says: &'static str, swipe: bool| {
                segment(eid(says, file), says, swiped == swipe, true).debug_selector(move || format!("{id}-{file}-{says}")).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.swipe_picture(file, swipe, cx)
                }))
            };
            let ways = [way("Side by side", false), way("Swipe", true)];
            segments().id(eid(id, file)).flex_none().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).children(ways).into_any_element()
        })
    }

    /// Shows the versions of a picture over one another, or side by side again.
    pub(crate) fn swipe_picture(&mut self, file: usize, on: bool, cx: &mut Context<Self>) {
        let Some(path) = self.shown.doc.as_ref().and_then(|d| d.diff.files.get(file)).map(|f| f.path().to_owned()) else { return };
        self.settle_scroll();
        let place = self.top_anchor();
        if on { self.previews.pictured.swiped.insert(path) } else { self.previews.pictured.swiped.remove(&path) };
        self.show_previews(Some(file), place);
        cx.notify();
    }

    /// In the head of a tab that is a picture: how large it is, and how it is shown.
    pub(crate) fn picture_head(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let picture = self.whole_picture()?.versions_of_picture()[1].flatten()?;
        let full = self.previews.pictured.full;
        let way = |id: &'static str, says: &'static str, to: bool| {
            segment(id, says, full == to, true).debug_selector(move || id.to_owned()).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.show_picture_full(to, cx)))
        };
        let ways = [way("picture-fit", "Fit", false), way("picture-full", "100%", true)];
        Some(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(14.))
                .child(div().debug_selector(|| "picture-size".into()).text_size(tx(SECONDARY)).text_color(c(FG_MUTED)).child(picture.says()))
                .child(segments().children(ways))
                .into_any_element(),
        )
    }

    /// Shows the tab's picture as large as it is, its middle in view, or as large as fits.
    fn show_picture_full(&mut self, full: bool, cx: &mut Context<Self>) {
        if self.previews.pictured.full == full {
            return;
        }
        self.previews.pictured.full = full;
        self.rows_changed();
        self.set_scroll_y(self.max_scroll() / 2.);
        self.set_file_x(0, self.picture_max_x() / 2.);
        cx.notify();
    }

    /// Shows the moments of the pictures `in_view` that move, for as long as they are.
    pub(super) fn play_pictures(&mut self, in_view: &[Picture], cx: &mut Context<Self>) {
        let playing = &mut self.previews.pictured.playing;
        if cx.reduce_motion() {
            return playing.clear();
        }
        playing.retain(|(p, _)| p.moves() && holds(in_view, p));
        let begin: Vec<Picture> = in_view.iter().filter(|p| p.moves() && !playing.iter().any(|(q, _)| q.is(p))).cloned().collect();
        for picture in begin {
            let (playing, mut moments) = (picture.clone(), picture.play());
            let task = cx.spawn(async move |this, cx| {
                let mut until: Option<gpui::Task<()>> = None;
                let mut drawn = None;
                while let Some((moment, shown)) = moments.next().await {
                    if let Some(until) = until {
                        until.await;
                    }
                    // Until the one before was drawn: a window behind others isn't, and would keep them all.
                    let mut wait = SOON;
                    loop {
                        match this.read_with(cx, |this, _| drawn != Some(this.previews.draws)) {
                            Ok(true) => break,
                            Ok(false) => cx.background_executor().timer(wait).await,
                            Err(_) => return,
                        }
                        wait = (2 * wait).min(LATER);
                    }
                    let showing = this.update(cx, |this, cx| {
                        drawn = Some(this.previews.draws);
                        this.previews.gone.extend(picture.show(moment));
                        gpui::App::notify(cx, this.pane.entity_id());
                    });
                    if showing.is_err() {
                        return;
                    }
                    until = Some(cx.background_executor().timer(shown));
                }
            });
            self.previews.pictured.playing.push((playing, task));
        }
    }

    /// Another tab is shown: nothing moves in this one.
    pub(crate) fn stop_pictures(&mut self) {
        self.previews.pictured.playing.clear();
    }
}
