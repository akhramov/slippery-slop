//! Files, folders and what the system says about itself. Run it as
//!   list=(one two) files
#![feature(rustc_private)]
extern crate libc;

mod check;

use check::{close, open, wait, write, *};
use libc::*;
use std::ffi::{CStr, OsStr};
use std::fs;
use std::mem::zeroed;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::{env, thread};

const TOP: &str = "/tmp/burrow-files";

fn stat_at(path: &str) -> Option<libc::stat> {
    unsafe {
        let mut st = zeroed();
        (libc::stat(c(path).as_ptr(), &mut st) == 0).then_some(st)
    }
}

fn text(path: &str) -> Vec<u8> {
    fs::read(path).unwrap_or_default()
}

fn variable(name: &str) -> Option<&'static CStr> {
    unsafe {
        let v = getenv(c(name).as_ptr());
        (!v.is_null()).then(|| CStr::from_ptr(v))
    }
}

fn folders() {
    let none = format!("{TOP}/none");
    let make = || unsafe { mkdir(c(TOP).as_ptr(), 0o755) };
    check("mkdir and stat of a folder", make() == 0 && stat_at(TOP).is_some_and(|st| kind(&st) == S_IFDIR));
    check("mkdir again says EEXIST", fails(make(), EEXIST));
    check("stat of nothing says ENOENT", stat_at(&none).is_none() && errno() == ENOENT);
    check("open of nothing says ENOENT", fails(open(&none, O_RDONLY), ENOENT));

    let made = (0..300).all(|i| fs::write(format!("{TOP}/file {i}"), vec![b'x'; i]).is_ok());
    let last = stat_at(&format!("{TOP}/file 299"));
    check("size of a file", made && last.is_some_and(|st| kind(&st) == S_IFREG && st.st_size == 299));
    let entries = fs::read_dir(TOP).into_iter().flatten().flatten().filter_map(|e| e.metadata().ok());
    let sizes: Vec<_> = entries.filter(|m| m.is_file()).map(|m| m.len()).collect();
    check("300 files in a folder", sizes.len() == 300 && sizes.iter().sum::<u64>() == 299 * 300 / 2);

    let here = env::set_current_dir(TOP).and_then(|_| env::current_dir());
    check("chdir and getcwd", here.is_ok_and(|p| p.ends_with("burrow-files")));
    check("relative path", unsafe { access(c"file 7".as_ptr(), R_OK) } == 0);
    check("realpath", fs::canonicalize("file 7").is_ok_and(|p| p.ends_with("burrow-files/file 7")));

    let fd = open("file 299", O_RDWR);
    let mut buf = [0u8; 5];
    let ok = unsafe {
        pwrite(fd, b"abc".as_ptr().cast(), 3, 100) == 3 && pread(fd, buf.as_mut_ptr().cast(), 5, 99) == 5
    };
    check("pread, pwrite and lseek", ok && buf == *b"xabcx" && unsafe { lseek(fd, 0, SEEK_END) } == 299);
    let ok = map(299, PROT_READ, MAP_PRIVATE, fd, 0).is_some_and(|p| {
        let s = unsafe { std::slice::from_raw_parts(p, 300) };
        s[99..104] == *b"xabcx" && s[299] == 0 && unmap(p, 299)
    });
    check("private mapping of a file", ok);
    close(fd);
}

