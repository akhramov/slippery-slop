//! posix_spawn. musl's runs the child in the parent's memory until it starts the program, but here
//! that would be a thread. So this forks.

use crate::linux::*;
use crate::p9::*;
use crate::{exec, program, sockets};
use core::ffi::{c_char, c_int, c_uint, CStr};
use core::ptr::null;

const CLOSE: c_int = 1;
const DUP2: c_int = 2;
const OPEN: c_int = 3;
const CHDIR: c_int = 4;
const FCHDIR: c_int = 5;

/// A thing to do in the child, as musl's posix_spawn_file_actions_add* make it. The last is first.
#[repr(C)]
struct Action {
    next: *const Action,
    prev: *const Action,
    what: c_int,
    fd: c_int,
    from: c_int,
    flags: c_int,
    mode: c_uint,
    path: [c_char; 0],
}

#[repr(C)]
struct Actions {
    pad: [c_int; 2],
    all: *const Action,
}

type List = *const *const c_char;
type Exec = unsafe extern "C" fn(*const c_char, List, List) -> c_int;

/// Groups, signals and priorities are not there, so all that counts is how to look for the program.
#[repr(C)]
struct Attributes {
    flags: c_int,
    group: c_int,
    signals: [u64; 32],
    priority: [c_int; 2],
    exec: Option<Exec>,
}

extern "C" {
    fn __p9_syscall(n: usize, a: usize, b: usize, c: usize, d: usize, e: usize, f: usize) -> isize;
}

/// As the program would do it
unsafe fn system(n: usize, a: usize, b: usize, c: usize) -> Result {
    match __p9_syscall(n, a, b, c, 0, 0, 0) {
        r if r < 0 => Err(Errno(-r as c_int)),
        r => Ok(r as usize),
    }
}

unsafe fn act(a: &Action) -> Result {
    let (fd, path) = (a.fd as usize, a.path.as_ptr() as usize);
    match a.what {
        CLOSE => system(SYS_close, fd, 0, 0).or(Ok(0)),
        DUP2 if a.from == a.fd => system(SYS_fcntl, fd, F_SETFD as usize, 0),
        DUP2 => system(SYS_dup2, a.from as usize, fd, 0),
        OPEN => {
            let new = system(SYS_open, path, a.flags as usize, a.mode as usize)?;
            if new != fd {
                system(SYS_dup2, new, fd, 0)?;
                system(SYS_close, new, 0, 0)?;
            }
            Ok(0)
        }
        CHDIR => system(SYS_chdir, path, 0, 0),
        FCHDIR => system(SYS_fchdir, fd, 0, 0),
        _ => Err(Errno(EINVAL)),
    }
}

/// Only returns when it has failed.
unsafe fn child(told: &mut c_int, path: *const c_char, all: *const Action, exec: Option<Exec>, args: List, env: List) -> Errno {
    let mut last = all;
    while let Some(a) = last.as_ref().filter(|a| !a.next.is_null()) {
        last = a.next;
    }
    while let Some(a) = last.as_ref() {
        if a.fd == *told {
            // The program may want this number.
            match system(SYS_fcntl, *told as usize, F_DUPFD_CLOEXEC as usize, 0) {
                Ok(new) => *told = new as c_int,
                Err(e) => return e,
            }
        }
        if let Err(e) = act(a) {
            return e;
        }
        last = a.prev;
    }
    match exec {
        Some(f) => {
            f(path, args, env);
            Errno(*__errno_location())
        }
        None => exec::execve(CStr::from_ptr(path), args, env).err().unwrap_or(Errno(EIO)),
    }
}

/// Returns the error, as POSIX wants it.
#[no_mangle]
unsafe extern "C" fn posix_spawn(
    pid: *mut c_int,
    path: *const c_char,
    actions: *const Actions,
    attributes: *const Attributes,
    args: List,
    env: List,
) -> c_int {
    let [hear, mut told] = match sockets::pipe(O_CLOEXEC) {
        Ok(ends) => ends,
        Err(e) => return e.0,
    };
    let forked = program::fork();
    if forked == Ok(0) {
        let e = child(
            &mut told,
            path,
            actions.as_ref().map_or(null(), |a| a.all),
            attributes.as_ref().and_then(|a| a.exec),
            args,
            env,
        );
        let _ = system(SYS_write, told as usize, &raw const e.0 as usize, size_of::<c_int>());
        let _ = system(SYS_exit_group, 127, 0, 0);
    }
    let _ = system(SYS_close, told as usize, 0, 0);
    let mut error: c_int = 0;
    let r = match forked {
        Err(e) => e.0,
        Ok(new) => {
            // It ends without a word when the program has started.
            let n = loop {
                match system(SYS_read, hear as usize, &raw mut error as usize, size_of::<c_int>()) {
                    Err(Errno(EINTR)) => (),
                    r => break r,
                }
            };
            if n == Ok(size_of::<c_int>()) {
                let _ = program::wait(Some(new as u32), 0);
                error
            } else {
                if !pid.is_null() {
                    *pid = new as c_int;
                }
                0
            }
        }
    };
    let _ = system(SYS_close, hear as usize, 0, 0);
    r
}
