//! Pictures in the repository: files of their own, and those of a document. One that a document has from
//! anywhere else is only named: nothing is loaded from the network.

use super::*;
use dv_core::git::Repo;
use futures::SinkExt;
use futures::channel::mpsc;
use gpui::{ObjectFit, RenderImage, StyledImage, SvgRenderer, img};
use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, ImageReader};
use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Cursor;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Larger files than this are only named.
pub const MOST_BYTES: usize = 24 << 20;
/// Of pictures with more bytes than this, decoded, one is made at a time.
const LARGE: u64 = 64 << 20;
/// Pixels of a document's picture that are kept: twice as many as a page is wide, and no more down than a
/// window can draw at once.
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
    /// How many bytes it has.
    len: usize,
    bytes: Bytes,
    /// No more pixels than these are kept.
    most: (u32, u32),
    drawn: Mutex<Drawn>,
}

/// Where a file's bytes are.
enum Bytes {
    Here(Vec<u8>),
    /// Read when it is drawn: those of many large files would take much memory.
    In { repo: Repo, rev: Option<String>, path: String },
}

#[derive(Clone)]
enum Drawn {
    Not,
    Coming,
    There(Pixels),
    /// It can't be.
    Never,
}

#[derive(Clone)]
struct Pixels {
    data: Arc<RenderImage>,
    /// Some of it can be seen through.
    clear: bool,
    /// It is one of many moments ([`Picture::play`]).
    moves: bool,
}

