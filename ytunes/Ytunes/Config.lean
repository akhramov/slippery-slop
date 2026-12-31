import Ytunes.Sys

/-! Settings: `name=value` lines in a file only the user may read, as it holds Last.fm keys. -/

namespace Config

private def lines : IO (List (String × String)) := do
  return ((← Sys.readText (← Sys.dataFile "config")).splitOn "\n").filterMap fun l =>
    match l.splitOn "=" with
    | n :: v@(_ :: _) => some (n, "=".intercalate v)
    | _ => none

def get (name : String) : IO String := return ((← lines).lookup name).getD ""

def set (name value : String) : IO Unit := do
  let rest := (← lines).filter (·.1 != name)
  let all := if value == "" then rest else rest ++ [(name, Text.clean value)]
  Sys.writeAtomic (← Sys.dataFile "config") (String.join (all.map fun (n, v) => s!"{n}={v}\n")).toUTF8 (secret := true)

def musicDir : IO String := do
  let d ← get "music"
  if d != "" then return d
  let home := (← Sys.env "HOME").getD ""
  -- Desktop environments record translated folder names here, "Musikk" for example.
  for l in (← Sys.readText s!"{home}/.config/user-dirs.dirs").splitOn "\n" do
    if l.startsWith "XDG_MUSIC_DIR=" then
      let v := ((l.splitOn "\"").getD 1 "").replace "$HOME" home
      if v != "" && v != home && v != home ++ "/" then return v
  return home ++ "/Music"

end Config
