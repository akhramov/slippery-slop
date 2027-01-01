//! Pairs of sockets and pipes, and messages with descriptors in them.

use crate::bytes::*;
use crate::linux::*;
use crate::net::{self, address, Name};
use crate::numbers::{self, install, is_open};
use crate::objects::*;
use crate::p9::{self, *};
use crate::shared::*;
use core::cell::Cell;
use core::ffi::c_int;

/// Two that lead to each other, or one to the other as a pipe.
fn pair(socket: impl Fn() -> Socket, flags: c_int) -> Result<[c_int; 2]> {
    let s = enter();
    let pipe = socket().pipe;
    let size = if pipe { SMALL } else { LARGE };
    let mode = |m| flags & O_NONBLOCK | if pipe { m } else { O_RDWR };
    let a = s.object(What::Socket(socket()), mode(O_RDONLY));
    let b = s.object(What::Socket(socket()), mode(O_WRONLY));
    let (Some(a), Some(b)) = (a, b) else {
        a.or(b).into_iter().for_each(|o| s.drop_object(o));
        return Err(Errno(ENFILE));
    };
    if !s.connect(b, a, size) || (!pipe && !s.connect(a, b, size)) {
        s.drop_object(a);
        s.drop_object(b);
        return Err(Errno(ENFILE));
    }
    drop(s);
    let cloexec = flags & O_CLOEXEC != 0;
    match (install(a, cloexec), install(b, cloexec)) {
        (Ok(a), Ok(b)) => Ok([a as c_int, b as c_int]),
        (Ok(fd), Err(e)) | (Err(e), Ok(fd)) => {
            let _ = numbers::close(fd as c_int);
            Err(e)
        }
        (Err(e), _) => Err(e),
    }
}

pub fn pipe(flags: c_int) -> Result<[c_int; 2]> {
    if flags & !(O_NONBLOCK | O_CLOEXEC) != 0 {
        return Err(Errno(EINVAL));
    }
    pair(|| Socket::new(false, true, SOCK_STREAM, false), flags)
}

pub fn socketpair(domain: c_int, style: c_int) -> Result<[c_int; 2]> {
    let flags = style & (O_NONBLOCK | O_CLOEXEC);
    let style = style & 15;
    match (domain, style) {
        (AF_UNIX, SOCK_STREAM | SOCK_SEQPACKET | SOCK_DGRAM) => {
            pair(|| Socket::new(style != SOCK_STREAM, false, style, false), flags)
        }
        (AF_UNIX, _) => Err(Errno(EINVAL)),
        _ => Err(Errno(EAFNOSUPPORT)),
    }
}

/* An open file of the kernel's travels through /srv, as numbers mean nothing to other programs. */

fn post(fd: c_int) -> Result<Ptr<Object>> {
    let s = enter();
    let n = (pid() as u64) << 32 | s.number() as u64;
    let o = s.object(What::File(n), 0).ok_or(Errno(ENOMEM))?;
    drop(s);
    let posted = p9::create(srv_name(n).as_c(), O_WRONLY, 0o600).is_ok_and(|srv| {
        let done = pwrite(srv, Text::<32>::new().number(fd as u64).as_bytes(), -1).is_ok();
        let _ = p9::close(srv);
        done
    });
    if !posted {
        enter().drop_object(o);
        return Err(Errno(EBADF));
    }
    Ok(o)
}

/// Takes over the hold on it.
fn arrive(o: Ptr<Object>, cloexec: bool) -> Result {
    let What::File(n) = o.what else { return install(o, cloexec) };
    // It has to be opened the way it was.
    let fd = [O_RDWR, O_WRONLY, O_RDONLY].iter().find_map(|&mode| p9::open(srv_name(n).as_c(), mode).ok());
    enter().drop_object(o);
    let fd = fd.ok_or(Errno(EMFILE))?;
    if fd < crate::files::NUMBERS as c_int {
        me().set_mark(fd, if cloexec { numbers::CLOEXEC } else { 0 });
    }
    Ok(fd as usize)
}

/* Control data: headers of 16 bytes with what belongs to them behind, all in words of 8. */

const HEADER: usize = size_of::<cmsghdr>();

