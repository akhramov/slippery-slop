import Leanleet.Compile

open Leanleet

def usage := "Usage:
  leanleet stub SIGNATURE
      Prints the Lean to start from. SIGNATURE is the C that LeetCode starts with.
  leanleet build --lean LEAN --library LIBRARY --signature SIGNATURE SOLUTION.lean OUT.c
      Makes C of a solution.
  leanleet library OUT FILE.c...
      Makes the library that the C is taken from."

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
    let r ← compile (← IO.FS.realPath lean) (← readLibrary library) s (← IO.FS.readFile source)
    for m in r.messages do
      IO.eprintln s!"{source}:{m.line}:{m.column}: {m.severity}: {m.text}"
    let some c := r.c | return 1
    IO.FS.writeFile out c
    return 0
  | _ =>
    IO.eprintln usage
    return 2
