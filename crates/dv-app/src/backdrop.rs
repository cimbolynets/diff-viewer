//! What lies behind the glass: a pattern of the app's or an image of the user's, filling the
//! window, and blurred copies of it, which are what shows through the glass that lies on it: a
//! frame then has nothing to blur. All are made off the main thread, and kept on disk for the
//! next start: some patterns take seconds of computing.
//! The light and the dark look have a background each; the user's images are toned for the look
//! they are in, so that text on the glass stays readable.

use crate::markdown::pictures;
use crate::patterns::{self, ASPECT, Pattern, Tone};
use gpui::{App, Bounds, Global, Pixels, RenderImage, Task, Window, WindowBackgroundAppearance, point, size};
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
/// How far glass blurs what is behind it, in points (a Gaussian's deviation): what lies on the
/// background as much as what floats over the code.
pub const BLUR: f32 = 6.;
/// Pixels across a blurred copy, and how wide the windows are that the copies are blurred for:
/// one drawn larger is blurred further. In other windows the nearest is off by a fifth at most.
const BLURRED_WIDTH: usize = if cfg!(test) { 48 } else { BLURRED_FULL };
const BLURRED_FULL: usize = 640;
const WINDOWS: [f32; 4] = [960., 1360., 1920., 2720.];
const THUMB_WIDTH: usize = if cfg!(test) { 16 } else { 224 };
/// The most pixels kept of an image, either way.
const LARGEST: u32 = if cfg!(test) { 800 } else { WIDTH as u32 };
/// An image no larger than this is a tile, repeated.
const TILE: u32 = 640;

type Key = (Background, bool);
/// By then the app has started, and what is seen of it is drawn.
pub const STARTED: std::time::Duration = std::time::Duration::from_secs(1);

/// The background as it is drawn.
#[derive(Clone)]
pub struct Images {
    pub sharp: Arc<RenderImage>,
    /// As it shows through glass, for each of [`WINDOWS`].
    blurred: [Arc<RenderImage>; WINDOWS.len()],
}

impl Images {
    #[cfg(test)]
    pub fn blurred_size(&self) -> gpui::Size<gpui::DevicePixels> {
        self.blurred[0].size(0)
    }

    /// The copy that glass shows in `window`.
    pub fn behind_glass(&self, window: &Window, cx: &App) -> &Arc<RenderImage> {
        &self.blurred[nearest(cover(&self.blurred[0], window, cx).size.width.into())]
    }
}

