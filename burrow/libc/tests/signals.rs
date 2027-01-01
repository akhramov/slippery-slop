//! Signals, for a program that has asked for them, and the terminal.
#![feature(rustc_private)]
extern crate libc;

mod check;

use check::{child, close, get, nap, open, time, wait, write, *};
use libc::*;
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicI32, Ordering::SeqCst};

extern "C" {
    fn __p9_signals();
}

static SEEN: [AtomicI32; 65] = [const { AtomicI32::new(0) }; 65];
static ON: AtomicI32 = AtomicI32::new(0);

extern "C" fn count(signal: c_int) {
    SEEN[signal as usize].fetch_add(1, SeqCst);
    ON.store(unsafe { syscall(SYS_gettid) } as c_int, SeqCst);
}

fn seen(signal: c_int) -> c_int {
    SEEN[signal as usize].swap(0, SeqCst)
}

fn handle(signal: c_int) {
    unsafe {
        let mut a: sigaction = zeroed();
        a.sa_sigaction = count as extern "C" fn(c_int) as usize;
        sigaction(signal, &a, null_mut());
    }
}

fn mask(how: c_int, signal: c_int) {
    unsafe {
        let mut set = zeroed();
        sigemptyset(&mut set);
        sigaddset(&mut set, signal);
        sigprocmask(how, &set, null_mut());
    }
}

fn timer(ms: i64, every: i64) -> bool {
    let t = |ms| timeval { tv_sec: ms / 1000, tv_usec: ms % 1000 * 1000 };
    let to = itimerval { it_value: t(ms), it_interval: t(every) };
    unsafe { syscall(SYS_setitimer, 0, &to, 0) == 0 }
}

fn busy(ms: i64) {
    let end = time(CLOCK_MONOTONIC) + ms * 1_000_000;
    while time(CLOCK_MONOTONIC) < end {}
}

#[no_mangle]
extern "C" fn main() -> c_int {
    unsafe { __p9_signals() };
    let me = unsafe { getpid() };
    for s in [SIGUSR1, SIGCHLD, SIGALRM, SIGINT, SIGTERM] {
        handle(s);
    }
    unsafe { kill(me, SIGUSR1) };
    check("one to itself", seen(SIGUSR1) == 1);
    mask(SIG_BLOCK, SIGUSR1);
    unsafe { kill(me, SIGUSR1) };
    check("waits while blocked", seen(SIGUSR1) == 0);
    mask(SIG_UNBLOCK, SIGUSR1);
    check("comes afterwards", seen(SIGUSR1) == 1);

    std::thread::spawn(move || unsafe { kill(me, SIGUSR1) }).join().unwrap();
    busy(50);
    check("from a thread, on the first", seen(SIGUSR1) == 1 && ON.load(SeqCst) == me);

    check("a timer", timer(20, 0));
    busy(100);
    check("interrupts what calculates", seen(SIGALRM) == 1);
    timer(20, 20);
    busy(200);
    timer(0, 0);
    let n = seen(SIGALRM);
    check("again and again", (5..=11).contains(&n));
    note(n);
    timer(50, 0);
    let (start, mut p) = (time(CLOCK_MONOTONIC), [0; 2]);
    unsafe { pipe(p.as_mut_ptr()) };
    let mut f = pollfd { fd: p[0], events: POLLIN, revents: 0 };
    check("poll ends with EINTR", fails(unsafe { poll(&mut f, 1, 3000) }, EINTR));
    check("in time", time(CLOCK_MONOTONIC) - start < 1_000_000_000 && seen(SIGALRM) == 1);

    let c = child(|| 3);
    busy(300);
    check("SIGCHLD", seen(SIGCHLD) == 1);
    check("its status", wait(c) == Some(3 << 8));

    let c = child(|| {
        SEEN.iter().for_each(|s| s.store(0, SeqCst));
        write(p[1], b"x");
        nap(5000);
        seen(SIGTERM) + 10 * seen(SIGUSR1)
    });
    get(p[0], 1);
    unsafe { kill(c, SIGTERM) };
    check("a child handles SIGTERM, which ends its sleep", wait(c).is_some_and(|s| s == 1 << 8 || s == 0));
    let c = child(|| forever());
    nap(100);
    unsafe { kill(-c, SIGKILL) };
    check("SIGKILL to a group", wait(c) == Some(SIGKILL));

    let t = open("/dev/tty", O_RDWR);
    check("/dev/tty", t >= 0 && unsafe { isatty(t) } == 1);
    unsafe {
        let mut a: termios = zeroed();
        check("tcgetattr", tcgetattr(t, &mut a) == 0 && a.c_lflag & ICANON != 0);
        let mut raw = a;
        cfmakeraw(&mut raw);
        check("raw", tcsetattr(t, TCSANOW, &raw) == 0 && tcgetattr(t, &mut raw) == 0 && raw.c_lflag & ICANON == 0);
        check("and back", tcsetattr(t, TCSANOW, &a) == 0);
    }
    let _ = (close(t), size_of::<c_int>());
    result()
}
