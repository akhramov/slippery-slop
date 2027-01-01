//! Descriptors of our own: pipes, socket pairs, eventfd, epoll, and what waits for them.
//!
//! Plan 9 can neither ask whether a read would block nor wait for several things. So these are kept
//! in shared memory. Each has a number that the kernel has given to /dev/null, so that the two agree
//! on which are free. Numbers without an entry here are the kernel's, and go to it directly. When one
//! of those has to be waited for, a helper process reads it into a socket pair from then on: see
//! `numbers`.

use crate::bytes::{Channel, Socket};
use crate::mapped::Memory;
use crate::net::Net;
use crate::p9::*;
use crate::program::Program;
use crate::shared::*;
use crate::signals;
use core::cell::Cell;
use core::ffi::c_int;
use core::sync::atomic::AtomicI32;
use crate::linux::*;

/* What poll can say */
pub const IN: i32 = (crate::linux::POLLIN | crate::linux::POLLRDNORM) as i32;
pub const OUT: i32 = (crate::linux::POLLOUT | crate::linux::POLLWRNORM) as i32;
pub const ERR: i32 = crate::linux::POLLERR as i32;
pub const HUP: i32 = crate::linux::POLLHUP as i32;
pub const RDHUP: i32 = crate::linux::POLLRDHUP as i32;
pub const NVAL: i32 = crate::linux::POLLNVAL as i32;
/// Is said without having been asked for
pub const ALWAYS: i32 = ERR | HUP | NVAL;
pub const ALL: i32 = 0xffff;

/// What an epoll does with an entry
pub const EDGE: i32 = 1 << 16;
pub const ONCE: i32 = 1 << 17;
pub const OFF: i32 = 1 << 18;

/// An open file, as POSIX calls it
pub struct Object {
    pub what: What,
    /// By how many numbers, or messages on the way
    pub open: Cell<usize>,
    /// O_NONBLOCK, and how it was opened
    pub flags: Cell<c_int>,
    watches: List<Watch, OfObject>,
}

pub enum What {
    Socket(Socket),
    Event { count: Cell<u64>, semaphore: bool },
    Epoll(Epoll),
    /// One of the kernel's on its way to another program, by its number in /srv
    File(u64),
    /// The program's, which says when one has ended
    Children,
    Memory { memory: Ptr<Memory>, at: Cell<u64>, seals: Cell<c_int> },
}

pub struct Epoll {
    pub entries: List<Watch, OfOwner>,
    /// Those that may be ready
    pub ready: List<Watch, Ready>,
}

/// Someone who sleeps until one of several things happens
pub struct Waiter {
    links: Links<Waiter>,
    watches: List<Watch, OfOwner>,
    pub wake: Cell<Link<Waiter>>,
    pub sem: AtomicI32,
    pub fired: Cell<bool>,
    /// The futex that it is for, or 0
    pub word: Cell<usize>,
}

/// An interest in an object: a waiter's, or an entry in an epoll
pub struct Watch {
    of_object: Links<Watch>,
    of_owner: Links<Watch>,
    in_ready: Links<Watch>,
    /// Nothing when it is gone
    pub object: Cell<Link<Object>>,
    owner: Owner,
    pub events: Cell<i32>,
    pub fd: c_int,
    pub data: Cell<u64>,
    is_ready: Cell<bool>,
}

#[derive(Clone, Copy)]
pub enum Owner {
    Waiter(Ptr<Waiter>),
    Epoll(Ptr<Object>),
}

pub struct OfObject;
pub struct OfOwner;
pub struct Ready;

impl In<OfObject> for Watch {
    fn links(&self) -> &Links<Self> {
        &self.of_object
    }
}

impl In<OfOwner> for Watch {
    fn links(&self) -> &Links<Self> {
        &self.of_owner
    }
}

impl In<Ready> for Watch {
    fn links(&self) -> &Links<Self> {
        &self.in_ready
    }
}

impl In<Program> for Waiter {
    fn links(&self) -> &Links<Self> {
        &self.links
    }
}

