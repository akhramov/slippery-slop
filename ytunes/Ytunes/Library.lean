import Ytunes.Plan
import Ytunes.Table
import Ytunes.Tags

/-! The music on this computer, as a table sorted by artist, album and track. -/

namespace Library

-- Columns; column 0 is the tick mark and 1 the key.
def SIZE := 2
def CODEC := 3
def MS := 4
def KBPS := 5
def RATE := 6
def VBR := 7
def YEAR := 8
def TRACK := 9
def TRACKS := 10
def DISC := 11
def DISCS := 12
def TITLE := 13
def ARTIST := 14
def ALBUM := 15
def ALBUM_ARTIST := 16
def GENRE := 17
def COMPOSER := 18
def PATH := 19

def path : IO String := Sys.dataFile "library"

/-- Songs that are left out of the library because it has them already. -/
def copiesPath : IO String := Sys.dataFile "copies"

private partial def walk (dir : String) (depth : Nat) (out : Array String) : IO (Array String) := do
  let mut out := out
  for n in ← Sys.list dir do
    if n.startsWith "." || n.any fun c => c == '\t' || c == '\n' then continue
    let p := s!"{dir}/{n}"
    if Tags.supported n then out := out.push p
    else if depth < 16 && (← Sys.isDir p) then out ← walk p (depth + 1) out
  return out

/-- Sort position of a row: artist, album, disc, track, title. -/
private def order (f : Array String) (nordic : Bool) : String :=
  let s (i : Nat) := f.getD i ""
  let k (t : String) := Text.sortKey t nordic
  let artist := if s ALBUM_ARTIST == "" then s ARTIST else s ALBUM_ARTIST
  s!"{k artist}\x00{k (s ALBUM)}\x00{Text.pad4 (Text.number (s DISC))}{Text.pad4 (Text.number (s TRACK))}{k (s TITLE)}"

structure Song where
  position : String
  key : UInt64
  line : String
  /-- Artist, title, album, disc and track. Empty if there is too little to tell songs apart by. -/
  name : String
  ms : Nat
  /-- Lossless files are worth most, and more than 256 kbit/s makes no difference. -/
  worth : Nat
  file : String

private def nameOf (f : Array String) : String :=
  let s (i : Nat) := f.getD i ""
  if s TITLE == "" || s ARTIST == "" then "" else
    Text.lowerAll s!"{s ARTIST}\x00{s TITLE}\x00{s ALBUM}\x00{max 1 (Text.number (s DISC))}\x00{Text.number (s TRACK)}"

private def Song.of (key : UInt64) (line : String) (nordic : Bool) : Song :=
  let f := (line.splitOn "\t").toArray
  let s (i : Nat) := f.getD i ""
  { position := order f nordic, key, line, name := nameOf f, ms := Text.number (s MS), file := s PATH
    worth := if ["flac", "alac", "wav", "aiff"].contains (s CODEC) then 1000 else min 256 (Text.number (s KBPS)) }

/-- The same song: equal names, and lengths within three seconds. -/
private def twins (a b : Song) : Bool := a.name == b.name && a.ms < b.ms + 3000 && b.ms < a.ms + 3000

/-- Which of two copies to rather have. Short folder names win ties, so albums stay together. -/
private def better (a b : Song) : Bool :=
  if a.worth != b.worth then a.worth > b.worth else
    let folder (s : Song) := ((System.FilePath.mk s.file).parent.map (·.toString)).getD ""
    let (x, y) := (folder a, folder b)
    if x.length != y.length then x.length < y.length else a.file < b.file

/-- For each song that is there already, the one that stands for it. -/
private def copies (songs : Array Song) : Std.HashMap UInt64 UInt64 := Id.run do
  let mut groups : Std.HashMap String (List Song) := {}
  for s in songs do
    if s.name != "" then groups := groups.insert s.name (s :: groups.getD s.name [])
  let mut out := {}
  for (_, group) in groups do
    if group.length < 2 then continue
    -- `Plan.hidden_has_twin` proves that one of each stays.
    let kept := Plan.distinct twins [] (group.toArray.qsort better).toList
    for s in group do
      unless kept.any (·.key == s.key) do
        if let some k := kept.find? (twins · s) then out := out.insert s.key k.key
  return out

