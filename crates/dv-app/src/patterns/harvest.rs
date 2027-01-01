use super::{Lab, TAU, glow, grain, hash, lift, mix, scene::Scene, smooth, wash};

pub const PALETTE: &[u32] = &[0xffe4ae, 0xfff1cf, 0xf8d588, 0xd49047, 0xb8b669, 0x788657, 0x385951, 0x975038, 0xfff7dc, 0xef8752];
pub const SAMPLE: (f32, f32) = (0.90, 0.48);

fn hill(x: f32, k: f32) -> f32 {
    if k < 1. {
        return 78. + 7. * (0.0058 * x).sin() + 4. * (x * 0.012).sin();
    }
    84. + 161. * k + (32. + 14. * k) * (0.0058 * x + 2.43 * k).sin()
        + 19. * (x * 0.012 - 2. * k).sin()
}

pub fn draw(c: &[Lab]) -> Scene {
    let mut s = Scene::default();
    let trees = [(12., 9, 53., 0.), (330., 6, 62., 0.), (610., 5, 68., 0.),
        (890., 5, 64., 0.), (1040., 3, 40., 0.), (1268., 3, 54., 0.), (1500., 5, 46., 0.),
        (1010., 6, 104., 1.), (1340., 5, 112., 2.), (30., 2, 460., 3.), (560., 4, 130., 3.)];
    let each = || trees.into_iter().flat_map(|(x, count, h, k)| (0..count).map(move |j| (x, j, h, k, x + h * 0.53 * j as f32, h * (0.63 + hash(x as i32, j) * 0.46))));
    // Their shadows, along the slope.
    for (.., k, u, r) in each() {
        let (a, b) = (hill(u, k), hill(u + 0.6 * r, k));
        s.oval((u + r * 0.29, hill(u + r * 0.29, k) + r * 0.02), (r * 0.38, r * 0.027), (b - a).atan2(0.6 * r), true, c[6], 0.24);
    }
    s.layer();
    for (x, j, h, k, u, r) in each() {
        let y = hill(u, k);
        let ink = mix(c[6], c[5], hash(j, x as i32) * 0.58);
        s.line((u, y), (u, y - 0.4 * r), r * 0.045, c[6], 1.);
        s.oval((u, y - 0.52 * r), (r * 0.46, r * 0.099), TAU / 4., false, ink, 1.);
        s.oval((u - r * 0.034, y - 0.58 * r), (r * 0.41, r * 0.054), 1.62, true, c[4], 0.51);
        // The leaves of a tree near by are no larger.
        let fine = if h > 200. { 3. } else { 1. };
        for b in 0..(110. * fine * fine) as i32 {
            let t = hash(b, u as i32);
            let width = 0.105 * (1. - (2. * t - 1.).powi(2)).sqrt();
            let dx = width * (2. * hash(b, j) - 1.);
            let leaf = if dx < -0.02 { c[4] } else { c[6] };
            let z = (0.013 + 0.023 * hash(b, 61)) / fine;
            s.oval((u + r * dx, y - r * (0.09 + 0.87 * t)), (2. * r * z, r * z), 1.62, true, leaf, 0.58);
        }
    }

    // A farm beside the mill.
    for (x, k, side) in [(1066., 0.34, 1.), (1236., 0.44, -1.), (1208., 0.30, 1.)] {
        let y = hill(x, 0.) + 2.;
        let p = |u: f32, v: f32| (x + side * k * u, y + k * v);
        s.polygon(&[p(-40., 0.), p(-40., -34.), p(30., -34.), p(30., 0.)], c[8], 1.).toward(p(-40., 0.), p(30., 0.), c[0]);
        s.polygon(&[p(30., 0.), p(30., -34.), p(44., -56.), p(58., -34.), p(58., 0.)], c[3], 1.);
        s.polygon(&[p(-46., -32.), p(-34., -58.), p(44., -58.), p(30., -32.)], c[7], 1.).toward(p(0., -58.), p(0., -32.), c[9]);
        for u in [-28., -6., 12.] {
            s.polygon(&[p(u, -24.), p(u + 8., -24.), p(u + 8., -10.), p(u, -10.)], c[6], 0.9);
        }
    }
    // Bales on the stubble, apart from each other, each with its shadow.
    let mut bales: Vec<(f32, f32)> = Vec::new();
    for i in 0..26 {
        let x = if i < 15 { 1290. + 310. * hash(i, 71) } else { 330. + 660. * hash(i, 71) };
        let r = 3.6 + 2.2 * hash(i, 72);
        let y = hill(x, 0.) + 3. + 6. * hash(i, 73);
        if bales.iter().any(|&(at, size)| (at - x).abs() < 1.3 * (size + r)) {
            continue;
        }
        bales.push((x, r));
        s.oval((x + 1.3 * r, y + 0.1 * r), (1.5 * r, 0.3 * r), 0., false, c[6], 0.45);
        s.oval((x, y - 0.7 * r), (r, r), 0., false, c[3], 1.);
        s.oval((x - 0.24 * r, y - 0.76 * r), (0.72 * r, 0.84 * r), 0., false, c[2], 1.);
        s.oval((x - 0.24 * r, y - 0.76 * r), (0.34 * r, 0.42 * r), 0., false, c[3], 0.6);
    }

    for (x, scale) in [(1160., 0.74), (512., 0.60)] {
        let y = hill(x, 0.) + 5. * scale;
        s.oval((x + 5., y), (41. * scale, 4.5 * scale), 0., false, c[6], 0.49);
        let p = |u: f32, v: f32| (x + u * scale, y + v * scale);
        s.polygon(&[p(-27., 0.), p(-15., -68.), p(15., -68.), p(26., 0.)], c[8], 1.);
        s.polygon(&[p(6., 0.), p(4., -68.), p(15., -68.), p(26., 0.)], c[3], 1.);
        s.polygon(&[p(-22., -64.), p(0., -88.), p(22., -64.)], c[7], 1.);
        s.line(p(-6., -15.), p(-6., -4.), 8. * scale, c[7], 1.);
        s.dot(p(-6., -35.), 3. * scale, c[6], 1.);
        for j in 0..4 {
            let a = 0.61 + j as f32 * TAU / 4.;
            let arm = |t: f32, v: f32| p(a.cos() * t - a.sin() * v, a.sin() * t + a.cos() * v - 63.);
            s.line(arm(0., 0.), arm(57., 0.), 2.6 * scale, c[6], 1.);
            s.polygon(&[arm(18., 0.), arm(57., 0.), arm(57., 10.), arm(18., 8.)], c[7], 1.);
            for t in (20..57).step_by(5) {
                s.line(arm(t as f32, 1.), arm(t as f32, 8.), scale, c[1], 0.69);
            }
        }
        s.dot(p(0., -63.), 4. * scale, c[6], 1.);
    }
    s
}

