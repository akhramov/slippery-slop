import Ytunes.Sys

/-! Reads titles, artists, durations and so on from audio files, holding only the text in memory. -/

namespace Tags

inductive Codec | mp3 | aac | alac | wav | aiff | flac | vorbis | opus
deriving BEq, Inhabited

def Codec.name : Codec → String
  | mp3 => "mp3" | aac => "aac" | alac => "alac" | wav => "wav" | aiff => "aiff" | flac => "flac" | vorbis => "vorbis" | opus => "opus"

def Codec.all : List Codec := [mp3, aac, alac, wav, aiff, flac, vorbis, opus]
def Codec.parse (s : String) : Codec := (all.find? (·.name == s)).getD mp3

structure Meta where
  codec : Option Codec := none
  title : String := ""
  artist : String := ""
  album : String := ""
  albumArtist : String := ""
  genre : String := ""
  composer : String := ""
  year : Nat := 0
  track : Nat × Nat := (0, 0)
  disc : Nat × Nat := (0, 0)
  ms : Nat := 0
  kbps : Nat := 0
  rate : Nat := 0
  vbr : Bool := false

private def maxText : Nat := 65536

private def genres : List String := "Blues,Classic Rock,Country,Dance,Disco,Funk,Grunge,Hip-Hop,Jazz,Metal,New Age,Oldies,Other,Pop,R&B,Rap,Reggae,Rock,Techno,Industrial,Alternative,Ska,Death Metal,Pranks,Soundtrack,Euro-Techno,Ambient,Trip-Hop,Vocal,Jazz+Funk,Fusion,Trance,Classical,Instrumental,Acid,House,Game,Sound Clip,Gospel,Noise,Alternative Rock,Bass,Soul,Punk,Space,Meditative,Instrumental Pop,Instrumental Rock,Ethnic,Gothic,Darkwave,Techno-Industrial,Electronic,Pop-Folk,Eurodance,Dream,Southern Rock,Comedy,Cult,Gangsta,Top 40,Christian Rap,Pop/Funk,Jungle,Native American,Cabaret,New Wave,Psychedelic,Rave,Showtunes,Trailer,Lo-Fi,Tribal,Acid Punk,Acid Jazz,Polka,Retro,Musical,Rock & Roll,Hard Rock,Folk,Folk-Rock,National Folk,Swing,Fast Fusion,Bebop,Latin,Revival,Celtic,Bluegrass,Avantgarde,Gothic Rock,Progressive Rock,Psychedelic Rock,Symphonic Rock,Slow Rock,Big Band,Chorus,Easy Listening,Acoustic,Humour,Speech,Chanson,Opera,Chamber Music,Sonata,Symphony,Booty Bass,Primus,Porn Groove,Satire,Slow Jam,Club,Tango,Samba,Folklore,Ballad,Power Ballad,Rhythmic Soul,Freestyle,Duet,Punk Rock,Drum Solo,A Cappella,Euro-House,Dance Hall,Goa,Drum & Bass,Club-House,Hardcore,Terror,Indie,BritPop,Afro-Punk,Polsk Punk,Beat,Christian Gangsta Rap,Heavy Metal,Black Metal,Crossover,Contemporary Christian,Christian Rock,Merengue,Salsa,Thrash Metal,Anime,JPop,Synthpop".splitOn ","

private def bytes (s : String) : ByteArray := s.foldl (fun b c => b.push c.toNat.toUInt8) .empty
/-- Whether `s` stands at `o`; its characters mean bytes. -/
private def has (b : ByteArray) (o : Nat) (s : String) : Bool := b.extract o (o + s.length) == bytes s
private def at_ (b : ByteArray) (o : Nat) : Nat := if h : o < b.size then b[o].toNat else 0
private def be (b : ByteArray) (o n : Nat) : Nat := n.fold (init := 0) fun i _ v => v * 256 + at_ b (o + i)
private def le (b : ByteArray) (o n : Nat) : Nat := n.fold (init := 0) fun i _ v => v * 256 + at_ b (o + n - 1 - i)
private def synchsafe (b : ByteArray) (o : Nat) : Nat := (4).fold (init := 0) fun i _ v => v * 128 + at_ b (o + i) % 128

abbrev M := ReaderT File (StateT Meta IO)

private def rd (at_ n : Nat) : M ByteArray := do Sys.readAt (← read) at_ n
private def fileSize : M Nat := do os.size (← read)

