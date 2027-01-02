//! The backgrounds that come with the app, drawn by functions of the position: no image
//! files, and sharp at any size. Some are made for the dark look and some for the light one:
//! what lies behind dark glass has to be dark itself.
//!
//! The diff covers most of the window, so a background is made for what is left: the top bar,
//! where it shows as it is (the first 0.08 to 0.1 of its height), and the panels on the left,
//! where it shows through glass. What there is to see stands in the one and runs down the
//! other; the top left corner is always the window's.

use serde::{Deserialize, Serialize};

/// Each in a file of its own, after the files they share.
macro_rules! pictures {
    ({ $($shared:ident in $file:literal),* $(,)? } $($name:ident: $module:ident in $path:literal),* $(,)?) => {
        $(#[path = $file] mod $shared;)*
        $(#[path = $path] mod $module;)*
        /// All the code that draws.
        pub const SOURCES: &[&[u8]] = &[include_bytes!("patterns.rs"), $(include_bytes!($file),)* $(include_bytes!($path)),*];

        impl Pattern {
            const fn picture(self) -> Picture {
                match self {
                    $(Pattern::$name => Picture { palette: $module::PALETTE, draw: $module::draw, at: $module::at }),*
                }
            }
        }
    };
}

#[derive(Clone, Copy)]
struct Picture {
    /// What it is drawn with, `0xRRGGBB`.
    palette: &'static [u32],
    /// What lies on it, in units of a thousandth of its height.
    draw: fn(&[Lab]) -> scene::Scene,
    /// The colour at a point, in the same units.
    at: fn(&scene::Scene, &[Lab], f32, f32, f32) -> Lab,
}

pictures! {
    {
        flora in "patterns/flora.rs",
        land in "patterns/land.rs",
        scene in "patterns/scene.rs",
    }
    Abyss: abyss in "patterns/abyss.rs",
    Alpine: alpine in "patterns/alpine.rs",
    Atlas: atlas in "patterns/atlas.rs",
    Aurora: aurora in "patterns/aurora.rs",
    Beacon: beacon in "patterns/beacon.rs",
    Birch: birch in "patterns/birch.rs",
    Blossom: blossom in "patterns/blossom.rs",
    Canopy: canopy in "patterns/canopy.rs",
    Citrus: citrus in "patterns/citrus.rs",
    Crossing: crossing in "patterns/crossing.rs",
    Eclipse: eclipse in "patterns/eclipse.rs",
    Gilt: gilt in "patterns/gilt.rs",
    Harvest: harvest in "patterns/harvest.rs",
    Koi: koi in "patterns/koi.rs",
    Lanterns: lanterns in "patterns/lanterns.rs",
    Lotus: lotus in "patterns/lotus.rs",
    Mesa: mesa in "patterns/mesa.rs",
    Mist: mist in "patterns/mist.rs",
    Orrery: orrery in "patterns/orrery.rs",
    Sakura: sakura in "patterns/sakura.rs",
    Skyline: skyline in "patterns/skyline.rs",
    Snowfall: snowfall in "patterns/snowfall.rs",
    Solstice: solstice in "patterns/solstice.rs",
    Stars: stars in "patterns/stars.rs",
    Summit: summit in "patterns/summit.rs",
    Tides: tides in "patterns/tides.rs",
    Wisteria: wisteria in "patterns/wisteria.rs",
}

/// A colour in OKLab (lightness, green to red, blue to yellow), where mixing two goes
/// through no grey.
pub type Lab = [f32; 3];

/// A background, as `settings.json` names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pattern {
    // Dark.
    Stars,
    Aurora,
    Skyline,
    Lanterns,
    Abyss,
    Tides,
    Solstice,
    Alpine,
    Summit,
    Beacon,
    Sakura,
    Eclipse,
    Lotus,
    Crossing,
    Gilt,
    // Light.
    Mist,
    Koi,
    Blossom,
    Wisteria,
    Canopy,
    Birch,
    Harvest,
    Mesa,
    Atlas,
    Orrery,
    Citrus,
    Snowfall,
}

/// Width of a background over its height.
pub const ASPECT: f32 = 1.6;

impl Pattern {
    pub const DARK: [Pattern; 15] = [
        Pattern::Stars,
        Pattern::Aurora,
        Pattern::Skyline,
        Pattern::Lanterns,
        Pattern::Abyss,
        Pattern::Tides,
        Pattern::Solstice,
        Pattern::Alpine,
        Pattern::Summit,
        Pattern::Beacon,
        Pattern::Sakura,
        Pattern::Eclipse,
        Pattern::Lotus,
        Pattern::Crossing,
        Pattern::Gilt,
    ];
    pub const LIGHT: [Pattern; 12] = [
        Pattern::Mist,
        Pattern::Koi,
        Pattern::Blossom,
        Pattern::Wisteria,
        Pattern::Canopy,
        Pattern::Birch,
        Pattern::Harvest,
        Pattern::Mesa,
        Pattern::Atlas,
        Pattern::Orrery,
        Pattern::Citrus,
        Pattern::Snowfall,
    ];

    /// How clear the light look is over it, by eye.
    pub fn clearness(self) -> Clearness {
        match self {
            Pattern::Mist | Pattern::Atlas => Clearness(0.),
            Pattern::Orrery => Clearness(0.5),
            Pattern::Wisteria => Clearness(2.),
            _ => Clearness::USUAL,
        }
    }

    pub fn painter(self) -> Painter {
        let picture = self.picture();
        let c: Vec<_> = picture.palette.iter().map(|&c| lab(c)).collect();
        let mut scene = (picture.draw)(&c);
        scene.index();
        Painter { c, picture, scene }
    }
}

/// Where the lightness of the user's image, from 0 to 1, goes, and how much colour stays:
/// what the glass, and the text on it, can lie on.
#[derive(Clone, Copy)]
pub struct Tone {
    from: f32,
    to: f32,
    chroma: f32,
}

impl Tone {
    pub fn image(light: bool) -> Tone {
        if light { Tone { from: 0.62, to: 0.98, chroma: 0.75 } } else { Tone { from: 0.03, to: 0.42, chroma: 0.8 } }
    }

    pub fn fit(&self, [l, a, b]: Lab) -> Lab {
        [self.from + (self.to - self.from) * l, a * self.chroma, b * self.chroma]
    }
}

/// How clear the light look is over a background: how little white lies over it, in glass and behind code. All
/// that covers the background there follows from it, and so does how dark words and marks are, which have to
/// be told on less white.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clearness(f32);

impl Clearness {
    /// Over most backgrounds: glass is then about as clear as in the dark look.
    pub const USUAL: Clearness = Clearness(1.);

    /// A level, by what it is where the light look is the least clear, where it is as usual, and where it is
    /// the clearest.
    pub fn of(self, [least, usual, most]: [f32; 3]) -> f32 {
        if self.0 < 1. { least + (usual - least) * self.0 } else { usual + (most - usual) * (self.0 - 1.) }
    }
}

/// How glass holds back the light behind it, so that text on it can be read: the bright in the
/// dark look and the dark, counted from white, in the light one. Luminance is as it is up to
/// `knee`, and comes near to `most` but never passes it.
#[derive(Clone, Copy)]
pub struct Hold {
    pub knee: f32,
    pub most: f32,
}

impl Hold {
    /// Of glass with little on it, which can be read on more: panels and controls.
    pub fn clear(light: bool, by: Clearness) -> Hold {
        if light { Hold { knee: by.of([0.45, 0.45, 0.48]), most: by.of([0.7, 0.7, 0.74]) } } else { Hold { knee: 0.05, most: 0.135 } }
    }

    /// Of dialogs and menus: more, as there is much small text on them, and any behind.
    pub fn regular(light: bool, by: Clearness) -> Hold {
        if light { Hold { knee: by.of([0.2, 0.25, 0.28]), most: by.of([0.45, 0.52, 0.56]) } } else { Hold { knee: 0.02, most: 0.05 } }
    }

    /// What is seen of `rgb` (linear); the shader of the live blur does the same.
    pub fn of(self, rgb: [f32; 3], light: bool) -> [f32; 3] {
        let rgb = if light { rgb.map(|v| 1. - v) } else { rgb };
        let y = luminance(rgb);
        let k = if y <= self.knee { 1. } else { (self.knee + (self.most - self.knee) * (1. - (-(y - self.knee) / (self.most - self.knee)).exp())) / y };
        rgb.map(|v| (if light { 1. - v * k } else { v * k }).clamp(0., 1.))
    }
}

pub fn luminance([r, g, b]: [f32; 3]) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Draws a pattern.
pub struct Painter {
    c: Vec<Lab>,
    picture: Picture,
    scene: scene::Scene,
}

impl Painter {
    /// The colour at `x` (0 to [`ASPECT`]) and `y` (0 to 1, down); `e` is the size of a pixel
    /// there, which edges are softened over.
    pub fn at(&self, x: f32, y: f32, e: f32) -> Lab {
        (self.picture.at)(&self.scene, &self.c, 1000. * x, 1000. * y, 1000. * e)
    }
}

const TAU: f32 = std::f32::consts::TAU;

// ---- shapes ---------------------------------------------------------------------------

/// 1 at a point, fading out over about `r`.
fn glow(x: f32, y: f32, cx: f32, cy: f32, r: f32) -> f32 {
    (-1.6 * ((x - cx).powi(2) + (y - cy).powi(2)) / (r * r)).exp()
}

/// How far a point is from the line between two others, and where along it (0 to 1).
fn segment(x: f32, y: f32, a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    let (bx, by) = (b.0 - a.0, b.1 - a.1);
    let t = (((x - a.0) * bx + (y - a.1) * by) / (bx * bx + by * by)).clamp(0., 1.);
    (((x - a.0 - t * bx).powi(2) + (y - a.1 - t * by).powi(2)).sqrt(), t)
}

/// One point in each square of a grid `s` wide, those near enough to matter: its number and
/// the way from it.
fn scattered(x: f32, y: f32, s: f32, seed: i32) -> impl Iterator<Item = (i32, f32, f32)> {
    let (i0, j0) = ((x / s).floor() as i32, (y / s).floor() as i32);
    (-1..=1).flat_map(move |dj| (-1..=1).map(move |di| (i0 + di, j0 + dj))).map(move |(i, j)| {
        let id = i * 7_919 + j * 104_729 + seed * 1_299_709;
        (id, x - (i as f32 + hash(id, 11)) * s, y - (j as f32 + hash(id, 12)) * s)
    })
}

/// Stars over `sky`, most of them faint.
fn stars(sky: Lab, cold: Lab, warm: Lab, x: f32, y: f32, e: f32, many: f32) -> Lab {
    (0..3).fold(sky, |col, layer| {
        let s = [0.018, 0.034, 0.11][layer as usize];
        scattered(x, y, s, 90 + layer).fold(col, |col, (id, dx, dy)| {
            if hash(id, 1) > 0.42 * many {
                return col;
            }
            let own = [0.0006, 0.0009, 0.0015][layer as usize] * (0.7 + 0.8 * hash(id, 2));
            // Never smaller than a pixel, but no brighter for it.
            let r = own.max(e * 0.6);
            let d = (dx * dx + dy * dy) / (r * r);
            let light = [0.35, 0.6, 0.95][layer as usize] * (0.35 + 0.65 * hash(id, 3)) * (own / r).powi(2);
            let hue = if hash(id, 4) < 0.25 { warm } else { cold };
            mix(col, hue, (light * ((-d).exp() + 0.10 * (-d / 14.).exp())).min(1.))
        })
    })
}

/// The cell of scattered points around a point: its number, how far its border is, and its
/// middle.
fn chip(x: f32, y: f32, size: f32) -> (i32, f32, f32, f32) {
    let (i0, j0) = ((x / size).floor() as i32, (y / size).floor() as i32);
    let spot = |i: i32, j: i32| {
        let id = i * 7_919 + j * 104_729;
        (id, (i as f32 + hash(id, 11)) * size, (j as f32 + hash(id, 12)) * size)
    };
    let cells = || (j0 - 2..=j0 + 2).flat_map(move |j| (i0 - 2..=i0 + 2).map(move |i| spot(i, j)));
    let d2 = |s: &(i32, f32, f32)| (x - s.1).powi(2) + (y - s.2).powi(2);
    let near = cells().min_by(|a, b| d2(a).total_cmp(&d2(b))).unwrap_or((0, x, y));
    let edge = cells()
        .filter(|s| s.0 != near.0)
        .map(|s| {
            // To the line halfway between the two points.
            let (nx, ny) = (s.1 - near.1, s.2 - near.2);
            let len = (nx * nx + ny * ny).sqrt().max(1e-6);
            (((near.1 + s.1) / 2. - x) * nx + ((near.2 + s.2) / 2. - y) * ny) / len
        })
        .fold(f32::MAX, f32::min);
    (near.0, edge, x - near.1, y - near.2)
}

// ---- noise ----------------------------------------------------------------------------

/// 0 to 1, the same for the same numbers.
pub fn hash(a: i32, b: i32) -> f32 {
    let mut h = (a as u32).wrapping_mul(0x9e37_79b1) ^ (b as u32).wrapping_mul(0x85eb_ca77);
    h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

/// Soft patches of pigment. Interpolating values keeps the full range of the hash.
fn wash(x: f32, y: f32) -> f32 {
    let (a, b) = (x.floor() as i32, y.floor() as i32);
    let (u, v) = (smooth(0., 1., x - a as f32), smooth(0., 1., y - b as f32));
    let row = |j| hash(a, j) * (1. - u) + hash(a + 1, j) * u;
    row(b) * (1. - v) + row(b + 1) * v
}

fn grain(color: Lab, x: f32, y: f32, amount: f32) -> Lab {
    lift(color, (hash((x * 2.) as i32, (y * 2.) as i32) - 0.5) * amount)
}

/// Smooth noise from 0 to 1, with features one unit wide.
fn noise(x: f32, y: f32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let ease = |t: f32| t * t * t * (t * (t * 6. - 15.) + 10.);
    let (u, v) = (ease(fx), ease(fy));
    let at = |dx: i32, dy: i32| {
        // A slope at each corner, not a value: no blocks show.
        let a = hash(ix as i32 + dx, iy as i32 + dy) * TAU;
        a.cos() * (fx - dx as f32) + a.sin() * (fy - dy as f32)
    };
    let n = (at(0, 0) * (1. - u) + at(1, 0) * u) * (1. - v) + (at(0, 1) * (1. - u) + at(1, 1) * u) * v;
    (n * 0.75 + 0.5).clamp(0., 1.)
}

/// Noise with finer noise on it.
fn fbm(x: f32, y: f32) -> f32 {
    0.62 * noise(x, y) + 0.27 * noise(x * 2.1 + 13., y * 2.1 + 7.) + 0.11 * noise(x * 4.3 + 29., y * 4.3 + 31.)
}

/// 0 at `a`, 1 at `b` (either way round), eased.
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

// ---- colours --------------------------------------------------------------------------

fn mix(a: Lab, b: Lab, t: f32) -> Lab {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// Lighter, or darker.
fn lift(c: Lab, by: f32) -> Lab {
    [(c[0] + by).clamp(0., 1.), c[1], c[2]]
}

/// An sRGB channel (0 to 1) as light.
pub fn to_linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

pub fn from_linear(v: f32) -> f32 {
    if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1. / 2.4) - 0.055 }
}

/// `0xRRGGBB` of a color in linear RGB.
#[cfg(test)]
pub fn hex(rgb: [f32; 3]) -> u32 {
    rgb.iter().fold(0, |hex, &v| (hex << 8) | (from_linear(v) * 255.) as u32)
}

fn lab(hex: u32) -> Lab {
    to_lab([16, 8, 0].map(|s| to_linear(((hex >> s) & 0xff) as f32 / 255.)))
}

/// From linear RGB.
pub fn to_lab([r, g, b]: [f32; 3]) -> Lab {
    let l = (0.412_221_47 * r + 0.536_332_5 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

pub fn linear([l, a, b]: Lab) -> [f32; 3] {
    let k = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        (4.076_741_7 * k - 3.307_711_6 * m + 0.230_969_94 * s).clamp(0., 1.),
        (-1.268_438 * k + 2.609_757_4 * m - 0.341_319_4 * s).clamp(0., 1.),
        (-0.004_196_086_3 * k - 0.703_418_6 * m + 1.707_614_7 * s).clamp(0., 1.),
    ]
}
