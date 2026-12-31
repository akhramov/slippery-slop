import Std.Data.HashMap
import Ytunes.Keysyms
import Ytunes.Text
import Ytunes.Window

/-! Turns the keyboard layout that the compositor sends into characters. -/

-- Tables are only needed while a layout is read, so do not keep them as constants.
set_option compiler.extract_closed false

namespace Xkb

private structure Kind where
  mods : Nat
  /-- Modifiers and the level they select. -/
  map : List (Nat × Nat)

private structure Keycap where
  kind : String
  syms : Array UInt32

structure Keymap where
  private kinds : Std.HashMap String Kind := {}
  /-- For each code, one for each layout. -/
  private keys : Std.HashMap Nat (Array Keycap) := {}

/-- Layouts give symbols by name or, in newer versions of libxkbcommon, by number. -/
private def special : List (String × String × Char) :=
  [("Return", "0xff0d", '\n'), ("KP_Enter", "0xff8d", '\n'), ("Tab", "0xff09", '\t'), ("ISO_Left_Tab", "0xfe20", '\t'), ("BackSpace", "0xff08", Key.back),
   ("Escape", "0xff1b", Key.escape), ("Delete", "0xffff", Key.delete), ("KP_Delete", "0xff9f", Key.delete),
   ("Up", "0xff52", Key.up), ("KP_Up", "0xff97", Key.up), ("Down", "0xff54", Key.down), ("KP_Down", "0xff99", Key.down),
   ("Left", "0xff51", Key.left), ("KP_Left", "0xff96", Key.left), ("Right", "0xff53", Key.right), ("KP_Right", "0xff98", Key.right),
   ("Home", "0xff50", Key.home), ("KP_Home", "0xff95", Key.home), ("End", "0xff57", Key.end), ("KP_End", "0xff9c", Key.end),
   ("Prior", "0xff55", Key.pageUp), ("KP_Prior", "0xff9a", Key.pageUp), ("Next", "0xff56", Key.pageDown), ("KP_Next", "0xff9b", Key.pageDown),
   ("KP_Decimal", "0xffae", '.'), ("KP_Separator", "0xffac", ','), ("KP_Divide", "0xffaf", '/'), ("KP_Multiply", "0xffaa", '*'),
   ("KP_Subtract", "0xffad", '-'), ("KP_Add", "0xffab", '+')]

private def names : Std.HashMap String Char :=
  let rec go : List String → Std.HashMap String Char → Std.HashMap String Char
    | n :: v :: u :: r, h =>
      let c := Char.ofNat ((Text.parseHex u).getD 0)
      go r ((h.insertIfNew n c).insertIfNew ("0x" ++ v) c)
    | _, h => h
  special.foldl (fun h (n, v, c) => (h.insert n c).insert v c) (go ((keysyms.splitOn " ").filter (· != "")) {})

private def symbol (names : Std.HashMap String Char) (n : String) : UInt32 :=
  let known := ((names[n]?).map Char.val).getD 0
  match n.toList with
  | [c] => c.val
  | 'K' :: 'P' :: '_' :: [d] => d.val
  | 'U' :: r => match if r.length ≥ 4 then Text.parseHex (String.ofList r) else none with
    | some v => v.toUInt32
    | none => known
  | '0' :: 'x' :: r => match Text.parseHex (String.ofList r) with
    | some v =>
      if (0x20 ≤ v && v < 0x7f) || (0xa0 ≤ v && v < 0x100) then v.toUInt32
      else if 0xffb0 ≤ v && v ≤ 0xffb9 then (v - 0xffb0 + 48).toUInt32
      else if 0x1000100 ≤ v && v ≤ 0x110ffff then (v - 0x1000000).toUInt32
      else known
    | none => 0
  | _ => known

/-- Whether a symbol is on the keypad, where Num Lock chooses the level. -/
private def onKeypad (n : String) : Bool :=
  n.startsWith "KP_" || (n.startsWith "0x" && match Text.parseHex (String.ofList (n.toList.drop 2)) with | some v => 0xff80 ≤ v && v ≤ 0xffbd | none => false)

