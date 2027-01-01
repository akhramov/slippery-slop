//! Numbers and structs of Linux on amd64, which is what programs expect: only those that are used.
#![allow(non_camel_case_types)]

use core::ffi::{c_int, c_long, c_short, c_uint, c_void};

#[derive(Clone, Copy)]
#[repr(C)]
pub struct timespec {
    pub tv_sec: i64,
    pub tv_nsec: i64,
}

#[derive(Clone, Copy)]
#[repr(C)]
pub struct timeval {
    pub tv_sec: i64,
    pub tv_usec: i64,
}

#[derive(Clone, Copy)]
#[repr(C)]
pub struct iovec {
    pub iov_base: *mut c_void,
    pub iov_len: usize,
}

pub type socklen_t = c_uint;

/// As musl has it, whose lengths are smaller than the kernel's
#[repr(C)]
pub struct msghdr {
    pub msg_name: *mut c_void,
    pub msg_namelen: socklen_t,
    pub msg_iov: *mut iovec,
    pub msg_iovlen: c_int,
    pad1: c_int,
    pub msg_control: *mut c_void,
    pub msg_controllen: socklen_t,
    pad2: c_int,
    pub msg_flags: c_int,
}

#[repr(C)]
pub struct mmsghdr {
    pub msg_hdr: msghdr,
    pub msg_len: c_uint,
}

#[repr(C)]
pub struct cmsghdr {
    pub cmsg_len: socklen_t,
    pub pad: c_int,
    pub cmsg_level: c_int,
    pub cmsg_type: c_int,
}

#[derive(Clone, Copy)]
#[repr(C)]
pub struct pollfd {
    pub fd: c_int,
    pub events: c_short,
    pub revents: c_short,
}

#[derive(Clone, Copy)]
#[repr(C, packed)]
pub struct epoll_event {
    pub events: u32,
    pub data: u64,
}

#[repr(C)]
pub struct fd_set(pub [u64; 16]);

#[derive(Clone, Copy)]
#[repr(C)]
pub struct stat {
    pub st_dev: u64,
    pub st_ino: u64,
    pub st_nlink: u64,
    pub st_mode: u32,
    pub st_uid: u32,
    pub st_gid: u32,
    pad: u32,
    pub st_rdev: u64,
    pub st_size: i64,
    pub st_blksize: i64,
    pub st_blocks: i64,
    pub st_atime: i64,
    pub st_atime_nsec: i64,
    pub st_mtime: i64,
    pub st_mtime_nsec: i64,
    pub st_ctime: i64,
    pub st_ctime_nsec: i64,
    unused: [i64; 3],
}

#[repr(C)]
pub struct statfs {
    pub f_type: u64,
    pub f_bsize: u64,
    pub f_blocks: u64,
    pub f_bfree: u64,
    pub f_bavail: u64,
    pub f_files: u64,
    pub f_ffree: u64,
    pub f_fsid: [c_int; 2],
    pub f_namelen: u64,
    pub f_frsize: u64,
    pub f_flags: u64,
    pub f_spare: [u64; 4],
}

#[repr(C)]
pub struct flock {
    pub l_type: c_short,
    pub l_whence: c_short,
    pub l_start: i64,
    pub l_len: i64,
    pub l_pid: c_int,
}

#[repr(C)]
pub struct rusage {
    pub ru_utime: timeval,
    pub ru_stime: timeval,
    pub ru_maxrss: c_long,
    rest: [c_long; 13],
}

#[repr(C)]
pub struct rlimit {
    pub rlim_cur: u64,
    pub rlim_max: u64,
}

#[repr(C)]
pub struct utsname {
    pub sysname: [u8; 65],
    pub nodename: [u8; 65],
    pub release: [u8; 65],
    pub version: [u8; 65],
    pub machine: [u8; 65],
    pub domainname: [u8; 65],
}

/// As far as it is about children
#[repr(C)]
pub struct siginfo_t {
    pub si_signo: c_int,
    pub si_errno: c_int,
    pub si_code: c_int,
    pub pad: c_int,
    pub si_pid: c_int,
    pub si_uid: c_int,
    pub si_status: c_int,
    pub rest: [c_int; 25],
}

