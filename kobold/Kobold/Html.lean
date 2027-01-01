import Kobold.Bytes
import Kobold.Entities
import Std.Data.HashMap

/-!
Turns the HTML in these books, which can be from 1999 and is often broken, into XHTML with the marks
that Kobo's reader needs: every sentence is in a `span` with a number, which is how it remembers places.
-/

namespace Html

/-! ### Reading -/

inductive Token
  | text (start stop : Nat)
  | start (name : String) (attributes : List (String × String)) (closed : Bool)
  | stop (name : String)
  | other

private def blank (c : UInt8) : Bool := c == 32 || (9 ≤ c && c ≤ 13)
private def letter (c : UInt8) : Bool := (65 ≤ c && c ≤ 90) || (97 ≤ c && c ≤ 122)
private def ascii (b : ByteArray) : String := b.foldl (fun s c => s.push (Char.ofNat (min c.toNat 127))) ""

/-- What is inside a tag after its name. -/
private def attributes (b : ByteArray) (decode : ByteArray → String) (lower : Bool) (i stop : Nat) : List (String × String) := Id.run do
  let mut found := []
  let mut i := i
  for _ in [i:stop] do
    i := b.findIf (fun c => !blank c && c != 47) i
    if i ≥ stop then break
    let nameEnd := min stop (max (i + 1) (b.findIf (fun c => blank c || c == 61 || c == 47) i))
    let name := ascii (b.extract i nameEnd)
    let name := if lower then name.toLower else name
    i := b.findIf (!blank ·) nameEnd
    let mut value := ""
    if i < stop && b.byte i == 61 then
      i := b.findIf (!blank ·) (i + 1)
      let quote := b.byte i
      if quote == 34 || quote == 39 then
        let close := min stop (b.find quote (i + 1))
        value := decode (b.extract (i + 1) close)
        i := close + 1
      else
        let close := min stop (b.findIf blank i)
        value := decode (b.extract i close)
        i := close
    -- Of two with the same name, the first counts.
    unless found.any (·.1 == name) do found := (name, Entities.decode value) :: found
  return found.reverse

/-- Where a tag ends: at the next `>` that is not in quotes, or at the next one if those do not end. -/
private def tagEnd (b : ByteArray) (i : Nat) : Nat := go i 0
where
  go (i : Nat) (quote : UInt8) : Nat :=
    if h : i < b.size then
      let c := b[i]
      if quote != 0 then go (i + 1) (if c == quote then 0 else quote)
      else if c == 62 then i
      else go (i + 1) (if (c == 34 || c == 39) && b.byte (i - 1) == 61 then c else 0)
    else b.find 62 start
  termination_by b.size - i
  start := i

/-- The token at `i` and where the next one is. -/
def next (b : ByteArray) (decode : ByteArray → String) (lower : Bool) (i : Nat) : Token × Nat :=
  if b.byte i != 60 then let stop := b.find 60 i; (.text i stop, stop) else
  let name (i : Nat) :=
    let stop := b.findIf (fun c => blank c || c == 62 || c == 47) i
    let name := ascii (b.extract i stop)
    (if lower then name.toLower else name, stop)
  if letter (b.byte (i + 1)) then
    let (name, after) := name (i + 1)
    let stop := tagEnd b after
    let closed := b.byte (stop - 1) == 47
    (.start name (attributes b decode lower after stop) closed, stop + 1)
  else if b.byte (i + 1) == 47 && letter (b.byte (i + 2)) then
    let (name, after) := name (i + 2)
    (.stop name, b.find 62 after + 1)
  else if b.has "<!--" i then (.other, b.findText "-->" (i + 4) + 3)
  else if b.has "<![CDATA[" i then
    let stop := b.findText "]]>" (i + 9)
    (.text (i + 9) stop, stop + 3)
  else if b.byte (i + 1) == 33 || b.byte (i + 1) == 63 then (.other, b.find 62 i + 1)
  else
    -- Just a sign.
    let stop := b.find 60 (i + 1)
    (.text i stop, stop)

/-! ### Writing -/

/-- What has to be known about the book. -/
structure Context where
  decode : ByteArray → String
  /-- The older format: HTML, with tags of its own, and all chapters in one piece. -/
  old : Bool
  /-- The file that a picture or style sheet is in, from its address or from its number. -/
  address : String → Option String
  picture : Nat → Option String
  /-- The place in the text that a link goes to. -/
  place : String → Option Nat
  /-- All places that something goes to, in order. -/
  targets : Array Nat

