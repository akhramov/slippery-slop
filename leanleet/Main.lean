import Leanleet.Host

open Leanleet

def usage := "Usage:
  leanleet stub SIGNATURE
      Prints the Lean to start from. SIGNATURE is the C that LeetCode starts with.
  leanleet build --lean LEAN --library LIBRARY --signature SIGNATURE SOLUTION.lean OUT.c
      Makes C of a solution.
  leanleet library OUT FILE.c...
      Makes the library that the C is taken from.
Firefox starts it with the path of its manifest."

/-- As installed: what it needs is beside it. -/
def installed : IO Config := do
  let some dir := (← IO.appPath).parent | throw (.userError "no directory")
  return { lean := (← IO.FS.readFile (dir / "lean.path")).trimAscii.toString
           library := ← readLibrary (dir / "library.bin") }

def main (args : List String) : IO UInt32 := do
  match args with
  | ["stub", signature] =>
    IO.print (← IO.ofExcept (parseSignature signature)).stub
    return 0
  | "library" :: out :: files =>
    writeLibrary out (files.map System.FilePath.mk)
    return 0
  | ["build", "--lean", lean, "--library", library, "--signature", signature, source, out] =>
    let s ← IO.ofExcept (parseSignature signature)
    -- Bazel has its own sandbox, and the solution is from the repository.
    let cfg : Config := { lean := ← IO.FS.realPath lean, library := ← readLibrary library, sandbox := false }
    let r ← compile cfg s (← IO.FS.readFile source)
    for m in r.messages do
      IO.eprintln s!"{source}:{m.line}:{m.column}: {m.severity}: {m.text}"
    let some c := r.c | return 1
    IO.FS.writeFile out c
    return 0
  | manifest :: _ =>
    if manifest.endsWith ".json" then
      host (← installed)
      return 0
    IO.eprintln usage
    return 2
  | [] =>
    IO.eprintln usage
    return 2
