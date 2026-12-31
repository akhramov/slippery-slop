//! TCP, UDP and names. `net` stays on this computer; `net ADDRESS` also talks to a server there.
#![feature(rustc_private)]
#![no_main]
extern crate libc;

mod check;

use check::{check, child, fails, nap, note, result, wait};
use libc::*;
use std::ffi::{c_char, CStr};
use std::io::{ErrorKind, Read, Write};
use std::net::*;
use std::os::fd::{AsRawFd, FromRawFd};
use std::sync::Barrier;
use std::thread;
use std::time::{Duration, Instant};

const TCP: u16 = 7707;
const UDP: u16 = 7708;

/// What poll says about it, or 0 after so many milliseconds
fn ready(fd: c_int, events: c_short, ms: c_int) -> c_short {
    let mut p = pollfd { fd, events, revents: 0 };
    if unsafe { poll(&mut p, 1, ms) } == 1 { p.revents } else { 0 }
}

fn option(fd: c_int, level: c_int, name: c_int) -> Option<c_int> {
    let (mut v, mut n) = (-1, 4);
    (unsafe { getsockopt(fd, level, name, (&raw mut v).cast(), &mut n) } == 0).then_some(v)
}

/// A call that does not wait, and what connect returns
fn begin(ip: Ipv4Addr, port: u16) -> (c_int, c_int) {
    let mut a: sockaddr_in = unsafe { std::mem::zeroed() };
    a.sin_family = AF_INET as sa_family_t;
    a.sin_port = port.to_be();
    a.sin_addr.s_addr = u32::from_ne_bytes(ip.octets());
    unsafe {
        let fd = socket(AF_INET, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0);
        (fd, connect(fd, (&raw const a).cast(), 16))
    }
}

fn pattern(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i % 251 * 7 % 251) as u8).collect()
}

fn ask(to: SocketAddr, what: &str) -> TcpStream {
    let mut s = TcpStream::connect(to).unwrap();
    s.write_all(what.as_bytes()).unwrap();
    s
}

fn waits<T>(r: std::io::Result<T>) -> bool {
    r.is_err_and(|e| e.kind() == ErrorKind::WouldBlock)
}

/// Closes the second end of a connection to ourselves, and waits until that is done. When the place of
/// the first in the kernel has been taken by a new connection already, this would hang that up: see
/// tcpclose() in 9front's tcp.c, which does not look whether they still belong together.
fn end(s: TcpStream) {
    drop(s);
    nap(100);
}

