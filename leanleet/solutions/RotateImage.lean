/-- The result is what `matrix` is to become. -/
def rotate (matrix : Array (Array Int)) : Array (Array Int) :=
  let n := matrix.size
  (Array.range n).map fun i => (Array.range n).map fun j => matrix[n - 1 - j]![i]!
