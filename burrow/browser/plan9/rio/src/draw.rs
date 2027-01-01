/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

//! The window's picture, by the messages of draw(3).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::FileExt;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, width: i32, height: i32) -> Rect {
        Rect { x, y, width, height }
    }

    pub fn right(&self) -> i32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.height
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }

    /// The common part, if there is one.
    pub fn and(&self, other: &Rect) -> Option<Rect> {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let width = self.right().min(other.right()) - x;
        let height = self.bottom().min(other.bottom()) - y;
        (width > 0 && height > 0).then_some(Rect { x, y, width, height })
    }
}

// The numbers of our images.
const WINDOW: u32 = 1;
const BACK: u32 = 2;
const OPAQUE: u32 = 3;

const X8R8G8B8: u32 = 0x68081828;
const GREY1: u32 = 0x31;
pub const WHITE: u32 = 0xFFFF_FFFF;

/// Rio draws the border inside of the window's image.
const BORDER: i32 = 4;
const MAX_LOAD: usize = 60000;
/// The control file gives 12 numbers of 12 characters.
const INFO: usize = 12 * 12;

fn put(to: &mut Vec<u8>, value: u32) {
    to.extend_from_slice(&value.to_le_bytes());
}

fn put_rect(to: &mut Vec<u8>, r: &Rect) {
    for value in [r.x, r.y, r.right(), r.bottom()] {
        put(to, value as u32);
    }
}

fn allocate(image: u32, channels: u32, repeat: bool, rect: &Rect, clip: &Rect) -> Vec<u8> {
    let mut m = vec![b'b'];
    put(&mut m, image);
    put(&mut m, 0); // no screen
    m.push(0); // refresh
    put(&mut m, channels);
    m.push(repeat as u8);
    put_rect(&mut m, rect);
    put_rect(&mut m, clip);
    put(&mut m, WHITE);
    m
}

fn numbers(info: &[u8]) -> Vec<i32> {
    String::from_utf8_lossy(info)
        .split_whitespace()
        .map(|word| word.parse().unwrap_or(0))
        .collect()
}

pub struct Canvas {
    control: File,
    data: File,
    attached: bool,
    /// Where our part of the window is on the screen.
    pub place: Rect,
    /// Blue, green, red and an unused byte for each pixel.
    pub pixels: Vec<u32>,
    message: Vec<u8>,
}

impl Canvas {
    pub fn open() -> io::Result<Canvas> {
        let mut control = OpenOptions::new().read(true).write(true).open("/dev/draw/new")?;
        let mut info = [0; INFO];
        let n = control.read(&mut info)?;
        let client = numbers(&info[..n]).first().copied().unwrap_or(0);
        let data =
            OpenOptions::new().read(true).write(true).open(format!("/dev/draw/{client}/data"))?;
        let mut canvas = Canvas {
            control,
            data,
            attached: false,
            place: Rect::default(),
            pixels: Vec::new(),
            message: Vec::new(),
        };
        let everywhere = Rect::new(-0x3FFF_FFFF, -0x3FFF_FFFF, 0x7FFF_FFFE, 0x7FFF_FFFE);
        canvas.send(&allocate(OPAQUE, GREY1, true, &Rect::new(0, 0, 1, 1), &everywhere))?;
        canvas.attach()?;
        Ok(canvas)
    }

    /// One write is one message, or several whole ones.
    fn send(&mut self, message: &[u8]) -> io::Result<()> {
        self.data.write_all(message)
    }

    /// Finds the window's image, which is another one after each change of size.
    pub fn attach(&mut self) -> io::Result<()> {
        if std::mem::take(&mut self.attached) {
            for image in [WINDOW, BACK] {
                let mut m = vec![b'f'];
                put(&mut m, image);
                let _ = self.send(&m); // It may be gone already.
            }
        }
        let name = fs::read("/dev/winname")?;
        let length = u8::try_from(name.len()).map_err(|_| io::ErrorKind::InvalidData)?;
        let mut m = vec![b'n'];
        put(&mut m, WINDOW);
        m.push(length);
        m.extend_from_slice(&name);
        self.send(&m)?;

        let mut info = [0; INFO];
        let n = self.control.read_at(&mut info, 0)?;
        let info = numbers(&info[..n]);
        let &[left, top, right, bottom] = info.get(4..8).ok_or(io::ErrorKind::InvalidData)? else {
            unreachable!()
        };
        self.place = Rect::new(
            left + BORDER,
            top + BORDER,
            (right - left - 2 * BORDER).max(1),
            (bottom - top - 2 * BORDER).max(1),
        );
        let all = self.all();
        self.send(&allocate(BACK, X8R8G8B8, false, &all, &all))?;
        self.pixels = vec![WHITE; all.width as usize * all.height as usize];
        self.attached = true;
        Ok(())
    }

    pub fn all(&self) -> Rect {
        Rect::new(0, 0, self.place.width, self.place.height)
    }

    /// The pixels from `x` to the end of the row.
    pub fn row(&mut self, x: i32, y: i32) -> &mut [u32] {
        let width = self.place.width as usize;
        let start = y as usize * width;
        &mut self.pixels[start + x as usize..start + width]
    }

    /// Puts a part of the pixels, which must be inside of the window, on the screen.
    pub fn show(&mut self, r: &Rect) -> io::Result<()> {
        if !self.attached {
            return Ok(());
        }
        let mut m = std::mem::take(&mut self.message);
        let lines = (MAX_LOAD / (r.width as usize * 4)).max(1) as i32;
        let mut y = r.y;
        while y < r.bottom() {
            let part = Rect::new(r.x, y, r.width, lines.min(r.bottom() - y));
            m.clear();
            m.push(b'y');
            put(&mut m, BACK);
            put_rect(&mut m, &part);
            for line in y..part.bottom() {
                for pixel in &self.row(r.x, line)[..r.width as usize] {
                    m.extend_from_slice(&pixel.to_le_bytes());
                }
            }
            self.send(&m)?;
            y = part.bottom();
        }
        m.clear();
        m.push(b'd');
        for image in [WINDOW, BACK, OPAQUE] {
            put(&mut m, image);
        }
        put_rect(&mut m, &Rect { x: r.x + self.place.x, y: r.y + self.place.y, ..*r });
        for value in [r.x, r.y, 0, 0] {
            put(&mut m, value as u32);
        }
        m.push(b'v');
        let result = self.send(&m);
        self.message = m;
        result
    }
}