private def genre (v : String) : String :=
  let known (n : String) : String := if n.isNat then genres.getD n.toNat! v else v
  if v.startsWith "(" then
    match (String.ofList (v.toList.drop 1)).splitOn ")" with
    | n :: rest => let rest := ")".intercalate rest; if rest == "" then known n else rest
    | [] => v
  else known v

private def pair (s : String) (old : Nat × Nat) : Nat × Nat :=
  match s.splitOn "/" with
  | _ :: t :: _ => (Text.number s, Text.number t)
  | _ => (Text.number s, old.2)

private def set (name value : String) : M Unit := do
  let v := Text.clean value
  if v == "" then return
  modify fun m => match name with
    | "TITLE" => { m with title := v }
    | "ARTIST" => { m with artist := v }
    | "ALBUM" => { m with album := v }
    | "ALBUMARTIST" | "ALBUM ARTIST" => { m with albumArtist := v }
    | "GENRE" => { m with genre := genre v }
    | "COMPOSER" => { m with composer := v }
    | "DATE" | "YEAR" => { m with year := Text.number v }
    | "TRACKNUMBER" => { m with track := pair v m.track }
    | "TRACKTOTAL" | "TOTALTRACKS" => { m with track := (m.track.1, Text.number v) }
    | "DISCNUMBER" => { m with disc := pair v m.disc }
    | "DISCTOTAL" | "TOTALDISCS" => { m with disc := (m.disc.1, Text.number v) }
    | _ => m

/-! ### ID3 (MP3, sometimes WAV and AIFF) -/

private def latin1 (b : ByteArray) : String := b.foldl (fun s x => s.push (Char.ofNat x.toNat)) ""

private def utf16 (b : ByteArray) (big : Bool) : String := Id.run do
  let (big, start) := if has b 0 "\xff\xfe" then (false, 2) else if has b 0 "\xfe\xff" then (true, 2) else (big, 0)
  let mut s := ""
  let mut high := 0
  for i in [0:(b.size - start) / 2] do
    let u := (if big then be else le) b (start + 2 * i) 2
    if 0xd800 ≤ u && u < 0xdc00 then high := u
    else if 0xdc00 ≤ u && u < 0xe000 then s := s.push (Char.ofNat (0x10000 + high % 1024 * 1024 + u % 1024))
    else s := s.push (Char.ofNat u)
  return s

private def id3Text (b : ByteArray) : String :=
  let r := b.extract 1 b.size
  let s := match at_ b 0 with
    | 0 => latin1 r
    | 1 => utf16 r false
    | 2 => utf16 r true
    | _ => Sys.utf8 r
  -- Several values may follow each other; the first will do.
  String.ofList (s.toList.takeWhile (· != '\x00'))

private def frameNames : List (String × String) :=
  [("TIT2", "TITLE"), ("TT2", "TITLE"), ("TPE1", "ARTIST"), ("TP1", "ARTIST"), ("TPE2", "ALBUMARTIST"), ("TP2", "ALBUMARTIST"),
   ("TALB", "ALBUM"), ("TAL", "ALBUM"), ("TCON", "GENRE"), ("TCO", "GENRE"), ("TCOM", "COMPOSER"), ("TCM", "COMPOSER"),
   ("TYER", "DATE"), ("TDRC", "DATE"), ("TYE", "DATE"), ("TRCK", "TRACKNUMBER"), ("TRK", "TRACKNUMBER"),
   ("TPOS", "DISCNUMBER"), ("TPA", "DISCNUMBER")]

/-- Removes the zeros put after 0xff to keep old players from seeing a sync pattern. -/
private def resync (b : ByteArray) : ByteArray :=
  (b.foldl (fun (out, last) c => (if last == 0xff && c == 0 then out else out.push c, c)) (ByteArray.empty, (0 : UInt8))).1

