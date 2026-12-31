/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

//! What the mouse and keyboard files say, as events. See rio(4) and kbdfs(8).

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// The mouse moved.
    Move,
    /// `button` was pressed or released.
    Press,
    Release,
    /// The wheel turned by `wheel` steps, down if positive.
    Wheel,
    /// `key` was pressed or repeats. `text` is the character, if it gives one.
    KeyDown,
    KeyUp,
    /// The window has the size `x`, `y` now.
    Resize,
    /// The window is gone.
    Close,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Event {
    pub kind: Kind,
    pub x: i32,
    pub y: i32,
    /// The buttons that are down: 1 left, 2 middle, 4 right.
    pub buttons: u32,
    pub button: u32,
    /// 2 for the second press of a double click, and so on.
    pub clicks: u32,
    pub wheel: i32,
    /// The key by the character on it, or one of the runes in keyboard.h.
    pub key: u32,
    pub text: u32,
    pub repeat: bool,
    pub modifiers: u32,
}

impl Event {
    pub fn new(kind: Kind) -> Event {
        Event {
            kind,
            x: 0,
            y: 0,
            buttons: 0,
            button: 0,
            clicks: 0,
            wheel: 0,
            key: 0,
            text: 0,
            repeat: false,
            modifiers: 0,
        }
    }
}

pub const SHIFT: u32 = 1;
pub const CONTROL: u32 = 2;
pub const ALT: u32 = 4;

const KEY_ALT: u32 = 0xF015;
const KEY_SHIFT: u32 = 0xF016;
const KEY_CONTROL: u32 = 0xF017;
const KEY_ALTGR: u32 = 0xF867;

/// What the web calls the place of a key, for those with a character and as on an American keyboard.
/// Plan 9 has a map from places to characters, but tells programs only the characters.
pub fn code(key: u32) -> &'static str {
    const LETTERS: &str = "KeyAKeyBKeyCKeyDKeyEKeyFKeyGKeyHKeyIKeyJKeyKKeyLKeyMKeyNKeyOKeyPKeyQKeyRKeySKeyTKeyUKeyVKeyWKeyXKeyYKeyZ";
    const DIGITS: &str = "Digit0Digit1Digit2Digit3Digit4Digit5Digit6Digit7Digit8Digit9";
    let key = char::from_u32(key).unwrap_or('\0').to_ascii_lowercase();
    match key {
        'a'..='z' => &LETTERS[(key as usize - 'a' as usize) * 4..][..4],
        '0'..='9' => &DIGITS[(key as usize - '0' as usize) * 6..][..6],
        ' ' => "Space",
        '-' => "Minus",
        '=' => "Equal",
        '[' => "BracketLeft",
        ']' => "BracketRight",
        '\\' => "Backslash",
        ';' => "Semicolon",
        '\'' => "Quote",
        '`' => "Backquote",
        ',' => "Comma",
        '.' => "Period",
        '/' => "Slash",
        _ => "",
    }
}

fn modifier(key: u32) -> u32 {
    match key {
        KEY_SHIFT => SHIFT,
        KEY_CONTROL => CONTROL,
        KEY_ALT => ALT,
        _ => 0,
    }
}

const DOUBLE_CLICK_MSEC: u32 = 500;
const DOUBLE_CLICK_DISTANCE: i32 = 4;
const WHEEL_UP: u32 = 8;
const WHEEL_DOWN: u32 = 16;

#[derive(Default)]
pub struct Mouse {
    buttons: u32,
    at: (i32, i32),
    /// The last press: its button, place, time and count.
    press: (u32, (i32, i32), u32, u32),
}

