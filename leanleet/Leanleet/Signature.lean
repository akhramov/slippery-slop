/-!
The functions that a problem asks for: read from LeetCode's C, written as Lean, and the C between the two.

LeetCode's C has lengths as arguments of their own, by convention: `int* nums, int numsSize`, and
`int* returnSize` for the result.

Mostly it is one function. A class is a `typedef struct` with a function that creates it, one for each
method, and one that frees it. In Lean that is a type and functions that return the new state.
-/

namespace Leanleet

inductive Ty where
  | int | uint | long | bool | double | char | string | list | tree
  | array (elem : Ty)
  deriving BEq, Repr, Inhabited

structure Param where
  name : String
  ty : Ty
  /-- The C expressions for the length, and for the array of the lengths of the rows. -/
  size : String := ""
  sizes : String := ""
  deriving Repr, Inhabited

inductive Role where
  | plain | create | method | free
  deriving BEq, Repr, Inhabited

structure Function where
  /-- In C and in Lean. -/
  name : String
  leanName : String
  kind : Role := .plain
  /-- What C calls the object of a method. -/
  self : String := ""
  params : List Param
  /-- `none` if it returns nothing: it changes the object, or else its first array, list or tree. -/
  result : Option Ty
  /-- The arguments for the length of the result, and for those of its rows. -/
  size : String := ""
  sizes : String := ""
  /-- As in C. -/
  header : String
  deriving Repr, Inhabited

structure Signature where
  /-- The class, if it is one. -/
  cls : Option String
  functions : List Function
  deriving Repr, Inhabited

/-! ### Reading -/

private partial def dropComments : List Char → List Char
  | '/' :: '*' :: cs =>
    let rec close : List Char → List Char
      | '*' :: '/' :: cs => cs
      | _ :: cs => close cs
      | [] => []
    ' ' :: dropComments (close cs)
  | '/' :: '/' :: cs => dropComments (cs.dropWhile (· != '\n'))
  | c :: cs => c :: dropComments cs
  | [] => []

private def isWord (c : Char) : Bool := c.isAlphanum || c == '_'

private partial def tokens : List Char → List String
  | [] => []
  | c :: cs =>
    if c.isWhitespace then tokens cs
    else if isWord c then
      String.ofList (c :: cs.takeWhile isWord) :: tokens (cs.dropWhile isWord)
    else c.toString :: tokens cs

/-- A type with its name, such as `const int ** grid`. -/
private structure CVar where
  base : String
  stars : Nat
  name : String

private def cvar (ts : List String) : Except String CVar := do
  let words := ts.filter fun t => t != "*" && t != "const" && t != "struct" && t != "[" && t != "]"
  let stars := ts.countP fun t => t == "*" || t == "["
  let some name := words.getLast? | throw "an argument without a name"
  return { base := " ".intercalate words.dropLast, stars, name }

private def splitOn (ts : List String) (sep : String) : List (List String) :=
  ts.foldr (init := [[]]) fun t acc => match acc with
    | a :: as => if t == sep then [] :: a :: as else (t :: a) :: as
    | [] => [[t]]

private def base : String → Except String Ty
  | "int" | "int32_t" => return .int
  | "unsigned int" | "unsigned" | "uint32_t" => return .uint
  | "long" | "long long" | "long int" | "long long int" | "int64_t" => return .long
  | "bool" => return .bool
  | "double" => return .double
  | "char" => return .char
  | "ListNode" => return .list
  | "TreeNode" => return .tree
  | t => throw s!"leanleet does not know the type `{t}`."

private def array (n : Nat) (t : Ty) : Ty := (List.range n).foldl (fun t _ => .array t) t

/-- A type with the number of its lengths, which says what the stars of `char*` are. -/
private def ty (v : CVar) (lengths : Nat) : Except String Ty := do
  let b ← base v.base
  let stars ← match b with
    | .list | .tree =>
      if v.stars == 0 then throw s!"leanleet does not know what `{v.name}` is." else pure (v.stars - 1)
    | _ => pure v.stars
  if stars == lengths then return array stars b
  if b == .char && stars == lengths + 1 then return array lengths .string
  throw s!"leanleet does not know what `{v.name}` is, as it has {stars} stars and {lengths} lengths."

