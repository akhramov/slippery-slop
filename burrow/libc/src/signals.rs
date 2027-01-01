//! Signals, for programs that ask for them with `__p9_signals`. The others only have what `program` does:
//! their children's ends are told by a helper, and what is sent to them ends them.
//!
//! Handlers run on the first process, as all signals here are for the whole program. Whoever sends one
//! marks it, and a note makes that process look. It does so later if it is inside the memory that
//! programs share, or if the signal is blocked.

use crate::clock::{monotonic, SECOND};
use crate::linux::*;
use crate::p9::{self, *};
use crate::program::{self, Action, SIG_IGN};
use crate::shared::{enter, me};
use crate::tty;
use core::ffi::{c_int, c_void};
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicU64, AtomicUsize, Ordering::*};

/// What the note says that makes the first process look.
const LOOK: &[u8] = b"signal";

static ON: AtomicBool = AtomicBool::new(false);
static PENDING: AtomicU64 = AtomicU64::new(0);
static BLOCKED: AtomicU64 = AtomicU64::new(0);
/// How many handlers have run, for calls that end when one has.
static COUNT: AtomicUsize = AtomicUsize::new(0);

fn bit(signal: c_int) -> u64 {
    1 << (signal - 1)
}

/// SIGKILL and SIGSTOP cannot be blocked.
fn blockable(set: u64) -> u64 {
    set & !(bit(SIGKILL) | bit(SIGSTOP))
}

/// Whether the program has asked for them.
pub fn on() -> bool {
    ON.load(Relaxed)
}

pub fn count() -> usize {
    COUNT.load(SeqCst)
}

#[no_mangle]
extern "C" fn __p9_signals() {
    me().signals.set(true);
    ON.store(true, SeqCst);
}

fn is_first() -> bool {
    me().pid.get() == pid()
}

/// To this program.
pub fn send(signal: c_int) {
    let handler = program::set_action(signal, None).map_or(0, |a| a.handler);
    match (handler, signal) {
        (SIG_IGN, _) | (0, SIGCHLD | SIGCONT | SIGURG | SIGWINCH | SIGTSTP | SIGTTIN | SIGTTOU | SIGSTOP) => return,
        (0, _) | (_, SIGKILL) => program::end_group(b"killed", signal),
        _ => PENDING.fetch_or(bit(signal), SeqCst),
    };
    if is_first() {
        deliver();
    } else {
        look(me().pid.get());
    }
}

fn look(pid: u32) -> bool {
    write_to(pid, b"/note", LOOK)
}

fn write_to(pid: u32, file: &[u8], what: &[u8]) -> bool {
    let path = Text::<64>::of(&[b"/proc/"]).number(pid as u64).and(file);
    let Ok(fd) = p9::open(path.as_c(), O_WRONLY) else { return false };
    let done = pwrite(fd, what, -1).is_ok();
    let _ = p9::close(fd);
    done
}

/// Runs the handlers of what is pending, on the first process.
pub fn deliver() {
    if !on() || !is_first() {
        return;
    }
    while mine(Mine::Inside).load(Relaxed) == 0 {
        let ready = PENDING.load(SeqCst) & !BLOCKED.load(SeqCst);
        if ready == 0 {
            return;
        }
        let signal = ready.trailing_zeros() as c_int + 1;
        if PENDING.fetch_and(!bit(signal), SeqCst) & bit(signal) != 0 {
            run(signal);
        }
    }
}

fn run(signal: c_int) {
    const SA_NODEFER: u64 = 0x4000_0000;
    let Ok(Action { handler, flags, mask, .. }) = program::set_action(signal, None) else { return };
    if handler <= SIG_IGN {
        return;
    }
    let own = if flags & SA_NODEFER != 0 { 0 } else { bit(signal) };
    let before = BLOCKED.fetch_or(blockable(mask | own), SeqCst);
    COUNT.fetch_add(1, SeqCst);
    // SAFETY: the program has given it for this. Those that want to know more get nothing to read but
    // the number, which is first in siginfo_t too.
    unsafe {
        let errno = *__errno_location();
        let info = [signal, 0, 0, 0].into_iter().chain([0; 28]);
        let mut what = [0; 32];
        what.iter_mut().zip(info).for_each(|(a, b)| *a = b);
        type Handler = extern "C" fn(c_int, *const c_int, *const c_void);
        let mut context = [0u64; 128];
        core::mem::transmute::<usize, Handler>(handler)(signal, what.as_ptr(), context.as_mut_ptr().cast());
        *__errno_location() = errno;
    }
    BLOCKED.store(before, SeqCst);
}

/// A note that is about one, on any process of the program. Whether it was, so that it goes on.
pub fn noted(message: &[u8]) -> bool {
    if !on() {
        return false;
    }
    let signal = match message {
        LOOK => 0,
        b"interrupt" if is_first() && tty::has_changed_size() => SIGWINCH,
        b"interrupt" => SIGINT,
        b"hangup" => SIGHUP,
        b"alarm" => SIGALRM,
        _ if message.starts_with(b"sys: write on closed pipe") => SIGPIPE,
        _ => return false,
    };
    // Those for a group come to all processes of the program.
    if is_first() {
        crate::process::quiet_float();
        PENDING.fetch_or(me().sent.swap(0, SeqCst), SeqCst);
        if signal != 0 {
            send(signal);
        }
        deliver();
    }
    true
}

