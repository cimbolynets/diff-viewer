use super::{Lab, TAU, flora, grain, hash, lift, mix, scene::{Point, Scene}, smooth, wash};

pub const PALETTE: &[u32] = &[0xfff5da, 0xfffdf2, 0xfece2b, 0xe79123, 0x285d54, 0x498970, 0x95af62, 0xffffff, 0x916135, 0x463126, 0xb5ddd9];
pub const SAMPLE: (f32, f32) = (1.01, 0.36);

fn bee(s: &mut Scene, c: &[Lab], (x, y): Point, a: f32, k: f32) {
    let p = |u: f32, v: f32| (x + (u * a.cos() - v * a.sin()) * k, y + (u * a.sin() + v * a.cos()) * k);
    s.oval(p(-2., 0.), (9. * k, 5.2 * k), a, false, c[9], 1.);
    for (u, r) in [(-6., 3.7), (-1., 5.)] {
        s.oval(p(u, 0.), (1.9 * k, r * k), a, false, c[2], 1.).toward(p(u, -2.), p(u, 3.), c[3]);
    }
    for d in [-1., 1.] {
        s.taper(p(8., d), p(13., 4. * d), k, 0.6 * k, c[9], 1.);
        s.oval(p(-2., 6. * d), (7. * k, 3.6 * k), a - d * 0.91, false, c[5], 0.57);
        s.oval(p(-2., 6. * d), (6.6 * k, 3.1 * k), a - d * 0.91, false, c[10], 0.8).toward(p(1., 2. * d), p(-4., 9. * d), c[7]);
    }
    s.dot(p(7., 0.), k * 3.3, c[9], 1.);
    s.dot(p(8., -1.), k * 0.77, c[7], 1.);
}

fn flower(s: &mut Scene, c: &[Lab], p: Point, k: f32) {
    s.dot(p, k * 14., c[8], 0.23).soft(8. * k);
    for j in 0..5 {
        let a = TAU * j as f32 / 5.;
        let q = (p.0 + k * 21. * a.cos(), p.1 + k * 21. * a.sin());
        s.petal(p, q, k * 7., 0.025, c[0], 1.).toward(p, q, c[7]);
    }
    s.dot(p, 5. * k, c[2], 1.);
    for h in 0..9 {
        let a = TAU * h as f32 / 9.;
        let q = (p.0 + k * 7. * a.cos(), p.1 + k * 7. * a.sin());
        s.line(p, q, k * 0.8, c[3], 1.);
        s.dot(q, k * 1.15, c[3], 1.);
    }
}

