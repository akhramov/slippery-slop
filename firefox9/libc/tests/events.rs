//! Pipes, sockets, eventfd, and waiting for them. Run it as
//!   {sleep 3; echo hello} | events
#![feature(rustc_private)]
extern crate libc;

mod check;

use check::{close, open, read, time, wait, write, *};
use libc::*;
use std::mem::{size_of, zeroed};
use std::os::raw::c_char;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicI32, Ordering::SeqCst};
use std::thread;

const FILE: &str = "/tmp/firefox9-events";

fn ms_since(from: i64) -> i64 {
    (time(CLOCK_MONOTONIC) - from) / 1_000_000
}

/// What poll says, or 0 for nothing
fn ready(fd: c_int, events: c_short, ms: c_int) -> c_short {
    let mut p = pollfd { fd, events, revents: 0 };
    if unsafe { poll(&mut p, 1, ms) } <= 0 { 0 } else { p.revents }
}

fn again(r: isize) -> bool {
    fails(r as i64, EAGAIN)
}

fn new_pipe(flags: c_int) -> [c_int; 2] {
    let mut p = [-1; 2];
    unsafe { pipe2(p.as_mut_ptr(), flags) };
    p
}

fn pair(style: c_int) -> [c_int; 2] {
    let mut s = [-1; 2];
    unsafe { socketpair(AF_UNIX, style, 0, s.as_mut_ptr()) };
    s
}

fn control(fd: c_int, what: c_int, arg: c_int) -> c_int {
    unsafe { fcntl(fd, what, arg) }
}

fn put(s: c_int, what: &[u8], flags: c_int) -> isize {
    unsafe { send(s, what.as_ptr().cast(), what.len(), flags) }
}

/// How much it got
fn take(s: c_int, buf: &mut [u8], flags: c_int) -> isize {
    unsafe { recv(s, buf.as_mut_ptr().cast(), buf.len(), flags) }
}

fn send_fds(s: c_int, text: &[u8], fds: &[c_int]) -> bool {
    unsafe {
        let mut control = [0u64; 40];
        let mut v = iovec { iov_base: text.as_ptr() as *mut c_void, iov_len: text.len() };
        let mut m: msghdr = zeroed();
        let len = size_of_val(fds) as c_uint;
        m.msg_iov = &mut v;
        m.msg_iovlen = 1;
        m.msg_control = control.as_mut_ptr().cast();
        m.msg_controllen = CMSG_SPACE(len) as _;
        let c = CMSG_FIRSTHDR(&m);
        (*c).cmsg_level = SOL_SOCKET;
        (*c).cmsg_type = SCM_RIGHTS;
        (*c).cmsg_len = CMSG_LEN(len) as _;
        CMSG_DATA(c).cast::<c_int>().copy_from(fds.as_ptr(), fds.len());
        sendmsg(s, &m, 0) == text.len() as isize
    }
}

/// The text, the descriptors and the flags, with room for so many
fn receive(s: c_int, most: usize, room: usize) -> Option<(Vec<u8>, Vec<c_int>, c_int)> {
    unsafe {
        let mut control = [0u64; 40];
        let mut text = vec![0; most];
        let mut v = iovec { iov_base: text.as_mut_ptr().cast(), iov_len: most };
        let mut m: msghdr = zeroed();
        m.msg_iov = &mut v;
        m.msg_iovlen = 1;
        m.msg_control = control.as_mut_ptr().cast();
        m.msg_controllen = CMSG_LEN((room * size_of::<c_int>()) as c_uint) as _;
        let n = usize::try_from(recvmsg(s, &mut m, MSG_CMSG_CLOEXEC)).ok()?;
        text.truncate(n);
        let mut fds = Vec::new();
        let mut c = CMSG_FIRSTHDR(&m);
        while !c.is_null() {
            let n = ((*c).cmsg_len as usize - CMSG_LEN(0) as usize) / size_of::<c_int>();
            fds.extend((0..n).map(|i| CMSG_DATA(c).cast::<c_int>().add(i).read()));
            c = CMSG_NXTHDR(&m, c);
        }
        Some((text, fds, m.msg_flags))
    }
}

