//! What is known about files: Plan 9's entries as Linux's, and changes to them.

use crate::p9::{self, *};
use core::ffi::{c_int, CStr};
use crate::linux::*;

/* Where things are in a directory entry: see stat(5). */
const TYPE: usize = 2;
const DEV: usize = 4;
const QID: usize = 13;
const MODE: usize = 21;
const ATIME: usize = 25;
const MTIME: usize = 29;
const LENGTH: usize = 33;
const NAME: usize = 41;

pub const DMDIR: u32 = 0x8000_0000;

fn little(s: &[u8]) -> u64 {
    s.iter().rev().fold(0, |v, &c| v << 8 | c as u64)
}

fn number(d: &[u8], at: usize, n: usize) -> u64 {
    little(&d[at..at + n])
}

/// 0 would say that there is none.
fn inode(d: &[u8]) -> u64 {
    number(d, QID, 8).max(1)
}

pub fn status(file: File) -> Result<stat> {
    let mut d = [0u8; 1024];
    let n = p9::stat(file, &mut d).map_err(or(ENOENT))?;
    if n < NAME {
        return Err(Errno(EIO));
    }
    let mode = number(&d, MODE, 4) as u32;
    let kind = number(&d, TYPE, 2);
    // SAFETY: numbers, for which zeros are fine.
    let mut st: stat = unsafe { core::mem::zeroed() };
    st.st_dev = kind << 32 | number(&d, DEV, 4);
    st.st_ino = inode(&d);
    st.st_nlink = 1;
    st.st_uid = 1000;
    st.st_gid = 1000;
    st.st_size = number(&d, LENGTH, 8) as i64;
    st.st_mode = mode & 0o777
        | match kind as u8 {
            _ if mode & DMDIR != 0 => S_IFDIR,
            b'c' => S_IFCHR,
            b'|' => S_IFIFO,
            _ => S_IFREG,
        };
    st.st_blksize = 8192;
    st.st_blocks = (st.st_size + 511) / 512;
    st.st_atime = number(&d, ATIME, 4) as i64;
    st.st_mtime = number(&d, MTIME, 4) as i64;
    st.st_ctime = st.st_mtime;
    Ok(st)
}

pub fn is_folder(st: &stat) -> bool {
    st.st_mode & S_IFMT == S_IFDIR
}

/// The letter of the device that serves it, if it is open.
pub fn device(fd: c_int) -> Option<u8> {
    let mut d = [0u8; 1024];
    p9::stat(File::Open(fd), &mut d).ok().filter(|&n| n >= NAME).map(|_| number(&d, TYPE, 2) as u8)
}

/// Entries of a folder, as getdents64 has them. Ours are smaller than Plan 9's, so what fits the
/// buffer as theirs fits as ours.
pub fn entries(fd: c_int, out: &mut [u8]) -> Result {
    let mut d = [0u8; 8192];
    let room = out.len().min(d.len());
    let n = p9::pread(fd, &mut d[..room], -1).map_err(or(EIO))?;
    let (mut used, mut at) = (0, 0);
    while at + NAME + 2 <= n {
        let e = &d[at..n];
        let name = &e[NAME + 2..][..number(e, NAME, 2) as usize];
        let len = (19 + name.len() + 1 + 7) & !7;
        let o = &mut out[used..used + len];
        o.fill(0);
        o[..8].copy_from_slice(&inode(e).to_le_bytes());
        o[16..18].copy_from_slice(&(len as u16).to_le_bytes());
        o[18] = if number(e, MODE, 4) as u32 & DMDIR != 0 { DT_DIR } else { DT_REG };
        o[19..19 + name.len()].copy_from_slice(name);
        used += len;
        at += number(e, 0, 2) as usize + 2;
    }
    Ok(used)
}

/// Changes some of what stat(5) has. All ones, and empty names, mean to leave it.
pub struct Change {
    d: [u8; 1024],
    len: usize,
}

impl Change {
    /// Nothing but maybe the name, of which there is no more than 900 bytes.
    pub fn name(name: &[u8]) -> Self {
        let len = NAME + 2 + name.len() + 6;
        let mut d = [0; 1024];
        d[..NAME].fill(0xff);
        d[..2].copy_from_slice(&(len as u16 - 2).to_le_bytes());
        d[NAME..NAME + 2].copy_from_slice(&(name.len() as u16).to_le_bytes());
        d[NAME + 2..][..name.len()].copy_from_slice(name);
        Change { d, len }
    }

    pub fn nothing() -> Self {
        Self::name(b"")
    }

    fn with(mut self, at: usize, v: &[u8]) -> Self {
        self.d[at..at + v.len()].copy_from_slice(v);
        self
    }

    pub fn mode(self, v: u32) -> Self {
        self.with(MODE, &v.to_le_bytes())
    }

    pub fn mtime(self, v: i64) -> Self {
        self.with(MTIME, &(v as u32).to_le_bytes())
    }

    pub fn length(self, v: i64) -> Self {
        self.with(LENGTH, &v.to_le_bytes())
    }

    pub fn apply(&self, file: File) -> Result {
        wstat(file, &self.d[..self.len]).map(|_| 0).map_err(or(EACCES))
    }
}

pub type Path = Text<4096>;

/// The path of something in an open folder.
pub fn inside(fd: c_int, name: &CStr) -> Result<Path> {
    let name = name.to_bytes();
    let mut path = Path::new();
    if fd != AT_FDCWD && name.first() != Some(&b'/') {
        path = fd2path(fd).map_err(|_| Errno(EBADF))?.and(b"/");
    }
    if path.push(name) { Ok(path) } else { Err(Errno(ENAMETOOLONG)) }
}