impl Mouse {
    pub fn update(&mut self, x: i32, y: i32, buttons: u32, msec: u32, mut to: impl FnMut(Event)) {
        let event = |kind, buttons| Event { x, y, buttons, ..Event::new(kind) };
        if (x, y) != self.at {
            self.at = (x, y);
            to(event(Kind::Move, self.buttons));
        }
        for (bit, wheel) in [(WHEEL_UP, -1), (WHEEL_DOWN, 1)] {
            if buttons & bit != 0 {
                to(Event { wheel, ..event(Kind::Wheel, self.buttons) });
            }
        }
        for button in [1, 2, 4] {
            if (self.buttons ^ buttons) & button == 0 {
                continue;
            }
            self.buttons ^= button;
            let down = buttons & button != 0;
            if down {
                let (last, (last_x, last_y), time, count) = self.press;
                let again = last == button
                    && msec.wrapping_sub(time) <= DOUBLE_CLICK_MSEC
                    && (x - last_x).abs() <= DOUBLE_CLICK_DISTANCE
                    && (y - last_y).abs() <= DOUBLE_CLICK_DISTANCE;
                self.press = (button, (x, y), msec, if again { count + 1 } else { 1 });
            }
            let kind = if down { Kind::Press } else { Kind::Release };
            to(Event { button, clicks: self.press.3, ..event(kind, self.buttons) });
        }
    }
}

#[derive(Default)]
pub struct Keys {
    down: Vec<u32>,
    /// The key that was pressed last, until its first character came.
    new: Option<u32>,
    last: u32,
}

impl Keys {
    pub fn modifiers(&self) -> u32 {
        self.down.iter().fold(0, |all, &key| all | modifier(key))
    }

    /// Takes one message: 'k' or 'K' with all the keys that are down, or 'c' with a character.
    pub fn update(&mut self, message: &str, mut to: impl FnMut(Event)) {
        let mut runes = message.chars();
        let Some(what) = runes.next() else { return };
        let runes: Vec<u32> = runes.map(u32::from).collect();
        match what {
            'k' | 'K' => {
                let before = std::mem::replace(&mut self.down, runes);
                let modifiers = self.modifiers();
                for &key in before.iter().filter(|key| !self.down.contains(key)) {
                    to(Event { key, modifiers, ..Event::new(Kind::KeyUp) });
                }
                for &key in self.down.iter().filter(|key| !before.contains(key)) {
                    if modifier(key) != 0 {
                        to(Event { key, modifiers, ..Event::new(Kind::KeyDown) });
                    } else {
                        // Its character comes next.
                        self.new = Some(key);
                        self.last = key;
                    }
                }
            }
            'c' => {
                for text in runes {
                    if modifier(text) != 0 || text == KEY_ALTGR {
                        continue;
                    }
                    let repeat = self.new.take().is_none() && self.down.contains(&self.last);
                    // Characters without a key come from a serial line or a composed sequence.
                    let key = if self.down.contains(&self.last) { self.last } else { text };
                    let modifiers = self.modifiers();
                    to(Event { key, text, repeat, modifiers, ..Event::new(Kind::KeyDown) });
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places() {
        assert_eq!([code('z' as u32), code('A' as u32), code('9' as u32), code(0xE5)], ["KeyZ", "KeyA", "Digit9", ""]);
    }

    #[test]
    fn double_click_and_wheel() {
        let mut mouse = Mouse::default();
        let mut events = Vec::new();
        for (buttons, msec) in [(1, 10), (0, 20), (1, 100), (0, 110), (1, 900), (16, 901)] {
            mouse.update(5, 6, buttons, msec, |e| events.push((e.kind, e.clicks, e.wheel)));
        }
        use Kind::*;
        let expected = [
            (Move, 0, 0),
            (Press, 1, 0),
            (Release, 1, 0),
            (Press, 2, 0),
            (Release, 2, 0),
            (Press, 1, 0),
            (Wheel, 0, 1),
            (Release, 1, 0),
        ];
        assert_eq!(events, expected);
    }

    #[test]
    fn shifted_key() {
        let mut keys = Keys::default();
        let mut events = Vec::new();
        for m in ["k\u{F016}", "k\u{F016}a", "cA", "cA", "K\u{F016}", "K"] {
            keys.update(m, |e| events.push((e.kind, e.key, e.text, e.repeat, e.modifiers)));
        }
        let (a, big) = ('a' as u32, 'A' as u32);
        let expected = [
            (Kind::KeyDown, KEY_SHIFT, 0, false, SHIFT),
            (Kind::KeyDown, a, big, false, SHIFT),
            (Kind::KeyDown, a, big, true, SHIFT),
            (Kind::KeyUp, a, 0, false, SHIFT),
            (Kind::KeyUp, KEY_SHIFT, 0, false, 0),
        ];
        assert_eq!(events, expected);
    }
}
