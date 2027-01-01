//! QEMU and its temporary folder, both of which are gone when this program ends, whatever ends it.

use std::env;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, FileExt};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{exit, id, Child, Command};
use std::ptr::null_mut;
use std::sync::{Mutex, MutexGuard, Once, PoisonError};
use std::thread;

use crate::guest::{pause, Guest};
use crate::{arguments, Arguments, Result};

/// glibc's.
type Signals = [u64; 16];

extern "C" {
    fn kill(process: i32, signal: i32) -> i32;
    fn prctl(option: i32, value: usize) -> i32;
    fn pthread_sigmask(how: i32, signals: *const Signals, old: *mut Signals) -> i32;
    fn signal(signal: i32, handler: usize) -> usize;
    fn sigwait(signals: *const Signals, signal: *mut i32) -> i32;
}

const INTERRUPT: i32 = 2;
const TERMINATE: i32 = 15;
const DEFAULT: usize = 0;
const IGNORE: usize = 1;
const BLOCK: i32 = 0;
const SET: i32 = 2;
const PARENT_DEATH_SIGNAL: i32 = 1;

/// What has to be cleaned up.
struct Held {
    folder: PathBuf,
    qemu: Option<Child>,
    audio: Option<PathBuf>,
}

static HELD: Mutex<Option<Held>> = Mutex::new(None);

fn held() -> MutexGuard<'static, Option<Held>> {
    HELD.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Held {
    fn stop(&mut self) {
        let Some(mut qemu) = self.qemu.take() else { return };
        // SAFETY: The process is ours and has not been waited for, so the number is still its own.
        unsafe { kill(qemu.id() as i32, TERMINATE) };
        for _ in 0..200 {
            if !matches!(qemu.try_wait(), Ok(None)) {
                break;
            }
            pause(50);
        }
        let _ = qemu.kill();
        let _ = qemu.wait();
        if let Some(Err(error)) = self.audio.take().filter(|audio| audio.exists()).map(|audio| finish_audio(&audio)) {
            eprintln!("vm: the sound: {error}");
        }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.stop();
        let _ = fs::remove_dir_all(&self.folder);
    }
}

/// QEMU leaves the two lengths out.
fn finish_audio(path: &Path) -> io::Result<()> {
    let file = OpenOptions::new().write(true).open(path)?;
    let size = file.metadata()?.len();
    for (at, before) in [(4, 8), (40, 44)] {
        file.write_all_at(&(size.saturating_sub(before) as u32).to_le_bytes(), at)?;
    }
    Ok(())
}

/// Lets a thread wait for the signals that interrupt a program, so that it can clean up.
fn watch_signals() {
    let mut signals = [0; 16];
    for number in [INTERRUPT, TERMINATE] {
        // SAFETY: No function of ours is installed.
        unsafe {
            // Who starts this in the background may want it to go on.
            if signal(number, DEFAULT) == IGNORE {
                signal(number, IGNORE);
                continue;
            }
        }
        signals[0] |= 1 << (number - 1);
    }
    if signals[0] == 0 {
        return;
    }
    // SAFETY: The set is as large as glibc's.
    unsafe { pthread_sigmask(BLOCK, &signals, null_mut()) };
    thread::spawn(move || {
        let mut number = 0;
        // SAFETY: Both are valid, and all threads block these signals.
        unsafe { sigwait(&signals, &mut number) };
        // This is kept locked, so that the program does not go on to complain that the VM is gone.
        let mut held = held();
        drop(held.take());
        exit(128 + number);
    });
}

/// The VM. There is one at a time.
pub struct Machine {
    pub folder: PathBuf,
}

impl Drop for Machine {
    fn drop(&mut self) {
        drop(held().take());
    }
}

impl Machine {
    /// Makes the folder. This has to come before other threads.
    pub fn new() -> Result<Self> {
        static ONCE: Once = Once::new();
        ONCE.call_once(watch_signals);
        let mut held = held();
        if held.is_some() {
            return Err("a VM runs already".into());
        }
        let folder = temporary_folder()?;
        *held = Some(Held { folder: folder.clone(), qemu: None, audio: None });
        Ok(Self { folder })
    }

