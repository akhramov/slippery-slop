import Ytunes.Source

/-! Sveriges Radio, through its open API. The list of programmes is fetched once a week and searched
here. A feed is `sr:` and the programme's number. -/

namespace Ytunes.Sources.Sr

open Podcast

private def api := "https://api.sr.se/api/v2"
private def pageSize := 50

private def programs : IO (Array Json) := do
  let t ← Http.cached s!"{api}/programs/index?format=json&pagination=false" (7 * DAY)
  -- The others can only be streamed.
  let all := ((Json.ofText t).get "programs").items.filter fun p => (p.get "haspod").text == "true"
  if all.isEmpty then fail "The list of programmes could not be read"
  return all

private def toShow (p : Json) : Show :=
  { source := "SR", title := (p.get "name").text, author := "Sveriges Radio", feed := s!"sr:{(p.get "id").text}" }

private def index : IO (Array Show) := do byTitle ((← programs).map toShow)

private def search (q : String) : IO (Array Show) := do
  return ((← programs).filter fun p =>
    let hay := Text.lowerAll s!"{(p.get "name").text}\n{(p.get "description").text}"
    (words q).all (Text.contains hay)).map toShow

private def page (u : Http.Url) : IO (Option Show) := do
  if u.host != "sverigesradio.se" && u.host != "www.sverigesradio.se" then return none
  let path (s : String) := ((s.splitOn "?").headD "").splitOn "/" |>.filter (· != "")
  let some p := (← programs).find? fun p => (path (p.get "programurl").text).drop 2 == path u.path
    | fail "Sveriges Radio has no podcast at this address"
  return some (toShow p)

/-- One page of episodes, newest first, and whether it is the last. Pages count from 1. -/
private def srPage (feed : String) (page : Nat) : IO (Array Episode × Bool) := do
  let id := String.ofList (feed.toList.drop 3)
  let j := Json.ofText (← Http.cached s!"{api}/episodes/index?programid={id}&format=json&size={pageSize}&page={page}" HOUR)
  let found := (j.get "episodes").items.filterMap fun e =>
    let file := e.get "downloadpodfile"
    let url := (file.get "url").text
    -- Broadcasts are listed too, but have no file. Dates look like `/Date(1798650300000)/`.
    if (extension? url).isNone then none else some {
      key := Text.fnvText 3 (e.get "id").text, title := Text.clean (e.get "title").text, url
      date := Text.number (((e.get "publishdateutc").text.splitOn "(").getD 1 "") / 1000
      secs := Text.number (file.get "duration").text, size := Text.number (file.get "filesizeinbytes").text }
  return (found, page ≥ Text.number (j.path "pagination.totalpages").text)

private def episodes (feed : String) (known : Known) : IO Fetched := do
  let mut all := #[]
  for page in [1:11] do
    let (eps, last) ← srPage feed page
    all := all ++ eps
    if last || (known.keys.isEmpty && !all.isEmpty) || eps.any (known.keys.contains ·.key) then break
  return { episodes := all, partly := true }

/-- Because of the broadcasts, the next unknown episode may be further back than the number of known ones says. -/
private def older (feed : String) (known : Known) : IO (Array Episode) := do
  let first := known.keys.size / pageSize + 1
  for page in [first:first + 20] do
    let (eps, last) ← srPage feed page
    if last || eps.any (!known.keys.contains ·.key) then return eps
  return #[]

def source : Source := { name := "SR", search, index := some index, page, episodes, older := some older }

end Ytunes.Sources.Sr