/// What is attached to a message
///
/// # Safety
/// The message is as sendmsg has it.
unsafe fn attached(m: &msghdr) -> Result<Link<Rights>> {
    let mut fds = [0 as c_int; RIGHTS];
    let (mut n, mut at) = (0, 0);
    let end = if m.msg_control.is_null() { 0 } else { m.msg_controllen as usize };
    while at + HEADER <= end {
        let c = m.msg_control.cast::<u8>().add(at);
        let h = c.cast::<cmsghdr>().read_unaligned();
        let len = h.cmsg_len as usize;
        if len < HEADER || at + len > end {
            break;
        }
        if h.cmsg_level == SOL_SOCKET && h.cmsg_type == SCM_RIGHTS {
            let k = (len - HEADER) / size_of::<c_int>();
            let to = fds.get_mut(n..n + k).ok_or(Errno(EINVAL))?;
            to.as_mut_ptr().copy_from(c.add(HEADER).cast(), k);
            n += k;
        }
        at += len.next_multiple_of(8);
    }
    if n == 0 {
        return Ok(None);
    }
    let rights = Rights { count: Cell::new(n), object: [const { Cell::new(None) }; RIGHTS] };
    let r = enter().new(rights).ok_or(Errno(ENOMEM))?;
    for (&fd, to) in fds[..n].iter().zip(&r.object) {
        let s = enter();
        let ours = me().object(fd).inspect(|o| o.open.set(o.open.get() + 1));
        drop(s);
        match ours.map_or_else(|| post(fd), Ok) {
            Ok(o) => to.set(Some(o)),
            Err(e) => {
                enter().delete_rights(r);
                return Err(e);
            }
        }
    }
    Ok(Some(r))
}

/// Gives the descriptors numbers, and those to the program, who has so much room for them.
///
/// # Safety
/// It has.
unsafe fn deliver(m: &mut msghdr, room: usize, r: Ptr<Rights>, cloexec: bool) {
    const WORD: usize = size_of::<c_int>();
    let c = m.msg_control.cast::<u8>();
    let fits = if c.is_null() { 0 } else { room.saturating_sub(HEADER) / WORD };
    if fits < r.count.get() {
        m.msg_flags |= MSG_CTRUNC;
    }
    let mut n = 0;
    for o in r.object.iter().take(r.count.get().min(fits)).filter_map(|o| o.take()) {
        let Ok(fd) = arrive(o, cloexec) else {
            m.msg_flags |= MSG_CTRUNC;
            break;
        };
        c.add(HEADER).cast::<c_int>().add(n).write(fd as c_int);
        n += 1;
    }
    if n > 0 {
        let len = HEADER + n * WORD;
        c.cast::<cmsghdr>().write(cmsghdr {
            cmsg_len: len as socklen_t,
            pad: 0,
            cmsg_level: SOL_SOCKET,
            cmsg_type: SCM_RIGHTS,
        });
        m.msg_controllen = len.next_multiple_of(8).min(room) as socklen_t;
    }
}

/// With the lock.
pub fn socket(fd: c_int) -> Result<Ptr<Object>> {
    match me().object(fd) {
        Some(o) if o.socket().is_some_and(|s| !s.pipe && !s.kernel) => Ok(o),
        _ if is_open(fd) => Err(Errno(ENOTSOCK)),
        _ => Err(Errno(EBADF)),
    }
}

/// # Safety
/// The message is as sendmsg has it.
pub unsafe fn send(fd: c_int, m: &msghdr, flags: c_int) -> Result {
    let s = enter();
    let o = socket(fd)?;
    drop(s);
    let mut rights = match o.net() {
        Some(net) if !net.tcp => {
            let to = if m.msg_name.is_null() { None } else { Some(address(m.msg_name as usize, m.msg_namelen as usize)?) };
            return net::send_udp(o, net, pieces(m.msg_iov, m.msg_iovlen as usize), to);
        }
        Some(_) => None,
        None => attached(m)?,
    };
    let s = enter();
    let r = socket(fd).and_then(|o| s.send(o, pieces(m.msg_iov, m.msg_iovlen as usize), flags, &mut rights));
    if let Some(rights) = rights {
        s.delete_rights(rights);
    }
    r
}