impl Object {
    pub fn socket(&self) -> Option<&Socket> {
        if let What::Socket(s) = &self.what { Some(s) } else { None }
    }

    pub fn net(&self) -> Option<&Net> {
        self.socket().and_then(|s| s.net.as_ref())
    }

    pub fn epoll(&self) -> Option<&Epoll> {
        if let What::Epoll(e) = &self.what { Some(e) } else { None }
    }

    pub fn nonblocking(&self) -> bool {
        self.flags.get() & crate::linux::O_NONBLOCK != 0
    }

    pub fn readiness(&self) -> i32 {
        match &self.what {
            What::Socket(s) => s.readiness(),
            What::Event { count, .. } => {
                (if count.get() > 0 { IN } else { 0 }) | if count.get() < u64::MAX - 1 { OUT } else { 0 }
            }
            What::Memory { .. } => IN | OUT,
            What::Epoll(e) => {
                let ready = |w: Ptr<Watch>| w.object.get().is_some_and(|o| o.readiness() & w.events.get() & ALL != 0);
                if e.ready.iter().any(ready) { IN } else { 0 }
            }
            What::File(_) | What::Children => 0,
        }
    }
}

/// The name in /srv of a file on its way
pub fn srv_name(n: u64) -> Text<64> {
    Text::of(&[b"/srv/libc."]).number(n)
}

impl Inside {
    pub fn object(&self, what: What, flags: c_int) -> Link<Object> {
        self.new(Object { what, open: Cell::new(1), flags: Cell::new(flags), watches: List::new() })
    }

    /// Something has happened that may have made it ready for this.
    pub fn notify(&self, o: Ptr<Object>, events: i32) {
        for w in o.watches.iter() {
            if w.events.get() & ALL & events == 0 && events & ALWAYS == 0 {
                continue;
            }
            match w.owner {
                Owner::Waiter(x) => self.wake(x),
                Owner::Epoll(e) => self.queue(e, w),
            }
        }
    }

    /// The entry may be ready now.
    pub fn queue(&self, e: Ptr<Object>, w: Ptr<Watch>) {
        let Some(epoll) = e.epoll() else { return };
        if w.events.get() & OFF == 0 && !w.is_ready.replace(true) {
            epoll.ready.append(w);
            self.notify(e, IN);
        }
    }

    /// It still is, so nobody has to be told.
    pub fn requeue(&self, e: &Epoll, w: Ptr<Watch>) {
        if !w.is_ready.replace(true) {
            e.ready.append(w);
        }
    }

    pub fn unqueue(&self, e: &Epoll, w: Ptr<Watch>) {
        if w.is_ready.replace(false) {
            e.ready.remove(w);
        }
    }

    pub fn watch(&self, o: Ptr<Object>, owner: Owner, events: i32, fd: c_int) -> Link<Watch> {
        let w = self.new(Watch {
            of_object: Links::new(),
            of_owner: Links::new(),
            in_ready: Links::new(),
            object: Cell::new(Some(o)),
            owner,
            events: Cell::new(events),
            fd,
            data: Cell::new(0),
            is_ready: Cell::new(false),
        })?;
        o.watches.append(w);
        match owner {
            Owner::Waiter(x) => x.watches.append(w),
            Owner::Epoll(e) => e.epoll()?.entries.append(w),
        }
        Some(w)
    }

    fn detach(&self, w: Ptr<Watch>) {
        if let Some(o) = w.object.take() {
            o.watches.remove(w);
        }
    }

    pub fn unwatch(&self, w: Ptr<Watch>) {
        self.detach(w);
        match w.owner {
            Owner::Waiter(x) => x.watches.remove(w),
            Owner::Epoll(e) => {
                if let Some(e) = e.epoll() {
                    self.unqueue(e, w);
                    e.entries.remove(w);
                }
            }
        }
        self.delete(w);
    }

