//! Turns a static x86-64 ELF program, linked with plan9.ld, into a Plan 9 a.out.

use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::process::ExitCode;

/// amd64, with a 64-bit entry point after the header.
const MAGIC: u32 = 0x8A97;
const HEADER: u64 = 40;
const BASE: u64 = 0x200000;
/// Where the kernel puts data: the next 2 MB after text.
const ALIGN: u64 = 0x200000;

const EXECUTABLE: u16 = 2;
const X86_64: u16 = 62;
const LOAD: u32 = 1;
const DYNAMIC: u32 = 2;
const INTERPRETER: u32 = 3;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// One segment, by its ELF program header.
struct Segment {
    offset: u64,
    address: u64,
    file_size: u64,
    memory_size: u64,
}

fn bytes<const N: usize>(from: &[u8], at: usize) -> [u8; N] {
    from[at..at + N].try_into().unwrap()
}

fn u16_at(from: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(bytes(from, at))
}

fn u64_at(from: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes(from, at))
}

fn size(value: u64) -> Result<[u8; 4]> {
    let value = u32::try_from(value).map_err(|_| "a segment is over 4 GB")?;
    Ok(value.to_be_bytes())
}

fn convert(input: &mut (impl Read + Seek), output: &mut impl Write) -> Result<()> {
    let mut elf = [0; 64];
    input.read_exact(&mut elf)?;
    if !elf.starts_with(b"\x7fELF") || u16_at(&elf, 18) != X86_64 {
        return Err("not an x86-64 ELF file".into());
    }
    if u16_at(&elf, 16) != EXECUTABLE {
        return Err("not linked at a fixed address".into());
    }
    let entry = u64_at(&elf, 24);
    let (table, entry_size, count) = (u64_at(&elf, 32), u16_at(&elf, 54), u16_at(&elf, 56));

    let mut segments = Vec::new();
    for i in 0..u64::from(count) {
        let mut header = [0; 56];
        input.seek(SeekFrom::Start(table + i * u64::from(entry_size)))?;
        input.read_exact(&mut header)?;
        match u32::from_le_bytes(bytes(&header, 0)) {
            DYNAMIC | INTERPRETER => return Err("needs dynamic linking".into()),
            LOAD => segments.push(Segment {
                offset: u64_at(&header, 8),
                address: u64_at(&header, 16),
                file_size: u64_at(&header, 32),
                memory_size: u64_at(&header, 40),
            }),
            _ => {}
        }
    }
    let none = Segment { offset: 0, address: 0, file_size: 0, memory_size: 0 };
    let (text, data) = match &segments[..] {
        [text] => (text, &none),
        [text, data] => (text, data),
        [] => return Err("no segments".into()),
        _ => return Err("more than two segments".into()),
    };
    if text.address != BASE + HEADER || text.file_size != text.memory_size {
        return Err("text is not where the kernel loads it".into());
    }
    let start = (text.address + text.file_size).next_multiple_of(ALIGN);
    if segments.len() > 1 && data.address != start {
        return Err("data is not where the kernel loads it".into());
    }

    output.write_all(&MAGIC.to_be_bytes())?;
    output.write_all(&size(text.file_size)?)?;
    output.write_all(&size(data.file_size)?)?;
    output.write_all(&size(data.memory_size - data.file_size)?)?;
    output.write_all(&[0; 4])?; // symbols
    output.write_all(&(entry as u32).to_be_bytes())?;
    output.write_all(&[0; 8])?; // line numbers
    output.write_all(&entry.to_be_bytes())?;
    for segment in [text, data] {
        input.seek(SeekFrom::Start(segment.offset))?;
        if io::copy(&mut input.take(segment.file_size), output)? != segment.file_size {
            return Err("input ends early".into());
        }
    }
    output.flush()?;
    Ok(())
}

fn run() -> Result<()> {
    let mut arguments = std::env::args_os().skip(1);
    let (Some(input), Some(output), None) = (arguments.next(), arguments.next(), arguments.next())
    else {
        return Err("usage: elf2aout in out".into());
    };
    convert(&mut File::open(input)?, &mut BufWriter::new(File::create(output)?))
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("elf2aout: {error}");
            ExitCode::FAILURE
        }
    }
}
