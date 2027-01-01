use super::{Lab, TAU, chip, fbm, glow, grain, hash, lift, mix, noise, scene::Scene, smooth, stars, wash};

pub const PALETTE: &[u32] = &[0x160a28, 0x5a2050, 0xf06a3e, 0xffdc8e, 0x0f0a20, 0x2c1740, 0xb8405a, 0x07060f, 0x3b2038, 0xc9b2e6];
pub const SAMPLE: (f32, f32) = (0.38, 0.84);

const SUN: (f32, f32, f32) = (571., 39., 34.);
const SEA: f32 = 48.;

/// A rock in the sea: its height over the water at a point, by where it stands.
fn stack(x: f32, at: f32, wide: f32, tall: f32, seed: f32) -> f32 {
    let u = (x - at) / wide;
    if u.abs() > 1.25 {
        return -99.;
    }
    let body = 1. - u.abs().powf(4.6) - 0.34 * smooth(-0.2, 0.9, u) + 0.62 * (noise(u * 1.9, seed) - 0.5) + 0.26 * (fbm(u * 5.5, seed + 3.) - 0.5) + 0.05 * wash(u * 17., seed);
    tall * body - 0.35 * tall * smooth(0.86, 1.25, u.abs())
}

const STACKS: &[(f32, f32, f32, f32, f32)] = &[
    // Where it stands and how wide, its height, where its foot is, and its shape.
    (424., 33., 36., 52., 3.), (470., 11., 18., 55., 5.), (1237., 27., 39., 56., 4.), (1280., 12., 22., 58., 5.),
    (122., 120., 191., 262., 7.), (326., 34., 74., 272., 9.), (1420., 128., 250., 560., 12.), (1276., 44., 96., 586., 14.),
];

pub fn draw(c: &[Lab]) -> Scene {
    let mut s = Scene::default();
    // A small boat on its way in.
    let p = |u: f32, v: f32| (1122. + u, 68. + v);
    s.polygon(&[p(-24., -5.), p(26., -7.), p(18., 4.), p(-18., 4.)], c[7], 1.);
    s.line(p(0., -4.), p(0., -56.), 1.5, c[7], 1.);
    s.polygon(&[p(0.5, -54.), p(0.5, -9.), p(28., -11.)], c[8], 1.).toward(p(0., 0.), p(28., 0.), c[6]);
    s.line(p(0., -8.6), p(28., -10.6), 1.1, c[7], 1.);
    s.polygon(&[p(-0.5, -49.), p(-1.6, -9.), p(-21., -8.)], c[8], 1.).toward(p(-1., 0.), p(-21., 0.), c[2]);
    s.taper(p(-0.5, -49.), p(-21., -8.), 0.5, 1., c[3], 0.8);
    s.polygon(&[p(0., -56.), p(-13., -55.), p(0., -52.)], c[6], 1.);
    for i in 0..9 {
        let y = 7. + 5. * i as f32;
        let w = 20. - 1.6 * i as f32;
        s.line(p(-w + 5. * hash(i, 1), y), p(w - 7. * hash(i, 2), y), 2., c[7], 0.5 - 0.05 * i as f32).soft(1.);
    }
    for (x, y, k, lift_by) in [(635., 22., 1.1, 5.), (687., 32., 0.9, 3.), (586., 20., 0.6, 5.5), (890., 26., 0.8, 4.), (360., 20., 1., 4.), (1008., 224., 1.9, 5.), (1081., 199., 1.4, 3.)] {
        for side in [-1., 1.] {
            s.taper((x, y), (x + side * 7. * k, y - lift_by * k), 2.1 * k, 1.5 * k, c[7], 1.);
            s.taper((x + side * 7. * k, y - lift_by * k), (x + side * 18. * k, y - (lift_by - 3.6) * k), 1.5 * k, 0.4, c[7], 1.);
        }
    }
    s
}

