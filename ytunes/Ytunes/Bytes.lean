/-! Little-endian numbers and the control messages that carry file descriptors, with proofs that
what is written is what is read. -/

namespace Bytes

/-- The `n` lowest bytes of `v`, lowest first. -/
def le : (n v : Nat) → List UInt8
  | 0, _ => []
  | n + 1, v => UInt8.ofNat (v % 256) :: le n (v / 256)

def ofLe : List UInt8 → Nat
  | [] => 0
  | b :: r => b.toNat + 256 * ofLe r

@[simp] theorem length_le (n v : Nat) : (le n v).length = n := by
  induction n generalizing v with
  | zero => rfl
  | succ n ih => simp [le, ih]

/-- Reading back gives the number, as far as it fits. -/
theorem ofLe_le (n v : Nat) : ofLe (le n v) = v % 256 ^ n := by
  induction n generalizing v with
  | zero => simp [le, ofLe, Nat.mod_one]
  | succ n ih =>
    have h : v % 256 ^ (n + 1) = v % 256 + 256 * (v / 256 % 256 ^ n) := by rw [Nat.pow_succ', Nat.mod_mul]
    have e : (UInt8.ofNat (v % 256)).toNat = v % 256 := by simp [UInt8.toNat_ofNat']
    simp only [le, ofLe, ih, e, h]

theorem ofLe_le_of_lt {n v : Nat} (h : v < 256 ^ n) : ofLe (le n v) = v := by
  rw [ofLe_le, Nat.mod_eq_of_lt h]

/-- A control message with one descriptor: length, SOL_SOCKET, SCM_RIGHTS, the descriptor, padding. -/
def passFd (fd : Nat) : List UInt8 := le 8 20 ++ (le 4 1 ++ (le 4 1 ++ (le 4 fd ++ le 4 0)))

/-- The descriptor in a received control message, if that is what it carries. -/
def takeFd (m : List UInt8) : Option Nat :=
  if ofLe (m.take 8) = 20 ∧ ofLe ((m.drop 8).take 4) = 1 ∧ ofLe ((m.drop 12).take 4) = 1 ∧ 20 ≤ m.length
  then some (ofLe ((m.drop 16).take 4)) else none

theorem length_passFd (fd : Nat) : (passFd fd).length = 24 := by simp [passFd]

/-- The descriptor that arrives is the one that was sent. -/
theorem takeFd_passFd {fd : Nat} (h : fd < 2 ^ 32) : takeFd (passFd fd) = some fd := by
  have e : ofLe (le 4 fd) = fd := ofLe_le_of_lt (by simpa using h)
  have a : ((passFd fd).drop 16).take 4 = le 4 fd := by simp [passFd, le]
  have b : (passFd fd).take 8 = le 8 20 := by simp [passFd, le]
  have c : ((passFd fd).drop 8).take 4 = le 4 1 := by simp [passFd, le]
  have d : ((passFd fd).drop 12).take 4 = le 4 1 := by simp [passFd, le]
  unfold takeFd
  rw [a, b, c, d, e, length_passFd]
  simp [ofLe_le]

/-- `struct iovec` and `struct msghdr` as x86-64 Linux lays them out. -/
def iovec (addr len : Nat) : List UInt8 := le 8 addr ++ le 8 len
def msghdr (iov control controlLen : Nat) : List UInt8 :=
  le 8 0 ++ le 8 0 ++ le 8 iov ++ le 8 1 ++ le 8 control ++ le 8 controlLen ++ le 8 0

theorem length_iovec (a n : Nat) : (iovec a n).length = 16 := by simp [iovec]
theorem length_msghdr (i c n : Nat) : (msghdr i c n).length = 56 := by simp [msghdr]

end Bytes
