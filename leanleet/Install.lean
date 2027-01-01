/-! Installs what the Firefox extension needs for this user. -/

/-- It is put aside first, as the old one can be running. -/
def copy (source target : System.FilePath) (mode : IO.FileRight := { user := { read := true, write := true } }) :
    IO Unit := do
  let new := target.addExtension "new"
  IO.FS.writeBinFile new (← IO.FS.readBinFile source)
  IO.setAccessRights new mode
  IO.FS.rename new target

def quote (s : String) : String := "\"" ++ (s.replace "\\" "\\\\").replace "\"" "\\\"" ++ "\""

def main (args : List String) : IO UInt32 := do
  let [program, library, lean, extension] := args
    | IO.eprintln "Run it with: bazel run //leanleet:install"; return 2
  let some home ← IO.getEnv "HOME" | IO.eprintln "HOME is not set."; return 1
  let data := ((← IO.getEnv "XDG_DATA_HOME").filter (!·.isEmpty)).getD s!"{home}/.local/share"
  let dir : System.FilePath := s!"{data}/leanleet"
  let hosts : System.FilePath := s!"{home}/.mozilla/native-messaging-hosts"
  IO.FS.createDirAll dir
  IO.FS.createDirAll hosts
  let all : IO.FileRight := { user := { read := true, write := true, execution := true } }
  copy program (dir / "leanleet") all
  copy library (dir / "library.bin")
  copy extension (dir / "leanleet.xpi")
  -- Bazel keeps Lean until `bazel clean --expunge`.
  IO.FS.writeFile (dir / "lean.path") (← IO.FS.realPath lean).toString
  IO.FS.writeFile (hosts / "leanleet.json") s!"\{
  \"name\": \"leanleet\",
  \"description\": \"Makes C of Lean for LeetCode\",
  \"path\": {quote (dir / "leanleet").toString},
  \"type\": \"stdio\",
  \"allowed_extensions\": [\"leanleet@slippery-slop\"]
}
"
  let found ← try pure ((← IO.Process.output { cmd := "bwrap", args := #["--version"] }).exitCode == 0) catch _ => pure false
  unless found do IO.println "Install bubblewrap (bwrap) too: Lean runs in its sandbox."
  IO.println s!"Installed in {dir}. Now add the extension to Firefox:
  1. Open about:debugging#/runtime/this-firefox
  2. Press \"Load Temporary Add-on...\" and choose {dir / "leanleet.xpi"}"
  return 0
