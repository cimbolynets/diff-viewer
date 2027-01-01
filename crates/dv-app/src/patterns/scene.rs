//! Small marks in drawing order, indexed by location so a pixel need only visit its
//! neighbours. One drawing unit is a thousandth of the window picture's height.

use super::{Lab, mix, smooth};

pub type Point = (f32, f32);

/// Marks in layers, for what lies between them to be drawn by other means.
#[derive(Default)]
pub struct Scene {
    layers: Vec<Layer>,
}

#[derive(Default)]
struct Layer {
    ink: Vec<Mark>,
    cells: Vec<Vec<u32>>,
}

enum Shape {
    Oval { cos: f32, sin: f32, length: f32, width: f32, pointed: bool },
    /// From its base, widest near the tip, which is cut by a notch.
    Petal { cos: f32, sin: f32, length: f32, width: f32, notch: f32 },
    Polygon(Vec<Point>),
    /// As thick as `r` at its start and as `end` at its end.
    Stroke { dx: f32, dy: f32, inv: f32, r: f32, end: f32 },
}

pub struct Mark {
    center: Point,
    size: Point,
    shape: Shape,
    color: Lab,
    opacity: f32,
    /// The colour and opacity it goes over to, and how far it has by the position.
    to: (Lab, f32),
    along: [f32; 3],
    soft: f32,
}

impl Mark {
    /// From its own colour at `a` to another at `b`.
    pub fn toward(&mut self, a: Point, b: Point, color: Lab) -> &mut Mark {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let inv = 1. / (dx * dx + dy * dy).max(1e-6);
        self.along = [dx * inv, dy * inv, -(a.0 * dx + a.1 * dy) * inv];
        self.to = (color, self.opacity);
        self
    }

    /// Gone by `b`.
    pub fn fading(&mut self, a: Point, b: Point) -> &mut Mark {
        self.toward(a, b, self.color);
        self.to.1 = 0.;
        self
    }

    /// Out of focus: its edge goes over this far on each side.
    pub fn soft(&mut self, by: f32) -> &mut Mark {
        self.soft = by;
        self
    }

    /// How far outside its size there may be some of it. An oval's edge is as soft as that
    /// across, and softer along, by as much as it is longer.
    fn reach(&self, pixel: f32) -> f32 {
        let longer = match self.shape {
            Shape::Oval { length, width, .. } => (length / width).max(1.),
            _ => 1.,
        };
        pixel.max(self.soft) * longer
    }
}

const COLS: usize = 100;
const ROWS: usize = 63;

impl Scene {
    /// What is drawn from here on is in a layer of its own.
    pub fn layer(&mut self) {
        self.layers.push(Layer::default());
    }

    /// Finds which marks are where, once all are drawn.
    pub fn index(&mut self) {
        for layer in &mut self.layers {
            layer.cells.resize_with(COLS * ROWS, Vec::new);
            for (id, m) in layer.ink.iter().enumerate() {
                let (x, y) = m.center;
                // Include the feather of the coarsest (96 wide) render.
                let more = m.reach(0.) + 10.;
                let (w, h) = (m.size.0 + more, m.size.1 + more);
                if x + w < 0. || y + h < 0. {
                    continue;
                }
                for j in ((y - h) / 16.) as usize..=(((y + h) / 16.) as usize).min(ROWS - 1) {
                    for i in ((x - w) / 16.) as usize..=(((x + w) / 16.) as usize).min(COLS - 1) {
                        layer.cells[j * COLS + i].push(id as u32);
                    }
                }
            }
        }
    }

    fn push(&mut self, center: Point, size: Point, shape: Shape, color: Lab, opacity: f32) -> &mut Mark {
        if self.layers.is_empty() {
            self.layer();
        }
        let ink = &mut self.layers.last_mut().expect("added above").ink;
        ink.push(Mark { center, size, shape, color, opacity, to: (color, opacity), along: [0.; 3], soft: 0. });
        ink.last_mut().expect("pushed above")
    }

    pub fn polygon(&mut self, points: &[Point], color: Lab, opacity: f32) -> &mut Mark {
        let bounds = |v: fn(&Point) -> f32| {
            let lo = points.iter().map(v).fold(f32::INFINITY, f32::min);
            let hi = points.iter().map(v).fold(f32::NEG_INFINITY, f32::max);
            ((hi + lo) * 0.5, (hi - lo) * 0.5)
        };
        let (x, w) = bounds(|p| p.0);
        let (y, h) = bounds(|p| p.1);
        self.push((x, y), (w, h), Shape::Polygon(points.to_vec()), color, opacity)
    }

    pub fn line(&mut self, a: Point, b: Point, width: f32, color: Lab, opacity: f32) -> &mut Mark {
        self.taper(a, b, width, width, color, opacity)
    }

