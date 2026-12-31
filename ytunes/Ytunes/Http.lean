import Ytunes.Sys
import Ytunes.Tls
import Ytunes.Md5

/-! A small HTTP/1.1 client with streaming bodies, its own name lookup, and a cache on disk. -/

namespace Http

private structure Conn where
  socket : File
  tls : Option Tls.Session

private def Conn.send (c : Conn) (b : ByteArray) : IO Unit := match c.tls with
  | some t => t.send (.all b)
  | none => os.send c.socket (.all b)
private def Conn.receive (c : Conn) (n : Nat) : IO ByteArray := match c.tls with
  | some t => return (← t.receive n).1
  | none => return (← os.receive c.socket n).1
private def Conn.close (c : Conn) : IO Unit := do
  if let some t := c.tls then t.free
  os.close c.socket

private def bad {α : Type} (s : String) : IO α := throw (IO.userError s)

/-! ### Names -/

private def at_ (b : ByteArray) (i : Nat) : Nat := if h : i < b.size then b[i].toNat else 0
private def be16 (b : ByteArray) (i : Nat) : Nat := at_ b i * 256 + at_ b (i + 1)

private partial def skipName (b : ByteArray) (i : Nat) : Nat :=
  let l := at_ b i
  if i ≥ b.size || l == 0 then i + 1 else if l ≥ 0xc0 then i + 2 else skipName b (i + l + 1)

private def bytes? (n : Nat) (l : List UInt8) : Option (Vector UInt8 n) := if h : l.length = n then some ⟨l.toArray, by simp [h]⟩ else none

/-- Reads "10.0.0.1", "fe80::1" and "[::1]". -/
def address? (s : String) : Option Address := do
  let s := String.ofList (s.toList.filter fun c => c != '[' && c != ']')
  if s.any (· == ':') then
    let half (t : String) : Option (List UInt8) :=
      if t == "" then some [] else ((t.splitOn ":").mapM Text.parseHex).map (·.flatMap fun n => [(n / 256).toUInt8, n.toUInt8])
    let l ← match s.splitOn "::" with
      | [a] => half a
      | [a, b] => do
        let a ← half a
        let b ← half b
        guard (a.length + b.length < 16)
        some (a ++ List.replicate (16 - a.length - b.length) 0 ++ b)
      | _ => none
    (bytes? 16 l).map .v6
  else
    let l ← (s.splitOn ".").mapM fun p => p.toNat?.filter (· < 256)
    (bytes? 4 (l.map Nat.toUInt8)).map .v4

private def ask (server : Address) (host : String) (v6 : Bool) : IO (List Address) := do
  let id ← IO.getRandomBytes 2
  let mut q := id ++ ⟨#[1, 0, 0, 1, 0, 0, 0, 0, 0, 0]⟩ -- recursion desired, one question
  for l in host.splitOn "." do
    if l == "" then continue
    if l.utf8ByteSize > 63 then return []
    q := q.push l.utf8ByteSize.toUInt8 ++ l.toUTF8
  q := q ++ ⟨#[0, 0, if v6 then 28 else 1, 0, 1]⟩
  for _ in [0:2] do
    try
      let c ← os.dial server 53 true 3
      let b ← try os.send c (.all q); pure (← os.receive c 1500).1 finally os.close c
      if b.size < 12 || b.extract 0 2 != id then continue
      let mut out := []
      let mut p := skipName b 12 + 4
      for _ in [0:be16 b 6] do
        p := skipName b p
        let len := be16 b (p + 8)
        let d := p + 10
        if d + len > b.size then break
        let data := (b.extract d (d + len)).toList
        if be16 b p == 1 then out := out ++ ((bytes? 4 data).map .v4).toList
        if be16 b p == 28 then out := out ++ ((bytes? 16 data).map .v6).toList
        p := d + len
      return out
    catch _ => continue
  return []

private def words (l : String) : List String :=
  ((l.splitOn "#").headD "" |>.map fun c => if c == '\t' then ' ' else c).splitOn " " |>.filter (· != "")

private def resolve (host : String) : IO (List Address) := do
  if let some a := address? host then return [a]
  let table (path : String) := return ((← Sys.readText path).splitOn "\n").map words
  let known := (← table "/etc/hosts").filterMap fun w => if (w.drop 1).contains host then w.head?.bind address? else none
  unless known.isEmpty do return known
  if host == "localhost" then return (address? "127.0.0.1").toList
  let servers := (← table "/etc/resolv.conf").filterMap fun | "nameserver" :: s :: _ => address? s | _ => none
  for s in if servers.isEmpty then (address? "127.0.0.1").toList else servers do
    -- IPv6 is a fallback, tried when there is no IPv4 address or none that answers.
    let found := (← ask s host false) ++ (← ask s host true)
    unless found.isEmpty do return found
  bad s!"Cannot find {host}. Is the network up?"

/-! ### Addresses -/

