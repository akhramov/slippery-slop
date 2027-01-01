//! Descriptor numbers: which object has which, and those of the kernel's that have to be waited for.

use crate::files::NUMBERS;
use crate::mapped::OpenMemory;
use crate::objects::*;
use crate::p9::{self, *};
use crate::bytes::Socket;
use crate::program::{self, Program};
use crate::signals;
use crate::shared::*;
use crate::stat::device;
use core::cell::Cell;
use core::ffi::{c_int, c_void};
use core::sync::atomic::Ordering::*;
use crate::linux::*;

/// Marks of numbers
pub const CLOEXEC: u8 = 1;
/// It is ours, and the program can neither close nor replace it.
pub const KEPT: u8 = 2;

/// While a number is given out or away, and while forking.
pub static LOCK: Spin<()> = Spin::new(());

fn is_number(fd: c_int) -> bool {
    (0..NUMBERS as c_int).contains(&fd)
}

impl Program {
    pub fn object(&self, fd: c_int) -> Link<Object> {
        // SAFETY: what is there is an object, until it is taken out again.
        is_number(fd).then(|| unsafe { Ptr::at(self.slot[fd as usize].load(Acquire) as usize) }).flatten()
    }

    pub fn set_object(&self, fd: c_int, o: Link<Object>) {
        self.slot[fd as usize].store(o.map_or(core::ptr::null_mut(), Ptr::as_ptr), Release);
    }

    pub fn mark(&self, fd: c_int) -> u8 {
        if is_number(fd) { self.mark[fd as usize].load(Relaxed) } else { 0 }
    }

    pub fn set_mark(&self, fd: c_int, mark: u8) {
        self.mark[fd as usize].store(mark, Relaxed);
    }
}

/// Whether anybody has it open, we or the kernel.
pub fn is_open(fd: c_int) -> bool {
    me().object(fd).is_some() || device(fd).is_some()
}

/// Gives it a number, and the caller's hold on it with that.
pub fn install(o: Ptr<Object>, cloexec: bool) -> Result {
    let _numbers = LOCK.lock();
    let fd = p9::open(c"/dev/null", O_RDWR).map_err(or(EMFILE));
    let s = enter();
    match fd {
        Ok(fd) if is_number(fd) => {
            me().set_mark(fd, cloexec as u8 * CLOEXEC);
            me().set_object(fd, Some(o));
            return Ok(fd as usize);
        }
        Ok(fd) => _ = p9::close(fd),
        Err(_) => (),
    }
    s.drop_object(o);
    Err(fd.err().unwrap_or(Errno(EMFILE)))
}

pub fn close(fd: c_int) -> Result {
    if !is_number(fd) || me().mark(fd) & KEPT != 0 {
        return Err(Errno(EBADF));
    }
    if me().object(fd).is_none() {
        me().set_mark(fd, 0);
        return p9::close(fd).map_err(|_| Errno(EBADF));
    }
    let _numbers = LOCK.lock();
    let s = enter();
    let o = me().object(fd);
    me().set_object(fd, None);
    me().set_mark(fd, 0);
    if let Some(o) = o {
        s.drop_object(o);
    }
    drop(s);
    let _ = p9::close(fd);
    Ok(0)
}

/// To the lowest number that is free if there is none.
pub fn dup(from: c_int, to: Option<c_int>, cloexec: bool) -> Result {
    if !is_number(from) || to.is_some_and(|to| !is_number(to) || me().mark(to) & KEPT != 0) {
        return Err(Errno(EBADF));
    }
    let _numbers = LOCK.lock();
    let fd = p9::dup(from, to.unwrap_or(-1)).map_err(or(EBADF))?;
    if !is_number(fd) {
        let _ = p9::close(fd);
        return Err(Errno(EMFILE));
    }
    let s = enter();
    let (o, old) = (me().object(from), me().object(fd));
    if let Some(o) = o {
        o.open.set(o.open.get() + 1);
    }
    me().set_object(fd, o);
    me().set_mark(fd, cloexec as u8 * CLOEXEC);
    if let Some(old) = old {
        s.drop_object(old);
    }
    Ok(fd as usize)
}

/// The lowest number that is free and not below another.
fn dup_above(from: c_int, least: c_int, cloexec: bool) -> Result {
    if !is_number(least) {
        return Err(Errno(EINVAL));
    }
    let mut below = [0; 256];
    let mut n = 0;
    let r = loop {
        match dup(from, None, cloexec) {
            Ok(fd) if (fd as c_int) < least && n < below.len() => {
                below[n] = fd as c_int;
                n += 1;
            }
            r => break r,
        }
    };
    below[..n].iter().for_each(|&fd| _ = close(fd));
    r
}

