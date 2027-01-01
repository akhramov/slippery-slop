//! What the processor stops a program for, as a signal, for programs that go on after it. WebAssembly
//! in SpiderMonkey is one: it finds out so about bad accesses.

use crate::linux::*;
use crate::program::{set_action, SIG_IGN};
use core::ffi::{c_int, c_void};

/// Where the kernel's registers are in ureg.h, in the order of Linux's gregs: r8 to r15, di, si, bp, bx,
/// dx, ax, cx, sp, pc, flags
const PLACES: [usize; 18] = [7, 8, 9, 10, 11, 12, 13, 14, 5, 4, 6, 1, 3, 0, 2, 21, 18, 20];

/// ucontext_t in musl, as far as handlers look. We have no floating point registers to show: the kernel
/// keeps them and gives them back.
#[repr(C)]
struct Context {
    flags: u64,
    link: u64,
    stack: [u64; 3],
    registers: [u64; 23],
    float: u64,
    rest: [u64; 88],
}

/// siginfo_t
#[repr(C)]
struct Info {
    signal: c_int,
    errno: c_int,
    code: c_int,
    address: u64,
    rest: [u64; 13],
}

fn signal(message: &[u8]) -> Option<c_int> {
    const KNOWN: [(&[u8], c_int); 5] = [
        (b"fault ", SIGSEGV),
        (b"general protection", SIGSEGV),
        (b"invalid opcode", SIGILL),
        (b"divide error", SIGFPE),
        (b"breakpoint", SIGTRAP),
    ];
    let trap = message.strip_prefix(b"sys: trap: ")?;
    KNOWN.iter().find(|(start, _)| trap.starts_with(start)).map(|&(_, signal)| signal)
}

/// The number after "addr=0x"
fn address(message: &[u8]) -> u64 {
    let start = message.windows(7).position(|w| w == b"addr=0x").map_or(message.len(), |i| i + 7);
    message[start..].iter().map_while(|&c| (c as char).to_digit(16)).fold(0, |n, d| n << 4 | d as u64)
}

/// Calls the program's handler, if it has one, which may change the registers. Whether to go on.
///
/// # Safety
/// The registers are the kernel's of this process, and it is in the state they say.
pub unsafe fn handle(registers: *mut u64, message: &[u8]) -> bool {
    const SA_SIGINFO: u64 = 4;
    const SA_RESETHAND: u64 = 0x8000_0000;
    let Some(signal) = signal(message) else { return false };
    let Ok(action) = set_action(signal, None) else { return false };
    if action.handler <= SIG_IGN {
        return false;
    }
    if action.flags & SA_RESETHAND != 0 {
        let _ = set_action(signal, Some(Default::default()));
    }
    let mut context: Context = core::mem::zeroed();
    for (to, from) in context.registers.iter_mut().zip(PLACES) {
        *to = *registers.add(from);
    }
    let mut info: Info = core::mem::zeroed();
    (info.signal, info.code, info.address) = (signal, 1, address(message));
    if action.flags & SA_SIGINFO != 0 {
        type Handler = extern "C" fn(c_int, *mut Info, *mut c_void);
        core::mem::transmute::<usize, Handler>(action.handler)(signal, &mut info, (&raw mut context).cast());
    } else {
        core::mem::transmute::<usize, extern "C" fn(c_int)>(action.handler)(signal);
    }
    for (from, to) in context.registers.iter().zip(PLACES) {
        *registers.add(to) = *from;
    }
    true
}