fn system() {
    let cpus = thread::available_parallelism().map_or(0, |n| n.get());
    let pages = unsafe { sysconf(_SC_PHYS_PAGES) };
    note(format_args!("{cpus} processors, {} MB of memory", pages / 256));
    check("processors and memory", cpus >= 1 && pages > 1000);

    let (mut low, mut size) = (null_mut(), 0);
    let ok = unsafe {
        let mut a: pthread_attr_t = zeroed();
        pthread_getattr_np(pthread_self(), &mut a) == 0 && pthread_attr_getstack(&a, &mut low, &mut size) == 0
    };
    let here = &raw const low as usize;
    let around = (low as usize..low as usize + size).contains(&here);
    check("extent of the main stack", ok && size > 7 << 20 && size <= 8 << 20 && around);

    check("environment", variable("user") == Some(c"glenda") && variable("nothing").is_none());
    check("list in the environment", variable("list") == Some(c"one two"));

    let ok = env::set_current_dir("/").is_ok() && fs::remove_dir_all(TOP).is_ok();
    check("remove it all", ok && !Path::new(TOP).exists());

    let me = fs::read_link("/proc/self/exe").unwrap_or_default();
    let ok = me.is_absolute() && fs::canonicalize("/proc/self/exe").is_ok_and(|p| p == me);
    let size = fs::metadata(&me).map_or(0, |m| m.len());
    check("/proc/self/exe is this program", ok && size > 100000 && me.file_name() == Some(OsStr::new("files")));
    let x = format!("{TOP}/x");
    let _ = fs::create_dir(TOP).and_then(|_| fs::write(&x, "x"));
    let real = fs::canonicalize(format!("{TOP}/./../burrow-files//x"));
    check("realpath", real.is_ok_and(|p| p == Path::new(&x)));
    let none = fs::canonicalize(format!("{TOP}/none"));
    check("realpath of nothing says ENOENT", none.is_err_and(|e| e.raw_os_error() == Some(ENOENT)));
    let _ = fs::remove_dir_all(TOP);
}

const BOTH: c_int = PROT_READ | PROT_WRITE;

fn at(p: Option<*mut u8>, i: usize) -> u8 {
    p.map_or(0, |p| unsafe { p.add(i).read_volatile() })
}

fn set(p: Option<*mut u8>, i: usize, v: u8) {
    if let Some(p) = p {
        unsafe { p.add(i).write_volatile(v) };
    }
}

