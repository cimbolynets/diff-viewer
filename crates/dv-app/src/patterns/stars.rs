use super::{Lab, TAU, fbm, glow, grain, hash, mix, noise, scene::Scene, smooth, stars, wash};
use super::land::{firs, ripple};

pub const PALETTE: &[u32] = &[0x03050e, 0x0d1630, 0x3b3478, 0x96608e, 0xf2c9a8, 0xdfe7ff, 0xffd7a8, 0x070b16, 0x131c33, 0xff9b45, 0xffdf98, 0x030508, 0xb5542c, 0x3a5a8c];
pub const SAMPLE: (f32, f32) = (0.55, 0.80);

/// The far shore, and where the camp is on it.
const SHORE: f32 = 79.;
const CAMP: f32 = 1146.;

/// How far across the Milky Way a place in the sky is, and how far along it. `up` is above the
/// shore: the water shows what is higher than the picture.
fn way(x: f32, up: f32) -> (f32, f32) {
    let (u, v) = (x - 1010., up);
    let along = 0.93 * -u + 0.367 * v;
    let across = 0.367 * u + 0.93 * v - 0.00005 * along * along;
    (across + 46. * (fbm(along * 0.005, 2.) - 0.5), along)
}

fn sky(c: &[Lab], x: f32, up: f32, e: f32) -> Lab {
    let mut sky = mix(c[1], c[0], smooth(-20., 620., up));
    sky = mix(sky, c[13], 0.26 * smooth(90., 0., up));
    let (across, along) = way(x, up);
    let band = (-(across / 92.).powi(2)).exp();
    let core = (-(across / 40.).powi(2)).exp();
    if band > 0.01 {
        let cloud = fbm(x * 0.0090 + 3., up * 0.0090 + 1.);
        let fine = fbm(x * 0.030 + 9., up * 0.030);
        let warm = 0.45 + 0.4 * smooth(620., 0., along) + 0.2 * noise(along * 0.006, 7.) + 0.5 * smooth(640., 860., along);
        sky = mix(sky, c[2], 0.86 * band * smooth(0.16, 0.62, cloud));
        sky = mix(sky, c[3], 0.70 * core * smooth(0.28, 0.74, cloud + 0.3 * (fine - 0.5)) * (0.4 + 0.6 * warm));
        sky = mix(sky, c[4], 0.44 * core.powi(2) * smooth(0.44, 0.86, cloud + 0.5 * (fine - 0.5)) * warm);
        // Dust lanes split it lengthwise.
        let dust = smooth(0.48, 0.66, fbm(along * 0.0075 + 5., across * 0.026 + 0.5 * fine));
        sky = mix(sky, mix(c[0], c[7], 0.5), 0.72 * dust * (-((across - 8.) / 34.).powi(2)).exp());
    }
    sky = stars(sky, c[5], c[6], 0.001 * x, 0.001 * up, 0.001 * e, 1.3 + 1.1 * band);
    // More of them than can be told apart.
    let grit = hash((x * 1.3) as i32 + 7_000, (up * 1.3) as i32);
    mix(sky, c[5], 0.46 * band * smooth(0.965 - 0.02 * core, 1., grit))
}

