/-
The model proves what it says: no declaration of `Satex` is an axiom of its
own or opaque, and none rests on more than Lean's standard axioms. A `sorry`
is the axiom `sorryAx`, and `native_decide` makes one too. One line per
fault: the declaration that uses the axiom, then each main theorem that
rests on it. Run by tests/it/lean.rs:
  lake env lean --run test/Verify.lean <main theorem>...
-/
import Lean
open Lean

def standard : List Name := [``propext, ``Classical.choice, ``Quot.sound]

/-- The constants of another axiom or of `Satex` each constant leads to, each seen once. -/
partial def visit (env : Environment) (n : Name) : StateM (NameMap (Option Name)) (Option Name) := do
  if let some known := (← get).find? n then return known
  modify (·.insert n none)
  let some ci := env.find? n | return none
  let mut bad := if ci matches .axiomInfo _ then (if standard.contains n then none else some n) else none
  for c in ci.getUsedConstantsAsSet.toList do
    if bad.isNone then
      -- The last declaration before the axiom: the one to repair.
      bad := (← visit env c).map fun via => if via == c && (env.find? c) matches some (.axiomInfo _) then n else via
  modify (·.insert n bad)
  return bad

def main (mains : List String) : IO UInt32 := do
  initSearchPath (← findSysroot)
  let env ← importModules #[{ module := `Satex }] {}
  let mut seen : NameMap (Option Name) := {}
  let mut culprits : NameSet := {}
  let mut out := #[]
  let mut theorems := 0
  for (n, ci) in env.constants.map₁.toList do
    let some i := env.getModuleIdxFor? n | continue
    unless env.header.moduleNames[i.toNat]!.getRoot == `Satex do continue
    match ci with
    | .axiomInfo _ => out := out.push s!"{n}: an axiom of the model's own"
    | .opaqueInfo _ => unless n.isInternal do out := out.push s!"{n}: opaque, so nothing about it is proved"
    | .thmInfo _ => theorems := theorems + 1
    | _ => pure ()
    let (bad, now) := (visit env n).run seen
    seen := now
    if let some via := bad then culprits := culprits.insert via
  for c in culprits.toList do
    let extra := ((env.find? c).map (·.getUsedConstantsAsSet.toList)).getD [] |>.filter fun a =>
      !standard.contains a && (env.find? a) matches some (.axiomInfo _)
    unless extra.isEmpty do out := out.push s!"{c}: uses {extra}"
  for m in mains do
    let n := m.toName
    if !((env.find? n) matches some (.thmInfo _)) then out := out.push s!"{m}: no such theorem"
    else if let some (some via) := seen.find? n then
      out := out.push s!"{m}: a main theorem, not proved: it rests on {via}"
  out.forM IO.println
  IO.println s!"theorems {theorems}"
  return if out.isEmpty then 0 else 1
