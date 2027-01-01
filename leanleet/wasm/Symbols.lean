import Std.Data.HashSet

/-!
Lean's interpreter looks up the compiled functions of Lean's library by name, with `dlsym`. A WebAssembly
module cannot be asked for that, so this makes C with a table of them.

Calling a function in WebAssembly as another type than its own fails, and the linker warns about it. So the
table has the real declarations, from the C that Lean made.
-/

/-- FNV-1a -/
def hash (s : String) : UInt64 :=
  s.toUTF8.foldl (fun h b => (h ^^^ b.toUInt64) * 0x100000001b3) 0xcbf29ce484222325

structure Symbols where
  /-- Names, and declarations. -/
  functions : Array (String × String) := #[]
  /-- Their type does not matter, only where they are. -/
  data : Array String := #[]

/-- Takes up `LEAN_EXPORT lean_object* l_f(lean_object* v_x_1_){` or `LEAN_EXPORT lean_object* l_c;`. -/
def Symbols.add (s : Symbols) (line : String) : Symbols := Id.run do
  let words := line.splitOn " "
  let some "LEAN_EXPORT" := words[0]? | return s
  let words := (words.drop 1).filter (· != "const")
  let type :: name :: _ := words | return s
  if line.endsWith "){" then
    let name := (name.splitOn "(").headD ""
    let arguments := "(".intercalate ((line.splitOn "(").drop 1)
    return { s with functions := s.functions.push (name, s!"{type} {name}({arguments.dropEnd 1};") }
  if line.endsWith ";" && !name.contains '(' then
    return { s with data := s.data.push ((name.splitOn ";").headD "") }
  return s

def table (s : Symbols) : Except String String := do
  let all := s.functions.foldl (init := Std.HashSet.emptyWithCapacity) (·.insert ·.1)
  -- The interpreter prefers the one for boxed values.
  let functions := s.functions.filter (!all.contains s!"{·.1}___boxed")
  let data := s.data.filter (!all.contains ·)
  let names := functions.map (·.1) ++ data |>.map (fun n => (hash n, n)) |>.qsort (·.1 < ·.1)
  for i in [1:names.size] do
    if names[i - 1]!.1 == names[i]!.1 then throw s!"{names[i - 1]!.2} and {names[i]!.2} have the same hash"
  return "#include <lean/lean.h>\n"
    ++ String.join (functions.map (·.2 ++ "\n")).toList
    ++ String.join (data.map (s!"extern char {·}[];\n")).toList
    ++ "static const uint64_t hashes[] = {" ++ String.join (names.map (s!"{·.1}u,")).toList ++ "};\n"
    ++ "static void *const places[] = {" ++ String.join (names.map (s!"(void *){·.2},")).toList ++ "};\n"
    ++ "void *leanleet_symbol(const char *name) {
  uint64_t h = 0xcbf29ce484222325u;
  for (; *name; name++) h = (h ^ (uint8_t)*name) * 0x100000001b3u;
  size_t lo = 0, hi = sizeof hashes / sizeof *hashes;
  while (lo < hi) {
    size_t middle = (lo + hi) / 2;
    if (hashes[middle] < h) lo = middle + 1; else hi = middle;
  }
  return lo < sizeof hashes / sizeof *hashes && hashes[lo] == h ? places[lo] : NULL;
}
"

/-- OUT, and then Lean's C. -/
def main (args : List String) : IO UInt32 := do
  let out :: files := args | return 2
  let mut s : Symbols := {}
  for file in files do
    for line in (← IO.FS.readFile file).splitOn "\n" do
      s := s.add line
  IO.FS.writeFile out (← IO.ofExcept (table s))
  return 0
