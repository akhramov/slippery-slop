// Part of emacs9, GNU Emacs for 9front.
// Copyright (C) 2027 Artem Khramov
// SPDX-License-Identifier: GPL-3.0-or-later

//! Emacs' pictures, as Haiku's BBitmap.

use std::ffi::{c_int, c_void};
use std::ptr::null_mut;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// One bit for each pixel.
    Mono,
    /// Blue, green, red, and a byte that says nothing.
    Rgb,
    /// Alpha in that byte. The colours are not multiplied by it.
    Rgba,
}

pub struct Bitmap {
    pub width: i32,
    pub height: i32,
    /// Bytes in a row.
    stride: usize,
    pub kind: Kind,
    /// Words, because Emacs takes them as such.
    data: Vec<u32>,
}

impl Bitmap {
    fn new(width: i32, height: i32, kind: Kind) -> Bitmap {
        let words = if kind == Kind::Mono { (width as usize).div_ceil(32) } else { width as usize };
        Bitmap { width, height, stride: words * 4, kind, data: vec![0; words * height as usize] }
    }

    fn word(&self, x: i32, y: i32) -> u32 {
        self.data[y as usize * self.stride / 4 + x as usize]
    }

    /// As haiku_put_pixel has it.
    pub fn bit(&self, x: i32, y: i32) -> bool {
        self.word(x / 32, y) >> (x % 32) & 1 != 0
    }

    /// As BBitmap_import_fringe_bitmap has it, which is how Haiku does.
    pub fn fringe_bit(&self, x: i32, y: i32) -> bool {
        self.word(x / 32, y) >> (x % 32 ^ 7) & 1 != 0
    }

    /// The colour, with alpha.
    pub fn pixel(&self, x: i32, y: i32) -> u32 {
        match self.kind {
            Kind::Mono if self.bit(x, y) => 0xFF00_0000,
            Kind::Mono => 0xFFFF_FFFF,
            Kind::Rgb => self.word(x, y) | 0xFF00_0000,
            Kind::Rgba => self.word(x, y),
        }
    }

    pub fn line(&mut self, from: (i32, i32), to: (i32, i32), color: u32) {
        let steps = (to.0 - from.0).abs().max((to.1 - from.1).abs()).max(1);
        for i in 0..=steps {
            let (x, y) = (from.0 + (to.0 - from.0) * i / steps, from.1 + (to.1 - from.1) * i / steps);
            if self.kind != Kind::Mono && x >= 0 && y >= 0 && x < self.width && y < self.height {
                self.data[y as usize * self.stride / 4 + x as usize] = color | 0xFF00_0000;
            }
        }
    }
}

/// # Safety
/// It comes from BBitmap_new.
pub unsafe fn bitmap<'a>(it: *mut c_void) -> &'a mut Bitmap {
    &mut *it.cast()
}

#[no_mangle]
pub extern "C" fn BBitmap_new(width: c_int, height: c_int, mono: c_int) -> *mut c_void {
    if width <= 0 || height <= 0 {
        return null_mut();
    }
    let kind = if mono != 0 { Kind::Mono } else { Kind::Rgb };
    Box::into_raw(Box::new(Bitmap::new(width, height, kind))).cast()
}

/// # Safety
/// These all take what BBitmap_new gave, and places that can be written to.
#[no_mangle]
pub unsafe extern "C" fn BBitmap_free(it: *mut c_void) {
    drop(Box::<Bitmap>::from_raw(it.cast()));
}

#[no_mangle]
pub unsafe extern "C" fn BBitmap_data(it: *mut c_void) -> *mut c_void {
    bitmap(it).data.as_mut_ptr().cast()
}

#[no_mangle]
pub unsafe extern "C" fn BBitmap_bytes_length(it: *mut c_void) -> usize {
    bitmap(it).data.len() * 4
}

#[no_mangle]
pub unsafe extern "C" fn BBitmap_dimensions(
    it: *mut c_void,
    left: *mut c_int,
    top: *mut c_int,
    right: *mut c_int,
    bottom: *mut c_int,
    stride: *mut i32,
    mono: *mut c_int,
) {
    let it = bitmap(it);
    (*left, *top) = (0, 0);
    (*right, *bottom) = (it.width - 1, it.height - 1);
    *stride = it.stride as i32;
    *mono = (it.kind == Kind::Mono) as c_int;
}

/// Makes another one that has alpha. Returns -1 if this one does.
#[no_mangle]
pub unsafe extern "C" fn BBitmap_convert(it: *mut c_void, to: *mut *mut c_void) -> c_int {
    let it = bitmap(it);
    if it.kind == Kind::Rgba {
        return -1;
    }
    let mut new = Bitmap::new(it.width, it.height, Kind::Rgba);
    for y in 0..it.height {
        for x in 0..it.width {
            new.data[(y * it.width + x) as usize] = it.pixel(x, y);
        }
    }
    *to = Box::into_raw(Box::new(new)).cast();
    1
}

#[no_mangle]
pub unsafe extern "C" fn BBitmap_import_fringe_bitmap(it: *mut c_void, bits: *const u16, width: c_int, height: c_int) {
    let it = bitmap(it);
    for y in 0..height as usize {
        let row = bits.add(y).read();
        it.data[y * it.stride / 4] = (if width <= 8 { row & 0xFF } else { row.swap_bytes() }) as u32;
    }
}

#[no_mangle]
pub unsafe extern "C" fn be_draw_cross_on_pixmap(it: *mut c_void, x: c_int, y: c_int, width: c_int, height: c_int, color: u32) {
    let (right, bottom) = (x + width - 1, y + height - 1);
    bitmap(it).line((x, y), (right, bottom), color);
    bitmap(it).line((x, bottom), (right, y), color);
}
