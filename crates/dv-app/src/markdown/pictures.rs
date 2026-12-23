//! The pictures of a document that are in its repository. One from anywhere else is only named: nothing
//! is loaded from the network.

use super::*;
use gpui::{Image, ImageFormat, ObjectFit, RenderImage, StyledImage, SvgRenderer, img};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

/// Larger files than this are only named.
const MOST_BYTES: usize = 24 << 20;
/// Pixels of a picture that are kept: twice as many as a page is wide, and no more down than a window
/// can draw at once.
const MOST_PIXELS: (u32, u32) = (1800, 8192);
/// So many are read at a time.
const AT_ONCE: usize = 6;

/// A picture, read.
#[derive(Clone)]
pub struct Picture {
    /// Of its file.
    hash: u64,
    /// How large it is drawn, if there is room.
    size: (f32, f32),
    data: Arc<RenderImage>,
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
        if path.rsplit_once('.').is_some_and(|(_, e)| e.eq_ignore_ascii_case("svg")) {
            let data = Image::from_bytes(ImageFormat::Svg, bytes).to_image_data(svg.clone()).ok()?;
            let size = data.size(0);
            // Twice as large as it says it is, to be sharp.
            let (w, h) = (size.width.0 as u32, size.height.0 as u32);
            return (w > 0 && h > 0 && h <= 2 * MOST_PIXELS.1).then_some(Picture { hash, size: (w as f32 / 2., h as f32 / 2.), data });
        }
        // Of one that moves, the first moment.
        let mut image = image::load_from_memory(&bytes).ok()?;
        let size = (image.width() as f32, image.height() as f32);
        if image.width() > MOST_PIXELS.0 || image.height() > MOST_PIXELS.1 {
            image = image.resize(MOST_PIXELS.0, MOST_PIXELS.1, image::imageops::FilterType::Triangle);
        }
        let mut image = image.to_rgba8();
        // The order GPUI takes.
        image.pixels_mut().for_each(|p| p.0.swap(0, 2));
        Some(Picture { hash, size, data: Arc::new(RenderImage::new(vec![image::Frame::new(image)])) })
    }

    pub fn data(&self) -> &Arc<RenderImage> {
        &self.data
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

/// What is read `of` each of `all`, [`AT_ONCE`] at a time.
pub fn each<T: Sync, U: Send>(all: &[T], of: impl Fn(&T) -> Option<U> + Sync) -> Vec<Option<U>> {
    let n = AT_ONCE.min(all.len()).max(1);
    let part = |k: usize| all.iter().skip(k).step_by(n).map(&of).collect::<Vec<_>>();
    let parts: Vec<Vec<Option<U>>> = std::thread::scope(|s| {
        let part = &part;
        let all: Vec<_> = (0..n).map(|k| s.spawn(move || part(k))).collect();
        // A file that no reader is ready for takes those read with it along, not the others.
        all.into_iter().map(|t| t.join().unwrap_or_default()).collect()
    });
    let mut parts: Vec<_> = parts.into_iter().map(Vec::into_iter).collect();
    (0..all.len()).map(|i| parts[i % n].next()?).collect()
}

/// Reads the pictures of documents by their addresses in them: `read` finds the files, by path, of those
/// that they may be of ([`files_at`]) in the document of that number, which is at one of `paths`.
/// Those that are `known` aren't read anew.
pub fn load(documents: &mut [Vec<Block>], paths: &[&str], known: &[Picture], svg: &SvgRenderer, read: impl Fn(usize, &[String]) -> HashMap<String, Vec<u8>> + Sync) {
    fn pictures(blocks: &mut [Block]) -> impl Iterator<Item = (&String, &mut Option<Picture>)> {
        blocks.iter_mut().filter_map(|b| match &mut b.what {
            What::Picture { at, image, .. } if !is_page(at) && !at.starts_with("data:") => Some((&*at, image)),
            _ => None,
        })
    }
    let mut asked: Vec<(usize, String)> = documents.iter_mut().enumerate().flat_map(|(d, blocks)| pictures(blocks).map(move |(at, _)| (d, at.clone()))).collect();
    asked.sort();
    asked.dedup();
    if asked.is_empty() {
        return;
    }
    let likely: Vec<Vec<String>> = asked.iter().map(|(d, at)| files_at(paths[*d], at)).collect();
    let found = each(&(0..documents.len()).collect::<Vec<_>>(), |d| {
        let mut of: Vec<String> = asked.iter().zip(&likely).filter(|(a, _)| a.0 == *d).flat_map(|(_, l)| l.clone()).collect();
        of.sort();
        of.dedup();
        Some(if of.is_empty() { HashMap::new() } else { read(*d, &of) })
    });
    let files: Vec<Option<(u64, String, Vec<u8>)>> = asked.iter().zip(likely).map(|((d, _), likely)| {
        let found = found[*d].as_ref()?;
        let (path, bytes) = likely.into_iter().find_map(|p| found.get(&p).map(|b| (p, b))).filter(|(_, bytes)| bytes.len() <= MOST_BYTES)?;
        let mut hasher = DefaultHasher::new();
        bytes.hash(&mut hasher);
        Some((hasher.finish(), path, bytes.clone()))
    }).collect();
    // The same one, in both versions or in many places, is one.
    let hashes: Vec<Option<u64>> = files.iter().map(|f| f.as_ref().map(|f| f.0)).collect();
    let mut new: HashMap<u64, (String, Vec<u8>)> = files.into_iter().flatten().map(|(hash, path, bytes)| (hash, (path, bytes))).collect();
    let mut all: HashMap<u64, Picture> = known.iter().filter(|p| new.remove(&p.hash).is_some()).map(|p| (p.hash, p.clone())).collect();
    let new: Vec<_> = new.into_iter().map(|(hash, file)| (hash, std::sync::Mutex::new(Some(file)))).collect();
    let read = each(&new, |(hash, file)| {
        let (path, bytes) = file.lock().ok()?.take()?;
        Picture::read(&path, bytes, *hash, svg)
    });
    all.extend(read.into_iter().flatten().map(|p| (p.hash, p)));
    for (d, blocks) in documents.iter_mut().enumerate() {
        for (at, image) in pictures(blocks) {
            let i = asked.binary_search_by(|a| (a.0, &a.1).cmp(&(d, at)));
            *image = i.ok().and_then(|i| all.get(&hashes[i]?).cloned());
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
        return div().relative().w(px(w)).h(px(h)).child(img(image.data.clone()).w(px(w)).h(px(h)).object_fit(ObjectFit::Fill)).when(lit, |d| d.child(over()));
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
            assert_eq!(each(&(0..n).collect::<Vec<usize>>(), |i| Some(i * 2)), (0..n).map(|i| Some(i * 2)).collect::<Vec<_>>());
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
