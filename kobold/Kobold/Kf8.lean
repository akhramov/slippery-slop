import Kobold.Index

/-! The newer format: real XHTML, CSS and SVG, cut into pieces. -/

namespace Kf8

open Mobi

structure Text where
  /-- All files, one after the other. -/
  files : ByteArray
  /-- Where each of them starts and ends. -/
  ranges : Array (Nat × Nat)
  /-- Style sheets and drawings. The first is the text itself. -/
  flows : Array ByteArray
  /-- Where each piece was put, which is how links say where they go. -/
  pieces : Array Nat

private def decimal (b : ByteArray) : Nat :=
  b.foldl (fun v c => if 48 ≤ c && c ≤ 57 then v * 10 + (c - 48).toNat else v) 0

private def readFlows (d : Database) (h : Header) (raw : ByteArray) : Array ByteArray :=
  let read : Option (Array ByteArray) := do
    let t ← d.record? (← h.record? 192)
    guard (t.has "FDST")
    let start ← t.be32? 4
    let count := min (← t.be32? 8) t.size
    -- A wrong one must not change the numbers of the others.
    return (Array.range count).map fun i =>
      raw.extract ((t.be32? (start + 8 * i)).getD 0) ((t.be32? (start + 8 * i + 4)).getD 0)
  match read with
  | some f => if (f.getD 0 .empty).isEmpty then #[raw] else f
  | none => #[raw]

def Text.read (d : Database) (h : Header) (raw : ByteArray) : Text := Id.run do
  let flows := readFlows d h raw
  let main := flows.getD 0 raw
  let skeletons := Index.read d (h.record? 252)
  let fragments := Index.read d (h.record? 248)
  let mut files := ByteArray.emptyWithCapacity main.size
  let mut ranges := #[]
  let mut i := 0
  let mut next := 0
  for s in skeletons.entries do
    let start :: length :: _ := s.all 6 | continue
    let first := files.size
    -- What lies between files belongs to the next one.
    if start + length < i || start + length > main.size then continue
    let mut file := main.extract i (start + length)
    i := start + length
    for k in [next:next + (s.get? 1).getD 0] do
      let some f := fragments.entries[k]? | break
      let length := (f.all 6)[1]?.getD 0
      let position := min (decimal f.name - first) file.size
      file := file.extract 0 position ++ main.slice i length ++ file.extract position file.size
      i := i + length
    next := next + (s.get? 1).getD 0
    files := files ++ file
    ranges := ranges.push (first, files.size)
  -- Never leave out text, even if the tables are damaged.
  if main.findIf (· > 32) i < main.size then
    ranges := ranges.push (files.size, files.size + (main.size - i))
    files := files ++ main.extract i main.size
  return { files, ranges, flows, pieces := fragments.entries.map (decimal ·.name) }

/-- Where a piece starts, and how far after that. -/
def Text.position? (t : Text) (piece offset : Nat) : Option Nat := do
  let p := (← t.pieces[piece]?) + offset
  if p ≤ t.files.size then some p else none

/-- The place that a link like `kindle:pos:fid:0001:off:0000000000` goes to. -/
def Text.link? (t : Text) (url : String) : Option Nat := do
  let ["kindle", "pos", "fid", piece, "off", offset] := url.splitOn ":" | none
  t.position? (← base32? piece) (← base32? offset)

end Kf8