/-- Virtual modifiers sit on these real ones in every layout in practice. -/
private def modifiers (s : String) : Nat :=
  (s.splitOn "+").foldl (init := 0) fun n m => n ||| match m.trimAscii.toString with
    | "Shift" => 1 | "Lock" => 2 | "Control" => 4 | "Mod1" | "Alt" | "Meta" => 8 | "Mod2" | "NumLock" => 16
    | "Mod3" | "LevelFive" => 32 | "Mod4" | "Super" | "Hyper" => 64 | "Mod5" | "LevelThree" | "AltGr" => 128 | _ => 0

private def before (s mark : String) : String := (s.splitOn mark).headD ""
private def after (s mark : String) : String := mark.intercalate ((s.splitOn mark).drop 1)
private def trim (s : String) : String := s.trimAscii.toString

/-- The type of a key that does not name one. -/
private def guess (syms : Array UInt32) (keypad : Bool) : String :=
  let letters (i : Nat) := let a := Char.ofNat (syms.getD i 0).toNat; Text.upper a != a && (Text.upper a).val == syms.getD (i + 1) 0
  if syms.size ≤ 1 then "ONE_LEVEL"
  else if syms.size == 2 then (if letters 0 then "ALPHABETIC" else if keypad then "KEYPAD" else "TWO_LEVEL")
  else if letters 0 then (if letters 2 then "FOUR_LEVEL_ALPHABETIC" else "FOUR_LEVEL_SEMIALPHABETIC") else "FOUR_LEVEL"

/-- Lists of symbols and types in a key's description. -/
private def keycaps (names : Std.HashMap String Char) (body : String) : Array Keycap := Id.run do
  let mut out := #[]
  let mut kinds : List String := []
  let mut symbols := true
  for part in body.splitOn "[" do
    -- `part` is the content of a bracket, and what follows it up to the next one.
    let inside := trim (before part "]")
    if part.any (· == ']') && symbols && !inside.toNat?.isSome && !inside.startsWith "Group" then
      let list := (inside.splitOn ",").map trim
      let syms := (list.map (symbol names)).toArray
      out := out.push { syms, kind := (kinds[out.size]?.or kinds.head?).getD (guess syms (list.any onKeypad)) }
    let rest := if part.any (· == ']') then after part "]" else part
    if Text.contains rest "\"" then kinds := kinds ++ [(rest.splitOn "\"").getD 1 ""]
    if Text.contains rest "actions" then symbols := false
    else if Text.contains rest "symbols" then symbols := true
  return out

def parse (map : String) : Keymap := Id.run do
  let names := names
  let codes : Std.HashMap String Nat := ((before (after map "xkb_keycodes") "};").splitOn ";").foldl (init := {}) fun h l =>
    match (l.splitOn "=").map trim with
    | [n, v] => match v.toNat? with
      | some v => h.insert (before (after n "<") ">") v
      | none => h
    | _ => h
  let mut kinds := {}
  for t in ((before (after map "xkb_types") "xkb_compat").splitOn "type \"").drop 1 do
    let mut k : Kind := ⟨0, []⟩
    for l in (before (after t "{") "}").splitOn ";" do
      match (l.splitOn "=").map trim with
      | ["modifiers", v] => k := { k with mods := modifiers v }
      | [n, v] =>
        if n.startsWith "map[" then
          let level := Text.number (String.ofList (v.toList.filter Char.isDigit))
          k := { k with map := (modifiers (before (after n "[") "]"), level - 1) :: k.map }
      | _ => pure ()
    kinds := kinds.insert (before t "\"") k
  let mut keys := {}
  for t in ((after map "xkb_symbols").splitOn "key <").drop 1 do
    if let some code := codes[before t ">"]? then keys := keys.insert code (keycaps names (before (after t "{") "}"))
  return { kinds, keys }

/-- What a key means while some modifiers are held and a layout is chosen. -/
def Keymap.lookup (k : Keymap) (code mods layout : Nat) : Option Char := do
  let caps ← k.keys[code]?
  let cap ← caps[layout % max caps.size 1]?
  let level := ((k.kinds[cap.kind]?).bind fun t => t.map.lookup (mods &&& t.mods)).getD 0
  let s ← cap.syms[min level (cap.syms.size - 1)]?
  if s == 0 then none else some (Char.ofNat s.toNat)

end Xkb
