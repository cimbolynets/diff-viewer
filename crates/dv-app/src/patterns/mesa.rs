use super::{Lab, TAU, fbm, glow, grain, hash, lift, mix, noise, scene::{Point, Scene}, smooth, wash};

pub const PALETTE: &[u32] = &[0xffcc97, 0xffe9bc, 0xeba16d, 0xc45d3f, 0x8f3841, 0xfff8dd, 0x6a2c3c, 0xf6b787, 0x5d6b4c, 0x3c2733];
pub const SAMPLE: (f32, f32) = (0.80, 0.56);

const SUN: (f32, f32, f32) = (1146., 38., 28.);
/// The sandstone towers: where each stands, half its width, and its top.
const TOWERS: &[(f32, f32, f32)] = &[(420., 58., 21.), (604., 25., 13.), (641., 6., 27.), (812., 46., 11.), (1014., 29., 16.), (1049., 6., 30.), (1246., 34., 17.), (1420., 66., 41.), (1556., 30., 46.)];

/// The foothills before them, and the valley that opens on the left.
fn ridge(x: f32, k: f32) -> f32 {
    let valley = smooth(890., 0., x);
    68. + 19. * k + valley * (130. + 240. * k) + (6. + 77. * valley + 7. * k) * (x * 0.011 + 2. * k).sin() + 3. * (fbm(x * 0.05, k) - 0.5)
}

/// A saguaro, its arms raised: the side of each, and how high it leaves the trunk and ends.
fn saguaro(s: &mut Scene, (x, y): Point, h: f32, arms: &[(f32, f32, f32)], c: &[Lab]) {
    let w = 0.115 * h;
    let (dark, light) = (mix(c[9], c[8], 0.52), mix(c[8], c[1], 0.34));
    // Each limb bends out of the trunk and then stands upright.
    let limbs = || arms.iter().map(|&(side, from, to)| {
        let (r, foot) = (0.17 * h, y - from * h);
        let bend = (0..=8).map(move |i| {
            let a = TAU / 4. * i as f32 / 8.;
            (x + side * r * a.sin(), foot - 0.62 * r * (1. - a.cos()))
        });
        (bend.collect::<Vec<_>>(), (x + side * r, y - to * h))
    });
    for (bend, top) in limbs() {
        for pair in bend.windows(2) {
            s.line(pair[0], pair[1], 0.66 * w, dark, 1.);
        }
        s.line(bend[8], top, 0.66 * w, dark, 1.);
        for k in [-0.20, -0.06, 0.08, 0.20] {
            s.line((top.0 + k * w, bend[8].1), (top.0 + k * w, top.1 + 0.05 * w), 0.07 * w, if k > 0. { light } else { c[9] }, if k > 0. { 0.75 } else { 0.5 });
        }
    }
    s.taper((x, y), (x, y - h), 0.90 * w, w, dark, 1.);
    for k in [-0.36, -0.22, -0.08, 0.07, 0.21, 0.35] {
        s.line((x + 0.94 * k * w, y), (x + k * w, y - h + 0.1 * w * (1. + 3. * k * k)), 0.08 * w, if k > 0. { light } else { c[9] }, if k > 0. { 0.75 } else { 0.5 });
    }
}

