use super::{Lab, TAU, fbm, flora, glow, grain, hash, lift, mix, noise, scene::{Point, Scene}, smooth, wash};

pub const PALETTE: &[u32] = &[0xdfe9ee, 0xfff3dc, 0xfffdf7, 0xd5cfca, 0x4b4246, 0xf3b640, 0xe08a2e, 0xc2592c, 0xfbdc86, 0xa9b7ae, 0xd9b27c, 0x9a7f63, 0xb9c98a, 0x8f5b3c];
pub const SAMPLE: (f32, f32) = (0.36, 0.41);

const LAYERS: i32 = 5;

fn ground(x: f32, near: f32) -> f32 {
    506. + 285. * near.powf(1.35) + (8. + 22. * near) * (x * 0.0038 + 2.4 * near + 1.).sin() + 7. * noise(x * 0.012, 7. * near)
}

/// A bough that faces into the clearing, with the last leaves and hanging catkins.
fn bough(s: &mut Scene, c: &[Lab], from: Point, dir: f32) {
    let p = |u: f32, v: f32| (from.0 + u * dir, from.1 + v);
    let wood = mix(c[4], c[13], 0.3);
    s.oval(from, (14., 6.), -dir * 0.12, true, c[4], 1.);
    s.taper(from, p(43., -25.), 9., 5., wood, 1.);
    s.taper(p(43., -25.), p(112., -30.), 5., 3., wood, 1.);
    s.taper(p(112., -30.), p(178., -63.), 3., 1., wood, 1.);
    s.taper(p(4., -4.), p(43., -27.), 2.5, 1., c[1], 0.55);
    for (u, v, k) in [(34., -20., 0.76), (119., -34., 1.), (155., -52., 0.68)] {
        let tip = p(u + k * 28., v + 3.);
        s.taper(p(u, v), tip, 2. * k, 0.8, wood, 1.);
        for (i, a) in [0.32_f32, 1.26, 2.1, -0.78].into_iter().enumerate() {
            let a = if dir > 0. { a } else { TAU / 2. - a };
            let r = k * (24. + 10. * hash(i as i32, u as i32));
            let hue = mix(c[7], c[5], hash(u as i32, i as i32));
            flora::leaf(s, tip, a, r, r * 0.44, 0.16, hue, mix(hue, c[8], 0.51), c[1], 0.);
        }
        for d in [0.2, 0.49] {
            let end = p(u + (10. - 19. * d) * k, v + (22. + 19. * d) * k);
            s.line(p(u + 10. * k, v), end, 1.2, c[13], 1.);
            s.taper((end.0 + 7. * dir * d, end.1 - k * 16.), end, 4.1 * k, 2.5 * k, c[13], 1.).toward(end, tip, c[6]);
        }
    }
}

fn squirrel(s: &mut Scene, c: &[Lab]) {
    let p = |u: f32, v: f32| (530. + u, 40. - v);
    let russet = mix(c[13], c[7], 0.36);
    // The brush curls forwards over its back.
    for i in 0..28 {
        let t = i as f32 / 27.;
        let a = 1.15 + 3.95 * t;
        let r = 17. - 11. * t * t;
        let at = p(-15. + r * a.cos(), 19. - r * a.sin());
        s.dot(at, 2.6 + 4.9 * (TAU * 0.5 * t).sin(), russet, 1.).toward(at, p(-24., 37.), c[6]);
    }
    s.oval(p(0., 12.), (14., 9.), -1.05, false, russet, 1.).toward(p(0., 8.), p(4., 23.), c[7]);
    s.oval(p(5., 13.), (10., 4.6), -1.15, false, c[1], 1.);
    s.oval(p(-4., 7.), (7., 6.7), 0., false, c[7], 1.).toward(p(-7., 11.), p(-2., 2.), c[13]);
    s.line(p(-4., 1.), p(7., 1.), 2.6, c[13], 1.);
    s.taper(p(2., 25.), p(1., 34.), 5., 0.4, c[13], 1.);
    s.taper(p(7., 25.), p(9., 33.), 4., 0.3, c[13], 1.);
    s.oval(p(8., 23.), (8.3, 6.1), 0.21, false, c[7], 1.);
    s.dot(p(15.7, 21.), 1.2, c[4], 1.);
    s.dot(p(10., 24.), 1.9, c[4], 1.);
    s.dot(p(10.4, 24.7), 0.64, c[2], 1.);
    s.oval(p(15., 14.), (3.3, 4.1), 0.36, false, c[13], 1.);
    s.taper(p(5., 14.), p(14., 12.), 4., 2., c[7], 1.);
}

