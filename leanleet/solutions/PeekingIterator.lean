/-- What is still to come. -/
structure PeekingIterator where
  items : List Int

def PeekingIterator.create (iter : List Int) : PeekingIterator := ⟨iter⟩

def PeekingIterator.peek (obj : PeekingIterator) : Int × PeekingIterator := (obj.items.headD 0, obj)

def PeekingIterator.next (obj : PeekingIterator) : Int × PeekingIterator :=
  (obj.items.headD 0, ⟨obj.items.tail⟩)

def PeekingIterator.hasNext (obj : PeekingIterator) : Bool × PeekingIterator := (!obj.items.isEmpty, obj)
