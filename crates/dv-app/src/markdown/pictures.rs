//! The pictures of a document that are in its repository. One from anywhere else is only named: nothing
//! is loaded from the network.

use super::*;
use gpui::{Image, ImageFormat, ObjectFit, RenderImage, StyledImage, SvgRenderer, img};
use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Cursor;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// Larger files than this are only named.
const MOST_BYTES: usize = 24 << 20;
/// Pixels of a picture that are kept: twice as many as a page is wide, and no more down than a window
/// can draw at once.
const MOST_PIXELS: (u32, u32) = (1800, 8192);
/// So many are drawn at a time.
pub const AT_ONCE: usize = 6;

/// A picture: how large it is, and itself once it was asked for ([`Picture::draw`]).
#[derive(Clone)]
pub struct Picture {
    /// Of its file.
    hash: u64,
    /// How large it is drawn, if there is room.
    size: (f32, f32),
    file: Arc<File>,
}

/// The same for all places that a picture is in.
struct File {
    svg: bool,
    bytes: Vec<u8>,
    drawn: Mutex<Drawn>,
}

#[derive(Clone)]
enum Drawn {
    Not,
    Coming,
    There(Arc<RenderImage>),
    /// It can't be.
    Never,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({:x}, {:?})", self.hash, self.size)
    }
}

impl PartialEq for Picture {
    fn eq(&self, other: &Self) -> bool {
        self.hash == other.hash
    }
}

impl Picture {
    /// The picture in `bytes`, the file at `path`.
    fn read(path: &str, bytes: Vec<u8>, hash: u64, svg: &SvgRenderer) -> Option<Picture> {
        let is_svg = path.rsplit_once('.').is_some_and(|(_, e)| e.eq_ignore_ascii_case("svg"));
        let mut drawn = Drawn::Not;
        let size = match is_svg {
            true => svg_size(&bytes).or_else(|| {
                let data = draw_svg(&bytes, svg)?;
                let size = data.size(0);
                drawn = Drawn::There(data);
                Some((size.width.0 as f32 / SVG_TIMES, size.height.0 as f32 / SVG_TIMES))
            })?,
            false => {
                let (w, h) = image::ImageReader::new(Cursor::new(&bytes)).with_guessed_format().ok()?.into_dimensions().ok()?;
                (w as f32, h as f32)
            }
        };
        let fits = size.0 > 0. && size.1 > 0. && (!is_svg || size.1 <= MOST_PIXELS.1 as f32);
        fits.then(|| Picture { hash, size, file: Arc::new(File { svg: is_svg, bytes, drawn: Mutex::new(drawn) }) })
    }

    fn drawn(&self) -> std::sync::MutexGuard<'_, Drawn> {
        self.file.drawn.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether it is to be drawn now ([`Picture::draw`]): it wasn't asked for yet.
    pub fn ask(&self) -> bool {
        let mut drawn = self.drawn();
        let first = matches!(*drawn, Drawn::Not);
        if first {
            *drawn = Drawn::Coming;
        }
        first
    }

    /// Makes its pixels: that takes a while.
    pub fn draw(&self, svg: &SvgRenderer) {
        let file = &self.file;
        let data = if file.svg { draw_svg(&file.bytes, svg) } else { draw(&file.bytes) };
        *self.drawn() = data.map_or(Drawn::Never, Drawn::There);
    }

    /// Lets go of its pixels, until it is asked for again.
    pub fn forget(&self) -> Option<Arc<RenderImage>> {
        let mut drawn = self.drawn();
        let Drawn::There(data) = &*drawn else { return None };
        let data = data.clone();
        *drawn = Drawn::Not;
        Some(data)
    }

    pub fn data(&self) -> Option<Arc<RenderImage>> {
        if let Drawn::There(data) = &*self.drawn() { Some(data.clone()) } else { None }
    }

    /// The memory its pixels take, once they are there.
    pub fn bytes(&self) -> usize {
        self.data().map(|d| d.size(0)).map_or(0, |s| s.width.0 as usize * s.height.0 as usize * 4)
    }

    pub(super) fn hash(&self) -> u64 {
        self.hash
    }

    /// How large it is in `w`, if it is to be `to` wide.
    pub(super) fn fit(&self, to: Option<f32>, w: f32) -> (f32, f32) {
        let across = to.unwrap_or(self.size.0).min(w).max(1.);
        (across, (across * self.size.1 / self.size.0.max(1.)).round().max(1.))
    }
}

/// An SVG is drawn so many times as large as it says it is, to be sharp.
const SVG_TIMES: f32 = 2.;

