use super::{Lab, fbm, glow, grain, mix, noise, scene::Scene, smooth, stars, wash};

pub const PALETTE: &[u32] = &[0x050816, 0x26335b, 0x59486d, 0x141c34, 0x080e1a, 0x03060c, 0x99badd, 0xe9e6d8];
pub const SAMPLE: (f32, f32) = (0.62, 0.80);

const MOON: (f32, f32, f32) = (1168., 28., 24.);

/// The ranges, the farthest first: how large one is drawn, where in its rock it begins, and how
/// far down it stands.
const RANGES: &[(f32, f32, f32)] = &[(0.34, 2440., -24.), (0.46, 300., 40.), (0.74, 1900., 118.), (1.50, 2600., 500.)];

/// A sea of cloud between the far ranges and the near one, seen from above and lit by the moon.
fn clouds(c: &[Lab], col: Lab, x: f32, y: f32) -> Lab {
    let d = y - 268. - 46. * (noise(x * 0.0052, 9.) - 0.5) - 30. * (fbm(x * 0.016, 4.) - 0.5);
    if d < 0. {
        return col;
    }
    // Smaller and flatter the farther off.
    let near = 0.22 + d / 620.;
    let (u, v) = ((x - 800.) * 0.0042 / near, 7. * near.ln());
    let drift = 0.9 * (fbm(u * 0.7 + 4., v * 0.8) - 0.5);
    let swell = |v: f32| fbm(u + drift, v + 1.6 * drift);
    let high = swell(v);
    // The side of a bank that faces the moon is bright, its back lies in shade.
    let lit = smooth(-0.05, 0.13, swell(v + 0.22) - high) * smooth(0.36, 0.60, high);
    let under = (-((x - MOON.0) / (300. + 0.7 * d)).powi(2)).exp();
    let deep = mix(mix(c[1], c[3], 0.58), c[0], 0.36 * smooth(0., 560., d));
    let hue = mix(deep, mix(c[1], c[6], 0.36), smooth(0.34, 0.66, high) * (0.34 + 0.30 * under));
    let hue = mix(hue, c[6], lit * (0.10 + 0.34 * under));
    mix(col, hue, smooth(0., 42., d) * 0.97)
}

/// Fractured ridgelines. A gully higher up the slope casts its shadow diagonally
/// down the face, so the folds of the snow follow the silhouette.
fn ridge(x: f32, layer: f32) -> f32 {
    let v = layer * 7.3;
    range(x, layer) - 54. * fbm(x * 0.027, v + 3.) - 13. * noise(x * 0.18, v)
}

/// The same without its crags.
fn range(x: f32, layer: f32) -> f32 {
    let v = layer * 7.3;
    let peak = 1. - (2. * noise(x * 0.002 + 3., v) - 1.).abs();
    188. + 141. * peak - 211. * noise(x * 0.004, v)
}

pub fn draw(_: &[Lab]) -> Scene {
    Scene::default()
}

pub fn at(_: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    let mut col = mix(c[0], c[1], smooth(-60., 120., y));
    col = mix(col, c[2], 0.50 * smooth(30., 130., y));
    col = mix(col, c[6], 0.46 * glow(x, y, MOON.0, MOON.1, 130.));
    if y < 240. {
        col = stars(col, c[6], c[7], x * 0.001, y * 0.001, e * 0.001, 1.1 * smooth(90., 20., y));
        let r = ((x - MOON.0).powi(2) + (y - MOON.1).powi(2)).sqrt();
        let maria = fbm(x * 0.05, y * 0.05);
        col = mix(col, c[7], smooth(MOON.2 + e, MOON.2 - e, r) * (0.66 + 0.3 * maria));
    }

    col = ranges(c, col, x, y, e, 0..3);
    if y > 150. {
        col = clouds(c, col, x, y);
        col = ranges(c, col, x, y, e, 3..4);
    }
    grain(col, x, y, 0.013)
}

/// Some of the ranges, over what is behind them.
fn ranges(c: &[Lab], mut col: Lab, x: f32, y: f32, e: f32, which: std::ops::Range<usize>) -> Lab {
    let sky = col;
    let mut coverage = 0.;
    for j in which.rev() {
        let (size, from, low) = RANGES[j];
        let k = j as f32;
        // In the measure of its own rock.
        let (u0, v0, e0) = (x / size + from, (y - low) / size, e / size);
        if v0 < -40. { continue }
        let d = v0 - ridge(u0, k);
        if d < -e0 { continue }
        let far = 1. - k / 3.;
        let mut rock = mix(c[3], c[5], k * 0.30);
        if d < 260. {
            let moon = (MOON.0 - 20.) / size + from;
            let slant = 1.5 * smooth(moon - 90., moon + 90., u0) - 0.75;
            let erosion = wash((u0 - v0 * slant) * 0.22, v0 * 0.094);
            let scree = fbm((u0 - v0 * slant * 0.7) * 0.088, v0 * 0.037);
            let u = u0 - d * slant + 7. * (erosion - 0.5);
            let shadow = ridge(u - 22. * slant, k) - ridge(u, k);
            let edge = shadow + 20. * erosion + 54. * scree - 22. - d * 0.30;
            let snow = smooth(-2., 2., edge) * smooth(190., 0., d);
            rock = mix(rock, c[6], snow * (0.10 + 0.60 * far.powf(1.3)) * (0.60 + 0.72 * scree));
        }
        // It lies level: by the distance from the crags it would hang from each in a streak.
        let mist = smooth(20., 250., v0 - range(u0, k)) * smooth(0., 60., d) * (0.30 + 0.48 * far);
        rock = mix(rock, c[1], mist);
        let cover = smooth(-e0, e0, d) * (1. - coverage);
        for i in 0..3 {
            col[i] += (rock[i] - sky[i]) * cover;
        }
        coverage += cover;
        if coverage >= 1. { break }
    }
    col
}
