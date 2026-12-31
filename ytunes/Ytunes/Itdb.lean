import Std.Data.HashMap
import Std.Data.HashSet
import Ytunes.Scan
import Ytunes.Text
import Ytunes.Sha1
import Ytunes.Plan

/-!
Reads and writes the iPod's music database, `iTunesDB`.

Everything already on the iPod is carried over byte for byte: tracks, play statistics, artwork
links, playlists and smart playlists made by iTunes or other programs. Only the parts that depend
on the set of tracks are made anew. New tracks are first turned into the same raw records, so one
code path writes both.

The format was worked out by the iPodLinux and libgpod projects.
-/

namespace Itdb

abbrev Res := Except String

-- Kinds of strings.
def TITLE : UInt32 := 1
def PATH : UInt32 := 2
def ALBUM : UInt32 := 3
def ARTIST : UInt32 := 4
def GENRE : UInt32 := 5
def FILETYPE : UInt32 := 6
def COMPOSER : UInt32 := 12
def PODCAST_URL : UInt32 := 15
def ALBUM_ARTIST : UInt32 := 22

private def headLen : Nat := 0x248
private def firstId : UInt32 := 52

/-! ### Bytes -/

private def byte (b : ByteArray) (o : Nat) : UInt8 := if h : o < b.size then b[o] else 0
private def u16 (b : ByteArray) (o : Nat) : UInt32 := (byte b o).toUInt32 ||| (byte b (o + 1)).toUInt32 <<< 8
def u32 (b : ByteArray) (o : Nat) : UInt32 :=
  if h : o + 4 ≤ b.size then b[o].toUInt32 ||| b[o + 1].toUInt32 <<< 8 ||| b[o + 2].toUInt32 <<< 16 ||| b[o + 3].toUInt32 <<< 24
  else u16 b o ||| u16 b (o + 2) <<< 16

private def put32 (b : ByteArray) (v : UInt32) : ByteArray :=
  (((b.push v.toUInt8).push (v >>> 8).toUInt8).push (v >>> 16).toUInt8).push (v >>> 24).toUInt8
private def puts (b : ByteArray) (vs : List UInt32) : ByteArray := vs.foldl put32 b
private def set32 (b : ByteArray) (o : Nat) (v : UInt32) : ByteArray :=
  (((b.set! o v.toUInt8).set! (o + 1) (v >>> 8).toUInt8).set! (o + 2) (v >>> 16).toUInt8).set! (o + 3) (v >>> 24).toUInt8
private def set64 (b : ByteArray) (o : Nat) (v : UInt64) : ByteArray := set32 (set32 b o v.toUInt32) (o + 4) (v >>> 32).toUInt32
private def zeros (b : ByteArray) (n : Nat) : ByteArray := (Scan.pad b n).1
private def append (b src : ByteArray) (at_ len : Nat) : ByteArray := src.copySlice at_ b b.size len false
private def magic (b : ByteArray) (s : String) : ByteArray := s.foldl (fun b c => b.push c.toNat.toUInt8) b

/-- The kinds of records, each named by four letters. -/
structure Tag where
  word : UInt32

private def tag (a b c d : Char) : Tag :=
  ⟨a.toNat.toUInt32 ||| b.toNat.toUInt32 <<< 8 ||| c.toNat.toUInt32 <<< 16 ||| d.toNat.toUInt32 <<< 24⟩

private def MHBD := tag 'm' 'h' 'b' 'd'
private def MHSD := tag 'm' 'h' 's' 'd'
private def MHLT := tag 'm' 'h' 'l' 't'
private def MHIT := tag 'm' 'h' 'i' 't'
private def MHLP := tag 'm' 'h' 'l' 'p'
private def MHYP := tag 'm' 'h' 'y' 'p'
private def MHIP := tag 'm' 'h' 'i' 'p'
private def MHOD := tag 'm' 'h' 'o' 'd'
private def MHDP := tag 'm' 'h' 'd' 'p'

/-! ### Reading -/

/-- A record inside a larger buffer. -/
structure Rec where
  src : ByteArray
  pos : Nat
  len : Nat
  /-- Known once, when the record is found, instead of checked at every number read from it. -/
  inside : pos + len ≤ src.usize.toNat

instance : Inhabited Rec := ⟨.empty, 0, 0, Nat.zero_le _⟩

namespace Rec
@[inline] def u32 (r : Rec) (o : Nat) : UInt32 :=
  if h : o + 4 ≤ r.len then Scan.word r.src (r.pos + o) (by have := r.inside; omega) else 0
def u8 (r : Rec) (o : Nat) : UInt8 := if o < r.len then byte r.src (r.pos + o) else 0
def head (r : Rec) : Nat := min (r.u32 4).toNat r.len
def stop (r : Rec) : Nat := r.pos + r.len
def body (r : Rec) : Nat := r.pos + r.head
end Rec

private def damaged : String := "The iPod's music database is damaged. Nothing was changed"

