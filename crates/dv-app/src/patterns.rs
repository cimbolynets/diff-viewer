//! The backgrounds that come with the app, drawn by functions of the position: no image
//! files, and sharp at any size. Some are made for the dark look and some for the light one:
//! what lies behind dark glass has to be dark itself.
//!
//! The diff covers most of the window, so a background is made for what is left: the top bar,
//! where it shows as it is (the first 0.08 to 0.1 of its height), and the panels on the left,
//! where it shows through glass. What there is to see stands in the one and runs down the
//! other; the top left corner is always the window's.

use serde::{Deserialize, Serialize};

/// A colour in OKLab (lightness, green to red, blue to yellow), where mixing two goes
/// through no grey.
pub type Lab = [f32; 3];

/// A background, as `settings.json` names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pattern {
    // Dark.
    Midnight,
    Stars,
    Aurora,
    Peaks,
    Eclipse,
    Skyline,
    Lanterns,
    Abyss,
    Embers,
    Rain,
    Bamboo,
    Smoke,
    Kintsugi,
    // Light.
    Paper,
    Silk,
    Marble,
    Clouds,
    Mist,
    Blossom,
    Birch,
    Balloons,
    Canopy,
    Watercolour,
    Shapes,
    Scales,
    Halftone,
}

/// Width of a background over its height.
pub const ASPECT: f32 = 1.6;

impl Pattern {
    pub const DARK: [Pattern; 13] = [
        Pattern::Midnight,
        Pattern::Stars,
        Pattern::Aurora,
        Pattern::Peaks,
        Pattern::Eclipse,
        Pattern::Skyline,
        Pattern::Lanterns,
        Pattern::Abyss,
        Pattern::Embers,
        Pattern::Rain,
        Pattern::Bamboo,
        Pattern::Smoke,
        Pattern::Kintsugi,
    ];
    pub const LIGHT: [Pattern; 13] = [
        Pattern::Paper,
        Pattern::Silk,
        Pattern::Marble,
        Pattern::Clouds,
        Pattern::Mist,
        Pattern::Blossom,
        Pattern::Birch,
        Pattern::Balloons,
        Pattern::Canopy,
        Pattern::Watercolour,
        Pattern::Shapes,
        Pattern::Scales,
        Pattern::Halftone,
    ];

