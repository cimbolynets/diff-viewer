//! What lies behind the glass: a pattern of the app's or an image of the user's, filling the
//! window, and blurred copies of it, which are what shows through the glass that lies on it: a
//! frame then has nothing to blur. All are made off the main thread, and kept on disk for the
//! next start: some patterns take seconds of computing.
//! The light and the dark look have a background each; the user's images are toned for the look
//! they are in, so that text on the glass stays readable.

use crate::markdown::pictures;
use crate::patterns::{self, ASPECT, Clearness, Hold, Pattern, Tone};
use crate::themes::Behind;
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

    /// How clear the light look is over it.
    pub fn clearness(&self) -> Clearness {
        if let Background::Pattern(p) = self { p.clearness() } else { Clearness::USUAL }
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
const THUMB_WIDTH: usize = if cfg!(test) { 16 } else { 360 };
/// The most pixels kept of an image, either way.
const LARGEST: u32 = if cfg!(test) { 800 } else { WIDTH as u32 };
/// An image no larger than this is a tile, repeated.
const TILE: u32 = 640;

type Key = (Background, bool);

/// What is left of a picture behind code: the lightness (in OKLab) that is the furthest from the plain ground,
/// and how uneven a part of it as high as a line may be.
#[derive(Clone, Copy)]
struct Left {
    furthest: f32,
    uneven: f32,
}

const fn left(furthest: f32, uneven: f32) -> Left {
    Left { furthest, uneven }
}

/// What is left in the dark look, and in the light one by how clear that is.
struct ByLook(Left, [Left; 3]);
const MOST: ByLook = ByLook(left(0.28, 0.017), [left(0.885, 0.014), left(0.82, 0.021), left(0.79, 0.028)]);
const HALFWAY: ByLook = ByLook(left(0.27, 0.014), [left(0.895, 0.0115), left(0.83, 0.01725), left(0.8, 0.023)]);
const LEAST: ByLook = ByLook(left(0.26, 0.011), [left(0.91, 0.0075), left(0.85, 0.01125), left(0.83, 0.015)]);

impl ByLook {
    fn of(self, light: bool, by: Clearness) -> Left {
        if light { left(by.of(self.1.map(|l| l.furthest)), by.of(self.1.map(|l| l.uneven))) } else { self.0 }
    }
}

/// What is large in a picture is never fainter than this, however much there is on it.
fn faintest(light: bool, by: Clearness) -> f32 {
    if light { by.of([0.42, 0.55, 0.6]) } else { 0.42 }
}

/// The lightness of what a picture behind code fades into, and the most colour it may have.
fn plain_ground(light: bool, by: Clearness) -> (f32, f32) {
    if light { (0.995, by.of([0.05, 0.07, 0.085])) } else { (0.13, 0.055) }
}
/// How many lines of code there are in the width of a window of 1920 points, in which that is measured.
const LINES_ACROSS: usize = 91;
/// By then the app has started, and what is seen of it is drawn.
pub const STARTED: std::time::Duration = std::time::Duration::from_secs(1);

/// The background as it is drawn.
#[derive(Clone)]
pub struct Images {
    pub sharp: Arc<RenderImage>,
    /// As it shows through glass, for each of [`WINDOWS`].
    blurred: [Arc<RenderImage>; WINDOWS.len()],
    /// As it goes on behind code, in a theme where it does.
    pub mural: Option<Arc<RenderImage>>,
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
    /// What the theme makes of it.
    behind: Behind,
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

/// Where an image lies to fill the window.
pub fn cover(image: &RenderImage, window: &Window, cx: &App) -> Bounds<Pixels> {
    let pattern = cx.try_global::<Backdrop>().is_some_and(|b| b.pattern);
    cover_in(crate::ui::inside(window), image, pattern)
}

/// The same for a window that lies `inside`: a `pattern` goes from the top left, where it is made to be
/// seen, the user's images around their middle.
pub fn cover_in(inside: Bounds<Pixels>, image: &RenderImage, pattern: bool) -> Bounds<Pixels> {
    let (view, own) = (inside.size, image.size(0));
    let (w, h) = (own.width.0.max(1) as f32, own.height.0.max(1) as f32);
    let scale = (f32::from(view.width) / w).max(f32::from(view.height) / h);
    let fit = size(gpui::px(w * scale), gpui::px(h * scale));
    if pattern {
        return Bounds::new(inside.origin, fit);
    }
    Bounds::new(inside.origin + point((view.width - fit.width) / 2., (view.height - fit.height) / 2.), fit)
}

/// How windows are opened: see-through only when the desktop is the background.
pub fn window_background(b: &Background) -> WindowBackgroundAppearance {
    if *b == Background::Desktop { WindowBackgroundAppearance::Blurred } else { WindowBackgroundAppearance::Opaque }
}

/// Shows `background` in the light or the dark look, once it is drawn; what is shown stays
/// until then, unless it is for the other look: no text can be read on that. With nothing shown, its
/// blurred copy comes first, which is there soon.
pub fn follow(background: &Background, light: bool, cx: &mut App) {
    let key = (background.clone(), light);
    let behind = crate::theme::look().behind;
    let b = cx.default_global::<Backdrop>();
    if b.key.as_ref() == Some(&key) && b.behind == behind {
        return;
    }
    b.behind = behind;
    let before = b.key.replace(key.clone());
    if before.is_some_and(|k| k.1 != light) {
        put_up(None, cx);
    }
    // What is shown keeps its levels until the other is there.
    if light && shown(cx).is_none() {
        crate::theme::set_clearness(background.clearness(), cx);
    }
    let appearance = window_background(background);
    cx.defer(move |cx| {
        for w in cx.windows() {
            w.update(cx, |_, window, _| window.set_background_appearance(appearance)).ok();
        }
    });
    if *background == Background::Desktop {
        return show(&key, behind, None, cx);
    }
    cx.global_mut::<Backdrop>().drawing = true;
    let file = kept_dir().join(file_name(light, behind));
    cx.spawn(async move |cx| {
        let (wanted, at) = (key.clone(), file.clone());
        let kept = cx.background_executor().spawn(async move { Images::read(&at, stamp(&wanted), behind == Behind::Mural) });
        if let Some(images) = kept.await {
            return cx.update(|cx| show(&key, behind, Some(images), cx));
        }
        let wanted = key.0.clone();
        // None if its file is gone: plain ground.
        let source = cx.background_executor().spawn(async move { Source::load(&wanted).map(|s| (s.blurred(light, behind), s)) });
        let Some((blurred, source)) = source.await else {
            return cx.update(|cx| show(&key, behind, None, cx));
        };
        cx.update(|cx| {
            if shown(cx).is_none() {
                show(&key, behind, Some(Images { sharp: blurred[0].clone(), blurred: blurred.clone(), mural: None }), cx);
                cx.global_mut::<Backdrop>().drawing = true;
            }
        });
        let images = cx.background_executor().spawn(async move { Images { blurred, sharp: source.sharp(light, behind), mural: (behind == Behind::Mural).then(|| source.mural(light)) } }).await;
        crate::pause("backdrop").await;
        cx.update(|cx| show(&key, behind, Some(images.clone()), cx));
        let written = cx.background_executor().spawn(async move { images.write(&file, stamp(&key)) });
        if let Err(e) = written.await {
            eprintln!("dv: can't keep the background: {e}");
        }
    })
    .detach();
}

/// Puts up the images, made for what a theme has `behind`, unless something else was chosen meanwhile.
fn show(key: &Key, behind: Behind, images: Option<Images>, cx: &mut App) {
    let b = cx.default_global::<Backdrop>();
    if b.key.as_ref() != Some(key) || b.behind != behind {
        return;
    }
    b.drawing = false;
    b.pattern = matches!(key.0, Background::Pattern(_));
    put_up(images, cx);
    if key.1 {
        crate::theme::set_clearness(key.0.clearness(), cx);
    }
    cx.refresh_windows();
}

/// Has these images in the place of those there are.
fn put_up(images: Option<Images>, cx: &mut App) {
    IS_SHOWN.set(images.is_some());
    let now: Vec<_> = images.iter().flat_map(Images::all).cloned().collect();
    if let Some(old) = std::mem::replace(&mut cx.default_global::<Backdrop>().images, images) {
        for image in old.all().filter(|i| !now.iter().any(|n| Arc::ptr_eq(i, n))) {
            cx.drop_image(image.clone(), None);
        }
    }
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
        std::iter::once(&self.sharp).chain(&self.blurred).chain(&self.mural)
    }

    /// Keeps them in `file`, after the stamp.
    fn write(&self, file: &Path, stamp: u64) -> std::io::Result<()> {
        let mut out = stamp.to_le_bytes().to_vec();
        self.all().for_each(|image| put(&mut out, image));
        crate::persist::write_atomic(file, &out)
    }

    /// Those kept in `file`, if they are whole and of this stamp.
    fn read(file: &Path, stamp: u64, mural: bool) -> Option<Images> {
        let mut file = std::fs::File::open(file).ok()?;
        if number(&mut file)? != stamp {
            return None;
        }
        let sharp = next(&mut file)?;
        let blurred: Vec<_> = WINDOWS.iter().map_while(|_| next(&mut file)).collect();
        let mural = if mural { Some(next(&mut file)?) } else { None };
        Some(Images { sharp, blurred: blurred.try_into().ok()?, mural })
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

/// The name of the file the images are kept in.
fn file_name(light: bool, behind: Behind) -> String {
    let of = match behind {
        Behind::Picture => "",
        Behind::Grey => "-grey",
        Behind::Mural => "-mural",
    };
    format!("{}{of}", if light { "light" } else { "dark" })
}

/// A colour of the picture, as the theme shows it.
fn seen(behind: Behind, color: [f32; 3]) -> [f32; 3] {
    if behind == Behind::Grey { [patterns::luminance(color); 3] } else { color }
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

    /// How clear the light look is over it.
    fn clearness(&self) -> Clearness {
        if let Source::Pattern(p) = self { p.clearness() } else { Clearness::USUAL }
    }

    /// The background `w` pixels wide, as `make` makes it of its size and its pixels.
    fn paint<T>(&self, w: usize, light: bool, make: impl FnOnce(usize, usize, &(dyn Fn(usize, usize) -> [f32; 3] + Sync)) -> T) -> T {
        match self {
            Source::Pattern(p) => {
                make(w, (w as f32 / ASPECT) as usize, &pixels(*p, w))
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
    fn sharp(&self, light: bool, behind: Behind) -> Arc<RenderImage> {
        self.paint(WIDTH, light, |w, h, at| image_of(w, h, |x, y| seen(behind, at(x, y))))
    }

    /// As it is behind code.
    fn mural(&self, light: bool) -> Arc<RenderImage> {
        self.behind_code(WIDTH / 2, light).image()
    }

    /// What is left of it behind code, by eye: less of a dark one with much light in it, and of a light one
    /// with a deep color or with much that is as small as words.
    fn left(&self, light: bool) -> Left {
        use Pattern::*;
        let left = match self {
            Source::Pattern(Stars | Alpine | Summit | Beacon | Koi) => LEAST,
            Source::Pattern(Abyss | Tides | Gilt | Mist | Blossom | Birch | Harvest | Mesa | Atlas | Orrery) | Source::Image(..) => HALFWAY,
            Source::Pattern(_) => MOST,
        };
        left.of(light, self.clearness())
    }

    /// That `w` pixels wide: a little soft, and its lightness in a band so narrow that text on any of it
    /// can be read as on plain ground. What is uneven within a line of code draws the eye from the text,
    /// so the more of that a part has, the nearer that part is to the plain ground.
    fn behind_code(&self, w: usize, light: bool) -> Picture {
        self.calm(self.draw(w, light).encoded(), light)
    }

    /// The same of it drawn already, its colors as a screen has them.
    fn calm(&self, drawn: Picture, light: bool) -> Picture {
        let drawn = drawn.blurred(1.6 * drawn.w as f32 / 1280.);
        let left = self.left(light);
        let (ground, chroma) = plain_ground(light, self.clearness());
        let (from, to) = (ground.min(left.furthest), ground.max(left.furthest));
        // Its own darkest and lightest, but for a few odd points.
        let mut all: Vec<f32> = drawn.rgb.iter().step_by(97).map(|c| patterns::to_lab(c.map(patterns::to_linear))[0]).collect();
        all.sort_unstable_by(f32::total_cmp);
        let end = |share: f32| all[((all.len() - 1) as f32 * share) as usize];
        let (low, high) = (end(0.03), end(0.97).max(end(0.03) + 0.05));
        let mut lab = drawn;
        rows(&mut lab.rgb, lab.w, |_, row| {
            for c in row {
                let [l, a, b] = patterns::to_lab(c.map(patterns::to_linear));
                let held = (chroma / a.hypot(b).max(1e-4)).min(1.);
                *c = [from + (to - from) * ((l - low) / (high - low)).clamp(0., 1.), a * held, b * held];
            }
        });
        lab.calmed(left.uneven, faintest(light, self.clearness()), ground)
    }

    /// A small picture of it.
    fn thumb(&self, light: bool) -> Arc<RenderImage> {
        self.paint(THUMB_WIDTH, light, |w, h, at| image_of(w, h, at))
    }

    /// The copies glass shows.
    fn blurred(&self, light: bool, behind: Behind) -> [Arc<RenderImage>; WINDOWS.len()] {
        let drawn = self.paint(BLURRED_WIDTH, light, |w, h, at| Picture::new(w, h, |x, y| seen(behind, at(x, y)))).encoded();
        let hold = Hold::clear(light, self.clearness());
        WINDOWS.map(|wide| drawn.behind_glass(wide, hold, light).image())
    }
}

/// A colour in OKLab, so much nearer to a `ground` of this lightness the lower its `strength`; in linear RGB.
fn fainter([l, a, b]: [f32; 3], strength: f32, ground: f32) -> [f32; 3] {
    let color = strength.sqrt();
    patterns::linear([ground + (l - ground) * strength, a * color, b * color])
}

/// The pixels of a pattern, `w` of them across, in linear RGB.
fn pixels(p: Pattern, w: usize) -> impl Fn(usize, usize) -> [f32; 3] + Sync {
    let (painter, e) = (p.painter(), ASPECT / w as f32);
    move |x, y| patterns::linear(painter.at((x as f32 + 0.5) * e, (y as f32 + 0.5) * e, e))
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
    fn behind_glass(&self, wide: f32, hold: Hold, light: bool) -> Picture {
        let mut p = self.blurred(BLUR * self.w as f32 / wide);
        p.rgb.iter_mut().for_each(|c| *c = hold.of(c.map(patterns::to_linear), light));
        p
    }

    /// Itself (in OKLab) over a `ground` of this lightness, in linear RGB: each part so faint that it is no
    /// more than `most` uneven there. What is as small as letters goes first, large shapes stay longer: they
    /// are never fainter than `faintest`.
    fn calmed(&self, most: f32, faintest: f32, ground: f32) -> Picture {
        let n = (self.w / LINES_ACROSS).max(2);
        let large = self.blurred(n as f32 * 1.2);
        let (w, h) = (self.w.div_ceil(n), self.h.div_ceil(n));
        let squares = Picture::new(w, h, |x, y| {
            let (rows, columns) = (y * n..((y + 1) * n).min(self.h), x * n..((x + 1) * n).min(self.w));
            let count = (rows.len() * columns.len()) as f32;
            let small = rows.flat_map(|y| columns.clone().map(move |x| y * self.w + x)).map(|i| (self.rgb[i][0] - large.rgb[i][0]).powi(2));
            [(small.sum::<f32>() / count).sqrt(); 3]
        });
        // By the busiest near by, for a word not to start on a calm part and end on a busy one.
        let around = |at: usize, end: usize| at.saturating_sub(1)..(at + 2).min(end);
        let uneven = Picture::new(w, h, |x, y| [around(y, h).flat_map(|y| around(x, w).map(move |x| y * w + x)).map(|i| squares.rgb[i][0]).fold(0., f32::max); 3]).blurred(1.5);
        Picture::new(self.w, self.h, |x, y| {
            let middle = |v: usize| (v as f32 + 0.5) / n as f32 - 0.5;
            let share = (most / uneven.between(middle(x), middle(y)).max(1e-4)).min(1.);
            let (own, large) = (self.rgb[y * self.w + x], large.rgb[y * self.w + x]);
            let kept = std::array::from_fn(|i| large[i] + (own[i] - large[i]) * share);
            fainter(kept, share.sqrt().max(faintest), ground)
        })
    }

    /// Its first channel at a place between pixels.
    fn between(&self, x: f32, y: f32) -> f32 {
        let (x, y) = (x.clamp(0., (self.w - 1) as f32), y.clamp(0., (self.h - 1) as f32));
        let (left, top) = (x as usize, y as usize);
        let at = |x: usize, y: usize| self.rgb[y.min(self.h - 1) * self.w + x.min(self.w - 1)][0];
        let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let row = |y: usize| mix(at(left, y), at(left + 1, y), x - left as f32);
        mix(row(top), row(top + 1), y - top as f32)
    }

    /// How much the lightness of a picture in OKLab varies within squares as high as a line of code.
    #[cfg(test)]
    fn uneven(&self) -> f32 {
        let n = (self.w / LINES_ACROSS).max(2);
        let squares = (0..self.h / n).flat_map(|y| (0..self.w / n).map(move |x| (x * n, y * n)));
        let (mut all, mut count) = (0., 0);
        for (x, y) in squares {
            let (mut sum, mut of_squares) = (0., 0.);
            for l in (0..n * n).map(|i| self.rgb[(y + i / n) * self.w + x + i % n][0]) {
                sum += l;
                of_squares += l * l;
            }
            let many = (n * n) as f32;
            all += (of_squares / many - (sum / many).powi(2)).max(0.);
            count += 1;
        }
        (all / count.max(1) as f32).sqrt()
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
    let by = p.map_or(Clearness::USUAL, Pattern::clearness);
    let p = drawn.encoded().behind_glass(WINDOWS[3], Hold::clear(light, by), light);
    let by_light = |a: &&[f32; 3], b: &&[f32; 3]| patterns::luminance(**a).total_cmp(&patterns::luminance(**b));
    [p.rgb.iter().min_by(by_light), p.rgb.iter().max_by(by_light)].map(|c| patterns::hex(*c.unwrap()))
}

/// The darkest and the lightest (in OKLab) that any picture is behind code, and its most colour.
#[cfg(test)]
pub fn behind_code(light: bool, by: Clearness) -> (f32, f32, f32) {
    let (furthest, (ground, chroma)) = (MOST.of(light, by).furthest, plain_ground(light, by));
    (ground.min(furthest), ground.max(furthest), chroma)
}

/// A place of a background by itself, as it is behind clear glass, and behind code: `0xRRGGBB`.
#[cfg(test)]
pub struct Place {
    pub sharp: u32,
    pub glass: u32,
    pub page: u32,
}

/// Places all over each pattern for a look: where the panels are in a window of 1920 by 972, and where code is.
#[cfg(test)]
pub fn places(light: bool, behind: Behind) -> Vec<(Pattern, [Vec<Place>; 2])> {
    const W: usize = 240;
    static DRAWN: [std::sync::OnceLock<Vec<Picture>>; 2] = [const { std::sync::OnceLock::new() }; 2];
    let patterns = Background::patterns(light);
    let drawn = DRAWN[usize::from(light)].get_or_init(|| patterns.iter().map(|&p| Source::Pattern(p).draw(W, light)).collect());
    let of = |(&p, drawn): (&Pattern, &Picture)| {
        let page = Source::Pattern(p).calm(drawn.clone().encoded(), light);
        let sharp = Picture::new(drawn.w, drawn.h, |x, y| seen(behind, drawn.rgb[y * W + x]));
        let glass = sharp.clone().encoded().behind_glass(WINDOWS[2], Hold::clear(light, p.clearness()), light);
        let within = |left: usize, right: usize, top: usize| {
            let (rows, columns) = ((W * top / 1920..W * 930 / 1920).step_by(2), (W * left / 1920..W * right / 1920).step_by(3));
            let all = rows.flat_map(|y| columns.clone().map(move |x| y * W + x));
            all.map(|i| Place { sharp: patterns::hex(sharp.rgb[i]), glass: patterns::hex(glass.rgb[i]), page: patterns::hex(page.rgb[i]) }).collect()
        };
        (p, [within(9, 575, 57), within(585, 1887, 103)])
    };
    patterns.iter().zip(drawn).map(of).collect()
}

/// Puts up a background that is `at` (linear RGB) of a place in it, both ways from 0 to 1.
#[cfg(test)]
pub fn show_test(at: impl Fn(f32, f32) -> [f32; 3] + Sync, light: bool, cx: &mut App) {
    let drawn = Picture::new(WINDOWS[0] as usize, 540, |x, y| at((x as f32 + 0.5) / WINDOWS[0], (y as f32 + 0.5) / 540.));
    let sharp = drawn.image();
    let drawn = drawn.encoded();
    // Behind code: anything that is neither of these.
    let mural = (crate::theme::look().behind == Behind::Mural).then(|| image_of(drawn.w, drawn.h, |x, y| drawn.rgb[(drawn.h - 1 - y) * drawn.w + x]));
    let hold = Hold::clear(light, Clearness::USUAL);
    let images = Images { sharp, blurred: WINDOWS.map(|wide| drawn.behind_glass(wide, hold, light).image()), mural };
    cx.set_global(Backdrop { images: Some(images), ..Default::default() });
}

/// Puts up a background that is one gray everywhere, without the noise that a picture has: these are it as it is,
/// through glass, and behind code.
#[cfg(test)]
pub fn show_plain([sharp, glass, code]: [u8; 3], cx: &mut App) {
    // As large as others are: an image stretched far is darker at its edges.
    let plain = |v: u8| render(RgbaImage::from_pixel(960, 540, image::Rgba([v, v, v, 255])));
    let mural = (crate::theme::look().behind == Behind::Mural).then(|| plain(code));
    cx.set_global(Backdrop { images: Some(Images { sharp: plain(sharp), blurred: WINDOWS.map(|_| plain(glass)), mural }), ..Default::default() });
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
            for blurred in source.blurred(light, Behind::Picture) {
                assert_eq!(blurred.size(0).width.0, BLURRED_WIDTH as i32, "upright after blurring");
                assert!(bytes(&blurred).chunks(4).all(|c| c[3] == 255));
            }
            let here = Background::Pattern(p);
            assert_eq!((here.clone().fitting(light), here.fitting(!light)), (Background::Pattern(p), Background::default_for(!light)));
        }
    }

    /// The lightness of a picture, as far as it goes but for a few odd points, and how uneven it is.
    fn behind_code(source: &Source, light: bool) -> (f32, f32) {
        let mut p = source.behind_code(640, light);
        p.rgb.iter_mut().for_each(|c| *c = patterns::to_lab(*c));
        let mut all: Vec<f32> = p.rgb.iter().map(|c| c[0]).collect();
        all.sort_unstable_by(f32::total_cmp);
        (all[all.len() * 97 / 100] - all[all.len() * 3 / 100], p.uneven())
    }

    /// And still to be seen there.
    #[test]
    fn code_is_on_an_even_ground_over_every_pattern() {
        for (p, light) in Pattern::DARK.map(|p| (p, false)).into_iter().chain(Pattern::LIGHT.map(|p| (p, true))) {
            let source = Source::Pattern(p);
            let band = super::behind_code(light, p.clearness());
            let (range, uneven) = behind_code(&source, light);
            // Colors a screen doesn't have are off a little.
            assert!(uneven < source.left(light).uneven * 1.03, "{p:?}: {uneven}");
            assert!(range > 0.25 * (band.1 - band.0), "{p:?}: {range}");
        }
    }

    /// Of the same lightest and darkest, the one with lines as high as the code's is the fainter.
    #[test]
    fn an_image_is_fainter_behind_code_the_busier_it_is() {
        let image = |at: fn(u32) -> u32| Source::Image(RgbaImage::from_fn(640, 400, |_, y| image::Rgba([at(y) as u8, at(y) as u8, at(y) as u8, 255])), false);
        for light in [false, true] {
            let Left { furthest, uneven } = HALFWAY.of(light, Clearness::USUAL);
            let band = (plain_ground(light, Clearness::USUAL).0 - furthest).abs();
            let (calm, busy) = (behind_code(&image(|y| y * 255 / 399), light), behind_code(&image(|y| if y / 4 % 2 == 0 { 0 } else { 255 }), light));
            assert!((calm.0 - 0.94 * band).abs() < 0.03, "{light}: {calm:?} is as it was");
            assert!(busy.0 < 0.5 * calm.0 && busy.1 < uneven * 1.01, "{light}: {busy:?} of {calm:?}");
        }
    }

    /// The contrast of a picture with itself within a word of eight letters, but for a few odd places, in the
    /// part of a window of 1920 by 972 where code is.
    fn behind_a_word(picture: &Picture) -> f32 {
        let points = |v: usize| v * picture.w / 1920;
        let (w, h) = (points(77), points(27));
        let mut all = Vec::new();
        for (x, y) in (points(110)..points(930) - h).step_by(h / 2).flat_map(|y| (points(300)..points(1880) - w).step_by(w / 4).map(move |x| (x, y))) {
            let light = (y..y + h).flat_map(|y| (x..x + w).map(move |x| y * picture.w + x)).map(|i| patterns::luminance(picture.rgb[i]));
            let (low, high) = light.fold((f32::MAX, 0f32), |(low, high), l| (low.min(l), high.max(l)));
            all.push((high + 0.05) / (low + 0.05));
        }
        all.sort_unstable_by(f32::total_cmp);
        all[all.len() * 95 / 100]
    }

    #[test]
    fn no_pattern_has_much_contrast_of_its_own_behind_a_word() {
        for (p, light) in Pattern::DARK.map(|p| (p, false)).into_iter().chain(Pattern::LIGHT.map(|p| (p, true))) {
            let source = Source::Pattern(p);
            // As uneven in lightness, a light picture has more contrast than a dark one.
            let steep = if light { 8.5 } else { 6.5 };
            let (got, most) = (behind_a_word(&source.behind_code(960, light)), 1.06 + steep * source.left(light).uneven);
            assert!(got < most, "{p:?}: {got}, not {most}");
        }
    }

    /// Where a busy part meets a calm one, the calm one is as it is without the other.
    #[test]
    fn only_the_busy_part_of_a_picture_is_fainter() {
        let image = |busy: bool, light: bool| {
            let at = move |x: u32, y: u32| if busy && x >= 320 { (y / 4 % 2 * 255) as u8 } else { (y * 255 / 399) as u8 };
            Source::Image(RgbaImage::from_fn(640, 400, |x, y| image::Rgba([at(x, y), at(x, y), at(x, y), 255])), false).behind_code(640, light)
        };
        let range = |p: &Picture, x: usize| {
            let column = (0..p.h).map(|y| patterns::to_lab(p.rgb[y * p.w + x])[0]);
            let (low, high) = column.fold((1f32, 0f32), |(low, high), l| (low.min(l), high.max(l)));
            high - low
        };
        for light in [false, true] {
            let (calm, half) = (image(false, light), image(true, light));
            assert!((range(&calm, 100) - range(&half, 100)).abs() < 0.01, "{light}: {} and {}", range(&calm, 100), range(&half, 100));
            assert!(range(&half, 540) < 0.6 * range(&calm, 540), "{light}: {} of {}", range(&half, 540), range(&calm, 540));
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
        let drawn = Images { sharp: source.sharp(true, Behind::Picture), blurred: source.blurred(true, Behind::Picture), mural: None };
        let key = |p, light| stamp(&(Background::Pattern(p), light));
        let (file, koi) = (kept_dir().join("light"), key(Pattern::Koi, true));
        assert!(Images::read(&file, koi, false).is_none());
        drawn.write(&file, koi).unwrap();
        let read = Images::read(&file, koi, false).expect("kept");
        assert_eq!(drawn.all().count(), read.all().count());
        for (a, b) in drawn.all().zip(read.all()) {
            assert_eq!((a.size(0), bytes(a)), (b.size(0), bytes(b)));
        }
        for other in [key(Pattern::Koi, false), key(Pattern::Mist, true)] {
            assert!(Images::read(&file, other, false).is_none(), "another's");
        }
        // One cut short, as by a full disk.
        let all = std::fs::read(&file).unwrap();
        std::fs::write(&file, &all[..all.len() - 1]).unwrap();
        assert!(Images::read(&file, koi, false).is_none());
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
