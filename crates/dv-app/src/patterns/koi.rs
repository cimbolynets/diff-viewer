use super::{Lab, TAU, chip, fbm, glow, grain, hash, lift, mix, noise, scene::{Point, Scene, rounded}, smooth, wash};

pub const PALETTE: &[u32] = &[0xd6efe6, 0xa6d9d2, 0x6fb7b8, 0xffffff, 0xfff7ea, 0xf0532b, 0xf7a23b, 0x2f3b52, 0x5fa777, 0x3c8067, 0xa9d08f, 0xf6a9bd, 0xfde6ea, 0xf6cf62, 0xb9c7b0, 0x2f7f88];
pub const SAMPLE: (f32, f32) = (0.35, 0.48);

/// A fish from its nose on, seen from above. `bend` is how it swings its tail, and `kind` which
/// of its patches it has.
fn koi(s: &mut Scene, nose: Point, angle: f32, long: f32, bend: f32, kind: i32, c: &[Lab]) {
    let n = 22;
    let mut spine = vec![nose];
    let mut way = Vec::new();
    for i in 0..n {
        let t = i as f32 / n as f32;
        let a = angle + TAU / 2. + bend * (0.15 + t * t * 1.25) * (1.2 * t * TAU * 0.55 + 0.4).sin();
        way.push(a);
        let p = spine[i];
        spine.push((p.0 + long / n as f32 * a.cos(), p.1 + long / n as f32 * a.sin()));
    }
    way.push(way[n - 1]);
    let half = |t: f32| long * 0.118 * (0.30 + 0.70 * smooth(0., 0.24, t)) * (1. - 0.84 * smooth(0.30, 1., t));
    let at = |t: f32, side: f32| {
        let f = t.clamp(0., 1.) * n as f32;
        let i = (f as usize).min(n - 1);
        let (p, q, k) = (spine[i], spine[i + 1], f - i as f32);
        let a = way[i] + (way[i + 1] - way[i]) * k;
        (p.0 + (q.0 - p.0) * k - side * a.sin(), p.1 + (q.1 - p.1) * k + side * a.cos())
    };
    let turn = |t: f32| way[((t * n as f32) as usize).min(n)];
    let (main, second) = [(c[5], c[5]), (c[6], c[6]), (c[5], c[7]), (c[6], c[4])][kind as usize % 4];
    let base = if kind % 4 == 3 { c[6] } else { c[4] };
    let outline = |grow: f32, dx: f32, dy: f32| {
        let side = |k: f32| (0..=18).map(move |i| i as f32 / 18. * 0.94).map(move |t| (t, k));
        let edge: Vec<Point> = side(1.).chain(side(-1.).rev()).map(|(t, k)| at(t, k * (half(t) + grow))).map(|p| (p.0 + dx, p.1 + dy)).collect();
        edge
    };
    s.polygon(&outline(2., 0.06 * long, 0.094 * long), c[15], 0.41).soft(0.034 * long);
    // Fins, thin enough to see through.
    let fin = |s: &mut Scene, t: f32, side: f32, out: f32, l: f32, w: f32| {
        let (p, a) = (at(t, side * half(t) * 0.7), turn(t) + side * out);
        let tip = (p.0 + l * a.cos(), p.1 + l * a.sin());
        s.petal(p, tip, w, 0.05, mix(base, main, 0.24), 0.78).toward(p, tip, c[3]);
        for j in -2..=2 {
            let b = a + 0.13 * j as f32;
            s.line((p.0 + 0.2 * l * b.cos(), p.1 + 0.2 * l * b.sin()), (p.0 + 0.9 * l * b.cos(), p.1 + 0.9 * l * b.sin()), 0.7, main, 0.25);
        }
    };
    for side in [-1., 1.] {
        fin(s, 0.25, side, 0.95, long * 0.20, long * 0.062);
        fin(s, 0.56, side, 0.62, long * 0.11, long * 0.034);
        fin(s, 0.92, side * 0.4, 0.36, long * 0.27, long * 0.056);
    }
    s.polygon(&rounded(&outline(0., 0., 0.).into_iter().step_by(2).collect::<Vec<_>>()), base, 1.);
    for side in [-1., 1.] {
        for i in 1..17 {
            let t = i as f32 / 18.;
            s.line(at(t, side * half(t) * 0.84), at(t + 0.06, side * half(t + 0.06) * 0.84), half(t) * 0.30, c[14], 0.34).soft(half(t) * 0.16);
        }
    }
    let marks: &[(f32, f32, f32, f32)] = match kind % 4 {
        0 => &[(0.13, 0.1, 0.085, 0.80), (0.37, -0.2, 0.12, 0.80), (0.64, 0.1, 0.11, 0.86)],
        1 => &[(0.22, 0.2, 0.13, 0.75), (0.53, -0.1, 0.13, 0.85), (0.80, 0., 0.06, 0.8)],
        2 => &[(0.16, -0.15, 0.10, 0.78), (0.44, 0.2, 0.13, 0.74), (0.74, 0., 0.08, 0.86)],
        _ => &[(0.30, 0., 0.05, 0.4)],
    };
    for (j, &(t, side, l, w)) in marks.iter().enumerate() {
        let a = turn(t);
        for k in 0..9 {
            let id = (nose.0 as i32) * 7 + kind * 40 + j as i32 * 11 + k;
            let t = t + l * 1.5 * (hash(id, 1) - 0.5);
            let w = half(t) * w * (0.34 + 0.40 * hash(id, 2));
            let room = half(t) * 0.94 - w;
            s.oval(at(t, (side * half(t) * 0.5 + 1.5 * room * (hash(id, 3) - 0.5)).clamp(-room, room)), (long * l * (0.24 + 0.2 * hash(id, 4)), w), a + 0.5 * (hash(id, 5) - 0.5), false, main, 0.96);
        }
    }
    if kind % 4 == 2 {
        for k in 0..7 {
            let t = 0.22 + 0.62 * hash(k + kind, 31);
            s.oval(at(t, half(t) * 1.2 * (hash(k + kind, 32) - 0.5)), (long * 0.022, long * 0.014), turn(t), false, second, 0.95);
        }
    }
    // Scales, a little net of light.
    for i in 0..19 {
        let t = 0.20 + 0.034 * i as f32;
        for k in -3..=3 {
            let side = (k as f32 + 0.5 * (i % 2) as f32) / 3.6;
            if side.abs() < 0.9 {
                let (p, a) = (at(t, side * half(t)), turn(t));
                let r = half(t) * 0.17;
                s.line((p.0 - r * a.sin(), p.1 + r * a.cos()), (p.0 + 0.9 * r * a.cos(), p.1 + 0.9 * r * a.sin()), 0.6, c[7], 0.13);
                s.line((p.0 + r * a.sin(), p.1 - r * a.cos()), (p.0 + 0.9 * r * a.cos(), p.1 + 0.9 * r * a.sin()), 0.6, c[7], 0.13);
            }
        }
    }
    for i in 0..9 {
        let t = 0.34 + 0.036 * i as f32;
        s.line(at(t, 0.), at(t + 0.04, 0.), long * 0.010, if kind % 4 == 3 { lift(main, -0.06) } else { c[14] }, 0.55);
    }
    s.line(at(0.12, -0.28 * half(0.2)), at(0.52, -0.28 * half(0.5)), half(0.3) * 0.2, c[3], 0.26).soft(half(0.3) * 0.2);
    for side in [-1., 1.] {
        s.dot(at(0.075, side * half(0.075) * 0.74), long * 0.0125, c[7], 1.);
        s.dot(at(0.070, side * half(0.075) * 0.80), long * 0.0045, c[3], 0.9);
        s.taper(at(0.03, side * half(0.03) * 0.5), at(0.01, side * half(0.) * 1.9), 1.3, 0.5, base, 0.95);
    }
}

