def weave : List Int → List Int → List Int
  | a :: as, b :: bs => a :: b :: weave as bs
  | as, [] => as
  | [], bs => bs

def reorderList (head : List Int) : List Int :=
  let k := (head.length + 1) / 2
  weave (head.take k) (head.drop k).reverse
