/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

//! Sound on Plan 9: any number of voices, mixed into the one stream that `/dev/audio` takes.
//!
//! Every voice has a thread that asks for its samples ahead of time, and one more thread mixes them.
//! This knows nothing of cubeb, so that it can be tested alone.

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle, ThreadId};
use std::time::{Duration, Instant};

const DEVICE: &str = "/dev/audio";
const VOLUME: &str = "/dev/volume";
const DEFAULT_RATE: u32 = 44100;
/// What is mixed at once. The kernel plays blocks of this size.
pub const BLOCK: usize = 512;
/// The device is kept for so long after the last voice. It has to be longer than the delay of the
/// device, which does not begin to play until it has that much.
const LINGER: Duration = Duration::from_millis(500);
/// How often to try again when another program has the device.
const RETRY: Duration = Duration::from_secs(1);

/// Left and right, from -1 to 1
pub type Frame = [f32; 2];

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn wait<'a, T>(changed: &Condvar, guard: MutexGuard<'a, T>) -> MutexGuard<'a, T> {
    changed.wait(guard).unwrap_or_else(PoisonError::into_inner)
}

pub fn exists() -> bool {
    fs::metadata(DEVICE).is_ok()
}

/// The sampling rate that the device is set to
pub fn rate() -> u32 {
    let speed = |text: String| {
        let line = text.lines().find_map(|line| line.strip_prefix("speed "))?.trim().parse().ok()?;
        (1000..=768_000).contains(&line).then_some(line)
    };
    fs::read_to_string(VOLUME).ok().and_then(speed).unwrap_or(DEFAULT_RATE)
}

/// Where the mix goes. Without the device, because another program has it, time passes all the same.
struct Output {
    rate: u32,
    device: Option<File>,
    tried: Option<Instant>,
    /// When a block that nobody hears ends
    silent_until: Instant,
}

impl Output {
    fn new(rate: u32) -> Self {
        Self { rate, device: None, tried: None, silent_until: Instant::now() }
    }

    /// Takes a block, and as long as the device has to play before it needs the next one.
    fn write(&mut self, block: &[u8]) {
        if self.device.is_none() && self.tried.is_none_or(|at| at.elapsed() > RETRY) {
            self.tried = Some(Instant::now());
            self.device = OpenOptions::new().write(true).open(DEVICE).ok();
        }
        if let Some(device) = &mut self.device {
            if device.write_all(block).is_ok() {
                return;
            }
            self.device = None;
        }
        let now = Instant::now();
        let length = Duration::from_secs_f64((block.len() / 4) as f64 / f64::from(self.rate));
        self.silent_until = self.silent_until.max(now) + length;
        thread::sleep(self.silent_until - now);
    }

    /// Frames that have been written and not been heard. The length of the open file is what counts:
    /// unlike /dev/audiostat it is also right when mixfs(1) is between us and the device.
    fn delay(&self) -> u32 {
        let length = self.device.as_ref().and_then(|device| device.metadata().ok()).map_or(0, |m| m.len());
        (length / 4) as u32
    }

    fn close(&mut self) {
        self.device = None;
        self.tried = None;
    }
}

/// Changes the sampling rate, with a curve through the four frames around.
struct Resampler {
    step: f64,
    at: f64,
    around: [Frame; 4],
}

impl Resampler {
    fn new(from: u32, to: u32) -> Self {
        Self { step: f64::from(from) / f64::from(to), at: 0.0, around: [[0.0; 2]; 4] }
    }

    fn push(&mut self, frame: Frame, out: &mut impl FnMut(Frame)) {
        if self.step == 1.0 {
            return out(frame);
        }
        self.around.rotate_left(1);
        self.around[3] = frame;
        while self.at < 1.0 {
            let t = self.at as f32;
            let [a, b, c, d] = self.around;
            out(std::array::from_fn(|i| {
                let (a, b, c, d) = (a[i], b[i], c[i], d[i]);
                b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
            }));
            self.at += self.step;
        }
        self.at -= 1.0;
    }
}

/// How a voice ended, when nobody stopped it
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    /// All of it has been heard.
    Drained,
    Failed,
}

/// Gives the samples of a voice, from its own thread.
pub trait Source: Send {
    /// Fills as much of the block as there is. Less than all of it is the end, None an error.
    fn fill(&mut self, block: &mut [Frame]) -> Option<usize>;
    fn ended(&mut self, how: End);
}

struct State {
    ready: VecDeque<Frame>,
    playing: bool,
    /// The source has nothing more.
    last: bool,
    quit: bool,
    /// The source is being asked.
    asking: bool,
    gain: f32,
    /// Frames that the mixer has taken
    taken: u64,
    /// Those that the device has too, since when, and how much it had to play then
    written: u64,
    then: Option<(Instant, u32)>,
    position: u64,
}

