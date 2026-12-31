import Ytunes.Device
import Ytunes.Itdb
import Ytunes.Lastfm
open Itdb

private def check (name : String) (ok : Bool) : IO Unit := do
  unless ok do throw (IO.userError s!"FAILED: {name}")
  IO.println s!"ok  {name}"

private def fw (s : String) : ByteArray :=
  ⟨(Array.range 8).map fun i => ((Text.parseHex (String.ofList ((s.toList.drop (2 * i)).take 2))).getD 0).toUInt8⟩

def main (args : List String) : IO UInt32 := do
  check "accents are composed" (Text.clean " Bla\u030a\tba\u030ar\n" == "Blå bår")
  let sorted := (#["Åge", "Zebra", "Ærlig", "Øystein", "abba", "«Ane»", "The Beatles"].map fun s => (Text.sortKey s true, s)).qsort (·.1 < ·.1)
  check "Norwegian order" (sorted.map (·.2) == #["abba", "«Ane»", "The Beatles", "Zebra", "Ærlig", "Øystein", "Åge"])
  check "index letters" (Text.indexLetter (Text.sortKey "øl" true) == 0xD8 && Text.indexLetter "99" == 48 && Text.indexLetter "кино" == 0x41A)
  check "SHA-1" (Text.hex (Sha1.hash "abc".toUTF8) == "a9993e364706816aba3e25717850c26c9cd0d89d")
  check "SHA-1, two blocks" (Text.hex (Sha1.hash "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq".toUTF8) == "84983e441c3bd26ebaae4aa1f95129e5e54670f1")
  check "HMAC" (Text.hex (Sha1.hmac "Jefe".toUTF8 "what do ya want for nothing?".toUTF8) == "effcdf6ae5eb2fa2d27416d5f184df9c259a7c79")
  check "MD5" (Text.hex (Md5.hash "".toUTF8) == "d41d8cd98f00b204e9800998ecf8427e" && Text.hex (Md5.hash "abc".toUTF8) == "900150983cd24fb0d6963f7d28e17f72" &&
    Text.hex (Md5.hash "12345678901234567890123456789012345678901234567890123456789012345678901234567890".toUTF8) == "57edf4a22be3c955ac49da2e2107b67a")
  let ip (s : String) := (Http.address? s).map fun | .v4 b => b.toArray.toList | .v6 b => b.toArray.toList
  check "addresses" (ip "10.0.0.255" == some [10, 0, 0, 255] && ip "256.1.1.1" == none && ip "example.com" == none &&
    ip "[::1]" == some (List.replicate 15 0 ++ [1]) && ip "fe80::a:b" == some ([0xfe, 0x80] ++ List.replicate 10 0 ++ [0, 10, 0, 11]))
  let (s, inv) := sboxes
  check "S-box" (s.toList.take 2 == [0x63, 0x7c] && s.get! 0x53 == 0xed && s.get! 255 == 0x16 && inv.get! 0 == 0x52 && inv.get! 255 == 0x7d)
  -- The shortcuts must agree with the long way on every short text over these letters.
  let letters := [' ', 'a', '\t', '~', 'å', '\u030a', '\x7f']
  let words := (List.range 5).foldl (fun (all, last) _ => let next := last.flatMap fun w => letters.map w.push; (all ++ next, next)) ([""], [""]) |>.1
  check "tidy text is left alone" (words.all fun w => Text.clean w == Text.tidy w)
  let few := words.take 400
  check "looking for text" (few.all fun a => few.all fun b => Text.contains a b == (b == "" || (a.splitOn b).length > 1))
  let named (p : String) (podcast := none) := (makeTrack { id := 1, key := 0, kind := .mp3, path := p, title := "x", podcast }).key
  check "own files" (named "iPod_Control/Music/F00/YT0123456789abCDEF.mp3" == some 0x0123456789abcdef && named "YT0123456789abcdef" == some 0x0123456789abcdef &&
    named "F00/YT0123456789abcde.mp3" == none && named "F00/XT0123456789abcdef.mp3" == none && named "YT0123456789abcdef/ABCD.mp3" == none && named "" == none)
  let messy := makeTrack { id := 1, key := 0, kind := .mp3, path := "a", title := "Some  Song ", artist := " A\u030ase", album := "Bla\u030a " }
  check "stray spaces do not make another song" (identity messy == identityOf "Some Song" "Åse" "Blå" && identity messy != identityOf "Some" "Åse" "Blå")
  check "clock in winter" (Device.clockData 1798725005 3600 false == [0x07, 0xea, 0x01, 0x6c, 4, 14, 50, 5, 0, 0, 0, 0])
  check "clock in a leap year" (Device.clockData 1719792000 7200 true == [0x07, 0xe8, 0, 182, 8, 2, 0, 0, 1, 0, 0, 0])
  check "clock west of UTC" (Device.clockData 1767225600 (-12600) false == [0x07, 0xe9, 0x01, 0x6c, 242, 20, 30, 0, 0, 0, 0, 0])
  let bad (b : ByteArray) := match parse b with | .error _ => true | .ok _ => false
  check "damage is refused" (bad "garbage garbage garbage".toUTF8 && bad ⟨#[109, 104, 98, 100, 16, 0, 0, 0, 255, 255, 0, 0]⟩ && !bad .empty)
  match args with
  | [old, new, guid] => do
    -- Drops the first song of a real database, adds two songs and a podcast, and plays one.
    let old ← IO.FS.readBinFile old
    let db ← IO.ofExcept (parse old)
    let id := db.nextId
    let song (i : UInt32) (title artist album : String) (podcast := none) : Track := makeTrack
      { id := id + i, key := 0x1234 + i.toUInt64, kind := .mp3, path := s!"iPod_Control/Music/F0{i}/YT{Text.pad4 0}00000000000{i}.mp3",
        title, artist, album, size := 1000, ms := 61000, kbps := 128, year := 2020, podcast }
    let change : Change := {
      old := db, firewire := fw guid, now := macTime 1798633800 3600, nordic := true, random := 7
      new := #[song 0 "Østavind 😀" "Åse" "Blåbær", song 1 "Podkast" "NRK" "Oppdatert" (some ("https://example.com/a.mp3", 5)), song 2 "Ny" "Åse" "Blåbær"]
      remove := (db.tracks.extract 0 1).foldl (fun s t => s.insert t.id) {}
      plays := db.tracks.mapIdx fun i _ => { count := if i == 1 then 3 else 0, last := 99, bookmark := 0, rating := some 80, skips := 0, lastSkip := 0 } }
    let (b, moved) ← IO.ofExcept (write change)
    let again ← IO.ofExcept (parse b)
    check "tracks after the change" (again.tracks.size == db.tracks.size - min 1 db.tracks.size + 3)
    check "positions" (moved.toList.take 3 == [none, some 0, some 1].take db.tracks.size)
    check "emoji survive" (again.tracks.any (·.string TITLE == "Østavind 😀"))
    IO.FS.writeBinFile new b
  | _ => pure ()
  return 0