/// As rt_sigprocmask has it. Other threads' are not kept, as no signals come to them.
///
/// # Safety
/// The sets are there, or null.
pub unsafe fn mask(how: c_int, set: *const u64, old: *mut u64) -> Result {
    let now = BLOCKED.load(SeqCst);
    if !old.is_null() {
        old.write_unaligned(now);
    }
    if on() && is_first() && !set.is_null() {
        let set = blockable(set.read_unaligned());
        let to = match how {
            SIG_BLOCK => now | set,
            SIG_UNBLOCK => now & !set,
            SIG_SETMASK => set,
            _ => return Err(Errno(EINVAL)),
        };
        BLOCKED.store(to, SeqCst);
        deliver();
    }
    Ok(0)
}

/// What kill does for a program that has signals: the number may also be that of a group, of which each
/// child has its own. Nothing if the other is a program that only knows how to die.
pub fn kill(to: c_int, signal: c_int) -> Option<Result> {
    let own = me().pid.get();
    let pid = to.unsigned_abs();
    if signal == 0 {
        return None;
    }
    if to == 0 || to == -1 || pid == own {
        send(signal);
        return Some(Ok(0));
    }
    let s = enter();
    let p = s.programs.iter().find(|p| p.pid.get() == pid && !p.is_over());
    if p.is_some_and(|p| p.signals.get()) && signal != SIGKILL {
        // It is there.
        p?.sent.fetch_or(bit(signal), SeqCst);
        drop(s);
        return Some(if look(pid) { Ok(0) } else { Err(Errno(ESRCH)) });
    }
    drop(s);
    let done = match signal {
        SIGINT => write_to(pid, b"/notepg", b"interrupt"),
        SIGSTOP | SIGTSTP => write_to(pid, b"/ctl", b"stop"),
        SIGCONT => {
            // Fails if it was not stopped.
            write_to(pid, b"/ctl", b"start");
            true
        }
        SIGWINCH | SIGURG | SIGCHLD => true,
        _ => program::end_other(pid, signal),
    };
    Some(if done { Ok(0) } else { Err(Errno(ESRCH)) })
}

/* The timer, which is a helper that sleeps. */

/// When, as monotonic() has it, or 0
static NEXT: AtomicI64 = AtomicI64::new(0);
static EVERY: AtomicI64 = AtomicI64::new(0);
static CHANGED: AtomicI32 = AtomicI32::new(0);
static STARTED: AtomicBool = AtomicBool::new(false);

extern "C" fn tick(_: *mut c_void) {
    loop {
        let next = NEXT.load(SeqCst);
        let left = next - monotonic();
        if next == 0 || left > 0 {
            let ms = (left.max(0) as usize).div_ceil(1_000_000).min(1 << 30);
            semacquire(&CHANGED, (next != 0).then_some(ms));
            continue;
        }
        let every = EVERY.load(SeqCst);
        let then = if every > 0 { monotonic() + every } else { 0 };
        if NEXT.compare_exchange(next, then, SeqCst, SeqCst).is_ok() {
            send(SIGALRM);
        }
    }
}

fn timer() -> [i64; 2] {
    let next = NEXT.load(SeqCst);
    [EVERY.load(SeqCst), if next == 0 { 0 } else { (next - monotonic()).max(1000) }]
}

/// As setitimer and getitimer have them: how often and when, in seconds and microseconds
///
/// # Safety
/// They are there, or null.
pub unsafe fn set_timer(which: c_int, to: *const [i64; 4], old: *mut [i64; 4]) -> Result {
    const ITIMER_REAL: c_int = 0;
    if which != ITIMER_REAL || !on() {
        return Err(Errno(EINVAL));
    }
    let was = timer();
    if let Some([s, us, s2, us2]) = to.as_ref() {
        let [every, left] = [s * SECOND + us * 1000, s2 * SECOND + us2 * 1000];
        EVERY.store(every, SeqCst);
        NEXT.store(if left == 0 { 0 } else { monotonic() + left }, SeqCst);
        if STARTED.load(SeqCst) {
            semrelease(&CHANGED);
        } else if left != 0 {
            STARTED.store(program::helper(tick, core::ptr::null_mut()), SeqCst);
        }
    }
    if let Some(old) = old.as_mut() {
        *old = [was[0] / SECOND, was[0] % SECOND / 1000, was[1] / SECOND, was[1] % SECOND / 1000];
    }
    Ok(0)
}

/// In a child that has just been forked: what was for the parent is not for it.
pub fn forked() {
    PENDING.store(0, SeqCst);
    NEXT.store(0, SeqCst);
    STARTED.store(false, SeqCst);
    me().signals.set(on());
}
