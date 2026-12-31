import Std.Data.HashMap
import Ytunes.Sys

/-!
Draws letters from TrueType outlines.

The fonts are attached to the end of the program file and only the outlines of letters that are
drawn get read. Finished letters are kept as small bitmaps.
-/

namespace Font

/-- A font's bytes. Tables that are needed all the time are kept, outlines are fetched. -/
private structure Part where
  data : ByteArray
  base : Nat

private def u8 (f : Part) (o : Nat) : Nat := if o < f.base then 0 else (f.data[o - f.base]?.map UInt8.toNat).getD 0
private def u16 (f : Part) (o : Nat) : Nat := u8 f o * 256 + u8 f (o + 1)
private def i16 (f : Part) (o : Nat) : Int := let v := u16 f o; if v ≥ 32768 then (v : Int) - 65536 else v
private def u32 (f : Part) (o : Nat) : Nat := u16 f o * 65536 + u16 f (o + 2)

private structure Font where
  /-- Where the font starts in the program file. -/
  start : Nat
  units : Float
  longLoca : Bool
  metrics : Nat
  glyf : Nat
  cmap : Part
  loca : Part
  hmtx : Part

/-- Fetches part of the program file, addressed as in the font. -/
private def fetch (start o n : Nat) : IO Part := do
  return ⟨← Sys.withFile os.self fun h => Sys.readAt h (start + o) n, o⟩

private def load (start : Nat) : IO Font := do
  let dir ← fetch start 0 1024
  let find (name : String) : Nat × Nat := Id.run do
    let want := name.toList.foldl (fun n c => n * 256 + c.toNat) 0
    for i in [0:u16 dir 4] do
      if u32 dir (12 + 16 * i) == want then return (u32 dir (20 + 16 * i), u32 dir (24 + 16 * i))
    return (0, 0)
  let part (name : String) : IO Part := let (o, n) := find name; fetch start o n
  let head ← part "head"
  let hhea ← part "hhea"
  let maps ← fetch start (find "cmap").1 256
  let mut sub := 0
  for i in [0:u16 maps (maps.base + 2)] do
    let o := maps.base + u32 maps (maps.base + 8 + 8 * i)
    if u16 (← fetch start o 4) o == 4 then sub := o
  let cmap ← fetch start sub (u16 (← fetch start sub 4) (sub + 2))
  return { start, units := (u16 head (head.base + 18)).toFloat, longLoca := u16 head (head.base + 50) == 1, metrics := u16 hhea (hhea.base + 34),
           glyf := (find "glyf").1, cmap, loca := ← part "loca", hmtx := ← part "hmtx" }

/-- The two styles, found through the last 16 bytes of the program file: where each starts. -/
initialize fonts : IO.Ref (Option (Font × Font)) ← IO.mkRef none

private def style (bold : Bool) : IO Font := do
  if let some (r, b) ← fonts.get then return if bold then b else r
  let size ← Sys.withFile os.self os.size
  let tail ← fetch (size - 16) 0 16
  let r ← load (u32 tail 0 * 4294967296 + u32 tail 4)
  let b ← load (u32 tail 8 * 4294967296 + u32 tail 12)
  fonts.set (some (r, b))
  return if bold then b else r

/-- The number of a character's outline; 0 is the box for missing ones. -/
private def glyphOf (font : Font) (c : Nat) : Nat :=
  let f := font.cmap
  let t := f.base
  let n := u16 f (t + 6) / 2
  let s := Id.run do -- the first segment that ends at or after c
    let mut lo := 0
    let mut hi := n
    for _ in [0:16] do
      if lo < hi then
        let m := (lo + hi) / 2
        if u16 f (t + 14 + 2 * m) < c then lo := m + 1 else hi := m
    return lo
  let first := u16 f (t + 16 + 2 * n + 2 * s)
  if c > 0xffff || s ≥ n || first > c then 0 else
    let delta := u16 f (t + 16 + 4 * n + 2 * s)
    let at_ := t + 16 + 6 * n + 2 * s
    let range := u16 f at_
    if range == 0 then (c + delta) % 65536 else
      let g := u16 f (at_ + range + 2 * (c - first))
      if g == 0 then 0 else (g + delta) % 65536

private structure Point where
  on : Bool
  x : Float
  y : Float
deriving Inhabited

private def Point.mid (a b : Point) : Point := ⟨true, (a.x + b.x) / 2, (a.y + b.y) / 2⟩

private abbrev Line := Point × Point

