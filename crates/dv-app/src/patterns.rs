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
    Skyline,
    Lanterns,
    Abyss,
    Tides,
    Solstice,
    Prism,
    Alpine,
    Beacon,
    Sakura,
    // Light.
    Koi,
    Rooftops,
    Orrery,
    Regatta,
    Mesa,
    Glacier,
    Viaduct,
    Opal,
    Mist,
    Blossom,
    Birch,
    Canopy,
    Scales,
}

/// Width of a background over its height.
pub const ASPECT: f32 = 1.6;

/// Between the comparison controls and Fetch in the title bar at 1440 × 900.
const BAR_FOCUS: f32 = 1.155;

impl Pattern {
    pub const DARK: [Pattern; 13] = [
        Pattern::Midnight,
        Pattern::Stars,
        Pattern::Aurora,
        Pattern::Peaks,
        Pattern::Skyline,
        Pattern::Lanterns,
        Pattern::Abyss,
        Pattern::Tides,
        Pattern::Solstice,
        Pattern::Prism,
        Pattern::Alpine,
        Pattern::Beacon,
        Pattern::Sakura,
    ];
    pub const LIGHT: [Pattern; 13] = [
        Pattern::Koi,
        Pattern::Rooftops,
        Pattern::Orrery,
        Pattern::Regatta,
        Pattern::Mesa,
        Pattern::Glacier,
        Pattern::Viaduct,
        Pattern::Opal,
        Pattern::Mist,
        Pattern::Blossom,
        Pattern::Birch,
        Pattern::Canopy,
        Pattern::Scales,
    ];

