//! Draws the font Clanker, and writes it to the file that is given.

mod brush;
mod font;
mod letters;
mod trace;

use brush::Drawing;
use font::{Font, Glyph, DRAWINGS, FIRST};
use letters::{Kind, Point, Stroke, ACCENTS, DOT, LETTERS, SAME};
use std::sync::atomic::{AtomicUsize, Ordering};
use trace::{trace, Outline, SLANT};

/// All letters are this tall, small ones too.
const HEIGHT: f32 = 700.;
/// All characters take up this much, as in a terminal.
const ADVANCE: u16 = 600;

struct Character {
    character: char,
    strokes: &'static [Stroke],
    accent: Vec<[Point; 2]>,
    width: f32,
}

fn characters() -> Vec<Character> {
    let find = |c: char| LETTERS.iter().find(|l| l.0 == c).expect("no such letter");
    let plain = |character, &(_, width, strokes): &(char, f32, &'static [Stroke])| Character {
        character,
        strokes,
        accent: Vec::new(),
        width,
    };
    let above = |width: f32, lines: &[[Point; 2]]| -> Vec<[Point; 2]> {
        lines.iter().map(|l| l.map(|(x, y)| (width / 2. + x, HEIGHT + 125. + y))).collect()
    };
    let mut all = Vec::new();
    for letter in LETTERS {
        all.push(plain(letter.0, letter));
        if letter.0.is_uppercase() {
            let lower = letter.0.to_lowercase().next().unwrap();
            let letter = if lower == 'i' { find('ı') } else { letter };
            let dot: &[_] = if "ij".contains(lower) { &[DOT] } else { &[] };
            all.push(Character { accent: above(letter.1, dot), ..plain(lower, letter) });
        }
    }
    all.extend(SAME.iter().map(|&(c, like)| plain(c, find(like))));
    for (pairs, lines) in ACCENTS {
        let pairs: Vec<char> = pairs.chars().collect();
        for pair in pairs.chunks(2) {
            let letter = find(pair[0]);
            let lower = pair[1].to_lowercase().next().unwrap();
            let small = if pair[0] == 'I' { find('ı') } else { letter };
            for (c, letter) in [(pair[1], letter), (lower, small)] {
                all.push(Character { accent: above(letter.1, lines), ..plain(c, letter) });
            }
        }
    }
    all.sort_by_key(|c| c.character);
    all
}

fn draw(character: &Character, number: u16) -> Glyph {
    let drawing = Drawing {
        strokes: character.strokes,
        accent: character.accent.clone(),
        width: character.width,
        height: HEIGHT,
        wrong: number == DRAWINGS - 1,
    };
    let ink = drawing.paint((character.character as u64) << 8 | number as u64);
    let mut outline: Outline = trace(&ink);
    // In the middle, as it leans. Spikes may reach into the characters beside it.
    let middle = (ADVANCE as f32 - character.width - HEIGHT * SLANT) / 2.;
    outline.iter_mut().flatten().for_each(|p| p.0 += middle as i16);
    Glyph { outline, advance: ADVANCE }
}

/// Draws everything, with a few threads.
fn draw_all(characters: &[Character]) -> Vec<Glyph> {
    let count = characters.len() * DRAWINGS as usize;
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    let mut drawn: Vec<(usize, Glyph)> = std::thread::scope(|scope| {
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
    };
    let mut glyphs = vec![draw(&missing, 0), Glyph { outline: Vec::new(), advance: ADVANCE }];
    let mut map = vec![(' ', 1), ('\u{a0}', 1)];
    for (i, glyph) in draw_all(&characters).into_iter().enumerate() {
        glyphs.push(glyph);
        if i % DRAWINGS as usize == 0 {
            map.push((characters[i / DRAWINGS as usize].character, FIRST + i as u16));
        }
    }
    map.sort();
    let font = Font { glyphs, characters: map, height: HEIGHT as i16 };
    std::fs::write(path, font.write()).expect("could not write the font");
}
