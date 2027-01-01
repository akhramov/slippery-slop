//! What the tests have in common: a line for each thing, and thin covers for the calls they are about.
#![allow(dead_code)]

use libc::{c_int, c_void, timespec};
use std::ffi::CString;
use std::fmt::Display;
use std::io::{stdout, Error, Write};
use std::sync::atomic::{AtomicI32, Ordering::SeqCst};
use std::thread;
use std::time::Duration;

static FAILURES: AtomicI32 = AtomicI32::new(0);

pub fn check(what: &str, ok: bool) {
    let e = Error::last_os_error();
    println!("{} {what}", if ok { "PASS" } else { "FAIL" });
    if !ok {
        println!("     errno: {e}");
        FAILURES.fetch_add(1, SeqCst);
    }
    let _ = stdout().flush();
}

pub fn note(what: impl Display) {
    println!("     {what}");
}

/// What main returns.
pub fn result() -> c_int {
    let failures = FAILURES.load(SeqCst);
    println!("{}", if failures == 0 { "all passed" } else { "some FAILED" });
    let _ = stdout().flush();
    (failures != 0) as c_int
}

pub fn errno() -> c_int {
    Error::last_os_error().raw_os_error().unwrap_or(0)
}

/// Whether a call failed, and for this reason.
pub fn fails(r: impl TryInto<i64>, e: c_int) -> bool {
    r.try_into().is_ok_and(|r| r < 0) && errno() == e
}

pub fn c(s: &str) -> CString {
    CString::new(s).unwrap()
}

pub fn nap(ms: u64) {
    thread::sleep(Duration::from_millis(ms));
}

pub fn forever() -> ! {
    loop {
        nap(1000);
    }
}

/// Whether as many threads all say yes
pub fn on_threads(n: usize, f: impl Fn(usize) -> bool + Sync) -> bool {
    thread::scope(|s| {
        let all: Vec<_> = (0..n).map(|i| { let f = &f; s.spawn(move || f(i)) }).collect();
        all.into_iter().fold(true, |ok, t| t.join().unwrap_or(false) && ok)
    })
}

pub fn time(which: c_int) -> i64 {
    let mut t = timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe { libc::clock_gettime(which, &mut t) };
    t.tv_sec * 1_000_000_000 + t.tv_nsec
}

pub fn read(fd: c_int, buf: &mut [u8]) -> isize {
    unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) }
}

/// What a read gets, if it does not fail
pub fn get(fd: c_int, most: usize) -> Option<Vec<u8>> {
    let mut v = vec![0; most];
    let n = usize::try_from(read(fd, &mut v)).ok()?;
    v.truncate(n);
    Some(v)
}

pub fn gets(fd: c_int, what: &[u8]) -> bool {
    get(fd, 100).is_some_and(|v| v == what)
}

pub fn write(fd: c_int, buf: &[u8]) -> isize {
    unsafe { libc::write(fd, buf.as_ptr().cast(), buf.len()) }
}

pub fn writes(fd: c_int, buf: &[u8]) -> bool {
    write(fd, buf) == buf.len() as isize
}

pub fn close(fd: c_int) -> bool {
    unsafe { libc::close(fd) == 0 }
}

pub fn close_all(fds: &[c_int]) -> bool {
    fds.iter().fold(true, |ok, &fd| close(fd) && ok)
}

pub fn open(path: &str, flags: c_int) -> c_int {
    unsafe { libc::open(c(path).as_ptr(), flags, 0o600) }
}

pub fn stat_of(fd: c_int) -> Option<libc::stat> {
    unsafe {
        let mut st = std::mem::zeroed();
        (libc::fstat(fd, &mut st) == 0).then_some(st)
    }
}

pub fn kind(st: &libc::stat) -> libc::mode_t {
    st.st_mode & libc::S_IFMT
}

pub fn map(len: usize, prot: c_int, flags: c_int, fd: c_int, off: i64) -> Option<*mut u8> {
    let p = unsafe { libc::mmap(std::ptr::null_mut(), len, prot, flags, fd, off) };
    (p != libc::MAP_FAILED).then_some(p.cast())
}

pub fn unmap(p: *mut u8, len: usize) -> bool {
    unsafe { libc::munmap(p.cast::<c_void>(), len) == 0 }
}

/// The number of a child that does this, and ends with what it returns.
pub fn child(f: impl FnOnce() -> c_int) -> libc::pid_t {
    let _ = stdout().flush();
    match unsafe { libc::fork() } {
        0 => {
            let r = f();
            unsafe { libc::_exit(r) }
        }
        pid => pid,
    }
}

/// How the child has ended
pub fn wait(pid: libc::pid_t) -> Option<c_int> {
    let mut status = -1;
    (unsafe { libc::waitpid(pid, &mut status, 0) } == pid).then_some(status)
}
