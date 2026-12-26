//! What lies behind the glass: a pattern of the app's or an image of the user's, filling the
//! window, and two copies of it, which are what shows through a pane of glass: one as clear
//! glass lets it through, one blurred (GPUI can't blur what it has drawn). All are made off the
//! main thread, and kept on disk for the next start: some patterns take seconds of computing.
//! The light and the dark look have a background each; the user's images are toned for the look
//! they are in, so that text on the glass stays readable.

use crate::patterns::{self, ASPECT, Painter, Pattern, Tone};
use gpui::{App, Bounds, Global, Pixels, RenderImage, Window, WindowBackgroundAppearance, point, size};
use dv_cli::picture;
use image::{DynamicImage, RgbaImage};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What is behind the glass, as `settings.json` has it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Background {
    /// The window is see-through.
    Desktop,
    Pattern(Pattern),
    /// The name of a file in [`images_dir`].
    Image(String),
}

impl Background {
    pub const fn default_for(light: bool) -> Background {
        Background::Pattern(if light { Pattern::Mist } else { Pattern::Stars })
    }

    /// The patterns made for a look.
    pub fn patterns(light: bool) -> &'static [Pattern] {
        if light { &Pattern::LIGHT } else { &Pattern::DARK }
    }

    /// Itself, unless it is a pattern made for the other look.
    pub fn fitting(self, light: bool) -> Background {
        match self {
            Background::Pattern(p) if !Background::patterns(light).contains(&p) => Background::default_for(light),
            b => b,
        }
    }
}

/// Pixels across a background; tests draw small ones.
const WIDTH: usize = if cfg!(test) { 96 } else { 2560 };
/// Pixels across its blurred copy, and how far that is blurred.
const FROST_WIDTH: usize = if cfg!(test) { 48 } else { FROST_FULL };
const FROST_FULL: usize = 640;
const FROST_BLUR: usize = 4;
/// The same for the copy that shows through clear glass.
const CLEAR_WIDTH: usize = if cfg!(test) { 48 } else { 1280 };
const CLEAR_BLUR: usize = 1;
const THUMB_WIDTH: usize = if cfg!(test) { 16 } else { 224 };
/// The most pixels kept of an image, either way.
const LARGEST: u32 = if cfg!(test) { 800 } else { WIDTH as u32 };
/// An image no larger than this is a tile, repeated.
const TILE: u32 = 640;

type Key = (Background, bool);

/// The background as it is drawn.
#[derive(Clone)]
pub struct Images {
    pub sharp: Arc<RenderImage>,
    /// As it shows through clear glass: a little soft, so that bent in steps it shows none.
    pub clear: Arc<RenderImage>,
    /// As it shows through frosted glass.
    pub frost: Arc<RenderImage>,
}

/// The background shown.
#[derive(Default)]
pub struct Backdrop {
    /// What is shown or on its way, and whether in the light look.
    key: Option<Key>,
    images: Option<Images>,
    /// They are a pattern, not an image of the user's.
    pattern: bool,
    /// The one chosen isn't shown yet.
    drawing: bool,
    thumbs: HashMap<Key, Arc<RenderImage>>,
}

impl Global for Backdrop {}

