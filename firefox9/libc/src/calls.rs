//! The system calls that are about descriptors and programs, or may be.

use crate::bytes::Receipt;
use crate::linux::*;
use crate::mapped::{self, OpenMemory};
use crate::net;
use crate::numbers::{self, as_file, dup, install, is_open};
use crate::objects::*;
use crate::p9::*;
use crate::poll::{self, Until};
use crate::program::{self, Action};
use crate::shared::*;
use crate::sockets::{self, pieces};
use core::cell::Cell;
use core::ffi::{c_int, CStr};

/// A string from the program
///
/// # Safety
/// There is one.
pub unsafe fn string<'a>(a: usize) -> &'a CStr {
    CStr::from_ptr(a as *const _)
}

/// Writes it there, if the program wants it.
///
/// # Safety
/// The address is null or has room for it.
pub unsafe fn put<T>(to: usize, v: Result<T>) -> Result {
    let v = v?;
    if to != 0 {
        (to as *mut T).write_unaligned(v);
    }
    Ok(0)
}

fn single(what: What, flags: c_int) -> Result {
    let o = enter().object(what, flags & O_NONBLOCK | O_RDWR).ok_or(Errno(ENFILE))?;
    install(o, flags & O_CLOEXEC != 0)
}

fn new_event(count: usize, flags: c_int) -> Result {
    let what = What::Event { count: Cell::new(count as u32 as u64), semaphore: flags & EFD_SEMAPHORE != 0 };
    single(what, flags)
}

fn new_epoll(flags: c_int) -> Result {
    single(What::Epoll(Epoll { entries: List::new(), ready: List::new() }), flags)
}

impl Inside {
    fn read_event(&self, o: Ptr<Object>, count: &Cell<u64>, semaphore: bool) -> Result<u64> {
        while count.get() == 0 {
            if o.nonblocking() {
                return Err(Errno(EAGAIN));
            }
            self.pause(o, IN, None)?;
        }
        let n = if semaphore { 1 } else { count.get() };
        count.set(count.get() - n);
        self.notify(o, OUT);
        Ok(n)
    }

    fn write_event(&self, o: Ptr<Object>, count: &Cell<u64>, n: u64) -> Result<()> {
        if n == u64::MAX {
            return Err(Errno(EINVAL));
        }
        while count.get().checked_add(n).is_none_or(|sum| sum == u64::MAX) {
            if o.nonblocking() {
                return Err(Errno(EAGAIN));
            }
            self.pause(o, OUT, None)?;
        }
        count.set(count.get() + n);
        if n > 0 {
            self.notify(o, IN);
        }
        Ok(())
    }
}

/// Reads or writes. Nothing if the number is the kernel's.
///
/// # Safety
/// The memory is the program's.
unsafe fn transfer(write: bool, fd: c_int, v: &[iovec]) -> Option<Result> {
    let s = enter();
    let o = me().object(fd)?;
    if o.net().is_some_and(|net| !net.tcp) {
        drop(s);
        let mut m: msghdr = core::mem::zeroed();
        m.msg_iov = v.as_ptr().cast_mut();
        m.msg_iovlen = v.len() as c_int;
        return Some(if write { sockets::send(fd, &m, 0) } else { sockets::receive(fd, &mut m, 0) });
    }
    Some(match &o.what {
        What::Socket(socket) if socket.kernel && write => return None,
        What::Socket(_) if write => s.send(o, v, 0, &mut None),
        What::Socket(_) => {
            let mut receipt = Receipt::default();
            let r = s.receive(o, v, 0, &mut receipt);
            if let Some(rights) = receipt.rights {
                s.delete_rights(rights);
            }
            r
        }
        What::Event { count, semaphore } => match v.first() {
            Some(v) if v.iov_len >= 8 => {
                let number = v.iov_base.cast::<u64>();
                let done = if write {
                    s.write_event(o, count, number.read_unaligned())
                } else {
                    s.read_event(o, count, *semaphore).map(|n| number.write_unaligned(n))
                };
                done.map(|_| 8)
            }
            _ => Err(Errno(EINVAL)),
        },
        What::Memory { memory, at, .. } => OpenMemory { s: &s, o, memory: *memory, at }.transfer(write, v, None),
        _ => Err(Errno(EINVAL)),
    })
}

