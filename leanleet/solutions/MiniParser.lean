inductive NestedInteger where
  | integer (value : Int)
  | list (items : List NestedInteger)

/-- `open'` has the lists that are not closed yet, the innermost first, each from its end. -/
def parse : List Char → (sign value : Int) → (digits : Bool) → (open' : List (List NestedInteger)) → NestedInteger
  | c :: cs, sign, value, digits, open' =>
    let done := match digits, open' with
      | true, l :: ls => (.integer (sign * value) :: l) :: ls
      | _, _ => open'
    match c, done with
    | '[', _ => parse cs 1 0 false ([] :: open')
    | '-', _ => parse cs (-1) 0 false open'
    | ',', _ => parse cs 1 0 false done
    | ']', l :: outer :: ls => parse cs 1 0 false ((.list l.reverse :: outer) :: ls)
    | ']', [l] => .list l.reverse
    | c, _ => parse cs sign (value * 10 + (c.toNat - 48)) true open'
  | [], sign, value, _, _ => .integer (sign * value)

def deserialize (s : String) : NestedInteger := parse s.toList 1 0 false []
