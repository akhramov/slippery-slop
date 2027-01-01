import Std.Data.HashMap
import Std.Data.HashSet
import Kobold.Deflate

/-!
PDF files: their objects, and the pages made of them. Where objects are is found by looking through the whole
file instead of in its own table, so that files with a damaged table can be read too. Of an object that is
there more than once, the last counts, as files are changed by adding to their end.
-/

namespace Pdf

inductive Value
  | null
  | bool (b : Bool)
  | number (n : Float)
  | name (s : String)
  | text (b : ByteArray)
  | list (a : Array Value)
  | dict (d : List (String × Value))
  | ref (n : Nat)
deriving Inhabited

namespace Value

def number? : Value → Option Float | number n => some n | _ => none
def nat? : Value → Option Nat | number n => if n ≥ 0 && n < 4294967296 then some n.toUInt64.toNat else none | _ => none
def name? : Value → Option String | name s => some s | _ => none
def text? : Value → Option ByteArray | text b => some b | _ => none
def items : Value → Array Value | list a => a | null => #[] | v => #[v]
def fields : Value → List (String × Value) | dict d => d | _ => []

end Value

/-! ### Syntax -/

private def space (c : UInt8) : Bool := c == 32 || (9 ≤ c && c ≤ 13) || c == 0
private def delimiter (c : UInt8) : Bool := "()<>[]{}/%".toUTF8.toList.contains c
private def regular (c : UInt8) : Bool := !space c && !delimiter c
private def digit (c : UInt8) : Bool := 48 ≤ c && c ≤ 57
private def hex? (c : UInt8) : Option UInt8 :=
  if digit c then some (c - 48) else if 65 ≤ c && c ≤ 70 then some (c - 55) else if 97 ≤ c && c ≤ 102 then some (c - 87) else none

private def latin (b : ByteArray) : String := b.foldl (fun s c => s.push (Char.ofNat c.toNat)) ""

private inductive Token
  | value (v : Value)
  | opening (dict : Bool)
  | closing
  | word (s : String)
  | done

private def number? (b : ByteArray) (start stop : Nat) : Option Float := Id.run do
  let mut whole : Float := 0
  let mut part : Option Float := none
  let mut digits := 0
  for i in [start:stop] do
    let c := b.byte i
    if digit c then
      digits := digits + 1
      let d := (c - 48).toFloat
      match part with
      | none => whole := whole * 10 + d
      | some p => whole := whole + d * p; part := some (p / 10)
    else if c == 46 && part.isNone then part := some 0.1
    else if (c == 45 || c == 43) && i == start then pure ()
    else return none
  return if digits == 0 then none else some (if b.byte start == 45 then -whole else whole)

/-- Text in parentheses, which starts at `i`. -/
private def quoted (b : ByteArray) (i : Nat) : ByteArray × Nat := Id.run do
  let mut out := ByteArray.empty
  let mut depth := 1
  let mut i := i
  for _ in [0:b.size - i] do
    let c := b.byte i
    i := i + 1
    if c == 92 then
      let c := b.byte i
      i := i + 1
      if 48 ≤ c && c ≤ 55 then
        let mut code := (c - 48).toNat
        for _ in [0:2] do
          let c := b.byte i
          if 48 ≤ c && c ≤ 55 then code := code * 8 + (c - 48).toNat; i := i + 1 else break
        out := out.push code.toUInt8
      else match Char.ofNat c.toNat with
        | 'n' => out := out.push 10
        | 'r' => out := out.push 13
        | 't' => out := out.push 9
        | 'b' => out := out.push 8
        | 'f' => out := out.push 12
        | '\n' => pure ()
        | '\r' => if b.byte i == 10 then i := i + 1
        | _ => out := out.push c
    else
      if c == 40 then depth := depth + 1
      if c == 41 then depth := depth - 1
      if depth == 0 || i > b.size then break
      out := out.push c
  return (out, i)

