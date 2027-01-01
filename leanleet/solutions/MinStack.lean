/-- Each item has the least one up to there beside it. -/
structure MinStack where
  items : List (Int × Int)

def MinStack.create : MinStack := ⟨[]⟩

def MinStack.push (s : MinStack) (val : Int) : MinStack :=
  ⟨(val, match s.items with | (_, m) :: _ => min m val | [] => val) :: s.items⟩

def MinStack.pop (s : MinStack) : MinStack := ⟨s.items.drop 1⟩

def MinStack.top (s : MinStack) : Int × MinStack := ((s.items.head?.getD (0, 0)).1, s)

def MinStack.getMin (s : MinStack) : Int × MinStack := ((s.items.head?.getD (0, 0)).2, s)
