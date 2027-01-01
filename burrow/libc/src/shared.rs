//! The memory that related programs share, and the lock on it.
//!
//! It is a segment which forked children share and which stays when they start another program, at the
//! same address in all of them. So pointers into it mean the same everywhere.
//!
//! One lock guards all of it. A process that is told to die while it has the lock does so afterwards,
//! as the other programs could not go on otherwise.

use crate::memory::{self, Arena};
use crate::objects::Waiter;
use crate::p9::*;
use crate::program::{self, Program};
use core::cell::Cell;
use core::marker::PhantomData;
use core::ops::Deref;
use core::ptr::NonNull;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering::*};

pub const SHARED: usize = 0x300_0000_0000;
/// Differs when the programs do not agree on what is in there, as far as sizes show that.
const MAGIC: u64 = {
    let sizes = [
        size_of::<Shared>(),
        size_of::<Program>(),
        size_of::<crate::objects::Object>(),
        size_of::<Waiter>(),
        size_of::<crate::objects::Watch>(),
        size_of::<crate::bytes::Channel>(),
        size_of::<crate::numbers::Job>(),
        size_of::<crate::mapped::Memory>(),
        size_of::<crate::mapped::Mapping>(),
    ];
    let (mut magic, mut i) = (0x7331_6c69_6266_3966u64, 0);
    while i < sizes.len() {
        magic = magic.rotate_left(7) ^ sizes[i] as u64;
        i += 1;
    }
    magic
};

/// Something in shared memory. What can change of it is in cells, and those are only touched by who
/// has the lock, so references to it do no harm.
///
/// Such a thing goes when it is given to `delete`. Who does that first takes away all that leads
/// there: `Object::drop`, `Memory::release` and so on see to it.
pub struct Ptr<T>(NonNull<T>);

pub type Link<T> = Option<Ptr<T>>;

impl<T> Clone for Ptr<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Ptr<T> {}

impl<T> PartialEq for Ptr<T> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<T> Deref for Ptr<T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: see above.
        unsafe { self.0.as_ref() }
    }
}

impl<T> Ptr<T> {
    /// # Safety
    /// There is such a thing, or there will be before this is used.
    pub unsafe fn at(at: usize) -> Link<T> {
        NonNull::new(at as *mut T).map(Ptr)
    }

    pub fn as_ptr(self) -> *mut T {
        self.0.as_ptr()
    }
}

/* Lists. The things in them have a link for each list that they can be in. */

pub struct Links<T> {
    next: Cell<Link<T>>,
    prev: Cell<Link<T>>,
}

impl<T> Links<T> {
    pub const fn new() -> Self {
        Links { next: Cell::new(None), prev: Cell::new(None) }
    }
}

/// Says which links are for the lists of this kind.
pub trait In<L>: Sized {
    fn links(&self) -> &Links<Self>;
}

pub struct List<T, L> {
    first: Cell<Link<T>>,
    last: Cell<Link<T>>,
    kind: PhantomData<L>,
}

impl<T: In<L>, L> List<T, L> {
    pub const fn new() -> Self {
        List { first: Cell::new(None), last: Cell::new(None), kind: PhantomData }
    }

    pub fn append(&self, x: Ptr<T>) {
        x.links().next.set(None);
        x.links().prev.set(self.last.get());
        match self.last.replace(Some(x)) {
            Some(last) => last.links().next.set(Some(x)),
            None => self.first.set(Some(x)),
        }
    }

    pub fn remove(&self, x: Ptr<T>) {
        let (prev, next) = (x.links().prev.get(), x.links().next.get());
        match prev {
            Some(p) => p.links().next.set(next),
            None => self.first.set(next),
        }
        match next {
            Some(n) => n.links().prev.set(prev),
            None => self.last.set(prev),
        }
    }

    pub fn first(&self) -> Link<T> {
        self.first.get()
    }

    pub fn is_empty(&self) -> bool {
        self.first.get().is_none()
    }

    /// The one that it is at may be taken away meanwhile.
    pub fn iter(&self) -> impl Iterator<Item = Ptr<T>> {
        let mut at = self.first.get();
        core::iter::from_fn(move || {
            let x = at?;
            at = x.links().next.get();
            Some(x)
        })
    }
}

/* The segment */

/// Processes to stop once the lock is free
const STOPS: usize = 16;

/// Sizes of rings
pub const SMALL: usize = 65536;
pub const LARGE: usize = 262144;
const RINGS: usize = 32;

pub struct Shared {
    magic: AtomicU64,
    lock: AtomicBool,
    arena: Cell<Arena>,
    /// Of 64 bytes, 128 and so on
    spare: [Cell<Link<Spare>>; 7],
    ring: [Cell<Link<Spare>>; 2],
    rings: [Cell<usize>; 2],
    pub programs: List<Program, program::All>,
    wake: Cell<Link<Waiter>>,
    stop: [Cell<u32>; STOPS],
    stops: Cell<usize>,
    files: Cell<u32>,
    /// Those with a name
    pub memories: List<crate::mapped::Memory, crate::mapped::Named>,
}

struct Spare(Cell<Link<Spare>>);

fn shared() -> &'static Shared {
    // SAFETY: attached before anything else, and zeros are a good beginning for all of it.
    unsafe { &*(SHARED as *const Shared) }
}

/// Having the lock
pub struct Inside(());

impl Deref for Inside {
    type Target = Shared;
    fn deref(&self) -> &Shared {
        shared()
    }
}

pub fn enter() -> Inside {
    lock();
    Inside(())
}

impl Drop for Inside {
    fn drop(&mut self) {
        unlock();
    }
}

