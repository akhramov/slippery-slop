//! Shared memory: what memfd_create and shm_open make, and files that are mapped as shared.
//!
//! It has one address, which is that of all its mappings, in all programs.

use crate::bytes::Cursor;
use crate::memory::pages;
use crate::objects::*;
use crate::p9::{self, *};
use crate::program::Program;
use crate::shared::*;
use crate::stat::status;
use core::cell::Cell;
use core::ffi::{c_int, CStr};
use crate::linux::*;

pub struct Memory {
    links: Links<Memory>,
    /// Objects, mappings, and the name
    holders: Cell<usize>,
    mapped: Cell<usize>,
    at: Cell<usize>,
    pub size: Cell<usize>,
    reserved: Cell<usize>,
    /// So much has been read from the file
    loaded: Cell<usize>,
    of: Of,
}

enum Of {
    Nothing,
    /// What follows /dev/shm/
    Name(Text<256>),
    File { dev: u64, ino: u64, path: Text<256> },
}

pub struct Named;

impl In<Named> for Memory {
    fn links(&self) -> &Links<Self> {
        &self.links
    }
}

/// A place where a program has it
pub struct Mapping {
    links: Links<Mapping>,
    memory: Ptr<Memory>,
    at: Cell<usize>,
    len: Cell<usize>,
    /// To be written back
    dirty: Cell<bool>,
}

impl In<Program> for Mapping {
    fn links(&self) -> &Links<Self> {
        &self.links
    }
}

impl Memory {
    fn is_file(&self) -> bool {
        matches!(self.of, Of::File { .. })
    }

    /// Files that are written to through a mapping get that when it goes, or with msync.
    fn write_back(&self, at: usize, len: usize) -> Result {
        let Of::File { path, .. } = &self.of else { return Ok(0) };
        let fd = p9::open(path.as_c(), O_WRONLY).map_err(or(EIO))?;
        let from = at - self.at.get();
        let size = status(File::Open(fd)).map_or(0, |st| st.st_size as usize);
        let mut done = 0;
        let r = loop {
            let left = len.min(size.saturating_sub(from)) - done;
            if left == 0 {
                break Ok(0);
            }
            // SAFETY: it stays, as the caller holds it.
            match unsafe { pwrite_raw(fd, (at + done) as *const u8, left, (from + done) as i64) } {
                Ok(n) if n > 0 => done += n,
                _ => break Err(Errno(EIO)),
            }
        };
        let _ = p9::close(fd);
        r
    }
}

impl Inside {
    fn new_memory(&self, of: Of) -> Result<Ptr<Memory>> {
        let named = !matches!(of, Of::Nothing);
        let zero = || Cell::new(0);
        let m = self.new(Memory {
            links: Links::new(),
            holders: Cell::new(1),
            mapped: zero(),
            at: zero(),
            size: zero(),
            reserved: zero(),
            loaded: zero(),
            of,
        });
        let m = m.ok_or(Errno(ENOMEM))?;
        if named {
            self.memories.append(m);
        }
        Ok(m)
    }

    fn hold(&self, m: Ptr<Memory>) -> Ptr<Memory> {
        m.holders.set(m.holders.get() + 1);
        m
    }

    pub fn release(&self, m: Ptr<Memory>) {
        m.holders.set(m.holders.get() - 1);
        if m.holders.get() > 0 {
            return;
        }
        // One with a name of its own has lost that before, as the name holds it.
        if m.is_file() {
            self.memories.remove(m);
        }
        if m.reserved.get() > 0 {
            let used = pages(m.size.get().max(m.loaded.get())).unwrap_or(0);
            // SAFETY: nobody has it.
            unsafe { self.mend(m.at.get(), m.reserved.get(), used) };
        }
        self.delete(m);
    }

    /// Sees to it that so much fits at the one address that it has.
    fn reserve(&self, m: Ptr<Memory>, size: usize) -> Result<()> {
        if size <= m.reserved.get() {
            return Ok(());
        }
        if m.mapped.get() > 0 || size > 16 << 30 {
            return Err(Errno(ENOMEM));
        }
        let more = if m.is_file() { (size * 4).max(64 << 20) } else { (size * 2).max(1 << 20) };
        let (len, least) = (pages(more).unwrap_or(more), pages(size).unwrap_or(size));
        let (at, len) = match self.cut(len) {
            Some(at) => (at, len),
            None => (self.cut(least).ok_or(Errno(ENOMEM))?, least),
        };
        if m.reserved.get() > 0 {
            // SAFETY: both are ours, and nobody else knows of the old one.
            unsafe {
                (at as *mut u8).copy_from_nonoverlapping(m.at.get() as *const u8, m.size.get());
                self.mend(m.at.get(), m.reserved.get(), pages(m.size.get()).unwrap_or(0));
            }
        }
        m.at.set(at);
        m.reserved.set(len);
        Ok(())
    }

