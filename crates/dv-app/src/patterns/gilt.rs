use super::{Lab, chip, fbm, glow, grain, hash, mix, scattered, scene::Scene, smooth, wash};

pub const PALETTE: &[u32] = &[0x060912, 0x152838, 0x237470, 0x7cacac, 0xb47137, 0xffe3a1, 0x592c4d];
pub const SAMPLE: (f32, f32) = (0.28, 0.53);

pub fn draw(_: &[Lab]) -> Scene {
    Scene::default()
}

pub fn at(_: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    let light = (0.17 + 0.61 * smooth(348., 4., y) + 0.79 * glow(x, y, 56., 397., 331.)
        + 0.58 * glow(x, y, 1480., 793., 397.) + 0.33 * glow(x, y, 403., 668., 292.)).min(1.);
    let cloud = fbm(x * 0.003, y * 0.004);
    let veins = fbm(x * 0.011 + 2. * cloud, y * 0.006 + 2. * cloud);
    let grainy = wash(x * 0.18, y * 0.18);
    let u = x - 114. + 81. * cloud + 32. * veins + 3. * grainy;
    let v = y + 117. * cloud - 44. * veins + 2. * grainy;
    let (id, joint, _, _) = chip(u * 0.77 + v * 0.63, v * 0.77 - u * 0.63, 227.);
    // A long fracture cuts across the small ones. The stone on the far
    // side shows a different face, with bands of agate parallel to the break.
    let split = y - 53. - 32. * (x * 0.012 + cloud * 3.).sin() + 91. * (cloud - 0.5) + 46. * (veins - 0.5) + 3. * grainy;
    let edge = joint.min(split.abs());
    let across = smooth(e, -e, split);
    let mineral = mix(c[2], c[6], (hash(id, 4) - across).abs());
    let stone = mix(c[1], mineral, 0.74 * smooth(0.23, 0.87, veins + 0.28 * hash(id, 9)));
    let band = (veins * 77. + cloud * 24. + edge * 0.23).sin();
    let agate = (0.82 * split - 16. * veins - grainy).sin();
    let stone = mix(stone, c[3], 0.35 * smooth(0.24, 1., band) * smooth(0.38, 0.67, veins));
    let stone = mix(stone, mix(mineral, c[3], 0.45), 0.47 * smooth(-0.2, 1., agate) * smooth(55., 0., split.abs()));
    let metal = mix(c[4], c[5], 0.30 * grainy + 0.48 * wash(x * 0.028, y * 0.028) + 0.22 * smooth(2., 0., edge));
    let width = 0.25 + 1.56 * veins + grainy + 1.9 * smooth(17., 0., split.abs().max(joint));
    // Gold dust, the more of it the nearer to the break.
    let flecks = if edge > 29. { 0. } else {
        scattered(x, y, 3.4, 21).filter(|&(id, ..)| hash(id, 1) < 0.62 * smooth(31., 2., edge)).fold(0., |most: f32, (id, dx, dy)| {
            let r = 0.35 + 0.85 * hash(id, 2).powi(3);
            most.max(smooth(r + e, r - 0.5 * e, dx.hypot(dy)) * (0.35 + 0.65 * hash(id, 3)))
        })
    };
    let base = mix(c[0], stone, light);
    let base = mix(base, c[4], 0.30 * light * (-edge / 10.).exp());
    let shine = glow(x, y, 555., 24., 169.) + glow(x, y, 1150., 40., 131.);
    let shade = 0.32 * smooth(164., 24., y) * (1. - shine);
    let base = mix(base, metal, (light + 0.26 * shine - shade).clamp(0., 1.) * (width / e).min(1.) * smooth(width + e, width - e, edge).max(flecks));
    grain(base, x, y, 0.014)
}
