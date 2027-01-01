// Part of emacs9, GNU Emacs for 9front.
// Copyright (C) 2027 Artem Khramov
// SPDX-License-Identifier: GPL-3.0-or-later

//! Haiku's ports: queues of messages, through which the threads of the window talk to Emacs. See
//! include/OS.h.

use std::collections::VecDeque;
use std::ffi::{c_char, c_void};
use std::slice;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const B_BAD_PORT_ID: i32 = -2147479552 + 1;
const B_TIMED_OUT: i32 = -2147483648 + 9;
const B_WOULD_BLOCK: i32 = -2147483648 + 11;
const B_ABSOLUTE_TIMEOUT: u32 = 16;
const B_EVENT_READ: u16 = 1;

#[repr(C)]
pub struct Wait {
    object: i32,
    kind: u16,
    events: u16,
}

struct Port {
    room: usize,
    queue: VecDeque<(i32, Vec<u8>)>,
}

/// The number of a port is its place here, from 1.
static PORTS: Mutex<Vec<Port>> = Mutex::new(Vec::new());
static CHANGED: Condvar = Condvar::new();

fn ports() -> MutexGuard<'static, Vec<Port>> {
    PORTS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Microseconds.
#[no_mangle]
pub extern "C" fn system_time() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_micros() as i64)
}

/// Haiku opens a debugger here. On Plan 9 a broken process stays for acid(1) without that.
#[no_mangle]
pub extern "C" fn debugger(_: *const c_char) {}

#[no_mangle]
pub extern "C" fn create_port(room: i32, _: *const c_char) -> i32 {
    let mut ports = ports();
    ports.push(Port { room: room.max(1) as usize, queue: VecDeque::new() });
    ports.len() as i32
}

/// Calls `f` until it gives something, or for so many microseconds.
fn wait<T>(flags: u32, timeout: i64, mut f: impl FnMut(&mut Vec<Port>) -> Option<T>) -> Result<T, i32> {
    let relative = if flags & B_ABSOLUTE_TIMEOUT != 0 { timeout.saturating_sub(system_time()) } else { timeout };
    // A year is long enough, and can be added to a time.
    let time = Duration::from_micros(relative.clamp(0, 31_536_000_000_000) as u64);
    let end = Instant::now() + time;
    let mut ports = ports();
    loop {
        if let Some(it) = f(&mut ports) {
            return Ok(it);
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(if time.is_zero() { B_WOULD_BLOCK } else { B_TIMED_OUT });
        }
        ports = CHANGED.wait_timeout(ports, left).unwrap_or_else(PoisonError::into_inner).0;
    }
}

#[no_mangle]
pub extern "C" fn port_buffer_size_etc(port: i32, flags: u32, timeout: i64) -> isize {
    let size = |ports: &mut Vec<Port>| match ports.get(port as usize - 1) {
        Some(port) => port.queue.front().map(|m| m.1.len() as isize),
        None => Some(B_BAD_PORT_ID as isize),
    };
    wait(flags, timeout, size).unwrap_or_else(|e| e as isize)
}

/// # Safety
/// As in Haiku, for all of these.
#[no_mangle]
pub unsafe extern "C" fn read_port_etc(
    port: i32,
    code: *mut i32,
    buffer: *mut c_void,
    size: usize,
    flags: u32,
    timeout: i64,
) -> isize {
    let message = wait(flags, timeout, |ports| match ports.get_mut(port as usize - 1) {
        Some(port) => port.queue.pop_front().map(Ok),
        None => Some(Err(B_BAD_PORT_ID)),
    });
    match message.and_then(|m| m) {
        Ok((what, data)) => {
            let n = data.len().min(size);
            buffer.cast::<u8>().copy_from(data.as_ptr(), n);
            *code = what;
            n as isize
        }
        Err(e) => e as isize,
    }
}

#[no_mangle]
pub unsafe extern "C" fn read_port(port: i32, code: *mut i32, buffer: *mut c_void, size: usize) -> isize {
    read_port_etc(port, code, buffer, size, 0, i64::MAX)
}

/// Does not wait for room, but leaves the message away: Emacs is asked for the same again by the next
/// move of the mouse, or is stuck.
#[no_mangle]
pub unsafe extern "C" fn write_port(port: i32, code: i32, buffer: *const c_void, size: usize) -> i32 {
    let mut ports = ports();
    let Some(port) = ports.get_mut(port as usize - 1) else { return B_BAD_PORT_ID };
    if port.queue.len() >= port.room {
        return B_WOULD_BLOCK;
    }
    port.queue.push_back((code, slice::from_raw_parts(buffer.cast(), size).to_vec()));
    CHANGED.notify_all();
    0
}

#[no_mangle]
pub unsafe extern "C" fn wait_for_objects_etc(infos: *mut Wait, count: i32, flags: u32, timeout: i64) -> isize {
    let infos = slice::from_raw_parts_mut(infos, count as usize);
    let ready = |ports: &mut Vec<Port>| {
        let full = |info: &Wait| ports.get(info.object as usize - 1).is_some_and(|port| !port.queue.is_empty());
        let n = infos.iter().filter(|info| full(info)).count();
        if n > 0 {
            for info in infos.iter_mut() {
                info.events = if full(info) { B_EVENT_READ } else { 0 };
            }
        }
        (n > 0).then_some(n as isize)
    };
    match wait(flags, timeout, ready) {
        Ok(n) => n,
        Err(e) => {
            infos.iter_mut().for_each(|info| info.events = 0);
            e as isize
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn wait_for_objects(infos: *mut Wait, count: i32) -> isize {
    wait_for_objects_etc(infos, count, 0, i64::MAX)
}
