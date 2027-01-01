//! What musl calls. What is missing says ENOSYS.

use crate::calls::{self, put, string};
use crate::clock::{self, SECOND};
use crate::files;
use crate::linux::*;
use crate::memory;
use crate::p9::{self, *};
use crate::process::exit_thread;
use crate::shared::me;
use crate::sockets::pieces;
use crate::stat::{entries, inside, status};
use crate::{code, futex, program, signals, start};
use core::ffi::{c_int, CStr};
use core::sync::atomic::Ordering::Relaxed;

/// The same as Linux's calls return it.
fn number(r: Result) -> isize {
    r.map_or_else(|e| -(e.0 as isize), |v| v as isize)
}

#[no_mangle]
unsafe extern "C" fn __p9_syscall(n: usize, a: usize, b: usize, c: usize, d: usize, e: usize, f: usize) -> isize {
    // Files are the kernel's and go there at once.
    if n > SYS_write || me().object(a as c_int).is_some() {
        if let Some(r) = calls::system_call(n, [a, b, c, d, e, f]).or_else(|| files::system_call(n, a, b, c, d)) {
            return number(r);
        }
    }
    number(system_call(n, [a, b, c, d, e, f]))
}

fn pages(len: usize) -> usize {
    len.next_multiple_of(PAGE)
}

/// Each piece, until one is not done whole.
fn all(v: &[iovec], f: impl Fn(&iovec) -> core::result::Result<usize, Failed>) -> Result {
    let mut sum = 0;
    for v in v.iter().filter(|v| v.iov_len > 0) {
        match f(v) {
            Ok(n) => {
                sum += n;
                if n < v.iov_len {
                    break;
                }
            }
            Err(_) if sum > 0 => break,
            Err(e) => return Err(or(EIO)(e)),
        }
    }
    Ok(sum)
}

/// Of /dev/swap: "<bytes> memory", "<bytes> pagesize", ..., "<used>/<all> user".
fn information() -> Result<sysinfo> {
    // SAFETY: numbers.
    let mut si: sysinfo = unsafe { core::mem::zeroed() };
    si.mem_unit = 1;
    let text: Text<512> = read_text(c"/dev/swap").map_err(or(EIO))?;
    for line in text.as_bytes().split(|&c| c == b'\n') {
        if line.ends_with(b" memory") {
            si.totalram = decimal(line);
        } else if line.ends_with(b" user") {
            let all = line.split(|&c| c == b'/').nth(1).map_or(0, decimal);
            si.freeram = all.saturating_sub(decimal(line)) * PAGE as u64;
        }
    }
    Ok(si)
}

/// A bit for each processor
fn processors(room: usize) -> Result<u64> {
    if room < 8 {
        return Err(Errno(EINVAL));
    }
    let n = read_text::<32>(c"/env/NPROC").map_or(1, |t| decimal(t.as_bytes())).clamp(1, 64);
    Ok(u64::MAX >> (64 - n))
}

fn random(to: &mut [u8]) -> Result {
    let fd = p9::open(c"/dev/random", O_RDONLY).map_err(|_| Errno(ENOSYS))?;
    let n = pread(fd, to, -1).map_err(|_| Errno(EIO));
    let _ = p9::close(fd);
    n
}

fn sleep_for(ns: i64) -> Result {
    if ns > 0 {
        sleep((ns as usize).div_ceil(1_000_000).min(1 << 30));
    }
    Ok(0)
}

/// Whether anybody may do that with a file. Whether we may is found out by doing it.
fn allows(mode: u32, what: usize) -> Result {
    let anybody = (mode | mode >> 3 | mode >> 6) as usize & 7;
    if what & 7 & !anybody == 0 { Ok(0) } else { Err(Errno(EACCES)) }
}

/// Calls about something in an open folder
///
/// # Safety
/// As for the next.
unsafe fn in_folder(n: usize, fd: c_int, name: &CStr, c: usize, d: usize) -> Result {
    let path = inside(fd, name)?;
    let path = path.as_c();
    match n {
        SYS_openat => files::open(path, c as c_int, d as u32),
        SYS_readlinkat => files::link(path).map(|to| files::give(to.as_bytes(), c, d)),
        SYS_unlinkat => files::remove(path, c as c_int & AT_REMOVEDIR != 0),
        SYS_mkdirat => files::new_folder(path, c as u32),
        SYS_faccessat => allows(status(File::Path(path))?.st_mode, c),
        _ if name.is_empty() && d as c_int & AT_EMPTY_PATH != 0 => put(c, status(File::Open(fd))),
        _ => put(c, status(File::Path(path))),
    }
}