fn local_tcp() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = l.local_addr().unwrap();
    check("a free port", at.port() != 0 && at.ip() == Ipv4Addr::LOCALHOST);
    check("the port is taken", TcpListener::bind(at).is_err_and(|e| e.kind() == ErrorKind::AddrInUse));
    check("nobody has called", ready(l.as_raw_fd(), POLLIN, 50) == 0);
    l.set_nonblocking(true).unwrap();
    check("accept does not wait", waits(l.accept()));
    l.set_nonblocking(false).unwrap();

    let mut a = TcpStream::connect(at).unwrap();
    check("poll sees a call", ready(l.as_raw_fd(), POLLIN, 5000) == POLLIN);
    let (mut b, from) = l.accept().unwrap();
    check("both know the same names", from == a.local_addr().unwrap() && b.local_addr().unwrap() == a.peer_addr().unwrap());
    let mut buf = [0; 5];
    a.write_all(b"hello").unwrap();
    check("bytes from the caller", b.read_exact(&mut buf).is_ok() && &buf == b"hello");
    b.write_all(b"world").unwrap();
    check("bytes to the caller", a.read_exact(&mut buf).is_ok() && &buf == b"world");
    b.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
    let t = Instant::now();
    check("SO_RCVTIMEO", waits(b.read(&mut buf)) && (90..2000).contains(&t.elapsed().as_millis()));
    b.set_read_timeout(None).unwrap();
    a.write_all(b"last").unwrap();
    drop(a);
    let mut rest = Vec::new();
    check("what was written before the end, and the end", b.read_to_end(&mut rest).is_ok() && rest == b"last");
    end(b);

    let a = TcpStream::connect(at).unwrap();
    let mut b = l.accept().unwrap().0;
    let ended = thread::scope(|s| {
        let r = s.spawn(|| (&a).read(&mut [0; 8]));
        nap(100);
        a.shutdown(Shutdown::Both).unwrap();
        r.join().unwrap()
    });
    check("shutdown ends another thread's read", ended.is_ok_and(|n| n == 0));
    check("and the other side sees it", b.read(&mut buf).is_ok_and(|n| n == 0));
    end(b);

    // All stay open until the last is done: see end().
    let done = Barrier::new(24);
    let all = thread::scope(|s| {
        let (done, l) = (&done, &l);
        s.spawn(move || {
            for _ in 0..12 {
                let mut c = l.accept().unwrap().0;
                s.spawn(move || {
                    let mut got = vec![0; 100_000];
                    let ok = c.read_exact(&mut got).and_then(|_| c.write_all(&got));
                    done.wait();
                    ok.unwrap();
                });
            }
        });
        let call = move || {
            let (mut c, sent) = (TcpStream::connect(at).unwrap(), pattern(100_000));
            let mut got = vec![0; 100_000];
            let ok = c.write_all(&sent).and_then(|_| c.read_exact(&mut got));
            done.wait();
            ok.is_ok() && got == sent
        };
        let calls: Vec<_> = (0..12).map(|_| s.spawn(call)).collect();
        calls.into_iter().fold(true, |ok, c| c.join().unwrap() && ok)
    });
    check("12 callers at once", all);
    nap(100);

    let mut a = TcpStream::connect(at).unwrap();
    let mut b = l.accept().unwrap().0;
    let status = wait(child(|| b.write_all(b"child").is_err() as c_int));
    check("a child writes to it", status == Some(0) && a.read_exact(&mut buf).is_ok() && &buf == b"child");
    b.write_all(b"after").unwrap();
    check("and the parent does after that", a.read_exact(&mut buf).is_ok() && &buf == b"after");

    drop(a);
    end(b);
    drop(l);
    nap(100);
    check("nobody listens now", TcpStream::connect(at).is_err_and(|e| e.kind() == ErrorKind::ConnectionRefused));
    let (fd, r) = begin(Ipv4Addr::LOCALHOST, at.port());
    // It may be known at once, and then this has told it.
    let told = fails(r, ECONNREFUSED);
    let later = || ready(fd, POLLOUT, 5000) & POLLERR != 0 && option(fd, SOL_SOCKET, SO_ERROR) == Some(ECONNREFUSED);
    check("the same without waiting", told || fails(r, EINPROGRESS) && later());
    check("the error is told once", option(fd, SOL_SOCKET, SO_ERROR) == Some(0));
    check::close(fd);
}

fn options() {
    let s = unsafe { socket(AF_INET, SOCK_STREAM, 0) };
    let on = 1;
    let set = |level, name| unsafe { setsockopt(s, level, name, (&raw const on).cast(), 4) };
    check("TCP_NODELAY", set(IPPROTO_TCP, TCP_NODELAY) == 0 && option(s, IPPROTO_TCP, TCP_NODELAY) == Some(1));
    check("SO_TYPE", option(s, SOL_SOCKET, SO_TYPE) == Some(SOCK_STREAM));
    check("an option that is not there", fails(set(IPPROTO_TCP, TCP_FASTOPEN), ENOPROTOOPT));
    let mut buf = [0u8; 4];
    check("reading before connecting", fails(unsafe { recv(s, buf.as_mut_ptr().cast(), 4, 0) } as i64, ENOTCONN));
    check("no AF_UNIX", fails(unsafe { socket(AF_UNIX, SOCK_STREAM, 0) }, EAFNOSUPPORT));
    check("no AF_NETLINK", fails(unsafe { socket(AF_NETLINK, SOCK_RAW, 0) }, EAFNOSUPPORT));
    check::close(s);
}

