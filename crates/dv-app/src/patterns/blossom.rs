use super::{Lab, TAU, fbm, grain, hash, lift, mix, noise, scene::{Point, Scene}, smooth, wash};
use super::flora::{Habit, Twig, grow};

pub const PALETTE: &[u32] = &[0xf8f0e2, 0xefe2cd, 0xf2a08c, 0x2d2b33, 0x7d7a85, 0xc9405a, 0xf08c9a, 0xffe3df, 0x8e2440, 0xe8b64c, 0xb9b7bd, 0x6f8450, 0xa9b574, 0xfffaf0];
pub const SAMPLE: (f32, f32) = (0.68, 0.72);

const SUN: (f32, f32, f32) = (1138., 47., 38.);

/// A stroke of a dry brush: dark, with the paper showing between its hairs.
fn brush(s: &mut Scene, twig: &Twig, c: &[Lab], id: i32) {
    let n = twig.path.len() - 1;
    for (i, p) in twig.path.windows(2).enumerate() {
        let w = |i: usize| twig.thick(i as f32 / n as f32) * (0.78 + 0.5 * hash(id + i as i32, 2));
        let (a, b) = (w(i), w(i + 1));
        s.taper(p[0], p[1], a, b, c[3], 0.94).soft(0.5);
        let way = (p[1].1 - p[0].1).atan2(p[1].0 - p[0].0) + TAU / 4.;
        if a > 4. {
            for k in 0..(a * 0.7) as i32 {
                let off = a * (hash(id + k, 7 + i as i32) - 0.5) * 0.86;
                let move_by = |p: Point| (p.0 + off * way.cos(), p.1 + off * way.sin());
                s.line(move_by(p[0]), move_by(p[1]), 0.7, if hash(k, i as i32) < 0.45 { c[0] } else { c[4] }, 0.42 * hash(id + k, 9));
            }
            if hash(id, 40 + i as i32) < 0.5 {
                let off = a * 0.5;
                s.dot((p[0].0 + off * way.cos(), p[0].1 + off * way.sin()), a * 0.24, c[3], 0.95);
            }
        }
    }
}

/// A plum flower of five washes of colour, wet where they meet.
fn plum(s: &mut Scene, (x, y): Point, r: f32, c: &[Lab], id: i32) {
    let turn = TAU * hash(id, 1);
    let flat = 0.66 + 0.34 * hash(id, 2);
    let at = |a: f32, d: f32| (x + d * a.cos(), y + d * a.sin() * flat);
    let deep = mix(c[6], c[5], hash(id, 3));
    // On bare paper: what is behind it doesn't show through the wash.
    for i in 0..5 {
        let a = turn + TAU * i as f32 / 5.;
        s.oval(at(a, 0.56 * r), (0.455 * r, 0.425 * r), a, false, c[0], 1.);
    }
    for i in 0..5 {
        let a = turn + TAU * i as f32 / 5.;
        let m = at(a, 0.56 * r);
        s.oval(m, (0.47 * r, 0.44 * r), a, false, mix(deep, c[7], 0.5 * hash(id, 10 + i)), 0.86).toward(at(a, 0.1 * r), at(a, r), deep);
        s.oval(at(a, 0.50 * r), (0.30 * r, 0.27 * r), a, false, c[7], 0.38).soft(0.16 * r);
        s.oval(at(a + 0.2, 0.86 * r), (0.16 * r, 0.10 * r), a + 1.5, false, c[5], 0.42).soft(0.07 * r);
    }
    for i in 0..11 {
        let a = turn + TAU * (i as f32 + 0.6 * hash(id, 20 + i)) / 11.;
        let d = r * (0.36 + 0.26 * hash(id, 30 + i));
        s.line(at(a, 0.05 * r), at(a, d), 0.75, c[8], 0.85);
        s.dot(at(a, d), 0.065 * r, if i % 3 == 0 { c[8] } else { c[9] }, 1.);
    }
    s.dot((x, y), 0.1 * r, c[8], 0.9);
}

