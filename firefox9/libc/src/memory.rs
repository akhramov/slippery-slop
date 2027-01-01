//! Memory. A segment attached by one thread is not seen by the others, so there is one, attached
//! before there are any. Pages take up memory when they are first used.

use crate::p9::*;
use core::ffi::c_int;
use core::sync::atomic::{AtomicUsize, Ordering::*};
use crate::linux::*;

/// 1 TB, as SpiderMonkey wants addresses below 43 bits
const ARENA: usize = 0x100_0000_0000;
const SG_CEXEC: isize = 0o100;

/// What is free, in a tree ordered by address. Each knows the largest below it. It is kept in balance
/// by random ranks, higher ones being further up.
pub struct Hole {
    left: Tree,
    right: Tree,
    at: usize,
    len: usize,
    most: usize,
    rank: u32,
}

type Tree = Option<&'static mut Hole>;

fn sum(h: &mut Hole) {
    let most = |t: &Tree| t.as_ref().map_or(0, |h| h.most);
    h.most = h.len.max(most(&h.left)).max(most(&h.right));
}

/// All of the first come before those of the second.
fn joined(a: Tree, b: Tree) -> Tree {
    let (a, b) = match (a, b) {
        (None, t) | (t, None) => return t,
        (Some(a), Some(b)) => (a, b),
    };
    if a.rank > b.rank {
        a.right = joined(a.right.take(), Some(b));
        sum(a);
        Some(a)
    } else {
        b.left = joined(Some(a), b.left.take());
        sum(b);
        Some(b)
    }
}

/// What begins before the address, and the rest.
fn split(t: Tree, at: usize) -> (Tree, Tree) {
    let Some(h) = t else { return (None, None) };
    if h.at < at {
        let (a, b) = split(h.right.take(), at);
        h.right = a;
        sum(h);
        (Some(h), b)
    } else {
        let (a, b) = split(h.left.take(), at);
        h.left = b;
        sum(h);
        (a, Some(h))
    }
}

/// Takes out the first, or the last.
fn end(t: &mut Tree, last: bool) -> Tree {
    let h = t.take()?;
    let side = if last { &mut h.right } else { &mut h.left };
    if side.is_none() {
        *t = if last { h.left.take() } else { h.right.take() };
        h.most = h.len;
        return Some(h);
    }
    let found = end(side, last);
    sum(h);
    *t = Some(h);
    found
}

#[derive(Default)]
pub struct Arena {
    root: Tree,
    spare: Tree,
    seed: u32,
}

impl Arena {
    const fn new() -> Self {
        Arena { root: None, spare: None, seed: 0 }
    }

    /// The lowest place that is large enough.
    pub fn cut(&mut self, len: usize) -> Option<usize> {
        if self.root.as_ref()?.most < len {
            return None;
        }
        let mut root = self.root.take();
        let at = self.lowest(&mut root, len);
        self.root = root;
        at
    }

    fn lowest(&mut self, t: &mut Tree, len: usize) -> Option<usize> {
        let h = t.take()?;
        let at = if h.left.as_ref().is_some_and(|l| l.most >= len) {
            self.lowest(&mut h.left, len)
        } else if h.len >= len {
            let at = h.at;
            h.at += len;
            h.len -= len;
            if h.len == 0 {
                *t = joined(h.left.take(), h.right.take());
                self.keep(h);
                return Some(at);
            }
            Some(at)
        } else {
            self.lowest(&mut h.right, len)
        };
        sum(h);
        *t = Some(h);
        at
    }

    fn keep(&mut self, h: &'static mut Hole) {
        h.left = self.spare.take();
        self.spare = Some(h);
    }