pub fn at(s: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    let sky = |x: f32, y: f32| {
        let mut col = mix(c[0], c[1], smooth(-25., 49., y));
        col = mix(col, c[6], 0.68 * smooth(0., 52., y) * glow(x, 0., SUN.0, 0., 1060.));
        col = mix(col, c[2], 0.78 * glow(0.36 * x, y, 0.36 * SUN.0, 57., 92.));
        let (dx, dy) = (x - SUN.0, y - SUN.1);
        let r = (dx * dx + dy * dy).sqrt();
        let band = ((dy + 42.) / 5.5).fract();
        let gap = 0.58 * smooth(-24., 10., dy);
        let open = if gap > 0. { smooth(gap - e / 5., gap + e / 5., (band - 0.5).abs() * 2.) } else { 1. };
        col = mix(col, mix(c[3], c[2], smooth(-22., 18., dy)), open * smooth(SUN.2 + e, SUN.2 - e, r));
        let cloud = smooth(0.54, 0.70, fbm(x * 0.0035 + 4., y * 0.05));
        mix(col, mix(c[1], c[6], 0.6), 0.66 * cloud * smooth(SUN.2 - 20., SUN.2 + 90., r))
    };
    let mut col = if y < SEA {
        stars(sky(x, y), c[9], c[3], 0.001 * x, 0.001 * y, 0.001 * e, 0.6 * smooth(70., 5., y) * (1. - glow(x, y, SUN.0, SUN.1, 420.)))
    } else {
        // Waves, longer and higher the nearer they are.
        let d = y - SEA;
        let near = d / (1000. - SEA);
        let z = (d + 14.).powf(0.52);
        let warped = z * 2.15 + 1.7 * noise(x * 0.006 / (0.25 + near), z * 0.55) + 0.35 * noise(x * 0.022 / (0.2 + near), z * 1.2);
        let swell = (warped * TAU * 0.5).sin();
        let chop = fbm(x * 0.020 / (0.16 + near), z * 3.4);
        let facet = 0.55 * swell + 1.3 * (chop - 0.5);
        let mut water = mix(c[4], c[5], 0.55 + 0.35 * swell);
        water = mix(water, c[1], 0.62 * smooth(0.05, 0.8, facet) * (0.35 + 0.65 * (-d / 420.).exp()));
        water = mix(water, c[6], 0.44 * smooth(0.2, 0.9, facet) * (-d / 330.).exp() * (0.3 + 0.7 * glow(x, 0., SUN.0, 0., 820.)));
        // The path of the sun: whole at the horizon, and broken up towards the viewer.
        let across = (x - SUN.0 - 30. * (wash(z * 2.7, 4.) - 0.5) * (1. + 2. * near)) / (50. + 200. * near.powf(0.8));
        let path = (-across * across * 1.2).exp();
        let glint = smooth(0.30 + 0.34 * near, 0.62 + 0.3 * near, facet + 0.42 * path);
        water = mix(water, c[2], (0.88 - 0.5 * near) * path * glint);
        water = mix(water, c[3], (0.80 - 0.42 * near) * path.powi(3) * smooth(0.5, 0.95, facet + 0.36 * path));
        let foam = smooth(0.80, 0.96, swell) * smooth(0.52, 0.72, fbm(x * 0.03 / (0.3 + near), z * 2.2 + 7.));
        water = mix(water, mix(c[9], c[6], 0.5), 0.30 * foam * smooth(0.04, 0.2, near));
        mix(water, c[6], 0.34 * smooth(20., 0., d))
    };
    for &(at, wide, tall, foot, seed) in STACKS {
        if (x - at).abs() > 1.3 * wide || y > foot + tall || y < foot - 1.3 * tall {
            continue;
        }
        let top = foot - stack(x, at, wide, tall, seed);
        let wash_line = foot + 0.05 * wide * (noise(x * 0.06, seed) - 0.5);
        if y < wash_line {
            // Broken faces, taller than wide, each turned its own way.
            let scale = 0.16 * wide + 5.;
            let (id, crack, _, _) = chip(x + 0.22 * (y - foot) + 9. * (noise(y * 0.05, seed) - 0.5), 0.36 * y, scale);
            let (small, _, _, _) = chip(x, 0.5 * y, 0.34 * scale);
            let side = smooth(-0.8, 0.9, (x - at) / wide * (SUN.0 - at).signum() + 0.8 * (hash(id, 3) - 0.5) + 0.5 * (hash(small, 4) - 0.5));
            let mut rock = mix(c[7], c[8], 0.14 + 0.62 * side);
            rock = mix(rock, mix(c[6], c[2], 0.4), 0.52 * side.powi(3));
            rock = mix(rock, c[7], 0.24 * smooth(0.05 * scale + e, 0., crack) + 0.45 * smooth(-0.24 * tall, 0., y - foot));
            rock = mix(rock, c[2], 0.55 * side * smooth(5., 0., y - top));
            col = mix(col, rock, smooth(-e, e, y - top));
        } else {
            // Its shadow in the water, and surf at its foot.
            let sway = 7. * (wash(x * 0.03, y * 0.3) - 0.5) * (1. + (y - foot) * 0.03);
            let below = foot + 0.6 * stack(x + sway, at, wide, tall, seed);
            col = mix(col, c[7], 0.62 * smooth(4., -4., y - below) * (0.6 + 0.4 * wash(x * 0.01, y * 0.4)));
            let surf = smooth(0.10 * wide, 0., y - wash_line) * smooth(1.06, 0.9, (x - at).abs() / wide) * smooth(0.3, 0.7, fbm(x * 0.09, y * 0.2));
            col = mix(col, mix(c[9], c[2], 0.35), 0.62 * surf);
        }
    }
    let col = mix(col, lift(c[4], -0.02), 0.34 * smooth(620., 1000., y));
    grain(s.over(col, x, y, e), x, y, 0.011)
}
