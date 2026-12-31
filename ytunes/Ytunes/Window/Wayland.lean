import Ytunes.Os.Linux
import Ytunes.Sys
import Ytunes.Window.Xkb

/-!
A window on Linux, speaking the Wayland protocol itself.

Compositors copy a picture and hand its memory right back, so usually one picture's worth is all
there is; a second is only made for compositors that keep the first.
-/

namespace Wayland

inductive Arg
  | n (v : Nat)
  | s (v : String)
open Arg

private structure Picture where
  id : Nat
  memory : File
  size : Nat × Nat
  /-- The compositor is still reading it. -/
  busy : Bool := false

private structure State where
  socket : File
  mounts : Option File
  /-- Where the kernel tells about devices. -/
  devices : Option File
  inp : ByteArray := .empty
  files : Array File := #[]
  out : ByteArray := .empty
  nextId : Nat := 3
  freeIds : List Nat := []
  /-- Objects by role; zero when the compositor lacks the feature. -/
  ids : Std.HashMap String Nat := {}
  size : Nat × Nat := (1000, 640)
  wanted : Nat × Nat := (0, 0)
  scale : Nat := 120
  configured : Bool := false
  hidden : Bool := false
  willHide : Bool := false
  framed : Bool := false
  pictures : List Picture := []
  keymap : Xkb.Keymap := {}
  mods : Nat := 0
  layout : Nat := 0
  /-- The key that repeats, and when next. -/
  held : Option (Nat × Char × Nat) := none
  rate : Nat × Nat := (25, 600)
  serial : Nat := 0
  pos : Int × Int := (0, 0)
  wheel : Bool := false
  scrolled : Int := 0
  /-- The newest offer on the clipboard, whether it is text, and the one in force. -/
  offer : Nat × Bool := (0, false)
  selection : Nat := 0
  copied : String := ""
  events : Array Event := #[]

private abbrev M := StateRefT State IO

private def plain := "text/plain;charset=utf-8"
private def role (r : String) : M Nat := return (← get).ids.getD r 0
private def setRole (r : String) (id : Nat) : M Unit := modify fun s => { s with ids := s.ids.insert r id }

/-! ### Sending -/

private def newId : M Nat := modifyGet fun s => match s.freeIds with
  | i :: r => (i, { s with freeIds := r })
  | [] => (s.nextId, { s with nextId := s.nextId + 1 })

/-- Texts end with a zero and are filled up to whole words. -/
def encode : Arg → List UInt8
  | n v => Bytes.le 4 v
  | s v => let b := v.toUTF8.toList; Bytes.le 4 (b.length + 1) ++ (b ++ List.replicate (4 - b.length % 4) 0)

def message (object op : Nat) (args : List Arg) : List UInt8 :=
  Bytes.le 4 object ++ (Bytes.le 4 (((args.flatMap encode).length + 8) * 65536 + op) ++ args.flatMap encode)

theorem length_encode (a : Arg) : (encode a).length % 4 = 0 := by
  cases a <;> simp [encode] <;> omega

/-- Messages are whole words, so what follows one is read from the right place. -/
theorem length_message (object op : Nat) (args : List Arg) : (message object op args).length % 4 = 0 := by
  have h : (args.flatMap encode).length % 4 = 0 := by
    induction args with
    | nil => rfl
    | cons a r ih => have := length_encode a; rw [List.flatMap_cons, List.length_append]; omega
  simp only [message, List.length_append, Bytes.length_le]; omega

/-- The length a message states is its length. -/
theorem message_states_length {object op : Nat} {args : List Arg} (fits : (message object op args).length < 65536) (hop : op < 65536) :
    Bytes.ofLe (((message object op args).drop 4).take 4) / 65536 = (message object op args).length := by
  have l : (message object op args).length = (args.flatMap encode).length + 8 := by
    simp only [message, List.length_append, Bytes.length_le]; omega
  have e : ((message object op args).drop 4).take 4 = Bytes.le 4 (((args.flatMap encode).length + 8) * 65536 + op) := by
    rw [message, List.drop_left' (Bytes.length_le 4 _), List.take_left' (Bytes.length_le 4 _)]
  rw [e, Bytes.ofLe_le_of_lt (by omega), l]; omega

