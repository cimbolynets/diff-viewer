use super::{Lab, fbm, glow, grain, mix, noise, scene::Scene, smooth};
use super::land::{Peak, face, firs, first_seen};

pub const PALETTE: &[u32] = &[0x18292b, 0x828d6f, 0x3d594f, 0x0a1b17, 0xffe3b4, 0x04100d, 0x203735, 0xc9c8a4, 0x3c6a55];
pub const SAMPLE: (f32, f32) = (0.80, 0.60);

const PEAKS: &[Peak] = &[
    Peak { at: (1166., 9.), left: 0.70, right: 0.72 }, Peak { at: (640., 15.), left: 0.62, right: 0.66 }, Peak { at: (1434., 47.), left: 0.56, right: 0.60 }, Peak { at: (462., 30.), left: 0.60, right: 0.58 },
    Peak { at: (1262., 44.), left: 0.70, right: 0.50 }, Peak { at: (1052., 42.), left: 0.58, right: 0.66 }, Peak { at: (806., 33.), left: 0.56, right: 0.50 }, Peak { at: (1560., 52.), left: 0.6, right: 0.5 },
    Peak { at: (928., 50.), left: 0.56, right: 0.6 }, Peak { at: (300., 46.), left: 0.5, right: 0.56 },
];

/// Where the trees of a slope stand: the nearer, the lower.
fn slope(x: f32, k: f32) -> f32 {
    let fall = [0.10, -0.14, 0.17, -0.10, 0.20, -0.24, 0.12][k as usize] * (x - 800.);
    84. + 62. * k + 17. * k * k + fall * (0.06 + 0.20 * k) - (14. + 24. * k) * (noise(x * (0.0062 - 0.0005 * k) + 2.3 * k, 4. * k + 1.) - 0.5)
}

pub fn draw(c: &[Lab]) -> Scene {
    let mut s = Scene::default();
    // Two eagles over the valley.
    for (x, y, k, tilt) in [(545., 17., 0.74, -0.16_f32), (592., 29., 0.42, 0.14), (1012., 13., 0.52, -0.1), (640., 300., 1.5, -0.1)] {
        let p = |u: f32, v: f32| (x + k * (u * tilt.cos() - v * tilt.sin()), y + k * (u * tilt.sin() + v * tilt.cos()));
        for side in [-1., 1.] {
            s.polygon(&[p(0., -2.4), p(side * 10., -5.6), p(side * 22., -6.), p(side * 31., -1.5), p(side * 25., -1.4), p(side * 29., 1.4), p(side * 21., 0.2), p(side * 10., 1.2), p(side * 2., 3.)], c[5], 0.92);
        }
        s.oval(p(0., 1.), (7. * k, 2.3 * k), tilt + 1.4, false, c[5], 0.95);
        s.polygon(&[p(-1., 4.), p(-3.6, 9.), p(3.6, 9.), p(1., 4.)], c[5], 0.92);
    }
    s
}

pub fn at(s: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    let glowing = glow(x, 1.6 * y, 1040., 40., 470.);
    let mut col = mix(c[0], c[1], 0.10 + 0.56 * glowing + 0.12 * smooth(300., 0., y));
    col = mix(col, c[7], 0.24 * smooth(0.48, 0.72, fbm(x * 0.0034, y * 0.019)) * glowing);
    let seed = |i: usize| 6. + 3.1 * i as f32;
    let front = if y < 420. { first_seen(PEAKS.len(), |i| PEAKS[i].below(x, y, seed(i)) >= e) } else { PEAKS.len() };
    for (i, peak) in PEAKS.iter().enumerate().skip(front) {
        let seed = seed(i);
        let d = peak.below(x, y, seed);
        if d < -e {
            continue;
        }
        let light = face(peak, x, y, seed);
        let wall = smooth(0.24, 0.78, light);
        let snow = smooth(0.50, 0.60, 0.46 * light + 0.5 * fbm(x * 0.06, y * 0.08) + 0.30 * smooth(110., 10., y) - 0.02);
        let mut rock = mix(c[6], c[2], 0.5 * wall);
        rock = mix(rock, mix(c[2], c[7], 0.3 + 0.5 * wall), 0.85 * snow);
        rock = mix(rock, c[4], 0.80 * wall * smooth(104., 20., y) * (0.25 + 0.75 * snow));
        rock = mix(rock, mix(c[0], c[1], 0.42), 0.86 * smooth(58., 124., y + 18. * noise(x * 0.014, 4.)));
        col = mix(col, rock, smooth(-e, e, d));
    }
    let size = |k: f32| 15. + 15. * k + 6.4 * k * k;
    let hidden = first_seen(7, |j| y - slope(x, j as f32) + 0.05 * size(j as f32) >= e);
    for j in hidden as i32..7 {
        let k = j as f32;
        let size = size(k);
        let foot = slope(x, k);
        if y < foot - 1.8 * size - 12. - 14. * k {
            continue;
        }
        let (tree, light) = firs(x, y, e, size, 40 + j, |x| slope(x, k));
        let depth = (k / 6.).powf(0.7);
        let hue = mix(mix(c[2], c[3], depth), c[8], light * (0.34 - 0.16 * depth));
        let hue = mix(hue, c[5], 0.55 * smooth(0.75, 1., depth));
        // The mist rises from the foot of each slope, and is thicker in the hollows.
        let hollow = 0.55 + 0.8 * fbm(x * 0.004 + k, y * 0.011 + 3. * k);
        let mist = (smooth(-0.55 * size, 44. + 30. * k, y - foot) * hollow).min(1.) * (0.96 - 0.62 * depth);
        let air = mix(mix(c[0], c[1], 0.44 - 0.34 * depth), c[6], 0.30);
        let veil = 0.56 * (1. - depth).powi(2);
        col = mix(col, mix(hue, air, mist.max(veil)), tree);
    }
    let col = mix(col, c[5], 0.42 * smooth(760., 1010., y));
    grain(s.over(col, x, y, e), x, y, 0.010)
}
