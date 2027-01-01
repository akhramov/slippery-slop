//! The little of tar that is needed: files come and go on disks that are archives in the format ustar.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use crate::{about, Result};

const BLOCK: usize = 512;
const FILE: u8 = b'0';
const FOLDER: u8 = b'5';

/// How many bytes are missing to a whole block.
fn padding(size: u64) -> u64 {
    size.wrapping_neg() % BLOCK as u64
}

/// The sum of a header's bytes, in which that of the sum itself counts as spaces.
fn sum(header: &[u8; BLOCK]) -> u64 {
    (0..BLOCK).map(|i| if (148..156).contains(&i) { 32 } else { u64::from(header[i]) }).sum()
}

/// A long name is in two parts, which a slash would join.
fn split(name: &[u8]) -> Option<(&[u8], &[u8])> {
    if name.len() <= 100 {
        return Some((b"", name));
    }
    let slashes = (0..name.len()).filter(|&i| name[i] == b'/');
    slashes.map(|i| (&name[..i], &name[i + 1..])).find(|(first, last)| first.len() <= 155 && last.len() <= 100)
}

/// The owner is root, and has no name.
fn header(name: &[u8], kind: u8, mode: u32, size: u64, time: u64) -> Result<[u8; BLOCK]> {
    let (first, last) = split(name).ok_or_else(|| format!("too long a name: {}", name.escape_ascii()))?;
    if size >> 33 != 0 {
        return Err(format!("over 8 GB: {}", name.escape_ascii()).into());
    }
    let mut header = [0; BLOCK];
    let mut put = |at: usize, bytes: &[u8]| header[at..at + bytes.len()].copy_from_slice(bytes);
    put(0, last);
    put(100, format!("{mode:07o}\0{0:07o}\0{0:07o}\0{size:011o}\0{time:011o}\0", 0).as_bytes());
    put(156, &[kind]);
    put(257, b"ustar\x0000");
    put(345, first);
    let sum = sum(&header);
    header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    Ok(header)
}

fn add_data(archive: &mut impl Write, path: &Path, size: u64) -> Result<()> {
    let copied = io::copy(&mut about(path, File::open(path))?.take(size), archive)?;
    if copied != size {
        return Err(format!("{} changes", path.display()).into());
    }
    io::copy(&mut io::repeat(0).take(padding(size)), archive)?;
    Ok(())
}

/// Adds a program, without the ending .aout, or a folder with all that is in it.
pub fn add(archive: &mut impl Write, path: &Path) -> Result<()> {
    let about_it = about(path, fs::metadata(path))?;
    let path = if path.file_name().is_some() { path } else { &path.canonicalize()? };
    let name = path.file_name().ok_or("the root folder is too much")?.as_bytes();
    if about_it.is_dir() {
        return add_tree(archive, path, name.to_vec());
    }
    let name = name.strip_suffix(b".aout").unwrap_or(name);
    archive.write_all(&header(name, FILE, 0o755, about_it.len(), 0)?)?;
    add_data(archive, path, about_it.len())
}

/// Firefox's own folder has links into its sources, so this follows links. Everybody may read what comes
/// out. Only files and folders are added.
fn add_tree(archive: &mut impl Write, path: &Path, mut name: Vec<u8>) -> Result<()> {
    let about_it = about(path, fs::metadata(path))?;
    let (mode, time) = (about_it.mode() & 0o7777, about_it.mtime().max(0) as u64);
    if about_it.is_file() {
        archive.write_all(&header(&name, FILE, mode | 0o644, about_it.len(), time)?)?;
        return add_data(archive, path, about_it.len());
    }
    if !about_it.is_dir() {
        return Ok(());
    }
    name.push(b'/');
    archive.write_all(&header(&name, FOLDER, mode | 0o755, 0, time)?)?;
    let mut inside = about(path, fs::read_dir(path)?.map(|entry| Ok(entry?.file_name())).collect::<io::Result<Vec<_>>>())?;
    inside.sort();
    for entry in inside {
        add_tree(archive, &path.join(&entry), [&name, entry.as_bytes()].concat())?;
    }
    Ok(())
}

/// A field up to its end or a zero.
fn text(header: &[u8; BLOCK], at: usize, size: usize) -> &[u8] {
    header[at..at + size].split(|byte| *byte == 0).next().unwrap()
}

fn number(header: &[u8; BLOCK], at: usize, size: usize) -> Result<u64> {
    let digits = std::str::from_utf8(text(header, at, size))?.trim();
    Ok(if digits.is_empty() { 0 } else { u64::from_str_radix(digits, 8)? })
}

