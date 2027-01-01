use super::{Lab, TAU, fbm, glow, grain, hash, mix, noise, scene::Scene, smooth};

pub const PALETTE: &[u32] = &[0x020812, 0x0b2f6e, 0x04625f, 0x7fdcf2, 0x1a1450, 0xbdf7ea, 0x050d20];
pub const SAMPLE: (f32, f32) = (0.32, 0.94);

pub fn draw(_: &[Lab]) -> Scene {
    Scene::default()
}

/// How far down a thread has come at a point: the same along all of its length.
fn lie(x: f32, y: f32) -> f32 {
    let u = x * 0.0021;
    let v = y * 0.0024;
    let slow = noise(u * 0.9 + 0.35 * v, v * 0.7 + 3.);
    let fold = noise(u * 1.9 - 0.8 * v + 2. * slow, v * 1.2 + 9.);
    let deep = y + 300. * (slow - 0.5) + 205. * (fold - 0.5) + 46. * (x * 0.0062 + 2.4 * slow + 0.0012 * y).sin();
    // At the surface the threads pinch together, then fan out on the
    // other side of each turn. The first crest passes just under the glass.
    let tide = 29. + 19. * (x * 0.019 + 4. * fold).sin() + 16. * (x * 0.008 + 1.8).cos();
    let stream = (y - tide) * (1.9 + 1.1 * (x * 0.012 - y * 0.016).cos()) + 27. * (fold - slow);
    stream + (deep - stream) * smooth(34., 233., y)
}

pub fn at(_: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    let l = lie(x, y);
    // How close together the threads are, and how they turn to the light.
    let down = (lie(x, y + 2.) - lie(x, y - 2.)) * 0.25;
    let across = (lie(x + 2., y) - lie(x - 2., y)) * 0.25;
    let wave = l / 148.;
    let crest = wave - wave.round();
    let steep = (across * across + down * down).sqrt().max(0.05);
    // Each wave is bright at its crest, and falls off slowly behind it.
    let sheen = (-crest.abs() * if crest < 0. { 4.2 } else { 13. }).exp();
    let hue = mix(mix(c[1], c[2], smooth(0.36, 0.64, noise(x * 0.0016 + 3., l * 0.0021))), c[4], 0.72 * smooth(0.56, 0.78, noise(x * 0.0019, l * 0.003 + 8.)));
    let surf = smooth(180., 15., y);
    let hue = mix(hue, mix(c[2], c[1], smooth(0.05, 0.9, (x * 0.011 + l * 0.006).sin())), 0.74 * surf);
    // Quieter in the middle, where there is something to read.
    let rest = 1. - 0.56 * glow(x, 1.25 * y, 980., 660., 520.);
    let strong = rest * (0.35 + 0.65 * smooth(0.32, 0.66, fbm(x * 0.0022 + 5., y * 0.0022))).max(0.84 * surf).max(0.88 * smooth(363., 0., x));
    let mut col = mix(c[0], c[6], 0.8 * fbm(x * 0.003, y * 0.004));
    col = mix(col, hue, (0.14 + 0.78 * sheen) * strong);
    col = mix(col, c[3], 0.24 * sheen * strong * (surf + smooth(300., 0., x)));
    // Threads: nine to a wave, finer ones between them.
    for (many, width, light) in [(9., 1.05, 0.62), (27., 0.50, 0.26)] {
        let t = wave * many;
        let near = (t - t.round()).abs() * 148. / (many * steep);
        let own = hash(t.round() as i32, many as i32);
        let thread = smooth(width + e, (width - e).max(0.), near) * (width / (0.6 * e)).min(1.);
        let run = smooth(0.30, 0.74, noise(x * 0.004 + 40. * own, own * 9.));
        col = mix(col, mix(hue, c[3], 0.35 + 0.65 * sheen), light * thread * strong * (0.20 + 0.80 * sheen) * (0.35 + 0.65 * run));
        // Beads of light on some.
        if many < 10. && (own > 0.48 || t.round() == 0.) {
            let gap = 58. + 90. * hash(t.round() as i32, 5);
            let b = x / gap + 31. * own;
            let id = b.round() as i32;
            let d = (((b - b.round()) * gap).powi(2) + near * near).sqrt();
            let on = hash(id, t.round() as i32 + 77);
            if on > 0.45 {
                col = mix(col, c[5], strong * (on - 0.25) * (smooth(1.5 + e, 1.5 - e, d) + 0.30 * (-d / 5.).exp()));
            }
        }
    }
    col = mix(col, c[3], 0.62 * strong * (-crest.abs() * 148. / steep / 1.5).exp());
    let haze = 0.5 + 0.5 * (TAU * 0.0007 * x).cos();
    grain(mix(col, c[1], 0.05 * haze), x, y, 0.009)
}
