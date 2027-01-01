use super::{Lab, fbm, glow, grain, hash, lift, mix, noise, scene::Scene, smooth, stars, wash};
use super::land::{Peak, face, firs, first_seen};

pub const PALETTE: &[u32] = &[0x040816, 0x0b1a33, 0x35d08c, 0x1f8f9c, 0x7443bd, 0xd7e6ff, 0x101c36, 0x0a1224, 0x6f8fb8, 0x04080f, 0xff9fb8, 0xffc36e, 0x16263f];
pub const SAMPLE: (f32, f32) = (0.40, 1.10);

/// The mountain ridge the hut stands on: level on the right, and falling away to the left, where
/// the sky is open down to the far ranges.
fn ridge(x: f32) -> f32 {
    let fall = (960. - x).max(0.);
    80. + 0.0011 * fall * fall * (1. - 0.30 * smooth(300., 900., fall)) + 12. * (noise(x * 0.011, 3.) - 0.5) * smooth(1030., 900., x) + 4. * (noise(x * 0.02, 5.) - 0.5)
}

const FAR: &[Peak] = &[
    Peak { at: (1392., 30.), left: 0.58, right: 0.62 }, Peak { at: (1530., 42.), left: 0.60, right: 0.56 }, Peak { at: (1000., 46.), left: 1.5, right: 0.50 }, Peak { at: (1286., 50.), left: 0.56, right: 0.6 },
    Peak { at: (70., 742.), left: 0.56, right: 0.62 }, Peak { at: (300., 790.), left: 0.60, right: 0.56 }, Peak { at: (-60., 800.), left: 0.5, right: 0.5 }, Peak { at: (190., 826.), left: 0.56, right: 0.6 },
];

/// A curtain of light: how much higher than the first it hangs, how tall it is, its shape, and
/// how bright it is.
struct Curtain(f32, f32, f32, f32);

const CURTAINS: &[Curtain] = &[Curtain(0., 190., 3., 1.), Curtain(250., 250., 11., 0.66), Curtain(-170., 130., 19., 0.5)];

fn lights(c: &[Lab], sky: Lab, x: f32, y: f32) -> Lab {
    CURTAINS.iter().fold(sky, |col, &Curtain(lift_by, tall, seed, strong)| {
        // It is folded, so the same rays are seen closer together where it turns away.
        let bend = x + 70. * (fbm(x * 0.0040 + seed, seed) - 0.5) + 30. * (x * 0.0120 + seed).sin();
        let left = smooth(640., -40., x);
        // Its foot runs through the top on the right, and sweeps down on the left.
        let foot = 47. + 640. * left.powf(1.7) - lift_by * left + 34. * (fbm(bend * 0.005 + seed, 2. * seed) - 0.5) + 10. * (bend * 0.021 + seed).sin() + 5. * (bend * 0.052 + 2. * seed).sin();
        let up = foot - y;
        let tall = tall * (0.42 + 0.9 * left);
        if up < -50. || up > 2. * tall {
            return col;
        }
        let lean = bend + 0.10 * up;
        let ray = 0.42 + 0.66 * wash(lean * 0.080, seed) * (0.4 + 0.8 * wash(lean * 0.24, seed + 3.)) + 0.36 * wash(lean * 0.021, seed + 5.);
        let here = (0.30 + 0.70 * smooth(0.24, 0.62, fbm(bend * 0.0038 + 2. * seed, seed + 7.))) * strong;
        let reach = tall * (0.34 + 0.72 * ray);
        let body = if up > 0. { (-up / (0.62 * reach)).exp() } else { (up / 6.).exp() };
        let edge = (-(up / 7.).powi(2)).exp();
        let t = up / tall;
        let hue = mix(mix(c[2], c[3], smooth(0.10, 0.60, t)), c[4], smooth(0.40, 1.1, t));
        let col = mix(col, hue, (0.84 * body * ray * here).min(0.88));
        let col = mix(col, lift(c[2], 0.10), 0.50 * edge * ray * here);
        mix(col, c[10], 0.12 * (-((up + 7.) / 5.).powi(2)).exp() * ray * here)
    })
}

