import Ytunes.Font
import Ytunes.Scan

/-!
Pictures as lists of boxes and letters, turned into pixels a strip at a time, so that a picture
never exists as a whole in this program's own memory.
-/

namespace Draw

structure Rect where
  x : Int
  y : Int
  w : Int
  h : Int
deriving Inhabited

namespace Rect
def has (r : Rect) (x y : Int) : Bool := r.x ≤ x && x < r.x + r.w && r.y ≤ y && y < r.y + r.h
def meet (a b : Rect) : Rect :=
  let x := max a.x b.x
  let y := max a.y b.y
  ⟨x, y, max 0 (min (a.x + a.w) (b.x + b.w) - x), max 0 (min (a.y + a.h) (b.y + b.h) - y)⟩
def inset (r : Rect) (n : Int) : Rect := ⟨r.x + n, r.y + n, r.w - 2 * n, r.h - 2 * n⟩
end Rect

/-- Red, green and blue as 0xRRGGBB. -/
abbrev Color := UInt32

private inductive Item
  | box (r : Rect) (corner : Nat) (top bottom : Color)
  | letter (g : Font.Glyph) (x y : Int) (c : Color)

structure Scene (α : Type) where
  scale : Nat
  clip : Rect
  /-- With the part of the picture each may touch, in pixels. -/
  items : Array (Rect × Item) := #[]
  /-- What a click does where, the last one winning. -/
  spots : Array (Rect × α) := #[]

abbrev D (α : Type) := StateRefT (Scene α) IO

variable {α : Type}

private def px (s v : Int) : Int := (v * s + 60) / 120
private def pxRect (s : Int) (r : Rect) : Rect := ⟨px s r.x, px s r.y, px s (r.x + r.w) - px s r.x, px s (r.y + r.h) - px s r.y⟩

private def add (r : Rect) (i : Item) : D α Unit := modify fun s =>
  let c := (pxRect s.scale s.clip).meet r
  if c.w ≤ 0 || c.h ≤ 0 then s else { s with items := s.items.push (c, i) }

/-- A box that shades from one colour to another, with rounded corners if wanted. -/
def shade (r : Rect) (top bottom : Color) (corner : Nat := 0) : D α Unit := do
  let s := (← get).scale
  let p := pxRect s r
  add p (.box p (corner * s / 120) top bottom)

def fill (r : Rect) (c : Color) (corner : Nat := 0) : D α Unit := shade r c c corner

def spot (r : Rect) (a : α) : D α Unit := modify fun s => { s with spots := s.spots.push (s.clip.meet r, a) }

def clipped {β : Type} (r : Rect) (d : D α β) : D α β := do
  let old := (← get).clip
  modify ({ · with clip := old.meet r })
  let v ← d
  modify ({ · with clip := old })
  return v

inductive Side | left | center | right
deriving BEq

private def fit (bold : Bool) (size : Nat) (s : String) (limit : Float) : IO (List Char × Float) := do
  let w ← Font.width bold size s
  if w ≤ limit then return (s.toList, w)
  let dots := (← Font.glyph bold size '…').advance
  let mut used := 0.0
  let mut out := []
  for c in s.toList do
    let a := (← Font.glyph bold size c).advance
    if used + a + dots > limit then break
    used := used + a
    out := c :: out
  return (('…' :: out).reverse, used + dots)

/-- A line of text, centred from top to bottom and shortened to fit. Returns where it ends. -/
def text (r : Rect) (s : String) (c : Color) (size : Nat := 12) (bold := false) (side : Side := .left) : D α Int := do
  let scale := (← get).scale
  let p := pxRect scale r
  if p.w ≤ 0 || p.y + p.h ≤ 0 then return r.x
  let size := (size * scale + 60) / 120
  let (letters, w) ← fit bold size s (Float.ofInt p.w)
  let start := match side with
    | .left => Float.ofInt p.x
    | .center => Float.ofInt p.x + (Float.ofInt p.w - w) / 2
    | .right => Float.ofInt (p.x + p.w) - w
  let base := p.y + (p.h + Font.capHeight size) / 2
  let mut pen := start
  for ch in letters do
    let g ← Font.glyph bold size ch
    if g.width > 0 then
      let x := (pen + 0.5).floor.toInt64.toInt + g.left
      let y := base + g.top
      add ⟨x, y, g.width, g.height⟩ (.letter g x y c)
    pen := pen + g.advance
  return (pen * 120 / scale.toFloat).ceil.toInt64.toInt

