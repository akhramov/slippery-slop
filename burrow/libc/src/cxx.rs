//! What libc++abi keeps in thread-local storage of the kind that we do not have, and destructors of
//! thread-local variables, for C++ and Rust. These are linked before the library, which then leaves its
//! own out.

use crate::p9::*;
use core::cell::UnsafeCell;
use core::ffi::{c_int, c_void};
use core::mem::MaybeUninit;
use crate::linux::*;

type Run = unsafe extern "C" fn(*mut c_void);

struct Dtor {
    f: Run,
    object: *mut c_void,
    next: *mut Dtor,
}

struct Key(UnsafeCell<MaybeUninit<pthread_key_t>>);

// SAFETY: written once, before there are threads.
unsafe impl Sync for Key {}

static KEY: Key = Key(UnsafeCell::new(MaybeUninit::zeroed()));

fn key() -> pthread_key_t {
    // SAFETY: a number, which is there since make().
    unsafe { (*KEY.0.get()).assume_init() }
}

extern "C" fn run() {
    // SAFETY: the list is this thread's alone.
    unsafe {
        loop {
            let d: *mut Dtor = pthread_getspecific(key()).cast();
            if d.is_null() {
                return;
            }
            pthread_setspecific(key(), (*d).next.cast());
            ((*d).f)((*d).object);
            free(d.cast());
        }
    }
}

/// musl clears a key before it calls the destructor.
unsafe extern "C" fn at_thread_exit(list: *mut c_void) {
    pthread_setspecific(key(), list);
    run();
}

/// Before anything uses thread-local storage: musl goes through keys in the order they were made, and
/// the destructors have to run while that storage is still there.
extern "C" fn make() {
    // SAFETY: called once by musl, before main.
    unsafe {
        pthread_key_create((*KEY.0.get()).as_mut_ptr(), Some(at_thread_exit));
        atexit(run);
    }
}

#[used]
#[link_section = ".init_array.00101"]
static MAKE: extern "C" fn() = make;

/// The exceptions that are being handled, and how many are on their way.
#[no_mangle]
extern "C" fn __cxa_get_globals() -> *mut c_void {
    mine(Mine::Exceptions).as_ptr().cast()
}

#[no_mangle]
extern "C" fn __cxa_get_globals_fast() -> *mut c_void {
    __cxa_get_globals()
}

#[no_mangle]
unsafe extern "C" fn __cxa_thread_atexit(f: Run, object: *mut c_void, _: *mut c_void) -> c_int {
    let d: *mut Dtor = malloc(size_of::<Dtor>()).cast();
    if d.is_null() {
        return -1;
    }
    d.write(Dtor { f, object, next: pthread_getspecific(key()).cast() });
    pthread_setspecific(key(), d.cast());
    0
}

/// What Rust looks for. Without it, Rust makes a key of its own, which is too late: see make().
#[no_mangle]
unsafe extern "C" fn __cxa_thread_atexit_impl(f: Run, object: *mut c_void, dso: *mut c_void) -> c_int {
    __cxa_thread_atexit(f, object, dso)
}
