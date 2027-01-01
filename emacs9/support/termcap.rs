// Part of emacs9, GNU Emacs for 9front.
// Copyright (C) 2027 Artem Khramov
// SPDX-License-Identifier: GPL-3.0-or-later

//! What Emacs wants of a termcap library, for the one terminal that there is: 9front's vt. Emacs has
//! tgoto itself.

use std::ffi::{c_char, c_int, CStr};
use std::ptr::null_mut;

/// The character for padding. Emacs sets it, and nobody looks.
#[no_mangle]
static mut PC: c_char = 0;

const FLAGS: [&[u8]; 3] = [b"am", b"xn", b"ms"];

const NUMBERS: [(&[u8], c_int); 4] = [(b"co", 80), (b"li", 24), (b"Co", 8), (b"it", 8)];

/// See emulate() in /sys/src/cmd/vt/vt.c. `vt -x` sends the keys so, and plain vt some of them.
const STRINGS: [(&[u8], &CStr); 65] = [
    (b"cm", c"\x1b[%i%d;%dH"),
    (b"ho", c"\x1b[H"),
    (b"cl", c"\x1b[H\x1b[2J"),
    (b"cd", c"\x1b[J"),
    (b"ce", c"\x1b[K"),
    (b"cr", c"\r"),
    (b"bl", c"\x07"),
    (b"cs", c"\x1b[%i%d;%dr"),
    (b"sf", c"\n"),
    (b"sr", c"\x1bM"),
    (b"al", c"\x1b[L"),
    (b"AL", c"\x1b[%dL"),
    (b"dl", c"\x1b[M"),
    (b"DL", c"\x1b[%dM"),
    (b"dc", c"\x1b[P"),
    (b"DC", c"\x1b[%dP"),
    (b"IC", c"\x1b[%d@"),
    (b"up", c"\x1b[A"),
    (b"do", c"\n"),
    (b"nd", c"\x1b[C"),
    (b"le", c"\x08"),
    (b"UP", c"\x1b[%dA"),
    (b"DO", c"\x1b[%dB"),
    (b"RI", c"\x1b[%dC"),
    (b"LE", c"\x1b[%dD"),
    (b"me", c"\x1b[m"),
    (b"so", c"\x1b[7m"),
    (b"se", c"\x1b[27m"),
    (b"mr", c"\x1b[7m"),
    (b"md", c"\x1b[1m"),
    (b"us", c"\x1b[4m"),
    (b"ue", c"\x1b[24m"),
    (b"AF", c"\x1b[3%dm"),
    (b"AB", c"\x1b[4%dm"),
    (b"op", c"\x1b[39;49m"),
    (b"ve", c"\x1b[?25h"),
    (b"vi", c"\x1b[?25l"),
    (b"ti", c"\x1b[r\x1b[H\x1b[2J"),
    (b"te", c"\x1b[r\x1b[m\x1b[H\x1b[2J"),
    (b"ku", c"\x1b[A"),
    (b"kd", c"\x1b[B"),
    (b"kr", c"\x1b[C"),
    (b"kl", c"\x1b[D"),
    (b"kh", c"\x1bOH"),
    (b"@7", c"\x1bOF"),
    (b"kI", c"\x1b[2~"),
    (b"kD", c"\x1b[3~"),
    (b"kP", c"\x1b[5~"),
    (b"kN", c"\x1b[6~"),
    (b"kb", c"\x08"),
    (b"k1", c"\x1bOP"),
    (b"k2", c"\x1bOQ"),
    (b"k3", c"\x1bOR"),
    (b"k4", c"\x1bOS"),
    (b"k5", c"\x1b[15~"),
    (b"k6", c"\x1b[17~"),
    (b"k7", c"\x1b[18~"),
    (b"k8", c"\x1b[19~"),
    (b"k9", c"\x1b[20~"),
    (b"k;", c"\x1b[21~"),
    (b"F1", c"\x1b[23~"),
    (b"F2", c"\x1b[24~"),
    (b"ta", c"\t"),
    (b"ks", c""),
    (b"ke", c""),
];

/// # Safety
/// C strings, as for all of these.
#[no_mangle]
pub unsafe extern "C" fn tgetent(_: *mut c_char, name: *const c_char) -> c_int {
    // rio's own windows understand none of this.
    (CStr::from_ptr(name) != c"dumb") as c_int
}

#[no_mangle]
pub unsafe extern "C" fn tgetflag(name: *const c_char) -> c_int {
    FLAGS.contains(&CStr::from_ptr(name).to_bytes()) as c_int
}

#[no_mangle]
pub unsafe extern "C" fn tgetnum(name: *const c_char) -> c_int {
    let name = CStr::from_ptr(name).to_bytes();
    NUMBERS.iter().find(|n| n.0 == name).map_or(-1, |n| n.1)
}

/// Copies it to the area, if there is one, and moves that along.
#[no_mangle]
pub unsafe extern "C" fn tgetstr(name: *const c_char, area: *mut *mut c_char) -> *mut c_char {
    let name = CStr::from_ptr(name).to_bytes();
    let Some((_, s)) = STRINGS.iter().find(|s| s.0 == name && !s.1.is_empty()) else { return null_mut() };
    if area.is_null() || (*area).is_null() {
        return s.as_ptr().cast_mut();
    }
    let (at, len) = (*area, s.to_bytes_with_nul().len());
    at.copy_from(s.as_ptr(), len);
    *area = at.add(len);
    at
}

/// vt needs no time, so there is no padding.
#[no_mangle]
pub unsafe extern "C" fn tputs(s: *const c_char, _: c_int, put: extern "C" fn(c_int) -> c_int) {
    if !s.is_null() {
        for &c in CStr::from_ptr(s).to_bytes() {
            put(c as c_int);
        }
    }
}