/-- The record at `at_`, if it is one and ends before `stop`. One check covers all three numbers at its start. -/
def record? (b : ByteArray) (at_ stop : Nat) (h : stop ≤ b.usize.toNat) (name : Tag) : Option Rec :=
  if room : at_ + 12 ≤ stop then
    if Scan.word b at_ (by omega) == name.word then
      let head := (Scan.word b (at_ + 4) (by omega)).toNat
      let total := (Scan.word b (at_ + 8) (by omega)).toNat
      if fits : 12 ≤ head ∧ head ≤ total ∧ at_ + total ≤ stop then some ⟨b, at_, total, Nat.le_trans fits.2.2 h⟩ else none
    else none
  else none

/-- An accepted record lies inside the data, and is long enough for walking over records to end. -/
theorem record?_inside {b : ByteArray} {at_ stop : Nat} {h : stop ≤ b.usize.toNat} {name : Tag} {r : Rec} (e : record? b at_ stop h name = some r) :
    r.src = b ∧ r.pos = at_ ∧ 12 ≤ r.len ∧ r.pos + r.len ≤ stop := by
  unfold record? at e
  split at e
  · split at e
    · simp only at e
      split at e
      · next fits =>
        cases e
        exact ⟨rfl, rfl, Nat.le_trans fits.1 fits.2.1, fits.2.2⟩
      · cases e
    · cases e
  · cases e

/-- The record at `at_` within another. -/
private def Rec.at? (r : Rec) (at_ : Nat) (name : Tag) : Option Rec := record? r.src at_ r.stop r.inside name

private def Rec.at (r : Rec) (at_ : Nat) (name : Tag) : Res Rec :=
  match r.at? at_ name with
  | some r => .ok r
  | none => .error damaged

/-- A track is a record too; a playlist's title is stored the same way. -/
abbrev Track := Rec

namespace Rec

def id (t : Track) : UInt32 := t.u32 0x10
def size (t : Track) : UInt32 := t.u32 0x24
def ms (t : Track) : UInt32 := t.u32 0x28
/-- Only in records that are long enough, that is, from iTunes 4.9 on. -/
def isPodcast (t : Track) : Bool := t.u32 4 ≥ 0xd4 && t.u32 0xd0 &&& 4 != 0

private def find (t : Track) (kind : UInt32) (at_ : Nat) : Option Rec :=
  match _h : t.at? at_ MHOD with
  | none => none
  | some m => if m.u32 12 == kind then some m else find t kind m.stop
termination_by t.stop - at_
decreasing_by
  have := record?_inside _h
  simp only [Rec.stop] at *
  omega

def raw (t : Track) (kind : UInt32) : Option Rec := t.find kind t.body

private def latin (b : ByteArray) : String := (String.fromUTF8? b).getD (b.foldl (fun s x => s.push (Char.ofNat x.toNat)) "")

/-- Reads `n` units from `at_` on; `high` is the first half of a letter that takes two. -/
private def utf16 (b : ByteArray) (at_ n : Nat) (h : at_ + 2 * n ≤ b.usize.toNat) (s : String := "") (high : UInt32 := 0) : String :=
  match n with
  | 0 => s
  | n + 1 =>
    let u := Scan.half b at_ (by omega)
    if u < 0xd800 || u ≥ 0xe000 then utf16 b (at_ + 2) n (by omega) (s.push (Char.ofNat u.toNat)) high
    else if u < 0xdc00 then utf16 b (at_ + 2) n (by omega) s u
    else utf16 b (at_ + 2) n (by omega) (s.push (if high == 0 then '\ufffd' else Char.ofNat (0x10000 + ((high &&& 0x3ff) <<< 10 ||| (u &&& 0x3ff)).toNat))) 0

/-- Where a string's letters start, how many bytes they have, and whether each takes one byte or two. -/
private def letters (m : Rec) : Nat × Nat × Bool := (m.pos + 40, min (m.u32 28).toNat (m.len - 40), m.u32 24 != 2)

def string (t : Track) (kind : UInt32) : String :=
  match t.raw kind with
  | none => ""
  | some m =>
    if kind == PODCAST_URL then latin (m.src.extract m.body m.stop)
    else
      let (at_, len, wide) := m.letters
      if wide then (if h : at_ + 2 * (len / 2) ≤ m.src.usize.toNat then utf16 m.src at_ (len / 2) h else "") else latin (m.src.extract at_ (at_ + len))

private def hashOf (t : Track) (seed : UInt64) (kind : UInt32) : UInt64 :=
  match t.raw kind with
  | some m => Text.fnv seed m.src (m.pos + 40) (max m.stop (m.pos + 40))
  | none => seed

/-- The name of the file relative to the mount point. -/
def path (t : Track) : String :=
  String.ofList (((t.string PATH).toList.dropWhile (· == ':')).map fun c => if c == ':' then '/' else c)

