import Ytunes.App

private def withIpod (f : Device.Ipod → IO String) : IO String := do
  match ← Device.find with
  | some i => f i
  | none => throw (IO.userError "No iPod is mounted")

private def usage := "usage: ytunes scan | sync | dedup | inspect | mount | eject | search <words or address> | search-in <catalogue> <words> | index [<catalogue>] | subscribe <n> | " ++
  "unsubscribe <id> | refresh | older <id> | lastfm-begin | lastfm-finish"

private def command : List String → IO String
  | ["scan"] => do Library.scan (← Config.musicDir)
  | ["sync"] => withIpod Sync.run
  | ["dedup"] => withIpod Sync.dedup
  | ["inspect"] => withIpod Device.inspect
  | ["mount"] => Device.mount
  | ["eject"] => withIpod Device.eject
  | "search" :: q => Podcast.search (" ".intercalate q) ""
  | "search-in" :: source :: q => Podcast.search (" ".intercalate q) source
  | ["index"] => Podcast.index ""
  | ["index", source] => Podcast.index source
  | ["subscribe", n] => Podcast.subscribe (Text.number n)
  | ["unsubscribe", id] => Podcast.unsubscribe id
  | ["refresh"] => Podcast.refresh true
  | ["older", id] => Podcast.older id
  | ["lastfm-begin"] => Lastfm.begin_
  | ["lastfm-finish"] => Lastfm.finish
  | _ => throw (IO.userError usage)

def main (args : List String) : IO UInt32 := do
  os.prepare
  if args == [] then return ← App.main
  let job := (← Sys.env "YTUNES_JOB").isSome
  match ← (command args).toBaseIO with
  | .ok s => (if job then Sys.report "d" s else IO.println s); return 0
  | .error e => (if job then Sys.report "e" s!"{e}" else IO.eprintln s!"{e}"); return 1
