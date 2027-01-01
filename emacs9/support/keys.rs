// Part of emacs9, GNU Emacs for 9front.
// Copyright (C) 2027 Artem Khramov
// SPDX-License-Identifier: GPL-3.0-or-later

//! The keyboard, from /dev/kbd. See kbdfs(8).
//!
//! Alt is Meta while it is held, which Plan 9 knows nothing of: there it begins a composed character.
//! Pressing and releasing Alt before the others still does that. The keys that are held come in
//! messages of their own, before the character that kbdfs makes of them, so Emacs can be told of
//! Alt-x at once. But kbdfs then takes the next keys for the rest of something composed. Until what
//! it says is again what was pressed, its characters are ignored, and the keys are translated here.

use std::collections::HashMap;

pub const ALT: i32 = 1;
pub const CONTROL: i32 = 2;
pub const SHIFT: i32 = 4;
pub const SUPER: i32 = 8;

const KEY_ALT: u32 = 0xF015;
const KEY_SHIFT: u32 = 0xF016;
const KEY_CONTROL: u32 = 0xF017;
const KEY_CAPS: u32 = 0xF864;
const KEY_NUM: u32 = 0xF865;
const KEY_ALTGR: u32 = 0xF867;
const KEY_MOD4: u32 = 0xF868;

/// The one that is not a character has the number that X gives it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Key {
    pub symbol: u32,
    pub character: u32,
    pub modifiers: i32,
}

fn modifier(key: u32) -> Option<i32> {
    match key {
        KEY_ALT => Some(ALT),
        KEY_SHIFT => Some(SHIFT),
        KEY_CONTROL => Some(CONTROL),
        KEY_MOD4 => Some(SUPER),
        KEY_ALTGR | KEY_CAPS | KEY_NUM => Some(0),
        _ => None,
    }
}

fn symbol(key: u32) -> Option<u32> {
    Some(match key {
        0x08 => 0xFF08,
        0x09 => 0xFF09,
        0x0A | 0x0D => 0xFF0D,
        0x1B => 0xFF1B,
        0x7F => 0xFFFF,
        0xF001..=0xF00C => 0xFFBE + key - 0xF001,
        0xF00D => 0xFF50, // home
        0xF00E => 0xFF52, // up
        0xF00F => 0xFF55, // page up
        0xF010 => 0xFF61, // print
        0xF011 => 0xFF51, // left
        0xF012 => 0xFF53, // right
        0xF013 => 0xFF56, // page down
        0xF014 => 0xFF63, // insert
        0xF018 => 0xFF57, // end
        0xF800 => 0xFF54, // down
        // Others of Plan 9 that Emacs has no name for.
        0xF000..=0xF8FF => 0,
        _ => return None,
    })
}

#[derive(Default)]
pub struct Keys {
    down: Vec<u32>,
    /// What Shift makes of a key.
    shifted: HashMap<u32, u32>,
    /// The key that was pressed last, as long as it is held.
    last: Option<u32>,
    /// Its character has not come, and has been told already or not.
    told: bool,
    fresh: bool,
    /// kbdfs is in the middle of what it takes for a composed character.
    composing: bool,
}

impl Keys {
    /// `map` is what /dev/kbmap says.
    pub fn new(map: &str) -> Keys {
        let (mut plain, mut shift) = (HashMap::new(), HashMap::new());
        for line in map.lines() {
            let mut words = line.split_whitespace();
            let layer = words.next();
            let (Some(place), Some(Ok(key))) = (words.next(), words.next().map(str::parse::<u32>)) else { continue };
            match layer {
                Some("none") => _ = plain.insert(place, key),
                Some("shift") => _ = shift.insert(place, key),
                _ => {}
            }
        }
        let pair = |(place, key)| Some((key, *shift.get(place).filter(|&&shifted| shifted != 0)?));
        Keys { shifted: plain.into_iter().filter_map(pair).collect(), ..Keys::default() }
    }

    pub fn modifiers(&self) -> i32 {
        self.down.iter().fold(0, |all, &key| all | modifier(key).unwrap_or(0))
    }

    /// The character of a key with Shift as it is now.
    fn character(&self, key: u32) -> u32 {
        if self.modifiers() & SHIFT == 0 {
            return key;
        }
        let upper = char::from_u32(key).map_or(key, |c| c.to_ascii_uppercase() as u32);
        self.shifted.get(&key).copied().unwrap_or(upper)
    }

    /// With the modifiers that the character does not tell of.
    fn key(&self, key: u32, character: u32) -> Key {
        let modifiers = self.modifiers();
        match symbol(key) {
            Some(symbol) => Key { symbol, character: 0, modifiers },
            None => Key { symbol: 0, character, modifiers: modifiers & !SHIFT },
        }
    }

