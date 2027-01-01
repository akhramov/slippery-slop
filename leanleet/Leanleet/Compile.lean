import Lean.Data.Json
import Leanleet.Bundle
import Leanleet.Signature

/-! Has Lean compile a solution, and makes LeetCode's C of it. -/

namespace Leanleet

open Lean (Json)

structure Message where
  severity : String
  line : Nat
  column : Nat
  endLine : Nat
  endColumn : Nat
  text : String

structure Result where
  messages : List Message := []
  /-- If there is no error. -/
  c : Option String := none

structure Config where
  /-- Lean itself, and not elan's stand-in for it. -/
  lean : System.FilePath
  library : Library
  /-- Whether to keep a solution from all files and the network. Lean runs what it compiles, such as
  `#eval` and macros, and a solution comes from a web page. -/
  sandbox : Bool := true

/-- Seconds and megabytes that Lean may take for one solution. -/
private def maxTime := 60
private def maxMemory := 4096

private def leanArgs := #["--json", s!"-M{maxMemory}", "-c", "solution.c", "Solution.lean"]

private def spawnArgs (cfg : Config) (dir : System.FilePath) : IO IO.Process.SpawnArgs := do
  if !cfg.sandbox then
    return { cmd := cfg.lean.toString, args := leanArgs, cwd := some dir }
  let some root := cfg.lean.parent.bind (·.parent) | throw (.userError s!"Lean is not in a toolchain: {cfg.lean}")
  let bind (p : String) := #["--ro-bind-try", p, p]
  return {
    cmd := "timeout"
    args := #["-k", "1", toString maxTime, "bwrap", "--unshare-all", "--die-with-parent", "--new-session",
        "--clearenv", "--cap-drop", "ALL"]
      ++ #["/usr", "/lib", "/lib64", "/bin", "/etc/ld.so.cache", "/nix/store"].flatMap bind
      -- Under another name, as the real one can have the user's in it.
      ++ #["--ro-bind", root.toString, "/lean"]
      ++ #["--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp", "--bind", dir.toString, "/work",
        "--chdir", "/work", "--", "/lean/bin/lean"] ++ leanArgs }

private def position (j : Json) (key : String) : Option (Nat × Nat) := do
  let p ← (j.getObjVal? key).toOption
  return (← (p.getObjValAs? Nat "line").toOption, ← (p.getObjValAs? Nat "column").toOption)

private def message (s : Signature) (last : Nat) (line : String) : Option Message := do
  let j ← (Json.parse line).toOption
  let text ← (j.getObjValAs? String "data").toOption
  let severity ← (j.getObjValAs? String "severity").toOption
  let (l, c) ← position j "pos"
  let (el, ec) := (position j "endPos").getD (l, c + 1)
  if l ≤ last then
    return { severity, line := l, column := c, endLine := el, endColumn := ec, text }
  -- It is about what comes after the solution, which its author does not see.
  let name := ((s.inLean[(l - last - 1) / 3]?).map (·.leanName)).getD "function"
  return { severity, line := last, column := 0, endLine := last, endColumn := 1000
           text := s!"LeetCode asks for a `{name}` of another type, or there is none.\n{text}" }

def compile (cfg : Config) (s : Signature) (source : String) : IO Result :=
  IO.FS.withTempDir fun dir => do
    let source := if source.endsWith "\n" then source else source ++ "\n"
    IO.FS.writeFile (dir / "Solution.lean") (source ++ s.adapter)
    let out ← IO.Process.output (← spawnArgs cfg dir)
    let last := (source.splitOn "\n").length - 1
    let messages := (out.stdout.splitOn "\n").filterMap (message s last)
    let fail (text : String) : Result :=
      { messages := messages ++ [{ severity := "error", line := 1, column := 0, endLine := 1, endColumn := 1000, text }] }
    if messages.any (·.severity == "error") then return { messages }
    if out.exitCode == 124 || out.exitCode == 137 then return fail s!"Lean took more than {maxTime} seconds."
    if out.exitCode != 0 then
      return fail s!"Lean failed with exit code {out.exitCode}.\n{out.stdout}{out.stderr}"
    let c ← IO.FS.readFile (dir / "solution.c")
    match bundle cfg.library (c ++ s.wrapper).toUTF8 (s.functions.map (·.name)) s.header source with
    | .ok c => return { messages, c := some c }
    | .error e => return fail e

end Leanleet
