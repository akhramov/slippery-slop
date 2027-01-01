//! Plan 9's system calls, and what every process has to itself.
//!
//! Failures have no numbers there, but sentences, which are only looked at when somebody asks.

use core::cell::UnsafeCell;
use core::ffi::{c_int, CStr};
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicPtr, AtomicU32, AtomicU64, AtomicUsize, Ordering::*};

extern "C" {
    fn __p9_call(n: isize, a: isize, b: isize, c: isize, d: isize, e: isize) -> isize;
}

/// The numbers of the system calls: see /sys/src/libc/9syscall/sys.h.
#[derive(Clone, Copy)]
pub enum Call {
    Chdir = 3,
    Close = 4,
    Dup = 5,
    Exec = 7,
    Exits = 8,
    Segbrk = 12,
    Open = 14,
    Sleep = 17,
    Rfork = 19,
    Pipe = 21,
    Create = 22,
    Fd2path = 23,
    Remove = 25,
    Notify = 28,
    Segattach = 30,
    Segfree = 32,
    Segflush = 33,
    Semacquire = 37,
    Semrelease = 38,
    Seek = 39,
    Errstr = 41,
    Stat = 42,
    Fstat = 43,
    Wstat = 44,
    Fwstat = 45,
    Await = 47,
    Pread = 50,
    Pwrite = 51,
    Tsemacquire = 52,
    Nsec = 53,
}

/// # Safety
/// The kernel follows the pointers among the arguments.
pub unsafe fn call(n: Call, a: isize, b: isize, c: isize, d: isize) -> isize {
    __p9_call(n as isize, a, b, c, d, 0)
}

pub const PAGE: usize = 4096;

/// An error as Linux has it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Errno(pub c_int);

pub type Result<T = usize> = core::result::Result<T, Errno>;

/// A Plan 9 call that failed. Why is asked for with `or`.
#[derive(Debug)]
pub struct Failed;

/// What went wrong in the last call, or else this. File servers have their own sentences.
pub fn or(otherwise: c_int) -> impl Fn(Failed) -> Errno {
    move |_| failure(otherwise)
}

/// What the last call that failed has said. It is only there once.
pub fn reason() -> Text<128> {
    let mut text = Text::new();
    // SAFETY: it writes no more than the length.
    unsafe { call(Call::Errstr, text.bytes.as_mut_ptr() as isize, 128, 0, 0) };
    text.len = until_nul(&text.bytes).len();
    text
}

pub fn failure(otherwise: c_int) -> Errno {
    use crate::linux::*;
    const KNOWN: [(&[u8], c_int); 21] = [
        (b"not exist", ENOENT),
        (b"not found", ENOENT),
        (b"no such", ENOENT),
        (b"permission", EACCES),
        (b"already exists", EEXIST),
        (b"file exists", EEXIST),
        (b"not a directory", ENOTDIR),
        (b"is a directory", EISDIR),
        (b"not empty", ENOTEMPTY),
        (b"bad fd", EBADF),
        (b"fd out of range", EBADF),
        (b"interrupted", EINTR),
        (b"refused", ECONNREFUSED),
        (b"timed out", ETIMEDOUT),
        (b"hungup", EPIPE),
        (b"closed pipe", EPIPE),
        (b"read only", EROFS),
        (b"no free file desc", EMFILE),
        (b"in use", EADDRINUSE),
        (b"no route", ENETUNREACH),
        (b"not a local", EADDRNOTAVAIL),
    ];
    let text = reason();
    Errno(KNOWN.iter().find(|k| within(text.as_bytes(), k.0)).map_or(otherwise, |k| k.1))
}

pub fn checked(r: isize) -> core::result::Result<usize, Failed> {
    usize::try_from(r).map_err(|_| Failed)
}

pub fn open(path: &CStr, mode: c_int) -> core::result::Result<c_int, Failed> {
    // SAFETY: a string that ends.
    checked(unsafe { call(Call::Open, path.as_ptr() as isize, mode as isize, 0, 0) }).map(|n| n as c_int)
}

pub fn create(path: &CStr, mode: c_int, perm: u32) -> core::result::Result<c_int, Failed> {
    // SAFETY: as above.
    checked(unsafe { call(Call::Create, path.as_ptr() as isize, mode as isize, perm as isize, 0) }).map(|n| n as c_int)
}

