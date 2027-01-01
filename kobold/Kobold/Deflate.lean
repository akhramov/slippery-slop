import Kobold.Bytes

/-! Deflate, as in zip files and in the fonts of Kindle books. -/

namespace Deflate

/-- The shortest length for each symbol from 257 on, and how many more bits say how much longer it is. -/
private def lengths : Array (Nat × Nat) := #[
  (3, 0), (4, 0), (5, 0), (6, 0), (7, 0), (8, 0), (9, 0), (10, 0), (11, 1), (13, 1), (15, 1), (17, 1),
  (19, 2), (23, 2), (27, 2), (31, 2), (35, 3), (43, 3), (51, 3), (59, 3), (67, 4), (83, 4), (99, 4),
  (115, 4), (131, 5), (163, 5), (195, 5), (227, 5), (258, 0)]

private def distances : Array (Nat × Nat) := #[
  (1, 0), (2, 0), (3, 0), (4, 0), (5, 1), (7, 1), (9, 2), (13, 2), (17, 3), (25, 3), (33, 4), (49, 4),
  (65, 5), (97, 5), (129, 6), (193, 6), (257, 7), (385, 7), (513, 8), (769, 8), (1025, 9), (1537, 9),
  (2049, 10), (3073, 10), (4097, 11), (6145, 11), (8193, 12), (12289, 12), (16385, 13), (24577, 13)]

/-- Bits are collected from the lowest one up. -/
private structure Writer where
  out : ByteArray
  bits : UInt64 := 0
  count : UInt64 := 0

private def Writer.add (w : Writer) (value count : Nat) : Writer :=
  flush 4 { w with bits := w.bits ||| value.toUInt64 <<< w.count, count := w.count + count.toUInt64 }
where
  flush : Nat → Writer → Writer
    | 0, w => w
    | n + 1, w =>
      if w.count < 8 then w
      else flush n { out := w.out.push w.bits.toUInt8, bits := w.bits >>> 8, count := w.count - 8 }

private def reversed (code count : Nat) : Nat := go count code 0
where
  go : Nat → Nat → Nat → Nat
    | 0, _, r => r
    | n + 1, c, r => go n (c / 2) (r * 2 + c % 2)

/-- The fixed codes, with their first bit lowest, and their lengths. -/
private def fixed : Array (Nat × Nat) := (Array.range 288).map fun s =>
  if s < 144 then (reversed (0x30 + s) 8, 8)
  else if s < 256 then (reversed (0x190 + s - 144) 9, 9)
  else if s < 280 then (reversed (s - 256) 7, 7)
  else (reversed (0xc0 + s - 280) 8, 8)

private def Writer.symbol (w : Writer) (s : Nat) : Writer := let (code, count) := fixed.getD s (0, 0); w.add code count

/-- For each value, the last entry of a table that is not above it. -/
private def buckets (table : Array (Nat × Nat)) (n : Nat) : Array Nat := Id.run do
  let mut found := Array.emptyWithCapacity n
  let mut k := 0
  for v in [0:n] do
    if let some (next, _) := table[k + 1]? then if next ≤ v then k := k + 1
    found := found.push k
  return found

private def lengthBuckets := buckets lengths 259
private def nearBuckets := buckets distances 32769

private def window : Nat := 32768

/-- How many bytes from `i` and `j` are the same, at most `n`. -/
private def same (b : ByteArray) (i j : Nat) : (n : Nat) → (k : Nat) → Nat
  | 0, k => k
  | n + 1, k => if h : i + k < b.size ∧ j + k < b.size then if b[i + k] == b[j + k] then same b i j n (k + 1) else k else k

/-- Uses the fixed codes: text comes out somewhat larger than it could be, with little work. -/
def deflate (b : ByteArray) : ByteArray := Id.run do
  let mut w : Writer := { out := ByteArray.emptyWithCapacity (b.size / 2 + 16) }
  w := w.add 3 3
  -- Where three bytes were seen last, and for each place where its bytes were before. One too high: zero is nowhere.
  let mut heads := Array.replicate window 0
  let mut before := Array.replicate window 0
  let mut i := 0
  let mut known := 0
  for _ in [0:b.size] do
    if i ≥ b.size then break
    let mut best := 0
    let mut distance := 0
    if i + 3 ≤ b.size then
      let mut candidate := heads.getD (hash b i) 0
      for _ in [0:12] do
        if candidate == 0 || i - (candidate - 1) ≥ window then break
        let from_ := candidate - 1
        let n := same b from_ i 258 0
        if n > best then
          best := n
          distance := i - from_
        if best == 258 then break
        candidate := before.getD (from_ % window) 0
    let step := if best ≥ 3 then best else 1
    if best ≥ 3 then
      let s := lengthBuckets.getD best 0
      let (base, extra) := lengths.getD s (0, 0)
      w := (w.symbol (257 + s)).add (best - base) extra
      let s := nearBuckets.getD distance 0
      let (base, extra) := distances.getD s (0, 0)
      w := (w.add (reversed s 5) 5).add (distance - base) extra
    else
      w := w.symbol (b.byte i).toNat
    i := i + step
    for j in [known:i] do
      let h := hash b j
      before := before.setIfInBounds (j % window) (heads.getD h 0)
      heads := heads.setIfInBounds h (j + 1)
    known := i
  return ((w.symbol 256).add 0 7).out
