// Part of emacs9, GNU Emacs for 9front.
// Copyright (C) 2027 Artem Khramov
// SPDX-License-Identifier: GPL-3.0-or-later

//! The users. Plan 9 tells a program only its own user's name, and everybody has a folder in /usr.

use std::ffi::{c_char, c_int, CStr, CString};
use std::fs;
use std::ptr::{null, null_mut};

/// As musl has it.
#[repr(C)]
pub struct Passwd {
    name: *const c_char,
    password: *const c_char,
    uid: u32,
    gid: u32,
    gecos: *const c_char,
    home: *const c_char,
    shell: *const c_char,
}

/// The number that Burrow's libc has for whoever it is.
const ME: u32 = 1000;
const NOBODY: u32 = 65534;

static mut ENTRY: Passwd =
    Passwd { name: null(), password: c"".as_ptr(), uid: ME, gid: ME, gecos: null(), home: null(), shell: c"/bin/rc".as_ptr() };
static mut LISTED: bool = false;

fn user() -> Option<String> {
    let name = fs::read_to_string("/dev/user").or_else(|_| std::env::var("USER")).ok()?;
    Some(name.trim_end_matches(['\0', '\n']).to_owned())
}

/// It is valid until the next call, as it is everywhere.
unsafe fn fill(name: &str, uid: u32, home: String) -> *mut Passwd {
    let entry = &raw mut ENTRY;
    if !(*entry).name.is_null() {
        drop(CString::from_raw((*entry).name.cast_mut()));
        drop(CString::from_raw((*entry).home.cast_mut()));
    }
    (*entry).name = CString::new(name).unwrap_or_default().into_raw();
    (*entry).gecos = (*entry).name;
    (*entry).home = CString::new(home).unwrap_or_default().into_raw();
    ((*entry).uid, (*entry).gid) = (uid, uid);
    entry
}

unsafe fn me(name: &str) -> *mut Passwd {
    let home = std::env::var("HOME").ok().filter(|home| !home.is_empty());
    fill(name, ME, home.unwrap_or_else(|| format!("/usr/{name}")))
}

/// # Safety
/// As in POSIX, for all of these.
#[no_mangle]
pub unsafe extern "C" fn getpwuid(uid: u32) -> *mut Passwd {
    user().filter(|_| uid == ME).map_or(null_mut(), |name| me(&name))
}

#[no_mangle]
pub unsafe extern "C" fn getpwnam(name: *const c_char) -> *mut Passwd {
    let Ok(name) = CStr::from_ptr(name).to_str() else { return null_mut() };
    let home = format!("/usr/{name}");
    if user().as_deref() == Some(name) {
        me(name)
    } else if !name.is_empty() && !name.contains('/') && !name.starts_with('.') && fs::metadata(&home).is_ok() {
        fill(name, NOBODY, home)
    } else {
        null_mut()
    }
}

#[no_mangle]
pub unsafe extern "C" fn getpwent() -> *mut Passwd {
    if std::mem::replace(&mut *(&raw mut LISTED), true) {
        return null_mut();
    }
    getpwuid(ME)
}

#[no_mangle]
pub unsafe extern "C" fn setpwent() {
    LISTED = false;
}

#[no_mangle]
pub unsafe extern "C" fn endpwent() {
    LISTED = false;
}

#[no_mangle]
pub unsafe extern "C" fn getpwuid_r(
    _: u32,
    _: *mut Passwd,
    _: *mut c_char,
    _: usize,
    result: *mut *mut Passwd,
) -> c_int {
    *result = null_mut();
    0
}

#[no_mangle]
pub unsafe extern "C" fn getpwnam_r(
    _: *const c_char,
    _: *mut Passwd,
    _: *mut c_char,
    _: usize,
    result: *mut *mut Passwd,
) -> c_int {
    *result = null_mut();
    0
}
