//! Less common system calls: those that change what is known about a file, and those that ask what
//! there is and how much.

use crate::calls::{put, string};
use crate::stat::*;
use crate::p9::{self, *};
use core::ffi::{c_int, CStr};
use core::mem::zeroed;
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use crate::linux::*;

/// The most descriptors that the kernel lets a program have
pub const NUMBERS: usize = 5000;
const OTRUNC: c_int = 16;
/// What umask has taken away from new files. Plan 9 has no such thing, so a program starts with nothing.
static KEPT: AtomicU32 = AtomicU32::new(0);

fn permissions(mode: u32) -> u32 {
    mode & 0o777 & !KEPT.load(Relaxed)
}

/// The current one.
pub fn folder() -> Result<Path> {
    let fd = p9::open(c".", O_RDONLY).map_err(or(ENOENT))?;
    let path = fd2path(fd).map_err(|_| Errno(ERANGE));
    let _ = p9::close(fd);
    path
}

pub fn open(path: &CStr, flags: c_int, mode: u32) -> Result {
    const OCEXEC: c_int = 32;
    const OEXCL: c_int = 0x1000;
    let has = |flag, theirs| if flags & flag != 0 { theirs } else { 0 };
    if flags & O_DIRECTORY != 0 && !is_folder(&status(File::Path(path))?) {
        return Err(Errno(ENOTDIR));
    }
    let path = match path.to_bytes() {
        b"/dev/urandom" => c"/dev/random",
        b"/dev/tty" => c"/dev/cons",
        _ => path,
    };
    let how = flags & O_ACCMODE | has(O_TRUNC, OTRUNC) | has(O_CLOEXEC, OCEXEC);
    let new = flags & O_CREAT != 0;
    let old = if new && flags & O_EXCL != 0 { Err(Failed) } else { p9::open(path, how) };
    let fd = old.or_else(|e| if new { p9::create(path, how | has(O_EXCL, OEXCL), permissions(mode)) } else { Err(e) });
    let fd = fd.map_err(or(ENOENT))?;
    if flags & O_APPEND != 0 {
        let _ = p9::seek(fd, 0, SEEK_END);
    }
    Ok(fd as usize)
}

/// Plan 9 removes files and empty folders alike.
pub fn remove(path: &CStr, folder: bool) -> Result {
    match (is_folder(&status(File::Path(path))?), folder) {
        (true, false) => Err(Errno(EISDIR)),
        (false, true) => Err(Errno(ENOTDIR)),
        _ => p9::remove(path).map(|_| 0).map_err(or(if folder { ENOTEMPTY } else { EACCES })),
    }
}

pub fn new_folder(path: &CStr, mode: u32) -> Result {
    if status(File::Path(path)).is_ok() {
        return Err(Errno(EEXIST));
    }
    let fd = p9::create(path, O_RDONLY, DMDIR | permissions(mode)).map_err(or(EACCES))?;
    let _ = p9::close(fd);
    Ok(0)
}

/// Where it leads. There are no links but those that Linux has in /proc.
pub fn link(path: &CStr) -> Result<Path> {
    match path.to_bytes().strip_prefix(b"/proc/self") {
        Some(b"/exe") => Ok(crate::start::program()),
        // realpath asks for each part of a path.
        Some(b"" | b"/fd") => Err(Errno(EINVAL)),
        Some(name) if name.starts_with(b"/fd/") => fd2path(decimal(&name[4..]) as c_int).map_err(|_| Errno(ENOENT)),
        _ => status(File::Path(path)).and(Err(Errno(EINVAL))),
    }
}

/// What a path names, which is an open file by its number if Linux would take it from /proc.
fn named(path: &CStr) -> File<'_> {
    match path.to_bytes().strip_prefix(b"/proc/self/fd/") {
        Some(number) => File::Open(decimal(number) as c_int),
        None => File::Path(path),
    }
}

/// As much as there is room for, and how much that is
///
/// # Safety
/// There is.
pub unsafe fn give(from: &[u8], to: usize, room: usize) -> usize {
    let n = from.len().min(room);
    (to as *mut u8).copy_from(from.as_ptr(), n);
    n
}

/// The folder that it is in, and its name there.
fn parts(path: &[u8]) -> (&[u8], &[u8]) {
    let n = path.iter().rposition(|&c| c == b'/').map_or(0, |n| n + 1);
    path.split_at(n)
}

fn folder_of(path: &[u8]) -> Result<stat> {
    let (folder, _) = parts(path);
    status(File::Path(Path::of(&[folder, b"."]).as_c()))
}

/// Without slashes at the end.
fn trimmed(path: &CStr) -> Result<Path> {
    let path = path.to_bytes();
    let n = path.iter().rposition(|&c| c != b'/').map_or(path.len().min(1), |n| n + 1);
    let mut p = Path::new();
    if p.push(&path[..n]) { Ok(p) } else { Err(Errno(ENAMETOOLONG)) }
}