/-- The key of the song or episode this program copied; none for other people's tracks. -/
def key (t : Track) : Option UInt64 := do
  let m ← t.raw PATH
  let (at_, len, wide) := m.letters
  let unit (i : Nat) : UInt32 := if wide then u16 m.src (at_ + 2 * i) else (byte m.src (at_ + i)).toUInt32
  let n := if wide then len / 2 else len
  -- The file's name: what follows the last colon.
  let rec name : Nat → Nat
    | 0 => 0
    | i + 1 => if unit i == 58 then i + 1 else name i
  let rec digits (i : Nat) (key : UInt64) : Nat → Option UInt64
    | 0 => some key
    | k + 1 =>
      let c := unit i
      let d := if 48 ≤ c && c ≤ 57 then c - 48 else if 97 ≤ c ||| 32 && c ||| 32 ≤ 102 then (c ||| 32) - 87 else 16
      if d < 16 then digits (i + 1) (key <<< 4 ||| d.toUInt64) k else none
  let start := name n
  guard (start + 18 ≤ n && unit start == 89 && unit (start + 1) == 84)
  digits (start + 2) 0 16

end Rec

def identityOf (title artist album : String) : UInt64 :=
  [title, artist, album].foldl (fun h s => Text.fnv h (Text.sortKey s false).toUTF8) 0

/-- Same song, whoever copied it. Other programs keep stray spaces in names, which the library does not. -/
def identity (t : Track) : UInt64 := identityOf (Text.clean (t.string TITLE)) (Text.clean (t.string ARTIST)) (Text.clean (t.string ALBUM))

structure Db where
  head : ByteArray := .empty
  tracks : Array Track := #[]
  /-- The best list of playlists found. -/
  playlists : Array Rec := #[]
  /-- Sections that are passed on untouched, with their types. -/
  others : Array (UInt32 × Rec) := #[]

private def listOf (s : Rec) (list item : Tag) : Res (Array Rec) := do
  let l := s.body
  unless u32 s.src l == list.word && l + 12 ≤ s.stop do throw damaged
  let mut at_ := l + (u32 s.src (l + 4)).toNat
  let mut out := #[]
  for _ in [0:(u32 s.src (l + 8)).toNat] do
    let r ← s.at at_ item
    out := out.push r
    at_ := r.stop
  return out

/-- An empty file is an iPod that has never been filled. -/
def parse (b : ByteArray) : Res Db := do
  if b.isEmpty then return {}
  let some all := record? b 0 b.usize.toNat (Nat.le_refl _) MHBD | throw damaged
  let mut db : Db := { head := b.extract 0 all.head }
  let mut at_ := all.body
  let mut listType : UInt32 := 0
  while at_ < all.stop do
    let s ← all.at at_ MHSD
    at_ := s.stop
    let kind := s.u32 12
    if kind == 1 then db := { db with tracks := db.tracks ++ (← listOf s MHLT MHIT) }
    -- 2 and 3 hold the same playlists, but only 2 has podcasts as plain lists.
    else if kind == 2 || kind == 3 then
      if listType != 2 then
        listType := kind
        db := { db with playlists := ← listOf s MHLP MHYP }
    else if kind != 4 && kind != 8 then db := { db with others := db.others.push (kind, s) }
  return db

namespace Db
def master (db : Db) : Option Rec := db.playlists.find? (·.u8 0x14 == 1)
/-- Name of the iPod. -/
def name (db : Db) : String := (db.master.map (·.string TITLE)).getD ""
def nextId (db : Db) : UInt32 := db.tracks.foldl (fun m t => max m t.id) (firstId - 1) + 1
end Db

/-- Where the descriptions of a playlist end and its entries start. -/
private def itemsAt (p : Rec) : Res Nat := do
  let mut at_ := p.body
  for _ in [0:(p.u32 12).toNat] do at_ := (← p.at at_ MHOD).stop
  return at_

/-- Track ids and raw records of a playlist's entries, headings left out. -/
private def entries (p : Rec) : Res (Array (UInt32 × Option Rec)) := do
  let mut at_ ← itemsAt p
  let mut out := #[]
  while at_ < p.stop do
    let some i := p.at? at_ MHIP | break
    at_ := i.stop
    let mut whole := some i
    -- Before iTunes 4.9 the position record was a sibling instead of a child.
    if let some m := p.at? at_ MHOD then
      whole := none
      at_ := m.stop
    if i.u32 16 &&& 0x100 == 0 then out := out.push (i.u32 24, whole)
  return out

/-! ### Making track records -/

private def utf16Bytes (b : ByteArray) (s : String) : ByteArray :=
  let unit (b : ByteArray) (n : Nat) := (b.push n.toUInt8).push (n >>> 8).toUInt8
  s.foldl (init := b) fun b c =>
    let n := c.toNat
    if n < 0x10000 then unit b n else unit (unit b (0xd800 + (n - 0x10000) / 1024)) (0xdc00 + (n - 0x10000) % 1024)