/// A birch: white bark that peels in dark slits, and black scars where boughs were.
#[allow(clippy::too_many_arguments)]
fn birch(s: &mut Scene, x: f32, foot: f32, w: f32, lean: f32, near: f32, fog: &dyn Fn(Lab) -> Lab, c: &[Lab], id: i32) {
    let at = |t: f32| (x + lean * t + 0.22 * w * (t * 7. + id as f32).sin(), foot - 0.4 * w - (foot + 30.) * t);
    let wide = |t: f32| w * (1. - 0.36 * t) * (1. + 0.45 * (-t * 26.).exp());
    // Its boughs come out from behind the trunk.
    let twig = flora::Habit { gnarl: 0.53, pull: 0.21, aim: -TAU / 4., dense: 1.8, orders: 2 };
    for b in 0..3 {
        if b == 2 && (id == 362 || id == 366) { continue }
        let t = 0.50 + 0.14 * b as f32 + 0.08 * hash(id, 20 + b);
        let dir = if (b + id) % 2 == 0 { -1. } else { 1. };
        let p = at(t);
        let p = (p.0 + 0.20 * dir * w, p.1 + 0.10 * w);
        let length = w * (1.66 + hash(id, 24 + b)) + 21.;
        let a = -TAU / 4. + dir * (0.73 + 0.52 * hash(id, 27 + b));
        let bough = flora::grow(p, a, length, 0.18 * w, &twig, id * 3 + b);
        for branch in bough.iter().rev() {
            flora::wood(s, branch, |_| fog(mix(c[4], c[11], 0.3)), fog(c[11]), 0.);
        }
        if near > 0.45 {
            // Leaves on both sides in turn, and one at the tip.
            for (i, branch) in bough.iter().enumerate() {
                for j in 0..5 {
                    let k = 20 * id + 5 * b + 1_000 * i as i32 + j;
                    let (at, along) = branch.at(if j == 4 { 1. } else { 0.48 + 0.13 * j as f32 + 0.08 * hash(k, 7) });
                    let l = (9. + 3.5 * hash(k, 9)) * near;
                    let angle = along + if j == 4 { 0.2 } else if j % 2 == 0 { 0.7 + 0.5 * hash(k, 21) } else { -0.7 - 0.5 * hash(k, 21) };
                    s.oval((at.0 + 0.94 * l * angle.cos(), at.1 + 0.94 * l * angle.sin()), (l, 0.52 * l), angle, true, fog(mix(c[5], c[7], hash(k, 8))), 0.94);
                }
            }
        }
    }
    let n = 14;
    for j in 0..n {
        let (t, u) = (j as f32 / n as f32, (j + 1) as f32 / n as f32);
        s.taper(at(t), at(u), wide(t), wide(u), fog(c[2]), 1.);
    }
    for j in 0..n {
        let (t, u) = (j as f32 / n as f32, (j + 1) as f32 / n as f32);
        let off = |p: Point, k: f32| (p.0 + k * w, p.1);
        s.taper(off(at(t), 0.27), off(at(u), 0.24), wide(t) * 0.44, wide(u) * 0.44, fog(c[3]), 0.85).soft(0.14 * w);
        s.taper(off(at(t), 0.42), off(at(u), 0.37), wide(t) * 0.13, wide(u) * 0.13, fog(mix(c[3], c[4], 0.45)), 0.7).soft(0.07 * w);
    }
    let marks = (foot / (0.34 * w + 5.)) as i32;
    for j in 0..marks {
        let k = id * 211 + j;
        let t = (j as f32 + hash(k, 1)) / marks as f32;
        let (p, half) = (at(t), 0.5 * wide(t));
        let l = half * (0.14 + 0.62 * hash(k, 2).powi(2));
        let m = (half - l) * (2. * hash(k, 3) - 1.);
        // They follow the round of the trunk.
        let sag = 0.10 * half * (1. - (m / half).powi(2));
        s.oval((p.0 + m, p.1 + sag), (l, 0.5 + 0.045 * w * hash(k, 4)), 0.10 * m / half, true, fog(c[4]), 0.84);
        if near > 0.45 && hash(k, 5) < 0.09 {
            s.oval((p.0 + 0.4 * m, p.1), (0.20 * w, 0.13 * w), 0.2, true, fog(c[4]), 0.95);
            s.oval((p.0 + 0.4 * m, p.1 - 0.02 * w), (0.10 * w, 0.05 * w), 0.2, false, fog(c[11]), 0.8);
        }
    }
    // Dark and rough at its foot.
    for j in 0..(9. + 12. * near) as i32 {
        let k = id * 97 + j;
        let p = at(0.10 * hash(k, 6).powi(2));
        s.oval((p.0 + 0.9 * w * (hash(k, 7) - 0.5), p.1), (0.05 * w + 0.6, 0.20 * w), 0.3 * (hash(k, 8) - 0.5), true, fog(c[4]), 0.62);
    }
}

