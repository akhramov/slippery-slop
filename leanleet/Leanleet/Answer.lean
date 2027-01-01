import Lean.Data.Json
import Leanleet.Bundle
import Leanleet.Glue

/-! What the Firefox extension asks for, and how it gets its answer, wherever Lean runs. -/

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

def Result.hasError (r : Result) : Bool := r.messages.any (·.severity == "error")

def Result.fail (r : Result) (text : String) : Result :=
  { messages := r.messages ++ [{ severity := "error", line := 1, column := 0, endLine := 1, endColumn := 1000, text }] }

/-- What Lean gets to compile, and the number of lines that are the solution's own. -/
def Signature.input (s : Signature) (source : String) : String × Nat :=
  let source := if source.endsWith "\n" then source else source ++ "\n"
  (source ++ s.adapter, (source.splitOn "\n").length - 1)

/-- A message about what comes after the solution, which its author does not see, is moved into it. -/
def Signature.place (s : Signature) (last : Nat) (m : Message) : Message :=
  if m.line ≤ last then m else
    let name := (s.leanNames[(m.line - last - 1) / 3]?).getD "function"
    { severity := m.severity, line := last, column := 0, endLine := last, endColumn := 1000
      text := s!"LeetCode asks for a `{name}` of another type, or there is none.\n{m.text}" }

/-- Lean's C becomes LeetCode's. -/
def Result.finish (r : Result) (library : Library) (s : Signature) (source c : String) : Result :=
  match bundle library (c ++ s.wrapper).toUTF8 (s.functions.map (·.name)) s.header source with
  | .ok c => { r with c := some c }
  | .error e => r.fail e

private def Message.json (m : Message) : Json := Json.mkObj
  [("severity", m.severity), ("line", m.line), ("column", m.column), ("endLine", m.endLine),
   ("endColumn", m.endColumn), ("text", m.text)]

def answer (compile : Signature → String → IO Result) (request : Json) : IO Json := do
  let field (k : String) : Except String String := request.getObjValAs? String k
  let id := (request.getObjVal? "id").toOption.getD Json.null
  let reply (fields : List (String × Json)) : Json := Json.mkObj (("id", id) :: fields)
  try
    let s ← IO.ofExcept (do parseSignature (← field "signature"))
    match field "source" with
    | .error _ => return reply [("stub", s.stub)]
    | .ok source =>
      let r ← compile s source
      return reply [("messages", Json.arr (r.messages.map (·.json)).toArray),
        ("c", match r.c with | some c => Json.str c | none => Json.null)]
  catch e => return reply [("error", toString e)]

end Leanleet
