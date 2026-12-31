/-! The decisions of a sync that could lose somebody's music, apart from everything else and with
proofs that they do not. -/

namespace Plan

variable {α : Type}

/-- What happens to a track on the iPod. `key` is only there for files this program copied. -/
def dropped (key : α → Option UInt64) (wanted : UInt64 → Bool) (there : α → Bool) (t : α) : Bool :=
  match key t with
  | some k => !(wanted k && there t)
  | none => false

/-- Tracks to remove from the iPod. -/
def removals (key : α → Option UInt64) (wanted : UInt64 → Bool) (there : α → Bool) (l : List α) : List α :=
  l.filter (dropped key wanted there)

/-- Tracks of other programs are never removed. -/
theorem foreign_never_removed {key : α → Option UInt64} {wanted : UInt64 → Bool} {there : α → Bool} {l : List α} {t : α}
    (h : key t = none) : t ∉ removals key wanted there l := by
  simp [removals, dropped, h]

/-- What is removed was copied by this program, and is either no longer wanted or has lost its file. -/
theorem removed_only_if {key : α → Option UInt64} {wanted : UInt64 → Bool} {there : α → Bool} {l : List α} {t : α}
    (h : t ∈ removals key wanted there l) : ∃ k, key t = some k ∧ (wanted k = false ∨ there t = false) := by
  simp only [removals, List.mem_filter] at h
  obtain ⟨_, h⟩ := h
  unfold dropped at h
  split at h
  · next k e =>
    refine ⟨k, e, ?_⟩
    cases hw : wanted k <;> cases ht : there t <;> simp_all
  · simp at h

/-- The order of tracks in a new database: songs in the main playlist's order, new songs, then
everything outside of that playlist, and new podcasts. -/
def arrange (gone inMain podcast : α → Bool) (before : α → α → Bool) (old new : List α) : List α :=
  let kept := old.filter (!gone ·)
  (kept.filter inMain).mergeSort before ++ new.filter (!podcast ·) ++ (kept.filter (!inMain ·) ++ new.filter podcast)

/-- Nothing gets lost or doubled: the new order holds each kept and each new track exactly as often
as before. -/
theorem arrange_perm (gone inMain podcast : α → Bool) (before : α → α → Bool) (old new : List α) :
    (arrange gone inMain podcast before old new).Perm (old.filter (!gone ·) ++ new) := by
  classical
  rw [List.perm_iff_count]
  intro a
  have h1 := (List.mergeSort_perm ((old.filter (!gone ·)).filter inMain) before).count_eq a
  have h2 := (List.filter_append_perm inMain (old.filter (!gone ·))).count_eq a
  have h3 := (List.filter_append_perm podcast new).count_eq a
  simp only [arrange, List.count_append] at *
  omega

/-- In particular, a track that was not to be removed is still there. -/
theorem kept_survives {gone inMain podcast : α → Bool} {before : α → α → Bool} {old new : List α} {t : α}
    (h : t ∈ old) (hg : gone t = false) : t ∈ arrange gone inMain podcast before old new :=
  (arrange_perm ..).mem_iff.2 (by simp [h, hg])

/-- Leaves out what has a twin among those before it, so the best ones should come first. The result
goes on top of `kept`. -/
def distinct (twin : α → α → Bool) (kept : List α) : List α → List α
  | [] => kept
  | t :: l => if kept.any (twin · t) then distinct twin kept l else distinct twin (t :: kept) l

theorem kept_stays {twin : α → α → Bool} {l kept : List α} {t : α} (h : t ∈ kept) : t ∈ distinct twin kept l := by
  induction l generalizing kept with
  | nil => exact h
  | cons a l ih =>
    unfold distinct
    split
    · exact ih h
    · exact ih (List.mem_cons_of_mem _ h)

/-- No song disappears: whatever is left out has a twin that is not. -/
theorem hidden_has_twin {twin : α → α → Bool} {l kept : List α} {t : α} (h : t ∈ l) :
    t ∈ distinct twin kept l ∨ ∃ k ∈ distinct twin kept l, twin k t = true := by
  induction l generalizing kept with
  | nil => simp at h
  | cons a l ih =>
    unfold distinct
    rcases List.mem_cons.1 h with rfl | h
    · split
      · next hk =>
        obtain ⟨k, hk, ht⟩ := List.any_eq_true.1 hk
        exact .inr ⟨k, kept_stays hk, ht⟩
      · exact .inl (kept_stays (List.mem_cons_self ..))
    · split
      · exact ih h
      · exact ih h

/-- And no two that stay are twins. -/
theorem distinct_no_twins {twin : α → α → Bool} {l kept : List α} (h : kept.Pairwise fun a b => twin b a = false) :
    (distinct twin kept l).Pairwise fun a b => twin b a = false := by
  induction l generalizing kept with
  | nil => exact h
  | cons a l ih =>
    unfold distinct
    split
    · exact ih h
    · next hk =>
      refine ih (List.pairwise_cons.2 ⟨fun b hb => ?_, h⟩)
      cases e : twin b a with
      | false => rfl
      | true => exact absurd (List.any_eq_true.2 ⟨b, hb, e⟩) hk

end Plan