fn pipes() {
    let mut buf = vec![0u8; 70000];
    let mut p = [-1; 2];
    check("pipe", unsafe { pipe(p.as_mut_ptr()) } == 0 && writes(p[1], b"abc") && gets(p[0], b"abc"));
    check("fstat says that it is one", stat_of(p[0]).is_some_and(|st| kind(&st) == S_IFIFO));
    check("poll of an empty pipe", ready(p[0], POLLIN, 0) == 0 && ready(p[1], POLLOUT, 0) == POLLOUT);
    let t = time(CLOCK_MONOTONIC);
    let ok = ready(p[0], POLLIN, 50) == 0;
    check("poll waits as long as it was told", ok && (49..500).contains(&ms_since(t)));

    let later = move |what: &'static [u8]| {
        thread::spawn(move || {
            nap(20);
            writes(p[1], what)
        })
    };
    later(b"x");
    check("poll wakes when something is written", ready(p[0], POLLIN, 5000) == POLLIN && gets(p[0], b"x"));
    later(b"yz");
    check("read waits for something", gets(p[0], b"yz"));
    check("reading the wrong end says EBADF", fails(read(p[1], &mut buf[..1]) as i64, EBADF));
    check("lseek says ESPIPE", fails(unsafe { lseek(p[0], 0, SEEK_CUR) }, ESPIPE));

    let ok = control(p[0], F_SETFL, O_NONBLOCK) == 0 && control(p[0], F_GETFL, 0) == O_RDONLY | O_NONBLOCK;
    check("fcntl sets O_NONBLOCK", ok && control(p[1], F_GETFL, 0) == O_WRONLY && again(read(p[0], &mut buf[..1])));
    control(p[1], F_SETFL, O_NONBLOCK);
    let mut sum = 0;
    while writes(p[1], &buf[..1000]) {
        sum += 1000;
    }
    check("a full pipe says EAGAIN", errno() == EAGAIN && sum == 65000 && ready(p[1], POLLOUT, 0) == 0);
    check("small writes are not divided", again(write(p[1], &buf[..4096])));
    check("large ones are", write(p[1], &buf[..5000]) == 536);
    let mut left = 0;
    check("FIONREAD", unsafe { ioctl(p[0], FIONREAD as _, &mut left) } == 0 && left == 65536);
    check("there is room after reading", read(p[0], &mut buf[..5000]) == 5000 && ready(p[1], POLLOUT, 0) == POLLOUT);
    close(p[1]);
    let mut rest = 0;
    let end = loop {
        match read(p[0], &mut buf) {
            n if n > 0 => rest += n,
            n => break n,
        }
    };
    check("then the end", end == 0 && rest == 65536 - 5000 && ready(p[0], POLLIN, 0) == POLLHUP);
    close(p[0]);
    let ok = fails(read(p[0], &mut buf[..1]) as i64, EBADF) && !close(p[0]);
    check("it is closed", ok && ready(p[0], POLLIN, 0) == POLLNVAL);

    let q = new_pipe(O_CLOEXEC | O_NONBLOCK);
    let ok = control(q[0], F_GETFD, 0) == FD_CLOEXEC;
    check("pipe2 with O_CLOEXEC", ok && again(read(q[0], &mut buf[..1])));
    close(q[0]);
    let ok = fails(write(q[1], b"x") as i64, EPIPE);
    check("EPIPE without a reader", ok && ready(q[1], POLLOUT, 0) == POLLOUT | POLLERR);
    close(q[1]);

    let p = new_pipe(0);
    let (d, e) = (unsafe { dup(p[1]) }, control(p[1], F_DUPFD_CLOEXEC, 100));
    close(p[1]);
    let mut ok = writes(d, b"1") && writes(e, b"2") && gets(p[0], b"12") && e == 100;
    close(d);
    ok &= ready(p[0], POLLIN, 0) == 0;
    close(e);
    check("dup, and the end only when all are closed", ok && gets(p[0], b""));
    let f = open("/dev/null", O_RDONLY);
    let q = new_pipe(0);
    check("dup2 over a pipe closes it", unsafe { dup2(f, q[1]) } == q[1] && gets(q[0], b""));
    close_all(&[q[0], q[1], p[0], f]);

    let p = new_pipe(0);
    let reader = thread::spawn(move || fails(read(p[0], &mut [0]) as i64, EBADF));
    nap(30);
    close(p[0]);
    check("closing wakes a reader", reader.join().unwrap_or(false));
    close(p[1]);

    let p = new_pipe(0);
    const WORDS: usize = 10007;
    let writer = thread::spawn(move || {
        for i in 0..1000 {
            let v: Vec<u8> = (i * WORDS..(i + 1) * WORDS).flat_map(|x| (x as u32).to_ne_bytes()).collect();
            if !writes(p[1], &v) {
                break;
            }
        }
        close(p[1])
    });
    let (mut have, mut expected, mut ok) = (0, 0u32, true);
    loop {
        let n = read(p[0], &mut buf[have..]);
        if n <= 0 {
            break;
        }
        have += n as usize;
        for word in buf[..have].chunks_exact(4) {
            ok &= word == expected.to_ne_bytes();
            expected += 1;
        }
        let whole = have & !3;
        buf.copy_within(whole..have, 0);
        have -= whole;
    }
    let _ = writer.join();
    check("40 MB from one thread to another in order", ok && expected == 1000 * WORDS as u32);
    close(p[0]);
}

