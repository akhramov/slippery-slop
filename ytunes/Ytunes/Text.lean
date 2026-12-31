import Ytunes.Scan

/-! Text helpers: cleaning and folding names, hashing, numbers and dates. -/

namespace Text

def fnvStep (h : UInt64) (b : UInt8) : UInt64 := (h ^^^ b.toUInt64) * 0x100000001b3

def fnv (seed : UInt64) (b : ByteArray) (start : Nat := 0) (stop : Nat := b.size) : UInt64 :=
  b.foldl fnvStep (seed ^^^ 0xcbf29ce484222325) start stop

/-- Lower case for Latin, Greek and Cyrillic; Lean's own function only knows ASCII. -/
def lower (c : Char) : Char :=
  let n := c.toNat
  let odd := n % 2 == 1
  let to (k : Nat) := Char.ofNat (n + k)
  if n < 0x80 then c.toLower
  else if 0xC0 ≤ n && n ≤ 0xDE && n != 0xD7 then to 32
  else if n < 0x100 then c
  else if n == 0x130 then 'i'
  else if n == 0x178 then 'ÿ'
  else if (0x139 ≤ n && n ≤ 0x148) || (0x179 ≤ n && n ≤ 0x17E) then if odd then to 1 else c
  else if n ≤ 0x177 && n != 0x131 && n != 0x138 && n != 0x149 then if odd then c else to 1
  else if 0x1CD ≤ n && n ≤ 0x1DC then if odd then to 1 else c
  else if 0x1F8 ≤ n && n ≤ 0x21F then if odd then c else to 1
  else if n == 0x386 then 'ά'
  else if 0x388 ≤ n && n ≤ 0x38A then to 37
  else if n == 0x38C then 'ό'
  else if n == 0x38E || n == 0x38F then to 63
  else if 0x391 ≤ n && n ≤ 0x3AB then to 32
  else if 0x400 ≤ n && n ≤ 0x40F then to 80
  else if 0x410 ≤ n && n ≤ 0x42F then to 32
  else if (0x460 ≤ n && n ≤ 0x481) || (0x48A ≤ n && n ≤ 0x4BF) || (0x4D0 ≤ n && n ≤ 0x52F) then
    if odd then c else to 1
  else c

def upper (c : Char) : Char :=
  if c.toNat < 0x80 then c.toUpper
  else if c == 'ÿ' then 'Ÿ'
  else
    let candidate := [32, 1, 80, 37, 63].find? fun k => lower (Char.ofNat (c.toNat - k)) == c
    Char.ofNat (c.toNat - candidate.getD 0)

/-- Letters and digits of any script this program is likely to meet. -/
def isWord (c : Char) : Bool :=
  let n := c.toNat
  if n < 0x80 then c.isAlphanum
  else n == 0xAA || n == 0xB5 || n == 0xBA ||
    (n ≥ 0xC0 && n != 0xD7 && n != 0xF7 && !(0x300 ≤ n && n < 0x370) && !(0x2000 ≤ n && n < 0x2C00) &&
      !(0x3000 ≤ n && n < 0x3005) && n < 0xE000 || n ≥ 0xF900 && n < 0xFE00 || n ≥ 0x20000)

private def pairs : Char → String × String
  | '\u0300' => ("AEIOUaeiouNn", "ÀÈÌÒÙàèìòùǸǹ")
  | '\u0301' => ("AEIOUYaeiouyCcLlNnRrSsZz", "ÁÉÍÓÚÝáéíóúýĆćĹĺŃńŔŕŚśŹź")
  | '\u0302' => ("AEIOUaeiouCcGgHhJjSsWwYy", "ÂÊÎÔÛâêîôûĈĉĜĝĤĥĴĵŜŝŴŵŶŷ")
  | '\u0303' => ("ANOanoIiUu", "ÃÑÕãñõĨĩŨũ")
  | '\u0304' => ("AaEeIiOoUu", "ĀāĒēĪīŌōŪū")
  | '\u0306' => ("AaGgUuИи", "ĂăĞğŬŭЙй")
  | '\u0307' => ("CcEeGgIZz", "ĊċĖėĠġİŻż")
  | '\u0308' => ("AEIOUaeiouyYЕе", "ÄËÏÖÜäëïöüÿŸЁё")
  | '\u030a' => ("AaUu", "ÅåŮů")
  | '\u030b' => ("OoUu", "ŐőŰű")
  | '\u030c' => ("CcDdEeNnRrSsTtZz", "ČčĎďĚěŇňŘřŠšŤťŽž")
  | '\u0327' => ("CcSsTt", "ÇçŞşŢţ")
  | '\u0328' => ("AaEeIiUu", "ĄąĘęĮįŲų")
  | _ => ("", "")

