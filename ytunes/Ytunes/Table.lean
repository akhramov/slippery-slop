import Std.Data.HashMap
import Ytunes.Scan
import Ytunes.Sys

/-!
Tab-separated files. A row is addressed by the offset of its line, and its first column is a tick
mark. Marks are read from and written to the file itself, so the window and a running job always
agree on them.
-/

structure Table where
  path : String := ""
  data : ByteArray := .empty
  rows : Array UInt32 := #[]
  /-- The last line has an end, so nothing that reads a line has to watch for the end of the file. -/
  closed : Scan.Closed data := by exact Scan.closed_empty

namespace Table

/-- Where the lines start. -/
private def starts (b : ByteArray) (closed : Scan.Closed b) (out : Array UInt32) (i : USize) (h : i.toNat < b.size) : Array UInt32 :=
  let e := Scan.lineEnd b closed i h
  let out := out.push i.toUInt32
  if more : i < e.1 + 1 ∧ (e.1 + 1).toNat < b.size then starts b closed out (e.1 + 1) more.2 else out
termination_by b.size - i.toNat
decreasing_by
  have := USize.lt_iff_toNat_lt.mp more.1
  have _ := more.2
  change b.size - (e.1 + 1).toNat < b.size - i.toNat
  omega

/-- A missing file is an empty table. -/
def openFile (path : String) : IO Table := do
  let data := (← Sys.read? path).getD .empty
  let data := if data.isEmpty || data.get! (data.size - 1) == 10 then data else data.push 10
  if closed : data.size < 2 ^ 32 ∧ ∀ h : 0 < data.size, data[data.size - 1] = 10 then
    return { path, data, closed, rows := if h : 0 < data.size then starts data closed #[] 0 (by simpa using h) else #[] }
  throw (IO.userError s!"{path} is too large")

/-- Replaces a table's file with these rows. -/
def save (path : String) (rows : Array String) : IO Unit :=
  Sys.writeAtomic path (rows.foldl (fun b r => (b ++ r.toUTF8).push 10) .empty)

/-- Where a column of a row starts; the end of the line if the row has fewer. -/
private def column (t : Table) (row : UInt32) (n : Nat) (h : row.toUSize.toNat < t.data.size) : Scan.Place t.data :=
  Scan.skip t.data t.closed n.toUSize row.toUSize h

def line (t : Table) (row : UInt32) : String :=
  if h : row.toUSize.toNat < t.data.size then Sys.utf8 (t.data.extract row.toNat (Scan.lineEnd t.data t.closed _ h).1.toNat) else ""

def field (t : Table) (row : UInt32) (n : Nat) : String :=
  if h : row.toUSize.toNat < t.data.size then
    let i := t.column row n h
    Sys.utf8 (t.data.extract i.1.toNat (Scan.fieldEnd t.data t.closed i.1 i.2).1.toNat)
  else ""

def number (t : Table) (row : UInt32) (n : Nat) : Nat :=
  if h : row.toUSize.toNat < t.data.size then let i := t.column row n h; Scan.digits t.data t.closed i.1 i.2 0 else 0

/-- A column holding a hexadecimal key. -/
def key (t : Table) (row : UInt32) (n : Nat := 1) : UInt64 :=
  if h : row.toUSize.toNat < t.data.size then let i := t.column row n h; Scan.hex t.data t.closed i.1 i.2 0 else 0

private def on (b : UInt8) : Bool := b == 49

def ticked (t : Table) (row : UInt32) : IO Bool := do
  try Sys.withFile t.path fun h => return (← Sys.readAt h row.toNat 1).toList.any on
  catch _ => return false

/-- Which of these rows are ticked now. The file is opened once, and read once if they are close together. -/
def marks (t : Table) (rows : Array UInt32) : IO (Array Bool) := do
  let some first := rows[0]? | return #[]
  let (low, high) := rows.foldl (fun (a, b) r => (min a r, max b r)) (first, first)
  try Sys.withFile t.path fun h => do
    if high - low < 65536 then
      let near ← Sys.readAt h low.toNat (high - low + 1).toNat
      return rows.map fun r => near[(r - low).toNat]?.any on
    rows.mapM fun r => return (← Sys.readAt h r.toNat 1)[0]?.any on
  catch _ => return rows.map fun _ => false

/-- The rows that are ticked now. -/
def tickedRows (t : Table) : IO (Array UInt32) := do
  let now ← openFile t.path
  return t.rows.filter fun r => on (now.data.get! r.toNat)

def tick (t : Table) (row : UInt32) (on : Bool) : IO Unit :=
  Sys.withFile t.path (change := true) fun h => os.writeAt h (.all ⟨#[if on then 49 else 48]⟩) row.toNat

/-- The marks of all rows by key. -/
def ticks (t : Table) : IO (Std.HashMap UInt64 Bool) := do
  let now ← openFile t.path
  return t.rows.foldl (init := {}) fun h r => h.insert (t.key r) (on (now.data.get! r.toNat))

end Table

namespace Text
def key16 (k : UInt64) : String :=
  hex (⟨(Array.range 8).map fun i => (k >>> (56 - 8 * i).toUInt64).toUInt8⟩)

/-- A line of a table, without its end. -/
def row (ticked : Bool) (fields : List String) : String :=
  fields.foldl (fun s f => s.push '\t' ++ (if Scan.breaks f.toUTF8 then clean f else f)) (if ticked then "1" else "0")
end Text