/// Memory that has a descriptor, as SharedMemoryPlatform_posix.cpp uses it, and mapped files.
fn shared() {
    const SIZE: usize = 300000;
    let fd = unsafe { memfd_create(c"test".as_ptr(), MFD_CLOEXEC | MFD_ALLOW_SEALING) };
    let ok = fd >= 0 && unsafe { ftruncate(fd, SIZE as off_t) } == 0;
    let st = stat_of(fd);
    check("memfd_create", ok && st.is_some_and(|st| st.st_size == SIZE as i64 && kind(&st) == S_IFREG));
    let ro = open(&format!("/proc/self/fd/{fd}"), O_RDONLY | O_CLOEXEC);
    let ok = ro >= 0 && unsafe { fcntl(ro, F_GETFL) } == O_RDONLY;
    check("the same to read only", ok && write(ro, b"x") < 0);
    let a = map(SIZE, BOTH, MAP_SHARED, fd, 0);
    let b = map(SIZE, PROT_READ, MAP_SHARED, ro, 0);
    let third = map(4096, BOTH, MAP_SHARED, fd, 8192);
    check("mapped three times", a.is_some() && b.is_some() && third.is_some() && at(a, SIZE - 1) == 0);
    check("not to write when read only", map(4096, BOTH, MAP_SHARED, ro, 0).is_none() && errno() == EACCES);
    b"seen".iter().enumerate().for_each(|(i, &v)| set(third, 1 + i, v));
    let mut buf = [0u8; 4];
    let ok = at(b, 8193) == b's' && unsafe { pread(ro, buf.as_mut_ptr().cast(), 4, 8193) } == 4 && buf == *b"seen";
    let ok = ok && unsafe { pwrite(fd, b"S".as_ptr().cast(), 1, 8193) } == 1;
    check("all see the same", ok && at(b, 8193) == b'S');
    let seals = F_SEAL_GROW | F_SEAL_SHRINK;
    let ok = unsafe { fcntl(fd, F_ADD_SEALS, seals) == 0 && fcntl(fd, F_GET_SEALS) == seals };
    check("seals", ok);
    close_all(&[fd, ro]);
    let gone = |p: Option<*mut u8>, from: usize, len| p.is_some_and(|p| unmap(p.wrapping_add(from), len));
    check("munmap of one", gone(third, 0, 4096) && at(a, 8193) == b'S');
    check("munmap of a part", gone(a, 4096, 4096) && at(b, 8193) == b'S');
    let ok = gone(a, 0, 4096) && gone(a, 8192, SIZE - 8192);
    check("the last mapping keeps it", ok && at(b, 8194) == b'e' && gone(b, 0, SIZE));

    let name = c"/burrow".as_ptr();
    let new = || unsafe { shm_open(name, O_RDWR | O_CREAT | O_EXCL, 0o600) };
    let fd = new();
    check("shm_open", fd >= 0 && fails(new(), EEXIST));
    let ro = unsafe { shm_open(name, O_RDONLY, 0) };
    let ok = ro >= 0 && unsafe { shm_unlink(name) } == 0;
    check("shm_unlink", ok && fails(unsafe { shm_open(name, O_RDWR, 0) }, ENOENT));
    let ok = unsafe { posix_fallocate(fd, 0, 100000) } == 0;
    check("posix_fallocate", ok && stat_of(ro).is_some_and(|st| st.st_size == 100000));
    let a = map(100000, BOTH, MAP_SHARED, fd, 0);
    check("new memory is zero", a.is_some() && (0..100000).all(|i| at(a, i) == 0));
    (0..100000).for_each(|i| set(a, i, 1));
    gone(a, 0, 100000);
    close_all(&[fd, ro]);

    let n = map(4096, BOTH, MAP_SHARED | MAP_ANON, -1, 0);
    let pid = child(|| {
        set(n, 1, at(n, 0) + 1);
        set(n, 0, 5);
        0
    });
    check("a child shares it", wait(pid) == Some(0) && at(n, 0) == 5 && at(n, 1) == 1);
    gone(n, 0, 4096);

    let ok = on_threads(8, |t| {
        (0..200).all(|i| {
            let size = 4096 * (1 + (i * 7 + t) % 50);
            let fd = unsafe { memfd_create(c"t".as_ptr(), 0) };
            let ok = unsafe { ftruncate(fd, size as off_t) } == 0;
            let p = map(size, BOTH, MAP_SHARED, fd, 0);
            close(fd);
            let ok = ok && p.is_some() && at(p, 0) == 0 && at(p, size - 1) == 0;
            set(p, 0, 1);
            set(p, size - 1, 1);
            ok && gone(p, 0, size)
        })
    });
    check("8 threads mapping", ok);

    let path = &format!("{TOP}/mapped");
    let _ = fs::create_dir(TOP).and_then(|_| fs::write(path, [b'a'; 10000]));
    let (fd, other) = (open(path, O_RDWR), open(path, O_RDWR));
    let a = map(10000, BOTH, MAP_SHARED, fd, 0);
    let b = map(4096, BOTH, MAP_SHARED, other, 4096);
    set(a, 5000, b'b');
    check("a file mapped twice", at(a, 0) == b'a' && at(b, 5000 - 4096) == b'b');
    set(b, 1, b'c');
    let ok = a.is_some_and(|a| unsafe { msync(a.cast(), 10000, MS_SYNC) } == 0);
    let now = text(path);
    check("msync writes it", ok && now.len() == 10000 && now[5000] == b'b' && now[4097] == b'c');
    set(a, 9999, b'd');
    gone(a, 0, 10000);
    gone(b, 0, 4096);
    close_all(&[fd, other]);
    check("and so does munmap", text(path).last() == Some(&b'd'));
    let _ = fs::remove_dir_all(TOP);
}