fn draw_svg(bytes: &[u8], svg: &SvgRenderer) -> Option<Arc<RenderImage>> {
    Image::from_bytes(ImageFormat::Svg, bytes.to_vec()).to_image_data(svg.clone()).ok()
}

/// Of one that moves, the first moment.
fn draw(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let mut image = image::load_from_memory(bytes).ok()?;
    if image.width() > MOST_PIXELS.0 || image.height() > MOST_PIXELS.1 {
        image = image.resize(MOST_PIXELS.0, MOST_PIXELS.1, image::imageops::FilterType::Triangle);
    }
    let mut image = image.to_rgba8();
    // The order GPUI takes.
    image.pixels_mut().for_each(|p| p.0.swap(0, 2));
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(image)])))
}

/// How large an SVG says it is, if that is in points.
fn svg_size(bytes: &[u8]) -> Option<(f32, f32)> {
    let text = std::str::from_utf8(bytes).ok()?;
    let root = html::attributes_of(&text[text.find("<svg")?..])?;
    let of = |name: &str| root.iter().find(|a| a.0 == name).map(|a| a.1.trim());
    let number = |t: &str| t.trim_end_matches("px").parse::<f32>().ok().filter(|n| *n > 0.);
    match (of("width"), of("height")) {
        (Some(w), Some(h)) => number(w).zip(number(h)),
        (None, None) => {
            let mut sides = of("viewbox")?.split([' ', ',']).filter(|p| !p.is_empty()).skip(2).map(number);
            sides.next()?.zip(sides.next()?)
        }
        _ => None,
    }
}

/// What a paragraph's pictures are, each with its line, if it is nothing else; badges, which come from
/// elsewhere in a row, are its text.
pub(super) fn only(nodes: &[Node], mode: &Mode) -> Option<Vec<(What, u32)>> {
    fn add(nodes: &[Node], mode: &Mode, out: &mut Vec<(What, u32)>) -> bool {
        nodes.iter().all(|node| {
            let line = node.position().map_or(0, |p| p.start.line as u32);
            let mut put = |says: &str, at: &str, w: Option<f32>| {
                out.push((What::Picture { says: says.to_owned(), at: at.to_owned(), w, image: None }, line));
                true
            };
            match node {
                Node::Image(i) => put(&i.alt, &i.url, None),
                Node::ImageReference(i) => mode.links.get(&i.identifier).is_some_and(|url| put(&i.alt, url, None)),
                Node::Text(t) => t.value.trim().is_empty(),
                Node::Break(_) => true,
                Node::Link(l) => add(&l.children, mode, out),
                Node::LinkReference(l) => add(&l.children, mode, out),
                Node::Html(tag) => match html::tag(&tag.value) {
                    Some(html::Tag::Open(name, attributes)) if name == "img" => {
                        let (says, at, w) = html::image(&attributes);
                        put(&says, &at, w)
                    }
                    Some(html::Tag::Open(name, _) | html::Tag::Close(name)) => ["a", "br", "picture", "source"].contains(&name.as_str()),
                    Some(html::Tag::Comment) => true,
                    None => false,
                },
                _ => false,
            }
        })
    }
    let mut out = Vec::new();
    let only = add(nodes, mode, &mut out);
    let near = |w: &(What, u32)| matches!(&w.0, What::Picture { at, .. } if !is_page(at));
    (only && (out.len() == 1 || out.iter().any(near))).then_some(out)
}

/// What is read `of` each of `all`, so many at a time. One that no reader is ready for is none.
pub fn each<T: Sync, U: Send>(all: &[T], at_once: usize, of: impl Fn(&T) -> Option<U> + Sync) -> Vec<Option<U>> {
    let next = AtomicUsize::new(0);
    let some = || {
        let mut read = Vec::new();
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            let Some(one) = all.get(i) else { return read };
            read.push((i, catch_unwind(AssertUnwindSafe(|| of(one))).ok().flatten()));
        }
    };
    let mut read: Vec<(usize, Option<U>)> = std::thread::scope(|s| {
        let others: Vec<_> = (1..at_once.min(all.len())).map(|_| s.spawn(some)).collect();
        some().into_iter().chain(others.into_iter().flat_map(|t| t.join().unwrap_or_default())).collect()
    });
    read.sort_unstable_by_key(|r| r.0);
    read.into_iter().map(|r| r.1).collect()
}

/// A document in one version: on which side it is, and where.
pub struct Document<'a> {
    pub blocks: Vec<Block>,
    pub side: usize,
    pub path: &'a str,
}

