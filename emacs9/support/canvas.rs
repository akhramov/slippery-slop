// Part of emacs9, GNU Emacs for 9front.
// Copyright (C) 2027 Artem Khramov
// SPDX-License-Identifier: GPL-3.0-or-later

//! A picture that is drawn to, with the state of a BView.

use crate::bitmap::{Bitmap, Kind};
use crate::fonts::{characters, Font};
use rio::Rect;

/// What be_apply_affine_transform sets: x and y of the result are each from x, y and 1.
type Matrix = [f64; 6];
const SAME: Matrix = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0];

#[derive(Clone)]
struct State {
    /// They do not overlap.
    clip: Vec<Rect>,
    high: u32,
    low: u32,
    size: i32,
    pen: (i32, i32),
    matrix: Matrix,
}

pub struct Canvas {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u32>,
    /// What was drawn to since this was taken, as one rectangle.
    dirty: Option<Rect>,
    state: State,
    saved: Vec<State>,
}

pub fn around(a: &Rect, b: &Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect::new(x, y, a.right().max(b.right()) - x, a.bottom().max(b.bottom()) - y)
}

/// Lays a colour over another one, by an alpha up to 255.
fn mix(under: u32, over: u32, alpha: u32) -> u32 {
    let channel = |shift: u32| {
        let (u, o) = (under >> shift & 0xFF, over >> shift & 0xFF);
        ((u * (255 - alpha) + o * alpha + 127) / 255) << shift
    };
    0xFF00_0000 | channel(16) | channel(8) | channel(0)
}

/// Between two colours with alpha.
fn between(a: u32, b: u32, part: f64) -> u32 {
    [0, 8, 16, 24].iter().fold(0, |all, shift| {
        let (a, b) = ((a >> shift & 0xFF) as f64, (b >> shift & 0xFF) as f64);
        all | ((a + (b - a) * part).round() as u32) << shift
    })
}

impl Canvas {
    pub fn new(width: i32, height: i32, color: u32) -> Canvas {
        let (width, height) = (width.max(1), height.max(1));
        let all = Rect::new(0, 0, width, height);
        Canvas {
            width,
            height,
            pixels: vec![color | 0xFF00_0000; width as usize * height as usize],
            dirty: Some(all),
            state: State { clip: vec![all], high: 0, low: 0xFFFFFF, size: 1, pen: (0, 0), matrix: SAME },
            saved: Vec::new(),
        }
    }

    pub fn all(&self) -> Rect {
        Rect::new(0, 0, self.width, self.height)
    }

    /// The places of the rows of a part, in the pixels of a picture of this width.
    pub fn row_range(width: i32, part: &Rect) -> impl Iterator<Item = std::ops::Range<usize>> {
        let (x, n) = (part.x as usize, part.width as usize);
        (part.y..part.bottom()).map(move |y| y as usize * width as usize + x).map(move |start| start..start + n)
    }

    pub fn touch(&mut self, r: &Rect) {
        if let Some(r) = r.and(&self.all()) {
            self.dirty = Some(self.dirty.map_or(r, |old| around(&old, &r)));
        }
    }

    pub fn take_dirty(&mut self) -> Option<Rect> {
        self.dirty.take()
    }

    pub fn save(&mut self) {
        self.saved.push(self.state.clone());
    }

    pub fn restore(&mut self) {
        if let Some(state) = self.saved.pop() {
            self.state = state;
        }
    }

    pub fn clip(&mut self, r: &Rect) {
        self.state.clip = self.state.clip.iter().filter_map(|c| c.and(r)).collect();
    }

    /// Nothing is drawn in there any more.
    pub fn clip_out(&mut self, r: &Rect) {
        let mut rest = Vec::new();
        for c in &self.state.clip {
            let Some(hole) = c.and(r) else {
                rest.push(*c);
                continue;
            };
            let parts = [
                Rect::new(c.x, c.y, c.width, hole.y - c.y),
                Rect::new(c.x, hole.bottom(), c.width, c.bottom() - hole.bottom()),
                Rect::new(c.x, hole.y, hole.x - c.x, hole.height),
                Rect::new(hole.right(), hole.y, c.right() - hole.right(), hole.height),
            ];
            rest.extend(parts.into_iter().filter(|part| part.width > 0 && part.height > 0));
        }
        self.state.clip = rest;
    }

