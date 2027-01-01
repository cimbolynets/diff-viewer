use super::{Lab, TAU, fbm, glow, grain, hash, mix, noise, scene::{Point, Scene}, smooth, stars, wash};
use super::{flora::{Bloom, Habit, bud, cherry, grow, leaf, loose, wood}, land::ripple};

pub const PALETTE: &[u32] = &[0x0a0714, 0x23102c, 0x4a1c3f, 0xffe3cf, 0x1a0d18, 0x6b3b4c, 0xb23a62, 0xffc9d2, 0x7c1c3c, 0xffcf7d, 0x5a3040, 0x8b5548];
pub const SAMPLE: (f32, f32) = (0.80, 0.62);

const MOON: (f32, f32, f32) = (1170., 41., 33.);
/// Where the lake begins.
const LAKE: f32 = 668.;

pub fn draw(c: &[Lab]) -> Scene {
    let mut s = Scene::default();
    let bloom = Bloom { deep: c[6], pale: c[7], heart: c[8], pollen: c[9], shade: c[0] };
    // Near by, out of focus, in the corners.
    let dim = bloom.tinted(c[1], 0.70);
    let near = Habit { gnarl: 0.3, pull: 0.05, aim: -0.2, dense: 0.7, orders: 2 };
    for (from, angle, aim, id) in [((1670., 1000.), -2.3, -2.9, 9)] {
        let bough = grow(from, angle, 400., 26., &Habit { aim, ..near }, id);
        for twig in bough.iter().rev() {
            wood(&mut s, twig, |_| mix(c[4], c[1], 0.3), c[1], 9.);
        }
        for twig in &bough {
            for i in 0..twig.path.len() as i32 * 2 {
                let k = id * 900 + twig.order * 90 + i;
                let (at, _) = twig.at(0.2 + 0.8 * hash(k, 1));
                let at = (at.0 + 50. * (hash(k, 2) - 0.5), at.1 + 50. * (hash(k, 3) - 0.5));
                cherry(&mut s, at, 26. + 9. * hash(k, 4), TAU * hash(k, 5), 0.8, &dim, k, 9.);
            }
        }
    }
    // Across the top, fine enough to be seen whole there; large and near down the left.
    let habit = Habit { gnarl: 0.34, pull: 0.10, aim: 0.02, dense: 1.25, orders: 3 };
    let back = Habit { aim: 3.06, ..habit };
    let hang = Habit { gnarl: 0.40, pull: 0.06, aim: 1.25, dense: 0.9, orders: 2 };
    let boughs = [
        (grow((240., -6.), 0.16, 640., 11., &habit, 11), 0.62),
        (grow((1634., 50.), 3.10, 520., 12., &back, 42), 0.62),
        (grow((880., -14.), 0.5, 190., 6., &Habit { aim: 0.1, ..habit }, 5), 0.56),
        (grow((-20., 70.), 0.95, 700., 27., &hang, 23), 2.3),
        (grow((1634., 120.), 2.5, 420., 15., &Habit { aim: 2.0, ..hang }, 8), 1.1),
    ];
    // Dark before the moon, and lit by it farther off, where the sky is as dark as they are.
    let from_moon = |at: Point| ((at.0 - MOON.0).powi(2) + (at.1 - MOON.1).powi(2)).sqrt();
    let bark = |at: Point, thick: f32| mix(c[4], c[5], (0.30 + 0.34 * smooth(5., 2., thick)) * smooth(50., 190., from_moon(at)));
    // Petals in the air, clear of all that grows.
    let clear = |at: Point| boughs.iter().all(|(bough, large)| {
        let wide = 24. * large + 10.;
        bough.iter().flat_map(|twig| &twig.path).all(|p| (p.0 - at.0).powi(2) + (p.1 - at.1).powi(2) > wide * wide)
    });
    for i in 0..60 {
        let at = (1600. * hash(i, 401), 150. + 850. * hash(i, 402));
        let near = hash(i, 403);
        if clear(at) {
            loose(&mut s, at, 5. + 6. * near, &bloom.tinted(c[1], 0.25 + 0.3 * hash(i, 404)), i, 0.9, if near > 0.8 { 4. } else { 0.5 });
        }
    }
    // The far boughs, then each of the near ones: of each all wood, what sprouts from it, and the
    // flowers over both.
    for group in [0..3, 4..5, 3..4] {
        for twig in boughs[group.clone()].iter().flat_map(|b| b.0.iter().rev()) {
            wood(&mut s, twig, |at| bark(at, twig.from), c[5], 0.);
        }
        for what in [Part::Sprouts, Part::Flowers] {
            for b in group.clone() {
                let (bough, large) = &boughs[b];
                for (k, twig) in bough.iter().enumerate() {
                    let id = (b * 1000 + k * 17) as i32;
                    let long = (twig.path.len() as f32 / f32::max(*large, 0.8)).ceil() as i32;
                    for i in 0..long {
                        let t = (i as f32 + hash(id, 200 + i)) / long as f32;
                        if twig.order == 0 && t < 0.35 {
                            continue;
                        }
                        let (at, along) = twig.at(t);
                        // The moon shows between them.
                        if b < 3 && (from_moon(at) < MOON.2 + 8. && hash(id, 300 + i) < 0.86 || hash(id, 330 + i) < 0.30) {
                            continue;
                        }
                        cluster(&mut s, what, at, along, *large, &bloom, c, id + i * 7);
                    }
                    if what == Part::Sprouts {
                        let (end, along) = twig.at(1.);
                        bud(&mut s, end, along + 0.3, 4.6 * large, &bloom, c[10], 0.);
                        bud(&mut s, end, along - 0.5, 3.8 * large, &bloom, c[10], 0.);
                    }
                }
            }
        }
    }
    s
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    /// Buds and young leaves.
    Sprouts,
    Flowers,
}

