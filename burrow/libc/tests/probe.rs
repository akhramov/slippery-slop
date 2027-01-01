//! Threads, their memory and unwinding, with musl's own functions where Rust has others. With an
//! argument a thread crashes, which has to take the others with it.
#![feature(rustc_private)]
extern crate libc;

mod check;

use check::{time, *};
use libc::*;
use std::cell::{Cell, UnsafeCell};
use std::ffi::CStr;
use std::hint::black_box;
use std::panic::{catch_unwind, resume_unwind, set_hook};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicI32, AtomicU32, AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;
use std::thread;

const THREADS: usize = 8;

static CONSTRUCTED: AtomicI32 = AtomicI32::new(0);

extern "C" fn construct() {
    CONSTRUCTED.store(42, SeqCst);
}

#[used]
#[link_section = ".init_array"]
static CONSTRUCT: extern "C" fn() = construct;

/// musl's mutex, with a condition variable and what they guard
struct Guarded<T> {
    mutex: UnsafeCell<pthread_mutex_t>,
    changed: UnsafeCell<pthread_cond_t>,
    value: UnsafeCell<T>,
}

unsafe impl<T: Send> Sync for Guarded<T> {}

impl<T> Guarded<T> {
    const fn new(value: T) -> Self {
        Guarded {
            mutex: UnsafeCell::new(PTHREAD_MUTEX_INITIALIZER),
            changed: UnsafeCell::new(PTHREAD_COND_INITIALIZER),
            value: UnsafeCell::new(value),
        }
    }

    fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        unsafe {
            pthread_mutex_lock(self.mutex.get());
            let r = f(&mut *self.value.get());
            pthread_mutex_unlock(self.mutex.get());
            r
        }
    }

    /// Does it once that is so.
    fn when(&self, ready: impl Fn(&T) -> bool, f: impl FnOnce(&mut T)) {
        unsafe {
            pthread_mutex_lock(self.mutex.get());
            while !ready(&*self.value.get()) {
                pthread_cond_wait(self.changed.get(), self.mutex.get());
            }
            f(&mut *self.value.get());
            pthread_cond_broadcast(self.changed.get());
            pthread_mutex_unlock(self.mutex.get());
        }
    }

    /// Nobody tells, so how long it took to say ETIMEDOUT, in milliseconds.
    fn time_out(&self, ms: i64) -> Option<i64> {
        unsafe {
            let start = time(CLOCK_MONOTONIC);
            let end = time(CLOCK_REALTIME) + ms * 1_000_000;
            let end = timespec { tv_sec: end / 1_000_000_000, tv_nsec: end % 1_000_000_000 };
            pthread_mutex_lock(self.mutex.get());
            let r = pthread_cond_timedwait(self.changed.get(), self.mutex.get(), &end);
            pthread_mutex_unlock(self.mutex.get());
            (r == ETIMEDOUT).then(|| (time(CLOCK_MONOTONIC) - start) / 1_000_000)
        }
    }
}

static UNWOUND: AtomicUsize = AtomicUsize::new(0);

struct Guard;

impl Drop for Guard {
    fn drop(&mut self) {
        UNWOUND.fetch_add(1, SeqCst);
    }
}

#[inline(never)]
fn dive(depth: usize, id: usize) -> usize {
    let _guard = Guard;
    if depth == 0 {
        resume_unwind(Box::new(id));
    }
    dive(black_box(depth - 1), id) + 1
}

fn caught(depth: usize, id: usize) -> bool {
    catch_unwind(|| dive(depth, id)).is_err_and(|e| e.downcast_ref() == Some(&id))
}

extern "C" {
    fn __cxa_thread_atexit(f: extern "C" fn(*mut c_void), object: *mut c_void, dso: *mut c_void) -> c_int;
    fn __cxa_get_globals() -> *mut c_void;
}

static CLOSED: AtomicUsize = AtomicUsize::new(0);

struct Local(Cell<usize>);

impl Drop for Local {
    fn drop(&mut self) {
        CLOSED.fetch_add(self.0.get(), SeqCst);
    }
}

thread_local! {
    static PLAIN: Cell<usize> = const { Cell::new(5) };
    static LOCAL: Local = const { Local(Cell::new(7)) };
}

/// What C++ registers for its own variables. They still have their value then.
extern "C" fn at_end(object: *mut c_void) {
    if PLAIN.get() == object as usize {
        CLOSED.fetch_add(100, SeqCst);
    }
}

