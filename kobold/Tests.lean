import Kobold.Server
open Mobi Compress Deflate

private def check (name : String) (ok : Bool) : IO Unit := do
  unless ok do throw (IO.userError s!"FAILED: {name}")
  IO.println s!"ok  {name}"

private def be (b : ByteArray) : (n v : Nat) → ByteArray
  | 0, _ => b
  | n + 1, v => (be b n (v / 256)).push v.toUInt8

private def zeros (n : Nat) : ByteArray := ⟨Array.replicate n 0⟩

/-- A small book in the old format, with its text as it is given. -/
private def book (text : String) (lock : Nat := 0) (compression : Nat := 1) : ByteArray :=
  let title := "Blå & bær".toUTF8
  let text := text.toUTF8
  -- What PalmDOC's header says, and then Mobipocket's, of 232 bytes.
  let first := be (be (be (be (be (be .empty 2 compression) 2 0) 4 text.size) 2 1) 2 4096) 2 lock ++ zeros 2
  let second := "MOBI".toUTF8 ++ be (be (be (be (be .empty 4 232) 4 2) 4 65001) 4 7) 4 6
  let second := second ++ ⟨Array.replicate (80 - 16 - second.size) 0xff⟩
  let second := be (be (be (be second 4 2) 4 248) 4 title.size) 4 1044
  let second := second ++ zeros (232 - second.size)
  let records := [first ++ second ++ title ++ zeros 4, text]
  let start := 78 + 8 * records.length + 2
  let head := "Book".toUTF8 ++ zeros 56 ++ "BOOKMOBI".toUTF8 ++ zeros 8 ++ be .empty 2 records.length
  let (table, _) := records.foldl (fun (t, at_) r => (be (be t 4 at_) 4 0, at_ + r.size)) (head, start)
  table ++ zeros 2 ++ records.foldl (· ++ ·) .empty

/-- A small PDF with two pages that have a header, a number, and a paragraph that goes from one to the other. -/
private def pdf : ByteArray := Id.run do
  let line (x y : Nat) (s : String) := s!"1 0 0 1 {x} {y} Tm ({s}) Tj\n"
  let page (lines : List String) (n : Nat) := "BT /F 10 Tf\n" ++ line 50 780 "THE HEADER" ++ line 290 20 (toString n) ++ String.join lines ++ "ET"
  -- Letters have a width of half their size, so a full line of 60 is 300 wide.
  let full (s : String) := s ++ String.ofList (List.replicate (60 - s.length) 'x')
  let text := [
    page [line 50 700 (full "It starts here "), line 50 688 (full "and is identi\\002ed as well-"), line 50 676 "known.", line 62 664 (full "Another one that goes to the secre"), line 50 652 (full "line " ++ "-")] 1,
    page [line 50 700 (full "tary "), line 50 688 "end \\(really\\)."] 2,
    page [line 50 700 "Three."] 3]
  let widths := " ".intercalate (List.replicate 256 "500")
  let objects := [
    "1 0 obj <</Type/Catalog/Pages 2 0 R/Outlines 20 0 R>> endobj", "2 0 obj <</Type/Pages/MediaBox[0 0 400 800]/Resources<</Font<</F 3 0 R>>>>/Kids[4 0 R 5 0 R 6 0 R]/Count 3>> endobj",
    s!"3 0 obj <</Type/Font/Subtype/Type1/BaseFont/Test/FirstChar 0/Widths[{widths}]/Encoding<</BaseEncoding/WinAnsiEncoding/Differences[2/fi]>>>> endobj",
    "20 0 obj <</First 21 0 R>> endobj", "21 0 obj <</Title(Start)/Dest[4 0 R/Fit]/Next 22 0 R>> endobj", "22 0 obj <</Title<FEFF00C5>/Dest[6 0 R/Fit]>> endobj"] ++
    (text.zipIdx.map fun (t, i) => s!"{4 + i} 0 obj <</Type/Page/Parent 2 0 R/Contents {10 + i} 0 R>> endobj\n{10 + i} 0 obj <</Length {t.utf8ByteSize}>>stream\n{t}\nendstream endobj")
  return ("%PDF-1.4\n" ++ "\n".intercalate objects ++ "\ntrailer <</Root 1 0 R/Info<</Title(A book)>>>>\n").toUTF8