/// What grows at one place of a twig, `large` times its usual size.
#[allow(clippy::too_many_arguments)]
fn cluster(s: &mut Scene, what: Part, at: Point, along: f32, large: f32, bloom: &Bloom, c: &[Lab], id: i32) {
    let kind = hash(id, 1);
    if kind < 0.30 {
        return;
    }
    if what == Part::Sprouts {
        for j in 0..2 {
            let a = along + if j == 0 { 0.9 } else { -1. } + 0.5 * hash(id, 40 + j);
            if hash(id, 45 + j) < 0.30 {
                bud(s, at, a, (3.2 + 1.6 * hash(id, 47 + j)) * large, bloom, c[10], 0.);
            } else if hash(id, 45 + j) > 0.82 {
                leaf(s, at, a, (17. + 9. * hash(id, 48 + j)) * large, 3.6 * large, 0.1, mix(c[10], c[0], 0.3), c[11], c[10], 0.);
            }
        }
        return;
    }
    let many = if kind > 0.80 { 3 } else if kind > 0.52 { 2 } else { 1 };
    for j in 0..many {
        let a = TAU * hash(id, 10 + j);
        let d = 11. * large * hash(id, 20 + j);
        let lit = smooth(700., 60., ((at.0 - MOON.0).powi(2) + (at.1 - MOON.1).powi(2)).sqrt());
        let own = bloom.tinted(c[2], 0.62 - 0.42 * lit - 0.12 * hash(id, 25 + j));
        let r = (11.5 + 5.5 * hash(id, 30 + j)) * large;
        cherry(s, (at.0 + d * a.cos(), at.1 + d * a.sin()), r, TAU * hash(id, 33 + j), 0.62 + 0.38 * hash(id, 36 + j), &own, id + j, 0.);
    }
}

/// The sky with the moon, and hills along the lake.
fn night(c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    let mut sky = mix(c[0], c[1], smooth(-60., 560., y));
    sky = mix(sky, c[2], 0.74 * glow(0.7 * x, y, 0.7 * MOON.0, MOON.1, 260.) + 0.40 * glow(x, y, 980., 640., 420.));
    sky = stars(sky, c[7], c[3], 0.001 * x, 0.001 * y, 0.001 * e, 0.7);
    let d = ((x - MOON.0).powi(2) + (y - MOON.1).powi(2)).sqrt();
    // The moon, hazed by thin cloud.
    let seas = smooth(0.46, 0.62, fbm(x * 0.046 + 4., y * 0.046)) * 0.30 + 0.13 * fbm(x * 0.16, y * 0.16);
    let moon = mix(c[3], c[5], seas + 0.14 * (d / MOON.2).powi(4));
    sky = mix(sky, c[3], 0.36 * (-(d - MOON.2).max(0.) / 15.).exp());
    sky = mix(sky, moon, 0.88 * smooth(MOON.2 + e, MOON.2 - e, d));
    let cloud = smooth(0.50, 0.74, fbm(x * 0.0040 + 3., y * 0.020)) * smooth(40., 150., y);
    sky = mix(sky, mix(c[2], c[1], 0.45), 0.62 * cloud);
    for j in 0..3 {
        let k = j as f32;
        let h = 560. + 34. * k - (150. - 34. * k) * (noise(x * (0.0030 + 0.0008 * k) + 4.1 * k, k + 6.) - 0.44) - 16. * (fbm(x * 0.022, k) - 0.5);
        let hue = mix(mix(c[1], c[2], 0.62 - 0.22 * k), c[0], 0.10 + 0.24 * k);
        sky = mix(sky, mix(hue, mix(c[2], c[1], 0.3), 0.66 * smooth(10., 96., y - h)), smooth(-e, e, y - h));
    }
    sky
}

pub fn at(s: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    let down = y - LAKE;
    let col = if down < 0. {
        night(c, x, y, e)
    } else {
        let side = ripple(x, y, down);
        let m = night(c, (x + side).clamp(0., 1599.), LAKE - 0.9 * down - 0.4 * side.abs() - 1., 2. * e);
        // The moon lies on the water, in pieces.
        let wide = 26. + 0.22 * down;
        let road = (-((x + 3. * side - MOON.0) / wide).powi(2)).exp() * smooth(0.40, 0.78, wash(x * 0.022, y * 0.30));
        mix(mix(m, c[0], 0.26), c[3], 0.62 * road * smooth(0., 30., down))
    };
    grain(s.over(col, x, y, e), x, y, 0.010)
}