/-- Returns where the audio starts. -/
private def id3v2 (start : Nat) : M Nat := do
  let h ← rd start 10
  unless has h 0 "ID3" do return start
  let version := at_ h 3
  let flags := at_ h 5
  let stop := start + 10 + synchsafe h 6
  let mut p := start + 10
  if flags &&& 0x40 != 0 && version > 2 then
    let e ← rd p 4
    p := p + if version == 3 then be e 0 4 + 4 else synchsafe e 0
  let head := if version == 2 then 6 else 10
  while p + head < stop do
    let h ← rd p head
    if at_ h 0 == 0 then break
    let size := if version == 2 then be h 3 3 else if version == 3 then be h 4 4 else synchsafe h 4
    p := p + head
    let id := latin1 (h.extract 0 (if version == 2 then 3 else 4))
    if let some name := frameNames.lookup id then
      if size > 0 && size ≤ maxText then
        let mut b ← rd p size
        if version == 4 && at_ h 9 &&& 1 != 0 then b := b.extract 4 b.size -- data length indicator
        if flags &&& 0x80 != 0 || (version == 4 && at_ h 9 &&& 2 != 0) then b := resync b
        set name (id3Text b)
    p := p + size
  return stop + if flags &&& 0x10 != 0 then 10 else 0

private def id3v1 : M Unit := do
  let len ← fileSize
  if len < 128 then return
  let b ← rd (len - 128) 128
  unless has b 0 "TAG" do return
  let text (o n : Nat) := Text.clean (String.ofList ((latin1 (b.extract o (o + n))).toList.takeWhile (· != '\x00')))
  let either (a b : String) := if a == "" then b else a
  modify fun m => { m with
    title := either m.title (text 3 30), artist := either m.artist (text 33 30), album := either m.album (text 63 30)
    year := if m.year == 0 then Text.number (text 93 4) else m.year
    track := if m.track.1 == 0 && at_ b 125 == 0 then (at_ b 126, m.track.2) else m.track
    genre := either m.genre (genres.getD (at_ b 127) "") }

/-! ### MPEG audio -/

private structure Frame where
  len : Nat
  samples : Nat
  rate : Nat
  kbps : Nat
  side : Nat

private def rates : Array (Array Nat) := #[
  #[32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448],
  #[32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384],
  #[32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320],
  #[32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256],
  #[8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160]]

private def frame (b : ByteArray) (o : Nat) : Option Frame := do
  guard (at_ b o == 0xff && at_ b (o + 1) &&& 0xe0 == 0xe0 && o + 4 ≤ b.size)
  let version := at_ b (o + 1) / 8 % 4 -- 3 = MPEG-1, 2 = MPEG-2, 0 = 2.5
  let layer := at_ b (o + 1) / 2 % 4 -- 3 = layer I, 1 = layer III
  let bi := at_ b (o + 2) / 16
  let ri := at_ b (o + 2) / 4 % 4
  guard (version != 1 && layer != 0 && bi != 0 && bi != 15 && ri != 3)
  let v1 := version == 3
  let row := if v1 then 3 - layer else if layer == 3 then 3 else 4
  let kbps := rates[row]![bi - 1]!
  let rate := #[44100, 48000, 32000][ri]! / (if v1 then 1 else if version == 2 then 2 else 4)
  let pad := at_ b (o + 2) / 2 % 2
  let samples := if layer == 3 then 384 else if layer == 1 && !v1 then 576 else 1152
  let len := if layer == 3 then (12000 * kbps / rate + pad) * 4 else samples / 8 * 1000 * kbps / rate + pad
  let mono := at_ b (o + 3) / 64 == 3
  return { len, samples, rate, kbps, side := if v1 then (if mono then 17 else 32) else if mono then 9 else 17 }

/-- A real frame is followed by another one; a lone sync pattern is noise. -/
private partial def findFrame (b : ByteArray) (i : Nat) : Option (Nat × Frame) :=
  if i + 4 ≥ b.size then none else
    let good := (frame b i).filter fun f =>
      i + f.len + 4 > b.size || ((frame b (i + f.len)).any (·.rate == f.rate))
    match good with
    | some f => some (i, f)
    | none => findFrame b (i + 1)

private def mpeg (start : Nat) : M Unit := do
  let b ← rd start 32768
  let some (i, f) := findFrame b 0 | throw (IO.userError "not an audio file")
  let audio := (← fileSize) - (start + i)
  let x := i + 4 + f.side
  let (frames, vbr) :=
    if (has b x "Xing" || has b x "Info") && at_ b (x + 7) % 2 == 1 then (be b (x + 8) 4, has b x "Xing")
    else if has b (i + 36) "VBRI" then (be b (i + 50) 4, true)
    else (0, false)
  let ms := if frames > 0 then frames * f.samples * 1000 / f.rate else audio * 8 / f.kbps
  modify ({ · with codec := some .mp3, rate := f.rate, vbr, ms, kbps := if frames > 0 then audio * 8 / max ms 1 else f.kbps })
  id3v1