fn sockets() {
    let mut buf = vec![0u8; 300000];
    let s = pair(SOCK_STREAM | SOCK_CLOEXEC | SOCK_NONBLOCK);
    let ok = writes(s[0], b"ab") && put(s[1], b"xyz", 0) == 3 && gets(s[0], b"xyz");
    check("socketpair", ok && take(s[1], &mut buf[..9], 0) == 2);
    let ok = stat_of(s[0]).is_some_and(|st| kind(&st) == S_IFSOCK);
    check("it is a socket", ok && control(s[0], F_GETFL, 0) == O_RDWR | O_NONBLOCK);
    check("nothing there says EAGAIN", again(take(s[0], &mut buf[..1], 0)));
    let option = |name| unsafe {
        let (mut v, mut len) = (-1, size_of::<c_int>() as socklen_t);
        (getsockopt(s[0], SOL_SOCKET, name, (&raw mut v).cast(), &mut len) == 0).then_some(v)
    };
    check("getsockopt", option(SO_SNDBUF) > Some(60000) && option(SO_ERROR) == Some(0));
    let ok = put(s[0], b"peek", 0) == 4 && take(s[1], &mut buf[..9], MSG_PEEK) == 4;
    check("MSG_PEEK", ok && take(s[1], &mut buf[..9], 0) == 4 && again(take(s[1], &mut buf[..9], 0)));
    let mut sum = 0;
    let n = loop {
        match put(s[0], &buf[..100000], 0) {
            n if n > 0 => sum += n,
            n => break n,
        }
    };
    check("it fills up", again(n) && ready(s[0], POLLIN | POLLOUT, 0) == 0);
    let n = loop {
        match take(s[1], &mut buf, 0) {
            n if n > 0 => sum -= n,
            n => break n,
        }
    };
    check("and empties", again(n) && sum == 0 && ready(s[0], POLLOUT, 0) == POLLOUT);
    let ok = unsafe { shutdown(s[0], SHUT_WR) } == 0 && take(s[1], &mut buf[..1], 0) == 0;
    let ok = ok && ready(s[1], POLLIN | POLLRDHUP, 0) == POLLIN | POLLRDHUP;
    check("shutdown for writing", ok && put(s[1], b"back", 0) == 4 && take(s[0], &mut buf[..9], 0) == 4);
    check("then writing says EPIPE", fails(put(s[0], b"x", MSG_NOSIGNAL) as i64, EPIPE));
    close(s[0]);
    let ok = ready(s[1], POLLIN, 0) & (POLLIN | POLLHUP) == POLLIN | POLLHUP;
    check("when the other is gone", ok && fails(put(s[1], b"x", MSG_NOSIGNAL) as i64, EPIPE));
    close(s[1]);

    let s = pair(SOCK_SEQPACKET);
    let ok = put(s[0], b"one", 0) == 3 && put(s[0], b"", 0) == 0 && put(s[0], b"three", 0) == 5;
    let lengths = [0; 3].map(|_| take(s[1], &mut buf[..99], 0));
    check("seqpacket keeps messages apart", ok && lengths == [3, 0, 5]);
    put(s[0], b"longer", 0);
    put(s[0], b"next", 0);
    let ok = receive(s[1], 2, 64).is_some_and(|(text, _, flags)| text == b"lo" && flags & MSG_TRUNC != 0);
    let ok = ok && take(s[1], &mut buf[..99], MSG_DONTWAIT) == 4;
    check("and cuts them", ok && again(take(s[1], &mut buf[..99], MSG_DONTWAIT)));
    close_all(&s);

    let s = pair(SOCK_STREAM);
    let p = new_pipe(0);
    let ok = put(s[0], b"before", 0) == 6 && send_fds(s[0], b"with", &[p[1], s[0]]);
    check("sendmsg with a pipe", ok && put(s[0], b"after", 0) == 5);
    close(p[1]);
    check("what is before it comes alone", receive(s[1], 99, 64).is_some_and(|m| m.0 == b"before" && m.1.is_empty()));
    let (text, fds, _) = receive(s[1], 99, 64).unwrap_or_default();
    let ok = text == b"withafter" && fds.len() == 2 && control(fds[0], F_GETFD, 0) == FD_CLOEXEC;
    check("then with the descriptors", ok && writes(fds[0], b"hi") && gets(p[0], b"hi"));
    close_all(&fds);
    check("closed again with that", gets(p[0], b""));
    close(p[0]);
    let p = new_pipe(0);
    send_fds(s[0], b"x", &p[1..]);
    close_all(&[p[1], s[0], s[1]]);
    check("and when nobody took them", gets(p[0], b""));
    close(p[0]);

    let s = pair(SOCK_STREAM);
    let f = open(FILE, O_RDWR | O_CREAT | O_TRUNC);
    let ok = writes(f, b"contents") && send_fds(s[0], b"f", &[f, f]);
    close(f);
    let (_, fds, _) = receive(s[1], 9, 64).unwrap_or_default();
    let ok = ok && fds.len() == 2 && unsafe { lseek(fds[0], 3, SEEK_SET) } == 3;
    check("a file", ok && gets(fds[1], b"tents"));
    close_all(&fds);
    send_fds(s[0], b"f", &[s[0]; 3]);
    let (_, fds, flags) = receive(s[1], 9, 2).unwrap_or_default();
    check("too little room says MSG_CTRUNC", fds.len() == 2 && flags & MSG_CTRUNC != 0);
    close_all(&fds);
    let _ = std::fs::remove_file(FILE);
    close_all(&s);
}

