//! Bytes on their way through pipes and sockets.

use crate::net::{Net, State};
use crate::numbers::Job;
use crate::objects::*;
use crate::p9::*;
use crate::shared::*;
use core::cell::Cell;
use core::ffi::c_int;
use crate::linux::*;

/// Writes up to this size to a pipe are not divided: PIPE_BUF.
const ATOMIC: usize = 4096;
/// As many descriptors in a message as Linux takes
pub const RIGHTS: usize = 253;

/// One end of a pipe or a pair
pub struct Socket {
    pub packets: Cell<bool>,
    pub pipe: bool,
    /// SOCK_STREAM and so on
    pub style: c_int,
    /// It stands for a descriptor of the kernel's, which is written to directly.
    pub kernel: bool,
    pub input: Cell<Link<Channel>>,
    pub output: Cell<Link<Channel>>,
    /// Reads from the kernel into the other end
    pub job: Cell<Link<Job>>,
    /// It is not one of a pair, but leads to other computers.
    pub net: Option<Net>,
}

/// One direction
pub struct Channel {
    /// Nothing when closed
    pub reader: Cell<Link<Object>>,
    pub writer: Cell<Link<Object>>,
    data: Cell<Option<*mut u8>>,
    size: usize,
    /// Bytes so far
    written: Cell<u64>,
    read: Cell<u64>,
    /// Sockets that lead here, closed or not
    pub holders: Cell<usize>,
    records: List<Record, Channel>,
}

/// A packet, or a place in a stream with descriptors attached
pub struct Record {
    links: Links<Record>,
    at: u64,
    len: usize,
    rights: Link<Rights>,
}

/// Descriptors that a message carries
pub struct Rights {
    pub count: Cell<usize>,
    pub object: [Cell<Link<Object>>; RIGHTS],
}

impl In<Channel> for Record {
    fn links(&self) -> &Links<Self> {
        &self.links
    }
}

/// What came with the bytes
#[derive(Default)]
pub struct Receipt {
    pub rights: Link<Rights>,
    pub truncated: bool,
}

/// A place in several pieces of the program's memory
pub struct Cursor<'a> {
    /// Comes before the others
    head: Option<iovec>,
    v: &'a [iovec],
    off: usize,
}

impl<'a> Cursor<'a> {
    pub fn new(v: &'a [iovec]) -> Self {
        Cursor { head: None, v, off: 0 }
    }

    pub fn with_head(head: iovec, v: &'a [iovec]) -> Self {
        Cursor { head: Some(head), v, off: 0 }
    }

    pub fn total(&self) -> usize {
        self.head.iter().chain(self.v).map(|v| v.iov_len).sum::<usize>() - self.off
    }

    /// Between there and here.
    ///
    /// # Safety
    /// So much is at the address, and the program meant its memory for this.
    pub unsafe fn copy(&mut self, mut at: *mut u8, mut len: usize, to_program: bool) {
        while let (true, Some(v)) = (len > 0, self.head.or(self.v.first().copied())) {
            let n = len.min(v.iov_len - self.off);
            let theirs = v.iov_base.cast::<u8>().add(self.off);
            if to_program {
                at.copy_to(theirs, n);
            } else {
                at.copy_from(theirs, n);
            }
            at = at.add(n);
            len -= n;
            self.off += n;
            if self.off == v.iov_len {
                if self.head.take().is_none() {
                    self.v = &self.v[1..];
                }
                self.off = 0;
            }
        }
    }
}

impl Channel {
    fn len(&self) -> usize {
        (self.written.get() - self.read.get()) as usize
    }

    fn room(&self) -> usize {
        self.size - self.len()
    }

    /// Between the program and the ring, from the position on.
    fn copy(&self, at: u64, u: &mut Cursor, len: usize, to_program: bool) {
        let Some(data) = self.data.get() else { return };
        let i = at as usize % self.size;
        let n = len.min(self.size - i);
        // SAFETY: within the ring, which wraps around.
        unsafe {
            u.copy(data.add(i), n, to_program);
            u.copy(data, len - n, to_program);
        }
    }
}

impl Socket {
    pub fn new(packets: bool, pipe: bool, style: c_int, kernel: bool) -> Self {
        let (input, output, job) = (Cell::new(None), Cell::new(None), Cell::new(None));
        Socket { packets: Cell::new(packets), pipe, style, kernel, input, output, job, net: None }
    }

