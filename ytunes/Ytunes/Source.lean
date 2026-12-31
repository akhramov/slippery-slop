import Std.Data.HashSet
import Ytunes.Data
import Ytunes.Http
import Ytunes.Table

/-!
What a podcast catalogue has to offer. Each one is a file in `Ytunes/Sources/` that defines `source`
in a namespace named like the module; the build finds the files by itself. Those in
`Ytunes/Sources/Private/` work the same, but git ignores them.
-/

namespace Podcast

def HOUR : Int := 3600
def DAY : Int := 86400

def fail {α : Type} (s : String) : IO α := throw (IO.userError s)

structure Show where
  source : String
  title : String
  author : String
  feed : String

structure Episode where
  key : UInt64 := 0
  date : Int := 0
  secs : Nat := 0
  size : Nat := 0
  title : String := ""
  url : String := ""

/-- Whether an address leads to a kind of audio the iPod can play, and the file's extension. -/
def extension? (url : String) : Option String :=
  let path := ((url.splitOn "?").headD "").toLower
  match (path.splitOn ".").reverse with
  | "mp3" :: _ => some "mp3"
  | e :: _ => if ["m4a", "mp4", "aac", "m4b"].contains e then some "m4a" else none
  | [] => none

structure Reader where
  title : String := ""
  author : String := ""
  episodes : Array Episode := #[]
  cur : Episode := {}
  guid : String := ""
  link : String := ""
  path : List String := []
  body : String := ""

private def onEvent (base : UInt64) (s : Reader) : Xml.Event → Reader
  | .open_ name attrs =>
    let s := { s with body := "", path := name :: s.path }
    if name != "enclosure" then s else
      { s with cur := { s.cur with url := ((Xml.attr attrs "url").getD "").trimAscii.toString, size := Text.number ((Xml.attr attrs "length").getD "") } }
  -- Descriptions are long and never used.
  | .text t => if s.body.utf8ByteSize < 4096 then { s with body := s.body ++ t } else s
  | .close name =>
    -- Unclosed HTML in a sloppy feed must not confuse the nesting.
    let path := (s.path.dropWhile (· != name)).drop 1
    let b := s.body.trimAscii.toString
    let s := { s with path, body := "" }
    match path.headD "", name with
    | "channel", "title" => { s with title := Text.clean b }
    | "channel", "itunes:author" => { s with author := Text.clean b }
    | "item", "title" => { s with cur := { s.cur with title := Text.clean b } }
    | "item", "pubDate" => { s with cur := { s.cur with date := Text.parseDate b } }
    | "item", "itunes:duration" => { s with cur := { s.cur with secs := Text.parseDuration b } }
    | "item", "guid" => { s with guid := b }
    | "item", "link" => { s with link := b }
    | _, "item" =>
      -- Some generators, nrkfeedn for one, put the audio in the link.
      let url := if s.cur.url == "" && (extension? s.link).isSome then s.link else s.cur.url
      let key := Text.fnvText base (if s.guid == "" then url else s.guid)
      { s with cur := {}, guid := "", link := "", episodes := if url == "" then s.episodes else s.episodes.push { s.cur with url, key } }
    | _, _ => s

/-- Reads an RSS feed. -/
def readFeed (url : String) : IO Reader := do
  let r ← Http.get url
  try Xml.fold r.next {} (onEvent (Text.fnvText 0 url)) finally r.close

/-- Shows by title, for lists that come in no useful order. -/
def byTitle (shows : Array Show) : IO (Array Show) := do
  let nordic ← Text.nordic
  return ((shows.map fun s => (Text.sortKey s.title nordic, s)).qsort (·.1 < ·.1)).map (·.2)

def words (q : String) : List String := (Text.lowerAll q).splitOn " "

/-- What the program already knows about a show. -/
structure Known where
  keys : Std.HashSet UInt64 := {}
  titles : Std.HashSet String := {}

structure Fetched where
  episodes : Array Episode
  /-- Whether episodes that are not among these still exist, because only the newest were asked for. -/
  partly : Bool := false

/-- Shows that no source claims are plain feeds. -/
def fetchFeed (feed : String) : IO Fetched := return { episodes := (← readFeed feed).episodes }

structure Source where
  name : String
  /-- Finds shows by words. -/
  search : String → IO (Array Show)
  /-- What there is to browse without searching, in the order to show it. -/
  index : Option (IO (Array Show)) := none
  /-- Lists other publishers' shows, so its entries come after theirs. -/
  collects : Bool := false
  /-- The show behind a web page's address, if it is one of this source's pages. -/
  page : Http.Url → IO (Option Show) := fun _ => return none
  /-- Whether this source should fetch a feed, even if the show was found elsewhere. -/
  owns : (feed : String) → Bool := fun _ => false
  episodes : (feed : String) → Known → IO Fetched := fun feed _ => fetchFeed feed
  /-- Older episodes than those already there, for sources that do not give all at once. -/
  older : Option ((feed : String) → Known → IO (Array Episode)) := none
  /-- Finds the file behind an episode whose address is not that of a file. -/
  file : (url : String) → Option (IO String) := fun _ => none
  /-- Forgets such a file's address, as it turned out not to work. -/
  forget : (url : String) → IO Unit := fun _ => return ()

end Podcast
