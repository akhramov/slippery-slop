//! Writes a TrueType font.

use crate::trace::Outline;

pub struct Glyph {
    pub outline: Outline,
    pub advance: u16,
}

/// The glyphs come in this order: the one for missing characters, the space, and then for each
/// character its `DRAWINGS`, of which the last is the wrong one.
pub struct Font {
    pub glyphs: Vec<Glyph>,
    /// Characters and their glyphs, in the order of the characters.
    pub characters: Vec<(char, u16)>,
    /// The first glyph of each character that is kerned, and how much for each pair of those.
    pub kerned: Vec<u16>,
    pub kerning: Vec<i16>,
    pub cap_height: i16,
    pub small_height: i16,
}

pub const DRAWINGS: u16 = 4;
pub const FIRST: u16 = 2;
const ASCENT: i16 = 960;
const DESCENT: i16 = -240;
const HALLUCINATE: u16 = 256;

const NAMES: &[(u16, &str)] = &[
    (0, "Copyright 2027 The Clanker Project Authors (https://github.com/akhramov/slippery-slop)"),
    (1, "Clanker"),
    (2, "Regular"),
    (3, "1.000;Clanker-Regular"),
    (4, "Clanker Regular"),
    (5, "Version 1.000"),
    (6, "Clanker-Regular"),
    (
        13,
        "This Font Software is licensed under the SIL Open Font License, Version 1.1. \
         This license is available with a FAQ at: https://openfontlicense.org",
    ),
    (14, "https://openfontlicense.org"),
    (HALLUCINATE, "Hallucinate"),
];

/// Big-endian numbers.
#[derive(Default)]
struct Bytes(Vec<u8>);

impl Bytes {
    fn u16s(&mut self, values: impl IntoIterator<Item = u16>) -> &mut Bytes {
        values.into_iter().for_each(|v| self.0.extend(v.to_be_bytes()));
        self
    }
    fn i16s(&mut self, values: impl IntoIterator<Item = i16>) -> &mut Bytes {
        self.u16s(values.into_iter().map(|v| v as u16))
    }
    fn u32s(&mut self, values: impl IntoIterator<Item = u32>) -> &mut Bytes {
        values.into_iter().for_each(|v| self.0.extend(v.to_be_bytes()));
        self
    }
    fn bytes(&mut self, bytes: &[u8]) -> &mut Bytes {
        self.0.extend(bytes);
        self
    }
    fn done(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.0)
    }
}

/// A table that begins with `head`, then the offsets of `parts`, then `tail`, then the parts.
fn with_parts(head: &[u16], parts: &[Vec<u8>], tail: &[u16]) -> Vec<u8> {
    let mut offset = 2 * (head.len() + parts.len() + tail.len());
    let mut table = Bytes::default();
    table.u16s(head.iter().copied());
    for part in parts {
        table.u16s([u16::try_from(offset).expect("a table is too large")]);
        offset += part.len();
    }
    table.u16s(tail.iter().copied());
    parts.iter().for_each(|p| _ = table.bytes(p));
    table.done()
}

/// Like `with_parts`, for lists that have a tag before each offset.
fn with_tags(parts: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut offset = 2 + 6 * parts.len();
    let mut table = Bytes::default();
    table.u16s([parts.len() as u16]);
    for (tag, part) in parts {
        table.bytes(*tag).u16s([offset as u16]);
        offset += part.len();
    }
    parts.iter().for_each(|(_, p)| _ = table.bytes(p));
    table.done()
}

fn list(parts: &[Vec<u8>]) -> Vec<u8> {
    with_parts(&[parts.len() as u16], parts, &[])
}

