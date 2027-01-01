import Kobold.Epub
import Kobold.Reflow

/-! From a PDF to a book for Kobo. -/

namespace PdfBook

open Pdf Reflow
open Entities (escape)

def isPdf (data : ByteArray) : Bool := (data.extract 0 1024).findText "%pdf-" 0 < min data.size 1024

/-- Whether readers can show a JPEG: those for printing have four colours. -/
private def showable (b : ByteArray) : Bool := Id.run do
  let mut i := 2
  for _ in [0:200] do
    if b.byte i != 0xff then return false
    let kind := (b.byte (i + 1)).toNat
    if 0xc0 ≤ kind && kind ≤ 0xcf && ![0xc4, 0xc8, 0xcc].contains kind then return b.byte (i + 9) != 4
    i := i + 2 + (b.be16? (i + 2)).getD 0
  return false

private def describe (f : Pdf.File) (file : String) : Mobi.Metadata :=
  let info := f.info.getD .null
  let get (name : String) : String := ((f.field info name).text?.map Pdf.title).getD ""
  let title := get "Title"
  -- Many programs put the name of their own file there.
  let useless := title.length < 3 || title.toLower.startsWith "microsoft" || title.toLower.startsWith "untitled" ||
    [".doc", ".docx", ".indd", ".qxd", ".qxp", ".pdf", ".tex", ".dvi", ".rtf", ".odt"].any (title.toLower.endsWith ·)
  let author := get "Author"
  let language := ((f.field (f.root.getD .null) "Lang").text?.map Pdf.title).getD ""
  { title := if useless then file else title, authors := if author.isEmpty then [] else [author], publisher := none, description := none
    subjects := [], date := none, isbn := none, rtl := false, cover := none, thumbnail := none
    language := if language.length ≥ 2 && language.all (fun c => c.isAlphanum || c == '-') then language else "en" }

private def html (runs : Array Run) (plain : Bool) : String :=
  let wrap (on : Bool) (tag s : String) := if on then s!"<{tag}>{s}</{tag}>" else s
  String.join (runs.toList.map fun r => wrap r.raised "sup" (wrap (r.bold && !plain && !r.raised) "b" (wrap r.italic "i" (escape r.text))))

private def text (p : Paragraph) : String := p.runs.foldl (fun s r => s ++ r.text) ""

