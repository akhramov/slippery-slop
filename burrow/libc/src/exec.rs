//! execve. The program record in shared memory stays, and with it what each number is, so another
//! program of ours goes on where this one was: `register` finds it by the number of the process.
//!
//! Programs of the system know nothing of that. They run in a child, while this process waits to say
//! in our way how they have ended, and carries bytes between their first three descriptors and ours.

use crate::bytes::Receipt;
use crate::files;
use crate::linux::*;
use crate::memory::take;
use crate::numbers::{close_kept, CLOEXEC};
use crate::objects::Object;
use crate::p9::{self, *};
use crate::program::{self, end_group, me_alone};
use crate::shared::*;
use crate::start::{Strings, ENVIRONMENT, TEXT};
use crate::stat::Path;
use core::ffi::{c_char, c_int, c_void, CStr};
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering::*};

const OEXEC: c_int = 3;
const RFENVG: isize = 1 << 1;
const RFFDG: isize = 1 << 2;
const RFPROC: isize = 1 << 4;
/// What our programs have right behind their first instruction: see process.rs.
pub const MARK: &[u8] = b"libc for 9front";

type List = *const *const c_char;

/// Whether it is one of ours, if it is a program at all.
fn is_ours(path: &CStr) -> Result<bool> {
    let fd = p9::open(path, OEXEC).map_err(or(EACCES))?;
    let _ = p9::close(fd);
    // Some may be run but not read.
    let Ok(fd) = p9::open(path, O_RDONLY) else { return Ok(false) };
    let mut head = [0u8; 40];
    let mut first = [0u8; 64];
    let n = pread(fd, &mut head, 0).unwrap_or(0);
    let entry = u32::from_be_bytes([head[20], head[21], head[22], head[23]]) as usize;
    let more = pread(fd, &mut first, entry.saturating_sub(TEXT) as i64).unwrap_or(0);
    let _ = p9::close(fd);
    let is_program = n == head.len() && head[..4] == [0, 0, 0x8a, 0x97];
    if !is_program && !head.starts_with(b"#!") {
        return Err(Errno(ENOEXEC));
    }
    Ok(is_program && within(&first[..more], MARK))
}

/// From the root, as the program will ask for it as /proc/self/exe.
fn whole(path: &CStr) -> Result<Path> {
    let path = match files::link(path) {
        Ok(to) => to,
        Err(Errno(EINVAL)) => Path::of(&[path.to_bytes()]),
        Err(e) => return Err(e),
    };
    if path.as_bytes().starts_with(b"/") {
        return Ok(path);
    }
    Ok(files::folder()?.and(b"/").and(path.as_bytes()))
}

/// The variables get into /env, of which this program has a copy from now on. Those that are as they
/// were stay, as lists of rc's would become one word.
unsafe fn set_environment(all: List) -> Result<()> {
    checked(call(Call::Rfork, RFENVG, 0, 0, 0)).map_err(or(EAGAIN))?;
    let room = take(ENVIRONMENT).ok_or(Errno(ENOMEM))?;
    let mut old = Strings::new(core::slice::from_raw_parts_mut(room as *mut u8, ENVIRONMENT));
    old.read();
    let new = || (0..).map(|i| *all.add(i)).take_while(|s| !all.is_null() && !s.is_null()).map(|s| CStr::from_ptr(s));
    let name = |s: &[u8]| s.iter().position(|&c| c == b'=').unwrap_or(s.len());
    for s in old.iter() {
        let n = name(s) + 1;
        if !new().any(|t| t.to_bytes().starts_with(&s[..n])) {
            let _ = p9::remove(Text::<300>::of(&[b"/env/", &s[..n - 1]]).as_c());
        }
    }
    for s in new() {
        let text = s.to_bytes();
        let n = name(text);
        if n == 0 || n > 255 || n == text.len() || text[..n].contains(&b'/') || old.iter().any(|o| o == s.to_bytes_with_nul()) {
            continue;
        }
        let path = Text::<300>::of(&[b"/env/", &text[..n]]);
        let fd = p9::create(path.as_c(), O_WRONLY, 0o666).map_err(or(E2BIG))?;
        let r = if n + 1 < text.len() { pwrite(fd, &text[n + 1..], -1) } else { Ok(0) };
        let _ = p9::close(fd);
        r.map_err(or(E2BIG))?;
    }
    let _ = crate::memory::give(room, ENVIRONMENT);
    Ok(())
}

