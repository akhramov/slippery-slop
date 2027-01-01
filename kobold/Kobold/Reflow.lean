import Kobold.Glyphs

/-!
Makes running text of pages. A PDF only says where each letter is, so what belongs together has to be told
from the distances: words, lines, paragraphs, and which lines are not text but repeated on every page.
-/

namespace Reflow

open Pdf (Glyph)

structure Run where
  text : String
  bold : Bool := false
  italic : Bool := false
  raised : Bool := false
deriving Inhabited

structure Line where
  x : Float
  y : Float
  right : Float
  size : Float
  family : String
  runs : Array Run
  /-- Width of the first word: whether it had fitted on the line before. -/
  first : Float
  letters : Nat
  bold : Bool
  /-- In which column of the page, counted in the order of the text. -/
  column : Nat := 0
deriving Inhabited

def Line.text (l : Line) : String := l.runs.foldl (fun s r => s ++ r.text) ""

private def most {α : Type} [BEq α] [Hashable α] [Inhabited α] (m : Std.HashMap α Nat) : α :=
  (m.fold (init := (default, 0)) fun (k, n) k' n' => if n' > n then (k', n') else (k, n)).1

/-- Sizes in half points, as they are seldom quite the same. -/
private def sizeKey (s : Float) : Nat := (s * 2).round.toUInt64.toNat
private def close (a b : Float) : Bool := (a - b).abs ≤ 0.035 * max a b

/-! ### Lines -/

private def finish (glyphs : Array Glyph) (column : Nat) : Option Line := Id.run do
  let some g0 := glyphs[0]? | return none
  let sizes := glyphs.foldl (init := ({} : Std.HashMap Nat Nat)) fun m g => m.alter (sizeKey g.size) fun n => some (n.getD 0 + g.text.length)
  let size := most sizes
  let main := glyphs.find? (fun g => sizeKey g.size == size) |>.getD g0
  let family := most (glyphs.foldl (init := ({} : Std.HashMap String Nat)) fun m g => m.alter g.family fun n => some (n.getD 0 + 1))
  let mut runs : Array Run := #[]
  let mut run : Run := { text := "" }
  let mut last := g0
  let mut first : Option Float := none
  let mut spaced := false
  let mut started := false
  let mut letters := 0
  let mut bold := 0
  for g in glyphs do
    if g.text.all (fun c => c == ' ' || c == '\u00a0') then spaced := true; continue
    let gap := g.x - last.stop
    -- Spaces can be there and then be taken back by moving to the left, and they can be missing.
    let apart := started && gap > (if spaced then 0.1 else 0.19) * main.size
    if apart && first.isNone then first := some (last.stop - g0.x)
    let raised := g.size < 0.85 * main.size && g.y > main.y + 0.12 * main.size
    let new : Run := { text := "", bold := g.bold, italic := g.italic, raised }
    if run.bold != new.bold || run.italic != new.italic || run.raised != new.raised then
      -- A space goes to what is plain, so that it is not raised or slanted.
      if apart && !raised then
        if !run.text.isEmpty then runs := runs.push { run with text := run.text ++ " " }
        run := new
      else
        if !run.text.isEmpty then runs := runs.push run
        run := if apart then { new with text := " " } else new
    else if apart then run := { run with text := run.text ++ " " }
    run := { run with text := run.text ++ g.text }
    letters := letters + g.text.length
    if g.bold then bold := bold + g.text.length
    last := g
    spaced := false
    started := true
  if letters == 0 then return none
  let x := (glyphs.find? fun g => !g.text.all (· == ' ')).getD g0 |>.x
  return some { x, y := main.y, right := last.stop, size := main.size, family, runs := runs.push run, first := first.getD (last.stop - x)
                letters, bold := 2 * bold > letters, column }

/-- The lines of a page, in the order in which they are drawn, which is that of the text. -/
def lines (glyphs : Array Glyph) : Array Line := Id.run do
  let shown := glyphs.filter (!·.hidden)
  let glyphs := if shown.any (fun g => !g.text.all (· == ' ')) then shown else glyphs
  let mut out := #[]
  let mut line : Array Glyph := #[]
  let mut column := 0
  let mut base : Float := 0
  for g in glyphs do
    match line.back? with
    | none => line := #[g]; base := g.y
    | some last =>
      -- Letters can be drawn twice to look bold.
      if last.text == g.text && (g.x - last.x).abs < 0.15 * g.size && (g.y - last.y).abs < 0.15 * g.size then continue
      let size := line.foldl (fun m g => max m g.size) g.size
      if (g.y - base).abs < 0.55 * size && g.x > last.stop - 0.6 * size then line := line.push g
      else
        if let some l := finish line column then out := out.push l
        if g.y > base + size then column := column + 1
        line := #[g]
        base := g.y
  if let some l := finish line column then out := out.push l
  return out

/-! ### What is repeated on pages -/

structure Page where
  lines : Array Line
  height : Float
  width : Float
  /-- Numbers of pictures, with where they end at the bottom. -/
  pictures : Array (Nat × Float) := #[]

/-- A line with its numbers made the same. -/
private def shape (l : Line) : String :=
  let t := (l.text.toLower.toList.filter (· != ' ')).map fun c => if c.isDigit then '#' else c
  if !t.isEmpty && t.all (fun c => c == '#' || "ivxlc".toList.contains c) then "#" else String.ofList (t.foldr (fun c s => if c == '#' && s.head? == some '#' then s else c :: s) [])

private def edge (p : Page) (l : Line) : Bool := l.y > 0.86 * p.height || l.y < 0.14 * p.height

private structure Place where
  y : Nat
  size : Nat
  family : String
deriving BEq, Hashable, Inhabited

private def place (l : Line) : Place := { y := (l.y / 2).round.toUInt64.toNat, size := sizeKey l.size, family := l.family }

private def outermost (p : Page) : Array Line :=
  let sorted := (p.lines.filter (edge p)).qsort (·.y > ·.y)
  (sorted.extract 0 2) ++ (sorted.extract (sorted.size - 2) sorted.size)

/-- Takes away headers, footers and page numbers: what comes again at the edge of pages, and what else is at
the same height and looks the same. -/
private def withoutRepeated (pages : Array Page) (body : Nat × String) : Array Page := Id.run do
  let mut texts : Std.HashMap String Nat := {}
  for p in pages do
    let shapes := (outermost p).foldl (init := ([] : List String)) fun s l => let t := shape l; if s.contains t then s else t :: s
    for s in shapes do texts := texts.alter s fun n => some (n.getD 0 + 1)
  let again (l : Line) : Bool := (texts.getD (shape l) 0) ≥ 3
  let mut places : Std.HashMap Place Nat := {}
  for p in pages do for l in outermost p do if again l then places := places.alter (place l) fun n => some (n.getD 0 + 1)
  return pages.map fun p => { p with lines := p.lines.filter fun l =>
    let w := place l
    let common := [w.y - 1, w.y, w.y + 1].any fun y => places.getD { w with y } 0 ≥ 3
    !(edge p l && common && (again l || (w.size, w.family) != body)) }

/-! ### Paragraphs -/

inductive Kind
  | text
  | quote
  | heading (level : Nat)
  | picture (n : Nat)
deriving BEq

instance : Inhabited Kind := ⟨.text⟩

structure Paragraph where
  kind : Kind
  runs : Array Run
  /-- Where it starts. -/
  page : Nat
  y : Float
deriving Inhabited

private structure Block where
  lines : Array Line
  page : Nat
  /-- Edges of the column that it is in. -/
  left : Float
  right : Float
  /-- First and last of its column. -/
  first : Bool := false
  last : Bool := false
  picture : Option Nat := none
  y : Float
deriving Inhabited

private def words (s : String) : List String :=
  let (words, word) := s.toLower.foldl (init := (([] : List String), "")) fun (out, w) c =>
    if c.isAlpha || c == '-' || c.toNat > 0xbf && c.toNat < 0x2000 then (out, w.push c) else (if w.isEmpty then out else w :: out, "")
  (if word.isEmpty then words else word :: words).reverse

/-- Whether what ends in a hyphen and what comes on the next line are one word without it. -/
private def oneWord (known : Std.HashSet String) (a b : String) : Bool :=
  let left := ((words a).getLast?.getD "").dropEnd 1 |>.toString
  let right := (words b).headD ""
  let start := b.toList.headD ' '
  if left.isEmpty || right.isEmpty then false
  else if known.contains (left ++ right) then true
  else if known.contains (left ++ "-" ++ right) then false
  else !start.isUpper && !start.isDigit

private def join (known : Std.HashSet String) (runs : Array Run) (l : Line) : Array Run :=
  match runs.back? with
  | none => l.runs
  | some last =>
    let all := runs.foldl (fun s r => s ++ r.text) ""
    let text := l.text
    let digit (c : Option Char) := c.any (·.isDigit)
    let (last, space) :=
      if all.endsWith "-" && !all.endsWith " -" then
        (if oneWord known all text then { last with text := (last.text.dropEnd 1).toString } else last, false)
      else if all.endsWith "—" || text.startsWith "—" || (all.endsWith "–" && digit text.toList.head? && digit (all.dropEnd 1).toString.toList.getLast?) then (last, false)
      else (last, true)
    let runs := runs.pop.push last
    match l.runs[0]? with
    | none => runs
    | some next =>
      let next := if space then { next with text := " " ++ next.text } else next
      let rest := l.runs.extract 1 l.runs.size
      if next.bold == last.bold && next.italic == last.italic && next.raised == last.raised then
        runs.pop.push { last with text := last.text ++ next.text } ++ rest
      else runs.push next ++ rest

private def blocks (pages : Array Page) (leading : Nat → Float) : Array Block := Id.run do
  let mut out := #[]
  for h : n in [0:pages.size] do
    let p := pages[n]
    let edges := p.lines.foldl (init := ({} : Std.HashMap (Nat × Nat) (Float × Float))) fun m l =>
      m.alter (l.column, sizeKey l.size) fun | none => some (l.x, l.right) | some (a, b) => some (min a l.x, max b l.right)
    let mut own : Array Block := #[]
    let mut now : Array Line := #[]
    let flush (now : Array Line) (own : Array Block) : Array Block := match now[0]? with
      | none => own
      | some l =>
        let (left, right) := edges.getD (l.column, sizeKey l.size) (l.x, l.right)
        own.push { lines := now, page := n, left, right, y := l.y }
    for l in p.lines do
      if let some last := now.back? then
        let down := last.y - l.y
        if l.column != last.column || !close l.size last.size || down > 1.3 * leading (sizeKey l.size) || (l.bold != last.bold) then
          own := flush now own
          now := #[]
      now := now.push l
    own := flush now own
    let column (k : Nat) := ((own[k]?).bind (·.lines[0]?)).map (·.column)
    own := own.mapIdx fun k b => { b with first := k == 0 || column (k - 1) != column k, last := column (k + 1) != column k }
    for (number, bottom) in p.pictures do
      let at_ := (own.findIdx? fun b => b.y < bottom).getD own.size
      own := own.extract 0 at_ ++ #[{ lines := #[], page := n, left := 0, right := 0, picture := some number, y := bottom }] ++ own.extract at_ own.size
    out := out ++ own
  return out

/-- Whether a line ends although the next word had fitted, which only happens where a paragraph ends. -/
private def ends (l next : Line) (right : Float) : Bool :=
  l.right + 0.25 * l.size + next.first < right - 2 * l.size && !(l.text.endsWith "-")

/-- Where paragraphs start in a block, apart from its first line, and whether it is their first lines that stick out. -/
private def starts (b : Block) : Array Nat × Bool := Id.run do
  let left := b.lines.foldl (fun m l => min m l.x) (b.lines.getD 0 default).x
  let widest := b.lines.foldl (fun m l => max m l.right) 0
  let right := if b.lines.size ≥ 4 then widest else max widest (b.right - (left - b.left))
  let inside (l : Line) := l.x > left + 0.4 * l.size
  let mut inward := 0
  let mut outward := 0
  for i in [1:b.lines.size] do
    let (a, l) := (b.lines.getD (i - 1) default, b.lines.getD i default)
    if ends a l right then if inside l then inward := inward + 1 else outward := outward + 1
  let hanging := outward > inward && b.lines.any inside
  let mut out := #[]
  for i in [1:b.lines.size] do
    let (a, l) := (b.lines.getD (i - 1) default, b.lines.getD i default)
    if (if hanging then !inside l else ends a l right || inside l && !inside a) then out := out.push i
  return (out, hanging)

/-- Whether the paragraph at the end of `a` goes on in `b`, which is in the next column or on the next page. -/
private def goesOn (a b : Block) : Bool := Id.run do
  let (some last, some next) := (a.lines.back?, b.lines[0]?) | return false
  if !close last.size next.size || last.bold != next.bold then return false
  if last.text.endsWith "-" then return true
  let left := a.lines.foldl (fun m l => min m l.x) last.x
  let offset := if a.lines.size ≥ 2 then left - a.left else 0
  if ends last next (a.right - offset) then return false
  let inward := next.x - b.left
  return if (starts a).2 then inward > 0.4 * next.size else (inward - offset).abs < 0.5 * next.size

def paragraphs (pages : Array Page) : Array Paragraph := Id.run do
  let count (pages : Array Page) := pages.foldl (init := ({} : Std.HashMap (Nat × String) Nat)) fun m p =>
    p.lines.foldl (init := m) fun m l => m.alter (sizeKey l.size, l.family) fun n => some (n.getD 0 + l.letters)
  let body := most (count pages)
  let pages := withoutRepeated pages body
  -- The usual distance of lines for each size.
  let steps := pages.foldl (init := ({} : Std.HashMap Nat (Std.HashMap Nat Nat))) fun m p =>
    (Array.range (p.lines.size - 1)).foldl (init := m) fun m i =>
      let (a, b) := (p.lines.getD i default, p.lines.getD (i + 1) default)
      let d := a.y - b.y
      if sizeKey a.size == sizeKey b.size && d > 0.5 * a.size && d < 3 * a.size then
        m.alter (sizeKey a.size) fun s => some ((s.getD {}).alter (sizeKey d) fun n => some (n.getD 0 + 1))
      else m
  let leading (size : Nat) : Float := match steps[size]? with | some s => (most s).toFloat / 2 | none => size.toFloat * 0.65
  let known := pages.foldl (init := ({} : Std.HashSet String)) fun set p => p.lines.foldl (init := set) fun set l =>
    (words l.text).foldl (fun set w => if w.endsWith "-" || w.startsWith "-" then set else set.insert w) set
  let size := body.1.toFloat / 2
  let all := blocks pages leading
  let mut out : Array Paragraph := #[]
  -- Notes and pictures at the end of a page whose last paragraph goes on.
  let mut held : Array Paragraph := #[]
  let mut from_ : Option Block := none
  for h : i in [0:all.size] do
    let b := all[i]
    if let some n := b.picture then
      let p : Paragraph := { kind := .picture n, runs := #[], page := b.page, y := b.y }
      if from_.isSome then held := held.push p else out := out.push p
      continue
    let l0 := b.lines.getD 0 default
    let letters := b.lines.foldl (· + ·.letters) 0
    let ending := ((b.lines.back?).map (·.text)).getD "" |>.toList.getLast?.getD ' '
    let big := l0.size > 1.15 * size
    let heading := letters < 200 && b.lines.size ≤ 4 && (big || (letters < 120 && l0.size > 0.55 * size && ending != '.' && ending != ',' &&
      (l0.bold || (l0.family != body.2 && b.lines.all (·.family == l0.family)))))
    let (cuts, hanging) := starts b
    let cuts := if heading then #[] else cuts
    -- Notes, with text above them that could go on.
    let small := l0.size < 0.93 * size
    let isNote := small && !heading && from_.any fun a => a.page == b.page && !close (a.lines.getD 0 default).size l0.size && (a.lines.getD 0 default).size > l0.size
    let mut parts : Array (Array Line) := #[]
    let mut at_ := 0
    for c in cuts do parts := parts.push (b.lines.extract at_ c); at_ := c
    parts := parts.push (b.lines.extract at_ b.lines.size)
    let left := b.lines.foldl (fun m l => min m l.x) l0.x
    let quote := !hanging && b.lines.size ≥ 2 && left - b.left > 0.5 * l0.size || !small && l0.size < 0.97 * size && l0.family == body.2
    let kind : Kind := if heading then .heading (if big then 2 else 3) else if quote then .quote else .text
    let make (ls : Array Line) : Paragraph :=
      let l := ls.getD 0 default
      { kind, runs := ls.foldl (join known) #[], page := b.page, y := l.y }
    if isNote then held := held ++ parts.map make; continue
    let on := !heading && from_.any fun a => (b.page, l0.column) != (a.page, (a.lines.getD 0 default).column) && b.first && goesOn a b
    if on then
      if let some p := out.back? then out := out.pop.push { p with runs := (parts.getD 0 #[]).foldl (join known) p.runs }
      if parts.size > 1 then
        out := out ++ held ++ (parts.extract 1 parts.size).map make
        held := #[]
    else
      out := out ++ held ++ parts.map make
      held := #[]
    from_ := if heading then none else some b
  return out ++ held

end Reflow