    /// What it is drawn with, `0xRRGGBB`.
    const fn palette(self) -> &'static [u32] {
        match self {
            Pattern::Midnight => &[0x06080e, 0x24397c, 0x43246e, 0x0d2430],
            Pattern::Stars => &[0x04050a, 0x0a0d18, 0x2b3a78, 0x5a3878, 0xdfe6ff, 0xffd9b0],
            Pattern::Aurora => &[0x03060d, 0x071019, 0x3fd69a, 0x1f9aa0, 0x6a49b8, 0xcfe0f2],
            Pattern::Peaks => &[0x080d1e, 0x2b3560, 0x1f2848, 0x04060b, 0xe9e6d8],
            Pattern::Skyline => &[0x070818, 0x3a2348, 0x191a33, 0x0a0b16, 0xffc46b, 0x8fc4ff],
            Pattern::Lanterns => &[0x07060c, 0x140d16, 0xffb04a, 0xe8562a, 0xfff0c8, 0x6a5540],
            Pattern::Abyss => &[0x01070d, 0x043039, 0x1f9a97, 0x9af0dc],
            Pattern::Tides => &[0x020912, 0x103886, 0x007573, 0x80e0f6],
            Pattern::Solstice => &[0x100918, 0x3e1946, 0xf6683c, 0xffdf8f, 0x642433],
            Pattern::Prism => &[0x070714, 0x314bd6, 0xa333ce, 0xf35685, 0xc3eeff],
            Pattern::Alpine => &[0x192c2c, 0xc5c499, 0x375d50, 0x081910, 0xffe6bc, 0x04090d],
            Pattern::Beacon => &[0x070d1d, 0x393455, 0xd68368, 0xe9e1b8, 0x273b53, 0xbb4336],
            Pattern::Sakura => &[0x2d0c23, 0x120c19, 0x100710, 0x9d3553, 0xffc575, 0xf9a3ac],
            Pattern::Koi => &[0x80bede, 0xeaf6fa, 0xfffcf1, 0xf34c21, 0xf59a32, 0x273857],
            Pattern::Rooftops => &[0xf6dfd0, 0xfff3d8, 0x874859, 0xd07b59, 0xf5c382, 0x6387aa, 0x47536d],
            Pattern::Orrery => &[0xfff5db, 0xe8e4ed, 0x4c5680, 0x253457, 0xd39944, 0xf9d990, 0xb26453],
            Pattern::Regatta => &[0x81beef, 0xf6e3c9, 0x499ace, 0x21517f, 0xfffff9, 0xee5946],
            Pattern::Mesa => &[0xffcc97, 0xffe9bc, 0xeba16d, 0xc45d3f, 0x8f3841, 0xfff8dd],
            Pattern::Glacier => &[0x82b2da, 0xe1f4ff, 0xfffdfa, 0xa2c5e0, 0x4c70a2, 0x344d7e],
            Pattern::Viaduct => &[0xc0e0ec, 0xfff4d9, 0x9db5c8, 0x5a7790, 0x365365, 0xce4932],
            Pattern::Opal => &[0xf6f0ff, 0xa599ef, 0x71c6f3, 0xffc5cd, 0xfffbe1],
            Pattern::Mist => &[0xffe8cb, 0xf3b5a9, 0xb4a4c6, 0x6573a5, 0xfff4ca, 0xf7714c],
            Pattern::Blossom => &[0xf1e4f6, 0xfff5e7, 0x75454e, 0xf398af, 0xc43765, 0xfff9f3],
            Pattern::Birch => &[0xb6cadd, 0xfdeedb, 0xfffcf3, 0xcdc0bb, 0x5a4b4d, 0xe6a23e, 0xbc632f],
            Pattern::Canopy => &[0xe6f4d8, 0xfcf5e8, 0xfff8d8, 0xaacd93, 0x619e75, 0x337862],
            Pattern::Scales => &[0xfffaf1, 0x264c87, 0xaacfea],
        }
    }

    /// The part of it a small picture shows, from the top: where it starts and how wide it is.
    pub const fn sample(self) -> (f32, f32) {
        match self {
            // What stands in the top bar.
            Pattern::Peaks => (0.72, 0.80),
            Pattern::Koi => (0.915, 0.32),
            Pattern::Rooftops => (0.788, 0.39),
            Pattern::Orrery => (0.89, 0.34),
            Pattern::Regatta => (0.91, 0.39),
            Pattern::Mesa => (0.79, 0.46),
            Pattern::Glacier => (0.81, 0.48),
            Pattern::Viaduct => (0.68, 0.54),
            Pattern::Opal => (0.59, 0.64),
            Pattern::Mist => (0.90, 0.36),
            Pattern::Solstice => (BAR_FOCUS - 0.20, 0.40),
            Pattern::Alpine => (BAR_FOCUS - 0.16, 0.32),
            Pattern::Beacon => (BAR_FOCUS - 0.165, 0.30),
            Pattern::Sakura => (BAR_FOCUS - 0.175, 0.35),
            Pattern::Tides | Pattern::Prism => (0., 0.76),
            Pattern::Skyline => (0.90, 0.45),
            Pattern::Lanterns => (0.88, 0.60),
            Pattern::Stars => (0.25, 1.10),
            // Enough of the rest to tell what it is.
            Pattern::Scales => (0., 0.45),
            Pattern::Birch | Pattern::Blossom | Pattern::Canopy => (0., 0.60),
            Pattern::Abyss => (0., 0.90),
            Pattern::Aurora => (0., 1.25),
            Pattern::Midnight => (0., ASPECT),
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

/// What clear glass lets through: all as it is, but for the bright in the dark look and the dark
/// in the light one, which it holds back, so that text on it can be read.
pub fn held(rgb: [f32; 3], light: bool) -> [f32; 3] {
    let (y, (knee, most)) = (luminance(rgb), if light { (0.45, 0.70) } else { (0.05, 0.135) });
    let hold = |v: f32| if v <= knee { v } else { knee + (most - knee) * (1. - (-(v - knee) / (most - knee)).exp()) };
    if light {
        let dark = 1. - y;
        let k = hold(dark) / dark.max(1e-4);
        rgb.map(|v| 1. - (1. - v) * k)
    } else {
        let k = hold(y) / y.max(1e-4);
        rgb.map(|v| v * k)
    }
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
                // Dim the green behind additions and let the light trail off more gradually.
                let fade = smooth(0.14, 0.26, y);
                let green = mix(c[2], c[3], 0.61 * fade);
                // A curtain whose foot sweeps from the bottom left up into the top bar.
                let curtain = |col: Lab, low: f32, high: f32, to: f32, seed: f32, strength: f32| {
                    let sweep = smooth(to, -0.1, x + 0.10 * (noise(x * 5. + seed, seed) - 0.5));
                    let foot = high + (low - high) * sweep + 0.012 * (noise(x * 14. + seed, 3.) - 0.5);
                    let up = foot - y;
                    let sway = x + 0.03 * noise(y * 3. + seed, 4.);
                    let ray = 0.35 + 1.3 * noise(sway * 30. + seed, seed * 2.) * (0.4 + noise(sway * 8. + seed, 9.));
                    let tall = (0.05 + 0.50 * foot) * ray;
                    let body = if up > 0. { (-up / tall).exp() } else { (up / (0.012 + 0.105 * fade)).exp() };
                    let hue = mix(mix(green, c[3], smooth(0., 0.35, up / foot.max(0.05))), c[4], smooth(0.3, 0.95, up / foot.max(0.05)));
                    let intensity = (body * strength * (0.5 + 0.9 * noise(x * 3.5 + seed, 17.))).min(0.8);
                    mix(col, hue, intensity * (1. - 0.62 * fade))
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
            Pattern::Skyline => {
                // Keep the small lit windows in the header. Behind the lists, three rows
                // of larger rooftops stand out against the haze.
                let city = smooth(0.18, 0.085, y);
                let mut dusk = mix(c[1], c[3], smooth(0.22, 0.96, y));
                dusk = mix(dusk, c[4], 0.23 * glow(x, y, 0.17, 0.48, 0.31));
                let reach = smooth(0.86, 0.21, x);
                if reach > 0. && y > 0.20 {
                    for layer in 0..3 {
                        let k = layer as f32;
                        let width = 0.078 + 0.047 * k;
                        let u = x / width + 0.35 * k;
                        let id = u.floor() as i32 + layer * 171;
                        let roof = 0.31 + k * 0.17 + 0.20 * (hash(id, 4) - 0.5);
                        let edge = (u.fract().min(1. - u.fract()) * width).min(y - roof);
                        let body = mix(c[2], c[0], k * 0.45);
                        let mist = 0.14 * smooth(0., 0.17, y - roof) * (1. - k * 0.36);
                        dusk = mix(dusk, mix(body, c[5], mist), reach * smooth(-e, e, edge));
                    }
                }
                if city == 0. {
                    return dusk;
                }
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
                mix(dusk, col, city)
            }
            Pattern::Lanterns => {
                let mut col = mix(c[0], c[1], smooth(-0.2, 1.1, y + 0.3 * (noise(x * 2., 4.) - 0.5)));
                // Below the bar the strings give way to pools of amber light.
                let fade = smooth(0.14, 0.21, y);
                let amber = glow(x, y, 0.12, 0.29, 0.24) + 0.85 * glow(x, y, 0.46, 0.66, 0.22);
                let dusk = mix(col, c[2], 0.235 * amber);
                let dusk = mix(dusk, c[3], 0.19 * glow(x, y, 0.05, 0.78, 0.25) + 0.14 * glow(x, y, 0.55, 0.24, 0.22));
                if fade == 1. {
                    return dusk;
                }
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
                mix(col, dusk, fade)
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
            Pattern::Tides => {
                // Lines of foam follow the swell. The waves are closer together in the bar.
                let deep = smooth(0.74, 0.12, x);
                let swell = y / (0.082 + 0.10 * deep) + 0.34 * (x * 12. + y * 4.).sin() + 0.15 * (x * 21. - y * 7.).sin();
                let phase = swell + 0.18 * (x * 6. + y * 14.).sin();
                let crest = phase - phase.round();
                let water = mix(c[1], c[2], 0.5 + 0.5 * (x * 6. - y * 9.).sin());
                let band = (-crest.abs() * if crest < 0. { 6. } else { 15. }).exp();
                let depth = deep.max(smooth(0.19, 0.06, y));
                let col = mix(c[0], water, depth * (0.18 + 0.78 * band));
                let ripple = crest * 9.;
                let line = (ripple - ripple.round()).abs();
                let foam = smooth(0.10 + e * 100., 0., line) * (0.4 + 0.6 * band);
                mix(col, c[3], depth * foam * smooth(0.42, 0., crest.abs()) * 0.63)
            }
            Pattern::Solstice => {
                // A banded sun over wind-blown dunes. The horizon descends on the left.
                let left = smooth(0.88, 0., x);
                let horizon = 0.073 + 0.24 * left;
                let sky = mix(c[0], c[1], smooth(-0.09, horizon, y));
                let mut col = mix(sky, c[2], 0.78 * glow(x, y, BAR_FOCUS, 0.07, 0.19) + 0.25 * glow(x, y, 0.10, 0.36, 0.26));
                let (dx, dy) = (x - BAR_FOCUS, y - 0.053);
                let disc = smooth(0.038 + e, 0.038 - e, (dx * dx + dy * dy).sqrt());
                let stripe = (dy / 0.007 - (dy / 0.007).round()).abs();
                let gap = smooth(0.01, 0.09, y) * 0.3;
                let sun = mix(c[3], c[2], smooth(0.022, 0.081, y));
                col = mix(col, sun, disc * smooth(gap - e / 0.007, gap + e / 0.007, stripe));
                for i in 0..5 {
                    let k = i as f32;
                    let a = x * 14. + k * 2.4;
                    let dune = horizon + (0.021 + 0.116 * left) * k + (0.010 + 0.058 * left) * (a.sin() + 0.33 * (a * 1.8).cos());
                    let sand = mix(c[4], c[0], 0.18 + 0.20 * k);
                    let edge = (-(y - dune).abs() / (0.009 + 0.055 * left)).exp();
                    let lit = mix(sand, c[2], (0.29 + 0.29 * a.cos()) * edge);
                    col = mix(col, lit, smooth(-e, e, y - dune));
                }
                mix(c[0], col, left.max(smooth(0.31, 0.1, y)))
            }
            Pattern::Prism => {
                // The sharp bevels in the bar soften into broad, muted panes below.
                let fade = smooth(0.14, 0.24, y);
                let mut col = c[0];
                for (offset, slope, width, tint) in [
                    (0.06, 0.46, 0.38, c[1]), (0.44, -0.75, 0.27, c[2]), (0.26, -0.36, 0.17, c[3]),
                    (0.94, -0.94, 0.36, c[1]), (1.17, -1.65, 0.18, c[3]), (1.34, -1.32, 0.27, c[2]),
                ] {
                    let d = x - offset - slope * y;
                    let edge = e + 0.16 * fade;
                    let pane = smooth(-edge, edge, d) * smooth(width, 0., d);
                    let rim = (-d.abs() / 0.007).exp() * (1. - fade);
                    col = mix(col, tint, (0.72 - 0.43 * fade) * pane + 0.24 * rim);
                    col = mix(col, c[4], 0.38 * (1. - fade) * smooth(0.001 + e, 0., d.abs()));
                }
                mix(c[0], col, smooth(0.67, 0.18, x).max(smooth(0.24, 0.04, y)))
            }
            Pattern::Alpine => {
                let left = smooth(0.84, 0.1, x);
                let top = glow(x, y, BAR_FOCUS, 0.06, 0.34);
                let opening = glow(x, y, 0.17, 0.29, 0.27);
                let mut col = mix(c[0], c[1], 0.13 + 0.55 * top + 0.35 * opening);
                // The sun catches the western face of the ridge above the treetops.
                if y < 0.16 {
                    let dx = x - BAR_FOCUS;
                    let peak = 0.014 + 0.58 * dx.abs().min(0.11) + 0.015 * (fbm(x * 82., 12.) - 0.5);
                    let edge = peak.min(0.033 + 0.38 * (dx + 0.09).abs()).min(0.03 + 0.36 * (dx - 0.072).abs());
                    let face = (0.52 - dx * 8. + 0.40 * (noise(x * 75. + y * 49., 8.) - 0.5)).clamp(0., 1.);
                    let snow = smooth(0.055, 0.028, y + 0.019 * (fbm(x * 99., y * 65.) - 0.5));
                    let rock = mix(c[2], c[4], face * (0.23 + snow * 0.76));
                    col = mix(col, rock, smooth(-e, e, y - edge) * top * smooth(0.16, 0.11, y));
                }
                // The firs are smaller at the foot of the mountain and taller on the left.
                for i in 0..5 {
                    let k = i as f32;
                    let s = 0.008 + 0.007 * k * k;
                    let across = x / s + 7.1 * k;
                    let id = across.round() as i32 + i * 379;
                    let trunk = (across - across.round() + 0.18 * (hash(id, 3) - 0.5)).abs();
                    let slope = (x * 12.7 + k * 3.2).sin() + 0.39 * (x * 32. - k * 1.6).cos();
                    let ridge = 0.077 + k * 0.023 + 0.011 * k * k + left * (0.13 + 0.092 * k);
                    let foot = ridge + (0.012 + 0.064 * left) * slope;
                    let height = s * (1.15 + 1.50 * hash(id, 1));
                    let down = (y - foot + height) / height;
                    let branch = (down * 12. + hash(id, 2)).fract();
                    let spread = down * (0.30 + 0.19 * branch);
                    let tree = smooth(-e, e, s * (spread - trunk)).max(smooth(-e, e, y - foot));
                    let fir = mix(c[2], c[3], k * 0.25);
                    let mist = smooth(-0.02 - left * 0.06, 0.025 + left * 0.09, y - foot) * (0.46 - k * 0.1);
                    col = mix(col, mix(fir, c[1], mist), tree);
                }
                let edges = (0.74 * smooth(0.55, 0.1, x)).max(smooth(0.157, 0.076, y));
                let forest = mix(col, c[3], 0.74 * (1. - edges));
                // Below the bar, shade the firs so green additions stand out through the glass.
                let shade = smooth(0.13, 0.22, y) * smooth(0.85, 0.48, x);
                mix(forest, c[5], 0.65 * shade)
            }
            Pattern::Beacon => {
                let (dx, coast) = (x - BAR_FOCUS, 0.089);
                let mut water = mix(c[0], c[4], 0.58 * glow(x, y, 0.20, 0.27, 0.45) + 0.45 * glow(x, y, 0.34, 0.76, 0.42));
                // The sunset reflected between three headlands, in the panels on the left.
                if x < 0.85 && y > coast {
                    let reach = smooth(0.85, 0.36, x) * smooth(coast, 0.21, y);
                    let ripple = 0.033 * (y * 29. + x * 5.).sin() + 0.013 * (y * 58.).cos();
                    let light = glow(x + ripple, y * 0.24, 0.17, 0.07, 0.125) + 0.48 * glow(x - ripple, y * 0.3, 0.49, 0.14, 0.13);
                    water = mix(water, c[2], 0.27 * reach * light);
                    for (shore, slope, depth) in [(0.34, 0.36, 0.30), (0.57, -0.44, 0.56), (0.79, 0.52, 0.86)] {
                        let top = shore + slope * (x - 0.18) + 0.018 * (x * 21. + shore * 11.).sin();
                        let land = mix(c[4], c[0], depth);
                        let bank = smooth(-e, e, y - top) * smooth(shore + 0.09, shore + 0.05, y);
                        water = mix(water, land, reach * bank);
                    }
                }
                let mut col = water;
                if y < 0.5 {
                    let shimmer = 0.18 * glow(x, y, BAR_FOCUS, coast, 0.16) * (0.4 + noise(x * 31., y * 260.));
                    col = mix(water, c[2], shimmer);
                }
                if y < coast + e {
                    let haze = glow(x, y, 1.16, 0.094, 0.38);
                    let sky = mix(c[0], c[1], smooth(-0.02, coast, y));
                    let sky = mix(sky, c[2], 0.75 * haze * smooth(0.008, coast, y));
                    let cliff = 0.073 + 0.18 * dx.abs() + 0.012 * (fbm(x * 18., 4.) - 0.5);
                    col = mix(mix(sky, c[0], smooth(-e, e, y - cliff)), col, smooth(-e, e, y - coast));
                    // A striped lighthouse and the beam across the top bar.
                    let cone = smooth(0.003 + 0.18 * dx.abs(), 0., (y - 0.030 + 0.065 * dx).abs());
                    col = mix(col, c[3], 0.54 * cone * smooth(-0.48, 0., dx) * smooth(0.007, 0., dx));
                    let rect = |r: f32, a: f32, b: f32| smooth(r + e, r - e, dx.abs()) * smooth(-e, e, y - a) * smooth(-e, e, b - y);
                    let width = 0.005 + 0.09 * (y - 0.036);
                    let stripe = smooth(0.005 + e, 0.005 - e, (y - 0.053).abs());
                    let wall = mix(c[3], c[5], stripe);
                    col = mix(col, mix(wall, c[0], 0.55 * smooth(-0.003, 0.006, dx)), rect(width, 0.036, cliff + 0.002));
                    col = mix(col, c[0], rect(0.010, 0.034, 0.037).max(rect(0.008, 0.017 + dx.abs() * 0.85, 0.025)));
                    col = mix(col, c[3], 0.62 * glow(x, y, BAR_FOCUS, 0.03, 0.025));
                    col = mix(col, c[3], rect(0.005, 0.025, 0.034));
                }
                mix(col, c[2], 0.22 * glow(x, y, 0.014, 0.16, 0.29))
            }
            Pattern::Koi => {
                // Reflected light in the pond, with broad ripples behind the panels.
                let (u, v) = warp(x, y, 3., 0.048, 5.);
                let mut pond = mix(c[0], c[1], 0.13 + 0.72 * noise(u * 5., v * 3.));
                for (cx, cy, r) in [(0.23, 0.39, 0.18), (0.50, 0.84, 0.31), (0.22, 0.06, 0.082), (0.56, 0.09, 0.067), (1.22, 0.048, 0.11)] {
                    let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
                    let rim = (d - r).abs().min((d - 0.78 * r).abs());
                    pond = mix(pond, c[2], 0.88 * smooth(0.073 * r + e, 0., rim));
                }
                let mut col = mix(pond, c[1], 0.22 * smooth(0.04, 0.14, y));
                if y > 0.14 {
                    return col;
                }
                // The fish turn as they swim. From nose to tail, bend the centre line.
                for (cx, cy, len, turn, colour) in [
                    (0.056, 0.028, 0.093, 3.31_f32, c[4]), (0.53, 0.033, 0.111, -0.23, c[3]),
                    (0.76, 0.025, 0.095, 0.32, c[4]), (1.04, 0.038, 0.138, 3.02, c[3]),
                    (1.23, 0.033, 0.086, 0.24, c[4]), (1.55, 0.084, 0.092, 3.30, c[3]),
                ] {
                    let (dx, dy) = ((x - cx) / len, (y - cy) / len);
                    let t = 0.5 + dx * turn.cos() + dy * turn.sin();
                    if !(0.0..1.0).contains(&t) {
                        continue;
                    }
                    let side = dy * turn.cos() - dx * turn.sin() - 0.052 * (TAU * t).sin();
                    let edge = e / len;
                    let fins = (0.056 - (t - 0.26 - side.abs() * 0.86).abs()).min(0.18 - side.abs());
                    let tail = (0.048 - (side.abs() - 0.50 * (t - 0.77)).abs()).min(0.99 - t);
                    col = mix(col, colour, 0.76 * smooth(-edge, edge, fins.max(tail)));
                    let width = 0.30 * (t * (0.85 - t)).max(0.).sqrt() * (1.25 - 1.28 * t);
                    let marking = smooth(0.42, 0.56, noise(t * 7., side * 6. + cx * 24.)).max(smooth(0.25, 0.16, t));
                    let eye = ((t - 0.105).powi(2) + (side.abs() - 0.062).powi(2)).sqrt();
                    let body = mix(mix(c[2], colour, marking), c[5], smooth(0.015 + edge, 0.015 - edge, eye));
                    col = mix(col, body, smooth(-edge, edge, width - side.abs()));
                }
                col
            }
            Pattern::Rooftops => {
                // A row of canal houses, mirrored in the water below the quay.
                let sky = mix(c[0], c[1], smooth(0., 0.084, y));
                if y > 0.10 {
                    let ripple = 0.022 * (y * 28.).sin() + 0.009 * (y * 51.).sin();
                    let glow = noise((x + ripple) * 7., y * 1.5);
                    let reflection = mix(c[5], c[3], smooth(0.20, 0.80, glow));
                    let water = mix(reflection, c[1], 0.34 + 0.50 * noise(x * 3., y * 5.));
                    let col = mix(water, c[0], 0.24 * smooth(0.1, 0.38, y));
                    return mix(col, c[0], 0.66 * smooth(0.16, 0.10, y));
                }
                let street = x / 0.054;
                let id = street.floor() as usize;
                let u = (street.fract() - 0.5) * 0.054;
                // Clock tower above the quay, with a steep copper spire.
                if id == 19 {
                    let spire = (y - 0.003) * 0.47;
                    let stone = mix(c[6], c[2], smooth(0.040, 0.042, y));
                    let tower = mix(sky, stone, smooth(-e, e, spire.min(0.017) - u.abs()));
                    let face = (u * u + (y - 0.056).powi(2)).sqrt();
                    let dial = mix(tower, c[1], smooth(0.011 + e, 0.011 - e, face));
                    let hands = segment(u, y, (0., 0.056), (-0.004, 0.053)).0.min(segment(u, y, (0., 0.056), (0.006, 0.051)).0);
                    let col = mix(dial, c[6], smooth(0.001 + e, 0.001 - e, hands).max(smooth(0.092, 0.096, y)));
                    return mix(col, c[0], 0.66 * smooth(0.043, 0.064, y));
                }
                let height = 0.013 + 0.027 * hash(id as i32, 1);
                let peak = match id % 3 {
                    0 => u.abs() * 0.91,
                    1 => 0.006 * (u.abs() / 0.008).floor(),
                    _ => 0.017 * smooth(0.006, 0.020, u.abs()),
                };
                let roof = height + peak;
                let wall = c[2 + (id * 3 + id / 5) % 4];
                let pane = (0.0033 - ((u + 0.008).rem_euclid(0.016) - 0.008).abs()).min(0.0048 - ((y - height) % 0.017 - 0.010).abs());
                let trim = if id % 4 == 2 { c[6] } else { c[1] };
                let face = mix(wall, trim, 0.67 * smooth(-e, e, pane) * smooth(0.004, 0.009, y - roof));
                let house = mix(c[6], face, smooth(-e, e, y - roof - 0.003));
                let chimney = (0.003 - (u - 0.016).abs()).min(y - height - 0.003);
                let col = mix(sky, c[6], smooth(-e, e, chimney));
                let col = mix(col, house, smooth(-e, e, y - roof));
                // Mist over the quay: the houses stand out by their gables, for what lies on them to be read.
                mix(mix(col, c[6], smooth(0.092, 0.096, y)), c[0], 0.66 * smooth(0.043, 0.064, y))
            }
            Pattern::Orrery => {
                // A gilded planetarium on ivory. Wide orbital paths sweep down the left.
                let mut col = mix(c[0], c[1], 0.38 + 0.36 * (x * 7. + y * 4.).cos());
                let radius = ((x - 0.72).powi(2) + (y - 0.67).powi(2)).sqrt();
                let orbit = ((radius * 9.).fract() - 0.5).abs() / 9.;
                let quiet = smooth(0.06, 0.17, y);
                col = mix(col, c[4], (0.68 - 0.44 * quiet) * smooth(0.001 + e + 0.026 * quiet, 0., orbit));
                if y > 0.17 {
                    for (cx, cy, r, hue) in [(0.23, 0.32, 0.059, c[2]), (0.43, 0.76, 0.095, c[6]), (0.107, 0.9, 0.045, c[4])] {
                        let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
                        col = mix(col, hue, 0.16 * smooth(r + 0.016, r - 0.016, d));
                    }
                    return col;
                }
                col = scattered(x, y, 0.069, 7).fold(col, |col, (id, dx, dy)| {
                    let r = 0.004 + 0.006 * hash(id, 4);
                    let star = dx.abs().max(dy.abs()) + 3. * dx.abs().min(dy.abs());
                    mix(col, c[2], 0.76 * (1. - quiet) * smooth(r + e, r - e, star))
                });
                for (cx, cy, r, hue) in [
                    (0.041, 0.029, 0.014, c[4]), (0.49, 0.027, 0.015, c[6]), (0.78, 0.037, 0.020, c[2]),
                    (1.06, 0.034, 0.026, c[4]), (1.29, 0.026, 0.012, c[2]), (1.53, 0.080, 0.025, c[6]),
                ] {
                    let (dx, dy) = (x - cx, y - cy);
                    if dx.abs() > r * 2. {
                        continue;
                    }
                    let disc = (dx * dx + dy * dy).sqrt();
                    let band = dy + 0.33 * dx;
                    let light = smooth(r, -r, dx + 0.4 * dy);
                    let stripes = 0.10 * (band / r * 21.).cos();
                    let body = mix(c[3], hue, 0.38 + 0.51 * light + stripes);
                    col = mix(col, body, smooth(r + e, r - e, disc));
                    if r > 0.024 && (band > 0. || disc > r) {
                        let ring = ((dx * dx + (band * 4.).powi(2)).sqrt() - r * 1.68).abs();
                        col = mix(col, c[3], smooth(0.003 + e, 0.003 - e, ring));
                        col = mix(col, c[5], smooth(0.0017 + e, 0.0017 - e, ring));
                    }
                }
                col
            }
            Pattern::Regatta => {
                let sea = 0.052;
                if y > sea {
                    // The hulls break up in the water. Just broad strokes of light reach the panels.
                    let ripple = (x * 9. + y * 24.).sin() + 0.32 * (y * 51.).sin();
                    let light = 0.5 + 0.5 * (x * 16. + ripple).sin();
                    let water = mix(c[2], c[0], 0.17 + 0.64 * light);
                    let foam = smooth(0.6, 0.8, noise(x * 47., y * 560.)) * smooth(0.14, sea, y);
                    return mix(water, c[4], 0.58 * smooth(sea, 0.21, y) + 0.38 * foam);
                }
                let mut col = mix(c[0], c[1], smooth(0., 0.064, y));
                for (cx, h, sail) in [(0.56, 0.019, c[4]), (0.72, 0.031, c[5]), (0.97, 0.023, c[4]), (1.09, 0.046, c[5]), (1.26, 0.026, c[4])] {
                    let (u, v, edge) = ((x - cx) / h, (sea - y) / h, e / h);
                    if u.abs() > 0.7 {
                        continue;
                    }
                    let bow = 0.06 + 0.21 * u * u;
                    let hull = smooth(edge, -edge, (v - bow).abs() - 0.048) * smooth(0.56, 0.46, u.abs());
                    col = mix(col, c[3], hull);
                    let width = if u < 0. { 0.40 * (1. - v) } else { 0.49 * (0.94 - v * v) };
                    let cloth = (width - u.abs()).min(u.abs() - 0.023).min(v - 0.16 - 0.16 * u.abs());
                    col = mix(col, if u < 0. { c[4] } else { sail }, smooth(-edge, edge, cloth));
                }
                col
            }
            Pattern::Mesa => {
                let sky = mix(c[0], c[1], smooth(0., 0.09, y));
                let sun = ((x - 1.048).powi(2) + (y - 0.042).powi(2)).sqrt();
                let mut col = mix(sky, c[5], smooth(0.032 + e, 0.032 - e, sun));
                // Flat sandstone towers, one wall catching the late sun.
                if y < 0.30 {
                    for (cx, width, top) in [(0.47, 0.085, 0.036), (0.77, 0.027, 0.025), (0.85, 0.008, 0.041), (0.95, 0.040, 0.014), (1.21, 0.075, 0.028), (1.48, 0.07, 0.034)] {
                        let dx = x - cx;
                        let wall = width + 0.10 * (y - top) + 0.9 * (y - 0.049).max(0.);
                        let rock = (wall - dx.abs()).min(y - top) + 0.003 * (noise(x * 240., y * 30.) - 0.5);
                        let lit = smooth(-e, e, dx * (1.048 - cx).signum() - 0.31 * width);
                        col = mix(col, mix(c[3], c[2], lit), smooth(-e, e, rock) * smooth(0.30, 0.090, y));
                    }
                }
                // Rust-coloured foothills fading into the sand below.
                for i in 0..3 {
                    let k = i as f32;
                    let valley = smooth(0.89, 0., x);
                    let ridge = 0.064 + 0.019 * k + valley * (0.13 + 0.24 * k) + (0.013 + 0.070 * valley) * (x * 11. + 2. * k).sin();
                    let sand = mix(c[4], c[1], 0.09 * k + 0.69 * smooth(0.06, 0.26, y));
                    col = mix(col, sand, smooth(-e, e, y - ridge));
                }
                col
            }
            Pattern::Glacier => {
                let mut col = mix(c[0], c[1], smooth(0., 0.09, y));
                // The snow line crosses the folds of the mountains.
                if y < 0.15 {
                    for (cx, summit, slope) in [(0.12, 0.030, 0.35), (0.46, 0.021, 0.44), (0.82, 0.013, 0.37), (1.25, 0.023, 0.35), (1.04, 0.007, 0.52), (1.54, 0.015, 0.48)] {
                        let dx = x - cx;
                        let ridge = summit + slope * dx.abs() + 0.021 * (fbm(x * 54., cx * 42.) - 0.5);
                        let fold = dx + 0.31 * (y - summit) + 0.012 * (noise(y * 90., cx) - 0.5);
                        let snow = smooth(0.045, 0.022, y - summit + 0.038 * (fbm(fold * 93., y * 24.) - 0.5));
                        let face = if fold > 0. { mix(c[4], c[3], snow) } else { mix(c[3], c[2], snow) };
                        col = mix(col, face, smooth(-e, e, y - ridge));
                    }
                }
                let ice = x + 0.42 * y + 0.034 * (y * 13.).sin();
                let blue = mix(c[1], c[3], 0.62 * smooth(0.5, 0., (ice * 4.).fract()));
                let foot = 0.083 + 0.016 * (x * 19.).sin() + 0.006 * noise(x * 85., 3.);
                let moraine = mix(c[5], blue, smooth(0.07, 0.17, y));
                mix(col, moraine, smooth(-e, e, y - foot))
            }
            Pattern::Viaduct => {
                let mut col = mix(c[0], c[1], smooth(0., 0.087, y));
                for i in 0..4 {
                    let k = i as f32;
                    let depth = smooth(0.8, 0.07, x);
                    let slope = (x * 14. + 2.4 * k).sin() + 0.40 * (x * 32. + k).sin();
                    let hill = 0.045 + 0.014 * k + depth * (0.09 + 0.21 * k) + slope * (0.021 + 0.056 * depth);
                    let haze = mix(c[3], c[1], 0.33 + 0.47 * smooth(0., 0.08 + 0.26 * depth, y - hill));
                    col = mix(col, mix(c[2], haze, 0.32 * k), smooth(-e, e, y - hill));
                }
                if y < 0.13 {
                    // The arches of the railway bridge and a red express crossing it.
                    let arch = (x - 0.77).rem_euclid(0.056) - 0.028;
                    let opening = (arch * arch + (0.070 - y).max(0.).powi(2)).sqrt();
                    let stone = (opening - 0.023).min(y - 0.039);
                    // Mist in the valley: the piers stand out only near the rails, for what lies on them to be read.
                    let mist = 0.80 * smooth(0.046, 0.062, y);
                    col = mix(col, c[4], smooth(-e, e, stone) * smooth(0.13, 0.080, y) * (1. - mist));
                    if (0.77..1.075).contains(&x) && y < 0.039 {
                        let carriage = (x - 0.77) % 0.061;
                        let nose = 1.075 - x - 0.72 * (0.036 - y);
                        let body = (0.0077 - (y - 0.030).abs()).min(nose).min(carriage - 0.0015);
                        let window = (0.0025 - (y - 0.029).abs()).min(0.003 - (carriage % 0.010 - 0.005).abs());
                        let train = mix(c[5], c[1], smooth(-e, e, window));
                        col = mix(col, train, smooth(-e, e, body));
                    }
                }
                col
            }
            Pattern::Opal => {
                // Iridescent ribbons with a bright edge, opening into broad folds on the left.
                let mut col = mix(c[0], c[2], 0.43 * glow(x, y, 0.27, 0.02, 0.37));
                for i in 0..3 {
                    let k = i as f32;
                    let bend = x * (7.5 + k) + 2.1 * k;
                    let edge = 0.02 + 0.028 * k + 0.046 * bend.sin() + (0.075 + 0.26 * k) * smooth(0.78, 0.03, x);
                    let d = y - edge;
                    let hue = mix(c[i + 1], c[4], 0.45 + 0.40 * (bend * 0.61).cos());
                    let fold = mix(hue, c[0], smooth(0., 0.13 + 0.27 * k, d));
                    col = mix(col, fold, smooth(-e, e, d));
                    col = mix(col, c[4], 0.78 * smooth(0.004 + e, 0., d.abs()));
                }
                col
            }
            Pattern::Mist => {
                // Dawn in a pass. The sun peeks over the saddle between two lavender ridges.
                let d = ((x - 1.08).powi(2) + (y - 0.042).powi(2)).sqrt();
                let sky = mix(c[1], c[0], 0.75 * smooth(0.16, 0., y));
                let haze = mix(sky, c[4], 0.95 * (-(d / 0.25).powi(2)).exp());
                let mut col = mix(haze, c[5], smooth(0.031 + e, 0.031 - e, d));
                let pass = glow(x, 0., 1.08, 0., 0.16);
                for i in 0..5 {
                    let k = i as f32 / 4.;
                    let valley = smooth(0.83, 0.05, x);
                    let height = 0.036 + 0.068 * k + valley * (0.095 + 0.61 * k);
                    let slope = fbm(x * (5. - 2. * k) + i as f32 * 7., 8.3 * k) - 0.5;
                    let ridge = height + slope * (0.08 + 0.28 * valley) + 0.028 * pass;
                    let hill = mix(c[2], c[3], k);
                    let fog = 0.31 + 0.63 * smooth(0., 0.06 + 0.20 * valley, y - ridge);
                    col = mix(col, mix(hill, c[0], fog), smooth(-e, e, y - ridge));
                }
                col
            }
            Pattern::Sakura | Pattern::Blossom => {
                let night = self.pattern == Pattern::Sakura;
                let sky = if night {
                    let haze = 0.9 * glow(x, y, 0.12, 0.4, 0.45) + 0.86 * glow(x, y, 1.28, 0.04, 0.45);
                    let sky = mix(c[1], c[0], haze);
                    mix(sky, c[3], 0.28 * glow(x, y, 0.14, 0.25, 0.25) + 0.26 * glow(x, y, 1.28, 0.05, 0.22))
                } else {
                    mix(c[0], c[1], smooth(-0.1, 0.9, y))
                };
                let ground = if night && y > 0.09 { sakura_bough(sky, c, x, y, e) } else { sky };
                if night && y >= 0.17 {
                    return ground;
                }
                // At night the light falls where the top bar has no controls: before Fetch in the
                // title bar, and on the right below it. The other flowers are in shadow: as large
                // as the buttons, they would hide them.
                let light = |px: f32, py: f32| {
                    if !night {
                        return 1.;
                    }
                    let gap = smooth(1.02, 1.10, px) * smooth(1.28, 1.22, px) * smooth(0.050, 0.042, py);
                    gap.max(smooth(1.20, 1.28, px) * smooth(0.040, 0.050, py))
                };
                // How much of a flower's colour shows, in shadow and in the light.
                let shown = |lit: f32| 0.45 + 0.55 * lit;
                let mut col = sky;
                // A trunk on the left, a branch along the top, and twigs off it.
                let bough = |x: f32| if night {
                    // Down through the gap, and on under the buttons on the right.
                    let high = 0.011 + 0.016 * (x * 7.).sin() + 0.014 * noise(x * 6., 1.);
                    high + (0.060 + 0.006 * (x * 13.).sin() - high) * smooth(1.18, 1.36, x)
                } else {
                    0.030 + 0.030 * (noise(x * 3.2, 2.) - 0.5) + 0.010 * (x * 11.).sin()
                };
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
                        let lit = light(px, py);
                        let near = (-((py - bough(px)) / if night { 0.020 } else { 0.026 }).powi(2)).exp().max(0.8 * (-((px - trunk(py)) / 0.075).powi(2)).exp());
                        let density = if night {
                            0.30 + 1.05 * lit
                        } else {
                            1.
                        };
                        if hash(id, 1) > density * near * (0.35 + 0.6 * noise(px * 9., py * 9. + 3.)) * 1.25 {
                            return col;
                        }
                        let r = if night { 0.006 + 0.010 * hash(id, 2) } else { 0.0085 + 0.0055 * hash(id, 2) };
                        let (d, a) = ((dx * dx + dy * dy).sqrt(), dy.atan2(dx) + hash(id, 3) * TAU);
                        let petal = petal_radius(r, a);
                        let hue = mix(c[3], c[5], 0.75 * hash(id, 4) * smooth(0., 1., d / r) + 0.15);
                        let hue = mix(sky, lift(hue, -0.03 * layer as f32 * (1. - d / r)), shown(lit));
                        let col = mix(col, hue, smooth(petal + e, petal - e, d) * 0.96);
                        mix(col, c[4], smooth(0.22 * r + e, 0.16 * r, d) * 0.8 * lit)
                    });
                }
                // Petals on the wind.
                let flowers = scattered(x, y, 0.085, 150).fold(col, |col, (id, dx, dy)| {
                    let a = hash(id, 3) * TAU;
                    let (u, v) = (dx * a.cos() + dy * a.sin(), dy * a.cos() - dx * a.sin());
                    let r = 0.005 + 0.005 * hash(id, 2);
                    let d = (u * u + (v * 1.9).powi(2)).sqrt();
                    if hash(id, 1) < 0.5 { mix(col, c[3], 0.85 * shown(light(x - dx, y - dy)) * smooth(r + e, r - e, d)) } else { col }
                });
                if night { mix(flowers, ground, smooth(0.09, 0.17, y)) } else { mix(flowers, sky, 0.74 * smooth(0.065, 0.21, y)) }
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
                let col = leaves(col, x, y, e, 0.026, 3, &[c[5], c[6], c[5]], |px, py| {
                    let reach = 0.075 * smooth(0.40, 0.75, noise(px * 5., 5.)) + 0.16 * smooth(0.55, 0., px) * smooth(0.35, 0.8, noise(px * 8., 8.));
                    0.8 * smooth(reach + 0.015, reach - 0.015, py)
                }, (0.46, 1.6), 0.95);
                mix(col, c[2], 0.42 * smooth(0.055, 0.20, y))
            }
            Pattern::Canopy => {
                let lean = x + 0.30 * y;
                let sky = mix(c[0], c[1], smooth(0., 0.9, y + 0.3 * (noise(x * 2., y * 1.5) - 0.5)));
                // Sunlight between the leaves.
                let shaft = smooth(0.42, 0.75, noise(lean * 6., y * 0.3 + 2.) * 0.7 + noise(lean * 15., 4.) * 0.4);
                let col = mix(sky, c[2], 0.85 * shaft * smooth(1.1, 0.1, y));
                let reach = |px: f32, k: f32| 0.035 + 0.055 * noise(px * 5. + k, 5.) + 0.75 * smooth(0.50, 0.0, px) * (0.25 + noise(px * 7. + k, 8.));
                let col = leaves(col, x, y, e, 0.075, 2, &[c[3], c[4]], |px, py| 0.55 * smooth(reach(px, 3.) + 0.05, reach(px, 3.), py), (0.40, 1.3), 0.45);
                let col = leaves(col, x, y, e, 0.055, 3, &[c[4], c[5], c[4]], |px, py| 0.85 * smooth(reach(px, 0.), reach(px, 0.) - 0.03, py), (0.42, 1.3), 0.92);
                // Keep the sunlit foliage in the bar. Under the file list only its shadows remain.
                let light = mix(c[1], c[2], shaft * 0.6);
                mix(col, light, 0.82 * smooth(0.055, 0.16, y))
            }
            Pattern::Scales => {
                let size = 0.051;
                let (cx, cy, d) = scale(x, y, size);
                let (r, e) = (d / size, e / size);
                let ring = [0.94, 0.68, 0.42].iter().map(|&at| smooth(0.045 + e, 0.045 - e, (r - at).abs())).fold(0., f32::max);
                // Deep at the top and on the left.
                let deep = smooth(0.55, 0., cy).max(smooth(0.8, 0., cx)) * (0.45 + 0.75 * noise(cx * 4., cy * 2. + 4.));
                mix(mix(c[0], c[2], (0.25 + 0.75 * deep) * (0.4 + 0.6 * smooth(1., 0.1, r))), c[1], ring * (0.25 + 0.6 * deep) * (0.12 + 0.88 * smooth(0.095, 0.03, cy)))
            }
        }
    }
}

