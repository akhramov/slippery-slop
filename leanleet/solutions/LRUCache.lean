import Std.Data.HashMap
import Std.Data.TreeMap

/-- Each value has the time of its last use, and `order` has the keys by that time. -/
structure LRUCache where
  capacity : Nat
  time : Nat := 0
  values : Std.HashMap Int (Int × Nat) := {}
  order : Std.TreeMap Nat Int := {}

def LRUCache.create (capacity : Int) : LRUCache := { capacity := capacity.toNat }

def LRUCache.touch (c : LRUCache) (key value : Int) : LRUCache :=
  let order := match c.values[key]? with
    | some (_, t) => c.order.erase t
    | none => c.order
  { c with time := c.time + 1, values := c.values.insert key (value, c.time), order := order.insert c.time key }

def LRUCache.get (c : LRUCache) (key : Int) : Int × LRUCache :=
  match c.values[key]? with
  | some (v, _) => (v, c.touch key v)
  | none => (-1, c)

def LRUCache.put (c : LRUCache) (key value : Int) : LRUCache :=
  let c := c.touch key value
  if c.values.size ≤ c.capacity then c else
    match c.order.minEntry? with
    | some (t, k) => { c with values := c.values.erase k, order := c.order.erase t }
    | none => c