#[repr(C)]
pub struct sysinfo {
    pub uptime: u64,
    pub loads: [u64; 3],
    pub totalram: u64,
    pub freeram: u64,
    pub sharedram: u64,
    pub bufferram: u64,
    pub totalswap: u64,
    pub freeswap: u64,
    pub procs: u16,
    pad: u16,
    pub totalhigh: u64,
    pub freehigh: u64,
    pub mem_unit: u32,
    reserved: [u8; 256],
}

#[repr(C)]
pub struct winsize {
    pub ws_row: u16,
    pub ws_col: u16,
    pub ws_xpixel: u16,
    pub ws_ypixel: u16,
}

pub type pthread_key_t = c_uint;

/* What musl has itself */
extern "C" {
    pub fn malloc(size: usize) -> *mut c_void;
    pub fn free(p: *mut c_void);
    pub fn atexit(f: extern "C" fn()) -> c_int;
    pub fn __errno_location() -> *mut c_int;
    pub fn pthread_key_create(key: *mut pthread_key_t, end: Option<unsafe extern "C" fn(*mut c_void)>) -> c_int;
    pub fn pthread_getspecific(key: pthread_key_t) -> *mut c_void;
    pub fn pthread_setspecific(key: pthread_key_t, v: *const c_void) -> c_int;
}

/* Errors */
pub const EPERM: c_int = 1;
pub const ENOENT: c_int = 2;
pub const ESRCH: c_int = 3;
pub const EINTR: c_int = 4;
pub const EIO: c_int = 5;
pub const E2BIG: c_int = 7;
pub const ENOEXEC: c_int = 8;
pub const EBADF: c_int = 9;
pub const ECHILD: c_int = 10;
pub const EAGAIN: c_int = 11;
pub const ENOMEM: c_int = 12;
pub const EACCES: c_int = 13;
pub const EFAULT: c_int = 14;
pub const EEXIST: c_int = 17;
pub const EXDEV: c_int = 18;
pub const ENODEV: c_int = 19;
pub const ENOTDIR: c_int = 20;
pub const EISDIR: c_int = 21;
pub const EINVAL: c_int = 22;
pub const ENFILE: c_int = 23;
pub const EMFILE: c_int = 24;
pub const ENOTTY: c_int = 25;
pub const EFBIG: c_int = 27;
pub const ESPIPE: c_int = 29;
pub const EROFS: c_int = 30;
pub const EPIPE: c_int = 32;
pub const ERANGE: c_int = 34;
pub const ENAMETOOLONG: c_int = 36;
pub const ENOSYS: c_int = 38;
pub const ENOTEMPTY: c_int = 39;
pub const ELOOP: c_int = 40;
pub const ENOTSOCK: c_int = 88;
pub const EDESTADDRREQ: c_int = 89;
pub const EMSGSIZE: c_int = 90;
pub const ENOPROTOOPT: c_int = 92;
pub const EPROTONOSUPPORT: c_int = 93;
pub const EOPNOTSUPP: c_int = 95;
pub const EAFNOSUPPORT: c_int = 97;
pub const EADDRINUSE: c_int = 98;
pub const EADDRNOTAVAIL: c_int = 99;
pub const ENETDOWN: c_int = 100;
pub const ENETUNREACH: c_int = 101;
pub const ECONNABORTED: c_int = 103;
pub const ECONNRESET: c_int = 104;
pub const ENOBUFS: c_int = 105;
pub const EISCONN: c_int = 106;
pub const ENOTCONN: c_int = 107;
pub const ETIMEDOUT: c_int = 110;
pub const ECONNREFUSED: c_int = 111;
pub const EHOSTUNREACH: c_int = 113;
pub const EALREADY: c_int = 114;
pub const EINPROGRESS: c_int = 115;

