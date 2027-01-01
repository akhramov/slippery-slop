import Numbers

def main (args : List String) : IO Unit :=
  IO.print (numbers args[0]!.toInt! args[1]!.toInt!)