private def send (object op : Nat) (args : List Arg) : M Unit := do
  let all := message object op args
  if all.length ≥ 65536 then throw (IO.userError "A message to the compositor is too long")
  modify fun s => { s with out := s.out ++ ⟨all.toArray⟩ }

/-- Sends a request that creates an object. -/
private def make (object op : Nat) (more : List Arg := []) : M Nat := do
  let id ← newId
  send object op (n id :: more)
  return id

private def flush (file : Option File := none) : M Unit := do
  let s ← get
  if s.out.isEmpty then return
  set { s with out := .empty }
  match file with
  | some f => Linux.sendWith s.socket s.out f
  | none => os.send s.socket (.all s.out)

/-! ### Receiving -/

private def word (b : ByteArray) (o : Nat) : Nat := Bytes.ofLe (b.extract o (o + 4)).toList
private def signed (b : ByteArray) (o : Nat) : Int := let v := word b o; if v ≥ 2147483648 then (v : Int) - 4294967296 else v
/-- Numbers with 8 bits after the point. -/
private def fixed (b : ByteArray) (o : Nat) : Int := (signed b o) / 256
private def text (b : ByteArray) (o : Nat) : String := Sys.utf8 (b.extract (o + 4) (o + 3 + word b o))

private def happen (e : Event) : M Unit := modify fun s => { s with events := s.events.push e }

private def takeFile : M (Option File) := modifyGet fun s => (s.files[0]?, { s with files := s.files.extract 1 s.files.size })

private def interfaces : List (String × String × Nat) :=
  [("wl_compositor", "compositor", 4), ("wl_shm", "shm", 1), ("wl_seat", "seat", 5), ("xdg_wm_base", "wm", 6),
   ("zxdg_decoration_manager_v1", "decorations", 1), ("wp_cursor_shape_manager_v1", "shapes", 1), ("wp_viewporter", "viewporter", 1),
   ("wp_fractional_scale_manager_v1", "scales", 1), ("wl_data_device_manager", "clips", 3)]

private def key (code : Nat) (c : Char) : M Unit := do
  let s ← get
  -- With Ctrl held, letters are commands whatever else is going on.
  happen (.key c (s.mods &&& 4 != 0) (s.mods &&& 1 != 0))
  modify ({ · with held := if s.rate.1 == 0 then none else some (code, c, s.rate.2) })

