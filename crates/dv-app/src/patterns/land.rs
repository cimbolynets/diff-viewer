//! Ground, in units of a thousandth of the picture's height: firs, rock and water.

use super::{fbm, hash, noise, smooth, wash};

/// Firs of about `size` standing on `foot`: how much of one there is at a point, and how light
/// it is there, from 0 in the folds of its branches to 1 at the tips that face left.
pub fn firs(x: f32, y: f32, e: f32, size: f32, seed: i32, foot: impl Fn(f32) -> f32) -> (f32, f32) {
    let apart = size * 0.36;
    let middle = (x / apart).floor() as i32;
    let (mut cover, mut light) = (0., 0.);
    for i in middle - 2..=middle + 2 {
        let id = i * 7_919 + seed * 104_729;
        let at = (i as f32 + 0.15 + 0.7 * hash(id, 1)) * apart;
        let tall = size * (0.55 + 0.75 * hash(id, 2).powf(1.4));
        let dx = x - at;
        let out = dx.abs() / tall;
        if out > 0.32 {
            continue;
        }
        let down = (y - foot(at) + tall) / tall;
        if !(-0.02..1.15).contains(&down) {
            continue;
        }
        // Each row of branches hangs: its tips are lower than where it leaves the trunk.
        let side = if dx < 0. { 0. } else { 0.37 };
        let rows = 8. + 5. * hash(id, 3);
        let row = (down - 0.55 * out) * rows + hash(id, 4) + side;
        let in_row = row.rem_euclid(1.);
        let reach = 0.75 + 0.5 * hash(id + row.floor() as i32, 5 + (dx < 0.) as i32);
        let wide = 0.008 + 0.235 * down.max(0.).powf(0.86) * (0.34 + 0.66 * in_row.sqrt()) * reach;
        let needles = 0.022 * (wash(x * 90. / tall.max(20.), y * 130. / tall.max(20.)) - 0.5);
        let edge = (wide + needles - out).min(down) * tall;
        let here = smooth(-e, e, edge);
        if here > cover {
            cover = here;
            light = smooth(0.15, 0.95, in_row) * smooth(0.3, 1., out / wide.max(0.001)) * if dx < 0. { 1. } else { 0.35 };
        }
    }
    (cover.max(smooth(-e, e, y - foot(x) + 0.05 * size)), light)
}

/// Of `n` things one behind the other, the farthest first, where to start drawing: what covers
/// a point whole hides all that is behind it.
pub fn first_seen(n: usize, covers: impl Fn(usize) -> bool) -> usize {
    (0..n).rev().find(|&i| covers(i)).unwrap_or(0)
}

/// A mountain by its summit and how steep its sides are.
pub struct Peak {
    pub at: (f32, f32),
    pub left: f32,
    pub right: f32,
}

impl Peak {
    /// How high it stands at `x`: steeper near the summit, with shoulders and crags.
    pub fn outline(&self, x: f32, seed: f32) -> f32 {
        let d = x - self.at.0;
        let down = if d < 0. { -d * self.left } else { d * self.right };
        let crags = 78. * (fbm(x * 0.0085 + seed, seed) - 0.5) + 20. * (fbm(x * 0.045, seed + 4.) - 0.5) + 4. * (wash(x * 0.3, seed) - 0.5);
        self.at.1 + down * (1. - 0.22 * smooth(0., 300., down)) - 8. * (-down / 14.).exp() + crags * smooth(0., 90., d.abs() + 8.)
    }

    /// How far below its outline a point is; above it, less than 0.
    pub fn below(&self, x: f32, y: f32, seed: f32) -> f32 {
        let d = x - self.at.0;
        let down = if d < 0. { -d * self.left } else { d * self.right };
        // Crags lift it by no more than this.
        if y < self.at.1 + 0.78 * down - 60. { f32::MIN } else { y - self.outline(x, seed) }
    }
}

/// How much light a face of a mountain gets, from 0 to 1, with the light from the left: a crest
/// that winds down from the summit, and ribs that leave it on both sides.
pub fn face(p: &Peak, x: f32, y: f32, seed: f32) -> f32 {
    let down = (y - p.at.1).max(0.);
    let crest = p.at.0 + 0.36 * down * (noise(down * 0.014, seed) - 0.5) + 0.12 * down * (p.left - p.right) + 24. * (fbm(down * 0.03, seed + 9.) - 0.5);
    let off = x - crest;
    let lean = if off < 0. { 0.8 } else { -0.8 };
    let rib = |f: f32, k: f32| {
        let t = (x + lean * down + 20. * noise(x * 0.02, y * 0.02 + k)) * f + k;
        1. - 2. * (t - t.round()).abs()
    };
    let ribs = 0.5 * rib(0.017, seed) + 0.32 * rib(0.041, seed + 0.3) + 0.3 * fbm(x * 0.055, y * 0.05 + seed);
    let side = smooth(10., -10., off + 26. * (ribs - 0.5));
    (0.15 + 0.62 * side + 0.92 * (ribs - 0.5)).clamp(0., 1.)
}

/// How a level surface of water moves what it mirrors to the side, `down` below its far edge.
pub fn ripple(x: f32, y: f32, down: f32) -> f32 {
    let near = 1. + down * 0.02;
    (wash(x * 0.02 / near, y * 0.55 / near) - 0.5) * 7. * near + (wash(x * 0.06 / near, y * 1.1 / near + 9.) - 0.5) * 3. * near
}
