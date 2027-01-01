import Leanleet.Signature

/-!
The Lean that a problem starts with, what goes after the solution, and the C between that and LeetCode's.

The C makes objects as Lean has them for numbers, strings, arrays and pairs. Structures go as pairs, and the
Lean after the solution makes them from those, so that the C need not know how Lean lays them out.
-/

namespace Leanleet

/-! ### Lean -/

private def Ty.lean (t : Ty) (inner : Bool := false) : String :=
  let paren (s : String) := if inner then s!"({s})" else s
  match t with
  | .int | .long => "Int"
  | .uint | .ulong => "Nat"
  | .bool => "Bool"
  | .double => "Float"
  | .char => "Char"
  | .string => "String"
  | .list | .iterator => paren "List Int"
  | .tree => "TreeNode"
  | .nested => "NestedInteger"
  | .array e => paren s!"Array {e.lean true}"
  | .graph n => paren s!"Array {n}"
  | .pointer _ => paren "Option Nat"
  | .opaque n => n

private def Ty.has (p : Ty → Bool) : Ty → Bool
  | .array e => p (.array e) || e.has p
  | t => p t

private def Field.lean : Field → String
  | .value t => t.lean
  | .pointer => "Option Nat"
  | .pointers _ => "Array Nat"

/-- A function without arguments gets a number, as it returns something else each time. -/
private def Api.lean (a : Api) (inner : Bool := false) : String :=
  if a.of.isSome && a.params.isEmpty then a.result.lean
  else
    let ps := if a.params.isEmpty then ["Nat"] else a.params.map (·.ty.lean)
    let t := " → ".intercalate (ps ++ [a.result.lean])
    if inner then s!"({t})" else t

private def Signature.apisOf (s : Signature) (name : String) : List Api := s.apis.filter (·.of == some name)

private def Function.leanResult (f : Function) (cls : Option String) : String :=
  match f.kind, f.result with
  | .method, some t => s!"{t.lean true} × {cls.getD ""}"
  | .plain, r => ((r <|> f.changed.map (·.ty)).getD .int).lean
  | _, _ => cls.getD ""

/-- Those that there is Lean for. -/
private def Signature.inLean (s : Signature) : List Function := s.functions.filter (·.kind != .free)

def Signature.leanNames (s : Signature) : List String := s.inLean.map (·.leanName)

private def Signature.types (s : Signature) : String := Id.run do
  let mut out := ""
  let types := s.functions.flatMap fun f => f.params.map (·.ty) ++ f.result.toList
  if types.any (·.has (· == .tree)) then
    out := out ++ "inductive TreeNode where\n  | nil\n  | node (val : Int) (left right : TreeNode)\n\n"
  if types.any (·.has (· == .nested)) then
    out := out ++ "inductive NestedInteger where\n  | integer (value : Int)\n  | list (items : List NestedInteger)\n\n"
  for t in s.structs do
    out := out ++ "/-- Pointers are places in the array of all nodes. -/\n" ++ s!"structure {t.name} where\n"
    for (n, f) in t.fields do out := out ++ s!"  {leanName n} : {f.lean}\n"
    out := out ++ "  deriving Inhabited\n\n"
  for name in (s.apis.filterMap (·.of)).eraseDups do
    out := out ++ s!"structure {name} where\n"
    for a in s.apisOf name do out := out ++ s!"  {leanName a.name} : {a.lean}\n"
    out := out ++ "\n"
  if let some c := s.cls then
    out := out ++ s!"/-- The state. Each method returns the new one. -/\nstructure {c} where\n\n"
  return out

