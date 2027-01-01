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

#[cfg(not(test))]
mod start {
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
}

/// What Emacs has, for tests without it.
#[cfg(test)]
mod emacs {
    use std::ffi::{c_int, c_void};

    #[no_mangle]
    extern "C" fn haiku_write(_: c_int, _: *mut c_void) -> c_int {
        0
    }

    #[no_mangle]
    extern "C" fn haiku_io_init_in_app_thread() {}
}

/// Whether Emacs has a window to run in. It is asked here, and not in another file, for start::ASK
/// to be linked with it.
#[no_mangle]
pub extern "C" fn emacs9_has_window() -> bool {
    std::fs::metadata("/dev/winname").is_ok()
}
