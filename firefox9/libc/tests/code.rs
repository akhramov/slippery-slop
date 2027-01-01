//! What a JIT needs: running code that was just made, also by threads from before, and signals from
//! the processor that a handler can go on after.
#![feature(rustc_private)]
extern crate libc;

mod check;

use check::*;
use libc::*;
use std::hint::black_box;
use std::mem::{transmute, zeroed};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::channel;
use std::thread;

static SIGNALS: AtomicU64 = AtomicU64::new(0);
static ADDRESS: AtomicUsize = AtomicUsize::new(0);

/// Goes on at the address in rdi, with 7 in rax.
extern "C" fn trapped(signal: c_int, info: *mut siginfo_t, context: *mut c_void) {
    SIGNALS.fetch_or(1 << signal, SeqCst);
    unsafe {
        ADDRESS.store((*info).si_addr() as usize, SeqCst);
        let registers = &mut (*context.cast::<ucontext_t>()).uc_mcontext.gregs;
        registers[REG_RAX as usize] = 7;
        registers[REG_RIP as usize] = registers[REG_RDI as usize];
    }
}

type Code = extern "C" fn() -> u64;

/// Puts code into memory that can run.
unsafe fn code(at: *mut u8, bytes: &[u8]) -> Code {
    at.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
    transmute(at)
}

fn returning(n: u32) -> Vec<u8> {
    [&[0xb8][..], &n.to_le_bytes(), &[0xc3]].concat()
}

#[no_mangle]
unsafe extern "C" fn main(_: c_int, _: *const *const c_char) -> c_int {
    let (give, take) = channel::<Code>();
    let earlier = thread::spawn(move || take.recv().unwrap()());

    // It has been read and written before anybody asks to run it.
    let all = PROT_READ | PROT_WRITE | PROT_EXEC;
    let plain = mmap(null_mut(), 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0).cast::<u8>();
    plain.write(black_box(1));
    let at = mmap(null_mut(), 1 << 20, all, MAP_PRIVATE | MAP_ANON, -1, 0).cast::<u8>();
    check("mmap of memory to run", at.cast() != MAP_FAILED);
    check("new code runs", code(at, &returning(42))() == 42);
    check("code in place of other code", (0..1000).all(|n| code(at, &returning(n))() == n as u64));
    give.send(code(at.add(1 << 19), &returning(43))).unwrap();
    check("in a thread from before", earlier.join().unwrap() == 43);
    check("mprotect of memory used before", mprotect(plain.cast(), 4096, all) == 0 && code(plain, &returning(44))() == 44);

    let mut action: sigaction = zeroed();
    action.sa_sigaction = trapped as *const () as usize;
    action.sa_flags = SA_SIGINFO;
    for signal in [SIGILL, SIGSEGV, SIGFPE] {
        sigaction(signal, &action, null_mut());
    }
    // lea 1f(%rip), %rdi; then what traps, padded to 8 bytes; 1: ret
    let trap = |bytes: &[u8]| {
        let mut all = vec![0x48, 0x8d, 0x3d, 8, 0, 0, 0];
        all.extend(bytes);
        all.resize(15, 0x90);
        all.push(0xc3);
        code(at, &all)() == 7
    };
    let got = |signal: c_int| SIGNALS.swap(0, SeqCst) == 1 << signal;
    check("ud2 is SIGILL", trap(&[0x0f, 0x0b]) && got(SIGILL));
    // mov 0x123, %eax
    check("a bad address is SIGSEGV", trap(&[0x8b, 0x04, 0x25, 0x23, 0x01, 0, 0]) && got(SIGSEGV));
    check("and the handler gets it", ADDRESS.load(SeqCst) == 0x123);
    // xor %ecx, %ecx; div %ecx
    check("dividing by zero is SIGFPE", trap(&[0x31, 0xc9, 0xf7, 0xf1]) && got(SIGFPE));
    let half = black_box(0.5);
    check("floating point goes on over it", trap(&[0x0f, 0x0b]) && half + black_box(0.25) == 0.75);
    check("many times", (0..10000).all(|_| trap(&[0x0f, 0x0b])));
    result()
}
