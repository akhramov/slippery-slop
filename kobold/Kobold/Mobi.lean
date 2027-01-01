import Kobold.Compress
import Kobold.Deflate
import Kobold.Entities

/-! Mobipocket files: a Palm database whose first record describes the book. -/

namespace Mobi

/-- No book has as much text or as large a font. Damaged ones may claim to. -/
def largest : Nat := 2 ^ 26

abbrev Result := Except String

structure Database where
  data : ByteArray
  /-- Where each record starts, and after them where the file ends. -/
  offsets : Array Nat
  /-- From before Mobipocket: nothing but text. -/
  plain : Bool

/-- How many bytes of a file have to be read to know where its records are. -/
def Database.headSize (head : ByteArray) : Nat := 78 + 8 * (head.be16? 76).getD 0

/-- `size` is that of the file, of which `data` can be just the start. -/
def Database.read (data : ByteArray) (size : Nat := data.size) : Result Database := do
  if data.has "TPZ" then throw "This is a Topaz book, which cannot be converted."
  if data.has "CONT" || data.has "DRMION" 1 then throw "This is a KFX book, which cannot be converted."
  let plain := data.has "TEXtREAd" 60
  unless plain || data.has "BOOKMOBI" 60 do throw "This is not a Mobipocket book."
  let count := (data.be16? 76).getD 0
  if data.size < 78 + 8 * count || count == 0 then throw "The book is cut short."
  let offsets := (Array.range count).map fun i => (data.be32? (78 + 8 * i)).getD 0
  -- Better no book than one without its end.
  if offsets.any (· > size) then throw "The book is cut short. Copy it to the reader again."
  return { data, offsets := offsets.push size, plain }

def Database.count (d : Database) : Nat := d.offsets.size - 1

def Database.record? (d : Database) (i : Nat) : Option ByteArray := do
  let start ← d.offsets[i]?
  return d.data.extract start (← d.offsets[i + 1]?)

/-- What the first record of a book says. Files for old and new Kindles have two of them. -/
structure Header where
  /-- The number of this record, from which the others are counted. -/
  base : Nat
  data : ByteArray
  /-- Where the fields end that this version of the format has. -/
  stop : Nat
  extra : Array (Nat × ByteArray)

private def readExtra (b : ByteArray) : Option (Array (Nat × ByteArray)) := do
  guard (b.has "EXTH")
  let mut found := #[]
  let mut i := 12
  for _ in [0:min (← b.be32? 8) b.size] do
    let some n := b.be32? (i + 4) | break
    let some value := b.slice? i n | break
    if n < 8 then break
    found := found.push ((b.be32? i).getD 0, value.extract 8 n)
    i := i + n
  return found

