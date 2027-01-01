import Leanleet.Library
import Std.Data.HashMap
import Std.Data.HashSet

/-! Puts a solution's C and all that it uses in one file. -/

namespace Leanleet

private structure State where
  done : Std.HashSet String := {}
  types : Array Slice := #[]
  functions : Array Slice := #[]
  globals : Array Slice := #[]
  /-- The variables to set at the start, in an order that suits them, and whether each is an object. -/
  starts : Array (String × Bool) := #[]
  missing : Array String := #[]

private abbrev Own := Std.HashMap String (List Entry)

private def lookup (own : Own) (lib : Library) (name : String) : List Entry :=
  match own[name]? with
  | some es => es
  | none => lib.find name

private def isObject (s : Slice) : Bool :=
  foldNames s false fun found w => found || w == "lean_object"

/-- Takes a declaration, after those that it uses. -/
private partial def visit (own : Own) (lib : Library) (name : String) : StateM State Unit := do
  if (← get).done.contains name then return
  modify fun s => { s with done := s.done.insert name }
  let es := lookup own lib name
  let isStart := es.any fun | .start => true | _ => false
  let decl := es.findSome? fun | .decl k v s => some (k, v, s) | .start => none
  let some (kind, hasValue, slice) := decl
    | if ["lean_", "l_", "_init_"].any (name.startsWith ·) then
        modify fun s => { s with missing := s.missing.push name }
      return
  for n in foldNames slice #[] (·.push ·) do
    if n != name then visit own lib n
  match kind with
  | .type => modify fun s => { s with types := s.types.push slice }
  | .function => modify fun s => { s with functions := s.functions.push slice }
  | .global =>
    modify fun s => { s with globals := s.globals.push slice }
    if isStart then
      visit own lib ("_init_" ++ name)
      if isObject slice then visit own lib "lean_mark_persistent"
      modify fun s => { s with starts := s.starts.push (name, isObject slice) }
    else if !hasValue && name.startsWith "l_" && (lookup own lib (name ++ "_once")).isEmpty then
      modify fun s => { s with missing := s.missing.push name }

/-- Lean's name of a compiled function, more or less. -/
private def readable (name : String) : String :=
  let name := ((name.splitOn "___redArg").head!.splitOn "___boxed").head!
  let name := if name.startsWith "l_" then (name.drop 2).toString else name
  ((name.replace "__" "\x00").replace "_" ".").replace "\x00" "_"

private def explain (missing : Array String) : String :=
  if missing.contains "lean_sorry" then "The solution still has a `sorry` in it."
  else if let some n := missing.find? fun n =>
      ["lean_io_", "lean_get_std", "lean_task", "l_IO_", "lean_uv_"].any (n.startsWith ·) then
    s!"The solution does input and output or starts tasks (`{readable n}`), which is not possible on LeetCode."
  else
    "The solution uses parts of Lean that are not available on LeetCode: " ++
      ", ".intercalate (missing.toList.take 5 |>.map fun n => s!"`{readable n}`") ++ "."

/-- Short names, as Lean's are most of the file. -/
private def shorten (names : Std.HashMap String String) (w : String) : Std.HashMap String String × String :=
  if !["l_", "v_", "_init_"].any (w.startsWith ·) then (names, w)
  else match names[w]? with
    | some s => (names, s)
    | none =>
      let s := s!"L{names.size}"
      (names.insert w s, s)

private partial def bodyOf (s : Slice) : Nat :=
  let rec go (i depth : Nat) : Nat :=
    if i >= s.stop then i
    else match s.data.get! i with
      | 40 => go (i + 1) (depth + 1)
      | 41 => go (i + 1) (depth - 1)
      | 123 => if depth == 0 then i else go (i + 1) depth
      | _ => go (i + 1) depth
  go s.start 0

/-- `roots` are the functions that LeetCode calls, in `c` with the rest of the solution. `source` is the Lean
that it is from. That and the `header` of the functions go in comments, from which the extension takes them
again on another computer. -/
def bundle (lib : Library) (c : ByteArray) (roots : List String) (header source : String) : Except String String := do
  let own := (entries c).foldl (init := ({} : Own)) fun m (n, e) =>
    m.alter n fun es => some (es.getD [] ++ [e])
  let (_, s) := (roots.forM (visit own lib)).run {}
  if !s.missing.isEmpty then throw (explain s.missing)
  let mut names : Std.HashMap String String := {}
  for part in [s.types, s.globals, s.functions] do
    for slice in part do
      names := foldNames slice names fun m w => (shorten m w).1
  -- Local variables are not among those. They need to differ only from each other.
  let renamed := names
  let rename (w : String) : String :=
    if w.startsWith "v_" then
      -- `v_name_12_` has a number that is its own in the whole module.
      match (w.splitOn "_").reverse.find? (!·.isEmpty) with
      | some n => if n.all Char.isDigit then "v" ++ n else w
      | none => w
    else renamed.getD w w
  let mut out := "// Generated from Lean 4 by leanleet: https://github.com/akhramov/slippery-slop\n"
  out := out ++ s!"// For: {header}\n"
  out := out ++ "// Parts are from Lean's library and runtime: Copyright (c) Microsoft Corporation and the\n"
  out := out ++ "// Lean authors, under the Apache License 2.0.\n/*\n"
  out := out ++ (source.replace "*/" "* /").trimAscii.toString ++ "\n*/\n"
  for h in ["limits", "math", "stdatomic", "stdbool", "stddef", "stdint", "stdio", "stdlib", "string"] do
    out := out ++ s!"#include <{h}.h>\n"
  -- LeetCode gives up on what takes its compiler long, and it also checks memory, which takes longest. So
  -- this is as little work as it can be without running slower.
  out := out ++ "#pragma GCC push_options\n#pragma GCC optimize(\"O1\")\n"
  out := out ++ "#ifndef LEANLEET_F\n#define LEANLEET_F __attribute__((no_sanitize(\"address\",\"undefined\")))\n#endif\n"
  out := out ++ "#pragma GCC diagnostic ignored \"-Wmisleading-indentation\"\n"
  out := out ++ "#ifndef LEANLEET_PLAIN_MALLOC\n#define LEANLEET_PLAIN_MALLOC 0\n#endif\n"
  out := out ++ "#define LEAN_ONCE_CELL_INITIALIZER {0}\n"
  out := out ++ "#define LEAN_SCALAR_PTR_LITERAL(a,b,c,d,e,f,g,h) (lean_object*)((uint64_t)a|(uint64_t)b<<8|\
    (uint64_t)c<<16|(uint64_t)d<<24|(uint64_t)e<<32|(uint64_t)f<<40|(uint64_t)g<<48|(uint64_t)h<<56)\n"
  for t in s.types do out := out ++ minify t rename ++ "\n"
  for f in s.functions do out := out ++ "LEANLEET_F " ++ minify { f with stop := bodyOf f } rename ++ ";\n"
  for g in s.globals do out := out ++ minify g rename ++ "\n"
  out := out ++ "static void leanleet_start(void){static bool done;if(done)return;done=true;"
  for (x, object) in s.starts do
    out := out ++ s!"{rename x}={rename ("_init_" ++ x)}();"
    if object then out := out ++ s!"lean_mark_persistent({rename x});"
    out := out ++ "\n"
  out := out ++ "}\n"
  for f in s.functions do out := out ++ minify f rename ++ "\n"
  return out ++ "#pragma GCC pop_options\n"

end Leanleet