/-! ### MP4 -/

/-- Walks the boxes in `start..stop`, calling `on name bodyStart bodyStop`. -/
private partial def boxes (start stop : Nat) (on : String → Nat → Nat → M Unit) : M Unit := do
  if start + 8 > stop then return
  let h ← rd start 16
  let (size, head) := match be h 0 4 with
    | 0 => (stop - start, 8)
    | 1 => (be h 8 8, 16)
    | n => (n, 8)
  if size < head || start + size > stop then return
  on (latin1 (h.extract 4 8)) (start + head) (start + size)
  boxes (start + size) stop on

private def mp4Tag (tag : String) (b : ByteArray) : M Unit := do
  let text := Sys.utf8 b
  match tag with
  | "\u00a9nam" => set "TITLE" text
  | "\u00a9ART" => set "ARTIST" text
  | "\u00a9alb" => set "ALBUM" text
  | "aART" => set "ALBUMARTIST" text
  | "\u00a9gen" => set "GENRE" text
  | "gnre" => set "GENRE" (toString (be b 0 2 - 1))
  | "\u00a9wrt" => set "COMPOSER" text
  | "\u00a9day" => set "DATE" text
  | "trkn" => modify ({ · with track := (be b 2 2, be b 4 2) })
  | "disk" => modify ({ · with disc := (be b 2 2, be b 4 2) })
  | _ => pure ()

private partial def mp4 (start stop : Nat) : M Unit := boxes start stop fun name a e => do
  match name with
  | "moov" | "trak" | "mdia" | "minf" | "stbl" | "udta" => mp4 a e
  | "meta" => mp4 (a + 4) e
  | "ilst" => boxes a e fun tag a e => boxes a e fun inner a e => do
      if inner == "data" && e - a > 8 && e - a < maxText then
        let b ← rd a (e - a)
        mp4Tag tag (b.extract 8 b.size)
  | "mvhd" => do
      let b ← rd a 32
      let (scale, len) := if at_ b 0 == 1 then (be b 20 4, be b 24 8) else (be b 12 4, be b 16 4)
      modify ({ · with ms := len * 1000 / max scale 1 })
  | "stsd" => do
      let b ← rd a 44
      let codec := if has b 12 "mp4a" then some Codec.aac else if has b 12 "alac" then some .alac else none
      if codec.isSome then modify ({ · with codec, rate := be b 40 2 })
  | _ => pure ()

/-! ### FLAC and Ogg -/

private def comments (b : ByteArray) (start : Nat) : M Unit := do
  let mut p := start + 4 + le b start 4
  let n := le b p 4
  p := p + 4
  for _ in [0:n] do
    if p + 4 > b.size then return
    let len := le b p 4
    p := p + 4
    if len < maxText && p + len ≤ b.size then
      match (Sys.utf8 (b.extract p (p + len))).splitOn "=" with
      | k :: v@(_ :: _) => set k.toUpper ("=".intercalate v)
      | _ => pure ()
    p := p + len

private partial def flac (p : Nat) : M Unit := do
  let h ← rd p 4
  if h.size < 4 then return
  let size := be h 1 3
  match at_ h 0 % 128 with
  | 0 =>
    let b ← rd (p + 4) 18
    let rate := be b 10 3 / 16
    let samples := at_ b 13 % 16 * 2 ^ 32 + be b 14 4
    modify ({ · with rate, ms := samples * 1000 / max rate 1 })
  | 4 => comments (← rd (p + 4) (min size 1048576)) 0
  | _ => pure ()
  if at_ h 0 < 128 then flac (p + 4 + size)

private partial def lastPage (b : ByteArray) (i : Nat) : Option Nat :=
  if has b i "OggS" then some i else if i == 0 then none else lastPage b (i - 1)

