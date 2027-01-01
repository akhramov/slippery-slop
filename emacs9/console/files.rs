// Part of emacs9, GNU Emacs for 9front.
// Copyright (C) 2027 Artem Khramov
// SPDX-License-Identifier: GPL-3.0-or-later

//! /dev/cons and /dev/consctl, as a server of 9P: see intro(5) of 9front.

use crate::line::Line;
use crate::plan9;
use std::collections::{HashMap, VecDeque};
use std::io::{stdout, Write};
use std::sync::Mutex;

/// The largest message
const MOST: usize = 8192 + 24;

// What is asked; an answer has the next number.
const VERSION: u8 = 100;
const AUTH: u8 = 102;
const ATTACH: u8 = 104;
const ERROR: u8 = 107;
const FLUSH: u8 = 108;
const WALK: u8 = 110;
const OPEN: u8 = 112;
const READ: u8 = 116;
const WRITE: u8 = 118;
const CLUNK: u8 = 120;
const STAT: u8 = 124;
const WSTAT: u8 = 126;

#[derive(Clone, Copy, Debug, PartialEq)]
enum File {
    Folder,
    Cons,
    Consctl,
}

impl File {
    const ALL: [File; 2] = [File::Cons, File::Consctl];

    fn name(self) -> &'static str {
        match self {
            File::Folder => "/",
            File::Cons => "cons",
            File::Consctl => "consctl",
        }
    }

    fn qid(self) -> [u8; 13] {
        let mut qid = [0; 13];
        qid[0] = if self == File::Folder { 0x80 } else { 0 };
        qid[5] = self as u8;
        qid
    }

    /// As stat(5) has it, with its length in front
    fn stat(self) -> Vec<u8> {
        let mode: u32 = if self == File::Folder { 0x8000_0000 | 0o555 } else { 0o666 };
        let mut s = vec![0; 6];
        s.extend(self.qid());
        s.extend(mode.to_le_bytes());
        s.extend([0; 16]);
        for text in [self.name(), "emacs", "emacs", "emacs"] {
            string(&mut s, text);
        }
        let mut all = (s.len() as u16).to_le_bytes().to_vec();
        all.append(&mut s);
        all
    }
}

fn string(to: &mut Vec<u8>, text: &str) {
    to.extend((text.len() as u16).to_le_bytes());
    to.extend(text.as_bytes());
}

struct Parts<'a>(&'a [u8]);

impl<'a> Parts<'a> {
    fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let (part, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(part)
    }

    fn short(&mut self) -> Option<usize> {
        self.bytes(2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize)
    }

    fn word(&mut self) -> Option<u32> {
        self.bytes(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn string(&mut self) -> Option<&'a [u8]> {
        let n = self.short()?;
        self.bytes(n)
    }
}

pub struct Files {
    fd: i32,
    program: i32,
    line: Line,
    /// Somebody wants a note when the size changes
    tell: bool,
    changes: u32,
    /// Files that are known by a number, and whether they are open
    known: HashMap<u32, (File, bool)>,
    /// Who waits for something to be typed: a tag and how much
    waiting: VecDeque<(u16, usize)>,
    /// For tests, instead of the file and the screen
    #[cfg(test)]
    told: Vec<Vec<u8>>,
    #[cfg(test)]
    drawn: Vec<u8>,
}

type Answer = Result<Option<Vec<u8>>, &'static str>;

/// Takes requests until nobody has the files any more.
pub fn serve(files: &Mutex<Files>) {
    let fd = files.lock().unwrap().fd;
    let mut have = Vec::new();
    let mut some = [0; MOST];
    loop {
        let n = plan9::read(fd, &mut some);
        if n == 0 {
            return;
        }
        have.extend(&some[..n]);
        while let Some(size) = Parts(&have).word().map(|n| n as usize).filter(|&n| n >= 7 && n <= have.len()) {
            let message: Vec<u8> = have.drain(..size).collect();
            files.lock().unwrap().asked(&message[4..]);
        }
    }
}

impl Files {
    pub fn new(fd: i32, program: i32) -> Self {
        Files {
            fd,
            program,
            line: Line::default(),
            tell: false,
            changes: 1,
            known: HashMap::new(),
            waiting: VecDeque::new(),
            #[cfg(test)]
            told: vec![],
            #[cfg(test)]
            drawn: vec![],
        }
    }

