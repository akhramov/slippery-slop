//! Programs: what each has open, and how it begins, forks, waits for its children and ends.

use crate::files::NUMBERS;
use crate::numbers::{self, Job, CLOEXEC, KEPT};
use crate::mapped::{self, Mapping};
use crate::objects::*;
use crate::p9::{self, *};
use crate::shared::*;
use crate::signals;
use crate::stat::Path;
use core::cell::{Cell, UnsafeCell};
use core::ffi::{c_int, c_ulong, c_void, CStr};
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, AtomicU8, Ordering::*};
use crate::linux::*;

/// All zeros is a new one.
pub struct Program {
    links: Links<Program>,
    parent: Cell<Link<Program>>,
    pub pid: Cell<u32>,
    /// As wait has it, once it has ended
    result: Cell<c_int>,
    ended: Cell<bool>,
    /// It was sent this.
    signal: Cell<c_int>,
    /// It has asked for signals, and these are those that other programs have sent it.
    pub signals: Cell<bool>,
    pub sent: AtomicU64,
    /// Its parent knows.
    reaped: Cell<bool>,
    /// A helper of the parent's waits for its end.
    nursed: Cell<bool>,
    /// A pipe from it to its parent that breaks when it is gone. The one end is a number of its own, the
    /// other of its parent.
    life: Cell<c_int>,
    watched: Cell<c_int>,
    /// Says when one has ended
    children: Cell<Link<Object>>,
    /// Of the file that it is about to become
    pub path: Cell<Path>,
    pub jobs: List<Job, Program>,
    pub mappings: List<Mapping, Program>,
    pub waiters: List<Waiter, Program>,
    pub mark: [AtomicU8; NUMBERS],
    pub slot: [AtomicPtr<Object>; NUMBERS],
}

pub struct All;

impl In<All> for Program {
    fn links(&self) -> &Links<Self> {
        &self.links
    }
}

const SIZE: usize = size_of::<Program>().next_multiple_of(PAGE);

impl Inside {
    fn new_program(&self) -> Link<Program> {
        // SAFETY: new pages read as zero, and that is what it begins with.
        let p = self.cut(SIZE).and_then(|at| unsafe { Ptr::<Program>::at(at) })?;
        self.programs.append(p);
        Some(p)
    }

    fn delete_program(&self, p: Ptr<Program>) {
        self.programs.remove(p);
        // SAFETY: it has ended, and its parent knows.
        unsafe { self.mend(p.as_ptr() as usize, SIZE, SIZE) };
    }

    /// Nobody of the program waits, or sees any of the shared memory, any more.
    pub fn leave_memory(&self, p: Ptr<Program>) {
        p.waiters.iter().for_each(|w| self.delete_waiter(p, w, true));
        p.mappings.iter().for_each(|x| self.unmap(p, x));
    }

    /// The program has ended, or is about to, so nothing of it is waited for or open any more.
    fn end(&self, p: Ptr<Program>, result: c_int) {
        if p.ended.replace(true) {
            return;
        }
        let signal = p.signal.get();
        p.result.set(if result == SIGKILL && signal != 0 { signal } else { result });
        self.leave_memory(p);
        self.end_jobs(p);
        for fd in 0..NUMBERS as c_int {
            if let Some(o) = p.object(fd) {
                p.set_object(fd, None);
                self.drop_object(o);
            }
        }
        if let Some(o) = p.children.take() {
            self.drop_object(o);
        }
        for c in self.programs.iter().filter(|c| c.parent.get() == Some(p)) {
            c.parent.set(None);
            c.nursed.set(false);
            if c.ended.get() {
                self.delete_program(c);
            }
        }
        if let Some(o) = p.parent.get().and_then(|p| p.children.get()) {
            self.notify(o, IN);
        }
    }
}

/// Finds this program among the others, or puts it there.
pub fn register() -> bool {
    let s = enter();
    let is = |p: &Ptr<Program>| p.pid.get() == pid() && !p.ended.get();
    let Some(p) = s.programs.iter().find(is).or_else(|| s.new_program()) else { return false };
    p.pid.set(pid());
    set_me(p);
    true
}

/* Processes */

extern "C" {
    fn __p9_helper(f: extern "C" fn(*mut c_void), arg: *mut c_void) -> isize;
}

/// Whether there may be another process than the first.
static ALONE: AtomicBool = AtomicBool::new(true);