structure Url where
  tls : Bool
  host : String
  port : Nat
  path : String

def Url.parse (url : String) : IO Url := do
  let no := s!"Not a web address: {url}"
  let scheme :: rest := url.splitOn "://" | bad no
  if rest == [] || (scheme != "http" && scheme != "https") then bad no
  let l := ("://".intercalate rest).toList
  let stop (c : Char) := c == '/' || c == '?' || c == '#'
  let host := ((String.ofList (l.takeWhile (!stop ·))).splitOn "@").getLast?.getD ""
  let path := String.ofList ((l.dropWhile (!stop ·)).takeWhile (· != '#'))
  let tls := scheme == "https"
  let (host, port) := match host.splitOn ":" with
    | [h, p] => (h, Text.number p)
    | _ => (host, if tls then 443 else 80)
  if host == "" then bad no
  return { tls, host, port, path }

def Url.site (u : Url) : String :=
  let usual := u.port == if u.tls then 443 else 80
  u.host ++ if usual then "" else s!":{u.port}"

def join (base to : String) : IO String := do
  if Text.contains to "://" then return to
  let u ← Url.parse base
  let scheme := if u.tls then "https:" else "http:"
  if to.startsWith "//" then return scheme ++ to
  let dir := if to.startsWith "/" then "" else "/".intercalate ((((u.path.splitOn "?").headD "").splitOn "/").dropLast) ++ "/"
  return s!"{scheme}//{u.site}{dir}{to}"