/-- What to start from. -/
def Signature.stub (s : Signature) : String :=
  let defs := s.inLean.map fun f => Id.run do
    let mut notes := []
    if f.keeps then notes := notes ++ [s!"The result is what to keep of `{(f.changed.map (·.name)).getD ""}`."]
    else if f.kind == .plain && f.result.isNone then
      notes := notes ++ [s!"The result is what `{(f.changed.map (·.name)).getD ""}` is to become."]
    let graphs := f.params.filter (·.ty matches .graph _)
    if f.params.any (·.ty matches .pointer _) then
      notes := notes ++ ["`nodes` has all nodes, and the others say which."]
    else if let g :: _ := graphs then
      notes := notes ++ [s!"`{g.name}` has all nodes, with the one that LeetCode gives first."]
    if f.result.any (· matches .graph _) then notes := notes ++ ["The first node of the result is the one to return."]
    for a in s.free do
      if a.params.isEmpty then notes := notes ++ [s!"Each `{a.name} n` is another call, so use each `n` once."]
    let note := if notes.isEmpty then "" else s!"/-- {" ".intercalate notes} -/\n"
    let self := if f.kind == .method then s!" ({leanName f.self} : {s.cls.getD ""})" else ""
    let apis := s.free.map fun a => s!" ({leanName a.name} : {a.lean})"
    let ps := f.params.map fun p => s!" ({leanName p.name} : {p.ty.lean})"
    return note ++ s!"def {f.leanName}{self}{String.join apis}{String.join ps} : {f.leanResult s.cls} :=\n  sorry\n"
  s.types ++ "\n".intercalate defs

/-- The name in C of what `adapter` makes of a function. -/
private def exported (i : Nat) : String := s!"leanleet_solution{i}"

def Signature.exported (s : Signature) : List String := (List.range s.inLean.length).map Leanleet.exported

private def tuple (xs : List String) : String := s!"({", ".intercalate xs})"

/-- The type of what the C makes, and the solution's own from that. -/
private def Signature.fromC (s : Signature) (t : Ty) (e : String) : String × String :=
  let build (name : String) (fields types : List String) :=
    let xs := (List.range fields.length).map (s!"x{·}")
    let set := ", ".intercalate (fields.zipWith (fun f x => s!"{leanName f} := {x}") xs)
    (" × ".intercalate types, s!"fun {tuple xs} => (\{ {set} } : {name})")
  match t with
  | .graph n =>
    let fs := ((s.struct? n).map (·.fields)).getD []
    let (type, f) := build n (fs.map (·.1)) (fs.map (·.2.lean))
    (s!"Array ({type})", s!"({e}.map {f})")
  | .opaque n =>
    let fs := s.apisOf n
    let (type, f) := build n (fs.map (·.name)) (fs.map (·.lean true))
    (type, s!"(({f}) {e})")
  | t => (t.lean, e)

/-- What the C takes, and that from the solution's own. -/
private def Signature.toC (s : Signature) (t : Ty) (e : String) : String × String :=
  match t with
  | .graph n =>
    let fs := ((s.struct? n).map (·.fields)).getD []
    (s!"Array ({" × ".intercalate (fs.map (·.2.lean))})",
      s!"({e}.map fun n => {tuple (fs.map fun f => s!"n.{leanName f.1}")})")
  | t => (t.lean, e)

/-- What goes after the solution, in three lines for each function. It is an error there if the solution's
type is not the right one.

One without arguments gets one, as it would be a variable in C otherwise. The state goes in and out in pairs,
as Lean passes some types as something else than objects when they are on their own, and the C does not know
what the state is. -/
def Signature.adapter (s : Signature) : String :=
  String.join <| s.inLean.zipIdx.map fun (f, i) =>
    let c := s.cls.getD ""
    let self := f.kind == .method
    let result := f.leanResult s.cls
    let type := " → ".intercalate ((if self then [c] else []) ++ s.free.map (·.lean true) ++
      f.params.map (·.ty.lean) ++ [result])
    let ins := f.params.zipIdx.map fun (p, i) => s.fromC p.ty s!"a{i}"
    let apis := s.free.zipIdx.map fun (a, i) => (s!"f{i}", a.lean)
    let binders := (if self then s!" (s : {c} × Unit)" else if ins.isEmpty && apis.isEmpty then " (_ : Unit)" else "") ++
      String.join (apis.map fun (x, t) => s!" ({x} : {t})") ++
      String.join (ins.zipIdx.map fun ((t, _), i) => s!" (a{i} : {t})")
    let args := String.join ((apis.map (·.1) ++ ins.map (·.2)).map (" " ++ ·))
    let call := s!"(_root_.{f.leanName} : {type}){if self then " s.1" else ""}{args}"
    let (out, call) := match f.kind, f.result with
      | .plain, some t => s.toC t s!"({call})"
      | .plain, none => (result, call)
      | .method, some t =>
        let (out, value) := s.toC t "r.1"
        (s!"({out}) × {c}", s!"let r := {call}; ({value}, r.2)")
      | _, _ => (s!"Unit × {c}", s!"((), {call})")
    s!"\n@[export {Leanleet.exported i}] def Leanleet.solution{i}{binders} : {out} :=\n  {call}\n"