where
  hash (b : ByteArray) (i : Nat) : Nat :=
    let n := (b.byte i).toUInt32 ||| (b.byte (i + 1)).toUInt32 <<< 8 ||| (b.byte (i + 2)).toUInt32 <<< 16
    ((n * 0x9e3779b1) >>> 17).toNat

/-! ### Reading -/

/-- Symbols in the order of their codes, and how many have each length. -/
private structure Codes where
  counts : Array Nat
  symbols : Array Nat

private def Codes.new (lengths : Array Nat) : Codes := Id.run do
  let mut counts := #[]
  let mut symbols := #[]
  for length in [1:16] do
    let before := symbols.size
    for h : s in [0:lengths.size] do if lengths[s]'(Membership.get_elem_helper h rfl) == length then symbols := symbols.push s
    counts := counts.push (symbols.size - before)
  return { counts, symbols }

private def bit? (b : ByteArray) (i : Nat) : Option Nat :=
  if h : i / 8 < b.size then some ((b[i / 8] >>> (i % 8).toUInt8) &&& 1).toNat else none

private abbrev Read := StateT Nat Option

private def bits (b : ByteArray) (n : Nat) : Read Nat := do
  let mut v := 0
  let i ← get
  for k in [0:n] do v := v + (← bit? b (i + k)) * 2 ^ k
  set (i + n)
  return v

private def symbol (b : ByteArray) (c : Codes) : Read Nat := do
  let mut code := 0
  let mut first := 0
  let mut index := 0
  let mut i ← get
  for count in c.counts do
    code := code * 2 + (← bit? b i)
    i := i + 1
    first := first * 2
    if code < first + count then
      set i
      return ← c.symbols[index + code - first]?
    index := index + count
    first := first + count
  failure

private def dynamic (b : ByteArray) : Read (Codes × Codes) := do
  let literals := (← bits b 5) + 257
  let all := literals + (← bits b 5) + 1
  let count := (← bits b 4) + 4
  let mut small := Array.replicate 19 0
  for i in [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15].take count do
    small := small.setIfInBounds i (← bits b 3)
  let codes := Codes.new small
  let mut found : Array Nat := #[]
  for _ in [0:all] do
    if found.size ≥ all then break
    let s ← symbol b codes
    if s < 16 then found := found.push s
    else if s == 16 then found := found ++ Array.replicate (3 + (← bits b 2)) (← found.back?)
    else if s == 17 then found := found ++ Array.replicate (3 + (← bits b 3)) 0
    else found := found ++ Array.replicate (11 + (← bits b 7)) 0
  guard (found.size == all)
  return (Codes.new (found.extract 0 literals), Codes.new (found.extract literals all))

private def fixedCodes : Codes × Codes :=
  (Codes.new (fixed.map (·.2)), Codes.new (Array.replicate 30 5))

private def blocks (b : ByteArray) (most : Nat) : Read ByteArray := do
  let mut out := ByteArray.empty
  for _ in [0:b.size * 8] do
    let last ← bits b 1
    let kind ← bits b 2
    if kind == 0 then
      let start := ((← get) + 7) / 8
      let n := (b.byte start).toNat + (b.byte (start + 1)).toNat * 256
      out := out ++ (← b.slice? (start + 4) n)
      guard (out.size ≤ most)
      set ((start + 4 + n) * 8)
    else
      guard (kind != 3)
      let (literals, far) ← if kind == 1 then pure fixedCodes else dynamic b
      for _ in [0:most + 1] do
        let s ← symbol b literals
        if s < 256 then out := out.push s.toUInt8
        else if s == 256 then break
        else
          let (base, extra) ← lengths[s - 257]?
          let n := base + (← bits b extra)
          let (base, extra) ← distances[← symbol b far]?
          let distance := base + (← bits b extra)
          guard (distance ≤ out.size)
          for _ in [0:n] do out := out.push (out.byte (out.size - distance))
        guard (out.size ≤ most)
    if last == 1 then return out
  failure

/-- At most `most` bytes; nothing if the data is damaged or has more. -/
def inflate? (b : ByteArray) (most : Nat) : Option ByteArray := (blocks b most).run' 0

end Deflate