fn pad(s: &mut Scene, (x, y): Point, r: f32, turn: f32, c: &[Lab], id: i32) {
    let edge = |k: f32| -> Vec<Point> {
        let mut p: Vec<Point> = (0..=90).map(|i| {
            let a = turn + 0.16 + (TAU - 0.32) * i as f32 / 90.;
            let r = k * r * (1. + 0.022 * (a * 9. + id as f32).sin());
            (x + r * a.cos(), y + r * a.sin())
        }).collect();
        p.push((x + 0.06 * r * turn.cos(), y + 0.06 * r * turn.sin()));
        p
    };
    let under: Vec<Point> = edge(1.).into_iter().map(|p| (p.0 + 12., p.1 + 17.)).collect();
    s.polygon(&under, c[15], 0.28).soft(8.);
    let hue = mix(c[8], c[9], 0.7 * hash(id, 2));
    s.polygon(&edge(1.), mix(hue, c[10], 0.45), 1.);
    s.polygon(&edge(0.955), hue, 1.).toward((x - r, y - r), (x + r, y + r), lift(hue, -0.06));
    for i in 0..15 {
        let a = turn + 0.3 + (TAU - 0.6) * i as f32 / 14.;
        let at = |d: f32, t: f32| (x + d * r * (a + t).cos(), y + d * r * (a + t).sin());
        s.taper(at(0.05, 0.), at(0.62, 0.), 1.5, 0.9, c[10], 0.6);
        s.line(at(0.62, 0.), at(0.9, 0.09), 0.8, c[10], 0.46);
        s.line(at(0.62, 0.), at(0.9, -0.09), 0.8, c[10], 0.46);
    }
    for i in 0..3 {
        // On the leaf, clear of its cleft.
        let (a, d) = (turn + 0.4 + (TAU - 0.8) * hash(id, 10 + i), r * (0.12 + 0.60 * hash(id, 14 + i)));
        let (p, b) = ((x + d * a.cos(), y + d * a.sin()), 2. + 3. * hash(id, 18 + i));
        s.dot(p, b, c[0], 0.5);
        s.dot((p.0 - 0.3 * b, p.1 - 0.3 * b), 0.34 * b, c[3], 1.);
    }
}