pub fn not_alone() {
    ALONE.store(false, Relaxed);
}

/// Ends all other processes of the program, so that this can become another.
pub fn me_alone() {
    if ALONE.load(Relaxed) {
        return;
    }
    mine(Mine::Leaving).store(1, Relaxed);
    LEAVING.store(true, SeqCst);
    note(pid(), true);
    // They hear it at once, wherever they are.
    sleep(50);
    LEAVING.store(false, SeqCst);
    mine(Mine::Leaving).store(0, Relaxed);
}

/// Another process with the same memory, which runs this on its own stack.
pub fn helper(f: extern "C" fn(*mut c_void), arg: *mut c_void) -> bool {
    not_alone();
    // SAFETY: the function never returns, and the argument is in memory that both see.
    unsafe { __p9_helper(f, arg) >= 0 }
}

/// Tells a process to die, or all of its group. Whether there is one.
pub fn note(pid: u32, group: bool) -> bool {
    let path = Text::<64>::of(&[b"/proc/"]).number(pid as u64).and(if group { b"/notepg" } else { b"/note" });
    let Ok(fd) = p9::open(path.as_c(), O_WRONLY) else { return false };
    let _ = pwrite(fd, b"kill", -1);
    let _ = p9::close(fd);
    true
}

/* The end */

static LEAVING: AtomicBool = AtomicBool::new(false);

struct Status(UnsafeCell<Text<128>>);

// SAFETY: written by the one process that ends the program, before the others are told to die and
// read it.
unsafe impl Sync for Status {}

static STATUS: Status = Status(UnsafeCell::new(Text::new()));

pub fn is_leaving() -> bool {
    LEAVING.load(SeqCst)
}

fn status_text() -> Option<&'static CStr> {
    // SAFETY: see above.
    Some(unsafe { (*STATUS.0.get()).as_c() }).filter(|t| !t.is_empty())
}

/// Ends this process, and what it was there for. The whole program with it, unless it is a helper or
/// the program is ending anyway.
pub fn finish() -> ! {
    mine(Mine::Killed).store(0, Relaxed);
    match mine(Mine::Helper).swap(1, Relaxed) {
        0 => {
            mine(Mine::Helper).store(0, Relaxed);
            if !is_leaving() {
                end_group(b"killed", SIGKILL);
            }
            // Who has started the program waits for its first process.
            exits(if me().pid.get() == pid() { status_text() } else { None })
        }
        1 => exits(None),
        job => {
            numbers::end_own_job(job);
            exits(None)
        }
    }
}

/// The first process to call this ends the program, by telling the others to die.
pub fn end_group(text: &[u8], result: c_int) -> ! {
    static CLAIMED: AtomicBool = AtomicBool::new(false);
    if CLAIMED.swap(true, SeqCst) && mine(Mine::Leaving).load(Relaxed) == 0 {
        loop {
            sleep(1000);
        }
    }
    if result != SIGKILL {
        crate::net::flush();
    }
    // SAFETY: only one gets here, and the others do not look yet.
    unsafe { *STATUS.0.get() = Text::of(&[text]) };
    mine(Mine::Leaving).store(1, Relaxed);
    LEAVING.store(true, SeqCst);
    note(pid(), true);
    break_lock();
    mapped::write_back_all();
    let s = enter();
    s.end(me(), result);
    if me().parent.get().is_none() {
        s.delete_program(me());
    }
    drop(s);
    exits(status_text())
}

/* Children */

/// Waits in the parent until the child has ended in whatever way.
extern "C" fn nurse(arg: *mut c_void) {
    // SAFETY: the child's record stays for as long as it is nursed.
    let Some(child) = (unsafe { Ptr::<Program>::at(arg as usize) }) else { return };
    let fd = child.watched.get();
    mine(Mine::Helper).store(1, Relaxed);
    while pread(fd, &mut [0], -1).is_ok_and(|n| n > 0) {}
    let s = enter();
    me().set_mark(fd, 0);
    s.end(child, SIGKILL);
    child.nursed.set(false);
    if child.reaped.get() {
        s.delete_program(child);
    }
    drop(s);
    let _ = p9::close(fd);
    child_signal();
    finish();
}

/// What the children's ends will be heard on stays open when this becomes another program.
pub fn keep_watching() {
    let s = enter();
    for c in s.programs.iter().filter(|c| c.parent.get() == Some(me()) && c.nursed.get()) {
        me().set_mark(c.watched.get(), KEPT);
    }
}