private partial def params : List CVar → Except String (List Param)
  | [] => return []
  | v :: vs => do
    let isSize (w : CVar) := w.base == "int" && w.stars == 0 && w.name.endsWith "Size"
    let isSizes (w : CVar) := w.base == "int" && w.stars == 1 && w.name.endsWith "ColSize"
    if v.stars == 0 then return { name := v.name, ty := ← ty v 0 } :: (← params vs)
    match vs with
    | n :: m :: rest =>
      if isSize n && isSizes m then
        return { name := v.name, ty := ← ty v 2, size := n.name, sizes := m.name } :: (← params rest)
      if isSize n then return { name := v.name, ty := ← ty v 1, size := n.name } :: (← params (m :: rest))
      return { name := v.name, ty := ← ty v 0 } :: (← params vs)
    | [n] =>
      if isSize n then return [{ name := v.name, ty := ← ty v 1, size := n.name }]
      return { name := v.name, ty := ← ty v 0 } :: (← params vs)
    | [] => return [{ name := v.name, ty := ← ty v 0 }]

private def keywords : List String :=
  ["at", "by", "def", "do", "else", "end", "example", "extends", "finally", "for", "from", "fun", "have",
   "if", "in", "infix", "instance", "let", "local", "macro", "match", "mut", "namespace", "notation",
   "open", "postfix", "prefix", "private", "return", "section", "set_option", "show", "structure",
   "suffices", "then", "theorem", "try", "unless", "universe", "variable", "where", "with"]

private def leanName (n : String) : String := if keywords.contains n then s!"«{n}»" else n

/-- The part of a file up to the next `;` or body, whether that body has anything in it, and the rest. -/
private def nextItem (ts : List String) : List String × Bool × List String :=
  let head := ts.takeWhile fun t => t != "{" && t != ";"
  let rec skip (depth : Nat) (any : Bool) : List String → Bool × List String
    | [] => (any, [])
    | "{" :: ts => skip (depth + 1) (any || depth > 0) ts
    | "}" :: ts => if depth ≤ 1 then (any, ts) else skip (depth - 1) any ts
    | _ :: ts => skip depth true ts
  match ts.drop head.length with
  | "{" :: rest => (head, skip 0 false ("{" :: rest))
  | rest => (head, false, rest.drop 1)

private def notTheStart : String :=
  "leanleet cannot tell what this problem asks for, as the C has been changed. \
    Put back what LeetCode starts with in C, and choose Lean4 again."

/-- What a function changes that returns nothing. -/
private def Function.changed (f : Function) : Option Param :=
  (f.params.find? (·.ty matches .array _)) <|> f.params.find? (·.ty matches .list | .tree)

private def function (cls : Option String) (head : List String) : Except String Function := do
  let inside := (head.dropWhile (· != "(")).drop 1
  if inside.getLast? != some ")" then throw "leanleet could not find the function in LeetCode's C."
  let f ← cvar (head.takeWhile (· != "("))
  let args := (splitOn inside.dropLast ",").filter fun a => !a.isEmpty && a != ["void"]
  let all ← args.mapM cvar
  let isResult (v : CVar) := v.base == "int" && v.stars > 0 && v.name.startsWith "ret" &&
    (v.name.endsWith "Size" || v.name.endsWith "Sizes")
  let (results, all) := all.partition isResult
  let result ← if f.base == "void" && f.stars == 0 then pure none
    else if cls == some f.base && f.stars == 1 then pure none
    else some <$> ty f results.length
  let header := [("* ", "*"), (" (", "("), ("( ", "("), (" )", ")"), (" ,", ",")].foldl
    (fun h (a, b) => h.replace a b) (" ".intercalate head)
  let fn : Function := {
    name := f.name, leanName := leanName f.name, params := [], result, header
    size := (results[0]?.map (·.name)).getD "", sizes := (results[1]?.map (·.name)).getD "" }
  let some cls := cls
    | let ps ← params all
      let fn := { fn with params := ps }
      if result.isNone && fn.changed.isNone then
        throw "This problem changes its argument in place, which leanleet can do only with arrays, lists and trees."
      return fn
  -- `lRUCacheGet` is `get` of `LRUCache`.
  let short := (f.name.drop cls.length).toString
  if (f.name.take cls.length).toString.toLower != cls.toLower || short.isEmpty then throw notTheStart
  let leanName := s!"{cls}.{leanName ((short.take 1).toString.toLower ++ (short.drop 1).toString)}"
  if f.base == cls then
    return { fn with kind := .create, leanName, params := ← params all }
  match all with
  | obj :: rest =>
    if obj.base != cls || obj.stars != 1 then throw notTheStart
    let kind := if short == "Free" && rest.isEmpty && result.isNone then .free else .method
    return { fn with kind, leanName, self := obj.name, params := ← params rest }
  | [] => throw notTheStart