    pub fn set_high(&mut self, color: u32) {
        self.state.high = color;
    }

    pub fn set_low(&mut self, color: u32) {
        self.state.low = color;
    }

    pub fn set_pen_size(&mut self, size: i32) {
        self.state.size = size.max(1);
    }

    pub fn move_pen(&mut self, x: i32, y: i32) {
        self.state.pen = (x, y);
    }

    pub fn set_matrix(&mut self, matrix: Matrix) {
        self.state.matrix = matrix;
    }

    /// Calls `f` with each row in the area that may be drawn to: where it begins, and its pixels.
    fn rows(&mut self, area: &Rect, mut f: impl FnMut(i32, i32, &mut [u32])) {
        let clip = std::mem::take(&mut self.state.clip);
        for part in clip.iter().filter_map(|c| c.and(area)) {
            self.touch(&part);
            for y in part.y..part.bottom() {
                let start = y as usize * self.width as usize + part.x as usize;
                f(part.x, y, &mut self.pixels[start..start + part.width as usize]);
            }
        }
        self.state.clip = clip;
    }

    pub fn fill_with(&mut self, r: &Rect, color: u32) {
        self.rows(r, |_, _, row| row.fill(color | 0xFF00_0000));
    }

    pub fn fill(&mut self, r: &Rect) {
        self.fill_with(r, self.state.high);
    }

    pub fn invert(&mut self, r: &Rect) {
        self.rows(r, |_, _, row| row.iter_mut().for_each(|pixel| *pixel ^= 0xFF_FFFF));
    }

    pub fn stroke(&mut self, r: &Rect) {
        let (right, bottom) = (r.right() - 1, r.bottom() - 1);
        for (from, to) in [
            ((r.x, r.y), (right, r.y)),
            ((r.x, bottom), (right, bottom)),
            ((r.x, r.y), (r.x, bottom)),
            ((right, r.y), (right, bottom)),
        ] {
            self.line(from, to);
        }
    }

    pub fn line(&mut self, from: (i32, i32), to: (i32, i32)) {
        let size = self.state.size;
        // The pen's middle goes along the line.
        let pen = |x: i32, y: i32| Rect::new(x - (size - 1) / 2, y - (size - 1) / 2, size, size);
        if from.0 == to.0 || from.1 == to.1 {
            return self.fill(&around(&pen(from.0, from.1), &pen(to.0, to.1)));
        }
        let steps = (to.0 - from.0).abs().max((to.1 - from.1).abs());
        for i in 0..=steps {
            let along = |a: i32, b: i32| a + ((b - a) as f64 * i as f64 / steps as f64).round() as i32;
            self.fill(&pen(along(from.0, to.0), along(from.1, to.1)));
        }
    }

    pub fn triangle(&mut self, corners: [(i32, i32); 3]) {
        let color = self.state.high | 0xFF00_0000;
        let point = |(x, y): (i32, i32)| Rect::new(x, y, 1, 1);
        let area = around(&around(&point(corners[0]), &point(corners[1])), &point(corners[2]));
        let side = |a: (i32, i32), b: (i32, i32), x: i32, y: i32| (b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0);
        let [a, b, c] = corners;
        self.rows(&area, |left, y, row| {
            for (x, pixel) in (left..).zip(row) {
                let sides = [side(a, b, x, y), side(b, c, x, y), side(c, a, x, y)];
                if sides.iter().all(|&s| s >= 0) || sides.iter().all(|&s| s <= 0) {
                    *pixel = color;
                }
            }
        });
    }

    /// Copies a part of the picture to another place in it.
    pub fn copy(&mut self, from: &Rect, x: i32, y: i32) {
        let Some(from) = from.and(&self.all()).map(|r| (r, r.x - from.x, r.y - from.y)) else { return };
        let (from, x, y) = (from.0, x + from.1, y + from.2);
        let width = self.width as usize;
        let mut old = Vec::with_capacity(from.width as usize * from.height as usize);
        for row in from.y..from.bottom() {
            old.extend_from_slice(&self.pixels[row as usize * width + from.x as usize..][..from.width as usize]);
        }
        self.rows(&Rect::new(x, y, from.width, from.height), |left, top, row| {
            let start = (top - y) as usize * from.width as usize + (left - x) as usize;
            row.copy_from_slice(&old[start..start + row.len()]);
        });
    }