/* Files */
pub const AT_EMPTY_PATH: c_int = 4096;
pub const AT_FDCWD: c_int = -100;
pub const AT_PAGESZ: usize = 6;
pub const AT_PHDR: usize = 3;
pub const AT_PHENT: usize = 4;
pub const AT_PHNUM: usize = 5;
pub const AT_REMOVEDIR: c_int = 512;
pub const DT_DIR: u8 = 4;
pub const DT_REG: u8 = 8;
pub const FD_CLOEXEC: c_int = 1;
pub const FIOCLEX: c_int = 0x5451;
pub const FIONBIO: c_int = 0x5421;
pub const FIONCLEX: c_int = 0x5450;
pub const FIONREAD: c_int = 0x541b;
pub const F_ADD_SEALS: c_int = 1033;
pub const F_DUPFD: c_int = 0;
pub const F_DUPFD_CLOEXEC: c_int = 1030;
pub const F_GETFD: c_int = 1;
pub const F_GETFL: c_int = 3;
pub const F_GETLK: c_int = 5;
pub const F_GET_SEALS: c_int = 1034;
pub const F_OFD_GETLK: c_int = 36;
pub const F_OFD_SETLK: c_int = 37;
pub const F_OFD_SETLKW: c_int = 38;
pub const F_SETFD: c_int = 2;
pub const F_SETFL: c_int = 4;
pub const F_SETLK: c_int = 6;
pub const F_SETLKW: c_int = 7;
pub const F_UNLCK: c_int = 2;
pub const O_ACCMODE: c_int = 3;
pub const O_APPEND: c_int = 1024;
pub const O_CLOEXEC: c_int = 0x80000;
pub const O_CREAT: c_int = 64;
pub const O_DIRECTORY: c_int = 0x10000;
pub const O_EXCL: c_int = 128;
pub const O_ASYNC: c_int = 0x2000;
pub const O_NONBLOCK: c_int = 2048;
pub const O_RDONLY: c_int = 0;
pub const O_RDWR: c_int = 2;
pub const O_TRUNC: c_int = 512;
pub const O_WRONLY: c_int = 1;
pub const SEEK_CUR: c_int = 1;
pub const SEEK_END: c_int = 2;
pub const SEEK_SET: c_int = 0;
pub const S_IFCHR: u32 = 0x2000;
pub const S_IFDIR: u32 = 0x4000;
pub const S_IFIFO: u32 = 4096;
pub const S_IFMT: u32 = 0xf000;
pub const S_IFREG: u32 = 0x8000;
pub const S_IFSOCK: u32 = 0xc000;
pub const TIOCGWINSZ: c_int = 0x5413;
pub const UTIME_NOW: i64 = 0x3fffffff;
pub const UTIME_OMIT: i64 = 0x3ffffffe;

/* Descriptors that wait */
pub const EFD_SEMAPHORE: c_int = 1;
pub const EPOLLET: u32 = 0x80000000;
pub const EPOLLONESHOT: u32 = 0x40000000;
pub const EPOLL_CTL_ADD: c_int = 1;
pub const EPOLL_CTL_DEL: c_int = 2;
pub const EPOLL_CTL_MOD: c_int = 3;
pub const POLLERR: c_short = 8;
pub const POLLHUP: c_short = 16;
pub const POLLIN: c_short = 1;
pub const POLLNVAL: c_short = 32;
pub const POLLOUT: c_short = 4;
pub const POLLRDHUP: c_short = 0x2000;
pub const POLLRDNORM: c_short = 64;
pub const POLLWRNORM: c_short = 256;

/* Memory */
pub const MADV_DONTNEED: c_int = 4;
pub const MAP_ANON: c_int = 32;
pub const MAP_FIXED: c_int = 16;
pub const MAP_PRIVATE: c_int = 2;
pub const MAP_TYPE: c_int = 15;
pub const MFD_CLOEXEC: c_int = 1;
pub const MSG_CMSG_CLOEXEC: c_int = 0x40000000;
pub const MSG_CTRUNC: c_int = 8;
pub const MSG_DONTWAIT: c_int = 64;
pub const MSG_ERRQUEUE: c_int = 0x2000;
pub const MSG_PEEK: c_int = 2;
pub const MSG_TRUNC: c_int = 32;
pub const MSG_WAITALL: c_int = 256;
pub const MSG_WAITFORONE: c_int = 0x10000;
pub const PROT_EXEC: c_int = 4;
pub const PROT_WRITE: c_int = 2;

