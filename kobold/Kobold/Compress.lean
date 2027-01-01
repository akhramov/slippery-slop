import Kobold.Bytes

/-! The two ways in which the text of these books is compressed. -/

namespace Compress

/-- More than any record of text holds. Damaged ones could go on for very long. -/
def largest : Nat := 2 ^ 20

/-- PalmDOC: copies of what came shortly before. Each round reads at least a byte, so there are never more
rounds than bytes. -/
def palmdoc (b : ByteArray) : ByteArray := Id.run do
  let mut out := ByteArray.emptyWithCapacity 4096
  let mut i := 0
  for _ in [0:b.size] do
    if i ≥ b.size then break
    let c := b.byte i
    i := i + 1
    if 1 ≤ c && c ≤ 8 then
      out := out ++ b.slice i c.toNat
      i := i + c.toNat
    else if c < 0x80 then
      out := out.push c
    else if c < 0xc0 then
      let pair := c.toNat * 256 + (b.byte i).toNat
      i := i + 1
      let distance := pair / 8 % 2048
      if 0 < distance && distance ≤ out.size then
        for _ in [0:pair % 8 + 3] do
          out := out.push (out.byte (out.size - distance))
    else
      out := (out.push 32).push (c ^^^ 0x80)
  return out

/-- HUFF/CDIC: Huffman codes for phrases, which can be made of codes themselves. -/
structure Huffman where
  /-- By the first eight bits: length of the code, whether that is certain, and its largest code. -/
  quick : Array (Nat × Bool × UInt64)
  /-- By length: the smallest and the largest code, moved to the top of 32 bits. -/
  limits : Array (UInt64 × UInt64)
  /-- What each stands for, and whether that is text already. -/
  phrases : Array (ByteArray × Bool)

/-- The largest code of a length, followed by ones. -/
private def filled (code length : Nat) : UInt64 := (((code + 1) * 2 ^ (32 - length) - 1) % 2 ^ 32).toUInt64

/-- From the HUFF record and the CDIC records after it. -/
def Huffman.read? (records : List ByteArray) : Option Huffman := do
  let huff :: dictionaries := records | none
  guard (huff.has "HUFF")
  let first ← huff.be32? 8
  let second ← huff.be32? 12
  let quick ← (Array.range 256).mapM fun i => do
    let entry ← huff.be32? (first + 4 * i)
    let length := entry % 32
    guard (length != 0)
    return (length, entry / 128 % 2 == 1, filled (entry / 256) length)
  let limits ← (Array.range 32).mapM fun i => do
    let low ← huff.be32? (second + 8 * i)
    let high ← huff.be32? (second + 8 * i + 4)
    return ((low * 2 ^ (31 - i) % 2 ^ 32).toUInt64, filled high (i + 1))
  let mut phrases := #[]
  for r in dictionaries do
    guard (r.has "CDIC")
    let count := min ((← r.be32? 8) - phrases.size) (2 ^ min (← r.be32? 12) 16)
    for i in [0:count] do
      let start := 16 + (← r.be16? (16 + 2 * i))
      let length ← r.be16? start
      phrases := phrases.push (← r.slice? (start + 2) (length % 0x8000), decide (length ≥ 0x8000))
  return { quick, limits := #[(0, 0xffffffff)] ++ limits, phrases }

/-- Phrases inside phrases go as deep as `depth`; one that contains itself is damage. -/
def Huffman.unpack (h : Huffman) (depth : Nat) (b out : ByteArray) : Option ByteArray :=
  match depth with
  | 0 => none
  | depth + 1 => do
    let stop := b.size * 8
    let mut out := out
    let mut at_ := 0
    for _ in [0:stop] do
      if at_ ≥ stop then break
      let mut window : UInt64 := 0
      for k in [0:5] do window := window <<< 8 ||| (b.byte (at_ / 8 + k)).toUInt64
      let code := (window >>> (8 - at_ % 8).toUInt64) &&& 0xffffffff
      let (length, certain, top) ← h.quick[(code >>> 24).toNat]?
      let mut length := length
      let mut top := top
      unless certain do
        for _ in [length:33] do
          if code ≥ (← h.limits[length]?).1 then break
          length := length + 1
        top := (← h.limits[length]?).2
      at_ := at_ + length
      if at_ > stop then break
      let index := ((top - code) &&& 0xffffffff) >>> (32 - length).toUInt64
      let (phrase, plain) ← h.phrases[index.toNat]?
      if plain then out := out ++ phrase else out ← h.unpack depth phrase out
      guard (out.size ≤ largest)
    return out

end Compress