thread_local! {
    static IS_SHOWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether there are images behind the glass, for what is styled without an `App` (see [`shown`]).
pub fn is_shown() -> bool {
    IS_SHOWN.get()
}

/// The background's images, when there is one (not over the desktop, and not before it is
/// drawn).
pub fn shown(cx: &App) -> Option<&Images> {
    cx.try_global::<Backdrop>()?.images.as_ref()
}

/// Whether a background chosen isn't shown yet.
#[cfg(feature = "dev-tools")]
pub fn drawing(cx: &App) -> bool {
    cx.try_global::<Backdrop>().is_some_and(|b| b.drawing)
}

/// Whether there is something behind the glass, or nothing to wait for.
pub fn is_there(cx: &App) -> bool {
    cx.try_global::<Backdrop>().is_none_or(|b| b.images.is_some() || !b.drawing)
}

/// Where an image lies to fill the window: a pattern from the top left, where it is made to
/// be seen, the user's images around their middle.
pub fn cover(image: &RenderImage, window: &Window, cx: &App) -> Bounds<Pixels> {
    let (view, own) = (window.viewport_size(), image.size(0));
    let (w, h) = (own.width.0.max(1) as f32, own.height.0.max(1) as f32);
    let scale = (f32::from(view.width) / w).max(f32::from(view.height) / h);
    let fit = size(gpui::px(w * scale), gpui::px(h * scale));
    if cx.try_global::<Backdrop>().is_some_and(|b| b.pattern) {
        return Bounds::new(point(gpui::px(0.), gpui::px(0.)), fit);
    }
    Bounds::new(point((view.width - fit.width) / 2., (view.height - fit.height) / 2.), fit)
}

/// How windows are opened: see-through only when the desktop is the background.
pub fn window_background(b: &Background) -> WindowBackgroundAppearance {
    if *b == Background::Desktop { WindowBackgroundAppearance::Blurred } else { WindowBackgroundAppearance::Opaque }
}

/// Shows `background` in the light or the dark look, once it is drawn; what is shown stays
/// until then. With nothing shown, its blurred copy comes first, which is there soon.
pub fn follow(background: &Background, light: bool, cx: &mut App) {
    let key = (background.clone(), light);
    let b = cx.default_global::<Backdrop>();
    if b.key.as_ref() == Some(&key) {
        return;
    }
    b.key = Some(key.clone());
    let appearance = window_background(background);
    cx.defer(move |cx| {
        for w in cx.windows() {
            w.update(cx, |_, window, _| window.set_background_appearance(appearance)).ok();
        }
    });
    if *background == Background::Desktop {
        return show(&key, None, cx);
    }
    cx.global_mut::<Backdrop>().drawing = true;
    let file = kept_dir().join(if light { "light" } else { "dark" });
    cx.spawn(async move |cx| {
        let (wanted, at) = (key.clone(), file.clone());
        let kept = cx.background_executor().spawn(async move { Images::read(&at, stamp(&wanted)) });
        if let Some(images) = kept.await {
            return cx.update(|cx| show(&key, Some(images), cx));
        }
        let wanted = key.0.clone();
        // None if its file is gone: plain ground.
        let source = cx.background_executor().spawn(async move { Source::load(&wanted).map(|s| (s.frost(light), s)) });
        let Some((frost, source)) = source.await else {
            return cx.update(|cx| show(&key, None, cx));
        };
        cx.update(|cx| {
            if shown(cx).is_none() {
                show(&key, Some(Images { sharp: frost.clone(), clear: frost.clone(), frost: frost.clone() }), cx);
                cx.global_mut::<Backdrop>().drawing = true;
            }
        });
        let images = cx.background_executor().spawn(async move { Images { frost, clear: source.clear(light), sharp: source.sharp(light) } }).await;
        crate::pause("backdrop").await;
        cx.update(|cx| show(&key, Some(images.clone()), cx));
        let written = cx.background_executor().spawn(async move { images.write(&file, stamp(&key)) });
        if let Err(e) = written.await {
            eprintln!("dv: can't keep the background: {e}");
        }
    })
    .detach();
}

/// Puts the images up, unless something else was chosen meanwhile.
fn show(key: &Key, images: Option<Images>, cx: &mut App) {
    let b = cx.default_global::<Backdrop>();
    if b.key.as_ref() != Some(key) {
        return;
    }
    b.drawing = false;
    b.pattern = matches!(key.0, Background::Pattern(_));
    IS_SHOWN.set(images.is_some());
    let now: Vec<_> = images.iter().flat_map(Images::all).cloned().collect();
    if let Some(old) = std::mem::replace(&mut b.images, images) {
        for image in old.all().into_iter().filter(|i| !now.iter().any(|n| Arc::ptr_eq(i, n))) {
            cx.drop_image(image.clone(), None);
        }
    }
    cx.refresh_windows();
}

// ---- kept on disk ---------------------------------------------------------------------

/// Where the images of the background each look has are kept.
fn kept_dir() -> PathBuf {
    crate::persist::caches().join("backgrounds")
}

/// What the images of `key` are made of: made of anything else, they are others.
fn stamp((background, light): &Key) -> u64 {
    let mut h = DefaultHasher::new();
    // The code that draws them.
    (include_bytes!("patterns.rs"), include_bytes!("backdrop.rs"), WIDTH).hash(&mut h);
    (background, light).hash(&mut h);
    if let Background::Image(name) = background {
        let file = std::fs::metadata(images_dir().join(name));
        file.ok().map(|m| (m.len(), m.modified().ok())).hash(&mut h);
    }
    h.finish()
}

impl Images {
    fn all(&self) -> [&Arc<RenderImage>; 3] {
        [&self.sharp, &self.clear, &self.frost]
    }

    /// Keeps them in `file`: the stamp, then each image's size and its pixels, as they are drawn.
    fn write(&self, file: &Path, stamp: u64) -> std::io::Result<()> {
        let mut out = stamp.to_le_bytes().to_vec();
        for image in self.all() {
            let size = image.size(0);
            for side in [size.width.0, size.height.0] {
                out.extend((side as u32).to_le_bytes());
            }
            out.extend(image.as_bytes(0).unwrap_or_default());
        }
        crate::persist::write_atomic(file, &out)
    }

    /// Those kept in `file`, if they are whole and of this stamp.
    fn read(file: &Path, stamp: u64) -> Option<Images> {
        let mut file = std::fs::File::open(file).ok()?;
        let mut head = [0; 8];
        file.read_exact(&mut head).ok()?;
        if u64::from_le_bytes(head) != stamp {
            return None;
        }
        let mut next = || {
            file.read_exact(&mut head).ok()?;
            let [w, h] = [0, 4].map(|i| u32::from_le_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]));
            let len = w as u64 * h as u64 * 4;
            let mut pixels = Vec::with_capacity(len.min(1 << 26) as usize);
            (&mut file).take(len).read_to_end(&mut pixels).ok()?;
            Some(render(RgbaImage::from_raw(w, h, pixels).filter(|i| i.width() > 0)?))
        };
        Some(Images { sharp: next()?, clear: next()?, frost: next()? })
    }
}