fn set_cloexec(fd: c_int, on: bool) -> Result {
    if !is_number(fd) || !is_open(fd) {
        return Err(Errno(EBADF));
    }
    me().set_mark(fd, me().mark(fd) & !CLOEXEC | on as u8 * CLOEXEC);
    Ok(0)
}

/// How the kernel has it open.
fn kernel_flags(fd: c_int) -> c_int {
    let path = Text::<32>::of(&[b"/fd/"]).number(fd as u64).and(b"ctl");
    let Ok(text) = read_text::<64>(path.as_c()) else { return O_RDWR };
    // The number, and then how.
    match text.as_bytes().split(|&c| c == b' ').filter(|w| !w.is_empty()).nth(1) {
        Some(b"r") => O_RDONLY,
        Some(b"w") => O_WRONLY,
        _ => O_RDWR,
    }
}

fn set_flags(fd: c_int, flags: c_int) -> Result {
    let known = if signals::on() { O_NONBLOCK | O_ASYNC } else { O_NONBLOCK };
    if me().object(fd).is_none() {
        if device(fd).is_none() {
            return Err(Errno(EBADF));
        }
        if flags & known == 0 || kernel_flags(fd) == O_WRONLY {
            return Ok(0);
        }
        adopt(fd)?;
    }
    let _s = enter();
    if let Some(o) = me().object(fd) {
        o.flags.set(o.flags.get() & !known | flags & known);
    }
    Ok(0)
}

/// # Safety
/// The argument is as fcntl has it.
pub unsafe fn fcntl(fd: c_int, what: c_int, arg: usize) -> Result {
    let open = || if is_open(fd) { Ok(0) } else { Err(Errno(EBADF)) };
    match what {
        F_DUPFD | F_DUPFD_CLOEXEC => dup_above(fd, arg as c_int, what == F_DUPFD_CLOEXEC),
        F_GETFD => open().map(|_| (me().mark(fd) & CLOEXEC) as usize),
        F_SETFD => set_cloexec(fd, arg as c_int & FD_CLOEXEC != 0),
        F_GETFL => {
            let s = enter();
            if let Some(o) = me().object(fd) {
                return Ok(o.flags.get() as usize);
            }
            drop(s);
            open().map(|_| kernel_flags(fd) as usize)
        }
        F_SETFL => set_flags(fd, arg as c_int),
        // Nobody else knows of locks.
        F_SETLK | F_SETLKW | F_OFD_SETLK | F_OFD_SETLKW => open(),
        F_GETLK | F_OFD_GETLK => {
            (*(arg as *mut flock)).l_type = F_UNLCK as i16;
            open()
        }
        F_ADD_SEALS | F_GET_SEALS => {
            let _s = enter();
            let o = me().object(fd).ok_or(Errno(EINVAL))?;
            let What::Memory { seals, .. } = &o.what else { return Err(Errno(EINVAL)) };
            if what == F_GET_SEALS {
                return Ok(seals.get() as usize);
            }
            seals.set(seals.get() | arg as c_int);
            Ok(0)
        }
        _ => Err(Errno(EINVAL)),
    }
}

/// Nothing if the kernel's console may know.
///
/// # Safety
/// The argument is as ioctl has it.
pub unsafe fn ioctl(fd: c_int, what: usize, arg: usize) -> Option<Result> {
    Some(match what as c_int {
        FIOCLEX => set_cloexec(fd, true),
        FIONCLEX => set_cloexec(fd, false),
        FIONBIO => set_flags(fd, if *(arg as *const c_int) != 0 { O_NONBLOCK } else { 0 }),
        FIONREAD => {
            let _s = enter();
            let o = me().object(fd)?;
            let n = o.socket().and_then(Socket::waiting);
            let n = o.net().map_or(n, |net| Some(crate::net::waiting(net, n.unwrap_or(0))));
            n.ok_or(Errno(EINVAL)).map(|n| {
                (arg as *mut c_int).write(n as c_int);
                0
            })
        }
        _ => return None,
    })
}

