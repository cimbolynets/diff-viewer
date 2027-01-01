use super::{Lab, TAU, fbm, glow, grain, hash, lift, mix, noise, scene::{Point, Scene}, smooth, wash};
use super::flora::{Habit, grow, leaf as blade};

pub const PALETTE: &[u32] = &[0xc1e4f2, 0xfffbe6, 0xffffff, 0xcfe28a, 0x93bf62, 0x509454, 0x246451, 0x6f6553, 0x9a8c72, 0x4b4a40, 0xe9efaa, 0xc56337, 0xffce73, 0x6bbcec];
pub const SAMPLE: (f32, f32) = (0.95, 0.39);

/// Where the trees lead the eye: the clearing between the crowns.
const TOP: Point = (848., 379.);
const SUN: Point = (568., 26.);

/// A pair of maple keys, with fine veins fanning out into the wings.
fn keys(s: &mut Scene, c: &[Lab], (x, y): Point, angle: f32, k: f32) {
    for side in [-1., 1.] {
        let a = angle + side * 0.63;
        let p = |u: f32, v: f32| (x + k * (u * a.cos() - v * a.sin()), y + k * (u * a.sin() + v * a.cos()));
        s.petal(p(0., 0.), p(29., 1.5 * side), k * 5.2, 0., c[11], 0.95).toward(p(8., 0.), p(34., 0.), c[12]);
        for i in -2..=2 {
            s.line(p(3., 0.), p(26. - (i as f32).abs(), 1.9 * i as f32 + 1.2 * side), 0.52 * k, c[1], 0.64);
        }
        s.oval(p(4., 0.), (5.1 * k, 3.3 * k), a, false, c[7], 1.).toward(p(5., -4.), p(3., 3.), c[11]);
        s.oval(p(4., -1.4), (2.3 * k, 0.8 * k), a, true, c[12], 0.7);
    }
}

/// The crowns as seen from the ground: the middle of each, and how wide it is. They never
/// touch: a seam of sky is left between them.
fn crowns() -> Vec<(Point, f32, i32)> {
    let mut all = vec![((93., 432.), 205., 71), ((413., 46.), 138., 64), ((707., 67.), 112., 181), ((1250., 34.), 146., 98)];
    for i in 0..1400 {
        let at = (-120. + 1840. * hash(i, 1), -130. + 1260. * hash(i, 2));
        let d = ((at.0 - TOP.0).powi(2) + (1.25 * (at.1 - TOP.1)).powi(2)).sqrt();
        let size = 54. + 0.125 * d + 34. * hash(i, 3);
        // Open sky over the clearing.
        if d < 250. + size * 0.7 {
            continue;
        }
        if all.iter().all(|(o, r, _)| ((at.0 - o.0).powi(2) + (at.1 - o.1).powi(2)).sqrt() > 0.90 * (size + r)) {
            all.push((at, size, i));
        }
    }
    all
}