structure Page where
  body : String := ""
  title : String := ""
  /-- Files with style sheets, and styles that were in the page itself. -/
  sheets : Array String := #[]
  style : String := ""
  attributes : String := ""

structure Heading where
  level : Nat
  title : String
  page : Nat
  id : String

private structure Open where
  /-- In the book, and in what is written. -/
  name : String
  out : String
  /-- The whole tag without its `id`, to open it again after a break. -/
  tag : String
  /-- Like `b`: it goes on after what it is in has ended. -/
  format : Bool

structure Link where
  from_ : Nat
  to : Nat
  title : String

structure State where
  pages : Array Page := #[]
  page : Page := {}
  private stack : List Open := []
  /-- Something that can be seen is on this page. -/
  solid : Bool := false
  paragraph : Nat := 1
  sentence : Nat := 0
  /-- The next of the targets. -/
  next : Nat := 0
  /-- Places whose tag has not come yet. -/
  waiting : List Nat := []
  /-- Where places ended up: page and `id`. -/
  places : Std.HashMap Nat (Nat × String) := {}
  ids : Std.HashMap String Nat := {}
  headings : Array Heading := #[]
  private heading : Option Heading := none
  links : Array Link := #[]
  private link : Option Link := none
  breaks : Array Nat := #[]
  /-- Where an old book says that its table of contents is. -/
  contents : Option Nat := none

private abbrev M := StateM State

private def put (s : String) : M Unit := modify fun st => { st with page := { st.page with body := st.page.body ++ s } }

/-- Links to places are written like this until it is known where those end up. -/
def mark (place : String) : String := "\x01" ++ place ++ "\x02"

private def voids := ["br", "hr", "img", "image", "col", "wbr", "area"]
private def formats := ["b", "i", "em", "strong", "u", "s", "strike", "font", "small", "big", "tt", "sub", "sup"]
private def blocks := ["address", "article", "aside", "blockquote", "center", "div", "dl", "figure", "footer", "h1",
  "h2", "h3", "h4", "h5", "h6", "header", "hr", "nav", "ol", "p", "pre", "section", "table", "ul", "li", "dt", "dd", "td", "th"]
/-- Only the tags go; what is between them stays. -/
private def dropped := ["html", "guide", "iframe", "object", "embed", "video", "audio", "source", "param", "form", "input",
  "button", "select", "option", "textarea", "noscript", "meta", "base", "basefont", "track"]
/-- A break inside one of these would take it apart. -/
private def whole := ["table", "ul", "ol", "dl", "svg", "math"]

private def inside (names : List String) (st : State) : Bool := st.stack.any (names.contains ·.out)

private def popTo (name : String) : List Open → List Open → Option (List Open × List Open)
  | _, [] => none
  | popped, o :: rest =>
    if o.name == name then some (popped, rest)
    -- A cell and what is in it cannot end something outside.
    else if ["td", "th", "table"].contains o.name && !["table", "tr", "td", "th", "tbody", "thead", "tfoot", "div"].contains name then none
    else popTo name (o :: popped) rest

/-- Ends the innermost `name` with all that is in it. Returns the formats that should go on. -/
private def close (name : String) : M (List Open) := do
  let st ← get
  let some (popped, rest) := popTo name [] st.stack | return []
  for o in popped.reverse do put s!"</{o.out}>"
  if let some o := st.stack[popped.length]? then put s!"</{o.out}>"
  modify fun st => { st with stack := rest }
  return (popped.filter (·.format)).take 8

private def reopen (formats : List Open) : M Unit := do
  for o in formats do
    put o.tag
    modify fun st => { st with stack := o :: st.stack }

private def finishPage : M Unit := modify fun st => { st with pages := st.pages.push st.page, page := {} }

/-- Starts another page inside the same tags. -/
private def split : M Unit := do
  let st ← get
  for o in st.stack do put s!"</{o.out}>"
  let (sheets, style) := (st.page.sheets, st.page.style)
  finishPage
  modify fun st => { st with solid := false, paragraph := 1, sentence := 0, page := { sheets, style } }
  for o in st.stack.reverse do put o.tag

/-- Takes the places up to here, so that the next thing written is where they are. -/
private def arrive (c : Context) (stop : Nat) : M Unit := modify fun st => Id.run do
  let mut next := st.next
  let mut waiting := st.waiting
  for _ in [next:c.targets.size] do
    let some t := c.targets[next]? | break
    if t ≥ stop then break
    waiting := t :: waiting
    next := next + 1
  return { st with next, waiting }

