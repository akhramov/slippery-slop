/-- Whether `word` starts at a cell. Cells of the way so far are blank. -/
def search (board : Array (Array Char)) (i j : Nat) : List Char → Bool
  | [] => true
  | c :: cs =>
    if (board[i]?.bind (·[j]?)) != some c then false
    else
      let board := board.modify i (·.set! j ' ')
      cs.isEmpty || search board (i + 1) j cs || search board i (j + 1) cs
        || (i > 0 && search board (i - 1) j cs) || (j > 0 && search board i (j - 1) cs)

def exist (board : Array (Array Char)) (word : String) : Bool :=
  (List.range board.size).any fun i => (List.range board[0]!.size).any fun j => search board i j word.toList
