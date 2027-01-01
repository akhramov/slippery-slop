import Lean.Data.Json

/-!
The functions that a problem asks for, read from the C that LeetCode starts with. `Glue` writes them as Lean,
and the C between the two.

LeetCode's C has lengths as arguments of their own, by convention: `int* nums, int numsSize`, and
`int* returnSize` for the result.

Mostly it is one function. A class is a `struct` with a function that creates it, one for each method, and
one that frees it. Some types and functions that LeetCode has are only in the comments.
-/

namespace Leanleet

inductive Ty where
  | int | uint | long | ulong | bool | double | char | string | list | tree
  | array (elem : Ty)
  /-- All nodes that can be reached from one of a `struct` with pointers, that one first. -/
  | graph (name : String)
  /-- One of the nodes of a graph, or none. -/
  | pointer (name : String)
  /-- An object that LeetCode has functions for. -/
  | opaque (name : String)
  | nested | iterator
  deriving BEq, Repr, Inhabited

structure Param where
  name : String
  ty : Ty
  /-- The C expressions for the length, and for the array of the lengths of the rows. It is the length of
  all rows if it starts with `=`. -/
  size : String := ""
  sizes : String := ""
  deriving Repr, Inhabited

inductive Field where
  | value (ty : Ty)
  | pointer
  /-- An array, and the name of the field with its length. -/
  | pointers (count : String)
  deriving Repr, Inhabited

/-- A `struct` with pointers to others of the same. -/
structure Struct where
  name : String
  fields : List (String × Field)
  deriving Repr, Inhabited

/-- A function of LeetCode's that the solution can call. -/
structure Api where
  name : String
  /-- The type of the object that it is for, if any. -/
  of : Option String
  params : List Param
  result : Ty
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
  /-- Whether it changes its first array and returns how much of that to keep. -/
  keeps : Bool := false
  /-- The arguments for the length of the result, and for those of its rows. -/
  size : String := ""
  sizes : String := ""
  /-- As in C. -/
  header : String
  deriving Repr, Inhabited

structure Signature where
  /-- The class, if it is one, and whether C calls it `struct`. -/
  cls : Option String
  isStruct : Bool := false
  functions : List Function
  structs : List Struct := []
  apis : List Api := []
  /-- The C that this is from. -/
  source : String
  deriving Repr, Inhabited

/-- What a function changes that returns nothing. -/
def Function.changed (f : Function) : Option Param :=
  (f.params.find? (·.ty matches .array _)) <|> f.params.find? (·.ty matches .list | .tree)

/-- The functions that do not belong to an object, which the solution gets as arguments. -/
def Signature.free (s : Signature) : List Api := s.apis.filter (·.of.isNone)

def Signature.struct? (s : Signature) (name : String) : Option Struct := s.structs.find? (·.name == name)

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

/-- The lines of the comments, without the stars before them. -/
private partial def commentLines (c : String) : List String :=
  let rec go : List Char → List Char
    | '/' :: '*' :: cs => block cs
    | '/' :: '/' :: cs => cs.takeWhile (· != '\n') ++ '\n' :: go (cs.dropWhile (· != '\n'))
    | _ :: cs => go cs
    | [] => []
  (String.ofList (go c.toList)).splitOn "\n" |>.map fun l =>
    ((l.trimAsciiStart.toString.dropWhile (· == '*')).toString.splitOn "//").head!
where
  block : List Char → List Char
    | '*' :: '/' :: cs => '\n' :: commentsOf cs
    | c :: cs => c :: block cs
    | [] => []
  commentsOf (cs : List Char) : List Char := ("\n".intercalate (commentLines (String.ofList cs))).toList

/-- A type with its name, such as `const int ** grid`. -/
private structure CVar where
  base : String
  stars : Nat
  name : String

private def cvar (ts : List String) : Except String CVar := do
  let words := ts.filter fun t => !["*", "const", "struct", "[", "]"].contains t
  let stars := ts.countP fun t => t == "*" || t == "["
  let some name := words.getLast? | throw "an argument without a name"
  return { base := " ".intercalate words.dropLast, stars, name }