/-- The `id` for something that is written now, if it has or needs one. -/
private def identify (own : Option String) (needed := false) : M (Option String) := do
  let st ← get
  let id := own <|> st.waiting.getLast?.map (s!"at{·}") <|> if needed then some s!"heading{st.headings.size}" else none
  if let some id := id then
    let page := st.pages.size
    modify fun st => { st with
      places := st.waiting.foldl (fun m t => m.insert t (page, id)) st.places
      waiting := []
      ids := if own.isSome then st.ids.insertIfNew id page else st.ids }
  return id

/-! ### Text -/

private def closing (c : Char) : Bool := "\"'”’»)]".contains c

/-- Cuts text into sentences, each with the blanks after it. -/
def sentences (s : String) : List String :=
  -- 0: in a sentence; 1: after its end; 2: after that, in the blanks.
  let (done, last, _) := s.foldl (init := (([] : List String), "", 0)) fun (done, last, phase) c =>
    if phase == 2 && !c.isWhitespace then (last :: done, String.singleton c, if ".!?…".contains c then 1 else 0)
    else if "。！？".contains c then (done, last.push c, 3)
    else if phase == 3 && !closing c && !"」』".contains c then (last :: done, String.singleton c, 0)
    else if ".!?…".contains c then (done, last.push c, 1)
    else if phase == 1 && c.isWhitespace then (done, last.push c, 2)
    else if phase ≥ 1 && closing c then (done, last.push c, phase)
    else if phase == 2 then (done, last.push c, 2)
    else if phase == 3 then (done, last.push c, 3)
    else (done, last.push c, 0)
  (if last.isEmpty then done else last :: done).reverse

private def text (s : String) : M Unit := do
  let st ← get
  if s.all (fun c => c.isWhitespace && c != '\u00a0') then
    unless st.page.body.isEmpty do put (Entities.escape s)
    return
  if inside ["svg", "math"] st then put (Entities.escape s); return
  if !st.waiting.isEmpty then
    if let some id ← identify none then put s!"<a id=\"{id}\"></a>"
  let grow (t : String) := if t.length < 300 then t ++ s else t
  modify fun st => { st with
    solid := true
    heading := st.heading.map fun h => { h with title := grow h.title }
    link := st.link.map fun l => { l with title := grow l.title } }
  for part in sentences s do
    modify fun st =>
      let n := st.sentence + 1
      let body := st.page.body ++ s!"<span class=\"koboSpan\" id=\"kobo.{st.paragraph}.{n}\">"
      { st with sentence := n, page := { st.page with body := Entities.escape part body ++ "</span>" } }

/-! ### Tags -/

/-- A length as in CSS, where a bare number means pixels. -/
private def length? (s : String) : Option String :=
  let s := s.trimAscii.toString
  let number := s.toList.takeWhile fun c => c.isDigit || c == '.' || c == '-'
  let unit := String.ofList (s.toList.drop number.length)
  if !number.any Char.isDigit then none
  else if unit.isEmpty then some (s ++ "px")
  else if ["em", "px", "pt", "%", "ex", "cm", "mm", "in"].contains unit then some s
  else none

private def fontSize? (s : String) : Option String :=
  let s := s.trimAscii.toString
  let digits := (s.toList.filter Char.isDigit).foldl (fun n c => n * 10 + (c.toNat - 48)) 0
  let size := if s.startsWith "+" then 3 + digits else if s.startsWith "-" then 3 - digits else digits
  if digits == 0 then none else ["0.7em", "0.85em", "1em", "1.2em", "1.5em", "2em", "2.5em"][min size 7 - 1]?

private def word (s : String) : Bool := !s.isEmpty && s.all fun c => c.isAlphanum || c == '#' || c == '-'

/-- What old attributes mean, as CSS. -/
private def style (name : String) (attributes : List (String × String)) : String :=
  let get (n : String) := attributes.lookup n
  let rule (property : String) : Option String → List String
    | some v => [s!"{property}:{v}"]
    | none => []
  let align := (get "align").map (·.toLower) |>.filter (["left", "right", "center", "justify"].contains ·)
  let rules := match name with
    | "font" => rule "font-size" ((get "size").bind fontSize?) ++ rule "color" ((get "color").filter word)
    | "center" => ["text-align:center"]
    | "u" => ["text-decoration:underline"]
    | "big" => ["font-size:1.2em"]
    | "hr" => rule "width" ((get "width").bind length?)
    | "img" => []
    | "table" | "col" => []
    | "td" | "th" | "tr" => rule "text-align" align ++ rule "vertical-align" ((get "valign").map (·.toLower) |>.filter word)
    | _ =>
      let indent := (get "width").bind length? <|> if align == some "center" && name == "p" then some "0" else none
      rule "text-align" align ++ rule "text-indent" indent ++ rule "margin-top" ((get "height").bind length?)
  "; ".intercalate (rules ++ (rule "" (get "style")).map fun r => (r.drop 1).toString)