/// # Safety
/// The message is as recvmsg has it.
pub unsafe fn receive(fd: c_int, m: &mut msghdr, flags: c_int) -> Result {
    if flags & MSG_ERRQUEUE != 0 {
        // Errors come as such, and never this way.
        return Err(Errno(EAGAIN));
    }
    let mut receipt = Receipt::default();
    let room = m.msg_controllen as usize;
    let v = pieces(m.msg_iov, m.msg_iovlen as usize);
    let s = enter();
    let o = socket(fd)?;
    let (n, from) = match o.net() {
        Some(net) if !net.tcp => {
            drop(s);
            net::receive_udp(o, net, v, flags, &mut receipt).map(|(n, from)| (n, Some(from)))?
        }
        _ => {
            let n = s.receive(o, v, flags, &mut receipt)?;
            drop(s);
            (n, None)
        }
    };
    m.msg_flags = if receipt.truncated { MSG_TRUNC } else { 0 };
    m.msg_controllen = 0;
    m.msg_namelen = match from {
        Some(from) if !m.msg_name.is_null() => {
            let from = from.as_bytes();
            m.msg_name.cast::<u8>().copy_from(from.as_ptr(), from.len().min(m.msg_namelen as usize));
            from.len() as socklen_t
        }
        _ => 0,
    };
    if let Some(rights) = receipt.rights {
        deliver(m, room, rights, flags & MSG_CMSG_CLOEXEC != 0);
        enter().delete_rights(rights);
    }
    Ok(n)
}

/// The program's pieces of memory
///
/// # Safety
/// There are so many.
pub unsafe fn pieces<'a>(v: *const iovec, n: usize) -> &'a [iovec] {
    if n == 0 { &[] } else { core::slice::from_raw_parts(v, n) }
}

pub fn shutdown(fd: c_int, how: c_int) -> Result {
    let s = enter();
    let o = socket(fd)?;
    if !(SHUT_RD..=SHUT_RDWR).contains(&how) {
        return Err(Errno(EINVAL));
    }
    if o.net().is_some_and(|net| net.tcp && !net.is_connected()) {
        return Err(Errno(ENOTCONN));
    }
    if let Some(c) = o.socket().and_then(|s| s.input.get()).filter(|_| how != SHUT_WR) {
        c.reader.set(None);
        if let Some(peer) = c.writer.get() {
            s.notify(peer, OUT | HUP);
        }
    }
    if let Some(c) = o.socket().and_then(|s| s.output.get()).filter(|_| how != SHUT_RD) {
        c.writer.set(None);
        if let Some(peer) = c.reader.get() {
            s.notify(peer, IN | RDHUP | HUP);
        }
    }
    if o.net().is_some_and(|net| net.tcp) && how == SHUT_RDWR {
        // The kernel has no end in one direction only, but this one it can tell the other computer.
        if let Some(j) = o.socket().and_then(|s| s.job.take()) {
            s.leave_job(j);
        }
    }
    s.notify(o, IN | OUT | RDHUP | HUP);
    Ok(0)
}

pub fn option(fd: c_int, level: c_int, name: c_int) -> Result<c_int> {
    let _s = enter();
    let o = socket(fd)?;
    if let Some(net) = o.net() {
        return net::option(net, level, name);
    }
    match (level, name) {
        (SOL_SOCKET, SO_SNDBUF | SO_RCVBUF) => Ok(LARGE as c_int),
        (SOL_SOCKET, SO_TYPE) => Ok(o.socket().map_or(0, |s| s.style)),
        (SOL_SOCKET, SO_DOMAIN) => Ok(AF_UNIX),
        (SOL_SOCKET, SO_ERROR | SO_ACCEPTCONN | SO_PROTOCOL | SO_KEEPALIVE | SO_REUSEADDR) => Ok(0),
        (SOL_SOCKET, _) => Err(Errno(ENOPROTOOPT)),
        _ => Err(Errno(EOPNOTSUPP)),
    }
}

/// # Safety
/// The value is as setsockopt has it.
pub unsafe fn set_option(fd: c_int, level: c_int, name: c_int, at: usize, len: usize) -> Result {
    let _s = enter();
    socket(fd)?.net().map_or(Ok(0), |net| net::set_option(net, level, name, at, len))
}

/// Ends of pairs have no names, only a family.
pub fn name(fd: c_int, remote: bool) -> Result<Name> {
    let _s = enter();
    match socket(fd)?.net() {
        Some(net) if remote => net.remote_name(),
        Some(net) => Ok(net.local_name()),
        None => Ok(Name::unix()),
    }
}
