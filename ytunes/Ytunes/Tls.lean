import Ytunes.Memory
import Ytunes.Os

/-!
Secure connections with OpenSSL, which comes with Lean's toolchain and is called directly. It works
the same on every system.

Trusted: OpenSSL itself, and that the declarations below match its manual.
-/

namespace Tls

open Memory

-- Pointers are numbers here; none is ever looked behind. Functions without a result are declared to
-- return a number too, which is ignored: a `Unit` would make Lean take leftovers for an object.
@[extern "TLS_client_method"] private opaque methodRaw (u : Unit) : USize
@[extern "SSL_CTX_new"] private opaque newContextRaw (method : USize) : USize
@[extern "SSL_CTX_ctrl"] private opaque controlContextRaw (c : USize) (cmd : UInt32) (n p : USize) : USize
@[extern "SSL_CTX_set_options"] private opaque optionsRaw (c : USize) (o : UInt64) : UInt64
@[extern "SSL_CTX_load_verify_locations"] private opaque rootsRaw (c file dir : USize) : UInt32
@[extern "SSL_CTX_set_verify"] private opaque verifyRaw (c : USize) (mode : UInt32) (callback : USize) : USize
@[extern "SSL_CTX_free"] private opaque freeContextRaw (c : USize) : USize
@[extern "SSL_new"] private opaque newRaw (c : USize) : USize
@[extern "SSL_ctrl"] private opaque controlRaw (s : USize) (cmd : UInt32) (n p : USize) : USize
@[extern "SSL_set1_host"] private opaque hostRaw (s name : USize) : UInt32
@[extern "SSL_set_fd"] private opaque socketRaw (s : USize) (fd : UInt32) : UInt32
@[extern "SSL_connect"] private opaque connectRaw (s : USize) : UInt32
@[extern "SSL_get_verify_result"] private opaque resultRaw (s : USize) : USize
@[extern "SSL_read"] private opaque readRaw (s buf : USize) (n : UInt32) : UInt32
@[extern "SSL_write"] private opaque writeRaw (s buf : USize) (n : UInt32) : UInt32
@[extern "SSL_get_error"] private opaque errorRaw (s : USize) (r : UInt32) : UInt32
@[extern "SSL_free"] private opaque freeRaw (s : USize) : USize

/-- Makes a call happen where it stands, not earlier, later or only once. -/
@[noinline] private def act {α : Type} (f : Unit → α) : BaseIO α := do
  let v := f ()
  return v

structure Session where
  private mk ::
  private context : USize
  private ssl : USize

def Session.free (s : Session) : IO Unit := do
  if s.ssl != 0 then discard (act fun _ => freeRaw s.ssl)
  discard (act fun _ => freeContextRaw s.context)

private def reason : Nat → String
  | 0 => ": the connection broke" -- nothing was wrong with the certificate, if one came at all
  | 9 => ": its certificate is not valid yet"
  | 10 => ": its certificate has expired"
  | 18 | 19 => ": it vouches for itself"
  | 20 | 21 => ": nobody this system trusts vouches for it"
  | 62 => ": its certificate belongs to another site"
  | n => s!": its certificate was refused (reason {n})"

private def fail {α : Type} (s : String) : IO α := throw (IO.userError s)

private def configure (context : USize) (roots : String) : IO Unit := do
  let file ← cString roots
  let a ← address file
  let trusted ← act fun _ => rootsRaw context a 0
  keep file
  if trusted != 1 then fail "Cannot read the system's certificates"
  discard (act fun _ => verifyRaw context 1 0)
  let oldest ← act fun _ => controlContextRaw context 123 0x303 0 -- TLS 1.2
  if oldest != 1 then fail "Cannot set up a secure connection"
  discard (act fun _ => controlContextRaw context 33 0x14 0) -- retry by itself, free idle buffers
  -- Many servers hang up without the closing message; lengths are checked by HTTP.
  discard (act fun _ => optionsRaw context 0x80)

private def handshake (ssl : USize) (socket : File) (host : String) : IO Unit := do
  let name ← cString host
  let a ← address name
  let named ← act fun _ => controlRaw ssl 55 0 a
  let checked ← act fun _ => hostRaw ssl a
  let tied ← act fun _ => socketRaw ssl socket.id.toUInt32
  keep name
  if named != 1 || checked != 1 || tied != 1 then fail "Cannot set up a secure connection"
  let r ← act fun _ => connectRaw ssl
  if r != 1 then fail s!"No secure connection to {host}{reason (← act fun _ => resultRaw ssl).toNat}"

/-- Secures a connection. The certificate has to be valid for `host` and signed by one of `roots`. -/
def start (socket : File) (host roots : String) : IO Session := do
  let method ← act methodRaw
  let context ← act fun _ => newContextRaw method
  if context == 0 then fail "Cannot set up a secure connection"
  if let .error e := ← (configure context roots).toBaseIO then
    discard (act fun _ => freeContextRaw context)
    throw e
  let s : Session := ⟨context, ← act fun _ => newRaw context⟩
  let r ← (if s.ssl == 0 then fail "Cannot set up a secure connection" else handshake s.ssl socket host).toBaseIO
  if let .error e := r then
    s.free
    throw e
  return s

/-- Each round has less to send than the one before, so it ends. -/
def Session.send (s : Session) (d : Span) : IO Unit := do
  if d.len = 0 then return
  let a ← address d.buf
  let n := min d.len 1048576
  let r ← act fun _ => writeRaw s.ssl (a + d.off.toUSize) n.toUInt32
  keep d.buf
  if h : 0 < r.toNat ∧ r.toNat ≤ d.len then s.send (d.drop r.toNat h.2)
  else throw (IO.userError "The connection broke")
termination_by d.len
decreasing_by simp only [Span.drop]; omega

/-- What has arrived, never more than asked for. -/
def Session.receive (s : Session) (n : Nat) : IO (Bounded n) := do
  let ⟨b, hb⟩ ← fresh n
  let a ← address b
  let r ← act fun _ => readRaw s.ssl a (min n 1048576).toUInt32
  keep b
  if h : 0 < r.toNat ∧ r.toNat ≤ n then return ⟨b.extract 0 r.toNat, by simp [ByteArray.size_extract]; omega⟩
  if (← act fun _ => errorRaw s.ssl r) == 6 then return ⟨.empty, by simp⟩ -- closed properly
  throw (IO.userError "The connection broke")

end Tls