/// Which of [`WINDOWS`] is the nearest to one where the background is `wide` points.
fn nearest(wide: f32) -> usize {
    let off = |i: &usize| (wide / WINDOWS[*i]).ln().abs();
    (0..WINDOWS.len()).min_by(|a, b| off(a).total_cmp(&off(b))).unwrap_or(0)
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
    thumbs: HashMap<Key, Thumb>,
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
    let (inside, own) = (crate::ui::inside(window), image.size(0));
    let view = inside.size;
    let (w, h) = (own.width.0.max(1) as f32, own.height.0.max(1) as f32);
    let scale = (f32::from(view.width) / w).max(f32::from(view.height) / h);
    let fit = size(gpui::px(w * scale), gpui::px(h * scale));
    if cx.try_global::<Backdrop>().is_some_and(|b| b.pattern) {
        return Bounds::new(inside.origin, fit);
    }
    Bounds::new(inside.origin + point((view.width - fit.width) / 2., (view.height - fit.height) / 2.), fit)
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
        let source = cx.background_executor().spawn(async move { Source::load(&wanted).map(|s| (s.blurred(light), s)) });
        let Some((blurred, source)) = source.await else {
            return cx.update(|cx| show(&key, None, cx));
        };
        cx.update(|cx| {
            if shown(cx).is_none() {
                show(&key, Some(Images { sharp: blurred[0].clone(), blurred: blurred.clone() }), cx);
                cx.global_mut::<Backdrop>().drawing = true;
            }
        });
        let images = cx.background_executor().spawn(async move { Images { blurred, sharp: source.sharp(light) } }).await;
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
        for image in old.all().filter(|i| !now.iter().any(|n| Arc::ptr_eq(i, n))) {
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
    // The code that draws them.
    static CODE: std::sync::LazyLock<u64> = std::sync::LazyLock::new(|| {
        let mut h = DefaultHasher::new();
        (patterns::SOURCES, include_bytes!("backdrop.rs"), WIDTH).hash(&mut h);
        h.finish()
    });
    let mut h = DefaultHasher::new();
    (*CODE, background, light).hash(&mut h);
    if let Background::Image(name) = background {
        let file = std::fs::metadata(images_dir().join(name));
        file.ok().map(|m| (m.len(), m.modified().ok())).hash(&mut h);
    }
    h.finish()
}

impl Images {
    fn all(&self) -> impl Iterator<Item = &Arc<RenderImage>> {
        std::iter::once(&self.sharp).chain(&self.blurred)
    }

    /// Keeps them in `file`, after the stamp.
    fn write(&self, file: &Path, stamp: u64) -> std::io::Result<()> {
        let mut out = stamp.to_le_bytes().to_vec();
        self.all().for_each(|image| put(&mut out, image));
        crate::persist::write_atomic(file, &out)
    }

    /// Those kept in `file`, if they are whole and of this stamp.
    fn read(file: &Path, stamp: u64) -> Option<Images> {
        let mut file = std::fs::File::open(file).ok()?;
        if number(&mut file)? != stamp {
            return None;
        }
        let sharp = next(&mut file)?;
        let blurred: Vec<_> = WINDOWS.iter().map_while(|_| next(&mut file)).collect();
        Some(Images { sharp, blurred: blurred.try_into().ok()? })
    }
}

/// Adds an image to what is kept: its size and its pixels, as they are drawn.
fn put(out: &mut Vec<u8>, image: &RenderImage) {
    let size = image.size(0);
    for side in [size.width.0, size.height.0] {
        out.extend((side as u32).to_le_bytes());
    }
    out.extend(image.as_bytes(0).unwrap_or_default());
}

/// The next image of a file, if it is whole.
fn next(file: &mut impl Read) -> Option<Arc<RenderImage>> {
    let head = number(file)?;
    let (w, h) = (head as u32, (head >> 32) as u32);
    let len = w as u64 * h as u64 * 4;
    let mut pixels = Vec::with_capacity(len.min(1 << 26) as usize);
    file.take(len).read_to_end(&mut pixels).ok()?;
    Some(render(RgbaImage::from_raw(w, h, pixels).filter(|i| i.width() > 0)?))
}

fn number(file: &mut impl Read) -> Option<u64> {
    let mut bytes = [0; 8];
    file.read_exact(&mut bytes).ok()?;
    Some(u64::from_le_bytes(bytes))
}

/// The small pictures kept in `file`, by their stamps.
fn read_small(file: &Path) -> HashMap<u64, Arc<RenderImage>> {
    let Ok(file) = std::fs::File::open(file) else { return HashMap::new() };
    let mut file = std::io::BufReader::new(file);
    std::iter::from_fn(|| Some((number(&mut file)?, next(&mut file)?))).collect()
}

fn write_small(file: &Path, all: &[(Key, Arc<RenderImage>)]) -> std::io::Result<()> {
    let mut out = Vec::new();
    for (key, image) in all {
        out.extend(stamp(key).to_le_bytes());
        put(&mut out, image);
    }
    crate::persist::write_atomic(file, &out)
}

/// A small picture of a background, none if it can't be drawn.
type Thumb = Option<Arc<RenderImage>>;

/// That of `b`, once [`draw_thumbs`] is done with it.
pub fn thumb(b: &Background, light: bool, cx: &App) -> Option<Thumb> {
    cx.try_global::<Backdrop>()?.thumbs.get(&(b.clone(), light)).cloned()
}

/// Draws the small pictures of `all` that aren't there yet, so many at a time. They show together.
pub fn draw_thumbs(all: Vec<Key>, at_once: usize, cx: &mut App) -> Task<()> {
    let have = &cx.default_global::<Backdrop>().thumbs;
    let missing: Vec<Key> = all.into_iter().filter(|k| k.0 != Background::Desktop && !matches!(have.get(k), Some(Some(_)))).collect();
    if missing.is_empty() {
        return Task::ready(());
    }
    cx.spawn(async move |cx| {
        let drawn = cx.background_executor().spawn(async move {
            let dir = images_dir();
            let drawn = pictures::each(&missing, at_once, |(b, light)| Some(Source::load_from(&dir, b)?.thumb(*light)));
            missing.into_iter().zip(drawn).collect::<Vec<_>>()
        });
        let drawn = drawn.await;
        crate::pause("thumbs").await;
        cx.update(|cx| {
            let thumbs = &mut cx.default_global::<Backdrop>().thumbs;
            for (k, image) in drawn {
                let known = thumbs.entry(k).or_default();
                if known.is_none() {
                    *known = image;
                }
            }
            cx.refresh_windows();
        });
    })
}

/// Gets the small pictures for both looks once the app has started, so that the settings open with
/// them: those kept from before, and the others drawn. One at a time: nobody waits for them yet.
pub fn draw_thumbs_ahead(cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(STARTED).await;
        let all: Vec<Key> = [true, false].into_iter().flat_map(|light| offered(light, &images()).into_iter().map(move |b| (b, light))).collect();
        let (file, keys) = (kept_dir().join("small"), all.clone());
        let from = file.clone();
        let kept = cx.background_executor().spawn(async move {
            let mut kept = read_small(&from);
            keys.into_iter().filter_map(|k| kept.remove(&stamp(&k)).map(|image| (k, image))).collect::<Vec<_>>()
        });
        let kept = kept.await;
        let had = kept.len();
        let drawn = cx.update(|cx| {
            let thumbs = &mut cx.default_global::<Backdrop>().thumbs;
            for (k, image) in kept {
                thumbs.entry(k).or_insert(Some(image));
            }
            draw_thumbs(all.clone(), 1, cx)
        });
        drawn.await;
        let now: Vec<_> = cx.update(|cx| all.into_iter().filter_map(|k| thumb(&k.0, k.1, cx)?.map(|image| (k, image))).collect());
        if now.len() == had {
            return;
        }
        let written = cx.background_executor().spawn(async move { write_small(&file, &now) });
        if let Err(e) = written.await {
            eprintln!("dv: can't keep the small pictures of the backgrounds: {e}");
        }
    })
    .detach();
}

