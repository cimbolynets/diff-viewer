use super::{Lab, grain, hash, mix, scene::Scene, smooth};

pub const PALETTE: &[u32] = &[0xb6cfec, 0xfff3e1, 0xf7fbff, 0xa2bcd5, 0x567793, 0x2f4862, 0xb25647, 0xffd889];
pub const SAMPLE: (f32, f32) = (0.92, 0.39);

fn hill(x: f32) -> f32 {
    70. + 25. * (x * 0.009).cos() - 12. * (x * 0.014).sin()
        - 27. * super::glow(x, 0., 548., 0., 138.) + 17. * super::glow(x, 0., 1118., 0., 146.) - 20. * super::glow(x, 0., 1227., 0., 62.)
}

fn spruce(s: &mut Scene, c: &[Lab], x: f32, y: f32, height: f32, seed: i32) {
    let p = |u: f32, v: f32| (x + height * u, y + height * (v - 1.));
    s.line(p(0., 0.24), p(0., 1.), height * 0.038, c[5], 1.);
    for j in (0..6).rev() {
        let v = j as f32 * 0.118;
        let w = 0.085 + v * 0.24;
        let q = w * (0.76 + hash(seed, j) * 0.38);
        s.polygon(&[p(0., v), p(w, v + 0.33), p(0., v + 0.3), p(-q, v + 0.32)], mix(c[4], c[5], hash(seed, j)), 1.);
        s.polygon(&[p(0., v), p(w * 0.86, v + 0.277), p(0., v + 0.19), p(-q * 0.96, v + 0.3)], c[3], 1.);
        s.polygon(&[p(0., v), p(w * 0.42, v + 0.18), p(0., v + 0.145), p(-q * 0.94, v + 0.287)], c[2], 1.);
    }
}

/// What a spruce casts, along ground that `falls` that much for its height.
fn shadow(s: &mut Scene, c: &[Lab], x: f32, y: f32, height: f32, falls: f32) {
    s.oval((x + height * 0.37, y + 0.37 * height * falls), (height * 0.48, height * 0.047), falls.atan(), false, c[4], 0.19);
}