/-! ### C -/

private def Ty.c : Ty → String
  | .int => "int"
  | .uint => "unsigned"
  | .long => "long long"
  | .ulong => "unsigned long long"
  | .bool => "bool"
  | .double => "double"
  | .char => "char"
  | .string => "char*"
  | .list => "struct ListNode*"
  | .tree => "struct TreeNode*"
  | .nested => "struct NestedInteger*"
  | .iterator => "struct Iterator*"
  | .array e => e.c ++ "*"
  | .graph n | .pointer n => s!"struct {n}*"
  | .opaque _ => "void*"

/-- Whether it is passed as it is, and not as an object. -/
private def Ty.unboxed : Ty → Bool
  | .bool | .double | .char => true
  | _ => false

/-- The length of a row. -/
private def row (sizes i : String) : String :=
  if sizes.startsWith "=" then (sizes.drop 1).toString else s!"{sizes}[{i}]"

/-- The object for the C expression `e`. -/
private def Ty.toObject (t : Ty) (e size sizes : String) (depth : Nat := 0) : String :=
  match t with
  | .int | .long => s!"lean_int64_to_int({e})"
  | .uint | .ulong => s!"lean_uint64_to_nat({e})"
  | .bool => s!"lean_box({e})"
  | .double => s!"lean_box_float({e})"
  | .char => s!"lean_box_uint32((unsigned char){e})"
  | .string => s!"lean_mk_string({e})"
  | .list => s!"lc_list_in({e})"
  | .tree => s!"lc_tree_in({e})"
  | .nested => s!"lc_nested_in({e})"
  | .iterator => s!"lc_iterator_in({e})"
  | .graph n => s!"lc_{n}_in({e})"
  | .pointer _ => s!"lc_pointer({e})"
  | .opaque n => s!"lc_{n}_in({e})"
  | .array el =>
    let (i, a) := (s!"i{depth}", s!"a{depth}")
    let item := el.toObject s!"{e}[{i}]" (row sizes i) "" (depth + 1)
    s!"(\{size_t n{depth}={size};lean_object*{a}=lean_alloc_array(n{depth},n{depth});\
      for(size_t {i}=0;{i}<n{depth};{i}++)lean_array_cptr({a})[{i}]={item};{a};})"

/-- The C value of the object `e`. `size` and `sizes` are where the lengths go. -/
private def Ty.ofObject (t : Ty) (e size sizes : String) (depth : Nat := 0) : String :=
  match t with
  | .int => s!"(int)lc_int({e})"
  | .long => s!"lc_int({e})"
  | .uint => s!"(unsigned)lean_uint64_of_nat({e})"
  | .ulong => s!"lean_uint64_of_nat({e})"
  | .bool => s!"(bool)lean_unbox({e})"
  | .double => s!"lean_unbox_float({e})"
  | .char => s!"(char)lean_unbox_uint32({e})"
  | .string => s!"lc_str({e})"
  | .list => s!"lc_list_out({e})"
  | .tree => s!"lc_tree_out({e})"
  | .nested => s!"lc_nested_out({e})"
  | .graph n => s!"lc_{n}_out({e})"
  | .pointer _ => s!"lc_pointer_out({e})"
  | .iterator | .opaque _ => "0"
  | .array el =>
    let (i, n, a, r) := (s!"i{depth}", s!"n{depth}", s!"a{depth}", s!"r{depth}")
    let rows := if sizes.isEmpty then "" else s!"{sizes}=malloc(({n}+1)*sizeof(int));"
    let item := el.ofObject s!"{a}[{i}]" (row sizes i) "" (depth + 1)
    s!"(\{size_t {n}=lean_array_size({e});lean_object**{a}=lean_array_cptr({e});{size}={n};{rows}\
      {el.c}*{r}=malloc(({n}+1)*sizeof({el.c}));for(size_t {i}=0;{i}<{n};{i}++){r}[{i}]={item};{r};})"

