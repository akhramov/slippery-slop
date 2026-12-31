import Ytunes.Sources
import Ytunes.Table

/-! Podcast search and subscriptions, for whatever sources the program was built with. -/

namespace Podcast

/-- All sources that the build found, as listed in the generated module `Ytunes.Sources`. -/
def sources : List Source := Ytunes.Sources.all

-- Columns of the search result and subscription tables.
def ID := 1
def SOURCE := 2
def SHOW := 3
def AUTHOR := 4
def FEED := 5

-- Columns of an episode table.
def DATE := 2
def SECS := 3
def SIZE := 4
def TITLE := 5
def URL := 6

def resultsPath : IO String := Sys.dataFile "search"
def showsPath : IO String := Sys.dataFile "podcasts"
def episodesPath (id : String) : IO String := Sys.dataFile s!"episodes-{id}"

/-! ### Searching -/

/-- A page that one of the sources knows, or a feed. -/
private def byAddress (url : String) : IO Show := do
  let u ← Http.Url.parse url
  for s in sources do
    if let some show_ ← s.page u then return show_
  let f ← readFeed url
  if f.title == "" && f.episodes.isEmpty then fail "There is no podcast feed at this address"
  return { source := "RSS", title := f.title, author := f.author, feed := url }

/-- Asks the catalogue called `source`, or all of them if that is empty, and leaves out what was found before. -/
private def gather (source doing : String) (ask : Source → Option (IO (Array Show))) : IO (Array Show × List String) := do
  let mut found := #[]
  let mut seen : Std.HashSet String := {}
  let mut failed := []
  -- Publishers' own entries come first; Apple often lists the same feeds again.
  let all := sources.filter (!·.collects) ++ sources.filter (·.collects)
  let asked := (all.filter fun s => source == "" || s.name == source).filterMap fun s => (ask s).map (s.name, ·)
  for ((name, shows), i) in asked.zipIdx do
    Sys.progress (i * 1000 / asked.length) s!"{doing} {name}"
    match ← shows.toBaseIO with
    | .ok v => for s in v do
        let bare := (s.feed.splitOn "://").getLast?.getD ""
        unless seen.contains bare do
          seen := seen.insert bare
          found := found.push s
    | .error e => failed := failed ++ [s!"{name}: {e}"]
  return (found, failed)

/-- Keeps the shows for the window and says how many there are. -/
private def present (found : Array Show) (failed : List String) (what : String) : IO String := do
  Table.save (← resultsPath) (found.map fun s => Text.row false [Text.key16 (Text.fnvText 0 s.feed), s.source, Text.clean s.title, Text.clean s.author, s.feed])
  let trouble := ". ".intercalate failed
  if found.isEmpty && failed != [] then fail trouble
  return (let n := found.size; if n == 1 then s!"1 podcast{what}" else s!"{n} podcasts{what}") ++ if failed == [] then "" else ". " ++ trouble

/-- `source` is empty for all catalogues. -/
def search (query source : String) : IO String := do
  let q := Text.clean query
  Http.prune
  if q.startsWith "http://" || q.startsWith "https://" then return ← present #[← byAddress q] [] " found"
  let (found, failed) ← gather source "Searching" fun s => some (s.search q)
  let mut ranked : Array (Array Show) := #[#[], #[], #[]]
  for s in found do
    -- Best matches first: the title starts with the words, contains them, or neither.
    let t := Text.lowerAll s.title
    let rank := if t.startsWith (Text.lowerAll q) then 0 else if Text.contains t (Text.lowerAll q) then 1 else 2
    ranked := ranked.modify rank (·.push s)
  present ranked.flatten failed " found"