struct Shared {
    rate: u32,
    capacity: usize,
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    /// Frames of the device's rate that have been heard
    fn position(&self, state: &mut State) -> u64 {
        if let Some((then, delay)) = state.then {
            let passed = then.elapsed().as_secs_f64() * f64::from(self.rate);
            let left = (f64::from(delay) - passed).max(0.0) as u64;
            // Not backwards, though the device's delay is not exact.
            state.position = state.position.max(state.written.saturating_sub(left));
        }
        state.position
    }

    /// Adds what is ready to the block. Whether there was anything.
    fn mix(&self, block: &mut [Frame]) -> bool {
        let mut state = lock(&self.state);
        let n = if state.playing { block.len().min(state.ready.len()) } else { 0 };
        let gain = state.gain;
        for (to, from) in block.iter_mut().zip(state.ready.drain(..n)) {
            to[0] += from[0] * gain;
            to[1] += from[1] * gain;
        }
        state.taken += n as u64;
        self.changed.notify_all();
        n > 0
    }
}

struct Playing {
    voices: Vec<Arc<Shared>>,
    quit: bool,
}

struct Board {
    playing: Mutex<Playing>,
    changed: Condvar,
}

impl Board {
    fn add(&self, voice: &Arc<Shared>) {
        let mut playing = lock(&self.playing);
        playing.voices.retain(|other| !Arc::ptr_eq(other, voice));
        playing.voices.push(voice.clone());
        self.changed.notify_all();
    }

    fn remove(&self, voice: &Arc<Shared>) {
        lock(&self.playing).voices.retain(|other| !Arc::ptr_eq(other, voice));
    }
}

fn samples(block: &[Frame], bytes: &mut Vec<u8>) {
    bytes.clear();
    for sample in block.iter().flatten() {
        // This also makes 0 of what is not a number.
        bytes.extend(((sample * 32768.0) as i16).to_le_bytes());
    }
}

fn mix_all(board: &Board, rate: u32) {
    let mut output = Output::new(rate);
    let mut keep_until = None;
    let (mut block, mut bytes) = ([[0.0; 2]; BLOCK], Vec::new());
    loop {
        let voices = {
            let mut playing = lock(&board.playing);
            while playing.voices.is_empty() && !playing.quit && keep_until.is_none_or(|end| Instant::now() > end) {
                output.close();
                playing = wait(&board.changed, playing);
            }
            if playing.quit {
                return;
            }
            playing.voices.clone()
        };
        if !voices.is_empty() {
            keep_until = Some(Instant::now() + LINGER);
        }
        block.fill([0.0; 2]);
        let heard: Vec<_> = voices.iter().filter(|voice| voice.mix(&mut block)).collect();
        samples(&block, &mut bytes);
        output.write(&bytes);
        let now = (Instant::now(), output.delay());
        for voice in heard {
            let mut state = lock(&voice.state);
            state.written = state.taken;
            state.then = Some(now);
        }
    }
}

/// The thread that mixes. It ends with this.
pub struct Mixer {
    rate: u32,
    board: Arc<Board>,
    thread: Option<JoinHandle<()>>,
}

impl Mixer {
    pub fn new(rate: u32) -> std::io::Result<Self> {
        let board = Arc::new(Board {
            playing: Mutex::new(Playing { voices: Vec::new(), quit: false }),
            changed: Condvar::new(),
        });
        let theirs = board.clone();
        let thread = thread::Builder::new().name("audio mixer".into()).spawn(move || mix_all(&theirs, rate))?;
        Ok(Self { rate, board, thread: Some(thread) })
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }
}

impl Drop for Mixer {
    fn drop(&mut self) {
        lock(&self.board.playing).quit = true;
        self.board.changed.notify_all();
        self.thread.take().map(JoinHandle::join);
    }
}

fn feed(voice: &Arc<Shared>, board: &Board, rate: u32, mut source: impl Source) {
    let mut resampler = Resampler::new(rate, voice.rate);
    let mut block = [[0.0; 2]; BLOCK];
    let mut ready = Vec::new();
    // What one block becomes, at most
    let most = BLOCK * voice.rate as usize / rate as usize + 2;
    loop {
        let mut state = lock(&voice.state);
        let end = loop {
            if state.quit {
                return;
            }
            if state.playing && state.last {
                if state.ready.is_empty() && voice.position(&mut state) == state.taken {
                    break Some(End::Drained);
                }
                // The end is heard a while after the mixer took it.
                let (next, _) = voice
                    .changed
                    .wait_timeout(state, Duration::from_millis(5))
                    .unwrap_or_else(PoisonError::into_inner);
                state = next;
            } else if state.playing && state.ready.len() + most <= voice.capacity {
                state.asking = true;
                break None;
            } else {
                state = wait(&voice.changed, state);
            }
        };
        drop(state);

        let filled = if end.is_none() { source.fill(&mut block) } else { Some(0) };
        for frame in &block[..filled.unwrap_or(0).min(BLOCK)] {
            resampler.push(*frame, &mut |frame| ready.push(frame));
        }
        let end = end.or(filled.is_none().then_some(End::Failed));

        let mut state = lock(&voice.state);
        state.asking = false;
        state.last |= filled.is_none_or(|n| n < BLOCK);
        state.ready.extend(ready.drain(..));
        // It may have been stopped in the meantime.
        let tell = end.filter(|_| state.playing);
        if tell.is_some() {
            state.playing = false;
        }
        voice.changed.notify_all();
        drop(state);
        if let Some(how) = tell {
            board.remove(voice);
            source.ended(how);
        }
    }
}

