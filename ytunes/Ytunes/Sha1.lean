import Ytunes.Scan

/-! SHA-1 and HMAC-SHA1, which sign the iPod's database. -/

namespace Sha1

structure State where
  a : UInt32 := 0x67452301
  b : UInt32 := 0xefcdab89
  c : UInt32 := 0x98badcfe
  d : UInt32 := 0x10325476
  e : UInt32 := 0xc3d2e1f0

@[inline] private def rol (x : UInt32) (n : UInt32) : UInt32 := (x <<< n) ||| (x >>> (32 - n))

/-- How three of the words are mixed when `n` more steps follow this one. -/
@[inline] private def mix (n : Nat) (b c d : UInt32) : UInt32 :=
  if n ≥ 15 then (d ^^^ (b &&& (c ^^^ d))) + 0x5a827999 else if n ≥ 10 then (b ^^^ c ^^^ d) + 0x6ed9eba1
  else if n ≥ 5 then ((b &&& c) ||| (d &&& (b ||| c))) + 0x8f1bbcdc else (b ^^^ c ^^^ d) + 0xca62c1d6

/-- Rounds in steps of four, `n` of them still to come. The next 16 words are arguments, so there is
no table of 80, and nothing in here can be out of range. -/
private def rounds (s : State) (n : Nat) (a b c d e w0 w1 w2 w3 w4 w5 w6 w7 w8 w9 w10 w11 w12 w13 w14 w15 : UInt32) : State :=
  match n with
  | 0 => { a := s.a + a, b := s.b + b, c := s.c + c, d := s.d + d, e := s.e + e }
  | n + 1 =>
    let e := rol a 5 + mix n b c d + e + w0
    let b := rol b 30
    let d := rol e 5 + mix n a b c + d + w1
    let a := rol a 30
    let c := rol d 5 + mix n e a b + c + w2
    let e := rol e 30
    let b := rol c 5 + mix n d e a + b + w3
    let d := rol d 30
    let v0 := rol (w13 ^^^ w8 ^^^ w2 ^^^ w0) 1
    let v1 := rol (w14 ^^^ w9 ^^^ w3 ^^^ w1) 1
    let v2 := rol (w15 ^^^ w10 ^^^ w4 ^^^ w2) 1
    let v3 := rol (v0 ^^^ w11 ^^^ w5 ^^^ w3) 1
    rounds s n b c d e a w4 w5 w6 w7 w8 w9 w10 w11 w12 w13 w14 w15 v0 v1 v2 v3

/-- All whole blocks from `o` on. One check for each covers its 64 bytes. -/
private def blocks (m : ByteArray) (o : Nat) (s : State) : State :=
  if h : o + 64 ≤ m.usize.toNat then
    let w (i : Nat) (hi : i < 16) : UInt32 := Scan.wordBE m (o + 4 * i) (by omega)
    blocks m (o + 64) (rounds s 20 s.a s.b s.c s.d s.e (w 0 (by decide)) (w 1 (by decide)) (w 2 (by decide)) (w 3 (by decide)) (w 4 (by decide))
      (w 5 (by decide)) (w 6 (by decide)) (w 7 (by decide)) (w 8 (by decide)) (w 9 (by decide)) (w 10 (by decide)) (w 11 (by decide))
      (w 12 (by decide)) (w 13 (by decide)) (w 14 (by decide)) (w 15 (by decide)))
  else s
termination_by m.usize.toNat - o
decreasing_by omega

/-- Hashes `m`, continuing from `s` after `before` bytes (a multiple of 64). -/
private def finish (s : State) (before : Nat) (m : ByteArray) : ByteArray := Id.run do
  let mut s := blocks m 0 s
  let whole := m.size / 64
  let mut tail := (m.extract (64 * whole) m.size).push 0x80
  while tail.size % 64 != 56 do tail := tail.push 0
  let bits := (before + m.size) * 8
  for i in [0:8] do tail := tail.push (bits >>> (56 - 8 * i)).toUInt8
  s := blocks tail 0 s
  let mut out := ByteArray.empty
  for v in [s.a, s.b, s.c, s.d, s.e] do
    for n in [24, 16, 8, 0] do out := out.push (v >>> n).toUInt8
  return out

def hash (m : ByteArray) : ByteArray := finish {} 0 m

/-- `key` must have at most 64 bytes. -/
def hmac (key m : ByteArray) : ByteArray :=
  let pad (x : UInt8) : ByteArray := ⟨(Array.range 64).map fun i => (if i < key.size then key.get! i else 0) ^^^ x⟩
  let start (x : UInt8) := blocks (pad x) 0 {}
  finish (start 0x5c) 64 (finish (start 0x36) 64 m)

end Sha1