/-- Lists what a catalogue has, or all of them if `source` is empty. -/
def index (source : String) : IO String := do
  Http.prune
  let (found, failed) ← gather source "Opening" (·.index)
  if found.isEmpty && failed == [] then
    discard (present #[] [] "")
    return "This catalogue has no list, but it can be searched"
  present found failed ""

/-! ### Episodes -/

/-- Finds the file behind an episode. -/
def mediaUrl (url : String) : IO String := (sources.findSome? (·.file url)).getD (return url)

/-- Forgets a media address that turned out not to work. -/
def forgetMediaUrl (url : String) : IO Unit := do for s in sources do s.forget url

/-- Merges fetched episodes into the table on disk. Newly published ones are ticked, but not
old ones that turn up late; of a new subscription only the three latest are. Returns the number of new episodes. -/
private def merge (id : String) (fetched : Array Episode) (keepMissing tickNew : Bool) : IO Nat := do
  let path ← episodesPath id
  let old ← Table.openFile path
  let ticks ← old.ticks
  let have_ : Std.HashSet UInt64 := fetched.foldl (fun s e => s.insert e.key) {}
  let mut rows : Array (Int × Nat × String) := #[]
  for r in old.rows do
    -- Ticked episodes stay when a feed drops them, or they would vanish from the iPod.
    if !have_.contains (old.key r) && (keepMissing || (← old.ticked r)) then
      rows := rows.push (old.number r DATE, rows.size, old.line r)
  let mut new := 0
  let newest := old.rows.foldl (fun d r => max d (old.number r DATE : Int)) 0
  let sorted := fetched.qsort fun a b => a.date > b.date
  for h : i in [0:sorted.size] do
    let e := sorted[i]
    let known := ticks[e.key]?
    if known.isNone then new := new + 1
    let on := known.getD (if ticks.isEmpty then i < 3 else tickNew && e.date + DAY > newest)
    rows := rows.push (e.date, rows.size, Text.row on [Text.key16 e.key, toString (max e.date 0), toString e.secs, toString e.size, e.title, e.url])
  Table.save path ((rows.qsort fun a b => a.1 > b.1 || (a.1 == b.1 && a.2.1 < b.2.1)).map (·.2.2))
  return new

/-- The source that takes care of a show; plain feeds have none. -/
def sourceOf (name feed : String) : Option Source := (sources.find? (·.owns feed)).or (sources.find? (·.name == name))

private def knownOf (id : String) : IO Known := do
  let old ← Table.openFile (← episodesPath id)
  return { keys := old.rows.foldl (fun h r => h.insert (old.key r)) {}, titles := old.rows.foldl (fun h r => h.insert (old.field r TITLE)) {} }

private def refreshOne (id source feed : String) : IO Nat := do
  let known ← knownOf id
  let f ← match sourceOf source feed with
    | some s => s.episodes feed known
    | none => fetchFeed feed
  merge id f.episodes f.partly true

/-- Subscribes to one of the search results, counted from zero. -/
def subscribe (index : Nat) : IO String := do
  let found ← Table.openFile (← resultsPath)
  let some row := found.rows[index]? | fail "There is no such search result"
  let f := found.field row
  let shows ← Table.openFile (← showsPath)
  if shows.rows.any fun r => shows.field r ID == f ID then fail s!"You already follow {f SHOW}"
  Sys.progress 0 s!"Fetching {f SHOW}"
  discard (refreshOne (f ID) (f SOURCE) (f FEED))
  let path ← episodesPath (f ID)
  if (← Table.openFile path).rows.isEmpty then
    Sys.remove path
    fail s!"{f SHOW} has no episodes to download"
  let mut rows := #[]
  -- Read again: the user may have ticked something meanwhile.
  for r in shows.rows do rows := rows.push ((if ← shows.ticked r then "1" else "0") ++ String.ofList ((shows.line r).toList.drop 1))
  Table.save (← showsPath) (rows.push (Text.row true [f ID, f SOURCE, f SHOW, f AUTHOR, f FEED]))
  return s!"You now follow {f SHOW}"

def unsubscribe (id : String) : IO String := do
  let t ← Table.openFile (← showsPath)
  Table.save (← showsPath) ((t.rows.filter fun r => t.field r ID != id).map t.line)
  Sys.remove (← episodesPath id)
  return "Unsubscribed"

/-- Looks for new episodes of everything. Shows checked within the last hour are skipped. -/
def refresh (force : Bool) : IO String := do
  let t ← Table.openFile (← showsPath)
  let rows := t.rows
  let mut new := 0
  let mut failed := []
  for h : i in [0:rows.size] do
    let f := t.field rows[i]
    if !force && (← Http.fresh (← episodesPath (f ID)) HOUR) then continue
    Sys.progress (i * 1000 / rows.size) s!"Checking {f SHOW}"
    match ← (refreshOne (f ID) (f SOURCE) (f FEED)).toBaseIO with
    | .ok n => new := new + n
    | .error _ => failed := failed ++ [f SHOW]
  return (if new == 1 then "1 new episode" else s!"{new} new episodes") ++
    if failed == [] then "" else s!". Could not check {", ".intercalate failed}"

/-- Fetches more of a show's back catalogue, where the source does not give all of it at once. -/
def older (id : String) : IO String := do
  let t ← Table.openFile (← showsPath)
  let some row := t.rows.find? fun r => t.field r ID == id | fail "You do not follow this podcast"
  let some more := (sourceOf (t.field row SOURCE) (t.field row FEED)).bind (·.older) | return "All episodes in the feed are shown"
  Sys.progress 0 "Fetching older episodes"
  let n ← merge id (← more (t.field row FEED) (← knownOf id)) true false
  return if n == 0 then "There are no older episodes" else s!"{n} older episodes"

/-- Everything ticked, over all shows: show title, episode table, row. -/
def ticked : IO (Array (String × Table × UInt32)) := do
  let shows ← Table.openFile (← showsPath)
  let mut out := #[]
  for s in ← shows.tickedRows do
      let t ← Table.openFile (← episodesPath (shows.field s ID))
      for r in ← t.tickedRows do out := out.push (shows.field s SHOW, t, r)
  return out

end Podcast
