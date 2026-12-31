//! Code that a program makes while it runs, as a JIT does.

use crate::linux::PROT_EXEC;
use crate::p9::*;
use core::ffi::c_int;
use core::sync::atomic::{AtomicBool, Ordering::*};

static ALLOWED: AtomicBool = AtomicBool::new(false);

/// The kernel lets nothing in a segment run before the first segflush there, and after it everything,
/// in all processes that share the segment. Ours is one segment, so the first request is for all of the
/// program's memory. Processors with amd64 see new code by themselves.
pub fn allow(at: usize, prot: c_int) {
    if prot & PROT_EXEC != 0 && !ALLOWED.load(Relaxed) {
        // SAFETY: it changes no memory.
        let done = unsafe { call(Call::Segflush, (at & !(PAGE - 1)) as isize, PAGE as isize, 0, 0) };
        ALLOWED.store(done >= 0, Relaxed);
    }
}
