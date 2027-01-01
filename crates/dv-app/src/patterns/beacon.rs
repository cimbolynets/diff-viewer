use super::{Lab, TAU, chip, fbm, glow, grain, hash, lift, mix, noise, scene::Scene, smooth, stars, wash};

pub const PALETTE: &[u32] = &[0x0a0f22, 0x2c2c50, 0x86526a, 0xe08a6a, 0xfff0c2, 0x0c1a2c, 0x1d3a52, 0xb8402f, 0xe6dccb, 0x131522, 0x3a3644, 0x06080f, 0xffbf66, 0x8fb0c8, 0x28402f];
pub const SAMPLE: (f32, f32) = (0.72, 0.72);

const LAMP: (f32, f32) = (1164., 15.);
const SEA: f32 = 64.;

/// The top of the headland; it ends in a cliff over the sea.
fn head(x: f32) -> f32 {
    let rise = 80. - 15. * smooth(1230., 1600., x) + 3. * (noise(x * 0.03, 3.) - 0.5);
    let fall = (1096. - x).max(0.);
    rise + 0.20 * fall + 3.4 * (fall - 10. - 22. * noise(x * 0.06, 9.)).max(0.) + 22. * (wash(x * 0.10, 4.) - 0.5) * smooth(4., 30., fall)
}

/// Where the rock meets the water.
fn foot(x: f32) -> f32 {
    330. + 470. * smooth(1000., 1640., x) + 26. * (noise(x * 0.018, 6.) - 0.5) + 12. * (wash(x * 0.06, 2.) - 0.5)
}

/// Rocks that stand in the sea by themselves: where, half their width, and how high.
const STACKS: &[(f32, f32, f32, f32)] = &[(880., 330., 30., 74.), (806., 352., 14., 34.), (946., 420., 20., 40.), (150., 470., 74., 150.), (40., 520., 46., 84.), (236., 540., 22., 40.)];