/-- Puts the object `e` in the place of the array `to`. -/
private def Ty.store (t : Ty) (e to size sizes : String) (depth : Nat := 0) : String :=
  match t with
  | .array el =>
    let (i, a) := (s!"i{depth}", s!"a{depth}")
    let item := match el with
      | .array _ => el.store s!"{a}[{i}]" s!"{to}[{i}]" (row sizes i) "" (depth + 1)
      | _ => s!"{to}[{i}]={el.ofObject s!"{a}[{i}]" "" ""};"
    s!"\{lean_object**{a}=lean_array_cptr({e});\
      for(size_t {i}=0;{i}<lean_array_size({e})&&{i}<(size_t){size};{i}++)\{{item}}}"
  -- C has the first node, so that one has to stay the first.
  | .list | .tree => s!"\{{t.c} lc_v={t.ofObject e "" ""};if({to}&&lc_v)*{to}=*lc_v;}"
  | _ => ""

/-- The pairs that Lean has for several values. -/
private def pairs : List String → String
  | [] => "lean_box(0)"
  | [x] => x
  | x :: xs => s!"lc_pair({x},{pairs xs})"

/-- From a node to the array of all that it leads to, and back. -/
private def Struct.functions (s : Struct) (both : Bool) : String := Id.run do
  let t := s!"struct {s.name}"
  let get := s.fields.map fun (n, f) => match f with
    | .value ty => ty.toObject s!"x->{n}" "" ""
    | .pointer => s!"lc_pointer(x->{n})"
    | .pointers count => s!"(\{lean_object*b=lean_alloc_array(0,x->{count});for(int j=0;j<x->{count};j++)\
        if(x->{n}[j])b=lean_array_push(b,lean_usize_to_nat(lc_place(x->{n}[j])));b;})"
  -- It gets longer while this goes on. The fields are read in their order, so that the nodes have one too.
  let mut out := s!"static lean_object*lc_{s.name}_all(void)\{lean_object*a=lean_alloc_array(0,0);\
    for(size_t i=0;i<lc_places_n;i++)\{{t}*x=lc_places[i];"
  for (g, i) in get.zipIdx do out := out ++ s!"lean_object*f{i}={g};"
  out := out ++ s!"a=lean_array_push(a,{pairs ((List.range get.length).map (s!"f{·}"))});}return a;}\n"
  out := out ++ s!"static lean_object*lc_{s.name}_in({t}*x)\{lc_places_start();if(x)lc_place(x);return lc_{s.name}_all();}\n"
  if !both then return out
  out := out ++ s!"static {t}*lc_{s.name}_out(lean_object*a)\{size_t n=lean_array_size(a);{t}**q=calloc(n+1,sizeof(*q));\
    for(size_t i=0;i<n;i++)q[i]=calloc(1,sizeof({t}));for(size_t i=0;i<n;i++)\{lean_object*o=lean_array_cptr(a)[i];"
  for ((n, f), i) in s.fields.zipIdx do
    let v := if i + 1 == s.fields.length then "o" else "lean_ctor_get(o,0)"
    out := out ++ match f with
      | .value ty => s!"q[i]->{n}={ty.ofObject v "" ""};"
      | .pointer => s!"q[i]->{n}=q[lc_index({v},n)];"
      | .pointers count => s!"\{lean_object*b={v};size_t m=lean_array_size(b);q[i]->{count}=m;\
          q[i]->{n}=malloc((m+1)*sizeof(*q));for(size_t j=0;j<m;j++)\{lean_object*k=lean_array_cptr(b)[j];\
          q[i]->{n}[j]=q[lean_is_scalar(k)&&lean_unbox(k)<n?lean_unbox(k):n];}}"
    if i + 1 != s.fields.length then out := out ++ "o=lean_ctor_get(o,1);"
  return out ++ s!"}{t}*r=q[0];free(q);return r;}\n"

