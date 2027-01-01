/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

//! The rio window that Firefox was started in. All of Firefox's windows and menus are layers in it,
//! because rio has no windows without a border that a program could put next to its own.
//!
//! This knows nothing of Gecko, so that it can be tested alone. `rio.h` has the C declarations.

mod choose;
mod draw;
mod ffi;
mod input;

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;

pub use draw::Rect;
use draw::{Canvas, WHITE};
pub use input::{Event, Kind};
use input::{Keys, Mouse};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Pixels of 4 bytes: blue, green, red and alpha, multiplied by it.
#[derive(Default)]
struct Pixels {
    width: i32,
    height: i32,
    data: Vec<u32>,
}

impl Pixels {
    fn row(&self, x: i32, y: i32) -> &[u32] {
        let (width, start) = (self.width as usize, y as usize * self.width as usize);
        &self.data[start + x as usize..start + width]
    }
}

#[derive(Default)]
struct Shown {
    rect: Rect,
    visible: bool,
    opaque: bool,
    front: Pixels,
}

impl Shown {
    /// The part of the area that this layer has pixels for.
    fn part(&self, area: &Rect) -> Option<Rect> {
        let Rect { x, y, width, height } = self.rect;
        let size = (width.min(self.front.width), height.min(self.front.height));
        area.and(&Rect::new(x, y, size.0, size.1)).filter(|_| self.visible)
    }
}

#[derive(Default)]
pub struct Layer {
    /// What the drawing thread is working on. Locked before the display's canvas.
    back: Mutex<Pixels>,
    shown: Mutex<Shown>,
}

struct Screen {
    canvas: Canvas,
    /// From the bottom to the top.
    layers: Vec<Arc<Layer>>,
}

/// Puts a translucent row over another one.
fn blend(to: &mut [u32], from: &[u32]) {
    for (to, &from) in to.iter_mut().zip(from) {
        let rest = 255 - (from >> 24);
        if rest == 0 {
            *to = from;
        } else if rest < 255 {
            // Two channels at a time, divided by 255.
            let mut both = [*to & 0xFF00FF, *to >> 8 & 0xFF];
            for channels in &mut both {
                let product = *channels * rest + 0x800080;
                *channels = (product + (product >> 8 & 0xFF00FF)) >> 8 & 0xFF00FF;
            }
            *to = from.wrapping_add(both[0] | (both[1] & 0xFF) << 8);
        }
    }
}

impl Screen {
    /// Puts the layers together and shows the area.
    fn compose(&mut self, area: &Rect) {
        let Some(area) = area.and(&self.canvas.all()) else { return };
        // What an opaque layer covers completely need not be drawn.
        let first = self.layers.iter().rposition(|layer| {
            let shown = lock(&layer.shown);
            shown.opaque && shown.part(&area) == Some(area)
        });
        if first.is_none() {
            for y in area.y..area.bottom() {
                self.canvas.row(area.x, y)[..area.width as usize].fill(WHITE);
            }
        }
        for layer in &self.layers[first.unwrap_or(0)..] {
            let shown = lock(&layer.shown);
            let Some(part) = shown.part(&area) else { continue };
            for y in part.y..part.bottom() {
                let from = shown.front.row(part.x - shown.rect.x, y - shown.rect.y);
                let from = &from[..part.width as usize];
                let to = &mut self.canvas.row(part.x, y)[..part.width as usize];
                if shown.opaque {
                    to.copy_from_slice(from);
                } else {
                    blend(to, from);
                }
            }
        }
        // This fails when the window has just been resized. All is drawn again as soon as the mouse
        // file tells about that.
        let _ = self.canvas.show(&area);
    }
}

pub struct Display {
    screen: Mutex<Screen>,
    /// Rio shows our cursor for as long as the file is open.
    cursor: Mutex<Option<File>>,
}