pub fn close(fd: c_int) -> core::result::Result<usize, Failed> {
    // SAFETY: no pointers.
    checked(unsafe { call(Call::Close, fd as isize, 0, 0, 0) })
}

/// To the lowest number that is free if that is -1.
pub fn dup(from: c_int, to: c_int) -> core::result::Result<c_int, Failed> {
    // SAFETY: no pointers.
    checked(unsafe { call(Call::Dup, from as isize, to as isize, 0, 0) }).map(|n| n as c_int)
}

pub fn remove(path: &CStr) -> core::result::Result<usize, Failed> {
    // SAFETY: a string that ends.
    checked(unsafe { call(Call::Remove, path.as_ptr() as isize, 0, 0, 0) })
}

pub fn chdir(path: &CStr) -> core::result::Result<usize, Failed> {
    // SAFETY: as above.
    checked(unsafe { call(Call::Chdir, path.as_ptr() as isize, 0, 0, 0) })
}

pub fn pipe() -> core::result::Result<[c_int; 2], Failed> {
    let mut fd = [0; 2];
    // SAFETY: it writes two numbers.
    checked(unsafe { call(Call::Pipe, fd.as_mut_ptr() as isize, 0, 0, 0) }).map(|_| fd)
}

/// The kernel wants one that is good even for no bytes, for which both C and Rust pass anything. To read,
/// it has to be one that can be written.
fn address(at: *const u8, len: usize) -> isize {
    static ANY: AtomicU64 = AtomicU64::new(0);
    if len == 0 { ANY.as_ptr() as isize } else { at as isize }
}

/// At the descriptor's own position if that is -1.
pub fn pread(fd: c_int, to: &mut [u8], at: i64) -> core::result::Result<usize, Failed> {
    // SAFETY: the memory is ours to write.
    unsafe { pread_raw(fd, to.as_mut_ptr(), to.len(), at) }
}

pub fn pwrite(fd: c_int, from: &[u8], at: i64) -> core::result::Result<usize, Failed> {
    // SAFETY: the memory is ours to read.
    unsafe { pwrite_raw(fd, from.as_ptr(), from.len(), at) }
}

/// # Safety
/// The memory has to be the caller's. The kernel fails politely where there is none.
pub unsafe fn pread_raw(fd: c_int, to: *mut u8, len: usize, at: i64) -> core::result::Result<usize, Failed> {
    checked(call(Call::Pread, fd as isize, address(to, len), len as isize, at as isize))
}

/// # Safety
/// As above.
pub unsafe fn pwrite_raw(fd: c_int, from: *const u8, len: usize, at: i64) -> core::result::Result<usize, Failed> {
    checked(call(Call::Pwrite, fd as isize, address(from, len), len as isize, at as isize))
}

pub fn seek(fd: c_int, to: i64, whence: c_int) -> core::result::Result<usize, Failed> {
    let mut at = 0i64;
    // SAFETY: it writes one number.
    checked(unsafe { call(Call::Seek, &raw mut at as isize, fd as isize, to as isize, whence as isize) }).map(|_| at as usize)
}

/// The path that it was opened with.
pub fn fd2path<const N: usize>(fd: c_int) -> core::result::Result<Text<N>, Failed> {
    let mut path = Text::new();
    // SAFETY: it writes no more than the length.
    checked(unsafe { call(Call::Fd2path, fd as isize, path.bytes.as_mut_ptr() as isize, N as isize, 0) })?;
    path.len = until_nul(&path.bytes).len();
    Ok(path)
}

/// A file by its name, or an open one.
#[derive(Clone, Copy)]
pub enum File<'a> {
    Path(&'a CStr),
    Open(c_int),
}

/// The entry of a file in its folder, as stat(5) has it.
pub fn stat(file: File, to: &mut [u8]) -> core::result::Result<usize, Failed> {
    let (n, what) = match file {
        File::Path(p) => (Call::Stat, p.as_ptr() as isize),
        File::Open(fd) => (Call::Fstat, fd as isize),
    };
    // SAFETY: the memory is ours to write.
    checked(unsafe { call(n, what, to.as_mut_ptr() as isize, to.len() as isize, 0) })
}

pub fn wstat(file: File, from: &[u8]) -> core::result::Result<usize, Failed> {
    let (n, what) = match file {
        File::Path(p) => (Call::Wstat, p.as_ptr() as isize),
        File::Open(fd) => (Call::Fwstat, fd as isize),
    };
    // SAFETY: the memory is ours to read.
    checked(unsafe { call(n, what, from.as_ptr() as isize, from.len() as isize, 0) })
}

