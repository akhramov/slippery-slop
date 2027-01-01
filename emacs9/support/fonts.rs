// Part of emacs9, GNU Emacs for 9front.
// Copyright (C) 2027 Artem Khramov
// SPDX-License-Identifier: GPL-3.0-or-later

//! Fonts: the TrueType and OpenType files in /sys/lib/emacs9/fonts and $home/lib/font/emacs.

use ab_glyph_rasterizer::{point, Point, Rasterizer};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use ttf_parser::{name_id, os2, post, GlyphId, OutlineBuilder};

const FOLDER: &str = "/sys/lib/emacs9/fonts";
pub const FIXED: &str = "DejaVu Sans Mono";
pub const PLAIN: &str = "DejaVu Sans";
/// The em of the usual font, for which the letters of the fixed one are 9 wide.
pub const SIZE: i32 = 15;
const PLAIN_SIZE: f32 = 13.0;

/// A font file, of which only the names are read at first.
pub struct Face {
    path: PathBuf,
    pub family: String,
    pub style: String,
    /// 400 is regular, 700 bold.
    pub weight: u16,
    /// 5 is normal.
    pub width: u16,
    pub italic: bool,
    pub oblique: bool,
    pub fixed: bool,
    parsed: OnceLock<Option<ttf_parser::Face<'static>>>,
}

/// One table of the file.
fn table(file: &mut File, tag: &[u8; 4]) -> Option<Vec<u8>> {
    let mut head = [0; 12];
    file.seek(SeekFrom::Start(0)).ok()?;
    file.read_exact(&mut head).ok()?;
    let mut records = vec![0; u16::from_be_bytes([head[4], head[5]]) as usize * 16];
    file.read_exact(&mut records).ok()?;
    let record = records.chunks(16).find(|record| record.starts_with(tag))?;
    let number = |at: usize| u32::from_be_bytes(record[at..at + 4].try_into().unwrap());
    let mut data = Vec::new();
    file.seek(SeekFrom::Start(number(8) as u64)).ok()?;
    file.take(number(12) as u64).read_to_end(&mut data).ok()?;
    Some(data)
}

impl Face {
    fn new(path: PathBuf) -> Option<Face> {
        let mut file = File::open(&path).ok()?;
        let names = table(&mut file, b"name")?;
        let names = ttf_parser::name::Table::parse(&names)?.names;
        let name = |ids: [u16; 2]| {
            ids.into_iter().find_map(|id| names.into_iter().filter(|n| n.name_id == id).find_map(|n| n.to_string()))
        };
        let style = table(&mut file, b"OS/2")?;
        let style = os2::Table::parse(&style)?;
        let fixed = table(&mut file, b"post")?;
        let fixed = post::Table::parse(&fixed)?.is_monospaced;
        Some(Face {
            family: name([name_id::TYPOGRAPHIC_FAMILY, name_id::FAMILY])?,
            style: name([name_id::TYPOGRAPHIC_SUBFAMILY, name_id::SUBFAMILY]).unwrap_or("Regular".into()),
            weight: style.weight().to_number(),
            width: style.width().to_number(),
            italic: style.style() == os2::Style::Italic,
            oblique: style.style() == os2::Style::Oblique,
            fixed,
            path,
            parsed: OnceLock::new(),
        })
    }

    /// Nothing if the file is broken.
    fn parsed(&self) -> Option<&ttf_parser::Face<'static>> {
        let parse = || ttf_parser::Face::parse(fs::read(&self.path).ok()?.leak(), 0).ok();
        self.parsed.get_or_init(parse).as_ref()
    }

    pub fn has(&self, c: u32) -> bool {
        self.glyph(c).is_some()
    }

    fn glyph(&self, c: u32) -> Option<GlyphId> {
        self.parsed()?.glyph_index(char::from_u32(c)?)
    }

    pub fn style_index(&self) -> usize {
        faces().iter().position(|face| std::ptr::eq(face, self)).unwrap_or(0)
    }
}

/// All there are, those of a family together, in their order from regular on.
pub fn faces() -> &'static [Face] {
    static FACES: OnceLock<Vec<Face>> = OnceLock::new();
    FACES.get_or_init(|| {
        let own = std::env::var_os("HOME").map(|home| Path::new(&home).join("lib/font/emacs"));
        let folders = [Some(FOLDER.into()), own];
        let files = folders.into_iter().flatten().filter_map(|folder| fs::read_dir(folder).ok()).flatten();
        let mut faces: Vec<Face> = files.filter_map(|file| Face::new(file.ok()?.path())).collect();
        faces.sort_by(|a, b| {
            let order = |f: &Face| (f.family != FIXED, f.family != PLAIN);
            let style = |f: &Face| (f.italic || f.oblique, f.weight.abs_diff(400), f.width.abs_diff(5));
            order(a).cmp(&order(b)).then_with(|| a.family.cmp(&b.family)).then_with(|| style(a).cmp(&style(b)))
        });
        faces
    })
}

pub fn families() -> Vec<&'static str> {
    let mut families: Vec<_> = faces().iter().map(|face| face.family.as_str()).collect();
    families.dedup();
    families
}

/// How much of each pixel a character covers, and where it is from the pen.
#[derive(Clone, Default)]
pub struct Glyph {
    pub advance: i32,
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub cover: Vec<u8>,
}