/* Sockets */
pub const AF_INET: c_int = 2;
pub const AF_INET6: c_int = 10;
pub const AF_UNIX: c_int = 1;
pub const IPPROTO_IP: c_int = 0;
pub const IPPROTO_IPV6: c_int = 41;
pub const IPPROTO_TCP: c_int = 6;
pub const IPPROTO_UDP: c_int = 17;
pub const IPV6_MTU_DISCOVER: c_int = 23;
pub const IPV6_RECVERR: c_int = 25;
pub const IPV6_RECVPKTINFO: c_int = 49;
pub const IPV6_RECVTCLASS: c_int = 66;
pub const IPV6_TCLASS: c_int = 67;
pub const IPV6_UNICAST_HOPS: c_int = 16;
pub const IPV6_V6ONLY: c_int = 26;
pub const IP_MTU_DISCOVER: c_int = 10;
pub const IP_PKTINFO: c_int = 8;
pub const IP_RECVERR: c_int = 11;
pub const IP_RECVTOS: c_int = 13;
pub const IP_TOS: c_int = 1;
pub const IP_TTL: c_int = 2;
pub const SCM_RIGHTS: c_int = 1;
pub const SHUT_RD: c_int = 0;
pub const SHUT_RDWR: c_int = 2;
pub const SHUT_WR: c_int = 1;
pub const SOCK_DGRAM: c_int = 2;
pub const SOCK_SEQPACKET: c_int = 5;
pub const SOCK_STREAM: c_int = 1;
pub const SOL_SOCKET: c_int = 1;
pub const SO_ACCEPTCONN: c_int = 30;
pub const SO_BROADCAST: c_int = 6;
pub const SO_DOMAIN: c_int = 39;
pub const SO_ERROR: c_int = 4;
pub const SO_KEEPALIVE: c_int = 9;
pub const SO_LINGER: c_int = 13;
pub const SO_PRIORITY: c_int = 12;
pub const SO_PROTOCOL: c_int = 38;
pub const SO_RCVBUF: c_int = 8;
pub const SO_RCVTIMEO: c_int = 20;
pub const SO_REUSEADDR: c_int = 2;
pub const SO_SNDBUF: c_int = 7;
pub const SO_SNDTIMEO: c_int = 21;
pub const SO_TYPE: c_int = 3;
pub const TCP_KEEPCNT: c_int = 6;
pub const TCP_KEEPIDLE: c_int = 4;
pub const TCP_KEEPINTVL: c_int = 5;
pub const TCP_MAXSEG: c_int = 2;
pub const TCP_NODELAY: c_int = 1;

/* Programs, time and limits */
pub const CLD_EXITED: c_int = 1;
pub const CLD_KILLED: c_int = 2;
pub const CLOCK_BOOTTIME: c_int = 7;
pub const CLOCK_MONOTONIC: c_int = 1;
pub const CLOCK_MONOTONIC_COARSE: c_int = 6;
pub const CLOCK_MONOTONIC_RAW: c_int = 4;
pub const CLOCK_PROCESS_CPUTIME_ID: c_int = 2;
pub const CLOCK_REALTIME: c_int = 0;
pub const CLOCK_REALTIME_COARSE: c_int = 5;
pub const CLOCK_THREAD_CPUTIME_ID: c_int = 3;
pub const FUTEX_BITSET_MATCH_ANY: u32 = 0xffffffff;
pub const FUTEX_CLOCK_REALTIME: c_int = 256;
pub const FUTEX_PRIVATE_FLAG: c_int = 128;
pub const FUTEX_REQUEUE: c_int = 3;
pub const FUTEX_WAIT: c_int = 0;
pub const FUTEX_WAIT_BITSET: c_int = 9;
pub const FUTEX_WAKE: c_int = 1;
pub const FUTEX_WAKE_BITSET: c_int = 10;
pub const PF_R: u32 = 4;
pub const PF_X: u32 = 1;
pub const PT_GNU_EH_FRAME: u32 = 0x6474e550;
pub const PT_LOAD: u32 = 1;
pub const P_ALL: c_int = 0;
pub const P_PID: c_int = 1;
pub const RLIMIT_CORE: c_int = 4;
pub const RLIMIT_NOFILE: c_int = 7;
pub const RLIMIT_STACK: c_int = 3;
pub const RLIM_INFINITY: u64 = u64::MAX;
pub const RUSAGE_CHILDREN: c_int = -1;
pub const SIGABRT: c_int = 6;
pub const SIGCHLD: c_int = 17;
pub const SIGIO: c_int = 29;
pub const SIGFPE: c_int = 8;
pub const SIGILL: c_int = 4;
pub const SIGKILL: c_int = 9;
pub const SIGSEGV: c_int = 11;
pub const SIGTRAP: c_int = 5;
pub const SIGHUP: c_int = 1;
pub const SIGINT: c_int = 2;
pub const SIGPIPE: c_int = 13;
pub const SIGALRM: c_int = 14;
pub const SIGCONT: c_int = 18;
pub const SIGSTOP: c_int = 19;
pub const SIGTSTP: c_int = 20;
pub const SIGTTIN: c_int = 21;
pub const SIGTTOU: c_int = 22;
pub const SIGURG: c_int = 23;
pub const SIGWINCH: c_int = 28;
pub const SIG_BLOCK: c_int = 0;
pub const SIG_UNBLOCK: c_int = 1;
pub const SIG_SETMASK: c_int = 2;
pub const TIMER_ABSTIME: c_int = 1;
pub const WNOHANG: c_int = 1;
pub const WNOWAIT: c_int = 0x1000000;