/-- The lines around one closed shape. -/
private def contour (p : Array Point) (out : Array Line) : Array Line := Id.run do
  if p.size < 2 then return out
  let mut out := out
  -- Start on the outline: at the first point that is on it, or between two that are not.
  let start := (p.findIdx? (·.on)).getD 0
  let first := if p[start]!.on then p[start]! else p[start]!.mid p[p.size - 1]!
  let mut last := first
  let mut control : Option Point := none
  let curve (out : Array Line) (a c b : Point) : Array Line := Id.run do
    let mut out := out
    let mut prev := a
    for i in [1:6] do
      let t := i.toFloat / 5
      let s := 1 - t
      let q : Point := ⟨true, s * s * a.x + 2 * s * t * c.x + t * t * b.x, s * s * a.y + 2 * s * t * c.y + t * t * b.y⟩
      out := out.push (prev, q)
      prev := q
    return out
  for i in [(if p[start]!.on then 1 else 0):p.size] do
    let q := p[(start + i) % p.size]!
    match control, q.on with
    | none, true => out := out.push (last, q); last := q
    | none, false => control := some q
    | some c, true => out := curve out last c q; last := q; control := none
    | some c, false => let m := c.mid q; out := curve out last c m; last := m; control := some q
  return match control with
    | some c => curve out last c first
    | none => out.push (last, first)

/-- The outline of a letter in font units. Accented letters are put together from others. -/
private partial def outline (t : Font) (g depth : Nat) : IO (Array Line) := do
  let loca (g : Nat) := if t.longLoca then u32 t.loca (t.loca.base + 4 * g) else 2 * u16 t.loca (t.loca.base + 2 * g)
  if loca g == loca (g + 1) || depth > 4 then return #[]
  let o := t.glyf + loca g
  let f ← fetch t.start o (loca (g + 1) - loca g)
  let contours := i16 f o
  let mut p := o + 10
  let mut out := #[]
  if contours < 0 then
    let mut more := true
    while more do
      let flags := u16 f p
      let part := u16 f (p + 2)
      p := p + 4
      let (dx, dy) : Int × Int := if flags % 2 == 1 then (i16 f p, i16 f (p + 2)) else
        let s (v : Nat) : Int := if v ≥ 128 then (v : Int) - 256 else v
        (s (u8 f p), s (u8 f (p + 1)))
      p := p + if flags % 2 == 1 then 4 else 2
      let fixed (o : Nat) : Float := Float.ofInt (i16 f o) / 16384
      let (a, b, c, d, n) := if flags &&& 8 != 0 then (fixed p, 0.0, 0.0, fixed p, 2)
        else if flags &&& 0x40 != 0 then (fixed p, 0.0, 0.0, fixed (p + 2), 4)
        else if flags &&& 0x80 != 0 then (fixed p, fixed (p + 2), fixed (p + 4), fixed (p + 6), 8)
        else (1.0, 0.0, 0.0, 1.0, 0)
      p := p + n
      let move (q : Point) : Point := ⟨q.on, a * q.x + c * q.y + Float.ofInt dx, b * q.x + d * q.y + Float.ofInt dy⟩
      out := out ++ (← outline t part (depth + 1)).map fun (q, r) => (move q, move r)
      more := flags &&& 0x20 != 0
    return out
  let number := contours.toNat
  let ends := (Array.range number).map fun i => u16 f (p + 2 * i)
  let n := ends.back?.getD 0 + 1
  p := p + 2 * number
  p := p + 2 + u16 f p
  let mut flags : Array Nat := #[]
  while flags.size < n do
    let v := u8 f p
    p := p + 1
    flags := flags.push v
    if v &&& 8 != 0 then
      for _ in [0:u8 f p] do flags := flags.push v
      p := p + 1
  let coordinates (start : Nat) (short same : Nat) : Array Int × Nat := Id.run do
    let mut p := start
    let mut v : Int := 0
    let mut out := #[]
    for i in [0:n] do
      let k := flags[i]!
      if k &&& short != 0 then
        let d : Int := u8 f p
        v := v + if k &&& same != 0 then d else -d
        p := p + 1
      else if k &&& same == 0 then
        v := v + i16 f p
        p := p + 2
      out := out.push v
    return (out, p)
  let (xs, next) := coordinates p 2 16
  let (ys, _) := coordinates next 4 32
  let points := (Array.range n).map fun i => (⟨flags[i]! % 2 == 1, Float.ofInt xs[i]!, Float.ofInt ys[i]!⟩ : Point)
  let mut from_ := 0
  for e in ends do
    out := contour (points.extract from_ (e + 1)) out
    from_ := e + 1
  return out