struct Queue(c_int);

impl Queue {
    fn new() -> Self {
        Queue(unsafe { epoll_create1(EPOLL_CLOEXEC) })
    }

    fn change(&self, op: c_int, fd: c_int, events: c_int, data: u64) -> c_int {
        let mut e = epoll_event { events: events as u32, u64: data };
        unsafe { epoll_ctl(self.0, op, fd, &mut e) }
    }

    /// The data of those that are ready
    fn wait(&self, ms: c_int) -> Vec<u64> {
        let mut e = [epoll_event { events: 0, u64: 0 }; 8];
        let n = unsafe { epoll_wait(self.0, e.as_mut_ptr(), 8, ms) };
        e[..n.max(0) as usize].iter().map(|e| e.u64).collect()
    }
}

/// Reads or writes what an eventfd has
fn count(fd: c_int) -> Option<u64> {
    get(fd, 8).map(|v| u64::from_ne_bytes(v.try_into().unwrap_or_default()))
}

fn add(fd: c_int, n: u64) -> bool {
    writes(fd, &n.to_ne_bytes())
}

fn events() {
    let c = unsafe { eventfd(3, EFD_NONBLOCK | EFD_CLOEXEC) };
    check("eventfd", c >= 0 && add(c, 5) && count(c) == Some(8) && again(read(c, &mut [0; 8])));
    let d = unsafe { eventfd(2, EFD_SEMAPHORE | EFD_NONBLOCK) };
    let counts = [count(d), count(d), count(d)];
    check("eventfd as a semaphore", counts == [Some(1), Some(1), None] && errno() == EAGAIN);

    let q = Queue::new();
    let p = new_pipe(O_NONBLOCK);
    let ok = q.0 >= 0 && q.change(EPOLL_CTL_ADD, c, EPOLLIN, 1) == 0;
    let ok = ok && q.change(EPOLL_CTL_ADD, p[0], EPOLLIN | EPOLLET, 2) == 0;
    check("epoll_ctl", ok && fails(q.change(EPOLL_CTL_ADD, c, EPOLLIN, 1), EEXIST) && q.wait(0).is_empty());
    add(c, 1);
    let ok = q.wait(0) == [1] && q.wait(0) == [1];
    check("level triggered", ok && count(c) == Some(1) && q.wait(0).is_empty());
    let ok = writes(p[1], b"a") && q.wait(0) == [2] && q.wait(0).is_empty();
    check("edge triggered", ok && writes(p[1], b"b") && q.wait(0) == [2] && q.wait(0).is_empty());
    let once = || q.change(EPOLL_CTL_MOD, p[0], EPOLLIN | EPOLLONESHOT, 2) == 0 && q.wait(0) == [2];
    check("one shot", once() && writes(p[1], b"c") && q.wait(0).is_empty() && once());
    let ok = add(c, 1) && ready(q.0, POLLIN, 0) == POLLIN;
    check("epoll in poll", ok && count(c) == Some(1) && ready(q.0, POLLIN, 0) == 0);
    thread::spawn(move || {
        nap(20);
        add(c, 1)
    });
    check("epoll_wait wakes", q.wait(5000) == [1]);
    let t = time(CLOCK_MONOTONIC);
    let ok = unsafe { epoll_ctl(q.0, EPOLL_CTL_DEL, c, null_mut()) } == 0;
    check("epoll_ctl takes away", ok && q.wait(30).is_empty() && ms_since(t) >= 29);
    close_all(&p);
    count(c);
    check("what is closed is not in it", q.wait(0).is_empty());
    let f = open("/dev/null", O_RDONLY);
    check("a file says EPERM", fails(q.change(EPOLL_CTL_ADD, f, EPOLLIN, 0), EPERM));
    close_all(&[f, q.0, d]);

    unsafe {
        let mut r: fd_set = zeroed();
        FD_SET(c, &mut r);
        let mut t = timeval { tv_sec: 0, tv_usec: 20000 };
        let ok = select(c + 1, &mut r, null_mut(), null_mut(), &mut t) == 0 && !FD_ISSET(c, &r);
        add(c, 1);
        FD_SET(c, &mut r);
        check("select", ok && select(c + 1, &mut r, null_mut(), null_mut(), null_mut()) == 1 && FD_ISSET(c, &r));
    }
    close(c);
}