    pub fn start(&self, options: Vec<String>, audio: Option<&String>) -> Result<()> {
        let mut command = Command::new("qemu-system-x86_64");
        // For changes to the image. It is /var/tmp otherwise, which Bazel's sandbox cannot write to.
        command.args(options).env("TMPDIR", &self.folder);
        // SAFETY: These only make system calls.
        unsafe {
            command.pre_exec(|| {
                prctl(PARENT_DEATH_SIGNAL, TERMINATE as usize);
                pthread_sigmask(SET, &[0; 16], null_mut());
                Ok(())
            })
        };
        let mut held = held();
        let held = held.as_mut().ok_or("the VM is gone")?;
        held.qemu = Some(command.spawn().map_err(|error| format!("qemu-system-x86_64: {error}"))?);
        held.audio = audio.map(PathBuf::from);
        Ok(())
    }

    fn runs(&self) -> bool {
        held().as_mut().and_then(|held| held.qemu.as_mut()).is_some_and(|qemu| matches!(qemu.try_wait(), Ok(None)))
    }

    /// Connects to one of QEMU's sockets, which take a moment to appear.
    pub fn connect(&self, name: &str) -> Result<UnixStream> {
        let path = self.folder.join(name);
        for _ in 0..600 {
            if let Ok(line) = UnixStream::connect(&path) {
                return Ok(line);
            }
            if !self.runs() {
                return Err("QEMU did not start".into());
            }
            pause(50);
        }
        Err(format!("QEMU did not make {}", path.display()).into())
    }

    /// Waits until the user closes it.
    pub fn wait(&self) {
        while self.runs() {
            pause(100);
        }
    }

    pub fn stop(&self) {
        if let Some(held) = held().as_mut() {
            held.stop();
        }
    }
}

fn temporary_folder() -> Result<PathBuf> {
    // The path of a socket has to be under 108 bytes.
    let base = Some(env::temp_dir()).filter(|base| base.as_os_str().len() < 70).unwrap_or("/tmp".into());
    for count in 0.. {
        let folder = base.join(format!("vm.{}.{count}", id()));
        match DirBuilder::new().mode(0o700).create(&folder) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            made => return crate::about(&folder, made).map(|()| folder),
        }
    }
    unreachable!()
}

/// The image takes the hardware's clock to be on Central European time.
pub fn clock() -> Result<String> {
    let mut date = Command::new("date");
    let date = date.arg("+%Y-%m-%dT%H:%M:%S").env("TZ", "CET-1CEST,M3.5.0,M10.5.0/3").output();
    let date = date.map_err(|error| format!("date: {error}"))?;
    Ok(String::from_utf8(date.stdout)?.trim().into())
}

/// Where on the PCI bus the keyboard is that takes the user's keys while 9front starts.
const SLOT: u32 = 30;

/// What QEMU is given.
pub fn options(a: &Arguments, image: &Path, folder: &Path, clock: &str) -> Vec<String> {
    let (image, folder) = (image.display(), folder.display());
    let mut display = "VGA,id=screen,vgamem_mb=64".to_string();
    if a.size != arguments::SIZE {
        display += &format!(",romfile={folder}/vgabios.bin");
    }
    let screen = match (a.show, a.full_screen) {
        (false, _) => "none",
        (true, false) => "gtk,grab-on-hover=on,zoom-to-fit=on",
        (true, true) => "gtk,grab-on-hover=on,zoom-to-fit=on,full-screen=on",
    };
    let mut options: Vec<String> = ["-enable-kvm", "-cpu", "host", "-smp", "4"].map(String::from).into();
    let mut add = |option: &str, value: &str| options.extend([option.into(), value.into()]);
    add("-m", &a.memory);
    add("-display", screen);
    add("-device", &display);
    add("-rtc", &format!("base={clock}"));
    add("-nic", if a.net { "user,model=virtio-net-pci" } else { "none" });
    add("-drive", &format!("file={image},if=virtio,snapshot=on"));
    add("-drive", &format!("file={folder}/files.img,if=virtio,format=raw,readonly=on"));
    add("-drive", &format!("file={folder}/fetched.img,if=virtio,format=raw"));
    for (option, name) in [("-serial", "serial"), ("-serial", "shell"), ("-monitor", "monitor")] {
        add(option, &format!("unix:{folder}/{name},server=on,wait=off"));
    }
    if a.show {
        add("-device", &format!("virtio-keyboard-pci,id=early,display=screen,addr={SLOT:#x}"));
    }
    if a.show || a.audio.is_some() {
        let to = a.audio.as_ref().map_or("pa,id=sound".into(), |file| format!("wav,id=sound,path={file}"));
        add("-audiodev", &to);
        add("-device", "ich9-intel-hda");
        add("-device", "hda-output,audiodev=sound");
    }
    options
}

