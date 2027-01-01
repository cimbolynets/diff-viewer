use super::{Lab, flora, grain, glow, hash, lift, mix, scene::{Point, Scene, rounded}, smooth};

pub const PALETTE: &[u32] = &[0xfdf5ec, 0xd6e9fa, 0xccbde6, 0x54428d, 0xa688dc, 0xffeeff, 0x507570, 0x91b782, 0xffdc83, 0x352d55, 0xee9041];
pub const SAMPLE: (f32, f32) = (0.37, 0.34);

/// Silky lemon wings, with a second pair showing behind the first.
fn butterfly(s: &mut Scene, c: &[Lab], (x, y): Point, k: f32, face: f32, tilt: f32) {
    let p = |u: f32, v: f32| (x + k * face * (u * tilt.cos() - v * tilt.sin()), y + k * (v * tilt.cos() + u * tilt.sin()));
    for spread in [0.45, 1.] {
        let w = |u: f32, v: f32| p(u * spread - v * (1. - spread) * 0.43, v * (1.13 - 0.13 * spread));
        for (u, v, r) in [(-16., -2., 9.), (-10., -15., 10.)] {
            let outline = |f: f32| rounded(&[w(0., 0.), w(u * 0.34, v - 0.15 * r * f), w(u - 0.35 * r * f, v - r * f),
                w(u - 0.87 * r * f, v - 0.69 * r * f), w(u - r * f, v), w(u - 0.75 * r * f, v + r * f * 0.69),
                w(u * 0.75, v + r * f * 0.84), w(u * 0.28, 1.)]);
            s.polygon(&outline(1.), c[9], 1.);
            s.polygon(&outline(0.73), c[8], 1.).toward(w(u, v), w(0., 0.), c[10]);
            for j in -2..=2 {
                let a = j as f32 * 0.39;
                let spot = w(u - 0.87 * r * a.cos(), v + r * a.sin());
                s.line(w(0., 0.), spot, k * 0.55, c[9], 0.68);
                s.dot(spot, 0.76 * k, c[5], 1.);
            }
        }
    }
    s.taper(p(3., -2.), p(-15., 7.), 3.2 * k, 0.7 * k, c[9], 1.);
    s.dot(p(3., -2.), k * 2.2, c[9], 1.);
    for h in [-6., -10.] {
        s.taper(p(3., -2.), p(9., h), 0.86 * k, 0.4 * k, c[9], 1.);
        s.dot(p(9., h), 0.7 * k, c[9], 1.);
    }
}