pub fn draw(c: &[Lab]) -> Scene {
    let mut s = Scene::default();
    // Hawks on the warm air.
    for (x, y, k, lean) in [(501., 27., 0.62, -0.34_f32), (541., 12., 0.44, 0.22), (556., 30., 0.30, -0.10), (1095., 24., 0.34, 0.30)] {
        // Each leans into its own circle.
        let (sin, cos) = lean.sin_cos();
        let p = |u: f32, v: f32| (x + k * (u * cos - v * sin), y + k * (u * sin + v * cos));
        for side in [-1., 1.] {
            s.polygon(&[p(0., 2.), p(side * 11., -4.), p(side * 26., -3.), p(side * 32., 2.), p(side * 22., 1.), p(side * 9., 3.4)], c[6], 0.95);
        }
        s.oval(p(0., 1.5), (2.6 * k, 8. * k), lean, true, c[6], 0.95);
    }
    s.layer();
    for &(x, h, arms) in &[(1196., 38., &[(-1., 0.42, 0.74), (1., 0.34, 0.86)][..]), (1086., 25., &[(1., 0.44, 0.80)][..]), (1318., 29., &[(-1., 0.40, 0.72)][..]), (1508., 34., &[(1., 0.38, 0.78), (-1., 0.5, 0.82)][..]), (688., 30., &[(-1., 0.4, 0.8)][..]), (540., 24., &[][..])] {
        saguaro(&mut s, (x, ridge(x, 0.) + 3.), h, arms, c);
    }
    // A pick-up on the track along the ridge, and its dust.
    let p = |u: f32, v: f32| (1256. + 0.42 * u, ridge(1256., 0.) + 0.6 + 0.42 * v);
    for i in 0..16 {
        let t = i as f32 / 16.;
        s.oval(p(-34. - 150. * t, -6. - 9. * t), (5. + 9. * t, 2.6 + 4. * t), 0., false, c[1], 0.34 * (1. - t)).soft(3.);
    }
    s.polygon(&[p(-32., -4.), p(-32., -15.), p(-6., -15.), p(-3., -26.), p(14., -26.), p(20., -15.), p(33., -13.), p(34., -4.)], c[5], 1.).toward(p(0., -26.), p(0., -2.), c[7]);
    s.polygon(&[p(-1., -16.), p(1., -23.5), p(12., -23.5), p(16., -16.)], c[9], 0.85);
    for u in [-20., 21.] {
        s.dot(p(u, -3.), 2.8, c[9], 1.);
        s.dot(p(u, -3.), 1.1, c[7], 1.);
    }
    s.layer();
    // Brush and stones on the plain, larger towards the viewer.
    for i in 0..620 {
        let t = hash(i, 41);
        let (x, y) = (1680. * hash(i, 42) - 40., 150. + 860. * t.powf(1.3));
        if y < ridge(x, 2.) + 14. {
            continue;
        }
        let r = 2.4 + 15. * t * t * (0.6 + 0.7 * hash(i, 43));
        s.oval((x + 0.9 * r, y + 0.1 * r), (1.6 * r, 0.26 * r), 0., false, c[3], 0.34).soft(0.10 * r);
        if hash(i, 44) < 0.28 {
            s.oval((x, y - 0.14 * r), (0.62 * r, 0.40 * r), 0., false, c[3], 1.).toward((x - 0.4 * r, y), (x + 0.6 * r, y), c[7]);
            continue;
        }
        for j in 0..9 {
            let a = -TAU / 4. + 2.3 * (j as f32 / 8. - 0.5) + 0.3 * (hash(i * 9 + j, 45) - 0.5);
            let l = r * (0.7 + 0.5 * hash(i * 9 + j, 46));
            s.taper((x, y), (x + l * a.cos(), y + l * a.sin()), 0.16 * r + 0.5, 0.3, mix(c[8], c[2], 0.5 * hash(i * 9 + j, 47)), 0.95);
        }
    }
    // Near by on the left, the largest.
    saguaro(&mut s, (136., 742.), 470., &[(-1., 0.40, 0.70), (1., 0.30, 0.84)], c);
    saguaro(&mut s, (1492., 700.), 300., &[(1., 0.42, 0.76), (-1., 0.34, 0.62)], c);
    s
}

