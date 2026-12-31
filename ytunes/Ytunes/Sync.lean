import Ytunes.Device
import Ytunes.Lastfm
import Ytunes.Library
import Ytunes.Podcast

/-!
Makes the iPod hold exactly the ticked songs and episodes, next to whatever others put there.

Files copied by this program are called `YT<key>`, which is all the bookkeeping there is: it tells
its own files from others, finds what is already there, and lets an interrupted sync pick up where
it stopped.
-/

namespace Sync

open Device (Ipod)
open Itdb (Kind NewTrack)

private def fail {α : Type} (s : String) : IO α := throw (IO.userError s)

/-- Room to leave for the iPod's own files. -/
private def reserve : Nat := 32 * 1048576

/-- What the iPod makes of a file, its extension there, and whether it has to be converted first. -/
private def target : Tags.Codec → Kind × String × Bool
  | .mp3 => (.mp3, "mp3", false)
  | .aac => (.aac, "m4a", false)
  | .alac => (.alac, "m4a", false)
  | .wav => (.wav, "wav", false)
  | .aiff => (.aiff, "aif", false)
  | .flac => (.alac, "m4a", true)
  | .vorbis | .opus => (.aac, "m4a", true)

private def fileName (key : UInt64) (ext : String) : String :=
  s!"iPod_Control/Music/F{Text.pad2 (key % 50).toNat}/YT{Text.key16 key}.{ext}"

/-- Runs `make` on a temporary name and gives the result its real name if it succeeded. -/
private def complete (to : String) (make : String → IO Unit) : IO Unit := do
  let part := to ++ ".part"
  try make part catch e => Sys.remove part; throw e
  IO.FS.rename part to

private partial def copy (src to : String) (progress : Nat → IO Unit) : IO Unit := do
  let rec go (i : File) (o : IO.FS.Handle) (done : Nat) : IO Unit := do
    let b ← Sys.readAt i done 131072
    if b.isEmpty then return
    o.write b
    progress (done + b.size)
    go i o (done + b.size)
  complete to fun part => Sys.withFile src fun i => IO.FS.withFile part .write (go i · 0)

/-- The iPod plays at most 48 kHz. -/
private def outRate (rate : Nat) : Nat := if rate % 11025 == 0 then 44100 else 48000

