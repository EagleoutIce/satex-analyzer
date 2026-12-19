/-
Satex.Examples: no main theorem is empty. Each one is applied to a small
program or state that meets its hypotheses, and the result is a fact one can
read off. One theorem fails this test: no `join` meets the hypotheses of
`loopHead_sound` (`loopHead_join_impossible`).

A change that makes `read` give up, or a concrete rule that is lost, breaks
this file even where the general theorems still hold.

Written with AI assistance from Claude Code (Claude Opus 5.5), directed and
reviewed by the author.
-/
import Satex.Global

namespace Satex.Examples

open Satex Satex.Abstract Satex.Soundness

/-! ## 1. A start state and its abstraction -/

/-- Four primitives, every other name undefined. -/
def prims (n : String) : Meaning :=
  if n = "count" then .prim "count" (.register .count)
  else if n = "begingroup" then .prim "begingroup" .beginGroup
  else if n = "endgroup" then .prim "endgroup" .endGroup
  else if n = "global" then .prim "global" (.pfx 4)
  else if n = "def" then .prim "def" (.defCmd false false)
  else if n = "let" then .prim "let" (.letCmd false)
  else if n = "iffalse" then .prim "iffalse" (.ifTest .iffalse)
  else if n = "else" then .prim "else" (.fiOrElse .elseCode)
  else if n = "fi" then .prim "fi" (.fiOrElse .fi)
  else .undefined

/-- The category codes the programs below need (§ 232, plus braces). -/
def catcode (c : CharCode) : Int :=
  if c = 92 then 0 else if c = 123 then 1 else if c = 125 then 2 else if c = 13 then 5
  else if c = 32 then 10 else if (65 ≤ c ∧ c ≤ 90) ∨ (97 ≤ c ∧ c ≤ 122) then 11 else 12

def eqtb0 : Loc → Entry
  | .meaning (.name n) => { val := .meaning (prims n) }
  | .meaning (.active _) => { val := .meaning .undefined }
  | .code .cat c => { val := .int (catcode c) }
  | .intPar n => { val := .int (if n = "endlinechar" then 13 else 0) }
  | .toksPar _ => { val := .toks [] }
  | _ => { val := .int 0 }

/-- TeX before the first token of `input`. -/
def startState (input : List InputLevel) : State := { eqtb := eqtb0, input := input, vfs := fun _ => none }

/-- The exact abstraction of one value. -/
def exactVal : Val → AVal
  | .meaning m => .meanings [.exact m]
  | .int i => .ints [.exact i]
  | .toks [] => .toks [[]]
  | _ => .top

def astart (input : List AInput) : GState :=
  { a := { eqtb := fun l => exactVal (eqtb0 l).val, level := fun _ => some 1, input := input } }

theorem exactVal_γ (v : Val) : (exactVal v).γ v := by
  unfold exactVal
  split
  · exact ⟨_, _, List.mem_singleton.mpr rfl, rfl, rfl⟩
  · exact ⟨_, _, List.mem_singleton.mpr rfl, rfl, Int.le_refl _, Int.le_refl _⟩
  · exact ⟨_, _, List.mem_singleton.mpr rfl, rfl, rfl, rfl⟩
  · trivial

/-- `γ` is inhabited: the abstract start state covers TeX's. -/
theorem start_covered {ai : List AInput} {ci : List InputLevel} (h : InputRel ai ci) :
    (astart ai).γ (startState ci) := by
  refine ⟨⟨fun l => exactVal_γ _, ?_, fun _ => rfl, .nil, .nil, h, List.mem_singleton.mpr rfl⟩, rfl, rfl, rfl⟩
  intro l n hn
  have : (eqtb0 l).level = 1 := by unfold eqtb0; split <;> rfl
  simp only [astart, Option.some.injEq] at hn
  subst hn; exact this

/-- `γ` is not everything: a state with another `\count0` is not covered. -/
theorem start_rejects (ai : List AInput) (s : State) (h : (s.eqtb (.reg .count 0)).val = .int 8) :
    ¬ (astart ai).γ s := by
  intro hg
  obtain ⟨i, n, hi, hv, hn⟩ := hg.1.1 (.reg .count 0)
  rw [h] at hv
  cases hv
  cases List.mem_singleton.mp hi
  exact absurd hn.2 (by decide)

/-! ## 2. The main theorem: `\begingroup\count0=7 \endgroup`

The concrete run is built from TeX's rules. `step_covered` then carries the
abstract state along, so each of its hypotheses is met three times. -/

def csTok (n : String) : Token := .cs (.name n)

def prog : TokList :=
  [csTok "begingroup", csTok "count", .char 48 .other, .char 61 .other, .char 55 .other, Token.space, csTok "endgroup"]

def s0 : State := startState [.toks .inserted prog]
def g0 : GState := astart [.toks .inserted (AText.ofList prog)]

