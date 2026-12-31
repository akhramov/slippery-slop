import Ytunes.Sys

/-! Picks values out of JSON answers without building a tree, and reads XML as it arrives. -/

/-- A value inside a larger text. -/
structure Json where
  src : ByteArray
  start : Nat
  stop : Nat

namespace Json

private def at_ (b : ByteArray) (i : Nat) : UInt8 := if h : i < b.size then b[i] else 0
private def blank (c : UInt8) : Bool := c == 32 || (9 ≤ c && c ≤ 13)

private partial def skip (b : ByteArray) (i stop : Nat) (comma := false) : Nat :=
  if i < stop && (blank (at_ b i) || (comma && at_ b i == 44)) then skip b (i + 1) stop comma else i

/-- Where the value that starts at `i` ends. -/
private partial def extent (b : ByteArray) (i stop : Nat) (depth : Nat := 0) (quoted := false) : Nat :=
  if i ≥ stop then stop else
    let c := at_ b i
    if quoted then
      if c == 92 then extent b (i + 2) stop depth true
      else if c == 34 then (if depth == 0 then i + 1 else extent b (i + 1) stop depth)
      else extent b (i + 1) stop depth true
    else if c == 34 then extent b (i + 1) stop depth true
    else if c == 123 || c == 91 then extent b (i + 1) stop (depth + 1)
    else if c == 125 || c == 93 then (if depth == 0 then i else if depth == 1 then i + 1 else extent b (i + 1) stop (depth - 1))
    else if c == 44 && depth == 0 then i
    else extent b (i + 1) stop depth

def ofText (s : String) : Json := let b := s.toUTF8; ⟨b, skip b 0 b.size, b.size⟩
private def none : Json := ⟨.empty, 0, 0⟩

private partial def membersFrom (b : ByteArray) (object : Bool) (i stop : Nat) (out : Array (String × Json)) : Array (String × Json) :=
  let i := skip b i stop true
  if i ≥ stop || at_ b i == 125 || at_ b i == 93 then out else
    let (name, i) := if object then
        let e := extent b i stop
        (Sys.utf8 (b.extract (i + 1) (e - 1)), skip b (skip b e stop + 1) stop)
      else ("", i)
    let e := extent b i stop
    if e ≤ i then out else membersFrom b object e stop (out.push (name, ⟨b, i, e⟩))

/-- The members of an object or the elements of an array (with an empty name). -/
def members (j : Json) : Array (String × Json) :=
  let c := at_ j.src j.start
  if j.start < j.stop && (c == 123 || c == 91) then membersFrom j.src (c == 123) (j.start + 1) j.stop #[] else #[]

def items (j : Json) : Array Json := j.members.map (·.2)
def get (j : Json) (name : String) : Json := ((j.members.find? (·.1 == name)).map (·.2)).getD none
/-- Follows names separated by dots. -/
def path (j : Json) (names : String) : Json := (names.splitOn ".").foldl get j

private def unquote : List Char → Nat → String → String
  | '\\' :: 'u' :: a :: b :: c :: d :: r, high, o =>
    let u := (Text.parseHex (String.ofList [a, b, c, d])).getD 0xfffd
    if 0xd800 ≤ u && u < 0xdc00 then unquote r u o
    else if 0xdc00 ≤ u && u < 0xe000 then unquote r 0 (o.push (Char.ofNat (0x10000 + high % 1024 * 1024 + u % 1024)))
    else unquote r 0 (o.push (Char.ofNat u))
  | '\\' :: c :: r, _, o => unquote r 0 (match c with | 'n' => o.push '\n' | 't' => o.push '\t' | 'r' | 'b' | 'f' => o | c => o.push c)
  | c :: r, _, o => unquote r 0 (o.push c)
  | [], _, o => o

/-- A string without its quotes and escapes, or a number as written; empty for null and for what is missing. -/
def text (j : Json) : String :=
  let quoted := at_ j.src j.start == 34
  let s := Sys.utf8 (if quoted then j.src.extract (j.start + 1) (j.stop - 1) else j.src.extract j.start j.stop)
  if quoted then (if s.any (· == '\\') then unquote s.toList 0 "" else s)
  else let s := s.trimAscii.toString; if s == "null" then "" else s

