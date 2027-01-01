use super::{Lab, TAU, chip, fbm, glow, grain, hash, lift, mix, noise, scene::{Point, Scene, rounded}, smooth, wash};

pub const PALETTE: &[u32] = &[0x01080f, 0x053040, 0x1b7f8c, 0x9ef0e2, 0x0b2a3a, 0x174a5c, 0x5fa9b4, 0x030f18, 0x7a5ad0, 0xf08ad0, 0x8fd0ff, 0x02060b];
pub const SAMPLE: (f32, f32) = (0.38, 0.91);

/// A humpback from its nose, `long` from there to where its tail begins.
fn whale(s: &mut Scene, nose: Point, angle: f32, long: f32, c: &[Lab], far: f32) {
    let (sin, cos) = angle.sin_cos();
    let p = |u: f32, v: f32| {
        // The body is bent a little, tail down.
        let v = v + 0.10 * (1. - u).powi(2) - 0.02;
        let (u, v) = ((u - 1.) * long * 0.5, v * long * 0.5);
        (nose.0 + u * cos - v * sin, nose.1 + u * sin + v * cos)
    };
    let deep = |v: Lab| mix(v, c[1], far);
    let (back, belly) = if nose.1 < 80. { (c[7], mix(c[6], c[3], 0.52)) } else { (deep(c[4]), deep(c[6])) };
    // The far fin, and the flukes.
    s.polygon(&rounded(&[p(0.40, 0.10), p(0.30, 0.24), p(0.16, 0.36), p(0.04, 0.42), p(0.08, 0.32), p(0.20, 0.14)]), mix(back, deep(c[7]), 0.5), 1.);
    s.polygon(&rounded(&[p(-0.84, -0.02), p(-0.96, -0.09), p(-1.10, -0.22), p(-1.25, -0.27), p(-1.20, -0.15), p(-1.08, -0.04), p(-1.01, 0.01), p(-1.09, 0.07), p(-1.18, 0.16), p(-1.06, 0.14), p(-0.93, 0.07), p(-0.84, 0.03)]), back, 1.).toward(p(-0.84, 0.), p(-1.22, 0.), mix(back, c[2], 0.30));
    let body = [(1., 0.02), (0.96, -0.055), (0.82, -0.115), (0.60, -0.155), (0.34, -0.172), (0.06, -0.158), (-0.16, -0.132), (-0.25, -0.168), (-0.31, -0.118), (-0.52, -0.078), (-0.72, -0.046), (-0.90, -0.024), (-0.90, 0.026), (-0.66, 0.040), (-0.40, 0.080), (-0.10, 0.130), (0.18, 0.170), (0.46, 0.196), (0.72, 0.176), (0.90, 0.120), (0.985, 0.066)];
    s.polygon(&rounded(&body.map(|(u, v)| p(u, v))), back, 1.).toward(p(0.3, -0.16), p(0.3, 0.16), mix(back, deep(c[5]), 0.9));
    // Its pale throat, with the long grooves.
    s.polygon(&rounded(&[p(0.96, 0.072), p(0.80, 0.072), p(0.58, 0.086), p(0.34, 0.110), p(0.10, 0.128), p(0.20, 0.160), p(0.46, 0.186), p(0.72, 0.166), p(0.89, 0.114)]), belly, 0.72).soft(0.007 * long);
    for i in 0..9 {
        let t = i as f32 / 8.;
        let line = |k: f32| p(0.93 - 0.80 * k, 0.074 + 0.012 * k + (0.030 + 0.056 * (k * 3.1).sin()) * (0.15 + 0.95 * t) * (1. - 0.25 * k));
        for j in 0..12 {
            s.line(line(j as f32 / 12.), line((j + 1) as f32 / 12.), 0.0034 * long, deep(c[4]), 0.62);
        }
    }
    // The mouth, the eye, and the knobs on its head.
    for j in 0..10 {
        let m = |k: f32| p(0.985 - 0.33 * k, 0.040 + 0.030 * k + 0.020 * (k * 3.).sin());
        s.line(m(j as f32 / 10.), m((j + 1) as f32 / 10.), 0.005 * long, deep(c[7]), 0.9);
    }
    s.dot(p(0.635, 0.062), 0.0075 * long, deep(c[7]), 1.);
    s.dot(p(0.637, 0.059), 0.0022 * long, c[3], 0.9);
    for i in 0..17 {
        let (u, v) = (0.64 + 0.32 * hash(i, 1), -0.085 + 0.10 * hash(i, 2));
        s.dot(p(u, v), 0.0052 * long, mix(back, c[6], 0.45), 0.8);
    }
    // Light from the surface plays on its back.
    for i in 0..34 {
        let u = 0.92 - 1.56 * hash(i, 11);
        let top = -0.15 * (1. - ((u - 0.25) / 1.2).powi(2)).max(0.1);
        let at = p(u, top + 0.06 * hash(i, 12) + 0.012);
        s.oval(at, (0.030 * long * hash(i, 13) + 0.02 * long, 0.008 * long), angle + 0.9 * (hash(i, 14) - 0.5), false, c[3], 0.13 * (1. - far)).soft(0.007 * long);
    }
    for q in rounded(&body.map(|(u, v)| p(u, v + 0.006)))[2..66].windows(2) {
        s.line(q[0], q[1], 0.006 * long, c[2], 0.26 * (1. - far)).soft(0.004 * long);
    }
    // The near fin, long and scalloped, pale beneath.
    let fin = rounded(&[p(0.50, 0.110), p(0.44, 0.230), p(0.33, 0.360), p(0.20, 0.470), p(0.05, 0.560), p(0.06, 0.490), p(0.15, 0.370), p(0.21, 0.250), p(0.28, 0.130)]);
    s.polygon(&fin, mix(back, deep(c[5]), 0.4), 1.).toward(p(0.42, 0.14), p(0.08, 0.52), belly);
    for i in 0..8 {
        let t = i as f32 / 8.;
        s.dot(p(0.475 - 0.38 * t, 0.17 + 0.37 * t), 0.0075 * long, mix(back, belly, 0.4 + 0.5 * t), 0.95);
    }
}

