//! Clocks. The kernel's can be set, so what must not go backwards comes from the processor, in
//! nanoseconds since it was started. It is the same for all programs.

use crate::p9::*;
use core::arch::x86_64::_rdtsc;
use core::ffi::c_int;
use core::sync::atomic::{AtomicI64, AtomicU64, Ordering::*};
use crate::linux::*;

pub const SECOND: i64 = 1_000_000_000;

fn cycles() -> u64 {
    // SAFETY: every amd64 has it.
    unsafe { _rdtsc() }
}

fn nanoseconds(t: u64) -> i64 {
    static FACTOR: AtomicU64 = AtomicU64::new(0);
    let mut by = FACTOR.load(Relaxed);
    if by == 0 {
        by = (1_000_000_000 << 32) / cyclefreq();
        FACTOR.store(by, Relaxed);
    }
    (t as u128 * by as u128 >> 32) as i64
}

pub fn monotonic() -> i64 {
    static LAST: AtomicI64 = AtomicI64::new(0);
    let t = if cyclefreq() != 0 { nanoseconds(cycles()) } else { nsec() };
    // The processors may differ a little.
    LAST.fetch_max(t, Relaxed).max(t)
}

pub fn time(which: c_int) -> Result<i64> {
    match which {
        CLOCK_REALTIME | CLOCK_REALTIME_COARSE => Ok(nsec()),
        // Only this thread's
        CLOCK_PROCESS_CPUTIME_ID | CLOCK_THREAD_CPUTIME_ID if cyclefreq() != 0 => {
            Ok(nanoseconds(cycles().wrapping_add_signed(pcycles())))
        }
        CLOCK_PROCESS_CPUTIME_ID | CLOCK_THREAD_CPUTIME_ID | CLOCK_MONOTONIC | CLOCK_MONOTONIC_RAW
        | CLOCK_MONOTONIC_COARSE | CLOCK_BOOTTIME => Ok(monotonic()),
        _ => Err(Errno(EINVAL)),
    }
}

/// In nanoseconds, but no more than there is room for
pub fn length(t: &timespec) -> i64 {
    t.tv_sec.saturating_mul(SECOND).saturating_add(t.tv_nsec)
}