/-- Reads the C that LeetCode starts with. -/
def parseSignature (c : String) : Except String Signature := do
  let mut ts := (tokens (dropComments c.toList)).filter fun t => t != "static" && t != "inline"
  let mut cls := none
  let mut heads := #[]
  let mut written := false
  while !ts.isEmpty do
    let (head, body, rest) := nextItem ts
    if head.head? == some "typedef" then
      -- The name comes after the body.
      if cls.isSome then throw notTheStart
      cls := rest.head?
      ts := rest.drop 2
    else
      if head.contains "(" then
        heads := heads.push head
        written := written || body
      ts := rest
  if heads.isEmpty then throw "leanleet could not find the function in LeetCode's C."
  -- Which of several functions is LeetCode's shows only as long as they are empty.
  if heads.size > 1 && written then throw notTheStart
  let functions ← heads.toList.mapM (function cls)
  if cls.isSome && !(functions.any (·.kind == .create)) then throw notTheStart
  return { cls, functions }

/-- On one line, from which `parseSignature` gets the same again. -/
def Signature.header (s : Signature) : String :=
  let all := "; ".intercalate (s.functions.map (·.header))
  match s.cls with
  | some c => s!"typedef struct \{} {c}; {all};"
  | none => if s.functions.length == 1 then all else all ++ ";"

/-! ### Lean -/

private def Ty.lean (t : Ty) (inner : Bool := false) : String :=
  match t with
  | .int | .long => "Int"
  | .uint => "Nat"
  | .bool => "Bool"
  | .double => "Float"
  | .char => "Char"
  | .string => "String"
  | .list => if inner then "(List Int)" else "List Int"
  | .tree => "TreeNode"
  | .array e => if inner then s!"(Array {e.lean true})" else s!"Array {e.lean true}"

private def Ty.hasTree : Ty → Bool
  | .tree => true
  | .array e => e.hasTree
  | _ => false

private def Function.leanResult (f : Function) (cls : Option String) : String :=
  match f.kind, f.result with
  | .method, some t => s!"{t.lean true} × {cls.getD ""}"
  | .plain, r => ((r <|> f.changed.map (·.ty)).getD .int).lean
  | _, _ => cls.getD ""

/-- Those that there is Lean for. -/
def Signature.inLean (s : Signature) : List Function := s.functions.filter (·.kind != .free)

/-- What to start from. -/
def Signature.stub (s : Signature) : String := Id.run do
  let mut out := ""
  let types := s.functions.flatMap fun f => f.params.map (·.ty) ++ f.result.toList
  if types.any (·.hasTree) then
    out := out ++ "inductive TreeNode where\n  | nil\n  | node (val : Int) (left right : TreeNode)\n\n"
  if let some c := s.cls then
    out := out ++ s!"/-- The state. Each method returns the new one. -/\nstructure {c} where\n\n"
  let defs := s.inLean.map fun f =>
    let note := if f.kind == .plain && f.result.isNone then
      s!"/-- The result is what `{(f.changed.map (·.name)).getD ""}` is to become. -/\n" else ""
    let self := if f.kind == .method then s!" ({leanName f.self} : {s.cls.getD ""})" else ""
    let ps := f.params.map fun p => s!" ({leanName p.name} : {p.ty.lean})"
    note ++ s!"def {f.leanName}{self}{String.join ps} : {f.leanResult s.cls} :=\n  sorry\n"
  return out ++ "\n".intercalate defs