fn lily(s: &mut Scene, (x, y): Point, r: f32, c: &[Lab]) {
    s.dot((x + 9., y + 13.), 0.86 * r, c[15], 0.26).soft(7.);
    for (ring, many) in [(1., 11), (0.78, 10), (0.54, 8)] {
        for i in 0..many {
            let a = TAU * (i as f32 + 0.5 * ring) / many as f32;
            let at = |d: f32| (x + d * r * ring * a.cos(), y + d * r * ring * a.sin());
            s.oval(at(0.56), (0.5 * r * ring, 0.17 * r), a, true, c[11], 1.).toward(at(1.), at(0.2), mix(c[12], c[3], 0.4));
            s.line(at(0.24), at(0.94), 0.7, c[11], 0.5);
        }
    }
    for i in 0..16 {
        let a = TAU * i as f32 / 16.;
        s.line((x, y), (x + 0.20 * r * a.cos(), y + 0.20 * r * a.sin()), 1.7, c[13], 1.);
    }
    s.dot((x, y), 0.09 * r, c[6], 1.);
}

pub fn draw(c: &[Lab]) -> Scene {
    let mut s = Scene::default();
    for &(x, y, a, long, bend, kind) in &[
        (569., 23., -0.02, 96., 0.51, 2), (598., 27., 3.15, 80., -0.62, 1), (1260., 39., -0.042, 174., 0.55, 0),
        (166., 313., 1.35, 239., 0.72, 2), (222., 463., -0.75, 271., -0.5, 0),
        (522., 670., 0.35, 250., 0.45, 1), (1257., 334., 2.4, 226., 0.5, 2), (1438., 520., -2.0, 196., -0.5, 3),
        (773., 866., 3.35, 214., 0.45, 0), (1130., 639., -0.5, 148., 0.5, 3),
    ] {
        koi(&mut s, (x, y), a, long, bend, kind, c);
    }
    // At the surface the two young fish leave a trail of bubbles.
    for (cx, cy) in [(583., 19.), (1274., 29.), (1227., 353.)] {
        for i in 0..8 {
            let p = (cx + 16. * (hash(i, 2) - 0.5), cy + 40. * (hash(i, 3) - 0.5));
            let r = 1.6 + 2.3 * hash(i, 4);
            s.dot(p, r, c[15], 0.66).toward(p, (p.0 + r, p.1 + r), c[3]);
            s.dot(p, r * 0.71, c[1], 0.8);
            s.dot((p.0 - 0.4 * r, p.1 - 0.4 * r), r * 0.36, c[3], 1.);
        }
    }
    for (i, &(x, y, r)) in [
        (1500., 60., 92.), (1590., 196., 70.), (1404., 148., 44.), (28., 42., 82.), (152., 34., 48.),
        (22., 382., 82.), (108., 417., 46.), (93., 334., 29.), (1548., 802., 104.), (1420., 814., 52.),
        (36., 916., 96.), (152., 968., 50.), (409., 27., 47.), (707., 8., 32.), (1014., 12., 50.),
    ].iter().enumerate() {
        pad(&mut s, (x, y), r, TAU * hash(i as i32, 5), c, i as i32);
    }
    for (x, y, r) in [(1448., 86., 40.), (74., 376., 34.), (1492., 762., 44.), (96., 880., 36.), (450., 18., 16.)] {
        lily(&mut s, (x, y), r, c);
    }
    s
}