fn changes() {
    let name = |n: &str| format!("{TOP}{n}");
    let there = |n: &str| Path::new(&name(n)).exists();
    let make = |n: &str, what: &str| fs::write(name(n), what).is_ok();
    let mv = |from: &str, to: &str| unsafe { rename(c(&name(from)).as_ptr(), c(&name(to)).as_ptr()) };
    let _ = fs::create_dir_all(name("/one")).and_then(|_| fs::create_dir_all(name("/two")));

    let ok = make("/one/x", "x") && mv("/one/x", "/one/y") == 0;
    check("rename", ok && text(&name("/one/y")) == b"x" && !there("/one/x"));
    let ok = make("/one/z", "z") && mv("/one/z", "/one/y") == 0;
    check("over another", ok && text(&name("/one/y")) == b"z");
    let ok = make("/two/y", "old") && mv("/one/y", "/two/y") == 0;
    check("to another folder", ok && text(&name("/two/y")) == b"z" && !there("/one/y"));
    check("of nothing says ENOENT", fails(mv("/one/y", "/two/y"), ENOENT));
    check("of a folder", mv("/one", "/three") == 0 && Path::new(&name("/three")).is_dir());
    check("over a full folder says ENOTEMPTY", fails(mv("/three", "/two"), ENOTEMPTY));
    let ok = env::set_current_dir(TOP).and_then(|_| fs::rename("two/y", "here")).is_ok();
    check("with paths from here", ok && text(&name("/here")) == b"z" && env::set_current_dir("/").is_ok());

    let f = &name("/here");
    let t = [1_000_000_000, 1_234_567_890].map(|tv_sec| timespec { tv_sec, tv_nsec: 0 });
    let ok = unsafe { utimensat(AT_FDCWD, c(f).as_ptr(), t.as_ptr(), 0) } == 0;
    check("utimensat", ok && fs::metadata(f).is_ok_and(|m| m.mtime() == 1_234_567_890));
    let fd = open(f, O_RDWR);
    let ok = unsafe { futimens(fd, null()) } == 0;
    check("futimens to now", ok && stat_of(fd).is_some_and(|st| st.st_mtime > 1_700_000_000));
    check("write and fsync", writes(fd, b"0123456789") && unsafe { fsync(fd) == 0 && fdatasync(fd) == 0 });
    let cut = |len| unsafe { ftruncate(fd, len) } == 0;
    let ok = cut(5000) && stat_of(fd).is_some_and(|st| st.st_size == 5000);
    let now = text(f);
    check("ftruncate to more", ok && now.len() == 5000 && now[4999] == 0 && now[9] == b'9');
    check("to less", cut(4) && text(f) == b"0123");
    check("to nothing", cut(0) && text(f).is_empty());
    let ok = unsafe {
        let mut l: flock = zeroed();
        l.l_type = F_WRLCK as _;
        let ok = fcntl(fd, F_SETLK, &l) == 0 && libc::flock(fd, LOCK_EX | LOCK_NB) == 0;
        ok && fcntl(fd, F_GETLK, &mut l) == 0 && l.l_type == F_UNLCK as c_short
    };
    check("locks", ok);
    close(fd);
    let mode = |m| unsafe { chmod(c(f).as_ptr(), m) } == 0;
    let ok = mode(0o400) && stat_at(f).is_some_and(|st| st.st_mode & 0o777 == 0o400);
    check("chmod", ok && mode(0o600));
    // As gnulib does it, to be sure that it is no link.
    let ok = unsafe {
        let fd = libc::open(c(f).as_ptr(), O_PATH | O_NOFOLLOW | O_CLOEXEC);
        let link = readlinkat(fd, c"".as_ptr(), [0; 9].as_mut_ptr(), 9) == -1 && *__errno_location() == ENOENT;
        let ok = chmod(c(&format!("/proc/self/fd/{fd}")).as_ptr(), 0o440) == 0;
        close(fd);
        link && ok && stat_at(f).is_some_and(|st| st.st_mode & 0o777 == 0o440)
    };
    check("chmod by number", ok && mode(0o600));
    let may = |m| unsafe { access(c(f).as_ptr(), m) } == 0;
    check("access", may(F_OK) && may(R_OK | W_OK) && !may(X_OK) && mode(0o700) && may(X_OK) && mode(0o600));
    let ok = unsafe {
        let old = umask(0o077);
        let (file, folder) = (format!("{TOP}/own"), format!("{TOP}/ours"));
        let ok = close(libc::open(c(&file).as_ptr(), O_CREAT | O_WRONLY, 0o666)) && mkdir(c(&folder).as_ptr(), 0o777) == 0;
        let is = |path: &str, mode| stat_at(path).is_some_and(|st| st.st_mode & 0o777 == mode);
        umask(old) == 0o077 && ok && is(&file, 0o600) && is(&folder, 0o700)
    };
    check("umask", ok);
    let _ = fs::remove_dir_all(TOP);
}