pub fn at(s: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    let mut sky = mix(c[0], c[1], smooth(0., 90., y));
    sky = mix(sky, c[2], 0.34 * smooth(0.50, 0.68, fbm(x * 0.0050, y * 0.07)) * smooth(70., 10., y));
    let sun = ((x - SUN.0).powi(2) + (y - SUN.1).powi(2)).sqrt();
    let mut col = mix(sky, c[5], 0.46 * glow(x, y, SUN.0, SUN.1, 90.));
    col = mix(col, c[5], smooth(SUN.2 + e, SUN.2 - e, sun));
    col = s.paint(0, col, x, y, e);
    if y < 300. {
        for (i, &(at, half, top)) in TOWERS.iter().enumerate() {
            let dx = x - at;
            if dx.abs() > half + 0.9 * (y - 46.).max(0.) + 30. {
                continue;
            }
            let wall = half + 0.10 * (y - top) + 1.1 * (y - 52.).max(0.) - 3.4 * wash(y * 0.13 + 7. * i as f32, if dx < 0. { 1. } else { 2. });
            let crown = top + 3.4 * noise(x * 0.16, i as f32) + 2.2 * wash(x * 0.5, i as f32);
            let rock = (wall - dx.abs()).min(y - crown);
            // One wall catches the late sun; cracks run down it, and beds of stone along it.
            let side = dx * (SUN.0 - at).signum() - 0.24 * half + 5. * (wash(y * 0.08, i as f32) - 0.5);
            let lit = smooth(-2., 2., side);
            let crack = smooth(0.58, 0.82, wash(x * 0.34 + 0.02 * y, y * 0.028 + 5. * i as f32)) * smooth(58., 50., y);
            let bed = 0.5 + 0.5 * ((y + 2. * noise(x * 0.05, 3.)) * 0.92 + 1.6 * noise(y * 0.2, i as f32)).sin();
            let mut hue = mix(c[3], mix(c[2], c[7], 0.35), lit);
            hue = mix(hue, c[4], 0.40 * crack + 0.15 * bed * (1. - 0.4 * lit));
            hue = mix(hue, c[5], 0.42 * lit * smooth(3., 0., y - crown));
            // Scree below the walls.
            let scree = smooth(50., 58., y);
            hue = mix(hue, mix(c[3], c[2], 0.2 + 0.5 * wash((dx / (1. + 0.012 * (y - 50.).max(0.))) * 0.22, y * 0.05)), 0.66 * scree);
            col = mix(col, mix(hue, c[0], 0.14), smooth(-e, e, rock) * smooth(300., 90., y));
        }
    }
    // Rust-coloured foothills, fading into the sand below.
    for i in 0..3 {
        let k = i as f32;
        let d = y - ridge(x, k);
        if d < -e {
            if i == 0 {
                col = s.paint(1, col, x, y, e);
            }
            continue;
        }
        let run = wash(x * 0.045 + 0.05 * d, y * 0.12) - 0.5;
        let sand = mix(c[4], c[1], (0.09 * k + 0.66 * smooth(60., 300., y)).min(0.72));
        let mut sand = lift(sand, 0.05 * run + 0.06 * (fbm(x * 0.012, y * 0.030) - 0.5));
        // Ripples that the wind drew, and shallow beds where water once ran.
        let near = smooth(160., 1000., y);
        let rib = ((y + 12. * noise(x * 0.012, y * 0.02) + 0.10 * x) * 0.55 / (0.4 + near)).sin();
        sand = mix(sand, if rib > 0. { c[5] } else { c[3] }, 0.09 * rib.abs() * smooth(150., 260., y));
        let bed = smooth(0.05, 0., (fbm(x * 0.0032 + 0.0016 * y, y * 0.0060 + 3.) - 0.5).abs());
        sand = mix(sand, c[2], 0.44 * bed * smooth(170., 300., y));
        sand = mix(sand, c[7], 0.55 * smooth(5., 0., d) * smooth(400., 1000., x));
        col = mix(col, sand, smooth(-e, e, d));
        if i == 0 {
            col = s.paint(1, col, x, y, e);
        }
    }
    grain(s.paint(2, col, x, y, e), x, y, 0.014)
}
