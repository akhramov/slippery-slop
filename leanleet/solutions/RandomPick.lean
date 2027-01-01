/-- `sums` has the sum of the weights up to each. Random numbers come from a generator in the state. -/
structure Solution where
  sums : Array Nat
  random : StdGen

def Solution.create (w : Array Int) : Solution where
  sums := (w.foldl (fun (sums, n) x => (sums.push (n + x.toNat), n + x.toNat)) (#[], 0)).1
  random := mkStdGen 42

def Solution.pickIndex (obj : Solution) : Int × Solution := Id.run do
  let (x, random) := randNat obj.random 1 obj.sums.back!
  let mut lo := 0
  let mut hi := obj.sums.size - 1
  while lo < hi do
    let mid := (lo + hi) / 2
    if obj.sums[mid]! < x then lo := mid + 1 else hi := mid
  return (lo, { obj with random })
