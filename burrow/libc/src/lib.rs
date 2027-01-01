//! Linux system calls, as musl makes them, in terms of Plan 9's.
#![no_std]
#![allow(non_upper_case_globals, unsafe_op_in_unsafe_fn)]

mod bytes;
mod calls;
mod clock;
mod code;
mod cxx;
mod dns;
mod env;
mod exec;
mod files;
mod futex;
mod linux;
mod locals;
mod mapped;
mod memory;
mod net;
mod numbers;
mod objects;
mod p9;
mod poll;
mod process;
mod program;
mod shared;
mod signals;
mod sockets;
mod spawn;
mod start;
mod stat;
mod syscall;
mod traps;
mod tty;

use p9::*;

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    say(b"the system call layer panicked");
    if let Some(at) = info.location() {
        say(Text::<200>::of(&[b" at ", at.file().as_bytes(), b":"]).number(at.line() as u64).as_bytes());
    }
    say(b"\n");
    exits(Some(c"panic"))
}
