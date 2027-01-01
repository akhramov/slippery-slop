// Part of emacs9, GNU Emacs for 9front.
// Copyright (C) 2027 Artem Khramov
// SPDX-License-Identifier: GPL-3.0-or-later

//! Processes, as Plan 9 has them.
//!
//! This program forks the keeper, which gets the files into its name space, and starts the program there and
//! waits for it, and also the watcher. That one only waits for this program to go, however that happens, and
//! hangs up then, so that nothing stays behind.

use std::ffi::{c_char, c_int, CStr, CString};
use std::fs;
use std::ptr::null;

#[cfg(test)]
unsafe fn __p9_call(_: isize, _: isize, _: isize, _: isize, _: isize, _: isize) -> isize {
    -1
}

extern "C" {
    #[cfg(not(test))]
    fn __p9_call(n: isize, a: isize, b: isize, c: isize, d: isize, e: isize) -> isize;
    fn fork() -> c_int;
    fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
    fn _exit(code: c_int) -> !;
}

const CLOSE: isize = 4;
const DUP: isize = 5;
const EXEC: isize = 7;
const EXITS: isize = 8;
const OPEN: isize = 14;
const RFORK: isize = 19;
const PIPE: isize = 21;
const MOUNT: isize = 46;
const AWAIT: isize = 47;
const PREAD: isize = 50;
const PWRITE: isize = 51;

const RFNAMEG: isize = 1 << 0;
const RFFDG: isize = 1 << 2;
const RFNOTEG: isize = 1 << 3;
const RFPROC: isize = 1 << 4;
const MBEFORE: isize = 1;

fn close(fd: i32) {
    // SAFETY: a number
    unsafe { __p9_call(CLOSE, fd as isize, 0, 0, 0, 0) };
}

fn open(path: &CStr, mode: isize) -> i32 {
    // SAFETY: the path ends.
    unsafe { __p9_call(OPEN, path.as_ptr() as isize, mode, 0, 0, 0) as i32 }
}

/// Nothing once the other end is closed
pub fn read(fd: i32, to: &mut [u8]) -> usize {
    // SAFETY: there is room for so many.
    unsafe { __p9_call(PREAD, fd as isize, to.as_mut_ptr() as isize, to.len() as isize, -1, 0).max(0) as usize }
}

pub fn write(fd: i32, from: &[u8]) -> bool {
    // SAFETY: there are so many.
    unsafe { __p9_call(PWRITE, fd as isize, from.as_ptr() as isize, from.len() as isize, -1, 0) == from.len() as isize }
}

fn pipe() -> Option<[i32; 2]> {
    let mut ends = [0i32; 2];
    // SAFETY: there is room for two.
    (unsafe { __p9_call(PIPE, ends.as_mut_ptr() as isize, 0, 0, 0, 0) } == 0).then_some(ends)
}

/// As vt says it: the program sees these, as it shares them.
pub fn say_size(rows: u16, columns: u16, count: u32) {
    let _ = fs::write("/env/LINES", rows.to_string());
    let _ = fs::write("/env/COLS", columns.to_string());
    let _ = fs::write("/env/WINCH", count.to_string());
}

/// To the program and all that it has started and not put elsewhere
pub fn note(program: i32, what: &[u8]) {
    let Ok(path) = CString::new(format!("/proc/{program}/notepg")) else { return };
    let fd = open(&path, 1);
    if fd >= 0 {
        write(fd, what);
        close(fd);
    }
}

pub struct Started {
    pub program: i32,
    pub keeper: i32,
    /// Here come the requests for the files
    pub files: i32,
}