pub fn at(s: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    let sun = ((x - 806.).powi(2) + (y - 31.).powi(2)).sqrt();
    let sky = mix(c[0], c[1], smooth(0., 134., y) + 0.21 * glow(x, y, 806., 31., 277.));
    let sky = mix(sky, c[9], smooth(25. + e, 25. - e, sun));
    let mut col = sky;
    for (j, hue) in [5, 2, 4, 2, 3, 4, 2].into_iter().enumerate() {
        let k = j as f32;
        let d = y - hill(x, k);
        if d < -e { continue }
        let base = mix(c[hue], c[1], 0.17 + 0.59 * smooth(0., 248., d));
        let focus = 620. + 536. * (k * 4.3).sin();
        let furrow = (x - focus) / (y * 0.00094 + 0.65) + 58. * (x * 0.008 + k).sin();
        let texture = wash(x * 0.28 + y * 0.051, y * 0.48 - x * 0.022);
        let shade = 0.013 * (furrow * 0.31).sin() + 0.043 * (texture - 0.5);
        col = mix(col, lift(base, shade), smooth(-e, e, d));
    }
    // A shadow falls on the ground, not on the sky over it.
    col = mix(sky, s.paint(0, col, x, y, e), smooth(-e, e, y - hill(x, 0.)));
    grain(s.paint(1, col, x, y, e), x, y, 0.034)
}