theorem g0_covers : g0.γ s0 := start_covered ⟨⟨rfl, ofList_γ _⟩, trivial⟩

def eng : Concrete.Engine :=
  { findFile := fun _ => none, loadFont := fun _ _ => none, hasChar := fun _ _ => false, opsOf := fun _ => [],
    constant := fun _ => 0, primitive := fun _ => none }

/-- The input after the first `n` tokens. -/
def after (n : Nat) (s : State) : State := { s with input := [.toks .inserted (prog.drop n)] }

/-- After `\begingroup`. -/
def s1 : State := Concrete.newSaveLevel .semiSimple none (after 1 s0)
/-- After the assignment. -/
def s2 : State := Concrete.assignTo (after 6 s1) (.reg .count 0) (.int 7)
/-- After `\endgroup`. -/
def s3 : State := (Concrete.unsave (after 7 s2)).1

open Concrete in
theorem step1 : Step eng s0 s1 :=
  ⟨rfl, rfl, .begingroup (t := csTok "begingroup") ⟨⟨.tok rfl, by decide, by decide⟩, rfl⟩ rfl⟩

open Concrete in
theorem step2 : Step eng s1 s2 := by
  have num0 : ScanInt eng (after 2 s1) 0 { after 4 s1 with input :=
      [.toks .backedUp [.char 61 .other], .toks .inserted (prog.drop 4)] } :=
    .decimal (neg := false) (t := .char 48 .other) (d := 0) (n := 0)
      (.done (.here (.plain (.tok rfl) rfl) rfl) (by decide) (by decide)) rfl
      (.endOther (t := .char 61 .other) (.plain (.tok rfl) rfl) rfl rfl)
  have eq : OptEquals eng { after 4 s1 with input :=
      [.toks .backedUp [.char 61 .other], .toks .inserted (prog.drop 4)] }
      { after 4 s1 with input := [.toks .backedUp [], .toks .inserted (prog.drop 4)] } :=
    .eq (.here (.plain (.tok rfl) rfl) rfl)
  have num7 : ScanInt eng { after 4 s1 with input := [.toks .backedUp [], .toks .inserted (prog.drop 4)] }
      7 (after 6 s1) :=
    .decimal (neg := false) (t := .char 55 .other) (d := 7) (n := 7)
      (.done (.here (.plain (.tokEnd rfl (.tok rfl)) rfl) rfl) (by decide) (by decide)) rfl
      (.endSpace (t := Token.space) (.plain (.tok rfl) rfl) rfl rfl)
  exact ⟨rfl, rfl, .register (t := csTok "count") (k := .count) ⟨.tok rfl, by decide, by decide⟩ rfl
    (by decide) num0 (by decide) (by decide) eq (.int num7)⟩

open Concrete in
theorem step3 : Step eng s2 s3 :=
  ⟨rfl, rfl, .endgroup (t := csTok "endgroup") ⟨⟨.tok rfl, by decide, by decide⟩, rfl⟩ rfl rfl⟩