/-- The book as the contents of a `.kepub.epub` file. `file` is its name without the ending. -/
def convert (data : ByteArray) (file : String) : Except String ByteArray := do
  let f ← File.read data
  let info := describe f file
  let pages := f.pages
  if pages.isEmpty then throw "The book has no pages."
  let mut fonts : Std.HashMap Nat Font := {}
  let mut items : Array Epub.Item := #[]
  let mut names : Std.HashMap Nat (Option Nat) := {}
  let mut cover : Option String := none
  let mut found : Array Reflow.Page := #[]
  let mut letters := 0
  for h : i in [0:pages.size] do
    let p := pages[i]
    let drawing := f.drawing p fonts
    fonts := drawing.fonts
    let (left, bottom, right, top) := p.box
    let (width, height) := if p.rotation % 2 == 1 then (top - bottom, right - left) else (right - left, top - bottom)
    let lines := Reflow.lines drawing.glyphs
    letters := lines.foldl (· + ·.letters) letters
    let scanned := drawing.glyphs.any (·.hidden) && !drawing.glyphs.any (!·.hidden)
    let mut pictures := #[]
    for picture in drawing.pictures do
      let (l, b, r, t) := picture.box
      let (w, h) := (min r width - max l 0, min t height - max b 0)
      -- Small ones are ornaments, and behind the text of a scanned page is that page.
      if w < 40 || h < 40 || (scanned && i > 0 && w * h > 0.6 * width * height) then continue
      if !names.contains picture.object then
        let image := do
          let (["DCTDecode"], data) ← f.unpack (← f.objects[picture.object]?) | none
          guard (data.byte 0 == 0xff && data.byte 1 == 0xd8)
          guard (showable data)
          return data
        match image with
        | some data =>
          items := items.push { name := s!"part{items.size + 1}.jpg", data }
          names := names.insert picture.object (some items.size)
        | none => names := names.insert picture.object none
      if let some (some n) := names[picture.object]? then
        pictures := pictures.push (n, b)
        if i == 0 && w * h > 0.6 * width * height then cover := some s!"part{n}.jpg"
    found := found.push { lines, height, width, pictures }
  let pictured := found.any (!·.pictures.isEmpty) || names.size > 0
  if letters == 0 || pictured && letters < 20 * pages.size then throw "The pages of this PDF are pictures without text, which cannot be converted."
  let bookmarks := f.bookmarks pages
  let mut all := Reflow.paragraphs found
  -- Page numbers in a printed table of contents lead nowhere any more.
  let isNumber (p : Paragraph) := let t := text p; !t.isEmpty && t.all fun c => c.isDigit || c == ' '
  if !bookmarks.isEmpty then
    let counts := all.foldl (init := ({} : Std.HashMap Nat Nat)) fun m p => if isNumber p then m.alter p.page fun n => some (n.getD 0 + 1) else m
    let listed (p : Paragraph) := counts.getD p.page 0 ≥ 2
    all := (all.filter fun p => !(listed p && isNumber p)).map fun p => if listed p && p.kind matches .heading _ then { p with kind := .text } else p
  -- Where chapters start, as numbers of paragraphs.
  let starts := bookmarks.map fun b =>
    let bottom := ((pages[b.page]?).map (·.box.2.1)).getD 0
    let here (p : Paragraph) := p.page > b.page || p.page == b.page && (b.top.all fun t => p.y + bottom ≤ t + 3)
    (all.findIdx? here).getD (all.size - 1)
  let chapters : Std.HashMap Nat Unit := (bookmarks.zip starts).foldl (fun m (b, s) => if b.level ≤ 1 then m.insert s () else m) {}
  let mut out := ""
  let mut places : Std.HashMap Nat Nat := {}
  let mut fresh := false
  for h : i in [0:all.size] do
    let p := all[i]
    if chapters.contains i then
      fresh := true
      if i > 0 then out := out ++ "<mbp:pagebreak/>"
    places := places.insert i out.utf8ByteSize
    match p.kind with
    | .picture n => out := out ++ s!"<div align=\"center\"><img recindex=\"{n}\" alt=\"\"/></div>"
    | .heading level =>
      -- The title of a chapter stands above those in it.
      let level := if fresh && level == 2 then 1 else level
      if level == 1 then fresh := false
      out := out ++ s!"<h{level}>{html p.runs true}</h{level}>"
    | .quote => out := out ++ s!"<blockquote>{html p.runs false}</blockquote>"
    | .text => out := out ++ s!"<p>{html p.runs false}</p>"
    out := out ++ "\n"
  let targets := starts.map fun s => places.getD s 0
  let sorted := (targets.qsort (· < ·)).foldl (init := #[]) fun out n => if out.back? == some n then out else out.push n
  let st := Html.convert { decode := fun b => (String.fromUTF8? b).getD "", old := true, address := fun _ => none
                           picture := fun n => (items[n - 1]?).map (·.name), place := fun _ => none, targets := sorted } out.toUTF8 0 {}
  let table := (bookmarks.zip targets).filterMap fun (b, t) => (st.places[t]?).map fun (page, id) => { level := b.level, title := b.title, href := Epub.address page id : Epub.Line }
  let headings := st.headings.map fun t => { level := t.level - 1, title := t.title, href := Epub.address t.page t.id : Epub.Line }
  let lines := ([table, headings].find? (!·.isEmpty)).getD #[{ level := 0, title := info.title, href := Epub.pageName 0 }]
  return Epub.write { info, pages := st.pages, places := st.places, ids := st.ids, items, lines, cover } s!"kobold-{(Zip.crc32 data).toNat}-{data.size}"

end PdfBook
