/-!
What the program needs from an operating system.

To port it, write another module like `Ytunes.Os.Linux` and name it in `Ytunes.Platform`; nothing
else mentions a particular system. The types carry the safety rules: a `Span` cannot reach outside
its buffer, and a read has to return a proof that it is no longer than asked for.
-/

/-- Part of a buffer. -/
structure Span where
  buf : ByteArray
  off : Nat
  len : Nat
  inside : off + len ≤ buf.size

def Span.all (b : ByteArray) : Span := ⟨b, 0, b.size, by omega⟩

/-- What is left after the first `n` bytes. -/
def Span.drop (s : Span) (n : Nat) (h : n ≤ s.len) : Span := ⟨s.buf, s.off + n, s.len - n, by have := s.inside; omega⟩

theorem Span.drop_stop (s : Span) (n : Nat) (h : n ≤ s.len) : (s.drop n h).off + (s.drop n h).len = s.off + s.len := by
  simp only [Span.drop]; omega

/-- A call's result: the kernel returns errors as -1 through libc. -/
def count (r : USize) (limit : Nat) : Option { n : Nat // n ≤ limit } :=
  if h : r.toNat ≤ limit then some ⟨r.toNat, h⟩ else none

/-- An open file, as the system numbers them. -/
structure File where
  id : UInt64

abbrev Bounded (n : Nat) := { b : ByteArray // b.size ≤ n }

/-- An address on the internet. -/
inductive Address
  | v4 (bytes : Vector UInt8 4)
  | v6 (bytes : Vector UInt8 16)

structure Os where
  /-- For messages and for choosing paths. -/
  name : String
  openRead : String → IO File
  /-- Opens an existing file for reading and writing. -/
  openChange : String → IO File
  close : File → IO Unit
  size : File → IO Nat
  /-- Up to `n` bytes at a position. Empty only at the end of the file. -/
  readAt : File → (n at_ : Nat) → IO (Bounded n)
  /-- Writes all of a span at a position. -/
  writeAt : File → Span → (at_ : Nat) → IO Unit
  /-- Waits until a file is on the disk. -/
  flush : File → IO Unit
  /-- Waits until everything on the volume that holds a path is on the disk. -/
  flushVolume : String → IO Unit
  /-- Free and total bytes of the volume that holds a path. -/
  space : String → IO (Nat × Nat)
  /-- Unix time in seconds. -/
  now : IO Nat
  /-- Milliseconds that only ever go forward. -/
  clock : IO Nat
  /-- Connects to a port, giving up on silence after some seconds. -/
  dial : Address → (port : UInt16) → (datagram : Bool) → (seconds : Nat) → IO File
  /-- Sends all of a span. -/
  send : File → Span → IO Unit
  /-- What has arrived, waiting for something if need be. Empty when the other side has closed. -/
  receive : File → (n : Nat) → IO (Bounded n)
  /-- Mounted disks: the device's name and the folder. -/
  disks : IO (List (String × String))
  /-- Disks that are plugged in but not mounted, the largest first. -/
  loose : IO (List String)
  /-- Vendor and product number, like `05ac:1261`, and serial number of the USB device behind a disk. -/
  usb : (device : String) → IO (Option (String × String))
  /-- Mounts a disk where the system likes to. Returns whether that worked. -/
  mount : (device : String) → IO Bool
  /-- Makes a disk safe to unplug. Returns whether that worked. -/
  unmount : (device folder : String) → IO Bool
  /-- Tells an unmounted disk that it can go, which some show on their screen. Returns whether that worked. -/
  eject : (device : String) → IO Bool
  /-- Sends a SCSI command with some data to the device behind a disk. The disk is only opened for reading,
  so this cannot change what is stored on it. Systems tend to allow it for administrators only. -/
  command : (device : String) → (command data : ByteArray) → IO Unit
  /-- Runs this program as administrator after asking for the password, in a window or in the terminal. -/
  asAdmin : (args : Array String) → (window : Bool) → IO Unit
  /-- A path that opens the running program's own file, even if another has taken its place. -/
  self : String
  /-- Shows a web address in the user's browser. -/
  browse : String → IO Unit
  /-- Runs before anything else. -/
  prepare : IO Unit
