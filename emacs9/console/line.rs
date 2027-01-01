// Part of emacs9, GNU Emacs for 9front.
// Copyright (C) 2027 Artem Khramov
// SPDX-License-Identifier: GPL-3.0-or-later

//! What is typed, and what of it the program may read: a line at a time that can still be changed, unless
//! the program wants every key.

use std::collections::VecDeque;

/// What typing makes happen, besides that there is something to read
#[derive(Debug, Default, PartialEq)]
pub struct Effect {
    /// For the screen
    pub echo: Vec<u8>,
    pub interrupt: bool,
    pub size: Option<(u16, u16)>,
}

#[derive(Default)]
pub struct Line {
    pub raw: bool,
    /// The program can have these, each at once. An empty one is an end of file.
    ready: VecDeque<Vec<u8>>,
    /// Still to be ended with Return
    now: Vec<u8>,
    escape: Escape,
}

/// Where in a sequence of a key such as an arrow the typing is. A line has no use for those.
#[derive(Default, PartialEq)]
enum Escape {
    #[default]
    No,
    Begun,
    Inside,
    Last,
}

/// As the program has them: characters that cannot be seen are ^ and a letter.
fn shown(c: u8) -> Vec<u8> {
    match c {
        b'\t' => vec![c],
        0..=31 => vec![b'^', c + 64],
        _ => vec![c],
    }
}

/// Cells of a character. What is wide in the many ways of Unicode is not known here.
fn cells(c: char) -> usize {
    match c as u32 {
        0..=8 | 10..=31 => 2,
        0x300..=0x36f | 0x200b..=0x200f | 0xfe00..=0xfe0f => 0,
        0x1100..=0x115f | 0x2e80..=0xa4cf | 0xac00..=0xd7a3 | 0xf900..=0xfaff | 0xfe30..=0xfe6f | 0xff00..=0xff60
        | 0x1f300..=0x1faff | 0x20000..=0x3fffd => 2,
        _ => 1,
    }
}

/// ROWS and COLUMNS, and how long the sequence is
fn size(s: &[u8]) -> Option<(u16, u16, usize)> {
    let rest = s.strip_prefix(b"\x1b[8;")?;
    let end = rest.iter().position(|&c| c == b't')?;
    let (rows, columns) = std::str::from_utf8(&rest[..end]).ok()?.split_once(';')?;
    let (rows, columns) = (rows.parse().ok()?, columns.parse().ok()?);
    (rows > 0 && columns > 0).then_some((rows, columns, s.len() - rest.len() + end + 1))
}

impl Line {
    pub fn typed(&mut self, mut s: &[u8]) -> Effect {
        let mut effect = Effect::default();
        while let Some(&c) = s.first() {
            if let Some((rows, columns, len)) = size(s) {
                effect.size = Some((rows, columns));
                s = &s[len..];
                continue;
            }
            s = &s[1..];
            if self.raw {
                match self.ready.back_mut().filter(|last| !last.is_empty()) {
                    Some(last) => last.push(c),
                    None => self.ready.push_back(vec![c]),
                }
            } else {
                self.edit(c, &mut effect);
            }
        }
        effect
    }

    fn edit(&mut self, c: u8, effect: &mut Effect) {
        const ESC: u8 = 27;
        self.escape = match (&self.escape, c) {
            (Escape::No, ESC) => Escape::Begun,
            (Escape::No, _) => Escape::No,
            (Escape::Begun, b'[') => Escape::Inside,
            (Escape::Begun, b'O') => Escape::Last,
            (Escape::Inside, 0x20..=0x3f) => Escape::Inside,
            // Its last, or Alt and a key
            _ => {
                self.escape = Escape::No;
                return;
            }
        };
        if self.escape != Escape::No {
            return;
        }
        match c {
            b'\r' | b'\n' => {
                self.now.push(b'\n');
                effect.echo.extend(b"\r\n");
                self.end();
            }
            // ^C
            3 => {
                self.now.clear();
                self.ready.clear();
                effect.echo.extend(b"^C\r\n");
                effect.interrupt = true;
            }
            // ^D
            4 => self.end(),
            8 | 127 => self.erase(1, effect),
            // ^U
            21 => self.erase(usize::MAX, effect),
            // ^W
            23 => {
                let text = String::from_utf8_lossy(&self.now).into_owned();
                let kept = text.trim_end().trim_end_matches(|c: char| !c.is_whitespace());
                self.erase(text.chars().count() - kept.chars().count(), effect);
            }
            _ => {
                self.now.push(c);
                effect.echo.extend(shown(c));
            }
        }
    }