/// Rings of threads pass tokens, each waiting with poll or epoll.
fn many() {
    const THREADS: usize = 12;
    const STEPS: usize = 3 * 2000;
    let pairs: Vec<_> = (0..THREADS).map(|_| pair(SOCK_STREAM | SOCK_NONBLOCK)).collect();
    let t = time(CLOCK_MONOTONIC);
    let ok = on_threads(THREADS, |i| {
        let (from, to) = (pairs[(i + THREADS - 1) % THREADS][1], pairs[i][0]);
        let q = Queue::new();
        q.change(EPOLL_CTL_ADD, from, if i % 3 == 0 { EPOLLIN | EPOLLET } else { EPOLLIN }, 0);
        if i % 4 == 0 {
            writes(to, b"t");
        }
        let mut seen = 0;
        while seen < STEPS {
            let some = if i % 2 != 0 { ready(from, POLLIN, 10000) != 0 } else { !q.wait(10000).is_empty() };
            if !some {
                break;
            }
            while let Some(v) = get(from, 64).filter(|v| !v.is_empty()) {
                seen += v.len();
                if !writes(to, &v) {
                    break;
                }
            }
        }
        close(q.0);
        seen >= STEPS
    });
    check("3 tokens around 12 threads 2000 times", ok);
    note(format_args!("{:.1} us for each step", ms_since(t) as f64 * 1000.0 / (STEPS * THREADS) as f64));
    pairs.iter().for_each(|p| _ = close_all(p));

    let ok = on_threads(8, |_| {
        (0..200).all(|_| {
            let (p, s) = (new_pipe(0), pair(SOCK_STREAM));
            let ok = send_fds(s[0], b"q", &p[..1]);
            let (_, got, _) = receive(s[1], 1, 64).unwrap_or_default();
            let ok = ok && got.len() == 1 && writes(p[1], b"z") && gets(got[0], b"z");
            close_all(&p) && close_all(&s) && close_all(&got) && ok
        })
    });
    check("8 threads opening and closing", ok);
}

