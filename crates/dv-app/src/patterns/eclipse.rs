use super::{Lab, fbm, glow, mix, scene::Scene, smooth, stars, wash};

pub const PALETTE: &[u32] = &[0x04050b, 0x171129, 0x493051, 0xd7623b, 0xffd99a, 0xb2c4fa, 0x0b1120];
pub const SAMPLE: (f32, f32) = (0.36, 0.39);

pub fn draw(_: &[Lab]) -> Scene {
    Scene::default()
}

pub fn at(_: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    let (u, v) = (x - 558., y - 26.);
    let r = (u * u + v * v).sqrt();
    let cloud = fbm(x * 0.004, y * 0.004);
    let mut sky = mix(c[0], c[1], 0.72 * cloud);
    // A violet rift in the star field runs down the left of the sky.
    let dust = fbm(x * 0.009, y * 0.007);
    let drift = x + 0.47 * y + 167. * (cloud - 0.5) + 71. * (dust - 0.5);
    let veil = glow(drift, 0., 290., 0., 208.);
    sky = mix(sky, c[2], 0.89 * veil * smooth(0.21, 0.74, dust));
    sky = mix(sky, c[5], 0.21 * veil * smooth(0.52, 0.83, dust * 0.79 + 0.21 * wash(x * 0.03, y * 0.04)));
    sky = stars(sky, c[5], c[4], x * 0.001, y * 0.001, e * 0.001, 0.66);

    if r < 600. {
        let d = (r - 18.).max(0.);
        let ray = wash(u / r.max(1.) * 36., v / r.max(1.) * 36.);
        let flame = wash(u / r.max(1.) * 8., v / r.max(1.) * 8.);
        let corona = (-d / (27. + 78. * flame)).exp() * (0.23 + 0.26 * ray);
        sky = mix(sky, c[3], corona + 0.52 * (-d / 9.).exp());
        sky = mix(sky, c[4], (-d / (2.1 + 2. * ray)).exp());
        sky = mix(sky, c[0], smooth(18. + e, 18. - e, r));
        sky = mix(sky, c[4], 0.78 * glow(u, v, -15., -10., 4.) + 0.21 * glow(u, v, -15., -10., 16.));
    }

    // The thin atmosphere of a second, much nearer world.
    let limb = ((x - 1985.).powi(2) + (y - 1400.).powi(2)).sqrt() - 1600.;
    let rim = 0.95 * glow(x, y, 1128., 42., 333.) + 0.60 * glow(x, y, 790., 344., 536.);
    sky = mix(sky, c[2], rim * (-limb.abs() / 87.).exp());
    sky = mix(sky, c[6], smooth(e, -e, limb));
    if limb < 0. {
        let haze = fbm(x * 0.014 + 7., limb * 0.054);
        let towns = smooth(0.55, 0.72, haze) * wash(x * 0.26, limb * 0.75).powi(3);
        sky = mix(sky, c[2], 0.65 * haze * (limb / 136.).exp());
        sky = mix(sky, c[4], 0.84 * towns * smooth(-435., -19., limb));
    }
    sky = mix(sky, c[3], rim * 0.6 * (-limb.abs() / 12.).exp());
    mix(sky, c[4], rim * 0.62 * (-limb.abs() / 2.).exp())
}