/-- Spaces and letters like "ø" show up raw in feeds and redirects, but not on the wire. -/
def wirePath (p : String) : String :=
  p.toUTF8.foldl (init := if p.startsWith "/" then "" else "/") fun o b =>
    if b ≤ 32 || b ≥ 127 || b == 34 then o ++ "%" ++ (Text.hex ⟨#[b]⟩).map Char.toUpper else o.push (Char.ofNat b.toNat)

/-! ### Requests -/

private inductive Body
  /-- Bytes left. -/
  | sized (n : Nat)
  /-- Bytes left in the current chunk. -/
  | chunked (n : Nat)
  | untilClose
  | done

structure Response where
  private mk ::
  private conn : Conn
  private buf : IO.Ref ByteArray
  private body : IO.Ref Body
  status : Nat
  headers : List (String × String)

private def roots : IO String := do
  for p in [(← Sys.env "SSL_CERT_FILE").getD "", "/etc/ssl/certs/ca-certificates.crt", "/etc/pki/tls/certs/ca-bundle.crt", "/etc/ssl/ca-bundle.pem",
      "/etc/ssl/cert.pem"] do
    if p != "" && (← Sys.exists? p) then return p
  bad "This system has no list of trusted certificates"

private partial def line (c : Conn) (buf : IO.Ref ByteArray) (out : ByteArray := .empty) : IO String := do
  let b ← buf.get
  match b.toList.idxOf? 10 with
  | some i =>
    buf.set (b.extract (i + 1) b.size)
    let l := out ++ b.extract 0 i
    return Sys.utf8 (if l.size > 0 && l.get! (l.size - 1) == 13 then l.extract 0 (l.size - 1) else l)
  | none =>
    if out.size > 65536 then bad "The server's answer makes no sense"
    let more ← c.receive 4096
    if more.isEmpty then bad "The server hung up"
    buf.set more
    line c buf (out ++ b)

def Response.header (r : Response) (name : String) : Option String := r.headers.lookup name
def Response.length (r : Response) : Option Nat := (r.header "content-length").bind String.toNat?

private partial def head (c : Conn) (buf : IO.Ref ByteArray) (u : Url) : IO (Nat × List (String × String)) := do
  let status := Text.number (((← line c buf).splitOn " ").getD 1 "")
  if status < 100 then bad s!"{u.host} did not answer in HTTP"
  let mut headers := []
  for _ in [0:200] do
    let l ← line c buf
    if l == "" then break
    match l.splitOn ":" with
    | n :: v => headers := (n.toLower, (":".intercalate v).trimAscii.toString) :: headers
    | [] => pure ()
  if status < 200 then head c buf u else return (status, headers)

private def talk (c : Conn) (u : Url) (form : Option String) : IO Response := do
  let start := s!"{if form.isSome then "POST" else "GET"} {wirePath u.path} HTTP/1.1\r\nHost: {u.site}\r\nUser-Agent: podcast-client/1.0 (Linux)\r\n" ++
    "Accept: */*\r\nAccept-Encoding: identity\r\nConnection: close\r\n"
  c.send (start ++ match form with
    | some f => s!"Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {f.utf8ByteSize}\r\n\r\n{f}"
    | none => "\r\n").toUTF8
  let buf ← IO.mkRef ByteArray.empty
  let (status, headers) ← head c buf u
  let chunked := (headers.lookup "transfer-encoding").any fun v => Text.contains v.toLower "chunked"
  let body := if chunked then Body.chunked 0 else match (headers.lookup "content-length").bind String.toNat? with
    | some n => .sized n
    | none => .untilClose
  return { conn := c, buf, body := ← IO.mkRef body, status, headers }

private def request (url : String) (form : Option String) : IO Response := do
  let u ← Url.parse url
  let mut dialled : Option File := none
  for ip in ← resolve u.host do
    try dialled := some (← os.dial ip u.port.toUInt16 false 30); break catch _ => continue
  let some socket := dialled | bad s!"Cannot connect to {u.host}"
  let tls ← if u.tls then
      try pure (some (← Tls.start socket u.host (← roots))) catch e => os.close socket; throw e
    else pure none
  let c : Conn := { socket, tls }
  try talk c u form catch e => c.close; throw e

def Response.close (r : Response) : IO Unit := r.conn.close

/-- The next part of the body, empty when it is complete. A body cut short is an error. -/
def Response.next (r : Response) : IO ByteArray := do
  if let .chunked 0 := ← r.body.get then
    let mut l ← line r.conn r.buf
    if l == "" then l ← line r.conn r.buf -- the line break that ends the previous chunk
    let some n := Text.parseHex ((l.splitOn ";").headD "").trimAscii.toString | bad "The server's answer makes no sense"
    r.body.set (if n == 0 then .done else .chunked n)
  let (limit, rest) : Option Nat × (Nat → Body) := match ← r.body.get with
    | .done | .sized 0 => (some 0, fun _ => Body.done)
    | .sized n => (some n, fun k => .sized (n - k))
    | .chunked n => (some n, fun k => .chunked (n - k))
    | .untilClose => (none, fun _ => .untilClose)
  if limit == some 0 then return .empty
  let mut b ← r.buf.swap .empty
  if b.isEmpty then b ← r.conn.receive 16384
  if b.isEmpty && limit.isSome then bad "The download was cut short"
  let k := min b.size (limit.getD b.size)
  r.body.set (rest k)
  if k < b.size then
    r.buf.set (b.extract k b.size)
    return b.extract 0 k
  return b

partial def Response.text (r : Response) : IO String := do
  let rec go (all : ByteArray) : IO String := do
    let b ← r.next
    if b.isEmpty then return Sys.utf8 all else go (all ++ b)
  try go .empty finally r.close

/-- Follows redirects; any other status than 200 is an error. -/
def get (url : String) : IO Response := do
  let mut url := url
  for _ in [0:12] do
    let r ← request url none
    if r.status == 200 then return r
    r.close
    if ![301, 302, 303, 307, 308].contains r.status then bad s!"{(← Url.parse url).host} answered with error {r.status}"
    url ← join url ((r.header "location").getD "/")
  bad "Too many redirects"

/-- Posts a form and returns the answer, whatever the status. -/
def post (url form : String) : IO String := do (← request url (some form)).text

/-- Downloads to `path`. It only appears under that name once it is complete. -/
partial def download (url path : String) (progress : Nat → Option Nat → IO Unit) : IO Unit := do
  let r ← get url
  let part := path ++ ".part"
  let rec go (h : IO.FS.Handle) (done : Nat) : IO Unit := do
    let b ← r.next
    if b.isEmpty then return
    h.write b
    -- Reporting every piece would be more work than the download.
    if done / 262144 != (done + b.size) / 262144 then progress (done + b.size) r.length
    go h (done + b.size)
  try IO.FS.withFile part .write (go · 0)
  catch e => Sys.remove part; throw e
  finally r.close
  IO.FS.rename part path

/-! ### Cache -/

def cacheFile (name : String) : IO String := do
  let d ← Sys.dataFile "cache"
  IO.FS.createDirAll d
  return s!"{d}/{name}"

private def cachePath (url : String) : IO String := cacheFile (Text.hex (Md5.hash url.toUTF8))

/-- Seconds since a file was written. -/
def age (path : String) : IO (Option Int) := do
  try return some ((← Sys.now) - (← System.FilePath.metadata path).modified.sec) catch _ => return none

def fresh (path : String) (ttl : Int) : IO Bool := return (← age path).any fun a => 0 ≤ a && a < ttl

/-- Fetches a text, or takes it from disk when it was fetched less than `ttl` seconds ago. An old
copy is still used when the server cannot be reached. -/
def cached (url : String) (ttl : Int) : IO String := do
  let path ← cachePath url
  if ← fresh path ttl then return ← Sys.readText path
  try
    let t ← (← get url).text
    Sys.writeAtomic path t.toUTF8
    return t
  catch e => if ← Sys.exists? path then Sys.readText path else throw e

def forget (url : String) : IO Unit := do Sys.remove (← cachePath url)

/-- Drops cached answers that nobody has asked for in months. -/
def prune : IO Unit := do
  let d ← Sys.dataFile "cache"
  for n in ← Sys.list d do
    if (← age s!"{d}/{n}").any (· > 60 * 86400) then Sys.remove s!"{d}/{n}"

end Http
