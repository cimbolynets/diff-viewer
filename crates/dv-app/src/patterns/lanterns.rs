use super::{Lab, fbm, glow, grain, hash, land, lift, mix, noise, scene::{Point, Scene, rounded}, smooth, stars, wash};

pub const PALETTE: &[u32] = &[0x090a1c, 0x1f1a3c, 0x4a2746, 0xff8b3a, 0xffd07a, 0xfff1c9, 0xd8502e, 0x0b0c1a, 0x191832, 0x8fa0d8, 0x2c1a24, 0x05060d];
pub const SAMPLE: (f32, f32) = (0.35, 0.40);

const WATER: f32 = 598.;

/// A paper lantern in the air, its flame showing through. `turn` is how it tips in the wind.
fn lantern(s: &mut Scene, (x, y): Point, r: f32, turn: f32, c: &[Lab], id: i32, far: f32) {
    let (sin, cos) = turn.sin_cos();
    let p = |u: f32, v: f32| (x + r * (u * cos - v * sin), y + r * (u * sin + v * cos));
    let night = |v: Lab| mix(v, c[1], far);
    s.dot((x, y + 0.2 * r), 2.9 * r, c[3], 0.16 * (1. - 0.6 * far)).soft(2.4 * r);
    let edge = |k: f32| [p(-0.56 * k, 1.), p(-0.80 * k, 0.4), p(-0.92 * k, -0.35), p(-0.78 * k, -0.95), p(-0.40 * k, -1.24), p(0., -1.31), p(0.40 * k, -1.24), p(0.78 * k, -0.95), p(0.92 * k, -0.35), p(0.80 * k, 0.4), p(0.56 * k, 1.)];
    let paper = mix(c[3], c[6], 0.25 + 0.75 * hash(id, 1));
    // The small ones are too far to tell that they have corners.
    let round = |k: f32| if r < 7. { edge(k).to_vec() } else { rounded(&edge(k)) };
    s.polygon(&round(1.), night(c[4]), 1.).toward(p(0., 0.7), p(0., -1.2), night(paper));
    s.oval(p(0., 0.42), (0.52 * r, 0.44 * r), turn, false, c[5], 0.90 * (1. - 0.5 * far)).soft(0.32 * r);
    if r < 7. {
        return;
    }
    // Its ribs, the shade on one side, the ring and the little flame below.
    for k in [-0.68, -0.21, 0.27, 0.68] {
        // From the top down to the ring.
        let rib = &round(k)[30..=60];
        for (off, wide, hue, light) in [(0., 0.037, night(c[6]), 0.51), (0.038, 0.034, c[5], 0.44)] {
            let side = |d: f32| rib.iter().map(move |p| (p.0 + (off + d * wide) * r, p.1));
            s.polygon(&side(-0.5).chain(side(0.5).rev()).collect::<Vec<_>>(), hue, light);
        }
    }
    s.polygon(&[p(0.47, 0.94), p(0.69, 0.4), p(0.80, -0.35), p(0.66, -0.88), p(0.36, -1.10), p(0.48, -0.5), p(0.42, 0.3)], night(c[6]), 0.42).soft(0.12 * r);
    s.oval(p(0., 1.), (0.56 * r, 0.10 * r), turn, false, night(c[10]), 1.);
    s.oval(p(0., 1.), (0.46 * r, 0.06 * r), turn, false, c[5], 1.);
    s.line(p(-0.5, 1.), p(0.5, 1.), 0.03 * r, c[10], 1.);
    s.oval(p(0., 0.86), (0.17 * r, 0.08 * r), turn + 1.57, true, c[5], 1.);
    // Narrow wishes on red paper curl in the updraught.
    if r > 12. {
        for side in [-1., 1.] {
            let d = 0.29 + hash(id, if side < 0. { 13 } else { 14 }) * 0.32;
            let at = |t: f32| p(side * (0.36 + 0.07 * (t * 6.).sin()) - 0.22 * t, 1. + d * t);
            for j in 0..9 {
                let t = j as f32 / 9.;
                s.line(at(t), at(t + 1. / 9.), 0.083 * r, mix(c[3], c[6], t), 0.91);
            }
        }
    }
}

