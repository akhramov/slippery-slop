import Leanleet.Answer

/-! Starts Lean to compile a solution, and makes LeetCode's C of it. The add-on has `Inside` for that. -/

namespace Leanleet

open Lean (Json)

/-- Megabytes that Lean may take for one solution. -/
private def maxMemory := 4096

private def position (j : Json) (key : String) : Option (Nat × Nat) := do
  let p ← (j.getObjVal? key).toOption
  return (← (p.getObjValAs? Nat "line").toOption, ← (p.getObjValAs? Nat "column").toOption)

private def message (s : Signature) (last : Nat) (line : String) : Option Message := do
  let j ← (Json.parse line).toOption
  let text ← (j.getObjValAs? String "data").toOption
  let severity ← (j.getObjValAs? String "severity").toOption
  let (l, c) ← position j "pos"
  let (el, ec) := (position j "endPos").getD (l, c + 1)
  return s.place last { severity, line := l, column := c, endLine := el, endColumn := ec, text }

/-- `lean` is Lean itself, and not elan's stand-in for it. -/
def compile (lean : System.FilePath) (library : Library) (s : Signature) (source : String) : IO Result :=
  IO.FS.withTempDir fun dir => do
    let (input, last) := s.input source
    IO.FS.writeFile (dir / "Solution.lean") input
    let out ← IO.Process.output {
      cmd := lean.toString
      args := #["--json", s!"-M{maxMemory}", "-c", "solution.c", "Solution.lean"]
      cwd := some dir }
    let r : Result := { messages := (out.stdout.splitOn "\n").filterMap (message s last) }
    if r.hasError then return r
    if out.exitCode != 0 then
      return r.fail s!"Lean failed with exit code {out.exitCode}.\n{out.stdout}{out.stderr}"
    return r.finish library s source (← IO.FS.readFile (dir / "solution.c"))

end Leanleet