/// A jellyfish that gives its own light.
fn jelly(s: &mut Scene, (x, y): Point, r: f32, hue: Lab, c: &[Lab], id: i32) {
    s.dot((x, y), 2.6 * r, hue, 0.15).soft(2.2 * r);
    let p = |u: f32, v: f32| (x + r * (u + 0.10 * v), y + r * v);
    for i in 0..11 {
        let u = -0.78 + 0.156 * i as f32;
        let long = 2.2 + 2.2 * hash(id, 10 + i);
        let m = |t: f32| p(u * (1. - 0.2 * t) + 0.16 * (t * 7. + i as f32 * 1.3 + id as f32).sin() * t, 0.34 + long * t);
        for j in 0..14 {
            let t = j as f32 / 14.;
            s.taper(m(t), m(t + 1. / 14.), 0.035 * r * (1.2 - t), 0.035 * r * (1.1 - t), hue, 0.72 * (1. - t));
        }
    }
    for i in 0..4 {
        let u = -0.33 + 0.22 * i as f32;
        for j in 0..12 {
            let t = j as f32 / 12.;
            let at = p(u + 0.13 * (t * 9. + i as f32 * 2.).sin(), 0.30 + 1.9 * t);
            s.oval(at, (0.15 * r * (1. - 0.6 * t), 0.10 * r), 0.6 * (t * 9.).sin(), false, mix(hue, c[3], 0.3), 0.24 * (1. - t)).soft(0.05 * r);
        }
    }
    let bell: Vec<Point> = (0..=16).map(|i| {
        let a = TAU / 2. * (1. + i as f32 / 16.);
        p(a.cos(), 0.30 + 1.12 * a.sin())
    }).chain((0..=10).map(|i| {
        let u = 1. - 0.2 * i as f32;
        p(u, 0.30 + 0.06 * (i % 2) as f32 + 0.12 * (1. - u * u))
    })).collect();
    s.polygon(&bell, hue, 0.46).toward(p(0., -0.8), p(0., 0.4), mix(hue, c[3], 0.35));
    s.oval(p(-0.28, -0.36), (0.42 * r, 0.20 * r), -0.6, false, c[3], 0.42).soft(0.16 * r);
    for i in 0..9 {
        let u = -0.8 + 0.2 * i as f32;
        let meridian = |t: f32| p(u * (0.12 + 0.88 * t.sin()), 0.32 - 1.10 * t.cos());
        for j in 0..9 {
            let a = j as f32 * TAU / 36.;
            s.line(meridian(a), meridian(a + TAU / 36.), 0.017 * r, c[3], 0.32);
        }
    }
    // Four rings in it, seen from the side.
    for (u, w) in [(-0.36, 0.10), (-0.13, 0.13), (0.13, 0.13), (0.36, 0.10)] {
        s.oval(p(u, -0.14), (w * r, 0.10 * r), 0., false, mix(hue, c[9], 0.5), 0.62).soft(0.03 * r);
        s.oval(p(u, -0.12), (0.52 * w * r, 0.045 * r), 0., false, mix(hue, c[3], 0.25), 0.55).soft(0.02 * r);
    }
    for q in bell[17..].windows(2) {
        s.line(q[0], q[1], 0.05 * r, c[3], 0.55);
    }
}