/-- Joins a letter and a combining mark. Macs like to store "å" as "a" plus a ring. -/
def compose (base mark : Char) : Option Char :=
  let (a, b) := pairs mark
  (a.toList.zip b.toList).lookup base

def isBlank (c : Char) : Bool := c.isWhitespace || c.toNat < 0x20 || (0x7F ≤ c.toNat && c.toNat ≤ 0xA0)

/-- Does the work of `clean`. -/
def tidy (s : String) : String := Id.run do
  let mut out := ""
  -- Held back until it is known whether a mark or the end follows.
  let mut last : Option Char := none
  for c in s.toList do
    if 0x300 ≤ c.toNat && c.toNat ≤ 0x328 then
      if let some j := last.bind (compose · c) then
        last := some j
        continue
    if c == '\ufeff' then continue
    if isBlank c then
      if last.isNone || last == some ' ' then continue
    if let some l := last then out := out.push l
    last := some (if isBlank c then ' ' else c)
  match last with
  | some l => if l == ' ' then out else out.push l
  | none => out

/-- One line of tidy text: accents composed, control characters gone, no outer blanks. -/
def clean (s : String) : String := if Scan.plain s.toUTF8 then s else tidy s

private def foldTable : List (String × String) :=
  [("æ", "ae"), ("œ", "oe"), ("ß", "ss"), ("þ", "th"), ("àáâãäåāăą", "a"), ("çćĉċč", "c"), ("ďđð", "d"), ("èéêëēėęě", "e"),
   ("ĝğġ", "g"), ("ìíîïīįıĩ", "i"), ("łĺľ", "l"), ("ñńň", "n"), ("òóôõöøōő", "o"), ("ŕř", "r"), ("śşšș", "s"),
   ("ţťț", "t"), ("ùúûüūůűų", "u"), ("ýÿ", "y"), ("źżž", "z"), ("ё", "е")]

private def foldChar (nordic : Bool) (c : Char) (out : String) : String :=
  if c.toNat < 0x80 then out.push c
  -- '{', '|' and '}' directly follow 'z', which gives the Norwegian order for free.
  else if nordic && (c == 'æ' || c == 'ä') then out.push '{'
  else if nordic && (c == 'ø' || c == 'ö') then out.push '|'
  else if nordic && c == 'å' then out.push '}'
  else match foldTable.find? (·.1.any (· == c)) with
    | some (_, r) => out ++ r
    | none => out.push c

/-- Sort key: case and accents folded, leading punctuation skipped, "The " ignored. -/
def sortKey (s : String) (nordic : Bool) : String :=
  let l := (s.toList.dropWhile (!isWord ·)).map lower
  let l := match l with
    | 't' :: 'h' :: 'e' :: ' ' :: c :: r => c :: r
    | l => l
  l.foldl (fun out c => foldChar nordic c out) ""

/-- The heading a sort key belongs under in the iPod's quick-scroll index. -/
def indexLetter (key : String) : UInt16 :=
  match key.toList.head? with
  | some '{' => 'Æ'.toNat.toUInt16
  | some '|' => 'Ø'.toNat.toUInt16
  | some '}' => 'Å'.toNat.toUInt16
  | some c => if isWord c && !c.isDigit then (upper c).toNat.toUInt16 else 48
  | none => 48

/-- Whether the user's language puts æ, ø and å after z. -/
def nordic : IO Bool := do
  for n in ["LC_ALL", "LC_COLLATE", "LANG"] do
    if let some v ← IO.getEnv n then
      -- "C" is a common default for LC_COLLATE. It means no language, so the next one decides.
      unless ["", "C", "C.UTF-8", "POSIX"].contains v do return ["nb", "nn", "no", "da"].any (v.startsWith ·)
  return false

/-- Reads the leading digits of a string: "3/12" is 3, "2019-05-01" is 2019. -/
def number (s : String) : Nat :=
  ((s.toList.dropWhile Char.isWhitespace).takeWhile Char.isDigit).foldl (fun n c => n * 10 + (c.toNat - 48)) 0

private def pad (w n : Nat) : String :=
  let s := toString n
  "".pushn '0' (w - s.length) ++ s

def pad2 := pad 2
def pad4 := pad 4

def timeText (s : Nat) : String :=
  if s < 3600 then s!"{s / 60}:{pad2 (s % 60)}" else s!"{s / 3600}:{pad2 (s / 60 % 60)}:{pad2 (s % 60)}"

def bytesText (n : Nat) : String :=
  let (d, u) := if n < 1000000 then (1000, "KB") else if n < 1000000000 then (1000000, "MB") else (1000000000, "GB")
  if n / d < 100 then s!"{n / d}.{n % d * 10 / d} {u}" else s!"{n / d} {u}"

