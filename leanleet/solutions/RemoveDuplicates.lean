/-- The result is what to keep of `nums`. -/
def removeDuplicates (nums : Array Int) : Array Int :=
  nums.foldl (init := #[]) fun kept x => if kept.back? == some x then kept else kept.push x