const TAU: f32 = std::f32::consts::TAU;

// ---- shapes ---------------------------------------------------------------------------

/// The bough that runs down the left in Sakura. Large, muted flowers show through the glass.
fn sakura_bough(mut col: Lab, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    if x > 0.65 {
        return col;
    }
    let trunk = 0.035 + 0.25 * (y - 0.32).powi(2) + 0.044 * (y * 9.).sin();
    let limb = 0.34 + 0.48 * x + 0.032 * (x * 12.).sin();
    let bark = smooth(0.035, 0.012, (x - trunk).abs());
    let fork = smooth(0.025, 0.008, (y - limb).abs()) * smooth(0.52, 0.05, x);
    col = mix(col, c[2], 0.68 * bark.max(fork));
    for (cx, cy, r, turn) in [
        (0.08, 0.26, 0.105, 0.4), (0.24, 0.32, 0.135, 0.1), (0.40, 0.45, 0.13, 0.7),
        (0.13, 0.48, 0.084, 0.9), (0.02, 0.62, 0.11, 0.3), (0.20, 0.76, 0.095, 0.8),
        (0.53, 0.24, 0.11, 0.5), (0.45, 0.83, 0.12, 0.1),
    ] {
        let (dx, dy) = (x - cx, y - cy);
        let d = (dx * dx + dy * dy).sqrt();
        if d > r + e {
            continue;
        }
        let edge = petal_radius(r, dy.atan2(dx) + turn);
        let tint = 0.20 + 0.10 * smooth(0., r, d);
        col = mix(col, c[3], tint * smooth(edge + e, edge - e, d) * smooth(1.03, 0.30, y));
    }
    col
}

fn petal_radius(r: f32, angle: f32) -> f32 {
    r * (0.62 + 0.38 * (2.5 * angle).cos().abs())
}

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