private def hexDigit (n : UInt8) : Char := Char.ofNat (if n < 10 then n + 48 else n + 87).toNat

def hex (b : ByteArray) : String :=
  b.foldl (fun s x => (s.push (hexDigit (x >>> 4))).push (hexDigit (x &&& 15))) ""

def parseHex (s : String) : Option Nat :=
  if s.isEmpty then none else s.toList.foldlM (init := 0) fun n c =>
    if c.isDigit then some (n * 16 + (c.toNat - 48))
    else if 'a' ≤ c.toLower && c.toLower ≤ 'f' then some (n * 16 + (c.toLower.toNat - 87))
    else none

end Text

namespace Text

def lowerAll (s : String) : String := s.map lower

/-- Whether `hay` contains `needle`. -/
def contains (hay needle : String) : Bool := Scan.has hay.toUTF8 needle.toUTF8

def percentEncode (s : String) : String :=
  s.toUTF8.foldl (init := "") fun o b =>
    let c := Char.ofNat b.toNat
    if b < 0x80 && (c.isAlphanum || "-._~".any (· == c)) then o.push c else o ++ "%" ++ (hex ⟨#[b]⟩).map Char.toUpper

def fnvText (seed : UInt64) (s : String) : UInt64 := fnv seed s.toUTF8

/-- Two-letter country of the user's locale, for shop catalogues. -/
def country : IO String := do
  for n in ["LC_ALL", "LANG"] do
    match ((← IO.getEnv n).getD "").splitOn "_" with
    | _ :: r :: _ => let c := String.ofList (r.toList.take 2); if c.length == 2 && c.all Char.isUpper then return c
    | _ => pure ()
  return "US"

/-! ### Dates -/

private def daysFromCivil (y m d : Int) : Int :=
  let y := if m ≤ 2 then y - 1 else y
  let era := y.fdiv 400
  let yoe := y - era * 400
  let doy := (153 * (m + if m > 2 then -3 else 9) + 2) / 5 + d - 1
  era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468

/-- Unix time as YYYY-MM-DD. -/
def dateText (t : Int) : String :=
  let z := t.fdiv 86400 + 719468
  let era := z.fdiv 146097
  let doe := z - era * 146097
  let yoe := (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365
  let doy := doe - (365 * yoe + yoe / 4 - yoe / 100)
  let mp := (5 * doy + 2) / 153
  let m := if mp < 10 then mp + 3 else mp - 9
  let y := yoe + era * 400 + if m ≤ 2 then 1 else 0
  s!"{pad4 y.toNat}-{pad2 m.toNat}-{pad2 (doy - (153 * mp + 2) / 5 + 1).toNat}"

/-- "1:02:03", "62:03" or plain seconds. -/
def parseDuration (s : String) : Nat := (s.splitOn ":").foldl (fun t p => t * 60 + number p) 0

private def clock (s : String) : Nat := if (s.splitOn ":").length == 2 then 60 * parseDuration s else parseDuration s

private def zone (z : String) : Int :=
  let named := [("EST", -5), ("EDT", -4), ("CST", -6), ("CDT", -5), ("MST", -7), ("MDT", -6), ("PST", -8), ("PDT", -7)]
  let n := number (String.ofList (z.toList.filter Char.isDigit))
  let secs : Int := n / 100 * 3600 + n % 100 * 60
  if z.startsWith "+" then secs else if z.startsWith "-" then -secs else (named.lookup z).getD 0 * 3600

/-- Parses both "Tue, 30 Dec 2026 13:30:00 +0100" and "2026-12-30T13:30:00+01:00". Zero if neither. -/
def parseDate (s : String) : Int :=
  let l := s.toList.dropWhile Char.isWhitespace
  let part (a n : Nat) := String.ofList ((l.drop a).take n)
  if l.length ≥ 19 && l[4]? == some '-' then
    let z := (l.drop 19).dropWhile fun c => c == '.' || c.isDigit
    daysFromCivil (number (part 0 4)) (number (part 5 2)) (number (part 8 2)) * 86400 + clock (part 11 8) - zone (String.ofList z)
  else
    let rest := match s.splitOn "," with | _ :: r :: _ => r | _ => s
    match (rest.split Char.isWhitespace).toList.map (·.toString) |>.filter (· != "") with
    | d :: m :: y :: t :: z =>
      let months := ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"]
      match months.idxOf? ((String.ofList (m.toList.take 3)).toLower) with
      | some i =>
        let y := number y
        daysFromCivil (if y < 100 then y + 2000 else y) (i + 1) (number d) * 86400 + clock t - zone (z.headD "")
      | none => 0
    | _ => 0

end Text
