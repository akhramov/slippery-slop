import Ytunes.Bytes
import Ytunes.Memory
import Ytunes.Os

/-!
Linux on x86-64, by system calls made from Lean without any C.

What has to be trusted rather than proved is in the first section: that `syscall` does what its
manual says, and that the numbers and layouts below are right.
-/

namespace Linux

open Memory

/-! ### Trusted -/

@[extern "syscall"] private opaque syscallRaw (n a b c d e f : USize) : USize
@[noinline] private def syscall (n : USize) (a b c d e f : USize := 0) : BaseIO USize := pure (syscallRaw n a b c d e f)

/-- Numbers of system calls; other processors have other ones. -/
private def nrOpen : USize := 2
private def nrClose : USize := 3
private def nrSeek : USize := 8
private def nrReadAt : USize := 17
private def nrWriteAt : USize := 18
private def nrControl : USize := 16
private def nrFsync : USize := 74
private def nrStatfs : USize := 137
private def nrSocket : USize := 41
private def nrConnect : USize := 42
private def nrSend : USize := 44
private def nrReceive : USize := 45
private def nrSetOption : USize := 54
private def nrExec : USize := 59
private def nrSignalAction : USize := 13
private def nrClock : USize := 228
private def nrSyncfs : USize := 306

private def CLOEXEC : USize := 0x80000

/-! ### Checked -/

private def bytes (l : List UInt8) : ByteArray := ⟨l.toArray⟩
private def bad {α : Type} (what path : String) : IO α := throw (IO.userError s!"Cannot {what} {path}")

private def openWith (flags : USize) (path : String) : IO File := do
  let c ← cString path
  let r ← syscall nrOpen (← address c) (flags ||| CLOEXEC)
  keep c
  match count r 0x7fffffff with
  | some ⟨n, _⟩ => return ⟨n.toUInt64⟩
  | none => bad "open" path

private def fd (f : File) : USize := f.id.toUSize
private def close (f : File) : IO Unit := discard (syscall nrClose (fd f))

private def size (f : File) : IO Nat := do
  match count (← syscall nrSeek (fd f) 0 2) (2 ^ 62) with
  | some ⟨n, _⟩ => return n
  | none => throw (IO.userError "Cannot find out a file's size")

private def readAt (f : File) (n at_ : Nat) : IO (Bounded n) := do
  let ⟨b, hb⟩ ← fresh n
  let r ← syscall nrReadAt (fd f) (← address b) n.toUSize at_.toUSize
  keep b
  match count r n with
  | some ⟨k, _⟩ => return ⟨b.extract 0 k, by simp [ByteArray.size_extract]; omega⟩
  | none => throw (IO.userError "Cannot read the file")

/-- Each round has less to write than the one before, so it ends. -/
private def writeAt (f : File) (s : Span) (at_ : Nat) : IO Unit := do
  if s.len = 0 then return
  let r ← syscall nrWriteAt (fd f) ((← address s.buf) + s.off.toUSize) s.len.toUSize at_.toUSize
  keep s.buf
  match count r s.len with
  | some ⟨k + 1, h⟩ => writeAt f (s.drop (k + 1) h) (at_ + k + 1)
  | _ => throw (IO.userError "Cannot write the file. Is the disk full?")
termination_by s.len
decreasing_by simp only [Span.drop]; omega

private def flush (f : File) : IO Unit := do
  unless (← syscall nrFsync (fd f)) == 0 do throw (IO.userError "Cannot write the file to the disk")

private def flushVolume (path : String) : IO Unit := do
  let f ← openWith 0 path
  let r ← syscall nrSyncfs (fd f)
  close f
  unless r == 0 do bad "write everything to" path

/-- The 8-byte number at `o`. -/
private def word (b : ByteArray) (o : Nat) : Nat := Bytes.ofLe (b.extract o (o + 8)).toList

private def space (path : String) : IO (Nat × Nat) := do
  let c ← cString path
  let ⟨b, _⟩ ← fresh 120
  let r ← syscall nrStatfs (← address c) (← address b)
  keep c; keep b
  unless r == 0 do bad "find out the free space of" path
  let block := word b 72
  return (word b 32 * block, word b 16 * block)