/// # Safety
/// The arguments are as the system call has them.
unsafe fn system_call(n: usize, [a, b, c, d, e, f]: [usize; 6]) -> Result {
    let fd = a as c_int;
    let time = |at: usize| clock::length(&*(at as *const timespec));
    match n {
        SYS_read => pread_raw(fd, b as *mut u8, c, -1).map_err(or(EIO)),
        SYS_write => pwrite_raw(fd, b as *const u8, c, -1).map_err(or(EIO)),
        SYS_pread64 => pread_raw(fd, b as *mut u8, c, d as i64).map_err(or(EIO)),
        SYS_pwrite64 => pwrite_raw(fd, b as *const u8, c, d as i64).map_err(or(EIO)),
        SYS_readv => all(pieces(b as *const _, c), |v| pread_raw(fd, v.iov_base.cast(), v.iov_len, -1)),
        SYS_writev => all(pieces(b as *const _, c), |v| pwrite_raw(fd, v.iov_base.cast(), v.iov_len, -1)),
        SYS_lseek => p9::seek(fd, b as i64, c as c_int).map_err(|_| Errno(ESPIPE)),
        SYS_open => files::open(string(a), b as c_int, c as u32),
        SYS_unlink => files::remove(string(a), false),
        SYS_rmdir => files::remove(string(a), true),
        // Asks whether an open file is a link, which none is.
        SYS_readlinkat if string(b).is_empty() => Err(Errno(ENOENT)),
        SYS_openat | SYS_readlinkat | SYS_unlinkat | SYS_mkdirat | SYS_faccessat | SYS_newfstatat => in_folder(n, fd, string(b), c, d),
        SYS_stat | SYS_lstat => put(b, status(File::Path(string(a)))),
        SYS_fstat => put(b, status(File::Open(fd))),
        SYS_access => allows(status(File::Path(string(a)))?.st_mode, b),
        SYS_readlink => files::link(string(a)).map(|to| files::give(to.as_bytes(), b, c)),
        SYS_getdents64 => entries(fd, core::slice::from_raw_parts_mut(b as *mut u8, c)),
        SYS_getcwd => {
            let path = files::folder()?;
            let path = path.as_c().to_bytes_with_nul();
            if path.len() > b { Err(Errno(ERANGE)) } else { Ok(files::give(path, a, b)) }
        }
        SYS_chdir => p9::chdir(string(a)).map(|_| 0).map_err(or(ENOENT)),
        SYS_mkdir => files::new_folder(string(a), b as u32),
        SYS_ioctl => crate::tty::ioctl(fd, b as c_int, c),

        SYS_mmap => {
            let at = memory::map(a, b, d as c_int, e as c_int, f as i64)?;
            code::allow(at, c as c_int);
            Ok(at)
        }
        SYS_munmap if a % PAGE != 0 => Err(Errno(EINVAL)),
        SYS_munmap => memory::give(a, pages(b)),
        SYS_madvise => {
            if c as c_int == MADV_DONTNEED {
                memory::empty(a, pages(b));
            }
            Ok(0)
        }
        // musl finds the end of the main stack with this. For the rest it can copy.
        SYS_mremap => Err(Errno(if start::is_on_stack(a) { ENOMEM } else { ENOSYS })),
        SYS_mprotect => {
            code::allow(a, c as c_int);
            Ok(0) // nothing is protected
        }
        SYS_brk => Ok(0),      // musl then uses mmap

        SYS_futex => futex::system_call(a, b as c_int, c as c_int, d, f as u32),
        SYS_exit => exit_thread(),
        SYS_exit_group => {
            let status = a as c_int & 255;
            let text = if status == 0 { Text::new() } else { Text::<8>::new().number(status as u64) };
            program::end_group(text.as_bytes(), status << 8)
        }
        SYS_set_tid_address => {
            mine(Mine::Clear).store(a, Relaxed);
            Ok(pid() as usize)
        }
        // Threads are processes, but of one program.
        SYS_getpid => Ok(me().pid.get() as usize),
        SYS_gettid => Ok(pid() as usize),
        SYS_getuid | SYS_geteuid | SYS_getgid | SYS_getegid => Ok(1000),
        SYS_prctl => Ok(0),          // names of threads
        SYS_rt_sigprocmask => signals::mask(fd, b as *const u64, c as *mut u64),
        SYS_setitimer => signals::set_timer(fd, b as *const _, c as *mut _),
        SYS_getitimer => signals::set_timer(fd, core::ptr::null(), b as *mut _),
        SYS_sched_getaffinity => put(c, processors(b)).map(|_| 8),
        SYS_sysinfo => put(a, information()),
        SYS_sched_yield => {
            sleep(0);
            Ok(0)
        }

        SYS_clock_gettime => {
            put(b, clock::time(fd).map(|t| timespec { tv_sec: t / SECOND, tv_nsec: t % SECOND }))
        }
        SYS_clock_getres => put(b, Ok(timespec { tv_sec: 0, tv_nsec: 1 })),
        SYS_clock_nanosleep if b as c_int & TIMER_ABSTIME != 0 => sleep_for(time(c).saturating_sub(clock::time(fd)?)),
        SYS_clock_nanosleep => sleep_for(time(c)),
        SYS_nanosleep => sleep_for(time(a)),
        SYS_getrandom => random(core::slice::from_raw_parts_mut(a as *mut u8, b)),
        _ => Err(Errno(ENOSYS)),
    }
}
