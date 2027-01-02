//! Paints strokes on a grid, as a fast and dry brush does: tails that split into spikes, and streaks.

use crate::letters::{Kind, Point};

/// Font units per pixel.
pub const PIXEL: f32 = 2.5;
/// Where the grid begins, in font units.
pub const LEFT: f32 = -170.;
pub const BOTTOM: f32 = -330.;
/// Half the width of the brush.
pub const BRUSH: f32 = 68.;

/// Random numbers that are the same each time (SplitMix64).
pub struct Random(pub u64);

impl Random {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.next()
    }

    fn normal(&mut self) -> f32 {
        (-2. * (1. - self.next()).ln()).sqrt() * (std::f32::consts::TAU * self.next()).cos()
    }
}

#[derive(Clone)]
pub struct Grid {
    pub width: usize,
    pub height: usize,
    pub cells: Vec<f32>,
}

impl Grid {
    pub fn new(width: usize, height: usize, value: f32) -> Grid {
        Grid { width, height, cells: vec![value; width * height] }
    }

    /// Smooth noise around 0, with a standard deviation of 1.
    fn noise(random: &mut Random, width: usize, height: usize, blur: (f32, f32)) -> Grid {
        let mut grid = Grid::new(width, height, 0.);
        grid.cells.iter_mut().for_each(|c| *c = random.normal());
        grid.blur(blur);
        let count = grid.cells.len() as f32;
        let mean = grid.cells.iter().sum::<f32>() / count;
        let deviation = (grid.cells.iter().map(|c| (c - mean).powi(2)).sum::<f32>() / count).sqrt();
        grid.cells.iter_mut().for_each(|c| *c /= deviation + 1e-9);
        grid
    }

    /// Blurs by so much across and up. The edges meet.
    pub fn blur(&mut self, (across, up): (f32, f32)) {
        let (width, height) = (self.width, self.height);
        for (sigma, count, length, step, line) in
            [(across, height, width, 1, width), (up, width, height, width, 1)]
        {
            if sigma <= 0. {
                continue;
            }
            let reach = (4. * sigma).ceil() as usize;
            let mut kernel: Vec<f32> =
                (0..=2 * reach).map(|i| (-(i as f32 - reach as f32).powi(2) / (2. * sigma * sigma)).exp()).collect();
            let sum: f32 = kernel.iter().sum();
            kernel.iter_mut().for_each(|k| *k /= sum);
            let mut wrapped = vec![0.; length + 2 * reach];
            for l in 0..count {
                for (i, w) in wrapped.iter_mut().enumerate() {
                    *w = self.cells[l * line + (i + length * reach - reach) % length * step];
                }
                for i in 0..length {
                    self.cells[l * line + i * step] = kernel.iter().zip(&wrapped[i..]).map(|(k, w)| k * w).sum();
                }
            }
        }
    }

    /// The value between cells.
    fn at(&self, x: f32, y: f32) -> f32 {
        let (x, y) = (x.clamp(0., self.width as f32 - 1.001), y.clamp(0., self.height as f32 - 1.001));
        let (i, j) = (x as usize, y as usize);
        let (u, v) = (x - i as f32, y - j as f32);
        let c = |i: usize, j: usize| self.cells[j * self.width + i];
        (c(i, j) * (1. - u) + c(i + 1, j) * u) * (1. - v) + (c(i, j + 1) * (1. - u) + c(i + 1, j + 1) * u) * v
    }
}

/// A stroke that is ready to paint, in font units.
#[derive(Clone)]
struct Path {
    points: Vec<Point>,
    half: f32,
    /// How far the start reaches before the first point.
    start: f32,
    /// How far the longest spike reaches past the last point.
    tail: f32,
    /// How much of the width is gone at the end.
    taper: f32,
    /// Whether the end is as blunt as the start.
    blunt: bool,
    closed: bool,
}

