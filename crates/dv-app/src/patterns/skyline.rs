use super::{Lab, fbm, glow, grain, hash, land, mix, scene::Scene, smooth, stars, wash};

pub const PALETTE: &[u32] = &[0x080a1c, 0x2c1f46, 0x7c3b5c, 0xe5875f, 0x1b2040, 0x10142c, 0x090c1c, 0xffc873, 0xffe7b8, 0x9cc8ff, 0xf0588a, 0x4ad6d8, 0x04060e, 0x39406c];
pub const SAMPLE: (f32, f32) = (0.52, 0.72);

const RIVER: f32 = 585.;

/// The towers of one row: how wide their plots are, how high they begin and how much that
/// varies, and how far they are from 0 (near) to 1.
struct Row(f32, f32, f32, f32);

const ROWS: &[Row] = &[Row(37., 15., 51., 0.86), Row(68., 225., 218., 0.52), Row(112., 338., 190., 0.20), Row(88., 481., 84., 0.)];

/// The tower at a point of a row: what of it is there, and its colour.
fn tower(c: &[Lab], row: usize, x: f32, y: f32, e: f32) -> (f32, Lab) {
    let Row(wide, high, more, far) = ROWS[row];
    let along = x + 31. * row as f32;
    let i = (along / wide).floor();
    let id = i as i32 * 7_919 + row as i32 * 104_729;
    let u = along - i * wide - wide * 0.5;
    let half = wide * (0.5 - 0.02 - 0.12 * hash(id, 1));
    // Lower at the sides of the picture.
    let low = 120. * smooth(360., 0., x) * (1. - far) + 70. * smooth(1180., 1600., x);
    // Two clusters of high roofs. Measure from the centre of each plot so the
    // cornices stay level even where the skyline falls away steeply.
    let mid = x - u;
    let top = if row == 0 {
        let d = (mid - 566.).abs().min((mid - 1130.).abs());
        high + 106. * smooth(96., 325., d) + 48. * smooth(61., 34., d) + more * hash(id, 2).powi(2)
    } else {
        high - more * (hash(id, 2).powf(1.5) - 0.3) + low
    };
    let style = (hash(id, 3) * 5.) as i32;
    // Set back in steps, slanted, rounded or plain.
    let (half, top) = match style {
        0 if y < top + 46. => (half * if y < top + 18. { 0.46 } else { 0.72 }, top),
        1 => (half, top + 0.5 * (u + half)),
        2 => (half, top + 26. * (1. - (1. - (u / half).powi(2)).max(0.).sqrt())),
        _ => (half, top),
    };
    let wall = smooth(-e, e, half - u.abs()) * smooth(-e, e, y - top);
    let mast_height = 34. * (1. - 0.68 * far);
    let mast = if style == 0 || style == 4 { smooth(0.9 + e, 0.9, u.abs()) * smooth(-e, e, y - top + mast_height) } else { 0. };
    let cover = wall.max(mast);
    if cover <= 0. {
        return (0., c[0]);
    }
    let down = y - top;
    let mut hue = mix(mix(c[5], c[6], 0.5 * (1. - far)), c[4], 0.26 + 0.44 * smooth(-half, half, u) + 0.2 * hash(id, 4));
    hue = mix(hue, mix(c[1], c[2], smooth(240., RIVER, y)), 0.66 * far + 0.14 * (1. - far) * smooth(500., RIVER, y));
    // Floors of windows. Some are lit, on some floors all.
    let (pw, ph) = ([4.6, 6., 7.6, 6.6][row], [6.4, 8.2, 10.4, 9.][row]);
    // As many as there is room for, in the middle: none is cut by an edge.
    let many = ((2. * half - 4.8) / pw).floor();
    let (cu, cv) = (u / pw + 0.5 * many, down / ph);
    let (wx, wy) = (cu.floor() as i32, cv.floor() as i32);
    let pane = smooth(0.14, 0.24, cu.fract()) * smooth(0.90, 0.80, cu.fract()) * smooth(0.20, 0.32, cv.fract()) * smooth(0.90, 0.78, cv.fract());
    let strips = hash(id, 5) < 0.3;
    let pane = if strips { smooth(0.25, 0.38, cv.fract()) * smooth(0.86, 0.74, cv.fract()) } else { pane };
    let key = if strips { id ^ (wx / 4 * 31) } else { id ^ (wx * 31) };
    let lit = hash(key, wy * 17 + 9);
    let busy = 0.16 + 0.34 * hash(id, 6) + 0.5 * (hash(id, wy + 500) > 0.94) as i32 as f32;
    let inside = (0. ..many).contains(&cu) && down > ph;
    if inside && wall > 0.5 {
        if lit < busy {
            let light = match hash(key, wy * 13 + 3) {
                h if h < 0.62 => c[7],
                h if h < 0.84 => c[8],
                _ => c[9],
            };
            hue = mix(hue, light, pane * (0.30 + 0.62 * hash(key, wy + 77)) * (1. - 0.52 * far));
        } else {
            hue = mix(hue, c[13], 0.30 * pane * (1. - 0.6 * far));
        }
    }
    hue = mix(hue, c[13], 0.62 * (1. - far) * smooth(1.8 + e, 0.4, half - u.abs()) * (u > 0.) as i32 as f32);
    hue = mix(hue, c[13], 0.5 * smooth(1.6 + e, 0.2, down) * (1. - 0.5 * far));
    if mast > 0. && down < 2. - mast_height {
        hue = c[10];
    }
    (cover, hue)
}