/// GSUB or GPOS. The features are for all scripts.
fn layout(features: &[(&[u8; 4], Vec<u8>)], lookups: &[Vec<u8>]) -> Vec<u8> {
    let mut language = vec![0, 0xffff, features.len() as u16];
    language.extend(0..features.len() as u16);
    let script = with_parts(&[], &[Bytes::default().u16s(language).done()], &[0]);
    let scripts = with_tags(&[(b"DFLT", script.clone()), (b"latn", script)]);
    with_parts(&[1, 0], &[scripts, with_tags(features), list(lookups)], &[])
}

fn coverage(glyphs: impl IntoIterator<Item = u16>) -> Vec<u8> {
    let glyphs: Vec<u16> = glyphs.into_iter().collect();
    Bytes::default().u16s([1, glyphs.len() as u16]).u16s(glyphs).done()
}

fn lookup(kind: u16, parts: &[Vec<u8>]) -> Vec<u8> {
    with_parts(&[kind, 0, parts.len() as u16], parts, &[])
}

impl Font {
    /// The drawing with this number of each character.
    fn drawing(&self, number: u16) -> impl Iterator<Item = u16> {
        (FIRST + number..self.glyphs.len() as u16).step_by(DRAWINGS as usize)
    }

    fn gsub(&self) -> Vec<u8> {
        let add = |from: u16, by: u16| with_parts(&[1], &[coverage(self.drawing(from))], &[by]);
        // After one drawing comes the next.
        let after = |before: u16, lookup: u16| {
            let (before, here) = (coverage(self.drawing(before)), coverage(self.drawing(0)));
            let after = 18;
            Bytes::default()
                .u16s([3, 1, after, 1, after + before.len() as u16, 0, 1, 0, lookup])
                .bytes(&before)
                .bytes(&here)
                .done()
        };
        let lookups = [
            lookup(6, &[after(0, 1), after(1, 2)]),
            lookup(1, &[add(0, 1)]),
            lookup(1, &[add(0, 2)]),
            lookup(1, &[add(0, 3), add(1, 2), add(2, 1)]),
        ];
        let feature = |lookup: u16| Bytes::default().u16s([0, 1, lookup]).done();
        let named = Bytes::default().u16s([6, 1, 3, 0, HALLUCINATE]).done();
        layout(&[(b"calt", feature(0)), (b"ss01", named)], &lookups)
    }

    fn gpos(&self) -> Vec<u8> {
        // Each character is a class of its own, with all its drawings.
        let count = self.kerned.len() as u16;
        let mut classes = Bytes::default();
        classes.u16s([2, count]);
        for (i, &glyph) in self.kerned.iter().enumerate() {
            classes.u16s([glyph, glyph + DRAWINGS - 1, i as u16 + 1]);
        }
        let classes = classes.done();
        let covered = coverage(self.kerned.iter().flat_map(|&g| g..g + DRAWINGS));
        // Class 0 is for everything else, and is not kerned.
        let mut values = Bytes::default();
        values.i16s(vec![0; count as usize + 1]);
        for row in self.kerning.chunks(count as usize) {
            values.i16s([0]).i16s(row.iter().copied());
        }
        let values = values.done();
        let first = 16 + values.len() as u16;
        let second = first + covered.len() as u16;
        let pairs = Bytes::default()
            .u16s([2, first, 4, 0, second, second, count + 1, count + 1])
            .bytes(&values)
            .bytes(&covered)
            .bytes(&classes)
            .done();
        layout(&[(b"kern", Bytes::default().u16s([0, 1, 0]).done())], &[lookup(2, &[pairs])])
    }

    fn cmap(&self) -> Vec<u8> {
        let mut segments: Vec<(u16, u16)> =
            self.characters.iter().map(|&(c, g)| (c as u32 as u16, g.wrapping_sub(c as u32 as u16))).collect();
        segments.push((0xffff, 1));
        let count = segments.len() as u16;
        let power = 1 << count.ilog2();
        let ends = segments.iter().map(|s| s.0);
        let mut table = Bytes::default();
        // For Unicode and for Windows.
        table.u16s([0, 2, 0, 3]).u32s([20]).u16s([3, 1]).u32s([20]);
        table.u16s([4, 16 + 8 * count, 0, 2 * count, 2 * power, power.ilog2() as u16, 2 * (count - power)]);
        table.u16s(ends.clone()).u16s([0]).u16s(ends).u16s(segments.iter().map(|s| s.1));
        table.u16s(vec![0; count as usize]).done()
    }

