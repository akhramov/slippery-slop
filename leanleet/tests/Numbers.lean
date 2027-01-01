/-! Much arithmetic, in numbers of all sizes, and work with strings. Its result is to be the same with
Lean's own runtime and with leanleet's. -/

structure Random where
  state : UInt64

def Random.next (r : Random) : UInt64 × Random :=
  let x := r.state
  let x := x ^^^ (x <<< 13)
  let x := x ^^^ (x >>> 7)
  let x := x ^^^ (x <<< 17)
  (x, { state := x })

/-- Of 0 to 5 words, with words of only zeros and of only ones among them, where carries go wrong. -/
def Random.nat (r : Random) : Nat × Random := Id.run do
  let (size, r) := r.next
  let mut r := r
  let mut n := 0
  for _ in [0:size.toNat % 6] do
    let (kind, r') := r.next
    let (x, r'') := r'.next
    r := r''
    let word := match kind.toNat % 5 with
      | 0 => 0
      | 1 => 0xffffffffffffffff
      | 2 => x.toNat % 16
      | _ => x.toNat
    n := n <<< 64 ||| word
  let (shift, r') := r.next
  return (n >>> (shift.toNat % 70), r')

def Random.int (r : Random) : Int × Random :=
  let (n, r) := r.nat
  let (s, r) := r.next
  (if s % 2 == 0 then n else -n, r)

def nats (a b : Nat) (k : Nat) : List Nat :=
  [a + b, a - b, a * b, a / b, a % b, a &&& b, a ||| b, a ^^^ b, a <<< k, a >>> k, a ^ (k % 5), a.gcd b, a.log2,
   a + 1, a - 1, (a == b).toNat, (decide (a < b)).toNat, (decide (a ≤ b)).toNat, a.toUInt64.toNat,
   a.toUInt8.toNat, (a * b) / (b + 1), (a * b + k) % (a + 1)]

def ints (a b : Int) : List Int :=
  [a + b, a - b, a * b, a / b, a % b, a.tdiv b, a.tmod b, a.fdiv b, a.fmod b, -a, a.natAbs, a.toNat, a.sign,
   min a b, a.toInt32.toInt, a.toInt64.toInt, (decide (a < b)).toNat, (a == b).toNat]

def strings (s : String) (k : Nat) : List String :=
  [s ++ "å→😀", s.push 'λ', (s.replace "1" "ß😀"), s.toUpper, String.ofList s.toList.reverse,
   toString (s.splitOn "7"), toString s.length, toString s.utf8ByteSize, toString (decide (s < "5")),
   toString (hash s), (s.drop k).toString, (s.take k).toString, toString (s.toList.map Char.toNat),
   toString s.toNat?, toString (s.contains '3'), (s.map fun c => if c == '0' then '∀' else c)]

def floats (a b : Int) : List Float :=
  let (x, y) := (Float.ofInt a, Float.ofInt b)
  [x + y, x / (y + 1), x.abs.sqrt, (x / 1e9).floor, Float.sin (x / 1e12)]

/-- All of it is too much to compare, so what differs is narrowed down with `from` and `count`. -/
def numbers (seed count : Int) : String := Id.run do
  let mut r : Random := { state := seed.toNat.toUInt64 * 0x9e3779b97f4a7c15 + 1 }
  let mut out := ""
  for _ in [0:count.toNat] do
    let (a, r1) := r.nat
    let (b, r2) := r1.nat
    let (x, r3) := r2.int
    let (y, r4) := r3.int
    let (k, r5) := r4.next
    r := r5
    let k := k.toNat % 130
    out := out ++ s!"{a} {b} {k}: {nats a b k}\n{x} {y}: {ints x y} {floats x y}\n"
    out := out ++ s!"{strings (toString a) (k % 9)}\n"
    -- Functions that are given too few arguments, and then the rest.
    let add : Nat → Nat → Nat → Nat := fun p q s => p + q * s + a
    out := out ++ s!"{[add k, add 1].map (fun f => [f b, f 2].map (· k))}\n"
    out := out ++ s!"{(List.range (k % 20)).map (fun i => (a >>> i) % 97) |>.mergeSort}\n"
  return out