impl Guest {
    /// Lets the user type. What is typed on the screen goes to the keyboard that belongs to it, which
    /// 9front has no driver for, and only without that to the usual one. The monitor's sendkey uses the
    /// usual one always. To take a device out 9front would have to agree, so this answers QEMU for it.
    pub fn give_keyboard(&mut self) -> io::Result<()> {
        self.monitor.send(&format!("device_del early\no /w 0xae10 0\no /w 0xae08 {:#x}\n", 1u32 << SLOT))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given(words: &[&str]) -> String {
        let words = ["i"].iter().chain(words).map(|word| word.to_string()).collect();
        let a = Arguments::parse(words).unwrap();
        options(&a, Path::new("/i"), Path::new("/t"), "now").join(" ")
    }

    const DISKS: &str = "-drive file=/i,if=virtio,snapshot=on -drive file=/t/files.img,if=virtio,format=raw,readonly=on \
        -drive file=/t/fetched.img,if=virtio,format=raw -serial unix:/t/serial,server=on,wait=off \
        -serial unix:/t/shell,server=on,wait=off -monitor unix:/t/monitor,server=on,wait=off";

    #[test]
    fn hidden() {
        let start = "-enable-kvm -cpu host -smp 4 -m 4G -display none -device VGA,id=screen,vgamem_mb=64 -rtc base=now";
        assert_eq!(given(&[]), format!("{start} -nic none {DISKS}"));
        assert_eq!(given(&["--full-screen"]), given(&[]));
        let sound = "-audiodev wav,id=sound,path=a.wav -device ich9-intel-hda -device hda-output,audiodev=sound";
        assert_eq!(given(&["--audio", "a.wav"]), format!("{start} -nic none {DISKS} {sound}"));
    }

    #[test]
    fn shown() {
        let all = given(&["--show", "--net", "--full-screen", "--size", "1280x800", "--memory", "2G"]);
        let start = "-enable-kvm -cpu host -smp 4 -m 2G -display gtk,grab-on-hover=on,zoom-to-fit=on,full-screen=on \
            -device VGA,id=screen,vgamem_mb=64,romfile=/t/vgabios.bin -rtc base=now -nic user,model=virtio-net-pci";
        let end = "-device virtio-keyboard-pci,id=early,display=screen,addr=0x1e \
            -audiodev pa,id=sound -device ich9-intel-hda -device hda-output,audiodev=sound";
        assert_eq!(all, format!("{start} {DISKS} {end}"));
        assert!(!given(&["--show"]).contains("full-screen") && !given(&["--show"]).contains("romfile"));
    }

    #[test]
    fn audio_lengths() {
        let folder = temporary_folder().unwrap();
        let path = folder.join("a.wav");
        fs::write(&path, [0; 100]).unwrap();
        finish_audio(&path).unwrap();
        let file = fs::read(&path).unwrap();
        assert_eq!((&file[4..8], &file[40..44]), (&92u32.to_le_bytes()[..], &56u32.to_le_bytes()[..]));
        assert_eq!(file.len(), 100);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn berlin() {
        assert_eq!(clock().unwrap().len(), "2027-01-01T12:00:00".len());
    }
}
