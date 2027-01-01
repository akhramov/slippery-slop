/-- The first bad one is above `good` and not above `bad`. -/
def search (isBadVersion : Int → Bool) (good bad : Int) : Int :=
  if good + 1 < bad then
    let mid := (good + bad) / 2
    if isBadVersion mid then search isBadVersion good mid else search isBadVersion mid bad
  else bad
termination_by (bad - good).toNat

def firstBadVersion (isBadVersion : Int → Bool) (n : Int) : Int := search isBadVersion 0 n