pub fn draw(c: &[Lab]) -> Scene {
    let mut s = Scene::default();
    let (x, top) = LAMP;
    let base = head(x) + 2.;
    let p = |u: f32, v: f32| (x + u, top + v);
    // The tower, white with red bands, lit from the west.
    let high = base - top;
    let half = |v: f32| 5.6 + 4.6 * (v / high);
    for i in 0..5 {
        let (a, b) = (7. + (high - 7.) * i as f32 / 5., 7. + (high - 7.) * (i + 1) as f32 / 5.);
        let hue = if i % 2 == 0 { c[8] } else { c[7] };
        s.polygon(&[p(-half(a), a), p(half(a), a), p(half(b), b + 0.3), p(-half(b), b + 0.3)], mix(hue, c[3], 0.16), 1.).toward(p(-half(b), 0.), p(half(b), 0.), mix(hue, c[9], 0.78));
    }
    for v in [16., 29., 42.] {
        s.polygon(&[p(-1.3, v), p(1.3, v), p(1.3, v + 4.4), p(-1.3, v + 4.4)], c[12], 1.);
    }
    s.polygon(&[p(-2.6, high - 9.), p(2.6, high - 9.), p(2.6, high), p(-2.6, high)], c[9], 1.);
    // The gallery and the lamp room.
    s.polygon(&[p(-8.6, 5.4), p(8.6, 5.4), p(6., 8.4), p(-6., 8.4)], c[9], 1.);
    s.line(p(-9., 2.4), p(9., 2.4), 0.7, c[10], 1.);
    for i in 0..7 {
        let u = -8.4 + 2.8 * i as f32;
        s.line(p(u, 2.4), p(u, 5.6), 0.5, c[10], 1.);
    }
    s.polygon(&[p(-4.6, -5.4), p(4.6, -5.4), p(4.6, 5.), p(-4.6, 5.)], c[4], 1.).toward(p(0., 0.), p(0., 7.), c[12]);
    for u in [-4.6, 0., 4.6] {
        s.line(p(u, -5.4), p(u, 5.), 0.6, c[9], 0.9);
    }
    s.polygon(&[p(-6.2, -5.), p(-4., -8.6), p(0., -10.6), p(4., -8.6), p(6.2, -5.)], c[7], 1.).toward(p(-6., 0.), p(6., 0.), mix(c[7], c[9], 0.6));
    s.line(p(0., -10.6), p(0., -14.5), 0.8, c[9], 1.);
    s.dot(p(0., 0.), 5., c[4], 1.).soft(4.);
    // The keeper's house.
    let at = 1224.;
    let y = head(at) + 2.;
    let q = |u: f32, v: f32| (at + 0.66 * u, y + 0.66 * v);
    s.dot(q(-4., -14.), 44., c[12], 0.15).soft(38.);
    s.polygon(&[q(-44., -30.), q(40., -30.), q(40., 2.), q(-44., 2.)], mix(c[8], c[1], 0.30), 1.).toward(q(-44., 0.), q(40., 0.), mix(c[8], c[9], 0.62));
    s.polygon(&[q(-50., -28.), q(-38., -52.), q(34., -52.), q(46., -28.)], mix(c[7], c[9], 0.35), 1.).toward(q(0., -52.), q(0., -28.), mix(c[7], c[9], 0.7));
    s.polygon(&[q(18., -66.), q(27., -66.), q(27., -48.), q(18., -48.)], c[9], 1.);
    for (u, w) in [(-34., 13.), (-14., 13.), (22., 13.)] {
        s.polygon(&[q(u, -24.), q(u + w, -24.), q(u + w, -9.), q(u, -9.)], c[12], 1.).toward(q(u, -24.), q(u, -9.), c[4]);
        s.line(q(u + w / 2., -24.), q(u + w / 2., -9.), 0.8, c[9], 1.);
        s.line(q(u, -16.5), q(u + w, -16.5), 0.8, c[9], 1.);
    }
    s.polygon(&[q(4., -23.), q(15., -23.), q(15., 2.), q(4., 2.)], c[9], 1.);
    for i in 0..29 {
        let u = 1264. + 12. * i as f32;
        s.line((u, head(u) + 1.), (u, head(u) - 7.), 1.1, c[9], 1.);
        for v in [-5.6, -2.8] {
            s.line((u, head(u) + v), (u + 12., head(u + 12.) + v), 0.7, c[9], 1.);
        }
    }
    for i in 0..1100 {
        let u = 1092. + 530. * hash(i, 1);
        let v = head(u) + 1. + 34. * hash(i, 2).powi(2);
        let h = 2.6 + 5. * hash(i, 3);
        s.taper((u, v), (u - 1. - 3. * hash(i, 4), v - h), 0.9, 0.3, mix(c[14], c[10], hash(i, 5)), 0.85);
    }
    // A ship far out, and gulls in the beam.
    for (x, k) in [(716., 0.72), (462., 0.40)] {
        let r = |u: f32, v: f32| (x + k * u, SEA + 0.4 + k * v);
        s.polygon(&[r(-32., -7.), r(33., -8.), r(26., 1.), r(-28., 1.)], c[9], 1.);
        s.polygon(&[r(-22., -19.), r(-3., -19.), r(-3., -7.), r(-22., -7.)], c[9], 1.);
        s.line(r(10., -7.), r(10., -26.), 1.5 * k, c[9], 1.);
        for (u, v, red) in [(-18., -14., 0), (-12., -14., 0), (-6., -14., 0), (10., -27., 1), (29., -10., 0)] {
            s.dot(r(u, v), 5. * k, c[12], 0.3).soft(4. * k);
            s.dot(r(u, v), 1.8 * k, if red == 1 { c[7] } else { c[12] }, 1.);
        }
    }
    for (x, y, k) in [(918., 27., 0.95), (968., 15., 0.8), (1010., 32., 0.7), (604., 12., 0.7), (1330., 52., 0.8), (700., 236., 1.5), (610., 262., 1.2)] {
        for side in [-1., 1.] {
            s.taper((x, y), (x + side * 8. * k, y - 5. * k), 2.4 * k, 1.9 * k, c[13], 0.95);
            s.taper((x + side * 8. * k, y - 5. * k), (x + side * 20. * k, y - 1.4 * k), 1.9 * k, 0.4, c[13], 0.95);
        }
    }
    s
}

