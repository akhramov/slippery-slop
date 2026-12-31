import Ytunes.Source

/-! NRK has no feeds, so its programme API is asked directly, and as rarely as possible: answers
are cached, known episodes are never fetched again and older ones only on request. A feed is the
series name here, and an episode's address `nrk:` and its id. -/

namespace Ytunes.Sources.Nrk

open Podcast

private def psapi := "https://psapi.nrk.no"
private def pageSize := 50

private def search (q : String) : IO (Array Show) := do
  -- Case does not matter to the search, but it would to the cache.
  let t ← Http.cached s!"{psapi}/radio/search/search?q={Text.percentEncode (Text.lowerAll q)}&take=50&type=series" (7 * DAY)
  return ((Json.ofText t).path "results.series.results").items.filterMap fun r =>
    -- Plain radio series are streams only.
    if (r.get "type").text != "podcast" then none
    else some { source := "NRK", title := (r.get "title").text, author := "NRK", feed := (r.get "seriesId").text }

/-- All of NRK's podcasts, which is a single question. -/
private def index : IO (Array Show) := do
  let t ← Http.cached s!"{psapi}/radio/search/categories/podcast?take=1000&skip=0" (7 * DAY)
  -- Seasons of podcasts are on the list too.
  byTitle (((Json.ofText t).get "series").items.filterMap fun r =>
    if (r.get "type").text != "podcast" then none
    else some { source := "NRK", title := (r.get "title").text, author := "NRK", feed := (r.get "seriesId").text })

private def page (u : Http.Url) : IO (Option Show) := do
  if u.host != "radio.nrk.no" then return none
  let "" :: "podkast" :: id :: _ := ((u.path.splitOn "?").headD "").splitOn "/" | return none
  let t ← Http.cached s!"{psapi}/radio/catalog/podcast/{id}" (30 * DAY)
  return some { source := "NRK", title := ((Json.ofText t).path "series.titles.title").text, author := "NRK", feed := id }

/-- One page of NRK episodes, newest first. Pages count from 1. -/
private def nrkPage (series : String) (page : Nat) : IO (Array Episode) := do
  let t ← Http.cached s!"{psapi}/radio/catalog/podcast/{series}/episodes?page={page}&pageSize={pageSize}&sort=desc" HOUR
  return ((Json.ofText t).path "_embedded.episodes").items.map fun e =>
    let id := (e.get "episodeId").text
    { key := Text.fnvText 1 id, date := Text.parseDate (e.get "date").text, secs := Text.number (e.get "durationInSeconds").text
      title := Text.clean (e.path "titles.title").text, url := "nrk:" ++ id }

private def episodes (feed : String) (known : Known) : IO Fetched := do
  let mut all := #[]
  for page in [1:11] do
    let eps ← nrkPage feed page
    all := all ++ eps
    if eps.size < pageSize || known.keys.isEmpty || eps.any (known.keys.contains ·.key) then break
  return { episodes := all, partly := true }

private def manifest (url : String) : Option String :=
  if url.startsWith "nrk:" then some s!"{psapi}/playback/manifest/podcast/{String.ofList (url.toList.drop 4)}" else none

/-- NRK's answers never change, so each is asked for once. -/
private def file (url : String) : Option (IO String) := (manifest url).map fun m => do
  let u := (((Json.ofText (← Http.cached m (60 * DAY))).path "playable.assets").items[0]?.map fun a => (a.get "url").text).getD ""
  if u == "" then fail "NRK does not offer this episode"
  return u

def source : Source := {
  name := "NRK", search, page, episodes, file, index := some index
  older := some fun feed known => nrkPage feed (known.keys.size / pageSize + 1)
  forget := fun url => do if let some m := manifest url then Http.forget m }

end Ytunes.Sources.Nrk
