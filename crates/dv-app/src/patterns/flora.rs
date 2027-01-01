//! What grows: branches, flowers and leaves, as marks of a scene.

use super::{Lab, TAU, hash, lift, mix, scene::{Point, Scene}};

/// A branch as a line of points, and how thick it is at its start and end.
pub struct Twig {
    pub path: Vec<Point>,
    pub from: f32,
    pub to: f32,
    /// How many branches it is away from the first.
    pub order: i32,
}

impl Twig {
    /// The point `t` (0 to 1) of the way along it, and where it heads there.
    pub fn at(&self, t: f32) -> (Point, f32) {
        let f = t.clamp(0., 1.) * (self.path.len() - 1) as f32;
        let i = (f as usize).min(self.path.len() - 2);
        let (a, b, k) = (self.path[i], self.path[i + 1], f - i as f32);
        ((a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k), (b.1 - a.1).atan2(b.0 - a.0))
    }

    pub fn thick(&self, t: f32) -> f32 {
        self.from + (self.to - self.from) * t.powf(0.8)
    }
}

/// How a branch grows.
#[derive(Clone, Copy)]
pub struct Habit {
    /// How crooked it is.
    pub gnarl: f32,
    /// How much it turns towards `aim` in each step.
    pub pull: f32,
    pub aim: f32,
    /// How many branches there are on a length of 100.
    pub dense: f32,
    /// How many orders of branches there are.
    pub orders: i32,
}

/// A branch with all its branches, the thickest first. Drawn from the last to the first, each
/// grows out from behind the one it is on.
pub fn grow(from: Point, angle: f32, length: f32, thick: f32, habit: &Habit, id: i32) -> Vec<Twig> {
    let mut all = Vec::new();
    branch(&mut all, from, angle, length, thick, habit, id, 0);
    all.sort_by_key(|t| t.order);
    all
}

#[allow(clippy::too_many_arguments)]
fn branch(all: &mut Vec<Twig>, from: Point, angle: f32, length: f32, thick: f32, habit: &Habit, id: i32, order: i32) {
    let step = (length / 9.).clamp(7., 26.);
    let n = (length / step).ceil() as i32;
    let (mut at, mut a) = (from, angle);
    let mut path = vec![at];
    for i in 0..n {
        a += habit.gnarl * (hash(id, 31 + i) - 0.5) + habit.pull * (habit.aim - a).sin();
        at = (at.0 + step * a.cos(), at.1 + step * a.sin());
        path.push(at);
    }
    let twig = Twig { path, from: thick, to: (thick * 0.14).max(0.9), order };
    if order + 1 < habit.orders {
        let many = (length * habit.dense / 100.).round() as i32;
        for k in 0..many {
            let t = 0.12 + 0.84 * (k as f32 + 0.8 * hash(id, 61 + k)) / many as f32;
            let (p, along) = twig.at(t);
            let side = if (k + id).rem_euclid(2) == 0 { 1. } else { -1. };
            let out = along + side * (0.45 + 0.6 * hash(id, 91 + k));
            let long = length * (0.24 + 0.34 * hash(id, 121 + k)) * (1.15 - 0.45 * t);
            branch(all, p, out, long, twig.thick(t) * 0.62, habit, id * 31 + k + 7, order + 1);
        }
    }
    all.push(twig);
}