pub fn draw(c: &[Lab]) -> Scene {
    let mut s = Scene::default();
    for layer in 0..LAYERS {
        if layer > 0 {
            s.layer();
        }
        let near = layer as f32 / (LAYERS - 1) as f32;
        let air = 0.78 * (1. - near).powf(0.85);
        let haze = mix(c[0], c[1], 0.5);
        let fog = |v: Lab| mix(v, haze, air);
        let wide = 8. + 46. * near.powf(1.4);
        let apart = 46. + 205. * near;
        let trees = (-1..=(1700. / apart) as i32).filter_map(|i| {
            let id = layer * 89 + i + 5;
            let x = match id {
                // The two that the clearing lies between.
                362 => 457.,
                366 => 1201.,
                _ => apart * (i as f32 + 0.5 + 0.66 * (hash(id, 1) - 0.5)),
            };
            if near > 0.7 && (600. ..1180.).contains(&x) || near > 0.45 && (760. ..1120.).contains(&x) {
                return None;
            }
            Some((id, x, wide * (0.7 + 0.6 * hash(id, 2))))
        });
        for (id, x, w) in trees.clone() {
            birch(&mut s, x, ground(x, near), w, 70. * (hash(id, 3) - 0.5), near, &fog, c, id);
        }
        // Leaves have drifted against them.
        for (id, x, w) in trees {
            let foot = ground(x, near);
            s.oval((x, foot + 0.16 * w), (1.7 * w, 0.42 * w), 0., false, fog(mix(c[10], c[5], 0.5)), 1.).soft(0.10 * w);
            for j in 0..46 {
                let k = id * 131 + j;
                let (u, v) = (3.2 * (hash(k, 31) - 0.5), hash(k, 32));
                let l = 2. + 5.5 * near;
                let at = (x + u * w, foot + w * (0.42 * v - 0.26 * (1. - u * u * 0.4)));
                s.oval(at, (l, 0.45 * l), 1.2 * (hash(k, 33) - 0.5), true, fog(mix(mix(c[5], c[6], hash(k, 34)), c[7], 0.7 * hash(k, 35).powi(2))), 0.95);
            }
        }
        // Gold over them: clusters of small leaves.
        for i in 0..230 + 50 * layer {
            let id = 20_000 * layer + i;
            let x = 1640. * hash(id, 1) - 20.;
            let gap = glow(x, 0., 517., 0., 153.) + glow(x, 0., 1142., 0., 192.);
            if hash(id, 48) < (0.87 + near * 0.69) * gap { continue }
            let low = (58. + 76. * near) * (0.5 + 1.1 * noise(x * 0.007 + layer as f32, 5.)) + 295. * near * smooth(420., 40., x) + 130. * near * smooth(1290., 1580., x);
            let y = low * hash(id, 2).powf(0.85) - 10.;
            let hue = mix(mix(c[5], c[6], hash(id, 3)), if hash(id, 4) < 0.5 { c[8] } else { c[7] }, 0.75 * hash(id, 5).powi(2));
            let l = 5. + 7.5 * near;
            for j in 0..5 {
                let k = id * 5 + j;
                let at = (x + 4.2 * l * (hash(k, 7) - 0.5), y + 3.4 * l * (hash(k, 8) - 0.5));
                s.oval(at, (l, 0.56 * l), TAU * hash(k, 9), true, fog(lift(hue, 0.08 * (hash(k, 10) - 0.5))), 0.92);
            }
        }
        // And on the ground.
        for i in 0..260 + 90 * layer {
            let id = 70_000 + 9_000 * layer + i;
            let x = 1640. * hash(id, 1) - 20.;
            let y = ground(x, near) + (12. + 84. * near) * hash(id, 2);
            let l = 2. + 5.5 * near;
            let hue = mix(mix(c[5], c[6], hash(id, 3)), c[7], 0.8 * hash(id, 4).powi(3));
            s.oval((x, y), (l, 0.42 * l), 0.9 * (hash(id, 5) - 0.5), true, fog(hue), 0.9);
        }
        if layer >= 3 {
            for i in 0..70 {
                let id = 130_000 + 500 * layer + i;
                let x = 1640. * hash(id, 1) - 20.;
                let (y, h) = (ground(x, near) + 20. + 60. * near * hash(id, 2), 20. + 34. * near * hash(id, 3));
                for j in 0..6 {
                    let a = 0.9 * (j as f32 / 5. - 0.5) + 0.2 * (hash(id, 9 + j) - 0.5);
                    s.taper((x, y), (x + h * a.sin(), y - h * a.cos()), 1.6, 0.4, fog(mix(c[10], c[12], hash(id, 20 + j))), 0.85);
                }
            }
        }
        if layer == 2 {
            fox(&mut s, (1018., ground(1018., 0.5) + 16.), 1.82, c);
        }
    }
    bough(&mut s, c, (449., 70.), 1.);
    bough(&mut s, c, (1242., 61.), -1.);
    squirrel(&mut s, c);
    for i in 0..44 {
        let near = hash(i, 901);
        let l = 5. + 7. * near;
        let at = (1600. * hash(i, 902), 130. + 700. * hash(i, 903));
        s.oval(at, (l, 0.5 * l), TAU * hash(i, 904), true, mix(c[5], c[6], hash(i, 905)), 0.92).soft(if near > 0.85 { 3. } else { 0.3 });
    }
    s
}