/-- One followed step: `step_covered` applied to a concrete step. -/
theorem followed {g g' : GState} {s s' : State} (hg : g.γ s) (hs : Concrete.Step eng s s')
    (hr : Soundness.read {} g = some [g']) : OStep {} (some g) (some g') ∧ g'.γ s' := by
  obtain ⟨x, hx, hγ⟩ := step_covered eng {} hg hs hr
  cases List.mem_singleton.mp hx
  exact ⟨.follow hr hx, hγ⟩

def aafter (n : Nat) : List AInput := [.toks .inserted (AText.ofList (prog.drop n))]

/-- What the reader makes of `\begingroup`, the assignment and `\endgroup`. -/
def g1 : GState := { g0 with a := { g0.a with input := aafter 1 }.beginGroup .semiSimple }
def g2 : GState := { g1 with a := { g1.a with input := aafter 6 }.assign false (.reg .count 0) (.ints [.exact 7]) }
def g3 : GState :=
  { g2 with a := ({ g2.a with input := aafter 7, save := [], curLevel := 1 }.setAt (.reg .count 0) (.ints [.exact 0]) (some 1)) }

theorem read0 : Soundness.read {} g0 = some [g1] := by
  have h : g0.next = some (csTok "begingroup", { g0 with a := { g0.a with input := aafter 1 } }) := by
    simp [GState.next, g0, astart, prog, AText.ofList, amouth, aafter]
  simp only [Soundness.read, h]; rfl

theorem read1 : Soundness.read {} g1 = some [g2] := by with_unfolding_all rfl
theorem read2 : Soundness.read {} g2 = some [g3] := by with_unfolding_all rfl

/-- **The main theorem is not empty.** A concrete run of three steps, an
abstract run that follows it and is never `lost`, and a final abstract state
that covers the final concrete one. Inside the group `\count0` is known to be
7 on both sides, after it 0. -/
theorem group_program :
    Star (Concrete.Step eng) s0 s3 ∧ Star (OStep {}) (some g0) (some g3) ∧ g2.γ s2 ∧ g3.γ s3 ∧
    (s2.eqtb (.reg .count 0)).val = .int 7 ∧ g2.a.eqtb (.reg .count 0) = .ints [.exact 7] ∧
    (s3.eqtb (.reg .count 0)).val = .int 0 ∧ g3.a.eqtb (.reg .count 0) = .ints [.exact 0] := by
  obtain ⟨a1, h1⟩ := followed g0_covers step1 read0
  obtain ⟨a2, h2⟩ := followed h1 step2 read1
  obtain ⟨a3, h3⟩ := followed h2 step3 read2
  exact ⟨.tail (.tail (.single step1) step2) step3, .tail (.tail (.single a1) a2) a3, h2, h3,
    rfl, rfl, rfl, rfl⟩

/-- info: 'Satex.Examples.group_program' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms group_program

/-- The same three steps through `satex_sound_and_terminating` itself. -/
example : ∃ x, Star (OStep {}) (some g0) x ∧ oγ x s3 :=
  (satex_sound_and_terminating eng {}).1 s0 s3 group_program.1 (some g0) g0_covers

/-! A file, evaluated by the interpreter, not by the kernel: `#guard` fails
the build when the result changes. A macro is defined and called, a false
test is skipped, a global assignment leaves its group. -/

def run : Nat → GState → Option GState
  | 0, g => some g
  | n + 1, g => match Soundness.read {} g with
    | some [g'] => run n g'
    | _ => none

def countAfter (i n : Nat) (text : String) : Option (Int × Int) :=
  match run n (astart [.file { name := "t.tex", lines := [text.toList.map Char.toNat] }]) with
  | some g => match g.a.eqtb (.reg .count i) with
    | .ints [v] => some (v.lo, v.hi)
    | _ => none
  | none => none

#guard countAfter 0 1 "\\count0=7 " = some (7, 7)
#guard countAfter 1 4 "\\begingroup\\global\\count1=8 \\endgroup " = some (8, 8)
#guard countAfter 0 4 "\\def\\a{\\count0=3 }\\iffalse\\count0=9 \\fi\\a" = some (3, 3)
-- A letter starts a paragraph: the reader stops there.
#guard countAfter 0 1 "x" = none

/-! ## 3. The lemmas, each on one instance -/

def cnt0 : Loc := .reg .count 0
def cnt1 : Loc := .reg .count 1
def blank : State := startState []
def ablank : AState := (astart []).a

theorem blank_covered : ablank.γ blank := (start_covered (ai := []) (ci := []) trivial).1

/-- `assign_local_sound`: `\count0=7`. -/
example : (ablank.assign false cnt0 (.ints [.exact 7])).γ (Concrete.eqDefine blank cnt0 (.int 7)) :=
  assign_local_sound (v := .ints [.exact 7]) blank_covered ⟨_, _, List.mem_singleton.mpr rfl, rfl, by decide, by decide⟩

/-- `weakAssign_sound`: `\count\n=7` with `\n` one of 0 and 1. -/
example : (ablank.weakAssign {} false [cnt0, cnt1] (.ints [.exact 7])).γ (Concrete.eqDefine blank cnt1 (.int 7)) :=
  (weakAssign_sound {} false (l := cnt1) (v := .ints [.exact 7]) (x := .int 7) ⟨_, _, List.mem_singleton.mpr rfl, rfl, by decide, by decide⟩
    [cnt0, cnt1] ablank).1 blank_covered (by decide)

/-- `summaryHavoc_sound`: any number of runs of `\global\count0=7`. -/
example (s' : State) (h : Star (fun s t => t = Concrete.geqDefine s cnt0 (.int 7)) blank s') :
    (summaryHavoc [cnt0] ablank).γ s' :=
  summaryHavoc_sound (fun s t e => by
    subst e
    exact ⟨fun l hl => upd_other (fun e => hl (by simp [e])), ⟨[], rfl, by simp⟩, rfl, rfl, rfl, rfl⟩)
    blank_covered h

def ch (c : Char) : Token := .char c.toNat .letter

/-- `scanDelim_sound`: `#1b` against unknown text that happens to be `abc`. -/
example : ∃ c, c ∈ scanDelim [ch 'b'] (AText.any TClass.any) ∧ AText.γ c.1 [ch 'a'] ∧ AText.γ c.2 [ch 'c'] :=
  scanDelim_sound (by intro t ht; cases List.mem_singleton.mp ht; exact ⟨rfl, rfl⟩)
    (unknown_covers rfl) ⟨rfl, by intro k hk; match k, hk with | 0, _ => decide⟩

/-- `stripBraces_sound`: `{a}` loses its braces. -/
example : ∃ y, y ∈ stripBraces (AText.any TClass.any) ∧
    AText.γ y (Concrete.stripBraces [.char 123 .bgroup, ch 'a', .char 125 .egroup]) :=
  stripBraces_sound (unknown_covers rfl) rfl

/-- `aval_widen_sound`: 1 widened by 2 covers 2, and is still no top. -/
example : (AVal.widen (.ints [.exact 1]) (.ints [.exact 2])).γ (.int 2) :=
  aval_widen_sound _ _ (by simp [AValInWord, Itv.inWord, Itv.exact, Itv.wordMin, Itv.wordMax])
    (by simp [AValInWord, Itv.inWord, Itv.exact, Itv.wordMin, Itv.wordMax]) _
    (Or.inr ⟨_, _, List.mem_singleton.mpr rfl, rfl, by decide, by decide⟩)
example : AVal.widen (.ints [.exact 1]) (.ints [.exact 2]) = .ints [⟨1, 2147483647⟩] := rfl

/-- `foldWiden_sound`: two recorded runs wrote 1 and 2, the summary covers 2. -/
example : (foldWiden (.ints [.exact 1]) [.ints [.exact 2]]).γ (.int 2) :=
  foldWiden_sound _ _ (by simp [AValInWord, Itv.inWord, Itv.exact, Itv.wordMin, Itv.wordMax])
    (by simp [AValInWord, Itv.inWord, Itv.exact, Itv.wordMin, Itv.wordMax]) _
    (List.mem_cons_of_mem _ (List.mem_cons_self ..)) _
    ⟨_, _, List.mem_singleton.mpr rfl, rfl, by decide, by decide⟩

/-- `astate_join_sound`: the arms of `\ifx..\count0=7 \fi` meet. -/
example : ((ablank.setAt cnt0 (.ints [.exact 7]) (some 1)).join {} ablank).γ blank :=
  astate_join_sound {} _ _ _ ⟨rfl, rfl, rfl, rfl, fun l => by
    by_cases h : l = cnt0 <;> simp [AState.setAt, upd, h, ablank, astart]⟩ (Or.inr blank_covered)

/-- `ifNum_branch_sound`: `\ifnum\count0>3` takes the false arm at 0. -/
example : ∃ a', (false, a') ∈ branch (ifNumTest cnt0 .gt 3) (ifNumNarrow cnt0 .gt 3) ablank ∧ a'.γ blank :=
  ifNum_branch_sound (l := cnt0) (n := 0) blank_covered rfl

/-- `expandMembers_sound`: `\a` is `x` or `y\a`. `yx` is one of its texts. -/
def texts : JoinedTexts := fun t => if t = csTok "a" then some [[ch 'x'], [ch 'y', csTok "a"]] else none
example : ∃ x, x ∈ expandMembers texts 3 [] [csTok "a"] ∧ AText.γ x [ch 'y', ch 'x'] :=
  expandMembers_sound (texts := texts)
    (by
      intro t ms h
      by_cases e : t = csTok "a"
      · subst e; simp [texts] at h; subst h; exact ⟨rfl, rfl, by simp; exact ⟨rfl, rfl⟩⟩
      · simp [texts, e] at h)
    (by
      have ea : texts (csTok "a") = some [[ch 'x'], [ch 'y', csTok "a"]] := by simp [texts]
      have x : Expands texts [csTok "a"] [ch 'x'] :=
        .call (out := [ch 'x']) (out' := []) ea (List.mem_cons_self ..) (.keep rfl .nil) .nil
      exact .call (out := [ch 'y', ch 'x']) (out' := []) ea
        (List.mem_cons_of_mem _ (List.mem_cons_self ..)) (.keep rfl x) .nil) 3 []

/-! ## 4. A theorem no instance meets

`loopHead_sound` asks for a `join` that covers any two states. An abstract
state fixes the number of input levels, so none covers both an empty input
and one more level. The hypothesis is false for every `join`. -/

theorem loopHead_join_impossible (join : AState → AState → AState) :
    ¬ ∀ x y, ALe x (join x y) ∧ ALe y (join x y) := by
  intro h
  let y : List AInput := [.toks .inserted []]
  have hy : (astart y).a.γ (startState [.toks .inserted []]) := (start_covered (ai := y) (ci := [.toks .inserted []]) ⟨⟨rfl, rfl⟩, trivial⟩).1
  have h1 := ((h ablank (astart y).a).1 _ blank_covered).2.2.2.2.2.1
  have h2 := ((h ablank (astart y).a).2 _ hy).2.2.2.2.2.1
  cases e : (join ablank (astart y).a).input with
  | nil => rw [e] at h2; exact h2
  | cons _ _ => rw [e] at h1; exact h1

end Satex.Examples
