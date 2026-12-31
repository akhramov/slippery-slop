//! The beginning of a program: its arguments and environment, as Linux would have put them on the
//! stack.

use crate::files::folder;
use crate::linux::*;
use crate::memory::take;
use crate::p9::{self, *};
use crate::process::{quiet_float, take_notes};
use crate::shared;
use crate::stat::{entries, status, Path};
use core::ffi::{c_char, CStr};
use core::sync::atomic::{AtomicUsize, Ordering::*};

const STACK: usize = 8 << 20;
pub const ENVIRONMENT: usize = 1 << 20;
const RFNOTEG: isize = 1 << 3;
/// Where programs begin: see plan9.ld.
pub const TEXT: usize = 0x200000;

static STACK_AT: AtomicUsize = AtomicUsize::new(0);

/// The program's own path. The kernel does not tell, so it is found as rc would have.
static PROGRAM: Spin<Path> = Spin::new(Path::new());

pub fn program() -> Path {
    *PROGRAM.lock()
}

pub fn is_on_stack(at: usize) -> bool {
    at.wrapping_sub(STACK_AT.load(Relaxed)) < STACK
}

fn find_program(name: &[u8]) -> Path {
    if name.starts_with(b"/") {
        return Path::of(&[name]);
    }
    let bin = Path::of(&[b"/bin/", name]);
    if !name.contains(&b'/') && status(File::Path(bin.as_c())).is_ok() {
        return bin;
    }
    folder().unwrap_or(Path::new()).and(b"/").and(name.strip_prefix(b"./").unwrap_or(name))
}

/// Some strings, each with its zero
pub struct Strings<'a> {
    all: [&'a [u8]; 512],
    n: usize,
    room: &'a mut [u8],
}

impl<'a> Strings<'a> {
    pub fn new(room: &'a mut [u8]) -> Self {
        Strings { all: [b""; 512], n: 0, room }
    }

    pub fn iter(&self) -> impl Iterator<Item = &'a [u8]> + use<'_, 'a> {
        self.all[..self.n].iter().copied()
    }

    /// The first bytes of the room, up to which it has been written.
    fn add(&mut self, len: usize) {
        let (this, rest) = core::mem::take(&mut self.room).split_at_mut(len);
        self.room = rest;
        self.all[self.n] = this;
        self.n += 1;
    }

    fn get(&self, name: &[u8]) -> Option<&'a [u8]> {
        self.all[..self.n].iter().find_map(|s| s.strip_prefix(name)?.strip_suffix(b"\0"))
    }

    /// The environment is a folder of files. In lists the elements end with 0, which becomes a space.
    pub fn read(&mut self) {
        let Ok(fd) = p9::open(c"/env", O_RDONLY) else { return };
        let mut names = [0; 8192];
        while let Ok(n @ 1..) = entries(fd, &mut names) {
            let mut at = 0;
            while at < n && self.n < self.all.len() - NAMES.len() {
                let len = u16::from_le_bytes([names[at + 16], names[at + 17]]) as usize;
                self.read_one(until_nul(&names[at + 19..at + len]));
                at += len;
            }
        }
        let _ = p9::close(fd);
    }

    fn read_one(&mut self, name: &[u8]) {
        let from = name.len() + 1;
        // rc has its functions there too.
        if name.len() > 255 || name.contains(&b'#') || self.room.len() < from + 1 + PAGE {
            return;
        }
        let Ok(fd) = p9::open(Text::<300>::of(&[b"/env/", name]).as_c(), O_RDONLY) else { return };
        let end = self.room.len() - PAGE;
        let n = pread(fd, &mut self.room[from..end], 0);
        let _ = p9::close(fd);
        let Ok(n) = n else { return };
        self.room[..name.len()].copy_from_slice(name);
        self.room[name.len()] = b'=';
        let value = &mut self.room[from..from + n + 1];
        let used = value[..n].iter().rposition(|&c| c != 0).map_or(0, |i| i + 1);
        value[..used].iter_mut().filter(|c| **c == 0).for_each(|c| *c = b' ');
        value[used] = 0;
        self.add(from + used + 1);
    }

    /// What other systems call things.
    fn add_names(&mut self) {
        for (name, from) in NAMES {
            let value = if from.is_empty() { Some(&b"/tmp"[..]) } else { self.get(from) };
            let (None, Some(value)) = (self.get(name), value) else { continue };
            let text = Text::<256>::of(&[name, value]);
            let len = text.as_bytes().len();
            if len < self.room.len() {
                self.room[..len].copy_from_slice(text.as_bytes());
                self.room[len] = 0;
                self.add(len + 1);
            }
        }
    }
}

