//! Programs that start others: execve, posix_spawn, and what goes on in the new program.
#![feature(rustc_private)]
#![no_main]
extern crate libc;

mod check;

use check::{c, check, child, close, errno, get, gets, map, nap, note, result, wait, writes};
use libc::*;
use std::ffi::{c_char, CStr, CString};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::fd::AsRawFd;
use std::process::{Command, Stdio};
use std::ptr::null;
use std::sync::atomic::{AtomicI32, Ordering::SeqCst};
use std::time::Instant;
use std::{env, fs, thread};

const SELF: &str = "/proc/self/exe";
const SIZE: usize = 1 << 20;

fn execute(path: &str, args: &[&str], env: &[&str]) -> c_int {
    let list = |all: &[&str]| all.iter().map(|s| c(s)).collect::<Vec<CString>>();
    let pointers = |all: &[CString]| all.iter().map(|s| s.as_ptr()).chain([null()]).collect::<Vec<_>>();
    let (args, env) = (list(args), list(env));
    unsafe { execve(c(path).as_ptr(), pointers(&args).as_ptr(), pointers(&env).as_ptr()) }
}

/// This program again, to do one of the things at the end.
fn again(what: &str) -> c_int {
    execute(SELF, &["exec", what], &["GREETING=hello  world", "EMPTY="]);
    100
}

fn pair(style: c_int) -> [c_int; 2] {
    let mut fd = [-1; 2];
    unsafe { socketpair(AF_UNIX, style, 0, fd.as_mut_ptr()) };
    fd
}

fn pipes(flags: c_int) -> [c_int; 2] {
    let mut fd = [-1; 2];
    unsafe { pipe2(fd.as_mut_ptr(), flags) };
    fd
}

fn shared_word(at: *mut u8) -> &'static AtomicI32 {
    unsafe { &*at.cast() }
}

fn futex(word: &AtomicI32, op: c_int, value: c_int) -> i64 {
    let t = timespec { tv_sec: 10, tv_nsec: 0 };
    unsafe { syscall(SYS_futex, word.as_ptr(), op, value, &raw const t) }
}

/// As Firefox starts its other processes.
fn like_firefox() {
    let ([ours, theirs], [there, back]) = (pair(SOCK_STREAM), pipes(0));
    let [closed, _open] = pipes(O_CLOEXEC);
    let memory = unsafe { memfd_create(c("shared").as_ptr(), MFD_CLOEXEC) };
    unsafe { ftruncate(memory, SIZE as i64) };
    let at = map(SIZE, PROT_READ | PROT_WRITE, MAP_SHARED, memory, 0).unwrap();
    unsafe { at.add(SIZE - 1).write(42) };
    let threads: Vec<_> = (0..4).map(|_| thread::spawn(|| nap(300))).collect();
    let t = Instant::now();
    let pid = child(|| {
        unsafe {
            dup2(theirs, 20);
            dup2(memory, 21);
            dup2(back, 22);
            dup2(closed, 23);
            fcntl(23, F_SETFD, FD_CLOEXEC);
            for fd in (3..5000).filter(|fd| !(20..24).contains(fd)) {
                libc::close(fd);
            }
        }
        again("like firefox")
    });
    close(theirs);
    close(back);
    let said = get(ours, 100);
    note(format!("{} ms", t.elapsed().as_millis()));
    check("the new program finds the socket", said.as_deref() == Some(format!("I am {pid}").as_bytes()));
    check("and hears from us", writes(ours, b"go on"));
    let word = shared_word(at);
    let slept = futex(word, FUTEX_WAIT, 0);
    check("a futex across programs, and the memory", word.load(SeqCst) == 7 && (slept == 0 || errno() == EAGAIN));
    let mut text = Vec::new();
    while let Some(more) = get(there, 4096).filter(|v| !v.is_empty()) {
        text.extend(more);
    }
    let text = String::from_utf8_lossy(&text);
    text.lines().for_each(|l| check(&format!("there: {}", l.trim_start_matches("no: ")), !l.starts_with("no: ")));
    check("its pipe ends with it", text.lines().count() == 9);
    check("how it has ended", wait(pid) == Some(7 << 8));
    check("so does the socket", gets(ours, b""));
    check("our environment is ours", env::var_os("GREETING").is_none() && !fs::exists("/env/GREETING").unwrap_or(true));
    threads.into_iter().for_each(|t| t.join().unwrap());
    check::close_all(&[ours, there, closed, memory]);
}