/-! ### Pixels -/

private def mix (d s a : UInt32) : UInt32 := (d * (255 - a) + s * a + 127) / 255

/-- A picture's bytes. Its size is part of the type, so nothing that is drawn can change it. -/
private abbrev Pixels (n : Nat) := { b : ByteArray // b.size = n }

section
variable {n : Nat}

@[inline] private def Pixels.put (b : Pixels n) (o : USize) (h : o.toNat < n) (v a : UInt32) : Pixels n :=
  let was := b.1.uget o (by rw [b.2]; exact h)
  ⟨b.1.uset o (mix was.toUInt32 (v &&& 255) a).toUInt8 (by rw [b.2]; exact h), by rw [Scan.size_uset, b.2]⟩

private theorem next {o : USize} (k : USize) {n : Nat} (fits : n < 2 ^ 32) (h : o.toNat + k.toNat < n) : (o + k).toNat < n := by
  rw [Scan.toNat_add (by omega)]; exact h

/-- Mixes a colour into the pixel at `o`. -/
@[inline] private def Pixels.blend (b : Pixels n) (fits : n < 2 ^ 32) (o : USize) (h : o.toNat + 4 ≤ n) (c : Color) (a : UInt32) : Pixels n :=
  have h1 : (1 : USize).toNat = 1 := by simp
  have h2 : (2 : USize).toNat = 2 := by simp
  ((b.put o (by omega) c a).put (o + 1) (next 1 fits (by omega)) (c >>> 8) a).put (o + 2) (next 2 fits (by omega)) (c >>> 16) a

/-- Mixes a colour into a row of pixels from `o` on, as strongly as the bytes of `bits` from `i` to `stop` say. -/
private def Pixels.letter (fits : n < 2 ^ 32) (bits : ByteArray) (stop : USize) (hs : stop.toNat ≤ bits.size) (c : Color)
    (b : Pixels n) (o i : USize) (h : o.toNat + 4 * (stop.toNat - i.toNat) ≤ n) : Pixels n :=
  if more : i < stop then
    have lt := USize.lt_iff_toNat_lt.mp more
    have one := Scan.toNat_succ more
    have four : (4 : USize).toNat = 4 := by simp
    -- Without the last pixel of the picture `o + 4` is its end, which is still below 2^32.
    have on : (o + 4).toNat = o.toNat + 4 := by rw [Scan.toNat_add (by omega), four]
    let a := bits.uget i (Nat.lt_of_lt_of_le lt hs)
    let b := if a == 0 then b else b.blend fits o (by omega) c a.toUInt32
    letter fits bits stop hs c b (o + 4) (i + 1) (by omega)
  else b
termination_by stop.toNat - i.toNat
decreasing_by omega

/-- Copies the first `k` bytes of `line`. -/
@[inline] private def Pixels.copy (b : Pixels n) (line : ByteArray) (o k : Nat) (h : o + k ≤ n) : Pixels n :=
  ⟨line.copySlice 0 b.1 o k, by rw [Scan.size_copySlice (by rw [b.2]; exact h), b.2]⟩

end

private def between (a b : Color) (i n : Nat) : Color :=
  if a == b || n < 2 then a else
    let t := (i * 255 / (n - 1)).toUInt32
    let one (s : UInt32) := mix (a >>> s &&& 255) (b >>> s &&& 255) t <<< s
    one 16 ||| one 8 ||| one 0

/-- A row of `n` pixels of one colour. -/
private def run (c : Color) (n : Nat) : ByteArray :=
  (Scan.again ⟨#[c.toUInt8, (c >>> 8).toUInt8, (c >>> 16).toUInt8, 255]⟩ (4 * n) (Nat.succ_pos 3)).1

/-- What two boxes share is inside the second. -/
theorem Rect.meet_inside (a b : Rect) (hw : 0 < (a.meet b).w) (hh : 0 < (a.meet b).h) :
    b.x ≤ (a.meet b).x ∧ (a.meet b).x + (a.meet b).w ≤ b.x + b.w ∧ b.y ≤ (a.meet b).y ∧ (a.meet b).y + (a.meet b).h ≤ b.y + b.h := by
  simp only [Rect.meet] at *; omega

theorem Rect.meet_strip (a : Rect) (y0 w rows : Nat) (hw : 0 < (a.meet ⟨0, y0, w, rows⟩).w) (hh : 0 < (a.meet ⟨0, y0, w, rows⟩).h) :
    let c := a.meet ⟨0, y0, w, rows⟩
    (0 ≤ c.x ∧ c.x + c.w ≤ w) ∧ (y0 : Int) ≤ c.y ∧ c.y + c.h ≤ y0 + rows := by
  have := Rect.meet_inside a ⟨0, y0, w, rows⟩ hw hh
  simp only at this ⊢; omega

/-- A letter that was cut to a strip only uses pixels that it has. -/
theorem Rect.meet_letter (a s : Rect) (x y : Int) (gw gh : Nat) (hw : 0 < ((a.meet ⟨x, y, gw, gh⟩).meet s).w)
    (hh : 0 < ((a.meet ⟨x, y, gw, gh⟩).meet s).h) :
    let c := (a.meet ⟨x, y, gw, gh⟩).meet s
    (x ≤ c.x ∧ c.x + c.w ≤ x + gw) ∧ y ≤ c.y ∧ c.y + c.h ≤ y + gh := by
  simp only [Rect.meet] at *; omega

/-- `k` pixels from column `x` of row `y` on are inside a picture of `w` times `h` pixels. -/
theorem row_inside {w h x y k : Nat} (hy : y < h) (hx : x + k ≤ w) : (y * w + x) * 4 + 4 * k ≤ w * h * 4 := by
  have a : (y + 1) * w ≤ h * w := Nat.mul_le_mul_right w hy
  rw [Nat.add_mul, Nat.mul_comm h w] at a
  omega

/-- The same for one byte for each pixel. -/
theorem row_inside' {w h x y k : Nat} (hy : y < h) (hx : x + k ≤ w) : y * w + x + k ≤ w * h := by
  have a : (y + 1) * w ≤ h * w := Nat.mul_le_mul_right w hy
  rw [Nat.add_mul, Nat.mul_comm h w] at a
  omega

private def paintBox {w rows : Nat} (fits : w * rows * 4 < 2 ^ 32) (y0 : Nat) (c r : Rect) (corner : Nat) (top bottom : Color)
    (old : Pixels (w * rows * 4)) (hx : 0 ≤ c.x ∧ c.x + c.w ≤ w) (hy : (y0 : Int) ≤ c.y ∧ c.y + c.h ≤ y0 + rows) : Pixels (w * rows * 4) := Id.run do
  let x0 := c.x.toNat
  let x1 := (c.x + c.w).toNat
  let mut b := old
  let mut color : Color := 0xff000000 -- no colour looks like this
  let mut line := ByteArray.empty
  for hv : y in [c.y.toNat:(c.y + c.h).toNat] do
    have hv : y - y0 < rows := by
      have h1 : c.y.toNat ≤ y := hv.1
      have h2 : y < (c.y + c.h).toNat := hv.2.1
      omega
    let row := (y - r.y).toNat
    let now := between top bottom row r.h.toNat
    if now != color then
      color := now
      line := run now (x1 - x0)
    let o := (y - y0) * w
    -- How far the corner's circle leaves the box's side in this row.
    let k := min row (r.h.toNat - 1 - row)
    if k ≥ corner then
      if a : x0 < x1 then b := b.copy line ((o + x0) * 4) (4 * (x1 - x0)) (row_inside hv (by omega))
    else
      let v := (corner - k).toFloat - 0.5
      let cut := corner.toFloat - (corner.toFloat * corner.toFloat - v * v).sqrt
      let whole := cut.ceil.toUInt64.toNat
      let a := max x0 (r.x + whole).toNat
      let z := min x1 (r.x + r.w - whole).toNat
      if a_lt : a < z then b := b.copy line ((o + a) * 4) (4 * (z - a)) (row_inside hv (by omega))
      let edge := ((whole.toFloat - cut) * 255).toUInt32
      for x in [r.x + whole - 1, r.x + r.w - whole] do
        if whole > 0 then
          if hu : (x0 : Int) ≤ x ∧ x < x1 then
            have i : (o + x.toNat) * 4 + 4 * 1 ≤ w * rows * 4 := row_inside hv (by omega)
            b := b.blend fits ((o + x.toNat) * 4).toUSize (by rw [Scan.toNat_toUSize (by omega)]; exact i) now edge
  return b

private def paintLetter {w rows : Nat} (fits : w * rows * 4 < 2 ^ 32) (y0 : Nat) (c : Rect) (g : Font.Glyph) (small : g.bits.size < 2 ^ 32) (x y : Int) (color : Color)
    (old : Pixels (w * rows * 4)) (hx : 0 ≤ c.x ∧ c.x + c.w ≤ w) (hy : (y0 : Int) ≤ c.y ∧ c.y + c.h ≤ y0 + rows)
    (gx : x ≤ c.x ∧ c.x + c.w ≤ x + g.width) (gy : y ≤ c.y ∧ c.y + c.h ≤ y + g.height) (some_ : 0 < c.w) : Pixels (w * rows * 4) := Id.run do
  let n := c.w.toNat
  let mut b := old
  for hv : v in [c.y.toNat:(c.y + c.h).toNat] do
    have h1 : c.y.toNat ≤ v := hv.1
    have h2 : v < (c.y + c.h).toNat := hv.2.1
    let i := (v - y).toNat * g.width + (c.x - x).toNat
    let o := ((v - y0) * w + c.x.toNat) * 4
    have hi : i + n ≤ g.bits.size := g.full ▸ row_inside' (by omega) (by omega)
    have ho : o + 4 * n ≤ w * rows * 4 := row_inside (by omega) (by omega)
    b := b.letter fits g.bits (i + n).toUSize (by rw [Scan.toNat_toUSize (by omega)]; exact hi) color o.toUSize i.toUSize (by
      rw [Scan.toNat_toUSize (by omega), Scan.toNat_toUSize (by omega), Scan.toNat_toUSize (by omega)]; omega)
  return b

/-- Pixels `y0` to `y0 + rows` of a picture that is `w` wide. The two checks of sizes here, once for
a strip and once for a letter, are all that the proofs need to leave out those for every pixel. -/
def paint (items : Array (Rect × Item)) (w y0 rows : Nat) : ByteArray := Id.run do
  let mut b : Pixels (w * rows * 4) := Scan.zeros (w * rows * 4)
  if fits : w * rows * 4 < 2 ^ 32 then
    for (clip, i) in items do
      if clip.y ≥ y0 + rows || clip.y + clip.h ≤ y0 then continue
      match i with
      | .box r corner top bottom =>
        let c := clip.meet ⟨0, y0, w, rows⟩
        if some_ : 0 < c.w ∧ 0 < c.h then
          have s := Rect.meet_strip clip y0 w rows some_.1 some_.2
          b := paintBox fits y0 c r corner top bottom b s.1 s.2
      | .letter g x y color =>
        let own := clip.meet ⟨x, y, g.width, g.height⟩
        let c := own.meet ⟨0, y0, w, rows⟩
        if some_ : 0 < c.w ∧ 0 < c.h ∧ g.bits.size < 2 ^ 32 then
          have s := Rect.meet_strip own y0 w rows some_.1 some_.2.1
          have t := Rect.meet_letter clip ⟨0, y0, w, rows⟩ x y g.width g.height some_.1 some_.2.1
          b := paintLetter fits y0 c g some_.2.2 x y color b s.1 s.2 t.1 t.2 some_.1
  return b.1

end Draw