    /// Takes one message of the file, without the zero at its end.
    pub fn update(&mut self, message: &str, mut to: impl FnMut(Key)) {
        let mut to = |key: Key| {
            if key.symbol != 0 || key.character != 0 {
                to(key);
            }
        };
        let mut runes = message.chars();
        let what = runes.next();
        let runes: Vec<u32> = runes.map(u32::from).collect();
        match what {
            Some('k' | 'K') => {
                let before = std::mem::replace(&mut self.down, runes);
                self.last = self.last.filter(|key| self.down.contains(key));
                let pressed: Vec<u32> = self.down.iter().copied().filter(|key| !before.contains(key)).collect();
                for key in pressed {
                    if modifier(key).is_some() {
                        continue;
                    }
                    self.last = Some(key);
                    let modifiers = self.modifiers();
                    self.told = self.composing || modifiers & (ALT | CONTROL | SUPER) != 0;
                    self.fresh = !self.told;
                    if self.told {
                        to(self.key(key, self.character(key)));
                    }
                    self.composing |= modifiers & (ALT | CONTROL) == ALT;
                }
            }
            Some('c') => {
                for rune in runes.into_iter().filter(|&rune| modifier(rune).is_none()) {
                    let same = |c: u32| char::from_u32(c).map(|c| c.to_ascii_lowercase());
                    let expected = self.last.is_some_and(|key| same(self.character(key)) == same(rune));
                    let held = self.modifiers() & (ALT | CONTROL | SUPER) != 0;
                    if self.composing && expected && !held {
                        self.composing = false;
                    }
                    if std::mem::take(&mut self.told) {
                        continue;
                    }
                    let fresh = std::mem::take(&mut self.fresh);
                    match self.last {
                        // The key repeats. kbdfs has other characters for it with Control.
                        Some(key) if held && !fresh => to(self.key(key, self.character(key))),
                        Some(_) if self.composing => {}
                        // Shift is part of the character, but not of the other keys.
                        _ => to(self.key(rune, rune)),
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: &str = "none 33 102\nshift 33 70\nnone 40 39\nshift 40 34\n";

    fn press(messages: &[&str]) -> Vec<(u32, u32, i32)> {
        let (mut keys, mut all) = (Keys::new(MAP), Vec::new());
        for message in messages {
            keys.update(message, |key| all.push((key.symbol, key.character, key.modifiers)));
        }
        all
    }

    fn c(c: char) -> u32 {
        c as u32
    }

    #[test]
    fn plain() {
        let keys = press(&["ka", "ca", "ca", "K", "k\u{F016}", "k\u{F016}'", "c\"", "K\u{F016}", "K", "k\u{F00E}", "c\u{F00E}"]);
        assert_eq!(keys, [(0, c('a'), 0), (0, c('a'), 0), (0, c('"'), 0), (0xFF52, 0, 0)]);
    }

    #[test]
    fn control() {
        let keys = press(&["k\u{F017}", "k\u{F017}x", "c\u{18}", "c\u{18}", "K\u{F017}", "k\u{F017}h", "c\u{8}", "K", "k\u{8}", "c\u{8}"]);
        assert_eq!(keys, [(0, c('x'), CONTROL), (0, c('x'), CONTROL), (0, c('h'), CONTROL), (0xFF08, 0, 0)]);
        // No character comes for this one.
        let keys = press(&["k\u{F017}", "k\u{F017}/", "K\u{F017}", "K", "ka", "ca"]);
        assert_eq!(keys, [(0, c('/'), CONTROL), (0, c('a'), 0)]);
    }

    #[test]
    fn meta_and_what_kbdfs_eats_after_it() {
        // kbdfs takes f and i for the ligature of both.
        let keys = press(&["k\u{F015}", "k\u{F015}f", "K\u{F015}", "K", "ki", "c\u{FB01}", "K", "kn", "cn", "cn", "K", "ke", "ce"]);
        assert_eq!(keys, [(0, c('f'), ALT), (0, c('i'), 0), (0, c('n'), 0), (0, c('n'), 0), (0, c('e'), 0)]);
        // And nothing at all comes of some others.
        let keys = press(&["k\u{F015}", "k\u{F015}q", "K\u{F015}", "K", "kz", "K", "k\u{F016}", "k\u{F016}f", "cF"]);
        assert_eq!(keys, [(0, c('q'), ALT), (0, c('z'), 0), (0, c('F'), 0)]);
    }

    #[test]
    fn meta_with_shift() {
        let keys = press(&["k\u{F015}", "k\u{F015}\u{F016}", "k\u{F015}\u{F016}'"]);
        assert_eq!(keys, [(0, c('"'), ALT)]);
    }

    #[test]
    fn composed() {
        let keys = press(&["k\u{F015}", "K", "k'", "K", "ke", "c\u{E9}", "K"]);
        assert_eq!(keys, [(0, 0xE9, 0)]);
    }
}