/-- FLAC becomes Apple Lossless, Ogg Vorbis and Opus become AAC. -/
private def convert (src to : String) (lossless : Bool) (rate : Nat) : IO Unit :=
  complete to fun part => do
    let codec := if lossless then #["-c:a", "alac", "-sample_fmt", "s16p"] else #["-c:a", "aac", "-b:a", "256k"]
    unless ← Sys.run "ffmpeg" (#["-nostdin", "-y", "-i", src, "-map", "0:a:0", "-map_metadata", "-1"] ++ codec ++
        #["-ar", toString (outRate rate), "-ac", "2", "-f", "ipod", part]) do fail s!"ffmpeg could not convert {src}"

/-- Plays since the last sync, worked out from the counters. The iPod only notes when a song was
last played, so earlier plays are assumed to have happened back to back before that. -/
private def scrobbles (db : Itdb.Db) (plays : Array Itdb.Plays) (offset now : Int) : Array Lastfm.Play :=
  let all := (db.tracks.zip plays).flatMap fun (t, p) =>
    let secs := t.ms.toNat / 1000
    let s (k : UInt32) := Text.clean (t.string k)
    if p.count == 0 || p.last == 0 || t.isPodcast || secs < 30 || s Itdb.ARTIST == "" || s Itdb.TITLE == "" then #[] else
      -- A clock that runs ahead would make Last.fm reject the play.
      let stop := min (Itdb.unixTime p.last offset) now
      (Array.range (min p.count.toNat 100)).map fun (i : Nat) =>
        { at_ := stop - secs * (i + 1), secs, artist := s Itdb.ARTIST, title := s Itdb.TITLE, album := s Itdb.ALBUM }
  all.qsort (·.at_ < ·.at_)

/-- On-the-go playlists refer to tracks by position, which removing tracks changes. -/
private def renumberOnTheGo (ipod : Ipod) (moved : Array (Option Nat)) : IO Unit := do
  let word (n : Nat) : ByteArray := ⟨#[n.toUInt8, (n >>> 8).toUInt8, (n >>> 16).toUInt8, (n >>> 24).toUInt8]⟩
  let dir := Device.itunes ipod
  for n in ← Sys.list dir do
    unless n.startsWith "OTGPlaylistInfo" do continue
    let b ← IO.FS.readBinFile s!"{dir}/{n}"
    let head := (Itdb.u32 b 4).toNat
    let len := (Itdb.u32 b 8).toNat
    if b.extract 0 4 != "mhpo".toUTF8 || len < 4 || head < 16 || head > b.size then continue
    let mut items := ByteArray.empty
    for i in [0:(b.size - head) / len] do
      let o := head + i * len
      if let some to := moved.getD (Itdb.u32 b o).toNat none then items := items ++ word to ++ b.extract (o + 4) (o + len)
    Sys.writeAtomic s!"{dir}/{n}" (b.extract 0 12 ++ word (items.size / len) ++ b.extract 16 head ++ items)

/-- Replaces the iPod's database: keeps a backup, writes next to it, then swaps. -/
private def commit (ipod : Ipod) (old : Itdb.Db) (new : Array Itdb.Track) (remove : Std.HashSet UInt32)
    (instead : Std.HashMap UInt32 UInt32 := {}) : IO Unit := do
  let path := Device.dbPath ipod
  let counts := Device.itunes ipod ++ "/Play Counts"
  let now ← Sys.now
  let offset ← Sys.utcOffset now
  let plays := ((← Sys.read? counts).map Itdb.parsePlays).getD #[]
  if !plays.isEmpty && (← Lastfm.connected) then Lastfm.enqueue (scrobbles old plays offset now)
  -- The first version ever replaced is kept for good.
  let backup := path ++ ".ytunes-backup"
  if (← Sys.exists? path) && !(← Sys.exists? backup) then copy path backup fun _ => pure ()
  -- Everything the database will mention must be on the disk first.
  Sys.syncFs ipod.mount
  let (b, moved) ← IO.ofExcept (Itdb.write {
    old, plays, new, remove, instead, firewire := ← Device.firewireId ipod, now := Itdb.macTime now offset
    nordic := ← Text.nordic, random := Text.fnv 0 (← IO.getRandomBytes 8) })
  Sys.writeAtomic path b
  -- The counters are part of the database now; counting them twice would be wrong.
  Sys.remove counts
  renumberOnTheGo ipod moved
  Sys.syncFs ipod.mount

/-- Files of other programs' tracks that were taken out of the database and are still to be deleted. -/
private def leftovers (ipod : Ipod) : String := Device.itunes ipod ++ "/ytunes-leftovers"

/-- Deletes files that the database does not mention: ours from interrupted syncs, and `leftovers`. -/
private def tidy (ipod : Ipod) (db : Itdb.Db) : IO Unit := do
  let keys : Std.HashSet UInt64 := db.tracks.foldl (fun s t => (t.key.map s.insert).getD s) {}
  let music := ipod.mount ++ "/iPod_Control/Music"
  for d in ← Sys.list music do
    for n in ← Sys.list s!"{music}/{d}" do
      if let 'Y' :: 'T' :: r := n.toList then
        if r.length < 16 then continue
        let key := Text.parseHex (String.ofList (r.take 16))
        if key.isSome && (n.endsWith ".part" || !keys.contains (key.getD 0).toUInt64) then Sys.remove s!"{music}/{d}/{n}"
  let list := leftovers ipod
  if ← Sys.exists? list then
    -- Two tracks can share a file, and the disk does not tell upper from lower case.
    let used : Std.HashSet String := db.tracks.foldl (fun s t => s.insert (Text.lowerAll t.path)) {}
    let paths := ((← Sys.readText list).splitOn "\n").toArray
    for h : i in [0:paths.size] do
      let p := paths[i]
      if i % 32 == 0 then Sys.progress (i * 1000 / paths.size) s!"Deleting copy {i + 1} of {paths.size}"
      if (Text.lowerAll p).startsWith "ipod_control/music/" && !Text.contains p ".." && !used.contains (Text.lowerAll p) then
        Sys.remove s!"{ipod.mount}/{p}"
    Sys.syncFs ipod.mount
    Sys.remove list

/-- Leaves one of each song on the iPod, whoever copied it. Only done when asked for. -/
def dedup (ipod : Ipod) : IO String := do
  Device.checkModel ipod
  discard (Device.firewireId ipod)
  Sys.progress 0 "Looking for copies"
  let db ← Device.openDb ipod
  let there (t : Itdb.Track) : IO Bool := do
    if t.path == "" then return false
    Sys.exists? s!"{ipod.mount}/{t.path}"
  let instead ← Device.copies db there
  if instead.isEmpty then return "There are no copies on the iPod"
  let extra := db.tracks.filter (instead.contains ·.id)
  Sys.progress 0 s!"Removing {extra.size} copies"
  let (before, _) ← Sys.space ipod.mount
  -- The files go last, so that the database never mentions one that is gone. The list lets a
  -- later sync finish if this is interrupted.
  Sys.writeAtomic (leftovers ipod) ("\n".intercalate (extra.map (·.path)).toList).toUTF8
  commit ipod db #[] (extra.foldl (fun s t => s.insert t.id) {}) instead
  let after ← Device.openDb ipod
  tidy ipod after
  discard (Device.describe after)
  let (now, _) ← Sys.space ipod.mount
  return (if extra.size == 1 then "1 copy" else s!"{extra.size} copies") ++ s!" removed, {Text.bytesText (now - before)} freed"

def run (ipod : Ipod) : IO String := do
  let mount := ipod.mount
  -- Everything that could go wrong for good is checked before anything changes.
  Device.checkModel ipod
  discard (Device.firewireId ipod)
  IO.FS.createDirAll (Device.itunes ipod)
  let mut notes := []
  -- First, while whoever clicked is still there to type a password.
  if (← Config.get "clock") == "1" then
    if let .error e := ← (Device.setClock ipod).toBaseIO then notes := [s!"The iPod's clock was not set: {e}"]
  let news ← Podcast.refresh false
  if Text.contains news "Could not" then notes := notes ++ [news]
  Sys.progress 0 "Comparing with the iPod"

  -- What should be there.
  let lib ← Table.openFile (← Library.path)
  let songs ← lib.tickedRows
  let episodes ← Podcast.ticked
  let mut wanted : Std.HashSet UInt64 := {}
  for r in songs do wanted := wanted.insert (lib.key r)
  for (_, t, r) in episodes do wanted := wanted.insert (t.key r)

  -- What is there.
  let db ← Device.openDb ipod
  let tracks := db.tracks.map fun t => (t.key, t)
  let there : Std.HashSet UInt32 ← tracks.foldlM (init := {}) fun s (key, t) => do
    if key.isSome && (← Sys.exists? s!"{mount}/{t.path}") then return s.insert t.id else return s
  -- `Plan.foreign_never_removed` proves that this leaves other programs' tracks alone.
  let removed := (Plan.removals (·.1) wanted.contains (there.contains ·.2.id) tracks.toList).map (·.2)
  let remove : Std.HashSet UInt32 := removed.foldl (fun s t => s.insert t.id) {}
  let dead := removed.map (·.path)
  let mut present : Std.HashSet UInt64 := {}
  let mut foreign : Std.HashSet UInt64 := {}
  for (key, t) in tracks do
    match key with
    | some k => unless remove.contains t.id do present := present.insert k
    | none => foreign := foreign.insert (Itdb.identity t)
  let mut id := db.nextId

  -- Removing first makes room.
  if dead != [] then
    Sys.progress 0 s!"Removing {dead.length} items"
    commit ipod db #[] remove
    for p in dead do Sys.remove s!"{mount}/{p}"

  let songs := songs.filter fun r =>
    let f := lib.field r
    !present.contains (lib.key r) && !foreign.contains (Itdb.identityOf (f Library.TITLE) (f Library.ARTIST) (f Library.ALBUM))
  let episodes := episodes.filter fun (_, t, r) => !present.contains (t.key r)
  let total := songs.size + episodes.size
  let canConvert ← Sys.program? "ffmpeg"
  let now ← Sys.now
  let offset ← Sys.utcOffset now
  let added := Itdb.macTime now offset
  let mut new : Array Itdb.Track := #[]
  let mut full := 0
  let mut unconverted := 0
  let mut failed := []
  let step (i part whole : Nat) := (i * 1000 + min (part * 1000 / max whole 1) 999) / max total 1
  let room (need : Nat) : IO Bool := return (← Sys.space mount).1 > need + reserve
  let sizeOf (p : String) : IO UInt32 := return (← System.FilePath.metadata p).byteSize.toUInt32
  let prepare (name : String) : IO String := do
    let p := s!"{mount}/{name}"
    if let some d := System.FilePath.parent p then IO.FS.createDirAll d
    return p
  -- The window closing or the iPod vanishing ends the sync; one bad file does not.
  let survive : IO Unit := do unless ← Sys.isDir s!"{mount}/iPod_Control" do fail "The iPod was disconnected"

  for h : i in [0:songs.size] do
    let r := songs[i]
    let f := lib.field r
    let n := lib.number r
    let (kind, ext, conversion) := target (Tags.Codec.parse (f Library.CODEC))
    let name := fileName (lib.key r) ext
    let to ← prepare name
    let say (part whole : Nat) := Sys.progress (step i part whole) s!"Copying {i + 1} of {total}: {f Library.TITLE}"
    say 0 1
    unless ← Sys.exists? to do
      if conversion && !canConvert then
        unconverted := unconverted + 1
        continue
      unless ← room (n Library.SIZE) do
        full := full + 1
        continue
      let src := f Library.PATH
      let job := if conversion then convert src to (kind == .alac) (n Library.RATE) else copy src to (say · (n Library.SIZE))
      if let .error e := ← job.toBaseIO then
        survive
        say 0 1
        failed := failed ++ [s!"{e}"]
        continue
    let size ← sizeOf to
    let ms := n Library.MS
    new := new.push (Itdb.makeTrack {
      id, key := lib.key r, kind, path := name, size, added, ms := ms.toUInt32
      title := f Library.TITLE, artist := f Library.ARTIST, album := f Library.ALBUM, albumArtist := f Library.ALBUM_ARTIST
      genre := f Library.GENRE, composer := f Library.COMPOSER
      kbps := (if conversion then size.toNat * 8 / max ms 1 else n Library.KBPS).toUInt32
      rate := (if conversion then outRate (n Library.RATE) else n Library.RATE).toUInt32
      vbr := n Library.VBR == 1, year := (n Library.YEAR).toUInt32
      track := ((n Library.TRACK).toUInt32, (n Library.TRACKS).toUInt32), disc := ((n Library.DISC).toUInt32, (n Library.DISCS).toUInt32) })
    id := id + 1

  for h : j in [0:episodes.size] do
    let (show_, t, r) := episodes[j]
    let f := t.field r
    let title := f Podcast.TITLE
    let bytes := t.number r Podcast.SIZE
    let say (part whole : Nat) := Sys.progress (step (songs.size + j) part whole) s!"Fetching {songs.size + j + 1} of {total}: {title}"
    say 0 1
    -- An hour at 192 kbit/s, unless the feed says better.
    unless ← room (max bytes (t.number r Podcast.SECS * 24000)) do
      full := full + 1
      continue
    let job : IO (String × Tags.Meta × Kind) := do
      let url ← Podcast.mediaUrl (f Podcast.URL)
      let name := fileName (t.key r) ((Podcast.extension? url).getD "mp3")
      let to ← prepare name
      unless ← Sys.exists? to do Http.download url to fun d n => say d (n.getD bytes)
      -- Trust the file, not its name or the feed.
      let info ← (Tags.readFile to).toBaseIO
      if let .ok m := info then
        if let some (kind, _, false) := m.codec.map target then return (name, m, kind)
      Sys.remove to
      fail "not something the iPod can play"
    match ← job.toBaseIO with
    | .error e =>
      survive
      say 0 1
      Podcast.forgetMediaUrl (f Podcast.URL)
      failed := failed ++ [s!"{title}: {e}"]
    | .ok (name, m, kind) =>
      new := new.push (Itdb.makeTrack {
        id, key := t.key r, kind, path := name, title, artist := show_, album := show_, genre := "Podcast", added, vbr := m.vbr
        size := ← sizeOf s!"{mount}/{name}", ms := m.ms.toUInt32, kbps := m.kbps.toUInt32, rate := m.rate.toUInt32
        podcast := some (f Podcast.URL, Itdb.macTime (t.number r Podcast.DATE) offset) })
      id := id + 1

  Sys.progress 1000 "Updating the iPod's database"
  if !new.isEmpty || (← Sys.exists? (Device.itunes ipod ++ "/Play Counts")) || !(← Sys.exists? (Device.dbPath ipod)) then
    commit ipod (← Device.openDb ipod) new {}
  let after ← Device.openDb ipod
  tidy ipod after
  discard (Device.describe after)

  let mut sent := 0
  if ← Lastfm.connected then
    Sys.progress 1000 "Scrobbling"
    match ← Lastfm.flush.toBaseIO with
    | .ok n => sent := n
    | .error e => notes := notes ++ [s!"Scrobbles are kept for later: {e}"]
  let mut s := match new.size, dead.length with
    | 0, 0 => "The iPod is up to date"
    | a, 0 => s!"{a} added"
    | 0, r => s!"{r} removed"
    | a, r => s!"{a} added, {r} removed"
  if sent > 0 then s := s ++ s!", {sent} plays scrobbled"
  if full > 0 then notes := notes ++ [s!"{full} did not fit"]
  if unconverted > 0 then notes := notes ++ [s!"{unconverted} need ffmpeg to be converted"]
  if let e :: _ := failed then notes := notes ++ [s!"{failed.length} failed ({e})"]
  Config.set "last_sync" (toString now)
  return ". ".intercalate (s :: notes)

end Sync