/// The beam: how much of its light there is at a point. It turns, and is seen from the side.
fn beam(x: f32, y: f32) -> f32 {
    let (dx, dy) = (x - LAMP.0, y - LAMP.1);
    let d = (dx * dx + dy * dy).sqrt().max(1.);
    let cone = |a: f32, wide: f32, far: f32| {
        let off = (dy.atan2(dx) - a + TAU * 1.5).rem_euclid(TAU) - TAU / 2.;
        (-(off / wide).powi(2)).exp() * (-d / far).exp() * smooth(3., 12., d)
    };
    cone(TAU / 2. - 0.012, 0.024, 820.) + 0.8 * cone(0.05, 0.036, 380.)
}

/// Broken rock, `d` below its top and `side` of it in the light: ledges, and gullies down to
/// the sea.
fn rock(c: &[Lab], x: f32, y: f32, d: f32, side: f32) -> Lab {
    let (id, crack, _, _) = chip(x + 0.34 * d + 16. * (noise(y * 0.02, 3.) - 0.5), 0.62 * y + 0.1 * x, 30.);
    let (small, fine, _, _) = chip(x + 0.2 * d, 0.7 * y, 12.);
    let gully = smooth(0.40, 0.64, fbm(x * 0.030 + 0.004 * d, y * 0.007));
    let rib = 1. - (2. * noise(x * 0.040 + 0.006 * d, y * 0.006 + 2.) - 1.).abs();
    let lit = smooth(-0.1, 1., 0.26 * hash(id, 3) + 0.30 * hash(small, 4) + 0.44 * rib.powi(2) + 0.34 * side - 0.40 * gully);
    let rock = mix(c[9], c[10], 0.10 + 0.72 * lit);
    let rock = mix(rock, mix(c[2], c[3], 0.45), 0.50 * lit.powi(2) * side);
    mix(rock, c[11], 0.16 * smooth(2., 0., crack) + 0.10 * smooth(1.2, 0., fine))
}

