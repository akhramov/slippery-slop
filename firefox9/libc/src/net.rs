//! TCP and UDP. Plan 9 has conversations, which are folders in /net, and where everything waits: see
//! ip(3). So what the program has is one end of a pair, and helper processes carry the bytes between
//! the other end and the conversation. One reads, and TCP has another that writes.
//!
//! A socket that listens has a helper that takes calls. New sockets come from it as descriptors do in
//! messages.
//!
//! UDP is in the kind of conversation where each packet begins with the addresses.

use crate::bytes::*;
use crate::linux::*;
use crate::memory;
use crate::numbers::{self, Job, CLOEXEC, KEPT};
use crate::objects::*;
use crate::p9::{self, *};
use crate::program::{self, Program};
use crate::shared::*;
use core::cell::Cell;
use core::ffi::{c_int, c_void};
use core::fmt::Write;
use core::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

/// What UDP has in front: the other's address, ours, that of the interface, and the two ports
const HEADER: usize = 52;
/// The most that fits into a packet
const DATAGRAM: usize = 65507;

#[derive(Clone, Copy, PartialEq)]
pub enum State {
    New,
    /// It has a port. All UDP that is in use stays so.
    Bound,
    Connecting,
    /// Or it was, or that failed
    Connected,
    Listening,
}

/// What a socket has that is not one of a pair
pub struct Net {
    pub tcp: bool,
    v6: bool,
    pub state: Cell<State>,
    /// Told once
    pub error: Cell<c_int>,
    /// The number of the conversation, and the program that has it open
    line: Cell<u32>,
    owner: Cell<Link<Program>>,
    local: Cell<SocketAddr>,
    remote: Cell<Option<SocketAddr>>,
    /// Level, name and value of those that were set
    options: [Cell<(c_int, c_int, c_int)>; 16],
    /// For reading and writing, in nanoseconds, or 0 for ever
    patience: [Cell<i64>; 2],
}

/* Addresses */

const NOWHERE: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0);

/// # Safety
/// There are so many bytes.
pub unsafe fn address(at: usize, len: usize) -> Result<SocketAddr> {
    if at == 0 || len < 2 {
        return Err(Errno(EINVAL));
    }
    let b = core::slice::from_raw_parts(at as *const u8, len);
    let port = || u16::from_be_bytes([b[2], b[3]]);
    match u16::from_ne_bytes([b[0], b[1]]) as c_int {
        AF_INET if len >= 16 => {
            let ip: [u8; 4] = b[4..8].try_into().unwrap_or_default();
            Ok(SocketAddr::new(ip.into(), port()))
        }
        AF_INET6 if len >= 24 => {
            let ip: [u8; 16] = b[8..24].try_into().unwrap_or_default();
            Ok(SocketAddr::new(IpAddr::from(ip).to_canonical(), port()))
        }
        AF_INET | AF_INET6 => Err(Errno(EINVAL)),
        _ => Err(Errno(EAFNOSUPPORT)),
    }
}

/// An address as Linux has it, with its length
pub struct Name {
    bytes: [u8; 28],
    len: usize,
}

impl Name {
    /// Of one of a pair
    pub fn unix() -> Self {
        Self::begin(AF_UNIX, 2)
    }