def mhod (b : ByteArray) (kind : UInt32) (s : String) : ByteArray :=
  let at_ := b.size
  if kind == PODCAST_URL then puts (magic b "mhod") [24, 24 + s.utf8ByteSize.toUInt32, kind, 0, 0] ++ s.toUTF8
  else
    let b := utf16Bytes (puts (magic b "mhod") [24, 0, kind, 0, 0, 1, 0, 1, 0]) s
    let len := (b.size - at_).toUInt32
    set32 (set32 b (at_ + 8) len) (at_ + 28) (len - 40)

/-- The kinds of files an iPod plays. -/
inductive Kind | mp3 | aac | alac | wav | aiff
deriving BEq, Repr, Inhabited

def Kind.label : Kind → String
  | mp3 => "MPEG audio file"
  | aac => "AAC audio file"
  | alac => "Apple Lossless audio file"
  | wav => "WAV audio file"
  | aiff => "AIFF audio file"

structure NewTrack where
  id : UInt32
  key : UInt64
  kind : Kind
  /-- Path below the mount point. -/
  path : String
  title : String
  artist : String := ""
  album : String := ""
  albumArtist : String := ""
  genre : String := ""
  composer : String := ""
  size : UInt32 := 0
  ms : UInt32 := 0
  kbps : UInt32 := 0
  rate : UInt32 := 44100
  vbr : Bool := false
  year : UInt32 := 0
  track : UInt32 × UInt32 := (0, 0)
  disc : UInt32 × UInt32 := (0, 0)
  added : UInt32 := 0
  /-- For podcasts: where it came from and when it was published. -/
  podcast : Option (String × UInt32) := none

/-- Seconds since 1904 in local time, which is how the iPod counts. -/
def macTime (unix offset : Int) : UInt32 := if unix ≤ 0 then 0 else (unix + 2082844800 + offset).toNat.toUInt32

def unixTime (mac : UInt32) (offset : Int) : Int := if mac == 0 then 0 else mac.toNat - 2082844800 - offset

def makeTrack (t : NewTrack) : Track := Id.run do
  let mut b := zeros (puts (magic (.emptyWithCapacity 1200) "mhit") [headLen.toUInt32]) (headLen - 8)
  for (o, v) in ([(0x10, t.id), (0x14, 1), (0x20, t.added), (0x24, t.size), (0x28, t.ms), (0x2c, t.track.1), (0x30, t.track.2),
      (0x34, t.year), (0x38, t.kbps), (0x3c, t.rate <<< 16), (0x5c, t.disc.1), (0x60, t.disc.2), (0x68, t.added),
      (0x88, t.rate.toFloat32.toBits), (0x12c, t.size), (0x168, 1), (0xd0, 1)] : List (Nat × UInt32)) do
    b := set32 b o v
  b := b.set! 0x1c (if t.vbr then 1 else 0)
  b := b.set! 0x1d (if t.kind == .mp3 then 1 else 0)
  b := set64 b 0x70 t.key
  b := b.set! 0x78 1 -- plays in shuffle and playlists
  let codec : UInt8 := match t.kind with | .mp3 => 0x0c | .aac | .alac => 0x33 | _ => 0
  if codec != 0 then b := (b.set! 0x7e 0xff).set! 0x7f 0xff
  b := b.set! 0x90 codec
  b := set64 b 0xa8 t.key
  b := b.set! 0xb2 1
  b := set64 b 0x134 0x808080808080
  if let some (_, released) := t.podcast then
    b := set32 b 0x8c released
    b := ((b.set! 0xa5 1).set! 0xa6 1).set! 0xa7 1 -- skip when shuffling, remember the position
    b := b.set! 0xb2 2 -- show the "not played" dot
    b := set32 b 0xd0 4
  let path := t.path.foldl (fun s c => s.push (if c == '/' then ':' else c)) ":"
  let mut n : UInt32 := 0
  for (kind, s) in [(TITLE, t.title), (ARTIST, t.artist), (ALBUM, t.album), (FILETYPE, t.kind.label), (PATH, path), (GENRE, t.genre),
      (COMPOSER, t.composer), (ALBUM_ARTIST, t.albumArtist), (PODCAST_URL, (t.podcast.map (·.1)).getD "")] do
    if s != "" then
      b := mhod b kind s
      n := n + 1
  b := set32 (set32 b 8 b.size.toUInt32) 12 n
  return ⟨b, 0, b.usize.toNat, by omega⟩

/-! ### Play statistics the iPod collected -/

structure Plays where
  count : UInt32
  last : UInt32
  bookmark : UInt32
  rating : Option UInt32
  skips : UInt32
  lastSkip : UInt32

/-- Reads the `Play Counts` file: one entry for each track, in database order. -/
def parsePlays (b : ByteArray) : Array Plays := Id.run do
  let head := (u32 b 4).toNat
  let len := (u32 b 8).toNat
  if u32 b 0 != MHDP.word || len < 12 then return #[]
  let mut out := #[]
  for i in [0:(u32 b 12).toNat] do
    let o := head + i * len
    if o + len > b.size then break
    let more := len ≥ 28
    out := out.push {
      count := u32 b o
      last := u32 b (o + 4)
      bookmark := u32 b (o + 8)
      rating := if len ≥ 16 then some (u32 b (o + 12)) else none
      skips := if more then u32 b (o + 20) else 0
      lastSkip := if more then u32 b (o + 24) else 0 }
  return out

