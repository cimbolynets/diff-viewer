use super::{Lab, TAU, glow, grain, hash, mix, scattered, scene::{Point, Scene}, smooth, wash};

pub const PALETTE: &[u32] = &[0x030b12, 0x0e2531, 0x185346, 0x082322, 0x599a77, 0x973c64, 0xfda1aa, 0xffd782, 0xffd9ce, 0x54dbc8, 0xcefff5];
pub const SAMPLE: (f32, f32) = (0.39, 0.37);

/// A dragonfly hovering above its shadow. The windows in its wings let the water show through.
fn dragonfly(s: &mut Scene, c: &[Lab], (x, y): Point, a: f32, k: f32) {
    let p = |u: f32, v: f32| (x + k * (u * a.cos() - v * a.sin()), y + k * (u * a.sin() + v * a.cos()));
    s.taper(p(8., 7.), p(-39., 7.), 5. * k, 1.4 * k, c[0], 0.8).soft(2. * k);
    for d in [-1., 1.] {
        for u in [-15., 7.] {
            let end = p(u, d * 32.);
            let start = p(u * 0.16, 1.6 * d);
            s.petal(start, end, k * 4.5, 0., c[9], 0.46).toward(start, end, c[10]);
            s.taper(start, end, k, 0.52 * k, c[10], 0.8);
            for i in 1..6 {
                let t = i as f32 * 0.15;
                let b = u * (0.16 + 0.84 * t);
                s.line(p(b, 31. * d * t), p(b - 4.5, 31. * d * t + 2. * d), k * 0.65, c[10], 0.64);
            }
            s.dot(p(u * 0.9, 28. * d), k * 1.58, c[7], 0.94);
        }
        s.dot(p(7., 2. * d), 2.25 * k, c[9], 1.);
        s.dot(p(7., 2. * d - 1.), 0.78 * k, c[10], 1.);
    }
    s.taper(p(0., 0.), p(-37., 0.), 4. * k, 1.6 * k, c[9], 1.);
    for i in 1..9 {
        let u = i as f32 * -4.2;
        s.line(p(u, -1.5), p(u, 1.5), 1.2 * k, c[2], 0.91);
    }
    s.oval(p(0., 0.), (6. * k, 3.1 * k), a, false, c[9], 1.).toward(p(0., -3.), p(0., 4.), c[2]);
    s.oval(p(1., -1.), (3.3 * k, 0.73 * k), a, true, c[10], 0.82);
}

pub fn draw(c: &[Lab]) -> Scene {
    let mut s = Scene::default();
    for (x, y, r) in [(116., 217., 68.), (352., 325., 54.), (502., 23., 20.), (468., 11., 9.),
        (1141., 42., 33.), (1184., 214., 23.), (1453., 122., 24.), (1416., 619., 61.), (127., 567., 37.), (693., 950., 48.)] {
        s.dot((x + 0.15 * r, y + 0.2 * r), r * 0.91, c[0], 0.78).soft(r * 0.4);
        s.dot((x, y), r * 1.24, c[5], 0.14).soft(r);
        for j in (1..=3).rev() {
            let many = 6 + 2 * j;
            for i in 0..many {
                let id = x as i32 + j * 57 + i;
                let a = TAU * (i as f32 + 0.14 * hash(id, 1)) / many as f32 + j as f32 * 0.35;
                let k = r * (0.25 + 0.25 * j as f32) * (0.9 + 0.14 * hash(id, 2));
                let petal = mix(c[5], c[6], 0.28 * (3 - j) as f32 + 0.26 * hash(i, j));
                let at = |t: f32, u: f32| (x + k * (t * a.cos() - u * a.sin()), y + k * (t * a.sin() + u * a.cos()));
                let tip = mix(c[6], c[8], 0.27 * (3 - j) as f32);
                s.oval(at(0.55, 0.), (0.55 * k, 0.232 * k), a, true, petal, 1.).toward(at(0.42, 0.), at(1.1, 0.), tip);
                s.oval(at(0.62, 0.06), (0.41 * k, 0.11 * k), a - 0.1, true, c[5], 0.48);
                for u in [-0.12, -0.07, 0.] {
                    s.taper(at(0.47, u), at(1.03, 0.), 0.025 * k, 0.4, c[8], 0.55);
                }
            }
        }
        s.dot((x, y), r * 0.16, c[7], 1.).toward((x, y), (x, y + 0.3 * r), c[5]);
        for i in 0..18 {
            let a = TAU * i as f32 / 18.;
            let q = (x + 0.24 * r * a.cos(), y + 0.24 * r * a.sin());
            s.line((x, y), q, r * 0.022, c[7], 0.8);
            s.dot(q, r * 0.032, c[7], 1.);
            if i % 2 == 0 {
                s.dot((x + 0.088 * r * a.cos(), y + 0.088 * r * a.sin()), r * 0.017, c[5], 0.63);
            }
        }
    }
    for (x, y, a) in [(550., 33., 1.3_f32), (1071., 68., 2.8), (460., 596., 0.8), (482., 573., 2.3), (1356., 513., 1.6), (387., 407., 2.7)] {
        s.oval((x, y), (13., 4.9), a, true, c[5], 0.95).toward((x, y), (x + 12. * a.cos(), y + 12. * a.sin()), c[6]);
    }
    dragonfly(&mut s, c, (604., 23.), 3.48, 0.65);
    dragonfly(&mut s, c, (1213., 41.), 2.33, 1.04);
    dragonfly(&mut s, c, (539., 485.), -0.79, 1.26);
    dragonfly(&mut s, c, (1256., 487.), 2.9, 0.84);
    s
}