private def time (which : USize) : IO (Nat × Nat) := do
  let ⟨b, _⟩ ← fresh 16
  discard (syscall nrClock which (← address b))
  keep b
  return (word b 0, word b 8)

/-! ### Network -/

/-- `struct sockaddr_in` or `sockaddr_in6`, with the port in network order. -/
def socketAddress (ip : Address) (port : UInt16) : List UInt8 :=
  let port := [(port >>> 8).toUInt8, port.toUInt8]
  match ip with
  | .v4 b => Bytes.le 2 2 ++ port ++ b.toArray.toList ++ Bytes.le 8 0
  | .v6 b => Bytes.le 2 10 ++ port ++ Bytes.le 4 0 ++ b.toArray.toList ++ Bytes.le 4 0

theorem length_socketAddress (ip : Address) (port : UInt16) :
    (socketAddress ip port).length = match ip with | .v4 _ => 16 | .v6 _ => 28 := by
  cases ip <;> simp [socketAddress]

private def dial (ip : Address) (port : UInt16) (datagram : Bool) (seconds : Nat) : IO File := do
  let family : USize := match ip with | .v4 _ => 2 | .v6 _ => 10
  let some ⟨n, _⟩ := count (← syscall nrSocket family ((if datagram then 2 else 1) ||| CLOEXEC)) 0x7fffffff
    | throw (IO.userError "Cannot open a socket")
  let f : File := ⟨n.toUInt64⟩
  let limit := bytes (Bytes.le 8 seconds ++ Bytes.le 8 0)
  for option in [20, 21] do discard (syscall nrSetOption (fd f) 1 option (← address limit) 16)
  keep limit
  let to := bytes (socketAddress ip port)
  let r ← syscall nrConnect (fd f) (← address to) to.size.toUSize
  keep to
  if r == 0 then return f
  close f
  throw (IO.userError "Cannot connect")

/-- Each round has less to send than the one before, so it ends. -/
private def send (f : File) (s : Span) : IO Unit := do
  if s.len = 0 then return
  let r ← syscall nrSend (fd f) ((← address s.buf) + s.off.toUSize) s.len.toUSize 0x4000
  keep s.buf
  match count r s.len with
  | some ⟨k + 1, h⟩ => send f (s.drop (k + 1) h)
  | _ => throw (IO.userError "The connection broke")
termination_by s.len
decreasing_by simp only [Span.drop]; omega

private def receive (f : File) (n : Nat) : IO (Bounded n) := do
  let ⟨b, hb⟩ ← fresh n
  let r ← syscall nrReceive (fd f) (← address b) n.toUSize
  keep b
  match count r n with
  | some ⟨k, _⟩ => return ⟨b.extract 0 k, by simp [ByteArray.size_extract]; omega⟩
  | none => throw (IO.userError "The server stopped answering")

/-! ### For the Wayland window -/

def connectLocal (path : String) : IO File := do
  let some ⟨n, _⟩ := count (← syscall nrSocket 1 (1 ||| CLOEXEC)) 0x7fffffff | throw (IO.userError "Cannot open a socket")
  let f : File := ⟨n.toUInt64⟩
  let to := bytes (Bytes.le 2 1) ++ (← cString path)
  let r ← syscall nrConnect (fd f) (← address to) to.size.toUSize
  keep to
  if r == 0 then return f
  close f
  throw (IO.userError s!"Cannot reach a Wayland compositor at {path}")

/-- Memory that can be shared by passing it on like a file. -/
def sharedMemory (size : Nat) : IO File := do
  let name ← cString "ytunes"
  let r ← syscall 319 (← address name) 1
  keep name
  let some ⟨n, _⟩ := count r 0x7fffffff | throw (IO.userError "There is no memory for the window")
  let f : File := ⟨n.toUInt64⟩
  if (← syscall 77 (fd f) size.toUSize) == 0 then return f
  close f
  throw (IO.userError "There is no memory for the window")

