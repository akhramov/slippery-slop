/-!
Loops over bytes without checks while they run. Every access comes with a proof that it is inside
the array, so there is nothing left to check, and positions are plain machine numbers.
-/

namespace Scan

/-! ### Machine numbers -/

/-- An array's length as a machine number is never more than its real length. -/
theorem usize_le (b : ByteArray) : b.usize.toNat ≤ b.size := by
  simp only [ByteArray.usize, Nat.toUSize, USize.toNat_ofNat']
  exact Nat.mod_le _ _

/-- Stepping forward below a limit does not wrap around. -/
theorem toNat_succ {i stop : USize} (h : i < stop) : (i + 1).toNat = i.toNat + 1 := by
  have a := USize.lt_iff_toNat_lt.mp h
  have b := stop.toNat_lt_size
  have c : (1 : USize).toNat = 1 := by simp
  rw [USize.toNat_add, c, Nat.mod_eq_of_lt (by simp only [USize.size] at b; omega)]

theorem toNat_add {i k : USize} (h : i.toNat + k.toNat < 2 ^ 32) : (i + k).toNat = i.toNat + k.toNat := by
  have := USize.le_size
  rw [USize.toNat_add, Nat.mod_eq_of_lt (by simp only [USize.size] at this; omega)]

theorem toNat_toUSize {n : Nat} (h : n < 2 ^ 32) : n.toUSize.toNat = n :=
  USize.toNat_ofNat_of_lt' (Nat.lt_of_lt_of_le h USize.le_size)

/-! ### Looking for a byte -/

/-- Where `c` is next, or `stop`. -/
def find (b : ByteArray) (stop : USize) (inside : stop.toNat ≤ b.size) (c : UInt8) (i : USize) : USize :=
  if h : i < stop then
    if b.uget i (Nat.lt_of_lt_of_le (USize.lt_iff_toNat_lt.mp h) inside) == c then i else find b stop inside c (i + 1)
  else stop
termination_by stop.toNat - i.toNat
decreasing_by
  have := toNat_succ h
  have := USize.lt_iff_toNat_lt.mp h
  omega

/-- It does not leave the part that was searched. -/
theorem find_le (b : ByteArray) (stop : USize) (inside : stop.toNat ≤ b.size) (c : UInt8) (i : USize) :
    (find b stop inside c i).toNat ≤ stop.toNat := by
  fun_induction find b stop inside c i with
  | case1 i h _ => exact Nat.le_of_lt (USize.lt_iff_toNat_lt.mp h)
  | case2 i h _ ih => exact ih
  | case3 i h => exact Nat.le_refl _

/-- What it finds is the byte that was asked for, -/
theorem find_hits (b : ByteArray) (stop : USize) (inside : stop.toNat ≤ b.size) (c : UInt8) (i : USize)
    (h : (find b stop inside c i).toNat < stop.toNat) : b[(find b stop inside c i).toNat]'(Nat.lt_of_lt_of_le h inside) = c := by
  fun_induction find b stop inside c i with
  | case1 i _ e => exact eq_of_beq e
  | case2 i _ _ ih => exact ih h
  | case3 i _ => omega

/-- and nothing before it is. -/
theorem find_first (b : ByteArray) (stop : USize) (inside : stop.toNat ≤ b.size) (c : UInt8) (i : USize) (j : Nat)
    (from_ : i.toNat ≤ j) (before : j < (find b stop inside c i).toNat) (hj : j < b.size) : b[j] ≠ c := by
  induction i using find.induct b stop inside c with
  | case1 i h e => rw [find, dite_eq_left h, ite_eq_left e] at before; omega
  | case2 i h e ih =>
    rw [find, dite_eq_left h, ite_eq_right e] at before
    have s := toNat_succ h
    by_cases q : i.toNat = j
    · subst q; exact fun x => e (beq_iff_eq.mpr x)
    · exact ih (by omega) before
  | case3 i h =>
    rw [find, dite_eq_right h] at before
    have := mt USize.lt_iff_toNat_lt.mpr h
    omega

/-- Whether `b` has the bytes of `what` from `i + k` on, after the first `k`. -/
private def same (b what : ByteArray) (i : Nat) (h : i + what.size ≤ b.size) (k : Nat) : Bool :=
  if more : k < what.size then b[i + k] == what[k] && same b what i h (k + 1) else true
termination_by what.size - k

/-- Whether `what` is somewhere in `b`. -/
def has (b what : ByteArray) : Bool := if h : 0 < what.size then go what[0] 0 else true
where
  go (first : UInt8) (i : USize) : Bool :=
    let at_ := find b b.usize (usize_le b) first i
    if more : i ≤ at_ ∧ at_ < b.usize then
      if h : at_.toNat + what.size ≤ b.size then same b what at_.toNat h 1 || go first (at_ + 1) else false
    else false
  termination_by b.usize.toNat - i.toNat
  decreasing_by
    have h1 := USize.le_iff_toNat_le.mp more.1
    have h2 := USize.lt_iff_toNat_lt.mp more.2
    have h3 := toNat_succ more.2
    change b.usize.toNat - (at_ + 1).toNat < b.usize.toNat - i.toNat
    omega

/-- Visible ASCII with single blanks between words: text that needs no tidying. -/
def plain (b : ByteArray) (i : USize := 0) (blank := true) : Bool :=
  if h : i < b.usize then
    let c := b.uget i (Nat.lt_of_lt_of_le (USize.lt_iff_toNat_lt.mp h) (usize_le b))
    if c == 32 then !blank && plain b (i + 1) true else 33 ≤ c && c < 127 && plain b (i + 1) false
  else !blank
termination_by b.usize.toNat - i.toNat
decreasing_by
  all_goals
    have := toNat_succ h
    have := USize.lt_iff_toNat_lt.mp h
    omega

/-- Whether there is a tab or the end of a line. -/
def breaks (b : ByteArray) (i : USize := 0) : Bool :=
  if h : i < b.usize then
    let c := b.uget i (Nat.lt_of_lt_of_le (USize.lt_iff_toNat_lt.mp h) (usize_le b))
    c == 9 || c == 10 || breaks b (i + 1)
  else false
termination_by b.usize.toNat - i.toNat
decreasing_by
  have := toNat_succ h
  have := USize.lt_iff_toNat_lt.mp h
  omega

/-! ### Lines

Text whose last byte ends a line needs no look at where it stops: whoever searches from inside for
the end of a line meets it before the end of the text. -/

/-- Whether `b` ends with the end of a line, and is short enough to count in 32 bits. -/
def Closed (b : ByteArray) : Prop := b.size < 2 ^ 32 ∧ ∀ h : 0 < b.size, b[b.size - 1] = 10

theorem closed_empty : Closed .empty := ⟨by decide, fun h => absurd h (by decide)⟩

/-- If this is not the end of a line, there is more. This is what replaces the check in every loop below. -/
theorem Closed.more {b : ByteArray} (closed : Closed b) {i : USize} (h : i.toNat < b.size) (c : b.uget i h ≠ 10) :
    (i + 1).toNat < b.size ∧ (i + 1).toNat = i.toNat + 1 := by
  have one : (1 : USize).toNat = 1 := by simp
  have fits := closed.1
  have e : (i + 1).toNat = i.toNat + 1 := by
    have := USize.le_size
    rw [USize.toNat_add, one, Nat.mod_eq_of_lt (by simp only [USize.size] at this; omega)]
  refine ⟨?_, e⟩
  rw [e]
  refine Nat.lt_of_le_of_ne h fun last => c ?_
  have l := closed.2 (by omega)
  have at_ : ∀ k (hk : k < b.size), k = b.size - 1 → b[k] = 10 := fun k hk q => by subst q; exact l
  exact at_ i.toNat h (by omega)

/-- A place inside `b`. -/
abbrev Place (b : ByteArray) := { i : USize // i.toNat < b.size }

/-- Where the line ends. -/
def lineEnd (b : ByteArray) (closed : Closed b) (i : USize) (h : i.toNat < b.size) : Place b :=
  if c : b.uget i h = 10 then ⟨i, h⟩ else lineEnd b closed (i + 1) (closed.more h c).1
termination_by b.size - i.toNat
decreasing_by have := closed.more h c; omega

/-- Where the field ends: at a tab or the end of the line. -/
def fieldEnd (b : ByteArray) (closed : Closed b) (i : USize) (h : i.toNat < b.size) : Place b :=
  let c := b.uget i h
  if e : 10 < c then fieldEnd b closed (i + 1) (closed.more h fun x => by simp [c, x] at e).1
  else if e : c = 10 then ⟨i, h⟩
  else if c == 9 then ⟨i, h⟩ else fieldEnd b closed (i + 1) (closed.more h e).1
termination_by b.size - i.toNat
decreasing_by
  · have := closed.more h fun x => by simp [c, x] at e
    omega
  · have := closed.more h e
    omega

/-- Where the field after the next `n` tabs starts, or where the line ends if it has fewer. -/
def skip (b : ByteArray) (closed : Closed b) (n : USize) (i : USize) (h : i.toNat < b.size) : Place b :=
  if n == 0 then ⟨i, h⟩ else
    let c := b.uget i h
    if e : 10 < c then skip b closed n (i + 1) (closed.more h fun x => by simp [c, x] at e).1
    else if e : c = 10 then ⟨i, h⟩
    else if c == 9 then skip b closed (n - 1) (i + 1) (closed.more h e).1
    else skip b closed n (i + 1) (closed.more h e).1
termination_by b.size - i.toNat
decreasing_by
  · have := closed.more h fun x => by simp [c, x] at e
    omega
  · have := closed.more h e
    omega
  · have := closed.more h e
    omega

/-- It never goes back, and never crosses the end of a line. -/
theorem skip_stays (b : ByteArray) (closed : Closed b) (n i : USize) (h : i.toNat < b.size) :
    i.toNat ≤ (skip b closed n i h).1.toNat ∧
    ∀ (j : Nat) (hj : j < b.size), i.toNat ≤ j → j < (skip b closed n i h).1.toNat → b[j] ≠ 10 := by
  fun_induction skip b closed n i h with
  | case1 => exact ⟨Nat.le_refl _, fun j _ a z => absurd z (Nat.not_lt.mpr a)⟩
  | case2 n i h _ c e ih =>
    have ne : b.uget i h ≠ 10 := fun x => by simp [c, x] at e
    have s := closed.more h ne
    refine ⟨by omega, fun j hj a z => ?_⟩
    by_cases q : i.toNat = j
    · subst q; exact ne
    · exact ih.2 j hj (by omega) z
  | case3 => exact ⟨Nat.le_refl _, fun j _ a z => absurd z (Nat.not_lt.mpr a)⟩
  | case4 n i h _ c _ e _ ih =>
    have s := closed.more h e
    refine ⟨by omega, fun j hj a z => ?_⟩
    by_cases q : i.toNat = j
    · subst q; exact e
    · exact ih.2 j hj (by omega) z
  | case5 n i h _ c _ e _ ih =>
    have s := closed.more h e
    refine ⟨by omega, fun j hj a z => ?_⟩
    by_cases q : i.toNat = j
    · subst q; exact e
    · exact ih.2 j hj (by omega) z

/-- Reads digits up to the first other character. No line end is a digit, so that is the only thing to look for. -/
def digits (b : ByteArray) (closed : Closed b) (i : USize) (h : i.toNat < b.size) (n : Nat) : Nat :=
  let d := b.uget i h - 48
  if e : d < 10 then digits b closed (i + 1) (closed.more h fun x => by simp [d, x] at e).1 (n * 10 + d.toNat) else n
termination_by b.size - i.toNat
decreasing_by
  have := closed.more h fun x => by simp [d, x] at e
  omega

/-- Reads a hexadecimal number that takes a whole field; 0 if there is something else. -/
def hex (b : ByteArray) (closed : Closed b) (i : USize) (h : i.toNat < b.size) (n : UInt64) : UInt64 :=
  let c := b.uget i h
  let d := c - 48
  if e : d < 10 then hex b closed (i + 1) (closed.more h fun x => by simp [d, c, x] at e).1 (n <<< 4 ||| d.toUInt64) else
    let d := (c ||| 32) - 97
    if e : d < 6 then hex b closed (i + 1) (closed.more h fun x => by simp [d, c, x] at e).1 (n <<< 4 ||| (d + 10).toUInt64)
    else if c == 9 || c == 10 then n else 0
termination_by b.size - i.toNat
decreasing_by
  · have := closed.more h fun x => by simp [d, c, x] at e
    omega
  · have := closed.more h fun x => by simp [d, c, x] at e
    omega

/-! ### Words -/

theorem toNat_inside {b : ByteArray} {o k : Nat} (h : o + k ≤ b.usize.toNat) : o.toUSize.toNat = o := by
  have := b.usize.toNat_lt_size
  exact USize.toNat_ofNat_of_lt' (by omega)

theorem place {b : ByteArray} {o : Nat} (h : o + 4 ≤ b.usize.toNat) (k : USize) (small : k.toNat < 4) : (o.toUSize + k).toNat < b.size := by
  have a := b.usize.toNat_lt_size
  have e := toNat_inside h
  have := usize_le b
  rw [USize.toNat_add, e, Nat.mod_eq_of_lt (by simp only [USize.size] at a; omega)]
  omega

/-- Four bytes at once. With nothing to check between them, the C compiler makes this a single load. -/
@[inline] def word (b : ByteArray) (o : Nat) (h : o + 4 ≤ b.usize.toNat) : UInt32 :=
  let i := o.toUSize
  (b.uget i (by have := toNat_inside h; have := usize_le b; simp only [i]; omega)).toUInt32 |||
    (b.uget (i + 1) (place h 1 (by simp))).toUInt32 <<< 8 |||
    (b.uget (i + 2) (place h 2 (by simp))).toUInt32 <<< 16 |||
    (b.uget (i + 3) (place h 3 (by simp))).toUInt32 <<< 24

/-- Two bytes at once. -/
@[inline] def half (b : ByteArray) (o : Nat) (h : o + 2 ≤ b.usize.toNat) : UInt32 :=
  let i := o.toUSize
  have a := b.usize.toNat_lt_size
  have e : i.toNat = o := toNat_inside h
  have l := usize_le b
  (b.uget i (by omega)).toUInt32 ||| (b.uget (i + 1) (by
    have one : (1 : USize).toNat = 1 := by simp
    rw [USize.toNat_add, one, Nat.mod_eq_of_lt (by simp only [USize.size] at a; omega)]; omega)).toUInt32 <<< 8

/-- The same as `word` with the highest byte first. -/
@[inline] def wordBE (b : ByteArray) (o : Nat) (h : o + 4 ≤ b.usize.toNat) : UInt32 :=
  let i := o.toUSize
  (b.uget i (by have := toNat_inside h; have := usize_le b; simp only [i]; omega)).toUInt32 <<< 24 |||
    (b.uget (i + 1) (place h 1 (by simp))).toUInt32 <<< 16 |||
    (b.uget (i + 2) (place h 2 (by simp))).toUInt32 <<< 8 |||
    (b.uget (i + 3) (place h 3 (by simp))).toUInt32

/-! ### Changing single bytes -/

theorem size_uset (b : ByteArray) (i : USize) (v : UInt8) (h : i.toNat < b.size) : (b.uset i v h).size = b.size := by
  simp only [ByteArray.uset, ByteArray.size, Array.size_uset]

/-! ### Filling -/

private def slow (n : Nat) : { b : ByteArray // b.size = n } := ⟨⟨Array.replicate n 0⟩, by simp [ByteArray.size]⟩
private def some_ (n : Nat) : { b : ByteArray // 0 < b.size } := ⟨(slow (n + 1)).1, by rw [(slow (n + 1)).2]; omega⟩
private def block := some_ 4095

/-- Adds the first `n` bytes of `block`, block, block and so on. -/
private def fill (block : ByteArray) (some_ : 0 < block.size) (b : ByteArray) (n : Nat) : { r : ByteArray // r.size = b.size + n } :=
  if h : n ≤ block.size then ⟨b ++ block.extract 0 n, by simp; omega⟩
  else
    let ⟨r, hr⟩ := fill block some_ (b ++ block) (n - block.size)
    ⟨r, by rw [hr, ByteArray.size_append]; omega⟩
termination_by n

/-- Adds `n` zeros, a block at a time. -/
def pad (b : ByteArray) (n : Nat) : { r : ByteArray // r.size = b.size + n } := fill block.1 block.2 b n

/-- Zeros, made without the list of objects that `Array.replicate` would need: eight times as much. -/
def zeros (n : Nat) : { b : ByteArray // b.size = n } :=
  let ⟨r, hr⟩ := pad (.emptyWithCapacity n) n
  ⟨r, by rw [hr]; exact Nat.zero_add n⟩

/-- Copying inside an array leaves its size alone. -/
theorem size_copySlice {src dest : ByteArray} {from_ to n : Nat} (h : to + n ≤ dest.size) (exact : Bool) :
    (src.copySlice from_ dest to n exact).size = dest.size := by
  simp only [ByteArray.size, ByteArray.copySlice, Array.size_append, Array.size_extract] at *
  omega

/-- `b`, repeated until there are `n` bytes. -/
def again (b : ByteArray) (n : Nat) (some_ : 0 < b.size) : { r : ByteArray // r.size = n } :=
  if h : n ≤ b.size then ⟨b.extract 0 n, by simp; omega⟩ else again (b ++ b) n (by simp; omega)
termination_by n - b.size
decreasing_by simp; omega

end Scan