/// Those that did so were of the program that this process was before.
pub fn nurse_again() {
    let s = enter();
    for c in s.programs.iter().filter(|c| c.parent.get() == Some(me()) && c.nursed.get()) {
        me().set_mark(c.watched.get(), KEPT | CLOEXEC);
        c.nursed.set(s.outside(|| helper(nurse, c.as_ptr().cast())));
    }
}

const RFFDG: isize = 1 << 2;
const RFNOTEG: isize = 1 << 3;
const RFPROC: isize = 1 << 4;
const RFREND: isize = 1 << 13;

/// The child gets a pipe that nothing else has open, and which so says when it is gone.
pub fn fork() -> Result {
    let numbers = numbers::LOCK.lock();
    let [watched, life] = p9::pipe().map_err(|_| Errno(EAGAIN))?;
    let s = enter();
    let child = s.new_program();
    if let Some(c) = child {
        for fd in 0..NUMBERS as c_int {
            c.set_mark(fd, me().mark(fd));
            if let Some(o) = me().object(fd) {
                o.open.set(o.open.get() + 1);
                c.set_object(fd, Some(o));
            }
        }
        s.copy_mappings(me(), c);
        c.parent.set(Some(me()));
        c.nursed.set(true);
        c.watched.set(watched);
        c.life.set(life);
        if me().life.get() != 0 {
            c.set_mark(me().life.get(), 0);
        }
        c.set_mark(life, KEPT);
        me().set_mark(watched, KEPT | CLOEXEC);
    }
    drop(s);
    let Some(child) = child else {
        let _ = (p9::close(watched), p9::close(life));
        return Err(Errno(ENOMEM));
    };
    let held = (crate::memory::MEMORY.lock(), crate::env::LOCK.lock());
    // SAFETY: the child has copies of all this memory but the shared, and only this process.
    let r = unsafe { call(Call::Rfork, RFPROC | RFFDG | RFREND | RFNOTEG, 0, 0, 0) };
    drop(held);
    if r == 0 {
        let _ = p9::close(watched);
        if me().life.get() != 0 {
            let _ = p9::close(me().life.get());
        }
        set_me(child);
        // What the parent's helpers have open is not ours.
        for fd in (0..NUMBERS as c_int).filter(|&fd| fd != life && me().mark(fd) & KEPT != 0) {
            numbers::close_kept(fd);
        }
        child.pid.set(pid());
        ALONE.store(true, Relaxed);
        signals::forked();
        crate::tty::forked();
        crate::futex::forget_waiters();
        return Ok(0);
    }
    let _ = p9::close(life);
    let nursed = r > 0 && {
        child.pid.set(r as u32);
        helper(nurse, child.as_ptr().cast())
    };
    if !nursed {
        let s = enter();
        child.nursed.set(false);
        me().set_mark(watched, 0);
        if r < 0 {
            child.parent.set(None);
            s.end(child, 0);
            s.delete_program(child);
        }
        drop(s);
        let _ = p9::close(watched);
    }
    drop(numbers);
    if r < 0 { Err(Errno(EAGAIN)) } else { Ok(r as usize) }
}

/// Any child if there is no number. Which one has ended and how, if one has.
pub fn wait(pid: Option<u32>, options: c_int) -> Result<Option<(u32, c_int)>> {
    let s = enter();
    loop {
        let mine = |c: &Ptr<Program>| {
            c.parent.get() == Some(me()) && !c.reaped.get() && pid.is_none_or(|pid| pid == c.pid.get())
        };
        if let Some(c) = s.programs.iter().filter(mine).find(|c| c.ended.get()) {
            let r = (c.pid.get(), c.result.get());
            c.reaped.set(options & WNOWAIT == 0);
            if c.reaped.get() && !c.nursed.get() {
                s.delete_program(c);
            }
            return Ok(Some(r));
        }
        if !s.programs.iter().any(|c| mine(&c)) {
            return Err(Errno(ECHILD));
        }
        if options & WNOHANG != 0 {
            return Ok(None);
        }
        let o = me().children.get().or_else(|| s.object(What::Children, 0)).ok_or(Errno(ENOMEM))?;
        me().children.set(Some(o));
        s.pause(o, IN, None)?;
    }
}

