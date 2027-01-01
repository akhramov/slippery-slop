/-- Two draws make one of 49, and the first 40 of those are four times each number. -/
partial def draw (rand7 : Nat → Int) (n : Nat) : Int :=
  let x := (rand7 n - 1) * 7 + rand7 (n + 1) - 1
  if x < 40 then x % 10 + 1 else draw rand7 (n + 2)

/-- Each `rand7 n` is another call, so use each `n` once. -/
def rand10 (rand7 : Nat → Int) : Int := draw rand7 0
