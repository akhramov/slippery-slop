//! Names. musl makes questions as they go over the network, but here /net/dns asks them: see ndb(8).
//! So they are taken apart, and the answers are put together as if a server had sent them.

use crate::linux::*;
use crate::p9::{self, *};
use core::ffi::{c_int, c_void};
use core::net::{IpAddr, Ipv4Addr, Ipv6Addr};

const HEADER: usize = 12;
const A: u16 = 1;
const CNAME: u16 = 5;
const PTR: u16 = 12;
const AAAA: u16 = 28;

/* What went wrong, as in the header */
const FAILED: u8 = 2;
const NO_SUCH_NAME: u8 = 3;
const NOT_HERE: u8 = 4;

/// An answer that is being written
struct Reply<'a> {
    to: &'a mut [u8],
    len: usize,
    answers: u16,
}

impl Reply<'_> {
    /// Whether there was room.
    fn put(&mut self, b: &[u8]) -> bool {
        let Some(to) = self.to.get_mut(self.len..self.len + b.len()) else { return false };
        to.copy_from_slice(b);
        self.len += b.len();
        true
    }

    /// About the name in the question, which comes right after the header.
    fn record(&mut self, kind: u16, data: &[u8]) {
        let [k, l] = [kind, data.len() as u16].map(u16::to_be_bytes);
        let start = self.len;
        // Nobody says how long it is good for.
        let head = [0xc0, HEADER as u8, k[0], k[1], 0, 1, 0, 0, 0, 60, l[0], l[1]];
        if self.put(&head) && self.put(data) {
            self.answers += 1;
        } else {
            self.len = start;
        }
    }

    fn address(&mut self, kind: u16, ip: IpAddr) {
        match ip {
            IpAddr::V4(ip) if kind == A => self.record(A, &ip.octets()),
            IpAddr::V6(ip) if kind == AAAA => self.record(AAAA, &ip.octets()),
            _ => (),
        }
    }

    fn name(&mut self, kind: u16, name: &[u8]) {
        let mut data = [0u8; 256];
        let mut n = 0;
        for part in name.split(|&c| c == b'.').filter(|p| !p.is_empty()) {
            let Some(to) = data.get_mut(n..n + 1 + part.len()).filter(|_| part.len() < 64) else { return };
            to[0] = part.len() as u8;
            to[1..].copy_from_slice(part);
            n += 1 + part.len();
        }
        if n < 255 {
            self.record(kind, &data[..n + 1]);
        }
    }
}

/// The name, its type, and where the question ends
fn parse(q: &[u8]) -> Option<(Text<256>, u16, usize)> {
    let mut name = Text::new();
    let mut at = HEADER;
    loop {
        let n = *q.get(at)? as usize;
        at += 1;
        if n == 0 {
            break;
        }
        // Blanks and `!` mean something to the resolver.
        let part = q.get(at..at + n).filter(|p| n < 64 && !p.iter().any(|&c| c <= b' ' || c == b'!'))?;
        let dot: &[u8] = if at > HEADER + 1 { b"." } else { b"" };
        if !name.push(dot) || !name.push(part) {
            return None;
        }
        at += n;
    }
    let kind = q.get(at..at + 4)?;
    Some((name, u16::from_be_bytes([kind[0], kind[1]]), at + 4))
}

fn is_this_computer(name: &[u8]) -> bool {
    name.rsplit(|&c| c == b'.').next().is_some_and(|last| last.eq_ignore_ascii_case(b"localhost"))
}

/// What to say in the header
fn ask(name: &[u8], kind: u16, reply: &mut Reply) -> u8 {
    if is_this_computer(name) {
        reply.address(kind, Ipv4Addr::LOCALHOST.into());
        reply.address(kind, Ipv6Addr::LOCALHOST.into());
        return 0;
    }
    let what: &[u8] = match kind {
        A => b"ip",
        AAAA => b"ipv6",
        CNAME => b"cname",
        PTR => b"ptr",
        _ => return NOT_HERE,
    };
    let Ok(fd) = p9::open(c"/net/dns", O_RDWR | 32) else { return FAILED };
    let code = match pwrite(fd, Text::<300>::of(&[name, b" ", what]).as_bytes(), 0) {
        Ok(_) => {
            read_answers(fd, what, kind, reply);
            0
        }
        Err(_) => match reason().as_bytes() {
            // The name is there, but has nothing of this type.
            r if within(r, b"resource does not exist") => 0,
            r if within(r, b"name does not exist") => NO_SUCH_NAME,
            _ => FAILED,
        },
    };
    let _ = p9::close(fd);
    code
}

/// Each read gets one: the name, the type, and what it is.
fn read_answers(fd: c_int, what: &[u8], kind: u16, reply: &mut Reply) {
    let mut buf = [0u8; 1024];
    let _ = p9::seek(fd, 0, SEEK_SET);
    while let Ok(n @ 1..) = pread(fd, &mut buf, -1) {
        let mut words = buf[..n].split(|c| c.is_ascii_whitespace()).filter(|w| !w.is_empty()).skip(1);
        let (Some(k), Some(v)) = (words.next(), words.next()) else { continue };
        if k != what {
            continue;
        }
        match core::str::from_utf8(v).ok().and_then(|v| v.parse().ok()) {
            Some(ip) => reply.address(kind, ip),
            None => reply.name(kind, v),
        }
    }
}

fn answer(q: &[u8], to: &mut [u8]) -> usize {
    let Some((name, kind, end)) = parse(q).filter(|p| p.2 <= to.len()) else { return 0 };
    let mut reply = Reply { to, len: 0, answers: 0 };
    reply.put(&q[..end]);
    let code = ask(name.as_bytes(), kind, &mut reply);
    let n = reply.answers.to_be_bytes();
    // An answer, for which recursion was wanted and is there; one question, and so many answers
    reply.to[2..HEADER].copy_from_slice(&[0x81, 0x80 | code, 0, 1, n[0], n[1], 0, 0, 0, 0]);
    reply.len
}

/// What musl calls: for each question an answer, or 0 as its length.
#[no_mangle]
unsafe extern "C" fn __res_msend_rc(
    n: c_int,
    questions: *const *const u8,
    lengths: *const c_int,
    answers: *const *mut u8,
    got: *mut c_int,
    room: c_int,
    _servers: *const c_void,
) -> c_int {
    for i in 0..n as usize {
        let q = core::slice::from_raw_parts(*questions.add(i), *lengths.add(i) as usize);
        let to = core::slice::from_raw_parts_mut(*answers.add(i), room as usize);
        *got.add(i) = answer(q, to) as c_int;
    }
    0
}

#[no_mangle]
unsafe extern "C" fn __res_msend(
    n: c_int,
    questions: *const *const u8,
    lengths: *const c_int,
    answers: *const *mut u8,
    got: *mut c_int,
    room: c_int,
) -> c_int {
    __res_msend_rc(n, questions, lengths, answers, got, room, core::ptr::null())
}