    fn erase(&mut self, characters: usize, effect: &mut Effect) {
        for _ in 0..characters {
            let text = String::from_utf8_lossy(&self.now);
            let Some(last) = text.chars().next_back() else { return };
            let start = self.now.iter().rposition(|c| c & 0xc0 != 0x80).unwrap_or(0);
            // How far a tab went depends on the prompt, which is not known: one cell is always right to take.
            (0..cells(last)).for_each(|_| effect.echo.extend(b"\x08 \x08"));
            self.now.truncate(start);
        }
    }

    fn end(&mut self) {
        self.ready.push_back(std::mem::take(&mut self.now));
    }

    pub fn set_raw(&mut self, raw: bool) {
        if raw && !self.raw && !self.now.is_empty() {
            self.end();
        }
        self.raw = raw;
    }

    /// What a read of so many bytes gets, or nothing if it has to wait.
    pub fn read(&mut self, count: usize) -> Option<Vec<u8>> {
        let mut first = self.ready.pop_front()?;
        if first.len() > count {
            self.ready.push_front(first.split_off(count));
        }
        Some(first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(typed: &str) -> (Line, Effect) {
        let mut line = Line::default();
        let effect = line.typed(typed.as_bytes());
        (line, effect)
    }

    #[test]
    fn a_line_comes_when_it_is_ended() {
        let (mut l, effect) = line("ls");
        assert_eq!((l.read(10), effect.echo), (None, b"ls".to_vec()));
        assert_eq!(l.typed(b"\recho").echo, b"\r\necho");
        assert_eq!(l.read(2), Some(b"ls".to_vec()));
        assert_eq!(l.read(10), Some(b"\n".to_vec()));
        assert_eq!(l.read(10), None);
    }

    #[test]
    fn characters_and_words_and_all_can_be_erased() {
        let (mut l, effect) = line("aæ\x7f\x7f\x7fb\n");
        assert_eq!(l.read(10), Some(b"b\n".to_vec()));
        assert_eq!(effect.echo, "aæ\x08 \x08\x08 \x08b\r\n".as_bytes());
        assert_eq!(line("one two \x17x\n").0.read(20), Some(b"one x\n".to_vec()));
        assert_eq!(line("one two\x15x\n").0.read(20), Some(b"x\n".to_vec()));
        assert_eq!(line("世\x7f").1.echo, "世\x08 \x08\x08 \x08".as_bytes());
    }

    #[test]
    fn the_end_of_file_is_empty() {
        let (mut l, _) = line("a\x04\x04");
        assert_eq!(l.read(10), Some(b"a".to_vec()));
        assert_eq!(l.read(10), Some(vec![]));
    }

    #[test]
    fn an_interrupt_forgets_the_line() {
        let (mut l, effect) = line("first\nsecond\x03");
        assert!(effect.interrupt);
        assert_eq!(l.read(10), None);
    }

    #[test]
    fn arrows_are_not_text() {
        assert_eq!(line("a\x1b[A\x1bOB\x1b[1;5Cb\x1bx\n").0.read(20), Some(b"ab\n".to_vec()));
    }

    #[test]
    fn raw_gets_all() {
        let mut l = Line::default();
        l.typed(b"ab");
        l.set_raw(true);
        let effect = l.typed(b"\x03\r\x1b[A\x7f");
        assert_eq!(effect, Effect::default());
        assert_eq!(l.read(10), Some(b"ab\x03\r\x1b[A\x7f".to_vec()));
        l.set_raw(false);
        assert_eq!(l.typed(b"x").echo, b"x");
    }

    #[test]
    fn the_size_is_not_text() {
        let (mut l, effect) = line("a\x1b[8;24;80tb\n");
        assert_eq!(effect.size, Some((24, 80)));
        assert_eq!(l.read(10), Some(b"ab\n".to_vec()));
    }
}
