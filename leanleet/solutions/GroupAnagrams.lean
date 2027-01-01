import Std.Data.HashMap

def groupAnagrams (strs : Array String) : Array (Array String) := Id.run do
  let mut groups : Std.HashMap String (Array String) := {}
  for s in strs do
    groups := groups.alter (String.ofList s.toList.mergeSort) fun g => some ((g.getD #[]).push s)
  return groups.valuesArray