def Header.read (d : Database) (base : Nat) : Result Header := do
  let some data := d.record? base | throw "The book is cut short."
  if data.size < 16 then throw "The book has no description."
  unless data.has "MOBI" 16 do return { base, data, stop := 16, extra := #[] }
  let stop := min (16 + (data.be32? 20).getD 0) data.size
  let extra := if stop ≥ 132 && (data.be32? 128).getD 0 / 64 % 2 == 1 then readExtra (data.extract stop data.size) else none
  return { base, data, stop, extra := extra.getD #[] }

namespace Header

def field? (h : Header) (i : Nat) : Option Nat := if i + 4 ≤ h.stop then h.data.number? i else none

/-- A field with the number of a record. -/
def record? (h : Header) (i : Nat) : Option Nat := (h.field? i).map (· + h.base)

def version (h : Header) : Nat := (h.field? 36).getD 0

/-- Text in UTF-8, where what is none becomes a sign for that. -/
private def utf8 (b : ByteArray) : String := (String.fromUTF8? b).getD <| Id.run do
  let mut out := ""
  let mut i := 0
  for _ in [0:b.size] do
    if i ≥ b.size then break
    let c := b.byte i
    let n := if c < 0x80 then 1 else if c < 0xe0 then 2 else if c < 0xf0 then 3 else 4
    match String.fromUTF8? (b.slice i n) with
    | some s => out := out ++ s; i := i + n
    | none => out := out.push '\ufffd'; i := i + 1
  return out

def decode (h : Header) (b : ByteArray) : String :=
  if h.field? 28 == some 65001 then utf8 b else b.foldl (fun s c => s.push (Entities.windows1252 c.toNat)) ""

def extraNumber? (h : Header) (kind : Nat) : Option Nat := (h.extra.find? (·.1 == kind)).bind (·.2.number? 0)

def strings (h : Header) (kind : Nat) : List String :=
  h.extra.toList.filterMap fun (k, v) => if k != kind then none else
    let words := (Entities.decode (h.decode v)).split (fun c => c.isWhitespace || c == '\x00') |>.toList
    some (" ".intercalate ((words.map (·.toString)).filter (· != "")) ) |>.filter (· != "")

end Header

structure Metadata where
  title : String
  authors : List String
  publisher : Option String
  description : Option String
  subjects : List String
  date : Option String
  isbn : Option String
  language : String
  /-- Pages turn from right to left. -/
  rtl : Bool
  /-- Numbers of pictures, counted from one. -/
  cover : Option Nat
  thumbnail : Option Nat

/-- From the numbers that Windows has for languages. -/
private def language (locale : Nat) : String :=
  let known := [(1, "ar"), (2, "bg"), (3, "ca"), (4, "zh"), (5, "cs"), (6, "da"), (7, "de"), (8, "el"), (9, "en"),
    (10, "es"), (11, "fi"), (12, "fr"), (13, "he"), (14, "hu"), (15, "is"), (16, "it"), (17, "ja"), (18, "ko"),
    (19, "nl"), (20, "no"), (21, "pl"), (22, "pt"), (24, "ro"), (25, "ru"), (26, "hr"), (27, "sk"), (28, "sq"),
    (29, "sv"), (30, "th"), (31, "tr"), (32, "ur"), (33, "id"), (34, "uk"), (35, "be"), (36, "sl"), (37, "et"),
    (38, "lv"), (39, "lt"), (41, "fa"), (42, "vi"), (45, "eu"), (57, "hi")]
  (known.lookup (locale % 256)).getD "und"

structure Book where
  db : Database
  /-- For Kindles of all ages, or the only one. -/
  header : Header
  /-- For newer ones. -/
  kf8 : Option Header
  /-- The first picture or font, and the record after the last. -/
  resources : Nat × Nat

def Book.read (db : Database) : Result Book := do
  let header ← Header.read db 0
  -- Files with both have the newer one after a record that says so.
  let second := do
    let base ← (header.extraNumber? 121).filter (· > 0)
    guard ((← db.record? (base - 1)).has "BOUNDARY")
    let h ← (Header.read db base).toOption
    guard (h.version ≥ 8)
    return h
  let stop := (second.map (·.base - 1)).getD db.count
  return { db, header, kf8 := second, resources := ((header.field? 108).getD stop, stop) }

/-- The header of the format that is used: the newer if there is one. -/
def Book.best (b : Book) : Header := b.kf8.getD b.header

def Book.locked (b : Book) : Bool := b.header.data.be16? 12 != some 0

/-- The start of a name or address inside `kindle:`, like `embed` and its number. -/
def part? (url : String) : Option (String × Nat) := do
  let "kindle" :: kind :: number :: _ := url.splitOn ":" | none
  let digits := number.toList.takeWhile fun c => c != '?' && c != '#'
  return (kind, ← base32? (String.ofList digits))

def Book.metadata (b : Book) : Metadata :=
  let h := b.best
  let first (kind : Nat) := (h.strings kind).head?
  let full : Option String := do
    let name := h.decode (h.data.slice (← h.field? 84) (min (← h.field? 88) 1000))
    let name := (String.ofList (name.toList.filter (· != '\x00'))).trimAscii.toString
    if name.isEmpty then none else some name
  let picture (kind : Nat) := (h.extraNumber? kind).map (· + 1)
  let cover := (first 129).bind part? |>.map (·.2)
  { title := ((first 503) <|> full).getD ""
    authors := h.strings 100
    publisher := first 101
    description := first 103
    subjects := h.strings 105
    date := first 106
    isbn := first 104
    language := (first 524).getD (language ((h.field? 92).getD 0))
    rtl := (first 525).any (·.endsWith "-rl") || first 527 == some "rtl"
    cover := (picture 201) <|> cover
    thumbnail := picture 202 }

/-- Text records can end with other things, each with its length at its end. This is where the text ends. -/
def textEnd (b : ByteArray) (flags : Nat) : Nat :=
  let stop := go 16 (flags / 2) b.size
  -- The rest of a character that the next record starts with.
  if flags % 2 == 1 then stop - ((b.byte (stop - 1)).toNat % 4 + 1) else stop
where
  go : Nat → Nat → Nat → Nat
    | 0, _, stop => stop
    | n + 1, flags, stop => go n (flags / 2) (if flags % 2 == 1 then stop - b.varintBefore stop else stop)

/-- However long those claim to be, text never ends after its record. -/
theorem textEnd_le (b : ByteArray) (flags : Nat) : textEnd b flags ≤ b.size := by
  have h : ∀ n f s, textEnd.go b n f s ≤ s := by
    intro n
    induction n with
    | zero => intro f s; exact Nat.le_refl _
    | succ n ih =>
      intro f s
      unfold textEnd.go
      refine Nat.le_trans (ih _ _) ?_
      split <;> omega
  have := h 16 (flags / 2) b.size
  unfold textEnd
  simp only
  split <;> omega

/-- Unpacked, and in the encoding that `Header.decode` knows about. -/
def Book.text (b : Book) (h : Header) : Result ByteArray := do
  if b.locked then throw "The book has copy protection."
  let length := (h.data.be32? 4).getD 0
  let compression := (h.data.be16? 0).getD 0
  let unpack : ByteArray → Option ByteArray ← match compression with
    | 1 => pure some
    | 2 => pure fun r => some (Compress.palmdoc r)
    | 17480 =>
      let first := (h.record? 112).getD 0
      let count := min ((h.field? 116).getD 0) b.db.count
      let some huffman := (List.range count).mapM (fun i => b.db.record? (first + i)) |>.bind Compress.Huffman.read?
        | throw "The book's dictionary is damaged."
      pure fun r => huffman.unpack 32 r .empty
    | _ => throw "The book is compressed in an unknown way."
  let trailers := (h.field? 240).getD 0 % 65536
  let mut text := ByteArray.emptyWithCapacity (min length largest)
  for i in [0:(h.data.be16? 8).getD 0] do
    let some r := b.db.record? (h.base + 1 + i) | throw "The book is cut short."
    let some more := unpack (r.extract 0 (textEnd r trailers)) | throw "The book's text is damaged."
    text := text ++ more
    if text.size > largest then throw "The book is too large."
  return if length > 0 then text.extract 0 length else text

/-! ### Pictures and fonts -/

private def font? (b : ByteArray) : Option ByteArray := do
  let size ← b.be32? 4
  let flags ← b.be32? 8
  let mut font := b.extract (← b.be32? 12) b.size
  if flags / 2 % 2 == 1 then
    let key := b.slice (← b.be32? 20) (← b.be32? 16)
    if key.size > 0 then
      for i in [0:min 1040 font.size] do font := font.set! i (font.byte i ^^^ key.byte (i % key.size))
  -- After zlib's header of two bytes.
  if flags % 2 == 1 then Deflate.inflate? (font.extract 2 font.size) (min size largest) else some font

/-- What kind of file something is, as the end of its name. -/
def kind? (b : ByteArray) : Option String :=
  if b.byte 0 == 0xff && b.byte 1 == 0xd8 then some "jpg"
  else if b.has "PNG" 1 then some "png"
  else if b.has "GIF8" then some "gif"
  else if b.has "BM" then some "bmp"
  else if b.has "FONT" then
    (font? b).bind fun f => if f.has "OTTO" then some "otf" else if f.be32? 0 == some 65536 || f.has "true" then some "ttf" else none
  else none

/-- They are counted from one. -/
def Book.resourceRecord? (b : Book) (number : Nat) : Option Nat :=
  let i := b.resources.1 + number - 1
  if 0 < number && i < b.resources.2 then some i else none

def Book.resource? (b : Book) (number : Nat) : Option ByteArray := do
  let r ← b.db.record? (← b.resourceRecord? number)
  if r.has "FONT" then font? r else some r

end Mobi