pub fn at(s: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    // The sun has gone down behind the left of the sea.
    const WEST: f32 = 250.;
    let mut col;
    if y < SEA {
        col = mix(c[0], c[1], smooth(-30., 60., y));
        col = mix(col, c[2], 0.80 * smooth(10., SEA, y) * (0.35 + 0.65 * glow(x, 0., WEST + 100., 0., 800.)));
        col = mix(col, c[3], 0.84 * glow(0.20 * x, y, 0.20 * WEST, SEA + 4., 78.));
        col = stars(col, c[13], c[4], 0.001 * x, 0.001 * y, 0.001 * e, 1.2 * smooth(56., 10., y) * smooth(500., 900., x));
        let cloud = smooth(0.48, 0.66, fbm(x * 0.0060 + 2., y * 0.060 + 4.));
        let under = smooth(0.48, 0.66, fbm(x * 0.0060 + 2., (y + 4.) * 0.060 + 4.));
        let hue = mix(mix(c[1], c[2], 0.35), c[3], 0.80 * (1. - under) * glow(x, 0., WEST, 0., 620.));
        col = mix(col, hue, 0.66 * cloud);
    } else {
        let d = y - SEA;
        let near = d / 900.;
        let z = (d + 6.).powf(0.55);
        let swell = (z * 3.1 + 2.6 * noise(x * 0.005 / (0.14 + near), z * 0.45) + 0.8 * noise(x * 0.02 / (0.14 + near), z * 1.1)).sin();
        let chop = fbm(x * 0.020 / (0.10 + near), z * 2.8);
        let facet = 0.55 * swell + 1.35 * (chop - 0.5);
        col = mix(c[5], c[6], 0.28 + 0.28 * facet);
        col = mix(col, mix(c[2], c[1], 0.3), 0.55 * smooth(16., 0., d));
        // The glow lies on the water as a road towards the viewer.
        let wide = 190. + 0.22 * d;
        let road = (-((x - WEST + 0.14 * d) / wide).powi(2)).exp();
        col = mix(col, mix(c[2], c[3], 0.35 + 0.45 * smooth(0.1, 0.9, facet)), (0.20 + 0.66 * smooth(-0.1, 0.7, facet)) * road * (0.34 + 0.66 * (-d / 420.).exp()));
        // Foam on the nearer crests, and where the sea breaks on the rocks.
        let crest = smooth(0.84, 0.98, swell) * smooth(0.50, 0.68, fbm(x * 0.022 / (0.3 + near), z * 1.8 + 3.));
        col = mix(col, c[13], 0.46 * crest * smooth(0.06, 0.3, near));
        let shore = if x > 985. { y - foot(x.max(1030.)) } else { ((985. - x).powi(2) + (y - 335.).powi(2)).sqrt() };
        let shore = STACKS.iter().fold(shore.abs() + 0.9 * (1030. - x).max(0.), |near, &(at, low, half, _)| near.min((((x - at).abs() - half).max(0.).powi(2) + (3. * (y - low)).powi(2)).sqrt() * 1.3));
        let (_, edge, _, _) = chip(x + 46. * fbm(x * 0.03, y * 0.03), y * 1.7 + 40. * fbm(x * 0.03 + 9., y * 0.03), 13.);
        let lace = smooth(4., 0.6, edge);
        let surge = 0.5 + 0.5 * (shore * 0.085 - 5. * noise(x * 0.012, y * 0.012)).sin();
        col = mix(col, mix(c[13], c[8], 0.3), (0.50 * lace * surge + 0.5 * smooth(20., 0., shore)) * smooth(130., 0., shore));
        for (i, &(at, low, half, high)) in STACKS.iter().enumerate() {
            let seed = i as f32 * 3.1;
            let u = (x - at) / half;
            if u.abs() > 1.4 || y > low + 8. || y < low - 1.3 * high {
                continue;
            }
            let top = low - high * (1. - u.abs().powf(2.6)).max(0.) * (0.62 + 0.76 * noise(x * 0.045 + seed, seed));
            let d = y - top;
            let low = low + 5. * (wash(x * 0.1, seed) - 0.5);
            col = mix(col, mix(rock(c, x, y, d, smooth(0.5, -0.9, u)), c[11], 0.4 * smooth(-40., 0., y - low)), smooth(-e, e, d) * smooth(-e, e, low - y));
        }
    }
    col = mix(col, c[4], (0.74 * beam(x, y) * (0.72 + 0.5 * fbm(x * 0.012, y * 0.05))).min(0.86));
    col = mix(col, c[4], 0.40 * glow(x, y, LAMP.0, LAMP.1, 34.));
    if x > 985. {
        let (top, low) = (head(x), foot(x));
        if y > top - e && y < low + e {
            let d = y - top;
            let mut stone = rock(c, x, y, d, smooth(1330., 1010., x));
            stone = mix(stone, c[11], 0.44 * smooth(-120., 0., y - low));
            // A cap of grass.
            let turf = mix(c[14], c[9], 0.40 + 0.34 * wash(x * 0.3, y * 0.14));
            stone = mix(stone, turf, smooth(34. + 30. * (fbm(x * 0.03, 5.) - 0.5), 18., d) * smooth(1076., 1098., x));
            stone = mix(stone, c[13], 0.5 * smooth(9., 0., low - y) * wash(x * 0.1, y * 0.2));
            col = mix(col, stone, smooth(-e, e, d) * smooth(-e, e, low - y));
        }
    }
    let col = mix(col, lift(c[5], -0.03), 0.34 * smooth(760., 1000., y));
    grain(s.over(col, x, y, e), x, y, 0.010)
}
