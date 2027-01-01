use super::{Lab, TAU, fbm, glow, grain, hash, mix, noise, scene::{Point, Scene}, smooth, stars, wash};

pub const PALETTE: &[u32] = &[0x9caee0, 0xe3d8f0, 0xffe6d6, 0xfff8ec, 0xf0c49a, 0xd99a78, 0xa9a0d8, 0x547ac3, 0xe88f86, 0x554687, 0xf7dcae, 0x55a9bb, 0xffffff];
pub const SAMPLE: (f32, f32) = (0.94, 0.47);

struct Planet {
    at: Point,
    r: f32,
    /// Its colours: light bands, dark bands, and its night side.
    hues: [usize; 3],
    bands: f32,
    ring: f32,
    seed: f32,
}

const PLANETS: &[Planet] = &[
    Planet { at: (1352., 590.), r: 195., hues: [10, 4, 9], bands: 9., ring: 2.15, seed: 3. },
    Planet { at: (201., 360.), r: 152., hues: [3, 8, 9], bands: 0., ring: 0., seed: 11. },
    Planet { at: (1144., 41.), r: 36., hues: [1, 7, 9], bands: 7., ring: 2.31, seed: 17. },
    Planet { at: (639., 30.), r: 13., hues: [3, 11, 9], bands: 0., ring: 0., seed: 23. },
    Planet { at: (524., 24.), r: 20., hues: [3, 5, 9], bands: 5., ring: 2.37, seed: 29. },
    Planet { at: (462., 232.), r: 26., hues: [3, 7, 9], bands: 6., ring: 0., seed: 31. },
    Planet { at: (1490., 196.), r: 48., hues: [3, 11, 9], bands: 0., ring: 0., seed: 37. },
    Planet { at: (356., 716.), r: 58., hues: [10, 8, 9], bands: 8., ring: 0., seed: 43. },
    Planet { at: (1250., 39.), r: 10., hues: [10, 8, 9], bands: 0., ring: 0., seed: 8. },
];

pub fn draw(c: &[Lab]) -> Scene {
    let mut s = Scene::default();
    // Two tilted orbits, seen nearly edge-on. Gold beads mark equal intervals of angle.
    for (x, y, a, b) in [(524., 25., 131., 28.), (1144., 42., 118., 45.)] {
        let p = |t: f32| (x + a * t.cos(), y + b * t.sin() + 0.16 * a * t.cos());
        for i in 0..120 {
            let t = TAU * i as f32 / 120.;
            s.line(p(t), p(t + TAU / 120.), 1.1, c[3], 0.81);
            if i % 20 == 0 {
                s.dot(p(t), 3., c[3], 0.91);
                s.dot(p(t), 2.1, c[5], 0.90);
            }
        }
    }
    for i in 0..70 {
        let at = (1600. * hash(i, 1), 700. * hash(i, 2));
        let r = 2.6 + 6.4 * hash(i, 3).powi(3);
        for (u, v) in [(1., 0.15), (0.15, 1.)] {
            s.oval(at, (r * u, r * v), 0., false, c[12], 0.95);
        }
        s.dot(at, 0.34 * r, c[12], 1.).soft(0.2 * r);
    }
    s
}

/// The way round the large one on which its moons and the small ones lie.
fn path(x: f32, y: f32, k: f32) -> f32 {
    let (dx, dy) = (x - PLANETS[0].at.0, y - PLANETS[0].at.1);
    let (u, v) = (0.94 * dx + 0.34 * dy, 0.94 * dy - 0.34 * dx);
    ((u * u + (v * 1.5).powi(2)).sqrt() - k).abs() / 1.2
}