fn lock() {
    mine(Mine::Inside).fetch_add(1, Relaxed);
    spin(&shared().lock);
    if program::is_leaving() && mine(Mine::Leaving).load(Relaxed) == 0 {
        shared().lock.store(false, Release);
        mine(Mine::Inside).fetch_sub(1, Relaxed);
        program::finish();
    }
}

/// Who is to be woken is so after the lock is free.
fn unlock() {
    let s = shared();
    let mut wake = s.wake.take();
    let mut stop = [0; STOPS];
    let stops = s.stops.take();
    stop.iter_mut().zip(&s.stop).for_each(|(a, b)| *a = b.get());
    s.lock.store(false, Release);
    while let Some(w) = wake {
        wake = w.wake.get(); // w is gone once released
        semrelease(&raw const w.sem);
    }
    for pid in &stop[..stops] {
        program::note(*pid, false);
    }
    let left = mine(Mine::Inside).fetch_sub(1, Relaxed) - 1;
    if left == 0 && mine(Mine::Killed).load(Relaxed) != 0 {
        program::finish();
    }
    if left == 0 {
        crate::signals::deliver();
    }
}

/// When this process has failed while inside.
pub fn break_lock() {
    if mine(Mine::Inside).swap(0, Relaxed) != 0 {
        shared().lock.store(false, Release);
    }
}

impl Inside {
    /// Does something without the lock.
    pub fn outside<R>(&self, f: impl FnOnce() -> R) -> R {
        unlock();
        let r = f();
        lock();
        r
    }

    pub fn wake(&self, w: Ptr<Waiter>) {
        if !w.fired.replace(true) {
            w.wake.set(self.wake.replace(Some(w)));
        }
    }

    pub fn stop(&self, pid: u32) {
        if self.stops.get() < STOPS {
            self.stop[self.stops.get()].set(pid);
            self.stops.set(self.stops.get() + 1);
        }
    }

    pub fn number(&self) -> u32 {
        self.files.set(self.files.get().wrapping_add(1));
        self.files.get()
    }

    /* Memory in it */

    pub fn cut(&self, len: usize) -> Option<usize> {
        let mut arena = self.arena.take();
        let at = arena.cut(len);
        self.arena.set(arena);
        at
    }

    /// Makes pages free, of which only so much at the beginning has been used.
    ///
    /// # Safety
    /// Nobody uses them any more.
    pub unsafe fn mend(&self, at: usize, len: usize, used: usize) {
        memory::empty(at, used);
        let mut arena = self.arena.take();
        arena.mend(at, len);
        self.arena.set(arena);
    }

    fn class(len: usize) -> usize {
        len.next_power_of_two().max(64).ilog2() as usize - 6
    }

    pub fn new<T>(&self, value: T) -> Link<T> {
        const { assert!(size_of::<T>() <= 4096) };
        let class = Self::class(size_of::<T>());
        let spare = &self.spare[class];
        if spare.get().is_none() {
            let at = self.cut(65536)?;
            for at in (at..at + 65536).step_by(64 << class) {
                // SAFETY: new memory, large enough.
                unsafe { self.keep(spare, at) };
            }
        }
        let p = spare.get()?;
        spare.set((*p).0.get());
        // SAFETY: nobody has it, and it is large enough.
        unsafe {
            p.as_ptr().cast::<T>().write(value);
            Ptr::at(p.as_ptr() as usize)
        }
    }

    /// Nothing may lead there any more.
    pub fn delete<T>(&self, p: Ptr<T>) {
        // SAFETY: as said, and it is from new().
        unsafe { self.keep(&self.spare[Self::class(size_of::<T>())], p.as_ptr() as usize) };
    }

    unsafe fn keep(&self, list: &Cell<Link<Spare>>, at: usize) {
        (at as *mut Spare).write(Spare(Cell::new(list.get())));
        list.set(Ptr::at(at));
    }

    pub fn new_ring(&self, size: usize) -> Option<*mut u8> {
        let i = (size == LARGE) as usize;
        let Some(p) = self.ring[i].get() else { return self.cut(size).map(|at| at as *mut u8) };
        self.ring[i].set((*p).0.get());
        self.rings[i].set(self.rings[i].get() - 1);
        Some(p.as_ptr().cast())
    }

    pub fn delete_ring(&self, p: *mut u8, size: usize) {
        let i = (size == LARGE) as usize;
        // SAFETY: its channel is gone.
        unsafe {
            if self.rings[i].get() < RINGS {
                self.keep(&self.ring[i], p as usize);
                self.rings[i].set(self.rings[i].get() + 1);
            } else {
                self.mend(p as usize, size, size);
            }
        }
    }
}

static ME: AtomicPtr<Program> = AtomicPtr::new(core::ptr::null_mut());

/// This program. Not before start().
pub fn me() -> Ptr<Program> {
    // SAFETY: set in the beginning and by fork.
    unsafe { Ptr(NonNull::new_unchecked(ME.load(Relaxed))) }
}

pub fn set_me(p: Ptr<Program>) {
    ME.store(p.as_ptr(), Release);
}

/// In a program that one of ours has started the segment is there already.
pub fn start() -> bool {
    match memory::attach(0, c"shared", SHARED) {
        Some(size) => {
            let s = shared();
            let mut arena = Arena::default();
            let first = memory::pages(size_of::<Shared>()).unwrap_or(0);
            // SAFETY: a new segment.
            unsafe { arena.mend(SHARED + first, size - first) };
            s.arena.set(arena);
            s.magic.store(MAGIC, SeqCst);
        }
        None if segbrk(SHARED, 0) != SHARED as isize => return false,
        None if shared().magic.load(SeqCst) != MAGIC => {
            say(b"started by a program with another libc\n");
            return false;
        }
        None => (),
    }
    program::register()
}