impl Display {
    /// The display, or nothing if the program does not run in a window.
    pub fn get() -> Option<&'static Display> {
        static DISPLAY: OnceLock<Option<Display>> = OnceLock::new();
        let open = || {
            let canvas = Canvas::open().ok()?;
            let screen = Mutex::new(Screen { canvas, layers: Vec::new() });
            Some(Display { screen, cursor: Mutex::new(None) })
        };
        DISPLAY.get_or_init(open).as_ref()
    }

    pub fn size(&self) -> (i32, i32) {
        let place = lock(&self.screen).canvas.place;
        (place.width, place.height)
    }

    /// Starts to read the mouse and the keyboard. The events come on two threads.
    pub fn listen(&'static self, to: impl Fn(Event) + Clone + Send + 'static) {
        let keys = Arc::new(Mutex::new(Keys::default()));
        let (mouse_to, mouse_keys) = (to.clone(), keys.clone());
        thread::spawn(move || {
            self.read_mouse(&mouse_keys, &mouse_to);
            mouse_to(Event::new(Kind::Close));
        });
        thread::spawn(move || read_keys(&keys, &to));
    }

    /// Only the mouse, for a program that reads the keyboard in its own way.
    pub fn listen_to_mouse(&'static self, to: impl Fn(Event) + Send + 'static) {
        thread::spawn(move || {
            self.read_mouse(&Mutex::new(Keys::default()), &to);
            to(Event::new(Kind::Close));
        });
    }

    fn read_mouse(&self, keys: &Mutex<Keys>, to: &impl Fn(Event)) -> Option<()> {
        let mut file = OpenOptions::new().read(true).write(true).open("/dev/mouse").ok()?;
        let mut mouse = Mouse::default();
        loop {
            let mut buffer = [0; 1 + 5 * 12];
            let n = file.read(&mut buffer).ok().filter(|&n| n > 0)?;
            let text = String::from_utf8_lossy(&buffer[1..n]);
            let mut numbers = text.split_whitespace().map(|n| n.parse::<i64>().unwrap_or(0));
            let mut next = || numbers.next().unwrap_or(0);
            let (x, y, buttons, msec) = (next() as i32, next() as i32, next() as u32, next() as u32);
            let place = {
                let mut screen = lock(&self.screen);
                if buffer[0] == b'r' {
                    let _ = screen.canvas.attach();
                    let all = screen.canvas.all();
                    screen.compose(&all);
                }
                screen.canvas.place
            };
            if buffer[0] == b'r' {
                to(Event { x: place.width, y: place.height, ..Event::new(Kind::Resize) });
            }
            let modifiers = lock(keys).modifiers();
            mouse.update(x - place.x, y - place.y, buttons, msec, |event| {
                to(Event { modifiers, ..event })
            });
        }
    }

    /// Puts the layer on top of the others, or moves it there.
    pub fn raise(&self, layer: &Arc<Layer>) {
        let mut screen = lock(&self.screen);
        screen.layers.retain(|other| !Arc::ptr_eq(other, layer));
        screen.layers.push(layer.clone());
        let rect = lock(&layer.shown).rect;
        screen.compose(&rect);
    }

    pub fn remove(&self, layer: &Arc<Layer>) {
        let mut screen = lock(&self.screen);
        screen.layers.retain(|other| !Arc::ptr_eq(other, layer));
        let rect = lock(&layer.shown).rect;
        screen.compose(&rect);
    }

    pub fn place(&self, layer: &Arc<Layer>, rect: Rect, visible: bool, opaque: bool) {
        let mut screen = lock(&self.screen);
        let old = {
            let mut shown = lock(&layer.shown);
            let old = (shown.rect, shown.visible, shown.opaque);
            (shown.rect, shown.visible, shown.opaque) = (rect, visible, opaque);
            old
        };
        if old == (rect, visible, opaque) {
            return;
        }
        if old.1 {
            screen.compose(&old.0);
        }
        if visible {
            screen.compose(&rect);
        }
    }

    /// The top layer at this place.
    pub fn at(&self, x: i32, y: i32) -> Option<Arc<Layer>> {
        let screen = lock(&self.screen);
        let hit = |layer: &&Arc<Layer>| {
            let shown = lock(&layer.shown);
            shown.visible && shown.rect.contains(x, y)
        };
        screen.layers.iter().rfind(hit).cloned()
    }

    /// Shows what was drawn to the layer in these parts of it.
    pub fn update(&self, layer: &Layer, parts: &[Rect]) {
        let back = lock(&layer.back);
        let mut screen = lock(&self.screen);
        let mut areas = Vec::new();
        {
            let mut guard = lock(&layer.shown);
            let shown = &mut *guard;
            let front = &mut shown.front;
            if (front.width, front.height) != (back.width, back.height) {
                (front.width, front.height) = (back.width, back.height);
                front.data.clone_from(&back.data);
                areas.push(shown.rect);
            } else {
                let all = Rect::new(0, 0, back.width, back.height);
                for part in parts.iter().filter_map(|part| part.and(&all)) {
                    for y in part.y..part.bottom() {
                        let start = y as usize * back.width as usize + part.x as usize;
                        let row = start..start + part.width as usize;
                        front.data[row.clone()].copy_from_slice(&back.data[row]);
                    }
                    let (x, y) = (part.x + shown.rect.x, part.y + shown.rect.y);
                    areas.extend(shown.rect.and(&Rect { x, y, ..part }));
                }
            }
            if !shown.visible {
                return;
            }
        }
        for area in &areas {
            screen.compose(area);
        }
    }

    /// A cursor in the format of cursor(6), or nothing for the usual arrow.
    pub fn set_cursor(&self, cursor: Option<&[u8; 72]>) {
        let mut file = lock(&self.cursor);
        if file.is_none() && cursor.is_some() {
            *file = OpenOptions::new().read(true).write(true).open("/dev/cursor").ok();
        }
        if let Some(file) = &mut *file {
            // Fewer bytes than a cursor has mean the arrow.
            let _ = file.write_all(cursor.map_or(&[0], |cursor| &cursor[..]));
        }
    }
}