impl Path {
    fn size(&self) -> f32 {
        let range = |f: fn(&Point) -> f32| {
            let (low, high) = self.points.iter().map(f).fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v), h.max(v)));
            high - low
        };
        range(|p| p.0).max(range(|p| p.1))
    }

    fn paint(&self, ink: &mut Grid, warp: &[Point], random: &mut Random) {
        // Each segment: start, direction, length, and the length before it.
        let mut segments = Vec::new();
        let mut total = 0.;
        for pair in self.points.windows(2) {
            let (dx, dy) = (pair[1].0 - pair[0].0, pair[1].1 - pair[0].1);
            let length = dx.hypot(dy);
            if length > 1e-6 {
                segments.push((pair[0], (dx / length, dy / length), length, total));
                total += length;
            }
        }
        let last = segments.len() - 1;
        let phase = random.between(0., 6.);
        let tilt = random.between(-0.3, 0.3);
        let dry = random.between(0.8, 1.2) * 1.9;
        // Where across the stroke the longest spike is.
        let tip = random.between(-0.75, 0.75) * self.half;
        // Every bristle lifts off at a place of its own.
        let bristles = Grid::noise(random, 400, 1, (3., 0.));
        // Streaks are long along the stroke and thin across it.
        let streaks = Grid::noise(random, 300, 400, (9., 2.4));

        // Only the part of the grid that the stroke can reach.
        let margin = self.half * 1.2 + self.start.max(self.tail) + 60.;
        let bounds = |f: fn(&Point) -> f32, start: f32, size: usize| {
            let (low, high) = self.points.iter().map(f).fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v), h.max(v)));
            let cell = |v: f32| (((v - start) / PIXEL).max(0.) as usize).min(size);
            cell(low - margin)..cell(high + margin)
        };
        for j in bounds(|p| p.1, BOTTOM, ink.height) {
            for i in bounds(|p| p.0, LEFT, ink.width) {
                let (x, y) = warp[j * ink.width + i];
                let (mut best, mut along, mut side) = (f32::MAX, 0., 0.);
                for (n, &((px, py), (dx, dy), length, before)) in segments.iter().enumerate() {
                    let (rx, ry) = (x - px, y - py);
                    let (u, v) = (rx * dx + ry * dy, ry * dx - rx * dy);
                    let low = if n == 0 && !self.closed { -2. * self.half } else { 0. };
                    let high = if n == last && !self.closed { length + self.tail + self.half } else { length };
                    let on = u.clamp(low, high);
                    let square = (u - on) * (u - on) + v * v;
                    if square < best {
                        (best, along, side) = (square, before + on, v);
                    }
                }
                let distance = best.sqrt();
                let across = distance.copysign(side);
                let part = (along / total.max(1.)).clamp(0., 1.);
                let wave = if self.closed {
                    1. + 0.05 * (part * std::f32::consts::TAU + phase).sin()
                } else {
                    (1.05 - 0.1 * part + 0.05 * (part * 5. + phase).sin()) * (1. - self.taper * part * part)
                };
                let mut outside = distance - self.half * wave;
                if !self.closed {
                    let b = (across + 200.).clamp(0., 399.) as usize;
                    let start = -self.start + bristles.cells[b] * 5. + tilt * across - along;
                    // Away from the longest spike, the bristles lift off sooner.
                    let off = (across - tip).abs() / self.half;
                    let spike = self.tail * (1. - 1.25 * off) + bristles.cells[399 - b] * self.tail * 0.3;
                    let spike = if self.blunt { self.tail + bristles.cells[399 - b] * 5. } else { spike };
                    let end = (along - total - spike) * 0.6;
                    outside = outside.max(start).max(end);
                }
                if total > 90. {
                    // The brush runs dry towards the end.
                    let late = ((part - 0.5) * 2.).max(0.).powf(1.3);
                    let gate = 3.1 - dry * late - 0.4 * distance / self.half;
                    outside = outside.max((streaks.at((along + 150.) / 5., across + 200.) - gate) * 7.);
                }
                let cell = &mut ink.cells[j * ink.width + i];
                *cell = cell.max(-outside);
            }
        }
    }
}

/// A smooth line through the points (Catmull-Rom).
fn smooth(points: &[Point], closed: bool) -> Vec<Point> {
    let mut all = points.to_vec();
    let mirror = |a: Point, b: Point| (2. * a.0 - b.0, 2. * a.1 - b.1);
    if closed {
        all.push(points[0]);
        all.insert(0, points[points.len() - 1]);
        all.push(points[1]);
    } else {
        all.insert(0, mirror(points[0], points[1]));
        all.push(mirror(points[points.len() - 1], points[points.len() - 2]));
    }
    let mut line = Vec::new();
    for q in all.windows(4) {
        for step in 0..10 {
            let t = step as f32 / 10.;
            let f = |a: f32, b: f32, c: f32, d: f32| {
                0.5 * (2. * b
                    + (c - a) * t
                    + (2. * a - 5. * b + 4. * c - d) * t * t
                    + (3. * b - a - 3. * c + d) * t * t * t)
            };
            line.push((f(q[0].0, q[1].0, q[2].0, q[3].0), f(q[0].1, q[1].1, q[2].1, q[3].1)));
        }
    }
    line.push(all[all.len() - 2]);
    line
}

pub struct Drawing<'a> {
    pub strokes: &'a [(Kind, &'static [Point])],
    /// Lines of an accent, in font units.
    pub accent: Vec<[Point; 2]>,
    pub width: f32,
    pub height: f32,
    /// Whether to get it wrong, as image models do.
    pub wrong: bool,
}