/// As when the app starts.
#[cfg(test)]
pub fn forget_thumbs(cx: &mut App) {
    cx.default_global::<Backdrop>().thumbs.clear();
}

/// Every background to choose from for a look: `own` are the user's. The desktop only where it is
/// blurred.
pub fn offered(light: bool, own: &[String]) -> Vec<Background> {
    let patterns = Background::patterns(light).iter().copied().map(Background::Pattern);
    let desktop = crate::system::desktop().blurs_desktop().then_some(Background::Desktop);
    desktop.into_iter().chain(patterns).chain(own.iter().cloned().map(Background::Image)).collect()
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
        dv_platform::files().create_private_folders(&dir)?;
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
    Pattern(Pattern),
    /// An image, and whether it is repeated.
    Image(RgbaImage, bool),
}

impl Source {
    fn load(b: &Background) -> Option<Source> {
        Source::load_from(&images_dir(), b)
    }

    /// `images` is where the user's are.
    fn load_from(images: &Path, b: &Background) -> Option<Source> {
        match b {
            Background::Desktop => None,
            Background::Pattern(p) => Some(Source::Pattern(*p)),
            Background::Image(name) => {
                let path = images.join(Path::new(name).file_name()?);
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
                make(w, (w as f32 / ASPECT) as usize, &pixels(*p, 0., ASPECT, w))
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
                let (left, wide) = p.sample();
                image_of(THUMB_WIDTH, THUMB_WIDTH * 4 / 7, pixels(*p, left, wide, THUMB_WIDTH))
            }
            Source::Image(..) => self.paint(THUMB_WIDTH, light, |w, h, at| image_of(w, h, at)),
        }
    }