/-- Sends bytes over a socket together with a file. -/
def sendWith (socket : File) (data : ByteArray) (file : File) : IO Unit := do
  let control := bytes (Bytes.passFd file.id.toNat)
  let iov := bytes (Bytes.iovec (← address data).toNat data.size)
  let msg := bytes (Bytes.msghdr (← address iov).toNat (← address control).toNat control.size)
  let r ← syscall 46 (fd socket) (← address msg) 0x4000
  keep data; keep control; keep iov; keep msg
  match count r data.size with
  | some ⟨k, h⟩ => send socket ((Span.all data).drop k h)
  | none => throw (IO.userError "The connection to the compositor broke")

/-- What has arrived, without waiting, and the files that came with it. -/
def receiveWith (socket : File) (n : Nat) : IO (ByteArray × Array File) := do
  let ⟨data, _⟩ ← fresh n
  let ⟨control, _⟩ ← fresh 256
  let iov := bytes (Bytes.iovec (← address data).toNat n)
  let msg := bytes (Bytes.msghdr (← address iov).toNat (← address control).toNat control.size)
  let r ← syscall 47 (fd socket) (← address msg) 0x40000040
  keep data; keep control; keep iov; keep msg
  let some ⟨k, _⟩ := count r n | return (.empty, #[])
  if k == 0 then throw (IO.userError "The compositor closed the connection")
  let mut files := #[]
  let mut at_ := 0
  let stop := min (word msg 40) control.size
  while at_ + 16 < stop do
    let len := word control at_
    if len < 16 then break
    for i in [0:(min len (stop - at_) - 16) / 4] do
      files := files.push ⟨(Bytes.ofLe (control.extract (at_ + 16 + 4 * i) (at_ + 20 + 4 * i)).toList).toUInt64⟩
    at_ := at_ + (len + 7) / 8 * 8
  return (data.extract 0 k, files)

/-- An array of `struct pollfd`: the file, the events of interest and room for what happened. -/
def pollTable (files : List (File × Nat)) : List UInt8 :=
  files.flatMap fun (f, e) => Bytes.le 4 f.id.toNat ++ Bytes.le 4 (e % 65536)

/-- The kernel is told `files.length` entries, and gets room for exactly as many. -/
theorem length_pollTable (files : List (File × Nat)) : (pollTable files).length = 8 * files.length := by
  induction files with
  | nil => rfl
  | cons a r ih =>
    simp only [pollTable, List.flatMap_cons, List.length_append, Bytes.length_le, List.length_cons] at *
    omega

/-- Waits until one of the files has news, given with the events of interest. No time means forever. -/
def poll (files : List (File × Nat)) (ms : Option Nat) : IO (List Bool) := do
  let table := bytes (pollTable files)
  let r ← syscall 7 (← address table) files.length.toUSize (match ms with | some n => (min n 0x7fffffff).toUSize | none => 0 - 1)
  keep table
  let happened := (count r files.length).isSome
  return (List.range files.length).map fun i => happened && (table.get! (8 * i + 6) != 0 || table.get! (8 * i + 7) != 0)

/-- `struct sockaddr_nl`: any address, and the group that the kernel tells about devices. -/
def deviceNewsAddress : List UInt8 := Bytes.le 2 16 ++ Bytes.le 2 0 ++ Bytes.le 4 0 ++ Bytes.le 4 1

theorem length_deviceNewsAddress : deviceNewsAddress.length = 12 := by simp [deviceNewsAddress]

/-- A socket on which the kernel tells what is plugged in and out. -/
def deviceNews : IO File := do
  let some ⟨n, _⟩ := count (← syscall nrSocket 16 (3 ||| CLOEXEC) 15) 0x7fffffff | throw (IO.userError "Cannot hear about devices")
  let f : File := ⟨n.toUInt64⟩
  let a := bytes deviceNewsAddress
  let r ← syscall 49 (fd f) (← address a) a.size.toUSize
  keep a
  if r == 0 then return f
  close f
  throw (IO.userError "Cannot hear about devices")

def pipe : IO (File × File) := do
  let ⟨b, _⟩ ← fresh 8
  let r ← syscall 293 (← address b) CLOEXEC
  keep b
  if r != 0 then throw (IO.userError "Cannot create a pipe")
  let one (o : Nat) : File := ⟨(Bytes.ofLe (b.extract o (o + 4)).toList).toUInt64⟩
  return (one 0, one 4)

/-- What a pipe holds, waiting for something if need be; empty at the end. -/
def readPipe (f : File) (n : Nat) : IO ByteArray := do
  let ⟨b, _⟩ ← fresh n
  let r ← syscall 0 (fd f) (← address b) n.toUSize
  keep b
  return b.extract 0 (((count r n).map (·.1)).getD 0)

def writePipe (f : File) (b : ByteArray) : IO Unit := do
  discard (syscall 1 (fd f) (← address b) b.size.toUSize)
  keep b

/-! ### Disks and other programs -/

/-- Folders with spaces are written with octal escapes. -/
def unescape (s : String) : String :=
  let rec go : List Char → ByteArray → ByteArray
    | '\\' :: a :: b :: c :: r, o => go r (o.push ((a.toNat - 48) * 64 + (b.toNat - 48) * 8 + (c.toNat - 48)).toUInt8)
    | c :: r, o => go r (o ++ (String.singleton c).toUTF8)
    | [], o => o
  (String.fromUTF8? (go s.toList .empty)).getD s

private def disks : IO (List (String × String)) := do
  let table := (String.fromUTF8? (← IO.FS.readBinFile "/proc/self/mounts")).getD ""
  return (table.splitOn "\n").filterMap fun l => match l.splitOn " " with
    | dev :: dir :: _ => if dev.startsWith "/dev/" then some (dev, unescape dir) else none
    | _ => none

private def loose : IO (List String) := do
  let mounted := (← disks).map (·.1)
  let mut found : Array (Nat × String) := #[]
  for e in ← System.FilePath.readDir "/sys/class/block" do
    let dev := s!"/dev/{e.fileName}"
    if !mounted.contains dev && (← (e.path / "partition").pathExists) then
      let size ← try IO.FS.readFile (e.path / "size") catch _ => pure ""
      found := found.push (size.trimAscii.toString.toNat?.getD 0, dev)
  return ((found.qsort fun a b => a.1 > b.1).map (·.2)).toList

private partial def usb (device : String) : IO (Option (String × String)) := do
  try
    -- The nearest parent with these attributes is the USB device.
    let rec up (d : System.FilePath) : IO (Option (String × String)) := do
      let read (name : String) : IO String := return (← IO.FS.readFile (d / name)).trimAscii.toString
      if ← (d / "idProduct").pathExists then return some (s!"{← read "idVendor"}:{← read "idProduct"}", ← (try read "serial" catch _ => pure ""))
      match d.parent with
      | some p => if p == d then return none else up p
      | none => return none
    up (← IO.FS.realPath s!"/sys/class/block/{((device : System.FilePath).fileName).getD ""}")
  catch _ => return none

private def run (cmd : String) (args : Array String) : IO Bool := do
  try
    let c ← IO.Process.spawn { cmd, args, stdin := .null, stdout := .null, stderr := .null }
    return (← c.wait) == 0
  catch _ => return false

private def mount (device : String) : IO Bool := run "udisksctl" #["mount", "-b", device]

private def unmount (device folder : String) : IO Bool := do
  if ← run "udisksctl" #["unmount", "-b", device] then return true
  run "umount" #[folder]

/-- Asks udisks over D-Bus, as `udisksctl` cannot do this and the disk itself is only open to root. -/
private def eject (device : String) : IO Bool := do
  let call (object method : String) (args : Array String) : IO (Option String) := do
    try
      let o ← IO.Process.output { cmd := "gdbus", args := #["call", "--system", "--dest", "org.freedesktop.UDisks2",
        "--object-path", object, "--method", method] ++ args }
      return if o.exitCode == 0 then some o.stdout else none
    catch _ => return none
  let name := (device.splitOn "/").getLast?.getD ""
  let some answer ← call s!"/org/freedesktop/UDisks2/block_devices/{name}" "org.freedesktop.DBus.Properties.Get"
    #["org.freedesktop.UDisks2.Block", "Drive"] | return false
  -- The answer looks like `(<objectpath '/org/freedesktop/UDisks2/drives/Some_disk'>,)`.
  let some drive := (answer.splitOn "'")[1]? | return false
  return (← call drive "org.freedesktop.UDisks2.Drive.Eject" #["{}"]).isSome

/-- `struct sg_io_hdr` for sending data: no room for error details, and ten seconds to answer. -/
def scsiHeader (command commandLen data dataLen : Nat) : List UInt8 :=
  Bytes.le 4 0x53 ++ Bytes.le 4 0xfffffffe ++ Bytes.le 1 commandLen ++ Bytes.le 3 0 ++ Bytes.le 4 dataLen ++
    Bytes.le 8 data ++ Bytes.le 8 command ++ Bytes.le 8 0 ++ Bytes.le 4 10000 ++ Bytes.le 44 0

theorem length_scsiHeader (c n d m : Nat) : (scsiHeader c n d m).length = 88 := by simp [scsiHeader]

private def command (device : String) (command data : ByteArray) : IO Unit := do
  -- For reading, and without waiting for the disk.
  let f ← openWith 0x800 device
  let header := bytes (scsiHeader (← address command).toNat command.size (← address data).toNat data.size)
  let r ← syscall nrControl (fd f) 0x2285 (← address header)
  keep command; keep data; keep header
  close f
  unless r == 0 do throw (IO.userError s!"Linux did not pass the command on to {device}")
  -- The lowest bit of `info` tells of any error.
  unless header.get! 80 &&& 1 == 0 do throw (IO.userError s!"{device} refused the command")

/-- `sudo` does the asking and the checking. It runs this program again (see `Main.lean`) to show the
window, whose answer goes straight to `sudo`. -/
private def asAdmin (args : Array String) (window : Bool) : IO Unit := do
  let program := (← IO.appPath).toString
  let o ← try IO.Process.output { cmd := "sudo", args := (if window then #["-A"] else #[]) ++ #["--", program] ++ args
                                  env := if window then #[("SUDO_ASKPASS", some program), ("YTUNES_ASK", some "1")] else #[] }
    catch _ => throw (IO.userError "sudo is not installed")
  if o.exitCode != 0 then
    throw (IO.userError (((o.stderr.splitOn "\n").filter (· != "")).getLast?.getD "sudo failed"))

/-! ### Starting -/

/-- Lean's allocator takes a 4 MB huge page unless told otherwise, and only looks at the environment
before the program begins. So the program starts itself once more with the right one. -/
private def prepare : IO Unit := do
  -- A closed connection is an error to report, not a reason to die: ignore SIGPIPE.
  let ignore := bytes (Bytes.le 8 1 ++ Bytes.le 24 0)
  discard (syscall nrSignalAction 13 (← address ignore) 0 8)
  keep ignore
  if (← IO.getEnv "MIMALLOC_ALLOW_THP").isSome then return
  let program ← cString (← IO.appPath).toString
  let mut parts : Array ByteArray := #[]
  let mut pointers : List (List UInt8) := []
  let mut starts : Array Nat := #[]
  for (path, more) in [("/proc/self/cmdline", ""), ("/proc/self/environ", "MIMALLOC_ALLOW_THP=0\x00MIMALLOC_ARENA_EAGER_COMMIT=0\x00MIMALLOC_PURGE_DELAY=0\x00")] do
    let block := (← IO.FS.readBinFile path) ++ more.toUTF8
    let base := (← address block).toNat
    starts := starts.push pointers.length
    let mut begins := true
    for i in [0:block.size] do
      if begins then pointers := Bytes.le 8 (base + i) :: pointers
      begins := block.get! i == 0
    pointers := Bytes.le 8 0 :: pointers
    parts := parts.push block
  let table := bytes pointers.reverse.flatten
  let at_ ← address table
  discard (syscall nrExec (← address program) (at_ + (8 * starts[0]!).toUSize) (at_ + (8 * starts[1]!).toUSize))
  -- Only reached when that failed; the program works all the same, with more memory.
  keep program; keep table
  for p in parts do keep p

def os : Os := {
  name := "Linux", openRead := openWith 0, openChange := openWith 2, close, size, readAt, writeAt, flush, flushVolume, space, dial, send, receive, prepare, disks, loose, usb, mount, unmount, eject, command, asAdmin
  self := "/proc/self/exe"
  browse := fun address => discard (run "xdg-open" #[address])
  now := return (← time 0).1
  clock := do let (s, ns) ← time 1; return s * 1000 + ns / 1000000 }

end Linux