pub fn draw(c: &[Lab]) -> Scene {
    let mut s = Scene::default();
    for (i, (a, b, size)) in [
        ((-45., -28.), (342., 192.), 1.25), ((12., -68.), (139., 582.), 1.56),
        ((305., -4.), (485., 4.), 0.46), ((706., -6.), (541., 3.), 0.45),
        ((1072., -48.), (822., 99.), 1.09), ((1607., -120.), (1364., 247.), 1.35),
        ((1498., -120.), (1524., 515.), 1.38), ((1260., -52.), (1123., 11.), 0.84),
        ((908., -62.), (959., 110.), 0.79), ((-25., 236.), (245., 393.), 1.04),
    ].into_iter().enumerate() {
        let n = 7 + ((b.1 - a.1) / 46.) as i32;
        let branch = |t: f32| (a.0 + (b.0 - a.0) * t + 38. * (t * 3.).sin(), a.1 + (b.1 - a.1) * t);
        for j in 1..=n {
            let t = j as f32 / n as f32;
            s.line(branch(t - 1. / n as f32), branch(t), size * (6. - 4. * t), c[4], 1.);
        }
        // Its leaves, then the flowers, then the fruit before them all.
        for what in 0..3 {
            for j in 1..=n {
                let k = 30 * i as i32 + j;
                let t = j as f32 / n as f32;
                let (x, y) = branch(t);
                let dir = (b.1 - a.1).atan2(b.0 - a.0);
                let turn = if j % 2 == 0 { 1. } else { -1. };
                let angle = dir + turn * (0.62 + 1.18 * hash(k, 2));
                let (sin, cos) = angle.sin_cos();
                let p = |u: f32, v: f32| (x + size * (u * cos - v * sin), y + size * (u * sin + v * cos));
                let fruits = (j % 6 == 0 && n - j >= 3 && y > 58.) || j == n;
                match what {
                    0 => {
                        let len = 59. + 59. * hash(k, 1);
                        let green = mix(c[4], c[6], hash(k, 4) * 0.86);
                        flora::leaf(&mut s, (x, y), angle, size * len, size * len * 0.34, 0.14 * turn, green, lift(green, 0.074), c[0], 0.);
                    }
                    1 if !fruits && hash(k, 8) > 0.67 => flower(&mut s, c, p(9., 7.), 0.56 + size * 0.41),
                    2 if fruits => {
                        let fruit = (x + 12. * turn, y + 42. * size);
                        s.line((x, y), fruit, 3. * size, c[4], 1.);
                        lemon(&mut s, c, fruit, size, k);
                    }
                    _ => {}
                }
            }
        }
    }
    s.taper((595., -2.), (593., 20.), 2.4, 1., c[5], 1.);
    flora::leaf(&mut s, (594., 10.), 2.56, 38., 14., -0.07, c[4], c[5], c[0], 0.);
    s.taper((1181., -4.), (1194., 31.), 2.5, 1.4, c[5], 1.);
    s.taper((1185., 7.), (1218., 17.), 2., 1., c[5], 1.);
    flower(&mut s, c, (596., 18.), 0.82);
    flower(&mut s, c, (1194., 31.), 1.);
    flower(&mut s, c, (1218., 17.), 0.73);
    bee(&mut s, c, (632., 25.), 3.47, 0.98);
    bee(&mut s, c, (1242., 43.), 3.77, 1.17);
    bee(&mut s, c, (454., 231.), 3.35, 1.2);
    bee(&mut s, c, (1198., 394.), -0.62, 1.);
    for i in 0..26 {
        let x = if i % 2 == 0 { 180. + 314. * hash(i, 2) } else { 1470. - 318. * hash(i, 2) };
        let y = 206. + 595. * hash(i, 8);
        let a = TAU * hash(i, 4);
        let q = (x + 21. * a.cos(), y + 21. * a.sin());
        s.petal((x + 2., y + 3.), (q.0 + 2., q.1 + 3.), 6., 0., c[8], 0.12).soft(2.);
        s.petal((x, y), q, 6., 0.03, c[0], 1.).toward((x, y), q, c[7]);
    }
    s
}

fn lemon(s: &mut Scene, c: &[Lab], (x, y): Point, size: f32, seed: i32) {
    let a = TAU / 4. + 0.74 * (hash(seed, 9) - 0.5);
    let p = |u: f32, v: f32| (x + size * (u * a.cos() - v * a.sin()), y + size * (u * a.sin() + v * a.cos()));
    s.oval((x + 6. * size, y + 8. * size), (39. * size, 29. * size), a, false, c[8], 0.21).soft(6. * size);
    s.dot(p(38., 0.), 6. * size, c[3], 1.);
    s.oval((x, y), (39. * size, 29. * size), a, false, c[3], 1.);
    s.oval(p(-2., 3.), (37. * size, 26. * size), a, false, c[2], 1.).toward(p(9., -5.), p(-33., 29.), mix(c[2], c[1], 0.53));
    for d in [-1., 1.] {
        s.oval(p(-36., 4. * d), (8. * size, 3.2 * size), a - d * 0.74, true, c[5], 1.);
    }
    for i in 0..74 {
        let angle = hash(seed, i) * TAU;
        let r = hash(seed + 13, i).sqrt();
        let q = p(35. * r * angle.cos(), 26. * r * angle.sin());
        s.dot(q, size * (0.4 + hash(seed + 19, i)), if angle.sin() > 0. { c[1] } else { c[8] }, 0.52);
    }
}

pub fn at(s: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    let paper = mix(c[0], c[1], smooth(0., 800., y + 170. * wash(x * 0.004, y * 0.005)));
    grain(s.over(paper, x, y, e), x, y, 0.036)
}