/// Finds the pictures of documents by their addresses in them: `read` finds the files of a side, by path,
/// of those that they may be ([`files_at`]). Those that are `known` stay as they are.
pub fn load(documents: &mut [Document], known: &[Picture], svg: &SvgRenderer, read: impl Fn(usize, &[String]) -> HashMap<String, Vec<u8>> + Sync) {
    fn pictures(blocks: &mut [Block]) -> impl Iterator<Item = (&String, &mut Option<Picture>)> {
        blocks.iter_mut().filter_map(|b| match &mut b.what {
            What::Picture { at, image, .. } if !is_page(at) && !at.starts_with("data:") => Some((&*at, image)),
            _ => None,
        })
    }
    let mut asked = [BTreeSet::new(), BTreeSet::new()];
    for d in &mut *documents {
        let (side, path) = (d.side, d.path);
        asked[side].extend(pictures(&mut d.blocks).flat_map(|(at, _)| files_at(path, at)));
    }
    if asked.iter().all(BTreeSet::is_empty) {
        return;
    }
    let found = each(&[0, 1], 2, |&side| {
        let of: Vec<String> = asked[side].iter().cloned().collect();
        Some(if of.is_empty() { HashMap::new() } else { read(side, &of) })
    });
    // The same one, in both versions or in many places, is one.
    let mut places: Vec<((usize, String), u64)> = Vec::new();
    let mut new: HashMap<u64, (String, Vec<u8>)> = HashMap::new();
    for (side, found) in found.into_iter().enumerate() {
        for (path, bytes) in found.unwrap_or_default().into_iter().filter(|(_, b)| b.len() <= MOST_BYTES) {
            let mut hasher = DefaultHasher::new();
            bytes.hash(&mut hasher);
            let hash = hasher.finish();
            places.push(((side, path.clone()), hash));
            new.entry(hash).or_insert((path, bytes));
        }
    }
    let mut all: HashMap<u64, Picture> = known.iter().filter(|p| new.remove(&p.hash).is_some()).map(|p| (p.hash, p.clone())).collect();
    let new: Vec<_> = new.into_iter().map(|(hash, file)| (hash, Mutex::new(Some(file)))).collect();
    let read = each(&new, AT_ONCE, |(hash, file)| {
        let (path, bytes) = file.lock().ok()?.take()?;
        Picture::read(&path, bytes, *hash, svg)
    });
    all.extend(read.into_iter().flatten().map(|p| (p.hash, p)));
    let places: HashMap<(usize, String), u64> = places.into_iter().collect();
    for d in documents {
        for (at, image) in pictures(&mut d.blocks) {
            let hash = files_at(d.path, at).into_iter().find_map(|p| places.get(&(d.side, p)));
            *image = hash.and_then(|h| all.get(h).cloned());
        }
    }
}

/// The files that `to`, an address in the document at `path`, may be of; the likeliest first. One from
/// the root (`/guide/`) can be from that of a site in a folder over the document.
pub fn files_at(path: &str, to: &str) -> Vec<String> {
    let to = to.split(['#', '?']).next().unwrap_or_default();
    let to = decoded(to);
    let dir = path.rsplit_once('/').map_or("", |d| d.0);
    let joined = |dir: &str, to: &str| {
        let mut parts: Vec<&str> = Vec::new();
        for part in dir.split('/').chain(to.split('/')) {
            match part {
                "" | "." => {}
                ".." => drop(parts.pop()?),
                part => parts.push(part),
            }
        }
        (!parts.is_empty()).then(|| parts.join("/"))
    };
    let Some(from_root) = to.strip_prefix('/') else { return joined(dir, &to).into_iter().collect() };
    let over = std::iter::successors(Some(dir), |d| (!d.is_empty()).then(|| d.rsplit_once('/').map_or("", |d| d.0)));
    let mut over: Vec<&str> = over.collect();
    over.reverse();
    over.dedup();
    // Sites keep what they serve as it is in `public`.
    over.into_iter().flat_map(|d| [joined(d, from_root), joined(&format!("{d}/public"), from_root)]).flatten().collect()
}

/// `%20` and the like, as what they stand for.
fn decoded(url: &str) -> String {
    let mut out = Vec::with_capacity(url.len());
    let mut rest = url.as_bytes();
    while let Some((&b, more)) = rest.split_first() {
        let code = more.get(..2).filter(|_| b == b'%').and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        out.push(code.unwrap_or(b));
        rest = if code.is_some() { &more[2..] } else { more };
    }
    String::from_utf8(out).unwrap_or_else(|_| url.to_owned())
}