pub fn draw(c: &[Lab]) -> Scene {
    let mut s = Scene::default();
    // The brightest stars, with a little flare, and two that fall.
    for (x, y, r, warm) in [(396., 15., 1.7, 0), (452., 30., 1.1, 1), (548., 12., 1.3, 0), (640., 24., 1.9, 0), (742., 9., 1.2, 1), (1066., 14., 1.9, 1), (1298., 24., 1.5, 0), (1364., 34., 1.5, 0), (1236., 8., 1.1, 0), (1474., 30., 1.2, 1), (1578., 33., 1.6, 0), (284., 38., 1.3, 0)] {
        let hue = if warm == 1 { c[6] } else { c[5] };
        s.dot((x, y), 4. * r, hue, 0.16).soft(3.4 * r);
        for (u, v) in [(4.6, 0.30), (0.30, 4.6)] {
            s.oval((x, y), (r * u, r * v), 0., true, hue, 0.72);
        }
        s.dot((x, y), r * 0.8, hue, 1.);
    }
    for (a, b, w) in [((1178., 5.), (1254., 20.), 1.7), ((470., 4.), (414., 15.), 1.1)] {
        s.taper(a, b, 0.2, w, c[5], 0.95).fading(b, a);
        s.dot(b, 0.8 * w, c[5], 1.);
        s.dot(b, 3. * w, c[5], 0.35).soft(2.5 * w);
    }
    s.layer();
    // The tent, lit from inside.
    let p = |u: f32, v: f32| (CAMP + 0.60 * u, SHORE + 1. - 0.60 * v);
    s.dot(p(10., 26.), 62., c[9], 0.20).soft(54.);
    s.polygon(&[p(-72., 0.), p(-22., 72.), p(44., 64.), p(92., 0.)], c[12], 1.).toward(p(-60., 10.), p(96., 0.), mix(c[12], c[11], 0.55));
    s.polygon(&[p(-72., 0.), p(-22., 72.), p(22., 0.)], c[9], 1.).toward(p(-22., 2.), p(-26., 72.), c[12]);
    s.polygon(&[p(-50., 0.), p(-22., 56.), p(5., 0.)], c[10], 0.95).toward(p(-22., 0.), p(-22., 58.), c[9]).soft(1.5);
    s.polygon(&[p(-34., 0.), p(-22., 64.), p(-7., 0.)], mix(c[12], c[11], 0.5), 0.6).toward(p(-34., 0.), p(-7., 0.), c[9]);
    for (a, b) in [(p(-22., 72.), p(44., 64.)), (p(-22., 72.), p(-72., 0.)), (p(-22., 72.), p(22., 0.)), (p(44., 64.), p(92., 0.))] {
        s.line(a, b, 1.1, c[10], 0.65);
    }
    for i in 1..4 {
        let t = i as f32 / 4.;
        s.line(p(-22. + 66. * t, 71. - 8. * t), p(22. + 70. * t, 0.), 0.7, c[11], 0.45);
    }
    for (a, b) in [(p(-22., 72.), p(-112., 0.)), (p(44., 64.), p(126., 0.))] {
        s.line(a, b, 0.6, c[8], 1.);
    }
    // Two by a small fire.
    let fire = (CAMP + 79., SHORE - 1.);
    s.dot(fire, 34., c[9], 0.34).soft(30.);
    for (u, h, w) in [(-3.4, 11., 3.2), (2.6, 15., 3.8), (0., 20., 3.5), (5., 9., 2.6)] {
        s.oval((fire.0 + u, fire.1 + 1. - h * 0.5), (h * 0.62, w), TAU / 4. + 0.02 * u, true, c[9], 0.95);
        s.oval((fire.0 + u, fire.1 + 2. - h * 0.34), (h * 0.36, w * 0.56), TAU / 4., true, c[10], 1.);
    }
    for i in 0..16 {
        let t = hash(i, 51);
        s.dot((fire.0 + 18. * (hash(i, 52) - 0.4) * (0.3 + t), fire.1 - 16. - 52. * t), 0.5 + 0.5 * hash(i, 53), c[10], 0.95 * (1. - t));
    }
    for (x, side, k) in [(fire.0 + 27., -1., 0.66), (fire.0 + 46., -1., 0.60)] {
        let q = |u: f32, v: f32| (x + side * k * u, fire.1 + 2. - k * v);
        let lit = mix(c[9], c[10], 0.3);
        s.polygon(&[q(-12., 0.), q(-15., 20.), q(-8., 33.), q(3., 32.), q(6., 14.), q(8., 0.)], c[11], 1.);
        s.taper(q(2., 6.), q(20., 17.), 8. * k, 6. * k, c[11], 1.);
        s.taper(q(20., 17.), q(24., 1.), 6. * k, 4.4 * k, c[11], 1.);
        s.dot(q(-1., 41.), 7.4 * k, c[11], 1.);
        for (a, b) in [(q(3.4, 31.), q(6.2, 15.)), (q(8., 11.5), q(20., 20.)), (q(23.4, 16.), q(27., 2.))] {
            s.line(a, b, 1.1, lit, 0.95).soft(0.3);
        }
        // And round the side of the head that is to the fire.
        let face = |i: i32| { let a = -0.62 + 0.31 * i as f32; q(-1. + 6.9 * a.cos(), 41. + 6.9 * a.sin()) };
        for i in 0..4 {
            s.line(face(i), face(i + 1), 1., lit, 0.95).soft(0.3);
        }
    }
    // A canoe drawn up on the other side.
    let q = |u: f32, v: f32| (CAMP - 108. + 0.62 * u, SHORE + 2. - 0.62 * v);
    s.polygon(&[q(-42., 13.), q(-34., 3.), q(0., 0.), q(34., 3.), q(43., 14.), q(30., 9.), q(0., 7.), q(-30., 9.)], mix(c[12], c[11], 0.35), 1.).toward(q(-40., 0.), q(44., 0.), c[12]);
    s.line(q(-41., 13.), q(0., 7.4), 0.7, c[9], 0.5);
    s.line(q(0., 7.4), q(42., 13.6), 0.7, c[9], 0.8);
    s.layer();
    // Stones along the near shore.
    for i in 0..60 {
        let t = hash(i, 11);
        let (x, y) = (1640. * hash(i, 12) - 20., 950. + 70. * t);
        let r = 12. + 40. * t * hash(i, 13) + 8. * hash(i, 14);
        s.oval((x, y + 0.1 * r), (r, 0.52 * r), 0., false, c[11], 1.);
        s.oval((x - 0.1 * r, y - 0.14 * r), (0.74 * r, 0.25 * r), -0.05, false, mix(c[8], c[13], 0.16), 0.85).soft(0.12 * r);
    }
    s
}