    /// The copies glass shows.
    fn blurred(&self, light: bool) -> [Arc<RenderImage>; WINDOWS.len()] {
        let drawn = self.draw(BLURRED_WIDTH, light).encoded();
        WINDOWS.map(|wide| drawn.behind_glass(wide, light).image())
    }
}

/// The pixels of what lies from `left` on in a pattern and is `wide`, `w` of them across, in linear RGB.
fn pixels(p: Pattern, left: f32, wide: f32, w: usize) -> impl Fn(usize, usize) -> [f32; 3] + Sync {
    let (painter, e) = (p.painter(), wide / w as f32);
    move |x, y| patterns::linear(painter.at(left + (x as f32 + 0.5) * e, (y as f32 + 0.5) * e, e))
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

    /// Itself, its colors as a screen has them.
    fn encoded(mut self) -> Picture {
        self.rgb.iter_mut().for_each(|c| *c = c.map(patterns::from_linear));
        self
    }

    /// As it shows through glass in a window where it is `wide` points; it is [`Self::encoded`], as
    /// what is blurred in a frame is.
    fn behind_glass(&self, wide: f32, light: bool) -> Picture {
        let mut p = self.blurred(BLUR * self.w as f32 / wide);
        let hold = patterns::Hold::clear(light);
        p.rgb.iter_mut().for_each(|c| *c = hold.of(c.map(patterns::to_linear), light));
        p
    }

    /// Blurred by a Gaussian of deviation `sigma`, in pixels.
    fn blurred(&self, sigma: f32) -> Picture {
        let weight = |i: usize| (-0.5 * (i as f32 / sigma).powi(2)).exp();
        let half: Vec<f32> = (0..=(sigma * 3.).ceil() as usize).map(weight).collect();
        let all = half[0] + 2. * half[1..].iter().sum::<f32>();
        let half: Vec<f32> = half.iter().map(|w| w / all).collect();
        self.blurred_across(&half).blurred_across(&half)
    }

    /// Each pixel averaged with those on its left and right, by how far off they are, and all
    /// turned on its side: doing it twice blurs both ways.
    fn blurred_across(&self, weights: &[f32]) -> Picture {
        Picture::new(self.h, self.w, |y, x| {
            let at = |x: usize| self.rgb[y * self.w + x];
            let mut sum = at(x).map(|v| v * weights[0]);
            for (i, weight) in weights.iter().enumerate().skip(1) {
                let (a, b) = (at(x.saturating_sub(i)), at((x + i).min(self.w - 1)));
                (0..3).for_each(|k| sum[k] += (a[k] + b[k]) * weight);
            }
            sum
        })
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

/// The darkest and the lightest of a pattern, or of any image, through glass: `0xRRGGBB`.
#[cfg(test)]
pub fn behind_glass(p: Option<Pattern>, light: bool) -> [u32; 2] {
    let drawn = match p {
        Some(p) => Source::Pattern(p).draw(BLURRED_FULL, light),
        // Two plain halves, wide enough for the blur to leave some of each.
        None => Picture::new(64, 1, |x, _| patterns::linear(Tone::image(light).fit([(x / 32) as f32, 0., 0.]))),
    };
    let p = drawn.encoded().behind_glass(WINDOWS[3], light);
    let by_light = |a: &&[f32; 3], b: &&[f32; 3]| patterns::luminance(**a).total_cmp(&patterns::luminance(**b));
    [p.rgb.iter().min_by(by_light), p.rgb.iter().max_by(by_light)].map(|c| patterns::hex(*c.unwrap()))
}

/// Puts up a background that is `at` (linear RGB) of a place in it, both ways from 0 to 1.
#[cfg(test)]
pub fn show_test(at: impl Fn(f32, f32) -> [f32; 3] + Sync, light: bool, cx: &mut App) {
    let drawn = Picture::new(WINDOWS[0] as usize, 540, |x, y| at((x as f32 + 0.5) / WINDOWS[0], (y as f32 + 0.5) / 540.));
    let sharp = drawn.image();
    let drawn = drawn.encoded();
    let images = Images { sharp, blurred: WINDOWS.map(|wide| drawn.behind_glass(wide, light).image()) };
    cx.set_global(Backdrop { images: Some(images), ..Default::default() });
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
            for blurred in source.blurred(light) {
                assert_eq!(blurred.size(0).width.0, BLURRED_WIDTH as i32, "upright after blurring");
                assert!(bytes(&blurred).chunks(4).all(|c| c[3] == 255));
            }
            let here = Background::Pattern(p);
            assert_eq!((here.clone().fitting(light), here.fitting(!light)), (Background::Pattern(p), Background::default_for(!light)));
        }
    }

    /// The rays go all the way round the sun, also where angles start anew.
    #[test]
    fn no_line_crosses_the_sky_of_the_canopy() {
        let painter = Pattern::Canopy.painter();
        let lightness = |y: f32| (0..400).map(|i| painter.at(0.17 + 0.00026 * i as f32, y, 0.0004)[0]).sum::<f32>() / 400.;
        let (above, below) = (lightness(0.0255), lightness(0.0265));
        assert!((above - below).abs() < 0.003, "{above} over the height of the sun, {below} under it");
    }

    /// Or a picture drawn by other code than before would be read from the disk.
    #[test]
    fn a_change_in_any_file_that_draws_is_noticed() {
        let files = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src/patterns")).unwrap();
        let all: Vec<Vec<u8>> = files.map(|f| std::fs::read(f.unwrap().path()).unwrap()).collect();
        assert!(all.iter().all(|f| patterns::SOURCES.contains(&f.as_slice())));
        assert_eq!(patterns::SOURCES.len(), all.len() + 1, "and patterns.rs");
    }

    #[test]
    fn images_drawn_once_are_read_the_next_time() {
        let dir = tempfile::tempdir().unwrap();
        crate::persist::TEST_DIR.set(Some(dir.path().to_owned()));
        let source = Source::load(&Background::Pattern(Pattern::Koi)).unwrap();
        let drawn = Images { sharp: source.sharp(true), blurred: source.blurred(true) };
        let key = |p, light| stamp(&(Background::Pattern(p), light));
        let (file, koi) = (kept_dir().join("light"), key(Pattern::Koi, true));
        assert!(Images::read(&file, koi).is_none());
        drawn.write(&file, koi).unwrap();
        let read = Images::read(&file, koi).expect("kept");
        assert_eq!(drawn.all().count(), read.all().count());
        for (a, b) in drawn.all().zip(read.all()) {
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
        let p = Picture::new(60, 10, |x, _| if x < 30 { [0.; 3] } else { [1.; 3] });
        let b = p.blurred(4.);
        assert_eq!((b.w, b.h), (60, 10));
        let row: Vec<f32> = b.rgb[..60].iter().map(|c| c[0]).collect();
        assert!((row.iter().sum::<f32>() - 30.).abs() < 0.01 && row[0] < 1e-4 && row[59] > 0.999);
        // A Gaussian's share within its deviation.
        assert!((row[33] - row[26] - 0.62).abs() < 0.02, "{row:?}");
    }

    /// In every window glass over the background blurs it as far as the glass that floats does
    /// the code, or nearly.
    #[test]
    fn a_blurred_copy_is_blurred_as_far_in_any_window() {
        for wide in (860..3200).step_by(20).map(|w| w as f32) {
            let blur = BLUR * wide / WINDOWS[nearest(wide)];
            assert!((BLUR * 0.82..=BLUR * 1.22).contains(&blur), "{blur} in a window of {wide}");
        }
        for wide in WINDOWS {
            assert_eq!(BLUR * wide / WINDOWS[nearest(wide)], BLUR);
        }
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
        // An iPhone's photos, which only macOS reads.
        if cfg!(target_os = "macos") {
            let heic = dir.path().join("phone.heic");
            let made = std::process::Command::new("/usr/bin/sips").args(["-s", "format", "heic"]).arg(&photo).arg("--out").arg(&heic).output().unwrap();
            assert!(made.status.success() && heic.exists());
            assert_eq!(import(&heic), Ok("phone.jpg".into()));
        }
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
