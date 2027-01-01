//! Runs programs in a 9front VM, which is QEMU with KVM. `//burrow:vm` is this on the command line.

mod arguments;
mod console;
mod firmware;
mod guest;
mod machine;
mod tar;
mod window;

use std::env;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Seek, Write};
use std::path::{absolute, Path, PathBuf};
use std::process::ExitCode;

pub use arguments::{Arguments, Stop};
use console::Console;
use guest::Guest;
use machine::Machine;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// All that the command does.
pub fn main(words: Vec<String>) -> ExitCode {
    let a = match Arguments::parse(words) {
        Ok(a) => a,
        Err(Stop::Help) => {
            print!("{}\n{}", arguments::USAGE, arguments::HELP);
            return ExitCode::SUCCESS;
        }
        Err(Stop::Wrong(why)) => {
            eprintln!("{}vm: error: {why}", arguments::USAGE);
            return ExitCode::from(2);
        }
    };
    match run(&a, &mut io::stdout()) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("vm: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Starts a VM, does in it what the arguments say and stops it. What is said there goes to `out`. False
/// means that a command failed. Only one VM can run at a time in a process.
pub fn run(a: &Arguments, out: &mut dyn Write) -> Result<bool> {
    // Bazel runs this in a folder of its own, but other paths are relative to where the user is.
    let image = absolute(&a.image)?;
    let given = a.files.iter().map(absolute).collect::<io::Result<Vec<_>>>()?;
    if let Some(there) = env::var_os("BUILD_WORKING_DIRECTORY").filter(|there| !there.is_empty()) {
        env::set_current_dir(there)?;
    }
    let mut files = Vec::new();
    for (here, file) in given.into_iter().zip(&a.files) {
        files.push(if here.exists() { here } else { absolute(file)? });
    }
    let log = about(Path::new(&a.log), File::create(&a.log))?;

    let machine = Machine::new()?;
    let (disk, fetched) = (machine.folder.join("files.img"), machine.folder.join("fetched.img"));
    pack(&files, &disk)?;
    File::create(&fetched)?.set_len(2 << 30)?;
    let (width, height) = a.screen()?;
    if a.size != arguments::SIZE {
        let rom = firmware::with_size(fs::read(firmware::QEMU)?, width, height)?;
        fs::write(machine.folder.join("vgabios.bin"), rom)?;
    }
    machine.start(machine::options(a, &image, &machine.folder, &machine::clock()?), a.audio.as_ref())?;
    let mut guest = Guest {
        serial: Console::new(machine.connect("serial")?, log)?,
        monitor: Console::new(machine.connect("monitor")?, io::sink())?,
        shell: Console::new(machine.connect("shell")?, io::sink())?,
    };
    let well = guest.drive(a, out)?;
    out.flush()?;
    if a.show {
        machine.wait();
    }
    machine.stop();
    if !a.fetch.is_empty() {
        tar::extract(&mut BufReader::new(File::open(fetched)?), Path::new(&a.to))?;
    }
    Ok(well)
}

/// Makes the disk with the files.
fn pack(files: &[PathBuf], disk: &Path) -> Result<()> {
    let mut archive = BufWriter::new(File::create(disk)?);
    for file in files {
        tar::add(&mut archive, file)?;
    }
    let size = archive.stream_position()?;
    // Zeros end the archive.
    archive.into_inner()?.set_len((size + (2 << 20)) & !((1 << 20) - 1))?;
    Ok(())
}

/// For rc.
pub fn quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', "''"))
}

/// Says which file an error is about.
fn about<T>(path: &Path, result: io::Result<T>) -> Result<T> {
    result.map_err(|error| format!("{}: {error}", path.display()).into())
}

#[test]
fn quotes() {
    assert_eq!(quote("it's"), "'it''s'");
}