fn locals() {
    PLAIN.set(100);
    let main = unsafe { __cxa_get_globals() } as usize;
    let ok = on_threads(THREADS, |id| {
        let fresh = PLAIN.get() == 5 && LOCAL.with(|l| l.0.replace(1)) == 7;
        PLAIN.set(id);
        unsafe {
            __cxa_thread_atexit(at_end, id as *mut c_void, null_mut());
            let own = __cxa_get_globals().cast::<usize>();
            let empty = own.read() == 0;
            own.write(id + 1);
            (0..50).for_each(|_| thread::yield_now());
            let same = own.read() == id + 1 && own as usize == main;
            own.write(0);
            fresh && PLAIN.get() == id && empty && same
        }
    });
    let main_is_empty = unsafe { (main as *const usize).read() } == 0;
    check("thread_local is separate", ok && PLAIN.get() == 100 && main_is_empty);
    check("thread_local is destroyed with its thread", CLOSED.load(SeqCst) == THREADS * 101);
}

fn threads() {
    let counter = Guarded::new(0);
    on_threads(THREADS, |_| {
        (0..20000).for_each(|_| counter.with(|n| *n += 1));
        true
    });
    check("8 threads and a mutex", counter.with(|n| *n) == THREADS * 20000);

    let turn = Guarded::new(0);
    on_threads(THREADS, |id| {
        (0..500).for_each(|_| turn.when(|n| n % THREADS == id, |n| *n += 1));
        true
    });
    check("8 threads taking turns with a condition variable", turn.with(|n| *n) == THREADS * 500);
    check("condition variable times out", turn.time_out(100).is_some_and(|ms| (90..2000).contains(&ms)));

    let ok = on_threads(THREADS, |id| (0..200).all(|i| caught(i % 30, id * 1000 + i)));
    check("8 threads unwinding at once", ok);
    let e = thread::spawn(|| dive(5, 1)).join();
    check("a panic handed to another thread", e.is_err_and(|e| e.downcast_ref() == Some(&1usize)));

    let mine = unsafe { (getpid(), gettid()) };
    let ids = Guarded::new(vec![mine.1]);
    let ok = on_threads(THREADS, |_| {
        let (pid, tid) = unsafe { (getpid(), gettid()) };
        ids.with(|ids| ids.push(tid));
        nap(50); // or a number may be used again
        pid == mine.0
    });
    let different = ids.with(|ids| {
        ids.sort();
        ids.windows(2).all(|w| w[0] != w[1])
    });
    check("getpid is the same in all threads, and gettid is not", ok && different && mine.0 == mine.1);

    locals();

    let good = AtomicUsize::new(0);
    (0..40).for_each(|_| {
        on_threads(THREADS, |_| good.fetch_add(1, SeqCst) < 320);
    });
    check("320 threads come and go", good.load(SeqCst) == 320);

    let ok = on_threads(THREADS, |id| {
        (0..300).all(|i| {
            let v = black_box(vec![id; 1000 + 997 * (i % 100)]);
            v.iter().all(|&x| x == id)
        })
    });
    check("8 threads allocating", ok);

    let done = Arc::new(AtomicU32::new(0));
    let theirs = done.clone();
    thread::spawn(move || unsafe {
        theirs.store(1, SeqCst);
        syscall(SYS_futex, theirs.as_ptr(), FUTEX_WAKE, 1);
    });
    while done.load(SeqCst) == 0 {
        unsafe { syscall(SYS_futex, done.as_ptr(), FUTEX_WAIT, 0, null_mut::<timespec>()) };
    }
    check("futex and a detached thread", done.load(SeqCst) == 1);
}

#[no_mangle]
unsafe extern "C" fn main(argc: c_int, argv: *const *const c_char) -> c_int {
    if argc > 1 {
        let _ = thread::spawn(|| unsafe { black_box(8 as *mut c_int).write_volatile(1) }).join();
        return 0;
    }
    set_hook(Box::new(|_| ()));
    check("arguments", argc == 1 && !CStr::from_ptr(*argv).is_empty());
    check("constructors before main", CONSTRUCTED.load(SeqCst) == 42);
    let mut text = [0 as c_char; 64];
    snprintf(text.as_mut_ptr(), text.len(), c"%.3f".as_ptr(), 1.0 / argc as f64 + 0.5);
    check("floating point", CStr::from_ptr(text.as_ptr()) == c"1.500");
    check("dividing by zero is not fatal", 1.0 / black_box(0.0) > 1e300);
    check("panic across 100 frames", caught(100, 0));
    check("what is on the way is dropped", UNWOUND.load(SeqCst) == 101);
    check("too much memory", black_box(malloc(1 << 45)).is_null());
    threads();
    result()
}