private def outName (name : String) : String :=
  match name with
  | "font" | "u" | "big" => "span"
  | "center" => "div"
  | "strike" => "s"
  | "tt" => "code"
  | n => n

private def plainName (s : String) : Bool :=
  (s.toList.head?.any Char.isAlpha) && s.all fun c => c.isAlphanum || c == '-' || c == '_' || c == ':'

/-- Which attributes stay, apart from `id`, `style` and addresses. -/
private def keeps (drawing : Bool) (name : String) : Bool :=
  if !plainName name || name.startsWith "on" then false
  else if drawing then !name.startsWith "xmlns" && (!name.contains ':' || name.startsWith "xml:" || name.startsWith "xlink:")
  else ["class", "title", "lang", "xml:lang", "dir", "colspan", "rowspan", "epub:type"].contains name

private def attr (name value : String) : String := Entities.escape value s!" {name}=\"" ++ "\""

/-- An address in a link, or nothing if it leads nowhere. -/
private def href (c : Context) (url : String) : Option String :=
  if url.startsWith "#" then if url.length > 1 then some (mark url) else none
  else if url.startsWith "kindle:" then (c.place url).map fun p => mark (toString p)
  else if ["http://", "https://", "mailto:"].any (url.toLower.startsWith ·) then some url
  else none

private def decimal (s : String) : Nat := (s.trimAscii.toString.toNat?).getD 0

/-- Opens a tag, or writes one that has nothing in it. -/
private def element (c : Context) (at_ : Nat) (name : String) (attributes : List (String × String)) (closed : Bool) : M Unit := do
  let st ← get
  let get (n : String) := (attributes.lookup n).filter (· != "")
  let drawing := name == "svg" || name == "math" || inside ["svg", "math"] st
  let own := (get "id" <|> if name == "a" then get "name" else none).map fun id =>
    String.ofList (id.toList.filter fun c => !c.isWhitespace && Entities.allowed c)
  -- Nothing leads there, and it leads nowhere.
  if name == "a" && own.isNone && !["href", "filepos"].any fun n => (get n).isSome then return
  let numbered := (st.stack.find? fun o => o.name == "ol" || o.name == "ul").any (·.name == "ol")
  let level := match name with | "h1" => 1 | "h2" => 2 | "h3" => 3 | _ => 0
  let mut tag := "<" ++ outName name
  if name == "svg" then tag := tag ++ " xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\""
  if name == "math" then tag := tag ++ " xmlns=\"http://www.w3.org/1998/Math/MathML\""
  let mut seen := ["id", "style"]
  for (n, v) in attributes do
    if seen.contains n then continue
    seen := n :: seen
    if drawing && (n == "href" || n == "xlink:href" || n == "src") then
      if v.startsWith "#" then tag := tag ++ attr n v
      else if let some file := c.address v then tag := tag ++ attr n file
    else if name == "ol" && (n == "start" || n == "type") || name == "li" && n == "value" && numbered then tag := tag ++ attr n v
    else if keeps drawing n then tag := tag ++ attr n v
  let css := if drawing then (get "style").getD "" else style name attributes
  unless css.isEmpty do tag := tag ++ attr "style" css
  if name == "img" then
    let number := get "recindex" <|> get "hirecindex" <|> get "lowrecindex"
    let some file := (number.bind fun n => c.picture (decimal n)) <|> ((get "src").bind c.address) | return
    let id ← identify own
    let n := (← MonadState.get).sentence + 1
    modify fun st => { st with sentence := n, solid := true }
    tag := tag ++ attr "alt" ((get "alt").getD "") ++ attr "src" file
    if let some id := id then tag := tag ++ attr "id" id
    put s!"<span class=\"koboSpan\" id=\"kobo.{st.paragraph}.{n}\">{tag}/></span>"
    return
  if name == "a" then
    let old := (get "filepos").map decimal
    if let some url := (old.map fun p => mark (toString p)) <|> (get "href").bind (href c) then
      -- `mark` is written as it is.
      tag := tag ++ " href=\"" ++ (if url.startsWith "\x01" then url else Entities.escape url) ++ "\""
      if let some to := old then modify fun st => { st with link := some { from_ := at_, to, title := "" } }
  let id ← identify own (needed := level > 0)
  let idText := (id.map (attr "id")).getD ""
  if drawing || name == "hr" then modify fun st => { st with solid := true }
  if closed || voids.contains name then
    -- Kobo's reader takes some of these for open if they are written short.
    put (if drawing || voids.contains name then tag ++ idText ++ "/>" else tag ++ idText ++ s!"></{outName name}>")
  else
    put (tag ++ idText ++ ">")
    let format := formats.contains name
    modify fun st => { st with
      stack := { name, out := outName name, tag := tag ++ ">", format } :: st.stack
      heading := if level > 0 then some { level, title := "", page := st.pages.size, id := id.getD "" } else st.heading }