    pub fn net(net: Net) -> Self {
        let style = if net.tcp { SOCK_STREAM } else { SOCK_DGRAM };
        Socket { net: Some(net), ..Socket::new(style == SOCK_DGRAM, false, style, false) }
    }

    /// Bytes that can be read, or those of the first packet
    pub fn waiting(&self) -> Option<usize> {
        let c = self.input.get()?;
        Some(if self.packets.get() { c.records.first().map_or(0, |r| r.len) } else { c.len() })
    }

    pub fn readiness(&self) -> i32 {
        let mut r = 0;
        if let Some(net) = &self.net {
            let some = if self.input.get().is_some_and(|c| !c.records.is_empty()) { IN } else { 0 };
            match net.state.get() {
                _ if !net.tcp => return some | OUT,
                State::Connecting => return 0,
                State::Listening => return some,
                State::New | State::Bound => return OUT | HUP,
                State::Connected if net.error.get() != 0 => r |= ERR,
                State::Connected => (),
            }
        }
        if let Some(c) = self.input.get() {
            if if self.packets.get() { !c.records.is_empty() } else { c.len() > 0 } {
                r |= IN;
            }
            if c.writer.get().is_none() || c.reader.get().is_none() {
                r |= if self.pipe { HUP } else { IN | RDHUP };
            }
        }
        if self.kernel {
            r |= OUT;
        } else if let Some(c) = self.output.get() {
            if c.reader.get().is_none() || c.writer.get().is_none() {
                r |= OUT;
                if self.pipe {
                    r |= ERR;
                } else if r & RDHUP != 0 {
                    r |= HUP;
                }
            } else if c.room() >= if self.packets.get() { c.size / 4 * 3 } else { ATOMIC } {
                r |= OUT;
            }
        }
        r
    }
}

/// Who has set a time hears that it would have to wait longer.
fn patient(e: Errno) -> Errno {
    if e.0 == ETIMEDOUT { Errno(EAGAIN) } else { e }
}

impl Inside {
    /// Leads from one to the other.
    pub fn connect(&self, from: Ptr<Object>, to: Ptr<Object>, size: usize) -> bool {
        let (Some(a), Some(b)) = (from.socket(), to.socket()) else { return false };
        let c = self.new(Channel {
            reader: Cell::new(Some(to)),
            writer: Cell::new(Some(from)),
            data: Cell::new(None),
            size,
            written: Cell::new(0),
            read: Cell::new(0),
            holders: Cell::new(2),
            records: List::new(),
        });
        if c.is_some() {
            a.output.set(c);
            b.input.set(c);
        }
        c.is_some()
    }

    pub fn delete_channel(&self, c: Ptr<Channel>) {
        for r in c.records.iter() {
            if let Some(rights) = r.rights {
                self.delete_rights(rights);
            }
            self.delete(r);
        }
        if let Some(data) = c.data.get() {
            self.delete_ring(data, c.size);
        }
        self.delete(c);
    }

    pub fn delete_rights(&self, r: Ptr<Rights>) {
        r.object.iter().filter_map(|o| o.take()).for_each(|o| self.drop_object(o));
        self.delete(r);
    }

    /// Puts in what there is room for. Takes the rights if it takes anything.
    fn put(&self, s: &Socket, u: &mut Cursor, begun: bool, rights: &mut Link<Rights>) -> Result {
        let c = s.output.get().ok_or(Errno(if s.net.is_some() { ENOTCONN } else { EBADF }))?;
        let (Some(reader), Some(_)) = (c.reader.get(), c.writer.get()) else { return Err(Errno(EPIPE)) };
        if c.data.get().is_none() {
            c.data.set(Some(self.new_ring(c.size).ok_or(Errno(ENOMEM))?));
        }
        let (left, room) = (u.total(), c.room());
        let n = if s.packets.get() {
            if left > c.size / 4 * 3 {
                return Err(Errno(EMSGSIZE));
            }
            if room < left || room < c.size / 8 {
                return Err(Errno(EAGAIN));
            }
            left
        } else {
            if left == 0 {
                return Ok(0);
            }
            if room == 0 || (s.pipe && !begun && left <= ATOMIC && room < left) {
                return Err(Errno(EAGAIN));
            }
            left.min(room)
        };
        if s.packets.get() || rights.is_some() {
            let r = Record { links: Links::new(), at: c.written.get(), len: n, rights: *rights };
            c.records.append(self.new(r).ok_or(Errno(ENOMEM))?);
            *rights = None;
        }
        c.copy(c.written.get(), u, n, false);
        c.written.set(c.written.get() + n as u64);
        self.notify(reader, IN);
        Ok(n)
    }

