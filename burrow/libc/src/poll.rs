//! Waiting for several things: poll, select and epoll.

use crate::clock::{self, monotonic};
use crate::linux::*;
use crate::numbers::{adopt, is_open};
use crate::objects::*;
use crate::p9::*;
use crate::shared::*;
use crate::stat::device;
use core::ffi::{c_int, c_short};

/// Until when to wait, as monotonic() has it
#[derive(Clone, Copy)]
pub enum Until {
    /// Do not wait.
    Now,
    Time(i64),
    Ever,
}

impl Until {
    pub fn milliseconds(ms: c_int) -> Self {
        match ms {
            0 => Until::Now,
            ..0 => Until::Ever,
            _ => Until::Time(monotonic() + ms as i64 * 1_000_000),
        }
    }

    pub fn length(t: Option<&timespec>) -> Self {
        match t.map(clock::length) {
            None => Until::Ever,
            Some(0) => Until::Now,
            Some(ns) => Until::Time(monotonic().saturating_add(ns)),
        }
    }

    fn deadline(self) -> Option<i64> {
        if let Until::Time(t) = self { Some(t) } else { None }
    }
}

pub fn poll(all: &mut [pollfd], until: Until) -> Result {
    for p in all.iter_mut().filter(|p| p.fd >= 0 && me().object(p.fd).is_none()) {
        if p.events as i32 & IN != 0 {
            let _ = adopt(p.fd);
        }
        // Files are always ready.
        p.revents = if device(p.fd).is_none() { POLLNVAL } else { p.events & (IN | OUT) as c_short };
    }
    let mut late = matches!(until, Until::Now);
    let s = enter();
    loop {
        let mut count = 0;
        for p in all.iter_mut() {
            if p.fd < 0 {
                p.revents = 0;
            } else if let Some(o) = me().object(p.fd) {
                p.revents = (o.readiness() & (p.events as i32 | ALWAYS)) as c_short;
            }
            count += (p.revents != 0) as usize;
        }
        if count > 0 || late {
            return Ok(count);
        }
        let w = s.waiter()?;
        for p in all.iter() {
            if let Some(o) = me().object(p.fd) {
                s.watch(o, Owner::Waiter(w), p.events as i32 | ALWAYS, p.fd);
            }
        }
        let rested = s.rest(w, until.deadline());
        s.delete_waiter(me(), w, false);
        if rested == Err(Errno(EINTR)) && crate::signals::on() {
            return rested.map(|_| 0);
        }
        late = rested.is_err();
    }
}

fn is_in(set: &fd_set, fd: c_int) -> bool {
    set.0[fd as usize / 64] >> (fd % 64) & 1 != 0
}

/// Each set is there or not. What is not ready is taken out.
pub fn select(n: c_int, mut sets: [Option<&mut fd_set>; 3], until: Until) -> Result {
    const NONE: pollfd = pollfd { fd: -1, events: 0, revents: 0 };
    const WANTS: [c_short; 3] = [POLLIN, POLLOUT, 0];
    const GETS: [i32; 3] = [IN | HUP | ERR, OUT | ERR, 0];
    let mut p = [NONE; 1024];
    let p = p.get_mut(..n as usize).ok_or(Errno(EINVAL))?;
    for (fd, p) in (0..).zip(p.iter_mut()) {
        for (set, want) in sets.iter().zip(WANTS) {
            if set.as_ref().is_some_and(|set| is_in(set, fd)) {
                p.fd = fd;
                p.events |= want;
            }
        }
    }
    poll(p, until)?;
    if p.iter().any(|p| p.revents & POLLNVAL != 0) {
        return Err(Errno(EBADF));
    }
    let mut count = 0;
    for p in p.iter().filter(|p| p.fd >= 0) {
        for (set, get) in sets.iter_mut().zip(GETS) {
            match set {
                Some(set) if !is_in(set, p.fd) => (),
                Some(_) if p.revents as i32 & get != 0 => count += 1,
                Some(set) => set.0[p.fd as usize / 64] &= !(1 << (p.fd % 64)),
                None => (),
            }
        }
    }
    Ok(count)
}

