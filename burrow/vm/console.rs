//! What a line to QEMU says, and waiting for it.

use std::io::{self, Read, Write};
use std::ops::Range;
use std::os::unix::net::UnixStream;
use std::str::from_utf8;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use crate::Result;

#[derive(Default)]
struct Heard {
    text: String,
    ended: bool,
}

pub struct Console {
    line: UnixStream,
    heard: Arc<(Mutex<Heard>, Condvar)>,
    /// Where what has not been matched yet starts.
    pub at: usize,
}

/// Pieces that follow each other on a line, with anything between them.
type Pattern<'a> = &'a [&'a str];

fn find(text: &str, pieces: Pattern) -> Option<Range<usize>> {
    text.match_indices(pieces[0]).find_map(|(start, first)| {
        let mut end = start + first.len();
        for piece in &pieces[1..] {
            let between = text[end..].find(piece)?;
            if text[end..end + between].contains('\n') {
                return None;
            }
            end += between + piece.len();
        }
        Some(start..end)
    })
}

/// Decodes what has come, and keeps the start of a character whose end has not.
fn decode(bytes: &mut Vec<u8>) -> String {
    let last = bytes.utf8_chunks().last().map_or(&[][..], |chunk| chunk.invalid());
    let unfinished = from_utf8(last).is_err_and(|error| error.error_len().is_none());
    let rest = bytes.split_off(bytes.len() - if unfinished { last.len() } else { 0 });
    let text = String::from_utf8_lossy(bytes).replace('\r', "");
    *bytes = rest;
    text
}

/// A time that was given in seconds.
pub fn seconds(number: f64) -> Duration {
    Duration::from_secs_f64(number.min(1e9).max(0.0))
}

impl Console {
    /// Reads all the time: a program that writes to the serial line stops when nobody does.
    pub fn new(line: UnixStream, mut log: impl Write + Send + 'static) -> io::Result<Self> {
        let heard = Arc::new((Mutex::new(Heard::default()), Condvar::new()));
        let (mut from, to) = (line.try_clone()?, heard.clone());
        thread::spawn(move || {
            let (mut buffer, mut bytes) = (vec![0; 65536], Vec::new());
            loop {
                let count = from.read(&mut buffer).unwrap_or(0);
                bytes.extend(&buffer[..count]);
                let text = decode(&mut bytes);
                // First, so that the log has all that was acted upon.
                let _ = log.write_all(text.as_bytes()).and_then(|()| log.flush());
                let mut heard = to.0.lock().unwrap();
                heard.text += &text;
                heard.ended = count == 0;
                to.1.notify_all();
                if heard.ended {
                    return;
                }
            }
        });
        Ok(Self { line, heard, at: 0 })
    }

    fn heard(&self) -> MutexGuard<'_, Heard> {
        self.heard.0.lock().unwrap()
    }

    /// All that came from there on.
    pub fn since(&self, start: usize) -> String {
        self.heard().text[start..].into()
    }

    pub fn text(&self, range: Range<usize>) -> String {
        self.heard().text[range].into()
    }

    /// Waits for the pattern in what has not been matched yet and returns where it is.
    pub fn wait(&mut self, pattern: Pattern, limit: f64) -> Result<Range<usize>> {
        self.wait_any(&[pattern], limit)
    }

    /// The same for the first of many.
    pub fn wait_any(&mut self, patterns: &[Pattern], limit: f64) -> Result<Range<usize>> {
        let end = Instant::now() + seconds(limit);
        let mut heard = self.heard.0.lock().unwrap();
        loop {
            let new = &heard.text[self.at..];
            if let Some(found) = patterns.iter().filter_map(|it| find(new, it)).min_by_key(|it| it.start) {
                let found = self.at + found.start..self.at + found.end;
                self.at = found.end;
                return Ok(found);
            }
            let left = end.saturating_duration_since(Instant::now());
            if heard.ended || left.is_zero() {
                let why = match heard.ended {
                    true => "the VM stopped".into(),
                    false => {
                        let wanted: Vec<_> = patterns.iter().map(|it| format!("{:?}", it.join("..."))).collect();
                        format!("no {} in {limit} s", wanted.join(" or "))
                    }
                };
                let start = heard.text.char_indices().rev().nth(1499).map_or(0, |(at, _)| at);
                return Err(format!("{why}; the console ends with:\n{}", &heard.text[start..]).into());
            }
            heard = self.heard.1.wait_timeout(heard, left).unwrap().0;
        }
    }

    pub fn send(&mut self, text: &str) -> io::Result<()> {
        self.line.write_all(text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        let status: Pattern = &["\nstatus is ", ".\n"];
        assert_eq!(find("x\nstatus is a.b.\n", status), Some(1..17));
        assert_eq!(find("\nstatus is .\n", status), Some(0..13));
        assert_eq!(find("\nstatus is a\nb.\n", status), None);
        // The echo of a command comes before its output.
        assert_eq!(find("user[\nuser[none]: ", &["user[", "]:"]), Some(6..17));
    }

    #[test]
    fn decodes_in_parts() {
        let mut bytes = b"a\r\n\xC3".to_vec();
        assert_eq!(decode(&mut bytes), "a\n");
        bytes.push(0xA6);
        assert_eq!(decode(&mut bytes), "æ");
        bytes.extend(b"\xFFb");
        assert_eq!(decode(&mut bytes), "\u{FFFD}b");
        assert!(bytes.is_empty());
    }

    #[test]
    fn waits() {
        let (mut vm, line) = UnixStream::pair().unwrap();
        let mut console = Console::new(line, io::sink()).unwrap();
        vm.write_all(b"one cpu% two").unwrap();
        assert_eq!(console.wait_any(&[&["term% "], &["cpu% "]], 5.0).unwrap(), 4..9);
        assert_eq!(console.wait(&["two"], 5.0).unwrap(), 9..12);
        let error = console.wait(&["cpu"], 0.01).unwrap_err().to_string();
        assert_eq!(error, "no \"cpu\" in 0.01 s; the console ends with:\none cpu% two");
        vm.write_all("æ".repeat(1600).as_bytes()).unwrap();
        drop(vm);
        let error = console.wait(&["cpu"], 5.0).unwrap_err().to_string();
        assert_eq!(error, format!("the VM stopped; the console ends with:\n{}", "æ".repeat(1500)));
    }
}