/// One sound, which begins stopped.
pub struct Voice {
    rate: u32,
    shared: Arc<Shared>,
    board: Arc<Board>,
    thread: Option<JoinHandle<()>>,
}

impl Voice {
    /// The latency is how much to have ready, in frames of the voice's own rate.
    pub fn new(mixer: &Mixer, rate: u32, latency: u32, source: impl Source + 'static) -> std::io::Result<Self> {
        let block = BLOCK * mixer.rate as usize / rate as usize + 2;
        let latency = (u64::from(latency) * u64::from(mixer.rate) / u64::from(rate)) as usize;
        let shared = Arc::new(Shared {
            rate: mixer.rate,
            capacity: latency.max(2 * block.max(BLOCK)),
            state: Mutex::new(State {
                ready: VecDeque::new(),
                playing: false,
                last: false,
                quit: false,
                asking: false,
                gain: 1.0,
                taken: 0,
                written: 0,
                then: None,
                position: 0,
            }),
            changed: Condvar::new(),
        });
        let (voice, board) = (shared.clone(), mixer.board.clone());
        let thread = thread::Builder::new()
            .name("audio source".into())
            .spawn(move || feed(&voice, &board, rate, source))?;
        Ok(Self { rate, shared, board: mixer.board.clone(), thread: Some(thread) })
    }

    fn is_own_thread(&self) -> bool {
        self.thread.as_ref().map(|thread| thread.thread().id()) == Some::<ThreadId>(thread::current().id())
    }

    pub fn start(&self) {
        lock(&self.shared.state).playing = true;
        self.shared.changed.notify_all();
        self.board.add(&self.shared);
    }

    /// When this returns, the source is not being asked and will not be, until the next start.
    pub fn stop(&self) {
        let mut state = lock(&self.shared.state);
        state.playing = false;
        while state.asking && !self.is_own_thread() {
            state = wait(&self.shared.changed, state);
        }
        drop(state);
        self.board.remove(&self.shared);
    }

    pub fn set_gain(&self, gain: f32) {
        lock(&self.shared.state).gain = gain;
    }

    /// Frames of the voice's own rate that have been heard
    pub fn position(&self) -> u64 {
        let position = self.shared.position(&mut lock(&self.shared.state));
        self.to_own_rate(position)
    }

    /// How long until what the source gives now is heard, in frames of the voice's own rate
    pub fn latency(&self) -> u32 {
        let mut state = lock(&self.shared.state);
        let position = self.shared.position(&mut state);
        self.to_own_rate(state.ready.len() as u64 + state.taken - position) as u32
    }

    fn to_own_rate(&self, frames: u64) -> u64 {
        frames * u64::from(self.rate) / u64::from(self.shared.rate)
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        self.stop();
        lock(&self.shared.state).quit = true;
        self.shared.changed.notify_all();
        if !self.is_own_thread() {
            self.thread.take().map(JoinHandle::join);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resampled(from: u32, to: u32, frequency: f64) -> Vec<f32> {
        let mut resampler = Resampler::new(from, to);
        let mut out = Vec::new();
        for i in 0..from {
            let x = (std::f64::consts::TAU * frequency * f64::from(i) / f64::from(from)).sin() as f32;
            resampler.push([x, -x], &mut |frame| out.push(frame[0]));
        }
        out
    }

    #[test]
    fn a_second_stays_a_second() {
        for (from, to) in [(48000, 44100), (44100, 44100), (8000, 44100), (96000, 44100)] {
            let n = resampled(from, to, 440.0).len() as i64;
            assert!((n - i64::from(to)).abs() <= 1, "{from} to {to}: {n}");
        }
    }

    #[test]
    fn a_tone_keeps_its_shape() {
        let out = resampled(48000, 44100, 440.0);
        // The curve lies between the second and the third of four frames, so the tone is two frames late.
        for (i, x) in out.iter().enumerate().skip(100) {
            let t = i as f64 / 44100.0 - 2.0 / 48000.0;
            let error = f64::from(*x) - (std::f64::consts::TAU * 440.0 * t).sin();
            assert!(error.abs() < 1e-3, "{i}: {error}");
        }
    }

    #[test]
    fn loud_and_broken_samples() {
        let mut bytes = Vec::new();
        samples(&[[2.0, -2.0], [f32::NAN, 0.5]], &mut bytes);
        assert_eq!(bytes, [0xff, 0x7f, 0x00, 0x80, 0, 0, 0, 0x40]);
    }
}