/-- Adds what the iPod counted to the track whose header starts at `o`. -/
private def mergePlays (b : ByteArray) (o : Nat) (p : Plays) : ByteArray := Id.run do
  let mut b := b
  if p.count > 0 then
    let n := u32 b (o + 0x50) + p.count
    b := set32 (set32 (set32 b (o + 0x50) n) (o + 0x54) p.count) (o + 0x58) p.last
    b := b.set! (o + 0xb2) 1
  if p.bookmark > 0 || p.count > 0 then b := set32 b (o + 0x6c) p.bookmark
  if let some r := p.rating then
    if r ≤ 100 then b := b.set! (o + 0x1f) r.toUInt8
  if p.skips > 0 then
    let n := u32 b (o + 0x9c) + p.skips
    b := set32 (set32 b (o + 0x9c) n) (o + 0xa0) p.lastSkip
  return b

/-- Adds the statistics of a track that is left out to the one that stands for it, at `o`. -/
private def absorb (b : ByteArray) (o : Nat) (t : Track) (p : Option Plays) : ByteArray := Id.run do
  let of (f : Plays → UInt32) := (p.map f).getD 0
  let mut b := b
  let count := t.u32 0x50 + of (·.count)
  if count > 0 then
    b := set32 (set32 b (o + 0x50) (u32 b (o + 0x50) + count)) (o + 0x58) (max (u32 b (o + 0x58)) (max (t.u32 0x58) (of (·.last))))
    b := b.set! (o + 0xb2) 1
  let rating := match p.bind (·.rating) with | some r => if r ≤ 100 then r.toUInt8 else t.u8 0x1f | none => t.u8 0x1f
  b := b.set! (o + 0x1f) (max (byte b (o + 0x1f)) rating)
  if t.len ≥ 0xa4 then
    b := set32 (set32 b (o + 0x9c) (u32 b (o + 0x9c) + t.u32 0x9c + of (·.skips))) (o + 0xa0) (max (u32 b (o + 0xa0)) (max (t.u32 0xa0) (of (·.lastSkip))))
  return b

/-! ### Signature -/

/-- AES's S-box and its inverse, which the key derivation borrows. -/
def sboxes : ByteArray × ByteArray := Id.run do
  let rol (x : UInt8) (n : UInt8) := (x <<< n) ||| (x >>> (8 - n))
  let mut s := zeros .empty 256
  let mut inv := s
  let mut p : UInt8 := 1
  let mut q : UInt8 := 1
  for _ in [0:255] do
    p := p ^^^ (p <<< 1) ^^^ (if p &&& 0x80 != 0 then 0x1b else 0)
    q := q ^^^ (q <<< 1)
    q := q ^^^ (q <<< 2)
    q := q ^^^ (q <<< 4)
    q := q ^^^ (if q &&& 0x80 != 0 then 9 else 0)
    s := s.set! p.toNat (q ^^^ rol q 1 ^^^ rol q 2 ^^^ rol q 3 ^^^ rol q 4 ^^^ 0x63)
  s := s.set! 0 0x63
  for i in [0:256] do inv := inv.set! (s.get! i).toNat i.toUInt8
  return (s, inv)

private def signingKey (firewire : ByteArray) : ByteArray := Id.run do
  let (s, inv) := sboxes
  let mut m : ByteArray := ⟨#[0x67, 0x23, 0xfe, 0x30, 0x45, 0x33, 0xf8, 0x90, 0x99, 0x21, 0x07, 0xc1, 0xd0, 0x12, 0xb2, 0xa1, 0x07, 0x81]⟩
  for i in [0:4] do
    let a := (byte firewire (2 * i)).toNat
    let b := (byte firewire (2 * i + 1)).toNat
    let l := if a == 0 || b == 0 then 1 else Nat.lcm a b
    for x in [l / 256 % 256, l % 256] do m := (m.push (s.get! x)).push (inv.get! x)
  return Sha1.hash m

/-- Signs the database (HMAC-SHA1). A Classic shows no music at all when this is wrong. -/
def sign (db firewire : ByteArray) : ByteArray := Id.run do
  let mut b := (db.set! 0x30 1).set! 0x31 0
  let keep := b.extract 0x18 0x46
  for (o, n) in [(0x18, 8), (0x32, 20), (0x58, 20)] do
    for i in [o:o + n] do b := b.set! i 0
  let mac := Sha1.hmac (signingKey firewire) b
  b := keep.copySlice 0 b 0x18 8
  b := keep.copySlice (0x32 - 0x18) b 0x32 20
  return mac.copySlice 0 b 0x58 20

