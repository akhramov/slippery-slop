//! The environment, for threads that change it while others read. What getenv has returned stays as it
//! is: old values and old arrays are not freed, as nobody knows who still reads them.

use crate::p9::*;
use core::ffi::{c_char, c_int, CStr};
use core::ptr::null_mut;
use core::sync::atomic::{AtomicPtr, Ordering::*};
use crate::linux::*;

/// `name=value`, which is never freed
type Entry = AtomicPtr<c_char>;

extern "C" {
    /// The array, which ends with a null. musl declares it as char **.
    static __environ: AtomicPtr<Entry>;
}

/// The array that we have made ourselves, and how many entries have room in it.
pub struct Ours {
    at: AtomicPtr<Entry>,
    room: usize,
}

pub static LOCK: Spin<Ours> = Spin::new(Ours { at: AtomicPtr::new(null_mut()), room: 0 });

/// The entry at this place, unless the array ends before. With the lock.
fn at(i: usize) -> Option<&'static Entry> {
    // SAFETY: arrays end with a null and are never freed, and this is only asked in order.
    unsafe {
        let all = __environ.load(Acquire);
        let e = if all.is_null() { return None } else { &*all.add(i) };
        (!e.load(Acquire).is_null()).then_some(e)
    }
}

fn all() -> impl Iterator<Item = &'static Entry> {
    (0..).map_while(at)
}

/// The value in this entry if it has the name.
fn value(e: &Entry, name: &[u8]) -> Option<*mut c_char> {
    let s = e.load(Acquire);
    // SAFETY: entries are strings that are never freed. This stops at the first difference.
    unsafe {
        let same = name.iter().enumerate().all(|(i, &c)| *s.add(i) as u8 == c);
        (same && *s.add(name.len()) as u8 == b'=').then(|| s.add(name.len() + 1))
    }
}

/// Up to the `=`, if there is something and no `=` in it.
fn name(s: &[u8]) -> Option<&[u8]> {
    (!s.is_empty() && !s.contains(&b'=')).then_some(s)
}

fn get(name: &[u8]) -> Option<*mut c_char> {
    let _held = LOCK.lock();
    all().find_map(|e| value(e, name))
}

/// The lock is not held in malloc, which may itself want to read the environment.
fn add(text: *mut c_char, name: &[u8]) -> bool {
    let mut more: *mut Entry = null_mut();
    let mut size = 0;
    loop {
        let mut ours = LOCK.lock();
        if let Some(e) = all().find(|e| value(e, name).is_some()) {
            e.store(text, Release);
            break;
        }
        let count = all().count();
        // SAFETY: both arrays have room for one more and the null.
        unsafe {
            if count + 2 <= ours.room && __environ.load(Relaxed) == ours.at.load(Relaxed) {
                let e = ours.at.load(Relaxed).add(count);
                (*e.add(1)).store(null_mut(), Relaxed);
                (*e).store(text, Release);
                break;
            }
            if count + 2 <= size {
                for (i, e) in all().enumerate() {
                    more.add(i).write(Entry::new(e.load(Relaxed)));
                }
                more.add(count).write(Entry::new(text));
                more.add(count + 1).write(Entry::new(null_mut()));
                *ours = Ours { at: AtomicPtr::new(more), room: size };
                __environ.store(more, Release);
                more = null_mut();
                break;
            }
            drop(ours);
            free(more.cast());
            size = (count + 32) * 2;
            more = malloc(size * size_of::<Entry>()).cast();
            if more.is_null() {
                return false;
            }
        }
    }
    // SAFETY: nobody has seen it, or it is null.
    unsafe { free(more.cast()) };
    true
}

fn fail(e: c_int) -> c_int {
    // SAFETY: musl's, one for each thread.
    unsafe { *crate::linux::__errno_location() = e };
    -1
}

/// # Safety
/// A C string, as for all of these.
#[no_mangle]
pub unsafe extern "C" fn getenv(s: *const c_char) -> *mut c_char {
    name(CStr::from_ptr(s).to_bytes()).and_then(get).unwrap_or(null_mut())
}

#[no_mangle]
unsafe extern "C" fn setenv(s: *const c_char, to: *const c_char, overwrite: c_int) -> c_int {
    let Some(name) = (!s.is_null()).then(|| CStr::from_ptr(s).to_bytes()).and_then(name) else {
        return fail(EINVAL);
    };
    if overwrite == 0 && get(name).is_some() {
        return 0;
    }
    let to = CStr::from_ptr(to).to_bytes_with_nul();
    let text: *mut u8 = malloc(name.len() + 1 + to.len()).cast();
    if text.is_null() {
        return -1;
    }
    text.copy_from_nonoverlapping(name.as_ptr(), name.len());
    text.add(name.len()).write(b'=');
    text.add(name.len() + 1).copy_from_nonoverlapping(to.as_ptr(), to.len());
    if add(text.cast(), name) { 0 } else { -1 }
}

#[no_mangle]
unsafe extern "C" fn unsetenv(s: *const c_char) -> c_int {
    let Some(name) = (!s.is_null()).then(|| CStr::from_ptr(s).to_bytes()).and_then(name) else {
        return fail(EINVAL);
    };
    let _held = LOCK.lock();
    let mut to = 0;
    for i in 0.. {
        let Some(e) = at(i) else { break };
        if value(e, name).is_none() {
            if let Some(t) = at(to).filter(|_| to != i) {
                t.store(e.load(Relaxed), Release);
            }
            to += 1;
        }
    }
    // What is left at the end is there twice.
    if let Some(e) = at(to) {
        e.store(null_mut(), Release);
    }
    0
}

#[no_mangle]
unsafe extern "C" fn putenv(s: *mut c_char) -> c_int {
    let text = CStr::from_ptr(s).to_bytes();
    match text.iter().position(|&c| c == b'=') {
        Some(n) if n > 0 => if add(s, &text[..n]) { 0 } else { -1 },
        _ => unsetenv(s),
    }
}

#[no_mangle]
extern "C" fn clearenv() -> c_int {
    let _held = LOCK.lock();
    if let Some(e) = at(0) {
        e.store(null_mut(), Release);
    }
    0
}
