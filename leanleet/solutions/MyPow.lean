def power (x : Float) (n : Nat) : Float :=
  if n = 0 then 1
  else
    let half := power (x * x) (n / 2)
    if n % 2 = 1 then x * half else half

def myPow (x : Float) (n : Int) : Float :=
  if n < 0 then 1 / power x n.natAbs else power x n.natAbs
