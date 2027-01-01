//! Futexes. Each waiter sleeps on a semaphore of its own, on its stack.

use crate::clock;
use crate::linux::*;
use crate::p9::*;
use crate::shared::{enter, me, SHARED};
use core::cell::Cell;
use core::ffi::c_int;
use core::ptr::null;
use core::sync::atomic::{AtomicI32, Ordering::SeqCst};

struct Waiter {
    next: Cell<*const Waiter>,
    word: usize,
    sem: AtomicI32,
}

/// The first of those that wait for words of one kind. Whoever has the lock may follow the list: they
/// are taken out of it before they are gone.
struct Bucket(Cell<*const Waiter>);

// SAFETY: see above.
unsafe impl Send for Bucket {}

static BUCKETS: [Spin<Bucket>; 256] = [const { Spin::new(Bucket(Cell::new(null()))) }; 256];

fn bucket(word: usize) -> &'static Spin<Bucket> {
    &BUCKETS[(word >> 2 ^ word >> 12) % BUCKETS.len()]
}

impl Bucket {
    /// The place that leads to the first of these, or the end.
    fn find(&self, is: impl Fn(&Waiter) -> bool) -> &Cell<*const Waiter> {
        let mut at = &self.0;
        // SAFETY: see above.
        while let Some(w) = unsafe { at.get().as_ref() } {
            if is(w) {
                break;
            }
            at = &w.next;
        }
        at
    }
}

/// In memory that programs share, which has the same address in all of them.
fn is_shared(word: usize) -> bool {
    word >= SHARED
}

unsafe fn wait_shared(word: usize, value: c_int, time: Option<i64>) -> Result {
    let s = enter();
    if (*(word as *const AtomicI32)).load(SeqCst) != value {
        return Err(Errno(EAGAIN));
    }
    let w = s.waiter()?;
    w.word.set(word);
    let r = s.rest(w, time.map(|ns| clock::monotonic().saturating_add(ns)));
    s.delete_waiter(me(), w, false);
    r.map(|_| 0)
}

fn wake_shared(word: usize, count: c_int) -> Result {
    let s = enter();
    let mut n = 0;
    for w in s.programs.iter().flat_map(|p| p.waiters.iter()) {
        if n < count && w.word.get() == word && !w.fired.get() {
            s.wake(w);
            n += 1;
        }
    }
    Ok(n as usize)
}

/// While it has this value, and for so many nanoseconds, or for ever.
///
/// # Safety
/// The word is there.
unsafe fn wait_for(word: usize, value: c_int, time: Option<i64>) -> Result {
    if is_shared(word) {
        return wait_shared(word, value, time);
    }
    let b = bucket(word);
    let w = Waiter { next: Cell::new(null()), word, sem: AtomicI32::new(0) };
    let list = b.lock();
    if (*(word as *const AtomicI32)).load(SeqCst) != value {
        return Err(Errno(EAGAIN));
    }
    list.find(|_| false).set(&w);
    drop(list);

    let ms = time.map(|ns| (ns.max(0) as usize).div_ceil(1_000_000).min(2_000_000_000));
    let e = match semacquire(&w.sem, ms) {
        Acquired::Yes => return Ok(0),
        Acquired::Timeout => ETIMEDOUT,
        Acquired::Interrupted => EINTR,
    };
    let list = b.lock();
    let at = list.find(|x| core::ptr::eq(x, &w));
    if !at.get().is_null() {
        at.set(w.next.get());
        return Err(Errno(e));
    }
    drop(list);
    // Someone has taken us off the list and is about to release us.
    while !matches!(semacquire(&w.sem, None), Acquired::Yes) {}
    Ok(0)
}

pub fn wake(word: usize, count: c_int) -> Result {
    if is_shared(word) {
        return wake_shared(word, count);
    }
    let woken = Cell::new(null());
    let mut end = &woken;
    let mut n = 0;
    let list = bucket(word).lock();
    while n < count {
        let at = list.find(|w| w.word == word);
        // SAFETY: they wait until they are released.
        let Some(w) = (unsafe { at.get().as_ref() }) else { break };
        at.set(w.next.replace(null()));
        end.set(w);
        end = &w.next;
        n += 1;
    }
    drop(list);
    // SAFETY: as above, but each is gone once it has been released.
    while let Some(w) = unsafe { woken.get().as_ref() } {
        woken.set(w.next.get());
        semrelease(&raw const w.sem);
    }
    Ok(n as usize)
}

/// After a fork nobody waits, but the locks may have been held.
pub fn forget_waiters() {
    for b in &BUCKETS {
        // SAFETY: there is only this process.
        unsafe { b.release() };
        b.lock().0.set(null());
    }
}

/// # Safety
/// The arguments are as the system call has them.
pub unsafe fn system_call(word: usize, op: c_int, value: c_int, time: usize, bits: u32) -> Result {
    let t = (time as *const timespec).as_ref();
    let all = bits == FUTEX_BITSET_MATCH_ANY;
    match op & !(FUTEX_PRIVATE_FLAG | FUTEX_CLOCK_REALTIME) {
        FUTEX_WAIT => wait_for(word, value, t.map(clock::length)),
        FUTEX_WAKE => wake(word, value),
        // Until a point in time. Only with all bits, as waiters cannot be told apart.
        FUTEX_WAIT_BITSET if all => {
            let which = if op & FUTEX_CLOCK_REALTIME != 0 { CLOCK_REALTIME } else { CLOCK_MONOTONIC };
            let now = clock::time(which)?;
            wait_for(word, value, t.map(|t| clock::length(t).saturating_sub(now)))
        }
        FUTEX_WAKE_BITSET if all => wake(word, value),
        // Waking them all is allowed, only slower.
        FUTEX_REQUEUE => wake(word, value.saturating_add(time as c_int)),
        _ => Err(Errno(ENOSYS)),
    }
}
