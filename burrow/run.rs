//! Opens Burrow in a 9front VM on this computer's whole screen.

use std::error::Error;
use std::process::ExitCode;
use std::{env, fs};

use vm::{quote, Arguments};

const HELP: &str = "\
Opens Burrow in a 9front VM on this computer's whole screen.

    aspect run //burrow:run -- [URL] [OPTION of //burrow:vm...]

--no-full-screen makes it a window, and --size 1920x1200 has fewer pixels to draw.
";

/// The size of the first screen that is on.
fn screen() -> Option<String> {
    let mut cards: Vec<_> = fs::read_dir("/sys/class/drm").ok()?.flatten().map(|entry| entry.path()).collect();
    cards.sort();
    cards.iter().find_map(|card| {
        let on = fs::read_to_string(card.join("enabled")).ok()?.trim() == "enabled";
        let modes = fs::read_to_string(card.join("modes")).ok()?;
        modes.lines().next().filter(|mode| on && !mode.is_empty()).map(String::from)
    })
}

fn zone() -> Option<String> {
    let path = fs::canonicalize("/etc/localtime").ok()?;
    Some(path.to_str()?.split_once("/zoneinfo/")?.1.into())
}

fn run() -> Result<ExitCode, Box<dyn Error>> {
    let mut given = env::args().skip(1);
    let (Some(image), Some(program)) = (given.next(), given.next()) else {
        return Err("the image and the browser come from Bazel".into());
    };
    let mut given = given.peekable();
    if given.next_if(|word| word == "-h" || word == "--help").is_some() {
        print!("{HELP}");
        return Ok(ExitCode::SUCCESS);
    }
    let url = given.next_if(|word| !word.starts_with('-')).unwrap_or("https://9front.org".into());
    let size = screen().unwrap_or("1024x768".into());
    let mut words = [&image, "--files", &program, "--net", "--show", "--full-screen", "--size", &size]
        .map(String::from)
        .to_vec();
    words.extend(given);
    // Text would be tiny otherwise.
    let scale = match Arguments::parse(words.clone()) {
        Ok(a) => (f64::from(a.screen()?.0) / 1920.0).max(1.0),
        // It is said below.
        Err(_) => 1.0,
    };
    let settings = quote(&format!("user_pref(\"layout.css.devPixelsPerPx\", \"{scale:.2}\");"));
    let (zone, url) = (quote(&zone().unwrap_or("UTC".into())), quote(&url));
    let command = format!(
        "mkdir -p /tmp/profile; echo {settings} >/tmp/profile/user.js; \
         TZ={zone} /n/files/burrow/burrow --no-remote --profile /tmp/profile {url}"
    );
    words.extend(["--window".into(), command]);
    Ok(vm::main(words))
}

fn main() -> ExitCode {
    run().unwrap_or_else(|error| {
        eprintln!("run: {error}");
        ExitCode::FAILURE
    })
}
