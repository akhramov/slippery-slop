/-! Puts kobold on a Kobo that is connected to this computer. -/

/-- Where disks are mounted that Kobo's own software is on. -/
private def readers : IO (List System.FilePath) := do
  let mounts := (← IO.FS.readFile "/proc/mounts").splitOn "\n" |>.filterMap fun line => (line.splitOn " ")[1]?
  -- The list has spaces written like this.
  (mounts.map fun m => System.FilePath.mk (m.replace "\\040" " ")).filterM fun m => do
    try (m / ".kobo").isDir catch _ => return false

def main (args : List String) : IO UInt32 := do
  try
    let program :: menu :: rest := args | throw (IO.userError "Use `bazel run -c opt //kobold:install`.")
    let found ← match rest with | folder :: _ => pure [System.FilePath.mk folder] | [] => readers
    let [reader] := found | throw (IO.userError (if found.isEmpty
      then "There is no Kobo. Connect it, tap Connect on it, and open it in the file manager."
      else s!"There is more than one Kobo, so say which after `--`: {found}"))
    unless ← (reader / ".kobo").isDir do throw (IO.userError s!"There is no Kobo at {reader}.")
    for (source, folder) in [(program, "kobold"), (menu, "nm")] do
      let folder := reader / ".adds" / folder
      let data ← IO.FS.readBinFile source
      IO.FS.createDirAll folder
      IO.FS.writeBinFile (folder / "kobold") data
      unless (← IO.FS.readBinFile (folder / "kobold")) == data do throw (IO.userError s!"{folder}/kobold was not written well.")
    IO.println s!"kobold is on the reader at {reader}. Eject it before unplugging."
    return 0
  catch e => IO.eprintln e; return 1