pub fn draw(c: &[Lab]) -> Scene {
    let mut s = Scene::default();
    // Hundreds, the farther the smaller, and those far off in a stream over the hills.
    let mut all: Vec<(f32, f32, f32, i32)> = (0..330).map(|i| {
        let t = hash(i, 1);
        let y = 490. - 484. * hash(i, 2).powf(0.9);
        let x = 880. + 250. * (y * 0.0052).sin() + (210. + 360. * (1. - y / 700.)) * 2. * (hash(i, 3) - 0.5);
        (x, y, 1.3 + 3.4 * t * t, i)
    }).collect();
    all.extend((0..46).map(|i| (1640. * hash(i, 11) - 20., 342. * hash(i, 12) + 171., 6. + 8. * hash(i, 13), 400 + i)));
    for i in 0..97 {
        let t = hash(i, 70);
        let x = 340. + 487. * t;
        let y = 52. - 33. * (t * 4.7).sin() + 85. * (hash(i, 71) - 0.5);
        all.push((x, y, 0.7 + 2.4 * hash(i, 72), i + 700));
    }
    all.extend([
        (1160., 41., 24., 901), (1225., 61., 10., 902), (526., 22., 14., 903), (1117., 17., 8., 904), (1500., 136., 30., 905),
        (133., 225., 46., 906), (78., 456., 30., 907), (420., 330., 27., 908), (1390., 330., 42., 909), (1540., 502., 34., 910),
        (315., 514., 24., 911), (1210., 214., 24., 912), (620., 236., 20., 913), (468., 33., 7., 914), (602., 15., 8., 915), (643., 31., 6., 916),
    ]);
    all.sort_by(|a, b| a.2.total_cmp(&b.2));
    // Let the larger lights have dark sky around their silhouettes.
    let mut lit: Vec<(f32, f32, f32, i32)> = Vec::new();
    for &(x, y, r, id) in all.iter().rev() {
        if r > 5. && (760. ..1140.).contains(&x) && (294. ..452.).contains(&y) { continue }
        if lit.iter().any(|&(u, v, k, _)| (u - x).powi(2) + (0.78 * (v - y)).powi(2) < (1.23 * (r + k)).powi(2)) { continue }
        lit.push((x, y, r, id));
    }
    for &(x, y, r, id) in lit.iter().rev() {
        let far = 0.62 * smooth(12., 2., r);
        lantern(&mut s, (x, y), r, 0.34 * (hash(id, 5) - 0.5), c, id, far);
    }
    s.layer();
    // Floating ones on the water.
    for i in 0..46 {
        let t = hash(i, 21);
        let (x, y) = (1500. * hash(i, 22) + 50., WATER + 20. + 330. * t * t);
        let k = 3. + 12. * t * t;
        s.dot((x, y), 4. * k, c[3], 0.16).soft(3.5 * k);
        s.polygon(&[(x - k, y), (x - 0.8 * k, y - 1.5 * k), (x + 0.8 * k, y - 1.5 * k), (x + k, y)], c[3], 1.).toward((x, y), (x, y - 1.6 * k), c[6]);
        s.oval((x, y - 0.6 * k), (0.5 * k, 0.6 * k), 0., false, c[5], 0.9).soft(0.35 * k);
        s.line((x - 1.2 * k, y + 0.1 * k), (x + 1.2 * k, y + 0.1 * k), 0.24 * k, c[10], 1.);
        for j in 0..6 {
            let d = j as f32 / 6.;
            let w = k * (0.9 - 0.5 * d);
            let sway = k * 0.7 * (hash(i * 9 + j, 3) - 0.5);
            s.line((x - w + sway, y + k * (0.6 + 2.6 * d)), (x + w + sway, y + k * (0.6 + 2.6 * d)), 0.26 * k, c[3], 0.55 * (1. - d)).soft(0.12 * k);
        }
    }
    s
}

pub fn at(s: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    let above = |x: f32, y: f32, e: f32| {
        let mut col = mix(c[0], c[1], smooth(-20., 640., y));
        col = mix(col, c[2], 0.66 * smooth(250., WATER, y) * (0.5 + 0.7 * glow(x, 0., 860., 0., 620.)));
        col = stars(col, c[9], c[5], 0.001 * x, 0.001 * y, 0.001 * e, 0.8 * smooth(520., 120., y));
        col = mix(col, mix(c[2], c[3], 0.16), 0.46 * smooth(0.48, 0.72, fbm(x * 0.003 + 4., y * 0.012)) * smooth(0., 300., y));
        for j in 0..4 {
            let k = j as f32;
            let h = WATER - 167. + 43. * k - (170. - 26. * k) * (noise(x * (0.0030 + 0.0007 * k) + 2.3 * k, 4. * k + 1.) - 0.42) - 22. * (fbm(x * 0.022, k + 2.) - 0.5) - 5. * wash(x * 0.14, k);
            let hue = mix(mix(c[8], c[2], 0.42 - 0.13 * k), c[7], 0.28 * k);
            let hue = mix(hue, mix(c[2], c[3], 0.20), 0.46 * smooth(0., 120., y - h) * (1. - 0.22 * k));
            col = mix(col, hue, smooth(-e, e, y - h));
        }
        s.paint(0, col, x, y, e)
    };
    let down = y - WATER;
    let col = if down < 0. {
        above(x, y, e)
    } else {
        let side = land::ripple(x, y, down) * 1.25;
        let m = above((x + side).clamp(0., 1599.), (WATER - down * 1.34 - 0.7 * side.abs()).max(0.5), e * 2.5);
        let water = mix(m, c[0], 0.34 + 0.24 * smooth(0., 250., down));
        let streak = smooth(0.45, 0.80, wash(x * 0.012, y * 0.30)) * glow(x, 0., 880., 0., 420.);
        mix(water, c[3], 0.13 * streak * (-down / 170.).exp())
    };
    let col = mix(col, lift(c[2], 0.03), 0.5 * smooth(0.40, 0.68, fbm(x * 0.003, y * 0.02)) * smooth(-52., -4., down) * smooth(48., 4., down));
    grain(s.paint(1, mix(col, c[11], 0.40 * smooth(880., 1000., y)), x, y, e), x, y, 0.010)
}