pub fn draw(c: &[Lab]) -> Scene {
    let mut s = Scene::default();
    let near = [(62., 292., 175.), (144., 315., 202.), (203., 277., 108.), (285., 360., 163.),
        (346., 384., 114.), (401., 395., 178.), (1326., 559., 126.), (1407., 570., 219.),
        (1507., 600., 345.), (1598., 639., 256.)];
    let ridge = || (0..110).map(|i| (i, i as f32 * 15.)).filter(|(_, x)| !(1196. ..1243.).contains(x))
        .map(|(i, x)| (i, x, (19. + 48. * hash(i, 1)).min(hill(x) - 3. - 19. * hash(i, 12))));
    for (_, x, height) in ridge() {
        shadow(&mut s, c, x, hill(x), height, (hill(x + 0.8 * height) - hill(x)) / (0.8 * height));
    }
    for (x, y, height) in near {
        shadow(&mut s, c, x, y, height, 0.014);
    }
    s.layer();
    for (i, x, height) in ridge() {
        spruce(&mut s, c, x, hill(x), height, i);
    }
    for (x, k) in [(165., 0.77), (494., 0.49), (551., 0.59), (1070., 0.61), (1136., 0.89), (1484., 0.71)] {
        let p = |u: f32, v: f32| (x + k * u, hill(x) + k * v);
        let mut face = |points: &[(f32, f32)], ink| {
            let path: Vec<_> = points.iter().map(|&(u, v)| p(u, v)).collect();
            s.polygon(&path, ink, 1.);
        };
        face(&[(-36., 10.), (-36., -20.), (35., -20.), (35., 10.)], c[5]);
        face(&[(-36., 10.), (-36., -20.), (-15., -43.), (6., -20.), (6., 10.)], c[6]);
        face(&[(12., -41.), (12., -57.), (20., -57.), (20., -41.)], c[6]);
        face(&[(-17., -46.), (20., -46.), (42., -18.), (4., -18.)], c[3]);
        s.line(p(11., -57.), p(21., -57.), 3. * k, c[2], 1.);
        s.line(p(-16., -46.), p(20., -46.), 4. * k, c[2], 1.);
        s.dot(p(-15., -23.), 3.4 * k, c[7], 1.);
        s.line(p(-41., -18.), p(-16., -46.), 6. * k, c[2], 1.);
        s.line(p(-16., -46.), p(7., -18.), 5. * k, c[2], 1.);
        for u in [-26., -5., 17., 28.] {
            s.line(p(u, -10.), p(u, -4.), 6. * k, c[7], 1.);
            s.line(p(u, -13.), p(u, -1.), 0.82 * k, c[6], 1.);
            s.line(p(u - 3., -7.), p(u + 3., -7.), 0.82 * k, c[6], 1.);
        }
        s.line(p(-15., -9.), p(-15., 7.), 8. * k, c[5], 1.);
        s.oval(p(0., 11.), (44. * k, 4. * k), 0., false, c[2], 1.);
        for i in 0..15 {
            let t = i as f32 / 14.;
            let r = k * (2. + 8. * t);
            s.dot(p(16. + 27. * t * t, -62. - 31. * t), r, c[2], 0.32 * (1. - t)).soft(r);
        }
    }
    // At the end of the lane, a snowman in a long woollen scarf.
    let p = |u: f32, v: f32| (1219. + u, hill(1219.) + 6. + v);
    s.oval(p(5., 0.), (18., 2.), 0., false, c[4], 0.32);
    for d in [-1., 1.] {
        s.taper(p(5. * d, -12.), p(18. * d, -22. + 4. * d), 1.8, 0.7, c[5], 1.);
    }
    for (y, r) in [(-10., 11.), (-26., 8.)] {
        s.dot(p(0., y), r, c[2], 1.).toward(p(0., y - 2.), p(r, y + 3.), c[3]);
    }
    s.taper(p(-8., -20.), p(7., -18.), 4., 5., c[6], 1.);
    s.taper(p(5., -18.), p(14., -8.), 4., 3., c[6], 1.);
    s.line(p(-9., -31.), p(8., -30.), 3., c[5], 1.);
    s.line(p(0., -33.), p(0., -38.), 11., c[5], 1.);
    s.taper(p(-3., -26.), p(-13., -24.), 2.8, 0.3, c[6], 1.);
    for (x, y) in [(-5., -28.), (0., -28.), (-2., -13.), (-2., -7.)] {
        s.dot(p(x, y), 1., c[5], 1.);
    }
    for (i, (x, y, h)) in near.into_iter().enumerate() {
        spruce(&mut s, c, x, y, h, i as i32);
    }
    // The stride and the size of the tracks grow towards the viewer.
    for j in 0..114 {
        let t = j as f32 / 113.;
        let k = 0.18 + t * t;
        let x = 1120. + 167. * (t * 9.).sin() * t;
        let y = hill(1136.) + 12. + t * t * 954.;
        let side = if j % 2 == 0 { 1. } else { -1. };
        let a = (1908. * t).atan2(167. * (9. * t * (t * 9.).cos() + (t * 9.).sin()));
        s.oval((x + side * 4. * k, y), (5. * k, 2.4 * k), a + side * 0.14, false, c[4], 0.46);
    }
    for i in 0..1350 {
        s.dot((hash(i, 12) * 1600., hash(i, 13) * if i < 1250 { 960. } else { 96. }), 0.7 + 2.8 * hash(i, 14).powi(3), c[2], 0.84);
    }
    s
}

pub fn at(s: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    let sky = mix(c[0], c[1], smooth(-10., 115., y));
    let mut snow = mix(c[2], c[3], 0.61 * smooth(90., 380., y));
    for j in 0..4 {
        let t = j as f32;
        let h = 280. + t * 206. - 74. * (x * 0.0038 + t * 4.).cos() + 26. * (x * 0.007 + t).sin();
        let shade = mix(c[2], c[3], 0.56 * smooth(0., 236., y - h));
        snow = mix(snow, shade, smooth(-e, e, y - h));
    }
    // A shadow falls on the snow, not on the sky over it.
    let base = mix(sky, s.paint(0, snow, x, y, e), smooth(-e, e, y - hill(x)));
    grain(s.paint(1, base, x, y, e), x, y, 0.016)
}
