import Kobold.Css
import Kobold.Epub
import Kobold.Kf8
import Kobold.PdfBook

/-! From a Mobipocket or Kindle book, or a PDF, to one for Kobo. -/

namespace Convert

open Mobi

/-- An entry of the book's own table of contents, before it is known on which page its place is. -/
private structure Entry where
  level : Nat
  title : String
  place : Nat

/-- The table can have all chapters first and then what is in them, so it is read from the top down. -/
private def contents (h : Header) (x : Index) (place : Mobi.Entry → Option Nat) : Array Entry :=
  let roots := (List.range x.entries.size).filter fun i => (x.entries[i]?.bind (·.get? 21)).isNone
  (go 8 0 roots #[]).filter (·.title != "")
where
  go (depth level : Nat) (list : List Nat) (out : Array Entry) : Array Entry :=
    match depth with
    | 0 => out
    | depth + 1 => list.foldl (init := out) fun out i =>
      -- Each can only be there once, whatever the book says.
      if out.size > x.entries.size then out else
      match x.entries[i]? with
      | none => out
      | some e =>
        let title := ((e.get? 3).bind x.string?).map fun t => (Entities.decode (h.decode t)).trimAscii.toString
        let out := match title, place e with
          | some title, some place => out.push { level, title, place }
          | _, _ => out
        match e.get? 22, e.get? 23 with
        | some first, some last =>
          if i < first && last < x.entries.size then go depth (level + 1) ((List.range (last + 1 - first)).map (· + first)) out else out
        | _, _ => out

/-- All numbers after `what` in the text, like those of `filepos=`. -/
private def numbers (b : ByteArray) (what : String) : Array Nat := Id.run do
  let mut found := #[]
  let mut i := 0
  for _ in [0:b.size] do
    i := b.findText what i
    if i ≥ b.size then break
    i := b.findIf (fun c => c != 34 && c != 39 && c != 32) (i + what.utf8ByteSize)
    let stop := b.findIf (fun c => c < 48 || c > 57) i
    if i < stop && stop - i < 12 then found := found.push ((b.extract i stop).foldl (fun v c => v * 10 + (c - 48).toNat) 0)
  return found

/-- All links like `kindle:pos:…` in the text. -/
private def links (b : ByteArray) (place : String → Option Nat) : Array Nat := Id.run do
  let mut found := #[]
  let mut i := 0
  for _ in [0:b.size] do
    i := b.findText "kindle:pos:" i
    if i ≥ b.size then break
    let stop := b.findIf (fun c => c == 34 || c == 39 || c ≤ 32) i
    if let some p := place ((String.fromUTF8? (b.extract i (min stop (i + 60)))).getD "") then found := found.push p
    i := i + 1
  return found

private def sorted (a : Array Nat) : Array Nat :=
  (a.qsort (· < ·)).foldl (init := #[]) fun out n => if out.back? == some n then out else out.push n

/-- Text from before there was any HTML in books. -/
private def paragraphs (b : ByteArray) : ByteArray :=
  if b.findText "<p" 0 < b.size || b.findText "<html" 0 < b.size then b else
    b.foldl (init := "<p>".toUTF8) fun out c =>
      if c == 10 then out ++ "</p><p>".toUTF8 else if c == 60 then out ++ "&lt;".toUTF8 else if c == 0 then out else out.push c

/-- What a book says about itself, with a title in any case. -/
def describe (book : Book) (file : String) : Metadata :=
  let m := book.metadata
  if m.title.isEmpty then { m with title := file } else m

/-- The book as the contents of a `.kepub.epub` file. `file` is its name without the ending. -/
def convert (data : ByteArray) (file : String) : Result ByteArray := do
  if PdfBook.isPdf data then return ← PdfBook.convert data file
  let book ← Book.read (← Database.read data)
  let info := describe book file
  let h := book.best
  let raw ← book.text h
  -- Pictures and fonts, and the names they get.
  let mut items : Array Epub.Item := #[]
  let mut pictures : Array (Option String) := #[none]
  for n in [1:book.resources.2 + 1 - book.resources.1] do
    let found := (book.db.record? (book.resources.1 + n - 1)).bind kind?
    let name := found.map fun kind => s!"part{n}.{kind}"
    pictures := pictures.push name
    if let some name := name then if let some data := book.resource? n then items := items.push { name, data }
  let picture (n : Nat) := (pictures[n]?).join
  let new := h.version ≥ 8
  let text : Kf8.Text := if new then Kf8.Text.read book.db h raw else
    let raw := if book.db.plain then paragraphs raw else raw
    { files := raw, ranges := #[(0, raw.size)], flows := #[], pieces := #[] }
  let drawn (f : ByteArray) := f.findText "<svg" 0 < f.size
  let flows := text.flows.mapIdx fun i f => if i == 0 then "" else s!"flow{i}.{if drawn f then "svg" else "css"}"
  let address (url : String) : Option String := match part? url with
    | some ("embed", n) => picture n
    | some ("flow", n) => (flows[n]?).filter (· != "")
    | _ => none
  for i in [1:text.flows.size] do
    if let some f := text.flows[i]? then
      items := items.push { name := flows.getD i "", data := (Css.rewrite (h.decode f) address).toUTF8 }
  -- The table of contents, and where else links go.
  let place (e : Mobi.Entry) : Option Nat := if new then
      match e.all 6 with
      | piece :: offset :: _ => text.position? piece offset
      | _ => none
    else e.get? 1
  let table := contents h (Index.read book.db (h.record? 244)) place
  let found := if new then links text.files text.link? else numbers text.files "filepos="
  let context : Html.Context := {
    decode := h.decode, old := !new, address, picture, place := text.link?
    targets := sorted (found ++ table.map (·.place)) }
  let st := text.ranges.foldl (init := {}) fun st (start, stop) =>
    Html.convert context (text.files.extract start stop) start st
  let line (level : Nat) (title : String) (place : Nat) : Option Epub.Line :=
    (st.places[place]?).map fun (page, id) => { level, title, href := Epub.address page id }
  -- Without a table: the page with links that the book calls one, or the headings, or just the start.
  let guide := match st.contents with
    | none => #[]
    | some start =>
      let stop := (st.breaks.find? (· > start)).getD text.files.size
      (st.links.filter fun l => start ≤ l.from_ && l.from_ < stop && l.title.trimAscii.toString != "").filterMap fun l =>
        line 0 l.title.trimAscii.toString l.to
  let headings := (st.headings.filter (·.title.trimAscii.toString != "")).map fun t =>
    { level := t.level - 1, title := t.title.trimAscii.toString, href := Epub.address t.page t.id : Epub.Line }
  let lines := [table.filterMap fun e => line e.level e.title e.place, guide, headings].find? (!·.isEmpty)
  let lines := lines.getD #[{ level := 0, title := info.title, href := Epub.pageName 0 }]
  let cover := info.cover.bind picture |>.filter fun n => !n.endsWith "otf" && !n.endsWith "ttf"
  let contents : Epub.Contents := { info, pages := st.pages, places := st.places, ids := st.ids, items, lines, cover }
  -- Books often have no page with their cover.
  let shown := cover.any fun name => ((st.pages.getD 0 {}).body.splitOn s!"\"{name}\"").length > 1
  let contents := match cover with
    | some name => if shown then contents else withCover contents name
    | none => contents
  return Epub.write contents s!"kobold-{(Zip.crc32 data).toNat}-{data.size}"
where
  withCover (c : Epub.Contents) (name : String) : Epub.Contents :=
    let body := s!"<div style=\"text-align:center\"><span class=\"koboSpan\" id=\"kobo.1.1\"><img alt=\"\" src=\"{name}\" style=\"max-width:100%;max-height:100%\"/></span></div>"
    { c with front := some { body } }

end Convert