/-- LeetCode's function as one of Lean's, with the object that it is for as the first argument. -/
private def Api.function (a : Api) : String :=
  let xs := (List.range (max 1 a.params.length)).map (s!"x{·}")
  let xs := if a.of.isSome then "o" :: xs.take a.params.length else xs
  let args := (if a.of.isSome then ["(void*)(size_t)lean_unbox_uint64(o)"] else []) ++
    a.params.zipIdx.map fun (p, i) => p.ty.ofObject s!"x{i}" "" ""
  s!"static lean_object*lc_api_{a.name}({",".intercalate (xs.map ("lean_object*" ++ ·))})\{\
    {a.result.c} r={a.name}({",".intercalate args});{String.join (xs.map (s!"lean_dec({·});"))}\
    return {a.result.toObject "r" "" ""};}\n"

private def Api.object (a : Api) : String :=
  let n := a.params.length
  if a.of.isSome && n == 0 then s!"lc_api_{a.name}(lean_box_uint64((size_t)o))"
  else if a.of.isSome then
    s!"(\{lean_object*c=lean_alloc_closure(lc_api_{a.name},{n + 1},1);lean_closure_set(c,0,lean_box_uint64((size_t)o));c;})"
  else s!"lean_alloc_closure(lc_api_{a.name},{max 1 n},0)"

private def nestedIn := "static lean_object*lc_nested_in(struct NestedInteger*x){\
  if(NestedIntegerIsInteger(x)){lean_object*r=lean_alloc_ctor(0,1,0);\
  lean_ctor_set(r,0,lean_int64_to_int(NestedIntegerGetInteger(x)));return r;}\
  lean_object*l=lean_box(0);struct NestedInteger**a=NestedIntegerGetList(x);\
  for(int i=NestedIntegerGetListSize(x);i-->0;){lean_object*c=lean_alloc_ctor(1,2,0);\
  lean_ctor_set(c,0,lc_nested_in(a[i]));lean_ctor_set(c,1,l);l=c;}\
  lean_object*r=lean_alloc_ctor(1,1,0);lean_ctor_set(r,0,l);return r;}\n"

private def nestedOut := "static struct NestedInteger*lc_nested_out(lean_object*o){\
  struct NestedInteger*r=NestedIntegerInit();lean_object*l=lean_ctor_get(o,0);\
  if(lean_obj_tag(o)==0)NestedIntegerSetInteger(r,lc_int(l));\
  else for(;!lean_is_scalar(l);l=lean_ctor_get(l,1))NestedIntegerAdd(r,lc_nested_out(lean_ctor_get(l,0)));\
  return r;}\n"

private def iteratorIn := "static lean_object*lc_iterator_in(struct Iterator*x){\
  lean_object*a=lean_alloc_array(0,0),*l=lean_box(0);\
  while(x->hasNext())a=lean_array_push(a,lean_int64_to_int(x->next()));\
  for(size_t i=lean_array_size(a);i-->0;){lean_object*c=lean_alloc_ctor(1,2,0),*v=lean_array_cptr(a)[i];\
  lean_inc(v);lean_ctor_set(c,0,v);lean_ctor_set(c,1,l);l=c;}lean_dec(a);return l;}\n"