impl Drawing<'_> {
    /// The grid, with ink where it is above 0.
    pub fn paint(&self, seed: u64) -> Grid {
        let mut random = Random(seed);
        let wrong = self.wrong as u8 as f32;
        let (across, up) = (self.width - 2. * BRUSH, self.height - 2. * BRUSH);
        let mut paths = Vec::new();
        for &(kind, points) in self.strokes {
            let shake = 0.022 * (1. + wrong);
            let points: Vec<Point> = points
                .iter()
                .map(|&(x, y)| {
                    let (sx, sy) = (random.between(-shake, shake), random.between(-shake, shake));
                    // Narrow characters, such as the full stop, have no room to scale to.
                    let x = if across > 2. { (x + sx) * across + BRUSH } else { self.width / 2. + (x - 0.5) * 60. };
                    (x, (y + sy) * up + BRUSH)
                })
                .collect();
            let closed = matches!(kind, Kind::Loop | Kind::Ring);
            let curved = closed || kind == Kind::Curve;
            let curved = curved || kind == Kind::Flick;
            let size = if matches!(kind, Kind::Thin | Kind::Ring) { 0.66 } else { 1. };
            let (start, tail) = match kind {
                Kind::Line => (0.6, 2.4),
                Kind::Short => (0.5, 1.3),
                Kind::Dot => (0.8, 0.8),
                Kind::Thin => (0.5, 0.9),
                Kind::Curve => (0.5, 1.7),
                Kind::Flick => (0.5, 0.3),
                Kind::Loop | Kind::Ring => (0., 0.),
            };
            paths.push(Path {
                points: if curved { smooth(&points, closed) } else { points },
                half: BRUSH * size * random.between(0.94, 1.06),
                start: BRUSH * start,
                tail: BRUSH * tail * random.between(0.75, 1.25),
                taper: if kind == Kind::Flick { 0.75 } else { 0. },
                blunt: kind == Kind::Dot,
                closed,
            });
        }
        for line in &self.accent {
            paths.push(Path {
                points: line.to_vec(),
                half: BRUSH * 0.85,
                start: BRUSH * 0.5,
                tail: BRUSH * 0.6,
                taper: 0.,
                blunt: (line[0].1 - line[1].1).abs() < 30.,
                closed: false,
            });
        }
        if self.wrong {
            // One stroke too many.
            let large: Vec<&Path> = paths.iter().filter(|p| p.size() > 120.).collect();
            let from = if large.is_empty() { paths.iter().collect() } else { large };
            let mut extra = from[random.between(0., from.len() as f32) as usize].clone();
            let (dx, dy) = (random.between(0.1, 0.25) * self.width, random.between(0.12, 0.32) * self.height);
            extra.points.iter_mut().for_each(|p| *p = (p.0 * 0.8 + dx, p.1 * 0.62 + dy));
            extra.half *= 0.6;
            extra.tail *= 0.7;
            paths.iter_mut().for_each(|p| p.half *= 0.8);
            paths.push(extra);
        }

        let width = ((self.width - 2. * LEFT) / PIXEL) as usize;
        let height = ((self.height + 400. - BOTTOM) / PIXEL) as usize;
        // A slow wobble, made on a coarse grid as it is smooth, and a fine one.
        let mut wobble = |amount: f32| {
            let slow = Grid::noise(&mut random, width / 8 + 2, height / 8 + 2, (4.25, 4.25));
            let fine = Grid::noise(&mut random, width, height, (2.2, 2.2));
            move |i: usize, j: usize| slow.at(i as f32 / 8., j as f32 / 8.) * amount + fine.cells[j * width + i] * 1.5
        };
        let (wx, wy) = (wobble(5. + 16. * wrong), wobble(5. + 16. * wrong));
        let warp: Vec<Point> = (0..width * height)
            .map(|c| {
                let (i, j) = (c % width, c / width);
                (i as f32 * PIXEL + LEFT + wx(i, j), j as f32 * PIXEL + BOTTOM + wy(i, j))
            })
            .collect();

        let mut ink = Grid::new(width, height, -12.);
        for path in &paths {
            path.paint(&mut ink, &warp, &mut random);
        }
        ink.cells.iter_mut().for_each(|c| *c = c.clamp(-12., 12.));
        ink.blur((0.75, 0.75));
        ink.tidy();
        ink
    }
}

impl Grid {
    /// Takes away specks of ink and pinholes, and leaves the border empty.
    fn tidy(&mut self) {
        let (width, height) = (self.width, self.height);
        for i in 0..self.cells.len() {
            if i % width == 0 || i % width == width - 1 || i < width || i >= width * (height - 1) {
                self.cells[i] = -12.;
            }
        }
        for (is_ink, least) in [(true, 14), (false, 9)] {
            let mut seen = vec![false; self.cells.len()];
            for first in 0..self.cells.len() {
                if seen[first] || (self.cells[first] > 0.) != is_ink {
                    continue;
                }
                seen[first] = true;
                let mut patch = vec![first];
                let mut next = 0;
                while next < patch.len() {
                    let c = patch[next];
                    next += 1;
                    let (x, y) = (c % width, c / width);
                    let near = [
                        (x > 0).then(|| c - 1),
                        (x + 1 < width).then(|| c + 1),
                        (y > 0).then(|| c - width),
                        (y + 1 < height).then(|| c + width),
                    ];
                    for n in near.into_iter().flatten() {
                        if !seen[n] && (self.cells[n] > 0.) == is_ink {
                            seen[n] = true;
                            patch.push(n);
                        }
                    }
                }
                if patch.len() < least {
                    patch.iter().for_each(|&c| self.cells[c] = if is_ink { -2. } else { 2. });
                }
            }
        }
    }
}