/-- The name in C of what `adapter` makes of a function. -/
private def exported (i : Nat) : String := s!"leanleet_solution{i}"

def Signature.exported (s : Signature) : List String := (List.range s.inLean.length).map Leanleet.exported

/-- What goes after the solution, in three lines for each function. It is an error there if the solution's
type is not the right one.

One without arguments gets one, as it would be a variable in C otherwise. The state goes in and out in pairs, as Lean passes some types as something else than objects when they are on
their own, and the C does not know what the state is. -/
def Signature.adapter (s : Signature) : String :=
  String.join <| s.inLean.zipIdx.map fun (f, i) =>
    let c := s.cls.getD ""
    let self := f.kind == .method
    let result := f.leanResult s.cls
    let type := " → ".intercalate ((if self then [c] else []) ++ f.params.map (·.ty.lean) ++ [result])
    let ps := String.join (f.params.zipIdx.map fun (_, i) => s!" a{i}")
    let binders := (if self then s!" (s : {c} × Unit)" else if f.params.isEmpty then " (_ : Unit)" else "") ++
      String.join (f.params.zipIdx.map fun (p, i) => s!" (a{i} : {p.ty.lean})")
    let call := s!"(_root_.{f.leanName} : {type}){if self then " s.1" else ""}{ps}"
    let (out, call) := if f.kind == .plain || (self && f.result.isSome) then (result, call)
      else (s!"Unit × {c}", s!"((), {call})")
    s!"\n@[export {Leanleet.exported i}] def Leanleet.solution{i}{binders} : {out} :=\n  {call}\n"

/-! ### C -/

private def Ty.c : Ty → String
  | .int => "int"
  | .uint => "unsigned"
  | .long => "long long"
  | .bool => "bool"
  | .double => "double"
  | .char => "char"
  | .string => "char*"
  | .list => "struct ListNode*"
  | .tree => "struct TreeNode*"
  | .array e => e.c ++ "*"

/-- Whether it is passed as it is, and not as an object. -/
private def Ty.unboxed : Ty → Bool
  | .bool | .double | .char => true
  | _ => false

/-- The object for the C expression `e`. -/
private def Ty.toObject (t : Ty) (e size sizes : String) (depth : Nat := 0) : String :=
  match t with
  | .int | .long => s!"lean_int64_to_int({e})"
  | .uint => s!"lean_usize_to_nat({e})"
  | .bool => s!"lean_box({e})"
  | .double => s!"lean_box_float({e})"
  | .char => s!"lean_box_uint32((unsigned char){e})"
  | .string => s!"lean_mk_string({e})"
  | .list => s!"lc_list_in({e})"
  | .tree => s!"lc_tree_in({e})"
  | .array el =>
    let (i, a) := (s!"i{depth}", s!"a{depth}")
    let item := el.toObject s!"{e}[{i}]" s!"{sizes}[{i}]" "" (depth + 1)
    s!"(\{size_t n{depth}={size};lean_object*{a}=lean_alloc_array(n{depth},n{depth});\
      for(size_t {i}=0;{i}<n{depth};{i}++)lean_array_cptr({a})[{i}]={item};{a};})"

/-- The C value of the object `e`. `size` and `sizes` are where the lengths go. -/
private def Ty.ofObject (t : Ty) (e size sizes : String) (depth : Nat := 0) : String :=
  match t with
  | .int => s!"(int)lc_int({e})"
  | .long => s!"lc_int({e})"
  | .uint => s!"(unsigned)lean_uint64_of_nat({e})"
  | .bool => s!"(bool)lean_unbox({e})"
  | .double => s!"lean_unbox_float({e})"
  | .char => s!"(char)lean_unbox_uint32({e})"
  | .string => s!"lc_str({e})"
  | .list => s!"lc_list_out({e})"
  | .tree => s!"lc_tree_out({e})"
  | .array el =>
    let (i, n, a, r) := (s!"i{depth}", s!"n{depth}", s!"a{depth}", s!"r{depth}")
    let rows := if sizes.isEmpty then "" else s!"{sizes}=malloc(({n}+1)*sizeof(int));"
    let item := el.ofObject s!"{a}[{i}]" s!"{sizes}[{i}]" "" (depth + 1)
    s!"(\{size_t {n}=lean_array_size({e});lean_object**{a}=lean_array_cptr({e});{size}={n};{rows}\
      {el.c}*{r}=malloc(({n}+1)*sizeof({el.c}));for(size_t {i}=0;{i}<{n};{i}++){r}[{i}]={item};{r};})"

