import Std.Data.HashMap

/-- For each number, whether the one that it needs has been seen, and where. -/
def twoSum (nums : Array Int) (target : Int) : Array Int := Id.run do
  let mut seen : Std.HashMap Int Nat := {}
  for x in nums, i in [0:nums.size] do
    if let some j := seen[target - x]? then
      return #[j, i]
    seen := seen.insert x i
  return #[]