private def onEvent (from_ op : Nat) (b : ByteArray) : M Unit := do
  let w := word b
  let ids := (← get).ids.toList
  let who := if from_ == 1 then "display" else if from_ == 2 then "registry" else ((ids.find? (·.2 == from_)).map (·.1)).getD ""
  match who, op with
  | "display", 0 => throw (IO.userError s!"The compositor reports error {w 4}: {text b 8}")
  | "display", 1 => modify fun s => { s with freeIds := w 0 :: s.freeIds }
  | "registry", 0 =>
    let name := text b 4
    if let some (r, version) := interfaces.lookup name then
      if (← role r) == 0 then
        let id ← newId
        send 2 0 [n (w 0), s name, n (min version (w (8 + (word b 4 + 3) / 4 * 4))), n id]
        setRole r id
  | "wm", 0 => send from_ 3 [n (w 0)]
  | "seat", 0 =>
    if w 0 % 2 == 1 && (← role "pointer") == 0 then
      let p ← make from_ 0
      setRole "pointer" p
      let shapes ← role "shapes"
      if shapes != 0 then setRole "shape" (← make shapes 1 [n p])
    if w 0 / 2 % 2 == 1 && (← role "keyboard") == 0 then setRole "keyboard" (← make from_ 1)
    -- The last mouse or keyboard was unplugged. Another one gets new objects.
    if w 0 % 2 == 0 && (← role "pointer") != 0 then
      let shape ← role "shape"
      if shape != 0 then send shape 0 []
      send (← role "pointer") 1 []
      setRole "shape" 0
      setRole "pointer" 0
      happen .release
    if w 0 / 2 % 2 == 0 && (← role "keyboard") != 0 then
      send (← role "keyboard") 0 []
      setRole "keyboard" 0
      modify ({ · with held := none, mods := 0 })
  | "toplevel", 0 =>
    let states := (List.range (w 8 / 4)).map fun i => w (12 + 4 * i)
    modify ({ · with wanted := (w 0, w 4), willHide := states.contains 9 })
  | "toplevel", 1 => happen .close
  | "xdgSurface", 0 =>
    send from_ 4 [n (w 0)]
    modify fun s => { s with size := (if s.wanted.1 > 0 then s.wanted.1 else s.size.1, if s.wanted.2 > 0 then s.wanted.2 else s.size.2),
                             configured := true, hidden := s.willHide }
    happen .redraw
  | "scale", 0 =>
    modify ({ · with scale := w 0 })
    happen .redraw
  | "decoration", 0 =>
    modify ({ · with framed := w 0 == 2 })
    happen .redraw
  | "frame", 0 => setRole "frame" 0
  | "pointer", 0 =>
    modify ({ · with serial := w 0, pos := (fixed b 8, fixed b 12) })
    let shape ← role "shape"
    if shape != 0 then send shape 1 [n (w 0), n 1]
    happen (.move (fixed b 8) (fixed b 12))
  | "pointer", 1 => happen (.move (-1) (-1))
  | "pointer", 2 =>
    let e := Event.move (fixed b 4) (fixed b 8)
    -- Only the last of several moves in a row matters.
    modify fun s => { s with pos := (fixed b 4, fixed b 8), events := match s.events.back? with
      | some (.move ..) => s.events.pop.push e
      | _ => s.events.push e }
  | "pointer", 3 =>
    modify ({ · with serial := w 0 })
    let (x, y) := (← get).pos
    if w 8 == 0x110 then happen (if w 12 == 1 then .press x y else .release)
  | "pointer", 4 => if w 4 == 0 then modify fun s => { s with scrolled := s.scrolled + signed b 8 }
  | "pointer", 6 => modify ({ · with wheel := w 0 == 0 })
  | "pointer", 5 =>
    let s ← get
    if s.scrolled != 0 then
      -- A wheel click is worth three rows of a list.
      happen (.scroll s.pos.1 s.pos.2 (s.scrolled * (if s.wheel then 4 else 1) / 256))
      set { s with scrolled := 0, events := (← get).events }
  | "keyboard", 0 =>
    if let some f ← takeFile then
      if w 0 == 1 then
        let map ← Sys.readAt f 0 (w 4)
        modify ({ · with keymap := Xkb.parse (Sys.utf8 (map.extract 0 (w 4 - 1))) })
      os.close f
  | "keyboard", 2 => modify ({ · with held := none })
  | "keyboard", 3 =>
    modify ({ · with serial := w 0 })
    let st ← get
    let code := w 8 + 8
    if w 12 == 1 then
      if let some c := st.keymap.lookup code st.mods st.layout then
        key code c
        modify fun s => { s with held := s.held.map fun (k, c, _) => (k, c, 0) }
    else if st.held.any (·.1 == code) then set { st with held := none }
  | "keyboard", 4 => modify ({ · with mods := w 4 ||| w 8 ||| w 12, layout := w 16 })
  | "keyboard", 5 => modify ({ · with rate := (w 0, w 4) })
  | "clip", 0 => modify ({ · with offer := (w 0, false) })
  | "clip", 1 => if w 16 != 0 then send (w 16) 2 [] -- something is dragged over the window, which takes no drops
  | "clip", 5 =>
    let s ← get
    if s.selection != 0 then send s.selection 2 []
    let good := w 0 != 0 && w 0 == s.offer.1 && s.offer.2
    if w 0 != 0 && !good then send (w 0) 2 []
    modify ({ · with selection := if good then w 0 else 0 })
  | "source", 1 =>
    if let some f ← takeFile then
      Linux.writePipe f (← get).copied.toUTF8
      os.close f
  | "source", 2 =>
    send from_ 1 []
    setRole "source" 0
  | _, _ =>
    let s ← get
    if from_ == s.offer.1 && op == 0 then
      if text b 0 == plain then set { s with offer := (from_, true) }
    else if op == 0 then set { s with pictures := s.pictures.map fun (p : Picture) => if p.id == from_ then { p with busy := false } else p }