fn limits() {
    let (mut v, mut u, mut r, mut un): (statvfs, rusage, rlimit, utsname) = unsafe { zeroed() };
    let ok = unsafe { libc::statvfs(c"/tmp".as_ptr(), &mut v) } == 0;
    check("statvfs", ok && v.f_bavail * v.f_frsize as u64 > 1 << 30);
    (0..300_000_000u64).for_each(|i| _ = std::hint::black_box(i));
    let ok = unsafe { getrusage(RUSAGE_SELF, &mut u) } == 0;
    let ms = u.ru_utime.tv_sec * 1000 + u.ru_utime.tv_usec / 1000;
    check("getrusage", ok && ms > 50 && u.ru_maxrss > 500);
    note(format_args!("{ms} ms in the program, {} KB", u.ru_maxrss));
    let ok = unsafe {
        getrlimit(RLIMIT_NOFILE, &mut r) == 0
            && sysconf(_SC_OPEN_MAX) == 5000
            && sysconf(_SC_PAGESIZE) == 4096
            && pathconf(c"/tmp".as_ptr(), _PC_NAME_MAX) == 255
    };
    check("getrlimit and sysconf", ok && r.rlim_cur == 5000);
    let ok = unsafe { uname(&mut un) } == 0;
    let [system, release, version, node, machine] =
        [&un.sysname, &un.release, &un.version, &un.nodename, &un.machine].map(|s| unsafe { CStr::from_ptr(s.as_ptr()) });
    check("uname", ok && machine == c"x86_64" && !node.is_empty());
    note(format_args!("{system:?} {release:?} {version:?} on {node:?}"));
}

fn variables() {
    let home = variable("HOME").is_some_and(|h| h.to_bytes().starts_with(b"/"));
    check("HOME, USER and TMPDIR", home && variable("USER") == Some(c"glenda") && variable("TMPDIR") == Some(c"/tmp"));
    let set = |name: &str, value: &str, over| unsafe { setenv(c(name).as_ptr(), c(value).as_ptr(), over) };
    let unset = |name: &str| unsafe { unsetenv(c(name).as_ptr()) };
    let ok = set("one", "1", 1) == 0 && set("one", "2", 0) == 0 && variable("one") == Some(c"1");
    check("setenv", ok && set("one", "3", 1) == 0 && variable("one") == Some(c"3"));
    // It stays in the environment.
    let two = c("two=2").into_raw();
    let ok = unsafe { putenv(two) } == 0 && variable("two") == Some(c"2") && unset("one") == 0;
    check("putenv and unsetenv", ok && variable("one").is_none() && variable("two") == Some(c"2"));
    check("wrong names say EINVAL", fails(set("a=b", "", 1), EINVAL) && unset("") < 0);

    let ok = on_threads(8, |t| {
        (0..2000).all(|i| {
            let (name, value) = (format!("thread{t}_{}", i % 40), i.to_string());
            let ok = set(&name, &value, 1) == 0 && variable(&name) == Some(&c(&value));
            let ok = ok && variable("two") == Some(c"2");
            ok && (i % 3 != 0 || unset(&name) == 0 && variable(&name).is_none())
        })
    });
    check("8 threads changing the environment", ok);
}

#[no_mangle]
extern "C" fn main() -> c_int {
    let _ = fs::remove_dir_all(TOP);
    folders();
    system();
    shared();
    changes();
    limits();
    variables();
    result()
}