/// The end that the signal handler writes to
static SIGNALS: AtomicI32 = AtomicI32::new(-1);

extern "C" fn child_ended(_: c_int) {
    writes(SIGNALS.load(SeqCst), b"c");
}

fn killed_by(status: Option<c_int>, signal: c_int) -> bool {
    status.is_some_and(|s| WIFSIGNALED(s) && WTERMSIG(s) == signal)
}

fn exited(status: Option<c_int>, code: c_int) -> bool {
    status.is_some_and(|s| WIFEXITED(s) && WEXITSTATUS(s) == code)
}

fn children() {
    let s = pair(SOCK_STREAM);
    let pid = child(|| {
        close(s[0]);
        let p = new_pipe(0);
        let ok = gets(s[1], b"hello") && send_fds(s[1], b"here", &p[1..]);
        close(p[1]);
        let ok = ok && gets(p[0], b"parent") && gets(p[0], b"");
        if ok && thread::spawn(|| 1).join().is_ok_and(|n| n == 1) { 7 } else { 1 }
    });
    close(s[1]);
    check("fork", pid > 0 && writes(s[0], b"hello"));
    let (text, fds, _) = receive(s[0], 99, 64).unwrap_or_default();
    check("a child sends a descriptor", text == b"here" && fds.len() == 1 && writes(fds[0], b"parent"));
    close_all(&fds);
    check("wait has what it ended with", exited(wait(pid), 7));
    check("its socket is closed", gets(s[0], b""));
    check("no more children", fails(unsafe { waitpid(-1, null_mut(), 0) }, ECHILD));
    close(s[0]);

    let s = pair(SOCK_STREAM);
    let pid = child(|| {
        thread::spawn(move || {
            writes(s[1], b"!");
            forever()
        });
        thread::spawn(|| loop {
            unsafe { eventfd(0, 0) };
            close(3000);
        });
        read(new_pipe(0)[0], &mut [0]);
        0
    });
    close(s[1]);
    let ok = gets(s[0], b"!") && unsafe { waitpid(pid, null_mut(), WNOHANG) } == 0;
    let f = open(&format!("/proc/{pid}/notepg"), O_WRONLY);
    writes(f, b"kill");
    close(f);
    check("a child that is killed closes its socket", ok && gets(s[0], b""));
    check("and wait says so", killed_by(wait(pid), SIGKILL));
    close(s[0]);

    let s = pair(SOCK_STREAM);
    let pid = child(|| {
        thread::spawn(|| {
            nap(20);
            unsafe { _exit(3) }
        });
        forever()
    });
    close(s[1]);
    check("a child ended by another thread", gets(s[0], b"") && exited(wait(pid), 3));
    close(s[0]);

    let signals = new_pipe(O_NONBLOCK);
    SIGNALS.store(signals[1], SeqCst);
    unsafe { signal(SIGCHLD, child_ended as extern "C" fn(c_int) as sighandler_t) };
    let pid = child(|| {
        close(signals[0]);
        unsafe { raise(SIGABRT) }
    });
    let seen = ready(signals[0], POLLIN, 5000) == POLLIN;
    let info = unsafe {
        let mut si: siginfo_t = zeroed();
        let r = waitid(P_PID, pid as id_t, &mut si, WEXITED | WNOHANG | WNOWAIT);
        signal(SIGCHLD, SIG_DFL);
        r == 0 && si.si_pid() == pid && si.si_status() == SIGABRT
    };
    check("SIGCHLD", seen && info);
    check("abort in a child", killed_by(wait(pid), SIGABRT));
    close_all(&signals);

    let pid = child(|| forever());
    let send = |signal| unsafe { kill(pid, signal) };
    let ok = send(0) == 0 && send(SIGTERM) == 0 && killed_by(wait(pid), SIGTERM);
    check("kill", ok && fails(send(0), ESRCH));

    let s = pair(SOCK_STREAM);
    let pid = child(|| {
        // Without cleaning up
        let ctl = open(&format!("/proc/{}/ctl", unsafe { getpid() }), O_WRONLY);
        writes(s[1], b"!");
        writes(ctl, b"kill");
        forever()
    });
    close(s[1]);
    let ok = gets(s[0], b"!") && gets(s[0], b"");
    check("a child that the kernel kills at once", ok && wait(pid).is_some_and(|s| WIFSIGNALED(s)));
    close(s[0]);
}

