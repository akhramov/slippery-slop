import Kobold.Bytes

/-!
Linux, by system calls made from Lean without any C: on the reader, which has a 32-bit ARM processor, and
on x86-64 for trying things out.

What has to be trusted is in the first section: that `syscall` does what its manual says, where Lean keeps
the bytes of an array, and that the numbers below are right.
-/

namespace Os

/-! ### Trusted -/

@[extern "syscall"] private opaque syscallRaw (n a b c d e f : USize) : USize
@[noinline] private def syscall (n : USize) (a b c d e f : USize := 0) : BaseIO USize := pure (syscallRaw n a b c d e f)

private def small : Bool := System.Platform.numBits == 32
private def nr (arm x86 : USize) : USize := if small then arm else x86

private def nrRead := nr 3 0
private def nrWrite := nr 4 1
private def nrOpen := nr 5 2
private def nrClose := nr 6 3
private def nrSeek := nr 19 8
private def nrSync := nr 118 74
private def nrSocket := nr 281 41
private def nrBind := nr 282 49
private def nrConnect := nr 283 42
private def nrListen := nr 284 50
private def nrAccept := nr 285 43
private def nrSend := nr 290 44
private def nrReceive := nr 292 45
private def nrSetOption := nr 294 54

/-- An array's bytes follow a header of 24 bytes, or of 16 where pointers are short. -/
@[noinline] private unsafe def addressImpl (b : ByteArray) : BaseIO USize := pure (ptrAddrUnsafe b + if small then 16 else 24)
@[implemented_by addressImpl] private opaque address (b : ByteArray) : BaseIO USize

/-- Uses `b`, so that it is still there when the call before this returns. -/
@[noinline] private unsafe def keepImpl (b : ByteArray) : BaseIO Unit := do if ptrAddrUnsafe b == 0 then pure ()
@[implemented_by keepImpl] private opaque keep (b : ByteArray) : BaseIO Unit

/-- A new buffer that nothing else refers to, for the kernel to write in. -/
@[noinline] private def fresh (n : Nat) : BaseIO { b : ByteArray // b.size = n } :=
  pure ⟨⟨Array.replicate n 0⟩, by simp [ByteArray.size]⟩

/-! ### Checked -/

/-- A call's result: the kernel returns errors as -1 through libc. -/
private def count (r : USize) (limit : Nat) : Option { n : Nat // n ≤ limit } :=
  if h : r.toNat ≤ limit then some ⟨r.toNat, h⟩ else none

structure File where
  private id : USize

private def file? (r : USize) : Option File := if r.toNat ≤ 0x7fffffff then some ⟨r⟩ else none

def close (f : File) : BaseIO Unit := discard (syscall nrClose f.id)

/-- Opens a file to read it, or nothing. -/
private def open? (path : String) (flags : USize := 0) : BaseIO (Option File) := do
  if path.contains '\x00' then return none
  let name := path.toUTF8.push 0
  -- It closes by itself in programs that are started from here.
  let r ← syscall nrOpen (← address name) (0x80000 ||| flags)
  keep name
  return file? r

/-- What a call has put into a buffer of `n` bytes, or nothing if it failed. -/
private def fill (n : Nat) (call : USize → BaseIO USize) : BaseIO (Option ByteArray) := do
  let ⟨b, _⟩ ← fresh n
  let r ← call (← address b)
  keep b
  return (count r n).map fun k => b.extract 0 k

/-- Up to `n` bytes of a file from `at_`: of books, usually just the description or a picture is needed. -/
def readPart (path : String) (at_ n : Nat) : BaseIO (Option ByteArray) := do
  let some f ← open? path | return none
  let moved ← syscall nrSeek f.id at_.toUSize 0
  let mut found := ByteArray.empty
  let mut good := moved.toNat == at_
  for _ in [0:n] do
    if !good || found.size ≥ n then break
    match ← fill (min (n - found.size) 65536) (syscall nrRead f.id · (min (n - found.size) 65536).toUSize) with
    | none => good := false
    | some b => if b.isEmpty then break else found := found ++ b
  close f
  return if good then some found else none

/-- Waits until a file or folder is on the disk. -/
def flush (path : String) : BaseIO Unit := do
  if let some f ← open? path then
    discard (syscall nrSync f.id)
    close f

/-- `struct sockaddr_in` for this computer only: others cannot reach what listens there. -/
private def here (port : UInt16) : ByteArray :=
  ((ByteArray.empty.le 2 2).push (port >>> 8).toUInt8 |>.push port.toUInt8 |>.push 127 |>.push 0 |>.push 0 |>.push 1).le 8 0

private def socket : BaseIO (Option File) := return file? (← syscall nrSocket 2 (1 ||| 0x80000))

private def option (f : File) (which : USize) (value : ByteArray) : BaseIO Unit := do
  discard (syscall nrSetOption f.id 1 which (← address value) value.size.toUSize)
  keep value

/-- Gives up waiting after some seconds. -/
private def patience (f : File) (seconds : Nat) : BaseIO Unit := do
  let word := if small then 4 else 8
  for which in [20, 21] do option f which ((ByteArray.empty.le word seconds).le word 0)

private def reach (f : File) (number : USize) (port : UInt16) : BaseIO Bool := do
  let to := here port
  let r ← syscall number f.id (← address to) to.size.toUSize
  keep to
  return r == 0

/-- Whether something listens on a port of this computer. -/
def answers (port : UInt16) : BaseIO Bool := do
  let some f ← socket | return false
  let good ← reach f nrConnect port
  close f
  return good

/-- Listens on a port, for connections from this computer. -/
def listen (port : UInt16) (idle : Nat) : BaseIO (Option File) := do
  let some f ← socket | return none
  option f 2 (ByteArray.empty.le 4 1)
  patience f idle
  if ← reach f nrBind port then
    if (← syscall nrListen f.id 16) == 0 then return some f
  close f
  return none

/-- The next connection, or nothing if none came for as long as `listen` was told. -/
def accept (f : File) : BaseIO (Option File) := do
  let some c := file? (← syscall nrAccept f.id) | return none
  patience c 5
  return some c

def receive (f : File) (n : Nat) : BaseIO (Option ByteArray) := fill n (syscall nrReceive f.id · n.toUSize)

/-- Sends everything, unless the other side goes away. Each round has less to send than the one before. -/
def send (f : File) (b : ByteArray) (i : Nat := 0) : BaseIO Unit := do
  if i < b.size then
    let r ← syscall nrSend f.id ((← address b) + i.toUSize) (b.size - i).toUSize 0x4000
    keep b
    if let some ⟨k + 1, _⟩ := count r (b.size - i) then send f b (i + (k + 1))
termination_by b.size - i

end Os