/-! ### Writing -/

/-- Starts a record with a zeroed header holding `fields` from offset 12 on. -/
private def start (b : ByteArray) (name : String) (head : Nat) (fields : List UInt32) : ByteArray :=
  zeros (puts (magic b name) (head.toUInt32 :: 0 :: fields)) (head - 12 - 4 * fields.length)

/-- Fills in the length of the record that started at `at_`. -/
private def close (b : ByteArray) (at_ : Nat) : ByteArray := set32 b (at_ + 8) (b.size - at_).toUInt32

private def list (b : ByteArray) (name : String) (n : Nat) : ByteArray := zeros (puts (magic b name) [92, n.toUInt32]) 80

/-- One playlist entry. -/
private def entry (b : ByteArray) (track position id group : UInt32) : ByteArray :=
  puts (magic (zeros (puts (magic b "mhip") [76, 120, 1, 0, id, track, 0, group]) 40) "mhod") [24, 44, 100, 0, 0, position, 0, 0, 0, 0]

private def playlistHead (b : ByteArray) (old : Option Rec) (kind podcast : UInt8) (name : String) (now : UInt32) (random : UInt64)
    (infos items : Nat) : ByteArray := Id.run do
  let at_ := b.size
  let mut b := start b "mhyp" 108 []
  b := set32 (set64 (set32 b (at_ + 0x18) now) (at_ + 0x1c) random) (at_ + 0x2c) 1
  -- Keep identity and sort order.
  if let some p := old then b := p.src.copySlice (p.pos + 0x18) b (at_ + 0x18) (min p.head 108 - 0x18)
  b := set32 (set32 b (at_ + 12) infos.toUInt32) (at_ + 16) items.toUInt32
  b := (((b.set! (at_ + 0x14) kind).set! (at_ + 0x28) 1).set! (at_ + 0x2a) podcast).set! (at_ + 0x2b) 0
  let oldName := (old.map (·.string TITLE)).getD ""
  b := mhod b TITLE (if oldName == "" then name else oldName)
  -- Column widths for iTunes, which shows an empty list without them.
  b := puts (magic b "mhod") [0x18, 0x288, 100, 0, 0, 0, 0, 0, 0, 0x010084, 5, 9, 3, 0x120001, 0, 0, 0, 0xc80002, 0, 0, 0, 0x3c000d, 0, 0, 0,
    0x7d0004, 0, 0, 0, 0x7d0003, 0, 0, 0, 0x640008, 0, 0, 0, 0x640017, 1, 0, 0, 0x500014, 1, 0, 0, 0x7d0015, 1]
  return zeros b (114 * 4)

/-- One of the sort orders the iPod browses by, and a table of where every letter starts. -/
private def sortList (b : ByteArray) (tracks : Array Track) (nordic : Bool) (sort : UInt32) (by_ : List UInt32) : ByteArray := Id.run do
  let keyed := tracks.mapIdx fun i t => Id.run do
    let mut k := by_.foldl (fun k f => (k ++ Text.sortKey (t.string f) nordic).push '\x00') ""
    if by_.head? != some TITLE then
      k := k ++ Text.pad4 (t.u32 0x5c).toNat ++ Text.pad4 (t.u32 0x2c).toNat ++ Text.sortKey (t.string TITLE) nordic
    return (k, i)
  let keyed := keyed.qsort fun a b => a.1 < b.1 || (a.1 == b.1 && a.2 < b.2)
  let mut jumps : Array (UInt16 × Nat × Nat) := #[]
  for h : i in [0:keyed.size] do
    let l := Text.indexLetter keyed[i].1
    match jumps.back? with
    | some (m, s, n) => jumps := if m == l then jumps.pop.push (m, s, n + 1) else jumps.push (l, i, 1)
    | none => jumps := jumps.push (l, i, 1)
  let mut b := puts (magic b "mhod") [24, (72 + 4 * keyed.size).toUInt32, 52, 0, 0, sort, keyed.size.toUInt32]
  b := zeros b 40
  for (_, i) in keyed do b := put32 b i.toUInt32
  b := puts (magic b "mhod") [24, (40 + 12 * jumps.size).toUInt32, 53, 0, 0, sort, jumps.size.toUInt32, 0, 0]
  for (l, s, n) in jumps do b := puts b [l.toUInt32, s.toUInt32, n.toUInt32]
  return b

/-- Things that share a hash get one number, counted from 1, and are described by their first track. -/
private structure Numbers where
  first : Array (UInt64 × Track) := #[]
  number : Std.HashMap UInt64 UInt32 := {}

private def Numbers.of (tracks : Array Track) (hash : Track → UInt64) : Numbers :=
  tracks.foldl (init := {}) fun n t =>
    let h := hash t
    -- Taken apart first, so that adding does not copy what is there.
    let ⟨first, number⟩ := n
    if h == 0 || number.contains h then ⟨first, number⟩ else
      let next := (first.size + 1).toUInt32
      ⟨first.push (h, t), number.insert h next⟩