pub fn at(s: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    let mut col = mix(c[0], c[1], smooth(-40., 420., y));
    col = mix(col, c[2], smooth(300., 860., y + 0.10 * (x - 800.)));
    // A veil of stardust from the left top to the right.
    let lie = y - 0.34 * x + 60. * (fbm(x * 0.003, y * 0.003) - 0.5);
    let veil = (-((lie - 60.) / 210.).powi(2)).exp() * smooth(0.36, 0.68, fbm(x * 0.0044 + 3., y * 0.0044));
    col = mix(col, mix(c[6], c[8], smooth(200., 1300., x)), 0.26 * veil);
    col = mix(col, c[12], 0.50 * (-((lie - 60.) / 90.).powi(2)).exp() * smooth(0.46, 0.74, fbm(x * 0.0056 + y * 0.0042, y * 0.0056 - x * 0.0042 + 5.)));
    col = stars(col, c[12], c[12], 0.001 * x, 0.001 * y, 0.001 * e, 2.);
    for (i, k) in [372., 509., 624., 798., 1048., 1354.].into_iter().enumerate() {
        let d = path(x, y, k);
        col = mix(col, c[12], (0.62 - 0.06 * i as f32) * smooth(0.85 + e, 0., d) + 0.10 * (-d / 6.).exp());
    }
    col = s.over(col, x, y, e);
    for (i, p) in PLANETS.iter().enumerate() {
        let (u, v) = ((x - p.at.0) / p.r, (y - p.at.1) / p.r);
        let d = (u * u + v * v).sqrt();
        if d > 2.5 {
            continue;
        }
        let edge = e / p.r;
        let [pale, deep, night] = p.hues.map(|h| c[h]);
        let tilt = 0.93 * v + 0.37 * u;
        let along = 0.93 * u - 0.37 * v;
        let bulge = along / (1. - tilt * tilt).max(0.02).sqrt();
        let skin = if p.bands > 0. {
            // Cloud drawn out along its bands, with whirls where two meet.
            let whirl = fbm(bulge * 1.5 + p.seed, tilt * 9.) - 0.5;
            let fine = fbm(bulge * 3.2 + 9., tilt * 30. + p.seed) - 0.5;
            let band = 0.5 + 0.5 * ((tilt + 0.050 * whirl) * p.bands * 2.1 + 1.2 * noise(tilt * 5., p.seed)).sin();
            let mut skin = mix(pale, deep, (0.16 + 0.60 * band + 0.55 * fine + 0.35 * whirl).clamp(0., 1.));
            if i == 0 {
                let spot = (((bulge + 0.34) / 0.19).powi(2) + ((tilt + 0.03) / 0.080).powi(2)).sqrt();
                skin = mix(skin, c[8], 0.62 * smooth(1.15, 0.7, spot));
                skin = mix(skin, c[3], 0.55 * smooth(0.18, 0., (spot - 1.05).abs()));
            }
            skin
        } else {
            // Seas and craters.
            let sea = smooth(0.44, 0.60, fbm(u * 1.5 + p.seed, v * 1.5));
            let mut skin = mix(pale, deep, 0.24 + 0.44 * sea + 0.5 * (fbm(u * 6. + p.seed, v * 6.) - 0.5));
            for j in 0..9 {
                let id = j + 40 * i as i32;
                let (a, m) = (TAU * hash(id, 5), 0.86 * hash(id, 6).sqrt());
                let size = 0.05 + 0.13 * hash(id, 7).powi(2);
                let (cu, cv) = (u - m * a.cos(), v - m * a.sin());
                let cd = (cu * cu + cv * cv).sqrt() / size;
                if cd < 1.4 {
                    let inside = smooth(1. + edge / size, 1. - edge / size, cd);
                    skin = mix(skin, night, 0.30 * inside * smooth(0.5, -1., (cu + cv) / size));
                    skin = mix(skin, c[12], 0.42 * smooth(0.26, 0., (cd - 1.02).abs()) * smooth(-0.3, 0.9, (cu + cv) / size));
                }
            }
            skin
        };
        // Light from the top left; the far side is lost in the air.
        let light = smooth(-0.92, 0.62, -(0.62 * u + 0.74 * v) + 0.08);
        let dusk = mix(mix(c[1], c[2], smooth(200., 800., y)), night, 0.49 + 0.29 * smooth(180., 50., y));
        let body = mix(skin, dusk, 0.84 * (1. - light));
        let body = mix(body, c[12], 0.44 * glow(u, v, -0.42, -0.50, 0.60));
        let body = mix(body, c[12], 0.50 * smooth(0.90, 1., d) * light);
        let (ru, rv) = (along, tilt * 3.9);
        let ring = (ru * ru + rv * rv).sqrt();
        let (from, to) = (1.30, p.ring.max(1.3));
        let t = (ring - from) / (to - from).max(0.01);
        let gaps = 1. - 0.92 * smooth(0.030, 0.012, (t - 0.64).abs()) - 0.5 * smooth(0.014, 0.004, (t - 0.86).abs());
        let grooves = 0.62 + 0.24 * wash(t * 46., p.seed) + 0.2 * wash(t * 17., 4.);
        let veil = if p.ring > 0. { smooth(0., 0.02, t) * smooth(1., 0.97, t) * gaps * grooves.min(1.) } else { 0. };
        let shade = smooth(1.02, 0.9, ((along - 0.22).powi(2) + (tilt * 1.2 - 0.42).powi(2)).sqrt()) * if rv < 0. { 1. } else { 0. };
        let rings = mix(mix(c[3], deep, 0.20 + 0.52 * wash(t * 21., p.seed + 2.)), night, 0.30 * shade);
        col = mix(col, c[12], 0.34 * (-(d - 1.).max(0.) / 0.10).exp() * light.max(0.25));
        if rv < 0. {
            col = mix(col, rings, veil);
        }
        col = mix(col, body, smooth(1. + edge, 1. - edge, d));
        if rv >= 0. {
            col = mix(col, rings, veil);
        }
    }
    // Clouds below, with light on their tops.
    for j in 0..3 {
        let k = j as f32;
        let h = 872. + 48. * k - 74. * (fbm(x * (0.0042 - 0.0007 * k) + 3.1 * k, k + 1.) - 0.42) - 20. * (fbm(x * 0.02, k + 5.) - 0.5).abs() - 15. * (1. - (2. * noise(x * 0.018 + k, 2.) - 1.).abs());
        let d = y - h;
        let puff = mix(mix(c[3], c[2], 0.25 + 0.2 * k), c[1], 0.62 * smooth(8., 90., d));
        col = mix(col, mix(puff, c[12], 0.62 * (-d.max(0.) / 11.).exp()), smooth(-3. - e, 4. + e, d) * 0.94);
    }
    grain(col, x, y, 0.011)
}