/// A small picture of a background, once [`draw_thumbs`] has drawn it.
pub fn thumb(b: &Background, light: bool, cx: &App) -> Option<Arc<RenderImage>> {
    cx.try_global::<Backdrop>()?.thumbs.get(&(b.clone(), light)).cloned()
}

/// Draws the small pictures of `all` that aren't there yet.
pub fn draw_thumbs(all: Vec<Background>, light: bool, cx: &mut App) {
    let have = &cx.default_global::<Backdrop>().thumbs;
    let missing: Vec<Key> = all.into_iter().map(|b| (b, light)).filter(|k| k.0 != Background::Desktop && !have.contains_key(k)).collect();
    cx.spawn(async move |cx| {
        for key in missing {
            let wanted = key.clone();
            let drawn = cx.background_executor().spawn(async move { Some(Source::load(&wanted.0)?.thumb(light)) });
            if let Some(image) = drawn.await {
                cx.update(|cx| {
                    cx.default_global::<Backdrop>().thumbs.insert(key, image);
                    cx.refresh_windows();
                });
            }
        }
    })
    .detach();
}

// ---- the user's images ----------------------------------------------------------------

/// The app's copies of the user's images.
pub fn images_dir() -> PathBuf {
    crate::persist::dir().join("backgrounds")
}

/// Their file names, in order.
pub fn images() -> Vec<String> {
    let Ok(dir) = std::fs::read_dir(images_dir()) else { return Vec::new() };
    let mut names: Vec<String> = dir
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| matches!(Path::new(n).extension().and_then(|e| e.to_str()), Some("jpg" | "png")))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

/// Keeps a copy of the image at `from`, no larger than is shown; its file name.
pub fn import(from: &Path) -> Result<String, String> {
    let mut image = picture::read(from, None).ok_or_else(|| {
        let name = from.file_name().unwrap_or(from.as_os_str()).to_string_lossy();
        format!("Can't read {name}")
    })?;
    if image.width().max(image.height()) > LARGEST {
        image = image.resize(LARGEST, LARGEST, image::imageops::FilterType::Lanczos3);
    }
    let dir = images_dir();
    let kept = || -> Result<String, Box<dyn std::error::Error>> {
        std::fs::create_dir_all(&dir)?;
        let stem = from.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "image".into());
        // See-through and small ones as they are; photos are far smaller as JPEG.
        let ext = if image.color().has_alpha() || is_tile(&image) { "png" } else { "jpg" };
        let name = (1..)
            .map(|n| if n == 1 { format!("{stem}.{ext}") } else { format!("{stem} {n}.{ext}") })
            .find(|n| !dir.join(n).exists())
            .unwrap_or_default();
        let part = dir.join(format!(".{name}.part"));
        let mut out = std::io::BufWriter::new(std::fs::File::create(&part)?);
        if ext == "png" {
            image.write_to(&mut out, image::ImageFormat::Png)?;
        } else {
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92).encode_image(&image.to_rgb8())?;
        }
        std::io::Write::flush(&mut out)?;
        std::fs::rename(part, dir.join(&name))?;
        Ok(name)
    };
    kept().map_err(|e| format!("Can't keep the image: {e}"))
}

