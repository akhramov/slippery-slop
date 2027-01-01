import Leanleet.Compile

/-!
The other end of the Firefox extension. Firefox starts it, and they exchange JSON with its length before
it: https://developer.mozilla.org/docs/Mozilla/Add-ons/WebExtensions/Native_messaging
-/

namespace Leanleet

open Lean (Json)

private def Message.json (m : Message) : Json := Json.mkObj
  [("severity", m.severity), ("line", m.line), ("column", m.column), ("endLine", m.endLine),
   ("endColumn", m.endColumn), ("text", m.text)]

def answer (cfg : Config) (request : Json) : IO Json := do
  let field (k : String) : Except String String := request.getObjValAs? String k
  let id := (request.getObjVal? "id").toOption.getD Json.null
  let reply (fields : List (String × Json)) : Json := Json.mkObj (("id", id) :: fields)
  try
    let s ← IO.ofExcept (do parseSignature (← field "signature"))
    match field "source" with
    | .error _ => return reply [("stub", s.stub)]
    | .ok source =>
      let r ← compile cfg s source
      return reply [("messages", Json.arr (r.messages.map (·.json)).toArray),
        ("c", match r.c with | some c => Json.str c | none => Json.null)]
  catch e => return reply [("error", toString e)]

/-- Reads exactly `n` bytes, or fewer at the end. -/
private partial def readExactly (h : IO.FS.Stream) (n : Nat) : IO ByteArray := do
  let rec go (acc : ByteArray) : IO ByteArray := do
    if acc.size >= n then return acc
    let more ← h.read (n - acc.size).toUSize
    if more.isEmpty then return acc
    go (acc ++ more)
  go ByteArray.empty

/-- More than any solution, so that a bad length does not take all memory. -/
private def maxRequest := 1 <<< 24

partial def host (cfg : Config) : IO Unit := do
  let stdin ← IO.getStdin
  let stdout ← IO.getStdout
  let rec loop : IO Unit := do
    let head ← readExactly stdin 4
    if head.size < 4 then return
    let n := head.foldl (init := (0, 0)) (fun (n, k) b => (n + b.toNat <<< (8 * k), k + 1)) |>.1
    if n > maxRequest then throw (.userError "the request is too long")
    let body ← readExactly stdin n
    let some text := String.fromUTF8? body | throw (.userError "the request is not UTF-8")
    let request ← IO.ofExcept (Json.parse text)
    let out := (← answer cfg request).compress.toUTF8
    let len := ByteArray.mk ((Array.range 4).map fun k => (out.size >>> (8 * k)).toUInt8)
    stdout.write (len ++ out)
    stdout.flush
    loop
  loop

end Leanleet
