// Part of emacs9, GNU Emacs for 9front.
// Copyright (C) 2027 Artem Khramov
// SPDX-License-Identifier: GPL-3.0-or-later

//! What Emacs needs to run on 9front beside Burrow's libc: a terminal's description, the users, and a
//! window.
//!
//! The window is the one of Emacs' port to Haiku. That port is C code of Emacs and, below it, C++ that
//! talks to Haiku. This has the functions of the C++ part (haiku_support.h, haikuselect.h) and the few
//! of Haiku's own that the C code calls, all for rio.

mod bitmap;
mod canvas;
mod exports;
mod fonts;
mod keys;
mod menus;
mod messages;
mod passwd;
mod ports;
mod termcap;
mod window;

extern "C" {
    fn __p9_signals();
}

/// Burrow's libc has signals only for a program that asks before main.
extern "C" fn ask() {
    unsafe { __p9_signals() }
}

#[used]
#[link_section = ".init_array"]
static ASK: extern "C" fn() = ask;

/// Whether Emacs has a window to run in. It is asked here, and not in another file, for ASK to be
/// linked with it.
#[no_mangle]
pub extern "C" fn emacs9_has_window() -> bool {
    std::fs::metadata("/dev/winname").is_ok()
}