    pub fn waiter(&self) -> Result<Ptr<Waiter>> {
        let w = self.new(Waiter {
            links: Links::new(),
            watches: List::new(),
            wake: Cell::new(None),
            sem: AtomicI32::new(0),
            fired: Cell::new(false),
            word: Cell::new(0),
        });
        me().waiters.append(w.ok_or(Errno(ENOMEM))?);
        w.ok_or(Errno(ENOMEM))
    }

    /// Of a program that is there no more, someone may still be about to release it.
    pub fn delete_waiter(&self, p: Ptr<Program>, w: Ptr<Waiter>, may_be_released: bool) {
        w.watches.iter().for_each(|x| self.unwatch(x));
        p.waiters.remove(w);
        if !(may_be_released && w.fired.get()) {
            self.delete(w);
        }
    }

    /// Sleeps, for which it gives up the lock. The deadline is as monotonic() has it.
    pub fn rest(&self, w: Ptr<Waiter>, deadline: Option<i64>) -> Result<()> {
        let left = match deadline {
            Some(at) if !w.fired.get() => match at - crate::clock::monotonic() {
                left if left <= 0 => return Err(Errno(ETIMEDOUT)),
                left => Some((left as usize).div_ceil(1_000_000).min(1 << 30)),
            },
            _ => None,
        };
        let before = signals::count();
        let sleep = || if signals::count() == before { semacquire(&w.sem, left) } else { Acquired::Interrupted };
        let e = match self.outside(sleep) {
            Acquired::Yes => return Ok(()),
            Acquired::Timeout => Errno(ETIMEDOUT),
            Acquired::Interrupted => Errno(EINTR),
        };
        if !w.fired.get() {
            return Err(e);
        }
        // Someone is about to release it.
        self.outside(|| while !matches!(semacquire(&w.sem, None), Acquired::Yes) {});
        Ok(())
    }

    /// Until something of this kind has happened to the object.
    pub fn pause(&self, o: Ptr<Object>, events: i32, deadline: Option<i64>) -> Result<()> {
        let w = self.waiter()?;
        let Some(x) = self.watch(o, Owner::Waiter(w), events, -1) else {
            self.delete_waiter(me(), w, false);
            return Err(Errno(ENOMEM));
        };
        let r = self.rest(w, deadline);
        let gone = x.object.get().is_none(); // closed by another thread
        self.delete_waiter(me(), w, false);
        if gone { Err(Errno(EBADF)) } else { r }
    }

    /// One number less has it.
    pub fn drop_object(&self, o: Ptr<Object>) {
        o.open.set(o.open.get() - 1);
        if o.open.get() > 0 {
            return;
        }
        for w in o.watches.iter() {
            match w.owner {
                Owner::Waiter(x) => {
                    self.wake(x);
                    self.detach(w);
                }
                Owner::Epoll(_) => self.unwatch(w),
            }
        }
        match &o.what {
            What::Socket(s) => self.close_socket(s),
            What::Epoll(e) => e.entries.iter().for_each(|w| self.unwatch(w)),
            What::Memory { memory, .. } => self.release(*memory),
            What::File(n) => _ = remove(srv_name(*n).as_c()),
            What::Event { .. } | What::Children => (),
        }
        self.delete(o);
    }

    fn close_socket(&self, s: &Socket) {
        if let Some(c) = s.input.take() {
            c.reader.set(None);
            if let Some(peer) = c.writer.get() {
                self.notify(peer, OUT | ERR | HUP);
            }
            self.let_go(c);
        }
        if let Some(c) = s.output.take() {
            c.writer.set(None);
            if let Some(peer) = c.reader.get() {
                self.notify(peer, IN | RDHUP | HUP);
            }
            self.let_go(c);
        }
        if let Some(j) = s.job.take() {
            self.leave_job(j);
        }
    }

    /// One end less has it.
    pub fn let_go(&self, c: Ptr<Channel>) {
        c.holders.set(c.holders.get() - 1);
        if c.holders.get() == 0 {
            self.delete_channel(c);
        }
    }
}