/// As much of it as there is room for, and how much that is
///
/// # Safety
/// As getsockopt has them.
unsafe fn give(to: usize, len: usize, v: &[u8]) -> usize {
    let len = len as *mut socklen_t;
    let n = (*len as usize).min(v.len());
    (to as *mut u8).copy_from(v.as_ptr(), n);
    len.write(n as socklen_t);
    0
}

/// Waits for the first of them only.
///
/// # Safety
/// The messages are as recvmmsg has them.
unsafe fn receive_many(fd: c_int, all: &mut [mmsghdr], flags: c_int) -> Result {
    for (i, m) in all.iter_mut().enumerate() {
        let more = if i > 0 { MSG_DONTWAIT } else { 0 };
        match sockets::receive(fd, &mut m.msg_hdr, flags & !MSG_WAITFORONE | more) {
            Ok(n) => m.msg_len = n as u32,
            Err(e) if i == 0 => return Err(e),
            Err(_) => return Ok(i),
        }
    }
    Ok(all.len())
}

/// Nothing if the call is not one of these, or about something of the kernel's.
///
/// # Safety
/// The arguments are as the system call has them.
pub unsafe fn system_call(n: usize, args: [usize; 6]) -> Option<Result> {
    let [a, b, c, d, e, f] = args;
    let fd = a as c_int;
    let one = [iovec { iov_base: b as *mut _, iov_len: c }];
    let message = || {
        let mut m: msghdr = core::mem::zeroed();
        m.msg_iov = one.as_ptr().cast_mut();
        m.msg_iovlen = 1;
        m
    };
    let at = |write, v: &[iovec]| as_file(fd, ESPIPE, |m| m.transfer(write, v, Some(d as u64)));
    Some(match n {
        SYS_read | SYS_write => return transfer(n == SYS_write, fd, &one),
        SYS_readv | SYS_writev => return transfer(n == SYS_writev, fd, pieces(b as *const _, c)),
        SYS_pread64 | SYS_pwrite64 => return at(n == SYS_pwrite64, &one),
        SYS_preadv | SYS_pwritev => return at(n == SYS_pwritev, pieces(b as *const _, c)),
        SYS_lseek => return as_file(fd, ESPIPE, |m| m.seek(b as i64, c as c_int)),
        SYS_ftruncate => return as_file(fd, EINVAL, |m| m.truncate(b)),
        SYS_fallocate => return as_file(fd, ESPIPE, |m| m.allocate(b, c + d)),
        SYS_getdents64 => return as_file(fd, ENOTDIR, |_| Err(Errno(ENOTDIR))),
        SYS_fstat => put(b, Ok(numbers::describe(fd)?)),

        SYS_memfd_create => mapped::memfd(b as c_int),
        SYS_open => return mapped::open(string(a), b as c_int),
        SYS_openat => return mapped::open(string(b), c as c_int),
        SYS_unlink => return mapped::unlink(string(a)),
        SYS_unlinkat => return mapped::unlink(string(b)),
        SYS_mmap => {
            let (flags, fd) = (d as c_int, e as c_int);
            let ours = flags & MAP_ANON == 0 && me().object(fd).is_some();
            match flags & MAP_TYPE {
                MAP_PRIVATE if ours && flags & MAP_FIXED == 0 => mapped::map_copy(b, fd, f),
                MAP_PRIVATE => return None,
                _ => mapped::map(b, c as c_int, flags, fd, f),
            }
        }
        SYS_munmap | SYS_msync if a >= SHARED => mapped::unmap(a, b, n == SYS_munmap),
        SYS_msync => Ok(0),
        SYS_madvise if a >= SHARED => Ok(0), // others may still want it

        SYS_close => numbers::close(fd),
        SYS_dup => dup(fd, None, false),
        SYS_dup2 if a == b && is_open(fd) => Ok(a),
        SYS_dup2 => dup(fd, Some(b as c_int), false),
        SYS_dup3 if a == b => Err(Errno(EINVAL)),
        SYS_dup3 => dup(fd, Some(b as c_int), c as c_int & O_CLOEXEC != 0),
        SYS_fcntl => numbers::fcntl(fd, b as c_int, c),
        SYS_ioctl => return numbers::ioctl(fd, b, c),

        SYS_pipe => put(a, sockets::pipe(0)),
        SYS_pipe2 => put(a, sockets::pipe(b as c_int)),
        SYS_socketpair => put(d, sockets::socketpair(fd, b as c_int)),
        SYS_eventfd => new_event(a, 0),
        SYS_eventfd2 => new_event(a, b as c_int),
        SYS_epoll_create if fd <= 0 => Err(Errno(EINVAL)),
        SYS_epoll_create => new_epoll(0),
        SYS_epoll_create1 if fd & !O_CLOEXEC != 0 => Err(Errno(EINVAL)),
        SYS_epoll_create1 => new_epoll(fd),
        SYS_epoll_ctl => {
            let event = (d != 0 && b as c_int != EPOLL_CTL_DEL).then(|| (d as *const epoll_event).read());
            poll::control(fd, b as c_int, c as c_int, event)
        }
        // There are no signals to be let through.
        SYS_epoll_wait | SYS_epoll_pwait => poll::wait(fd, b as *mut _, c as c_int, Until::milliseconds(d as c_int)),
        SYS_poll | SYS_ppoll => {
            let all = if b == 0 { &mut [][..] } else { core::slice::from_raw_parts_mut(a as *mut pollfd, b) };
            let until = match n {
                SYS_poll => Until::milliseconds(c as c_int),
                _ => Until::length((c as *const timespec).as_ref()),
            };
            poll::poll(all, until)
        }
        SYS_select | SYS_pselect6 => {
            // The one has microseconds, the other nanoseconds.
            let unit = if n == SYS_select { 1000 } else { 1 };
            let t = (e as *const timespec).as_ref();
            let t = t.map(|t| timespec { tv_sec: t.tv_sec, tv_nsec: t.tv_nsec * unit });
            poll::select(fd, [b, c, d].map(|set| (set as *mut fd_set).as_mut()), Until::length(t.as_ref()))
        }

        SYS_socket => net::socket(fd, b as c_int, c as c_int),
        SYS_bind => net::address(b, c).and_then(|at| net::bind(fd, at)),
        SYS_connect => net::address(b, c).and_then(|to| net::connect(fd, to)),
        SYS_listen => net::listen(fd),
        SYS_accept | SYS_accept4 => {
            let flags = if n == SYS_accept { 0 } else { d as c_int };
            net::accept(fd, flags).map(|(new, name)| {
                if b != 0 && c != 0 {
                    give(b, c, name.as_bytes());
                }
                new
            })
        }
        SYS_sendto => {
            let mut m = message();
            m.msg_name = e as *mut _;
            m.msg_namelen = f as socklen_t;
            sockets::send(fd, &m, d as c_int)
        }
        SYS_recvfrom => {
            let mut m = message();
            let len = f as *mut socklen_t;
            if e == 0 || f == 0 {
                return Some(sockets::receive(fd, &mut m, d as c_int));
            }
            m.msg_name = e as *mut _;
            m.msg_namelen = *len;
            sockets::receive(fd, &mut m, d as c_int).inspect(|_| len.write(m.msg_namelen))
        }
        SYS_recvmmsg => receive_many(fd, core::slice::from_raw_parts_mut(b as *mut mmsghdr, c), d as c_int),
        SYS_sendmsg => sockets::send(fd, &*(b as *const msghdr), c as c_int),
        SYS_recvmsg => sockets::receive(fd, &mut *(b as *mut msghdr), c as c_int),
        SYS_shutdown => sockets::shutdown(fd, b as c_int),
        SYS_getsockopt => sockets::option(fd, b as c_int, c as c_int).map(|v| give(d, e, &v.to_ne_bytes())),
        SYS_setsockopt => sockets::set_option(fd, b as c_int, c as c_int, d, e),
        SYS_getsockname | SYS_getpeername => {
            sockets::name(fd, n == SYS_getpeername).map(|name| give(b, c, name.as_bytes()))
        }

        SYS_fork => program::fork(),
        SYS_execve => crate::exec::execve(string(a), b as *const _, c as *const _),
        SYS_wait4 => {
            let pid = u32::try_from(fd).ok().filter(|&pid| pid > 0);
            match program::wait(pid, c as c_int) {
                Ok(Some((pid, status))) => put(b, Ok(status)).map(|_| pid as usize),
                Ok(None) => Ok(0),
                Err(e) => Err(e),
            }
        }
        SYS_waitid => put(c, program::wait_for(fd, b as u32, d as c_int)),
        SYS_rt_sigaction => put(c, program::set_action(fd, (b as *const Action).as_ref().copied())),
        SYS_kill => program::kill(fd, b as c_int),
        SYS_tkill => program::raise(b as c_int),
        SYS_getppid => Ok(program::parent() as usize),
        _ => return None,
    })
}
