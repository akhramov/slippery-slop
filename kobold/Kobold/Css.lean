/-! Style sheets, in which only the addresses have to change. -/

namespace Css

/-- `address` gives what an address becomes. One that leads nowhere is allowed in CSS, one that is missing is not. -/
def rewrite (css : String) (address : String → Option String) : String :=
  match css.splitOn "kindle:" with
  | [] => css
  | first :: rest => rest.foldl (init := first) fun out piece =>
    let url := piece.toList.takeWhile fun c => !c.isWhitespace && !"\"');".contains c
    out ++ (address ("kindle:" ++ String.ofList url)).getD "missing" ++ String.ofList (piece.toList.drop url.length)

end Css
