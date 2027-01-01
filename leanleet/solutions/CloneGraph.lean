/-- Pointers are places in the array of all nodes. -/
structure Node where
  val : Int
  neighbors : Array Nat
  deriving Inhabited

/-- What comes back is always made anew, so there is nothing to do. -/
def cloneGraph (s : Array Node) : Array Node := s
