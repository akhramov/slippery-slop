import Ytunes.Itdb
import Ytunes.Table

/-! Finds a mounted iPod and learns what it needs to know about it. -/

namespace Device

structure Ipod where
  mount : String
  /-- Empty for a plain folder. -/
  dev : String

/-- The device view's table: key, title, artist, album, milliseconds, size, podcast. -/
def path : IO String := Sys.dataFile "device"

/-- The first mounted iPod. -/
def find : IO (Option Ipod) := do
  -- Lets one sync to a plain folder, for tests and disk images.
  if let some d ← Sys.env "YTUNES_IPOD" then return some ⟨d, ""⟩
  for (dev, dir) in ← os.disks do
    if ← Sys.isDir s!"{dir}/iPod_Control" then return some ⟨dir, dev⟩
  return none

/-- An iPod that is plugged in but not mounted: the disk with the music on it. -/
def loose : IO (Option String) := do
  if (← Sys.env "YTUNES_IPOD").isSome then return none
  -- Apple's numbers for iPods; its other devices do not show up as disks.
  (← os.loose).findM? fun d => return ((← os.usb d).map fun u => u.1.startsWith "05ac:12").getD false

/-- Mounts it. The system needs a moment after an iPod is plugged in, so this tries for a while. -/
def mount : IO String := do
  for _ in [0:10] do
    if (← find).isSome then return "iPod connected"
    if let some d ← loose then
      if ← os.mount d then
        if (← find).isSome then return "iPod connected"
        throw (IO.userError "The iPod is connected, but has no music folder. Set it up with iTunes first")
    IO.sleep 500
  throw (IO.userError "The iPod is plugged in, but could not be mounted")

private def usb (i : Ipod) : IO (Option (String × String)) := if i.dev == "" then return none else os.usb i.dev

def parseId (s : String) : Option ByteArray := do
  let s := s.trimAscii.toString
  let l := if s.startsWith "0x" then s.toList.drop 2 else s.toList
  guard (l.length ≥ 16)
  let n ← Text.parseHex (String.ofList (l.take 16))
  guard (n != 0)
  return ⟨(Array.range 8).map fun i => (n >>> (56 - 8 * i)).toUInt8⟩

/-- The number that database signatures are tied to. -/
def firewireId (i : Ipod) : IO ByteArray := do
  if let some id := (← usb i).bind (parseId ·.2) then return id
  let dir := s!"{i.mount}/iPod_Control/Device"
  if let _ :: r :: _ := (← Sys.readText s!"{dir}/SysInfoExtended").splitOn "<key>FireWireGUID</key>" then
    if let some id := parseId (((r.splitOn "<string>").getD 1 "").splitOn "<" |>.headD "") then return id
  if let _ :: r :: _ := (← Sys.readText s!"{dir}/SysInfo").splitOn "FirewireGuid:" then
    if let some id := parseId ((r.splitOn "\n").headD "") then return id
  throw (IO.userError "Cannot read this iPod's serial number, without which it would ignore the music")

/-- Refuses models whose database needs a signature this program cannot make. -/
def checkModel (i : Ipod) : IO Unit := do
  if ["1265", "1266", "1267", "1268", "129a", "12a0"].contains (((((← usb i).map (·.1)).getD "").splitOn ":").getD 1 "") then
    throw (IO.userError "This iPod model is not supported, only the iPod classic is")

def itunes (i : Ipod) : String := s!"{i.mount}/iPod_Control/iTunes"
def dbPath (i : Ipod) : String := itunes i ++ "/iTunesDB"

/-- A missing database is empty; an unreadable one is an error. -/
def openDb (i : Ipod) : IO Itdb.Db := do
  let p := dbPath i
  IO.ofExcept (Itdb.parse (← if ← Sys.exists? p then IO.FS.readBinFile p else pure .empty))

/-! ### The same song twice -/

