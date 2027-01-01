import Leanleet.Answer

/-! Has Lean compile a solution, and makes LeetCode's C of it. -/

namespace Leanleet

open Lean (Json)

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
  return s.place last { severity, line := l, column := c, endLine := el, endColumn := ec, text }

def compile (cfg : Config) (s : Signature) (source : String) : IO Result :=
  IO.FS.withTempDir fun dir => do
    let (input, last) := s.input source
    IO.FS.writeFile (dir / "Solution.lean") input
    let out ← IO.Process.output (← spawnArgs cfg dir)
    let r : Result := { messages := (out.stdout.splitOn "\n").filterMap (message s last) }
    if r.hasError then return r
    if out.exitCode == 124 || out.exitCode == 137 then return r.fail s!"Lean took more than {maxTime} seconds."
    if out.exitCode != 0 then
      return r.fail s!"Lean failed with exit code {out.exitCode}.\n{out.stdout}{out.stderr}"
    return r.finish cfg.library s source (← IO.FS.readFile (dir / "solution.c"))

end Leanleet
