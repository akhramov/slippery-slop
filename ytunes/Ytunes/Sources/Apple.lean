import Ytunes.Source

/-! Apple's public search service. Shows are followed through their RSS feeds. -/

namespace Ytunes.Sources.Apple

open Podcast

private def apple (url : String) : IO (Array Show) := do
  let t ← Http.cached url DAY
  return ((Json.ofText t).get "results").items.filterMap fun r =>
    let feed := (r.get "feedUrl").text
    if feed == "" then none else some { source := "Apple", title := (r.get "collectionName").text, author := (r.get "artistName").text, feed }

private def search (q : String) : IO (Array Show) := do
  apple s!"https://itunes.apple.com/search?media=podcast&limit=50&country={← Text.country}&term={Text.percentEncode q}"

/-- The most popular podcasts in the user's country. The list has no feeds, but the search service
gives those of all of them at once, in the same order. -/
private def index : IO (Array Show) := do
  let country ← Text.country
  let t ← Http.cached s!"https://rss.marketingtools.apple.com/api/v2/{country.toLower}/podcasts/top/100/podcasts.json" DAY
  let ids := ((Json.ofText t).path "feed.results").items.map fun r => (r.get "id").text
  if ids.isEmpty then fail "The list of popular podcasts could not be read"
  apple s!"https://itunes.apple.com/lookup?entity=podcast&country={country}&id={",".intercalate ids.toList}"

private def page (u : Http.Url) : IO (Option Show) := do
  if u.host != "podcasts.apple.com" then return none
  let parts := ((u.path.splitOn "?").headD "").splitOn "/"
  let some id := parts.find? fun p => p.startsWith "id" && (String.ofList (p.toList.drop 2)).isNat | return none
  let some s := (← apple s!"https://itunes.apple.com/lookup?entity=podcast&id={String.ofList (id.toList.drop 2)}")[0]?
    | fail "Apple does not know this podcast"
  return some s

def source : Source := { name := "Apple", search, page, index := some index, collects := true }

end Ytunes.Sources.Apple
