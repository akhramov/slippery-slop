import Leanleet.Scan

/-!
The C of Lean's own library and of the runtime, in one file with an index, so that the few functions
that a solution needs are found in it without reading all of it.

The file is the number of entries, the entries in the order of their hashes, and then the C. An entry is
the hash of a name, where its declaration is, how long that is, and what it is.
-/

namespace Leanleet

structure Library where
  data : ByteArray
  count : Nat

private def entrySize := 24

private def put (out : ByteArray) (v : UInt64) (bytes : Nat) : ByteArray :=
  (List.range bytes).foldl (fun o i => o.push (v >>> (8 * i).toUInt64).toUInt8) out

private def get (d : ByteArray) (i bytes : Nat) : UInt64 :=
  (List.range bytes).foldl (fun v k => v ||| ((d.get! (i + k)).toUInt64 <<< (8 * k).toUInt64)) 0

/-- What is found under a name. `start` is for the variables that a module sets when it starts. -/
inductive Entry where
  | decl (kind : Kind) (hasValue : Bool) (slice : Slice)
  | start
  deriving Inhabited

private def code : Entry → UInt64
  | .decl .function .. => 0
  | .decl .global false _ => 1
  | .decl .global true _ => 2
  | .decl .type .. => 3
  | .start => 4

/-- The declarations of a file of C by name, and the variables that are set at the start. -/
def entries (data : ByteArray) : Array (String × Entry) := Id.run do
  let mut out := #[]
  for d in scan data do
    let slice : Slice := { data, start := d.start, stop := d.stop }
    for name in d.names do
      if (name.splitOn "initialize_").length > 1 && d.kind == .function then
        for x in startValues slice do out := out.push (x, .start)
      else
        out := out.push (name, .decl d.kind d.hasValue slice)
  return out

/-- Files that come first are preferred. -/
def writeLibrary (out : System.FilePath) (files : List System.FilePath) : IO Unit := do
  let mut blob := ByteArray.emptyWithCapacity (64 <<< 20)
  let mut index : Array (UInt64 × UInt64 × UInt64 × UInt64) := #[]
  for file in files do
    let data ← IO.FS.readBinFile file
    for (name, e) in entries data do
      match e with
      | .start => index := index.push (hash name, blob.size.toUInt64, 0, code e)
      | .decl _ _ s =>
        index := index.push (hash name, blob.size.toUInt64, (s.stop - s.start).toUInt64, code e)
        blob := s.data.copySlice s.start blob blob.size (s.stop - s.start)
  let sorted := index.mergeSort fun a b => a.1 < b.1 || (a.1 == b.1 && a.2.1 <= b.2.1)
  let mut head := put (ByteArray.emptyWithCapacity (8 + entrySize * sorted.size)) sorted.size.toUInt64 8
  for (h, start, size, kind) in sorted do
    head := put (put (put (put head h 8) start 8) size 4) kind 4
  IO.FS.withFile out .write fun f => do
    f.write head
    f.write blob

def readLibrary (path : System.FilePath) : IO Library := do
  let data ← IO.FS.readBinFile path
  return { data, count := (get data 0 8).toNat }

/-- All that is under a name. -/
partial def Library.find (l : Library) (name : String) : List Entry :=
  let h := hash name
  let at' (i : Nat) := 8 + entrySize * i
  let rec search (lo hi : Nat) : Nat :=
    if lo >= hi then lo
    else
      let mid := (lo + hi) / 2
      if get l.data (at' mid) 8 < h then search (mid + 1) hi else search lo mid
  let rec collect (i : Nat) : List Entry :=
    if i >= l.count || get l.data (at' i) 8 != h then []
    else
      let start := at' l.count + (get l.data (at' i + 8) 8).toNat
      let slice : Slice := { data := l.data, start, stop := start + (get l.data (at' i + 16) 4).toNat }
      let entry := match get l.data (at' i + 20) 4 with
        | 0 => .decl .function false slice
        | 1 => .decl .global false slice
        | 2 => .decl .global true slice
        | 3 => .decl .type false slice
        | _ => .start
      entry :: collect (i + 1)
  collect (search 0 l.count)

end Leanleet