pub fn at(s: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    let bank = |x: f32, y: f32| (glow(x, y, 92., 190., 482.) + glow(x, y, 1570., 300., 446.) + smooth(300., 0., y)
        + glow(x, y, 668., 1050., 334.) + glow(x, y, 1415., 968., 295.)).min(1.);
    let mut water = mix(c[0], c[1], wash(x * 0.003, y * 0.007) * bank(x, y));
    for (cx, cy) in [(245., 45.), (550., 33.), (955., -18.), (460., 596.), (1356., 513.), (1071., 68.), (1026., 863.)] {
        let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
        let k = (d / 28.).round();
        water = mix(water, c[4], 0.66 * smooth(5., 0., k) * smooth(e + 1.6, 0., (d - 28. * k).abs()));
    }
    for (id, dx, dy) in scattered(x, y, 112., 14) {
        let r = 28. + hash(id, 6) * 58.;
        let d = (dx * dx + dy * dy).sqrt();
        if d > r + e + 2. || hash(id, 4) > bank(x - dx, y - dy) { continue }
        if (x - dx - 550.).abs() < 54. && y - dy < 90. { continue }
        let a = dy.atan2(dx) + hash(id, 5) * TAU;
        let curve = 1.4 * (a * 7.).cos() + 0.6 * (a * 17.).sin();
        let edge = (d - r + curve).max((a.cos() - 0.983) * d * 5.);
        let vein = (a * 7.).sin().abs() * d * 0.143;
        let leaf = mix(c[2], c[3], 0.41 * (dy / r + 1.) + 0.13 * hash(id, 3));
        let leaf = mix(leaf, c[4], 0.56 * smooth(1.2 + e, 0., vein) * smooth(r, 0., d));
        let mut leaf = mix(leaf, c[4], 0.5 * smooth(2. + e, 0., edge.abs()));
        for i in 1..=3 {
            let radius = r * 0.092 / i as f32;
            // A drop lies on the leaf: one that would hang in its cleft is on the other side.
            let (mut px, mut py) = (r * (0.5 - hash(id, i + 10)), r * (0.5 - hash(id, i + 20)));
            let cleft = 0.185 + (1.3 * radius / (px * px + py * py).sqrt()).min(1.).asin();
            if (py.atan2(px) + hash(id, 5) * TAU).cos() > cleft.cos() {
                (px, py) = (-px, -py);
            }
            let (u, v) = (dx - px, dy - py);
            let dist = (u * u + v * v).sqrt();
            leaf = mix(leaf, c[0], 0.63 * smooth(radius + e, radius - e, dist));
            leaf = mix(leaf, c[4], 0.69 * smooth(radius + e, 0., dist) * smooth(0., radius, v));
            leaf = mix(leaf, c[10], 0.87 * glow(u, v, -0.3 * radius, -0.53 * radius, radius * 0.36));
        }
        water = mix(water, leaf, smooth(e, -e, edge));
    }
    grain(s.over(water, x, y, e), x, y, 0.011)
}