private def splitOn (ts : List String) (sep : String) : List (List String) :=
  ts.foldr (init := [[]]) fun t acc => match acc with
    | a :: as => if t == sep then [] :: a :: as else (t :: a) :: as
    | [] => [[t]]

private def scalar? : String → Option Ty
  | "int" | "int32_t" => some .int
  | "unsigned int" | "unsigned" | "uint32_t" => some .uint
  | "long" | "long long" | "long int" | "long long int" | "int64_t" => some .long
  | "unsigned long" | "unsigned long long" | "uint64_t" | "size_t" => some .ulong
  | "bool" => some .bool
  | "double" => some .double
  | "char" => some .char
  | _ => none

/-- The types of LeetCode's that there are in this problem. -/
private structure Known where
  structs : List Struct
  opaques : List String

private def base (known : Known) (t : String) : Except String Ty := do
  if let some t := scalar? t then return t
  match t with
  | "ListNode" => return .list
  | "TreeNode" => return .tree
  | "NestedInteger" => return .nested
  | "Iterator" => return .iterator
  | _ =>
    if known.structs.any (·.name == t) then return .graph t
    if known.opaques.contains t then return .opaque t
    throw s!"leanleet does not know the type `{t}`."

private def array (n : Nat) (t : Ty) : Ty := (List.range n).foldl (fun t _ => .array t) t

/-- A type with the number of its lengths, which says what the stars of `char*` are. -/
private def ty (known : Known) (v : CVar) (lengths : Nat) : Except String Ty := do
  let b ← base known v.base
  let stars ← if (scalar? v.base).isSome then pure v.stars
    else if v.stars == 0 then throw s!"leanleet does not know what `{v.name}` is." else pure (v.stars - 1)
  if stars == lengths then
    if lengths > 0 && (b matches .graph _ | .opaque _ | .iterator) then
      throw s!"leanleet cannot do arrays of `{v.base}`, such as `{v.name}`."
    return array stars b
  if b == .char && stars == lengths + 1 then return array lengths .string
  throw s!"leanleet does not know what `{v.name}` is, as it has {stars} stars and {lengths} lengths."

private partial def params (known : Known) : List CVar → Except String (List Param)
  | [] => return []
  | v :: vs => do
    let isInt (w : CVar) := w.base == "int" && w.stars == 0
    let isSize (w : CVar) := isInt w && w.name.endsWith "Size"
    let isCols (w : CVar) := w.base == "int" && w.stars ≤ 1 && (w.name.endsWith "ColSize" || w.name.endsWith "ColSizes")
    let one (n : Nat) (size sizes : String) (rest : List CVar) := do
      return { name := v.name, ty := ← ty known v n, size, sizes } :: (← params known rest)
    if v.stars == 0 then return ← one 0 "" "" vs
    match vs with
    | n :: m :: rest =>
      if isSize n && isCols m then return ← one 2 n.name ((if m.stars == 0 then "=" else "") ++ m.name) rest
    | _ => pure ()
    match vs with
    | n :: rest =>
      -- Problems of old call it `m` or `n`.
      if isSize n || (isInt n && v.stars == 1 && ["int", "double"].contains v.base && ["m", "n"].contains n.name) then
        return ← one 1 n.name "" rest
    | [] => pure ()
    one 0 "" "" vs

private def keywords : List String :=
  ["at", "by", "def", "do", "else", "end", "example", "extends", "finally", "for", "from", "fun", "have",
   "if", "in", "infix", "instance", "let", "local", "macro", "match", "mut", "namespace", "notation",
   "open", "postfix", "prefix", "private", "return", "section", "set_option", "show", "structure",
   "suffices", "then", "theorem", "try", "unless", "universe", "variable", "where", "with"]

def leanName (n : String) : String := if keywords.contains n then s!"«{n}»" else n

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

