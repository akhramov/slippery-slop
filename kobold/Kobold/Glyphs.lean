import Kobold.Entities
import Kobold.Pdf

/-! What is on a page of a PDF: letters and pictures, and where they are. -/

namespace Pdf

/-! ### Fonts -/

structure Font where
  /-- Codes have two bytes. -/
  wide : Bool := false
  letters : Std.HashMap Nat String := {}
  widths : Std.HashMap Nat Float := {}
  missing : Float := 0
  /-- Width of one unit. -/
  unit : Float := 0.001
  family : String := ""
  bold : Bool := false
  italic : Bool := false
deriving Inhabited

/-- Adobe's names that are not those of HTML, each after its character. -/
private def adobe : Std.HashMap String Char :=
  let list := " space !exclam #numbersign $dollar %percent &ampersand 'quotesingle (parenleft )parenright *asterisk +plus ,comma " ++
    "-hyphen .period /slash 0zero 1one 2two 3three 4four 5five 6six 7seven 8eight 9nine :colon ;semicolon <less =equal >greater " ++
    "?question @at [bracketleft \\backslash ]bracketright ^asciicircum _underscore `grave {braceleft |bar }braceright ~asciitilde " ++
    "\"quotedbl ‘quoteleft ’quoteright ‚quotesinglbase “quotedblleft ”quotedblright „quotedblbase –endash —emdash …ellipsis " ++
    "•bullet †dagger ‡daggerdbl ‹guilsinglleft ›guilsinglright «guillemotleft »guillemotright ™trademark ©copyright ®registered " ++
    "ßgermandbls ıdotlessi ŁLslash łlslash ŽZcaron žzcaron €Euro ⁄fraction −minus ·periodcentered ¡exclamdown ¿questiondown " ++
    "£sterling ¯macron ˆcircumflex ˜tilde ¨dieresis ´acute ¸cedilla ˚ring ˇcaron ˘breve ˙dotaccent ˛ogonek ˝hungarumlaut " ++
    "ªordfeminine ºordmasculine ¦brokenbar ¬logicalnot °degree ±plusminus µmu ¹onesuperior ²twosuperior ³threesuperior " ++
    "¼onequarter ½onehalf ¾threequarters ×multiply ÷divide ÐEth ðeth ﬁfi ﬂfl ﬀff ﬃffi ﬄffl " ++
    "ĀAmacron āamacron ĒEmacron ēemacron ĪImacron īimacron ŌOmacron ōomacron ŪUmacron ūumacron ĂAbreve ăabreve ĄAogonek ąaogonek " ++
    "ĆCacute ćcacute ČCcaron čccaron ĎDcaron đdcroat ĐDcroat ĘEogonek ęeogonek ĚEcaron ěecaron ĞGbreve ğgbreve İIdotaccent " ++
    "ŃNacute ńnacute ŇNcaron ňncaron ŐOhungarumlaut őohungarumlaut ŘRcaron řrcaron ŚSacute śsacute ŞScedilla şscedilla " ++
    "ŤTcaron ťtcaron ŮUring ůuring ŰUhungarumlaut űuhungarumlaut ŹZacute źzacute ŻZdotaccent żzdotaccent"
  let own := (list.splitOn " ").filterMap fun e => match e.toList with | c :: name => if name.isEmpty then none else some (String.ofList name, c) | [] => none
  let all : Std.HashMap String Char := (Entities.names ++ own).foldl (fun m (n, c) => m.insert n c) {}
  (all.insert "space" ' ').insert "nbspace" ' '

private def hex? (s : String) : Option Nat := if s.isEmpty then none else s.toList.foldlM (init := 0) fun n c =>
  if c.isDigit then some (16 * n + (c.toNat - 48)) else if 'A' ≤ c && c ≤ 'F' then some (16 * n + (c.toNat - 55)) else none

/-- The text for a glyph's name, like `f_i.alt` or `uni0041`. -/
def named (name : String) : String :=
  let base := (name.splitOn ".").headD ""
  String.join ((base.splitOn "_").map one)
