import Kobold.Catalogue

/-!
The catalogue as a page for the reader's own browser. Only this device can reach it, and only the page
itself can press its buttons: other pages do not know the secret that is in each of them.
-/

namespace Server

open Catalogue
open Entities (escape)

def port : UInt16 := 8437

/-- Whether an address that a browser says it visits is the one here. Kobo's browser leaves out the port. A page
elsewhere could have its own name lead to this device, but then the browser says that name. -/
def isHere (host : String) : Bool := ["127.0.0.1", "localhost"].any fun name => host == name || host == s!"{name}:{port}"

/-- Without visitors for this many seconds, the program ends. -/
private def idle : Nat := 900

private def perPage : Nat := 6

/-! ### Work in the background -/

structure Work where
  /-- Paths that wait, and how many there were at first. -/
  queue : List String := []
  total : Nat := 0
  running : Bool := false
  /-- What was not possible, by path. -/
  errors : List (String × String) := []
  /-- Whether there are new books that Kobo has not listed yet. -/
  fresh : Bool := false

structure State where
  root : String
  secret : String
  work : IO.Ref Work
  /-- The list as it was, and when. -/
  books : IO.Ref (Option (Nat × Array Book))
  /-- How many connections are open. -/
  visitors : IO.Ref Nat

/-- On a reader, what happened the last time is next to the program. -/
private def log (root : String) : System.FilePath := s!"{root}/.adds/kobold/log"

def newLog (root : String) : IO Unit := do
  try IO.FS.writeFile (log root) "" catch _ => pure ()

/-- Says what happened, if there is a log. It is closed after each line, so that it never keeps the disk busy. -/
def say (root message : String) : IO Unit := do
  try
    if ← (log root).pathExists then
      let file ← IO.FS.Handle.mk (log root) .append
      file.putStrLn s!"{← IO.monoMsNow} {message}"
  catch _ => pure ()

private def books (s : State) : IO (Array Book) := do
  let now ← IO.monoMsNow
  if let some (at_, found) ← s.books.get then if now < at_ + 30000 then return found
  let found ← list s.root
  s.books.set (some (now, found))
  return found

private partial def work (s : State) : IO Unit := do
  let next ← s.work.modifyGet fun w => match w.queue with
    | [] => (none, { w with running := false, total := 0 })
    | path :: queue => (some path, { w with queue })
  let some path := next | return
  let error ← try
      discard (Catalogue.convert s.root path)
      pure none
    catch e => pure (some (toString e))
  s.work.modify fun w =>
    let errors := w.errors.filter (·.1 != path)
    match error with
    | none => { w with errors, fresh := true }
    | some e => { w with errors := (path, e) :: errors }
  s.books.set none
  work s

private def enqueue (s : State) (paths : List String) : IO Unit := do
  let begin ← s.work.modifyGet fun w =>
    let new := paths.filter fun p => !w.queue.contains p
    (!w.running && !new.isEmpty, { w with queue := w.queue ++ new, total := w.total + new.length, running := w.running || !new.isEmpty })
  if begin then discard (IO.asTask (work s) .dedicated)
  -- Most are done before the page is back, which saves the screen a flash.
  for _ in [0:40] do
    if !(← s.work.get).running then break
    IO.sleep 100

/-! ### The page -/

private def css : String := "body{font-family:sans-serif;margin:0;padding:14px;color:#000;background:#fff}" ++
  "h1{font-size:1.5em;margin:0 0 8px}p{margin:8px 0}table{width:100%;border-collapse:collapse}" ++
  "td{border-top:1px solid #000;padding:10px 0;vertical-align:middle}td.c{width:74px}td.c img{width:62px;max-height:94px;display:block}" ++
  "td.b{width:140px;text-align:right}b{font-size:1.1em}form{display:inline;margin:0}" ++
  "button{font-size:1em;font-weight:bold;padding:12px 10px;min-width:130px;border:2px solid #000;background:#fff;color:#000;margin:3px 0}" ++
  "button.k{background:#000;color:#fff}.n{border:2px solid #000;padding:10px}.p{text-align:center;padding:12px 0}.p a{padding:12px 24px;color:#000;font-weight:bold}"

private def button (s : State) (page : Nat) (action key label : String) (strong := false) : String :=
  s!"<form method=\"post\" action=\"/{action}\"><input type=\"hidden\" name=\"secret\" value=\"{s.secret}\"/><input type=\"hidden\" name=\"page\" value=\"{page}\"/>" ++
  s!"<input type=\"hidden\" name=\"key\" value=\"{key}\"/><button type=\"submit\"{if strong then " class=\"k\"" else ""}>{label}</button></form>"

