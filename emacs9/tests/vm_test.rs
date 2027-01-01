// Part of emacs9, GNU Emacs for 9front.
// Copyright (C) 2027 Artem Khramov
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tries Emacs in a 9front VM. Which test, the image, Emacs' folder and the Lisp come from Bazel.

use std::env;
use std::error::Error;
use std::path::absolute;
use std::process::ExitCode;

use vm::{Arguments, Stop};

const START: &str = "mkdir -p /sys/lib/emacs9 && bind -c /n/files/emacs9 /sys/lib/emacs9";

/// What is done, and what Emacs says of it.
type Steps = &'static [(&'static str, &'static str)];

const WINDOW: Steps = &[
    ("until ready", "ready haiku"),
    ("key alt-x", ""),
    ("wait 0.5", ""),
    ("type say-hello", ""),
    ("key ctrl-g", ""),
    ("wait 0.5", ""),
    ("type some words", ""),
    ("key f2", "line <some words>"),
    ("key ctrl-a", ""),
    ("key ctrl-k", ""),
    ("wait 0.5", ""),
    ("key f4", "snarf <some words>"),
    ("wait 1", ""),
    ("key f8", "yanked"),
    ("until yanked", ""),
    ("key f2", "line <from rio>"),
    ("key f3", "size 1016x760 of 1 focus t"),
    ("key ctrl-x", ""),
    ("type 52", ""),
    ("wait 1", ""),
    ("key f3", "size 1016x760 of 2 focus t"),
    ("key ctrl-x", ""),
    ("type 50", ""),
    ("wait 1", ""),
    ("key f5", ""),
    ("wait 1", ""),
    ("key down", ""),
    ("key ret", "dialog yes"),
    ("until dialog", ""),
    ("key f7", ""),
    ("until loop", ""),
    ("wait 1", ""),
    ("key ctrl-g", "stopped"),
    ("until stopped", ""),
    // Options, Highlight Matching Parentheses.
    ("move 115 16", ""),
    ("press 1", ""),
    ("wait 1", ""),
    ("move 130 60", ""),
    ("press 0", "parentheses nil"),
    ("until parentheses", ""),
    ("key f10", "text from 0"),
    ("until text from", ""),
    ("key ctrl-x", ""),
    ("key ctrl-f", ""),
    ("wait 0.5", ""),
    ("key ctrl-a", ""),
    ("key ctrl-k", ""),
    ("type /sys/lib/emacs9/lisp/simple.el", ""),
    ("key ret", ""),
    ("wait 1", ""),
    ("move 300 300", ""),
    ("wheel -3", ""),
    ("wait 1", ""),
    ("key f6", "size 692x492 of 1 focus t"),
    ("until size 692", ""),
];

/// The same with -nw.
const TERMINAL: Steps = &[
    ("until ready", "ready nil"),
    ("type some words", ""),
    ("key f2", "line <some words>"),
    ("key esc", ""),
    ("key b", ""),
    ("key ctrl-k", ""),
    ("key f2", "line <some >"),
    ("key f3", "size 125x47 of 1"),
    ("key f7", ""),
    ("until loop", ""),
    ("wait 1", ""),
    ("key ctrl-g", "stopped"),
    ("until stopped", ""),
    ("key f6", "size 85x30 of 1"),
    ("until size 85x30", ""),
    ("key ctrl-x", ""),
    ("key ctrl-c", ""),
    ("wait 0.5", ""),
];

fn run() -> Result<bool, Box<dyn Error>> {
    let given: Vec<_> = env::args().skip(1).collect();
    let [which, image, emacs, test] = &given[..] else {
        return Err("usage: vm_test batch|window|terminal image emacs9 test.el".into());
    };
    let (emacs, test) = (absolute(emacs)?.display().to_string(), absolute(test)?.display().to_string());
    let mut words = [image, "--timeout", "40", "--files", &emacs, &test, "--run", START].map(String::from).to_vec();
    let (command, steps) = match which.as_str() {
        "batch" => ("", &[][..]),
        "window" => ("/sys/lib/emacs9/bin/emacs -Q -l /n/files/window.el", WINDOW),
        "terminal" => ("vt -x /sys/lib/emacs9/bin/emacs -nw -Q -l /n/files/window.el", TERMINAL),
        _ => return Err(format!("no such test: {which}").into()),
    };
    let mut expected: Vec<_> = steps.iter().map(|(_, said)| *said).filter(|said| !said.is_empty()).collect();
    if steps.is_empty() {
        words.extend(["/sys/lib/emacs9/emacs -Q -batch -l /n/files/batch.el >[2=1]", "--net"].map(String::from));
        expected.push("PASS");
    } else {
        words.extend(["--window", command, "--do"].map(String::from));
        words.extend(steps.iter().map(|(step, _)| step.to_string()));
        if let Ok(folder) = env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
            words.push(format!("shot {folder}/window.png"));
        }
    }

    let a = Arguments::parse(words).map_err(|stop| match stop {
        Stop::Wrong(why) => why,
        Stop::Help => "no arguments".into(),
    })?;
    let mut said = Vec::new();
    let result = vm::run(&a, &mut said);
    let said = String::from_utf8_lossy(&said);
    println!("{said}");
    let mut well = result? && !said.contains("FAIL");
    for it in expected.iter().filter(|it| !said.contains(**it)) {
        println!("Emacs did not say: {it}");
        well = false;
    }
    Ok(well)
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