/// Deletes the app's copy of an image.
pub fn remove(name: &str, cx: &mut App) {
    if let Err(e) = std::fs::remove_file(images_dir().join(name)) {
        eprintln!("dv: can't remove {name}: {e}");
    }
    let key = Background::Image(name.to_owned());
    cx.default_global::<Backdrop>().thumbs.retain(|(b, _), _| *b != key);
}

fn is_tile(image: &DynamicImage) -> bool {
    image.width().max(image.height()) <= TILE
}

// ---- drawing --------------------------------------------------------------------------

/// What a background is drawn from.
enum Source {
    Pattern(Painter),
    /// An image, and whether it is repeated.
    Image(RgbaImage, bool),
}

impl Source {
    fn load(b: &Background) -> Option<Source> {
        match b {
            Background::Desktop => None,
            Background::Pattern(p) => Some(Source::Pattern(p.painter())),
            Background::Image(name) => {
                let path = images_dir().join(Path::new(name).file_name()?);
                let image = picture::read(&path, None)?;
                let tile = is_tile(&image);
                Some(Source::Image(image.into_rgba8(), tile))
            }
        }
    }

    /// The background `w` pixels wide, as `make` makes it of its size and its pixels.
    fn paint<T>(&self, w: usize, light: bool, make: impl FnOnce(usize, usize, &(dyn Fn(usize, usize) -> [f32; 3] + Sync)) -> T) -> T {
        match self {
            Source::Pattern(p) => {
                let h = (w as f32 / ASPECT) as usize;
                let e = 1. / h as f32;
                make(w, h, &|x, y| patterns::linear(p.at((x as f32 + 0.5) * e, (y as f32 + 0.5) * e, e)))
            }
            Source::Image(image, tile) => {
                let tone = Tone::image(light);
                let (iw, ih) = (image.width() as usize, image.height() as usize);
                // See-through parts as grey.
                let at = |x: usize, y: usize| {
                    let [r, g, b, a] = image.get_pixel(x as u32, y as u32).0.map(|v| v as f32 / 255.);
                    [r, g, b].map(|v| patterns::to_linear(0.5 + (v - 0.5) * a))
                };
                // Pixels of the image to one drawn.
                let (h, step) = if *tile {
                    ((w as f32 / ASPECT) as usize, WIDTH as f32 / w as f32 / 2.)
                } else {
                    let w = w.min(iw);
                    ((w * ih / iw).max(1), iw as f32 / w as f32)
                };
                let w = if *tile { w } else { w.min(iw) };
                let n = step.round().max(1.) as usize;
                make(w, h, &|x, y| {
                    let mut sum = [0.; 3];
                    for (dx, dy) in (0..n * n).map(|i| (i % n, i / n)) {
                        let (px, py) = ((x as f32 * step) as usize + dx, (y as f32 * step) as usize + dy);
                        let c = if *tile { at(px % iw, py % ih) } else { at(px.min(iw - 1), py.min(ih - 1)) };
                        (0..3).for_each(|i| sum[i] += c[i]);
                    }
                    patterns::linear(tone.fit(patterns::to_lab(sum.map(|v| v / (n * n) as f32))))
                })
            }
        }
    }

    /// The background `w` pixels wide, to be blurred.
    fn draw(&self, w: usize, light: bool) -> Picture {
        self.paint(w, light, |w, h, at| Picture::new(w, h, at))
    }

    /// The background as it is shown, drawn straight to its image.
    fn sharp(&self, light: bool) -> Arc<RenderImage> {
        self.paint(WIDTH, light, |w, h, at| image_of(w, h, at))
    }

