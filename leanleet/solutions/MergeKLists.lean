def mergeKLists (lists : Array (List Int)) : List Int :=
  lists.toList.flatten.mergeSort