/// The wood of a branch: bark by where it is, with light along its upper side and rings across it.
pub fn wood(s: &mut Scene, twig: &Twig, bark: impl Fn(Point) -> Lab, light: Lab, soft: f32) {
    let n = twig.path.len() - 1;
    for (i, p) in twig.path.windows(2).enumerate() {
        let w = |i: usize| twig.thick(i as f32 / n as f32);
        s.taper(p[0], p[1], w(i), w(i + 1), bark(p[0]), 1.).soft(soft);
    }
    for (i, p) in twig.path.windows(2).enumerate() {
        let w = twig.thick((i as f32 + 0.5) / n as f32);
        if w < 2.4 {
            break;
        }
        let up = |p: Point, k: f32| (p.0 - 0.12 * w * k, p.1 - 0.27 * w * k);
        s.line(up(p[0], 1.), up(p[1], 1.), w * 0.34, light, 0.5).soft(soft.max(w * 0.13));
        for j in 0..2 {
            let t = hash(i as i32 * 7 + j, (w * 97.) as i32);
            let m = (p[0].0 + (p[1].0 - p[0].0) * t, p[0].1 + (p[1].1 - p[0].1) * t);
            let a = (p[1].1 - p[0].1).atan2(p[1].0 - p[0].0) + TAU / 4.;
            let l = w * (0.16 + 0.2 * hash(i as i32, 5 + j));
            s.line((m.0 - l * a.cos(), m.1 - l * a.sin()), (m.0 + l * a.cos(), m.1 + l * a.sin()), 0.8, lift(bark(p[0]), -0.06), 0.6).soft(soft);
        }
    }
}

/// The colours of a flower.
#[derive(Clone, Copy)]
pub struct Bloom {
    /// At the foot of its petals, and at their tips.
    pub deep: Lab,
    pub pale: Lab,
    pub heart: Lab,
    pub pollen: Lab,
    /// Of what it casts on those behind it.
    pub shade: Lab,
}

impl Bloom {
    /// The same, with everything that much nearer to another colour: of what is far or in the
    /// dark.
    pub fn tinted(&self, to: Lab, by: f32) -> Bloom {
        let m = |c| mix(c, to, by);
        Bloom { deep: m(self.deep), pale: m(self.pale), heart: m(self.heart), pollen: m(self.pollen), shade: m(self.shade) }
    }
}

/// A cherry flower. `flat` is 1 seen from above, and less the more it is turned away.
#[allow(clippy::too_many_arguments)]
pub fn cherry(s: &mut Scene, (x, y): Point, r: f32, turn: f32, flat: f32, c: &Bloom, id: i32, soft: f32) {
    let (sin, cos) = turn.sin_cos();
    let at = |a: f32, d: f32| {
        let (u, v) = (d * a.cos(), d * a.sin() * flat);
        (x + u * cos - v * sin, y + u * sin + v * cos)
    };
    if soft == 0. {
        s.oval((x + 0.10 * r, y + 0.22 * r), (r * 0.9, r * 0.9 * flat), turn, false, c.shade, 0.34).soft(r * 0.3);
    }
    // The nearer petals lie over those behind.
    let first = (hash(id, 7) * 5.) as i32;
    for i in (0..5).map(|i| (i + first) % 5) {
        let a = TAU * (i as f32 + 0.16 * (hash(id, 11 + i) - 0.5)) / 5.;
        let wide = r * (0.36 + 0.05 * hash(id, 21 + i)) * (1. - 0.5 * (1. - flat) * a.cos().abs());
        let pale = mix(c.pale, c.deep, 0.26 * hash(id, 31 + i));
        let tip = at(a, r * (0.94 + 0.1 * hash(id, 41 + i)));
        s.petal(at(a, 0.04 * r), tip, wide, 0.13, mix(c.deep, pale, 0.25), 1.).toward(at(a, 0.16 * r), at(a, 0.74 * r), pale).soft(soft);
        if soft == 0. && r > 9. {
            for k in [-0.16, 0., 0.16] {
                s.line(at(a + 0.4 * k, 0.24 * r), at(a + k, 0.78 * r), 0.7, c.deep, 0.34).fading(at(a, 0.24 * r), at(a, 0.8 * r));
            }
            s.line(at(a - 0.52, 0.36 * r), at(a - 0.50, 0.74 * r), 1., c.deep, 0.30).soft(0.8);
        }
    }
    s.dot((x, y), r * 0.17, c.heart, 0.95).soft(soft.max(r * 0.05));
    if soft == 0. && r > 6. {
        let many = if r > 12. { 13 } else { 7 };
        for i in 0..many {
            let a = TAU * (i as f32 + 0.5 * hash(id, 51 + i)) / many as f32;
            let d = r * (0.24 + 0.22 * hash(id, 71 + i));
            s.line(at(a, 0.07 * r), at(a, d), 0.028 * r, mix(c.heart, c.pale, 0.55), 0.9);
            s.dot(at(a, d), 0.045 * r, c.pollen, 1.);
        }
    }
}

