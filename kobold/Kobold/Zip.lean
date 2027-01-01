import Kobold.Deflate

/-! Writing zip files. -/

namespace Zip

private def table : Array UInt32 := (Array.range 256).map fun i => go 8 i.toUInt32
where
  go : Nat → UInt32 → UInt32
    | 0, c => c
    | n + 1, c => go n (if c &&& 1 == 1 then (0xedb88320 : UInt32) ^^^ c >>> 1 else c >>> 1)

def crc32 (b : ByteArray) : UInt32 :=
  ~~~ b.foldl (init := 0xffffffff) fun c x => table.getD ((c ^^^ x.toUInt32) &&& 0xff).toNat 0 ^^^ c >>> 8

structure Archive where
  out : ByteArray := .empty
  directory : ByteArray := .empty
  count : Nat := 0

/-- Adds a file. Pictures are compressed already, so `pack` is for the rest. They are all from the first of
January 1980: the same book always gives the same file. -/
def Archive.add (z : Archive) (name : String) (data : ByteArray) (pack := true) : Archive :=
  let packed := if pack then Deflate.deflate data else data
  let (method, body) := if packed.size < data.size then (8, packed) else (0, data)
  -- Version 2.0, and names in UTF-8.
  let about := ((((ByteArray.empty.le 2 20).le 2 0x800).le 2 method).le 2 0).le 2 33
  let about := ((about.le 4 (crc32 data).toNat).le 4 body.size).le 4 data.size
  let about := (about.le 2 name.utf8ByteSize).le 2 0
  let start := z.out.size
  { out := z.out ++ "PK\x03\x04".toUTF8 ++ about ++ name.toUTF8 ++ body
    directory := (z.directory ++ "PK\x01\x02\x14\x00".toUTF8 ++ about).le 10 0 |>.le 4 start |> (· ++ name.toUTF8)
    count := z.count + 1 }

/-- The comment is the very end of the file. -/
def Archive.finish (z : Archive) (comment : String) : ByteArray :=
  let tail := (((("PK\x05\x06".toUTF8.le 4 0).le 2 z.count).le 2 z.count).le 4 z.directory.size).le 4 z.out.size
  z.out ++ z.directory ++ tail.le 2 comment.utf8ByteSize ++ comment.toUTF8

end Zip
