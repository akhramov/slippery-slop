/-!
Takes C apart into its top-level declarations. It knows as much C as Lean generates and as `lean.h` and
`runtime.c` have in them.
-/

namespace Leanleet

inductive Kind where
  | function
  | global
  | type
  deriving BEq, Repr, Inhabited

/-- Part of a file. -/
structure Slice where
  data : ByteArray
  start : Nat
  stop : Nat
  deriving Inhabited

structure Decl where
  kind : Kind
  names : List String
  start : Nat
  stop : Nat
  /-- Of a variable: whether its value is there too. -/
  hasValue : Bool := false
  deriving Inhabited

@[inline] def isIdent (b : UInt8) : Bool :=
  (b >= 97 && b <= 122) || (b >= 65 && b <= 90) || (b >= 48 && b <= 57) || b == 95

@[inline] def isSpace (b : UInt8) : Bool := b == 32 || (b >= 9 && b <= 13)

private abbrev at' (d : ByteArray) (i : Nat) : UInt8 := if h : i < d.size then d[i] else 0

def text (d : ByteArray) (start stop : Nat) : String :=
  String.fromUTF8! (d.extract start stop)

def Slice.toString (s : Slice) : String := text s.data s.start s.stop

partial def skipWhile (d : ByteArray) (p : UInt8 → Bool) (i : Nat) : Nat :=
  if i < d.size && p (at' d i) then skipWhile d p (i + 1) else i

/-- The end of a string or character literal that starts at `i`. -/
partial def skipLiteral (d : ByteArray) (i : Nat) : Nat :=
  let quote := at' d i
  let rec go (j : Nat) : Nat :=
    if j >= d.size then j
    else if at' d j == 92 then go (j + 2)
    else if at' d j == quote then j + 1
    else go (j + 1)
  go (i + 1)

/-- The end of the line, and of those that a backslash joins to it. -/
partial def skipLine (d : ByteArray) (i : Nat) : Nat :=
  let j := skipWhile d (· != 10) i
  if j < d.size && at' d (j - 1) == 92 then skipLine d (j + 1) else j

partial def skipComment (d : ByteArray) (i : Nat) : Nat :=
  if i + 1 >= d.size then d.size
  else if at' d i == 42 && at' d (i + 1) == 47 then i + 2
  else skipComment d (i + 1)

def startsWith (d : ByteArray) (i : Nat) (s : String) : Bool :=
  let b := s.toUTF8
  i + b.size <= d.size && (List.range b.size).all fun k => at' d (i + k) == at' b k

/-- From a directive that is only for C++ to the end of it. -/
partial def skipCpp (d : ByteArray) (i : Nat) : Nat :=
  if i >= d.size then i
  else if startsWith d i "#endif" then skipLine d i
  else skipCpp d (skipLine d i + 1)

/-- The next place that is neither white space, comment nor directive. -/
partial def skipTrivia (d : ByteArray) (i : Nat) : Nat :=
  let b := at' d i
  if i >= d.size then d.size
  else if isSpace b then skipTrivia d (i + 1)
  else if b == 47 && at' d (i + 1) == 47 then skipTrivia d (skipLine d i)
  else if b == 47 && at' d (i + 1) == 42 then skipTrivia d (skipComment d (i + 2))
  else if b == 35 then
    skipTrivia d (if startsWith d i "#ifdef __cplusplus" then skipCpp d i else skipLine d i)
  else i

/-- The end of what the bracket at `i` opens. -/
partial def skipParens (d : ByteArray) (i : Nat) : Nat :=
  let rec go (j depth : Nat) : Nat :=
    if j >= d.size then j
    else match at' d j with
      | 40 => go (j + 1) (depth + 1)
      | 41 => if depth == 1 then j + 1 else go (j + 1) (depth - 1)
      | _ => go (j + 1) depth
  go i 0

private structure Scan where
  first : String := ""
  last : String := ""
  name : String := ""
  tag : String := ""
  depth : Nat := 0
  assigned : Bool := false
  params : Bool := false
  body : Bool := false

/-- The declaration at `start`, unless it only announces something, and where it ends. -/
private partial def declAt (d : ByteArray) (start : Nat) : Option Decl × Nat :=
  let rec go (i : Nat) (s : Scan) : Option Decl × Nat :=
    let i := skipTrivia d i
    if i >= d.size then (none, d.size)
    else
      let b := at' d i
      -- `struct` can also start a function's result.
      let typed := s.first == "typedef" || (!s.params && ["struct", "enum", "union"].contains s.first)
      if isIdent b then
        let j := skipWhile d isIdent i
        if s.depth > 0 then
          -- In `typedef void (*name)(...)` the name is the first thing in brackets.
          let named := s.first == "typedef" && s.params && s.name.isEmpty && !s.body
          go j (if named then { s with name := text d i j } else s)
        else
          let w := text d i j
          if w == "__attribute__" || w == "_Atomic" then go (skipParens d (skipTrivia d j)) s
          else
            go j { s with
              first := if s.first.isEmpty then w else s.first
              tag := if s.last == "struct" then w else s.tag
              last := w }
      else match b with
        | 34 | 39 => go (skipLiteral d i) s
        | 40 | 91 => -- ( [
          let params := b == 40 && s.depth == 0 && !s.assigned
          let s := if params && !s.params then
              { s with params := true, name := if s.first == "typedef" then "" else s.last }
            else if b == 91 && s.depth == 0 && s.name.isEmpty then { s with name := s.last }
            else s
          go (i + 1) { s with depth := s.depth + 1 }
        | 41 | 93 => go (i + 1) { s with depth := s.depth - 1 }
        | 123 => -- {
          let body := s.depth == 0 && !s.assigned && !typed
          go (i + 1) { s with depth := s.depth + 1, body := s.body || body || typed }
        | 125 => -- }
          if s.depth == 1 && s.body && !typed then
            (some { kind := .function, names := [s.name], start, stop := i + 1 }, i + 1)
          else go (i + 1) { s with depth := s.depth - 1 }
        | 61 => -- =
          if s.depth == 0 && !s.assigned then
            go (i + 1) { s with assigned := true, name := if s.name.isEmpty then s.last else s.name }
          else go (i + 1) s
        | 59 => -- ;
          if s.depth > 0 then go (i + 1) s
          else
            let stop := i + 1
            let decl :=
              if typed then
                let name := if s.name.isEmpty then s.last else s.name
                some { kind := Kind.type, names := [name, s.tag].filter (!·.isEmpty), start, stop : Decl }
              else if s.first == "extern" || s.first.isEmpty || (s.params && !s.assigned) then none
              else
                let name := if s.name.isEmpty then s.last else s.name
                some { kind := .global, names := [name], start, stop, hasValue := s.assigned }
            (decl, stop)
        | _ => go (i + 1) s
  go start {}

partial def scan (d : ByteArray) : Array Decl :=
  let rec go (i : Nat) (out : Array Decl) : Array Decl :=
    let i := skipTrivia d i
    if i >= d.size then out
    else
      let (decl, next) := declAt d i
      go (max next (i + 1)) (match decl with | some x => out.push x | none => out)
  go 0 #[]

/-- Goes through the names in a declaration, not those in its literals. -/
@[specialize] partial def foldNames {α : Type} (s : Slice) (init : α) (f : α → String → α) : α :=
  let d := s.data
  let rec go (i : Nat) (a : α) : α :=
    if i >= s.stop then a
    else
      let b := at' d i
      if b == 34 || b == 39 then go (skipLiteral d i) a
      else if isIdent b then
        let j := skipWhile d isIdent i
        -- Local variables, of which there are many.
        if b == 118 && at' d (i + 1) == 95 then go j a else go j (f a (text d i j))
      else go (i + 1) a
  go s.start init

/-- What a module sets when it starts: the variables `x` of the lines `x = _init_x();`. -/
def startValues (s : Slice) : Array String :=
  (foldNames s (#[], "") fun (out, last) w =>
    (if w == "_init_" ++ last then out.push last else out, w)).1

/-- The declaration without most of its white space, and with its names changed. Its lines are short, as
LeetCode's editor cuts off all that is after 10000 characters. -/
partial def minify (s : Slice) (rename : String → String) : String :=
  let d := s.data
  let rec go (i : Nat) (prev : UInt8) (out : String) (line : Nat := 0) : String :=
    if i >= s.stop then out
    else
      let j := skipTrivia d i
      let b := at' d j
      if j >= s.stop then out
      else
        let apart := j > i && isIdent prev == isIdent b
        -- After `;`, `,`, `{` or `}`.
        let wrap := out.utf8ByteSize > line + 120 && (prev == 59 || prev == 44 || prev == 123 || prev == 125)
        let out := if wrap then out.push '\n' else if apart then out.push ' ' else out
        let line := if wrap then out.utf8ByteSize else line
        if b == 34 || b == 39 then
          let k := skipLiteral d j
          go k b (out ++ text d j k) line
        else if isIdent b then
          let k := skipWhile d isIdent j
          let w := text d j k
          go k b (if w == "LEAN_EXPORT" then out else out ++ rename w) line
        else go (j + 1) b (out.push (Char.ofNat b.toNat)) line
  go s.start 32 ""

end Leanleet