/// A bud on its stalk, still closed.
pub fn bud(s: &mut Scene, from: Point, angle: f32, r: f32, c: &Bloom, stalk: Lab, soft: f32) {
    let at = |d: f32, w: f32| (from.0 + d * angle.cos() - w * angle.sin(), from.1 + d * angle.sin() + w * angle.cos());
    s.line(from, at(2.2 * r, 0.), 0.22 * r, stalk, 1.).soft(soft);
    s.oval(at(3. * r, 0.), (1.15 * r, 0.72 * r), angle, false, c.deep, 1.).toward(at(2.2 * r, 0.), at(4. * r, 0.), mix(c.deep, c.pale, 0.55)).soft(soft);
    s.oval(at(3.1 * r, -0.2 * r), (0.85 * r, 0.28 * r), angle + 0.14, true, c.pale, 0.5).soft(soft);
    s.oval(at(2.2 * r, 0.), (0.62 * r, 0.42 * r), angle, false, c.heart, 1.).soft(soft);
}

/// A leaf from where it is on its twig, one side of it in the light, `bend` to the side at its tip.
#[allow(clippy::too_many_arguments)]
pub fn leaf(s: &mut Scene, from: Point, angle: f32, length: f32, width: f32, bend: f32, dark: Lab, light: Lab, vein: Lab, soft: f32) {
    let at = |t: f32, w: f32| {
        let (u, v) = (t * length, w * width + bend * length * t * t);
        (from.0 + u * angle.cos() - v * angle.sin(), from.1 + u * angle.sin() + v * angle.cos())
    };
    // Widest before the middle, with a drawn-out tip.
    let half = |t: f32| 2.1 * t.powf(0.75) * (1. - t).powf(0.95);
    let n = 9;
    let spine: Vec<Point> = (0..=n).rev().map(|i| at(i as f32 / n as f32, 0.)).collect();
    for (side, tone) in [(-1., light), (1., dark)] {
        let mut edge: Vec<Point> = (0..=n).map(|i| i as f32 / n as f32).map(|t| at(t, side * half(t))).collect();
        edge.extend(&spine);
        s.polygon(&edge, tone, 1.).toward(at(0., 0.), at(1., 0.), lift(tone, 0.045)).soft(soft);
    }
    if soft > 0. || length < 15. {
        return;
    }
    for i in 1..6 {
        let t = i as f32 * 0.15;
        for side in [-1., 1.] {
            s.line(at(t, 0.), at(t + 0.13, side * 0.84 * half(t + 0.13)), 0.55, vein, 0.42);
        }
    }
    s.taper(at(0.03, 0.), at(0.5, 0.), 1.3, 0.9, vein, 0.85);
    s.taper(at(0.5, 0.), at(0.94, 0.), 0.9, 0.4, vein, 0.75);
}

/// A petal in the air.
pub fn loose(s: &mut Scene, at: Point, r: f32, c: &Bloom, id: i32, opacity: f32, soft: f32) {
    let a = TAU * hash(id, 3);
    let tip = (at.0 + r * 1.7 * a.cos(), at.1 + r * 1.7 * a.sin());
    let wide = r * (0.35 + 0.4 * hash(id, 4));
    s.petal(at, tip, wide, 0.14, mix(c.deep, c.pale, 0.4), opacity).toward(at, tip, c.pale).soft(soft);
}