/// The other side of that
fn firefoxs_child() -> c_int {
    writes(20, format!("I am {}", unsafe { getpid() }).as_bytes());
    let mut lines = String::new();
    let mut say = |what: &str, ok: bool| lines += &format!("{}{what}\n", if ok { "" } else { "no: " });
    say("the socket", gets(20, b"go on"));
    say("what was close-on-exec is closed", unsafe { fcntl(23, F_GETFD) } < 0 && errno() == EBADF);
    say("a variable with two blanks", env::var("GREETING").is_ok_and(|v| v == "hello  world"));
    say("an empty one", env::var("EMPTY").is_ok_and(|v| v.is_empty()));
    say("one that was not given is not there", env::var_os("NOT_FOR_THE_CHILD").is_none());
    say("its own name", fs::read_link(SELF).is_ok_and(|p| p.is_absolute() && p.ends_with("programs")));
    let at = map(SIZE, PROT_READ | PROT_WRITE, MAP_SHARED, 21, 0);
    say("the memory", at.is_some_and(|at| unsafe { *at.add(SIZE - 1) } == 42));
    let status = wait(child(|| 5));
    say("its own children", status == Some(5 << 8));
    say("threads", check::on_threads(4, |_| true));
    if let Some(at) = at {
        nap(100);
        shared_word(at).store(7, SeqCst);
        futex(shared_word(at), FUTEX_WAKE, 1);
    }
    writes(22, lines.as_bytes());
    7
}

fn others() {
    // The new program waits for a child of the old one.
    check("children stay when it becomes another", wait(child(|| {
        let pid = child(|| { nap(300); 6 });
        execute(SELF, &["exec", "wait", &pid.to_string()], &[]);
        100
    })) == Some(0));
    check("the threads end when it becomes another", wait(child(|| {
        (0..4).for_each(|_| _ = thread::spawn(|| { nap(500); unsafe { _exit(99) } }));
        nap(50);
        again("later")
    })) == Some(3 << 8));
    // The helpers of the program that has connected carry this.
    match TcpListener::bind("127.0.0.1:0") {
        Err(e) => note(format!("no network here: {e}")),
        Ok(l) => {
            let mut a = TcpStream::connect(l.local_addr().unwrap()).unwrap();
            let b = l.accept().unwrap().0;
            let pid = child(|| {
                unsafe { dup2(b.as_raw_fd(), 20) };
                again("tcp")
            });
            let mut buf = [0; 14];
            let sent = a.write_all(b"to the child").is_ok();
            let there = a.read_exact(&mut buf).is_ok() && &buf == b"from the child";
            check("a TCP connection goes on in the new program", sent && there && wait(pid) == Some(0));
        }
    }
    let fails = |path: &str, e: c_int| execute(path, &["x"], &[]) == -1 && errno() == e;
    check("a program that is not there", fails("/bin/nothing", ENOENT));
    check("a folder", fails("/bin", EACCES));
    fs::write("/tmp/text", "this is no program\n").unwrap();
    unsafe { chmod(c("/tmp/text").as_ptr(), 0o755) };
    check("a text", fails("/tmp/text", ENOEXEC));
    let _ = fs::remove_file("/tmp/text");
}

/// Programs of the system's know nothing of our descriptors.
fn systems_own() {
    let r = Command::new("/bin/rc").args(["-c", "echo out; echo err >[1=2]; exit 3"]).output().unwrap();
    check("its output", r.stdout == b"out\n" && r.stderr == b"err\n");
    check("how it has ended", r.status.code() == Some(3));
    check("without an error", Command::new("test").args(["-e", "/env"]).status().is_ok_and(|s| s.success()));
    check("with one", Command::new("test").args(["-e", "/nothing"]).status().is_ok_and(|s| s.code() == Some(1)));
    check("not there", Command::new("nothing").spawn().is_err_and(|e| e.raw_os_error() == Some(ENOENT)));
    let mut p = Command::new("cat").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let sent: Vec<u8> = (0..300_000).map(|i| (i % 251) as u8).collect();
    let (mut to, copy) = (p.stdin.take().unwrap(), sent.clone());
    let t = thread::spawn(move || to.write_all(&copy));
    let mut got = Vec::new();
    p.stdout.take().unwrap().read_to_end(&mut got).unwrap();
    check("300 KB there and back", t.join().unwrap().is_ok() && got == sent && p.wait().unwrap().success());
    let r = Command::new("rc").args(["-c", "echo -n $GREETING"]).env("GREETING", "from us").output().unwrap();
    check("a variable", r.stdout == b"from us");
    let mut p = Command::new("sleep").arg("100").spawn().unwrap();
    nap(200);
    p.kill().unwrap();
    let t = Instant::now();
    check("kill", p.wait().is_ok_and(|s| !s.success()) && t.elapsed().as_secs() < 5);
    let r = Command::new(env::current_exe().unwrap()).arg("later").status();
    check("posix_spawn of our own", r.is_ok_and(|s| s.code() == Some(3)));
}

#[no_mangle]
extern "C" fn main(argc: c_int, argv: *const *const c_char) -> c_int {
    let args: Vec<_> = (1..argc as usize).map(|i| unsafe { CStr::from_ptr(*argv.add(i)) }.to_str().unwrap()).collect();
    match args[..] {
        ["like firefox"] => return firefoxs_child(),
        ["tcp"] => return !(gets(20, b"to the child") && writes(20, b"from the child")) as c_int,
        ["later"] => {
            nap(700);
            return 3;
        }
        ["wait", pid] => return (wait(pid.parse().unwrap()) != Some(6 << 8)) as c_int,
        _ => (),
    }
    env::set_var("NOT_FOR_THE_CHILD", "1");
    like_firefox();
    others();
    systems_own();
    result()
}