    pub fn typed(&mut self, s: &[u8]) {
        let effect = self.line.typed(s);
        self.draw(&effect.echo);
        if effect.interrupt {
            plan9::note(self.program, b"interrupt");
        }
        if let Some((rows, columns)) = effect.size {
            self.changes += 1;
            plan9::say_size(rows, columns, self.changes);
            if self.tell {
                plan9::note(self.program, b"interrupt");
            }
        }
        self.give();
    }

    /// Emacs reads this at all times, so it does not have to wait for long.
    fn draw(&mut self, s: &[u8]) {
        #[cfg(test)]
        self.drawn.extend(s);
        if cfg!(not(test)) && !s.is_empty() {
            let mut out = stdout().lock();
            let _ = out.write_all(s).and_then(|()| out.flush());
        }
    }

    fn give(&mut self) {
        while let Some(&(tag, count)) = self.waiting.front() {
            let Some(data) = self.line.read(count) else { return };
            self.waiting.pop_front();
            self.tell(READ + 1, tag, &counted(&data));
        }
    }

    fn tell(&mut self, kind: u8, tag: u16, body: &[u8]) {
        let mut message = (body.len() as u32 + 7).to_le_bytes().to_vec();
        message.push(kind);
        message.extend(tag.to_le_bytes());
        message.extend(body);
        #[cfg(test)]
        self.told.push(message);
        #[cfg(not(test))]
        plan9::write(self.fd, &message);
    }

    fn asked(&mut self, message: &[u8]) {
        let mut parts = Parts(message);
        let (Some(kind), Some(tag)) = (parts.bytes(1).map(|b| b[0]), parts.short()) else { return };
        match self.answer(kind, tag as u16, &mut parts) {
            Ok(Some(body)) => self.tell(kind + 1, tag as u16, &body),
            Ok(None) => (),
            Err(why) => {
                let mut body = vec![];
                string(&mut body, why);
                self.tell(ERROR, tag as u16, &body);
            }
        }
        // Only once a read has its place
        self.give();
    }

