# The formal model

The [concrete rules](../../SEMANTICS.md) and the [abstract domains](domains.md) as a Lean 4 model, with a soundness theorem for the part of TeX that the model reads.
The model is core Lean, no mathlib, and `lake build` passes with no `sorry`.
It states what TeX does and what satex computes in place of it. It does not check the Rust. The [mapping](#lean-and-rust) says where the two differ.

> **AI assistance.** The Lean model (`Core`, `Concrete`, `Abstract`, `Soundness`), its mapping to the Rust code and the primitive table were written with AI assistance from Claude Code (Claude Opus 5.5, the build fixes with Claude Sonnet 5.5), directed and reviewed by the author. The global theorem covers only the first commands the model reads. For a LaTeX document that is almost nothing: `\documentclass` takes parameters, which the model does not follow yet. It says nothing about the Rust code, which tests compare with the model. See [`PROOF-STATUS.md`](../../semantics/PROOF-STATUS.md).

Every Lean file is shown as code on this site. Each name links to its definition. Hovering a name shows its type and doc comment. Section numbers (`§ 207`) link to the line of `tex.web` that defines them.

## The files

- [`Core.lean`](../../semantics/lean/Satex/Core.lean): characters, category codes, tokens, meanings, the state TeX computes with. Shared by the rest.
- [`Concrete.lean`](../../semantics/lean/Satex/Concrete.lean): TeX itself as inductive rules, one `Exec` rule per primitive. This is the part of the [concrete semantics](../../SEMANTICS.md) that the model covers.
- [`Abstract.lean`](../../semantics/lean/Satex/Abstract.lean): the abstract values, joins and widenings of the [domains](domains.md), and the abstract state.
- [`Mouth.lean`](../../semantics/lean/Satex/Mouth.lean): the abstract mouth. It reads the next token from a token list or a file line by the catcodes the abstract state knows.
- [`Operands.lean`](../../semantics/lean/Satex/Operands.lean): the global abstract state and the operands a command takes from the input, such as a name, the right side of `\let` or a replacement text.
- [`Conds.lean`](../../semantics/lean/Satex/Conds.lean): conditionals whose test the reader decides, with the condition stack TeX keeps.
- [`Soundness.lean`](../../semantics/lean/Satex/Soundness.lean): the theorems about single effects, joins and widenings.
- [`Global.lean`](../../semantics/lean/Satex/Global.lean): the main theorem. From a covered start state, an abstract run covers every concrete run until a command the model does not read or until the budget is spent. Every abstract run ends within its budget. Past the cut nothing is claimed.
- [`Examples.lean`](../../semantics/lean/Satex/Examples.lean): small programs that meet the hypotheses of the main theorems, so none of them is empty.
- `Axioms.lean`: a check that the main theorems use only Lean's standard axioms.

The theorems that are proven and the ones that are not yet are listed in [PROOF-STATUS](../../semantics/PROOF-STATUS.md). Findings of the last review are in [REVIEW-2](../../semantics/REVIEW-2.md).

## Lean and Rust

<!--satex-site:mapping-->

## Primitives

One row per primitive the engines define. The rule is the `Exec` rule of `Concrete.lean` that gives it meaning. A primitive is **exact** when the rule is TeX's own, **over-approximated** when the rule states a superset of what TeX does, and has **no rule yet** when satex follows the manual but the model is silent. The Rust column is where `builtins.rs` names it.
<!--satex-site:primitives-->

Next: [Primitive coverage](primitive-coverage.md), what each primitive does in the interpreter.