pub fn draw(c: &[Lab]) -> Scene {
    let mut s = Scene::default();
    whale(&mut s, (1282., 262.), -0.20, 640., c, 0.);
    // The calf levels out in a shaft of light. The flukes break the pattern on the water.
    whale(&mut s, (622., 23.), 0.165, 143., c, 0.);
    for i in 0..16 {
        let r = 0.6 + 2. * hash(i, 55).powi(2);
        let at = (576. + 78. * hash(i, 56), 2. + 10. * hash(i, 57));
        s.dot(at, r, c[3], 0.46);
        s.dot((at.0, at.1 + 0.3 * r), r * 0.77, c[5], 0.9);
    }
    // Silver fish turning together, showing their flanks as the shoal banks.
    for i in 0..108 {
        let t = hash(i, 21);
        let (x, y) = (692. + 458. * t + 23. * (hash(i, 22) - 0.5), 44. - 22. * (t * 4.7).sin() + 38. * (hash(i, 23) - 0.5) * (t * 3.1).sin());
        let (r, a) = (4. + 4.5 * hash(i, 24), -0.24 * (t * 4.7).cos() + 0.22 * (hash(i, 25) - 0.5));
        let hue = mix(c[7], c[3], 0.89 * hash(i, 26).powi(2));
        s.oval((x, y), (r, 0.30 * r), a, true, hue, 0.95).toward((x, y), (x, y + r * 0.25), c[6]);
        s.polygon(&[(x - 0.8 * r * a.cos(), y - 0.8 * r * a.sin()), (x - 1.4 * r * a.cos() - 0.3 * r, y - 1.4 * r * a.sin() - 0.36 * r), (x - 1.4 * r * a.cos() - 0.3 * r, y - 1.4 * r * a.sin() + 0.36 * r)], hue, 0.9);
    }
    for (i, (x, y, r, h)) in [(124., 324., 86., 8), (64., 590., 42., 10), (300., 610., 27., 9), (1508., 560., 40., 8), (1420., 742., 24., 10), (388., 215., 21., 10),
        (1212., 26., 23., 9), (1262., 58., 13., 10), (1314., 104., 9., 8), (329., 32., 12., 10), (282., 108., 30., 9)].into_iter().enumerate() {
        jelly(&mut s, (x, y), r, c[h], c, i as i32 * 7 + 1);
    }
    // Weed and coral on the ground below.
    for i in 0..44 {
        let x = 1600. * (i as f32 + hash(i, 31)) / 44.;
        let side = smooth(240., 760., (x - 860.).abs());
        let tall = 60. + 260. * side * (0.4 + 0.6 * hash(i, 32));
        let hue = mix(c[7], c[5], 0.25 + 0.45 * hash(i, 33));
        let m = |t: f32| (x + 22. * (t * 4. + i as f32).sin() * t, 1006. - tall * t);
        for j in 0..18 {
            let t = j as f32 / 18.;
            s.taper(m(t), m(t + 1. / 18.), 4. * (1.1 - t), 4. * (1.05 - t), hue, 1.);
            for d in [-1., 1.] {
                let l = 15. * (1.15 - t);
                let a = -TAU / 4. + d * 0.9 + 0.3 * (t * 9.).sin();
                let q = m(t);
                s.oval((q.0 + 0.8 * l * a.cos(), q.1 + 0.8 * l * a.sin()), (l, 0.24 * l), a, true, lift(hue, 0.03 * d), 0.95);
            }
        }
    }
    for i in 0..90 {
        let at = (1600. * hash(i, 41), 120. + 860. * hash(i, 42));
        let r = 1. + 4. * hash(i, 43).powi(3);
        s.dot(at, r, c[6], 0.24);
        s.dot((at.0 - 0.3 * r, at.1 - 0.3 * r), 0.36 * r, c[3], 0.62);
    }
    s
}

