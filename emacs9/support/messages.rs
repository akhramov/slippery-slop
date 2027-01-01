// Part of emacs9, GNU Emacs for 9front.
// Copyright (C) 2027 Artem Khramov
// SPDX-License-Identifier: GPL-3.0-or-later

//! Haiku's messages, which are what Emacs puts into clipboards, and the clipboards. One of them is
//! rio's snarf buffer.

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::ptr::{null, null_mut};
use std::sync::{Mutex, MutexGuard, PoisonError};

const TEXT: &CStr = c"text/plain";
/// The type of text with a name from MIME, as the number that Haiku makes of it.
const MIME: i32 = i32::from_be_bytes(*b"MIME");
const MESSAGE: i32 = i32::from_be_bytes(*b"MSGG");
const FILE: i32 = i32::from_be_bytes(*b"RREF");
const POINT: i32 = i32::from_be_bytes(*b"BPNT");

/// Which of them is rio's. The others are only Emacs' own.
const SNARF: u32 = 2;

#[derive(Clone)]
enum Value {
    Data(Vec<u8>),
    Message(Message),
}

#[derive(Clone)]
struct Field {
    name: CString,
    kind: i32,
    values: Vec<Value>,
}

#[derive(Clone, Default)]
struct Message {
    what: u32,
    fields: Vec<Field>,
}

impl Message {
    fn add(&mut self, name: &CStr, kind: i32, value: Value) {
        match self.fields.iter_mut().find(|field| &*field.name == name && field.kind == kind) {
            Some(field) => field.values.push(value),
            None => self.fields.push(Field { name: name.into(), kind, values: vec![value] }),
        }
    }

    fn get(&self, name: &CStr, index: i32) -> Option<&Value> {
        self.fields.iter().find(|field| &*field.name == name)?.values.get(index as usize)
    }

    fn data(&self, name: &CStr, index: i32) -> Option<&[u8]> {
        match self.get(name, index)? {
            Value::Data(data) => Some(data),
            Value::Message(_) => None,
        }
    }
}

struct Clipboard {
    message: Message,
    /// How often it was written to, by us or others, and when we did it last.
    count: i64,
    ours: Option<i64>,
}

const EMPTY: Clipboard =
    Clipboard { message: Message { what: 0, fields: Vec::new() }, count: 0, ours: None };
static CLIPBOARDS: Mutex<[Clipboard; 3]> = Mutex::new([EMPTY; 3]);

fn clipboards() -> MutexGuard<'static, [Clipboard; 3]> {
    CLIPBOARDS.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Clipboard {
    /// Takes what others have put into rio's.
    fn refresh(&mut self, which: u32) {
        if which != SNARF {
            return;
        }
        let text = rio::read_snarf();
        if self.message.data(TEXT, 0).unwrap_or_default() != text {
            self.message = Message::default();
            if !text.is_empty() {
                self.message.add(TEXT, MIME, Value::Data(text));
            }
            self.count += 1;
            self.ours = None;
        }
    }

    fn written(&mut self, which: u32) {
        self.count += 1;
        self.ours = Some(self.count);
        if which == SNARF {
            rio::write_snarf(self.message.data(TEXT, 0).unwrap_or_default());
        }
    }
}

/// For free().
unsafe fn give(data: &[u8]) -> *mut c_char {
    extern "C" {
        fn malloc(size: usize) -> *mut c_void;
    }
    let to = malloc(data.len() + 1).cast::<u8>();
    if !to.is_null() {
        to.copy_from(data.as_ptr(), data.len());
        to.add(data.len()).write(0);
    }
    to.cast()
}

unsafe fn message<'a>(it: *mut c_void) -> &'a mut Message {
    &mut *it.cast()
}

#[no_mangle]
pub extern "C" fn be_clipboard_init() {}

/// # Safety
/// The messages are from be_create_simple_message, and the rest is as haikuselect.h says, for all of
/// these.
#[no_mangle]
pub unsafe extern "C" fn be_find_clipboard_data(which: u32, kind: *const c_char, length: *mut isize) -> *mut c_char {
    let clipboard = &mut clipboards()[which as usize];
    clipboard.refresh(which);
    let data = clipboard.message.data(CStr::from_ptr(kind), 0);
    if !length.is_null() {
        *length = data.map_or(0, |data| data.len() as isize);
    }
    data.map_or(null_mut(), |data| give(data))
}

#[no_mangle]
pub unsafe extern "C" fn be_set_clipboard_data(
    which: u32,
    kind: *const c_char,
    data: *const c_char,
    length: isize,
    clear: bool,
) {
    let clipboard = &mut clipboards()[which as usize];
    if clear {
        clipboard.message = Message::default();
    }
    if !data.is_null() {
        let data = std::slice::from_raw_parts(data.cast(), length as usize).to_vec();
        clipboard.message.add(CStr::from_ptr(kind), MIME, Value::Data(data));
    }
    clipboard.written(which);
}

#[no_mangle]
pub extern "C" fn be_clipboard_owner_p(which: u32) -> bool {
    let clipboard = &mut clipboards()[which as usize];
    clipboard.refresh(which);
    clipboard.ours == Some(clipboard.count)
}

/// Comes before be_unlock_clipboard, which counts itself.
#[no_mangle]
pub extern "C" fn be_update_clipboard_count(_: u32) {}

#[no_mangle]
pub extern "C" fn be_get_clipboard_count(which: u32) -> i64 {
    let clipboard = &mut clipboards()[which as usize];
    clipboard.refresh(which);
    clipboard.count
}

/// Nobody tells when rio's buffer changes, so there is nothing to handle.
#[no_mangle]
pub extern "C" fn be_handle_clipboard_changed_message() {}