    /// A small picture of it.
    fn thumb(&self, light: bool) -> Arc<RenderImage> {
        match self {
            Source::Pattern(p) => {
                let (left, wide) = p.pattern.sample();
                let e = wide / THUMB_WIDTH as f32;
                image_of(THUMB_WIDTH, THUMB_WIDTH * 4 / 7, |x, y| patterns::linear(p.at(left + (x as f32 + 0.5) * e, (y as f32 + 0.5) * e, e)))
            }
            Source::Image(..) => self.paint(THUMB_WIDTH, light, |w, h, at| image_of(w, h, at)),
        }
    }

    /// The copy clear glass shows.
    fn clear(&self, light: bool) -> Arc<RenderImage> {
        self.draw(CLEAR_WIDTH, light).cleared(light).image()
    }

    /// The blurred copy.
    fn frost(&self, light: bool) -> Arc<RenderImage> {
        self.draw(FROST_WIDTH, light).frosted(FROST_BLUR, light).image()
    }
}

/// Pixels in linear RGB.
#[cfg_attr(test, derive(Clone))]
struct Picture {
    w: usize,
    h: usize,
    rgb: Vec<[f32; 3]>,
}

/// Fills rows of `w` items each, on a few threads.
fn rows<T: Send>(items: &mut [T], w: usize, fill: impl Fn(usize, &mut [T]) + Sync) {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    let each = (items.len() / w).div_ceil(threads).max(1);
    std::thread::scope(|s| {
        for (k, part) in items.chunks_mut(each * w).enumerate() {
            let fill = &fill;
            s.spawn(move || part.chunks_mut(w).enumerate().for_each(|(i, row)| fill(k * each + i, row)));
        }
    });
}

impl Picture {
    fn new(w: usize, h: usize, at: impl Fn(usize, usize) -> [f32; 3] + Sync) -> Picture {
        let mut rgb = vec![[0.; 3]; w * h];
        rows(&mut rgb, w, |y, row| row.iter_mut().enumerate().for_each(|(x, p)| *p = at(x, y)));
        Picture { w, h, rgb }
    }

    fn blurred(self, r: usize) -> Picture {
        // Three box blurs are as good as a Gaussian one: six passes, each across and turned,
        // from one buffer to the other.
        let mut to = Picture { w: self.h, h: self.w, rgb: vec![[0.; 3]; self.rgb.len()] };
        let mut p = self;
        for _ in 0..6 {
            p.blur_across_into(r, &mut to);
            std::mem::swap(&mut p, &mut to);
        }
        p
    }

    /// As it shows through clear glass.
    fn cleared(self, light: bool) -> Picture {
        let mut p = self.blurred(CLEAR_BLUR);
        p.rgb.iter_mut().for_each(|c| *c = patterns::held(*c, light));
        p
    }

    /// As it shows through frosted glass.
    fn frosted(self, r: usize, light: bool) -> Picture {
        let mut p = self.blurred(r);
        p.rgb.iter_mut().for_each(|c| *c = patterns::frosted(*c, light));
        p
    }

    /// Each pixel averaged with the `r` on its left and right, into `to` (as large) on its side,
    /// so that doing it twice blurs both ways.
    fn blur_across_into(&self, r: usize, to: &mut Picture) {
        let (w, h) = (self.w, self.h);
        (to.w, to.h) = (h, w);
        rows(&mut to.rgb, h, |x, column| {
            for (y, p) in column.iter_mut().enumerate() {
                let mut sum = [0.; 3];
                for i in 0..=2 * r {
                    let c = self.rgb[y * w + (x + i).saturating_sub(r).min(w - 1)];
                    (0..3).for_each(|k| sum[k] += c[k]);
                }
                *p = sum.map(|v| v / (2 * r + 1) as f32);
            }
        });
    }

    fn image(&self) -> Arc<RenderImage> {
        image_of(self.w, self.h, |x, y| self.rgb[y * self.w + x])
    }
}

