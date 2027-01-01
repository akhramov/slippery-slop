/-!
Reading numbers out of files that may be damaged. Every access is checked or proved to be inside, so
nothing here can leave the array; what is not there is `none` or zero.
-/

namespace ByteArray

def byte (b : ByteArray) (i : Nat) : UInt8 := if h : i < b.size then b[i] else 0

def be16? (b : ByteArray) (i : Nat) : Option Nat :=
  if h : i + 1 < b.size then some (b[i].toNat * 256 + b[i + 1].toNat) else none

def be32? (b : ByteArray) (i : Nat) : Option Nat := do
  return (← b.be16? i) * 65536 + (← b.be16? (i + 2))

/-- The number of a record or an offset, where all ones mean that there is none. -/
def number? (b : ByteArray) (i : Nat) : Option Nat := (b.be32? i).filter (· != 0xffffffff)

/-- `n` bytes from `i`, or as many of them as there are. -/
def slice (b : ByteArray) (i n : Nat) : ByteArray := b.extract i (i + n)

/-- `n` bytes from `i`, or nothing if some are missing. -/
def slice? (b : ByteArray) (i n : Nat) : Option ByteArray :=
  if i + n ≤ b.size then some (b.extract i (i + n)) else none

def has (b : ByteArray) (what : String) (i : Nat := 0) : Bool := b.slice i what.utf8ByteSize == what.toUTF8

/-- A number in groups of seven bits, the last of which has the high bit set, and where it ends. -/
def varint? (b : ByteArray) (i : Nat) : Option (Nat × Nat) := go 5 i 0
where
  go : Nat → Nat → Nat → Option (Nat × Nat)
    | 0, _, _ => none
    | n + 1, i, v =>
      if h : i < b.size then
        let v := v * 128 + (b[i] &&& 0x7f).toNat
        if b[i] ≥ 0x80 then some (v, i + 1) else go n (i + 1) v
      else none

/-- The same before `stop`, read backwards; here the first byte has the high bit set. -/
def varintBefore (b : ByteArray) (stop : Nat) : Nat := go 4 stop 1
where
  go : Nat → Nat → Nat → Nat
    | 0, _, _ => 0
    | _, 0, _ => 0
    | n + 1, i + 1, scale =>
      let c := b.byte i
      (c &&& 0x7f).toNat * scale + if c ≥ 0x80 then 0 else go n i (scale * 128)

/-- Where `c` is next, or the end. -/
def find (b : ByteArray) (c : UInt8) (i : Nat) : Nat :=
  if h : i < b.size then if b[i] == c then i else b.find c (i + 1) else b.size
termination_by b.size - i

theorem find_le (b : ByteArray) (c : UInt8) (i : Nat) : b.find c i ≤ b.size := by
  fun_induction find b c i <;> omega

/-- It never goes back, so a loop that continues after what it found comes to an end. -/
theorem le_find (b : ByteArray) (c : UInt8) (i : Nat) (h : i ≤ b.size) : i ≤ b.find c i := by
  fun_induction find b c i <;> omega

/-- Where the first byte is for which `p` holds, or the end. -/
def findIf (b : ByteArray) (p : UInt8 → Bool) (i : Nat) : Nat :=
  if h : i < b.size then if p b[i] then i else b.findIf p (i + 1) else b.size
termination_by b.size - i

/-- Where some text is next, or the end. Capitals are the same as small letters, which `what` has to be in. -/
def findText (b : ByteArray) (what : String) (i : Nat) : Nat :=
  if i < b.size then
    if same then i else b.findText what (i + 1)
  else b.size
termination_by b.size - i
where
  same : Bool := go what.toUTF8 0
  go (w : ByteArray) (k : Nat) : Bool :=
    if h : k < w.size then
      let c := b.byte (i + k)
      (if 65 ≤ c && c ≤ 90 then c + 32 else c) == w[k] && go w (k + 1)
    else true
  termination_by w.size - k

end ByteArray

/-- The `n` lowest bytes of `v`, lowest first. -/
def ByteArray.le (b : ByteArray) : (n v : Nat) → ByteArray
  | 0, _ => b
  | n + 1, v => (b.push (UInt8.ofNat (v % 256))).le n (v / 256)

/-- Kindle's numbers in links: digits, then A to V. -/
def base32? (s : String) : Option Nat :=
  if s.isEmpty then none else s.toList.foldlM (init := 0) fun v c =>
    if '0' ≤ c ∧ c ≤ '9' then some (v * 32 + (c.toNat - 48))
    else if 'A' ≤ c ∧ c ≤ 'V' then some (v * 32 + (c.toNat - 55))
    else if 'a' ≤ c ∧ c ≤ 'v' then some (v * 32 + (c.toNat - 87))
    else none
