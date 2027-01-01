import Kobold.Mobi

/-! The tables in these books: of contents, and of the pieces that the text was cut into. -/

namespace Mobi

structure Entry where
  name : ByteArray
  tags : List (Nat × List Nat)

def Entry.all (e : Entry) (tag : Nat) : List Nat := (e.tags.lookup tag).getD []
def Entry.get? (e : Entry) (tag : Nat) : Option Nat := (e.all tag).head?

structure Index where
  entries : Array Entry := #[]
  /-- Records with the strings that entries point into. -/
  strings : Array ByteArray := #[]

structure Tag where
  tag : Nat
  /-- How many numbers belong together. -/
  values : Nat
  mask : Nat
  /-- Not a tag: the next one is in another byte. -/
  stop : Bool

private def tags? (b : ByteArray) (i : Nat) : Option (Nat × List Tag) := do
  guard (b.has "TAGX" i)
  let length ← b.be32? (i + 4)
  let table ← b.slice? (i + 12) (length - 12)
  let tags := (List.range (table.size / 4)).map fun k =>
    { tag := (table.byte (4 * k)).toNat, values := (table.byte (4 * k + 1)).toNat,
      mask := (table.byte (4 * k + 2)).toNat, stop := table.byte (4 * k + 3) == 1 }
  return (← b.be32? (i + 8), tags)

/-- How many times a number can be halved, and how many of its bits are set. -/
private def shape (mask : Nat) : Nat × Nat :=
  (((List.range 8).find? fun k => mask / 2 ^ k % 2 == 1).getD 0, ((List.range 8).filter fun k => mask / 2 ^ k % 2 == 1).length)

/-- Reads numbers until `n` of them are there, or until `stop`. -/
private def values (b : ByteArray) (stop : Option Nat) : (n i : Nat) → Option (List Nat × Nat)
  | 0, i => if stop.isSome then none else some ([], i)
  | n + 1, i => do
    if let some stop := stop then if i ≥ stop then return ([], i)
    let (v, i) ← b.varint? i
    let (more, i) ← values b stop n i
    return (v :: more, i)

def readEntry (b : ByteArray) (controls : Nat) (tags : List Tag) : Option Entry := do
  guard (b.size > 0)
  let length := (b.byte 0).toNat
  let name ← b.slice? 1 length
  let mut control := 1 + length
  let mut i := control + controls
  guard (i ≤ b.size)
  -- First how much there is of each tag, then all the numbers.
  let mut amounts : List (Nat × Bool × Nat) := []
  for t in tags do
    if t.stop then
      control := control + 1
      continue
    let bits := (b.byte control).toNat &&& t.mask
    if bits == 0 then continue
    let (shift, ones) := shape t.mask
    if bits == t.mask && ones > 1 then
      let (bytes, next) ← b.varint? i
      i := next
      amounts := (t.tag, true, bytes) :: amounts
    else amounts := (t.tag, false, bits / 2 ^ shift * t.values) :: amounts
  let mut found := []
  for (tag, inBytes, n) in amounts.reverse do
    let (v, next) ← if inBytes then values b (some (i + n)) (min n b.size + 1) i else values b none n i
    i := next
    found := (tag, v) :: found
  return { name, tags := found.reverse }

/-- As much as can be read of the table that starts at a record. -/
def Index.read (d : Database) (record : Option Nat) : Index := Id.run do
  let some record := record | return {}
  let some head := d.record? record | return {}
  let some (controls, tags) := (if head.has "INDX" then head.be32? 4 else none).bind (tags? head) | return {}
  let records := (head.be32? 24).getD 0
  let mut index : Index := {}
  for i in [0:min ((head.number? 52).getD 0) d.count] do
    if let some r := d.record? (record + records + 1 + i) then index := { index with strings := index.strings.push r }
  for i in [0:min records d.count] do
    let some b := d.record? (record + 1 + i) | break
    unless b.has "INDX" do break
    let table := (b.be32? 20).getD 0
    let count := (b.be32? 24).getD 0
    for k in [0:min count b.size] do
      let some start := b.be16? (table + 4 + 2 * k) | break
      let stop := if k + 1 < count then (b.be16? (table + 6 + 2 * k)).getD table else table
      if let some e := readEntry (b.extract start stop) controls tags then index := { index with entries := index.entries.push e }
  return index

/-- The string at an offset that an entry gives. -/
def Index.string? (x : Index) (offset : Nat) : Option ByteArray := do
  let r ← x.strings[offset / 65536]?
  let (length, i) ← r.varint? (offset % 65536)
  return r.slice i length

end Mobi