    /// Nothing if it comes later.
    fn answer(&mut self, kind: u8, tag: u16, parts: &mut Parts) -> Answer {
        const SHORT: &str = "message is too short";
        const UNKNOWN: &str = "unknown fid";
        match kind {
            VERSION => {
                let most = parts.word().ok_or(SHORT)?.min(MOST as u32);
                self.known.clear();
                self.waiting.clear();
                let mut body = most.to_le_bytes().to_vec();
                string(&mut body, if parts.string().ok_or(SHORT)?.starts_with(b"9P2000") { "9P2000" } else { "unknown" });
                return Ok(Some(body));
            }
            AUTH => return Err("no authentication is needed"),
            FLUSH => {
                let old = parts.short().ok_or(SHORT)? as u16;
                self.waiting.retain(|w| w.0 != old);
                return Ok(Some(vec![]));
            }
            _ => (),
        }
        let fid = parts.word().ok_or(SHORT)?;
        if kind == ATTACH {
            self.known.insert(fid, (File::Folder, false));
            return Ok(Some(File::Folder.qid().to_vec()));
        }
        let (file, is_open) = *self.known.get(&fid).ok_or(UNKNOWN)?;
        let body = match kind {
            WALK => return self.walk(file, parts).ok_or(SHORT)?.map(Some),
            OPEN => {
                let mode = parts.bytes(1).ok_or(SHORT)?[0];
                if file == File::Folder && mode & 3 != 0 {
                    return Err("permission denied");
                }
                self.known.insert(fid, (file, true));
                [&file.qid()[..], &[0; 4]].concat()
            }
            READ if !is_open => return Err("file is not open"),
            READ => {
                let at = parts.bytes(8).ok_or(SHORT)?;
                let count = (parts.word().ok_or(SHORT)? as usize).min(MOST - 24);
                match file {
                    File::Cons => {
                        self.waiting.push_back((tag, count));
                        return Ok(None);
                    }
                    File::Consctl => counted(&[]),
                    File::Folder => {
                        // The next read begins where an entry did.
                        let at = u64::from_le_bytes(at.try_into().unwrap_or_default()) as usize;
                        let mut data = vec![];
                        let mut begins = 0;
                        for stat in File::ALL.map(File::stat) {
                            if begins >= at && data.len() + stat.len() <= count {
                                data.extend(&stat);
                            }
                            begins += stat.len();
                        }
                        counted(&data)
                    }
                }
            }
            WRITE => {
                parts.bytes(8).ok_or(SHORT)?;
                let count = parts.word().ok_or(SHORT)? as usize;
                let data = parts.bytes(count).ok_or(SHORT)?;
                match file {
                    File::Cons => {
                        let text = data.split_inclusive(|&c| c == b'\n').flat_map(|l| match l.strip_suffix(b"\n") {
                            Some(l) => [l, b"\r\n"],
                            None => [l, b""],
                        });
                        self.draw(&text.collect::<Vec<_>>().concat());
                    }
                    File::Consctl => self.control(data),
                    File::Folder => return Err("permission denied"),
                }
                (count as u32).to_le_bytes().to_vec()
            }
            CLUNK => {
                self.known.remove(&fid);
                if file == File::Consctl && is_open {
                    self.line.set_raw(false);
                    self.tell = false;
                }
                vec![]
            }
            STAT => {
                let stat = file.stat();
                [&(stat.len() as u16).to_le_bytes()[..], &stat].concat()
            }
            // Opening with O_TRUNC and the like
            WSTAT => vec![],
            _ => return Err("permission denied"),
        };
        Ok(Some(body))
    }

    fn walk(&mut self, mut file: File, parts: &mut Parts) -> Option<Result<Vec<u8>, &'static str>> {
        let new = parts.word()?;
        let count = parts.short()?;
        let mut qids = vec![];
        for i in 0..count {
            let name = parts.string()?;
            let next = match name {
                b".." => Some(File::Folder),
                _ if file != File::Folder => None,
                _ => File::ALL.into_iter().find(|f| f.name().as_bytes() == name),
            };
            match next {
                Some(next) => file = next,
                None if i == 0 => return Some(Err("file does not exist")),
                None => break,
            }
            qids.push(file.qid());
        }
        if qids.len() == count {
            self.known.insert(new, (file, false));
        }
        let mut body = (qids.len() as u16).to_le_bytes().to_vec();
        qids.iter().for_each(|q| body.extend(q));
        Some(Ok(body))
    }

    fn control(&mut self, data: &[u8]) {
        match data.trim_ascii_end() {
            b"rawon" => self.line.set_raw(true),
            b"rawoff" => self.line.set_raw(false),
            b"winchon" => self.tell = true,
            b"winchoff" => self.tell = false,
            _ => (),
        }
    }
}