private def receive : M Unit := do
  let (b, files) ← Linux.receiveWith (← get).socket 4096
  modify fun s => { s with files := s.files ++ files, inp := s.inp ++ b }
  let b := (← get).inp
  let mut p := 0
  while p + 8 ≤ b.size do
    let head := word b (p + 4)
    let len := head / 65536
    if len < 8 || p + len > b.size then break
    onEvent (word b p) (head % 65536) (b.extract (p + 8) (p + len))
    p := p + len
  modify ({ · with inp := b.extract p b.size })

/-- Reads all news about devices. Returns whether disks were among them. -/
private partial def disksChanged (f : File) (so_far := false) : IO Bool := do
  let (b, _) ← Linux.receiveWith f 8192
  if b.isEmpty then return so_far
  disksChanged f (so_far || Text.contains (Sys.utf8 b) "SUBSYSTEM=block")

/-! ### The window -/

private def pixels (s : State) : Nat × Nat := ((s.size.1 * s.scale + 60) / 120, (s.size.2 * s.scale + 60) / 120)

private def free (p : Picture) : M Unit := do
  send p.id 0 []
  os.close p.memory

private def ready : M Bool := do
  let s ← get
  let usable := s.pictures.any fun p => !p.busy
  return s.configured && !s.hidden && s.ids.getD "frame" 0 == 0 && (usable || s.pictures.length < 2)

private def picture : M Picture := do
  let size := pixels (← get)
  -- The compositor may finish reading old ones even after they are given up.
  for p in (← get).pictures do if p.size != size then free p
  modify fun s => { s with pictures := s.pictures.filter (·.size == size) }
  if let some p := (← get).pictures.find? (!·.busy) then return p
  let bytes := size.1 * size.2 * 4
  let memory ← Linux.sharedMemory bytes
  let pool ← make (← role "shm") 0 [n bytes]
  flush (some memory)
  let id ← make pool 0 [n 0, n size.1, n size.2, n (size.1 * 4), n 1]
  send pool 1 []
  let p := { id, memory, size }
  modify fun s => { s with pictures := p :: s.pictures }
  return p

/-- Rows that are drawn at a time. -/
def strip : Nat := 32

/-- No strip reaches past the end of the memory shared with the compositor, `w * h * 4` bytes. -/
theorem strip_inside {w h i : Nat} (hi : i < (h + strip - 1) / strip) : i * strip * w * 4 + min strip (h - i * strip) * w * 4 ≤ w * h * 4 := by
  have a : i * strip + min strip (h - i * strip) ≤ h := by simp only [strip] at *; omega
  have b := Nat.mul_le_mul_right 4 (Nat.mul_le_mul_right w a)
  rw [Nat.add_mul, Nat.add_mul, Nat.mul_comm h w] at b
  exact b

private def present (paint : Nat → Nat → IO ByteArray) : M Unit := do
  let p ← picture
  let (w, h) := p.size
  for i in [0:(h + strip - 1) / strip] do
    let rows := min strip (h - i * strip)
    let b ← paint (i * strip) rows
    if b.size != rows * w * 4 then throw (IO.userError "A strip of the picture has the wrong size")
    os.writeAt p.memory (.all b) (i * strip * w * 4)
  let surface ← role "surface"
  send surface 1 [n p.id, n 0, n 0]
  send surface 9 [n 0, n 0, n w, n h]
  let viewport ← role "viewport"
  let size := (← get).size
  if viewport != 0 then send viewport 2 [n size.1, n size.2]
  setRole "frame" (← make surface 3)
  send surface 6 []
  modify fun s => { s with pictures := s.pictures.map fun q => if q.id == p.id then { q with busy := true } else q }
  flush

