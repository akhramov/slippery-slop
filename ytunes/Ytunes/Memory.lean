import Ytunes.Scan

/-!
Lending Lean's buffers to code outside of Lean. This is trusted, not proved: where Lean keeps the
bytes of an array, and that a buffer from `fresh` is shared with nobody.
-/

namespace Memory

/-- An array's bytes follow a header of 24 bytes. -/
@[noinline] private unsafe def addressImpl (b : ByteArray) : BaseIO USize := pure (ptrAddrUnsafe b + 24)
@[implemented_by addressImpl] opaque address (b : ByteArray) : BaseIO USize

/-- Uses `b`, so that it is still there when the call before this returns. -/
@[noinline] private unsafe def keepImpl (b : ByteArray) : BaseIO Unit := do if ptrAddrUnsafe b == 0 then pure ()
@[implemented_by keepImpl] opaque keep (b : ByteArray) : BaseIO Unit

/-- A new buffer that nothing else refers to, for the kernel to write in. -/
@[noinline] def fresh (n : Nat) : BaseIO { b : ByteArray // b.size = n } :=
  pure (Scan.zeros n)

/-- Text as C wants it. One with a zero inside would mean something else, so it is refused. -/
def cString (s : String) : IO ByteArray := do
  if s.any (· == '\x00') then throw (IO.userError s!"There is a stray zero in {s}")
  return s.toUTF8.push 0

end Memory