private def nameOf (t : Itdb.Track) : String :=
  let (title, artist) := (Text.clean (t.string Itdb.TITLE), Text.clean (t.string Itdb.ARTIST))
  if title == "" || artist == "" || t.isPodcast then "" else
    -- The kind keeps music videos apart from songs.
    let kind := if t.u32 4 ≥ 0xd4 then t.u32 0xd0 else 0
    Text.lowerAll s!"{title}\x00{artist}\x00{Text.clean (t.string Itdb.ALBUM)}\x00{max 1 (t.u32 0x5c)}\x00{t.u32 0x2c}\x00{kind}"

/-- Lengths within three seconds; the names are known to be equal. -/
private def twins (a b : Itdb.Track) : Bool := a.ms.toNat < b.ms.toNat + 3000 && b.ms.toNat < a.ms.toNat + 3000

/-- For each copy of a song, the track that should stay in its place. `there` tells whether a track's file exists. -/
def copies (db : Itdb.Db) (there : Itdb.Track → IO Bool) : IO (Std.HashMap UInt32 UInt32) := do
  let mut groups : Std.HashMap String (List Itdb.Track) := {}
  for t in db.tracks do
    let n := nameOf t
    if n != "" then groups := groups.insert n (t :: groups.getD n [])
  let mut out := {}
  for (_, group) in groups do
    if group.length < 2 then continue
    let mut ranked : Array (List Nat × Itdb.Track) := #[]
    for t in group do
      let kbps := (t.u32 0x38).toNat
      -- Files that are missing come last, and other programs' songs first, as a sync never removes those.
      ranked := ranked.push ([if ← there t then 0 else 1, if t.key.isNone then 0 else 1,
        1000 - (if kbps > 500 then 1000 else min 256 kbps), t.size.toNat, t.id.toNat], t)
    let sorted := ranked.qsort fun a b => a.1 < b.1
    -- `Plan.hidden_has_twin` proves that one of each stays.
    let kept := Plan.distinct twins [] (sorted.toList.map (·.2))
    for t in group do
      unless kept.any (·.id == t.id) do
        if let some k := kept.find? (twins · t) then out := out.insert t.id k.id
  return out

/-- How many copies the iPod has, and their size. -/
def copiesPath : IO String := Sys.dataFile "device-copies"

/-- Writes the table for the device view and returns the iPod's name. -/
def describe (db : Itdb.Db) : IO String := do
  let nordic ← Text.nordic
  let rows := db.tracks.map fun t =>
    let k (f : UInt32) := Text.sortKey (t.string f) nordic
    let podcast := if t.isPodcast then "1" else "0"
    (s!"{podcast}{k Itdb.ARTIST}\x00{k Itdb.ALBUM}\x00{Text.pad4 (t.u32 0x2c).toNat}",
      Text.row true [Text.key16 (t.key.getD 0), Text.clean (t.string Itdb.TITLE), Text.clean (t.string Itdb.ARTIST), Text.clean (t.string Itdb.ALBUM),
        toString t.ms, toString t.size, podcast])
  Sys.writeAtomic (← path) ((rows.qsort fun a b => a.1 < b.1).foldl (fun b r => (b ++ r.2.toUTF8).push 10) .empty)
  let extra ← copies db fun _ => return true
  let size := db.tracks.foldl (fun n t => if extra.contains t.id then n + t.size.toNat else n) 0
  Sys.writeAtomic (← copiesPath) s!"{extra.size} {size}".toUTF8
  let name := Text.clean db.name
  return if name == "" then "iPod" else name

def inspect (i : Ipod) : IO String := do describe (← openDb i)

/-- Flushes, unmounts and ejects, so that the iPod can be unplugged. -/
def eject (i : Ipod) : IO String := do
  Sys.syncFs i.mount
  if i.dev != "" && (← os.unmount i.dev i.mount) then
    return if ← os.eject i.dev then "You can unplug the iPod now" else "You can unplug the iPod now, even if it still says connected"
  throw (IO.userError s!"Everything is saved, but {i.mount} could not be unmounted. Unmount it yourself before unplugging")

end Device
