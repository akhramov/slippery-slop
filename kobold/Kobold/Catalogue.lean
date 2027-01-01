import Kobold.Convert
import Kobold.Os

/-!
The books on a reader, and what can be done with them. An original is never deleted or changed. It can be
put in a folder that Kobo does not look into, so that a book is not listed twice, and taken back from there.
-/

namespace Catalogue

open Mobi

/-- Where originals go when they are put away. -/
def away : String := ".kobold/originals"

/-- What their names end with there. Kobo looks into hidden folders too, but not at files of unknown kinds. -/
private def ending : String := ".original"

inductive Status
  /-- There is no converted one yet. -/
  | waiting
  | converted
  /-- It cannot be converted, for this reason. -/
  | impossible (reason : String)
deriving BEq

structure Book where
  /-- Path from the top of the reader. -/
  path : String
  title : String
  author : String
  status : Status
  /-- Where the picture for the list is in the file. -/
  cover : Option (Nat × Nat)

/-- The path that it has or had outside of `away`. -/
def homePath (path : String) : String :=
  if path.startsWith (away ++ "/") then
    let path := (path.drop (away.length + 1)).toString
    if path.endsWith ending then (path.dropEnd ending.length).toString else path
  else path

def isAway (path : String) : Bool := path.startsWith (away ++ "/")

private def endings : List String := [".mobi", ".azw", ".azw3", ".prc", ".pdf"]

/-- A name without the ending that books of this kind have, or nothing if it has none of those. -/
def stem? (name : String) : Option String := do
  let ending ← endings.find? (name.toLower.endsWith ·)
  let left := (name.dropEnd ending.length).toString
  if left.isEmpty || left.endsWith "/" then none else some left

def isPdf (path : String) : Bool := (homePath path).toLower.endsWith ".pdf"

/-- Where the converted book goes: next to where the original is or was. -/
def target? (path : String) : Option String := (stem? (homePath path)).map (· ++ ".kepub.epub")

/-- Identifies a book in addresses. Only books that are listed can be named like this, and no other files. -/
def Book.key (b : Book) : String := toString (Zip.crc32 b.path.toUTF8).toNat ++ "-" ++ toString b.path.utf8ByteSize

private def size? (path : String) : IO (Option Nat) := do
  try return some (← (System.FilePath.mk path).metadata).byteSize.toNat catch _ => return none

/-- Whether a file is a book that was made here, so that it can be replaced. -/
def ours (path : String) : IO Bool := do
  let some size ← size? path | return false
  let n := Epub.signature.utf8ByteSize
  return (← Os.readPart path (size - n) n) == some Epub.signature.toUTF8

/-- Reads just the description of a book. -/
private def describe (root path : String) : IO Book := do
  let file := s!"{root}/{path}"
  let name := (((homePath path).splitOn "/").getLast?.bind stem?).getD path
  let status ← match target? path with
    | some t => if (← size? s!"{root}/{t}").isSome then pure .converted else pure .waiting
    | none => pure .waiting
  let failed (e : String) : Book := { path, title := name, author := "", status := if status == .converted then status else .impossible e, cover := none }
  let some size ← size? file | return failed "The book cannot be opened."
  let some head ← Os.readPart file 0 78 | return failed "The book cannot be opened."
  -- To know more about a PDF, all of it would have to be read.
  if isPdf path then return { path, title := name, author := "PDF", status, cover := none }
  let some table ← Os.readPart file 0 (Database.headSize head) | return failed "The book cannot be opened."
  let whole : Result (Nat × Database) := do
    let db ← Database.read table size
    return (max (db.offsets.getD 1 0) table.size, db)
  let (need, _) ← match whole with
    | .ok found => pure found
    | .error e => return failed e
  -- The second description of books with two is further on; the first has the same title and pictures.
  let some data ← Os.readPart file 0 (min need (2 ^ 24)) | return failed "The book cannot be opened."
  match Database.read data size >>= Mobi.Book.read with
  | .error e => return failed e
  | .ok book =>
    let info := Convert.describe book name
    let cover := do
      let r ← (info.thumbnail <|> info.cover).bind book.resourceRecord?
      let start ← book.db.offsets[r]?
      let stop ← book.db.offsets[r + 1]?
      if start < stop then some (start, stop - start) else none
    let status := if book.locked && status != .converted then .impossible "It has copy protection." else status
    return { path, title := info.title, author := ", ".intercalate info.authors, status, cover }

/-- Paths of all books below a folder. Kobo's own folders and others that start with a dot are left out. -/
private def find (root : String) : (depth : Nat) → (folder : String) → IO (Array String)
  | 0, _ => return #[]
  | depth + 1, folder => do
    let entries ← try (System.FilePath.mk s!"{root}/{folder}").readDir catch _ => return #[]
    let mut found := #[]
    for e in entries do
      if e.fileName.startsWith "." then continue
      let path := if folder.isEmpty then e.fileName else s!"{folder}/{e.fileName}"
      -- Links are not followed, as they could go round in circles.
      let kind ← try pure (some (← e.path.symlinkMetadata).type) catch _ => pure none
      if kind matches some .dir then found := found ++ (← find root depth path)
      else if kind matches some .file then if (stem? (homePath path)).isSome then found := found.push path
    return found

/-- All books, those that can be converted first, and then by title. -/
def list (root : String) : IO (Array Book) := do
  let paths := (← find root 10 "") ++ (← find root 10 away)
  let books ← paths.mapM (describe root)
  let rank (b : Book) : Nat := match b.status with | .waiting => 0 | .converted => 1 | .impossible _ => 2
  let key (b : Book) := (rank b, b.title.toLower)
  return (books.map fun b => (key b, b)).qsort (fun (a, _) (b, _) => a.1 < b.1 || a.1 == b.1 && a.2 < b.2) |>.map (·.2)

def fail {α : Type} (message : String) : IO α := throw (IO.userError message)

/-- Writes a file so that there is all of it or nothing, also if the reader is switched off meanwhile. -/
private def writeWhole (path : String) (data : ByteArray) : IO Unit := do
  let folder := ((System.FilePath.mk path).parent.map (·.toString)).getD "."
  IO.FS.createDirAll folder
  let new := s!"{folder}/.kobold-new"
  try
    IO.FS.writeBinFile new data
    Os.flush new
    IO.FS.rename new path
    Os.flush folder
  catch e =>
    try IO.FS.removeFile new catch _ => pure ()
    throw e

/-- Converts a book. Returns the path of the new one. -/
def convert (root path : String) : IO String := do
  let some target := target? path | fail "This is not a book that can be converted."
  let out := s!"{root}/{target}"
  if (← size? out).isSome then unless ← ours out do fail s!"There is already another book at {target}."
  let data ← IO.FS.readBinFile s!"{root}/{path}"
  let name := ((homePath path).splitOn "/").getLast?.bind stem? |>.getD "Book"
  match Convert.convert data name with
  | .error e => fail e
  | .ok book => writeWhole out book; return target

/-- Moves an original to or from `away`. Nothing is ever replaced. -/
def move (root path : String) (to : Bool) : IO Unit := do
  let new := if to then s!"{away}/{homePath path}{ending}" else homePath path
  if new == path then return
  if (← size? s!"{root}/{new}").isSome then fail s!"There is already a file at {new}."
  if let some folder := (System.FilePath.mk s!"{root}/{new}").parent then IO.FS.createDirAll folder
  IO.FS.rename s!"{root}/{path}" s!"{root}/{new}"

end Catalogue
