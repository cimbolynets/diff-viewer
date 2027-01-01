use super::{Lab, fbm, glow, grain, mix, noise, scene::Scene, smooth};
use super::land::{firs, first_seen};

pub const PALETTE: &[u32] = &[0xffe2c6, 0xf6b9a6, 0xc3b0d2, 0x8d90bd, 0x5f6c9c, 0xfff6e2, 0xff8e68, 0x43527f, 0xfbd3c2, 0xffffff];
pub const SAMPLE: (f32, f32) = (0.80, 0.60);

const SUN: (f32, f32, f32) = (1168., 37., 29.);

/// The rows of firs, the farthest first: where they stand, how large they are, and how far
/// through the colours of distance.
const ROWS: &[(f32, f32, f32)] = &[(66., 15., 0.16), (84., 27., 0.46), (140., 40., 0.34), (246., 74., 0.42), (392., 118., 0.52), (592., 172., 0.64), (836., 240., 0.78)];

fn slope(x: f32, k: f32) -> f32 {
    let fall = [0.006, -0.004, 0.05, -0.08, 0.11, -0.15, 0.17][k as usize] * (x - 820.);
    ROWS[k as usize].0 + fall - (12. + 13. * k) * (noise(x * (0.0076 - 0.0006 * k) + 3.1 * k, 5. * k + 2.) - 0.5) - (2. + k) * fbm(x * 0.02, k)
}

pub fn draw(c: &[Lab]) -> Scene {
    let mut s = Scene::default();
    // Cranes on their way north, necks out and legs behind.
    for (i, (x, y, k)) in [(520., 31., 0.84), (574., 23., 0.80), (626., 15., 0.74), (566., 40., 0.74), (676., 27., 0.70), (724., 17., 0.62), (760., 300., 1.9), (850., 268., 1.7), (868., 330., 1.7)].into_iter().enumerate() {
        let p = |u: f32, v: f32| (x + k * u, y + k * v);
        let up = if i % 2 == 0 { 1. } else { 0.45 };
        s.taper(p(-4., 0.), p(-21., 2.4), 1.5 * k, 0.6 * k, c[7], 0.95);
        s.taper(p(4., -0.5), p(18., -3.), 1.9 * k, 1. * k, c[9], 1.);
        s.taper(p(15., -2.5), p(23., -3.8), 1.3 * k, 0.5 * k, c[7], 1.);
        s.dot(p(17., -3.2), 1.2 * k, c[6], 1.);
        s.oval(p(0., 0.), (6.4 * k, 2.1 * k), -0.1, false, c[9], 1.);
        for (side, lift) in [(-1., up), (1., up * 0.9)] {
            s.polygon(&[p(3., -1.), p(1. + 2. * side, -10. * lift), p(-3. + 3. * side, -21. * lift), p(-8. + 2. * side, -18. * lift), p(-5., -8. * lift), p(-4., 0.5)], c[9], 1.);
            s.polygon(&[p(-1. + 2.6 * side, -16. * lift), p(-3. + 3. * side, -21. * lift), p(-8. + 2. * side, -18. * lift), p(-5.6, -11. * lift)], c[7], 0.92);
        }
    }
    s
}

pub fn at(s: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    let mut col = mix(mix(c[2], c[1], 0.45), c[0], smooth(-60., 90., y));
    col = mix(col, c[5], 0.80 * glow(0.6 * x, y, 0.6 * SUN.0, SUN.1, 190.));
    let cloud = smooth(0.50, 0.70, fbm(x * 0.0050 + 4., y * 0.050));
    col = mix(col, mix(c[1], c[8], 0.4), 0.60 * cloud * smooth(90., 30., y));
    let d = ((x - SUN.0).powi(2) + (y - SUN.1).powi(2)).sqrt();
    col = mix(col, mix(c[6], c[1], 0.40 * smooth(34., 70., y)), 0.92 * smooth(SUN.2 + e, SUN.2 - e, d));
    col = mix(col, c[6], 0.24 * (-(d - SUN.2).max(0.) / 30.).exp());
    let hidden = first_seen(ROWS.len(), |j| y - slope(x, j as f32) + 0.05 * ROWS[j].1 >= e);
    for (j, &(_, size, depth)) in ROWS.iter().enumerate().skip(hidden) {
        let k = j as f32;
        let foot = slope(x, k);
        if y < foot - 1.8 * size - 8. - 8. * k {
            continue;
        }
        let (tree, light) = firs(x, y, e, size, 60 + j as i32, |x| slope(x, k));
        let hue = mix(mix(c[2], c[3], smooth(0., 0.45, depth)), mix(c[4], c[7], 0.30 * depth), smooth(0.35, 1., depth));
        let hue = mix(hue, c[8], (0.26 - 0.10 * depth) * light);
        // Each slope stands in mist that the sun has warmed.
        let warm = mix(mix(c[0], c[8], 0.5), c[5], 0.62 * glow(0.7 * x, y, 0.7 * SUN.0, 190., 420.));
        let hollow = 0.62 + 0.70 * fbm(x * 0.0042 + k, y * 0.012 + 3. * k);
        let mist = (smooth(-0.58 * size, 20. + 15. * k, y - foot) * hollow).min(1.) * (0.99 - 0.10 * depth);
        let veil = 0.50 * (1. - depth).powf(1.6);
        col = mix(col, mix(hue, mix(warm, c[2], 0.12 * depth), mist.max(veil)), tree);
    }
    grain(s.over(col, x, y, e), x, y, 0.010)
}
