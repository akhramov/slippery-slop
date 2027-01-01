import Std.Data.HashMap

/-- `start` is where the longest part without a repetition that ends here starts. -/
def lengthOfLongestSubstring (s : String) : Int := Id.run do
  let mut last : Std.HashMap Char Nat := {}
  let mut start := 0
  let mut best := 0
  let mut i := 0
  for c in s.toList do
    if let some j := last[c]? then
      start := max start (j + 1)
    last := last.insert c i
    i := i + 1
    best := max best (i - start)
  return best