#[no_mangle]
pub extern "C" fn be_start_watching_selection(_: u32) {}

#[no_mangle]
pub extern "C" fn be_selection_outdated_p(which: u32, count: i64) -> bool {
    clipboards()[which as usize].count > count
}

/// Only Emacs' main thread uses the message, until it unlocks it.
#[no_mangle]
pub unsafe extern "C" fn be_lock_clipboard_message(which: u32, to: *mut *mut c_void, clear: bool) -> c_int {
    let clipboard = &mut clipboards()[which as usize];
    if clear {
        clipboard.message = Message::default();
    } else {
        clipboard.refresh(which);
    }
    *to = (&raw mut clipboard.message).cast();
    0
}

#[no_mangle]
pub extern "C" fn be_unlock_clipboard(which: u32, discard: bool) {
    if !discard {
        clipboards()[which as usize].written(which);
    }
}

#[no_mangle]
pub extern "C" fn be_create_simple_message() -> *mut c_void {
    Box::into_raw(Box::new(Message::default())).cast()
}

#[no_mangle]
pub unsafe extern "C" fn BMessage_delete(it: *mut c_void) {
    drop(Box::<Message>::from_raw(it.cast()));
}

#[no_mangle]
pub unsafe extern "C" fn be_get_message_type(it: *mut c_void) -> u32 {
    message(it).what
}

#[no_mangle]
pub unsafe extern "C" fn be_set_message_type(it: *mut c_void, what: u32) {
    message(it).what = what;
}

/// Describes a field, or returns 1 after the last one.
#[no_mangle]
pub unsafe extern "C" fn be_enum_message(
    it: *mut c_void,
    kind: *mut i32,
    index: i32,
    count: *mut i32,
    name: *mut *const c_char,
) -> c_int {
    let Some(field) = message(it).fields.get(index as usize) else { return 1 };
    *kind = field.kind;
    *count = field.values.len() as i32;
    *name = field.name.as_ptr();
    0
}

#[no_mangle]
pub unsafe extern "C" fn be_get_message_data(
    it: *mut c_void,
    name: *const c_char,
    _: i32,
    index: i32,
    to: *mut *const c_void,
    length: *mut isize,
) -> c_int {
    let Some(data) = message(it).data(CStr::from_ptr(name), index) else { return 1 };
    *to = data.as_ptr().cast();
    *length = data.len() as isize;
    0
}

#[no_mangle]
pub unsafe extern "C" fn be_get_refs_data(it: *mut c_void, name: *const c_char, index: i32, to: *mut *mut c_char) -> c_int {
    let Some(data) = message(it).data(CStr::from_ptr(name), index) else { return 1 };
    *to = give(data);
    0
}

#[no_mangle]
pub unsafe extern "C" fn be_get_point_data(it: *mut c_void, name: *const c_char, index: i32, x: *mut f32, y: *mut f32) -> c_int {
    let Some(&[a, b, c, d, e, f, g, h]) = message(it).data(CStr::from_ptr(name), index) else { return 1 };
    *x = f32::from_le_bytes([a, b, c, d]);
    *y = f32::from_le_bytes([e, f, g, h]);
    0
}

/// A copy, for BMessage_delete.
#[no_mangle]
pub unsafe extern "C" fn be_get_message_message(it: *mut c_void, name: *const c_char, index: i32) -> *mut c_void {
    match message(it).get(CStr::from_ptr(name), index) {
        Some(Value::Message(inner)) => Box::into_raw(Box::new(inner.clone())).cast(),
        _ => null_mut(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn be_add_message_data(
    it: *mut c_void,
    name: *const c_char,
    kind: i32,
    data: *const c_void,
    length: isize,
) -> c_int {
    let data = std::slice::from_raw_parts(data.cast(), length as usize).to_vec();
    message(it).add(CStr::from_ptr(name), kind, Value::Data(data));
    0
}

#[no_mangle]
pub unsafe extern "C" fn be_add_refs_data(it: *mut c_void, name: *const c_char, path: *const c_char) -> c_int {
    let path = CStr::from_ptr(path).to_bytes().to_vec();
    message(it).add(CStr::from_ptr(name), FILE, Value::Data(path));
    0
}

#[no_mangle]
pub unsafe extern "C" fn be_add_point_data(it: *mut c_void, name: *const c_char, x: f32, y: f32) -> c_int {
    let data = [x.to_le_bytes(), y.to_le_bytes()].concat();
    message(it).add(CStr::from_ptr(name), POINT, Value::Data(data));
    0
}

#[no_mangle]
pub unsafe extern "C" fn be_add_message_message(it: *mut c_void, name: *const c_char, inner: *mut c_void) -> c_int {
    let inner = message(inner).clone();
    message(it).add(CStr::from_ptr(name), MESSAGE, Value::Message(inner));
    0
}

// Programs on Plan 9 have no messages for each other, and no notifications.

#[no_mangle]
pub extern "C" fn be_display_notification(
    _: *const c_char,
    _: *const c_char,
    _: i64,
    _: c_int,
    _: *const c_char,
) -> i64 {
    0
}

#[no_mangle]
pub extern "C" fn be_send_message(_: *const c_char, _: *mut c_void) {}

#[no_mangle]
pub extern "C" fn be_write_node_message(_: *const c_char, _: *const c_char, _: *mut c_void) -> i32 {
    -1
}

#[no_mangle]
pub extern "C" fn be_roster_launch(
    _: *const c_char,
    _: *const c_char,
    _: *mut *mut c_char,
    _: isize,
    _: *mut c_void,
    _: *mut i32,
) -> i32 {
    -1
}

#[no_mangle]
pub extern "C" fn be_find_setting(_: *const c_char) -> *const c_char {
    null()
}