/// QUIC gives up without these, though it can do without what they promise.
fn udp_options() {
    extern "C" {
        fn setsockopt(fd: c_int, level: c_int, name: c_int, value: *const c_int, len: u32) -> c_int;
        fn recv(fd: c_int, to: *mut u8, len: usize, flags: c_int) -> isize;
    }
    let ok = |address: &str, options: &[(c_int, c_int)]| {
        UdpSocket::bind(address).is_ok_and(|u| {
            // SAFETY: the value is as long as it says.
            options.iter().all(|&(level, name)| unsafe { setsockopt(u.as_raw_fd(), level, name, &1, 4) } == 0)
        })
    };
    check("UDP options for QUIC", ok("127.0.0.1:0", &[(0, 8), (0, 11), (0, 13)]) && ok("[::1]:0", &[(41, 25), (41, 49), (41, 66)]));
    let u = UdpSocket::bind("127.0.0.1:0").unwrap();
    // SAFETY: there is room for one byte.
    let n = unsafe { recv(u.as_raw_fd(), &mut 0, 1, 0x2000) };
    check("no errors in the queue", n == -1 && std::io::Error::last_os_error().raw_os_error() == Some(11));
}

fn local_udp() {
    let a = UdpSocket::bind("127.0.0.1:0").unwrap();
    let b = UdpSocket::bind("127.0.0.1:0").unwrap();
    let (at, bt) = (a.local_addr().unwrap(), b.local_addr().unwrap());
    let mut buf = [0; 2000];
    for packet in [&b"one"[..], b"", &[7; 1400]] {
        a.send_to(packet, bt).unwrap();
    }
    let got: Vec<_> = (0..3).map(|_| b.recv_from(&mut buf).unwrap()).collect();
    check("packets stay apart, and say from whom", got == [(3, at), (0, at), (1400, at)]);
    b.set_nonblocking(true).unwrap();
    check("no more", waits(b.recv_from(&mut buf)));
    a.connect(bt).unwrap();
    check("the other's name", a.peer_addr().is_ok_and(|p| p == bt));
    let c = UdpSocket::bind("127.0.0.1:0").unwrap();
    c.send_to(b"stranger", at).unwrap();
    b.send_to(b"friend", at).unwrap();
    check("who has connected hears only the other", a.recv(&mut buf).is_ok_and(|n| &buf[..n] == b"friend"));
    a.send(b"x").unwrap();
    check("poll sees a packet", ready(b.as_raw_fd(), POLLIN, 5000) & POLLIN != 0);
    let mut n: c_int = 0;
    check("FIONREAD without the addresses", unsafe { ioctl(b.as_raw_fd(), FIONREAD as _, &mut n) } == 0 && n == 1);
}

fn v6() {
    let l = match TcpListener::bind("[::1]:0") {
        Ok(l) => l,
        Err(e) => return note(format!("no IPv6 here: {e}")),
    };
    let mut a = TcpStream::connect(l.local_addr().unwrap()).unwrap();
    let (mut b, from) = l.accept().unwrap();
    a.write_all(b"six").unwrap();
    let mut buf = [0; 3];
    check("IPv6 to itself", b.read_exact(&mut buf).is_ok() && &buf == b"six" && from.is_ipv6());
    drop(a);
    end(b);
}

fn all_of(name: &str) -> Vec<IpAddr> {
    (name, 80).to_socket_addrs().map(|all| all.map(|a| a.ip()).collect()).unwrap_or_default()
}

fn names() {
    check("localhost", all_of("localhost").contains(&Ipv4Addr::LOCALHOST.into()));
    check("an address is its own name", all_of("10.1.2.3") == [IpAddr::from([10, 1, 2, 3])]);
}

