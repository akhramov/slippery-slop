// Part of emacs9, GNU Emacs for 9front.
// Copyright (C) 2027 Artem Khramov
// SPDX-License-Identifier: GPL-3.0-or-later

//! Opens Emacs in a 9front VM on this computer.

use std::env;
use std::path::absolute;
use std::process::ExitCode;

const HELP: &str = "\
Opens Emacs in a 9front VM on this computer.

    aspect run //emacs9:run -- [--files FILE...] [OPTION of //burrow:vm...]

Files are in /n/files there. Nothing in the VM is kept.
";

const TOP: &str = "/sys/lib/emacs9";

fn main() -> ExitCode {
    let mut given = env::args().skip(1);
    let (Some(image), Some(emacs)) = (given.next(), given.next()) else {
        eprintln!("run: the image and Emacs come from Bazel");
        return ExitCode::FAILURE;
    };
    let mut options: Vec<String> = given.collect();
    if matches!(options.first().map(String::as_str), Some("-h" | "--help")) {
        print!("{HELP}");
        return ExitCode::SUCCESS;
    }
    // Before the user's files, if there are any.
    let emacs = absolute(&emacs).map_or(emacs, |path| path.display().to_string());
    let at = options.iter().position(|word| word == "--files").unwrap_or_else(|| {
        options.insert(0, "--files".into());
        0
    });
    options.insert(at + 1, emacs);

    let mut words = [&image, "--net", "--show", "--size", "1280x800"].map(String::from).to_vec();
    words.extend(options);
    let bind = format!("mkdir -p {TOP} && bind -c /n/files/emacs9 {TOP} && bind -a {TOP}/bin /bin");
    words.extend(["--run", &bind, "--window", "cd /n/files; emacs"].map(String::from));
    vm::main(words)
}