/// Closes what does not go on, as the program that is there now would not know of it.
fn leave(keep: impl Fn(c_int) -> bool) {
    let s = enter();
    let p = me();
    s.leave_memory(p);
    p.jobs.iter().for_each(|j| s.finish_job(j));
    for fd in 0..files::NUMBERS as c_int {
        let (o, mark) = (p.object(fd), p.mark(fd));
        // Its helper was this program's, but the number is the kernel's.
        let is_kernels = o.is_some_and(|o| o.socket().is_some_and(|s| s.kernel));
        let closed = !keep(fd) || mark & CLOEXEC != 0;
        if let Some(o) = o.filter(|_| closed || is_kernels) {
            p.set_object(fd, None);
            s.drop_object(o);
        }
        if closed {
            close_kept(fd);
        }
    }
}

/// # Safety
/// The lists are of strings, and end with a null.
pub unsafe fn execve(path: &CStr, args: List, env: List) -> Result {
    let path = whole(path)?;
    let ours = is_ours(path.as_c())?;
    // The parent and the system know the program by the number of its first process.
    if me().pid.get() != pid() {
        return Err(Errno(ENOSYS));
    }
    set_environment(env)?;
    let empty = [path.as_c().as_ptr(), core::ptr::null()];
    let args = if args.is_null() || (*args).is_null() { empty.as_ptr() } else { args };
    crate::net::flush();
    me_alone();
    if !ours {
        run(path.as_c(), args);
    }
    program::keep_watching();
    leave(|_| true);
    me().path.set(path);
    call(Call::Exec, path.as_c().as_ptr() as isize, args as isize, 0, 0);
    say(Text::<400>::of(&[path.as_bytes(), b": ", reason().as_bytes(), b"\n"]).as_bytes());
    end_group(b"exec", 127 << 8)
}

/* Programs of the system */

/// What is between one of their descriptors and ours
struct Bridge {
    object: AtomicUsize,
    /// Our end of the pipe, and the other for the program
    end: [AtomicI32; 2],
    done: AtomicBool,
}

static BRIDGES: [Bridge; 3] = [const {
    Bridge { object: AtomicUsize::new(0), end: [const { AtomicI32::new(-1) }; 2], done: AtomicBool::new(true) }
}; 3];

fn bridge(arg: *mut c_void) -> (&'static Bridge, c_int, Ptr<Object>) {
    mine(Mine::Helper).store(1, Relaxed);
    let b = &BRIDGES[arg as usize];
    // SAFETY: the number keeps it, and that stays open.
    let Some(o) = (unsafe { Ptr::at(b.object.load(Acquire)) }) else { exits(None) };
    (b, b.end[0].load(Relaxed), o)
}

extern "C" fn give(arg: *mut c_void) {
    let (_, to, o) = bridge(arg);
    let mut buf = [0u8; 8192];
    loop {
        let v = [iovec { iov_base: buf.as_mut_ptr().cast(), iov_len: buf.len() }];
        let r = enter().receive(o, &v, 0, &mut Receipt::default());
        match r {
            Ok(n @ 1..) if pwrite(to, &buf[..n], -1).is_ok() => (),
            Err(Errno(EAGAIN)) => sleep(10),
            _ => break,
        }
    }
    let _ = p9::close(to);
    program::finish();
}

extern "C" fn take_from(arg: *mut c_void) {
    let (b, from, o) = bridge(arg);
    let mut buf = [0u8; 8192];
    while let Ok(n @ 1..) = pread(from, &mut buf, -1) {
        let mut done = 0;
        while done < n {
            let v = [iovec { iov_base: buf[done..].as_mut_ptr().cast(), iov_len: n - done }];
            let r = enter().send(o, &v, 0, &mut None);
            match r {
                Ok(n) => done += n,
                Err(Errno(EAGAIN)) => sleep(10),
                Err(_) => done = usize::MAX,
            }
        }
        if done == usize::MAX {
            break;
        }
    }
    let _ = p9::close(from);
    b.done.store(true, Release);
    program::finish();
}