pub fn wait_for(kind: c_int, pid: u32, options: c_int) -> Result<siginfo_t> {
    let pid = match kind {
        P_PID => Some(pid),
        P_ALL => None,
        _ => return Err(Errno(EINVAL)),
    };
    // SAFETY: numbers.
    let mut si: siginfo_t = unsafe { core::mem::zeroed() };
    if let Some((pid, status)) = wait(pid, options)? {
        // What it has said is in the second byte, and what has killed it in the first.
        (si.si_code, si.si_status) =
            if status & 0x7f == 0 { (CLD_EXITED, status >> 8 & 0xff) } else { (CLD_KILLED, status & 0x7f) };
        si.si_signo = SIGCHLD;
        si.si_pid = pid as c_int;
        si.si_uid = 1000;
    }
    Ok(si)
}

impl Program {
    pub fn is_over(&self) -> bool {
        self.ended.get()
    }

    /// Its own end of the pipe that says when it is gone, or 0
    pub fn life(&self) -> c_int {
        self.life.get()
    }
}

pub fn parent() -> u32 {
    let _s = enter();
    me().parent.get().map_or(1, |p| p.pid.get())
}

/* Signals. There are none but SIGCHLD, whose handler the helper calls that notices the end, and what
   kill does, which is to end programs. */

/// As the kernel has it
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct Action {
    pub handler: usize,
    pub flags: c_ulong,
    restorer: usize,
    pub mask: u64,
}

const SIGNALS: usize = 65;
/// 0 is the default.
pub const SIG_IGN: usize = 1;

static ACTIONS: Spin<[Action; SIGNALS]> =
    Spin::new([Action { handler: 0, flags: 0, restorer: 0, mask: 0 }; SIGNALS]);

/// What it was before
pub fn set_action(signal: c_int, to: Option<Action>) -> Result<Action> {
    let mut all = ACTIONS.lock();
    let a = all.get_mut(signal as usize).filter(|_| signal > 0).ok_or(Errno(EINVAL))?;
    let old = *a;
    if let Some(to) = to {
        *a = to;
    }
    Ok(old)
}

fn child_signal() {
    if signals::on() {
        return signals::send(SIGCHLD);
    }
    let handler = ACTIONS.lock()[SIGCHLD as usize].handler;
    if handler <= SIG_IGN {
        return;
    }
    // So that errno is somewhere: a thread begins with its own address.
    let Some(thread) = crate::memory::take(PAGE) else { return };
    // SAFETY: new memory; and the program has given a function that takes the number.
    unsafe {
        (thread as *mut usize).write(thread);
        mine(Mine::Thread).store(thread, Relaxed);
        core::mem::transmute::<usize, extern "C" fn(c_int)>(handler)(SIGCHLD);
        mine(Mine::Thread).store(0, Relaxed);
        let _ = crate::memory::give(thread, PAGE);
    }
}

/// Whether it was there.
pub fn end_other(pid: u32, signal: c_int) -> bool {
    let s = enter();
    if let Some(p) = s.programs.iter().find(|p| p.pid.get() == pid && !p.ended.get()) {
        p.signal.set(signal);
    }
    drop(s);
    note(pid, true)
}

pub fn kill(pid: c_int, signal: c_int) -> Result {
    if !(0..SIGNALS as c_int).contains(&signal) {
        return Err(Errno(EINVAL));
    }
    if let Some(r) = signals::on().then(|| signals::kill(pid, signal)).flatten() {
        return r;
    }
    let pid = u32::try_from(pid).ok().filter(|&p| p > 0).ok_or(Errno(ESRCH))?;
    if pid == me().pid.get() && signal != 0 {
        end_group(b"killed", signal);
    }
    let there = match signal {
        0 => {
            let path = Text::<64>::of(&[b"/proc/"]).number(pid as u64).and(b"/status");
            p9::open(path.as_c(), O_RDONLY).map(p9::close).is_ok()
        }
        _ => end_other(pid, signal),
    };
    if there { Ok(0) } else { Err(Errno(ESRCH)) }
}

/// A thread sends itself one: raise and abort.
pub fn raise(signal: c_int) -> Result {
    match signal {
        0 => Ok(0),
        _ if signals::on() && signal != SIGABRT => {
            signals::send(signal);
            Ok(0)
        }
        SIGABRT => end_group(b"abort", signal),
        _ => end_group(b"killed", signal),
    }
}
