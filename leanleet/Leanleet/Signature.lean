/-!
The function that a problem asks for: read from LeetCode's C, written as Lean, and the C between the two.

LeetCode's C has lengths as arguments of their own, by convention: `int* nums, int numsSize`, and
`int* returnSize` for the result.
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

structure Signature where
  name : String
  params : List Param
  /-- `none` if it changes its first array instead. -/
  result : Option Ty
  /-- As in C. -/
  header : String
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

/-- Reads the C that LeetCode starts with. -/
def parseSignature (c : String) : Except String Signature := do
  let ts := tokens (dropComments c.toList)
  if ts.contains "typedef" then
    throw "This problem asks for a class, which leanleet cannot do yet."
  let head := ts.takeWhile fun t => t != "{" && t != ";"
  let before := head.takeWhile (· != "(")
  let inside := (head.dropWhile (· != "(")).drop 1
  if inside.getLast? != some ")" then throw "leanleet could not find the function in LeetCode's C."
  let f ← cvar before
  let args := (splitOn inside.dropLast ",").filter fun a => !a.isEmpty && a != ["void"]
  let all ← args.mapM cvar
  let isResult (v : CVar) := v.name == "returnSize" || v.name == "returnColumnSizes"
  let lengths := (all.filter isResult).length
  let ps ← params (all.filter (!isResult ·))
  let result ← if f.base == "void" && f.stars == 0 then pure none else some <$> ty f lengths
  if result.isNone && !(ps.any fun p => p.ty matches .array _) then
    throw "This problem changes its argument in place, which leanleet can do only with arrays."
  let header := [("* ", "*"), (" (", "("), ("( ", "("), (" )", ")"), (" ,", ",")].foldl
    (fun h (a, b) => h.replace a b) (" ".intercalate head)
  return { name := f.name, params := ps, result, header }

/-! ### Lean -/

private def keywords : List String :=
  ["at", "by", "def", "do", "else", "end", "example", "extends", "finally", "for", "from", "fun", "have",
   "if", "in", "infix", "instance", "let", "local", "macro", "match", "mut", "namespace", "notation",
   "open", "postfix", "prefix", "private", "return", "section", "set_option", "show", "structure",
   "suffices", "then", "theorem", "try", "unless", "universe", "variable", "where", "with"]

private def leanName (n : String) : String := if keywords.contains n then s!"«{n}»" else n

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

/-- The array that the function changes. -/
private def Signature.changed (s : Signature) : Option Param :=
  s.params.find? fun p => p.ty matches .array _

private def Signature.leanResult (s : Signature) : String :=
  ((s.result <|> s.changed.map (·.ty)).getD .int).lean

/-- What to start from. -/
def Signature.stub (s : Signature) : String := Id.run do
  let mut out := ""
  if s.params.any (·.ty.hasTree) || s.result.any (·.hasTree) then
    out := out ++ "inductive TreeNode where\n  | nil\n  | node (val : Int) (left right : TreeNode)\n\n"
  if s.result.isNone then
    out := out ++ s!"/-- The result is what `{(s.changed.map (·.name)).getD ""}` is to become. -/\n"
  let ps := s.params.map fun p => s!" ({leanName p.name} : {p.ty.lean})"
  return out ++ s!"def {leanName s.name}{String.join ps} : {s.leanResult} :=\n  sorry\n"

/-- What goes after the solution. It is an error there if the solution's type is not the right one. -/
def Signature.adapter (s : Signature) : String :=
  let type := " → ".intercalate (s.params.map (·.ty.lean) ++ [s.leanResult])
  let ps := String.join (s.params.zipIdx.map fun (_, i) => s!" a{i}")
  let binders := String.join (s.params.zipIdx.map fun (p, i) => s!" (a{i} : {p.ty.lean})")
  s!"\n@[export leanleet_solution] def Leanleet.solution{binders} : {s.leanResult} :=\n  \
    ({leanName s.name} : {type}){ps}\n"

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
  | _ => ""

/-- The function that LeetCode calls. -/
def Signature.wrapper (s : Signature) : String := Id.run do
  let mut out := s!"{s.header}\{leanleet_start();"
  let mut args := []
  for (p, i) in s.params.zipIdx do
    if p.ty.unboxed then
      args := args ++ [if p.ty == .char then s!"(unsigned char){p.name}" else p.name]
    else
      out := out ++ s!"lean_object*p{i}={p.ty.toObject p.name p.size p.sizes};"
      args := args ++ [s!"p{i}"]
  let call := s!"leanleet_solution({", ".intercalate args})"
  match s.result with
  | some t =>
    if t.unboxed then return out ++ s!"return {call};}\n"
    let value := t.ofObject "r" "*returnSize" (if t matches .array (.array _) then "(*returnColumnSizes)" else "")
    return out ++ s!"lean_object*r={call};{t.c} v={value};lean_dec(r);return v;}\n"
  | none =>
    let p := s.changed.getD default
    return out ++ s!"lean_object*r={call};{p.ty.store "r" p.name p.size p.sizes}lean_dec(r);}\n"

end Leanleet