    fn resize(&self, m: Ptr<Memory>, size: usize) -> Result {
        let old = m.size.get();
        if size > i64::MAX as usize {
            return Err(Errno(EINVAL));
        }
        if size < old {
            let whole = size.next_multiple_of(PAGE);
            // SAFETY: within what is reserved; the program wants it gone.
            unsafe {
                ((m.at.get() + size) as *mut u8).write_bytes(0, whole.min(old) - size);
                if whole < old {
                    crate::memory::empty(m.at.get() + whole, old.next_multiple_of(PAGE) - whole);
                }
            }
        } else {
            self.reserve(m, size)?;
        }
        m.size.set(size);
        Ok(0)
    }

    /// Takes over the caller's hold on the memory.
    fn memory_object(&self, m: Ptr<Memory>, flags: c_int) -> Result<Ptr<Object>> {
        let what = What::Memory { memory: m, at: Cell::new(0), seals: Cell::new(0) };
        self.object(what, flags & (O_ACCMODE | O_NONBLOCK)).ok_or_else(|| {
            self.release(m);
            Errno(ENOMEM)
        })
    }

    fn open_name(&self, name: &[u8], flags: c_int) -> Result<Ptr<Object>> {
        let is = |m: &Ptr<Memory>| matches!(&m.of, Of::Name(n) if n.as_bytes() == name);
        let m = match self.memories.iter().find(is) {
            Some(_) if flags & O_CREAT != 0 && flags & O_EXCL != 0 => return Err(Errno(EEXIST)),
            Some(m) => m,
            None if flags & O_CREAT == 0 => return Err(Errno(ENOENT)),
            None if name.len() > 255 => return Err(Errno(ENAMETOOLONG)),
            None => self.new_memory(Of::Name(Text::of(&[name])))?,
        };
        let o = self.memory_object(self.hold(m), flags)?;
        if flags & O_TRUNC != 0 && flags & O_ACCMODE != O_RDONLY {
            self.resize(m, 0)?;
        }
        Ok(o)
    }
}

pub fn memfd(flags: c_int) -> Result {
    let s = enter();
    let o = s.new_memory(Of::Nothing).and_then(|m| s.memory_object(m, O_RDWR))?;
    drop(s);
    crate::numbers::install(o, flags & MFD_CLOEXEC as c_int != 0)
}

/// /dev/shm/NAME, or /proc/self/fd/NUMBER if that is memory: it is then the same with another mode.
pub fn open(path: &CStr, flags: c_int) -> Option<Result> {
    let path = path.to_bytes();
    let s = enter();
    let o = if let Some(name) = path.strip_prefix(b"/dev/shm/") {
        s.open_name(name, flags)
    } else {
        let old = me().object(decimal(path.strip_prefix(b"/proc/self/fd/")?) as c_int)?;
        let What::Memory { memory, .. } = &old.what else { return None };
        s.memory_object(s.hold(*memory), flags & O_ACCMODE)
    };
    drop(s);
    Some(o.and_then(|o| crate::numbers::install(o, flags & O_CLOEXEC != 0)))
}

pub fn unlink(path: &CStr) -> Option<Result> {
    let name = path.to_bytes().strip_prefix(b"/dev/shm/")?;
    let s = enter();
    let m = s.memories.iter().find(|m| matches!(&m.of, Of::Name(n) if n.as_bytes() == name));
    Some(m.ok_or(Errno(ENOENT)).map(|m| {
        s.memories.remove(m);
        s.release(m);
        0
    }))
}

/// What the calls for files do with an open one. The object's own position moves if `at` is missing.
pub struct OpenMemory<'a> {
    pub s: &'a Inside,
    pub o: Ptr<Object>,
    pub memory: Ptr<Memory>,
    pub at: &'a Cell<u64>,
}