pub fn draw(c: &[Lab]) -> Scene {
    let mut s = Scene::default();
    let crowns = crowns();
    // How far a crown reaches in a direction.
    let reach = |r: f32, id: i32, a: f32| r * (1.02 + 0.30 * (noise(a.cos() * 1.7 + 20., a.sin() * 1.7 + id as f32 * 0.37) - 0.5) + 0.20 * (noise(a.cos() * 5. + 50., a.sin() * 5. + id as f32 * 0.7) - 0.5));
    for &((x, y), r, id) in &crowns {
        // The leaves above, seen against the light.
        for j in 0..(2.9 * r) as i32 {
            let k = id * 700 + j;
            let a = TAU * hash(k, 1);
            let d = hash(k, 2).sqrt();
            let at = (x + d * reach(r, id, a) * a.cos(), y + d * reach(r, id, a) * a.sin());
            let hue = mix(c[3], c[4], 0.9 * (1. - d) + 0.3 * hash(k, 3));
            leaf(&mut s, at, a + 1.6 * (hash(k, 4) - 0.5), 6. + 0.035 * r + 5. * hash(k, 5), hue, 0.82);
        }
    }
    // Trunks lean in from all around, each to its crown.
    for &((x, y), r, id) in &crowns {
        let (dx, dy) = (x - TOP.0, y - TOP.1);
        let d = (dx * dx + dy * dy).sqrt();
        let (ux, uy) = (dx / d, dy / d);
        let foot = (x + ux * 1500., y + uy * 1500.);
        let thick = 9. + 0.045 * d;
        let fork = (x + 0.16 * r * ux, y + 0.16 * r * uy);
        s.taper(foot, fork, thick * 4.4, thick * 0.72, c[7], 1.);
        // Bark: the side to the light, and furrows along it.
        let side = if ux * 0.4 - uy > 0. { 1. } else { -1. };
        let off = |p: Point, k: f32| (p.0 - uy * k * side, p.1 + ux * k * side);
        s.taper(off(foot, thick * 1.2), off(fork, thick * 0.18), thick * 1.5, thick * 0.24, c[8], 0.75).soft(thick * 0.2);
        s.taper(off(foot, -thick * 1.4), off(fork, -thick * 0.22), thick * 1.3, thick * 0.2, c[9], 0.6).soft(thick * 0.2);
        for j in 0..7 {
            let k = (j as f32 - 3.) / 3.4;
            s.taper(off(foot, thick * k * 2.), off(fork, thick * k * 0.3), 1.3, 0.6, c[9], 0.35);
        }
        let habit = Habit { gnarl: 0.34, pull: 0., aim: 0., dense: 3.4, orders: 2 };
        for b in 0..6 {
            let a = (-uy).atan2(-ux) + TAU * (b as f32 + 0.5 * hash(id, 30 + b)) / 6.;
            for twig in grow(fork, a, 0.84 * r * (0.8 + 0.3 * hash(id, 40 + b)), thick * 0.46, &habit, id * 9 + b).iter().rev() {
                let n = twig.path.len() - 1;
                for (i, p) in twig.path.windows(2).enumerate() {
                    s.taper(p[0], p[1], twig.thick(i as f32 / n as f32), twig.thick((i + 1) as f32 / n as f32), if twig.order == 0 { c[7] } else { mix(c[7], c[5], 0.4) }, 0.95);
                }
            }
        }
    }
    for &((x, y), r, id) in &crowns {
        // And those below the branches, in clumps, some in the shade of others.
        for j in 0..(3.4 * r) as i32 {
            let k = id * 900 + j + 77;
            let clump = j % 9;
            let (b, far) = (TAU * hash(id, 60 + clump), 0.74 * hash(id, 80 + clump).sqrt());
            let (a, near) = (TAU * hash(k, 1), 0.34 * r * hash(k, 2).sqrt());
            let m = far * reach(r, id, b);
            let at = (x + m * b.cos() + near * a.cos(), y + m * b.sin() + near * a.sin());
            let hue = match hash(k, 3) {
                h if h < 0.30 => mix(c[5], c[6], hash(k, 6)),
                h if h < 0.74 => mix(c[4], c[5], hash(k, 6)),
                _ => mix(c[3], c[10], hash(k, 6)),
            };
            leaf(&mut s, at, a, 6. + 0.035 * r + 6. * hash(k, 5), hue, 0.93);
        }
    }
    // A few on their way down through the clearing.
    for (p, a, k) in [((588., 409.), 3.2, 0.78), ((747., 301.), 4.1, 0.85), ((901., 480.), 1.0, 0.68), ((1066., 511.), 0.14, 0.82)] {
        keys(&mut s, c, p, a, k);
    }
    for i in 0..12 {
        let (a, d) = (TAU * hash(i, 901), 250. * hash(i, 902).sqrt());
        let p = (TOP.0 + 1.3 * d * a.cos(), TOP.1 + 0.8 * d * a.sin());
        leaf(&mut s, p, TAU * hash(i, 903), 6. + 6. * hash(i, 904), mix(c[4], c[3], hash(i, 905)), 0.9);
    }
    // The branch closest to the eye runs across the sunlit crowns.
    for (x, y, d, k) in [(387., -5., 1., 0.85), (1292., -9., -1., 1.23)] {
        let p = |u: f32, v: f32| (x + d * k * u, y + k * v);
        s.taper(p(0., 0.), p(88., 26.), 8. * k, 3. * k, c[9], 1.);
        s.taper(p(88., 26.), p(176., 15.), 3. * k, k, c[7], 1.);
        for (u, v, a) in [(41., 12., 1.83), (56., 17., -0.75), (73., 22., 1.), (94., 25., -1.), (148., 18., -0.64), (173., 15., 0.28)] {
            let a = if d > 0. { a } else { TAU / 2. - a };
            blade(&mut s, p(u, v), a, 48. * k, 23. * k, 0.12, c[6], c[5], c[10], 0.);
        }
        for (u, v, t) in [(112., 23., 0.98), (148., 18., 0.8)] {
            s.taper(p(u, v), p(u + 3., v + 9.), 1.7 * k, 0.9 * k, c[6], 1.);
            keys(&mut s, c, p(u + 3., v + 9.), TAU / 4. - d * 0.17, k * t);
        }
    }
    s
}

/// One leaf, with a lighter half.
fn leaf(s: &mut Scene, at: Point, a: f32, l: f32, hue: Lab, opacity: f32) {
    s.oval(at, (l, l * 0.52), a, true, hue, opacity);
    s.oval((at.0 - l * 0.14 * a.sin(), at.1 + l * 0.14 * a.cos()), (l * 0.86, l * 0.24), a, true, lift(hue, 0.045), 0.8 * opacity);
}

/// `f` of an angle, going over into itself where the angle starts anew, on the left.
fn around(a: f32, f: impl Fn(f32) -> f32) -> f32 {
    let over = 0.5 * smooth(0.5 * TAU - 0.4, 0.5 * TAU, a.abs());
    if over == 0. { f(a) } else { f(a) * (1. - over) + f(a - TAU * a.signum()) * over }
}

pub fn at(s: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    let blue = mix(c[0], c[13], 0.76 * glow(x, y, SUN.0, SUN.1, 135.));
    let mut sky = mix(blue, c[1], 0.9 * glow(x, y, TOP.0, TOP.1, 450.));
    let cloud = smooth(0.46, 0.70, fbm(x * 0.0040 + 2., y * 0.0056));
    sky = mix(sky, c[2], 0.72 * cloud);
    let col = s.over(sky, x, y, e);
    // The sun comes through: over the leaves in shafts, and where they are thin.
    let (dx, dy) = (x - SUN.0, y - SUN.1);
    let a = dy.atan2(dx);
    let d = (dx * dx + dy * dy).sqrt();
    let ray = smooth(0.48, 0.92, 0.6 * around(a, |a| wash(a * 7. + 60., 3.)) + 0.5 * around(a, |a| wash(a * 19. + 90., 5.)));
    let col = mix(col, c[1], 0.34 * ray * smooth(800., 40., d) + 0.26 * glow(dx, dy, 0., 0., 170.));
    let burst = (5. * a + 0.4).sin().abs().powi(24);
    let col = mix(col, c[2], (-(d - 9.).max(0.) / (9. + 64. * burst)).exp() * smooth(225., 50., d));
    grain(col, x, y, 0.014)
}
