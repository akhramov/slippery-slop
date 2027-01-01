import Lean.Elab.Frontend
import Lean.Compiler.LCNF.EmitC
import Leanleet.Answer

/-!
Compiles a solution in this same program, for browsers, which cannot start another one. There are no
threads there, so nothing here may need them.
-/

namespace Leanleet

open Lean Elab

structure Inside where
  library : Library
  /-- Which files have each module. Only the public halves, as the rest is twice as much again. -/
  modules : NameMap ImportArtifacts
  /-- What has been imported last. It stays, as that takes longer than a small change does. -/
  imported : IO.Ref (Option (Array Name × Environment))
  /-- Gets the line of what is being compiled. That is still there when Lean has run out of stack, which
  nothing survives in a browser. -/
  progress : System.FilePath

/-- All modules under a directory. -/
private def findModules (root : System.FilePath) : IO (NameMap ImportArtifacts) := do
  let skip := root.components.length
  let mut out := {}
  for file in ← root.walkDir do
    if file.extension == some "olean" then
      let name := (file.withExtension "").components.drop skip |>.foldl Name.mkStr .anonymous
      -- Lean's macros need these when they run.
      let ir := #[file.withExtension "ir.sig", file.withExtension "ir"]
      let ir ← ir.filterM (·.pathExists)
      out := out.insert name (.ofArrays #[#[file], ir])
  return out

def Inside.new (library modules progress : System.FilePath) : IO Inside := return {
  library := ← readLibrary library
  modules := ← findModules modules
  imported := ← IO.mkRef none
  progress }

private def options : Options := Elab.async.set {} false

private def Inside.import (s : Inside) (imports : Array Name) : IO Environment := do
  if let some (old, env) ← s.imported.get then
    if old == imports then return env
  for name in imports do
    unless s.modules.contains name do
      throw (.userError s!"There is no `{name}` here. There are `Init` and `Std.Data`.")
  -- It is off again after each import.
  unsafe enableInitializersExecution
  let env ← importModules (imports.map ({ module := · })) options (loadExts := true) (level := .exported)
    (arts := s.modules)
  s.imported.set (some (imports, env))
  return env

/-- Lean's `IO.processCommands`, but it tells where it is. -/
private partial def Inside.process (s : Inside) (input : Parser.InputContext) (st : Frontend.State) :
    IO Command.State := do
  let rec go (st : Frontend.State) (messages : MessageLog) : IO Command.State := do
    IO.FS.writeFile s.progress (toString (input.fileMap.toPosition st.parserState.pos).line)
    let (done, st) ← (Frontend.processCommand.run { inputCtx := input }).run st
    let c := st.commandState
    let later := c.snapshotTasks.flatMap (·.get.getAll) |>.foldl (· ++ ·.diagnostics.msgLog) {}
    let messages := messages ++ c.messages ++ later
    if done then return { c with messages }
    go { st with commandState := { c with messages := {}, snapshotTasks := #[] } } messages
  go st {}

def Inside.compile (s : Inside) (sig : Signature) (source : String) : IO Result := do
  let (text, last) := sig.input source
  let input := Parser.mkInputContext text "Solution.lean"
  let (header, parser, messages) ← Parser.parseHeader input
  let env ← try s.import ((headerToImports header).map (·.module))
    catch e => return Result.fail {} (toString e)
  let env := env.setMainModule `Solution
  let st ← s.process input
    { commandState := Command.mkState env messages options, parserState := parser, cmdPos := parser.pos }
  let mut out := []
  for m in st.messages.toList do
    let stop := m.endPos.getD { m.pos with column := m.pos.column + 1 }
    let severity := match m.severity with | .error => "error" | .warning => "warning" | _ => "information"
    -- Lean itself does this when it prints them as JSON.
    let text ← m.data.toString
    let text := if m.caption.isEmpty then text else s!"{m.caption}:\n{text}"
    let (line, column) := (m.pos.line, m.pos.column)
    out := sig.place last { severity, line, column, endLine := stop.line, endColumn := stop.column, text } :: out
  let r : Result := { messages := out.reverse }
  if r.hasError then return r
  let c ← Compiler.LCNF.emitC `Solution
    |>.toIO' { fileName := "Solution.lean", fileMap := default } { env := st.env }
  return r.finish s.library sig source c

@[export leanleet_new]
private def new (library modules progress : String) : IO Inside := Inside.new library modules progress

@[export leanleet_answer]
private def answerText (s : Inside) (request : String) : IO String :=
  return (← answer s.compile (← IO.ofExcept (Json.parse request))).compress

end Leanleet