/// An image `w` by `h` of pixels in linear RGB.
fn image_of(w: usize, h: usize, at: impl Fn(usize, usize) -> [f32; 3] + Sync) -> Arc<RenderImage> {
    let mut bytes = vec![[0u8, 0, 0, 255]; w * h];
    rows(&mut bytes, w, |y, row| {
        for (x, out) in row.iter_mut().enumerate() {
            // Noise of one step hides the steps of a slow gradient.
            let noise = patterns::hash(x as i32, y as i32);
            let [r, g, b] = at(x, y).map(|v| (patterns::from_linear(v) * 255. + noise).clamp(0., 255.) as u8);
            // The order GPUI takes.
            *out = [b, g, r, 255];
        }
    });
    render(RgbaImage::from_raw(w as u32, h as u32, bytes.into_flattened()).unwrap_or_default())
}

fn render(image: RgbaImage) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(vec![image::Frame::new(image)]))
}

/// The darkest and the lightest of a pattern, or of any image, through clear and through frosted
/// glass: `0xRRGGBB`.
#[cfg(test)]
pub fn behind_glass(p: Option<Pattern>, light: bool) -> [[u32; 2]; 2] {
    let drawn = match p {
        Some(p) => Source::Pattern(p.painter()).draw(FROST_FULL, light),
        // Two plain halves, wide enough for the blur to leave some of each.
        None => Picture::new(64, 1, |x, _| patterns::linear(Tone::image(light).fit([(x / 32) as f32, 0., 0.]))),
    };
    [drawn.clone().cleared(light), drawn.frosted(FROST_BLUR, light)].map(|p| {
        let by_light = |a: &&[f32; 3], b: &&[f32; 3]| patterns::luminance(**a).total_cmp(&patterns::luminance(**b));
        [p.rgb.iter().min_by(by_light), p.rgb.iter().max_by(by_light)].map(|c| c.unwrap().iter().fold(0, |hex, &v| (hex << 8) | (patterns::from_linear(v) * 255.) as u32))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(i: &RenderImage) -> &[u8] {
        i.as_bytes(0).unwrap()
    }

    #[test]
    fn every_pattern_is_drawn_and_suits_its_look() {
        for (p, light) in Pattern::DARK.map(|p| (p, false)).into_iter().chain(Pattern::LIGHT.map(|p| (p, true))) {
            let source = Source::load(&Background::Pattern(p)).unwrap();
            let drawn = source.draw(WIDTH, light);
            let mean = drawn.rgb.iter().map(|&c| patterns::luminance(c)).sum::<f32>() / drawn.rgb.len() as f32;
            assert!(if light { mean > 0.45 } else { mean < 0.04 }, "{p:?}: {mean}");
            assert!(drawn.rgb.iter().any(|c| c != &drawn.rgb[0]), "{p:?} isn't plain");
            let small = source.thumb(light);
            assert!(bytes(&small).chunks(4).any(|c| c != &bytes(&small)[..4]), "{p:?} can be told in small");
            let frost = source.frost(light);
            assert_eq!(frost.size(0).width.0, FROST_WIDTH as i32, "upright after blurring");
            assert!(bytes(&frost).chunks(4).all(|c| c[3] == 255));
            let here = Background::Pattern(p);
            assert_eq!((here.clone().fitting(light), here.fitting(!light)), (Background::Pattern(p), Background::default_for(!light)));
        }
    }

    #[test]
    fn images_drawn_once_are_read_the_next_time() {
        let dir = tempfile::tempdir().unwrap();
        crate::persist::TEST_DIR.set(Some(dir.path().to_owned()));
        let source = Source::load(&Background::Pattern(Pattern::Koi)).unwrap();
        let drawn = Images { sharp: source.sharp(true), clear: source.clear(true), frost: source.frost(true) };
        let key = |p, light| stamp(&(Background::Pattern(p), light));
        let (file, koi) = (kept_dir().join("light"), key(Pattern::Koi, true));
        assert!(Images::read(&file, koi).is_none());
        drawn.write(&file, koi).unwrap();
        let read = Images::read(&file, koi).expect("kept");
        for (a, b) in drawn.all().into_iter().zip(read.all()) {
            assert_eq!((a.size(0), bytes(a)), (b.size(0), bytes(b)));
        }
        for other in [key(Pattern::Koi, false), key(Pattern::Mist, true)] {
            assert!(Images::read(&file, other).is_none(), "another's");
        }
        // One cut short, as by a full disk.
        let all = std::fs::read(&file).unwrap();
        std::fs::write(&file, &all[..all.len() - 1]).unwrap();
        assert!(Images::read(&file, koi).is_none());
        // An image of the user's by the same name, but another.
        let own = (Background::Image("a.png".into()), true);
        std::fs::create_dir_all(images_dir()).unwrap();
        std::fs::write(images_dir().join("a.png"), "one").unwrap();
        let before = stamp(&own);
        std::fs::write(images_dir().join("a.png"), "another").unwrap();
        assert_ne!(stamp(&own), before);
    }

    #[test]
    fn blurring_keeps_the_light_and_loses_the_edges() {
        let p = Picture::new(40, 10, |x, _| if x < 20 { [0.; 3] } else { [1.; 3] });
        let b = p.blurred(3);
        assert_eq!((b.w, b.h), (40, 10));
        let row: Vec<f32> = b.rgb[..40].iter().map(|c| c[0]).collect();
        assert!((row.iter().sum::<f32>() - 20.).abs() < 0.01 && row[0] == 0. && row[39] == 1.);
        assert!(row.windows(2).all(|w| w[1] - w[0] < 0.2), "{row:?}");
    }

    /// Blurring turns two buffers about, as it would with a new one for each pass.
    #[test]
    fn blurring_in_two_buffers_is_blurring_in_new_ones() {
        let p = || Picture::new(13, 7, |x, y| [x as f32, y as f32, (x * y % 5) as f32]);
        let each_new = (0..6).fold(p(), |p, _| {
            let mut to = Picture { w: 0, h: 0, rgb: vec![[0.; 3]; p.rgb.len()] };
            p.blur_across_into(2, &mut to);
            to
        });
        let b = p().blurred(2);
        assert_eq!((b.w, b.h, b.rgb), (each_new.w, each_new.h, each_new.rgb));
    }

    #[test]
    fn images_are_copied_and_named_apart() {
        let dir = tempfile::tempdir().unwrap();
        crate::persist::TEST_DIR.set(Some(dir.path().join("state")));
        let photo = dir.path().join("Big photo.webp");
        DynamicImage::ImageRgb8(image::RgbImage::from_fn(900, 700, |x, y| image::Rgb([x as u8, y as u8, 9]))).save(&photo).unwrap();
        let tile = dir.path().join("tile.png");
        RgbaImage::from_fn(8, 8, |x, _| image::Rgba([255, 0, 0, if x < 4 { 255 } else { 0 }])).save(&tile).unwrap();
        assert_eq!(import(&photo), Ok("Big photo.jpg".into()));
        assert_eq!(import(&photo), Ok("Big photo 2.jpg".into()));
        assert_eq!(import(&tile), Ok("tile.png".into()));
        assert_eq!(images(), ["Big photo 2.jpg", "Big photo.jpg", "tile.png"]);
        let Some(Source::Image(kept, false)) = Source::load(&Background::Image("Big photo.jpg".into())) else { panic!("a photo") };
        assert_eq!(kept.dimensions(), (800, 622), "no larger than is shown");
        let Some(Source::Image(kept, true)) = Source::load(&Background::Image("tile.png".into())) else { panic!("a tile") };
        assert_eq!((kept.dimensions(), kept.get_pixel(7, 0).0[3]), ((8, 8), 0));
        // Read by macOS: an iPhone's photos, and drawings.
        let heic = dir.path().join("phone.heic");
        let made = std::process::Command::new("/usr/bin/sips").args(["-s", "format", "heic"]).arg(&photo).arg("--out").arg(&heic).output().unwrap();
        assert!(made.status.success() && heic.exists());
        assert_eq!(import(&heic), Ok("phone.jpg".into()));
        let svg = dir.path().join("dots.svg");
        std::fs::write(&svg, r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><circle cx="10" cy="10" r="8" fill="red"/></svg>"#).unwrap();
        assert_eq!(import(&svg), Ok("dots.png".into()));
        let Some(Source::Image(kept, true)) = Source::load(&Background::Image("dots.png".into())) else { panic!("a tile") };
        assert_eq!(kept.dimensions(), (40, 20));
        // Not an image, and one outside the directory.
        let text = dir.path().join("notes.txt");
        std::fs::write(&text, "x").unwrap();
        assert_eq!(import(&text), Err("Can't read notes.txt".into()));
        assert!(Source::load(&Background::Image("../../tile.png".into())).is_some(), "only its name counts");
        assert!(Source::load(&Background::Image("gone.png".into())).is_none());
    }
}