impl OpenMemory<'_> {
    pub fn transfer(&self, write: bool, v: &[iovec], at: Option<u64>) -> Result {
        let mut u = Cursor::new(v);
        let mut len = u.total();
        let from = at.unwrap_or(self.at.get()) as usize;
        if self.o.flags.get() & O_ACCMODE == if write { O_RDONLY } else { O_WRONLY } {
            return Err(Errno(EBADF));
        }
        let end = from.checked_add(len).ok_or(Errno(EFBIG))?;
        if !write {
            len = len.min(self.memory.size.get().saturating_sub(from));
        } else if end > self.memory.size.get() {
            self.s.resize(self.memory, end)?;
        }
        // SAFETY: within its size.
        unsafe { u.copy((self.memory.at.get() + from) as *mut u8, len, !write) };
        if at.is_none() {
            self.at.set((from + len) as u64);
        }
        Ok(len)
    }

    pub fn seek(&self, to: i64, whence: c_int) -> Result {
        let from = match whence {
            SEEK_SET => 0,
            SEEK_CUR => self.at.get() as i64,
            SEEK_END => self.memory.size.get() as i64,
            _ => return Err(Errno(EINVAL)),
        };
        let to = from.checked_add(to).filter(|&to| to >= 0).ok_or(Errno(EINVAL))?;
        self.at.set(to as u64);
        Ok(to as usize)
    }

    pub fn truncate(&self, size: usize) -> Result {
        if self.o.flags.get() & O_ACCMODE == O_RDONLY {
            return Err(Errno(EINVAL));
        }
        self.s.resize(self.memory, size)
    }

    pub fn allocate(&self, mode: usize, end: usize) -> Result {
        match mode {
            0 if end > self.memory.size.get() => self.s.resize(self.memory, end),
            0 => Ok(0),
            _ => Err(Errno(EOPNOTSUPP)),
        }
    }
}

/* Mappings */

/// The memory for a file, up to so far.
fn file_memory(fd: c_int, end: usize) -> Result<Ptr<Memory>> {
    let st = status(File::Open(fd))?;
    let path = fd2path::<256>(fd).map_err(|_| Errno(ENODEV))?;
    if st.st_mode & S_IFMT != S_IFREG {
        return Err(Errno(ENODEV));
    }
    let s = enter();
    let is = |m: &Ptr<Memory>| matches!(m.of, Of::File { dev, ino, .. } if (dev, ino) == (st.st_dev, st.st_ino));
    let m = match s.memories.iter().find(is) {
        Some(m) => s.hold(m),
        None => s.new_memory(Of::File { dev: st.st_dev, ino: st.st_ino, path })?,
    };
    if let Err(e) = s.reserve(m, end) {
        s.release(m);
        return Err(e);
    }
    // With the lock, as others must not see it half read.
    while m.loaded.get() < end {
        let at = m.loaded.get();
        // SAFETY: reserved.
        match unsafe { pread_raw(fd, (m.at.get() + at) as *mut u8, end - at, at as i64) } {
            Ok(n) if n > 0 => m.loaded.set(at + n),
            _ => m.loaded.set(end),
        }
    }
    Ok(m)
}

pub fn map(len: usize, prot: c_int, flags: c_int, fd: c_int, off: usize) -> Result {
    let len = pages(len).filter(|&n| n > 0).ok_or(Errno(EINVAL))?;
    let end = off.checked_add(len).ok_or(Errno(EINVAL))?;
    if off % PAGE != 0 || flags & MAP_FIXED != 0 {
        return Err(Errno(EINVAL));
    }
    let write = prot & PROT_WRITE != 0;
    let m = if flags & MAP_ANON != 0 {
        let s = enter();
        let m = s.new_memory(Of::Nothing)?;
        if let Err(e) = s.resize(m, len) {
            s.release(m);
            return Err(e);
        }
        m
    } else {
        let s = enter();
        match me().object(fd) {
            Some(o) => {
                let What::Memory { memory, .. } = &o.what else { return Err(Errno(ENODEV)) };
                let mode = o.flags.get() & O_ACCMODE;
                if mode == O_WRONLY || (write && mode != O_RDWR) {
                    return Err(Errno(EACCES));
                }
                s.reserve(*memory, end)?;
                s.hold(*memory)
            }
            None => {
                drop(s);
                file_memory(fd, end)?
            }
        }
    };
    let s = enter();
    let at = m.at.get() + off;
    let Some(x) = s.mapping(m, at, len, write) else {
        s.release(m);
        return Err(Errno(ENOMEM));
    };
    me().mappings.append(x);
    Ok(at)
}