fn city(s: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    let mut col = mix(c[0], c[1], smooth(-30., 430., y));
    col = mix(col, c[2], 0.78 * smooth(180., RIVER, y) * (0.55 + 0.6 * fbm(x * 0.002, 2.)));
    col = mix(col, c[3], 0.50 * glow(0.6 * x, y, 0.6 * 760., RIVER, 250.));
    col = stars(col, c[9], c[8], 0.001 * x, 0.001 * y, 0.001 * e, 0.7 * smooth(300., 20., y));
    let cloud = smooth(0.50, 0.72, fbm(x * 0.0026 + 6., y * 0.014));
    col = mix(col, mix(c[1], c[2], 0.25 + 0.6 * smooth(100., 500., y)), 0.58 * cloud);
    let haze = glow(x * 0.30, y, 168., 88., 113.) + glow(x * 0.30, y, 356., 110., 130.);
    col = mix(col, mix(c[2], c[3], 0.28 + cloud * 0.4), 0.83 * haze);
    for row in 0..ROWS.len() {
        if row == 2 {
            col = s.paint(0, col, x, y, e);
        }
        let (cover, hue) = tower(c, row, x, y, e);
        col = mix(col, hue, cover);
        // Haze between the rows, lit by the streets.
        let haze = smooth(330., RIVER, y) * (0.20 - 0.045 * row as f32);
        col = mix(col, mix(c[2], c[3], 0.35), haze);
    }
    col
}

