//! Runs a command in a window of rio and uses it as a person would.

use std::io::Write;
use std::path::absolute;
use std::thread::sleep;

use crate::console::seconds;
use crate::guest::{pause, Guest};
use crate::{quote, Arguments, Result};

pub fn open(guest: &mut Guest, a: &Arguments, command: &str, out: &mut dyn Write) -> Result<()> {
    let (width, height) = a.screen()?;
    guest.must(&format!("aux/realemu; aux/vga -m vesa -l {}x32", a.size), 30.0)?;
    guest.must("bind -a '#i' /dev; test -r /dev/mousein || bind -a '#m' /dev; aux/mouse ps2intellimouse", 30.0)?;
    // In pieces, since lines cannot be long.
    let script = format!("{command} >/dev/eia0 >[2=1]; echo >/dev/eia0; echo THE END $status >/dev/eia0; sleep 1000");
    for piece in script.chars().collect::<Vec<_>>().chunks(100) {
        guest.must(&format!("echo -n {} >>/tmp/window", quote(&String::from_iter(piece))), 10.0)?;
    }
    guest.must("echo >>/tmp/window", 10.0)?;
    let start = format!(
        "{{echo '#!/bin/rc'; echo 'window 0,0,{width},{height} rc /tmp/window'}} >/tmp/start && chmod +x /tmp/start"
    );
    guest.must(&start, 10.0)?;
    guest.must("test -e /dev/eia1 || bind -a '#t' /dev; rc -i </dev/eia1 >/dev/eia1 >[2=1] &", 10.0)?;
    let start = guest.serial.at;
    guest.serial.send("rio -i /tmp/start\n")?;
    if a.show {
        // No more is typed for the console once it has this.
        guest.serial.wait(&["rio -i /tmp/start\n"], 10.0)?;
        guest.give_keyboard()?;
    }
    for it in &a.steps {
        step(guest, a, it)?;
        pause(100);
    }
    pause(500);
    writeln!(out, "{}", guest.serial.since(start))?;
    let shell = guest.shell.since(0);
    if !shell.is_empty() {
        writeln!(out, "== the shell\n{shell}")?;
    }
    Ok(())
}

/// Takes one of the steps that `--help` lists.
fn step(guest: &mut Guest, a: &Arguments, step: &str) -> Result<()> {
    let (what, rest) = step.split_once(' ').unwrap_or((step, ""));
    let monitor = &mut guest.monitor;
    match what {
        "wait" => sleep(seconds(rest.trim().parse()?)),
        "until" => {
            guest.serial.wait(&[rest], a.timeout)?;
        }
        "move" => {
            // QEMU moves by a distance, so this starts from the corner. 9front doubles it.
            for _ in 0..12 {
                monitor.send("mouse_move -120 -120\n")?;
                pause(20);
            }
            let to = rest.split_whitespace().map(|n| Ok(n.parse::<i32>()?.div_euclid(2))).collect::<Result<Vec<_>>>()?;
            let &[mut x, mut y] = &to[..] else {
                return Err(format!("not a place: {step}").into());
            };
            while x != 0 || y != 0 {
                let (dx, dy) = (x.min(100), y.min(100));
                monitor.send(&format!("mouse_move {dx} {dy}\n"))?;
                (x, y) = (x - dx, y - dy);
                pause(30);
            }
        }
        "press" => monitor.send(&format!("mouse_button {rest}\n"))?,
        "click" => {
            monitor.send("mouse_button 1\n")?;
            pause(100);
            monitor.send("mouse_button 0\n")?;
        }
        "wheel" => {
            let steps: i32 = rest.trim().parse()?;
            for _ in 0..steps.abs() {
                monitor.send(&format!("mouse_move 0 0 {}\n", steps.signum()))?;
                pause(50);
            }
        }
        "type" => guest.press(rest, 120)?,
        "key" => monitor.send(&format!("sendkey {rest}\n"))?,
        // What is typed on the first serial line goes to rio.
        "run" => guest.shell.send(&format!("{rest}\n"))?,
        "shot" => {
            monitor.send(&format!("screendump {} -f png\n", absolute(rest)?.display()))?;
            pause(1000);
        }
        _ => return Err(format!("no such step: {step}").into()),
    }
    Ok(())
}