private def row (s : State) (w : Work) (page : Nat) (b : Book) : String :=
  let error := w.errors.lookup b.path
  let note := match b.status, error with
    | _, some e => s!"<br/><i>{escape e}</i>"
    | .impossible e, _ => s!"<br/><i>{escape e}</i>"
    | .converted, _ => "<br/><i>Converted" ++ (if isAway b.path then ", original put away" else "") ++ "</i>"
    | .waiting, _ => ""
  let action := if w.queue.contains b.path then "Waiting…" else match b.status with
    | .waiting => button s page "convert" b.key "Convert" true
    | .converted => if isAway b.path then button s page "back" b.key "Bring back" else button s page "away" b.key "Put original away"
    | .impossible _ => ""
  let picture := if b.cover.isSome then s!"<img src=\"/cover/{b.key}\" alt=\"\"/>" else ""
  s!"<tr><td class=\"c\">{picture}</td><td><b>{escape b.title}</b><br/>{escape b.author}{note}</td><td class=\"b\">{action}</td></tr>"

/-- Whether a book is one of all that can be converted at once. Some PDFs are best as they are, so each has to be chosen. -/
private def wanted (b : Book) : Bool := b.status == .waiting && !isPdf b.path

private def html (s : State) (page : Nat) (message : Option String := none) : IO String := do
  let all ← books s
  let w ← s.work.get
  let pages := max 1 ((all.size + perPage - 1) / perPage)
  let page := min (max page 1) pages
  let shown := all.extract ((page - 1) * perPage) (page * perPage)
  let waiting := (all.filter wanted).size
  let top := if w.running then s!"<p class=\"n\">Converting book {w.total - w.queue.length} of {w.total}…</p>"
    else if w.fresh then "<p class=\"n\">Done. To see new books among your others, close this page and choose <b>Add converted books</b> in the menu.</p>"
    else ""
  let said := match message with | some m => s!"<p class=\"n\">{escape m}</p>" | none => ""
  let every := if waiting > 1 && !w.running then s!"<p>{button s page "all" "" s!"Convert all {waiting}" true}</p>" else ""
  let list := if all.isEmpty then "<p>There are no MOBI, AZW, AZW3, PRC or PDF books here. Copy some to the reader over USB.</p>"
    else s!"<table>{String.join (shown.toList.map (row s w page))}</table>"
  let move := if pages == 1 then "" else
    s!"<div class=\"p\">{if page > 1 then s!"<a href=\"/?page={page - 1}\">◀</a>" else ""} {page} / {pages} {if page < pages then s!"<a href=\"/?page={page + 1}\">▶</a>" else ""}</div>"
  return "<!DOCTYPE html><html><head><meta charset=\"utf-8\"/><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"/>" ++
    (if w.running then s!"<meta http-equiv=\"refresh\" content=\"4;url=/?page={page}\"/>" else "") ++
    s!"<title>Convert books</title><style>{css}</style></head><body><h1>Convert books</h1>{said}{top}{every}{list}{move}</body></html>"

/-! ### HTTP -/

private structure Request where
  method : String
  path : String
  host : String
  /-- From the address and from the form. -/
  fields : List (String × String)

private def fields (s : String) : List (String × String) :=
  (s.splitOn "&").filterMap fun f => match f.splitOn "=" with | [k, v] => some (k, v) | _ => none

private def read? (f : Os.File) : IO (Option Request) := do
  let mut data := ByteArray.empty
  let mut head := 0
  let mut need := 0
  for _ in [0:200] do
    if head == 0 then
      let stop := data.findText "\r\n\r\n" 0
      if stop < data.size then
        head := stop + 4
        let at_ := data.findText "\r\ncontent-length:" 0
        let digits := if at_ < stop then data.extract (at_ + 17) (data.find 13 (at_ + 17)) else .empty
        need := head + digits.foldl (fun n c => if 48 ≤ c && c ≤ 57 then n * 10 + (c - 48).toNat else n) 0
    if head > 0 && data.size ≥ need || data.size > 16384 || need > 16384 then break
    let some more ← Os.receive f 4096 | return none
    if more.isEmpty then return none
    data := data ++ more
  if head == 0 || data.size < need then return none
  let some text := String.fromUTF8? (data.extract 0 head) | return none
  let lines := text.splitOn "\r\n"
  let method :: target :: _ := (lines.headD "").splitOn " " | return none
  let host := lines.findSome? fun l => if l.toLower.startsWith "host:" then some (l.drop 5).trimAscii.toString else none
  let path :: query := target.splitOn "?" | return none
  let form := (String.fromUTF8? (data.extract head need)).getD ""
  return some { method, path, host := host.getD "", fields := fields form ++ fields (query.headD "") }

