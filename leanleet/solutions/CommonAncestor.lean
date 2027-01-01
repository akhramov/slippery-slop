inductive TreeNode where
  | nil
  | node (val : Int) (left right : TreeNode)

def TreeNode.val? : TreeNode → Option Int
  | .nil => none
  | .node v _ _ => some v

/-- The lowest node with both below it, or else the one of them that is there. -/
def search (p q : Option Int) : TreeNode → TreeNode
  | .nil => .nil
  | t@(.node v l r) =>
    if some v == p || some v == q then t
    else match search p q l, search p q r with
      | .nil, b => b
      | a, .nil => a
      | _, _ => t

def lowestCommonAncestor (root p q : TreeNode) : TreeNode := search p.val? q.val? root