/// Gives up the processor if that is 0.
pub fn sleep(ms: usize) {
    // SAFETY: no pointers.
    unsafe { call(Call::Sleep, ms as isize, 0, 0, 0) };
}

/// Since 1970.
pub fn nsec() -> i64 {
    // SAFETY: no pointers.
    unsafe { call(Call::Nsec, 0, 0, 0, 0) as i64 }
}

pub enum Acquired {
    Yes,
    Timeout,
    Interrupted,
}

/// For ever if there is no number of milliseconds.
pub fn semacquire(s: &AtomicI32, ms: Option<usize>) -> Acquired {
    // SAFETY: the word is there for as long as it is borrowed.
    let r = unsafe {
        match ms {
            Some(ms) => call(Call::Tsemacquire, s.as_ptr() as isize, ms as isize, 0, 0),
            None => call(Call::Semacquire, s.as_ptr() as isize, 1, 0, 0),
        }
    };
    match r {
        1 => Acquired::Yes,
        0 => Acquired::Timeout,
        _ => Acquired::Interrupted,
    }
}

/// The one who waits may take the word away as soon as this has been done, so it is no reference.
pub fn semrelease(s: *const AtomicI32) {
    // SAFETY: the kernel checks the address, and it is still there when the call is made.
    unsafe { call(Call::Semrelease, s as isize, 1, 0, 0) };
}

pub fn exits(text: Option<&CStr>) -> ! {
    loop {
        // SAFETY: a string that ends, or nothing.
        unsafe { call(Call::Exits, text.map_or(0, |t| t.as_ptr() as isize), 0, 0, 0) };
    }
}

/// Pages that are given back read as zero. Only for whole pages, less than 4 GB.
///
/// # Safety
/// What was there is lost.
pub unsafe fn segfree(at: usize, len: usize) -> bool {
    call(Call::Segfree, at as isize, len as isize, 0, 0) >= 0
}

pub fn segattach(flags: isize, class: &CStr, at: usize, len: usize) -> bool {
    // SAFETY: a new segment does not replace anything.
    unsafe { call(Call::Segattach, flags, class.as_ptr() as isize, at as isize, len as isize) == at as isize }
}

/// Makes the segment at the address so large. Where it begins if that is 0.
pub fn segbrk(at: usize, end: usize) -> isize {
    // SAFETY: ours only grow.
    unsafe { call(Call::Segbrk, at as isize, end as isize, 0, 0) }
}

/* What the kernel keeps at the end of the stack: see tos.h. */

fn tos<T>(at: usize) -> &'static T {
    // SAFETY: the kernel has put it there in every process. All of these are atomic.
    unsafe { &*(at as *const T) }
}

pub fn pid() -> u32 {
    tos::<AtomicU32>(0x7fff_ffff_eff8).load(Relaxed)
}

/// Of the processor's counter, in a second. 0 if there is none.
pub fn cyclefreq() -> u64 {
    tos::<AtomicU64>(0x7fff_ffff_efe0).load(Relaxed)
}

/// To be added to the counter to get what this process has used.
pub fn pcycles() -> i64 {
    tos::<AtomicI64>(0x7fff_ffff_eff0).load(Relaxed)
}

/* What each process has to itself: its first stack is at the same address in all of them. */

/// The private stack, or rather its lower end. musl reads it to find the thread.
#[no_mangle]
static __p9_private: AtomicPtr<AtomicUsize> = AtomicPtr::new(core::ptr::null_mut());

/// Places on the private stack.
#[derive(Clone, Copy)]
pub enum Mine {
    /// The thread pointer
    Thread,
    /// What to clear when the thread is gone
    Clear,
    /// Its thread-local variables
    Locals,
    /// How often it is inside the memory shared between programs
    Inside,
    /// It was told to die while inside
    Killed,
    /// It is not a thread of the program's: 1, or its job
    Helper,
    /// It is ending the program
    Leaving,
    /// What C++ keeps about exceptions: two words
    Exceptions,
}

pub const PRIVATE: usize = Mine::Exceptions as usize + 2;

pub fn mine(i: Mine) -> &'static AtomicUsize {
    mine_at(i as usize)
}

pub fn mine_at(i: usize) -> &'static AtomicUsize {
    // SAFETY: _start has made room for all of them.
    unsafe { &*__p9_private.load(Relaxed).add(i) }
}