private def arguments (head : List String) : Except String (List CVar) := do
  let inside := (head.dropWhile (· != "(")).drop 1
  if inside.getLast? != some ")" then throw "leanleet could not find the function in LeetCode's C."
  ((splitOn inside.dropLast ",").filter fun a => !a.isEmpty && a != ["void"]).mapM cvar

/-- The `struct`s in some C that have pointers to themselves. -/
private partial def structs : List String → List Struct
  | "struct" :: name :: "{" :: ts =>
    let body := ts.takeWhile (· != "}")
    let rest := structs (ts.drop body.length)
    match fields name body with
    | some fs =>
      if ["ListNode", "TreeNode", "NestedInteger", "Iterator"].contains name || fs.all (·.2 matches .value _) then rest
      else { name, fields := fs } :: rest
    | none => rest
  | _ :: ts => structs ts
  | [] => []
where
  fields (name : String) (body : List String) : Option (List (String × Field)) := do
    let vars ← (splitOn body ";").filter (!·.isEmpty) |>.mapM fun ts => do
      -- `struct Node *left, *right`
      let parts := splitOn ts ","
      let first ← (cvar (← parts.head?)).toOption
      let more ← (parts.drop 1).mapM fun p => (cvar p).toOption
      return first :: more.map ({ · with base := first.base })
    let vars := vars.flatten
    let isCount (v : CVar) := v.base == "int" && v.stars == 0 &&
      (v.name.startsWith "num" || v.name.endsWith "Count" || v.name.endsWith "Size")
    let lists := vars.filter fun v => v.base == name && v.stars == 2
    if lists.length > 1 then none
    let count := if lists.isEmpty then none else vars.find? isCount
    vars.filterMapM fun v => do
      if some v.name == count.map (·.name) then return none
      if v.base == name && v.stars == 1 then return some (v.name, .pointer)
      if v.base == name && v.stars == 2 then return some (v.name, .pointers (← count).name)
      if v.stars != 0 then none
      return some (v.name, .value (← scalar? v.base))

/-- A function that is declared on a line of a comment, such as `bool isBadVersion(int version);`. -/
private def api (line : String) : Option Api := do
  let ts := tokens line.toList
  if ts.getLast? != some ";" || ts.contains "=" || !ts.contains "(" then none
  let f ← (cvar (ts.takeWhile (· != "("))).toOption
  let result ← scalar? f.base
  if f.stars != 0 then none
  let args ← (arguments ts.dropLast).toOption
  let (of, args) ← match args with
    | [] => pure (none, [])
    | a :: rest =>
      -- It can be without a name there.
      let t := if a.base.isEmpty then a.name else a.base
      if a.stars == 1 && (scalar? t).isNone then pure (some t, rest) else pure (none, a :: rest)
  let params ← args.mapM fun a => do
    if a.stars != 0 then none
    return { name := a.name, ty := ← scalar? a.base : Param }
  return { name := f.name, of, params, result }

/-- They return how much of their first array to keep. The C does not say so. -/
private def keeping : List String := ["removeDuplicates", "removeElement", "compress"]

/-- They are about the nodes themselves, and a list can go round in them. The C does not say so either. -/
private def sharing : List String := ["hasCycle", "detectCycle", "getIntersectionNode"]

private def listNode : Struct := { name := "ListNode", fields := [("val", .value .int), ("next", .pointer)] }

