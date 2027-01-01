/-- Pointers are places in the array of all nodes. -/
structure Node where
  val : Int
  left : Option Nat
  right : Option Nat
  next : Option Nat
  deriving Inhabited

/-- Each level has the one before it done, and goes along that. -/
def connect (root : Array Node) : Array Node := Id.run do
  let mut nodes := root
  let mut level := if root.isEmpty then [] else [0]
  while !level.isEmpty do
    for (a, b) in level.zip level.tail do
      nodes := nodes.modify a ({ · with next := some b })
    level := level.flatMap fun i => nodes[i]!.left.toList ++ nodes[i]!.right.toList
  return nodes
