inductive NestedInteger where
  | integer (value : Int)
  | list (items : List NestedInteger)

mutual
def NestedInteger.flat : NestedInteger → List Int → List Int
  | .integer n, rest => n :: rest
  | .list items, rest => flatAll items rest
def NestedInteger.flatAll : List NestedInteger → List Int → List Int
  | [], rest => rest
  | i :: is, rest => i.flat (flatAll is rest)
end

/-- What is still to come. -/
structure NestedIterator where
  items : List Int

def NestedIterator.create (nestedList : Array NestedInteger) : NestedIterator :=
  ⟨(NestedInteger.list nestedList.toList).flat []⟩

def NestedIterator.hasNext (iter : NestedIterator) : Bool × NestedIterator := (!iter.items.isEmpty, iter)

def NestedIterator.next (iter : NestedIterator) : Int × NestedIterator :=
  (iter.items.headD 0, ⟨iter.items.tail⟩)