    /// Draws from the pen on, and moves it.
    pub fn text(&mut self, font: &mut Font, text: &[u8]) {
        let high = self.state.high;
        for c in characters(text) {
            let (x, y) = self.state.pen;
            let glyph = font.glyph(c);
            let area = Rect::new(x + glyph.left, y + glyph.top, glyph.width, glyph.height);
            self.rows(&area, |left, top, row| {
                let start = (top - area.y) * area.width + (left - area.x);
                for (pixel, &cover) in row.iter_mut().zip(&glyph.cover[start as usize..]) {
                    match cover {
                        0 => {}
                        255 => *pixel = high | 0xFF00_0000,
                        _ => *pixel = mix(*pixel, high, cover as u32),
                    }
                }
            });
            self.state.pen.0 += glyph.advance;
        }
    }

    /// Draws a part of a picture, whose colours with alpha `color` gives, to an area of another size.
    fn sample(&mut self, from: &Rect, to: &Rect, smooth: bool, color: impl Fn(i32, i32) -> u32) {
        if from.width <= 0 || from.height <= 0 || to.width <= 0 || to.height <= 0 {
            return;
        }
        let [a, b, left, c, d, top] = self.state.matrix;
        let size = a * d - b * c;
        if size.abs() < 1e-9 {
            return;
        }
        // What the corners of the area become is around all of it.
        let corners = [(to.x, to.y), (to.right(), to.y), (to.x, to.bottom()), (to.right(), to.bottom())];
        let corners = corners.map(|(x, y)| (x as f64, y as f64));
        let corners = corners.map(|(x, y)| (a * x + b * y + left, c * x + d * y + top));
        let least = |f: fn(&(f64, f64)) -> f64| corners.iter().map(f).fold(f64::MAX, f64::min).floor() as i32;
        let most = |f: fn(&(f64, f64)) -> f64| corners.iter().map(f).fold(f64::MIN, f64::max).ceil() as i32;
        let (x, y) = (least(|p| p.0), least(|p| p.1));
        let area = Rect::new(x, y, most(|p| p.0).saturating_sub(x), most(|p| p.1).saturating_sub(y));
        let scale = (from.width as f64 / to.width as f64, from.height as f64 / to.height as f64);
        let smooth = smooth && (self.state.matrix[..2] != SAME[..2] || self.state.matrix[3..5] != SAME[3..5] || scale != (1.0, 1.0));
        let inside = |x: i32, y: i32| {
            color(x.clamp(from.x, from.right() - 1), y.clamp(from.y, from.bottom() - 1))
        };
        self.rows(&area, |start, y, row| {
            for (x, pixel) in (start..).zip(row) {
                let (x, y) = (x as f64 + 0.5 - left, y as f64 + 0.5 - top);
                let (x, y) = ((d * x - b * y) / size, (a * y - c * x) / size);
                if x < to.x as f64 || y < to.y as f64 || x >= to.right() as f64 || y >= to.bottom() as f64 {
                    continue;
                }
                let x = from.x as f64 + (x - to.x as f64) * scale.0;
                let y = from.y as f64 + (y - to.y as f64) * scale.1;
                let over = if smooth {
                    let (x, y) = (x - 0.5, y - 0.5);
                    let (i, j) = (x.floor(), y.floor());
                    let line = |j: i32| between(inside(i as i32, j), inside(i as i32 + 1, j), x - i);
                    between(line(j as i32), line(j as i32 + 1), y - j)
                } else {
                    inside(x.floor() as i32, y.floor() as i32)
                };
                match over >> 24 {
                    0 => {}
                    255 => *pixel = over,
                    alpha => *pixel = mix(*pixel, over, alpha),
                }
            }
        });
    }