/-- Puts the object `e` in the place of the array `to`. -/
private def Ty.store (t : Ty) (e to size sizes : String) (depth : Nat := 0) : String :=
  match t with
  | .array el =>
    let (i, a) := (s!"i{depth}", s!"a{depth}")
    let item := match el with
      | .array _ => el.store s!"{a}[{i}]" s!"{to}[{i}]" s!"{sizes}[{i}]" "" (depth + 1)
      | _ => s!"{to}[{i}]={el.ofObject s!"{a}[{i}]" "" ""};"
    s!"\{lean_object**{a}=lean_array_cptr({e});\
      for(size_t {i}=0;{i}<lean_array_size({e})&&{i}<(size_t){size};{i}++)\{{item}}}"
  -- C has the first node, so that one has to stay the first.
  | .list | .tree => s!"\{{t.c} lc_v={t.ofObject e "" ""};if({to}&&lc_v)*{to}=*lc_v;}"
  | _ => ""

private def Function.wrapper (f : Function) (cls exported : String) : String := Id.run do
  let mut out := s!"{f.header}\{leanleet_start();"
  if f.kind == .free then
    return out ++ s!"lean_dec({f.self}->state);free({f.self});}\n"
  let mut args := []
  if f.kind == .method then
    -- It gives its state away, so that Lean can change that in place.
    out := out ++ s!"lean_object*lc_s=lean_alloc_ctor(0,2,0);lean_ctor_set(lc_s,0,{f.self}->state);\
      lean_ctor_set(lc_s,1,lean_box(0));"
    args := ["lc_s"]
  for (p, i) in f.params.zipIdx do
    if p.ty.unboxed then
      args := args ++ [if p.ty == .char then s!"(unsigned char){p.name}" else p.name]
    else
      out := out ++ s!"lean_object*lc_p{i}={p.ty.toObject p.name p.size p.sizes};"
      args := args ++ [s!"lc_p{i}"]
  if args.isEmpty then args := ["lean_box(0)"]
  let call := s!"{exported}({", ".intercalate args})"
  let value (t : Ty) (e : String) := t.ofObject e s!"*{f.size}" (if f.sizes.isEmpty then "" else s!"(*{f.sizes})")
  let state (to : String) := s!"{to}->state=lean_ctor_get(lc_r,1);lean_inc({to}->state);"
  match f.kind, f.result with
  | .create, _ =>
    return out ++ s!"lean_object*lc_r={call};{cls}*lc_o=malloc(sizeof({cls}));{state "lc_o"}\
      lean_dec(lc_r);return lc_o;}\n"
  | .method, none => return out ++ s!"lean_object*lc_r={call};{state f.self}lean_dec(lc_r);}\n"
  | .method, some t =>
    return out ++ s!"lean_object*lc_r={call};{state f.self}{t.c} lc_v={value t "lean_ctor_get(lc_r,0)"};\
      lean_dec(lc_r);return lc_v;}\n"
  | _, some t =>
    if t.unboxed then return out ++ s!"return {call};}\n"
    return out ++ s!"lean_object*lc_r={call};{t.c} lc_v={value t "lc_r"};lean_dec(lc_r);return lc_v;}\n"
  | _, none =>
    let p := f.changed.getD default
    return out ++ s!"lean_object*lc_r={call};{p.ty.store "lc_r" p.name p.size p.sizes}lean_dec(lc_r);}\n"

/-- What LeetCode calls. -/
def Signature.wrapper (s : Signature) : String := Id.run do
  let cls := s.cls.getD ""
  let mut out := if s.cls.isSome then s!"typedef struct\{lean_object*state;}{cls};\n" else ""
  let mut exported := s.exported
  for f in s.functions do
    out := out ++ f.wrapper cls (exported.headD "")
    if f.kind != .free then exported := exported.drop 1
  return out

end Leanleet