pub fn draw(c: &[Lab]) -> Scene {
    let mut s = Scene::default();
    // A red hut in the snow, its windows lit, smoke going straight up.
    let p = |u: f32, v: f32| (1166. + 1.5 * u, 80. + 1.5 * v);
    let red = mix(lift(c[10], -0.38), c[11], 0.10);
    for i in 0..12 {
        let t = i as f32 / 12.;
        s.oval(p(14. + 3. * (t * 6.).sin(), -31. - 22. * t), (2.4 + 4. * t, 3. + 3. * t), 0.4, false, c[8], 0.20 * (1. - t)).soft(2.5);
    }
    s.dot(p(-2., -8.), 52., c[11], 0.17).soft(46.);
    s.polygon(&[p(-17., -15.), p(12., -15.), p(12., 1.), p(-17., 1.)], red, 1.).toward(p(-17., 0.), p(12., 0.), mix(red, c[9], 0.35));
    s.polygon(&[p(12., 1.), p(12., -15.), p(19., -25.), p(26., -15.), p(26., 1.)], mix(red, c[9], 0.5), 1.);
    for i in 0..5 {
        s.line(p(-17., -12. + 3. * i as f32), p(12., -12. + 3. * i as f32), 0.5, c[9], 0.35);
    }
    s.polygon(&[p(10., -32.), p(15., -32.), p(15., -24.), p(10., -24.)], mix(c[9], c[8], 0.15), 1.);
    s.line(p(9.6, -32.3), p(15.4, -32.3), 2.2, c[5], 0.8);
    s.polygon(&[p(-21., -13.), p(-12., -27.), p(19., -27.), p(12.5, -13.)], c[5], 0.86).toward(p(0., -27.), p(0., -13.), c[8]);
    s.line(p(19., -27.), p(28.5, -13.6), 3.2, mix(c[8], c[5], 0.4), 1.);
    for u in [-12., -2.] {
        s.polygon(&[p(u, -11.), p(u + 6.4, -11.), p(u + 6.4, -4.), p(u, -4.)], c[11], 1.);
        s.line(p(u + 3.2, -11.), p(u + 3.2, -4.), 0.7, red, 1.);
        s.line(p(u, -7.5), p(u + 6.4, -7.5), 0.7, red, 1.);
    }
    s.polygon(&[p(16.5, -10.), p(21.5, -10.), p(21.5, 1.), p(16.5, 1.)], mix(c[11], c[9], 0.45), 1.);
    // Light on the snow before it.
    s.oval(p(-4., 9.), (50., 9.), 0.05, false, c[11], 0.30).soft(9.);
    // A track from the door down the slope.
    for i in 0..70 {
        let t = i as f32 / 70.;
        let (x, y) = (1194. + 60. * (t * 5.).sin() - 190. * t, 86. + 760. * t.powf(1.5));
        let w = 1. + 5. * t;
        s.oval((x + if i % 2 == 0 { -1.6 * w } else { 1.6 * w }, y), (w, 0.5 * w), 0.3, false, c[7], 0.55);
    }
    s
}

