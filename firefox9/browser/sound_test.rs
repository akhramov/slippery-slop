//! Tries Firefox's sound without Firefox: a tone of 1000 Hz on the left for two seconds, of another
//! sampling rate, and in the second half also one of 1500 Hz on the right.

use sound::{End, Frame, Mixer, Source, Voice};
use std::f64::consts::TAU;
use std::sync::mpsc::{channel, Sender};
use std::thread::sleep;
use std::time::{Duration, Instant};

struct Tone {
    rate: u32,
    frequency: f64,
    sides: Frame,
    at: usize,
    ended: Sender<End>,
}

impl Source for Tone {
    fn fill(&mut self, block: &mut [Frame]) -> Option<usize> {
        let n = block.len().min(2 * self.rate as usize - self.at);
        for (i, frame) in block[..n].iter_mut().enumerate() {
            let x = (TAU * self.frequency * (self.at + i) as f64 / f64::from(self.rate)).sin() as f32;
            *frame = self.sides.map(|side| x * side);
        }
        self.at += n;
        Some(n)
    }

    fn ended(&mut self, how: End) {
        self.ended.send(how).unwrap();
    }
}

#[no_mangle]
extern "C" fn main() -> i32 {
    if !sound::exists() {
        println!("no /dev/audio");
        return 1;
    }
    let mixer = Mixer::new(sound::rate()).unwrap();
    println!("the device has {} Hz", mixer.rate());
    let (ended, ends) = channel();
    let tone = |rate, frequency, sides| {
        let source = Tone { rate, frequency, sides, at: 0, ended: ended.clone() };
        Voice::new(&mixer, rate, rate / 10, source).unwrap()
    };
    let left = tone(48000, 1000.0, [0.5, 0.0]);
    let right = tone(44100, 1500.0, [0.0, 1.0]);
    right.set_gain(0.25);
    left.start();
    let started = Instant::now();
    for _ in 0..4 {
        sleep(Duration::from_millis(250));
        let time = started.elapsed().as_secs_f64() * 48000.0;
        println!("after {time:.0} frames: position {} latency {}", left.position(), left.latency());
    }
    right.start();
    println!("{:?}, position {}", ends.recv().unwrap(), left.position());
    right.stop();
    let stopped = right.position();
    sleep(Duration::from_millis(300));
    println!("stopped at {stopped}, then {}", right.position());
    0
}
