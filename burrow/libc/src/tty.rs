//! Terminals: the console, as termios has it. Plan 9 only knows whether it is raw, and who has asked for
//! that has to keep /dev/consctl open.

use crate::linux::*;
use crate::numbers::{self, KEPT};
use crate::p9::{self, *};
use crate::shared::me;
use core::ffi::{c_int, CStr};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

const TCGETS: c_int = 0x5401;
const TCSETS: c_int = 0x5402;
const TCSETSF: c_int = 0x5404;
const TCSBRK: c_int = 0x5409;
const TCFLSH: c_int = 0x540b;
const TIOCSCTTY: c_int = 0x540e;
const TIOCGPGRP: c_int = 0x540f;
const TIOCSPGRP: c_int = 0x5410;
const TIOCOUTQ: c_int = 0x5411;
const TIOCNOTTY: c_int = 0x5422;

const ICANON: u32 = 2;

/// As the kernel has it: input, output, control and local flags, and characters
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Termios {
    flags: [u32; 4],
    line: u8,
    characters: [u8; 19],
}

struct State {
    termios: Termios,
    /// /dev/consctl while raw
    control: Option<c_int>,
}

/// What Linux begins with.
static STATE: Spin<State> = Spin::new(State {
    termios: Termios {
        flags: [0x500, 0x5, 0xbf, 0x8a3b],
        line: 0,
        characters: [3, 28, 127, 21, 4, 0, 1, 0, 17, 19, 26, 0, 18, 15, 23, 22, 0, 0, 0],
    },
    control: None,
});

pub fn is_console(fd: c_int) -> bool {
    fd2path::<256>(fd).is_ok_and(|p| p.as_bytes().ends_with(b"/cons"))
}

fn environment(path: &CStr) -> Option<u16> {
    read_text::<32>(path).ok().map(|t| decimal(t.as_bytes()) as u16).filter(|&n| n > 0)
}

/// vt says how large it is in the environment, which it shares with what runs in it.
fn size() -> winsize {
    let (rows, columns) = (environment(c"/env/LINES"), environment(c"/env/COLS"));
    winsize { ws_row: rows.unwrap_or(24), ws_col: columns.unwrap_or(80), ws_xpixel: 0, ws_ypixel: 0 }
}

/// vt also sends an interrupt when its size has changed, and counts that.
pub fn has_changed_size() -> bool {
    static SEEN: AtomicU32 = AtomicU32::new(0);
    let Ok(now) = read_text::<32>(c"/env/WINCH").map(|t| decimal(t.as_bytes()) as u32) else { return false };
    // The first time there is nothing to compare with, and vt has counted to 1 when the program began.
    SEEN.swap(now, Relaxed).max(1) != now
}

fn set(to: &Termios) -> Result {
    let mut state = STATE.lock();
    let raw = to.flags[3] & ICANON == 0;
    match (raw, state.control) {
        (true, None) => {
            let fd = p9::open(c"/dev/consctl", O_WRONLY | 32).map_err(or(EIO))?; // closed by exec
            me().set_mark(fd, KEPT);
            let _ = pwrite(fd, b"rawon", -1);
            // Only vt knows this.
            let _ = pwrite(fd, b"winchon", -1);
            state.control = Some(fd);
        }
        (false, Some(fd)) => {
            let _ = pwrite(fd, b"rawoff", -1);
            numbers::close_kept(fd);
            state.control = None;
        }
        _ => (),
    }
    state.termios = *to;
    Ok(0)
}

/// In a child: the parent's stays as it is, and is not the child's to keep.
pub fn forked() {
    STATE.lock().control = None;
}

/// # Safety
/// The argument is as ioctl has it.
pub unsafe fn ioctl(fd: c_int, what: c_int, arg: usize) -> Result {
    if !is_console(fd) {
        return Err(Errno(ENOTTY));
    }
    match what {
        TIOCGWINSZ => (arg as *mut winsize).write(size()),
        TCGETS => (arg as *mut Termios).write(STATE.lock().termios),
        TCSETS..=TCSETSF => return set(&*(arg as *const Termios)),
        TIOCGPGRP => (arg as *mut c_int).write(me().pid.get() as c_int),
        // Nothing waits that we would know of.
        TIOCOUTQ | FIONREAD => (arg as *mut c_int).write(0),
        TIOCSPGRP | TIOCSCTTY | TIOCNOTTY | TCSBRK | TCFLSH => (),
        _ => return Err(Errno(ENOTTY)),
    }
    Ok(0)
}