private def token (b : ByteArray) (i : Nat) : Token × Nat := Id.run do
  let mut i := b.findIf (fun c => !space c) i
  for _ in [0:b.size] do
    if b.byte i != 37 then break
    i := b.findIf (fun c => !space c) (b.findIf (fun c => c == 10 || c == 13) i)
  if i ≥ b.size then return (.done, b.size)
  let c := b.byte i
  match Char.ofNat c.toNat with
  | '[' => return (.opening false, i + 1)
  | ']' => return (.closing, i + 1)
  | '(' => let (t, j) := quoted b (i + 1); return (.value (.text t), j)
  | '/' =>
    let stop := b.findIf (fun c => !regular c) (i + 1)
    let mut out := ByteArray.empty
    let mut k := i + 1
    for _ in [i + 1:stop] do
      if k ≥ stop then break
      match if b.byte k == 35 then (hex? (b.byte (k + 1))).bind fun h => (hex? (b.byte (k + 2))).map (h * 16 + ·) else none with
      | some c => out := out.push c; k := k + 3
      | none => out := out.push (b.byte k); k := k + 1
    return (.value (.name (latin out)), stop)
  | '<' =>
    if b.byte (i + 1) == 60 then return (.opening true, i + 2)
    let stop := b.find 62 (i + 1)
    let digits := (b.extract (i + 1) stop).foldl (fun a c => match hex? c with | some h => a.push h | none => a) #[]
    let out := (List.range ((digits.size + 1) / 2)).foldl (fun o k => o.push (digits.getD (2 * k) 0 * 16 + digits.getD (2 * k + 1) 0)) ByteArray.empty
    return (.value (.text out), stop + 1)
  | '>' => return (.closing, if b.byte (i + 1) == 62 then i + 2 else i + 1)
  | _ =>
    if delimiter c then return (.word "", i + 1)
    let stop := b.findIf (fun c => !regular c) i
    if let some n := number? b i stop then return (.value (.number n), stop)
    return match latin (b.extract i (min stop (i + 40))) with
      | "true" => (.value (.bool true), stop)
      | "false" => (.value (.bool false), stop)
      | "null" => (.value .null, stop)
      | w => (.word w, stop)

private def pairs : List Value → List (String × Value)
  | .name k :: v :: rest => (k, v) :: pairs rest
  | _ :: rest => pairs rest
  | [] => []

inductive Item
  | value (v : Value)
  | word (s : String)
  | done