/// What fstat says, if it is not the kernel's.
pub fn describe(fd: c_int) -> Option<stat> {
    let _s = enter();
    let o = me().object(fd)?;
    // SAFETY: numbers.
    let mut st: stat = unsafe { core::mem::zeroed() };
    let (mut identity, mut kind) = (o.as_ptr() as usize, 0);
    match &o.what {
        What::Socket(s) if s.kernel => return None,
        What::Socket(s) => kind = if s.pipe { S_IFIFO } else { S_IFSOCK },
        What::Memory { memory, .. } => {
            kind = S_IFREG;
            st.st_size = memory.size.get() as i64;
            identity = memory.as_ptr() as usize;
        }
        _ => (),
    }
    st.st_mode = 0o600 | kind;
    st.st_ino = identity as u64 / 64;
    st.st_nlink = 1;
    st.st_uid = 1000;
    st.st_gid = 1000;
    st.st_blksize = 4096;
    Some(st)
}

/// Calls for files that also work on memory with a number, but on nothing else of ours. Nothing if it
/// is the kernel's.
pub fn as_file(fd: c_int, otherwise: c_int, f: impl FnOnce(OpenMemory) -> Result) -> Option<Result> {
    let s = enter();
    let o = me().object(fd)?;
    Some(match &o.what {
        What::Memory { memory, at, .. } => f(OpenMemory { s: &s, o, memory: *memory, at }),
        _ => Err(Errno(otherwise)),
    })
}

/* Descriptors of the kernel's that have to be waited for */

/// A helper process, which reads from the kernel into one end of a pair
pub struct Job {
    links: Links<Job>,
    /// Whose descriptor and process it is
    owner: Ptr<Program>,
    /// The program's end, if that has this as its job
    pub outer: Cell<Link<Object>>,
    /// Nothing when nobody wants it any more
    pub inner: Cell<Link<Object>>,
    pub pid: Cell<u32>,
    pub fd: c_int,
    /// That of the helper for the other direction, until it is started
    pub other: Cell<Link<Job>>,
    pub started: Cell<bool>,
    /// It may be waiting for the kernel.
    pub reading: Cell<bool>,
}

impl In<Program> for Job {
    fn links(&self) -> &Links<Self> {
        &self.links
    }
}

impl Job {
    /// Whether it carries from the program to the kernel.
    pub fn writes(&self) -> bool {
        self.inner.get().is_some_and(|o| o.socket().is_some_and(|s| s.output.get().is_none()))
    }
}

enum Kind {
    Stream,
    Packets,
}

/// Whether a read may block: pipes, connections, the console, and other devices that people serve.
fn may_block(fd: c_int) -> Result<Option<Kind>> {
    let kind = device(fd).ok_or(Errno(EBADF))?;
    let path = fd2path::<256>(fd).unwrap_or(Text::new());
    Ok(match kind {
        b'|' | b'I' => Some(Kind::Stream),
        _ if path.as_bytes().ends_with(b"/cons") => Some(Kind::Stream),
        b'M' if path.as_bytes().starts_with(b"/dev/") => Some(Kind::Packets),
        b'm' | b'b' | b'i' => Some(Kind::Packets),
        _ => None,
    })
}

impl Inside {
    /// The program gets one more, and that the object and the descriptor.
    pub fn job(&self, inner: Ptr<Object>, fd: c_int) -> Link<Job> {
        let j = self.new(Job {
            links: Links::new(),
            owner: me(),
            outer: Cell::new(None),
            inner: Cell::new(Some(inner)),
            pid: Cell::new(0),
            fd,
            other: Cell::new(None),
            started: Cell::new(false),
            reading: Cell::new(false),
        })?;
        me().jobs.append(j);
        Some(j)
    }

    /// The program's end does not want it any more.
    pub fn leave_job(&self, j: Ptr<Job>) {
        j.outer.set(None);
        if let Some(inner) = j.inner.take() {
            self.drop_object(inner);
        }
        if !j.started.get() {
            self.finish_job(j);
        } else if j.reading.get() {
            self.stop(j.pid.get());
        }
    }

    /// Ends one, with the one that it would have started. The descriptor of another program stays
    /// open until that ends.
    pub fn finish_job(&self, j: Ptr<Job>) {
        for j in [j.other.take(), Some(j)].into_iter().flatten() {
            let (fd, owner) = (j.fd, j.owner);
            self.end_job(owner, j);
            if owner == me() {
                close_kept(fd);
            }
        }
    }

    fn end_job(&self, p: Ptr<Program>, j: Ptr<Job>) {
        if let Some(s) = j.outer.take().as_deref().and_then(Object::socket) {
            s.job.set(None);
        }
        if let Some(inner) = j.inner.take() {
            self.drop_object(inner);
        }
        p.jobs.remove(j);
        self.delete(j);
    }