private def wait (ms : Option Nat) : M (Array Event) := do
  flush
  let s ← get
  let now ← os.clock
  -- The time of a repeat counts from the first wait after the key went down.
  let held := s.held.map fun (k, c, t) => (k, c, if t == 0 then now + s.rate.2 else t)
  modify ({ · with held })
  let limit := match held, ms with
    | some (_, _, t), some m => some (min (t - now) m)
    | some (_, _, t), none => some (t - now)
    | none, m => m
  if s.events.isEmpty then
    let news ← Linux.poll ((s.socket, 1) :: s.mounts.toList.map (·, 2) ++ s.devices.toList.map (·, 1)) limit
    if news.headD false then receive
    if let some d := s.devices then
      if news.getD (1 + s.mounts.toList.length) false && (← disksChanged d) then happen .volumes
    if s.mounts.isSome && news.getD 1 false then
      -- Looking at the list is what resets the signal.
      if let some m := s.mounts then discard (Sys.readAt m 0 65536)
      happen .volumes
    if let some (k, c, t) := (← get).held then
      let now ← os.clock
      if t != 0 && now ≥ t then
        key k c
        modify fun s => { s with held := some (k, c, now + 1000 / max s.rate.1 1) }
  modifyGet fun s => (s.events, { s with events := #[] })

private partial def pasteFrom (f : File) (b : ByteArray) : IO String := do
  -- The other program may be slow or stuck; do not get stuck with it.
  let news ← Linux.poll [(f, 1)] (some 500)
  let more ← if news.headD false && b.size < 65536 then Linux.readPipe f 1024 else pure .empty
  if more.isEmpty then return Sys.utf8 b else pasteFrom f (b ++ more)

private def paste : M String := do
  if (← role "source") != 0 then return (← get).copied
  let selection := (← get).selection
  if selection == 0 then return ""
  let (r, w) ← Linux.pipe
  send selection 1 [s plain]
  flush (some w)
  os.close w
  try pasteFrom r .empty finally os.close r

private def copy (t : String) : M Unit := do
  let clip ← role "clip"
  if clip == 0 then return
  let old ← role "source"
  if old != 0 then send old 1 []
  let source ← make (← role "clips") 0
  setRole "source" source
  modify ({ · with copied := String.ofList (t.toList.take 1000) })
  send source 0 [s plain]
  send clip 1 [n source, n (← get).serial]

private def start (title : String) : M Unit := do
  send 1 1 [n 2]
  setRole "frame" (← make 1 0)
  flush
  while (← role "frame") != 0 do
    discard (Linux.poll [((← get).socket, 1)] none)
    receive
  if (← role "compositor") == 0 || (← role "shm") == 0 || (← role "wm") == 0 then
    throw (IO.userError "The compositor lacks something every desktop has")
  let surface ← make (← role "compositor") 0
  setRole "surface" surface
  let xdg ← make (← role "wm") 2 [n surface]
  setRole "xdgSurface" xdg
  let top ← make xdg 1
  setRole "toplevel" top
  send top 2 [s title]
  send top 3 [s "ytunes"]
  send top 8 [n 760, n 420]
  if (← role "decorations") != 0 then
    let d ← make (← role "decorations") 1 [n top]
    setRole "decoration" d
    send d 1 [n 2]
  if (← role "scales") != 0 && (← role "viewporter") != 0 then
    setRole "scale" (← make (← role "scales") 1 [n surface])
    setRole "viewport" (← make (← role "viewporter") 1 [n surface])
  if (← role "clips") != 0 && (← role "seat") != 0 then setRole "clip" (← make (← role "clips") 1 [n (← role "seat")])
  send surface 6 []
  flush

def openWindow (title : String) : IO Window := do
  let name := (← Sys.env "WAYLAND_DISPLAY").getD "wayland-0"
  let dir := (← Sys.env "XDG_RUNTIME_DIR").getD "/run"
  let path := if name.startsWith "/" then name else s!"{dir}/{name}"
  let mounts ← try pure (some (← os.openRead "/proc/self/mounts")) catch _ => pure none
  let devices ← try pure (some (← Linux.deviceNews)) catch _ => pure none
  let state ← IO.mkRef ({ socket := ← Linux.connectLocal path, mounts, devices } : State)
  let run {α : Type} (m : M α) : IO α := ReaderT.run m state
  run (start title)
  return {
    size := return (← state.get).size
    scale := return (← state.get).scale
    framed := return (← state.get).framed
    ready := run ready
    show_ := fun paint => run (present paint)
    wait := fun ms => run (wait ms)
    drag := run do send (← role "toplevel") 5 [n (← role "seat"), n (← get).serial]
    copy := fun t => run (copy t)
    paste := run paste }

end Wayland
