use super::{Lab, TAU, fbm, glow, grain, mix, noise, scene::Scene, smooth};

pub const PALETTE: &[u32] = &[0xf9efd6, 0x9fcecf, 0x618e98, 0x28485b, 0xb77846, 0xc14c39, 0x8ba47d, 0xfffbe8];
pub const SAMPLE: (f32, f32) = (0.39, 0.35);

const ROSE: (f32, f32) = (1130., 42.);

/// A square-rigger under sail, with pennants streaming towards the bow.
fn ship(s: &mut Scene, c: &[Lab]) {
    let p = |u: f32, v: f32| (539. + u, 41. + v);
    for (x, y, w) in [(-29., 1., 15.), (-39., 3., 37.), (-13., 5., 35.), (18., 2., 11.)] {
        s.taper(p(x, y), p(x + w, y), 0.4, 1.2, c[3], 0.74);
    }
    let line = |s: &mut Scene, a, b| { s.line(a, b, 0.83, c[3], 1.); };
    line(s, p(-24., -10.), p(-3., -34.));
    line(s, p(-3., -34.), p(34., -10.));
    line(s, p(9., -2.), p(36., -11.));
    s.polygon(&[p(-27., -10.), p(-15., -10.), p(-13., -6.), p(28., -8.), p(15., 0.), p(-17., 0.)], c[3], 1.);
    s.line(p(-21., -6.), p(17., -4.), 1.5, c[4], 1.);
    for i in -3..3 {
        s.dot(p(5. * i as f32, -2.5), 0.74, c[7], 1.);
    }
    for (x, k) in [(-17., 0.7), (-2., 1.), (14., 0.79)] {
        let m = |u: f32, v: f32| p(x + u * k, -6. - v * k);
        s.line(m(0., 0.), m(0., 31.), 1.1, c[3], 1.);
        s.polygon(&[m(0., 31.), m(14., 29.), m(0., 27.)], c[5], 1.);
        for (y, w, h) in [(13., 9., 10.), (25., 6., 9.)] {
            let sail = [m(-w, y), m(w, y), m(w + 2., y - 0.53 * h), m(w, y - h),
                m(0., y - h + 1.), m(-w, y - h), m(-w + 1.8, y - 0.53 * h), m(-w, y)];
            s.polygon(&sail, c[7], 1.).toward(m(0., y), m(-2. * w, y - h), c[4]);
            for edge in sail.windows(2) {
                line(s, edge[0], edge[1]);
            }
            line(s, m(-w - 2., y), m(w + 2., y));
        }
    }
}

pub fn draw(c: &[Lab]) -> Scene {
    let mut s = Scene::default();
    for i in 0..96 {
        let a = TAU * i as f32 / 96.;
        let r = if i % 4 == 0 { 44. } else { 41. };
        let polar = |d: f32| (ROSE.0 + d * 0.82 * a.cos(), ROSE.1 + d * 0.82 * a.sin());
        if i % 6 == 0 {
            s.line(polar(47.), polar(430.), 0.77, c[4], 0.53).fading(polar(47.), polar(430.));
        }
        s.line(polar(38.), polar(r), 0.85, c[3], 0.92);
    }
    // The course rounds the two islands and ends in the lee of the headland.
    for (a, b, d, f) in [
        ((359., 154.), (470., 110.), (465., 23.), (540., 23.)),
        ((540., 23.), (655., 23.), (593., 118.), (772., 172.)),
        ((772., 172.), (896., 209.), (930., 422.), (1087., 507.)),
        ((1087., 507.), (1162., 548.), (1190., 547.), (1236., 547.)),
    ] {
        let mut last = a;
        for i in 0..=600 {
            let t = i as f32 / 600.;
            let u = 1. - t;
            let at = |a, b, d, f| a * u * u * u + 3. * t * u * (b * u + d * t) + f * t * t * t;
            let p = (at(a.0, b.0, d.0, f.0), at(a.1, b.1, d.1, f.1));
            if (492. ..583.).contains(&p.0) { continue }
            if i == 0 || i == 600 {
                s.dot(p, 6., c[5], 1.);
                s.dot(p, 3.8, c[7], 1.);
            } else if (p.0 - last.0).hypot(p.1 - last.1) >= 7.5 && (p.0 - f.0).hypot(p.1 - f.1) >= 8. {
                last = p;
                s.dot(p, 1.86, c[5], 0.96);
            }
        }
    }
    ship(&mut s, c);
    s
}

pub fn at(s: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    let elevation = |x: f32, y: f32| {
        let hills = fbm(x * 0.0037, y * 0.0037 + 7.);
        let relief = hills + 0.055 * noise(x * 0.044, y * 0.044)
            + 0.24 * glow(x, y, 99., 188., 370.) + 0.18 * glow(x, y, 1500., 800., 395.)
            + 0.21 * glow(x, y, 430., 10., 58.) + 0.18 * glow(x, y, 685., 39., 52.)
            - 0.19 * glow(x, y, 911., 440., 418.) - 0.26 * glow(x, y, ROSE.0, ROSE.1, 145.);
        (relief - 0.597) * 32.
    };
    // Measure line widths across the slope, so the pen stays fine in flat country.
    let h = elevation(x, y);
    let slope = ((elevation(x + 1., y) - h).powi(2) + (elevation(x, y + 1.) - h).powi(2)).sqrt().clamp(0.018, 0.24);
    let contour = |v: f32, w: f32| (w / e).min(1.) * smooth((w + e * 0.8) * slope, 0., (v - v.round()).abs());
    let water = mix(c[1], c[7], 0.42 * smooth(-11., 0., h));
    let water = mix(water, c[2], 0.39 * contour(h, 1.1) * smooth(-4., -1., h));
    let land = mix(c[0], c[6], 0.64 * smooth(2., 12., h));
    let land = mix(land, c[4], 0.54 * contour(h, 0.88));
    let col = mix(water, land, smooth(-0.1, 0.1, h));
    let mut col = mix(col, c[3], 0.8 * (2.2 / e).min(1.) * smooth((2.2 + e) * slope, 0., h.abs()));
    let grid = |v: f32| (v - 105. * (v / 105.).round()).abs();
    let (a, b) = (grid(x - 75. + (x - 800.) * y * 0.00012), grid(y - 51. - 0.000095 * (x - 1125.).powi(2)));
    col = mix(col, c[3], 0.28 * smooth(0.5 + e, 0., a.min(b)));
    col = mix(col, c[3], 0.53 * smooth(0.9 + e, 0., a.min(b)) * smooth(7., 4., a.max(b)));

    let (u, v) = ((x - ROSE.0) / 0.82, (y - ROSE.1) / 0.82);
    let r = (u * u + v * v).sqrt();
    if r < 66. {
        for ring in [34., 38., 46.] {
            col = mix(col, c[3], smooth(0.86 + e, 0., (r - ring).abs()));
        }
        for (dx, dy, size, ink) in [((u + v) * 0.707, (v - u) * 0.707, 40., c[4]), (u, v, 47., c[3])] {
            let d = dx.abs().min(dy.abs()) + 0.19 * (dx.abs().max(dy.abs()) - size);
            let fill = if dx * dy * (dx.abs() - dy.abs()) > 0. { ink } else { c[7] };
            col = mix(col, ink, smooth(1. + e, 0., d));
            col = mix(col, fill, smooth(0., -e, d));
        }
        col = mix(col, c[5], smooth(5. + e, 5. - e, r));
    }
    grain(s.over(col, x, y, e), x, y, 0.032)
}
