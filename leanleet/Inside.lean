import Leanleet.Inside

open Leanleet

/-- For trying it without a browser: LIBRARY MODULES PROGRESS, and then a request on each line. -/
def main : List String → IO UInt32
  | [library, modules, progress] => do
    let s ← Inside.new library modules progress
    let stdin ← IO.getStdin
    repeat
      let line ← stdin.getLine
      if line.trimAscii.isEmpty then break
      let t ← IO.monoMsNow
      let out ← answer s.compile (← IO.ofExcept (Lean.Json.parse line))
      IO.eprintln s!"{(← IO.monoMsNow) - t} ms"
      IO.println out.compress
    return 0
  | _ => return 2