/// A tit on a twig, looking to `side`.
fn bird(s: &mut Scene, (x, y): Point, side: f32, k: f32, c: &[Lab]) {
    let p = |u: f32, v: f32| (x + side * k * u, y + k * v);
    let turn = |a: f32| if side > 0. { a } else { TAU / 2. - a };
    s.polygon(&[p(-9., -13.), p(-37., 7.), p(-34., 11.), p(-5., -5.)], c[3], 0.92);
    s.line(p(2., -4.), p(4., 2.), 1.3, c[3], 1.);
    s.line(p(-3., -4.), p(-2., 2.), 1.3, c[3], 1.);
    s.oval(p(0., -14.), (16. * k, 11.5 * k), turn(-0.5), false, c[13], 1.);
    s.oval(p(1., -11.), (13. * k, 8. * k), turn(-0.55), false, c[9], 0.55).soft(3. * k);
    s.oval(p(-7., -14.), (17. * k, 7. * k), turn(-0.5), true, c[11], 1.).toward(p(-20., -2.), p(4., -22.), c[12]);
    for i in 0..3 {
        let d = 3.4 * i as f32;
        s.line(p(-19. + d, -2. - 0.5 * d), p(-3. + d, -16. - 0.3 * d), 0.9, c[3], 0.75);
    }
    s.dot(p(10., -27.), 9. * k, c[3], 1.);
    s.oval(p(12., -24.5), (5.4 * k, 3.6 * k), turn(0.2), false, c[13], 1.);
    s.polygon(&[p(17.5, -28.5), p(25., -25.5), p(17.5, -24.)], c[3], 1.);
    s.dot(p(12.5, -29.), 1.5 * k, c[13], 1.);
}

pub fn draw(c: &[Lab]) -> Scene {
    let mut s = Scene::default();
    let habit = Habit { gnarl: 0.55, pull: 0.09, aim: 3.1, dense: 1.0, orders: 3 };
    let rise = Habit { gnarl: 0.55, pull: 0.05, aim: -0.5, dense: 1.0, orders: 3 };
    let boughs = [
        // Along the top on both sides, fine; and a large one on the left.
        grow((1634., 64.), 3.22, 560., 14., &Habit { dense: 1.5, pull: 0.12, aim: TAU / 2., ..habit }, 46),
        grow((236., 2.), 0.22, 700., 12., &Habit { dense: 1.5, pull: 0.13, aim: 0.04, ..habit }, 20),
        grow((-40., 760.), -1.1, 740., 40., &rise, 77),
        grow((1640., 250.), 2.7, 420., 19., &Habit { aim: 2.4, ..habit }, 12),
    ];
    // The left one comes in from above.
    brush(&mut s, &Twig { path: vec![(176., -20.), (236., 2.)], from: 13., to: 12., order: 0 }, c, 9);
    for (b, bough) in boughs.iter().enumerate() {
        for (k, twig) in bough.iter().enumerate().rev() {
            brush(&mut s, twig, c, (b * 500 + k * 11) as i32);
        }
    }
    let perch = |bough: &[Twig], x: f32| {
        let t = (0..=200).map(|i| i as f32 / 200.).min_by(|&a, &b| (bough[0].at(a).0.0 - x).abs().total_cmp(&(bough[0].at(b).0.0 - x).abs())).unwrap_or(0.);
        let (p, _) = bough[0].at(t);
        (p.0, p.1 - 0.4 * bough[0].thick(t))
    };
    let birds = [(perch(&boughs[1], 520.), -1., 0.74), (perch(&boughs[1], 474.), 1., 0.70)];
    for (buds, (b, bough)) in [true, false].into_iter().flat_map(|buds| boughs.iter().enumerate().map(move |b| (buds, b))) {
        let large = [0.60, 0.60, 1.9, 1.0][b];
        for (k, twig) in bough.iter().enumerate().filter(|(_, t)| t.order > 0) {
            for i in 0..(twig.path.len() as f32 / f32::max(large, 0.8)).ceil() as i32 {
                let id = (b * 3000 + k * 47) as i32 + i * 5 + 30_000;
                let (at, along) = twig.at(((i as f32 + hash(id, 1)) * f32::max(large, 0.8) / twig.path.len() as f32).min(1.));
                // The sun stays clear of them.
                if b < 2 && (at.0 - SUN.0).powi(2) + (at.1 - SUN.1).powi(2) < (SUN.2 + 4.).powi(2) && hash(id, 9) < 0.7 {
                    continue;
                }
                // And so do the feet of the birds.
                if birds.iter().any(|(p, ..)| (at.0 - p.0).abs() < 15. && (at.1 - p.1).abs() < 17.) {
                    continue;
                }
                match hash(id, 2) {
                    h if h < 0.38 && buds => {
                        let a = along + if i % 2 == 0 { 0.9 } else { -0.9 };
                        let m = (at.0 + 8. * large * a.cos(), at.1 + 8. * large * a.sin());
                        s.dot(m, (4.6 + 1.8 * hash(id, 3)) * large, mix(c[5], c[6], hash(id, 4)), 0.95).soft(0.7);
                        s.dot((m.0 - 1.4 * large, m.1 - 1.4 * large), 1.9 * large, c[7], 0.6).soft(1.);
                        s.oval((at.0 + 4. * large * a.cos(), at.1 + 4. * large * a.sin()), (3.4 * large, 2.2 * large), a, false, c[8], 0.95);
                    }
                    h if (0.38..0.78).contains(&h) && !buds => plum(&mut s, (at.0 + 7. * (hash(id, 5) - 0.5), at.1 + 7. * (hash(id, 6) - 0.5)), (13. + 8. * hash(id, 7)) * large, c, id),
                    _ => {}
                }
            }
        }
    }
    for (at, side, k) in birds {
        bird(&mut s, at, side, k, c);
    }
    // Petals in the air.
    for i in 0..26 {
        let at = (1600. * hash(i, 601), 240. + 720. * hash(i, 602));
        s.oval(at, (6. + 3. * hash(i, 603), 3.4), TAU * hash(i, 604), false, mix(c[6], c[7], hash(i, 605)), 0.8).soft(0.6);
    }
    s
}

