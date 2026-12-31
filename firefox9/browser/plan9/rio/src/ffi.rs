/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

//! The same for C++. All layers come from `rio_layer_new` and are valid until `rio_layer_free`.

use crate::choose::{self, Mode};
use crate::{input::Event, Display, Layer, Rect};
use std::sync::Arc;

/// Runs `f` with the layer, whose reference stays with the caller.
unsafe fn with<T>(layer: *const Layer, f: impl FnOnce(&Arc<Layer>) -> T) -> T {
    let layer = std::mem::ManuallyDrop::new(Arc::from_raw(layer));
    f(&layer)
}

fn display() -> &'static Display {
    Display::get().expect("rio_open was not called or failed")
}

#[no_mangle]
pub extern "C" fn rio_open() -> bool {
    Display::get().is_some()
}

#[no_mangle]
pub extern "C" fn rio_size() -> Rect {
    let (width, height) = display().size();
    Rect::new(0, 0, width, height)
}

#[no_mangle]
pub extern "C" fn rio_listen(to: extern "C" fn(&Event)) {
    display().listen(move |event| to(&event));
}

#[no_mangle]
pub extern "C" fn rio_layer_new() -> *const Layer {
    Arc::into_raw(Arc::new(Layer::default()))
}

#[no_mangle]
pub unsafe extern "C" fn rio_layer_free(layer: *const Layer) {
    display().remove(&Arc::from_raw(layer));
}

#[no_mangle]
pub unsafe extern "C" fn rio_layer_raise(layer: *const Layer) {
    with(layer, |layer| display().raise(layer));
}

#[no_mangle]
pub unsafe extern "C" fn rio_layer_place(
    layer: *const Layer,
    rect: Rect,
    visible: bool,
    opaque: bool,
) {
    with(layer, |layer| display().place(layer, rect, visible, opaque));
}

/// The pixels stay valid until the next call with another size. Only one thread may draw.
#[no_mangle]
pub unsafe extern "C" fn rio_layer_begin(layer: *const Layer, width: i32, height: i32) -> *mut u32 {
    let mut pixels = std::ptr::null_mut();
    with(layer, |layer| layer.draw(width, height, |data| pixels = data.as_mut_ptr()));
    pixels
}

#[no_mangle]
pub unsafe extern "C" fn rio_layer_end(layer: *const Layer, parts: *const Rect, count: usize) {
    let parts = if count == 0 { &[] } else { std::slice::from_raw_parts(parts, count) };
    with(layer, |layer| display().update(layer, parts));
}

/// The top layer at this place, or null. It is only for comparing.
#[no_mangle]
pub extern "C" fn rio_layer_at(x: i32, y: i32) -> *const Layer {
    display().at(x, y).map_or(std::ptr::null(), |layer| Arc::as_ptr(&layer))
}

#[no_mangle]
pub unsafe extern "C" fn rio_set_title(text: *const u8, length: usize) {
    if length > 0 {
        crate::set_title(&String::from_utf8_lossy(std::slice::from_raw_parts(text, length)));
    }
}

#[no_mangle]
pub unsafe extern "C" fn rio_set_cursor(cursor: *const [u8; 72]) {
    display().set_cursor(cursor.as_ref());
}

/// Calls `to` with the text in UTF-8.
#[no_mangle]
pub unsafe extern "C" fn rio_read_snarf(
    to: extern "C" fn(*mut std::ffi::c_void, *const u8, usize),
    data: *mut std::ffi::c_void,
) {
    let text = crate::read_snarf();
    to(data, text.as_ptr(), text.len());
}

#[no_mangle]
pub unsafe extern "C" fn rio_write_snarf(text: *const u8, length: usize) {
    if length > 0 {
        crate::write_snarf(std::slice::from_raw_parts(text, length));
    }
}

/// Not ended by a zero.
#[no_mangle]
pub unsafe extern "C" fn rio_key_code(key: u32, length: *mut usize) -> *const u8 {
    let name = crate::input::code(key);
    *length = name.len();
    name.as_ptr()
}

type Text = extern "C" fn(*mut std::ffi::c_void, *const u8, usize);

unsafe fn string<'a>(text: *const u8, length: usize) -> std::borrow::Cow<'a, str> {
    if length == 0 {
        return "".into();
    }
    String::from_utf8_lossy(std::slice::from_raw_parts(text, length))
}

/// Calls `to` with what the question for a file begins with.
#[no_mangle]
pub unsafe extern "C" fn rio_choose_suggestion(
    mode: Mode,
    folder: *const u8,
    folder_length: usize,
    name: *const u8,
    name_length: usize,
    to: Text,
    data: *mut std::ffi::c_void,
) {
    let text = choose::suggestion(mode, &string(folder, folder_length), &string(name, name_length));
    to(data, text.as_ptr(), text.len());
}

/// Returns what is wrong with the answer. If nothing is, calls `to` with the path.
#[no_mangle]
pub unsafe extern "C" fn rio_choose(
    mode: Mode,
    folder: *const u8,
    folder_length: usize,
    answer: *const u8,
    answer_length: usize,
    exists: &mut bool,
    to: Text,
    data: *mut std::ffi::c_void,
) -> *const std::ffi::c_char {
    match choose::choose(mode, &string(folder, folder_length), &string(answer, answer_length)) {
        Ok((path, is_there)) => {
            *exists = is_there;
            let path = path.as_os_str().as_encoded_bytes();
            to(data, path.as_ptr(), path.len());
            std::ptr::null()
        }
        Err(wrong) => wrong.as_ptr(),
    }
}