pub fn at(s: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    let deep = y + 90. * (noise(x * 0.002, y * 0.002) - 0.5) + 130. * smooth(500., 1600., x) - 60.;
    let mut col = mix(c[1], c[0], smooth(-40., 820., deep));
    col = mix(col, c[2], 0.55 * glow(x, y, 576., -80., 435.));
    col = mix(col, c[3], 0.35 * glow(x * 0.36, y, 197., -14., 108.));
    // Light comes down in shafts that spread from where the sun is.
    let a = (x - 586.) / (y + 420.);
    let shaft = smooth(0.42, 0.95, 0.62 * wash(a * 11. + 40., y * 0.0012) + 0.48 * wash(a * 31. + 90., 3.));
    col = mix(col, c[2], 0.58 * shaft * smooth(900., 0., y) * (-2.2 * a * a).exp());
    // The surface from below.
    if y < 190. {
        let near = 1. + y * 0.02;
        let (u, v) = (x + 26. * (fbm(x * 0.012, y * 0.03) - 0.5), y * 2.4 + 20. * (fbm(x * 0.014 + 9., y * 0.03) - 0.5));
        let seam = |size: f32, k: f32| (1. - smooth(0., 0.20 * size, chip(u + k, v + k, size).1)).powi(2);
        let net = seam(58. * near.sqrt(), 0.) * 0.7 + seam(31., 40.) * 0.45;
        col = mix(col, c[3], (0.50 * net * smooth(150., 0., y) * (0.25 + 0.75 * glow(x, 0., 800., 0., 560.))).min(0.7));
    }
    let drift = smooth(0.5, 0.8, fbm(x * 0.004 + 3., y * 0.006));
    col = mix(col, c[5], 0.13 * drift);
    let h = 944. - 74. * (noise(x * 0.005, 3.) - 0.4) - 40. * smooth(340., 0., x) - 54. * smooth(1260., 1600., x) - 13. * fbm(x * 0.03, 2.);
    let ground = mix(mix(c[7], c[5], 0.34 * wash(x * 0.05, y * 0.09)), c[11], smooth(0., 90., y - h));
    col = mix(col, ground, smooth(-3., 3., y - h));
    let col = s.over(col, x, y, e);
    grain(mix(col, c[2], 0.07 * shaft * smooth(700., 0., y)), x, y, 0.009)
}