pub fn start(command: &[Vec<u8>]) -> Option<Started> {
    let ([files, theirs], [say, hear], [alive, watched]) = (pipe()?, pipe()?, pipe()?);
    let words: Vec<CString> = command.iter().filter_map(|w| CString::new(w.clone()).ok()).collect();
    let first = words.first()?.as_bytes();
    // Those without a folder are in /bin, where all of them are.
    let path = if first.contains(&b'/') { first.to_vec() } else { [b"/bin/", first].concat() };
    let path = CString::new(path).ok()?;
    let list: Vec<*const c_char> = words.iter().map(|w| w.as_ptr()).chain([null()]).collect();
    // SAFETY: there is one thread yet.
    let keeper = unsafe { fork() };
    if keeper == 0 {
        [files, hear, alive].into_iter().for_each(close);
        keep(&path, &list, theirs, say, watched);
    }
    [theirs, say, watched].into_iter().for_each(close);
    if keeper < 0 {
        return None;
    }
    let mut number = [0; 4];
    let heard = read(hear, &mut number);
    close(hear);
    // alive stays open for as long as this is there.
    (heard == 4).then(|| Started { program: i32::from_ne_bytes(number), keeper, files })
}

fn keep(path: &CStr, list: &[*const c_char], files: i32, say: i32, watched: i32) -> ! {
    // SAFETY: this process has one thread, and all pointers are to what stays.
    unsafe {
        let call = |n, a, b, c| __p9_call(n, a, b, c, 0, 0);
        call(RFORK, RFNAMEG, 0, 0);
        let program = call(RFORK, RFPROC | RFFDG | RFNOTEG, 0, 0) as i32;
        if program == 0 {
            close(say);
            close(watched);
            let mounted = __p9_call(MOUNT, files as isize, -1, c"/dev".as_ptr() as isize, MBEFORE, c"".as_ptr() as isize);
            let console = [open(c"/dev/cons", 0), open(c"/dev/cons", 1)];
            if mounted < 0 || console[0] < 0 || console[1] < 0 {
                write(2, b"emacs-console: cannot have /dev/cons\n");
                call(EXITS, c"1".as_ptr() as isize, 0, 0);
            }
            call(DUP, console[0] as isize, 0, 0);
            call(DUP, console[1] as isize, 1, 0);
            call(DUP, console[1] as isize, 2, 0);
            (3..100).for_each(close);
            call(EXEC, path.as_ptr() as isize, list.as_ptr() as isize, 0);
            write(2, b"cannot run ");
            write(2, path.to_bytes());
            write(2, b"\n");
            call(EXITS, c"127".as_ptr() as isize, 0, 0);
        }
        close(files);
        if program > 0 && call(RFORK, RFPROC | RFFDG | RFNOTEG, 0, 0) == 0 {
            close(say);
            close(0);
            close(1);
            read(watched, &mut [0]);
            note(program, b"hangup");
            // The C library does not know of this process. It would take it for the keeper, whose place in the
            // memory that Emacs shares may be another program's by now.
            loop {
                call(EXITS, 0, 0, 0);
            }
        }
        close(watched);
        close(0);
        close(1);
        if program > 0 {
            write(say, &program.to_ne_bytes());
        }
        close(say);
        let mut text = [0u8; 512];
        loop {
            let n = call(AWAIT, text.as_mut_ptr() as isize, text.len() as isize, 0);
            if n < 0 {
                _exit(1);
            }
            // Its number, three times, and why it ended
            let said = String::from_utf8_lossy(&text[..n as usize]).into_owned();
            let mut parts = said.splitn(5, ' ');
            if parts.next() == Some(&program.to_string()) {
                let why = parts.nth(3).unwrap_or("").trim_matches('\'');
                let code = why.rsplit([' ', ':']).next().and_then(|n| n.parse().ok()).filter(|n| (1..256).contains(n));
                _exit(if why.is_empty() { 0 } else { code.unwrap_or(1) });
            }
        }
    }
}

/// What the program ended with
pub fn wait(keeper: i32) -> i32 {
    let mut status = 0;
    // SAFETY: there is room for it.
    if unsafe { waitpid(keeper, &mut status, 0) } != keeper {
        return 1;
    }
    if status & 127 != 0 { 1 } else { status >> 8 & 255 }
}