fn server(ip: Ipv4Addr) {
    let at = SocketAddr::from((ip, TCP));
    let speed = |n: usize, t: Instant| note(format!("{} MB/s", n as u128 / 1000 / t.elapsed().as_millis().max(1)));
    let mut s = ask(at, "echo\n");
    check("our address is known", s.local_addr().is_ok_and(|a| !a.ip().is_unspecified()));
    s.write_all(b"there and back").unwrap();
    let mut buf = [0; 2000];
    check("a server's echo", s.read_exact(&mut buf[..14]).is_ok() && &buf[..14] == b"there and back");

    let n = 251 * 80_000;
    let t = Instant::now();
    let mut got = Vec::new();
    ask(at, &format!("give {n}\n")).read_to_end(&mut got).unwrap();
    speed(n, t);
    check("20 MB from it", got.len() == n && got.iter().zip(pattern(251).iter().cycle()).all(|(a, b)| a == b));
    let t = Instant::now();
    let mut s = ask(at, &format!("count {n}\n"));
    s.write_all(&got).unwrap();
    let mut told = String::new();
    s.read_to_string(&mut told).unwrap();
    speed(n, t);
    check("20 MB to it", told.trim() == n.to_string());
    check("a reset ends it", !matches!(ask(at, "reset\n").read(&mut buf), Ok(1..)));

    let (fd, r) = begin(ip, TCP);
    let going = r == 0 || fails(r, EINPROGRESS);
    let done = ready(fd, POLLOUT, 5000) == POLLOUT && option(fd, SOL_SOCKET, SO_ERROR) == Some(0);
    check("connecting without waiting", going && done);
    let mut s = unsafe { TcpStream::from_raw_fd(fd) };
    s.write_all(b"echo\nabc").unwrap();
    check("and then an answer", ready(fd, POLLIN, 5000) == POLLIN && s.read(&mut buf).is_ok_and(|n| &buf[..n] == b"abc"));

    let ep = unsafe { epoll_create1(EPOLL_CLOEXEC) };
    let mut all: Vec<_> = (0..20).map(|_| ask(at, "echo\n")).collect();
    for (i, s) in all.iter_mut().enumerate() {
        let mut e = epoll_event { events: EPOLLIN as u32, u64: i as u64 };
        unsafe { epoll_ctl(ep, EPOLL_CTL_ADD, s.as_raw_fd(), &mut e) };
        s.write_all(&[i as u8]).unwrap();
    }
    let mut seen = [false; 20];
    let end = Instant::now() + Duration::from_secs(10);
    while seen.contains(&false) && Instant::now() < end {
        let mut e = [epoll_event { events: 0, u64: 0 }; 8];
        let n = unsafe { epoll_wait(ep, e.as_mut_ptr(), 8, 1000) };
        for e in &e[..n.max(0) as usize] {
            let i = e.u64 as usize;
            seen[i] |= all[i].read(&mut buf).is_ok_and(|n| n == 1) && buf[0] == i as u8;
        }
    }
    check("20 connections in an epoll", !seen.contains(&false));
    check::close(ep);

    let u = UdpSocket::bind("0.0.0.0:0").unwrap();
    u.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    u.connect((ip, UDP)).unwrap();
    check("UDP knows our address", u.local_addr().is_ok_and(|a| !a.ip().is_unspecified()));
    u.send(b"packet").unwrap();
    check("UDP there and back", u.recv(&mut buf).is_ok_and(|n| &buf[..n] == b"packet"));
}

#[no_mangle]
extern "C" fn main(argc: c_int, argv: *const *const c_char) -> c_int {
    let args: Vec<_> = (1..argc as usize).map(|i| unsafe { CStr::from_ptr(*argv.add(i)) }.to_string_lossy()).collect();
    if let [what, name] = &args[..] {
        // `net name NAME` only shows what the resolver says.
        if what == "name" {
            note(format!("{:?}", (&**name, 80).to_socket_addrs().map(|all| all.collect::<Vec<_>>())));
            return 0;
        }
    }
    thread::spawn(|| {
        nap(90_000);
        check("in time", false);
        unsafe { _exit(1) }
    });
    options();
    names();
    local_tcp();
    local_udp();
    udp_options();
    v6();
    if let Some(ip) = args.first().and_then(|a| a.parse().ok()) {
        server(ip);
    }
    result()
}
