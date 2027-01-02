//! Finds the outlines of the ink.

use crate::brush::{Grid, BOTTOM, LEFT, PIXEL};
use crate::letters::Point;

/// How much the letters lean.
pub const SLANT: f32 = 0.27;

pub type Outline = Vec<Vec<(i16, i16)>>;

/// The outlines, in font units, with ink to their right. All points are control points of
/// quadratic curves, which makes a smooth line of them.
pub fn trace(ink: &Grid) -> Outline {
    let (width, cells) = (ink.width, &ink.cells);
    // Marching squares. An outline goes from one side of a square to another. Sides are numbered by
    // the cell they begin at, twice, plus 1 for those that go up.
    const NONE: usize = usize::MAX;
    let mut next = vec![NONE; cells.len() * 2];
    for y in 0..ink.height - 1 {
        for x in 0..width - 1 {
            let c = y * width + x;
            let corners = [c, c + 1, c + 1 + width, c + width].map(|c| cells[c] > 0.);
            let sides = [2 * c, 2 * (c + 1) + 1, 2 * (c + width), 2 * c + 1];
            for start in 0..4 {
                // From where the ink begins, counterclockwise, to where it stops.
                if !corners[start] && corners[(start + 1) % 4] {
                    let mut end = (start + 1) % 4;
                    while corners[(end + 1) % 4] {
                        end = (end + 1) % 4;
                    }
                    next[sides[start]] = sides[end];
                }
            }
        }
    }
    let point = |side: usize| -> Point {
        let (c, up) = (side / 2, side % 2 == 1);
        let (a, b) = (cells[c], cells[if up { c + width } else { c + 1 }]);
        let part = a / (a - b);
        let (x, y) = ((c % width) as f32, (c / width) as f32);
        if up { (x, y + part) } else { (x + part, y) }
    };
    let mut outline = Vec::new();
    for first in 0..next.len() {
        let mut line = Vec::new();
        let mut side = first;
        while next[side] != NONE {
            line.push(point(side));
            side = std::mem::replace(&mut next[side], NONE);
        }
        if line.len() < 4 {
            continue;
        }
        let mut points: Vec<(i16, i16)> = simplify(&line)
            .into_iter()
            .map(|(x, y)| {
                let (x, y) = (x * PIXEL + LEFT, y * PIXEL + BOTTOM);
                ((x + y * SLANT).round() as i16, y.round() as i16)
            })
            .collect();
        points.dedup();
        if points.len() >= 4 {
            outline.push(points);
        }
    }
    outline
}

/// Leaves out points of a closed line that hardly matter (Douglas-Peucker).
fn simplify(line: &[Point]) -> Vec<Point> {
    let far = (0..line.len())
        .max_by(|&a, &b| {
            let d = |i: usize| (line[i].0 - line[0].0).hypot(line[i].1 - line[0].1);
            d(a).total_cmp(&d(b))
        })
        .unwrap();
    let mut closed = line.to_vec();
    closed.push(line[0]);
    let mut keep = vec![false; closed.len()];
    keep[0] = true;
    keep[far] = true;
    let mut parts = vec![(0, far), (far, line.len())];
    while let Some((a, b)) = parts.pop() {
        let (p, q) = (closed[a], closed[b]);
        let (dx, dy) = (q.0 - p.0, q.1 - p.1);
        let length = dx.hypot(dy).max(1e-9);
        let mut worst = (0.42, 0);
        for i in a + 1..b {
            let d = ((closed[i].0 - p.0) * dy - (closed[i].1 - p.1) * dx).abs() / length;
            if d > worst.0 {
                worst = (d, i);
            }
        }
        if worst.1 > 0 {
            keep[worst.1] = true;
            parts.extend([(a, worst.1), (worst.1, b)]);
        }
    }
    line.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}