const NAMES: [(&[u8], &[u8]); 4] =
    [(b"HOME=", b"home="), (b"USER=", b"user="), (b"LOGNAME=", b"user="), (b"TMPDIR=", b"")];

#[repr(C)]
struct Segment {
    kind: u32,
    flags: u32,
    offset: usize,
    address: usize,
    physical: usize,
    size_in_file: usize,
    size: usize,
    align: usize,
}

extern "C" {
    static __eh_frame_hdr_start: [u8; 0];
    static __eh_frame_hdr_end: [u8; 0];
}

/// What Linux would have said about the program, which is how the unwinder finds its tables.
fn segments() -> [Segment; 2] {
    let (at, end) = (&raw const __eh_frame_hdr_start as usize, &raw const __eh_frame_hdr_end as usize);
    let segment = |kind, address, size| Segment {
        kind,
        flags: PF_R | PF_X,
        offset: 0,
        address,
        physical: 0,
        size_in_file: 0,
        size,
        align: 0,
    };
    [segment(PT_LOAD, TEXT, at - TEXT), segment(PT_GNU_EH_FRAME, at, end - at)]
}

fn no_memory() -> ! {
    say(b"no memory\n");
    exits(Some(c"no memory"))
}

/// On the stack the kernel made, where the number of arguments and those are. Returns another.
pub unsafe extern "C" fn start(from: *const usize) -> *const usize {
    quiet_float();
    // The kernel leaves things from exec on the stack.
    (0..PRIVATE).for_each(|i| mine_at(i).store(0, Relaxed));
    call(Call::Rfork, RFNOTEG, 0, 0, 0);
    take_notes();
    if !crate::memory::start() || !shared::start() {
        no_memory();
    }
    let args = core::slice::from_raw_parts(from.add(1).cast::<*const c_char>(), *from);
    // Who has started it knows better, if that was one of ours.
    let known = shared::me().path.replace(Path::new());
    if !known.as_bytes().is_empty() {
        *PROGRAM.lock() = known;
    } else if let Some(&name) = args.first() {
        *PROGRAM.lock() = find_program(CStr::from_ptr(name).to_bytes());
    }

    crate::program::nurse_again();

    let mut env = Strings::new(&mut []);
    if let Some(at) = take(ENVIRONMENT) {
        env.room = core::slice::from_raw_parts_mut(at as *mut u8, ENVIRONMENT);
        env.read();
        env.add_names();
    }

    // From the end: the segments, the texts of the arguments, and then the list of all.
    let Some(stack) = take(STACK) else { no_memory() };
    STACK_AT.store(stack, Relaxed);
    let segments_at = stack + STACK - size_of::<[Segment; 2]>();
    (segments_at as *mut [Segment; 2]).write(segments());
    let sizes = args.iter().map(|&a| CStr::from_ptr(a).count_bytes() + 1);
    let mut text = segments_at - sizes.sum::<usize>();
    let words = 1 + args.len() + 1 + env.n + 1 + 10;
    let first = ((text - words * size_of::<usize>()) & !15) as *mut usize;
    let mut at = first;
    let mut push = |v: usize| {
        at.write(v);
        at = at.add(1);
    };
    push(args.len());
    for &a in args {
        let a = CStr::from_ptr(a).to_bytes_with_nul();
        (text as *mut u8).copy_from_nonoverlapping(a.as_ptr(), a.len());
        push(text);
        text += a.len();
    }
    push(0);
    env.all[..env.n].iter().for_each(|s| push(s.as_ptr() as usize));
    push(0);
    let about = [(AT_PAGESZ, PAGE), (AT_PHDR, segments_at), (AT_PHENT, size_of::<Segment>()), (AT_PHNUM, 2), (0, 0)];
    about.iter().for_each(|&(k, v)| {
        push(k);
        push(v);
    });
    first
}
