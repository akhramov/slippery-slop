//! Draws the font Clanker, and writes it to the file that is given.

mod brush;
mod font;
mod letters;
mod trace;

use brush::{Drawing, Grid, BOTTOM, LEFT, PIXEL};
use font::{Font, Glyph, DRAWINGS, FIRST};
use letters::{Kind, Point, Stroke, ACCENTS, LETTERS, SAME};
use std::sync::atomic::{AtomicUsize, Ordering};
use trace::{trace, Outline, SLANT};

const CAPITAL: f32 = 740.;
const SMALL: f32 = 610.;
/// Space at the sides of a glyph.
const SIDE: i16 = 14;

struct Character {
    character: char,
    strokes: &'static [Stroke],
    accent: Vec<[Point; 2]>,
    width: f32,
    height: f32,
}

fn characters() -> Vec<Character> {
    let find = |c: char| LETTERS.iter().find(|l| l.0 == c).expect("no such letter");
    let small = |width: f32| (width * 0.87).max(150.);
    let plain = |character, &(_, width, strokes): &(char, f32, &'static [Stroke]), height| Character {
        character,
        strokes,
        accent: Vec::new(),
        width,
        height,
    };
    let mut all = Vec::new();
    for letter in LETTERS {
        all.push(plain(letter.0, letter, CAPITAL));
        if letter.0.is_alphabetic() {
            let lower = letter.0.to_ascii_lowercase();
            all.push(Character { width: small(letter.1), ..plain(lower, letter, SMALL) });
        }
    }
    all.extend(SAME.iter().map(|&(c, like)| plain(c, find(like), CAPITAL)));
    for (pairs, lines) in ACCENTS {
        let pairs: Vec<char> = pairs.chars().collect();
        for pair in pairs.chunks(2) {
            let letter = find(pair[0]);
            let lower = pair[1].to_lowercase().next().unwrap();
            for (c, width, height) in [(pair[1], letter.1, CAPITAL), (lower, small(letter.1), SMALL)] {
                let accent = lines.iter().map(|l| l.map(|(x, y)| (width / 2. + x, height + 92. + y))).collect();
                all.push(Character { width, accent, ..plain(c, letter, height) });
            }
        }
    }
    all.sort_by_key(|c| c.character);
    all
}

/// How far the ink is from each side, for each row that matters for kerning.
struct Sides {
    left: Vec<f32>,
    right: Vec<f32>,
}

const NOTHING: f32 = 250.;

impl Sides {
    fn of(ink: &Grid, (low, high): (f32, f32)) -> Sides {
        let row = |y: f32| ((y - BOTTOM) / PIXEL) as usize;
        let (mut left, mut right) = (Vec::new(), Vec::new());
        for j in row(-60.)..row(800.) {
            let cells = &ink.cells[j * ink.width..(j + 1) * ink.width];
            let x = |i: usize| i as f32 * PIXEL + LEFT + (j as f32 * PIXEL + BOTTOM) * SLANT;
            left.push(cells.iter().position(|&c| c > 0.).map_or(NOTHING, |i| x(i) - low));
            right.push(cells.iter().rposition(|&c| c > 0.).map_or(NOTHING, |i| high - x(i)));
        }
        Sides { left, right }
    }

    /// Brings each pair to about the same distance, without touching.
    fn kern(&self, next: &Sides) -> i16 {
        let (mut sum, mut count, mut least) = (0., 0., f32::MAX);
        for (&a, &b) in self.right.iter().zip(&next.left) {
            let gap = a.min(130.) + b.min(130.);
            least = least.min(gap);
            if a < NOTHING || b < NOTHING {
                sum += gap;
                count += 1.;
            }
        }
        let wanted = -(sum / count - 62.) * 0.75;
        let kern = wanted.max(-(least + 2. * SIDE as f32 - 12.)).clamp(-150., 25.) as i16;
        if kern.abs() < 6 { 0 } else { kern }
    }
}

fn draw(character: &Character, number: u16) -> (Glyph, Sides) {
    let drawing = Drawing {
        strokes: character.strokes,
        accent: character.accent.clone(),
        width: character.width,
        height: character.height,
        wrong: number == DRAWINGS - 1,
    };
    let ink = drawing.paint((character.character as u64) << 8 | number as u64);
    let mut outline: Outline = trace(&ink);
    let xs = || outline.iter().flatten().map(|p| p.0);
    let (low, high) = (xs().min().expect("no ink"), xs().max().expect("no ink"));
    let sides = Sides::of(&ink, (low as f32, high as f32));
    outline.iter_mut().flatten().for_each(|p| p.0 += SIDE - low);
    (Glyph { outline, advance: (high - low + 2 * SIDE) as u16 }, sides)
}

/// Draws everything, with a few threads.
fn draw_all(characters: &[Character]) -> Vec<(Glyph, Sides)> {
    let count = characters.len() * DRAWINGS as usize;
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    let mut drawn: Vec<(usize, (Glyph, Sides))> = std::thread::scope(|scope| {
        let work = || {
            let mut mine = Vec::new();
            loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= count {
                    return mine;
                }
                let drawings = DRAWINGS as usize;
                mine.push((i, draw(&characters[i / drawings], (i % drawings) as u16)));
            }
        };
        let workers: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
        workers.into_iter().flat_map(|w| w.join().unwrap()).collect()
    });
    drawn.sort_by_key(|d| d.0);
    drawn.into_iter().map(|d| d.1).collect()
}

fn main() {
    let path = std::env::args().nth(1).expect("usage: draw <font.ttf>");
    let characters = characters();
    let missing = Character {
        character: '\0',
        strokes: &[
            (Kind::Line, &[(0., 0.), (0., 1.)]),
            (Kind::Line, &[(1., 0.), (1., 1.)]),
            (Kind::Line, &[(0., 1.), (1., 1.)]),
            (Kind::Line, &[(0., 0.), (1., 0.)]),
        ],
        accent: Vec::new(),
        width: 440.,
        height: CAPITAL,
    };
    let mut glyphs = vec![draw(&missing, 0).0, Glyph { outline: Vec::new(), advance: 230 }];
    let mut map = vec![(' ', 1), ('\u{a0}', 1)];
    let (mut kerned, mut sides) = (Vec::new(), Vec::new());
    for (i, (glyph, side)) in draw_all(&characters).into_iter().enumerate() {
        glyphs.push(glyph);
        if i % DRAWINGS as usize == 0 {
            let character = characters[i / DRAWINGS as usize].character;
            let id = FIRST + i as u16;
            map.push((character, id));
            if character.is_alphanumeric() || ".,'’-".contains(character) {
                kerned.push(id);
                sides.push(side);
            }
        }
    }
    map.sort();
    let kerning = sides.iter().flat_map(|a| sides.iter().map(|b| a.kern(b))).collect();
    let font = Font {
        glyphs,
        characters: map,
        kerned,
        kerning,
        cap_height: CAPITAL as i16,
        small_height: SMALL as i16,
    };
    std::fs::write(path, font.write()).expect("could not write the font");
}
