/-- Pointers are places in the array of all nodes. -/
structure Node where
  val : Int
  next : Option Nat
  random : Option Nat
  deriving Inhabited

/-- What comes back is always made anew, so there is nothing to do. -/
def copyRandomList (head : Array Node) : Array Node := head