pub fn draw(c: &[Lab]) -> Scene {
    let mut s = Scene::default();
    // The tallest: an old tower with a lit crown, its spire in the top bar.
    let hero = |s: &mut Scene, x: f32, top: f32, k: f32, crown: Lab| {
        let p = |u: f32, v: f32| (x + k * u, top + k * (0.46 * v.min(160.) + (v - 160.).max(0.)));
        s.dot(p(0., 74.), 64. * k, crown, 0.24).soft(60. * k);
        s.taper(p(0., 0.), p(0., 46.), 1.1 * k, 4.4 * k, mix(c[13], crown, 0.55), 1.);
        s.dot(p(0., 0.), 2. * k, c[10], 1.);
        for (i, (w, v, h)) in [(7., 44., 16.), (13., 58., 20.), (20., 76., 30.), (29., 104., 60.), (40., 160., 110.), (54., 268., 600.)].into_iter().enumerate() {
            let wall = mix(c[4], c[13], 0.30 - 0.05 * i as f32);
            s.polygon(&[p(-w, v), p(w, v), p(w, v + h + 4.), p(-w, v + h + 4.)], wall, 1.).toward(p(-w, 0.), p(w, 0.), mix(wall, c[6], 0.62));
            s.line(p(-w, v), p(w, v), 1.8 * k, if i < 4 { crown } else { c[13] }, if i < 4 { 0.95 } else { 0.6 });
            let bays = (w / 4.6) as i32;
            for b in -bays..=bays {
                let u = 4.3 * b as f32;
                if i < 4 {
                    s.taper(p(u, v + 3.), p(u, v + h), 1.9 * k, 1.2 * k, crown, 0.72).fading(p(u, v - 0.5 * h), p(u, v + 1.15 * h));
                    continue;
                }
                s.line(p(u + 2.15, v + 3.), p(u + 2.15, v + h), 0.6 * k, c[6], 0.5);
                for f in 0..(h / 8.) as i32 {
                    let id = i as i32 * 9_000 + b * 101 + f + (x as i32);
                    let q = v + 7. + 8. * f as f32;
                    if p(u, q).1 < RIVER && hash(id, 3) < 0.47 {
                        let hue = if hash(id, 4) < 0.8 { c[7] } else { c[9] };
                        s.polygon(&[p(u - 1.3, q), p(u + 1.3, q), p(u + 1.3, q + 4.6), p(u - 1.3, q + 4.6)], hue, 0.35 + 0.6 * hash(id, 5));
                    }
                }
            }
        }
    };
    // The last flight, catching the sun above the haze.
    let flight = |u: f32, v: f32| (842. + u, 22. + v - 0.12 * u);
    for v in [-1., 1.] {
        s.taper(flight(-7., v), flight(-132., v), 0.7, 3.2, c[10], 0.48).fading(flight(-7., v), flight(-132., v));
    }
    let body = [(-13., -1.), (-15., -6.), (-12., -6.), (-8., -2.), (11., -2.), (16., 1.), (11., 2.), (3., 2.), (-6., 8.), (-9., 8.), (-4., 2.), (-10., 2.)];
    s.polygon(&body.map(|(u, v)| flight(u, v)), c[9], 0.88).toward(flight(0., -3.), flight(0., 2.), c[6]);
    s.dot(flight(-7., 8.), 1., c[10], 1.);
    s.dot(flight(15., 0.), 1.3, c[8], 1.);
    hero(&mut s, 1130., 6., 0.98, c[7]);
    hero(&mut s, 566., 5., 0.77, c[11]);
    hero(&mut s, 129., 63., 0.90, c[10]);
    // On the river: a ferry, and lamps along the bank.
    s.layer();
    for i in 0..58 {
        let at = (14. + 28. * i as f32, RIVER - 5.);
        s.line((at.0, RIVER), at, 1.2, c[12], 1.);
        s.dot(at, 6., c[7], 0.26).soft(5.);
        s.dot(at, 1.6, c[8], 1.);
    }
    let p = |u: f32, v: f32| (424. + 1.3 * u, RIVER + 90. + 1.3 * v);
    s.polygon(&[p(-70., -8.), p(72., -8.), p(60., 7.), p(-62., 7.)], c[12], 1.);
    s.polygon(&[p(-56., -22.), p(50., -22.), p(54., -8.), p(-58., -8.)], c[5], 1.);
    s.polygon(&[p(-34., -33.), p(26., -33.), p(30., -22.), p(-36., -22.)], c[5], 1.);
    for i in 0..13 {
        let u = -52. + 8. * i as f32;
        s.polygon(&[p(u, -18.), p(u + 5., -18.), p(u + 5., -12.), p(u, -12.)], c[7], 0.95);
        if (2..10).contains(&i) {
            s.polygon(&[p(u, -30.), p(u + 5., -30.), p(u + 5., -25.), p(u, -25.)], c[8], 0.9);
        }
        for j in 0..9 {
            let t = j as f32 / 9.;
            let sway = 7. * (hash(i * 20 + j, 3) - 0.5) * (1. + 2. * t);
            s.line(p(u + sway, 12. + 46. * t), p(u + 5. + sway, 12. + 46. * t), 2.2, c[7], 0.42 * (1. - t)).soft(1.);
        }
    }
    s.line(p(6., -33.), p(6., -48.), 1.4, c[12], 1.);
    s.dot(p(6., -49.), 1.9, c[10], 1.);
    s.line(p(-70., -7.), p(72., -7.), 1.2, c[13], 0.9);
    s
}

pub fn at(s: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    let down = y - RIVER;
    let col = if down < 0. {
        city(s, c, x, y, e)
    } else if down < 9. {
        mix(c[12], c[13], 0.30 * smooth(3., 0., down))
    } else {
        // Lights are drawn out in the water, and break up towards the viewer.
        let side = land::ripple(x, y, down) * 1.5;
        let m = |k: f32, drop: f32| city(s, c, (x + k * side).clamp(0., 1599.), (RIVER - (down - 9.) * drop - 12. * k).clamp(1., RIVER - 1.), e * 3.);
        let (a, b) = (m(1., 1.15), m(1.6, 1.9));
        let water: Lab = std::array::from_fn(|i| 0.5 * (a[i] + b[i]));
        let dark = smooth(0.30, 0.66, fbm(x * 0.010, y * 0.10));
        mix(mix(water, c[0], 0.30 + 0.34 * smooth(0., 300., down)), c[12], 0.42 * dark)
    };
    let glint = wash(x * 0.035, y * 0.5) * smooth(0., 40., down);
    let sway = 1.6 * land::ripple(x, y, down.max(0.));
    let col = [(1130., c[7]), (566., c[11]), (129., c[10])].into_iter().fold(col, |col, (at, hue)| {
        let off = (x + sway - at) / (20. + 0.10 * down);
        mix(col, hue, 0.34 * (-off * off - down / 190.).exp() * smooth(8., 30., down) * (0.3 + 0.7 * wash(x * 0.02, y * 0.34)))
    });
    let col = mix(col, c[7], 0.10 * glint * glow(0.5 * x, y, 0.5 * 800., RIVER + 40., 190.));
    grain(s.paint(1, col, x, y, e), x, y, 0.010)
}