    pub fn bitmap(&mut self, it: &Bitmap, from: &Rect, to: &Rect, smooth: bool) {
        self.sample(from, to, smooth, |x, y| it.pixel(x, y));
    }

    /// Only where the mask is set.
    pub fn bitmap_with_mask(&mut self, it: &Bitmap, mask: &Bitmap, from: &Rect, to: &Rect, smooth: bool) {
        self.sample(from, to, smooth, |x, y| {
            let there = x < mask.width && y < mask.height && mask_at(mask, x, y);
            if there { it.pixel(x, y) } else { it.pixel(x, y) & 0xFF_FFFF }
        });
    }

    /// The colour, where the mask is not set.
    pub fn mask(&mut self, mask: &Bitmap, from: &Rect, to: &Rect, color: u32) {
        self.sample(from, to, false, |x, y| if mask_at(mask, x, y) { 0 } else { color | 0xFF00_0000 });
    }

    /// Pictures of one bit are drawn in the low colour, as those in the fringes are.
    pub fn bitmap_erasing(&mut self, it: &Bitmap, to: &Rect) {
        let low = self.state.low | 0xFF00_0000;
        let from = Rect::new(0, 0, it.width, it.height);
        self.sample(&from, to, false, |x, y| match it.kind {
            Kind::Mono if it.fringe_bit(x, y) => low,
            Kind::Mono => 0,
            _ => low & 0xFF_FFFF | it.pixel(x, y) & 0xFF00_0000,
        });
    }

    /// Repeats it all over the area, beginning at the area's corner.
    pub fn bitmap_tiled(&mut self, it: &Bitmap, width: i32, height: i32, to: &Rect) {
        let (width, height) = (width.clamp(1, it.width), height.clamp(1, it.height));
        self.rows(to, |left, y, row| {
            for (x, pixel) in (left..).zip(row) {
                let over = it.pixel((x - to.x) % width, (y - to.y) % height);
                *pixel = mix(*pixel, over, over >> 24);
            }
        });
    }
}

fn mask_at(mask: &Bitmap, x: i32, y: i32) -> bool {
    match mask.kind {
        Kind::Mono => mask.bit(x, y),
        _ => mask.pixel(x, y) & 0xFF_FFFF != 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit(canvas: &Canvas) -> usize {
        canvas.pixels.iter().filter(|&&pixel| pixel == 0xFF00_0001).count()
    }

    #[test]
    fn clipping() {
        let mut canvas = Canvas::new(10, 10, 0);
        canvas.set_high(1);
        canvas.save();
        canvas.clip(&Rect::new(2, 2, 6, 6));
        canvas.clip_out(&Rect::new(4, 4, 2, 2));
        canvas.take_dirty();
        canvas.fill(&Rect::new(-5, -5, 50, 50));
        assert_eq!(lit(&canvas), 32);
        assert_eq!(canvas.take_dirty(), Some(Rect::new(2, 2, 6, 6)));
        canvas.restore();
        canvas.fill(&Rect::new(0, 0, 10, 10));
        assert_eq!(lit(&canvas), 100);
    }

    #[test]
    fn copying_over_itself() {
        let mut canvas = Canvas::new(4, 4, 0);
        for (i, pixel) in (0..).zip(&mut canvas.pixels) {
            *pixel = i;
        }
        canvas.copy(&Rect::new(0, 0, 4, 3), 0, 1);
        assert_eq!(canvas.pixels, [0, 1, 2, 3, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
    }

    #[test]
    fn lines() {
        let mut canvas = Canvas::new(10, 10, 0);
        canvas.set_high(1);
        canvas.stroke(&Rect::new(1, 1, 5, 4));
        assert_eq!(lit(&canvas), 14);
        canvas.line((0, 9), (9, 9));
        assert_eq!(lit(&canvas), 24);
    }

    #[test]
    fn mixing() {
        assert_eq!(mix(0xFF00_0000, 0xFFFFFF, 255), 0xFFFF_FFFF);
        assert_eq!(mix(0xFF12_3456, 0xFFFFFF, 0), 0xFF12_3456);
        assert_eq!(between(0, 0xFF80_4020, 0.5), 0x8040_2010);
    }
}
