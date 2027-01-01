import Kobold.Html
import Kobold.Mobi
import Kobold.Zip

/-! Kobo's kind of EPUB: an ordinary one in which the pages have the marks from `Html`. -/

namespace Epub

open Entities (escape)

structure Item where
  name : String
  data : ByteArray

/-- A line in the table of contents. -/
structure Line where
  level : Nat
  title : String
  href : String

structure Contents where
  info : Mobi.Metadata
  pages : Array Html.Page
  places : Std.HashMap Nat (Nat × String)
  ids : Std.HashMap String Nat
  items : Array Item
  lines : Array Line
  /-- The name of the picture on the cover. -/
  cover : Option String
  /-- A page before all others. -/
  front : Option Html.Page := none

/-- The end of every book that this program made, by which it knows them. -/
def signature : String := "made by kobold"

def pageName (i : Nat) : String :=
  let digits := toString (i + 1)
  s!"page{String.ofList (List.replicate (4 - digits.length) '0')}{digits}.xhtml"

def address (page : Nat) (id : String) : String := pageName page ++ "#" ++ escape id

/-- Puts addresses where `Html.mark` left places. -/
private def resolve (c : Contents) (page : Nat) (body : String) : String :=
  match body.splitOn "\x01" with
  | [] => body
  | first :: rest => rest.foldl (init := first) fun out piece =>
    match piece.splitOn "\x02" with
    | place :: after =>
      let found := if place.startsWith "#" then
          let id := (place.drop 1).toString
          (c.ids[id]?).map (address · id)
        else (place.toNat?.bind (c.places[·]?)).map fun (p, id) => address p id
      out ++ found.getD (pageName page) ++ "\x02".intercalate after
    | [] => out

private def mime (name : String) : String :=
  match (name.splitOn ".").getLast? with
  | some "jpg" => "image/jpeg"
  | some "png" => "image/png"
  | some "gif" => "image/gif"
  | some "bmp" => "image/bmp"
  | some "svg" => "image/svg+xml"
  | some "css" => "text/css"
  | some "otf" => "font/otf"
  | some "ttf" => "font/ttf"
  | _ => "application/octet-stream"

private def head (language title : String) (more : String := "") (attributes : String := "") : String :=
  "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE html>\n" ++
  "<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\"" ++
  s!" xml:lang=\"{escape language}\"><head><title>{escape title}</title>{more}</head><body{attributes}>"

private def page (c : Contents) (i : Nat) (p : Html.Page) : String :=
  let sheets := p.sheets.map fun s => s!"<link rel=\"stylesheet\" type=\"text/css\" href=\"{escape s}\"/>"
  let style := if p.style.isEmpty then "" else s!"<style type=\"text/css\">{escape p.style}</style>"
  let title := p.title.trimAscii.toString
  head c.info.language (if title.isEmpty then c.info.title else title) (String.join sheets.toList ++ style) p.attributes ++
    "<div id=\"book-columns\"><div id=\"book-inner\">" ++ resolve c i p.body ++ "</div></div></body></html>\n"

/-- Lists inside lists, for both kinds of table of contents. Levels can only grow by one at a time. -/
private def nested (lines : Array Line) (item : Nat → Line → String) (endItem opening closing : String) : String := Id.run do
  let mut out := ""
  let mut level := 0
  let mut first := true
  let mut n := 0
  for l in lines do
    let to := if first then 0 else min l.level (level + 1)
    n := n + 1
    if first then pure ()
    else if to > level then out := out ++ opening
    else
      for _ in [to:level] do out := out ++ endItem ++ closing
      out := out ++ endItem
    out := out ++ item n l
    level := to
    first := false
  unless first do
    for _ in [0:level] do out := out ++ endItem ++ closing
    out := out ++ endItem
  return out

private def nav (c : Contents) : String :=
  let list := nested c.lines (fun _ l => s!"<li><a href=\"{l.href}\">{escape l.title}</a>") "</li>" "<ol>" "</ol>"
  head c.info.language c.info.title ++ s!"<nav epub:type=\"toc\" id=\"toc\"><ol>{list}</ol></nav></body></html>\n"