pub fn at(s: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    // Pebbles on the ground, seen through the water.
    let (u, v) = (x + 16. * noise(x * 0.012, y * 0.012), y + 16. * noise(x * 0.012 + 9., y * 0.012));
    let (id, edge, px, py) = chip(u, v, 46.);
    let stone = mix(mix(c[1], c[14], 0.55 * hash(id, 3)), c[0], 0.45 * hash(id, 4) + 0.12 * (-(px + py) / 46.));
    let bed = mix(c[2], stone, 0.35 + 0.55 * smooth(0., 9., edge));
    let clear = 0.30 + 0.16 * fbm(x * 0.003, y * 0.003);
    let mut col = mix(mix(c[0], c[1], smooth(0.3, 0.7, fbm(x * 0.0022 + 3., y * 0.0026))), bed, clear);
    col = mix(col, c[15], 0.38 * smooth(236., -16., y) + 0.18 * smooth(315., 0., x));
    // Light bent by the surface.
    let (a, b) = (x + 34. * (fbm(x * 0.008, y * 0.008) - 0.5), y + 34. * (fbm(x * 0.008 + 20., y * 0.008) - 0.5));
    let (_, near, _, _) = chip(a, b, 84.);
    let (_, fine, _, _) = chip(a + 31., b + 17., 52.);
    let net = (1. - smooth(0., 9., near)).powi(2) * 0.62 + (1. - smooth(0., 6., fine)).powi(2) * 0.34;
    col = mix(col, c[3], net * (0.35 + 0.75 * smooth(0.35, 0.65, fbm(x * 0.0036 + 6., y * 0.0036))));
    col = s.over(col, x, y, e);
    for (cx, cy, far) in [(930., 300., 128.), (560., 430., 92.), (1010., 560., 150.), (796., 37., 92.), (574., 39., 53.)] {
        let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
        if d < far {
            let t = d / far;
            let wave = (d * 0.30).cos() * (1. - t) * smooth(0., 0.16, t);
            let side = 0.5 - 0.5 * ((x - cx) + (y - cy)) / d.max(1.) * 0.7;
            col = mix(col, if wave > 0. { c[3] } else { c[2] }, wave.abs() * (0.55 * side + 0.16));
        }
    }
    let sheen = smooth(0.58, 0.8, wash(x * 0.004 + y * 0.002, y * 0.012));
    grain(mix(col, c[3], 0.14 * sheen + 0.20 * glow(x, y, 900., 470., 330.)), x, y, 0.010)
}