where
  one (n : String) : String :=
    if let some c := adobe[n]? then plain c
    else if n.length == 1 then n
    else if n.startsWith "uni" then ((hex? ((n.drop 3).take 4).toString).map fun c => toString (Char.ofNat c)).getD ""
    else if n.startsWith "u" then ((hex? (n.drop 1).toString).map fun c => toString (Char.ofNat c)).getD ""
    -- Old fonts call small capitals and figures like this.
    else if n.endsWith "small" && n.length == 6 then ((n.take 1).toString).toLower
    else if n.endsWith "oldstyle" then ((adobe[(n.dropEnd 8).toString]?).map toString).getD ""
    else ""
  plain (c : Char) : String := match c with
    | 'ﬁ' => "fi" | 'ﬂ' => "fl" | 'ﬀ' => "ff" | 'ﬃ' => "ffi" | 'ﬄ' => "ffl" | '\u00ad' => "-" | c => toString c

/-- Mac OS Roman from 128 on. -/
private def macRoman : Array Char := ("ÄÅÇÉÑÖÜáàâäãåçéèêëíìîïñóòôöõúùûü†°¢£§•¶ß®©™´¨≠ÆØ∞±≤≥¥µ∂∑∏π∫ªºΩæø¿¡¬√ƒ≈∆«»…\u00a0ÀÃÕŒœ" ++
  "–—“”‘’÷◊ÿŸ⁄€‹›ﬁﬂ‡·‚„‰ÂÊÁËÈÍÎÏÌÓÔ\uf8ffÒÚÛÙıˆ˜¯˘˙˚¸˝˛ˇ").toList.toArray

/-- What is different from Windows' letters in the encoding that fonts have by themselves. -/
private def standard : List (Nat × String) :=
  [(0x27, "’"), (0x60, "‘"), (0xa4, "⁄"), (0xa6, "ƒ"), (0xa8, "¤"), (0xa9, "'"), (0xaa, "“"), (0xac, "‹"), (0xad, "›"), (0xae, "fi"), (0xaf, "fl"),
   (0xb1, "–"), (0xb2, "†"), (0xb3, "‡"), (0xb4, "·"), (0xb7, "•"), (0xb8, "‚"), (0xb9, "„"), (0xba, "”"), (0xbc, "…"), (0xbd, "‰"),
   (0xd0, "—"), (0xe1, "Æ"), (0xe3, "ª"), (0xe8, "Ł"), (0xe9, "Ø"), (0xea, "Œ"), (0xeb, "º"), (0xf1, "æ"), (0xf5, "ı"), (0xf8, "ł"), (0xf9, "ø"), (0xfa, "œ"), (0xfb, "ß")]

private def base (encoding : String) (code : Nat) : String :=
  if code < 32 then "" else if encoding == "MacRomanEncoding" && code ≥ 128 then named.plain (macRoman.getD (code - 128) ' ')
  else if encoding == "WinAnsiEncoding" then (if code == 0xad then "-" else toString (Entities.windows1252 code))
  else ((standard.lookup code).getD (toString (Entities.windows1252 code)))

