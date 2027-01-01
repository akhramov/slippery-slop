//! Where the kernel and musl enter: the beginning, notes and threads. The assembly is what has no
//! stack yet, or has two.

use crate::linux::*;
use crate::p9::*;
use crate::{futex, locals, memory, program, signals, start, traps};
use core::arch::{asm, global_asm};
use core::ffi::{c_int, c_void, CStr};
use core::sync::atomic::{AtomicI32, Ordering::*};

// System calls take the number in RBP and the arguments on the stack above a return address. Of the
// registers the kernel keeps only SP, R14 and R15, in the child of rfork too.
global_asm!(
    ".macro SAVE
        push %rbp; push %rbx; push %r12; push %r13; push %r14; push %r15; sub $56, %rsp
    .endm
    .macro RESTORE
        add $56, %rsp; pop %r15; pop %r14; pop %r13; pop %r12; pop %rbx; pop %rbp
    .endm
    .macro FUNCTION name
        .globl \\name
        .hidden \\name
        .type \\name, @function
    \\name:
    .endm

    .pushsection .text.start, \"ax\", @progbits
    .globl _start
_start:
    jmp 1f
    .ascii \"libc for 9front\" /* exec.rs looks for this */
1:  mov %rsp, %rdi
    sub $256, %rsp
    and $-64, %rsp
    mov %rsp, __p9_private(%rip)
    xor %ebp, %ebp
    call {start}
    /* From here on in memory that all threads see. */
    mov %rax, %rsp
    mov $main, %edi
    mov (%rsp), %esi
    lea 8(%rsp), %rdx
    xor %ecx, %ecx
    xor %r8d, %r8d
    xor %r9d, %r9d
    call __libc_start_main
    ud2
    .popsection

    .pushsection .text, \"ax\", @progbits
FUNCTION __p9_call /* number, a, b, c, d, e */
    SAVE
    mov %rsi, 8(%rsp)
    mov %rdx, 16(%rsp)
    mov %rcx, 24(%rsp)
    mov %r8, 32(%rsp)
    mov %r9, 40(%rsp)
    mov %rdi, %rbp
    syscall
    RESTORE
    ret

FUNCTION __p9_note /* the kernel enters here with 0, the registers and the message on the stack */
    mov 8(%rsp), %rdi
    mov 16(%rsp), %rsi
    and $-16, %rsp
    call {noted}
    /* It has put something off: go on where we were. */
    mov $29, %edi
    xor %esi, %esi
    call __p9_call
    ud2

FUNCTION __p9_helper /* f, arg: a process that runs f on its private stack */
    SAVE
    mov %rdi, %r14
    mov %rsi, %r15
    movq $0x70, 8(%rsp) /* RFPROC|RFMEM|RFNOWAIT */
    mov $19, %ebp
    syscall
    test %rax, %rax
    jz 1f
    RESTORE
    ret
1:  mov __p9_private(%rip), %rsp
    xor %ebp, %ebp
    call {helper}
    mov %r15, %rdi
    call *%r14
    ud2

FUNCTION __clone /* f, stack, flags, arg, ptid, tls, ctid */
    mov 8(%rsp), %rax
    and $-16, %rsi
    sub $48, %rsi
    mov %rdi, 0(%rsi)
    mov %rcx, 8(%rsi)
    mov %r8, 16(%rsi)
    mov %r9, 24(%rsi)
    mov %rax, 32(%rsi)
    SAVE
    mov %rsi, %r15
    movq $0x70, 8(%rsp) /* RFPROC|RFMEM|RFNOWAIT */
    mov $19, %ebp
    syscall
    test %rax, %rax
    jz 1f
    js 2f
    mov 16(%r15), %rcx
    mov %eax, (%rcx)
    RESTORE
    ret
2:  mov $-11, %eax
    RESTORE
    ret
1:  mov %r15, %rsp
    xor %ebp, %ebp
    mov %rsp, %rdi
    call {thread}
    mov 0(%rsp), %rax
    mov 8(%rsp), %rdi
    call *%rax
    xor %edi, %edi
    xor %esi, %esi
    /* fall through */

FUNCTION __unmapself /* frees the stack and exits, so it has to stand elsewhere */
    mov __p9_private(%rip), %rsp
    xor %ebp, %ebp
    call {thread_end}
    ud2

FUNCTION __set_thread_area
    mov __p9_private(%rip), %rax
    mov %rdi, (%rax)
    xor %eax, %eax
    ret

/* A call that a thread can be cancelled in: cancel, number, a, b, c, d, e, f. musl looks at whether it
   is between these labels. */
FUNCTION __syscall_cp_asm
FUNCTION __cp_begin
    mov (%rdi), %eax
    test %eax, %eax
    jnz __cp_cancel
    mov %rsi, %rdi
    mov %rdx, %rsi
    mov %rcx, %rdx
    mov %r8, %rcx
    mov %r9, %r8
    mov 8(%rsp), %r9
    mov 16(%rsp), %rax
    sub $16, %rsp
    push %rax
    call __p9_syscall
    add $24, %rsp
FUNCTION __cp_end
    ret
FUNCTION __cp_cancel
    jmp __cancel

FUNCTION __restore /* returns from signals, of which there are none */
FUNCTION __restore_rt
    ud2

    .globl vfork
    .type vfork, @function
vfork:
    jmp fork
    .popsection
    .purgem SAVE
    .purgem RESTORE
    .purgem FUNCTION",
    start = sym start::start,
    noted = sym noted,
    helper = sym helper,
    thread = sym thread,
    thread_end = sym thread_end,
    options(att_syntax)
);