private def answer (f : Os.File) (status kind : String) (body : ByteArray) (more : String := "Cache-Control: no-store\r\n") : IO Unit :=
  Os.send f (s!"HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {body.size}\r\nConnection: close\r\n{more}\r\n".toUTF8 ++ body)

private def cover (s : State) (f : Os.File) (b : Book) : IO Unit := do
  if let some (start, size) := b.cover then
    if size ≤ 2 ^ 23 then
      if let some data ← Os.readPart s!"{s.root}/{b.path}" start size then
        let kind := match Mobi.kind? data with | some "png" => "image/png" | some "gif" => "image/gif" | some "bmp" => "image/bmp" | _ => "image/jpeg"
        return ← answer f "200 OK" kind data "Cache-Control: max-age=3600\r\n"
  answer f "404 Not Found" "text/plain" .empty

private def handle (s : State) (f : Os.File) (r : Request) : IO Unit := do
  unless isHere r.host do
    say s.root s!"refused, as it is for {r.host}"
    return ← answer f "403 Forbidden" "text/plain" s!"Open http://127.0.0.1:{port}/ instead.".toUTF8
  let page := ((r.fields.lookup "page").bind (·.toNat?)).getD 1
  let show_ (message : Option String := none) : IO Unit := do
    answer f "200 OK" "text/html; charset=utf-8" (← html s page message).toUTF8
  let book? (key : String) : IO (Option Book) := return (← books s).find? (·.key == key)
  if r.method == "GET" then
    if r.path == "/" then show_
    else if r.path.startsWith "/cover/" then
      match ← book? (r.path.drop 7).toString with
      | some b => cover s f b
      | none => answer f "404 Not Found" "text/plain" .empty
    else answer f "404 Not Found" "text/plain" .empty
  else if r.method == "POST" && r.fields.lookup "secret" == some s.secret then
    let message ← try
        if r.path == "/all" then
          enqueue s ((← books s).toList.filterMap fun b => if wanted b then some b.path else none)
        else
          let some b ← book? ((r.fields.lookup "key").getD "") | fail "This book is not there any more."
          match r.path with
          | "/convert" => enqueue s [b.path]
          | "/away" => if b.status == .converted then move s.root b.path true; s.books.set none
          | "/back" => move s.root b.path false; s.books.set none
          | _ => pure ()
        pure none
      catch e => pure (some (toString e))
    match message with
    | some m => show_ (some m)
    | none => answer f "303 See Other" "text/plain" .empty s!"Location: /?page={page}\r\n"
  else answer f "403 Forbidden" "text/plain" "Go back and load the page again.".toUTF8

/-- One connection. Browsers open some that they say nothing on, so each has a thread and none waits for another. -/
private def visit (s : State) (f : Os.File) : IO Unit := do
  try
    match ← read? f with
    | some r =>
      say s.root s!"{r.method} {r.path} for {r.host}"
      handle s f r
      say s.root s!"answered {r.path}"
    | none => say s.root "a connection without a request"
  catch e => say s.root s!"failed: {e}"
  Os.close f
  s.visitors.modify (· - 1)

private partial def serve (s : State) (listener : Os.File) (last : Nat) : IO Unit := do
  match ← Os.accept listener with
  | some f =>
    if (← s.visitors.get) < 16 then
      s.visitors.modify (· + 1)
      discard (IO.asTask (visit s f) .dedicated)
    else Os.close f
    serve s listener (← IO.monoMsNow)
  | none =>
    if (← s.work.get).running || (← IO.monoMsNow) < last + (idle - 1) * 1000 then
      IO.sleep 200
      serve s listener last

/-- Shows the books below `root` until nobody looks any more. -/
def run (root : String) : IO Unit := do
  let some listener ← Os.listen port idle | fail s!"Port {port} is taken."
  let secret := (← IO.getRandomBytes 16).foldl (fun s c => s ++ toString c.toNat) ""
  let s : State := { root, secret, work := ← IO.mkRef {}, books := ← IO.mkRef none, visitors := ← IO.mkRef 0 }
  say root s!"serving {root}"
  serve s listener (← IO.monoMsNow)

end Server
