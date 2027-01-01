import Kobold.Server

open Catalogue (fail)

private def usage : String := "Usage:
  kobold convert <book.mobi> [<book.kepub.epub>]
  kobold list <folder>      the books there, and whether they are converted
  kobold all <folder>       converts those that are not, except PDFs
  kobold serve <folder>     shows them on http://127.0.0.1:8437/
  kobold start [<folder>]   the same in the background; the folder is that of a Kobo"

/-- Where the disk with the books is on a reader. -/
private def onboard : String := "/mnt/onboard"

/-- Runs another program, if there is one. -/
private def try_ (cmd : String) (args : Array String) : IO Unit := do
  try discard (IO.Process.output { cmd, args }) catch _ => pure ()

/-- Runs from a copy: while a program runs from the reader's disk, that cannot be connected to a computer. -/
private def start (root : String) : IO Unit := do
  let copy := "/tmp/kobold"
  let program ← IO.FS.readBinFile (← IO.appPath)
  if ← Os.answers Server.port then
    -- What runs can be from before an update.
    if (← try IO.FS.readBinFile copy catch _ => pure .empty) == program then return
    try_ "/usr/bin/pkill" #["-f", s!"^{copy} serve"]
    for _ in [0:20] do if ← Os.answers Server.port then IO.sleep 100
  -- The network can be off, even the part that is only for the reader itself.
  if root == onboard then try_ "/sbin/ifconfig" #["lo", "127.0.0.1", "up"]
  IO.FS.writeBinFile (copy ++ ".new") program
  let all : IO.AccessRight := { read := true, write := true, execution := true }
  IO.setAccessRights (copy ++ ".new") { user := all }
  IO.FS.rename (copy ++ ".new") copy
  let child ← IO.Process.spawn { cmd := copy, args := #["serve", root], cwd := some "/", stdin := .null, stdout := .null, stderr := .null, setsid := true }
  for _ in [0:60] do
    if ← Os.answers Server.port then return
    if let some code ← child.tryWait then fail s!"The catalogue ended with {code}."
    IO.sleep 100
  fail "The catalogue runs but cannot be reached."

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
    | ["serve", root] => try Server.run root catch e => Server.say root s!"ended: {e}"; throw e
    | "start" :: rest =>
      let root := rest.headD onboard
      Server.newLog root
      try start root catch e => Server.say root s!"did not start: {e}"; throw e
    | _ => IO.eprintln usage; return 2
    return 0
  catch e => IO.eprintln e; return 1