pub fn at(s: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    let mut col = mix(c[0], c[1], smooth(0., 760., y));
    col = stars(col, c[5], c[5], 0.001 * x, 0.001 * y, 0.001 * e, 1.1);
    let ground = ridge(x);
    if y < ground + 30. {
        col = lights(c, col, x, y);
        let seed = |i: usize| 4. + 2.9 * i as f32;
        let hidden = first_seen(FAR.len(), |i| FAR[i].below(x, y, seed(i)) >= e);
        for (i, peak) in FAR.iter().enumerate().skip(hidden) {
            let seed = seed(i);
            let d = peak.below(x, y, seed);
            if d < -e {
                continue;
            }
            let light = face(peak, x, y, seed);
            let wall = smooth(0.22, 0.80, light);
            let snow = smooth(0.42, 0.58, 0.46 * light + 0.46 * fbm(x * 0.05 + 3., y * 0.07) + 0.28 * smooth(90., 0., d));
            let rock = mix(mix(c[7], c[6], wall), mix(c[12], c[8], 0.24 + 0.52 * wall), 0.9 * snow);
            // Snow takes the colour of the light over it.
            let rock = mix(rock, c[2], 0.20 * snow * (0.35 + 0.65 * wall));
            col = mix(col, mix(rock, c[1], 0.7 * smooth(20., 150., d)), smooth(-e, e, d));
        }
    }
    // Firs along the ridge, and more of them, larger, on the slope below.
    let slope = |x: f32, k: f32| ridge(x) + 2. + [0., 90., 260., 520.][k as usize] + 0.10 * k * (1300. - x).max(0.) * 0.3 + 24. * k * (noise(x * 0.006, 2. + k) - 0.5);
    if y > ground - e {
        let d = y - ground;
        let fold = fbm(x * 0.004 + 0.002 * y, y * 0.009);
        let mut snow = mix(c[12], c[8], 0.24 * smooth(0.30, 0.72, fold) + 0.30 * (-d / 40.).exp());
        snow = mix(snow, c[2], 0.16 * (0.4 + 0.6 * smooth(0.35, 0.7, fold)) * (0.5 + 0.5 * (-d / 260.).exp()));
        snow = mix(snow, c[0], 0.62 * smooth(60., 700., d) + 0.20 * smooth(0.52, 0.36, fold));
        let drift = smooth(0.80, 0.96, wash(x * 0.012 + 0.02 * y, y * 0.07));
        snow = mix(snow, c[8], 0.14 * drift);
        col = mix(col, snow, smooth(-e, e, d));
    }
    let rows = [(25., 25), (52., 26), (100., 27), (190., 28)];
    for (j, &(size, seed)) in rows.iter().enumerate() {
        let k = j as f32;
        let foot = |x: f32| slope(x, k);
        if y < foot(x) - 1.9 * size - 20. {
            continue;
        }
        // In groups, with the snow open between them, and none before the hut.
        let here = |x: f32| noise(x * (0.012 - 0.002 * k) + 5. * k, 8.) + 0.5 * smooth(560., 200., x) - if j < 2 { 0.9 * smooth(150., 60., (x - 1172.).abs()) } else { 0.35 * smooth(360., 120., (x - 1000.).abs()) };
        let under = |x: f32| foot(x) + if here(x) > 0.46 { 0. } else { 4000. };
        let (tree, light) = firs(x, y, e, size, seed, under);
        if tree > 0. {
            // Those on the ridge stand against the sky, as dark as they are: dots of light on the
            // tips alone would be all there is to see.
            let lit = smooth(0.34, 0.9, light) * (0.4 + 0.6 * wash(x * 0.10, y * 0.14)) * if j == 0 { 0.12 } else { 1. };
            let hue = mix(mix(c[7], c[9], 0.4 + 0.15 * k), mix(c[8], c[5], 0.2), (0.62 - 0.08 * k) * lit);
            col = mix(col, hue, tree * smooth(foot(x) - 0.06 * size, foot(x) - 0.10 * size, y));
        }
    }
    let col = s.over(col, x, y, e);
    let flakes = hash((x * 0.5) as i32, (y * 0.5) as i32);
    let off = ((x * 0.5).fract() - 0.5).hypot((y * 0.5).fract() - 0.5);
    let col = mix(col, c[5], 0.14 * smooth(0.9985, 1., flakes) * smooth(0.5, 0.2, off));
    grain(mix(col, c[2], 0.05 * glow(x, y, 120., 360., 420.)), x, y, 0.009)
}