/// A private mapping of such memory is a copy.
pub fn map_copy(len: usize, fd: c_int, off: usize) -> Result {
    let len = pages(len).filter(|&n| n > 0).ok_or(Errno(EINVAL))?;
    let at = crate::memory::take(len).ok_or(Errno(ENOMEM))?;
    let s = enter();
    if let Some(What::Memory { memory: m, .. }) = me().object(fd).as_deref().map(|o| &o.what) {
        let n = len.min(m.size.get().saturating_sub(off));
        // SAFETY: new memory, and within the size of the other.
        unsafe { (at as *mut u8).copy_from_nonoverlapping((m.at.get() + off) as *const u8, n) };
    }
    drop(s);
    Ok(at)
}

impl Inside {
    /// Takes over the hold on the memory.
    fn mapping(&self, m: Ptr<Memory>, at: usize, len: usize, dirty: bool) -> Link<Mapping> {
        let (at, len, dirty) = (Cell::new(at), Cell::new(len), Cell::new(dirty));
        let x = self.new(Mapping { links: Links::new(), memory: m, at, len, dirty })?;
        m.mapped.set(m.mapped.get() + 1);
        Some(x)
    }

    pub fn unmap(&self, p: Ptr<Program>, x: Ptr<Mapping>) {
        p.mappings.remove(x);
        x.memory.mapped.set(x.memory.mapped.get() - 1);
        self.release(x.memory);
        self.delete(x);
    }

    /// The child of a fork has the same.
    pub fn copy_mappings(&self, from: Ptr<Program>, to: Ptr<Program>) {
        for x in from.mappings.iter() {
            if let Some(y) = self.mapping(self.hold(x.memory), x.at.get(), x.len.get(), x.dirty.get()) {
                to.mappings.append(y);
            }
        }
    }

    /// Takes one part of a mapping away.
    fn cut_mapping(&self, x: Ptr<Mapping>, from: usize, to: usize) -> Result<()> {
        let (at, end) = (x.at.get(), x.at.get() + x.len.get());
        match (at < from, to < end) {
            (true, more) => {
                if more {
                    let rest = self.mapping(self.hold(x.memory), to, end - to, x.dirty.get()).ok_or(Errno(ENOMEM))?;
                    me().mappings.append(rest);
                }
                x.len.set(from - at);
            }
            (false, true) => {
                x.at.set(to);
                x.len.set(end - to);
            }
            (false, false) => self.unmap(me(), x),
        }
        Ok(())
    }
}

/// Writes back each part of a mapping that is within the range, and if told to, takes it away.
pub fn unmap(at: usize, len: usize, away: bool) -> Result {
    let len = pages(len).filter(|&n| n > 0 && at % PAGE == 0).ok_or(Errno(EINVAL))?;
    let end = at + len;
    let mut from = at;
    let mut result = Ok(0);
    let s = enter();
    while from < end {
        let here = |x: &Ptr<Mapping>| x.at.get() < end && x.at.get() + x.len.get() > from;
        let Some(x) = me().mappings.iter().filter(here).min_by_key(|x| x.at.get()) else { break };
        let m = s.hold(x.memory);
        from = from.max(x.at.get());
        let to = end.min(x.at.get() + x.len.get());
        if m.is_file() && x.dirty.get() {
            result = s.outside(|| m.write_back(from, to - from)).and(result);
        }
        // Another thread may have been faster.
        if away && me().mappings.iter().any(|y| y == x) {
            if let Err(e) = s.cut_mapping(x, from, to) {
                result = Err(e);
            }
        }
        s.release(m);
        from = to;
    }
    result
}

/// Before the program ends.
pub fn write_back_all() {
    loop {
        let s = enter();
        let Some(x) = me().mappings.iter().find(|x| x.dirty.get() && x.memory.is_file()) else { return };
        x.dirty.set(false);
        let (m, at, len) = (s.hold(x.memory), x.at.get(), x.len.get());
        drop(s);
        let _ = m.write_back(at, len);
        enter().release(m);
    }
}
