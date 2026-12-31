import Ytunes.Platform
import Ytunes.Text

/-! Files, time and progress reports. -/

namespace Sys

/-- Unix time in seconds. -/
def now : IO Int := return Int.ofNat (← os.now)

/-- Closes the file however `f` ends. -/
def withFile {α : Type} (path : String) (f : File → IO α) (change := false) : IO α := do
  let h ← if change then os.openChange path else os.openRead path
  try f h finally os.close h

/-- Fills up to `n` bytes; fewer only at the end of the file. -/
partial def readAt (h : File) (at_ n : Nat) : IO ByteArray := go .empty
where
  go (b : ByteArray) : IO ByteArray := do
    if b.size ≥ n then return b
    let ⟨more, _⟩ ← os.readAt h (n - b.size) (at_ + b.size)
    if more.isEmpty then return b else go (if b.isEmpty then more else b ++ more)

def syncFs : String → IO Unit := os.flushVolume
/-- Free and total bytes of the file system holding a path. -/
def space : String → IO (Nat × Nat) := os.space

def env (name : String) : IO (Option String) := return (← IO.getEnv name).filter (· != "")

def utf8 (b : ByteArray) : String :=
  -- What is not UTF-8 is most likely Latin-1.
  (String.fromUTF8? b).getD (b.foldl (fun s x => s.push (Char.ofNat x.toNat)) "")

def exists? (p : String) : IO Bool := System.FilePath.pathExists p
def isDir (p : String) : IO Bool := System.FilePath.isDir p

def read? (p : String) : IO (Option ByteArray) := do
  try return some (← IO.FS.readBinFile p) catch _ => return none
def readText (p : String) : IO String := return ((← read? p).map utf8).getD ""

def list (p : String) : IO (Array String) := do
  try return (← System.FilePath.readDir p).map (·.fileName) catch _ => return #[]

def remove (p : String) : IO Unit := do if ← exists? p then IO.FS.removeFile p

/-- Replaces `path` in one step, so readers see the old or the new content and nothing between. -/
def writeAtomic (path : String) (data : ByteArray) (secret := false) : IO Unit := do
  let tmp := path ++ ".new"
  IO.FS.withFile tmp .write fun h => do
    if secret then IO.setAccessRights tmp { user := { read := true, write := true } }
    h.write data
    h.flush
  withFile tmp os.flush (change := true)
  IO.FS.rename tmp path

def dataDir : IO String := do
  match ← env "XDG_DATA_HOME" with
  | some d => return d ++ "/ytunes"
  | none => return (← env "HOME").getD "/tmp" ++ "/.local/share/ytunes"

/-- A file among those the program remembers things in. -/
def dataFile (name : String) : IO String := do
  let d ← dataDir
  IO.FS.createDirAll d
  return s!"{d}/{name}"

def program? (name : String) : IO Bool :=
  return (← ((← env "PATH").getD "/usr/local/bin:/usr/bin:/bin").splitOn ":" |>.anyM fun d => exists? s!"{d}/{name}")

/-- Runs a program with its output discarded. Returns whether it succeeded. -/
def run (cmd : String) (args : Array String) : IO Bool := do
  try
    let c ← IO.Process.spawn { cmd, args, stdin := .null, stdout := .null, stderr := .null }
    return (← c.wait) == 0
  catch _ => return false

/-- Seconds east of UTC at `at_` and whether that is summer time, given a zone file. -/
def zone (z : ByteArray) (at_ : Int) : Option (Int × Bool) := do
  let be (o n : Nat) : Option Nat := if o + n ≤ z.size then some ((z.extract o (o + n)).foldl (fun v b => v * 256 + b.toNat) 0) else none
  let signed (v bits : Nat) : Int := if v ≥ 2 ^ (bits - 1) then (v : Int) - 2 ^ bits else v
  guard (z.extract 0 4 == "TZif".toUTF8)
  let count (h i : Nat) := be (h + 20 + 4 * i) 4
  -- The first block has 32-bit times; version 2 files follow it with a 64-bit one.
  let (h, wide) ← if z.get! 4 ≥ 50 then do
      pure (44 + (← count 0 3) * 5 + (← count 0 4) * 6 + (← count 0 5) + (← count 0 2) * 8 + (← count 0 1) + (← count 0 0), 8)
    else pure (0, 4)
  let times ← count h 3
  let base := h + 44
  let mut kind := 0
  for i in [0:times] do
    if signed (← be (base + i * wide) wide) (8 * wide) > at_ then break
    kind ← be (base + times * wide + i) 1
  let entry := base + times * (wide + 1) + kind * 6
  return (signed (← be entry 4) 32, (← be (entry + 4) 1) != 0)

def localZone (at_ : Int) : IO (Int × Bool) := return ((← read? "/etc/localtime").bind (zone · at_)).getD (0, false)

def utcOffset (at_ : Int) : IO Int := return (← localZone at_).1

/-! ### Progress

Long work runs in a second process of this same program, so the window stays responsive and all its
memory is returned at the end. That process leaves its news in a file, which works on any system. -/

def jobFile : IO String := dataFile "job"

/-- Writes news of a job: `p` and thousandths while it runs, `d` when done or `e` for an error. -/
def report (kind text : String) : IO Unit := do
  IO.FS.writeFile (← jobFile) s!"{kind}\t{text.map fun c => if c == '\n' then ' ' else c}\n"

/-- Tells the user how far a job is, in thousandths. -/
def progress (permille : Nat) (text : String) : IO Unit := do
  if (← env "YTUNES_JOB").isSome then report s!"p{min permille 1000}" text

end Sys
