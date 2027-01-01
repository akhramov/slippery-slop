//! Thread-local variables, as clang has them with -femulated-tls: every use of one calls this. The one
//! in compiler-rt calls malloc, which cannot be when malloc has such variables itself.

use crate::memory::{give, take};
use crate::p9::*;
use core::ptr::{null, null_mut};
use core::sync::atomic::{AtomicUsize, Ordering::*};

/// What the compiler makes for each variable
#[repr(C)]
pub struct Control {
    size: usize,
    align: usize,
    /// From 1, given at the first use
    index: AtomicUsize,
    /// Zeros if there is none
    value: *const u8,
}

/// Those of one thread. Behind this are the places of its variables, or null for those not yet used.
struct Table {
    bytes: usize,
    slots: usize,
    /// The rest of the newest block
    free: usize,
    end: usize,
    blocks: *mut Block,
}

/// The beginning of memory for variables
struct Block {
    next: *mut Block,
    len: usize,
}

const BLOCK: usize = 65536;

static VARIABLES: AtomicUsize = AtomicUsize::new(0);

fn table() -> *mut Table {
    mine(Mine::Locals).load(Relaxed) as *mut Table
}

/// # Safety
/// The table has so many slots.
unsafe fn slot(t: *mut Table, i: usize) -> *mut *mut u8 {
    t.add(1).cast::<*mut u8>().add(i)
}

impl Control {
    fn index(&self) -> usize {
        match self.index.load(Acquire) {
            0 => {
                let new = VARIABLES.fetch_add(1, Relaxed) + 1;
                self.index.compare_exchange(0, new, AcqRel, Acquire).map_or_else(|other| other, |_| new)
            }
            i => i,
        }
    }
}

/// A larger one, with what is in the old one, which goes.
unsafe fn grow(old: *mut Table, slots: usize) -> Option<*mut Table> {
    let bytes = (size_of::<Table>() + slots * size_of::<*mut u8>()).next_multiple_of(PAGE);
    let t = take(bytes)? as *mut Table;
    if !old.is_null() {
        let len = (*old).bytes;
        t.cast::<u8>().copy_from_nonoverlapping(old.cast(), len);
        let _ = give(old as usize, len);
    }
    (*t).bytes = bytes;
    (*t).slots = (bytes - size_of::<Table>()) / size_of::<*mut u8>();
    mine(Mine::Locals).store(t as usize, Relaxed);
    Some(t)
}

/// New memory, which is zero.
unsafe fn place(t: &mut Table, size: usize, align: usize) -> Option<*mut u8> {
    let mut at = t.free.next_multiple_of(align);
    if t.free == 0 || at + size > t.end {
        let len = (size + align + size_of::<Block>()).next_multiple_of(BLOCK);
        let block = take(len)? as *mut Block;
        block.write(Block { next: t.blocks, len });
        t.blocks = block;
        t.end = block as usize + len;
        at = (block as usize + size_of::<Block>()).next_multiple_of(align);
    }
    t.free = at + size;
    Some(at as *mut u8)
}

#[cold]
unsafe fn first_use(c: &Control, i: usize) -> Option<*mut u8> {
    let mut t = table();
    if t.is_null() || i >= (*t).slots {
        t = grow(t, (i + 1) * 2)?;
    }
    let p = place(&mut *t, c.size, c.align.max(16))?;
    if c.value != null() {
        p.copy_from_nonoverlapping(c.value, c.size);
    }
    slot(t, i).write(p);
    Some(p)
}

#[no_mangle]
unsafe extern "C" fn __emutls_get_address(c: &Control) -> *mut u8 {
    let (t, i) = (table(), c.index());
    if !t.is_null() && i < (*t).slots {
        let p = slot(t, i).read();
        if p != null_mut() {
            return p;
        }
    }
    first_use(c, i).unwrap_or_else(|| {
        say(b"no memory for a thread-local variable\n");
        exits(Some(c"no memory"))
    })
}

/// When the thread ends.
pub fn free() {
    let t = mine(Mine::Locals).swap(0, Relaxed) as *mut Table;
    // SAFETY: nobody else has them.
    unsafe {
        let Some(table) = t.as_ref() else { return };
        let mut b = table.blocks;
        while let Some(&Block { next, len }) = b.as_ref() {
            let _ = give(b as usize, len);
            b = next;
        }
        let _ = give(t as usize, table.bytes);
    }
}