/-- The next value or word, and where it ends. -/
def item (b : ByteArray) (i : Nat) : Item × Nat := Id.run do
  let mut stack : List (Bool × Array Value) := []
  let mut i := i
  for _ in [0:b.size + 1 - i] do
    let (t, j) := token b i
    i := j
    let mut found : Option Value := none
    match t with
    | .value v => found := some v
    | .opening d => stack := (d, #[]) :: stack
    | .closing =>
      match stack with
      | (d, a) :: rest =>
        stack := rest
        found := some (if d then .dict (pairs a.toList) else .list a)
      | [] => return (.word "", i)
    | .word w =>
      match stack with
      | [] => return (.word w, i)
      | (d, a) :: rest =>
        -- `5 0 R` is the object with number 5.
        if w == "R" then if let some n := (a[a.size - 2]?).bind (·.nat?) then stack := (d, a.pop.pop.push (.ref n)) :: rest
    | .done => break
    if let some v := found then
      match stack with
      | [] => return (.value v, i)
      | (d, a) :: rest => stack := (d, a.push v) :: rest
  return (.done, b.size)

/-! ### Objects -/

structure Object where
  value : Value
  /-- Where its data is, packed. -/
  stream : Option (Nat × Nat) := none
deriving Inhabited

structure File where
  data : ByteArray
  objects : Std.HashMap Nat Object := {}
  root : Option Value := none
  info : Option Value := none
  locked : Bool := false

/-- Follows references. -/
def File.get (f : File) (v : Value) : Value := go 8 v
where
  go : Nat → Value → Value
    | n + 1, .ref r => go n ((f.objects[r]?).map (·.value) |>.getD .null)
    | _, v => v

def File.field (f : File) (v : Value) (name : String) : Value := f.get (((f.get v).fields.lookup name).getD .null)

/-- Undoes what was done to rows before packing them, which is the same as in PNG. -/
private def unpredict (b : ByteArray) (row step : Nat) : ByteArray := Id.run do
  if row == 0 then return b
  let mut out := ByteArray.emptyWithCapacity b.size
  for r in [0:(b.size + row) / (row + 1)] do
    let start := r * (row + 1)
    let kind := b.byte start
    for k in [0:row] do
      if start + 1 + k ≥ b.size then break
      let raw := b.byte (start + 1 + k)
      let left := if k ≥ step then out.byte (out.size - step) else 0
      let up := if r > 0 then out.byte (out.size - row) else 0
      let corner := if r > 0 && k ≥ step then out.byte (out.size - row - step) else 0
      let guess : UInt8 := match kind with
        | 1 => left
        | 2 => up
        | 3 => ((left.toNat + up.toNat) / 2).toUInt8
        | 4 =>
          let p : Int := left.toNat + up.toNat - corner.toNat
          let (a, b, c) := ((p - left.toNat).natAbs, (p - up.toNat).natAbs, (p - corner.toNat).natAbs)
          if a ≤ b && a ≤ c then left else if b ≤ c then up else corner
        | _ => 0
      out := out.push (raw + guess)
  return out

/-- The filters of an object's data, and its data after the first ones that can be undone here. -/
def File.unpack (f : File) (o : Object) : Option (List String × ByteArray) := do
  let (start, stop) ← o.stream
  let filters := ((f.field o.value "Filter").items.toList.map f.get).filterMap (·.name?)
  let settings := ((f.field o.value "DecodeParms").items.map f.get)
  let mut data := f.data.extract start stop
  let mut left := filters
  for k in [0:filters.length] do
    match left with
    | "FlateDecode" :: rest | "Fl" :: rest =>
      data ← Deflate.inflate? (data.extract 2 data.size) (2 ^ 25)
      let s := settings.getD k .null
      let get (name : String) (default : Nat) := ((f.field s name).nat?).getD default
      if get "Predictor" 1 ≥ 10 then
        let bits := get "Colors" 1 * get "BitsPerComponent" 8
        data := unpredict data ((min (get "Columns" 1) 100000 * bits + 7) / 8) (max 1 ((bits + 7) / 8))
      left := rest
    | _ => break
  return (left, data)

def File.stream? (f : File) (o : Object) : Option ByteArray := do
  let ([], data) ← f.unpack o | none
  return data

def File.object? (f : File) : Value → Option Object
  | .ref n => f.objects[n]?
  | _ => none

/-- Like `findText`, but quick in large files, and only for the same letters. -/
private def search (b : ByteArray) (what : ByteArray) (i : Nat) : Nat := Id.run do
  let mut i := i
  for _ in [0:b.size] do
    i := b.find (what.byte 0) i
    if i ≥ b.size then break
    if b.byte (i + 1) == what.byte 1 && b.slice i what.size == what then return i
    i := i + 1
  return b.size

/-- The number before `obj` at `p`. -/
private def numberBefore (b : ByteArray) (p : Nat) : Option Nat := do
  let back (p : Bool → Bool) (q : UInt8 → Bool) (i : Nat) : Nat := Id.run do
    let mut i := i
    for _ in [0:12] do if i > 0 && p (q (b.byte (i - 1))) then i := i - 1 else break
    return i
  let a := back id space p
  let g := back id digit a
  let s := back id space g
  let n := back id digit s
  guard (a < p && g < a && s < g && n < s)
  (← number? b n s) |> Value.number |>.nat?

/-- At most this much unpacked data is kept. -/
private def most : Nat := 2 ^ 26

def File.read (data : ByteArray) : Except String File := do
  let mut f : File := { data }
  let mut i := 0
  let mut kept := 0
  for _ in [0:data.size] do
    let p := search data "obj".toUTF8 i
    if p ≥ data.size then break
    i := p + 3
    let some n := numberBefore data p | continue
    let (.value value, after) := item data i | continue
    i := after
    let (next, j) := token data after
    let mut o : Object := { value }
    if let .word "stream" := next then
      let start := if data.byte j == 13 && data.byte (j + 1) == 10 then j + 2 else j + 1
      let said := (value.fields.lookup "Length").bind (·.nat?) |>.map (start + ·)
      let stop := match said.filter fun s => data.has "endstream" (data.findIf (fun c => !space c) s) with
        | some stop => stop
        | none => search data "endstream".toUTF8 start
      if stop ≥ data.size then throw "The book is cut short. Copy it to the reader again."
      o := { value, stream := some (start, stop) }
      i := stop
    f := { f with objects := f.objects.insert n o }
    match f.field value "Type" with
    | .name "XRef" => f := note f value
    | .name "ObjStm" =>
      if let some inner := f.stream? o then
        kept := kept + inner.size
        if kept > most then throw "The book is too large."
        let first := ((f.field value "First").nat?).getD 0
        let mut k := 0
        for _ in [0:min (((f.field value "N").nat?).getD 0) inner.size] do
          let (.value number, k1) := item inner k | break
          let (.value offset, k2) := item inner k1 | break
          k := k2
          let (some number, some offset) := (number.nat?, offset.nat?) | break
          if let (.value v, _) := item inner (first + offset) then f := { f with objects := f.objects.insert number { value := v } }
    | _ => pure ()
  -- Older files say at their end where to start.
  i := 0
  for _ in [0:data.size] do
    let p := search data "trailer".toUTF8 i
    if p ≥ data.size then break
    i := p + 7
    if let (.value v, _) := item data i then f := note f v
  if f.locked then throw "The book has copy protection."
  if f.root.isNone then throw "The book is damaged or cut short."
  return f
where
  note (f : File) (v : Value) : File :=
    let get (name : String) := v.fields.lookup name
    { f with root := get "Root" <|> f.root, info := get "Info" <|> f.info, locked := f.locked || (get "Encrypt").isSome }

/-! ### Pages -/

structure Page where
  /-- The number of its object, by which links refer to it. -/
  number : Nat
  value : Value
  resources : Value
  /-- Left, bottom, right and top of what can be seen. -/
  box : Float × Float × Float × Float
  rotation : Nat

private def box? (f : File) (v : Value) : Option (Float × Float × Float × Float) := do
  let [a, b, c, d] := ((f.get v).items.toList.map f.get).filterMap (·.number?) | none
  return (min a c, min b d, max a c, max b d)

def File.pages (f : File) : Array Page := Id.run do
  let mut out := #[]
  let mut seen : Std.HashSet Nat := {}
  let root := f.root.getD .null
  let mut stack : List (Value × List (String × Value)) := [(((f.get root).fields.lookup "Pages").getD .null, [])]
  for _ in [0:f.objects.size + 1] do
    let (v, above) :: rest := stack | break
    stack := rest
    let .ref n := v | continue
    if seen.contains n then continue
    seen := seen.insert n
    let own := (f.get v).fields
    let inherited := ["Resources", "MediaBox", "CropBox", "Rotate"].filterMap fun k => ((own.lookup k) <|> (above.lookup k)).map (k, ·)
    let kids := f.field v "Kids"
    if let .list kids := kids then stack := kids.toList.map (·, inherited) ++ stack
    else
      let get (k : String) := (inherited.lookup k).getD .null
      let box := (box? f (get "CropBox") <|> box? f (get "MediaBox")).getD (0, 0, 612, 792)
      let rotation := match f.get (get "Rotate") with | .number r => (((r / 90).floor.toInt64.toInt) % 4).toNat | _ => 0
      out := out.push { number := n, value := f.get v, resources := f.get (get "Resources"), box, rotation }
  return out

/-! ### Text that is not on pages -/

def utf16 (b : ByteArray) : String := Id.run do
  let mut out := ""
  let mut high := 0
  for i in [0:b.size / 2] do
    let c := (b.be16? (2 * i)).getD 0
    if 0xd800 ≤ c && c < 0xdc00 then high := c
    else if 0xdc00 ≤ c && c < 0xe000 then out := out.push (Char.ofNat (0x10000 + (high - 0xd800) * 0x400 + (c - 0xdc00)))
    else out := out.push (Char.ofNat c)
  return out

/-- Titles and the like. -/
def title (b : ByteArray) : String :=
  let s := if b.byte 0 == 0xfe && b.byte 1 == 0xff then utf16 (b.extract 2 b.size)
    else if b.byte 0 == 0xef && b.byte 1 == 0xbb then (String.fromUTF8? (b.extract 3 b.size)).getD "" else latin b
  " ".intercalate ((s.map fun c => if c < ' ' then ' ' else c).splitOn " " |>.filter (· != ""))

structure Bookmark where
  level : Nat
  title : String
  /-- From 0. -/
  page : Nat
  top : Option Float

/-- The table of contents that viewers show beside the pages. -/
def File.bookmarks (f : File) (pages : Array Page) : Array Bookmark := Id.run do
  let index : Std.HashMap Nat Nat := (pages.mapIdx fun i p => (p.number, i)).foldl (fun m (n, i) => m.insert n i) {}
  let root := f.root.getD .null
  let mut out := #[]
  let mut seen : Std.HashSet Nat := {}
  let first (v : Value) := (v.fields.lookup "First").getD .null
  let mut stack := [(first (f.field root "Outlines"), 0)]
  for _ in [0:2 * f.objects.size + 2] do
    let (v, level) :: rest := stack | break
    stack := rest
    let .ref n := v | continue
    if seen.contains n then continue
    seen := seen.insert n
    let o := f.get v
    stack := (first o, level + 1) :: ((o.fields.lookup "Next").getD .null, level) :: stack
    let target := match f.field o "Dest" with | .null => f.field (f.field o "A") "D" | d => d
    let target := match target with
      | .name s => f.field (f.field root "Dests") s
      | .text s => named f (f.field (f.field root "Names") "Dests") s
      | t => t
    let target := match target with | .dict _ => f.field target "D" | t => t
    let some (Value.ref p) := target.items[0]? | continue
    let some page := index[p]? | continue
    let some title := ((f.field o "Title").text?).map title | continue
    let top := match (target.items[1]?).map f.get with
      | some (.name "XYZ") => (target.items[3]?).bind fun t => (f.get t).number?
      | some (.name "FitH") => (target.items[2]?).bind fun t => (f.get t).number?
      | _ => none
    if !title.isEmpty then out := out.push { level, title, page, top }
  return out
where
  /-- What a name stands for, from a tree of them. All of it is looked at, as that is simple. -/
  named (f : File) (tree : Value) (name : ByteArray) : Value := Id.run do
    let mut stack := [tree]
    for _ in [0:f.objects.size + 1] do
      let v :: rest := stack | break
      stack := (f.field v "Kids").items.toList.map f.get ++ rest
      let names := (f.field v "Names").items
      for i in [0:names.size / 2] do
        if let .text n := f.get (names.getD (2 * i) .null) then if n == name then return f.get (names.getD (2 * i + 1) .null)
    return .null

end Pdf
