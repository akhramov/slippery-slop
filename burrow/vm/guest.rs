//! Starts 9front and runs commands in it.

use std::io::{self, Write};
use std::thread::sleep;
use std::time::Duration;

use crate::console::Console;
use crate::{window, Arguments, Result};

pub struct Guest {
    /// The system's console.
    pub serial: Console,
    /// QEMU's.
    pub monitor: Console,
    /// A shell beside rio.
    pub shell: Console,
}

/// QEMU's name for the key, or keys, of a character.
pub fn key(c: char) -> String {
    let name = match c {
        ' ' => "spc",
        '=' => "equal",
        '\n' => "ret",
        '/' => "slash",
        '.' => "dot",
        '-' => "minus",
        '!' => "shift-1",
        ':' => "shift-semicolon",
        ';' => "semicolon",
        ',' => "comma",
        '_' => "shift-minus",
        '?' => "shift-slash",
        '(' => "shift-9",
        ')' => "shift-0",
        '\'' => "apostrophe",
        '"' => "shift-apostrophe",
        '*' => "shift-8",
        '+' => "shift-equal",
        _ if c.is_uppercase() => return format!("shift-{}", c.to_lowercase()),
        _ => return c.into(),
    };
    name.into()
}

pub fn pause(milliseconds: u64) {
    sleep(Duration::from_millis(milliseconds));
}

impl Guest {
    /// Presses the keys of a text, each of which takes some time.
    pub fn press(&mut self, text: &str, milliseconds: u64) -> io::Result<()> {
        for c in text.chars() {
            self.monitor.send(&format!("sendkey {}\n", key(c)))?;
            pause(milliseconds);
        }
        Ok(())
    }

    fn boot(&mut self) -> Result<()> {
        // The loader stops at a key and then takes settings from the keyboard.
        for _ in 0..12 {
            self.press(" ", 60)?;
            pause(150);
        }
        self.press("\nconsole=0\nboot\n", 60)?;
        self.serial.wait(&["bootargs is ", "[", "]"], 60.0)?;
        self.serial.send("\n")?;
        self.serial.wait(&["user[", "]:"], 30.0)?;
        self.serial.send("\n")?;
        self.serial.wait_any(&[&["term% "], &["cpu% "]], 60.0)?;
        self.serial.send("prompt=(READY'% ' '')\n")?;
        self.serial.wait(&["\nREADY% "], 10.0)?;
        Ok(())
    }

    /// Returns what the command printed and its status, which is empty if all went well.
    fn run(&mut self, command: &str, limit: f64) -> Result<(String, String)> {
        if command.len() > 250 {
            return Err(format!("9front's console loses parts of lines of over 250 bytes: {command}").into());
        }
        let start = self.serial.at;
        self.serial.send(&format!("{command}\n"))?;
        let end = self.serial.wait(&["\nREADY% "], limit)?.start;
        let output = self.serial.text(start..end);
        self.serial.send("echo status is $\"status.\n")?;
        let (before, after) = ("\nstatus is ", ".\n");
        let found = self.serial.wait(&[before, after], 10.0)?;
        let status = self.serial.text(found.start + before.len()..found.end - after.len());
        self.serial.wait(&["READY% "], 10.0)?;
        Ok((output, status))
    }

    pub fn must(&mut self, command: &str, limit: f64) -> Result<()> {
        match self.run(command, limit)? {
            (_, status) if status.is_empty() => Ok(()),
            (output, status) => Err(format!("{output}\n{status}").into()),
        }
    }

    /// Does what the arguments say. False means that a command failed.
    pub fn drive(&mut self, a: &Arguments, out: &mut dyn Write) -> Result<bool> {
        self.boot()?;
        // The disks are sdF0, sdG0 and sdH0, in the order they are given to QEMU.
        if !a.files.is_empty() {
            self.must("ramfs -m /n/files && cd /n/files && tar xf /dev/sdG0/data && bind -a /n/files /bin", 120.0)?;
        }
        if a.net {
            // What the system does by itself when it starts is at times too early for QEMU's network.
            let command = "ip/ipconfig loopback /dev/null 127.1; ip/ipconfig loopback /dev/null ::1; \
                           while(! grep -s 'ip=' /net/ndb) ip/ipconfig; status=''";
            self.must(command, 60.0)?;
        }
        let mut well = true;
        for command in &a.run {
            let (output, status) = self.run(command, a.timeout)?;
            writeln!(out, "{output}")?;
            if !status.is_empty() {
                well = false;
                writeln!(out, "status: {status}")?;
            }
        }
        if !a.fetch.is_empty() {
            let paths: Vec<_> = a.fetch.iter().map(|path| path.trim_start_matches('/')).collect();
            self.must(&format!("cd / && tar cf /dev/sdH0/data {}", paths.join(" ")), 300.0)?;
        }
        if let Some(command) = &a.window {
            window::open(self, a, command, out)?;
        } else if a.show {
            self.give_keyboard()?;
        }
        Ok(well)
    }
}

#[test]
fn key_names() {
    let names: Vec<_> = "a 1Z\n?æÆ".chars().map(key).collect();
    assert_eq!(names, ["a", "spc", "1", "shift-z", "ret", "shift-slash", "æ", "shift-æ"]);
}