private def ncx (c : Contents) (id : String) : String :=
  let list := nested c.lines (fun n l => s!"<navPoint id=\"n{n}\" playOrder=\"{n}\"><navLabel><text>{escape l.title}</text></navLabel>" ++
    s!"<content src=\"{l.href}\"/>") "</navPoint>" "" ""
  "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<ncx xmlns=\"http://www.daisy.org/z3986/2005/ncx/\" version=\"2005-1\"><head>" ++
  s!"<meta name=\"dtb:uid\" content=\"{id}\"/></head><docTitle><text>{escape c.info.title}</text></docTitle><navMap>{list}</navMap></ncx>\n"

private def opf (c : Contents) (id : String) : String :=
  let i := c.info
  let element (name : String) (value : String) := s!"<dc:{name}>{escape value}</dc:{name}>"
  let metadata := [s!"<dc:identifier id=\"id\">{id}</dc:identifier>", element "title" i.title, element "language" i.language,
      "<meta property=\"dcterms:modified\">2000-01-01T00:00:00Z</meta>"] ++
    i.authors.map (element "creator") ++ i.publisher.toList.map (element "publisher") ++
    i.description.toList.map (element "description") ++ i.subjects.map (element "subject") ++
    i.date.toList.map (element "date") ++
    (i.isbn.toList.map fun n => s!"<dc:identifier>urn:isbn:{escape n}</dc:identifier>") ++
    (if c.cover.isSome then ["<meta name=\"cover\" content=\"cover\"/>"] else [])
  let item (id name mime : String) (more := "") := s!"<item id=\"{id}\" href=\"{name}\" media-type=\"{mime}\"{more}/>"
  let properties (p : Html.Page) :=
    let found := (if (p.body.splitOn "<svg").length > 1 then ["svg"] else []) ++ (if (p.body.splitOn "<math").length > 1 then ["mathml"] else [])
    if found.isEmpty then "" else s!" properties=\"{" ".intercalate found}\""
  let front := c.front.isSome
  let items := (if front then [item "front" "cover.xhtml" "application/xhtml+xml"] else []) ++ c.pages.toList.zipIdx.map (fun (p, n) => item s!"p{n}" (pageName n) "application/xhtml+xml" (properties p)) ++
    c.items.toList.zipIdx.map fun (f, n) =>
      if c.cover == some f.name then item "cover" f.name (mime f.name) " properties=\"cover-image\"" else item s!"i{n}" f.name (mime f.name)
  let spine := (if front then ["<itemref idref=\"front\"/>"] else []) ++ c.pages.toList.zipIdx.map fun (_, n) => s!"<itemref idref=\"p{n}\"/>"
  "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"id\">" ++
  s!"<metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">{String.join metadata}</metadata><manifest>" ++
  item "nav" "nav.xhtml" "application/xhtml+xml" " properties=\"nav\"" ++ item "ncx" "toc.ncx" "application/x-dtbncx+xml" ++
  String.join items ++ s!"</manifest><spine toc=\"ncx\"{if i.rtl then " page-progression-direction=\"rtl\"" else ""}>" ++
  String.join spine ++ "</spine></package>\n"

private def container : String := "<?xml version=\"1.0\"?>\n<container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\">" ++
  "<rootfiles><rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/></rootfiles></container>\n"

/-- The whole file. `id` has to be the same whenever the same book is converted. -/
def write (c : Contents) (id : String) : ByteArray := Id.run do
  let mut z : Zip.Archive := {}
  -- This one has to be first, and as it is.
  z := z.add "mimetype" "application/epub+zip".toUTF8 (pack := false)
  z := z.add "META-INF/container.xml" container.toUTF8
  z := z.add "OEBPS/content.opf" (opf c id).toUTF8
  z := z.add "OEBPS/nav.xhtml" (nav c).toUTF8
  z := z.add "OEBPS/toc.ncx" (ncx c id).toUTF8
  if let some p := c.front then z := z.add "OEBPS/cover.xhtml" (page c 0 p).toUTF8
  for h : i in [0:c.pages.size] do
    z := z.add s!"OEBPS/{pageName i}" (page c i (c.pages[i]'(Membership.get_elem_helper h rfl))).toUTF8
  for f in c.items do
    z := z.add s!"OEBPS/{f.name}" f.data (pack := !["jpg", "png", "gif"].any (f.name.endsWith ·))
  return z.finish signature

end Epub