extern "C" {
    fn __p9_note();
    fn __unmapself(stack: *mut c_void, len: usize) -> !;
}

/// From now on the kernel tells us instead of ending the process.
pub fn take_notes() {
    // SAFETY: it is made to be entered so.
    unsafe { call(Call::Notify, __p9_note as unsafe extern "C" fn() as usize as isize, 0, 0, 0) };
}

/// Of the calling thread, whose stack stays.
pub fn exit_thread() -> ! {
    // SAFETY: nothing is given back.
    unsafe { __unmapself(core::ptr::null_mut(), 0) }
}

/// Plan 9 starts programs with floating point exceptions on.
pub fn quiet_float() {
    let (mxcsr, control) = (0x1f80u32, 0x37fu16);
    // SAFETY: what Linux and the compiler expect.
    unsafe { asm!("fninit", "fldcw [{}]", "ldmxcsr [{}]", in(reg) &control, in(reg) &mxcsr) };
}

/// What looks like return addresses: they are in the program's text and come after a call. Some are left
/// over from calls that have ended.
unsafe fn show_callers(stack: *const u64) {
    extern "C" {
        fn _start();
        static __text_end: u8;
    }
    let text = _start as *const () as u64 + 8..&raw const __text_end as u64;
    let after_call = |at: u64| {
        let back = |n: u64| *((at - n) as *const u8);
        back(5) == 0xe8 || [2, 3, 4, 6, 7].iter().any(|&n| back(n) == 0xff && back(n - 1) >> 3 & 7 == 2)
    };
    // All of our stacks are inside the one big segment, where reading further does no harm.
    let words = (0..8192).map(|i| *stack.add(i));
    for at in words.filter(|at| text.contains(at) && after_call(*at)).take(48) {
        say(Text::<64>::of(&[b"  from pc=0x"]).hex(at).and(b"\n").as_bytes());
    }
}

/// Going back to the program is for a process that has to do something first.
unsafe extern "C" fn noted(regs: *mut u64, message: *const core::ffi::c_char) {
    let message = CStr::from_ptr(message).to_bytes();
    if message.starts_with(b"kill") {
        if mine(Mine::Leaving).load(Relaxed) != 0 {
            return;
        }
        if mine(Mine::Inside).load(Relaxed) != 0 {
            mine(Mine::Killed).store(1, Relaxed);
            return;
        }
        program::finish();
    }
    if signals::noted(message) || traps::handle(regs, message) {
        return;
    }
    // In amd64's ureg.h there are 15 registers, 4 selectors in one word, type and error before pc.
    say(Text::<256>::of(&[b"note: ", message, b" pc=0x"]).hex(*regs.add(18)).and(b"\n").as_bytes());
    extern "C" {
        static __crash_reason: *const core::ffi::c_char;
    }
    if !__crash_reason.is_null() {
        say(b"  reason: ");
        say(CStr::from_ptr(__crash_reason).to_bytes());
        say(b"\n");
    }
    if !crate::env::getenv(c"P9STACK".as_ptr()).is_null() {
        show_callers(*regs.add(21) as *const u64);
    }
    program::end_group(message, SIGSEGV);
}

/// What the parent has on its private stack is not for a helper, but that it is ending the program.
extern "C" fn helper() {
    for i in [Mine::Thread, Mine::Clear, Mine::Locals, Mine::Inside, Mine::Killed] {
        mine(i).store(0, Relaxed);
    }
    mine(Mine::Helper).store(1, Relaxed);
    mine(Mine::Leaving).store(0, Relaxed);
}

/// What __clone has put on a new thread's stack
#[repr(C)]
struct Start {
    f: usize,
    arg: usize,
    pid: *const AtomicI32,
    thread: usize,
    clear: usize,
}

unsafe extern "C" fn thread(from: &Start) {
    program::not_alone();
    quiet_float();
    (0..PRIVATE).for_each(|i| mine_at(i).store(0, Relaxed));
    mine(Mine::Thread).store(from.thread, Relaxed);
    mine(Mine::Clear).store(from.clear, Relaxed);
    (*from.pid).store(pid() as c_int, SeqCst);
}

unsafe extern "C" fn thread_end(stack: usize, len: usize) -> ! {
    let clear = mine(Mine::Clear).load(Relaxed);
    locals::free();
    if len != 0 {
        let _ = memory::give(stack, len);
    }
    if let Some(word) = (clear as *const AtomicI32).as_ref() {
        word.store(0, SeqCst);
        let _ = futex::wake(clear, 1);
    }
    exits(None)
}