/// A fox that looks back.
fn fox(s: &mut Scene, foot: Point, k: f32, c: &[Lab]) {
    let p = |u: f32, v: f32| (foot.0 + k * u, foot.1 - k * v);
    let (coat, dark) = (mix(c[7], c[6], 0.35), c[4]);
    s.oval(p(2., 0.), (27. * k, 2.6 * k), 0., false, c[13], 0.35).soft(2.);
    for (u, v) in [(-11., -2.), (-7., 1.), (9., -1.), (13., 1.5)] {
        s.taper(p(u, 13.), p(u + v, 0.), 3.4 * k, 1.6 * k, coat, 1.).toward(p(u, 12.), p(u, 3.), dark);
    }
    s.oval(p(1., 16.), (16. * k, 6. * k), 0.03, false, coat, 1.);
    s.oval(p(12., 19.), (6. * k, 9.2 * k), 0.4, false, coat, 1.);
    s.oval(p(14., 16.), (3.4 * k, 6.6 * k), 0.22, true, c[2], 0.95).soft(0.6);
    for i in 0..9 {
        let t = i as f32 / 8.;
        s.dot(p(-15. - 21. * t, 15. - 7. * t + 5. * t * t), (3. + 4.2 * (t * 3.0).sin()) * k, if i > 6 { c[2] } else { coat }, 1.);
    }
    s.polygon(&[p(11., 30.), p(13.5, 38.), p(17., 31.)], coat, 1.);
    s.polygon(&[p(18., 31.), p(22., 37.5), p(23., 29.)], coat, 1.);
    s.polygon(&[p(12.5, 31.5), p(13.8, 36.), p(15.6, 31.8)], dark, 0.8);
    s.polygon(&[p(10., 29.), p(17., 33.), p(24., 29.), p(20.6, 23.), p(17.4, 19.8), p(13.6, 22.6)], coat, 1.);
    s.polygon(&[p(11., 27.), p(16., 24.), p(17.4, 19.8), p(13.4, 22.6)], c[2], 1.);
    s.polygon(&[p(23.4, 27.), p(18.8, 24.), p(17.4, 19.8), p(20.8, 22.8)], c[2], 1.);
    s.dot(p(17.4, 20.4), 1.2 * k, dark, 1.);
    s.dot(p(14.6, 27.), 0.9 * k, dark, 1.);
    s.dot(p(20.4, 27.), 0.9 * k, dark, 1.);
}

pub fn at(s: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    let mut col = mix(mix(c[8], c[0], 0.45), c[0], smooth(0., 260., y));
    col = mix(col, c[1], 0.95 * glow(x, y, 930., 420., 470.));
    for layer in 0..LAYERS {
        let near = layer as f32 / (LAYERS - 1) as f32;
        let h = ground(x, near);
        if y > h - 2. {
            let fall = 0.5 * wash(x * 0.13 / (0.35 + near), y * 0.24 / (0.35 + near)) + 0.5 * fbm(x * 0.009, y * 0.024);
            let mut floor = mix(c[10], c[5], 0.22 + 0.42 * fall);
            floor = mix(floor, c[6], 0.48 * smooth(0.5, 0.8, fall));
            floor = mix(floor, c[12], 0.50 * smooth(0.52, 0.66, fbm(x * 0.006 + 4., y * 0.016)));
            floor = mix(floor, c[8], 0.55 * smooth(0.56, 0.68, fbm(x * 0.011 / (0.5 + near), y * 0.036 / (0.5 + near) + 3.)));
            col = mix(col, mix(floor, mix(c[0], c[1], 0.5), 0.72 * (1. - near)), smooth(-e - 1., e + 1., y - h));
        }
        col = s.paint(layer as usize, col, x, y, e);
        let lean = x - 0.50 * y;
        let shaft = smooth(0.48, 0.86, 0.6 * wash(lean * 0.0080, 3. + layer as f32) + 0.44 * wash(lean * 0.028, 8.));
        let haze = (0.22 * (1. - near) + 0.26 * shaft * (1. - 0.7 * near)) * smooth(1000., 300., y) * (0.3 + 0.7 * glow(x, 0., 920., 0., 700.));
        col = mix(col, c[1], haze);
    }
    grain(col, x, y, 0.012)
}