/-- Adds a line's effect on the coverage of every pixel to its right. Summing up a row later
gives how much of each pixel is inside the outline. -/
private def addLine (a : FloatArray) (w h : Nat) (p q : Point) : FloatArray := Id.run do
  if p.y == q.y then return a
  let (dir, p, q) : Float × Point × Point := if p.y < q.y then (1.0, p, q) else (-1.0, q, p)
  let slope := (q.x - p.x) / (q.y - p.y)
  let mut a := a
  let add (a : FloatArray) (i : Nat) (v : Float) := a.set! i (a.get! i + v)
  let mut x := p.x
  for y in [p.y.floor.toUInt64.toNat:min h q.y.ceil.toUInt64.toNat] do
    let top := y.toFloat
    let dy := min (top + 1) q.y - max top p.y
    let next := x + slope * dy
    let d := dy * dir
    let (l, r) := if x < next then (x, next) else (next, x)
    let li := l.floor.toUInt64.toNat
    let ri := r.ceil.toUInt64.toNat
    let o := y * w + li
    if ri ≤ li + 1 then
      let m := (x + next) / 2 - l.floor
      a := add (add a o (d - d * m)) (o + 1) (d * m)
    else
      -- The line crosses several pixels of this row.
      let s := 1 / (r - l)
      let mut before := 0.0
      for i in [li:ri + 1] do
        -- How much of pixel i is to the right of the line, on average over the line's height.
        let e := min (i + 1).toFloat r
        let b := max i.toFloat l
        let covered := if b < e then s * (b - l + (e - b) * ((i + 1).toFloat - (e + b) / 2)) else 0
        let full := if i.toFloat ≥ r then 1.0 else covered
        a := add a (y * w + i) (d * (full - before))
        before := full
    x := next
  return a

structure Glyph where
  bits : ByteArray := .empty
  width : Nat := 0
  height : Nat := 0
  /-- One byte for each pixel, so drawing never has to check. -/
  full : bits.size = width * height := by rfl
  /-- From the pen to the bitmap's top left corner. -/
  left : Int := 0
  top : Int := 0
  advance : Float := 0

/-- Letters that were drawn already, by style, size in pixels and character. -/
initialize cache : IO.Ref (Std.HashMap UInt64 Glyph) ← IO.mkRef {}

private def render (t : Font) (size : Nat) (c : Char) : IO Glyph := do
  let g := glyphOf t c.toNat
  let k := size.toFloat / t.units
  let advance := (u16 t.hmtx (t.hmtx.base + 4 * min g (t.metrics - 1))).toFloat * k
  let lines ← outline t g 0
  let some (p0, _) := lines[0]? | return { advance }
  let (x0, y0, x1, y1) := lines.foldl (init := (p0.x, p0.y, p0.x, p0.y)) fun (x0, y0, x1, y1) (p, q) =>
    (min x0 (min p.x q.x), min y0 (min p.y q.y), max x1 (max p.x q.x), max y1 (max p.y q.y))
  let left := (x0 * k).floor
  let top := (y1 * k).ceil
  let w := ((x1 * k).ceil - left).toUInt64.toNat + 2
  let h := (top - (y0 * k).floor).toUInt64.toNat
  let at_ (p : Point) : Point := ⟨true, p.x * k - left, top - p.y * k⟩
  let a := lines.foldl (fun a (p, q) => addLine a w h (at_ p) (at_ q)) ⟨Array.replicate (w * (h + 1)) 0.0⟩
  let mut bits := ByteArray.emptyWithCapacity (w * h)
  for y in [0:h] do
    let mut sum := 0.0
    for x in [0:w] do
      sum := sum + a.get! (y * w + x)
      bits := bits.push (min (sum.abs * 255) 255).toUInt8
  if full : bits.size = w * h then
    return { bits, width := w, height := h, full, left := left.toInt64.toInt, top := -top.toInt64.toInt, advance }
  else return { advance }

def glyph (bold : Bool) (size : Nat) (c : Char) : IO Glyph := do
  let key := c.toNat.toUInt64 ||| size.toUInt64 <<< 32 ||| (if bold then (1 : UInt64) <<< 60 else 0)
  let known ← cache.get
  if let some g := known[key]? then return g
  let g ← render (← style bold) size c
  -- Looking through a large library in many scripts should not add up forever.
  cache.set ((if known.size > 1500 then {} else known).insert key g)
  return g

def width (bold : Bool) (size : Nat) (s : String) : IO Float :=
  s.toList.foldlM (init := 0.0) fun w c => return w + (← glyph bold size c).advance

/-- The height of the letters above the line they stand on, for centring text. -/
def capHeight (size : Nat) : Int := (size * 73 / 100 : Nat)

end Font
