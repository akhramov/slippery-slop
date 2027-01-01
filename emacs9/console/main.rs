// Part of emacs9, GNU Emacs for 9front.
// Copyright (C) 2027 Artem Khramov
// SPDX-License-Identifier: GPL-3.0-or-later

//! Runs a program on a terminal that Emacs draws:
//!
//!     emacs-console ROWS COLUMNS PROGRAM [ARGUMENT...]
//!
//! 9front has no pseudo-terminals. A program there reads and writes /dev/cons, whatever that is, so this
//! puts its own there, as vt does. What is typed comes from Emacs on the standard input, and what the
//! program writes goes to the standard output. Emacs says that the size has changed with `ESC [ 8 ; ROWS ;
//! COLUMNS t`, among what is typed.

mod files;
mod line;
mod plan9;

use files::Files;
use std::ffi::{c_char, CStr};
use std::io::{stdin, stdout, ErrorKind, Read, Write};
use std::process::exit;
use std::sync::{Arc, Mutex};
use std::thread;

fn fail(why: &str) -> ! {
    eprintln!("emacs-console: {why}");
    exit(1)
}

#[cfg_attr(not(test), no_mangle)]
extern "C" fn main(count: i32, list: *const *const c_char) -> i32 {
    // SAFETY: the C library says that there are so many.
    let mut words = (1..count as usize).map(|i| unsafe { CStr::from_ptr(*list.add(i)) }.to_bytes().to_vec());
    let mut number = || words.next().and_then(|w| String::from_utf8(w).ok()?.parse::<u16>().ok()).filter(|&n| n > 0);
    let (Some(rows), Some(columns)) = (number(), number()) else {
        fail("usage: emacs-console ROWS COLUMNS PROGRAM [ARGUMENT...]")
    };
    let command: Vec<Vec<u8>> = words.collect();
    if command.is_empty() {
        fail("no program")
    }
    plan9::say_size(rows, columns, 1);
    let Some(started) = plan9::start(&command) else { fail("cannot start a process") };
    let program = started.program;

    let files = Arc::new(Mutex::new(Files::new(started.files, program)));
    let typed = files.clone();
    thread::spawn(move || {
        let mut some = [0; 8192];
        loop {
            match stdin().read(&mut some) {
                Ok(n @ 1..) => typed.lock().unwrap().typed(&some[..n]),
                Err(e) if e.kind() == ErrorKind::Interrupted => (),
                // Emacs has gone, or wants this gone. The watcher sees to the program.
                _ => exit(0),
            }
        }
    });
    thread::spawn(move || files::serve(&files));
    let code = plan9::wait(started.keeper);
    let _ = stdout().flush();
    exit(code)
}