/// Unpacks an archive from the VM, whose programs are not trusted: nothing may get out of the folder.
pub fn extract(archive: &mut impl Read, to: &Path) -> Result<()> {
    let mut folders = Vec::new();
    let mut header = [0; BLOCK];
    loop {
        archive.read_exact(&mut header)?;
        if header == [0; BLOCK] {
            break;
        }
        if number(&header, 148, 8)? != sum(&header) {
            return Err("what the VM sent is no tar archive".into());
        }
        let mut name = text(&header, 0, 100).to_vec();
        let first = text(&header, 345, 155);
        if header[257..].starts_with(b"ustar\0") && !first.is_empty() {
            name = [first, b"/", &name].concat();
        }
        let is_folder = header[156] == FOLDER || name.ends_with(b"/");
        let name = PathBuf::from(std::ffi::OsString::from_vec(name));
        if name.components().any(|part| !matches!(part, Component::Normal(_) | Component::CurDir)) {
            return Err(format!("the VM sent a file for outside of the folder: {}", name.display()).into());
        }
        let path = to.join(&name);
        let time = UNIX_EPOCH + Duration::from_secs(number(&header, 136, 12)?);
        if is_folder {
            about(&path, fs::create_dir_all(&path))?;
            folders.push((path, time));
            continue;
        }
        if !matches!(header[156], FILE | 0) {
            return Err(format!("the VM sent neither a file nor a folder: {}", name.display()).into());
        }
        if let Some(folder) = path.parent() {
            about(folder, fs::create_dir_all(folder))?;
        }
        let size = number(&header, 124, 12)?;
        let mut file = about(&path, File::create(&path))?;
        if io::copy(&mut archive.take(size), &mut file)? != size {
            return Err("what the VM sent ends early".into());
        }
        io::copy(&mut archive.take(padding(size)), &mut io::sink())?;
        // Only the owner may write, and only what the owner may run can be run.
        let mode = number(&header, 100, 8)? as u32 & 0o755 | 0o600;
        let mode = if mode & 0o100 == 0 { mode & !0o111 } else { mode };
        file.set_permissions(fs::Permissions::from_mode(mode))?;
        file.set_modified(time)?;
    }
    // At last, as they change when something is put in them.
    for (path, time) in folders.iter().rev() {
        File::open(path)?.set_modified(*time)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn folder(name: &str) -> PathBuf {
        let base = std::env::var_os("TEST_TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from);
        let path = base.join(format!("{name}.{}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn ended(mut archive: Vec<u8>) -> Vec<u8> {
        archive.extend([0; 2 * BLOCK]);
        archive
    }

    #[test]
    fn there_and_back() {
        let top = folder("there");
        let long = format!("{}/{}", "d".repeat(90), "f".repeat(90));
        fs::create_dir_all(top.join("in/empty")).unwrap();
        fs::create_dir(top.join("in").join("d".repeat(90))).unwrap();
        fs::write(top.join("in").join(&long), [5; 513]).unwrap();
        fs::write(top.join("in/secret"), "").unwrap();
        fs::set_permissions(top.join("in/secret"), fs::Permissions::from_mode(0o400)).unwrap();
        fs::write(top.join("tool.aout"), [6; 512]).unwrap();
        symlink(top.join("tool.aout"), top.join("in/link")).unwrap();

        let mut archive = Vec::new();
        add(&mut archive, &top.join("in")).unwrap();
        add(&mut archive, &top.join("tool.aout")).unwrap();
        let out = top.join("out");
        extract(&mut &ended(archive)[..], &out).unwrap();

        assert_eq!(fs::read(out.join("in").join(&long)).unwrap(), [5; 513]);
        assert!(out.join("in/empty").is_dir());
        // A link becomes what it leads to.
        assert!(fs::symlink_metadata(out.join("in/link")).unwrap().is_file());
        assert_eq!(fs::read(out.join("in/link")).unwrap(), [6; 512]);
        assert_eq!(fs::read(out.join("tool")).unwrap(), [6; 512]);
        let mode = |path: &str| fs::metadata(out.join(path)).unwrap().mode() & 0o7777;
        assert_eq!((mode("tool"), mode("in/secret")), (0o755, 0o644));
        assert_eq!(fs::metadata(out.join("tool")).unwrap().mtime(), 0);
        fs::remove_dir_all(top).unwrap();
    }

    #[test]
    fn headers() {
        let it = header(b"name", FILE, 0o644, 10, 8).unwrap();
        assert_eq!(&it[..5], b"name\0");
        assert_eq!(&it[100..157], b"0000644\x000000000\x000000000\x0000000000012\x0000000000010\x00006602\0 0");
        assert!(header(&[b'x'; 101], FILE, 0, 0, 0).is_err());
        assert!(header(b"x", FILE, 0, 1 << 33, 0).is_err());
    }

    #[test]
    fn stays_inside() {
        let top = folder("inside");
        for (name, kind) in [("/etc/x", FILE), ("../x", FILE), ("a/../../x", FOLDER), ("link", b'2')] {
            let archive = ended(header(name.as_bytes(), kind, 0o644, 0, 0).unwrap().to_vec());
            assert!(extract(&mut &archive[..], &top).is_err(), "{name}");
        }
        assert!(extract(&mut &[1; 1024][..], &top).is_err());
        assert_eq!(fs::read_dir(&top).unwrap().count(), 0);
        fs::remove_dir_all(top).unwrap();
    }
}