pub fn draw(c: &[Lab]) -> Scene {
    let mut s = Scene::default();
    for i in 0..47 {
        let x = i as f32 * 36.;
        let air = glow(x, 0., 515., 0., 133.) + glow(x, 0., 1169., 0., 115.);
        if air > 0.6 { continue }
        let end = 38. + 140. * hash(i, 2) + 465. * glow(x, 0., 130., 0., 145.);
        s.line((x, -10.), (x + 24., end), 1.4, c[6], 0.18);
        for j in 0..(end / 5.) as i32 {
            let t = j as f32 * 5. / end;
            let k = i * 211 + j;
            let side = if j % 2 == 0 { 1. } else { -1. };
            let p = (x + 24. * t + side * 11. * (1. - t), t * end);
            s.oval(p, (15. - 10. * t, 7. - 4. * t), side * 0.9, false, mix(c[2], c[5], hash(k, 3)), 0.65);
        }
    }

    for i in 0..31 {
        let x = 54. * i as f32 + 22. * hash(i, 6);
        if (452. ..588.).contains(&x) || (1110. ..1246.).contains(&x) { continue }
        let y = 35. + 25. * (x * 0.025).cos();
        let a = 0.6 + hash(i, 5) * 2.;
        for j in 0..7 {
            let side = if j % 2 == 0 { 1. } else { -1. };
            let b = a + side * 0.96;
            let t = 10. * j as f32;
            let p = (x + t * a.cos(), y - 70. + t * a.sin());
            s.line((x, y - 70.), p, 1., c[6], 0.8);
            let hue = mix(c[6], c[7], hash(i, j));
            flora::leaf(&mut s, p, b, 34., 13., 0.18 * side, hue, lift(hue, 0.09), c[1], 0.);
        }
    }

    for (i, (x, end)) in [
        (14., 295.), (65., 550.), (120., 398.), (176., 328.), (203., 249.), (282., 108.),
        (346., 215.), (391., 158.), (453., 76.), (494., 33.), (570., 26.), (604., 53.), (758., 102.),
        (824., 66.), (982., 125.), (1048., 90.), (1092., 156.), (1136., 65.), (1171., 40.), (1262., 168.), (1293., 83.),
        (1420., 116.), (1497., 220.), (1542., 415.), (1598., 168.),
    ].into_iter().enumerate() {
        let k = i as i32 * 137;
        let scale = (end / 87_f32).clamp(0.42, 1.);
        let lean = (hash(k, 5) * 42. - 21.) * scale;
        let n = (end / (6. * scale)) as i32;
        let stem = |t: f32| (x + t * lean + 6. * (t * 6. + i as f32).sin(), t * end);
        for j in 0..n {
            s.line(stem(j as f32 / n as f32), stem((j + 1) as f32 / n as f32), 1.1, c[3], 0.7);
        }
        for j in (0..=n).rev() {
            let t = j as f32 / n as f32;
            let side = if j % 2 == 0 { 1. } else { -1. };
            let a = side * (0.1 + t + hash(k, j) * 0.85);
            let r = scale * (0.30 + 0.79 * (1. - t * t)) * (0.66 + 0.58 * hash(k + j, 8));
            let p = stem(t);
            let u = p.0 + side * r * (3. + 16. * hash(k + j, 7)) * (1. - t.powi(6));
            let v = p.1 + 8. * scale * hash(k, j);
            s.line(p, (u, v), 0.9, c[3], 0.78);
            let shade = mix(c[3], c[4], hash(k + j, 3));
            s.oval((u, v + 5. * r), (12. * r, 7. * r), a, false, shade, 0.93);
            s.oval((u - side * 4. * r, v + 2. * r), (9. * r, 5. * r), a * 1.3, false, lift(shade, 0.11), 0.95);
            s.oval((u + side * 4. * r, v), (13. * r, 7. * r), a * 0.6, false, mix(shade, c[5], 0.36 + 0.53 * hash(k, j + 1)), 0.98)
                .toward((u, v - 6. * r), (u, v + 11. * r), shade);
            s.oval((u, v + 3. * r), (5. * r, 2. * r), a, false, c[5], 0.8);
            s.dot((u, v + 4. * r), 1.45 * r, c[8], 0.9);
        }
    }
    butterfly(&mut s, c, (541., 31.), 0.95, 1., -0.15);
    butterfly(&mut s, c, (1203., 47.), 1.12, -1., 0.08);
    butterfly(&mut s, c, (352., 357.), 1.51, -1., -0.29);
    butterfly(&mut s, c, (448., 288.), 0.81, -1., 0.29);
    butterfly(&mut s, c, (1336., 534.), 1.16, 1., -0.28);
    for i in 0..104 {
        let p = (hash(i, 42) * 1600., 130. + hash(i, 43).powi(2) * 780.);
        let r = 3. + hash(i, 44) * 6.;
        s.oval(p, (r, 0.43 * r), hash(i, 45) * 3., false, c[4], 0.24 + 0.39 * hash(i, 46)).toward(p, (p.0, p.1 - r), c[5]);
    }
    s
}

pub fn at(s: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    let sky = mix(c[1], c[0], smooth(80., 970., y));
    let sky = mix(sky, c[2], 0.72 * glow(x, y, 85., 304., 365.));
    grain(s.over(sky, x, y, e), x, y, 0.018)
}