    fn name() -> Vec<u8> {
        let mut table = Bytes::default();
        table.u16s([0, NAMES.len() as u16, 6 + 12 * NAMES.len() as u16]);
        let mut text = Bytes::default();
        for (id, name) in NAMES {
            let start = text.0.len() as u16;
            text.u16s(name.encode_utf16());
            table.u16s([3, 1, 0x409, *id, text.0.len() as u16 - start, start]);
        }
        table.bytes(&text.done()).done()
    }

    pub fn write(&self) -> Vec<u8> {
        let (mut glyf, mut loca, mut hmtx) = (Bytes::default(), vec![0], Bytes::default());
        let mut all = Box::default();
        let (mut most_points, mut most_contours) = (0, 0);
        let (mut least_right, mut extent) = (i16::MAX, 0);
        for glyph in &self.glyphs {
            let size = Box::of(&glyph.outline);
            hmtx.u16s([glyph.advance]).i16s([size.left]);
            if !glyph.outline.is_empty() {
                glyf.bytes(&write_outline(&glyph.outline, &size));
                all.join(&size);
                least_right = least_right.min(glyph.advance as i16 - size.right);
                extent = extent.max(size.right);
            }
            loca.push(glyf.0.len() as u32);
            most_points = most_points.max(glyph.outline.iter().map(Vec::len).sum());
            most_contours = most_contours.max(glyph.outline.len());
        }
        let count = self.glyphs.len() as u16;
        let widest = self.glyphs.iter().map(|g| g.advance).max().unwrap();
        let average = self.glyphs.iter().map(|g| g.advance as u32).sum::<u32>() / count as u32;

        let mut head = Bytes::default();
        // The checksum comes later. The dates are 2027-01-02, in seconds since 1904.
        let date = 3_881_692_800;
        head.u16s([1, 0, 1, 0]).u32s([0, 0x5f0f_3cf5]).u16s([0b11, 1000]).u32s([0, date, 0, date]);
        head.i16s([all.left, all.bottom, all.right, all.top]).u16s([0, 8, 2, 1, 0]);

        let mut hhea = Bytes::default();
        hhea.u16s([1, 0]).i16s([ASCENT, DESCENT, 0]).u16s([widest]);
        hhea.i16s([all.left, least_right, extent, 1, 0, 0, 0, 0, 0, 0, 0]).u16s([count]);

        let mut maxp = Bytes::default();
        maxp.u16s([1, 0, count, most_points as u16, most_contours as u16, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0]);

        let mut os2 = Bytes::default();
        // Version, average width, weight, width, and that it may be put into documents
        os2.u16s([4, average as u16, 400, 5, 0]);
        // Subscript, superscript and strikeout
        os2.i16s([650, 600, 0, 75, 650, 600, 0, 350, 80, 320, 0]);
        os2.bytes(&[0; 10]);
        // Basic Latin, Latin-1, Latin Extended-A, punctuation
        os2.u32s([0x8000_0007, 0, 0, 0]).bytes(b"NONE");
        let first = self.characters[0].0 as u32 as u16;
        let last = self.characters[self.characters.len() - 1].0 as u32 as u16;
        os2.u16s([0xc0, first, last]).i16s([ASCENT, DESCENT, 0, all.top, -all.bottom]);
        // Western and Central European code pages
        os2.u32s([0b11, 0]).i16s([self.small_height, self.cap_height]).u16s([0, 32, 2]);

        let mut post = Bytes::default();
        post.u32s([0x0003_0000, 0]).i16s([-120, 80]).u32s([0; 5]);

        let tables: [(&[u8; 4], Vec<u8>); 13] = [
            (b"GPOS", self.gpos()),
            (b"GSUB", self.gsub()),
            (b"OS/2", os2.done()),
            (b"cmap", self.cmap()),
            // There are no hints, so always smooth.
            (b"gasp", Bytes::default().u16s([1, 1, 0xffff, 0b1010]).done()),
            (b"glyf", glyf.done()),
            (b"head", head.done()),
            (b"hhea", hhea.done()),
            (b"hmtx", hmtx.done()),
            (b"loca", Bytes::default().u32s(loca).done()),
            (b"maxp", maxp.done()),
            (b"name", Font::name()),
            (b"post", post.done()),
        ];
        let count = tables.len() as u16;
        let power = 1 << count.ilog2();
        let mut file = Bytes::default();
        file.u32s([0x0001_0000]).u16s([count, 16 * power, power.ilog2() as u16, 16 * (count - power)]);
        let mut offset = 12 + 16 * tables.len();
        let mut head = 0;
        for (tag, table) in &tables {
            if *tag == b"head" {
                head = offset;
            }
            file.bytes(*tag).u32s([checksum(table), offset as u32, table.len() as u32]);
            offset += table.len().next_multiple_of(4);
        }
        for (_, table) in &tables {
            file.bytes(table);
            let end = file.0.len().next_multiple_of(4);
            file.0.resize(end, 0);
        }
        let mut file = file.done();
        let adjustment = 0xb1b0_afba_u32.wrapping_sub(checksum(&file));
        file[head + 8..head + 12].copy_from_slice(&adjustment.to_be_bytes());
        file
    }
}

