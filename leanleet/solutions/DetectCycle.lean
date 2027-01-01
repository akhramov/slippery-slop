/-- Pointers are places in the array of all nodes. -/
structure ListNode where
  val : Int
  next : Option Nat
  deriving Inhabited

/-- After as many steps as there are nodes, the list has come back to one that it has seen. -/
def detectCycle (nodes : Array ListNode) (head : Option Nat) : Option Nat := Id.run do
  let mut seen := Array.replicate nodes.size false
  let mut at' := head
  for _ in [0:nodes.size + 1] do
    let some i := at' | return none
    if seen[i]! then return some i
    seen := seen.set! i true
    at' := nodes[i]!.next
  return none