private def refused (r : Result ByteArray) (why : String) : Bool := match r with
  | .error e => why.isEmpty || (e.splitOn why).length > 1
  | .ok _ => false

/-- Numbers that look random and are the same each time. -/
private def scramble (n : Nat) : Nat := (n * 6364136223846793005 + 1442695040888963407) % 2 ^ 64

def main : IO UInt32 := do
  let bytes (l : List UInt8) : ByteArray := ⟨l.toArray⟩
  check "forward numbers" ((bytes [0x04, 0x22, 0x91]).varint? 0 == some (0x11111, 3))
  check "numbers from behind" ((bytes [0, 0x84, 0x22, 0x11]).varintBefore 4 == 0x11111)
  check "letters for numbers" (base32? "0A" == some 10 && base32? "10" == some 32 && base32? "?" == none)
  check "PalmDOC" (palmdoc (bytes [97, 98, 99, 0x80, 0x18, 0xe1, 2, 1, 2]) == "abcabc a".toUTF8 ++ bytes [1, 2])
  check "PalmDOC leads nowhere" ((palmdoc (bytes [0xbf, 0xff, 97])).size ≤ 11)
  let mut noise := ByteArray.empty
  let mut seed := 1
  for _ in [0:70000] do
    seed := scramble seed
    noise := noise.push (seed / 2 ^ 40 % 7 + 97).toUInt8
  for (name, data) in [("nothing", ByteArray.empty), ("a letter", "a".toUTF8), ("one letter often", ⟨Array.replicate 100000 97⟩), ("noise", noise)] do
    let packed := deflate data
    check s!"deflate and back: {name}" (inflate? packed data.size == some data)
    check s!"no more than allowed: {name}" (data.isEmpty || inflate? packed (data.size - 1) != some data)
  -- Made by another program, with codes of its own.
  let digits := "158ec101c0300802576104516b74ffc50a2f1205bc00d13870901f6ad087692cc10830a5dddaca71b2c8939f740f952dbfd2f2754bb7f1e5e17b83916fa44fffa7f96a7ff2ddb85741861a4855d19d4c95b37ca57deef3dd31c098e48988db661061862968e28c435634b283225322c7afe7d97a7bf29513a57e438bbcd457bdfc01".toList.map fun c => if c.isDigit then c.toNat - 48 else c.toNat - 87
  let rec pairs : List Nat → List UInt8 | a :: b :: rest => (16 * a + b).toUInt8 :: pairs rest | _ => []
  check "inflate" (inflate? (bytes (pairs digits)) 1000 == some (" ".intercalate ((List.range 60).map fun i => toString (i * i))).toUTF8)
  check "CRC-32" (Zip.crc32 "123456789".toUTF8 == 0xcbf43926)
  check "entities" (Entities.decode "&lt;&eacute;&#8212;&#x41;&nope; &amp;amp; AT&T" == "<é—A&nope; &amp; AT&T")
  check "escapes" (Entities.escape "<a & \"b\">\x01" == "&lt;a &amp; &quot;b&quot;&gt;")
  check "no letter is lost between sentences" (["One. Two! Three?  Four", "", " ", "Mr. X… “Yes.” No"].all fun s => String.join (Html.sentences s) == s)
  check "tails of records" (textEnd (bytes [1, 2, 3, 0]) 1 == 3 && textEnd (bytes [1, 2, 3, 2]) 1 == 1 && textEnd .empty 0xffff == 0)

  let page := "<html><body><h1>One</h1><p>First. Second.</p><a></a><P CLASS=x class=y>Blå<br>bær &amp; more<mbp:pagebreak/><p>Next <b>page</body></html>"
  let made ← IO.ofExcept (Convert.convert (book page) "file")
  check "a book" (made.has "PK" && made.findText Epub.signature 0 + Epub.signature.utf8ByteSize == made.size)
  check "the same each time" ((Convert.convert (book page) "file").toOption == some made)
  check "copy protection" (refused (Convert.convert (book page (lock := 2)) "file") "protection")
  check "unknown compression" (refused (Convert.convert (book page (compression := 9)) "file") "")
  check "cut short" (refused (Convert.convert ((book page).extract 0 300) "file") "cut short")
  check "not a book" (refused (Convert.convert "hello".toUTF8 "file") "" && refused (Convert.convert .empty "file") "")
  let f ← IO.ofExcept (Pdf.File.read pdf)
  let pages := f.pages
  check "pages of a PDF" (pages.size == 3 && (f.bookmarks pages).map (fun b => (b.title, b.page)) == #[("Start", 0), ("Å", 2)])
  let laid := pages.map fun p => { lines := Reflow.lines (f.drawing p {}).glyphs, width := 400, height := 800 : Reflow.Page }
  let paragraphs := (Reflow.paragraphs laid).toList.map fun p => String.join (p.runs.toList.map (·.text))
  check "headers, hyphens and paragraphs" (match paragraphs with
    | [a, b, c] => a.startsWith "It starts here xx" && a.endsWith "known." && (a.splitOn "identified").length == 2 && a.contains '-' && b.startsWith "Another" && b.endsWith " end (really)." && c == "Three."
    | _ => false)
  check "a PDF" ((Convert.convert pdf "file").toOption.any (·.has "PK"))
  check "locked and cut PDFs" (refused (Convert.convert (pdf ++ "trailer <</Encrypt 1 0 R>>".toUTF8) "file") "protection" && refused (Convert.convert (pdf.extract 0 1200) "file") "")
  -- Whatever is in a file, there has to be an answer.
  let good := book page
  let mut answers := 0
  for _ in [0:3000] do
    let mut bad := good
    for _ in [0:4] do
      seed := scramble seed
      bad := bad.set! (seed / 2 ^ 32 % bad.size) (seed / 2 ^ 24).toUInt8
    match Convert.convert bad "file" with
    | .ok b => if b.has "PK" then answers := answers + 1
    | .error e => if !e.isEmpty then answers := answers + 1
  check "damage" (answers == 3000)
  answers := 0
  for _ in [0:500] do
    let mut bad := pdf
    for _ in [0:6] do
      seed := scramble seed
      bad := bad.set! (seed / 2 ^ 32 % bad.size) (seed / 2 ^ 24).toUInt8
    match Convert.convert bad "file" with
    | .ok b => if b.has "PK" then answers := answers + 1
    | .error e => if !e.isEmpty then answers := answers + 1
  check "damaged PDFs" (answers == 500)

  check "only this device" (["127.0.0.1", "127.0.0.1:8437", "localhost", "localhost:8437"].all Server.isHere &&
    !["", "evil.com", "evil.com:8437", "127.0.0.1.evil.com", "127.0.0.1:80"].any Server.isHere)

  IO.FS.withTempDir fun dir => do
    let root := dir.toString
    IO.FS.createDirAll s!"{root}/sub"
    IO.FS.createDirAll s!"{root}/.kobo"
    IO.FS.writeBinFile s!"{root}/sub/a.mobi" good
    IO.FS.writeBinFile s!"{root}/.kobo/hidden.mobi" good
    IO.FS.writeBinFile s!"{root}/taken.azw3" good
    IO.FS.writeFile s!"{root}/taken.kepub.epub" "mine"
    let paths := return (← Catalogue.list root).toList.map fun b => (b.path, b.title, b.status == .converted)
    check "the list" ((← paths) == [("sub/a.mobi", "Blå & bær", false), ("taken.azw3", "Blå & bær", true)])
    check "converting" ((← Catalogue.convert root "sub/a.mobi") == "sub/a.kepub.epub" && (← Catalogue.ours s!"{root}/sub/a.kepub.epub"))
    check "converting again" ((← Catalogue.convert root "sub/a.mobi") == "sub/a.kepub.epub")
    let kept ← try discard (Catalogue.convert root "taken.azw3"); pure false catch _ => pure true
    check "other books are not replaced" (kept && (← IO.FS.readFile s!"{root}/taken.kepub.epub") == "mine")
    Catalogue.move root "sub/a.mobi" true
    let away := ".kobold/originals/sub/a.mobi.original"
    check "put away" ((← paths).contains (away, "Blå & bær", true) && !(← System.FilePath.pathExists s!"{root}/sub/a.mobi"))
    Catalogue.move root away false
    check "brought back" ((← IO.FS.readBinFile s!"{root}/sub/a.mobi") == good)
  return 0