private def ogg : M Unit := do
  -- The first two packets hold the stream parameters and the comments.
  let mut packets : Array ByteArray := #[]
  let mut cur := ByteArray.empty
  let mut p := 0
  while packets.size < 2 && cur.size < 1048576 do
    let h ← rd p 282
    if h.size < 28 || !has h 0 "OggS" then break
    let segments := at_ h 26
    p := p + 27 + segments
    for i in [0:segments] do
      let s := at_ h (27 + i)
      cur := cur ++ (← rd p s)
      p := p + s
      if s < 255 then
        packets := packets.push cur
        cur := .empty
  let #[id, tags] := packets.extract 0 2 | throw (IO.userError "damaged Ogg file")
  let mut skip := 0
  if has id 0 "OpusHead" then
    modify ({ · with codec := some .opus, rate := 48000 })
    skip := le id 10 2
    comments tags 8
  else if has id 0 "\x01vorbis" then
    modify ({ · with codec := some .vorbis, rate := le id 12 4 })
    comments tags 7
  else throw (IO.userError "unknown Ogg codec")
  -- The last page knows the total number of samples.
  let len ← fileSize
  let tail ← rd (len - min len 66000) 66000
  if let some q := lastPage tail tail.size then
    let samples := le tail (q + 6) 8
    if samples < 2 ^ 62 then modify fun m => { m with ms := (samples - skip) * 1000 / max m.rate 1 }

/-! ### WAV and AIFF -/

private def infoNames : List (String × String) :=
  [("INAM", "TITLE"), ("IART", "ARTIST"), ("IPRD", "ALBUM"), ("IGNR", "GENRE"), ("ICRD", "DATE"), ("IPRT", "TRACKNUMBER"), ("ITRK", "TRACKNUMBER")]

private def riff (aiff : Bool) : M Unit := do
  modify ({ · with codec := some (if aiff then .aiff else .wav) })
  let stop ← fileSize
  let mut p := 12
  let mut perSecond := 0
  while p + 8 ≤ stop do
    let h ← rd p 8
    let size := (if aiff then be else le) h 4 4
    p := p + 8
    match latin1 (h.extract 0 4) with
    | "fmt " =>
      let b ← rd p 16
      perSecond := le b 8 4
      modify ({ · with rate := le b 4 4 })
    | "data" => let v := perSecond; modify ({ · with ms := size * 1000 / max v 1 })
    | "COMM" =>
      let b ← rd p 18
      -- The rate is an 80-bit float.
      let exp := be b 8 2 % 32768
      let rate := if 16383 ≤ exp && exp ≤ 16414 then be b 10 4 >>> (16414 - exp) else 44100
      modify ({ · with rate, ms := be b 2 4 * 1000 / max rate 1 })
    | "id3 " | "ID3 " => discard (id3v2 p)
    | "LIST" =>
      if size < maxText then
        let b ← rd p size
        if has b 0 "INFO" then
          let mut q := 4
          while q + 8 ≤ b.size do
            let n := le b (q + 4) 4
            if let some name := infoNames.lookup (latin1 (b.extract q (q + 4))) then
              set name (String.ofList ((Sys.utf8 (b.extract (q + 8) (q + 8 + n))).toList.filter (· != '\x00')))
            q := q + 8 + n + n % 2
    | _ => pure ()
    p := p + size + size % 2

private def any : M Unit := do
  -- FLAC files sometimes carry an ID3 tag in front as well.
  let start ← id3v2 0
  let h ← rd start 12
  if has h 0 "fLaC" then
    modify ({ · with codec := some .flac })
    flac (start + 4)
  else if has h 0 "OggS" then ogg
  else if has h 0 "RIFF" && has h 8 "WAVE" then riff false
  else if has h 0 "FORM" then riff true
  else if has h 4 "ftyp" then
    mp4 0 (← fileSize)
    if (← get).codec.isNone then throw (IO.userError "no playable audio inside")
  else mpeg start

def supported (name : String) : Bool :=
  match (name.splitOn ".").reverse with
  | ext :: _ :: _ => ["mp3", "m4a", "m4b", "mp4", "aac", "wav", "aif", "aiff", "flac", "ogg", "oga", "opus"].contains ext.toLower
  | _ => false

/-- Fails for files that are not audio of a known kind. -/
def readFile (path : String) : IO Meta := do
  let ((_, m), size) ← Sys.withFile path fun h => return (← (any.run h).run {}, ← os.size h)
  let stem := (System.FilePath.fileStem path).getD path
  return { m with
    kbps := if m.kbps == 0 && m.ms > 0 then size * 8 / m.ms else m.kbps
    title := if m.title == "" then Text.clean stem else m.title
    albumArtist := if m.albumArtist == m.artist then "" else m.albumArtist }

end Tags