    /// For a program that ends
    pub fn end_jobs(&self, p: Ptr<Program>) {
        p.jobs.iter().for_each(|j| self.end_job(p, j));
    }
}

/// A helper that ends gives up its job.
pub fn end_own_job(at: usize) {
    // SAFETY: work() has put it there.
    let Some(j) = (unsafe { Ptr::<Job>::at(at) }) else { return };
    enter().finish_job(j);
}

pub fn close_kept(fd: c_int) {
    me().set_mark(fd, 0);
    let _ = p9::close(fd);
}

/// What every helper begins with.
///
/// # Safety
/// It is a job that nobody else does. The end of the process ends it.
pub unsafe fn own_job(arg: *mut c_void) -> Ptr<Job> {
    mine(Mine::Helper).store(arg as usize, Relaxed);
    let Some(j) = Ptr::<Job>::at(arg as usize) else { exits(None) };
    let _s = enter();
    j.pid.set(pid());
    j
}

/// Does what may take long. Who closes the program's end stops it.
pub fn waiting<R>(j: Ptr<Job>, f: impl FnOnce() -> R) -> R {
    let s = enter();
    if j.inner.get().is_none() {
        drop(s);
        program::finish();
    }
    j.reading.set(true);
    let r = s.outside(f);
    j.reading.set(false);
    r
}

/// Reads until there is no more, or nobody wants it, and leaves out what is not wanted. Whether
/// reading has failed.
pub fn pump(j: Ptr<Job>, wanted: impl Fn(&[u8]) -> bool) -> bool {
    let mut buf = [0u8; 65536];
    let s = enter();
    while j.inner.get().is_some() {
        j.reading.set(true);
        let n = s.outside(|| pread(j.fd, &mut buf, -1));
        j.reading.set(false);
        let n = match n {
            Ok(n @ 1..) => n,
            // Interrupts are for the program.
            Err(Failed) if signals::on() && failure(EIO) == Errno(EINTR) => continue,
            n => return n.is_err(),
        };
        let Some(inner) = j.inner.get() else { break };
        if !wanted(&buf[..n]) {
            continue;
        }
        let v = iovec { iov_base: buf.as_mut_ptr().cast(), iov_len: n };
        if s.send(inner, &[v], 0, &mut None).is_err() {
            break;
        }
        // So that Emacs hears C-g in a terminal while it is busy.
        if j.outer.get().is_some_and(|o| o.flags.get() & O_ASYNC != 0) {
            s.outside(|| signals::send(SIGIO));
        }
    }
    false
}

/// Runs in the new process, on its own stack.
extern "C" fn work(arg: *mut c_void) {
    // SAFETY: adopt() has made it for this.
    pump(unsafe { own_job(arg) }, |_| true);
    program::finish();
}

/// From now on a helper reads this, and what it has read is waited for. Files are left as they are.
pub fn adopt(fd: c_int) -> Result<()> {
    let Some(kind) = may_block(fd)? else { return Ok(()) };
    let packets = matches!(kind, Kind::Packets);
    let _numbers = LOCK.lock();
    let kernel = p9::dup(fd, -1).map_err(or(EMFILE))?;
    let s = enter();
    let give_up = |e| {
        let _ = p9::close(kernel);
        e
    };
    if !is_number(kernel) || me().object(fd).is_some() {
        let r = if is_number(kernel) { Ok(()) } else { Err(Errno(EMFILE)) };
        return give_up(r);
    }
    let end = |kernel| s.object(What::Socket(Socket::new(packets, !packets, SOCK_STREAM, kernel)), O_RDWR);
    let (outer, inner) = (end(true), end(false));
    let job = inner.and_then(|i| s.job(i, kernel));
    let (Some(o), Some(i), Some(j)) = (outer, inner, job) else { return give_up(Err(Errno(ENOMEM))) };
    if !s.connect(i, o, if packets { LARGE } else { SMALL }) {
        s.drop_object(o);
        s.end_job(me(), j);
        return give_up(Err(Errno(ENOMEM)));
    }
    j.started.set(true);
    if let Some(socket) = o.socket() {
        socket.job.set(Some(j));
        j.outer.set(Some(o));
    }
    me().set_mark(kernel, KEPT | CLOEXEC);
    me().set_object(fd, Some(o));
    drop(s);
    if program::helper(work, j.as_ptr().cast()) {
        return Ok(());
    }
    let s = enter();
    me().set_object(fd, None);
    me().set_mark(kernel, 0);
    s.end_job(me(), j);
    s.drop_object(o);
    drop(s);
    give_up(Err(Errno(EAGAIN)))
}