impl Layer {
    /// Calls `draw` with the pixels, which are kept from one time to the next.
    pub fn draw(&self, width: i32, height: i32, draw: impl FnOnce(&mut [u32])) {
        let mut back = lock(&self.back);
        if (back.width, back.height) != (width, height) {
            let data = vec![0; width as usize * height as usize];
            *back = Pixels { width, height, data };
        }
        draw(&mut back.data);
    }
}

fn read_keys(keys: &Mutex<Keys>, to: &impl Fn(Event)) -> Option<()> {
    let mut file = File::open("/dev/kbd").ok()?;
    let mut buffer = [0; 4096];
    loop {
        let n = file.read(&mut buffer).ok().filter(|&n| n > 0)?;
        // One or more messages, each with a zero at its end.
        for message in buffer[..n].split(|&byte| byte == 0) {
            let mut events = Vec::new();
            lock(keys).update(&String::from_utf8_lossy(message), |event| events.push(event));
            events.into_iter().for_each(to);
        }
    }
}

pub fn set_title(title: &str) {
    let _ = fs::write("/dev/label", title);
}

pub fn read_snarf() -> Vec<u8> {
    fs::read("/dev/snarf").unwrap_or_default()
}

pub fn write_snarf(text: &[u8]) {
    let _ = fs::write("/dev/snarf", text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blending() {
        let mut to = [0xFF80_4020, 0xFF80_4020, 0xFFFF_FFFF, 0xFF00_0000];
        blend(&mut to, &[0, 0xFF01_0203, 0x8000_0080, 0x8010_2030]);
        assert_eq!(to[0], 0xFF80_4020);
        assert_eq!(to[1], 0xFF01_0203);
        assert_eq!(to[2] & 0xFF_FFFF, 0x7F_7FFF);
        assert_eq!(to[3] & 0xFF_FFFF, 0x10_2030);
    }
}