/// Another file in place of the first, as Plan 9 cannot move them between folders.
fn move_over(from: &CStr, to: &CStr, mode: u32) -> Result {
    let mut buf = [0; 16384];
    let input = p9::open(from, O_RDONLY).map_err(or(ENOENT))?;
    let output = match p9::create(to, O_WRONLY, mode & 0o777) {
        Ok(fd) => fd,
        Err(e) => {
            let e = or(EACCES)(e);
            let _ = p9::close(input);
            return Err(e);
        }
    };
    let done = loop {
        match p9::pread(input, &mut buf, -1) {
            Ok(0) => break Ok(0),
            Ok(n) if matches!(p9::pwrite(output, &buf[..n], -1), Ok(k) if k == n) => (),
            _ => break Err(failure(EIO)),
        }
    };
    let _ = (p9::close(input), p9::close(output));
    let _ = p9::remove(if done.is_ok() { from } else { to });
    done
}

/// What is at the new name is removed first, so for a moment there may be nothing.
fn rename(from: &CStr, to: &CStr) -> Result {
    let (a, b) = (trimmed(from)?, trimmed(to)?);
    let same = |x: &stat, y: &stat| x.st_ino == y.st_ino && x.st_dev == y.st_dev;
    let name = parts(b.as_bytes()).1;
    if name.len() > 900 {
        return Err(Errno(ENAMETOOLONG));
    }
    let x = status(File::Path(a.as_c()))?;
    if let Ok(y) = status(File::Path(b.as_c())) {
        if same(&x, &y) {
            return Ok(0);
        }
        match (is_folder(&x), is_folder(&y)) {
            (false, true) => return Err(Errno(EISDIR)),
            (true, false) => return Err(Errno(ENOTDIR)),
            (_, folder) => p9::remove(b.as_c()).map_err(or(if folder { ENOTEMPTY } else { EACCES }))?,
        };
    }
    if same(&folder_of(a.as_bytes())?, &folder_of(b.as_bytes())?) {
        Change::name(name).apply(File::Path(a.as_c()))
    } else if is_folder(&x) {
        Err(Errno(EXDEV))
    } else {
        move_over(a.as_c(), b.as_c(), x.st_mode)
    }
}

/// File servers keep the time of reading to themselves, so only that of writing is set.
fn set_times(file: File, t: Option<&[timespec; 2]>) -> Result {
    let to = match t.map(|t| t[1]) {
        Some(t) if t.tv_nsec == UTIME_OMIT => return status(file).map(|_| 0),
        Some(t) if t.tv_nsec != UTIME_NOW => t.tv_sec,
        _ => nsec() / 1_000_000_000,
    };
    Change::nothing().mtime(to).apply(file)
}

fn truncate(file: File, size: i64) -> Result {
    if size < 0 {
        return Err(Errno(EINVAL));
    }
    let now = status(file)?.st_size;
    if now == size {
        return Ok(0);
    }
    let Err(e) = Change::nothing().length(size).apply(file) else { return Ok(0) };
    // Not all servers do that.
    if size != 0 && size < now {
        return Err(e);
    }
    let path: Path = match file {
        File::Path(p) => Path::of(&[p.to_bytes()]),
        File::Open(fd) => fd2path(fd).map_err(|_| e)?,
    };
    let fd = p9::open(path.as_c(), if size == 0 { O_WRONLY | OTRUNC } else { O_WRONLY }).map_err(or(EACCES))?;
    let done = if size == 0 { Ok(0) } else { p9::pwrite(fd, b"\0", size - 1).map(|_| 0).map_err(or(EIO)) };
    let _ = p9::close(fd);
    done
}

fn allocate(fd: c_int, mode: usize, end: i64) -> Result {
    let now = status(File::Open(fd))?.st_size;
    match mode {
        0 if end > now => truncate(File::Open(fd), end),
        0 => Ok(0),
        _ => Err(Errno(EOPNOTSUPP)),
    }
}

/// Nobody says how large a file server is, or how full.
fn filesystem(file: File) -> Result<statfs> {
    status(file)?;
    // SAFETY: numbers.
    let mut f: statfs = unsafe { zeroed() };
    f.f_type = 0x01021997; // 9P
    f.f_bsize = 4096;
    f.f_frsize = 4096;
    f.f_blocks = 1 << 26;
    f.f_bfree = 1 << 24;
    f.f_bavail = 1 << 24;
    f.f_files = 1 << 24;
    f.f_ffree = 1 << 24;
    f.f_namelen = 255;
    Ok(f)
}