private def start (c : Context) (at_ : Nat) (name : String) (attributes : List (String × String)) (closed : Bool) : M Unit := do
  let st ← get
  let get (n : String) := attributes.lookup n
  if name == "mbp:pagebreak" then
    modify fun st => { st with breaks := st.breaks.push at_ }
    if st.solid && !inside whole st then split
  else if name == "reference" then
    if ((get "type").map (·.toLower)) == some "toc" then
      modify fun st => { st with contents := (get "filepos").map decimal }
  else if name == "body" then
    let kept := attributes.filter fun (n, _) => ["class", "id", "style", "lang", "dir", "epub:type"].contains n
    unless c.old do modify fun st =>
      { st with page := { st.page with attributes := String.join (kept.map fun (n, v) => attr n v) } }
  else if name == "link" then
    if ((get "rel").map (·.toLower)) == some "stylesheet" then
      if let some file := (get "href").bind c.address then
        modify fun st => { st with page := { st.page with sheets := st.page.sheets.push file } }
  else if dropped.contains name || name == "head" || !plainName name || (name.contains ':' && !inside ["svg", "math"] st) then
    return
  else if st.stack.length > 100 then return
  else
    let block := blocks.contains name
    let mut going := []
    if c.old && block then
      -- HTML lets these end by themselves.
      unless ["li", "dt", "dd", "td", "th"].contains name do going := going ++ (← close "p")
      let inner := (st.stack.takeWhile fun o => !["ul", "ol", "dl", "table"].contains o.name).map (·.name)
      for (same, others) in [(["li"], ["li"]), (["dt", "dd"], ["dt", "dd"]), (["td", "th"], ["td", "th"])] do
        if same.contains name then
          for other in others do if inner.contains other then discard (close other)
      let st ← MonadState.get
      -- Long pages turn slowly.
      if name == "p" && st.page.body.utf8ByteSize > 250000 && st.stack.all (["div", "blockquote"].contains ·.name) then split
    if c.old && name == "tr" then
      let inner := (st.stack.takeWhile (·.name != "table")).map (·.name)
      if inner.contains "tr" then discard (close "tr")
    if block then modify fun st => { st with paragraph := st.paragraph + 1, sentence := 0 }
    element c at_ name attributes closed
    unless whole.contains name do reopen going

private def stop (c : Context) (name : String) : M Unit := do
  let st ← get
  if name == "a" then
    if let some l := st.link then modify fun st => { st with links := st.links.push l, link := none }
  if ["h1", "h2", "h3"].contains name then
    if let some h := st.heading then modify fun st => { st with headings := st.headings.push h, heading := none }
  let going ← close name
  if c.old then reopen going

/-- What is between the tags of these is not HTML. -/
private def raw := ["style", "script", "title"]

/-- The pages of a file that is at `base` in the whole text, added to those in the state. -/
def convert (c : Context) (b : ByteArray) (base : Nat) (st : State) : State := Id.run do
  let mut st := { st with solid := false, paragraph := 1, sentence := 0, stack := [], page := {} }
  let mut i := 0
  for _ in [0:b.size] do
    if i ≥ b.size then break
    let (token, after) := next b c.decode c.old i
    let mut after := after
    ((), st) := (arrive c (base + after)).run st
    match token with
    | .text from_ to => ((), st) := (text (Entities.decode (c.decode (b.extract from_ to)))).run st
    | .start name attributes closed =>
      if raw.contains name && !closed then
        let stop := b.findText s!"</{name}" after
        let inner := c.decode (b.extract after stop)
        if name == "title" then st := { st with page := { st.page with title := Entities.decode inner } }
        if name == "style" && !c.old then st := { st with page := { st.page with style := st.page.style ++ inner } }
        after := stop
      else ((), st) := (start c (base + i) name attributes closed).run st
    | .stop name => unless raw.contains name do ((), st) := (stop c name).run st
    | .other => pure ()
    i := max after (i + 1)
  let finish : M Unit := do
    for o in (← get).stack do put s!"</{o.out}>"
    finishPage
  return (finish.run st).2

end Html