end Json

namespace Xml

private def entities : List (String × Char) :=
  [("amp", '&'), ("lt", '<'), ("gt", '>'), ("quot", '"'), ("apos", '\''), ("nbsp", ' '), ("aelig", 'æ'), ("oslash", 'ø'), ("aring", 'å'),
   ("AElig", 'Æ'), ("Oslash", 'Ø'), ("Aring", 'Å')]

private def entity (n : String) : Option Char :=
  match n.toList with
  | '#' :: x :: r =>
    let v := if x == 'x' || x == 'X' then Text.parseHex (String.ofList r) else (String.ofList (x :: r)).toNat?
    v.map Char.ofNat
  | _ => entities.lookup n

def unescape (s : String) : String :=
  match s.splitOn "&" with
  | first :: rest => rest.foldl (init := first) fun o part =>
    match part.splitOn ";" with
    | n :: r@(_ :: _) => match entity n with
      | some c => o.push c ++ ";".intercalate r
      | none => o ++ "&" ++ part
    | _ => o ++ "&" ++ part
  | [] => s

partial def attr (attrs name : String) : Option String :=
  go attrs.toList
where
  go (l : List Char) : Option String :=
    let n := String.ofList ((l.dropWhile Char.isWhitespace).takeWhile (· != '='))
    match ((l.dropWhile (· != '=')).drop 1).dropWhile Char.isWhitespace with
    | q :: r =>
      if q != '"' && q != '\'' then none
      else if n.trimAscii.toString == name then some (unescape (String.ofList (r.takeWhile (· != q))))
      else go ((r.dropWhile (· != q)).drop 1)
    | [] => none

inductive Event
  /-- Name and raw attributes. -/
  | open_ (name attrs : String)
  | close (name : String)
  | text (s : String)

private partial def seek (b : ByteArray) (i : Nat) (what : ByteArray) : Option Nat :=
  if i + what.size > b.size then none
  else if (what.size.all fun k _ => b.get! (i + k) == what.get! k) then some i
  else seek b (i + 1) what

private def tag (body : String) : Array Event :=
  let l := body.toList
  match l with
  | '?' :: _ | '!' :: _ => #[]
  | '/' :: r => #[.close (String.ofList r).trimAscii.toString]
  | _ =>
    let alone := l.getLast? == some '/'
    let l := if alone then l.dropLast else l
    let name := String.ofList (l.takeWhile (!·.isWhitespace))
    let e := #[Event.open_ name (String.ofList (l.dropWhile (!·.isWhitespace)))]
    if alone then e.push (.close name) else e

/-- Folds `on` over a document that `next` delivers bit by bit, ending with an empty piece. -/
partial def fold {σ : Type} (next : IO ByteArray) (init : σ) (on : σ → Event → σ) : IO σ := go .empty false init
where
  go (buf : ByteArray) (eof : Bool) (s : σ) : IO σ := do
    let mut s := s
    let mut p := 0
    while p < buf.size do
      if buf.get! p != 60 then
        let some e := seek buf p "<".toUTF8 | break
        s := on s (.text (unescape (Sys.utf8 (buf.extract p e))))
        p := e
      else
        if buf.size - p < 9 && !eof then break
        let starts (t : String) := buf.extract p (p + t.utf8ByteSize) == t.toUTF8
        let (skip, stop, kind) := if starts "<![CDATA[" then (9, "]]>", 0) else if starts "<!--" then (4, "-->", 1) else (1, ">", 2)
        let some e := seek buf (p + skip) stop.toUTF8 | break
        let body := buf.extract (p + skip) e
        if kind == 0 then s := on s (.text (Sys.utf8 body))
        else if kind == 2 then s := (tag (Sys.utf8 body)).foldl on s
        p := e + stop.utf8ByteSize
    if eof || buf.size - p > 4194304 then return s -- no sane tag or text is longer
    let more ← next
    go (buf.extract p buf.size ++ more) more.isEmpty s

end Xml
