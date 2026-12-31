import Ytunes.Draw
import Ytunes.Sync
import Ytunes.Window.Platform

/-! The interface: what is shown, and what clicks and keys do. -/

namespace App

open Draw

inductive View | music | podcasts | find | ipod | settings
deriving BEq

inductive Field | search | find | music | key | secret
deriving BEq

inductive Pane | artists | albums | songs | shows | episodes | results | device
deriving BEq

def Pane.toNat : Pane → Nat
  | artists => 0 | albums => 1 | songs => 2 | shows => 3 | episodes => 4 | results => 5 | device => 6

inductive Action
  | go (v : View)
  | focus (f : Field)
  | clear (f : Field)
  | row (p : Pane) (i : Nat)
  | tick (p : Pane) (i : Nat)
  | tickAll (p : Pane)
  | bar (p : Pane) (track : Rect) (total : Int)
  | job (args : List String)
  | cancel
  | subscribe (i : Nat)
  | unsubscribe | older
  | source (i : Nat)
  | lookUp
  | removeCopies
  | saveMusic | connect | finishConnect | disconnect
  | clock (on : Bool)
  | drag | close

structure State where
  window : Window
  view : View := .music
  library : Table
  songs : Array UInt32 := #[]
  /-- Milliseconds and bytes of all of them. -/
  total : Nat × Nat := (0, 0)
  artists : Array String := #[]
  albums : Array String := #[]
  shows : Table
  episodes : Table
  results : Table
  device : Table
  ipod : Option Device.Ipod := none
  ipodName : String := ""
  inspected : Bool := false
  /-- An iPod is plugged in, but not mounted. -/
  loose : Bool := false
  /-- It was mounted since it was plugged in, or that failed. -/
  tried : Bool := false
  space : Nat × Nat := (0, 0)
  /-- How many copies of songs the iPod has, and their size. -/
  copies : Nat × Nat := (0, 0)
  /-- Whether the next click on the button removes them. -/
  sure : Bool := false
  /-- First visible unit and chosen row of each pane. -/
  offset : Array Int := Array.replicate 7 0
  chosen : Array Nat := Array.replicate 7 0
  heights : Array Int := Array.replicate 7 100
  pane : Pane := .songs
  fields : Array String
  field : Option Field := none
  source : Nat := 0
  /-- The catalogue and words that the list of shows is for. -/
  listed : Option (Nat × String) := none
  /-- Another list is wanted as soon as the running job is done. -/
  lookLater : Bool := false
  job : Option (IO.Process.Child { stdin := .null, stdout := .null, stderr := .null } × List String) := none
  status : String := ""
  failed : Bool := false
  done : Nat := 0
  mouse : Int × Int := (-1, -1)
  spots : Array (Rect × Action) := #[]
  sliding : Option (Pane × Rect × Int) := none
  dirty : Bool := true
  over : Bool := false

abbrev M := StateRefT State IO

def Field.toNat : Field → Nat
  | search => 0 | find => 1 | music => 2 | key => 3 | secret => 4

private def sources : Array String := #["All"] ++ (Podcast.sources.map (·.name)).toArray

private def State.at_ (s : State) (p : Pane) : Nat := s.chosen.getD p.toNat 0
private def State.text (s : State) (f : Field) : String := s.fields.getD f.toNat ""

private def rowH : Int := 20

/-! ### Data -/