/// The ridge of the far mountains, the farther one first.
fn far(x: f32, k: f32) -> f32 {
    62. + 20. * k - 74. * (noise(x * (0.0072 + 0.002 * k) + 7.3 * k, 8. + k) - 0.40) - 16. * (fbm(x * 0.05, 3. * k + 7.) - 0.5) - 3. * wash(x * 0.2, k)
}

pub fn at(s: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    // Paper, with its fibres.
    let fibre = smooth(0.80, 0.94, wash(x * 0.035 + y * 0.02, y * 0.55)) + smooth(0.84, 0.96, wash(x * 0.5, y * 0.03 - x * 0.02));
    let mut col = mix(c[0], c[1], 0.75 * fbm(x * 0.004, y * 0.004) + 0.16 * fibre);
    // The sun, in one wash: darker where the water dried at its rim. It stands behind the far
    // mountains, which are too thin in ink to cover it: nothing of it is painted below them.
    let d = ((x - SUN.0).powi(2) + (y - SUN.1).powi(2)).sqrt() + 7. * (fbm(x * 0.02, y * 0.02) - 0.5);
    let pooled = 0.66 + 0.24 * fbm(x * 0.011, y * 0.011 + 4.) + 0.22 * smooth(SUN.2 - 16., SUN.2 - 2., d);
    let over = smooth(1., -1., y - far(x, 0.).min(far(x, 1.)));
    col = mix(col, c[2], pooled * smooth(SUN.2 + 1.5, SUN.2 - 1.5, d) * over);
    // Hills in thinned ink, gone before they reach the ground: small ones far off, along the top.
    for j in 0..2 {
        let k = j as f32;
        let down = y - far(x, k);
        let strokes = 0.72 + 0.5 * fbm((x + 0.6 * down) * 0.09, down * 0.03 + k);
        col = mix(col, mix(c[10], c[4], 0.45 + 0.3 * k), ((0.34 + 0.20 * k) * strokes * (-down.max(0.) / (26. + 12. * k)).exp() * smooth(-1., 1., down) * 1.5).min(0.9));
    }
    for j in 0..3 {
        let k = j as f32;
        let h = 640. + 92. * k - 210. * (noise(x * 0.0024 + 3.7 * k, 5. * k + 1.) - 0.36) - 46. * (fbm(x * 0.014, 3. * k) - 0.5) - 9. * wash(x * 0.06, k);
        let down = y - h;
        let strokes = 0.72 + 0.5 * fbm((x + 0.6 * down) * 0.03, down * 0.01 + k);
        let ink = (0.26 + 0.17 * k) * strokes * (-down.max(0.) / (74. + 26. * k)).exp();
        col = mix(col, mix(c[10], c[4], 0.3 * k), ink * smooth(-2., 2., down) * 1.5);
    }
    let col = mix(col, lift(c[0], 0.01), 0.55 * smooth(0.48, 0.7, fbm(x * 0.003, y * 0.012 + 2.)) * smooth(600., 760., y));
    grain(s.over(col, x, y, e), x, y, 0.016)
}