    fn begin(family: c_int, len: usize) -> Self {
        let mut bytes = [0; 28];
        bytes[..2].copy_from_slice(&(family as u16).to_ne_bytes());
        Name { bytes, len }
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

fn v6_of(ip: IpAddr) -> Ipv6Addr {
    match ip {
        _ if ip.is_unspecified() => Ipv6Addr::UNSPECIFIED,
        IpAddr::V4(ip) => ip.to_ipv6_mapped(),
        IpAddr::V6(ip) => ip,
    }
}

impl Net {
    pub fn new(tcp: bool, v6: bool) -> Self {
        Net {
            tcp,
            v6,
            state: Cell::new(State::New),
            error: Cell::new(0),
            line: Cell::new(0),
            owner: Cell::new(None),
            local: Cell::new(NOWHERE),
            remote: Cell::new(None),
            options: [const { Cell::new((-1, 0, 0)) }; 16],
            patience: [const { Cell::new(0) }; 2],
        }
    }

    /// For programs. A socket for IPv6 has IPv4 as a part of that.
    fn name(&self, a: SocketAddr) -> Name {
        let mut n;
        match a.ip() {
            IpAddr::V4(ip) if !self.v6 => {
                n = Name::begin(AF_INET, 16);
                n.bytes[4..8].copy_from_slice(&ip.octets());
            }
            ip => {
                n = Name::begin(AF_INET6, 28);
                n.bytes[8..24].copy_from_slice(&v6_of(ip).octets());
            }
        }
        n.bytes[2..4].copy_from_slice(&a.port().to_be_bytes());
        n
    }

    pub fn local_name(&self) -> Name {
        self.name(self.local.get())
    }

    pub fn remote_name(&self) -> Result<Name> {
        self.remote.get().map(|a| self.name(a)).ok_or(Errno(ENOTCONN))
    }

    fn line(&self) -> Line {
        Line { tcp: self.tcp, n: self.line.get() }
    }

    pub fn is_connected(&self) -> bool {
        self.state.get() == State::Connected
    }

    /// Until when a call waits, if the program has said so
    pub fn deadline(&self, write: bool) -> Option<i64> {
        Some(self.patience[write as usize].get()).filter(|&t| t > 0).map(|t| crate::clock::monotonic() + t)
    }

    fn option(&self, level: c_int, name: c_int) -> Option<&Cell<(c_int, c_int, c_int)>> {
        self.options.iter().find(|o| (o.get().0, o.get().1) == (level, name))
    }
}

/* Conversations */

#[derive(Clone, Copy)]
struct Line {
    tcp: bool,
    n: u32,
}

impl Line {
    fn path(tcp: bool) -> Text<64> {
        Text::of(&[b"/net/", if tcp { b"tcp" } else { b"udp" }, b"/"])
    }

    fn file(self, name: &[u8]) -> Text<64> {
        Self::path(self.tcp).number(self.n as u64).and(b"/").and(name)
    }

    /// Which one this is the control file of
    fn of(tcp: bool, ctl: c_int) -> Result<Self> {
        let mut text = [0; 16];
        let n = pread(ctl, &mut text, 0).map_err(or(EIO))?;
        Ok(Line { tcp, n: decimal(&text[..n]) as u32 })
    }

    /// A new one, and its control file
    fn new(tcp: bool) -> Result<(Self, c_int)> {
        let ctl = p9::open(Self::path(tcp).and(b"clone").as_c(), O_RDWR).map_err(or(ENETDOWN))?;
        Self::of(tcp, ctl).map(|line| (line, ctl)).inspect_err(|_| _ = p9::close(ctl))
    }

    /// A descriptor that is a helper's. While it is open, the conversation goes on.
    fn data(self) -> Result<c_int> {
        let _numbers = numbers::LOCK.lock();
        keep(p9::open(self.file(b"data").as_c(), O_RDWR).map_err(or(EMFILE))?)
    }

    fn control(self, what: &[u8]) -> Result<()> {
        let ctl = p9::open(self.file(b"ctl").as_c(), O_RDWR).map_err(or(EIO))?;
        let r = pwrite(ctl, what, -1).map(|_| ()).map_err(or(EHOSTUNREACH));
        let _ = p9::close(ctl);
        r
    }

    /// The file has address!port.
    fn address(self, file: &[u8]) -> Option<SocketAddr> {
        let text: Text<128> = read_text(self.file(file).as_c()).ok()?;
        let text = core::str::from_utf8(text.as_bytes()).ok()?;
        let (ip, port) = text.trim().split_once('!')?;
        Some(SocketAddr::new(ip.parse::<IpAddr>().ok()?.to_canonical(), port.parse().ok()?))
    }
}

/// Neither the program nor its children get at it.
fn keep(fd: c_int) -> Result<c_int> {
    if fd >= crate::files::NUMBERS as c_int {
        let _ = p9::close(fd);
        return Err(Errno(EMFILE));
    }
    me().set_mark(fd, KEPT | CLOEXEC);
    Ok(fd)
}

/// As the control files have it, where `*` is any address of ours
fn dialled(a: SocketAddr) -> Text<64> {
    let mut t = Text::new();
    let _ = if a.ip().is_unspecified() { write!(t, "*!{}", a.port()) } else { write!(t, "{}!{}", a.ip(), a.port()) };
    t
}

/* Helpers */

/// Something about the socket that the helper is for, if that is there still
fn about<R>(j: Ptr<Job>, f: impl FnOnce(&Net) -> R) -> Option<R> {
    let _s = enter();
    j.outer.get().as_deref().and_then(Object::net).map(f)
}

impl Inside {
    /// Gives the program's end the other ends, with helpers to be. They get the descriptor, also if
    /// this fails.
    fn attach(&self, o: Ptr<Object>, data: c_int, two: bool) -> Result<Ptr<Job>> {
        let give_up = |e| {
            numbers::close_kept(data);
            Errno(e)
        };
        let socket = o.socket().ok_or_else(|| give_up(ENOTSOCK))?;
        let end = |packets| self.object(What::Socket(Socket::new(packets, false, SOCK_STREAM, false)), O_RDWR);
        let reads = end(socket.packets.get()).and_then(|inner| self.job(inner, data).map(|j| (inner, j)));
        let (inner, j) = reads.ok_or_else(|| give_up(ENOMEM))?;
        let writes = || {
            let to = keep(p9::dup(data, -1).ok()?).ok()?;
            let inner = end(false)?;
            j.other.set(self.job(inner, to));
            j.other.get().filter(|_| self.connect(o, inner, LARGE))
        };
        if !self.connect(inner, o, LARGE) || (two && writes().is_none()) {
            self.finish_job(j);
            return Err(Errno(ENOMEM));
        }
        socket.job.set(Some(j));
        j.outer.set(Some(o));
        Ok(j)
    }
}

fn run(j: Ptr<Job>, f: extern "C" fn(*mut c_void)) -> Result<()> {
    j.started.set(true);
    if program::helper(f, j.as_ptr().cast()) {
        return Ok(());
    }
    enter().finish_job(j);
    Err(Errno(EAGAIN))
}

extern "C" fn write_tcp(arg: *mut c_void) {
    // SAFETY: made for this helper.
    let j = unsafe { numbers::own_job(arg) };
    let mut buf = [0u8; 16384];
    let s = enter();
    while let Some(inner) = j.inner.get() {
        let v = [iovec { iov_base: buf.as_mut_ptr().cast(), iov_len: buf.len() }];
        let Ok(n @ 1..) = s.receive(inner, &v, 0, &mut Receipt::default()) else { break };
        j.reading.set(true);
        let done = s.outside(|| pwrite(j.fd, &buf[..n], -1).is_ok());
        j.reading.set(false);
        if !done {
            break;
        }
    }
    drop(s);
    program::finish();
}

extern "C" fn connect_tcp(arg: *mut c_void) {
    // SAFETY: as above.
    let j = unsafe { numbers::own_job(arg) };
    let what = about(j, |net| {
        let mut to = net.remote.get().unwrap_or(NOWHERE);
        if to.ip().is_unspecified() {
            to.set_ip(Ipv4Addr::LOCALHOST.into());
        }
        let text = Text::<160>::of(&[b"connect ", dialled(to).as_bytes()]);
        let from = net.local.get();
        let text = match (from.ip().is_unspecified(), from.port()) {
            (_, 0) => text,
            (true, port) => text.and(b" ").number(port as u64),
            _ => text.and(b" ").and(dialled(from).as_bytes()),
        };
        let alive = net.option(SOL_SOCKET, SO_KEEPALIVE).is_some_and(|o| o.get().2 != 0);
        (net.line(), text, alive)
    });
    let Some((line, text, alive)) = what else { program::finish() };
    let r = numbers::waiting(j, || line.control(text.as_bytes()));
    let local = line.address(b"local");
    let s = enter();
    let Some(o) = j.outer.get() else {
        drop(s);
        program::finish()
    };
    if let Some(net) = o.net() {
        net.state.set(State::Connected);
        net.local.set(local.unwrap_or(net.local.get()));
        net.error.set(r.map_or_else(|e| e.0, |_| 0));
    }
    if r.is_err() {
        // Both directions end, and only then the program is told.
        s.finish_job(j);
        crate::p9::mine(Mine::Helper).store(1, core::sync::atomic::Ordering::Relaxed);
    }
    s.notify(o, IN | OUT | ERR);
    drop(s);
    if r.is_err() {
        program::finish();
    }
    if alive {
        let _ = line.control(b"keepalive");
    }
    carry(j)
}

extern "C" fn accepted_tcp(arg: *mut c_void) {
    // SAFETY: as above.
    carry(unsafe { numbers::own_job(arg) })
}

/// Starts the other helper, and reads until there is an end.
fn carry(j: Ptr<Job>) -> ! {
    let s = enter();
    let writer = j.other.take();
    drop(s);
    if writer.is_some_and(|w| run(w, write_tcp).is_err()) {
        program::finish();
    }
    if numbers::pump(j, |_| true) {
        about(j, |net| net.error.set(ECONNRESET));
    }
    program::finish()
}

extern "C" fn read_udp(arg: *mut c_void) {
    // SAFETY: as above.
    let j = unsafe { numbers::own_job(arg) };
    numbers::pump(j, |packet| {
        // Who has connected only hears the other.
        let from = source(packet);
        let remote = j.outer.get().as_deref().and_then(Object::net).and_then(|net| net.remote.get());
        from.is_some() && (remote.is_none() || remote == from)
    });
    program::finish();
}

fn source(packet: &[u8]) -> Option<SocketAddr> {
    let ip: [u8; 16] = packet.get(..16)?.try_into().ok()?;
    let port = packet.get(48..50)?.try_into().ok()?;
    Some(SocketAddr::new(IpAddr::from(ip).to_canonical(), u16::from_be_bytes(port)))
}

/// Takes calls.
extern "C" fn listen_tcp(arg: *mut c_void) {
    // SAFETY: as above.
    let j = unsafe { numbers::own_job(arg) };
    while let Some((line, v6)) = about(j, |net| (net.line(), net.v6)) {
        let Ok(ctl) = numbers::waiting(j, || p9::open(line.file(b"listen").as_c(), O_RDWR)) else { break };
        let new = Line::of(true, ctl).and_then(|line| accepted(line, v6));
        let _ = p9::close(ctl);
        if new.is_ok_and(|o| hand_over(j, o).is_err()) {
            break;
        }
    }
    program::finish();
}

/// The new socket goes to whoever accepts it, or away.
fn hand_over(j: Ptr<Job>, o: Ptr<Object>) -> Result {
    let s = enter();
    let rights = Rights { count: Cell::new(1), object: [const { Cell::new(None) }; RIGHTS] };
    let (Some(rights), Some(inner)) = (s.new(rights), j.inner.get()) else {
        s.drop_object(o);
        return Err(Errno(ENOMEM));
    };
    rights.object[0].set(Some(o));
    let mut rights = Some(rights);
    let one = [iovec { iov_base: c"!".as_ptr() as *mut c_void, iov_len: 1 }];
    let r = s.send(inner, &one, 0, &mut rights);
    if let Some(rights) = rights {
        s.delete_rights(rights);
    }
    r
}

fn accepted(line: Line, v6: bool) -> Result<Ptr<Object>> {
    let data = line.data()?;
    let net = Net::new(true, v6);
    net.state.set(State::Connected);
    net.line.set(line.n);
    net.owner.set(Some(me()));
    net.local.set(line.address(b"local").unwrap_or(NOWHERE));
    net.remote.set(line.address(b"remote"));
    let s = enter();
    let Some(o) = s.object(What::Socket(Socket::net(net)), O_RDWR) else {
        numbers::close_kept(data);
        return Err(Errno(ENOMEM));
    };
    let j = s.attach(o, data, true);
    drop(s);
    j.and_then(|j| run(j, accepted_tcp)).inspect_err(|_| enter().drop_object(o))?;
    Ok(o)
}

/* Calls */

pub fn socket(domain: c_int, style: c_int, protocol: c_int) -> Result {
    let flags = style & (O_NONBLOCK | O_CLOEXEC);
    if domain != AF_INET && domain != AF_INET6 {
        return Err(Errno(EAFNOSUPPORT));
    }
    let tcp = match (style & 15, protocol) {
        (SOCK_STREAM, 0 | IPPROTO_TCP) => true,
        (SOCK_DGRAM, 0 | IPPROTO_UDP) => false,
        _ => return Err(Errno(EPROTONOSUPPORT)),
    };
    let what = What::Socket(Socket::net(Net::new(tcp, domain == AF_INET6)));
    let o = enter().object(what, flags & O_NONBLOCK | O_RDWR).ok_or(Errno(ENFILE))?;
    numbers::install(o, flags & O_CLOEXEC != 0)
}

/// With the lock.
fn net(fd: c_int) -> Result<(Ptr<Object>, &'static Net)> {
    let o = crate::sockets::socket(fd)?;
    // SAFETY: it is in the object, which is there for as long as it has a number.
    let net = o.net().map(|net| unsafe { &*core::ptr::from_ref(net) });
    net.map(|net| (o, net)).ok_or(Errno(EOPNOTSUPP))
}

/// Gives it a port. The kernel takes calls for it from now on.
fn announce(o: Ptr<Object>, net: &Net, at: SocketAddr) -> Result<()> {
    if net.state.get() != State::New {
        return Err(Errno(EINVAL));
    }
    let (line, ctl) = Line::new(net.tcp)?;
    let ready = pwrite(ctl, Text::<80>::of(&[b"announce ", dialled(at).as_bytes()]).as_bytes(), -1)
        .and_then(|_| if net.tcp { Ok(0) } else { pwrite(ctl, b"headers", -1) })
        .map_err(or(EADDRNOTAVAIL));
    let data = ready.and_then(|_| line.data());
    let _ = p9::close(ctl);
    let data = data?;
    let port = line.address(b"local").map_or(at.port(), |a| a.port());
    let s = enter();
    if let Some(socket) = o.socket() {
        // Calls come as packets.
        socket.packets.set(true);
    }
    let j = s.attach(o, data, false)?;
    net.line.set(line.n);
    net.owner.set(Some(me()));
    net.local.set(SocketAddr::new(at.ip(), port));
    net.state.set(State::Bound);
    drop(s);
    if net.tcp { Ok(()) } else { run(j, read_udp) }
}

pub fn bind(fd: c_int, at: SocketAddr) -> Result {
    let s = enter();
    let (o, net) = net(fd)?;
    drop(s);
    announce(o, net, at).map(|_| 0)
}

pub fn listen(fd: c_int) -> Result {
    let s = enter();
    let (o, net) = net(fd)?;
    drop(s);
    if !net.tcp {
        return Err(Errno(EOPNOTSUPP));
    }
    match net.state.get() {
        State::Listening => return Ok(0),
        State::New => announce(o, net, NOWHERE)?,
        State::Bound => (),
        _ => return Err(Errno(EINVAL)),
    }
    let j = o.socket().and_then(|s| s.job.get()).ok_or(Errno(EINVAL))?;
    net.state.set(State::Listening);
    run(j, listen_tcp).map(|_| 0)
}

/// The new number, and who has called
pub fn accept(fd: c_int, flags: c_int) -> Result<(usize, Name)> {
    let s = enter();
    let (o, net) = net(fd)?;
    if net.state.get() != State::Listening {
        return Err(Errno(EINVAL));
    }
    let mut receipt = Receipt::default();
    let mut byte = [0u8];
    s.receive(o, &[iovec { iov_base: byte.as_mut_ptr().cast(), iov_len: 1 }], 0, &mut receipt)?;
    let rights = receipt.rights.ok_or(Errno(ECONNABORTED))?;
    let new = rights.object[0].take();
    s.delete_rights(rights);
    let new = new.ok_or(Errno(ECONNABORTED))?;
    new.flags.set(O_RDWR | flags & O_NONBLOCK);
    let name = new.net().and_then(|n| n.remote_name().ok()).unwrap_or(net.name(NOWHERE));
    drop(s);
    numbers::install(new, flags & O_CLOEXEC != 0).map(|fd| (fd, name))
}

pub fn connect(fd: c_int, to: SocketAddr) -> Result {
    let s = enter();
    let (o, net) = net(fd)?;
    if !net.tcp {
        drop(s);
        return connect_udp(o, net, to);
    }
    match net.state.get() {
        State::Connecting => return Err(Errno(EALREADY)),
        State::Connected => {
            let e = net.error.take();
            return Err(Errno(if e != 0 { e } else { EISCONN }));
        }
        State::Listening => return Err(Errno(EINVAL)),
        // The port is asked for once more, by the one that connects.
        State::Bound => {
            if let Some(socket) = o.socket() {
                socket.job.get().into_iter().for_each(|j| s.finish_job(j));
                socket.input.take().into_iter().for_each(|c| {
                    c.reader.set(None);
                    s.let_go(c);
                });
                socket.packets.set(false);
            }
        }
        State::New => (),
    }
    net.state.set(State::Connecting);
    drop(s);
    let line = Line::new(true).and_then(|(line, ctl)| {
        let data = line.data();
        let _ = p9::close(ctl);
        data.map(|data| (line, data))
    });
    let started = line.and_then(|(line, data)| {
        let s = enter();
        net.line.set(line.n);
        net.owner.set(Some(me()));
        net.remote.set(Some(to));
        let j = s.attach(o, data, true)?;
        drop(s);
        run(j, connect_tcp)
    });
    let s = enter();
    if let Err(e) = started {
        net.state.set(State::New);
        return Err(e);
    }
    let until = net.deadline(true);
    while net.state.get() == State::Connecting {
        if o.nonblocking() {
            return Err(Errno(EINPROGRESS));
        }
        s.pause(o, OUT, until).map_err(|e| Errno(if e.0 == ETIMEDOUT { EINPROGRESS } else { e.0 }))?;
    }
    match net.error.take() {
        0 => Ok(0),
        e => Err(Errno(e)),
    }
}

/// Nothing is sent, but the kernel is asked which address of ours leads there.
fn connect_udp(o: Ptr<Object>, net: &Net, to: SocketAddr) -> Result {
    let (line, ctl) = Line::new(false)?;
    let asked = pwrite(ctl, Text::<80>::of(&[b"connect ", dialled(to).as_bytes()]).as_bytes(), -1);
    let from = asked.map_err(or(ENETUNREACH)).and_then(|_| {
        let from = line.address(b"local").map(|a| a.ip()).filter(|ip| !ip.is_unspecified());
        from.filter(|ip| ip.is_ipv4() == to.ip().is_ipv4()).ok_or(Errno(ENETUNREACH))
    });
    let _ = p9::close(ctl);
    let from = from?;
    if net.state.get() == State::New {
        announce(o, net, NOWHERE)?;
    }
    let _s = enter();
    net.remote.set(Some(to));
    if net.local.get().ip().is_unspecified() {
        net.local.set(SocketAddr::new(from, net.local.get().port()));
    }
    Ok(0)
}

/// One packet
///
/// # Safety
/// The pieces are the program's.
pub unsafe fn send_udp(o: Ptr<Object>, net: &Net, v: &[iovec], to: Option<SocketAddr>) -> Result {
    let to = to.or(net.remote.get()).ok_or(Errno(EDESTADDRREQ))?;
    let mut from = Cursor::new(v);
    let len = from.total();
    if len > DATAGRAM {
        return Err(Errno(EMSGSIZE));
    }
    if net.state.get() == State::New {
        announce(o, net, NOWHERE)?;
    }
    let mut small = [0u8; 2048];
    let size = (HEADER + len).next_multiple_of(PAGE);
    let large = if HEADER + len > small.len() { Some(memory::take(size).ok_or(Errno(ENOBUFS))?) } else { None };
    let all = match large {
        Some(at) => core::slice::from_raw_parts_mut(at as *mut u8, HEADER + len),
        None => &mut small[..HEADER + len],
    };
    all[..16].copy_from_slice(&v6_of(to.ip()).octets());
    all[16..32].copy_from_slice(&v6_of(net.local.get().ip()).octets());
    all[48..50].copy_from_slice(&to.port().to_be_bytes());
    from.copy(all[HEADER..].as_mut_ptr(), len, false);

    let s = enter();
    let r = match o.socket().and_then(|s| s.job.get()) {
        // It does not wait. With the lock, as nobody closes the number then.
        Some(j) if net.owner.get() == Some(me()) => pwrite(j.fd, all, -1).map_err(or(EIO)),
        // A child of the program that has it open
        Some(_) => p9::open(net.line().file(b"data").as_c(), O_WRONLY).map_err(or(EIO)).and_then(|fd| {
            let r = pwrite(fd, all, -1).map_err(or(EIO));
            let _ = p9::close(fd);
            r
        }),
        None => Err(Errno(ENETDOWN)),
    };
    drop(s);
    if let Some(at) = large {
        let _ = memory::give(at, size);
    }
    r.map(|_| len)
}

/// One packet, and from whom it is
pub fn receive_udp(o: Ptr<Object>, net: &Net, v: &[iovec], flags: c_int, receipt: &mut Receipt) -> Result<(usize, Name)> {
    if net.state.get() == State::New {
        announce(o, net, NOWHERE)?;
    }
    let mut head = [0u8; HEADER];
    let u = Cursor::with_head(iovec { iov_base: head.as_mut_ptr().cast(), iov_len: HEADER }, v);
    let n = enter().receive_into(o, u, flags, receipt)?;
    Ok((n.saturating_sub(HEADER), net.name(source(&head).unwrap_or(NOWHERE))))
}

/// So much of what waits is the program's.
pub fn waiting(net: &Net, n: usize) -> usize {
    if net.tcp { n } else { n.saturating_sub(HEADER) }
}

/* Options are remembered, as programs ask for them, but few do anything. */

pub fn option(net: &Net, level: c_int, name: c_int) -> Result<c_int> {
    let default = match (level, name) {
        (SOL_SOCKET, SO_ERROR) => return Ok(net.error.take()),
        (SOL_SOCKET, SO_TYPE) => return Ok(if net.tcp { SOCK_STREAM } else { SOCK_DGRAM }),
        (SOL_SOCKET, SO_DOMAIN) => return Ok(if net.v6 { AF_INET6 } else { AF_INET }),
        (SOL_SOCKET, SO_PROTOCOL) => return Ok(if net.tcp { IPPROTO_TCP } else { IPPROTO_UDP }),
        (SOL_SOCKET, SO_ACCEPTCONN) => return Ok((net.state.get() == State::Listening) as c_int),
        (SOL_SOCKET, SO_SNDBUF | SO_RCVBUF) => LARGE as c_int,
        (IPPROTO_TCP, TCP_MAXSEG) => 1460,
        (IPPROTO_IP, IP_TTL) | (IPPROTO_IPV6, IPV6_UNICAST_HOPS) => 64,
        _ if knows(level, name) => 0,
        _ => return Err(Errno(ENOPROTOOPT)),
    };
    Ok(net.option(level, name).map_or(default, |o| o.get().2))
}

/// Of the others programs would believe that they do what they say. Those about what comes with a message
/// (RECV and PKTINFO) promise nothing: programs have to look whether it is there, and here it never is.
fn knows(level: c_int, name: c_int) -> bool {
    match level {
        SOL_SOCKET => matches!(name, SO_REUSEADDR | SO_KEEPALIVE | SO_LINGER | SO_SNDBUF | SO_RCVBUF | SO_BROADCAST | SO_PRIORITY),
        IPPROTO_TCP => matches!(name, TCP_NODELAY | TCP_MAXSEG | TCP_KEEPIDLE | TCP_KEEPINTVL | TCP_KEEPCNT),
        IPPROTO_IP => matches!(name, IP_TTL | IP_TOS | IP_MTU_DISCOVER | IP_PKTINFO | IP_RECVERR | IP_RECVTOS),
        IPPROTO_IPV6 => {
            matches!(name, IPV6_V6ONLY | IPV6_UNICAST_HOPS | IPV6_TCLASS | IPV6_MTU_DISCOVER)
                || matches!(name, IPV6_RECVERR | IPV6_RECVPKTINFO | IPV6_RECVTCLASS)
        },
        _ => false,
    }
}

/// # Safety
/// There are so many bytes.
pub unsafe fn set_option(net: &Net, level: c_int, name: c_int, at: usize, len: usize) -> Result {
    if at == 0 {
        return Err(Errno(EFAULT));
    }
    if level == SOL_SOCKET && (name == SO_RCVTIMEO || name == SO_SNDTIMEO) && len >= size_of::<timeval>() {
        let t = (at as *const timeval).read_unaligned();
        let ns = t.tv_sec.saturating_mul(1_000_000_000).saturating_add(t.tv_usec * 1000);
        net.patience[(name == SO_SNDTIMEO) as usize].set(ns);
        return Ok(0);
    }
    if !knows(level, name) {
        return Err(Errno(ENOPROTOOPT));
    }
    let v = match len {
        0 => return Err(Errno(EINVAL)),
        1..4 => (at as *const u8).read() as c_int,
        _ => (at as *const c_int).read_unaligned(),
    };
    if let Some(o) = net.option(level, name).or_else(|| net.option(-1, 0)) {
        o.set((level, name, v));
    }
    if (level, name) == (SOL_SOCKET, SO_KEEPALIVE) && v != 0 && net.tcp && net.is_connected() {
        let _ = net.line().control(b"keepalive");
    }
    Ok(0)
}

/// Before the program ends: what it has written has to get out, if that does not take long.
pub fn flush() {
    let waits = || {
        let _s = enter();
        me().jobs.iter().filter(|j| j.writes()).any(|j| {
            j.reading.get() || j.inner.get().and_then(|o| o.socket()?.waiting()).is_some_and(|n| n > 0)
        })
    };
    for _ in 0..600 {
        if !waits() {
            return;
        }
        sleep(5);
    }
}