/-- Reads the music folder again. Files that have not changed are not opened. -/
def scan (dir : String) : IO String := do
  unless ← Sys.isDir dir do throw (IO.userError s!"There is no folder {dir}. Set your music folder in Settings")
  Sys.progress 0 "Looking for music"
  let files ← walk dir 0 #[]
  let old ← Table.openFile (← path)
  let hidden ← Table.openFile (← copiesPath)
  let mut known : Std.HashMap UInt64 (Table × UInt32) := {}
  for t in [hidden, old] do for r in t.rows do known := known.insert (t.key r) (t, r)
  let nordic ← Text.nordic
  let mut songs : Array Song := #[]
  let mut unreadable := 0
  for h : i in [0:files.size] do
    let p := files[i]
    if i % 32 == 0 then Sys.progress (i * 1000 / files.size) s!"Reading {i + 1} of {files.size} songs"
    let st ← try System.FilePath.metadata p catch _ => continue
    let key := Text.fnv (st.byteSize ^^^ (st.modified.sec.toNat.toUInt64 <<< 32)) p.toUTF8
    if let some (t, r) := known[key]? then
      if t.field r PATH == p then
        songs := songs.push (.of key (t.line r) nordic)
        continue
    match ← (Tags.readFile p).toBaseIO with
    | .error _ => unreadable := unreadable + 1
    | .ok m =>
      songs := songs.push (.of key (Text.row true ([Text.key16 key, toString st.byteSize, (m.codec.map (·.name)).getD "", toString m.ms, toString m.kbps,
        toString m.rate, if m.vbr then "1" else "0", toString m.year, toString m.track.1, toString m.track.2, toString m.disc.1,
        toString m.disc.2, m.title, m.artist, m.album, m.albumArtist, m.genre, m.composer, p])) nordic)
  let sorted := songs.qsort fun a b => a.position < b.position
  let standIn := copies sorted
  -- The user may have ticked songs meanwhile, so take the marks at the last moment.
  let ticks ← old.ticks
  -- A song is ticked if any copy of it was that could be seen.
  let mut marks : Std.HashMap UInt64 Bool := {}
  for s in sorted do
    if let some on := ticks[s.key]? then
      let k := standIn.getD s.key s.key
      marks := marks.insert k (on || marks.getD k false)
  -- When the file that stood for a hidden one is gone, its mark goes to the one that is seen now.
  let names : Thunk (Std.HashMap String Bool) := .mk fun _ =>
    old.rows.foldl (fun h r => h.insert (nameOf ((old.line r).splitOn "\t").toArray) (ticks.getD (old.key r) true)) {}
  let wasHidden : Std.HashSet UInt64 := hidden.rows.foldl (fun h r => h.insert (hidden.key r)) {}
  let mut out := ByteArray.empty
  let mut left := ByteArray.empty
  for s in sorted do
    let k := standIn.getD s.key s.key
    let on := marks.getD k (if wasHidden.contains k then names.get.getD s.name true else true)
    let row := ((ByteArray.empty.push (if on then 49 else 48)) ++ s.line.toUTF8.extract 1 s.line.utf8ByteSize).push 10
    if k == s.key then out := out ++ row else left := left ++ row
  Sys.writeAtomic (← copiesPath) left
  Sys.writeAtomic (← path) out
  return s!"{sorted.size - standIn.size} songs" ++ (match standIn.size with | 0 => "" | 1 => ", 1 copy left out" | n => s!", {n} copies left out") ++
    if unreadable == 0 then "" else s!", {unreadable} files could not be read"

end Library
