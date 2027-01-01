inductive TreeNode where
  | nil
  | node (val : Int) (left right : TreeNode)

def TreeNode.levels : TreeNode → List (List Int)
  | nil => []
  | node val left right => [val] :: join left.levels right.levels
where
  join : List (List Int) → List (List Int) → List (List Int)
    | a :: as, b :: bs => (a ++ b) :: join as bs
    | [], bs => bs
    | as, [] => as

def levelOrder (root : TreeNode) : Array (Array Int) :=
  root.levels.toArray.map List.toArray
