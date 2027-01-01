# leanleet

Solves [LeetCode](https://leetcode.com) problems in Lean 4. It makes C of a solution, in one file with the
parts of Lean's library and runtime that it uses, and LeetCode takes C.

```lean
import Std.Data.HashMap

def twoSum (nums : Array Int) (target : Int) : Array Int := Id.run do
  let mut seen : Std.HashMap Int Nat := {}
  for x in nums, i in [0:nums.size] do
    if let some j := seen[target - x]? then
      return #[j, i]
    seen := seen.insert x i
  return #[]
```

## In Firefox

This needs Linux on x86-64 and [bubblewrap](https://github.com/containers/bubblewrap) (`bwrap`).

```
bazel run //leanleet:install
```

Then load `~/.local/share/leanleet/leanleet.xpi` in `about:debugging#/runtime/this-firefox`, with "Load
Temporary Add-on...". Firefox forgets it when it closes. To keep it, sign it with an account of your own at
[addons.mozilla.org](https://addons.mozilla.org/developers/) ("On your own"), or use Firefox Developer
Edition with `xpinstall.signatures.required` off.

Now Lean4 is among the languages. You get a stub with the right type, and errors in the editor. Run and
Submit send the C, and only when you press them. `\to`, `\<` and others make symbols. What you write stays
in the browser, and is in a comment in the C as well.

It is not there in contests, [whose rules](https://leetcode.com/discuss/post/951105/) forbid to generate
code.

## In an editor

Put the solution in [`solutions`](solutions) and add it to the `BUILD.bazel` there, with the function from
LeetCode's C. Then

```
bazel build //leanleet/solutions:two_sum
```

makes `bazel-bin/leanleet/solutions/two_sum.c` to paste, and `bazel test //leanleet/...` runs the tests.

## What there is

| C | Lean |
|---|---|
| `int`, `long long` | `Int` |
| `unsigned`, `uint32_t` | `Nat` |
| `bool`, `double`, `char` | `Bool`, `Float`, `Char` |
| `char*` | `String` |
| `int*`, `int**`, `char**` and others, with lengths | `Array`, in `Array` |
| `struct ListNode*` | `List Int` |
| `struct TreeNode*` | `TreeNode`, which is in the stub |
| `struct Node*`, of graphs and others | `Array Node`, in which pointers are places |
| `struct NestedInteger*`, `struct Iterator*` | `NestedInteger`, which is in the stub, and `List Int` |
| functions such as `isBadVersion` | an argument, such as `isBadVersion : Int → Bool` |
| objects such as `MountainArray*` | a structure of such functions |

A function that changes its array, list or tree, such as in Rotate Image, returns the new one instead.

Proofs can be in the solution too. Lean checks them, and they are not in the C. There is no Mathlib, only what
comes with Lean, such as `omega`, `simp` and `grind`.

A class, such as in [LRU Cache](solutions/LRUCache.lean), is a structure with the state, and each method
returns the new state, after its result if it has one:

```lean
structure LRUCache where
  ...

def LRUCache.create (capacity : Int) : LRUCache := ...
def LRUCache.get (obj : LRUCache) (key : Int) : Int × LRUCache := ...
def LRUCache.put (obj : LRUCache) (key value : Int) : LRUCache := ...
```

LeetCode's C does not say everything, so leanleet knows some functions by their names:

- `removeDuplicates`, `removeElement` and `compress` return what to keep of the array, and not its length.
- `hasCycle`, `detectCycle` and `getIntersectionNode` get all nodes in an array, and places in it.
- `lowestCommonAncestor` returns LeetCode's own node with the value of the result.

`Init` and `Std.Data` are there, and numbers of any size. For random numbers, keep a `StdGen` in the state,
as in [Random Pick](solutions/RandomPick.lean). Not there: problems for which LeetCode has no C, other
structs without pointers, and input and output. `dbg_trace` shows up
in LeetCode's output.

## How it works

Lean compiles to C itself. [`Scan`](Leanleet/Scan.lean) takes that C apart, and
[`Bundle`](Leanleet/Bundle.lean) collects what the solution uses, from its own C, from that of Lean's
library, and from [`runtime.c`](runtime.c). That is a small replacement for Lean's runtime, which is C++ and
too large. [`Signature`](Leanleet/Signature.lean) reads what LeetCode asks for, and
[`Glue`](Leanleet/Glue.lean) writes the stub and the functions that LeetCode calls.

The extension talks to the same program, which runs on your computer. Lean runs code while it compiles, and
the code comes from a web page, so it runs in a sandbox without your files and without a network.

Solutions contain code from Lean, which is under the Apache License 2.0.