fn checksum(bytes: &[u8]) -> u32 {
    bytes.chunks(4).fold(0, |sum, chunk| {
        let mut word = [0; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        sum.wrapping_add(u32::from_be_bytes(word))
    })
}

#[derive(Default)]
struct Box {
    left: i16,
    bottom: i16,
    right: i16,
    top: i16,
}

impl Box {
    fn of(outline: &Outline) -> Box {
        let x = || outline.iter().flatten().map(|p| p.0);
        let y = || outline.iter().flatten().map(|p| p.1);
        Box {
            left: x().min().unwrap_or(0),
            bottom: y().min().unwrap_or(0),
            right: x().max().unwrap_or(0),
            top: y().max().unwrap_or(0),
        }
    }

    fn join(&mut self, other: &Box) {
        self.left = self.left.min(other.left);
        self.bottom = self.bottom.min(other.bottom);
        self.right = self.right.max(other.right);
        self.top = self.top.max(other.top);
    }
}

fn write_outline(outline: &Outline, size: &Box) -> Vec<u8> {
    let (mut flags, mut xs, mut ys) = (Vec::new(), Bytes::default(), Bytes::default());
    let (mut x, mut y) = (0, 0);
    for &(px, py) in outline.iter().flatten() {
        let mut flag = 0;
        // Small steps take one byte, with the sign in the flags, and no step takes none.
        for (step, out, short, same) in [(px - x, &mut xs, 2, 16), (py - y, &mut ys, 4, 32)] {
            match step {
                0 => flag |= same,
                -255..=255 => {
                    flag |= short | if step > 0 { same } else { 0 };
                    out.bytes(&[step.unsigned_abs() as u8]);
                }
                _ => _ = out.i16s([step]),
            }
        }
        flags.push(flag);
        (x, y) = (px, py);
    }
    let mut glyph = Bytes::default();
    glyph.i16s([outline.len() as i16, size.left, size.bottom, size.right, size.top]);
    let mut end = 0;
    for contour in outline {
        end += contour.len() as u16;
        glyph.u16s([end - 1]);
    }
    glyph.u16s([0]).bytes(&flags).bytes(&xs.done()).bytes(&ys.done());
    let length = glyph.0.len().next_multiple_of(4);
    glyph.0.resize(length, 0);
    glyph.done()
}
