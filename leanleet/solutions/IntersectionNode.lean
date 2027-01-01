/-- Pointers are places in the array of all nodes. -/
structure ListNode where
  val : Int
  next : Option Nat
  deriving Inhabited

/-- The places of the nodes of a list, which has no more than `fuel`. -/
def places (nodes : Array ListNode) : (fuel : Nat) → Option Nat → List Nat
  | fuel + 1, some i => i :: places nodes fuel nodes[i]!.next
  | _, _ => []

def getIntersectionNode (nodes : Array ListNode) (headA headB : Option Nat) : Option Nat := Id.run do
  let mut inA := Array.replicate nodes.size false
  for i in places nodes nodes.size headA do inA := inA.set! i true
  return (places nodes nodes.size headB).find? (inA[·]!)