/// Whether the file at `path` is a picture that can be drawn: one that isn't text, or an SVG.
pub fn is_picture(path: &str) -> bool {
    is_svg(path) || extension(path).is_some_and(|e| ["png", "apng", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "tif", "tiff"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Whether it is a picture that is text too.
pub fn is_svg(path: &str) -> bool {
    extension(path).is_some_and(|e| e.eq_ignore_ascii_case("svg"))
}

fn extension(path: &str) -> Option<&str> {
    path.rsplit('/').next()?.rsplit_once('.').map(|n| n.1)
}

/// `312 B`, `49 KB`, `1.2 MB`.
pub fn says_size(bytes: usize) -> String {
    match bytes as f64 {
        n if n < 1e3 => format!("{bytes} B"),
        n if n < 999.5e3 => format!("{:.0} KB", n / 1e3),
        n => format!("{:.1} MB", n / 1e6),
    }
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
    /// The picture in `bytes`, a document's file at `path`.
    fn read(path: &str, bytes: Vec<u8>, hash: u64, svg: &SvgRenderer) -> Option<Picture> {
        let size = look(path, &bytes, svg)?;
        Some(Picture { hash, size, file: Arc::new(File { svg: is_svg(path), len: bytes.len(), bytes: Bytes::Here(bytes), most: MOST_PIXELS, drawn: Mutex::new(Drawn::Not) }) })
    }

    /// The picture that the file at `path` is, which has these `bytes`: one of those `known`, if it is the
    /// same. `at`: where in the repository they are, to be read again from there; else they are kept.
    pub fn of_file(path: &str, bytes: &[u8], at: Option<(&Repo, Option<&str>)>, most: (u32, u32), known: &[Picture], svg: &SvgRenderer) -> Option<Picture> {
        let mut hasher = DefaultHasher::new();
        // A file on disk can become another picture.
        (most, at.filter(|(_, rev)| rev.is_none()).map(|_| path), bytes).hash(&mut hasher);
        let hash = hasher.finish();
        if let Some(it) = known.iter().find(|p| p.hash == hash) {
            return Some(it.clone());
        }
        let size = Some(bytes).filter(|b| b.len() <= MOST_BYTES).and_then(|b| look(path, b, svg))?;
        let kept = match at {
            Some((repo, rev)) => Bytes::In { repo: repo.clone(), rev: rev.map(str::to_owned), path: path.to_owned() },
            None => Bytes::Here(bytes.to_vec()),
        };
        Some(Picture { hash, size, file: Arc::new(File { svg: is_svg(path), len: bytes.len(), bytes: kept, most, drawn: Mutex::new(Drawn::Not) }) })
    }

    /// Whether `other` is this one, not one that looks the same: each has pixels of its own.
    pub fn is(&self, other: &Picture) -> bool {
        Arc::ptr_eq(&self.file, &other.file)
    }

    /// How large it is, in its own pixels.
    pub fn size(&self) -> (f32, f32) {
        self.size
    }

    /// `1200 × 540 · 51 KB`.
    pub fn says(&self) -> String {
        format!("{} · {}", self.says_pixels(), says_size(self.file.len))
    }

    /// `1200 × 540`.
    pub fn says_pixels(&self) -> String {
        format!("{} × {}", self.size.0.round(), self.size.1.round())
    }

    fn bytes_of(&self) -> Option<std::borrow::Cow<'_, [u8]>> {
        match &self.file.bytes {
            Bytes::Here(bytes) => Some(bytes.into()),
            Bytes::In { repo, rev, path } => repo.read_file_up_to(MOST_BYTES as u64, rev.as_deref(), path).ok()?.map(Into::into),
        }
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
        let pixels = self.bytes_of().and_then(|bytes| if file.svg { draw_svg(&bytes, svg) } else { draw(&bytes, file.most) });
        *self.drawn() = pixels.map_or(Drawn::Never, Drawn::There);
    }

    /// Its moments, over and over, each with how long it is shown. They are made on a thread, one ahead,
    /// for as long as they are taken: all of them at once would take much memory.
    pub fn play(&self) -> mpsc::Receiver<(Arc<RenderImage>, Duration)> {
        let (mut out, moments) = mpsc::channel(0);
        let picture = self.clone();
        let make = move || {
            let Some(bytes) = picture.bytes_of().map(|b| Arc::from(b.into_owned())) else { return };
            loop {
                let mut any = false;
                for moment in moments_in(&bytes, picture.file.most) {
                    any = true;
                    if futures::executor::block_on(out.send(moment)).is_err() {
                        return;
                    }
                }
                if !any {
                    return;
                }
            }
        };
        // Without a thread it stays as it is.
        drop(std::thread::Builder::new().name("picture".into()).spawn(make));
        moments
    }

    /// Shows another moment of it: gives the one that was.
    pub fn show(&self, moment: Arc<RenderImage>) -> Option<Arc<RenderImage>> {
        match &mut *self.drawn() {
            Drawn::There(pixels) => Some(std::mem::replace(&mut pixels.data, moment)),
            _ => None,
        }
    }

    pub fn moves(&self) -> bool {
        matches!(&*self.drawn(), Drawn::There(pixels) if pixels.moves)
    }

    /// Whether what is behind it is seen.
    pub fn is_clear(&self) -> bool {
        matches!(&*self.drawn(), Drawn::There(pixels) if pixels.clear)
    }

    /// How many there are of it: one for each that plays it, too.
    #[cfg(test)]
    pub fn held(&self) -> usize {
        Arc::strong_count(&self.file)
    }

    /// Whether it can't be drawn.
    pub fn is_broken(&self) -> bool {
        matches!(&*self.drawn(), Drawn::Never)
    }

    /// Lets go of its pixels, until it is asked for again.
    pub fn forget(&self) -> Option<Arc<RenderImage>> {
        let mut drawn = self.drawn();
        let Drawn::There(Pixels { data, .. }) = &*drawn else { return None };
        let data = data.clone();
        *drawn = Drawn::Not;
        Some(data)
    }

    pub fn data(&self) -> Option<Arc<RenderImage>> {
        if let Drawn::There(pixels) = &*self.drawn() { Some(pixels.data.clone()) } else { None }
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

/// How large the picture in `bytes` is.
fn look(path: &str, bytes: &[u8], svg: &SvgRenderer) -> Option<(f32, f32)> {
    let is_svg = is_svg(path);
    let size = match is_svg {
        true => svg_size(bytes).or_else(|| Some(parsed(bytes, svg)?.size()))?,
        false => {
            let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?;
            let ((w, h), turned) = (decoder.dimensions(), turned(&mut decoder));
            use image::metadata::Orientation::{Rotate90, Rotate90FlipH, Rotate270, Rotate270FlipH};
            let (w, h) = if matches!(turned, Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH) { (h, w) } else { (w, h) };
            (w as f32, h as f32)
        }
    };
    let fits = size.0 > 0. && size.1 > 0. && (!is_svg || size.1 <= MOST_PIXELS.1 as f32);
    fits.then_some(size)
}

/// How a photo is to be turned to be upright: cameras only write that down.
fn turned(decoder: &mut impl ImageDecoder) -> image::metadata::Orientation {
    decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms)
}

/// None for a compressed one: there is no telling how much is in it.
fn parsed(bytes: &[u8], svg: &SvgRenderer) -> Option<gpui::ParsedSvg> {
    if bytes.starts_with(&[0x1f, 0x8b]) { None } else { svg.parse_svg(bytes).ok() }
}

fn draw_svg(bytes: &[u8], svg: &SvgRenderer) -> Option<Pixels> {
    let data = svg.render_parsed(&parsed(bytes, svg)?, 1.).ok()?;
    let clear = data.as_bytes(0).is_some_and(is_clear);
    Some(Pixels { data, clear, moves: false })
}

fn is_clear(pixels: &[u8]) -> bool {
    pixels.as_chunks::<4>().0.iter().any(|p| p[3] < 255)
}

/// What makes the pixels of the picture in `bytes`, unless they would take too much memory: a small file
/// can have very many.
fn decoder(bytes: &[u8]) -> Option<impl ImageDecoder> {
    within_limits(ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?)
}

fn within_limits<D: ImageDecoder>(mut decoder: D) -> Option<D> {
    let mut limits = image::Limits::default();
    limits.reserve(decoder.total_bytes()).ok()?;
    decoder.set_limits(limits).ok()?;
    Some(decoder)
}

/// Of one that moves, the first moment.
fn draw(bytes: &[u8], most: (u32, u32)) -> Option<Pixels> {
    static ONE: Mutex<()> = Mutex::new(());
    let mut decoder = decoder(bytes)?;
    let _alone = (decoder.total_bytes() > LARGE).then(|| ONE.lock().unwrap_or_else(|e| e.into_inner()));
    let turned = turned(&mut decoder);
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(turned);
    let moves = moments_in(&bytes.into(), (1, 1)).nth(1).is_some();
    let data = data_of(image, most);
    let clear = data.as_bytes(0).is_some_and(is_clear);
    Some(Pixels { data, clear, moves })
}

fn data_of(mut image: DynamicImage, most: (u32, u32)) -> Arc<RenderImage> {
    if image.width() > most.0 || image.height() > most.1 {
        // `resize` takes many times the memory of the picture itself.
        image = image.thumbnail(most.0, most.1);
    }
    let mut image = image.into_rgba8();
    // The order GPUI takes.
    image.pixels_mut().for_each(|p| p.0.swap(0, 2));
    Arc::new(RenderImage::new(vec![image::Frame::new(image)]))
}

/// The frames in `bytes`, if they are of a kind that can have more than one.
fn frames<'a>(bytes: &Arc<[u8]>) -> Option<image::Frames<'a>> {
    let format = image::guess_format(bytes).ok()?;
    let bytes = Cursor::new(bytes.clone());
    Some(match format {
        ImageFormat::Gif => within_limits(image::codecs::gif::GifDecoder::new(bytes).ok()?)?.into_frames(),
        ImageFormat::WebP => {
            let webp = within_limits(image::codecs::webp::WebPDecoder::new(bytes).ok()?)?;
            if !webp.has_animation() {
                return None;
            }
            webp.into_frames()
        }
        ImageFormat::Png => {
            let png = within_limits(image::codecs::png::PngDecoder::new(bytes).ok()?)?;
            if !png.is_apng().ok()? {
                return None;
            }
            png.apng().ok()?.into_frames()
        }
        _ => return None,
    })
}

/// A shorter time than this is what files say that mean none: it is taken for [`USUAL`], as browsers do.
const SHORTEST: Duration = Duration::from_millis(20);
const USUAL: Duration = Duration::from_millis(100);

/// The moments of the picture in `bytes`, each made when it is taken, and how long it is shown: none of one
/// that doesn't move.
fn moments_in(bytes: &Arc<[u8]>, most: (u32, u32)) -> impl Iterator<Item = (Arc<RenderImage>, Duration)> + use<> {
    frames(bytes).into_iter().flatten().map_while(Result::ok).map(move |frame| {
        let shown = Some(Duration::from(frame.delay())).filter(|d| *d >= SHORTEST).unwrap_or(USUAL);
        (data_of(DynamicImage::ImageRgba8(frame.into_buffer()), most), shown)
    })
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
    /// The file at `path`, which is a picture; none: it can't be read.
    pub fn of_file(path: &str, image: Option<Picture>) -> Block {
        let what = What::Picture { says: String::new(), at: path.to_owned(), w: None, image };
        Block { containers: Vec::new(), what, lines: (0, 0), gap: 0., x: 0., quotes: Vec::new(), markers: Vec::new() }
    }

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
            Drawn::There(Pixels { data, .. }) => Some(img(data).w(px(w)).h(px(h)).object_fit(ObjectFit::Fill).into_any_element()),
            // Its room, until it is drawn.
            Drawn::Not | Drawn::Coming => Some(div().size_full().rounded(px(crate::ui::TAG_RADIUS)).bg(ca(NUMBER_BG)).into_any_element()),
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
        .rounded(px(crate::ui::TAG_RADIUS))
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
    fn a_picture_says_how_large_its_file_is() {
        assert_eq!([0, 312, 999, 1000, 51_400, 999_499, 999_500, 1_240_000].map(says_size), ["0 B", "312 B", "999 B", "1 KB", "51 KB", "999 KB", "1.0 MB", "1.2 MB"]);
    }

    #[test]
    fn pictures_are_told_by_their_names() {
        for (path, picture, svg) in [("a/b.png", true, false), ("a.JPEG", true, false), ("a.min.svg", true, true), ("png", false, false), ("a.png/b", false, false), ("a.ts", false, false)] {
            assert_eq!((is_picture(path), is_svg(path)), (picture, svg), "{path}");
        }
    }

    #[test]
    fn a_photo_is_upright() {
        // A JPEG 4 by 2, whose camera was held upright.
        let mut jpeg = Cursor::new(Vec::new());
        image::RgbImage::from_pixel(4, 2, image::Rgb([200, 0, 0])).write_to(&mut jpeg, ImageFormat::Jpeg).unwrap();
        let exif = [b"\xff\xe1\x00\x22Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01".as_slice(), &[0, 6, 0, 0, 0, 0, 0, 0]].concat();
        let jpeg = [&jpeg.get_ref()[..2], &exif, &jpeg.get_ref()[2..]].concat();
        let size = look("a.jpg", &jpeg, &SvgRenderer::new(Arc::new(()))).unwrap();
        let drawn = draw(&jpeg, MOST_PIXELS).unwrap().data.size(0);
        assert_eq!((size, (drawn.width.0, drawn.height.0)), ((2., 4.), (2, 4)));
    }

    #[test]
    fn one_that_would_take_too_much_memory_is_not_drawn() {
        let bmp = |w: i32, h: i32| {
            let mut bmp = Cursor::new(Vec::new());
            image::RgbImage::new(1, 1).write_to(&mut bmp, ImageFormat::Bmp).unwrap();
            let mut bmp = bmp.into_inner();
            bmp[18..22].copy_from_slice(&w.to_le_bytes());
            bmp[22..26].copy_from_slice(&h.to_le_bytes());
            bmp
        };
        assert!(decoder(&bmp(1000, 1000)).is_some());
        assert!(decoder(&bmp(30_000, 30_000)).is_none());
    }

    #[test]
    fn a_picture_of_a_commit_is_not_read_from_the_working_tree() {
        let dir = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| assert!(std::process::Command::new("git").arg("-C").arg(dir.path()).args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(args).output().unwrap().status.success());
        let png = |w: u32| {
            let mut png = Cursor::new(Vec::new());
            image::RgbImage::new(w, 2).write_to(&mut png, ImageFormat::Png).unwrap();
            png.into_inner()
        };
        let path = dir.path().join("a.png");
        std::fs::write(&path, png(4)).unwrap();
        git(&["init", "-q"]);
        git(&["add", "."]);
        git(&["commit", "-qm", "one"]);
        let (repo, svg) = (Repo::new(dir.path()), SvgRenderer::new(Arc::new(())));
        let read = |rev, known: &[Picture]| Picture::of_file("a.png", &png(4), Some((&repo, rev)), MOST_PIXELS, known, &svg).unwrap();
        let on_disk = read(None, &[]);
        let committed = read(Some("HEAD"), std::slice::from_ref(&on_disk));
        std::fs::write(&path, png(9)).unwrap();
        committed.draw(&svg);
        assert_eq!(committed.data().unwrap().size(0).width.0, 4);
        let copy = Picture::of_file("b.png", &png(4), Some((&repo, None)), MOST_PIXELS, std::slice::from_ref(&on_disk), &svg).unwrap();
        assert!(copy != on_disk, "another file, which can become another picture");
        assert!(read(None, std::slice::from_ref(&on_disk)) == on_disk && read(Some("HEAD"), std::slice::from_ref(&committed)) == committed, "the same again");
    }

    #[test]
    fn an_svg_has_nothing_from_other_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("own.png");
        image::RgbImage::from_pixel(8, 8, image::Rgb([200, 0, 0])).save(&path).unwrap();
        let drawn = |href: &str| {
            let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"8\" height=\"8\"><image href=\"{href}\" width=\"8\" height=\"8\"/></svg>");
            draw_svg(svg.as_bytes(), &SvgRenderer::new(Arc::new(()))).unwrap().data.as_bytes(0).unwrap().iter().any(|&b| b != 0)
        };
        assert!(!drawn(path.to_str().unwrap()) && !drawn(&format!("file://{}", path.display())));
        // One that is in the SVG itself is a part of it.
        assert!(drawn("data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGM4wcAAAAJcAMlDyBJGAAAAAElFTkSuQmCC"));
    }

    #[test]
    fn an_svg_in_other_units_is_not_drawn_to_be_measured() {
        let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"72pt\" height=\"36pt\"><rect width=\"9\" height=\"9\"/></svg>";
        let picture = Picture::of_file("a.svg", svg, None, MOST_PIXELS, &[], &SvgRenderer::new(Arc::new(()))).unwrap();
        assert_eq!((picture.size(), picture.data().is_none()), ((96., 48.), true));
    }

    #[test]
    fn one_that_moves_has_its_moments() {
        let one = |shade: u8, ms: u32| image::Frame::from_parts(image::RgbaImage::from_pixel(3, 2, image::Rgba([shade, 0, 0, 255])), 0, 0, image::Delay::from_numer_denom_ms(ms, 1));
        let gif = |frames: Vec<image::Frame>| {
            let mut out = Vec::new();
            image::codecs::gif::GifEncoder::new(&mut out).encode_frames(frames).unwrap();
            out
        };
        let moving = gif(vec![one(10, 50), one(200, 0)]);
        assert!(draw(&moving, MOST_PIXELS).unwrap().moves);
        assert!(!draw(&gif(vec![one(10, 50)]), MOST_PIXELS).unwrap().moves);
        let moments: Vec<_> = moments_in(&moving.into(), MOST_PIXELS).map(|m| m.1).collect();
        assert_eq!(moments, [Duration::from_millis(50), USUAL], "one that says no time is shown as long as usual");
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
