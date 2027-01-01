import Kobold.Server

open Catalogue (fail)

private def usage : String := "Usage:
  kobold convert <book.mobi> [<book.kepub.epub>]
  kobold list <folder>      the books there, and whether they are converted
  kobold all <folder>       converts those that are not, except PDFs
  kobold serve <folder>     shows them on http://127.0.0.1:8437/
  kobold start [<folder>]   the same in the background; the folder is that of a Kobo"

/-- Runs from a copy: while a program runs from the reader's disk, that cannot be connected to a computer. -/
private def start (root : String) : IO Unit := do
  if ← Os.answers Server.port then return
  let copy := "/tmp/kobold"
  IO.FS.writeBinFile (copy ++ ".new") (← IO.FS.readBinFile (← IO.appPath))
  let all : IO.AccessRight := { read := true, write := true, execution := true }
  IO.setAccessRights (copy ++ ".new") { user := all }
  IO.FS.rename (copy ++ ".new") copy
  let log := "/tmp/kobold.log"
  -- Everything it says goes to the log, which is how we learn why it did not start.
  let child ← IO.Process.spawn {
    cmd := "/bin/sh", args := #["-c", "exec \"$0\" serve \"$1\" > \"$2\" 2>&1", copy, root, log]
    cwd := some "/", stdin := .null, stdout := .null, stderr := .null, setsid := true }
  let said : IO String := do try return (← IO.FS.readFile log).trimAscii.toString catch _ => return ""
  for _ in [0:60] do
    if ← Os.answers Server.port then return
    if let some code ← child.tryWait then fail s!"The catalogue ended with {code}. {← said}"
    IO.sleep 100
  fail s!"The catalogue runs but cannot be reached. {← said}"

def main (args : List String) : IO UInt32 := do
  try
    match args with
    | "convert" :: path :: rest =>
      let some stem := Catalogue.stem? path | fail "The name of a book has to end in .mobi, .azw, .azw3, .prc or .pdf."
      let to := rest.headD (stem ++ ".kepub.epub")
      let name := ((stem.splitOn "/").getLast?).getD stem
      match Convert.convert (← IO.FS.readBinFile path) name with
      | .ok book => IO.FS.writeBinFile to book
      | .error e => fail e
    | ["list", root] =>
      for b in ← Catalogue.list root do
        let status := match b.status with | .waiting => "not converted" | .converted => "converted" | .impossible e => e
        IO.println s!"{b.title}\t{b.author}\t{status}\t{b.path}"
    | ["all", root] =>
      for b in ← Catalogue.list root do
        if b.status == .waiting && !Catalogue.isPdf b.path then
          try IO.println (← Catalogue.convert root b.path) catch e => IO.eprintln s!"{b.path}: {e}"
    | ["serve", root] => Server.run root
    | ["start"] => start "/mnt/onboard"
    | ["start", root] => start root
    | _ => IO.eprintln usage; return 2
    return 0
  catch e => IO.eprintln e; return 1