    /// Makes it free. Some of it may be so already.
    ///
    /// # Safety
    /// Nobody uses these pages, and they read as zero.
    pub unsafe fn mend(&mut self, mut at: usize, len: usize) {
        let mut to = at + len;
        let (mut before, mut after) = split(self.root.take(), at);
        while let Some(h) = end(&mut before, true) {
            if h.at + h.len < at {
                before = joined(before, Some(h));
                break;
            }
            at = h.at;
            to = to.max(h.at + h.len);
            self.keep(h);
        }
        while let Some(h) = end(&mut after, false) {
            if h.at > to {
                after = joined(Some(h), after);
                break;
            }
            to = to.max(h.at + h.len);
            self.keep(h);
        }
        if self.spare.is_none() {
            // The last page of it then holds more of these.
            to -= PAGE;
            for i in 0..PAGE / size_of::<Hole>() {
                let h = (to as *mut Hole).add(i);
                h.write(Hole { left: None, right: None, at: 0, len: 0, most: 0, rank: 0 });
                self.keep(&mut *h);
            }
        }
        if at < to {
            if let Some(h) = self.spare.take() {
                self.spare = h.left.take();
                self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
                *h = Hole { left: None, right: None, at, len: to - at, most: to - at, rank: self.seed };
                before = joined(before, Some(h));
            }
        }
        self.root = joined(before, after);
    }
}

pub static MEMORY: Spin<Arena> = Spin::new(Arena::new());
static SIZE: AtomicUsize = AtomicUsize::new(0);

pub fn pages(len: usize) -> Option<usize> {
    Some(len.checked_add(PAGE - 1)? & !(PAGE - 1))
}

/// Gives pages back, after which they read as zero. The kernel takes lengths of 32 bits.
///
/// # Safety
/// What was there is lost.
pub unsafe fn empty(mut at: usize, mut len: usize) {
    while len > 0 {
        let n = len.min(1 << 30);
        if !segfree(at, n) {
            core::ptr::write_bytes(at as *mut u8, 0, n);
        }
        at += n;
        len -= n;
    }
}

pub fn take(len: usize) -> Option<usize> {
    MEMORY.lock().cut(len)
}

fn ours(at: usize, len: usize) -> bool {
    at >= ARENA && at.checked_add(len).is_some_and(|end| end <= ARENA + SIZE.load(Relaxed))
}

/// # Safety
/// Nobody uses it any more.
pub unsafe fn give(at: usize, len: usize) -> Result {
    if len == 0 || !ours(at, len) {
        return Err(Errno(EINVAL));
    }
    empty(at, len);
    MEMORY.lock().mend(at, len);
    Ok(0)
}

/// Private memory, empty or with a copy of a file in it.
///
/// # Safety
/// With MAP_FIXED, what was there is lost.
pub unsafe fn map(addr: usize, len: usize, flags: c_int, fd: c_int, off: i64) -> Result {
    let len = pages(len).filter(|&n| n > 0).ok_or(Errno(EINVAL))?;
    let at = if flags & MAP_FIXED != 0 {
        // Only over what is mapped already, which is how pages are given back and taken again.
        if addr & (PAGE - 1) != 0 || !ours(addr, len) {
            return Err(Errno(EINVAL));
        }
        empty(addr, len);
        addr
    } else {
        take(len).ok_or(Errno(ENOMEM))?
    };
    if flags & MAP_ANON != 0 {
        return Ok(at);
    }
    let mut n = 0;
    while n < len {
        match pread_raw(fd, (at + n) as *mut u8, len - n, off + n as i64) {
            Ok(0) => break,
            Ok(r) => n += r,
            Err(e) => {
                let e = or(EIO)(e);
                if flags & MAP_FIXED == 0 {
                    let _ = give(at, len);
                }
                return Err(e);
            }
        }
    }
    Ok(at)
}

/// Attaches a segment and makes it as large as the kernel lets us.
pub fn attach(flags: isize, class: &core::ffi::CStr, at: usize) -> Option<usize> {
    if !segattach(flags, class, at, 1 << 20) {
        return None;
    }
    let mut size = 32 << 30;
    while size > 1 << 20 && segbrk(at, at + size) < 0 {
        size /= 2;
    }
    Some(size)
}

pub fn start() -> bool {
    let Some(size) = attach(SG_CEXEC, c"memory", ARENA) else { return false };
    SIZE.store(size, Relaxed);
    // SAFETY: a new segment.
    unsafe { MEMORY.lock().mend(ARENA, size) };
    true
}
