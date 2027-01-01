inductive TreeNode where
  | nil
  | node (val : Int) (left right : TreeNode)

def words : TreeNode → List String → List String
  | .nil, rest => "." :: rest
  | .node v l r, rest => toString v :: words l (words r rest)

def serialize (root : TreeNode) : String := " ".intercalate (words root [])

/-- From the end, each node takes its two children off the stack. -/
def deserialize (data : String) : TreeNode :=
  let step (w : String) (stack : List TreeNode) : List TreeNode :=
    match w.toInt?, stack with
    | some v, l :: r :: rest => .node v l r :: rest
    | _, _ => .nil :: stack
  (((data.splitOn " ").foldr step []).head?).getD .nil