pub struct Font {
    pub face: &'static Face,
    pub size: f32,
    pub ascent: i32,
    pub descent: i32,
    pub smooth: bool,
    /// Pixels for each unit of the font, across and up.
    scale: (f32, f32),
    glyphs: HashMap<u32, Glyph>,
}

/// An outline in pixels.
#[derive(Default)]
struct Outline {
    scale: (f32, f32),
    start: Point,
    at: Point,
    /// Beginning, end, and the two points between them that a curve has.
    curves: Vec<[Point; 4]>,
}

impl Outline {
    fn point(&self, x: f32, y: f32) -> Point {
        point(x * self.scale.0, -y * self.scale.1)
    }

    fn add(&mut self, a: Point, b: Point, to: Point) {
        self.curves.push([self.at, to, a, b]);
        self.at = to;
    }
}

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.at = self.point(x, y);
        self.start = self.at;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let to = self.point(x, y);
        self.add(self.at, to, to);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        // The same curve as a cubic one.
        let (from, middle, to) = (self.at, self.point(x1, y1), self.point(x, y));
        let near = |p: Point| point(p.x + (middle.x - p.x) * 2.0 / 3.0, p.y + (middle.y - p.y) * 2.0 / 3.0);
        self.add(near(from), near(to), to);
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.add(self.point(x1, y1), self.point(x2, y2), self.point(x, y));
    }

    fn close(&mut self) {
        self.add(self.at, self.start, self.start);
    }
}

impl Font {
    pub fn new(face: &'static Face, size: f32) -> Option<Font> {
        let parsed = face.parsed()?;
        let size = size.clamp(1.0, 1000.0);
        let scale = size / parsed.units_per_em() as f32;
        // All columns are whole pixels, so that letters of a fixed width are made to fit theirs.
        let advance = parsed.glyph_index('0').and_then(|zero| parsed.glyph_hor_advance(zero)).unwrap_or(0) as f32;
        let across = if face.fixed && advance > 0.0 { (advance * scale).round().max(1.0) / advance } else { scale };
        Some(Font {
            face,
            size,
            ascent: (parsed.ascender() as f32 * scale).ceil() as i32,
            descent: (-parsed.descender() as f32 * scale).ceil().max(0.0) as i32,
            smooth: true,
            scale: (across, scale),
            glyphs: HashMap::new(),
        })
    }

    /// For menus.
    pub fn plain() -> Option<Font> {
        let face = faces().iter().find(|face| face.family == PLAIN).or(faces().first())?;
        Font::new(face, PLAIN_SIZE)
    }

    pub fn glyph(&mut self, c: u32) -> &Glyph {
        let (face, scale, smooth) = (self.face, self.scale, self.smooth);
        self.glyphs.entry(c).or_insert_with(|| draw(face, scale, smooth, c).unwrap_or_default())
    }

    pub fn text_width(&mut self, text: &str) -> i32 {
        text.chars().map(|c| self.glyph(c as u32).advance).sum()
    }
}

fn draw(face: &Face, scale: (f32, f32), smooth: bool, c: u32) -> Option<Glyph> {
    let (parsed, id) = (face.parsed()?, face.glyph(c)?);
    let advance = (parsed.glyph_hor_advance(id)? as f32 * scale.0).round() as i32;
    let mut outline = Outline { scale, ..Outline::default() };
    if parsed.outline_glyph(id, &mut outline).is_none() || outline.curves.is_empty() {
        return Some(Glyph { advance, ..Glyph::default() });
    }
    let points = || outline.curves.iter().flatten();
    let least = |f: fn(&Point) -> f32| points().map(f).fold(f32::MAX, f32::min).floor();
    let most = |f: fn(&Point) -> f32| points().map(f).fold(f32::MIN, f32::max).ceil();
    let (left, top) = (least(|p| p.x), least(|p| p.y));
    let (width, height) = ((most(|p| p.x) - left) as usize, (most(|p| p.y) - top) as usize);
    // The rasterizer wants a little room at the right.
    let (width, height) = (width.clamp(1, 4000) + 1, height.clamp(1, 4000));
    let mut rasterizer = Rasterizer::new(width, height);
    let moved = |p: Point| point(p.x - left, p.y - top);
    for &[from, to, a, b] in &outline.curves {
        rasterizer.draw_cubic(moved(from), moved(a), moved(b), moved(to));
    }
    let mut cover = vec![0; width * height];
    rasterizer.for_each_pixel(|i, a| {
        let a = (a * 255.0 + 0.5) as u8;
        cover[i] = if smooth { a } else { (a >= 128) as u8 * 255 };
    });
    Some(Glyph { advance, left: left as i32, top: top as i32, width: width as i32, height: height as i32, cover })
}

/// The characters in what Emacs takes for UTF-8, in which there may be others than Unicode has.
pub fn characters(mut text: &[u8]) -> impl Iterator<Item = u32> + '_ {
    std::iter::from_fn(move || {
        let &first = text.first()?;
        let (length, bits) = match first {
            0..0xC0 => (1, 0x7F),
            0xC0..0xE0 => (2, 0x1F),
            0xE0..0xF0 => (3, 0x0F),
            0xF0..0xF8 => (4, 0x07),
            _ => (5, 0x01),
        };
        let (this, rest) = text.split_at(length.min(text.len()));
        text = rest;
        Some(this[1..].iter().fold(first as u32 & bits, |c, &byte| c << 6 | byte as u32 & 0x3F))
    })
}