/// Whether one leads to the other, as epolls may not wait for themselves.
fn reaches(from: Ptr<Object>, to: Ptr<Object>, depth: usize) -> bool {
    let inside = |e: &Epoll| e.entries.iter().filter_map(|w| w.object.get()).any(|o| reaches(o, to, depth + 1));
    from == to || depth > 4 || from.epoll().is_some_and(inside)
}

/// The numbers of these are the same in poll and epoll.
fn events_of(e: &epoll_event) -> i32 {
    let events = e.events;
    let flag = |theirs: u32, ours| if events & theirs != 0 { ours } else { 0 };
    events as i32 & ALL & !NVAL | ALWAYS | flag(EPOLLET, EDGE) | flag(EPOLLONESHOT, ONCE)
}

pub fn control(epoll: c_int, op: c_int, fd: c_int, event: Option<epoll_event>) -> Result {
    if op == EPOLL_CTL_ADD && me().object(fd).is_none() {
        adopt(fd)?;
    }
    let s = enter();
    let missing = |fd, otherwise| Errno(if is_open(fd) { otherwise } else { EBADF });
    let e = me().object(epoll).ok_or_else(|| missing(epoll, EINVAL))?;
    let o = me().object(fd).ok_or_else(|| missing(fd, EPERM))?;
    let inside = e.epoll().filter(|_| e != o).ok_or(Errno(EINVAL))?;
    if matches!(o.what, What::Memory { .. }) {
        return Err(Errno(EPERM));
    }
    let entry = inside.entries.iter().find(|w| w.fd == fd && w.object.get() == Some(o));
    let w = match (op, entry) {
        (EPOLL_CTL_ADD, Some(_)) => return Err(Errno(EEXIST)),
        (EPOLL_CTL_ADD, None) if o.epoll().is_some() && reaches(o, e, 0) => return Err(Errno(ELOOP)),
        (EPOLL_CTL_ADD, None) => s.watch(o, Owner::Epoll(e), 0, fd).ok_or(Errno(ENOMEM))?,
        (_, None) => return Err(Errno(ENOENT)),
        (EPOLL_CTL_DEL, Some(w)) => {
            s.unwatch(w);
            return Ok(0);
        }
        (EPOLL_CTL_MOD, Some(w)) => w,
        _ => return Err(Errno(EINVAL)),
    };
    let event = event.ok_or(Errno(EFAULT))?;
    w.events.set(events_of(&event));
    w.data.set(event.data);
    if o.readiness() & w.events.get() != 0 {
        s.queue(e, w);
    }
    Ok(0)
}

/// # Safety
/// So many events fit there.
pub unsafe fn wait(epoll: c_int, to: *mut epoll_event, room: c_int, until: Until) -> Result {
    let room = usize::try_from(room).ok().filter(|&n| n > 0).ok_or(Errno(EINVAL))?;
    let s = enter();
    let missing = || Errno(if is_open(epoll) { EINVAL } else { EBADF });
    let o = me().object(epoll).ok_or_else(missing)?;
    let mut late = matches!(until, Until::Now);
    loop {
        let e = o.epoll().ok_or_else(missing)?;
        let mut count = 0;
        // Those that stay ready go to the end, and are not looked at twice.
        let mut left = e.ready.iter().count();
        while let Some(w) = e.ready.first().filter(|_| left > 0 && count < room) {
            left -= 1;
            s.unqueue(e, w);
            let got = w.object.get().map_or(0, |o| o.readiness()) & w.events.get() & ALL;
            if got == 0 {
                continue;
            }
            to.add(count).write(epoll_event { events: got as u32, data: w.data.get() });
            count += 1;
            if w.events.get() & ONCE != 0 {
                w.events.set(w.events.get() | OFF);
            } else if w.events.get() & EDGE == 0 {
                s.requeue(e, w);
            }
        }
        if count > 0 || late {
            return Ok(count);
        }
        match s.pause(o, IN, until.deadline()) {
            Ok(()) => (),
            Err(Errno(ETIMEDOUT)) => late = true,
            Err(e) => return Err(e),
        }
    }
}