/// What stands over the shore, `up` above it. In the `water` the flares of the stars are lost.
fn above(s: &Scene, c: &[Lab], x: f32, up: f32, e: f32, water: bool) -> Lab {
    let y = SHORE - up;
    let mut col = sky(c, x, up, e);
    if !water {
        col = s.paint(0, col, x, y, e);
    }
    // Hills far off, then two rows of firs, taller to the sides of the camp.
    let hill = 21. + 26. * (noise(x * 0.008 + 1.9, 3.) - 0.3) + 7. * (fbm(x * 0.04, 1.) - 0.5);
    col = mix(col, mix(c[8], c[13], 0.34 - 0.20 * smooth(0., 30., hill - up)), smooth(-e, e, hill - up));
    for j in 0..2 {
        let k = j as f32;
        let size = 29. + 10. * k;
        if up < 1.9 * size {
            // Lower by the camp, and in places along the shore.
            let low = |x: f32| (1.2 * smooth(290., 130., (x - CAMP - 20.).abs())).max(0.9 - 1.3 * noise(x * 0.009 + 3. * k, 4.)).max(0.);
            let (tree, light) = firs(x, y, e, size, 70 + j, |x| SHORE + 1. + size * low(x));
            let warm = glow(x, y, CAMP + 30., SHORE - 10., 120.);
            let hue = mix(mix(c[8], c[7], 0.35 + 0.6 * k), c[13], 0.20 * light * (1. - 0.5 * k));
            col = mix(col, mix(hue, c[9], 0.34 * warm * light), tree);
        }
    }
    s.paint(1, col, x, y, e)
}

pub fn at(s: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    let down = y - SHORE;
    let col = if down < 0. {
        above(s, c, x, -down, e, false)
    } else {
        let side = ripple(x, y, down) * smooth(0., 60., down) * 0.8;
        let m = above(s, c, (x + side).clamp(0., 1599.), down * 0.98 + 0.3 * side.abs() + 0.5, e * 1.4, true);
        let water = mix(m, c[0], 0.14 + 0.10 * smooth(0., 300., down));
        // Firelight is drawn out towards the viewer.
        let wide = 15. + 0.10 * down;
        let streak = [(CAMP - 10., 1.), (CAMP + 79., 0.7)].iter().map(|&(at, k)| k * (-((x + 2.4 * side - at) / wide).powi(2)).exp()).sum::<f32>();
        let broken = smooth(0.28, 0.80, wash(x * 0.03, y * 0.42));
        let water = mix(water, c[9], (0.62 * streak * (0.35 + 0.65 * broken) * (-down / 120.).exp()).min(0.8));
        let glint = smooth(0.80, 0.96, wash(x * 0.018, y * 0.34)) * smooth(30., 200., down);
        let water = mix(water, c[13], 0.10 * glint);
        mix(water, c[11], 0.85 * smooth(3.2, 0., down))
    };
    let col = mix(col, c[13], 0.16 * smooth(0.42, 0.70, fbm(x * 0.005, y * 0.03)) * smooth(40., 0., down.abs()) * smooth(60., 220., (x - CAMP).abs()));
    grain(s.paint(2, mix(col, c[11], 0.5 * smooth(900., 1000., y)), x, y, e), x, y, 0.010)
}