    /// Takes out what there is, up to where other descriptors are attached.
    fn get(&self, s: &Socket, u: &mut Cursor, flags: c_int, receipt: &mut Receipt) -> Result {
        let c = s.input.get().ok_or(Errno(if s.net.is_some() { ENOTCONN } else { EBADF }))?;
        let mut first = c.records.first();
        let left = u.total();
        if if s.packets.get() { first.is_none() } else { c.len() == 0 } {
            let closed = c.writer.get().is_none() || c.reader.get().is_none();
            return match s.net.as_ref().map_or(0, |net| if closed { net.error.take() } else { 0 }) {
                _ if !closed => Err(Errno(EAGAIN)),
                0 => Ok(0),
                e => Err(Errno(e)),
            };
        }
        let used = if s.packets.get() {
            first.map_or(0, |r| r.len)
        } else {
            if left == 0 {
                return Ok(0);
            }
            let mut end = c.written.get();
            if let Some(r) = first {
                if r.at == c.read.get() {
                    end = c.records.iter().nth(1).map_or(end, |r| r.at);
                } else {
                    end = r.at;
                    first = None;
                }
            }
            left.min((end - c.read.get()) as usize)
        };
        let n = used.min(left);
        receipt.truncated |= n < used;
        c.copy(c.read.get(), u, n, true);
        let said = if flags & MSG_TRUNC != 0 { used } else { n };
        if flags & MSG_PEEK != 0 {
            return Ok(said);
        }
        let writer = c.writer.get().map(|w| (w, w.readiness()));
        c.read.set(c.read.get() + used as u64);
        if let Some(r) = first {
            c.records.remove(r);
            receipt.rights = r.rights;
            self.delete(r);
        }
        if c.len() == 0 && c.records.is_empty() {
            // So that small things stay in the same pages.
            c.written.set(0);
            c.read.set(0);
        }
        if let Some((w, before)) = writer {
            if !before & w.readiness() & OUT != 0 {
                self.notify(w, OUT);
            }
        }
        Ok(said)
    }

    pub fn send(&self, o: Ptr<Object>, v: &[iovec], flags: c_int, rights: &mut Link<Rights>) -> Result {
        let s = o.socket().ok_or(Errno(ENOTSOCK))?;
        let until = s.net.as_ref().and_then(|net| net.deadline(true));
        let mut u = Cursor::new(v);
        let mut done = 0;
        let e = loop {
            match self.put(s, &mut u, done > 0, rights) {
                Ok(n) => {
                    done += n;
                    if u.total() == 0 {
                        return Ok(done);
                    }
                }
                Err(Errno(EAGAIN)) if !o.nonblocking() && flags & MSG_DONTWAIT == 0 => {
                    if let Err(e) = self.pause(o, OUT, until).map_err(patient) {
                        break e;
                    }
                }
                Err(e) => break e,
            }
        };
        if done > 0 { Ok(done) } else { Err(e) }
    }

    pub fn receive(&self, o: Ptr<Object>, v: &[iovec], flags: c_int, receipt: &mut Receipt) -> Result {
        self.receive_into(o, Cursor::new(v), flags, receipt)
    }

    pub fn receive_into(&self, o: Ptr<Object>, mut u: Cursor, flags: c_int, receipt: &mut Receipt) -> Result {
        let s = o.socket().ok_or(Errno(ENOTSOCK))?;
        let until = s.net.as_ref().and_then(|net| net.deadline(false));
        let mut done = 0;
        let whole = flags & MSG_WAITALL != 0 && flags & MSG_PEEK == 0 && !s.packets.get();
        let e = loop {
            match self.get(s, &mut u, flags, receipt) {
                Ok(n) => {
                    done += n;
                    if n == 0 || !whole || u.total() == 0 || receipt.rights.is_some() {
                        return Ok(done);
                    }
                }
                Err(Errno(EAGAIN)) if !o.nonblocking() && flags & MSG_DONTWAIT == 0 => {
                    if let Err(e) = self.pause(o, IN, until).map_err(patient) {
                        break e;
                    }
                }
                Err(e) => break e,
            }
        };
        if done > 0 { Ok(done) } else { Err(e) }
    }
}