/-- The table from codes to text that most fonts have. -/
private def toUnicode (b : ByteArray) (start : Std.HashMap Nat String) : Std.HashMap Nat String := Id.run do
  let code (b : ByteArray) : Nat := b.foldl (fun n c => n * 256 + c.toNat) 0
  let mut m := start
  let mut i := 0
  let mut stack : Array Value := #[]
  for _ in [0:b.size] do
    let (t, j) := item b i
    i := j
    match t with
    | .done => break
    | .value v => stack := stack.push v
    | .word w =>
      if w == "endbfchar" then
        for k in [0:stack.size / 2] do
          if let (.text a, .text t) := (stack.getD (2 * k) .null, stack.getD (2 * k + 1) .null) then m := m.insert (code a) (utf16 t)
      if w == "endbfrange" then
        for k in [0:stack.size / 3] do
          if let (.text a, .text z) := (stack.getD (3 * k) .null, stack.getD (3 * k + 1) .null) then
            let first := code a
            for n in [0:min (code z + 1 - first) 65536] do
              match stack.getD (3 * k + 2) .null with
              | .text t =>
                let last := t.size - 2
                let t := (t.extract 0 last) ++ (let v := (t.be16? last).getD 0 + n; ByteArray.mk #[(v / 256).toUInt8, v.toUInt8])
                m := m.insert (first + n) (utf16 t)
              | .list l => if let some (Value.text t) := l[n]? then m := m.insert (first + n) (utf16 t)
              | _ => pure ()
      stack := #[]
  -- Ligatures are written out, and control characters mean nothing.
  return m.fold (init := m) fun m k t =>
    if t.any fun c => ('ﬀ' ≤ c && c ≤ 'ﬄ') || c < ' ' || c == '\u00ad' || c == '\ufffd' then
      m.insert k (String.join ((t.toList.filter fun c => c ≥ ' ' && c != '\ufffd').map named.plain)) else m

def File.font (f : File) (v : Value) : Font := Id.run do
  let wide := f.field v "Subtype" matches .name "Type0"
  let inner := if wide then f.get ((f.field v "DescendantFonts").items.getD 0 .null) else f.get v
  let about := f.field inner "FontDescriptor"
  let name := ((f.field v "BaseFont").name?).getD ""
  let name := if (name.splitOn "+").length > 1 then "+".intercalate ((name.splitOn "+").drop 1) else name
  let low := name.toLower
  let flags := ((f.field about "Flags").nat?).getD 0
  let says (words : List String) := words.any fun w => (low.splitOn w).length > 1
  let mut widths : Std.HashMap Nat Float := {}
  let mut letters : Std.HashMap Nat String := {}
  let mut missing := ((f.field about "MissingWidth").number?).getD 0
  let mut unit := 0.001
  if wide then
    missing := ((f.field inner "DW").number?).getD 1000
    let w := (f.field inner "W").items.map f.get
    let mut k := 0
    for _ in [0:w.size] do
      if k ≥ w.size then break
      let first := ((w.getD k .null).nat?).getD 0
      match w.getD (k + 1) .null with
      | .list a =>
        for h : n in [0:a.size] do if let some x := (f.get a[n]).number? then widths := widths.insert (first + n) x
        k := k + 2
      | last =>
        if let some x := (w.getD (k + 2) .null).number? then
          for n in [0:min (((last.nat?).getD 0) + 1 - first) 65536] do widths := widths.insert (first + n) x
        k := k + 3
  else
    let first := ((f.field v "FirstChar").nat?).getD 0
    let w := (f.field v "Widths").items
    for h : n in [0:w.size] do if let some x := (f.get w[n]).number? then widths := widths.insert (first + n) x
    let encoding := f.field v "Encoding"
    let of := ((encoding.name?) <|> (f.field encoding "BaseEncoding").name?).getD ""
    for code in [0:256] do letters := letters.insert code (base of code)
    let mut code := 0
    for d in (f.field encoding "Differences").items do
      match f.get d with
      | .number n => code := n.toUInt64.toNat
      | .name n =>
        letters := letters.insert code (named n)
        code := code + 1
      | _ => pure ()
    if let .list m := f.field v "FontMatrix" then unit := ((f.get (m.getD 0 .null)).number?).getD 0.001
  if let some o := f.object? (((f.get v).fields.lookup "ToUnicode").getD .null) then if let some b := f.stream? o then letters := toUnicode b letters
  return { wide, letters, widths, missing, unit,
           family := (low.splitOn "-").headD "" |>.takeWhile (fun c => c != ',') |>.toString
           bold := says ["bold", "black", "heavy"] || flags / 2 ^ 18 % 2 == 1
           italic := says ["italic", "oblique"] || low.endsWith "-it" || flags / 64 % 2 == 1 }

/-! ### Contents -/

structure Matrix where
  a : Float := 1
  b : Float := 0
  c : Float := 0
  d : Float := 1
  e : Float := 0
  f : Float := 0
deriving Inhabited

/-- First `m`, and then `n`. -/
private def Matrix.then (m n : Matrix) : Matrix :=
  { a := m.a * n.a + m.b * n.c, b := m.a * n.b + m.b * n.d, c := m.c * n.a + m.d * n.c, d := m.c * n.b + m.d * n.d
    e := m.e * n.a + m.f * n.c + n.e, f := m.e * n.b + m.f * n.d + n.f }

private def matrix (v : Array Value) : Option Matrix :=
  match v.toList.filterMap (·.number?) with | [a, b, c, d, e, f] => some { a, b, c, d, e, f } | _ => none

structure Glyph where
  x : Float
  y : Float
  /-- Where the next one would start. -/
  stop : Float
  size : Float
  text : String
  family : String
  bold : Bool
  italic : Bool
  /-- Text that is there but cannot be seen, as it is in scanned books. -/
  hidden : Bool
deriving Inhabited

structure Picture where
  object : Nat
  /-- Left, bottom, right and top. -/
  box : Float × Float × Float × Float

private structure Pen where
  m : Matrix := {}
  font : Font := default
  size : Float := 1
  spacing : Float := 0
  words : Float := 0
  stretch : Float := 1
  leading : Float := 0
  rise : Float := 0
  mode : Nat := 0
deriving Inhabited

structure Drawing where
  glyphs : Array Glyph := #[]
  pictures : Array Picture := #[]
  fonts : Std.HashMap Nat Font := {}

private def show_ (pen : Pen) (tm : Matrix) (b : ByteArray) (out : Array Glyph) : Matrix × Array Glyph := Id.run do
  let mut tm := tm
  let mut out := out
  let f := pen.font
  for i in [0:if f.wide then b.size / 2 else b.size] do
    let code := if f.wide then (b.be16? (2 * i)).getD 0 else (b.byte i).toNat
    let w := f.widths.getD code f.missing * f.unit * pen.size
    let at_ := (({ a := pen.size * pen.stretch, d := pen.size, f := pen.rise } : Matrix).then tm).then pen.m
    let step := (w + pen.spacing + (if code == 32 && !f.wide then pen.words else 0)) * pen.stretch
    let whole := tm.then pen.m
    -- Only text that goes from left to right.
    if at_.a > 0 && at_.b.abs < 0.1 * at_.a then
      let text := f.letters.getD code ""
      if !text.isEmpty then
        out := out.push { x := at_.e, y := at_.f, stop := at_.e + w * pen.stretch * whole.a, size := (at_.c * at_.c + at_.d * at_.d).sqrt, text
                          family := f.family, bold := f.bold, italic := f.italic || at_.c > 0.1 * at_.d, hidden := pen.mode == 3 }
    tm := ({ e := step } : Matrix).then tm
  return (tm, out)

private def draw (f : File) : (depth : Nat) → (resources : Value) → (start : Matrix) → (b : ByteArray) → Drawing → Drawing
  | 0, _, _, _, out => out
  | depth + 1, resources, start, b, out => Id.run do
    let mut out := out
    let mut pen : Pen := { m := start }
    let mut saved : List Pen := []
    let mut tm : Matrix := {}
    let mut line : Matrix := {}
    let mut args : Array Value := #[]
    let mut i := 0
    for _ in [0:b.size] do
      let (t, j) := item b i
      i := j
      let .word w := t | match t with
        | .value v => args := args.push v; continue
        | _ => break
      let n (k : Nat) : Float := ((args.getD k .null).number?).getD 0
      let down (pen : Pen) (line : Matrix) := ({ f := -pen.leading } : Matrix).then line
      match w with
      | "q" => saved := pen :: saved
      | "Q" => if let p :: rest := saved then pen := p; saved := rest
      | "cm" => if let some m := matrix args then pen := { pen with m := m.then pen.m }
      | "BT" => tm := {}; line := {}
      | "Tf" =>
        if let some (Value.name name) := args[0]? then
          let fonts := f.field resources "Font"
          let v := (fonts.fields.lookup name).getD .null
          let mut font := default
          if let .ref r := v then
            match out.fonts[r]? with
            | some known => font := known
            | none =>
              font := f.font v
              out := { out with fonts := out.fonts.insert r font }
          else font := f.font v
          pen := { pen with font, size := n 1 }
      | "Tm" => if let some m := matrix args then tm := m; line := m
      | "Td" => line := ({ e := n 0, f := n 1 } : Matrix).then line; tm := line
      | "TD" => pen := { pen with leading := -(n 1) }; line := ({ e := n 0, f := n 1 } : Matrix).then line; tm := line
      | "T*" => line := down pen line; tm := line
      | "Tc" => pen := { pen with spacing := n 0 }
      | "Tw" => pen := { pen with words := n 0 }
      | "Tz" => pen := { pen with stretch := n 0 / 100 }
      | "TL" => pen := { pen with leading := n 0 }
      | "Ts" => pen := { pen with rise := n 0 }
      | "Tr" => pen := { pen with mode := (n 0).toUInt64.toNat }
      | "Tj" | "'" | "\"" =>
        if w != "Tj" then line := down pen line; tm := line
        if w == "\"" then pen := { pen with words := n 0, spacing := n 1 }
        if let some (Value.text s) := args.back? then
          let (m, glyphs) := show_ pen tm s out.glyphs
          tm := m; out := { out with glyphs }
      | "TJ" =>
        for v in (args.getD 0 .null).items do
          match v with
          | .text s =>
            let (m, glyphs) := show_ pen tm s out.glyphs
            tm := m; out := { out with glyphs }
          | .number k => tm := ({ e := -k / 1000 * pen.size * pen.stretch } : Matrix).then tm
          | _ => pure ()
      | "Do" =>
        if let some (Value.name name) := args[0]? then
          let v := ((f.field resources "XObject").fields.lookup name).getD .null
          if let some o := f.object? v then
            match f.field o.value "Subtype" with
            | .name "Form" =>
              let own := (matrix ((f.field o.value "Matrix").items.map f.get)).getD {}
              let inner := match f.field o.value "Resources" with | .null => resources | r => r
              if let some b := f.stream? o then out := draw f depth inner (own.then pen.m) b out
            | .name "Image" =>
              let m := pen.m
              if let .ref object := v then
                let (x, y) := (m.e + m.a + m.c, m.f + m.b + m.d)
                out := { out with pictures := out.pictures.push { object, box := (min m.e x, min m.f y, max m.e x, max m.f y) } }
            | _ => pure ()
      | "BI" =>
        -- A small picture in between. Its end is a word of its own.
        i := b.findText "ei" (b.findText "id" i)
        i := i + 2
      | _ => pure ()
      args := #[]
    return out

/-- What can be seen on a page, in the order in which it is drawn, from the corner at the left and bottom. -/
def File.drawing (f : File) (p : Page) (fonts : Std.HashMap Nat Font) : Drawing := Id.run do
  let (left, bottom, right, top) := p.box
  let start : Matrix := match p.rotation with
    | 1 => { a := 0, b := -1, c := 1, d := 0, e := -bottom, f := right }
    | 2 => { a := -1, d := -1, e := right, f := top }
    | 3 => { a := 0, b := 1, c := -1, d := 0, e := top, f := -left }
    | _ => { e := -left, f := -bottom }
  let (width, height) := if p.rotation % 2 == 1 then (top - bottom, right - left) else (right - left, top - bottom)
  let parts := match p.value.fields.lookup "Contents" with
    | some (.ref n) => match f.get (.ref n) with | .list a => a | _ => #[.ref n]
    | some v => v.items
    | none => #[]
  let b := parts.foldl (init := ByteArray.empty) fun b v => match (f.object? v).bind f.stream? with | some s => (b ++ s).push 10 | none => b
  let d := draw f 6 p.resources start b { fonts }
  return { d with glyphs := d.glyphs.filter fun g => g.x > -1 && g.stop < width + 1 + g.size && g.y > -1 && g.y < height + 1 && g.size > 0.5 }

end Pdf
