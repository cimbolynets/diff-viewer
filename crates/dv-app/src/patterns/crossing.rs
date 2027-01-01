use super::{Lab, glow, grain, hash, mix, scene::Scene, smooth, wash};

pub const PALETTE: &[u32] = &[0x050a14, 0x172345, 0x653545, 0xffb259, 0xce5646, 0x101427, 0x050713, 0xffe7b2];
pub const SAMPLE: (f32, f32) = (0.85, 0.58);

const TOWERS: [f32; 2] = [500., 1200.];
const MOON: f32 = 1110.;

fn cable(x: f32) -> f32 {
    let v = (x - 850.) / 350.;
    54. - 43. * (v - 2. * (v / 2.).round()).powi(2)
}

pub fn draw(c: &[Lab]) -> Scene {
    let mut s = Scene::default();
    // The far shore sits in haze below the span.
    for i in 0..165 {
        let x = i as f32 * 10.;
        let y = 139. - hash(i, 3) * (29. + 75. * glow(x, 0., 310., 0., 266.) + 56. * glow(x, 0., 1380., 0., 193.));
        s.polygon(&[(x, y), (x + 11., y), (x + 11., 150.), (x, 150.)], c[5], 0.79);
        for j in 0..9 {
            let at = (x + 2. + hash(i, 13 + j) * 7., y + hash(i, 33 + j) * (149. - y));
            s.dot(at, 0.86, c[3], 0.56 * hash(i, 53 + j));
        }
    }
    for i in 0..160 {
        let x = i as f32 * 10.;
        s.line((x, cable(x)), (x + 10., cable(x + 10.)), 2., c[6], 1.);
        if i % 2 == 0 {
            s.line((x, cable(x)), (x, 65.), 1.15, c[6], 1.);
            s.dot((x, cable(x)), 4.7, c[3], 0.26).soft(4.);
            s.dot((x, cable(x)), 1.45, c[3], 0.98);
        }
    }
    for x in TOWERS {
        for u in [x - 6., x + 6.] {
            s.line((u, 9.), (u, 156.), 6., c[6], 1.);
            s.line((u - 3., 9.), (u - 3., 145.), 1.45, c[4], 0.88);
            s.dot((u, 6.), 1.8, c[4], 1.);
        }
        for y in [15., 36., 93., 134.] {
            s.line((x - 6., y), (x + 6., y), 5., c[6], 1.);
        }
        s.line((x - 11., 155.), (x + 11., 155.), 9., c[6], 1.);
    }
    s.line((0., 67.), (1600., 67.), 8., c[6], 1.);
    for i in 0..235 {
        let x = hash(i, 2) * 1600.;
        let y = if i % 2 == 0 { 61. } else { 63. };
        s.line((x, y), (x + 3., y), 1.6, if i % 2 == 0 { c[4] } else { c[7] }, 0.92);
    }
    // A tug slips out of the shore lights. Its wake trails back to the bank.
    let p = |u: f32, v: f32| (366. + u, 335. + v);
    for i in 0..170 {
        let t = hash(i, 87);
        let u = -410. * t;
        let v = 6. + t * (76. + 47. * hash(i, 23));
        s.line(p(u, v), p(u + 32. * hash(i, 60), v), 1.6, c[7], 0.26 * (1. - t)).soft(1.);
    }
    s.polygon(&[p(-64., -15.), p(59., -19.), p(47., 3.), p(-54., 3.)], c[6], 1.);
    s.line(p(-60., -11.), p(54., -14.), 1.6, c[4], 0.94);
    s.line(p(-29., -16.), p(-30., -37.), 9., c[6], 1.);
    s.line(p(9., -30.), p(9., -64.), 1.7, c[6], 1.);
    s.dot(p(9., -64.), 1.9, c[4], 1.);
    s.polygon(&[p(-13., -39.), p(30., -39.), p(26., -16.), p(-8., -16.)], c[5], 1.);
    for i in 0..5 {
        let u = -8. + 7. * i as f32;
        s.line(p(u, -34.), p(u, -28.), 4.7, c[3], 1.);
    }
    s.dot(p(9., -31.), 33., c[3], 0.19).soft(22.);
    s.line(p(-14., -40.), p(31., -40.), 2.4, c[4], 0.82);
    for i in 0..48 {
        let t = hash(i, 63);
        let u = (hash(i, 51) - 0.5) * (26. + t * 80.);
        s.line(p(u, 11. + 118. * t), p(u + 6. + 16. * hash(i, 58), 11. + 118. * t), 2., c[3], 0.52 * (1. - t)).soft(1.2);
    }
    s
}

pub fn at(s: &Scene, c: &[Lab], x: f32, y: f32, e: f32) -> Lab {
    let mut sky = mix(c[0], c[1], smooth(-48., 108., y));
    let haze = glow(x, y, 1128., 130., 412.) + 0.94 * glow(x, y * 0.65, 286., 88., 343.);
    sky = mix(sky, c[2], haze * smooth(-45., 100., y));
    sky = mix(sky, c[7], 0.19 * glow(x, y, MOON, 14., 79.));
    let moon = ((x - MOON).powi(2) + (y - 14.).powi(2)).sqrt();
    sky = mix(sky, c[7], 0.85 * smooth(10.5 + e, 10.5 - e, moon));
    let river = y - 150.;
    if river > 0. {
        let ripple = wash(x * 0.026, y * 0.35);
        let glint = wash(x * 0.009, y * 0.11);
        let lights = wash((x + 39. * ripple) * 0.014, 4.) * (ripple + glint);
        // Gold only under the moon.
        let warm = mix(c[2], c[3], smooth(1., 1.8, lights) * glow(x, 0., MOON, 0., 210.));
        sky = mix(c[0], c[1], 0.34 * glint * (-river / 714.).exp());
        let shore = glow(x, y * 0.28, 149., 32., 180.) + glow(x, y * 0.36, 1245., 100., 325.);
        sky = mix(sky, warm, 0.49 * lights * (haze + 0.52 * shore) * (-river / 470.).exp());
        let path = (x - MOON + 64. * (ripple - 0.5)) / (19. + 0.12 * river);
        sky = mix(sky, c[3], 0.77 * (-path * path - river / 446.).exp() * glint * ripple);
        for u in TOWERS {
            let width = 17. + 0.11 * river;
            sky = mix(sky, c[6], smooth(width, 0., (x - u + 50. * (ripple - 0.5)).abs()) * (-river / 211.).exp());
        }
    }
    grain(s.over(sky, x, y, e), x, y, 0.009)
}