fn input() {
    let t = time(CLOCK_MONOTONIC);
    let ok = ready(0, POLLIN, 0) == 0;
    let ok = ok && ready(0, POLLIN, 10000) & POLLIN != 0;
    check("poll of what the shell gave us", ok && ms_since(t) > 100);
    check("reading it", gets(0, b"hello\n"));
    check("and its end", ready(0, POLLIN, 10000) != 0 && gets(0, b""));

    let f = open(FILE, O_RDWR | O_CREAT | O_TRUNC);
    let both = POLLIN | POLLOUT;
    check("files are always ready", ready(f, both, 0) == both && control(f, F_GETFL, 0) == O_RDWR);
    let g = open(FILE, O_RDONLY);
    let ok = control(g, F_GETFL, 0) == O_RDONLY && unsafe { ioctl(g, FIOCLEX as _, null::<c_char>()) } == 0;
    check("fcntl knows how they are open", ok && control(g, F_GETFD, 0) == FD_CLOEXEC);
    close_all(&[f, g]);
    let _ = std::fs::remove_file(FILE);
}

fn clocks() {
    let (start, wall) = (time(CLOCK_MONOTONIC), time(CLOCK_REALTIME));
    let mut last = start;
    let ok = (0..300000).all(|_| {
        let t = time(CLOCK_MONOTONIC);
        std::mem::replace(&mut last, t) <= t
    });
    check("the monotonic clock goes forwards", ok);
    note(format_args!("{} ns each", (last - start) / 300000));
    nap(200);
    let apart = (time(CLOCK_REALTIME) - wall) - (time(CLOCK_MONOTONIC) - start);
    check("as fast as the other", apart.abs() < 20_000_000);
}

fn memory() {
    const PAGE: usize = 4096;
    const MANY: usize = 20000;
    let new = |len| map(len, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0).unwrap_or(null_mut());
    let all = new(MANY * 2 * PAGE);
    let t = time(CLOCK_MONOTONIC);
    let mut ok = !all.is_null()
        && (0..MANY).all(|i| unsafe {
            let p = all.add(i * 2 * PAGE);
            p.write(1);
            unmap(p, PAGE)
        });
    let again: Vec<_> = (0..MANY / 2).map(|_| new(PAGE)).collect();
    for &p in &again {
        // There may have been others before all this, but nothing behind it is needed.
        ok &= !p.is_null() && p < all.wrapping_add(MANY * 2 * PAGE) && unsafe { p.replace(2) } == 0;
    }
    check("20000 holes in memory are used again", ok);
    note(format_args!("{:.1} us each", ms_since(t) as f64 * 1000.0 / (MANY * 3 / 2) as f64));
    note(format_args!("{} of them in older holes before these", again.iter().filter(|&&p| p < all).count()));
    again.iter().for_each(|&p| _ = unmap(p, PAGE));
    unmap(all, MANY * 2 * PAGE);
    let p = new(MANY * 2 * PAGE);
    check("and become one again", p == all && unsafe { p.add(2 * PAGE).read() } == 0);
    unmap(p, MANY * 2 * PAGE);
}

#[no_mangle]
extern "C" fn main() -> c_int {
    input();
    pipes();
    sockets();
    events();
    many();
    children();
    clocks();
    memory();
    result()
}
