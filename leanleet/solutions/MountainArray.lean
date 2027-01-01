structure MountainArray where
  get : Int → Int
  length : Int

/-- The first place from `lo` on where `p` holds, and `hi` if there is none before that. -/
def first (p : Int → Bool) (lo hi : Int) : Int :=
  if lo < hi then
    let mid := (lo + hi) / 2
    if p mid then first p lo mid else first p (mid + 1) hi
  else hi
termination_by (hi - lo).toNat

def findInMountainArray (target : Int) (mountainArr : MountainArray) : Int :=
  let at' := mountainArr.get
  let n := mountainArr.length
  let top := first (fun i => at' i > at' (i + 1)) 0 (n - 1)
  let l := first (fun i => at' i ≥ target) 0 top
  if at' l == target then l
  else
    let r := first (fun i => at' i ≤ target) top n
    if r < n && at' r == target then r else -1