private def distinct (l : Array String) : Array String :=
  (l.foldl (init := ((#[] : Array String), ({} : Std.HashSet String))) fun (o, seen) x => if seen.contains x then (o, seen) else (o.push x, seen.insert x)).1

private def artistOf (t : Table) (r : UInt32) : String :=
  let a := t.field r Library.ALBUM_ARTIST
  if a == "" then t.field r Library.ARTIST else a

/-- Works out which songs to list from the search and the chosen artist and album. -/
private def filter : M Unit := do
  let s ← get
  let t := s.library
  let words := (Text.lowerAll (s.text .search)).splitOn " " |>.filter (· != "")
  let hit := if words.isEmpty then t.rows else t.rows.filter fun r =>
    let hay := Text.lowerAll s!"{t.field r Library.TITLE}\n{t.field r Library.ARTIST}\n{t.field r Library.ALBUM}\n{t.field r Library.ALBUM_ARTIST}"
    words.all (Text.contains hay)
  let artists := distinct (hit.map (artistOf t))
  let mine := match s.at_ .artists with
    | 0 => hit
    | i + 1 => let a := artists.getD i ""; hit.filter fun r => artistOf t r == a
  let albums := distinct (mine.map (t.field · Library.ALBUM))
  let songs := match s.at_ .albums with
    | 0 => mine
    | i + 1 => let a := albums.getD i ""; mine.filter fun r => t.field r Library.ALBUM == a
  let total := songs.foldl (fun (ms, size) r => (ms + t.number r Library.MS, size + t.number r Library.SIZE)) (0, 0)
  modify ({ · with artists, albums, songs, total })

private def choose (p : Pane) (i : Nat) : M Unit := modify fun s => { s with chosen := s.chosen.set! p.toNat i }
private def scrollTo (p : Pane) (y : Int) : M Unit := modify fun s => { s with offset := s.offset.set! p.toNat y }

private def loadEpisodes : M Unit := do
  let s ← get
  let t ← match s.shows.rows[s.at_ .shows]? with
    | some r => Table.openFile (← Podcast.episodesPath (s.shows.field r Podcast.ID))
    | none => pure {}
  modify ({ · with episodes := t })

/-- Reads everything that a job may have changed. -/
private def reload : M Unit := do
  let library ← Table.openFile (← Library.path)
  let shows ← Table.openFile (← Podcast.showsPath)
  let results ← Table.openFile (← Podcast.resultsPath)
  let device ← Table.openFile (← Device.path)
  let copies := match (← Sys.readText (← Device.copiesPath)).splitOn " " with
    | [n, size] => (Text.number n, Text.number size)
    | _ => (0, 0)
  modify ({ · with library, shows, results, device, copies, sure := false })
  filter
  loadEpisodes

/-! ### Jobs -/

private def startJob (args : List String) : M Unit := do
  if (← get).job.isSome then return
  Sys.report "p0" "Starting"
  let child ← IO.Process.spawn { cmd := os.self, args := args.toArray, env := #[("YTUNES_JOB", some "1")],
                                 stdin := .null, stdout := .null, stderr := .null, setsid := true }
  modify ({ · with job := some (child, args), status := "Starting", failed := false, done := 0, dirty := true })

/-- Fills the list of shows for the chosen catalogue: with what matches the words, or with all it has
if there are none. Does nothing if that is what the list shows, unless asked to look `again`. -/
private def lookUp (again := false) : M Unit := do
  let s ← get
  let words := Text.clean (s.text .find)
  if !again && s.listed == some (s.source, words) then return
  modify ({ · with results := {}, listed := some (s.source, words), lookLater := false, dirty := true })
  choose .results 0
  scrollTo .results 0
  if let some (child, args) := s.job then
    if ["search", "search-in", "index"].contains (args.headD "") then
      -- Nobody waits for the previous list any more.
      child.kill
      discard child.wait
      modify ({ · with job := none })
    else
      modify ({ · with lookLater := true })
      return
  let name := sources.getD s.source ""
  startJob (match s.source, words with
    | 0, "" => ["index"]
    | _, "" => ["index", name]
    | 0, _ => ["search", words]
    | _, _ => ["search-in", name, words])

private def lookForIpod : M Unit := do
  let found ← Device.find
  if found.map (·.mount) != (← get).ipod.map (·.mount) then
    modify ({ · with ipod := found, inspected := false, dirty := true, status := if found.isSome then "iPod connected" else "iPod disconnected" })
    if found.isNone && (← get).view == .ipod then modify ({ · with view := .music })
  if let some i := found then
    -- Whoever unmounts it from here on wants it unmounted.
    modify ({ · with loose := false, tried := true })
    -- While another job runs this waits for its end.
    if !(← get).inspected && (← get).job.isNone then
      modify ({ · with inspected := true, space := ← (try Sys.space i.mount catch _ => pure (0, 0)) })
      startJob ["inspect"]
  else
    let loose := (← Device.loose).isSome
    if !loose then modify ({ · with tried := false })
    if loose != (← get).loose then modify ({ · with loose, dirty := true })
    -- Only once by itself: not again after a failure, and not after ejecting.
    if loose && !(← get).tried && (← get).job.isNone then
      modify ({ · with tried := true })
      startJob ["mount"]

private def finished (args : List String) (ok : Bool) (text : String) : M Unit := do
  reload
  modify ({ · with status := text, failed := !ok, job := none, dirty := true })
  match args with
  | ["inspect"] => if ok then modify ({ · with ipodName := text, status := "" })
  | ["sync"] | ["dedup"] =>
    if let some i := (← get).ipod then modify ({ · with space := ← (try Sys.space i.mount catch _ => pure (0, 0)) })
  | ["eject"] => if ok then modify ({ · with ipod := none, inspected := false, tried := true, view := .music })
  | ["lastfm-begin"] => if ok then
      os.browse text
      modify ({ · with status := "Allow access in the browser, then click Finish" })
  | "search" :: _ | "search-in" :: _ | "index" :: _ =>
    if !ok then modify ({ · with listed := none })
    choose .results 0
    scrollTo .results 0
  | "subscribe" :: _ => if ok then
      choose .shows ((← get).shows.rows.size - 1)
      loadEpisodes
  | _ => pure ()
  if (← get).lookLater then lookUp true
  lookForIpod

private def checkJob : M Unit := do
  let some (child, args) := (← get).job | return
  let ended := (← child.tryWait).isSome
  let news := ((← Sys.readText (← Sys.jobFile)).splitOn "\n").headD ""
  let (kind, text) := match news.splitOn "\t" with
    | k :: r => (k, "\t".intercalate r)
    | [] => ("", "")
  if ended then
    if kind == "d" || kind == "e" then finished args (kind == "d") text else finished args false "The job stopped unexpectedly"
  else if kind.startsWith "p" then
    let done := Text.number (String.ofList (kind.toList.drop 1))
    let s ← get
    if s.status != text || s.done != done then set { s with status := text, done, dirty := true }

/-! ### Actions -/

private def tableOf (s : State) : Pane → Table × Array UInt32
  | .songs => (s.library, s.songs)
  | .episodes => (s.episodes, s.episodes.rows)
  | .shows => (s.shows, s.shows.rows)
  | .results => (s.results, s.results.rows)
  | .device => (s.device, s.device.rows)
  | _ => ({}, #[])

private def rowsIn (s : State) : Pane → Nat
  | .artists => s.artists.size + 1
  | .albums => s.albums.size + 1
  | p => (tableOf s p).2.size

private def toggle (p : Pane) (i : Nat) : M Unit := do
  let (t, rows) := tableOf (← get) p
  if let some r := rows[i]? then t.tick r (!(← t.ticked r))

private def pick (p : Pane) (i : Nat) : M Unit := do
  choose p i
  modify ({ · with pane := p, field := none })
  match p with
  | .artists =>
    choose .albums 0
    choose .songs 0
    scrollTo .albums 0
    scrollTo .songs 0
    filter
  | .albums =>
    choose .songs 0
    scrollTo .songs 0
    filter
  | .shows =>
    choose .episodes 0
    scrollTo .episodes 0
    loadEpisodes
  | _ => pure ()

/-- What follows from a changed or confirmed text. -/
private def edited (f : Field) : M Unit := do
  if f == .search then
    for p in [Pane.artists, .albums, .songs] do
      choose p 0
      scrollTo p 0
    filter

private def confirm (f : Field) : M Unit := do
  let s ← get
  let t := Text.clean (s.text f)
  match f with
  | .find => lookUp (again := true)
  | .music =>
    Config.set "music" t
    startJob ["scan"]
  | .key => Config.set "lastfm_key" t
  | .secret => Config.set "lastfm_secret" t
  | .search => pure ()

private def setText (f : Field) (t : String) : M Unit := do
  modify fun s => { s with fields := s.fields.set! f.toNat t }
  edited f

private def slide (y : Int) : M Unit := do
  if let some (p, track, total) := (← get).sliding then
    let part := track.h * track.h / max total 1
    scrollTo p ((y - track.y - part / 2) * total / max track.h 1)

private def act (a : Action) : M Unit := do
  let s ← get
  if s.sure then modify ({ · with sure := false, status := "" })
  match a with
  | .go view =>
    modify ({ · with view, field := if view == .find then some .find else none, pane := match view with
      | .music => .songs | .podcasts => .episodes | .find => .results | _ => .device })
    if view == .find then lookUp
  | .focus f => modify ({ · with field := some f })
  | .clear f =>
    setText f ""
    if f == .find then lookUp
  | .row p i => pick p i
  | .tick p i => toggle p i
  | .tickAll p =>
    let (t, rows) := tableOf s p
    let all := (← t.tickedRows).foldl (fun h r => h.insert r) ({} : Std.HashSet UInt32)
    let on := !rows.all all.contains
    for r in rows do if all.contains r != on then t.tick r on
  | .bar p track total =>
    modify ({ · with sliding := some (p, track, total) })
    slide s.mouse.2
  | .job args => startJob args
  | .cancel => if let some (child, _) := s.job then
      child.kill
      discard child.wait
      Sys.report "e" "Stopped"
      reload
      modify ({ · with job := none, status := "Stopped", failed := false, listed := none, lookLater := false })
  | .subscribe i => startJob ["subscribe", toString i]
  | .unsubscribe => if let some r := s.shows.rows[s.at_ .shows]? then
      choose .shows 0
      startJob ["unsubscribe", s.shows.field r Podcast.ID]
  | .older => if let some r := s.shows.rows[s.at_ .shows]? then startJob ["older", s.shows.field r Podcast.ID]
  | .source source =>
    modify ({ · with source })
    lookUp
  | .lookUp => lookUp (again := true)
  | .removeCopies =>
    if s.sure then startJob ["dedup"] else
      modify ({ · with sure := true, failed := false
                       status := s!"This deletes {Text.bytesText s.copies.2} from the iPod. One of each song stays" })
  | .saveMusic => confirm .music
  | .connect =>
    confirm .key
    confirm .secret
    startJob ["lastfm-begin"]
  | .finishConnect => startJob ["lastfm-finish"]
  | .disconnect => for n in ["lastfm_session", "lastfm_user", "lastfm_token"] do Config.set n ""
  | .clock on => Config.set "clock" (if on then "1" else "")
  | .drag => s.window.drag
  | .close => modify ({ · with over := true })

/-- Moves the choice in the current list and keeps it in sight. -/
private def step (by_ : Int) : M Unit := do
  let s ← get
  let n := rowsIn s s.pane
  if n == 0 then return
  let i := (max 0 (min ((s.at_ s.pane : Int) + by_) (n - 1))).toNat
  pick s.pane i
  let top := s.offset.getD s.pane.toNat 0
  let h := s.heights.getD s.pane.toNat 100
  if i * rowH < top then scrollTo s.pane (i * rowH) else if (i + 1) * rowH > top + h then scrollTo s.pane ((i + 1) * rowH - h)

private def onKey (c : Char) (ctrl shift : Bool) : M Unit := do
  let s ← get
  if ctrl then
    match Text.lower c with
    | 'f' => modify ({ · with view := .music, field := some .search })
    | 'q' | 'w' => modify ({ · with over := true })
    | 'c' => if let some f := s.field then s.window.copy (s.text f)
    | 'x' => if let some f := s.field then do s.window.copy (s.text f); setText f ""
    | 'u' => if let some f := s.field then setText f ""
    | 'v' => if let some f := s.field then setText f (s.text f ++ Text.clean (← s.window.paste))
    | _ => pure ()
  else if let some f := s.field then
    if c == Key.back then setText f (String.ofList (s.text f).toList.dropLast)
    else if c == '\n' then
      confirm f
      if f != .find then modify ({ · with field := none })
    else if c == Key.escape then
      if f == .search then setText f ""
      modify ({ · with field := none })
    else if c == '\t' then
      if f == .key then modify ({ · with field := some .secret }) else modify ({ · with field := none })
    else if c.toNat ≥ 32 && !(0xE000 ≤ c.toNat && c.toNat < 0xF900) && c != Key.delete then setText f ((s.text f).push c)
  else
    let page := s.heights.getD s.pane.toNat 100 / rowH - 1
    if c == Key.up then step (-1) else if c == Key.down then step 1
    else if c == Key.pageUp then step (-page) else if c == Key.pageDown then step page
    else if c == Key.home then step (-1000000) else if c == Key.end then step 1000000
    else if c == ' ' && (s.pane == .songs || s.pane == .episodes) then toggle s.pane (s.at_ s.pane)
    else if c == '\n' && s.pane == .results then startJob ["subscribe", toString (s.at_ .results)]
    else if c == '\t' && shift then step 0

/-! ### Looks -/

private def count (n : Nat) (one : String) : String := if n == 1 then s!"1 {one}" else s!"{n} {one}s"

private def white : Color := 0xffffff
private def ink : Color := 0x222222
private def soft : Color := 0x777777
private def lines : Color := 0xb8b8b8
private def stripe : Color := 0xf1f5fa
private def blue : Color := 0x3b7fd9

abbrev P := D Action

private def button (r : Rect) (label : String) (a : Option Action) : P Unit := do
  fill r 0x9a9a9a 5
  if a.isSome then shade (r.inset 1) 0xfdfdfd 0xdedede 4 else fill (r.inset 1) 0xe4e4e4 4
  discard (text (r.inset 4) label (if a.isSome then ink else 0xa0a0a0) (side := .center))
  if let some a := a then spot r a

private def input (s : State) (f : Field) (r : Rect) (hint : String) (hide := false) : P Unit := do
  let on := s.field == some f
  fill r (if on then blue else 0x9a9a9a) 5
  fill (r.inset 1) white 4
  spot r (.focus f)
  let t := s.text f
  let shown := if hide then "".pushn '•' t.length else t
  let room : Rect := ⟨r.x + 8, r.y, r.w - 30, r.h⟩
  clipped room do
    if t == "" && !on then discard (text room hint 0x9a9a9a)
    else
      -- The end matters while typing, the beginning otherwise.
      let w ← Font.width false 12 shown
      let start := if on && w > Float.ofInt (room.w - 2) then room.x + room.w - 2 - w.ceil.toInt64.toInt else room.x
      let stop ← text ⟨start, r.y, 100000, r.h⟩ shown ink
      if on then fill ⟨stop + 1, r.y + 5, 1, r.h - 10⟩ ink
  if t != "" then
    discard (text ⟨r.x + r.w - 20, r.y, 14, r.h⟩ "×" soft 14 (side := .center))
    spot ⟨r.x + r.w - 22, r.y, 22, r.h⟩ (.clear f)

private def tickBox (x y : Int) (on : Bool) (a : Action) : P Unit := do
  let r : Rect := ⟨x + 5, y + 4, 12, 12⟩
  fill r (if on then blue else 0x9a9a9a) 3
  if on then discard (text ⟨x + 5, y + 3, 13, 13⟩ "✓" white 11 (bold := true) (side := .center)) else fill (r.inset 1) white 2
  spot ⟨x, y, 22, rowH⟩ a

/-- A list: `draw i row colour` fills in one line. It has `n` rows, of which `draw` fills in those that can be seen.
With a table, it is told which are ticked. -/
private def pane (s : State) (p : Pane) (r : Rect) (n : Nat) (draw : Nat → Rect → Color → Bool → P Unit)
    (ticks : Option (Table × Array UInt32) := none) : P Unit := do
  fill r white
  let total := n * rowH
  let top := max 0 (min (s.offset.getD p.toNat 0) (total - r.h))
  let w := if total > r.h then r.w - 11 else r.w
  clipped r do
    let first := (top / rowH).toNat
    let last := min n (first + (r.h / rowH).toNat + 2)
    let marks ← match ticks with | some (t, rows) => t.marks (rows.extract first last) | none => pure #[]
    for i in [first:last] do
      let line : Rect := ⟨r.x, r.y + i * rowH - top, w, rowH⟩
      let mine := s.at_ p == i
      if mine then (if s.pane == p then shade line 0x5b9bea 0x2f6fc9 else fill line 0xd0d6de) else if i % 2 == 1 then fill line stripe
      spot line (.row p i)
      draw i line (if mine && s.pane == p then white else ink) (marks.getD (i - first) false)
    if total > r.h then
      let track : Rect := ⟨r.x + r.w - 11, r.y, 11, r.h⟩
      let size := max 24 (r.h * r.h / total)
      fill track 0xf4f4f4
      fill ⟨track.x + 2, r.y + 1 + top * (r.h - size - 2) / (total - r.h), 7, size⟩ 0xa9a9a9 3
      spot track (.bar p track total)

private def heading (r : Rect) (columns : List (String × Rect)) (all : Option Pane) : P Unit := do
  shade r 0xfafafa 0xdcdcdc
  fill ⟨r.x, r.y + r.h - 1, r.w, 1⟩ lines
  for (name, c) in columns do
    discard (text ⟨c.x + 6, r.y, c.w - 8, r.h - 1⟩ name ink 11 (bold := true))
    if c.x > r.x + 30 then fill ⟨c.x, r.y + 3, 1, r.h - 7⟩ lines
  if let some p := all then
    discard (text ⟨r.x + 4, r.y, 16, r.h - 1⟩ "✓" soft 11 (side := .center))
    spot ⟨r.x, r.y, 24, r.h⟩ (.tickAll p)

private def cell (line c : Rect) (t : String) (color : Color) (side : Side := .left) : P Unit :=
  discard (text ⟨c.x + 6, line.y, c.w - 12, line.h⟩ t color (side := side))

/-- Shares a width between columns: fixed sizes, or parts of what remains when negative. -/
private def columns (r : Rect) (sizes : List Int) : List Rect :=
  let rest := r.w - (sizes.filter (· > 0)).foldl (· + ·) 0
  let parts := -(sizes.filter (· < 0)).foldl (· + ·) 0
  (sizes.foldl (init := (r.x, [])) fun (x, l) n => let w := if n > 0 then n else rest * -n / max parts 1; (x + w, l ++ [⟨x, r.y, w, r.h⟩])).2

private def note (r : Rect) (title body : String) : P Unit := do
  fill r white
  discard (text ⟨r.x + 20, r.y + r.h / 2 - 30, r.w - 40, 26⟩ title soft 17 (bold := true) (side := .center))
  discard (text ⟨r.x + 20, r.y + r.h / 2, r.w - 40, 20⟩ body soft (side := .center))

private def idle (s : State) (a : Action) : Option Action := if s.job.isNone then some a else none

private def music (s : State) (r : Rect) : P Unit := do
  if s.library.data.isEmpty then
    note r "No music yet" "Choose your music folder in Settings, or put songs in the usual one and scan it"
    button ⟨r.x + r.w / 2 - 60, r.y + r.h / 2 + 30, 120, 24⟩ "Scan" (idle s (.job ["scan"]))
    return
  let browser := max 120 (r.h * 3 / 10)
  let half := r.w / 2
  heading ⟨r.x, r.y, half, 20⟩ [("Artist", ⟨r.x, r.y, half, 20⟩)] none
  heading ⟨r.x + half, r.y, r.w - half, 20⟩ [("Album", ⟨r.x + half, r.y, r.w - half, 20⟩)] none
  let named (names : Array String) (all : String) (i : Nat) (line : Rect) (c : Color) (_ : Bool) : P Unit :=
    cell line line (match i with | 0 => s!"All ({count names.size all})" | i + 1 => let n := names.getD i ""; if n == "" then "Unknown" else n) c
  pane s .artists ⟨r.x, r.y + 20, half, browser - 20⟩ (s.artists.size + 1) (named s.artists "artist")
  pane s .albums ⟨r.x + half + 1, r.y + 20, r.w - half - 1, browser - 20⟩ (s.albums.size + 1) (named s.albums "album")
  fill ⟨r.x + half, r.y, 1, browser⟩ lines
  fill ⟨r.x, r.y + browser - 1, r.w, 1⟩ lines
  let head : Rect := ⟨r.x, r.y + browser, r.w, 20⟩
  let list : Rect := ⟨r.x, head.y + 20, r.w, r.h - browser - 20⟩
  match columns ⟨r.x, r.y, r.w - 11, r.h⟩ [24, -5, 56, -4, -4, -2] with
  | [_, title, time, artist, album, genre] =>
    heading head [("Title", title), ("Time", time), ("Artist", artist), ("Album", album), ("Genre", genre)] (some .songs)
    pane s .songs list s.songs.size (ticks := some (s.library, s.songs)) fun i line c on => do
      let row := s.songs[i]!
      let f := s.library.field row
      tickBox line.x line.y on (.tick .songs i)
      cell line title (f Library.TITLE) c
      cell line time (Text.timeText (s.library.number row Library.MS / 1000)) c .right
      cell line artist (f Library.ARTIST) c
      cell line album (f Library.ALBUM) c
      cell line genre (f Library.GENRE) c
  | _ => pure ()

private def podcasts (s : State) (r : Rect) : P Unit := do
  let rows := s.shows.rows
  if rows.isEmpty then
    note r "No podcasts yet" ("Look for shows from " ++ ", ".intercalate (Podcast.sources.map (·.name)))
    button ⟨r.x + r.w / 2 - 70, r.y + r.h / 2 + 30, 140, 24⟩ "Find podcasts" (some (.go .find))
    return
  let left := max 180 (r.w * 3 / 10)
  let bar := 36
  heading ⟨r.x, r.y, left, 20⟩ [("Podcast", ⟨r.x, r.y, left, 20⟩)] none
  pane s .shows ⟨r.x, r.y + 20, left, r.h - 20 - bar⟩ rows.size (ticks := some (s.shows, rows)) fun i line c on => do
    tickBox line.x line.y on (.tick .shows i)
    cell line ⟨line.x + 18, line.y, line.w - 18, line.h⟩ (s.shows.field rows[i]! Podcast.SHOW) c
  let right : Rect := ⟨r.x + left + 1, r.y, r.w - left - 1, r.h - bar⟩
  fill ⟨r.x + left, r.y, 1, r.h - bar⟩ lines
  match columns ⟨right.x, right.y, right.w - 11, right.h⟩ [24, -5, 80, 90] with
  | [_, title, time, date] =>
    heading ⟨right.x, r.y, right.w, 20⟩ [("Episode", title), ("Time", time), ("Published", date)] (some .episodes)
    let eps := s.episodes.rows
    pane s .episodes ⟨right.x, r.y + 20, right.w, right.h - 20⟩ eps.size (ticks := some (s.episodes, eps)) fun i line c on => do
      let row := eps[i]!
      tickBox line.x line.y on (.tick .episodes i)
      cell line title (s.episodes.field row Podcast.TITLE) c
      let secs := s.episodes.number row Podcast.SECS
      cell line time (if secs == 0 then "" else Text.timeText secs) c .right
      cell line date (Text.dateText (s.episodes.number row Podcast.DATE)) c
  | _ => pure ()
  let y := r.y + r.h - bar
  shade ⟨r.x, y, r.w, bar⟩ 0xf4f4f4 0xe4e4e4
  fill ⟨r.x, y, r.w, 1⟩ lines
  button ⟨r.x + 8, y + 6, 100, 24⟩ "Refresh" (idle s (.job ["refresh"]))
  button ⟨r.x + 114, y + 6, 100, 24⟩ "Unsubscribe" (idle s .unsubscribe)
  let more := (rows[s.at_ .shows]?.bind fun row => (Podcast.sourceOf (s.shows.field row Podcast.SOURCE) (s.shows.field row Podcast.FEED)).bind (·.older)).isSome
  if more then button ⟨r.x + 220, y + 6, 120, 24⟩ "Older episodes" (idle s .older)

private def find (s : State) (r : Rect) : P Unit := do
  shade ⟨r.x, r.y, r.w, 72⟩ 0xf4f4f4 0xe4e4e4
  input s .find ⟨r.x + 12, r.y + 10, r.w - 124, 24⟩ "Search, or paste the address of a podcast"
  button ⟨r.x + r.w - 104, r.y + 10, 92, 24⟩ "Search" (idle s .lookUp)
  let mut x := r.x + 12
  for h : i in [0:sources.size] do
    let w := (← Font.width false 12 sources[i]).ceil.toInt64.toInt + 20
    if i == s.source then fill ⟨x, r.y + 42, w, 22⟩ blue 11
    discard (text ⟨x, r.y + 42, w, 22⟩ sources[i] (if i == s.source then white else ink) (side := .center))
    spot ⟨x, r.y + 42, w, 22⟩ (.source i)
    x := x + w + 4
  let list : Rect := ⟨r.x, r.y + 72, r.w, r.h - 72⟩
  let rows := s.results.rows
  if rows.isEmpty then
    note list "Find podcasts" (if s.job.isSome then "One moment" else "No shows to list here. Search for one above")
    return
  let followed := s.shows.rows.map (s.shows.field · Podcast.ID)
  match columns ⟨r.x, r.y, r.w - 11, r.h⟩ [-5, -3, 110, 96] with
  | [title, author, source, follow] =>
    heading ⟨r.x, list.y, r.w, 20⟩ [("Podcast", title), ("By", author), ("Catalogue", source), ("", follow)] none
    pane s .results ⟨r.x, list.y + 20, r.w, list.h - 20⟩ rows.size fun i line c _ => do
      let f := s.results.field rows[i]!
      cell line title (f Podcast.SHOW) c
      cell line author (f Podcast.AUTHOR) c
      cell line source (f Podcast.SOURCE) c
      if followed.contains (f Podcast.ID) then cell line follow "Following" (if c == white then white else soft)
      else button ⟨follow.x + 4, line.y + 1, 84, 18⟩ "Subscribe" (idle s (.subscribe i))
  | _ => pure ()

private def ipod (s : State) (r : Rect) : P Unit := do
  let (free, total) := s.space
  shade ⟨r.x, r.y, r.w, 84⟩ 0xf8f8f8 0xe6e6e6
  discard (text ⟨r.x + 16, r.y + 8, r.w - (if s.copies.1 > 0 then 410 else 260), 26⟩ s.ipodName ink 17 (bold := true))
  if s.copies.1 > 0 then
    let label := if s.sure then "Yes, delete them" else if s.copies.1 == 1 then "Remove 1 copy" else s!"Remove {s.copies.1} copies"
    button ⟨r.x + r.w - 384, r.y + 10, 160, 24⟩ label (idle s .removeCopies)
  button ⟨r.x + r.w - 212, r.y + 10, 96, 24⟩ "Sync" (idle s (.job ["sync"]))
  button ⟨r.x + r.w - 108, r.y + 10, 96, 24⟩ "Eject" (idle s (.job ["eject"]))
  let bar : Rect := ⟨r.x + 16, r.y + 42, r.w - 32, 14⟩
  fill bar 0xc4c4c4 5
  if total > 0 then shade ⟨bar.x, bar.y, max 10 (bar.w * (total - free) / total), bar.h⟩ 0x7db3f2 0x3b7fd9 5
  discard (text ⟨bar.x, bar.y + 16, bar.w, 20⟩ s!"{Text.bytesText (total - free)} used, {Text.bytesText free} free" soft 11)
  match columns ⟨r.x, r.y, r.w - 11, r.h⟩ [-5, 56, -4, -4, 80] with
  | [title, time, artist, album, size] =>
    heading ⟨r.x, r.y + 84, r.w, 20⟩ [("Title", title), ("Time", time), ("Artist", artist), ("Album", album), ("Size", size)] none
    let rows := s.device.rows
    pane s .device ⟨r.x, r.y + 104, r.w, r.h - 104⟩ rows.size fun i line c _ => do
      let row := rows[i]!
      let f := s.device.field row
      cell line title (f 2) c
      cell line time (Text.timeText (s.device.number row 5 / 1000)) c .right
      cell line artist (f 3) c
      cell line album (f 4) c
      cell line size (Text.bytesText (s.device.number row 6)) c .right
  | _ => pure ()

private def settings (s : State) (r : Rect) : P Unit := do
  fill r 0xf6f6f6
  let x := r.x + 24
  let w := min (r.w - 48) 560
  let label (y : Int) (t : String) (bold := false) : P Unit := discard (text ⟨x, y, w, 20⟩ t (if bold then ink else soft) (if bold then 14 else 12) (bold := bold))
  label (r.y + 18) "Music folder" true
  input s .music ⟨x, r.y + 44, w - 100, 24⟩ "Folder"
  button ⟨x + w - 92, r.y + 44, 92, 24⟩ "Scan" (idle s .saveMusic)
  label (r.y + 72) "Songs that are new to the library are ticked and will be copied by the next sync."
  let user ← Config.get "lastfm_user"
  label (r.y + 116) "Last.fm" true
  if (← Lastfm.connected) then
    label (r.y + 142) s!"Connected as {user}. What you play on the iPod is scrobbled by the next sync."
    button ⟨x, r.y + 170, 110, 24⟩ "Disconnect" (idle s .disconnect)
  else
    label (r.y + 140) "Get a key and secret of your own at last.fm/api/account/create"
    input s .key ⟨x, r.y + 166, w, 24⟩ "API key"
    input s .secret ⟨x, r.y + 196, w, 24⟩ "Shared secret" (hide := true)
    button ⟨x, r.y + 230, 110, 24⟩ "Connect" (idle s .connect)
    let waiting := (← Config.get "lastfm_token") != ""
    button ⟨x + 118, r.y + 230, 110, 24⟩ "Finish" (if waiting then idle s .finishConnect else none)
  let clock := (← Config.get "clock") == "1"
  label (r.y + 280) "Clock" true
  tickBox (x - 5) (r.y + 304) clock (.clock !clock)
  discard (text ⟨x + 20, r.y + 304, w - 20, 20⟩ "Set the iPod's clock when syncing" ink)
  spot ⟨x + 17, r.y + 304, 220, 20⟩ (.clock !clock)
  label (r.y + 326) "Every sync will ask for your password, as Linux lets only administrators do this."

private def toolbar (s : State) (w : Int) (framed : Bool) : P Unit := do
  let r : Rect := ⟨0, 0, w, 54⟩
  shade r 0xf2f2f2 0xc9c9c9
  fill ⟨0, 53, w, 1⟩ 0x8e8e8e
  spot r .drag
  button ⟨12, 14, 84, 26⟩ "Sync" (if s.ipod.isSome then idle s (.job ["sync"]) else none)
  button ⟨102, 14, 56, 26⟩ "Scan" (idle s (.job ["scan"]))
  let right := w - if framed then 12 else 44
  input s .search ⟨right - 180, 15, 180, 24⟩ "Search music"
  if !framed then
    discard (text ⟨w - 36, 14, 26, 26⟩ "×" ink 20 (side := .center))
    spot ⟨w - 40, 0, 40, 53⟩ .close
  -- The display.
  let d : Rect := ⟨174, 6, right - 180 - 16 - 174, 42⟩
  fill d 0xa8ab9c 6
  shade (d.inset 1) 0xf7f9e8 0xe6e9d2 5
  if s.job.isSome then
    discard (text ⟨d.x + 12, d.y + 3, d.w - 50, 20⟩ s.status ink 12 (side := .center))
    let bar : Rect := ⟨d.x + 16, d.y + 26, d.w - 56, 8⟩
    fill bar 0xa8ab9c 4
    fill (bar.inset 1) 0xf7f9e8 3
    fill ⟨bar.x + 1, bar.y + 1, max 6 ((bar.w - 2) * s.done / 1000), 6⟩ 0x6b6f5c 3
    discard (text ⟨d.x + d.w - 30, d.y + 10, 20, 20⟩ "×" soft 16 (side := .center))
    spot ⟨d.x + d.w - 36, d.y, 36, d.h⟩ .cancel
  else if s.status != "" then discard (text (d.inset 10) s.status (if s.failed then 0xa03020 else ink) (side := .center))
  else discard (text (d.inset 10) "ytunes" 0x8a8d7c 15 (bold := true) (side := .center))

private def sidebar (s : State) (r : Rect) : P Unit := do
  fill r 0xe3e8ef
  fill ⟨r.x + r.w - 1, r.y, 1, r.h⟩ lines
  let title (y : Int) (t : String) : P Unit := discard (text ⟨r.x + 12, y, r.w - 20, 18⟩ t 0x6f7a88 10 (bold := true))
  let item (y : Int) (t : String) (v : View) : P Unit := do
    let line : Rect := ⟨r.x, y, r.w - 1, 24⟩
    if s.view == v then shade line 0x7da9de 0x4a7fc4
    discard (text ⟨r.x + 22, y, r.w - 30, 24⟩ t (if s.view == v then white else ink) (bold := s.view == v))
    spot line (.go v)
  title (r.y + 10) "LIBRARY"
  item (r.y + 30) "Music" .music
  item (r.y + 54) "Podcasts" .podcasts
  item (r.y + 78) "Find podcasts" .find
  title (r.y + 116) "DEVICES"
  if s.ipod.isSome then item (r.y + 136) (if s.ipodName == "" then "iPod" else s.ipodName) .ipod
  else if s.loose then
    discard (text ⟨r.x + 22, r.y + 136, r.w - 86, 24⟩ "iPod" 0x8a94a0)
    button ⟨r.x + r.w - 62, r.y + 138, 54, 20⟩ "Open" (idle s (.job ["mount"]))
  else discard (text ⟨r.x + 22, r.y + 136, r.w - 30, 24⟩ "No iPod" 0x8a94a0)
  item (r.y + r.h - 34) "Settings" .settings

private def summary (s : State) : String :=
  match s.view with
  | .music =>
    s!"{count s.songs.size "song"}, {Text.timeText (s.total.1 / 1000)}, {Text.bytesText s.total.2}"
  | .podcasts => if s.shows.rows.isEmpty then "" else s!"{count s.shows.rows.size "podcast"}, {count s.episodes.rows.size "episode"} in this one"
  | .find => if s.results.rows.isEmpty then "" else s!"{count s.results.rows.size "podcast"}"
  | .ipod => s!"{count s.device.rows.size "item"}"
  | .settings => ""

private def draw : M Unit := do
  let s ← get
  let (w, h) ← s.window.size
  let scale ← s.window.scale
  let framed ← s.window.framed
  let W : Int := w
  let H : Int := h
  let body : Rect := ⟨170, 54, W - 170, H - 54 - 22⟩
  let picture : P Unit := do
    toolbar s W framed
    sidebar s ⟨0, 54, 170, H - 54 - 22⟩
    clipped body (match s.view with
      | .music => music s body
      | .podcasts => podcasts s body
      | .find => find s body
      | .ipod => ipod s body
      | .settings => settings s body)
    let foot : Rect := ⟨0, H - 22, W, 22⟩
    shade foot 0xe6e6e6 0xcfcfcf
    fill ⟨0, H - 22, W, 1⟩ 0x9a9a9a
    discard (text foot (summary s) ink 11 (side := .center))
  let (_, scene) ← picture.run { scale, clip := ⟨0, 0, W, H⟩ }
  -- Remember how tall lists are, and do not let them scroll past their ends.
  let tall (p : Pane) : Int := ((scene.spots.find? fun (_, a) => match a with | .bar q .. => p == q | _ => false).map (·.1.h)).getD 100000
  let mut offset := s.offset
  let mut heights := s.heights
  for p in [Pane.artists, .albums, .songs, .shows, .episodes, .results, .device] do
    let t := tall p
    heights := heights.set! p.toNat t
    offset := offset.modify p.toNat fun o => max 0 (min o (rowsIn s p * rowH - t))
  modify ({ · with spots := scene.spots, heights, offset, dirty := false })
  let width := (w * scale + 60) / 120
  s.window.show_ fun y rows => return paint scene.items width y rows

private def paneAt (s : State) (x y : Int) : Option Pane :=
  (s.spots.findRev? fun (r, a) => r.has x y && match a with | .row .. | .bar .. => true | _ => false).bind fun (_, a) =>
    match a with | .row p _ | .bar p .. => some p | _ => none

private def onEvent : Event → M Unit
  | .close => modify ({ · with over := true })
  | .redraw => pure ()
  | .volumes => lookForIpod
  | .key c ctrl shift => onKey c ctrl shift
  | .move x y => do
    modify ({ · with mouse := (x, y) })
    slide y
  | .release => modify ({ · with sliding := none })
  | .scroll x y n => do
    if let some p := paneAt (← get) x y then scrollTo p ((← get).offset.getD p.toNat 0 + n)
  | .press x y => do
    modify ({ · with mouse := (x, y) })
    match (← get).spots.findRev? fun (r, _) => r.has x y with
    | some (_, a) => act a
    | none => pure ()

private partial def loop : M Unit := do
  let s ← get
  if s.over then
    -- A sync that is cut off picks up where it stopped the next time.
    if let some (child, _) := s.job then child.kill
    return
  if s.dirty && (← s.window.ready) then draw
  let events ← s.window.wait (if s.job.isSome then some 200 else none)
  for e in events do
    -- Moving the pointer changes nothing unless something is held.
    let still := (← get).sliding.isNone
    let quiet := match e with | .move .. => still | _ => false
    try onEvent e catch err => modify ({ · with status := s!"{err}", failed := true })
    unless quiet do modify ({ · with dirty := true })
  checkJob
  loop

def main : IO UInt32 := do
  try
    let empty : Table := {}
    let window ← openWindow "ytunes"
    let fields := #["", "", ← Config.musicDir, ← Config.get "lastfm_key", ← Config.get "lastfm_secret"]
    let state ← IO.mkRef ({ window, library := empty, shows := empty, episodes := empty, results := empty, device := empty, fields } : State)
    let run : M Unit := do
      reload
      lookForIpod
      loop
    ReaderT.run run state
    return 0
  catch e =>
    IO.eprintln s!"{e}"
    return 1

end App