/* System calls */
pub const SYS_read: usize = 0;
pub const SYS_write: usize = 1;
pub const SYS_open: usize = 2;
pub const SYS_close: usize = 3;
pub const SYS_stat: usize = 4;
pub const SYS_fstat: usize = 5;
pub const SYS_lstat: usize = 6;
pub const SYS_poll: usize = 7;
pub const SYS_lseek: usize = 8;
pub const SYS_mmap: usize = 9;
pub const SYS_mprotect: usize = 10;
pub const SYS_munmap: usize = 11;
pub const SYS_brk: usize = 12;
pub const SYS_rt_sigaction: usize = 13;
pub const SYS_rt_sigprocmask: usize = 14;
pub const SYS_ioctl: usize = 16;
pub const SYS_pread64: usize = 17;
pub const SYS_pwrite64: usize = 18;
pub const SYS_readv: usize = 19;
pub const SYS_writev: usize = 20;
pub const SYS_access: usize = 21;
pub const SYS_pipe: usize = 22;
pub const SYS_select: usize = 23;
pub const SYS_sched_yield: usize = 24;
pub const SYS_mremap: usize = 25;
pub const SYS_msync: usize = 26;
pub const SYS_madvise: usize = 28;
pub const SYS_dup: usize = 32;
pub const SYS_dup2: usize = 33;
pub const SYS_nanosleep: usize = 35;
pub const SYS_getpid: usize = 39;
pub const SYS_socket: usize = 41;
pub const SYS_connect: usize = 42;
pub const SYS_accept: usize = 43;
pub const SYS_sendto: usize = 44;
pub const SYS_recvfrom: usize = 45;
pub const SYS_sendmsg: usize = 46;
pub const SYS_recvmsg: usize = 47;
pub const SYS_shutdown: usize = 48;
pub const SYS_bind: usize = 49;
pub const SYS_listen: usize = 50;
pub const SYS_getsockname: usize = 51;
pub const SYS_getpeername: usize = 52;
pub const SYS_socketpair: usize = 53;
pub const SYS_setsockopt: usize = 54;
pub const SYS_getsockopt: usize = 55;
pub const SYS_fork: usize = 57;
pub const SYS_execve: usize = 59;
pub const SYS_exit: usize = 60;
pub const SYS_wait4: usize = 61;
pub const SYS_kill: usize = 62;
pub const SYS_uname: usize = 63;
pub const SYS_fcntl: usize = 72;
pub const SYS_flock: usize = 73;
pub const SYS_fsync: usize = 74;
pub const SYS_fdatasync: usize = 75;
pub const SYS_truncate: usize = 76;
pub const SYS_ftruncate: usize = 77;
pub const SYS_getcwd: usize = 79;
pub const SYS_chdir: usize = 80;
pub const SYS_fchdir: usize = 81;
pub const SYS_rename: usize = 82;
pub const SYS_mkdir: usize = 83;
pub const SYS_rmdir: usize = 84;
pub const SYS_link: usize = 86;
pub const SYS_unlink: usize = 87;
pub const SYS_symlink: usize = 88;
pub const SYS_readlink: usize = 89;
pub const SYS_chmod: usize = 90;
pub const SYS_fchmod: usize = 91;
pub const SYS_chown: usize = 92;
pub const SYS_fchown: usize = 93;
pub const SYS_lchown: usize = 94;
pub const SYS_umask: usize = 95;
pub const SYS_getrlimit: usize = 97;
pub const SYS_getrusage: usize = 98;
pub const SYS_sysinfo: usize = 99;
pub const SYS_getuid: usize = 102;
pub const SYS_getgid: usize = 104;
pub const SYS_geteuid: usize = 107;
pub const SYS_getegid: usize = 108;
pub const SYS_setpgid: usize = 109;
pub const SYS_getppid: usize = 110;
pub const SYS_getpgrp: usize = 111;
pub const SYS_setsid: usize = 112;
pub const SYS_getpgid: usize = 121;
pub const SYS_getsid: usize = 124;
pub const SYS_sigaltstack: usize = 131;
pub const SYS_statfs: usize = 137;
pub const SYS_fstatfs: usize = 138;
pub const SYS_setpriority: usize = 141;
pub const SYS_sched_setscheduler: usize = 144;
pub const SYS_mlock: usize = 149;
pub const SYS_munlock: usize = 150;
pub const SYS_prctl: usize = 157;
pub const SYS_setrlimit: usize = 160;
pub const SYS_sync: usize = 162;
pub const SYS_gettid: usize = 186;
pub const SYS_tkill: usize = 200;
pub const SYS_getitimer: usize = 36;
pub const SYS_setitimer: usize = 38;
pub const SYS_futex: usize = 202;
pub const SYS_sched_setaffinity: usize = 203;
pub const SYS_sched_getaffinity: usize = 204;
pub const SYS_epoll_create: usize = 213;
pub const SYS_getdents64: usize = 217;
pub const SYS_set_tid_address: usize = 218;
pub const SYS_fadvise64: usize = 221;
pub const SYS_clock_gettime: usize = 228;
pub const SYS_clock_getres: usize = 229;
pub const SYS_clock_nanosleep: usize = 230;
pub const SYS_exit_group: usize = 231;
pub const SYS_epoll_wait: usize = 232;
pub const SYS_epoll_ctl: usize = 233;
pub const SYS_waitid: usize = 247;
pub const SYS_openat: usize = 257;
pub const SYS_mkdirat: usize = 258;
pub const SYS_fchownat: usize = 260;
pub const SYS_newfstatat: usize = 262;
pub const SYS_unlinkat: usize = 263;
pub const SYS_renameat: usize = 264;
pub const SYS_linkat: usize = 265;
pub const SYS_symlinkat: usize = 266;
pub const SYS_readlinkat: usize = 267;
pub const SYS_fchmodat2: usize = 452;
pub const SYS_fchmodat: usize = 268;
pub const SYS_pselect6: usize = 270;
pub const SYS_ppoll: usize = 271;
pub const SYS_utimensat: usize = 280;
pub const SYS_epoll_pwait: usize = 281;
pub const SYS_eventfd: usize = 284;
pub const SYS_fallocate: usize = 285;
pub const SYS_accept4: usize = 288;
pub const SYS_eventfd2: usize = 290;
pub const SYS_epoll_create1: usize = 291;
pub const SYS_dup3: usize = 292;
pub const SYS_pipe2: usize = 293;
pub const SYS_preadv: usize = 295;
pub const SYS_pwritev: usize = 296;
pub const SYS_faccessat: usize = 269;
pub const SYS_recvmmsg: usize = 299;
pub const SYS_prlimit64: usize = 302;
pub const SYS_renameat2: usize = 316;
pub const SYS_getrandom: usize = 318;
pub const SYS_memfd_create: usize = 319;
