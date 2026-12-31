import Ytunes.Config
import Ytunes.Data
import Ytunes.Http

/-! Scrobbling. Plays made on the iPod are queued in a file first, so none are lost when Last.fm
cannot be reached. -/

namespace Lastfm

/-- Last.fm ignores plays that are older than two weeks. -/
private def maxAge : Int := 14 * 86400

private def queue : IO String := Sys.dataFile "scrobbles"

def connected : IO Bool := return (← Config.get "lastfm_session") != ""

/-- The signed form body: parameters in alphabetical order, hashed together with the secret. -/
def sign (p : List (String × String)) (secret : String) : String :=
  let p := p.mergeSort fun a b => a.1 ≤ b.1
  let sig := Text.hex (Md5.hash (String.join (p.map fun (k, v) => k ++ v) ++ secret).toUTF8)
  "&".intercalate ((p ++ [("api_sig", sig), ("format", "json")]).map fun (k, v) => s!"{Text.percentEncode k}={Text.percentEncode v}")

private def call (method : String) (params : List (String × String)) : IO Json := do
  let key ← Config.get "lastfm_key"
  let secret ← Config.get "lastfm_secret"
  if key == "" || secret == "" then throw (IO.userError "Enter your Last.fm API key and secret first")
  let j := Json.ofText (← Http.post "https://ws.audioscrobbler.com/2.0/" (sign (("method", method) :: ("api_key", key) :: params) secret))
  if (j.get "error").text != "" then throw (IO.userError s!"Last.fm says: {(j.get "message").text}")
  return j

/-- First step of connecting: returns the page where the user allows access. -/
def begin_ : IO String := do
  let token := ((← call "auth.getToken" []).get "token").text
  Config.set "lastfm_token" token
  return s!"https://www.last.fm/api/auth/?api_key={← Config.get "lastfm_key"}&token={token}"

/-- Second step, after the user has allowed access. -/
def finish : IO String := do
  let s := (← call "auth.getSession" [("token", ← Config.get "lastfm_token")]).get "session"
  let user := (s.get "name").text
  Config.set "lastfm_session" (s.get "key").text
  Config.set "lastfm_user" user
  Config.set "lastfm_token" ""
  return s!"Connected to Last.fm as {user}"

structure Play where
  at_ : Int
  secs : Nat
  artist : String
  title : String
  album : String

private def save (lines : List String) : IO Unit := do
  Sys.writeAtomic (← queue) (String.join (lines.map (· ++ "\n"))).toUTF8 (secret := true)

private def load : IO (List String) := return ((← Sys.readText (← queue)).splitOn "\n").filter (· != "")

def enqueue (plays : Array Play) : IO Unit := do
  save ((← load) ++ plays.toList.map fun p => s!"{p.at_}\t{p.secs}\t{p.artist}\t{p.title}\t{p.album}")

private partial def send (lines : List String) (sent : Nat) : IO Nat := do
  if lines == [] then return sent
  let batch := lines.take 50
  let fields := batch.zipIdx.flatMap fun (l, i) =>
    (["timestamp", "duration", "artist", "track", "album"].zip (l.splitOn "\t")).filterMap fun (n, v) =>
      if v == "" || v == "0" then none else some (s!"{n}[{i}]", v)
  discard (call "track.scrobble" (("sk", ← Config.get "lastfm_session") :: fields))
  -- Forget each batch as soon as it is accepted, so a later failure cannot repeat it.
  save (lines.drop 50)
  send (lines.drop 50) (sent + batch.length)

/-- Sends queued plays and returns how many were sent. -/
def flush : IO Nat := do
  let now ← Sys.now
  send ((← load).filter fun l => now - Text.number l < maxAge) 0

end Lastfm
