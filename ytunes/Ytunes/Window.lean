import Ytunes.Os

/-!
What the program needs from a windowing system. To port it, write another module like
`Ytunes.Window.Wayland` and name it in `Ytunes.Window.Platform`.
-/

namespace Key
-- Keys without a character, in a range that Unicode leaves to programs.
def up := '\uF700'
def down := '\uF701'
def left := '\uF702'
def right := '\uF703'
def home := '\uF729'
def «end» := '\uF72B'
def pageUp := '\uF72C'
def pageDown := '\uF72D'
def delete := '\u007f'
def back := '\u0008'
def escape := '\u001b'
end Key

inductive Event
  | key (c : Char) (ctrl shift : Bool)
  /-- Positions are in units that do not depend on the screen's scale. -/
  | move (x y : Int)
  | press (x y : Int)
  | release
  | scroll (x y : Int) (by_ : Int)
  /-- Size, scale or frame have changed, or the window has to be drawn again. -/
  | redraw
  /-- A volume was connected or removed. -/
  | volumes
  | close

structure Window where
  size : IO (Nat × Nat)
  /-- Pixels for each 120 units. -/
  scale : IO Nat
  /-- Whether the system draws a title bar. If not, the program needs its own. -/
  framed : IO Bool
  /-- Whether a new picture would be shown now. If not, `wait` will return when it would. -/
  ready : IO Bool
  /-- Shows a picture that `paint first rows` makes in strips: 4 bytes for each pixel, blue first. -/
  show_ : (paint : Nat → Nat → IO ByteArray) → IO Unit
  /-- Waits for events, but no longer than some milliseconds. -/
  wait : Option Nat → IO (Array Event)
  /-- Lets the window follow the pointer until the button is released. -/
  drag : IO Unit
  copy : String → IO Unit
  paste : IO String