private def function (known : Known) (cls : Option (String × String)) (head : List String) :
    Except String Function := do
  let f ← cvar (head.takeWhile (· != "("))
  let isResult (v : CVar) := v.base == "int" && v.stars > 0 && (v.name == "columnSizes" ||
    (v.name.startsWith "ret" && (v.name.endsWith "Size" || v.name.endsWith "Sizes")))
  let (results, all) := (← arguments head).partition isResult
  let isCreate := cls.any (·.1 == f.base) && f.stars == 1
  let result ← if (f.base == "void" && f.stars == 0) || isCreate then pure none
    else some <$> ty known f results.length
  let header := [("* ", "*"), (" (", "("), ("( ", "("), (" )", ")"), (" ,", ",")].foldl
    (fun h (a, b) => h.replace a b) (" ".intercalate head)
  let named (stars : Nat) := ((results.find? (·.stars == stars)).map (·.name)).getD ""
  let fn : Function :=
    { name := f.name, leanName := leanName f.name, params := [], result, header, size := named 1, sizes := named 2 }
  let some (cls, before) := cls
    | if sharing.contains f.name && all.all fun v => v.base == "ListNode" && v.stars == 1 then
        let ps := all.map fun v => { name := v.name, ty := .pointer "ListNode" : Param }
        let result := result.map fun t => if t == .list then .pointer "ListNode" else t
        return { fn with params := { name := "nodes", ty := .graph "ListNode" } :: ps, result }
      let fn := { fn with params := ← params known all }
      if fn.result == some .int && keeping.contains f.name && fn.params.head?.any (·.ty matches .array _) then
        return { fn with result := none, keeps := true }
      if result.isNone && fn.changed.isNone then
        throw "This problem changes its argument in place, which leanleet can do only with arrays, lists and trees."
      return fn
  if isCreate then
    return { fn with kind := .create, leanName := s!"{cls}.create", params := ← params known all }
  -- `lRUCacheGet` is `get` of `LRUCache`.
  let short := (f.name.drop before.length).toString
  if !f.name.startsWith before || short.isEmpty then throw notTheStart
  let leanName := s!"{cls}.{leanName ((short.take 1).toString.toLower ++ (short.drop 1).toString)}"
  match all with
  | obj :: rest =>
    if obj.base != cls || obj.stars != 1 then throw notTheStart
    let kind := if short == "Free" && rest.isEmpty && result.isNone then .free else .method
    return { fn with kind, leanName, self := obj.name, params := ← params known rest }
  | [] => throw notTheStart

/-- Reads the C that LeetCode starts with. -/
def parseSignature (c : String) : Except String Signature := do
  let lines := commentLines c
  let code := (tokens (dropComments c.toList)).filter fun t => t != "static" && t != "inline"
  let mut ts := code
  let mut cls := none
  let mut isStruct := false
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
      else if let ["struct", name] := head then
        if !body && cls.isNone then
          cls := some name
          isStruct := true
      ts := rest
  if heads.isEmpty then throw "leanleet could not find the function in LeetCode's C."
  let names := heads.toList.filterMap fun h => (cvar (h.takeWhile (· != "("))).toOption
  -- The one that creates the object says what is before the names of the others.
  let before ← cls.mapM fun c => do
    let some f := names.find? (fun f => f.base == c && f.stars == 1) | throw notTheStart
    if f.name == "Constructor" then return ""
    if !f.name.endsWith "Create" then throw notTheStart
    return (f.name.dropEnd "Create".length).toString
  -- Which of several functions is LeetCode's shows only as long as they are empty.
  if heads.size > 1 && written && before != some "" then throw notTheStart
  let apis := (lines.filterMap api).filter fun a =>
    a.of != some "NestedInteger" && (a.of.isNone || a.of != cls) && !names.any (·.name == a.name)
  let all := structs (tokens (dropComments ("\n".intercalate lines).toList) ++ code)
  let known : Known := { structs := all, opaques := apis.filterMap (·.of) }
  let functions ← heads.toList.mapM (function known (cls.bind fun c => before.map (c, ·)))
  let uses (t : Ty) := functions.any fun f => f.result == some t || f.params.any (·.ty == t)
  return { cls, isStruct, functions, source := c
           structs := (listNode :: all).filter fun s => uses (.graph s.name)
           apis := apis.filter fun a => match a.of with | some t => uses (.opaque t) | none => true }

/-- On one line, as the C that `parseSignature` takes. -/
def Signature.header (s : Signature) : String := (Lean.Json.str s.source).compress

end Leanleet