fn counted(data: &[u8]) -> Vec<u8> {
    [&(data.len() as u32).to_le_bytes()[..], data].concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(files: &mut Files, kind: u8, tag: u16, body: &[u8]) -> Option<(u8, Vec<u8>)> {
        files.asked(&[&[kind][..], &tag.to_le_bytes(), body].concat());
        files.told.pop().map(|m| {
            assert_eq!(m.len(), u32::from_le_bytes(m[..4].try_into().unwrap()) as usize);
            (m[4], m[7..].to_vec())
        })
    }

    /// Walks to a file as fid and opens it.
    fn open(files: &mut Files, fid: u8, name: &str) {
        let mut walk = [0, 0, 0, 0, fid, 0, 0, 0, 1, 0].to_vec();
        string(&mut walk, name);
        assert_eq!(ask(files, WALK, 1, &walk).unwrap().0, WALK + 1);
        assert_eq!(ask(files, OPEN, 1, &[fid, 0, 0, 0, 2]).unwrap().0, OPEN + 1);
    }

    fn mounted() -> Files {
        let mut files = Files::new(-1, 0);
        let mut version = 65536u32.to_le_bytes().to_vec();
        string(&mut version, "9P2000");
        let (kind, body) = ask(&mut files, VERSION, 0xffff, &version).unwrap();
        assert_eq!((kind, &body[..4]), (VERSION + 1, &(MOST as u32).to_le_bytes()[..]));
        assert_eq!(ask(&mut files, ATTACH, 1, &[0; 12]).unwrap().0, ATTACH + 1);
        files
    }

    fn write(files: &mut Files, fid: u8, what: &[u8]) {
        let body = [&[fid, 0, 0, 0][..], &[0; 8], &counted(what)].concat();
        assert_eq!(ask(files, WRITE, 1, &body).unwrap(), (WRITE + 1, (what.len() as u32).to_le_bytes().to_vec()));
    }

    const ALL: [u8; 12] = [0, 0, 0, 0, 0, 0, 0, 0, 100, 0, 0, 0];

    #[test]
    fn a_read_waits_for_typing() {
        let mut files = mounted();
        open(&mut files, 1, "cons");
        assert_eq!(ask(&mut files, READ, 7, &[&[1, 0, 0, 0][..], &ALL].concat()), None);
        files.typed(b"ls\r");
        let message = files.told.pop().unwrap();
        assert_eq!(message[4..], [&[READ + 1, 7, 0][..], &counted(b"ls\n")].concat());
        assert_eq!(files.drawn, b"ls\r\n");
    }

    #[test]
    fn a_read_that_is_given_up_gets_nothing() {
        let mut files = mounted();
        open(&mut files, 1, "cons");
        ask(&mut files, READ, 7, &[&[1, 0, 0, 0][..], &ALL].concat());
        assert_eq!(ask(&mut files, FLUSH, 8, &[7, 0]), Some((FLUSH + 1, vec![])));
        files.typed(b"x\r");
        assert!(files.told.is_empty());
    }

    #[test]
    fn output_goes_to_the_beginning_of_the_line() {
        let mut files = mounted();
        open(&mut files, 1, "cons");
        write(&mut files, 1, b"a\nb");
        assert_eq!(files.drawn, b"a\r\nb");
    }

    #[test]
    fn raw_lasts_until_consctl_is_closed() {
        let mut files = mounted();
        open(&mut files, 1, "consctl");
        write(&mut files, 1, b"rawon");
        assert!(files.line.raw);
        ask(&mut files, CLUNK, 1, &[1, 0, 0, 0]);
        assert!(!files.line.raw);
    }

    #[test]
    fn nothing_else_is_there() {
        let mut files = mounted();
        let mut walk = [0, 0, 0, 0, 1, 0, 0, 0, 1, 0].to_vec();
        string(&mut walk, "mouse");
        assert_eq!(ask(&mut files, WALK, 1, &walk).unwrap().0, ERROR);
        assert_eq!(ask(&mut files, OPEN, 1, &[0; 5]).unwrap().0, OPEN + 1);
        let (_, body) = ask(&mut files, READ, 1, &[&[0; 4][..], &ALL].concat()).unwrap();
        assert!(body.len() > 4 && body.len() <= 104);
        assert_eq!(ask(&mut files, READ, 1, &[1]).unwrap().0, ERROR);
    }
}