    /// A line of one width at its start and another at its end.
    pub fn taper(&mut self, a: Point, b: Point, from: f32, to: f32, color: Lab, opacity: f32) -> &mut Mark {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let r = from.max(to) * 0.5;
        let center = ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);
        let size = (dx.abs() * 0.5 + r, dy.abs() * 0.5 + r);
        let shape = Shape::Stroke { dx, dy, inv: 1. / (dx * dx + dy * dy).max(1e-8), r: from * 0.5, end: to * 0.5 };
        self.push(center, size, shape, color, opacity)
    }

    /// Radii along and across the axis. Pointed ovals have two parabolic edges.
    pub fn oval(&mut self, center: Point, radii: Point, angle: f32, pointed: bool, color: Lab, opacity: f32) -> &mut Mark {
        let (sin, cos) = angle.sin_cos();
        let (length, width) = radii;
        let size = (cos.abs() * length + sin.abs() * width, sin.abs() * length + cos.abs() * width);
        self.push(center, size, Shape::Oval { cos, sin, length, width, pointed }, color, opacity)
    }

    pub fn dot(&mut self, center: Point, r: f32, color: Lab, opacity: f32) -> &mut Mark {
        self.oval(center, (r, r), 0., false, color, opacity)
    }

    /// From its base to its tip, `width` to each side. `notch` is how deep the tip is cut, as
    /// a share of the length.
    pub fn petal(&mut self, base: Point, tip: Point, width: f32, notch: f32, color: Lab, opacity: f32) -> &mut Mark {
        let (dx, dy) = (tip.0 - base.0, tip.1 - base.1);
        let length = (dx * dx + dy * dy).sqrt().max(1e-3);
        let (cos, sin) = (dx / length, dy / length);
        let center = ((base.0 + tip.0) * 0.5, (base.1 + tip.1) * 0.5);
        let size = (dx.abs() * 0.5 + sin.abs() * width, dy.abs() * 0.5 + cos.abs() * width);
        self.push(center, size, Shape::Petal { cos, sin, length, width, notch }, color, opacity)
    }

    /// All of it over `base`.
    pub fn over(&self, base: Lab, x: f32, y: f32, e: f32) -> Lab {
        (0..self.layers.len()).fold(base, |base, k| self.paint(k, base, x, y, e))
    }

    /// One of its layers over `base`.
    pub fn paint(&self, layer: usize, mut base: Lab, x: f32, y: f32, e: f32) -> Lab {
        let Some(layer) = self.layers.get(layer) else { return base };
        let i = (x.max(0.) / 16.) as usize + COLS * (y.max(0.) / 16.) as usize;
        let Some(cell) = layer.cells.get(i) else { return base };
        for &id in cell {
            let m = &layer.ink[id as usize];
            let pixel = e * 0.6;
            let aa = pixel.max(m.soft);
            let (u, v) = (x - m.center.0, y - m.center.1);
            let more = m.reach(pixel);
            if u.abs() > m.size.0 + more || v.abs() > m.size.1 + more {
                continue;
            }
            let (d, radius) = match m.shape {
                Shape::Polygon(ref path) => {
                    let mut a = path[path.len() - 1];
                    let mut inside = false;
                    let mut d = aa;
                    for &b in path {
                        if (a.1 > y) != (b.1 > y) && x < a.0 + (y - a.1) * (b.0 - a.0) / (b.1 - a.1) {
                            inside = !inside;
                        }
                        if a.0.min(b.0) < x + aa && a.0.max(b.0) > x - aa && a.1.min(b.1) < y + aa && a.1.max(b.1) > y - aa {
                            d = d.min(super::segment(x, y, a, b).0);
                        }
                        a = b;
                    }
                    (if inside { -d } else { d }, aa)
                }
                Shape::Stroke { dx, dy, inv, r, end } => {
                    let t = ((u * dx + v * dy) * inv).clamp(-0.5, 0.5);
                    let r = r + (end - r) * (t + 0.5);
                    (((u - t * dx).powi(2) + (v - t * dy).powi(2)).sqrt() - r, r)
                }
                Shape::Oval { cos, sin, length, width, pointed } => {
                    let a = (u * cos + v * sin) / length;
                    let b = (v * cos - u * sin) / width;
                    let d = if pointed { a * a + b.abs() } else { (a * a + b * b).sqrt() };
                    ((d - 1.) * width, width)
                }
                Shape::Petal { cos, sin, length, width, notch } => {
                    let along = (u * cos + v * sin) / length + 0.5;
                    let t = along.clamp(0., 1.);
                    let across = (v * cos - u * sin).abs();
                    let round = (t * (1. - t)).sqrt();
                    let half = width * (round + 1.3 * t * (1. - t).sqrt());
                    let tip = 1. - notch * (1. - across / (0.34 * width)).max(0.);
                    ((across - half).max((along - tip) * length).max(-along * length), width)
                }
            };
            let t = (m.along[0] * x + m.along[1] * y + m.along[2]).clamp(0., 1.);
            let opacity = m.opacity + (m.to.1 - m.opacity) * t;
            let cover = opacity * smooth(aa, -aa, d) * (radius / pixel).min(1.);
            base = mix(base, if t > 0. { mix(m.color, m.to.0, t) } else { m.color }, cover);
        }
        base
    }
}

/// A closed line through all of the points, without corners.
pub fn rounded(points: &[Point]) -> Vec<Point> {
    let n = points.len();
    (0..n * 6).map(|i| {
        let (k, t) = (i / 6, (i % 6) as f32 / 6.);
        let [a, b, c, d] = [n - 1, 0, 1, 2].map(|o| points[(k + o) % n]);
        let at = |v: fn(&Point) -> f32| {
            let (a, b, c, d) = (v(&a), v(&b), v(&c), v(&d));
            b + 0.5 * t * (c - a + t * (2. * a - 5. * b + 4. * c - d + t * (3. * (b - c) + d - a)))
        };
        (at(|p| p.0), at(|p| p.1))
    }).collect()
}