/// Of the calling thread, as each is a process of its own.
fn usage(who: c_int) -> Result<rusage> {
    // SAFETY: numbers.
    let mut u: rusage = unsafe { zeroed() };
    if who == RUSAGE_CHILDREN {
        return Ok(u);
    }
    let path = Text::<32>::of(&[b"/proc/"]).number(pid() as u64).and(b"/status");
    let text: Text<512> = read_text(path.as_c()).map_err(or(EIO))?;
    // Name, user, state; then milliseconds in the program, the kernel and all, the same of the
    // children, and kilobytes. The first three have 28, 28 and 12 characters.
    let mut v = text.as_bytes().get(68..).unwrap_or(b"").split(|&c| c == b' ').filter(|w| !w.is_empty()).map(decimal);
    let mut next = || v.next().unwrap_or(0) as i64;
    let time = |ms: i64| timeval { tv_sec: ms / 1000, tv_usec: ms % 1000 * 1000 };
    u.ru_utime = time(next());
    u.ru_stime = time(next());
    (0..4).for_each(|_| _ = next());
    u.ru_maxrss = next();
    Ok(u)
}

fn limit(what: c_int) -> Result<rlimit> {
    let (cur, max) = match what {
        RLIMIT_NOFILE => (NUMBERS as u64, NUMBERS as u64),
        RLIMIT_STACK => (8 << 20, RLIM_INFINITY),
        RLIMIT_CORE => (0, 0),
        0..=15 => (RLIM_INFINITY, RLIM_INFINITY),
        _ => return Err(Errno(EINVAL)),
    };
    Ok(rlimit { rlim_cur: cur, rlim_max: max })
}

fn uname() -> utsname {
    // SAFETY: characters.
    let mut u: utsname = unsafe { zeroed() };
    let fill = |to: &mut [u8], s: &[u8]| to[..s.len()].copy_from_slice(s);
    let node: Text<64> = read_text(c"/dev/sysname").unwrap_or(Text::of(&[b"cirno"]));
    fill(&mut u.sysname, b"Plan9");
    fill(&mut u.nodename, node.as_bytes());
    fill(&mut u.release, b"4");
    fill(&mut u.version, b"9front");
    fill(&mut u.machine, b"x86_64");
    u
}

/// Nothing if the call is not one of these.
///
/// # Safety
/// The arguments are as the system call has them.
pub unsafe fn system_call(n: usize, a: usize, b: usize, c: usize, d: usize) -> Option<Result> {
    let fd = a as c_int;
    let there = |fd| status(File::Open(fd)).map(|_| 0).map_err(|_| Errno(EBADF));
    Some(match n {
        SYS_rename => rename(string(a), string(b)),
        SYS_renameat | SYS_renameat2 => match (inside(fd, string(b)), inside(c as c_int, string(d))) {
            (Ok(p), Ok(q)) => rename(p.as_c(), q.as_c()),
            (Err(e), _) | (_, Err(e)) => Err(e),
        },
        SYS_utimensat => {
            let times = (c as *const [timespec; 2]).as_ref();
            match b {
                0 => set_times(File::Open(fd), times),
                _ => inside(fd, string(b)).and_then(|p| set_times(File::Path(p.as_c()), times)),
            }
        }
        SYS_truncate => truncate(File::Path(string(a)), b as i64),
        SYS_ftruncate => truncate(File::Open(fd), b as i64),
        SYS_fallocate => allocate(fd, b, (c + d) as i64),
        SYS_chmod | SYS_fchmod | SYS_fchmodat | SYS_fchmodat2 => {
            let change = |file: File, mode: usize| {
                let folder = if is_folder(&status(file)?) { DMDIR } else { 0 };
                Change::nothing().mode(mode as u32 & 0o777 | folder).apply(file)
            };
            match n {
                SYS_chmod => change(named(string(a)), b),
                SYS_fchmod => change(File::Open(fd), b),
                _ => inside(fd, string(b)).and_then(|p| change(File::Path(p.as_c()), c)),
            }
        }
        SYS_symlink | SYS_symlinkat | SYS_link | SYS_linkat => Err(Errno(EPERM)),
        SYS_fsync | SYS_fdatasync => there(fd).inspect(|_| {
            // Changing nothing asks for this: see stat(5). Some servers do not have it.
            let _ = Change::nothing().apply(File::Open(fd));
        }),
        SYS_flock => there(fd), // nobody else knows of locks
        SYS_chown | SYS_lchown | SYS_fchown | SYS_fchownat | SYS_sync | SYS_fadvise64 | SYS_mlock | SYS_munlock
        | SYS_sigaltstack | SYS_sched_setaffinity | SYS_sched_setscheduler | SYS_setpriority
        | SYS_setrlimit | SYS_setpgid => Ok(0),
        SYS_umask => Ok(KEPT.swap(a as u32 & 0o777, Relaxed) as usize),
        SYS_statfs => put(b, filesystem(File::Path(string(a)))),
        SYS_fstatfs => put(b, filesystem(File::Open(fd))),
        SYS_getrusage => put(b, usage(fd)),
        SYS_getrlimit => put(b, limit(fd)),
        SYS_prlimit64 if d == 0 => Ok(0),
        SYS_prlimit64 => put(d, limit(b as c_int)),
        SYS_uname => put(a, Ok(uname())),
        SYS_getpgrp | SYS_getpgid | SYS_getsid | SYS_setsid => Ok(crate::shared::me().pid.get() as usize),
        _ => return None,
    })
}