private def Numbers.get (n : Numbers) (hash : UInt64) : UInt32 := n.number.getD hash 0

private def albumHash (t : Track) : UInt64 :=
  if (t.raw ALBUM).isNone then 0
  else t.hashOf (t.hashOf 0 ALBUM) (if (t.raw ALBUM_ARTIST).isSome then ALBUM_ARTIST else ARTIST)

structure Change where
  old : Db
  /-- Statistics for `old.tracks`; may be shorter. -/
  plays : Array Plays := #[]
  /-- Records from `makeTrack`. -/
  new : Array Track := #[]
  /-- Ids of tracks to leave out. -/
  remove : Std.HashSet UInt32 := {}
  /-- For some of those, the track that takes their place in playlists and inherits their statistics. -/
  instead : Std.HashMap UInt32 UInt32 := {}
  name : String := "iPod"
  firewire : ByteArray
  now : UInt32
  nordic : Bool := false
  /-- Seeds the ids that new databases and playlists need. -/
  random : UInt64

/-- Makes the changed database, signed, and the new position of each old track. -/
def write (c : Change) : Res (ByteArray × Array (Option Nat)) := do
  let gone (id : UInt32) := c.remove.contains id
  let random (n : Nat) := Text.fnv c.random (put32 .empty n.toUInt32)

  -- The iPod's on-the-go playlists refer to positions in the main playlist, so tracks are stored
  -- in its order, with those outside of it (podcasts) at the end.
  let main : Array UInt32 ← match c.old.master with
    | some m => pure ((← entries m).map (·.1))
    | none => pure (c.old.tracks.map (·.id))
  let mut place : Std.HashMap UInt32 Nat := {}
  for h : i in [0:main.size] do place := place.insertIfNew main[i] i
  -- Each track with its old position; `Plan.arrange_perm` proves that this loses none.
  let position (t : Track × Option Nat) := place[t.1.id]?
  let before (a b : Track × Option Nat) : Bool := decide ((position a).getD 0 ≤ (position b).getD 0)
  let order := (Plan.arrange (gone ·.1.id) (position · |>.isSome) (·.1.isPodcast) before
    (c.old.tracks.mapIdx fun i t => (t, some i)).toList (c.new.map (·, none)).toList).toArray
  let mainLen := order.size - (c.old.tracks.filter fun t => !gone t.id && !place.contains t.id).size - (c.new.filter (·.isPodcast)).size
  let mut moved : Array (Option Nat) := Array.replicate c.old.tracks.size none
  for h : i in [0:order.size] do
    if let some o := order[i].2 then moved := moved.set! o (some i)
  let mut heirs : Std.HashMap UInt32 (List Nat) := {}
  if !c.instead.isEmpty then
    let where_ : Std.HashMap UInt32 (Option Nat) := (c.old.tracks.zip moved).foldl (fun h (t, m) => h.insert t.id m) {}
    for h : i in [0:c.old.tracks.size] do
      if let some k := c.instead[c.old.tracks[i].id]? then
        moved := moved.set! i (where_.getD k none)
        heirs := heirs.insert k (i :: heirs.getD k [])
  let origin := order.map (·.2)
  let tracks := order.map (·.1)

  let albums := Numbers.of tracks albumHash
  let artists := Numbers.of tracks (·.hashOf 0 ARTIST)
  let composers := Numbers.of tracks (·.hashOf 0 COMPOSER)

  -- Database header.
  let bytes := tracks.foldl (fun n t => n + t.len + 400) 65536
  let mut b := ByteArray.emptyWithCapacity bytes
  if c.old.head.isEmpty then
    b := zeros (magic b "mhbd") 240
    b := set64 (set32 b 0x0c 1) 0x18 (random 0)
    b := b.set! 0x20 2 -- written on Windows
    b := set64 ((b.set! 0x46 101).set! 0x47 110) 0x48 (random 1)
  else
    b := append b c.old.head 0 c.old.head.size
    b := zeros b (244 - b.size)
  let known (k : UInt32) := k == 5 || k == 6 || k == 10
  let strange := c.old.others.filter (!known ·.1)
  b := set32 (set32 (set32 b 4 b.size.toUInt32) 0x10 (max (u32 b 0x10) 0x30)) 0x14 (8 + strange.size).toUInt32
  let libId := [u32 b 0x24, u32 b 0x28]

  -- Tracks.
  let section_ := b.size
  b := list (start b "mhsd" 96 [1]) "mhlt" tracks.size
  for h : i in [0:tracks.size] do
    let t := tracks[i]
    let o := b.size
    b := append b t.src t.pos t.head
    b := zeros b (headLen - t.head)
    b := set32 b (o + 4) (b.size - o).toUInt32
    b := set32 b (o + 0x120) (albums.get (albumHash t))
    b := set32 (set32 b (o + 0x124) libId[0]!) (o + 0x128) libId[1]!
    b := set32 b (o + 0x1e0) (artists.get (t.hashOf 0 ARTIST))
    b := set32 b (o + 0x1f4) (composers.get (t.hashOf 0 COMPOSER))
    if let some p := origin[i]!.bind (c.plays[·]?) then b := mergePlays b o p
    for j in heirs.getD t.id [] do
      if let some d := c.old.tracks[j]? then b := absorb b o d c.plays[j]?
    b := close (append b t.src t.body (t.len - t.head)) o
  b := close b section_

  -- Playlists, twice: podcasts grouped by show, then as a plain list.
  let podcasts := tracks.filter (·.isPodcast)
  let shows := Numbers.of podcasts (·.hashOf 1 ALBUM)
  let mut nextId := tracks.foldl (fun m t => max m t.id) firstId + 1
  let isPodcastList (p : Rec) := p.u8 0x2a == 1 && p.u8 0x2b == 0
  let others := c.old.playlists.filter fun p => p.u8 0x14 != 1 && !isPodcastList p
  let oldPodcasts := c.old.playlists.find? isPodcastList
  let songs := tracks.extract 0 mainLen
  let mut sorted := ByteArray.empty
  if mainLen > 0 then
    for (sort, by_) in [(3, [TITLE]), (5, [ARTIST, ALBUM]), (4, [ALBUM]), (7, [GENRE, ARTIST, ALBUM]), (18, [COMPOSER, ALBUM])] do
      sorted := sortList sorted songs c.nordic sort by_
  for kind in ([3, 2] : List UInt32) do
    let section_ := b.size
    b := list (start b "mhsd" 96 [kind]) "mhlp" (1 + others.size + if podcasts.isEmpty then 0 else 1)
    let at_ := b.size
    b := playlistHead b c.old.master 1 0 c.name c.now (random 2) (if mainLen > 0 then 12 else 2) mainLen
    b := append b sorted 0 sorted.size
    for h : i in [0:songs.size] do b := entry b songs[i].id i.toUInt32 0 0
    b := close b at_

    for p in others do
      let at_ := b.size
      b := append b p.src p.pos ((← itemsAt p) - p.pos)
      let mut n : UInt32 := 0
      let list ← entries p
      let mut there : Std.HashSet UInt32 := list.foldl (fun h e => h.insert e.1) {}
      for (id, raw) in list do
        if gone id then
          if let some k := c.instead[id]? then
            unless gone k || there.contains k do
              there := there.insert k
              b := entry b k n 0 0
              n := n + 1
          continue
        b := match raw with
          | some r => append b r.src r.pos r.len
          | none => entry b id n 0 0
        n := n + 1
      b := close (set32 b (at_ + 16) n) at_

    if !podcasts.isEmpty then
      let at_ := b.size
      b := playlistHead b oldPodcasts 0 1 "Podcasts" c.now (random 3) 2 (podcasts.size + if kind == 3 then shows.first.size else 0)
      if kind == 2 then
        for h : i in [0:podcasts.size] do b := entry b podcasts[i].id i.toUInt32 0 0
      else
        for (hash, first) in shows.first do
          let group := nextId
          nextId := nextId + 1
          let head := b.size
          b := close (mhod (start b "mhip" 76 [1, 256, group]) TITLE (first.string ALBUM)) head
          for t in podcasts do
            if t.hashOf 1 ALBUM == hash then
              b := entry b t.id nextId nextId group
              nextId := nextId + 1
      b := close b at_
    b := close b section_

  -- Albums and artists.
  for (kind, name, item, head, numbers) in ([(4, "mhla", "mhia", 88, albums), (8, "mhli", "mhii", 80, artists)] :
      List (UInt32 × String × String × Nat × Numbers)) do
    let section_ := b.size
    b := list (start b "mhsd" 96 [kind]) name numbers.first.size
    for h : n in [0:numbers.first.size] do
      let (hash, t) := numbers.first[n]
      let artist := t.string ARTIST
      let strings : List (UInt32 × String) := if kind == 8 then [(300, artist)] else
        let by_ := t.string ALBUM_ARTIST
        [(200, t.string ALBUM), (201, if by_ == "" then artist else by_)]
      let strings := strings.filter (·.2 != "")
      let at_ := b.size
      b := start b item head [strings.length.toUInt32, (n + 1).toUInt32, hash.toUInt32, (hash >>> 32).toUInt32, 2]
      for (kind, s) in strings do b := mhod b kind s
      b := close b at_
    b := close b section_

  -- Sections this program knows nothing about, empty when there are none.
  for kind in ([6, 10, 5] : List UInt32) do
    match c.old.others.find? (·.1 == kind) with
    | some (_, r) => b := append b r.src r.pos r.len
    | none =>
      let at_ := b.size
      b := close (list (start b "mhsd" 96 [kind]) (if kind == 5 then "mhlp" else "mhlt") 0) at_
  for (_, r) in strange do b := append b r.src r.pos r.len
  b := close b 0
  return (sign b c.firewire, moved)

end Itdb
