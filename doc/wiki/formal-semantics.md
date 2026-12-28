# The formal model

Is SaTeX's handling of unknown values proven sound? Only for a small part of TeX, and for a model, not for the Rust code.
The model is written in Lean 4 (no mathlib, `lake build` passes with no `sorry`). It states the [concrete rules](../../SEMANTICS.md) of TeX, the [abstract domains](domains.md) and a theorem that the second covers the first. The [mapping](#lean-and-rust) says where the model and the Rust code differ.

> **AI assistance.** The Lean model (`Core`, `Concrete`, `Abstract`, `Soundness`), its mapping to the Rust code and the primitive table were written with AI assistance from Claude Code (Claude Opus 5.5, the build fixes with Claude Sonnet 5.5), directed and reviewed by the author. The main theorem covers a run only up to the first command the model does not read. In a LaTeX document that is near the start, since `\documentclass` takes parameters and the model does not follow them yet. Loops have no soundness proof. Tests compare the Rust code with the model. See [`PROOF-STATUS.md`](../../semantics/PROOF-STATUS.md).

In the Lean files on this site, a name links to its definition and shows its type on hover, and `§ 207` links to that section of `tex.web`.

## The files

- [`Core.lean`](../../semantics/lean/Satex/Core.lean): characters, category codes, tokens, meanings and TeX's state.
- [`Concrete.lean`](../../semantics/lean/Satex/Concrete.lean): TeX itself as inductive rules, one `Exec` rule per primitive.
- [`Abstract.lean`](../../semantics/lean/Satex/Abstract.lean): abstract values, their joins and widenings, and the abstract state.
- [`Mouth.lean`](../../semantics/lean/Satex/Mouth.lean): the abstract mouth, which reads the next token from a token list or a file line with the category codes the abstract state knows.
- [`Operands.lean`](../../semantics/lean/Satex/Operands.lean): the global abstract state and the operands a command takes from the input, such as a name, the right side of `\let` or a replacement text.
- [`Conds.lean`](../../semantics/lean/Satex/Conds.lean): conditionals whose test the reader decides, with the condition stack TeX keeps.
- [`Soundness.lean`](../../semantics/lean/Satex/Soundness.lean): the theorems about single effects, joins and widenings.
- [`Global.lean`](../../semantics/lean/Satex/Global.lean): the main theorem. From a covered start state, an abstract run covers every concrete run until a command the model does not read or until the budget is spent. Every abstract run ends within its budget. Nothing is claimed after that point.
- [`Examples.lean`](../../semantics/lean/Satex/Examples.lean): small programs that meet the hypotheses of the main theorems, so none of them is empty.
- `Axioms.lean`: a check that the main theorems use only Lean's standard axioms.

[PROOF-STATUS](../../semantics/PROOF-STATUS.md) lists what is proven and what is not. [REVIEW-2](../../semantics/REVIEW-2.md) holds the findings of the last review.

## Lean and Rust

<!--satex-site:mapping-->

## Primitives

Which primitives does the model cover? Each row names the `Exec` rule of `Concrete.lean` for one primitive. It is **exact** if the rule is TeX's own, **over-approximated** if the rule allows more than TeX does, and has **no rule yet** if SaTeX follows the manual but the model has nothing. The Rust column says where `builtins.rs` names the primitive.
<!--satex-site:primitives-->

Next: [Primitive coverage](primitive-coverage.md), what each primitive does in the interpreter.