impl Block {
    /// Whether it is a picture that is to be in the repository.
    pub fn is_near(&self) -> bool {
        matches!(&self.what, What::Picture { at, .. } if !is_page(at))
    }

    pub fn picture(&self) -> Option<&Picture> {
        match &self.what {
            What::Picture { image, .. } => image.as_ref(),
            _ => None,
        }
    }
}

/// `lit`: it is selected.
pub(super) fn view(id: usize, says: &str, at: &str, to: Option<f32>, image: Option<&Picture>, w: f32, lit: bool) -> gpui::Div {
    let over = || div().absolute().inset_0().bg(ca(SELECT_BG)).opacity(0.5);
    if let Some(image) = image {
        let (w, h) = image.fit(to, w);
        let drawn = image.drawn().clone();
        let body = match drawn {
            Drawn::There(data) => Some(img(data).w(px(w)).h(px(h)).object_fit(ObjectFit::Fill).into_any_element()),
            // Its room, until it is drawn.
            Drawn::Not | Drawn::Coming => Some(div().size_full().rounded(px(6.)).bg(ca(NUMBER_BG)).into_any_element()),
            Drawn::Never => None,
        };
        if let Some(body) = body {
            return div().relative().w(px(w)).h(px(h)).child(body).when(lit, |d| d.child(over()));
        }
    }
    let page = is_page(at).then(|| SharedString::from(at.to_owned()));
    let named = div()
        .id(("picture", id))
        .max_w(px(w))
        .h(px(ux(document::PICTURE_H)))
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(14.))
        .rounded(px(6.))
        .border_1()
        .border_color(ca(HAIRLINE))
        .bg(ca(NUMBER_BG))
        .text_size(tx(TEXT))
        .overflow_hidden()
        .child(crate::review::app_icon("files/image").size(px(18.)).flex_none().text_color(c(FG_DIM)))
        .child(
            div()
                .min_w_0()
                .flex()
                .flex_col()
                .whitespace_nowrap()
                .children((!says.is_empty()).then(|| div().text_ellipsis().overflow_hidden().text_color(c(FG)).child(says.to_owned())))
                .child(div().text_ellipsis().overflow_hidden().text_size(tx(SMALL)).text_color(c(FG_DIM)).child(at.to_owned())),
        )
        .when_some(page, |d, page| {
            d.cursor_pointer().on_click(move |_, _, cx| {
                cx.stop_propagation();
                cx.open_url(&page)
            })
        });
    div().flex().child(named.relative().when(lit, |d| d.child(over())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_is_told_of_its_own() {
        for n in 0..20 {
            assert_eq!(each(&(0..n).collect::<Vec<usize>>(), 6, |i| Some(i * 2)), (0..n).map(|i| Some(i * 2)).collect::<Vec<_>>());
        }
        assert_eq!(each(&[1, 0, 2], 2, |i| Some(4 / i)), [Some(4), None, Some(2)], "one that fails takes no other along");
    }

    #[test]
    fn an_svg_says_how_large_it_is() {
        let size = |root: &str| svg_size(format!("<?xml version=\"1.0\"?>\n<{root}><path d=\"M0 0\"/></svg>").as_bytes());
        assert_eq!(size(r#"svg xmlns="http://www.w3.org/2000/svg" width="40" height="20px" viewBox="0 0 80 40""#), Some((40., 20.)));
        assert_eq!(size(r#"svg viewBox="0 0 80 40.5""#), Some((80., 40.5)));
        assert_eq!(size(r#"svg viewBox="0,0,80,40""#), Some((80., 40.)));
        for untold in ["svg", r#"svg width="100%" height="100%" viewBox="0 0 8 4""#, r#"svg width="40" viewBox="0 0 80 40""#, r#"svg width="4em" height="4em""#] {
            assert_eq!(size(untold), None, "{untold}");
        }
    }

    #[test]
    fn addresses_are_of_files() {
        assert_eq!(files_at("docs/a.md", "img/x%20y.png?raw=true"), ["docs/img/x y.png"]);
        assert_eq!(files_at("docs/guide/a.md", "../b.md#title"), ["docs/b.md"]);
        assert_eq!(files_at("a.md", "./b.md"), ["b.md"]);
        assert_eq!(files_at("a.md", "../b.md"), Vec::<String>::new(), "nothing outside the repository");
        assert_eq!(files_at("docs/guide/a.md", "/logo.svg"), ["logo.svg", "public/logo.svg", "docs/logo.svg", "docs/public/logo.svg", "docs/guide/logo.svg", "docs/guide/public/logo.svg"]);
        assert_eq!(files_at("a.md", "#title"), Vec::<String>::new());
    }
}