private def Function.wrapper (f : Function) (cls : String) (apis : List Api) (exported : String) : String := Id.run do
  let mut out := s!"{f.header}\{leanleet_start();"
  if f.kind == .free then
    return out ++ s!"lean_dec({f.self}->state);free({f.self});}\n"
  let mut args := []
  if f.kind == .method then
    -- It gives its state away, so that Lean can change that in place.
    out := out ++ s!"lean_object*lc_s=lean_alloc_ctor(0,2,0);lean_ctor_set(lc_s,0,{f.self}->state);\
      lean_ctor_set(lc_s,1,lean_box(0));"
    args := ["lc_s"]
  for (a, i) in apis.zipIdx do
    out := out ++ s!"lean_object*lc_f{i}={a.object};"
    args := args ++ [s!"lc_f{i}"]
  -- The nodes come first, and are known only after the pointers to them.
  let shared := f.params.any (·.ty matches .pointer _)
  if shared then out := out ++ "lc_places_start();"
  let mut last := ""
  for (p, i) in f.params.zipIdx do
    if p.ty.unboxed then
      args := args ++ [if p.ty == .char then s!"(unsigned char){p.name}" else p.name]
    else if let (true, .graph n) := (shared, p.ty) then
      last := s!"lean_object*lc_p{i}=lc_{n}_all();"
      args := args ++ [s!"lc_p{i}"]
    else
      out := out ++ s!"lean_object*lc_p{i}={p.ty.toObject p.name p.size p.sizes};"
      args := args ++ [s!"lc_p{i}"]
  out := out ++ last
  if args.isEmpty then args := ["lean_box(0)"]
  let call := s!"{exported}({", ".intercalate args})"
  let value (t : Ty) (e : String) := t.ofObject e s!"*{f.size}" (if f.sizes.isEmpty then "" else s!"(*{f.sizes})")
  let value (t : Ty) (e : String) :=
    -- It asks for the node itself, and no two have the same value.
    if f.name == "lowestCommonAncestor" && t == .tree then
      s!"lc_tree_find({((f.params.head?).map (·.name)).getD "0"},{e})"
    else value t e
  let state (to : String) := s!"{to}->state=lean_ctor_get(lc_r,1);lean_inc({to}->state);"
  match f.kind, f.result with
  | .create, _ =>
    return out ++ s!"lean_object*lc_r={call};{cls}*lc_o=malloc(sizeof({cls}));{state "lc_o"}\
      lean_dec(lc_r);return lc_o;}\n"
  | .method, none => return out ++ s!"lean_object*lc_r={call};{state f.self}lean_dec(lc_r);}\n"
  | .method, some t =>
    return out ++ s!"lean_object*lc_r={call};{state f.self}{t.c} lc_v={value t "lean_ctor_get(lc_r,0)"};\
      lean_dec(lc_r);return lc_v;}\n"
  | _, some t =>
    if t.unboxed then return out ++ s!"return {call};}\n"
    return out ++ s!"lean_object*lc_r={call};{t.c} lc_v={value t "lc_r"};lean_dec(lc_r);return lc_v;}\n"
  | _, none =>
    let p := f.changed.getD default
    return out ++ s!"lean_object*lc_r={call};{p.ty.store "lc_r" p.name p.size p.sizes}\
      {if f.keeps then "int lc_v=lean_array_size(lc_r);" else ""}lean_dec(lc_r);{if f.keeps then "return lc_v;" else ""}}\n"

/-- What LeetCode calls. -/
def Signature.wrapper (s : Signature) : String := Id.run do
  let cls := match s.cls with | some c => if s.isStruct then s!"struct {c}" else c | none => ""
  let mut out := match s.cls with
    | some c => if s.isStruct then s!"struct {c}\{lean_object*state;};\n" else s!"typedef struct\{lean_object*state;}{c};\n"
    | none => ""
  let results := s.functions.filterMap (·.result)
  let params := s.functions.flatMap (·.params.map (·.ty))
  for t in s.structs do out := out ++ t.functions (results.contains (.graph t.name))
  for a in s.apis do out := out ++ a.function
  for name in (s.apis.filterMap (·.of)).eraseDups do
    let fs := s.apisOf name
    -- In the order of the fields.
    out := out ++ s!"static lean_object*lc_{name}_in(void*o)\{"
    for (a, i) in fs.zipIdx do out := out ++ s!"lean_object*f{i}={a.object};"
    out := out ++ s!"return {pairs ((List.range fs.length).map (s!"f{·}"))};}\n"
  if params.any (·.has (· == .nested)) then out := out ++ nestedIn
  if results.any (·.has (· == .nested)) then out := out ++ nestedOut
  if params.contains .iterator then out := out ++ iteratorIn
  let mut exported := s.exported
  for f in s.functions do
    out := out ++ f.wrapper cls s.free (exported.headD "")
    if f.kind != .free then exported := exported.drop 1
  return out

end Leanleet