/* Locks */

/// A lock that spins, and what it guards. Between threads only: see `shared` for programs.
pub struct Spin<T> {
    held: AtomicBool,
    value: UnsafeCell<T>,
}

// SAFETY: one thread at a time gets at the value.
unsafe impl<T: Send> Sync for Spin<T> {}

pub struct Held<'a, T>(&'a Spin<T>);

impl<T> Spin<T> {
    pub const fn new(value: T) -> Self {
        Spin { held: AtomicBool::new(false), value: UnsafeCell::new(value) }
    }

    pub fn lock(&self) -> Held<'_, T> {
        spin(&self.held);
        Held(self)
    }

    /// # Safety
    /// The caller has it, and has forgotten what lock() returned.
    pub unsafe fn release(&self) {
        self.held.store(false, Release);
    }
}

impl<T> Deref for Held<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: we have the lock.
        unsafe { &*self.0.value.get() }
    }
}

impl<T> DerefMut for Held<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: we have the lock, and this borrows it.
        unsafe { &mut *self.0.value.get() }
    }
}

impl<T> Drop for Held<'_, T> {
    fn drop(&mut self) {
        self.0.held.store(false, Release);
    }
}

pub fn spin(held: &AtomicBool) {
    let mut n = 0;
    while held.swap(true, Acquire) {
        n += 1;
        if n < 100 {
            core::hint::spin_loop();
        } else {
            sleep(0);
        }
    }
}

/* Text */

pub fn until_nul(s: &[u8]) -> &[u8] {
    s.split(|&c| c == 0).next().unwrap_or(s)
}

pub fn within(s: &[u8], part: &[u8]) -> bool {
    s.windows(part.len()).any(|w| w == part)
}

/// The number at the beginning, after spaces.
pub fn decimal(s: &[u8]) -> u64 {
    let digits = s.iter().skip_while(|&&c| c == b' ').take_while(|c| c.is_ascii_digit());
    digits.fold(0, |v, c| v.wrapping_mul(10).wrapping_add((c - b'0') as u64))
}

/// A short text that also is a C string. What does not fit is left out.
#[derive(Clone, Copy)]
pub struct Text<const N: usize> {
    bytes: [u8; N],
    len: usize,
}

impl<const N: usize> Text<N> {
    pub const fn new() -> Self {
        Text { bytes: [0; N], len: 0 }
    }

    pub fn of(parts: &[&[u8]]) -> Self {
        parts.iter().fold(Self::new(), |t, p| t.and(p))
    }

    pub fn and(mut self, more: &[u8]) -> Self {
        self.push(more);
        self
    }

    pub fn number(self, mut v: u64) -> Self {
        let mut digits = [0; 20];
        let mut i = digits.len();
        loop {
            i -= 1;
            digits[i] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 {
                return self.and(&digits[i..]);
            }
        }
    }

    pub fn hex(self, v: u64) -> Self {
        let digits = (v.max(1).ilog2() / 4) as i32;
        (0..=digits).rev().fold(self, |t, i| t.and(&[b"0123456789abcdef"[(v >> (4 * i) & 15) as usize]]))
    }

    /// Whether all of it fitted.
    pub fn push(&mut self, more: &[u8]) -> bool {
        let n = more.len().min(N - 1 - self.len);
        self.bytes[self.len..self.len + n].copy_from_slice(&more[..n]);
        self.len += n;
        self.bytes[self.len] = 0;
        n == more.len()
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }

    pub fn as_c(&self) -> &CStr {
        // There may be zeros in it, and then it ends there.
        CStr::from_bytes_until_nul(&self.bytes).unwrap_or(c"")
    }
}

impl<const N: usize> core::fmt::Write for Text<N> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        if self.push(s.as_bytes()) { Ok(()) } else { Err(core::fmt::Error) }
    }
}

/// On the standard error output.
pub fn say(s: &[u8]) {
    let _ = pwrite(2, s, -1);
}

/// A small file as text.
pub fn read_text<const N: usize>(path: &CStr) -> core::result::Result<Text<N>, Failed> {
    let fd = open(path, crate::linux::O_RDONLY)?;
    let mut text = Text::new();
    let n = pread(fd, &mut text.bytes[..N - 1], 0);
    let _ = close(fd);
    text.len = n?;
    text.bytes[text.len] = 0;
    Ok(text)
}