    /// What it is drawn with, `0xRRGGBB`.
    const fn palette(self) -> &'static [u32] {
        match self {
            Pattern::Midnight => &[0x06080e, 0x24397c, 0x43246e, 0x0d2430],
            Pattern::Stars => &[0x04050a, 0x0a0d18, 0x2b3a78, 0x5a3878, 0xdfe6ff, 0xffd9b0],
            Pattern::Aurora => &[0x03060d, 0x071019, 0x3fd69a, 0x1f9aa0, 0x6a49b8, 0xcfe0f2],
            Pattern::Peaks => &[0x080d1e, 0x2b3560, 0x1f2848, 0x04060b, 0xe9e6d8],
            Pattern::Eclipse => &[0x050306, 0x1a0b14, 0x4a1640, 0xc0521f, 0xffe3b0],
            Pattern::Skyline => &[0x070818, 0x3a2348, 0x191a33, 0x0a0b16, 0xffc46b, 0x8fc4ff],
            Pattern::Lanterns => &[0x07060c, 0x140d16, 0xffb04a, 0xe8562a, 0xfff0c8, 0x6a5540],
            Pattern::Abyss => &[0x01070d, 0x043039, 0x1f9a97, 0x9af0dc],
            Pattern::Embers => &[0x080405, 0x3a0f08, 0xd2521a, 0xffc27a],
            Pattern::Rain => &[0x04060c, 0x0a1122, 0xc2307e, 0x1f93b8, 0xc77a24, 0x5a3fc0, 0xcfe2ff],
            Pattern::Bamboo => &[0x030806, 0x12302a, 0x1f4a38, 0x4c8a4a, 0x86b25e],
            Pattern::Smoke => &[0x070809, 0x4a4f58, 0x98a0b0],
            Pattern::Kintsugi => &[0x0d0c0f, 0x1b1a20, 0xb8873a, 0xf3d791],
            Pattern::Paper => &[0xf4efe5, 0xd9cfbd],
            Pattern::Silk => &[0xfbf1e8, 0xf0d9cf, 0xd3a9a4],
            Pattern::Marble => &[0xf5f4f2, 0xdcdfe3, 0x8d949e, 0xc7a264],
            Pattern::Clouds => &[0x7db4ea, 0xcbe4f8, 0xffffff, 0xd2dcec],
            Pattern::Mist => &[0xfbe3d6, 0xf7d0d0, 0xc9d3e8, 0x8fa9c9, 0xfff0d8, 0xff9d7a],
            Pattern::Blossom => &[0xdcebf7, 0xfbf3ee, 0x7b5a50, 0xf7b3c4, 0xd9587f, 0xfff4f5],
            Pattern::Birch => &[0xb9d3bd, 0xd6dfc4, 0xfdfcf8, 0xc9cac6, 0x4f4b48, 0x8fb551, 0xe9b949],
            Pattern::Balloons => &[0xa9d4f3, 0xfde3cb, 0xffffff, 0xea6a50, 0x3f8fa8, 0xf7c65a, 0xf6efe2, 0x8a5a3c],
            Pattern::Canopy => &[0xeaf6d2, 0xf6f8df, 0xfffbe0, 0xc3e08c, 0x8fc25e, 0x5f9e4c],
            Pattern::Watercolour => &[0xfbf8f2, 0xf2a594, 0xf3cf84, 0x8ccbc0, 0x9db8ec, 0xc7a3d8],
            Pattern::Shapes => &[0xf5ecdc, 0xee8d6f, 0xf0c25f, 0x7fb3b0, 0x8b9fcb, 0xf3c9bd],
            Pattern::Scales => &[0xf0f4f3, 0x5c92bd, 0xbfdbe8],
            Pattern::Halftone => &[0xfcf4e6, 0xff8f78, 0xf7bd86],
        }
    }

    /// The part of it a small picture shows, from the top: where it starts and how wide it is.
    pub const fn sample(self) -> (f32, f32) {
        match self {
            // What stands in the top bar.
            Pattern::Peaks | Pattern::Mist => (0.72, 0.80),
            Pattern::Eclipse => (0.86, 0.60),
            Pattern::Skyline => (0.90, 0.45),
            Pattern::Lanterns => (0.88, 0.60),
            Pattern::Balloons => (0.88, 0.52),
            Pattern::Stars => (0.25, 1.10),
            // Enough of the rest to tell what it is.
            Pattern::Paper | Pattern::Shapes | Pattern::Scales | Pattern::Halftone => (0., 0.45),
            Pattern::Bamboo | Pattern::Birch | Pattern::Blossom | Pattern::Canopy => (0., 0.60),
            Pattern::Abyss | Pattern::Rain | Pattern::Silk | Pattern::Kintsugi | Pattern::Watercolour => (0., 0.90),
            Pattern::Aurora | Pattern::Smoke | Pattern::Marble | Pattern::Clouds => (0., 1.25),
            Pattern::Midnight | Pattern::Embers => (0., ASPECT),
        }
    }

    pub fn painter(self) -> Painter {
        Painter { pattern: self, c: self.palette().iter().map(|&c| lab(c)).collect() }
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

/// What frosted glass makes of the light behind it (linear RGB): more colour, and for the dark
/// look the faint brought up and the bright held back, for the light one the dark held back.
/// So there is something to see in a pane, and text on it can be read whatever is behind.
pub fn frosted(rgb: [f32; 3], light: bool) -> [f32; 3] {
    let y = luminance(rgb);
    // Towards `most`, and never past it.
    let hold = |v: f32, gain: f32, most: f32| most * (1. - (-v * gain / most).exp());
    let (rgb, y, colour) = if light {
        let dark = 1. - y;
        let held = hold(dark, 1., 0.55);
        (rgb.map(|v| 1. - (1. - v) * held / dark.max(1e-4)), 1. - held, 1.15)
    } else {
        let held = hold(y, 2.4, 0.05);
        (rgb.map(|v| v * held / y.max(1e-4)), held, 1.25)
    };
    rgb.map(|v| (y + (v - y) * colour).clamp(0., 1.))
}

pub fn luminance([r, g, b]: [f32; 3]) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Draws a pattern.
pub struct Painter {
    pub pattern: Pattern,
    c: Vec<Lab>,
}

impl Painter {
    /// The colour at `x` (0 to [`ASPECT`]) and `y` (0 to 1, down); `e` is the size of a pixel
    /// there, which edges are softened over.
    pub fn at(&self, x: f32, y: f32, e: f32) -> Lab {
        let c = &self.c;
        match self.pattern {
            Pattern::Midnight => {
                // Shafts of faint light, let in at the top.
                let lean = x + 0.10 * y;
                let hue = mix(c[1], c[2], smooth(0.3, 1.2, lean + 0.35 * (noise(lean * 2., y * 0.6) - 0.5)));
                let shaft = 0.25 + 1.5 * noise(lean * 5. + 3., 0.4 * y) * noise(lean * 15., 0.3 * y + 5.) * 1.4;
                let col = mix(c[0], hue, (smooth(1.2, -0.2, y) * shaft).min(1.));
                mix(col, c[3], 0.7 * glow(x, y, 0.15, 1.0, 0.5))
            }
            Pattern::Stars => {
                let sky = mix(c[0], c[1], smooth(0., 1., y));
                // The Milky Way stands on the left and leans over to the top, with dust in it.
                let way = 0.15 + 0.42 * (1. - y).powi(3) + 0.16 * (fbm(y * 2.2, 3.) - 0.5);
                let across = (x - way) / 0.17;
                let band = (-across * across).exp();
                let cloud = fbm(x * 4. + 3., y * 4. + 9.);
                let hue = mix(c[2], c[3], smooth(0.3, 0.7, noise(x * 2. + 7., y * 2.6)));
                let sky = mix(sky, hue, band * smooth(0.22, 0.7, cloud));
                let sky = mix(sky, c[0], band * smooth(0.54, 0.70, fbm(x * 6. + 40., y * 3.5 + 11.)) * 0.8);
                let sky = mix(sky, c[2], 0.75 * glow(x, y, 1.22, 0., 0.34) * smooth(0.25, 0.8, fbm(x * 5., y * 5. + 4.)));
                let col = stars(sky, c[4], c[5], x, y, e, 1. + 1.2 * band);
                // A shooting star.
                let (d, t) = segment(x, y, (1.00, 0.068), (1.19, 0.020));
                mix(col, c[4], (smooth(0.0011 + e, 0., d) * t * t + 0.5 * t.powi(8) * (-d / 0.004).exp()).min(1.) * 0.9)
            }
            Pattern::Aurora => {
                let sky = stars(mix(c[0], c[1], smooth(0.1, 1., y)), c[5], c[5], x, y, e, 0.6);
                // A curtain whose foot sweeps from the bottom left up into the top bar.
                let curtain = |col: Lab, low: f32, high: f32, to: f32, seed: f32, strength: f32| {
                    let sweep = smooth(to, -0.1, x + 0.10 * (noise(x * 5. + seed, seed) - 0.5));
                    let foot = high + (low - high) * sweep + 0.012 * (noise(x * 14. + seed, 3.) - 0.5);
                    let up = foot - y;
                    let sway = x + 0.03 * noise(y * 3. + seed, 4.);
                    let ray = 0.35 + 1.3 * noise(sway * 30. + seed, seed * 2.) * (0.4 + noise(sway * 8. + seed, 9.));
                    let tall = (0.05 + 0.50 * foot) * ray;
                    let body = if up > 0. { (-up / tall).exp() } else { (up / 0.012).exp() };
                    let hue = mix(mix(c[2], c[3], smooth(0., 0.35, up / foot.max(0.05))), c[4], smooth(0.3, 0.95, up / foot.max(0.05)));
                    mix(col, hue, (body * strength * (0.5 + 0.9 * noise(x * 3.5 + seed, 17.))).min(0.8))
                };
                curtain(curtain(sky, 0.62, 0.045, 0.55, 4., 0.55), 1.05, 0.085, 0.85, 31., 0.75)
            }
            Pattern::Peaks => {
                let mut col = mix(c[0], c[1], smooth(-0.1, 0.65, y));
                col = stars(col, c[4], c[4], x, y, e, 0.5 * smooth(0.35, 0., y));
                // The moon, rising in the top bar.
                let d = ((x - 1.12).powi(2) + (y - 0.062).powi(2)).sqrt();
                col = mix(col, c[4], 0.22 * (-(d / 0.16).powi(2)).exp() + 0.75 * smooth(0.036 + e, 0.036 - e, d) * (0.8 + 0.4 * (fbm(x * 30., y * 30.) - 0.5)));
                for i in 0..6 {
                    let k = i as f32 / 5.;
                    let ridge = 0.27 + 0.56 * k - (0.36 - 0.12 * k) * (fbm(x * (2.1 + 0.9 * k) + 13.7 * i as f32, 3.1 * i as f32) - 0.42);
                    let rock = mix(c[2], c[3], k.powf(0.8));
                    // Mist gathers at the foot of each.
                    let rock = mix(rock, c[1], 0.45 * (1. - k) * smooth(0., 0.26, y - ridge));
                    col = mix(col, rock, smooth(-e, e, y - ridge));
                }
                col
            }
            Pattern::Eclipse => {
                let (dx, dy) = (x - 1.16, y - 0.056);
                let (d, r) = ((dx * dx + dy * dy).sqrt(), 0.034);
                let sky = mix(c[0], c[1], 0.8 * smooth(0.9, 0., y));
                // Plasma, rising on the left.
                let flame = fbm((x + 0.10 * (noise(y * 2.6, 1.) - 0.5)) * 7., y * 1.3);
                let sky = mix(sky, mix(c[3], c[2], smooth(0., 0.75, y)), 0.75 * smooth(0.85, 0., x) * smooth(0.38, 0.78, flame));
                let out = (d - r).max(0.);
                let (a, b) = (dx / d.max(1e-4), dy / d.max(1e-4));
                let ray = 0.25 + 1.6 * noise(a * 2.4 + 3., b * 2.4) * noise(a * 6. + 8., b * 6.);
                let corona = 0.95 * (-out / 0.005).exp() + 0.75 * ray * (-out / (0.05 * ray)).exp() + 0.16 * (-out / 0.16).exp();
                let col = mix(sky, mix(c[4], c[3], smooth(0., 0.035, out)), corona.min(1.));
                let col = mix(col, c[0], smooth(r + e, r - e, d));
                // The last of the sun, at its edge.
                mix(col, [1., 0., 0.02], (glow(x, y, 1.16 - r * 0.72, 0.056 - r * 0.72, 0.009) * 1.2).min(1.))
            }
            Pattern::Skyline => {
                let mut col = mix(c[0], c[1], smooth(-0.02, 0.12, y));
                col = stars(col, c[5], c[4], x, y, e, 0.4 * smooth(0.06, 0., y));
                for layer in 0..3 {
                    let (w, k) = ([0.050, 0.074, 0.120][layer], layer as f32 / 2.);
                    let along = x + 0.37 * k;
                    let i = (along / w).floor();
                    let id = i as i32 * 7_919 + layer as i32 * 104_729;
                    let (u, inset) = (along - i * w, w * (0.02 + 0.14 * hash(id, 1)));
                    let top = [0.014, 0.036, 0.066][layer] + [0.045, 0.055, 0.11][layer] * hash(id, 2);
                    let wall = smooth(-e, e, u - inset) * smooth(-e, e, w - inset - u);
                    let mast = if hash(id, 3) < 0.3 { smooth(0.0007 + e, 0.0007, (u - w * 0.5).abs()) * smooth(-e, e, y - top + 0.016) } else { 0. };
                    let body = mix(mix(c[2], c[3], k), c[1], 0.30 * (1. - k) * smooth(0.4, 0., y - top));
                    col = mix(col, body, (wall * smooth(-e, e, y - top)).max(mast));
                    // Windows, some of them lit.
                    let (pw, ph) = ([0.0070, 0.0105, 0.0170][layer], [0.0095, 0.0145, 0.0230][layer]);
                    let (a, b) = ((u - inset) / pw, (y - top) / ph);
                    let room = id + a.floor() as i32 * 31 + b.floor() as i32 * 1_013;
                    if b > 0.5 && wall > 0.5 && hash(room, 5) < 0.16 + 0.34 * hash(id, 4) {
                        let pane = |v: f32, s: f32| smooth(0.30 + e / s, 0.30 - e / s, (v - v.floor() - 0.5).abs());
                        let hue = if hash(room, 6) < 0.78 { c[4] } else { c[5] };
                        col = mix(col, hue, pane(a, pw) * pane(b, ph) * (0.25 + 0.6 * hash(room, 7)) * (0.55 + 0.45 * k));
                    }
                }
                col
            }
            Pattern::Lanterns => {
                let mut col = mix(c[0], c[1], smooth(-0.2, 1.1, y + 0.3 * (noise(x * 2., 4.) - 0.5)));
                // Strings of lights: long ones on the left, short ones along the top.
                let s = 0.040;
                for i in (x / s).floor() as i32 - 1..=(x / s).floor() as i32 + 1 {
                    let at = (i as f32 + 0.5 + 0.5 * (hash(i, 1) - 0.5)) * s;
                    let near = if i.rem_euclid(3) == 1 { smooth(0.66, 0.25, at) } else { 0. };
                    let long = 0.022 + 0.055 * hash(i, 2) + 1.1 * near;
                    let cord = smooth(0.0004 + e, 0., (x - at).abs()) * smooth(0., -0.004, y - long);
                    col = mix(col, c[5], 0.35 * cord);
                    let gap = 0.034 + 0.016 * hash(i, 3) + 0.030 * near;
                    let n = ((y - 0.006) / gap - hash(i, 4)).round();
                    let bulb = 0.006 + (n + hash(i, 4)) * gap;
                    if bulb <= long && n >= 0. {
                        let d = ((x - at).powi(2) + (y - bulb).powi(2)).sqrt();
                        let id = i * 131 + n as i32;
                        let lit = 0.45 + 0.55 * hash(id, 5);
                        let hue = if hash(id, 6) < 0.75 { c[2] } else { c[3] };
                        col = mix(col, hue, lit * ((0.42 + 0.3 * near) * (-(d / (0.014 + 0.014 * near)).powi(2)).exp() + 0.5 * (-(d / 0.006).powi(2)).exp()));
                        col = mix(col, c[4], lit * smooth(0.0024 + e, 0.0024 - e, d));
                    }
                }
                // Paper lanterns between them.
                for (k, (cx, cy, r)) in [(0.985, 0.044, 0.018), (1.115, 0.050, 0.023), (1.225, 0.036, 0.015), (1.365, 0.052, 0.020)].into_iter().enumerate() {
                    let (dx, dy) = ((x - cx) / r, (y - cy) / (r * 0.86));
                    let d = (dx * dx + dy * dy).sqrt();
                    let hue = if k % 2 == 0 { c[3] } else { c[2] };
                    col = mix(col, hue, 0.34 * (-(d / 2.1).powi(2)).exp());
                    if y < cy {
                        col = mix(col, c[5], 0.5 * smooth(0.0005 + e, 0., (x - cx).abs()));
                    }
                    let rib = 0.86 + 0.14 * smooth(0.10, 0.32, ((dy * 4.5).fract().abs() - 0.5).abs());
                    let paper = mix(hue, c[4], 0.75 * (-d * d * 1.8).exp());
                    col = mix(col, lift(paper, -0.5 * (1. - rib)), smooth(1. + e / r, 1. - e / r, d) * 0.95);
                    let cap = smooth(0.36 + e / r, 0.36 - e / r, dx.abs()) * smooth(0.09 + e / r, 0.09 - e / r, (dy.abs() - 0.97).abs());
                    col = mix(col, c[0], cap);
                }
                col
            }
            Pattern::Abyss => {
                let deep = mix(c[1], c[0], smooth(-0.1, 0.95, y + 0.2 * smooth(0.2, 1.4, x) + 0.15 * (noise(x * 2., y * 2.) - 0.5)));
                // Shafts of light from the surface, deepest on the left.
                let lean = x - 0.20 * y;
                let shaft = smooth(0.30, 0.85, noise(lean * 7. + 2., y * 0.35) * 0.65 + noise(lean * 19. + 5., y * 0.3) * 0.45);
                let col = mix(deep, c[2], 0.75 * shaft * smooth(1.05, 0., y) * (0.3 + 0.7 * smooth(1.0, 0.1, x)));
                // The surface: the seams between cells, at two sizes.
                let (u, v) = warp(x, y, 5., 0.03, 8.);
                let seam = |s: f32, k: f32| (1. - smooth(0., 0.34 * s, chip(u + k, v * 1.5 + k, s).1)).powi(3);
                let light = seam(0.085, 0.) * 0.8 + seam(0.05, 3.7) * 0.5;
                mix(col, c[3], (light * smooth(0.20, 0.0, y) * (0.12 + 0.75 * noise(x * 2.6, 2.))).min(0.5))
            }
            Pattern::Embers => {
                // Tongues of fire at the bottom left, their light as far as the top.
                let lick = fbm((x + 0.06 * (noise(y * 4., 2.) - 0.5)) * 8., y * 1.6 + 3.);
                let heat = smooth(0.30, 1.15, y + 0.55 * (lick - 0.5) + 0.25 * smooth(0.7, 0., x));
                let col = mix(c[0], c[1], (heat * 1.1 + 0.55 * glow(x, y, 1.2, -0.1, 0.5) * fbm(x * 6., y * 9.) * 1.6).min(1.));
                let col = mix(col, c[2], 0.75 * smooth(0.72, 1.25, y + 0.5 * (lick - 0.5) + 0.2 * smooth(0.6, 0., x)));
                // Sparks, drawn out as they rise.
                (0..3).fold(col, |col, layer| {
                    let s = 0.060 + 0.040 * layer as f32;
                    let u = x + 0.018 * (y * 9. + layer as f32 * 2.).sin();
                    scattered(u, y, s, 70 + layer).fold(col, |col, (id, dx, dy)| {
                        let own = 0.0008 + 0.0022 * hash(id, 3).powi(3);
                        let r = own.max(e * 0.7);
                        let lit = if hash(id, 4) < 0.55 { (0.3 + 0.7 * hash(id, 5)) * (own / r).powi(2) } else { 0. };
                        let long = 2. + 6. * hash(id, 6);
                        let d = (dx * dx + (dy / long).powi(2)) / (r * r);
                        mix(mix(col, c[2], lit * 0.32 * (-d / 20.).exp()), c[3], lit * (-d).exp())
                    })
                })
            }
            Pattern::Rain => {
                let mut col = mix(c[1], c[0], smooth(-0.1, 0.9, y));
                // The lights of a street, smeared down wet glass.
                for (k, at) in [0.035, 0.115, 0.205, 0.315, 0.43, 0.60, 0.80, 0.97, 1.13, 1.27, 1.45].into_iter().enumerate() {
                    let seed = k as f32 * 7.3;
                    let wide = 0.014 + 0.030 * hash(k as i32, 1);
                    let off = (x - at + 0.012 * (noise(y * 14., seed) - 0.5)) / wide;
                    let run = smooth(0.25, 0.75, noise(y * 3.5 + seed, seed)) * 0.75 + 0.25;
                    col = mix(col, c[2 + k % 4], 0.55 * (-off * off).exp() * run * (0.35 + 0.65 * smooth(0.75, 0.2, x).max(smooth(0.2, 0., y))));
                }
                // Drops running down, a thin trail above each.
                for layer in 0..2 {
                    let s = [0.0075, 0.019][layer];
                    let i = (x / s).floor();
                    let id = i as i32 * 37 + layer as i32 * 911;
                    let path = [0.10, 0.26][layer] * (0.7 + 0.8 * hash(id, 1));
                    let t = y / path + hash(id, 2);
                    let (drop, t) = (id + t.floor() as i32 * 53, t - t.floor());
                    if hash(drop, 3) < 0.45 {
                        let own = [0.0005, 0.0010][layer];
                        let off = (x - (i + 0.5 + 0.4 * (hash(drop, 4) - 0.5)) * s).abs();
                        let trail = smooth(own + e, 0., off) * t.powi(3) * 0.35;
                        let head = smooth(own * 2.2 + e, own, (off * off + ((t - 0.985) * path * 0.6).powi(2)).sqrt()) * 0.6;
                        col = mix(col, c[6], trail.max(head) * (0.4 + 0.6 * hash(drop, 5)));
                    }
                }
                col
            }
            Pattern::Bamboo => {
                // Light through mist, from the top.
                let mut col = mix(c[0], c[1], smooth(0.95, -0.15, y) * (0.55 + 0.7 * noise(x * 2.5 + 1., y * 1.2)));
                for layer in 0..3 {
                    let (s, k) = ([0.052, 0.088, 0.150][layer], layer as f32 / 2.);
                    for i in (x / s).floor() as i32 - 1..=(x / s).floor() as i32 + 1 {
                        let id = i * 7_919 + layer as i32 * 104_729;
                        // The nearest ones stand on the left.
                        let many = [0.75, 0.6, 0.95 * smooth(0.95, 0.45, i as f32 * s)][layer];
                        if hash(id, 1) > many {
                            continue;
                        }
                        let half = [0.0065, 0.0115, 0.0195][layer] * (0.8 + 0.4 * hash(id, 2));
                        let at = (i as f32 + 0.5 + 0.6 * (hash(id, 3) - 0.5)) * s + 0.07 * (hash(id, 4) - 0.5) * y;
                        let part = [0.07, 0.10, 0.15][layer] * (0.85 + 0.4 * hash(id, 5));
                        let t = y / part + hash(id, 6);
                        let node = (t - t.round()).abs() * part;
                        let u = (x - at) / (half * (1. + 0.10 * (-node / 0.004).exp()));
                        let round = (1. - (u + 0.25).powi(2) * 0.55).max(0.);
                        let cane = mix(c[0], mix(c[2], c[3], k), (0.35 + 0.65 * round) * (0.40 + 0.45 * k) * (0.75 + 0.35 * smooth(0.9, 0., y)));
                        let cane = mix(cane, c[4], 0.5 * smooth(0.0016 + e, 0.0006, node) * round);
                        let cane = mix(cane, c[0], 0.35 * smooth(0.010, 0.002, (t - t.round()) * part) * smooth(0., 0.002, (t - t.round()) * part));
                        col = mix(col, cane, smooth(1. + e / half, 1. - e / half, u.abs()));
                    }
                }
                leaves(col, x, y, e, 0.058, 3, &[c[2], c[3], c[4]], |px, py| {
                    if py < 0.02 + 0.07 * noise(px * 6., 5.) + 0.22 * smooth(0.5, 0., px) * noise(px * 9., 8.) { 0.8 } else { 0. }
                }, (0.16, 0.9), 0.75)
            }
            Pattern::Smoke => {
                // Rising on the left, and drifting along the top.
                let (u, v) = warp(x, y * 0.55, 2.4, 0.15, 60.);
                let (u, v) = warp(u, v, 6., 0.035, 71.);
                let wisp = 1. - (fbm(u * 4.2, v * 1.5) - 0.5).abs() * 5.5;
                let body = smooth(0.95, 0.05, x).max(0.8 * smooth(0.30, 0., y)) * (0.35 + 0.9 * fbm(x * 2.5 + 2., y * 1.4));
                let col = mix(c[0], c[1], (0.95 * wisp.clamp(0., 1.).powi(2) * body + 0.20 * body).min(1.));
                mix(col, c[2], 0.35 * body * wisp.clamp(0., 1.).powi(5))
            }
            Pattern::Kintsugi => {
                let glaze = mix(c[0], c[1], smooth(0.3, 0.7, fbm(x * 2.6, y * 1.6)) + 0.12 * (noise(x * 90., y * 90.) - 0.5));
                let (u, v) = warp(x, y, 2.8, 0.055, 14.);
                let (u, v) = warp(u, v, 9., 0.012, 2.);
                // Tall shards, so the gold runs down.
                let (_, edge, _, _) = chip(u * 1.35 + 0.2, v * 0.55 + 0.1, 0.27);
                let width = 0.0016 + 0.0050 * noise(x * 5., y * 5.).powi(2) * 1.6;
                let gold = mix(c[2], c[3], smooth(0.4, 0.75, noise(x * 11. + 4., y * 11.)));
                let seam = smooth(width + e, width - e, edge);
                mix(mix(glaze, c[2], 0.22 * (-edge / 0.025).exp()), gold, seam * 0.92)
            }
            Pattern::Paper => {
                let tooth = 0.5 * (noise(x * 160., y * 160.) - 0.5) + 0.35 * (fbm(x * 14., y * 14.) - 0.5) + 0.5 * (fbm(x * 1.5, y * 1.5) - 0.5);
                // Fibres, every way.
                let fibre = scattered(x, y, 0.07, 5).fold(0_f32, |f, (id, dx, dy)| {
                    let a = hash(id, 1) * TAU;
                    let (u, v) = (dx * a.cos() + dy * a.sin(), dy * a.cos() - dx * a.sin());
                    let bend = v + 10. * (hash(id, 2) - 0.5) * u * u;
                    f.max(smooth(0.0007 + e, 0.0003, bend.abs()) * smooth(0.03, 0.018, u.abs()) * hash(id, 3))
                });
                mix(c[0], c[1], (0.18 + 0.5 * tooth + 0.5 * fibre).clamp(0., 1.))
            }
            Pattern::Silk => {
                // A curtain: folds of every width, swaying a little on the way down.
                let hang = x + 0.07 * (noise(x * 1.7, y * 0.9) - 0.5) + 0.020 * (noise(x * 6., y * 1.8 + 4.) - 0.5);
                let wave = |p: f32, k: f32| (TAU * p * k + 2.5 * noise(p * k * 0.5, k)).sin();
                let fold = 0.55 * wave(hang, 4.7) + 0.35 * wave(hang + 0.3, 9.1) + 0.18 * wave(hang, 17.3);
                let steep = (fold * 0.5 + 0.5).clamp(0., 1.);
                let col = mix(c[2], c[1], smooth(0., 0.55, steep));
                let col = mix(col, c[0], smooth(0.45, 0.95, steep));
                mix(col, [1., 0., 0.01], 0.55 * smooth(0.80, 1.0, steep))
            }
            Pattern::Marble => {
                let vein = |scale: f32, seed: f32, sharp: f32| {
                    let (u, v) = warp(x + 0.22 * y, y * 0.7, scale, 0.36 / scale, seed);
                    (1. - (noise(u * scale * 1.5 + seed, v * scale * 0.7) - 0.5).abs() * sharp).clamp(0., 1.).powi(3)
                };
                let cloud = mix(c[0], c[1], smooth(0.35, 0.75, fbm(x * 3. + 8., y * 1.1)));
                let col = mix(cloud, c[2], 0.65 * vein(1.9, 3., 11.) * noise(x * 2.3, y * 2.3 + 6.) * 1.4);
                let col = mix(col, c[2], 0.32 * vein(4.2, 19., 16.));
                mix(col, c[3], 0.85 * smooth(0.5, 1., vein(1.8, 44., 22.)) * smooth(0.3, 0.55, noise(x * 1.9 + 5., y * 1.2)))
            }
            Pattern::Clouds => {
                let sky = mix(c[0], c[1], smooth(-0.1, 0.9, y));
                // A bank along the top, and a tower of them on the left.
                let more = 0.10 * smooth(0.22, 0.02, y) + 0.13 * smooth(0.60, 0.05, x) - 0.06;
                let (u, v) = warp(x, y * 1.5, 4., 0.07, 33.);
                let puff = 0.72 * fbm(u * 3.6, v * 3.6) + 0.28 * fbm(u * 12., v * 12.) + more;
                let shade = 0.72 * fbm(u * 3.6, v * 3.6 - 0.16) + 0.28 * fbm(u * 12., v * 12. - 0.22) + more;
                mix(sky, mix(c[2], c[3], smooth(-0.02, 0.13, shade - puff)), smooth(0.50, 0.62, puff))
            }
            Pattern::Mist => {
                let mut col = mix(c[0], c[1], smooth(-0.1, 0.5, y));
                // The sun, in the top bar.
                let d = ((x - 1.12).powi(2) + (y - 0.060).powi(2)).sqrt();
                col = mix(col, c[4], 0.60 * (-(d / 0.20).powi(2)).exp());
                col = mix(col, c[5], 0.95 * smooth(0.034 + e, 0.034 - e, d));
                for i in 0..6 {
                    let k = i as f32 / 5.;
                    let ridge = 0.24 + 0.60 * k - (0.34 - 0.1 * k) * (fbm(x * (2.0 + 0.8 * k) + 9.3 * i as f32, 5.7 * i as f32) - 0.42);
                    let hill = mix(mix(c[1], c[2], smooth(0., 0.45, k)), c[3], smooth(0.35, 1., k) * 0.9);
                    let hill = mix(hill, c[0], 0.75 * smooth(0., 0.24, y - ridge) * (1. - 0.6 * k));
                    col = mix(col, hill, smooth(-e, e, y - ridge));
                }
                col
            }
            Pattern::Blossom => {
                let mut col = mix(c[0], c[1], smooth(-0.1, 0.9, y));
                // A trunk on the left, a branch along the top, and twigs off it.
                let bough = |x: f32| 0.030 + 0.030 * (noise(x * 3.2, 2.) - 0.5) + 0.010 * (x * 11.).sin();
                let trunk = |y: f32| 0.075 + 0.13 * (noise(y * 2.2, 8.) - 0.5) + 0.05 * y;
                let bark = |off: f32, half: f32| smooth(half + e, half - e, off);
                let grain = 0.10 * (noise(x * 60., y * 14.) - 0.5);
                let wood = lift(c[2], grain);
                if y < 0.2 {
                    for k in 0..13 {
                        let from = 0.10 + 0.118 * k as f32 + 0.05 * hash(k, 1);
                        let side = if k % 2 == 0 { 1. } else { -1. };
                        let (d, t) = segment(x, y, (from, bough(from)), (from + 0.045 + 0.04 * hash(k, 2), bough(from) + side * (0.022 + 0.022 * hash(k, 3))));
                        col = mix(col, wood, bark(d, 0.0022 - 0.0014 * t));
                    }
                }
                col = mix(col, wood, bark((y - bough(x)).abs(), 0.0075 - 0.0036 * x).max(bark((x - trunk(y)).abs(), 0.015 + 0.014 * y) * smooth(0.02, 0.03, y)));
                // Flowers along them.
                for layer in 0..3 {
                    col = scattered(x, y, 0.026, 130 + layer).fold(col, |col, (id, dx, dy)| {
                        let (px, py) = (x - dx, y - dy);
                        if py > 0.12 && px > 0.36 {
                            return col;
                        }
                        let near = (-((py - bough(px)) / 0.026).powi(2)).exp().max(0.8 * (-((px - trunk(py)) / 0.075).powi(2)).exp());
                        if hash(id, 1) > near * (0.35 + 0.6 * noise(px * 9., py * 9. + 3.)) * 1.25 {
                            return col;
                        }
                        let r = 0.0085 + 0.0055 * hash(id, 2);
                        let (d, a) = ((dx * dx + dy * dy).sqrt(), dy.atan2(dx) + hash(id, 3) * TAU);
                        let petal = r * (0.62 + 0.38 * (2.5 * a).cos().abs());
                        let hue = mix(c[3], c[5], 0.75 * hash(id, 4) * smooth(0., 1., d / r) + 0.15);
                        let col = mix(col, lift(hue, -0.03 * layer as f32 * (1. - d / r)), smooth(petal + e, petal - e, d) * 0.96);
                        mix(col, c[4], smooth(0.22 * r + e, 0.16 * r, d) * 0.8)
                    });
                }
                // Petals on the wind.
                scattered(x, y, 0.085, 150).fold(col, |col, (id, dx, dy)| {
                    let a = hash(id, 3) * TAU;
                    let (u, v) = (dx * a.cos() + dy * a.sin(), dy * a.cos() - dx * a.sin());
                    let r = 0.005 + 0.005 * hash(id, 2);
                    let d = (u * u + (v * 1.9).powi(2)).sqrt();
                    if hash(id, 1) < 0.5 { mix(col, c[3], 0.85 * smooth(r + e, r - e, d)) } else { col }
                })
            }
            Pattern::Birch => {
                let mut col = mix(c[0], c[1], smooth(0., 1., y + 0.2 * (noise(x * 3., y) - 0.5)));
                for layer in 0..3 {
                    let (s, k) = ([0.058, 0.098, 0.165][layer], layer as f32 / 2.);
                    for i in (x / s).floor() as i32 - 1..=(x / s).floor() as i32 + 1 {
                        let id = i * 7_919 + layer as i32 * 104_729 + 17;
                        if hash(id, 1) > [0.8, 0.65, 0.8][layer] {
                            continue;
                        }
                        let half = [0.0065, 0.0125, 0.0230][layer] * (0.8 + 0.4 * hash(id, 2));
                        let at = (i as f32 + 0.5 + 0.6 * (hash(id, 3) - 0.5)) * s + 0.08 * (hash(id, 4) - 0.5) * y + 0.006 * (noise(y * 5., id as f32 * 0.01) - 0.5);
                        let u = (x - at) / half;
                        let mut bark = mix(c[2], c[3], smooth(-0.3, 1.1, u) * 0.75);
                        // Dark marks across it, and scars.
                        let row = ([0.011, 0.015, 0.021][layer], id + 7);
                        let j = (y / row.0).floor();
                        let mark = row.1 + j as i32 * 271;
                        let (mid, wide) = (1.8 * hash(mark, 2) - 0.9, 0.25 + 0.6 * hash(mark, 3));
                        let thin = 0.06 + 0.16 * hash(mark, 4).powi(2);
                        let off = ((u - mid) / wide).powi(2) + ((y / row.0 - j - 0.5) / thin).powi(2);
                        if hash(mark, 1) < 0.62 {
                            bark = mix(bark, c[4], 0.85 * smooth(1.25, 0.8, off));
                        }
                        // The far ones stand in mist.
                        col = mix(col, mix(bark, c[1], 0.50 * (1. - k)), smooth(1. + e / half, 1. - e / half, u.abs()));
                    }
                }
                leaves(col, x, y, e, 0.026, 3, &[c[5], c[6], c[5]], |px, py| {
                    let reach = 0.075 * smooth(0.40, 0.75, noise(px * 5., 5.)) + 0.16 * smooth(0.55, 0., px) * smooth(0.35, 0.8, noise(px * 8., 8.));
                    0.8 * smooth(reach + 0.015, reach - 0.015, py)
                }, (0.46, 1.6), 0.95)
            }
            Pattern::Balloons => {
                let mut col = mix(c[0], c[1], smooth(0., 0.85, y));
                let (u, v) = warp(x, y * 2.2, 2.4, 0.10, 33.);
                col = mix(col, c[2], 0.75 * smooth(0.50, 0.75, fbm(u * 2.6, v * 2.6)));
                // Small ones far off in the top bar, two close by on the left.
                for (k, (cx, cy, r, gores)) in
                    [(0.700, 0.034, 0.012, 5.), (0.965, 0.052, 0.013, 5.), (1.265, 0.040, 0.016, 6.), (1.110, 0.036, 0.0235, 7.), (0.395, 0.700, 0.105, 7.), (0.130, 0.330, 0.175, 8.)].into_iter().enumerate()
                {
                    let (dx, k2) = (x - cx, (y - cy) / r);
                    let half = if k2 < 0. { (1. - k2 * k2).max(0.).sqrt() } else { (k2 / 1.45 * TAU / 4.).clamp(0., TAU / 4.).cos().powf(0.85) } * r;
                    let soft = e.max(r * 0.004);
                    // The near ones in haze: their edges show between the panels.
                    let solid = if r > 0.1 { 0.55 } else { 0.97 };
                    if k2 < 1.28 && half > 0. {
                        let a = (dx / half).clamp(-1., 1.).asin() / (TAU / 2.) + 0.5;
                        let gore = (a * gores).floor() as usize;
                        let hue = c[3 + (gore + k) % 2 * 2 + (k % 2)];
                        let round = 0.10 * (1. - (dx / half + 0.35).powi(2));
                        col = mix(col, lift(hue, round - 0.02), smooth(half + soft, half - soft, dx.abs()) * solid);
                    }
                    let basket = smooth(0.15 * r + soft, 0.15 * r - soft, dx.abs()) * smooth(0.12 * r + soft, 0.12 * r - soft, (k2 - 1.62).abs() * r);
                    let ropes = smooth(0.0006 + soft, 0., (dx.abs() - 0.15 * r).abs()) * smooth(0., 0.01, k2 - 1.25) * smooth(1.6, 1.59, k2);
                    col = mix(col, c[7], basket.max(0.7 * ropes) * if r > 0.1 { 0.15 } else { solid });
                }
                col
            }
            Pattern::Canopy => {
                let lean = x + 0.30 * y;
                let sky = mix(c[0], c[1], smooth(0., 0.9, y + 0.3 * (noise(x * 2., y * 1.5) - 0.5)));
                // Sunlight between the leaves.
                let shaft = smooth(0.42, 0.75, noise(lean * 6., y * 0.3 + 2.) * 0.7 + noise(lean * 15., 4.) * 0.4);
                let col = mix(sky, c[2], 0.85 * shaft * smooth(1.1, 0.1, y));
                let reach = |px: f32, k: f32| 0.035 + 0.055 * noise(px * 5. + k, 5.) + 0.75 * smooth(0.50, 0.0, px) * (0.25 + noise(px * 7. + k, 8.));
                let col = leaves(col, x, y, e, 0.075, 2, &[c[3], c[4]], |px, py| 0.55 * smooth(reach(px, 3.) + 0.05, reach(px, 3.), py), (0.40, 1.3), 0.45);
                leaves(col, x, y, e, 0.055, 3, &[c[4], c[5], c[4]], |px, py| 0.85 * smooth(reach(px, 0.), reach(px, 0.) - 0.03, py), (0.42, 1.3), 0.92)
            }
            Pattern::Watercolour => {
                let grain = 0.018 * (noise(x * 150., y * 150.) - 0.5);
                let s = 0.135;
                let mut col = c[0];
                // Brushed on at the top and left to run: far on the left, little elsewhere.
                for i in (x / s).floor() as i32 - 1..=(x / s).floor() as i32 + 1 {
                    let seed = i as f32 * 3.7 + 1.;
                    let at = (i as f32 + 0.5 + 0.3 * (hash(i, 1) - 0.5)) * s;
                    let half = s * (0.50 + 0.18 * hash(i, 2)) + 0.030 * (noise(y * 5. + seed, seed) - 0.5) + 0.006 * (noise(y * 40., seed) - 0.5);
                    let run = 0.030 + 0.030 * hash(i, 3) + (0.45 + 0.6 * hash(i, 4)) * smooth(0.62, 0.15, at);
                    let drip = smooth(0.60, 0.78, noise(x * 48. + seed, seed)) * (0.030 + 0.25 * smooth(0.62, 0.15, at)) * hash(i, 5).max(0.4);
                    let inside = (half - (x - at).abs()).min(run + drip + 0.010 * (noise(x * 30., seed) - 0.5) - y);
                    let body = smooth(-e, 0.0025 + e, inside) * (0.46 + 0.30 * (fbm(x * 6. + seed, y * 4.) - 0.2));
                    // Pigment gathers where it dries last: at the edge.
                    let rim = (-((inside - 0.003) / 0.0035).powi(2)).exp();
                    col = mix(col, c[1 + i.rem_euclid(5) as usize], (body + 0.22 * rim).min(0.85));
                }
                lift(col, grain)
            }
            Pattern::Shapes => {
                // One row of them is the top bar.
                let s = 0.0785;
                let (i, j) = ((x / s).floor() as i32, (y / s).floor() as i32);
                let id = i * 7_919 + j * 104_729;
                let (mut u, mut v) = (x / s - i as f32, y / s - j as f32);
                for _ in 0..(hash(id, 1) * 4.) as i32 {
                    (u, v) = (v, 1. - u);
                }
                let hue = |k: i32| c[(hash(id, k) * 6.) as usize % 6];
                let (ground, shape) = (hue(2), hue(3));
                let w = e / s;
                let from = |a: f32, b: f32| ((u - a).powi(2) + (v - b).powi(2)).sqrt();
                let inside = match (hash(id, 4) * 6.) as i32 {
                    0 => smooth(1. + w, 1. - w, from(0., 0.)),
                    1 => smooth(0.5 + w, 0.5 - w, from(0.5, 0.)).max(smooth(0.5 + w, 0.5 - w, from(0.5, 1.))),
                    2 => smooth(0.36 + w, 0.36 - w, from(0.5, 0.5)),
                    3 => smooth(-w, w, u - v),
                    4 => smooth(1. + w, 1. - w, from(0., 0.)) * smooth(0.5 - w, 0.5 + w, from(0., 0.)),
                    _ => smooth(0.5 + w, 0.5 - w, u),
                };
                // Quieter below it.
                mix(mix(ground, shape, inside), c[0], if j > 0 { 0.38 } else { 0. })
            }
            Pattern::Scales => {
                let size = 0.042;
                let (cx, cy, d) = scale(x, y, size);
                let (r, e) = (d / size, e / size);
                let ring = [0.94, 0.68, 0.42].iter().map(|&at| smooth(0.045 + e, 0.045 - e, (r - at).abs())).fold(0., f32::max);
                // Deep at the top and on the left.
                let deep = smooth(0.55, 0., cy).max(smooth(0.8, 0., cx)) * (0.45 + 0.75 * noise(cx * 4., cy * 2. + 4.));
                mix(mix(c[0], c[2], (0.25 + 0.75 * deep) * (0.4 + 0.6 * smooth(1., 0.1, r))), c[1], ring * (0.25 + 0.6 * deep) * (0.35 + 0.65 * smooth(0.16, 0.09, cy)))
            }
            Pattern::Halftone => {
                let (s, co) = (0.4_f32.sin(), 0.4_f32.cos());
                let step = 0.0165;
                let (u, v) = ((x * co + y * s) / step, (y * co - x * s) / step);
                let d = ((u - u.round()).powi(2) + (v - v.round()).powi(2)).sqrt();
                // Full at the top and on the left, thinning out from there.
                let swell = (1.05 - y / 0.20).max(0.95 - x / 0.72) + 0.55 * (fbm(x * 2.2 + 8., y * 2.2 + 3.) - 0.5);
                let r = 0.50 * smooth(-0.25, 1.1, swell);
                mix(c[0], mix(c[2], c[1], smooth(0.2, 0.95, swell + 0.5 * (x - 0.6))), smooth(r + e / step, r - e / step, d) * (0.45 + 0.55 * smooth(0.16, 0.09, y)))
            }
        }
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

/// Leaves over `col`, hanging from points of a grid `s` wide: a layer for each of `hues`,
/// `many` of them (0 to 1) at a place. `shape` is their width over their length and how far
/// they may turn from straight down.
#[allow(clippy::too_many_arguments)]
fn leaves(col: Lab, x: f32, y: f32, e: f32, s: f32, seed: i32, hues: &[Lab], many: impl Fn(f32, f32) -> f32, shape: (f32, f32), solid: f32) -> Lab {
    hues.iter().enumerate().fold(col, |col, (layer, &hue)| {
        scattered(x, y, s, seed * 10 + 200 + layer as i32).fold(col, |col, (id, dx, dy)| {
            let long = s * (0.60 + 0.38 * hash(id, 2));
            if dx * dx + dy * dy > long * long || hash(id, 1) > many(x - dx, y - dy) {
                return col;
            }
            let a = TAU / 4. + 2. * shape.1 * (hash(id, 3) - 0.5);
            let (u, v) = ((dx * a.cos() + dy * a.sin()) / long, (dy * a.cos() - dx * a.sin()) / long);
            let half = 0.5 * shape.0 * (TAU / 2. * u.clamp(0., 1.).powf(0.8)).sin();
            let edge = e / long;
            // Two sides, one of them in the light.
            let tone = lift(hue, 0.07 * (hash(id, 4) - 0.5) + if v > 0. { 0.02 } else { -0.02 });
            mix(col, tone, solid * smooth(half + edge, half - edge, v.abs()) * if half > 0. { 1. } else { 0. })
        })
    })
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

/// The front-most of overlapping fans of radius `r` at a point: its centre and the distance
/// from it.
fn scale(x: f32, y: f32, r: f32) -> (f32, f32, f32) {
    let step = r * 0.5;
    let first = ((y + r) / step).ceil() as i32;
    for row in (first - 5..=first).rev() {
        let shift = if row.rem_euclid(2) == 0 { 0. } else { r };
        let (cx, cy) = (((x - shift) / (2. * r)).round() * 2. * r + shift, row as f32 * step);
        let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
        if d <= r && y <= cy + step {
            return (cx, cy, d);
        }
    }
    (x, y, r)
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

/// The point, moved by slow noise.
fn warp(x: f32, y: f32, scale: f32, by: f32, seed: f32) -> (f32, f32) {
    let n = |k: f32| noise(x * scale + seed + k, y * scale + seed * 1.7 - k) - 0.5;
    (x + 2. * by * n(0.), y + 2. * by * n(51.))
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