/// How wait has it. Programs of the system end with a text, and rc's `exit 3` with "rc 12: 3".
fn status(text: &[u8]) -> c_int {
    let last = text.rsplit(|&c| c == b' ').next().unwrap_or(text);
    match last {
        _ if text.is_empty() => 0,
        n if !n.is_empty() && n.iter().all(u8::is_ascii_digit) => (decimal(n) as c_int & 255) << 8,
        _ if within(text, b"killed") => SIGKILL,
        _ if within(text, b"sys: ") => SIGSEGV,
        _ => 1 << 8,
    }
}

/// Waits for the child. Its text is the last of five words, in quotes if it has blanks.
fn wait_for(child: isize) -> Text<128> {
    let mut buf = [0u8; 512];
    loop {
        // SAFETY: it writes no more than the length.
        let n = unsafe { call(Call::Await, buf.as_mut_ptr() as isize, buf.len() as isize, 0, 0) };
        if n < 0 {
            if within(reason().as_bytes(), b"interrupted") {
                continue;
            }
            return Text::of(&[b"lost"]);
        }
        let message = &buf[..n as usize];
        if decimal(message) == child as u64 {
            let text = message.splitn(5, |&c| c == b' ').nth(4).unwrap_or(b"");
            return Text::of(&[text.strip_prefix(b"'").and_then(|t| t.strip_suffix(b"'")).unwrap_or(text)]);
        }
    }
}

unsafe fn run(path: &CStr, args: List) -> ! {
    let life = me().life();
    // Numbers of ours are open on /dev/null; those of the kernel's go to the child as they are.
    let bridged = |fd: c_int| {
        let o = me().object(fd).filter(|_| fd < 3 && me().mark(fd) & CLOEXEC == 0)?;
        o.socket().filter(|s| !s.kernel).map(|_| o)
    };
    for (fd, b) in BRIDGES.iter().enumerate() {
        let Some(o) = bridged(fd as c_int) else { continue };
        let Ok(ends) = p9::pipe() else { continue };
        b.object.store(o.as_ptr() as usize, Relaxed);
        b.done.store(fd == 0, Relaxed);
        b.end.iter().zip(ends).for_each(|(b, end)| b.store(end, Release));
    }
    let is_end = |fd: c_int, i: usize| BRIDGES.iter().any(|b| b.end[i].load(Relaxed) == fd);
    leave(|fd| fd < 3 || fd == life || is_end(fd, 0) || is_end(fd, 1));

    // The child has copies of all but the shared memory, which it does not touch.
    let child = call(Call::Rfork, RFPROC | RFFDG, 0, 0, 0);
    if child == 0 {
        for (fd, b) in BRIDGES.iter().enumerate() {
            let [ours, theirs] = [&b.end[0], &b.end[1]].map(|e| e.load(Relaxed));
            if theirs >= 0 {
                let _ = (p9::dup(theirs, fd as c_int), p9::close(theirs), p9::close(ours));
            }
        }
        if life != 0 {
            let _ = p9::close(life);
        }
        call(Call::Exec, path.as_ptr() as isize, args as isize, 0, 0);
        let why = reason();
        say(Text::<400>::of(&[path.to_bytes(), b": ", why.as_bytes(), b"\n"]).as_bytes());
        exits(Some(c"127"));
    }
    for (fd, b) in BRIDGES.iter().enumerate().filter(|(_, b)| b.object.load(Relaxed) != 0) {
        let _ = p9::close(b.end[1].load(Relaxed));
        if child < 0 || !program::helper(if fd == 0 { give } else { take_from }, fd as *mut c_void) {
            b.done.store(true, Release);
        }
    }
    let text = if child < 0 { Text::of(&[b"127"]) } else { wait_for(child) };
    // What it has written is still on its way. Its own children may have the pipe open for ever.
    for _ in 0..200 {
        if BRIDGES.iter().all(|b| b.done.load(Acquire)) {
            break;
        }
        sleep(5);
    }
    end_group(text.as_bytes(), status(text.as_bytes()))
}
