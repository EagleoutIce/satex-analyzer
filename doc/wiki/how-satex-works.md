<!-- generated from doc/src/wiki/how-satex-works.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# How SaTeX works

SaTeX runs a document the way TeX does, but on values that may be unknown. A **run** reads the document once, from its first line to its end. SaTeX keeps a **record** of what happened: the **graph** of which use read which definition and which test decided it, and the **facts**, such as labels, typeset text and errors.
Lints, queries and most editor features read their answers from that record.
[Why TeX is hard to analyze](challenges.md) says why it takes a run, and the [comparison page](other-tools.md) what other tools do.

## The running example

The film below runs `example.tex`, listed under it. Each frame is one step. The lit chips along its top are the stages at work, numbered as the sections below. A LaTeX document is run several times, so that `\ref` finds what `\label` wrote ([stage 9](#9-files-and-repeated-runs)). The film shows the last of these rounds.

![SaTeX reads the example line by line](img/how-run.svg)

```tex
\def\greet#1{Hello, #1!}
\documentclass{article}
\newcount\stars
\def\rate{\ifnum\stars>0 *\advance\stars-1 \expandafter\rate\fi}
\begin{document}
\section{Intro}\label{sec:intro}
\greet{World}
\ifodd\pdfuniformdeviate 2 \def\parity{odd}\else \def\parity{even}\fi
The draw is \parity.
\stars=\pdfuniformdeviate 4\relax
\rate
See \ref{sec:intro} and \ref{sec:outro}.
\end{document}
```

## The architecture

![The architecture of SaTeX, from the files on disk to the editor](img/how-arch.svg)

| Part | Source | In detail |
|---|---|---|
| engine | [`src/engine`](https://github.com/EagleoutIce/satex-analyzer/tree/main/src/engine) | [what TeX does](../../SEMANTICS.md), [primitive coverage](primitive-coverage.md) |
| machine | [`src/analysis/machine`](https://github.com/EagleoutIce/satex-analyzer/tree/main/src/analysis/machine) | [abstract domains](domains.md), [the Lean model](formal-semantics.md) |
| record | [`src/analysis/graph.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/graph.rs), [`facts.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/facts.rs) | [stage 10](#10-the-graph-of-definitions-and-uses) |
| kept effects | [`src/caches`](https://github.com/EagleoutIce/satex-analyzer/tree/main/src/caches), [`package_cache.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/machine/package_cache.rs) | [stage 12](#12-caches-and-the-run-after-an-edit) |
| what reads the record | [`src/linter`](https://github.com/EagleoutIce/satex-analyzer/tree/main/src/linter), [`src/queries`](https://github.com/EagleoutIce/satex-analyzer/tree/main/src/queries), [`src/lsp`](https://github.com/EagleoutIce/satex-analyzer/tree/main/src/lsp) | [lint rules](lints.md), [queries](queries.md), [in your editor](lsp.md), [types](types.md) |

The playground is the same program compiled to WebAssembly. Nothing you type there leaves the browser.

### The layers of the code

![The layers of the code, each using only itself and those below](img/how-layers.svg)

Each box is a layer. A module may use modules of its own layer or below, never above. So the analysis never knows a lint rule, and a lint rule never knows the editor. Whatever the run decides is decided in `analysis` on top of `engine`. Conventions and assumptions are named and reported there, so a rule or an editor feature can say where SaTeX had to choose. The test [`tests/it/layering.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/tests/it/layering.rs) enforces the order. A new upward use fails it, and a violation it lists must leave the list when fixed ([configuration](configuration.md), [domains](domains.md)).

## What SaTeX knows at a point

Where a test cannot be decided, SaTeX follows both arms ([stage 5](#5-both-arms-of-an-undecided-conditional)). Each way through the run is a **path**. At each point a path has a state $`D = \langle I, E, S, C, M \rangle`$, and all paths share one record $`\langle G, F \rangle`$ that only grows.
Most letters are the first letter of the part's name. Two follow custom: $`E`$ is the **e**nvironment, as semantics texts call the store, and $`S`$ is TeX's **s**ave stack, which holds the groups. $`D`$ is a **d**escription, since one $`D`$ stands for many real states.

| Part | Holds | In the example, after line 10 |
|---|---|---|
| $`I`$ input | the tokens and characters still to read | line 11 and the rest of the file |
| $`E`$ store | for each name its possible meanings, for each register its value, for each character its code | `\parity` is `odd` or `even`, `\stars` is 0..3 |
| $`S`$ groups | the open groups, each with the old values its end puts back | the group of `document` |
| $`C`$ conditionals | the open conditionals, and the undecided tests this path stands under | empty: both arms of line 8 have been joined |
| $`M`$ mode | the mode, and the boxes, lines and page being built | a paragraph with `The draw is …` |
| $`G`$ graph | which use read which definition, which test decided it | `\parity` on line 9 reads both definitions of line 8 |
| $`F`$ facts | calls, labels, files, typeset text, errors | the label `sec:intro` |

Where a value is unknown, the state holds a description of all values it can have: an interval, a set, a text with gaps. $`\gamma(D)`$, the **concretization** of $`D`$, is the set of real TeX states that $`D`$ describes.

Two functions give a command $`c`$ its meaning, $`\mathbb{T}`$ for TeX and $`\mathbb{A}`$ for the analysis. $`\mathbb{T}⟦c⟧(\sigma)`$ is what TeX does with $`c`$ in a real state $`\sigma`$. $`\mathbb{A}⟦c⟧(D)`$ is what SaTeX does with it: the state after $`c`$, or one state per path. SaTeX is **sound** if it covers all that TeX can do:

```math
\sigma \in \gamma(D) \quad\Longrightarrow\quad \mathbb{T}⟦c⟧(\sigma) \in \gamma\bigl(\mathbb{A}⟦c⟧(D)\bigr)
```

For `\stars` on line 10 this says: whichever of 0, 1, 2, 3 the engine draws, it lies in 0..3.
The Lean model proves this for the commands listed in [PROOF-STATUS](../../semantics/PROOF-STATUS.md) ([`step_covered`](../../semantics/lean/Satex/Global.lean#Satex.Soundness.step_covered), [`AState.γ`](../../semantics/lean/Satex/Abstract.lean#Satex.Abstract.AState.γ)). The proof is about the model of SaTeX, not the Rust code ([the Lean model](formal-semantics.md)).

## How a command takes effect

Each stage below defines $`\mathbb{A}`$ for its commands. A definition lists only the parts of $`D`$ and of the record that change. The notation:

| Notation | Meaning |
|---|---|
| $`\mathbb{A}⟦c⟧(D)`$ | SaTeX's evaluation of $`c`$ in the state $`D`$ |
| $`D[E := \dots]`$ | $`D`$ with another store, the rest as before |
| $`t \cdot I`$ | input that starts with $`t`$ |
| $`\mathrm{code}_E(c)`$ | the category code of the character $`c`$ in the store $`E`$ |
| $`E[x \mapsto v]`$ | the store with $`x`$ set to $`v`$ |
| $`G \oplus_C v`$ | the graph with the vertex $`v`$ added, and an edge `control-dependency` from $`v`$ to each test in $`C`$ |
| $`u \to d`$ | an edge: $`u`$ depends on $`d`$. Its kind is `reads`, `expands`, `argument`, `defined-by`, `side-effect-on-call` or `control-dependency`. The pictures draw it the other way, from the definition to its use |
| $`D_1 \sqcup D_2`$ | the join: one state that describes all that $`D_1`$ and $`D_2`$ describe |
| $`E \sqcap t`$ | the meet: the store with each value narrowed to the members for which the test $`t`$ holds |
| $`D_1 \mathbin{\nabla} D_2`$ | the widening: a join that gives up a bound that still moves, so a loop ends |

An **effect** $`e = \langle R, \Delta, \Gamma \rangle`$ is what a command or a package did: $`R`$ the names it **r**ead with their values, $`\Delta`$ the **d**ifference it made to the store, and $`\Gamma`$, a Greek G, what it added to the **g**raph and the facts. SaTeX gets an effect in one of three ways:

| | When | Result |
|---|---|---|
| **run it** | always possible | the command's own code is executed |
| **replay it** | the same code ran before, and every name it read holds what it held then | the same as a run, only faster ([kept effects](domains.md#kept-effects), [package caches](domains.md#package-caches)) |
| **summarize it** | a loop or call on unknown values does not end by itself | covers every run, less precise, and reported ([call summaries](domains.md#call-summaries), [learned effects](domains.md#learned-effects)) |

A **replay** applies a kept effect instead of running the code again. A **summary** is an effect that covers every pass of a loop or every call on unknown values. A replay of $`c`$ applies $`\Delta`$ and moves $`\Gamma`$ to the place of the new call:

```math
\mathbb{A}⟦c⟧(D) = D\,[\,E := E[\Delta],\; G := G \cup \Gamma_{\text{moved}}\,] \qquad \text{if } E \text{ agrees with } R
```

## Where its knowledge comes from

SaTeX has no list of what LaTeX commands do. It knows TeX's primitives, and everything else it learns by running or reading what is installed.

| Source | What it tells | Used by |
|---|---|---|
| [the primitives](primitive-coverage.md), [`src/engine`](https://github.com/EagleoutIce/satex-analyzer/tree/main/src/engine) | what TeX's own commands do, after [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web) and the engines' manuals | every stage |
| the LaTeX kernel, classes and packages | what all other commands do: their code is run | stages [3](#3-macro-expansion) and [4](#4-commands-that-change-state) |
| font metrics (`.tfm`, OpenType) and `\patterns` | the size of each character, where a word may break | stage [8](#8-typesetting) |
| the file database of the TeX installation | where a file is, which package it belongs to | `\input`, links to CTAN |
| the text of all installed packages | which package defines a name | the fix that adds a `\usepackage` |
| manuals and commented sources (`.dtx`) | what a command is for, and the page that documents it | hover, [`satex query explain`](queries.md#explain) |
| the `.bib` files of the project | keys and fields | citation lints and completion |

The packages' text, the manuals and the `.bib` files never decide which path the run takes. They explain or suggest. The file database decides which file `\input` reads.

### Documented sources

A `.dtx` holds the package and its manual in one file. SaTeX reads it twice.

![A .dtx read as written, and the files docstrip makes of it](img/how-products.svg)

The **documentation run** reads the `.dtx` as written, as `latex` typesets its manual. The **batch run** runs the real `docstrip.tex` on the same machine, with the `.ins` files beside it as batch programs. Each file it writes is a **product**. Every line of a product keeps the `.dtx` line it came from, so a finding in `my.sty` appears on a line of `my.dtx`. A product that is a package, a class or a document is run and linted apart ([`src/project/literate.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/project/literate.rs), [`lint_products`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/linter/mod.rs), [docstrip in the domains page](domains.md)).

## 1. Characters and category codes

<img src="img/how-stages.svg#s1" width="900" height="118" alt="Stage 1: characters">

TeX has no fixed syntax. Each character has a category code that says what it is: an escape character, a brace, a letter, a parameter sign. A document can change the codes while it runs ([SEMANTICS § 2](../../SEMANTICS.md#2-category-codes)).
So SaTeX does not parse the file first. It reads characters with the codes in force at that moment, the way TeX's mouth reads them ([`src/analysis/machine/mouth.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/machine/mouth.rs)).

![Line 1 as tokens, each character with its category code](img/how-codes.svg)

```text
$ satex query tokens -f doc/src/wiki/how/example.tex
kind  name                detail  
cs    \def                        @ 1:1
cs    \greet                      @ 1:5
char  #                   cat 6   @ 1:11
char  1                   cat 12  @ 1:12
char  {                   cat 1   @ 1:13
char  H                   cat 11  @ 1:14
char  e                   cat 11  @ 1:15
char  l                   cat 11  @ 1:16
char  l                   cat 11  @ 1:17
char  o                   cat 11  @ 1:18
char  ,                   cat 12  @ 1:19
char                      cat 10  @ 1:20
char  #                   cat 6   @ 1:21
char  1                   cat 12  @ 1:22
char  !                   cat 12  @ 1:23
char  }                   cat 2   @ 1:24
char                      cat 10  @ 1:25
… 163 more lines omitted
```

**The effect.** The codes are part of the store. Reading the character $`c`$ at the front of the input $`I = c \cdot I'`$ gives the token $`(c, \mathrm{code}_E(c))`$ and the state with the rest of the input:

```math
D\,[I := I']
```

After `` \catcode`\$=0 `` the same text reads as other tokens, because $`E`$ differs. The Lean model has the same reader ([`LineTok`](../../semantics/lean/Satex/Concrete.lean#Satex.Concrete.LineTok), [`alineTok_sound`](../../semantics/lean/Satex/Mouth.lean#Satex.Soundness.alineTok_sound)).

## 2. Tokens

<img src="img/how-stages.svg#s2" width="900" height="118" alt="Stage 2: tokens">

A token is a control sequence or a character with its code. The rest of the run works with tokens. Only `\input` and `\scantokens` read characters again, and they do so through the mouth as well.
The tokens of line 1 above are all there is to the definition of `\greet`: a parameter `#1` and a body.
A token also remembers where it was read, so every later result can name its line and column.

**More:** [tokenizing](../../SEMANTICS.md#2-category-codes), [category codes as a domain](domains.md#category-codes).

## 3. Macro expansion

<img src="img/how-stages.svg#s3" width="900" height="118" alt="Stage 3: expansion">

A macro call is replaced by the macro's body, with the arguments put in ([SEMANTICS § 8](../../SEMANTICS.md#8-the-gullet)). The body is put in front of the rest of the input, so it is read first and the text after the call follows it. No return point is kept.
SaTeX expands with TeX's own rules and with the definition in force at the call.

```text
$ satex trace --format compact -f doc/src/wiki/how/example.tex
l.3 \newcount ⇒ \e@alloc \count \countdef {\count 10}\in… (defines \stars)
l.6 \section ⇒ \@startsection {section}{1}{\z@ }{-3.5ex… (defines \if@afterindent \reserved@d \reserved@a … 103 more)
l.6 \label ⇒ \@bsphack \begingroup \UseHookWithArgume… (defines \thepage \protect \reserved@a)
l.7 \greet ⇒ Hello, World! (defines \if@nobreak)
l.8 \ifodd\pdfuniformdeviate ⇒ undecided
l.9 \parity ⇒ even
l.9 \parity ⇒ odd
… 4 more
```

The trace shows the same for `\section` and `\label`: SaTeX runs the code of the LaTeX kernel and of the class, not a description of them.

**The effect.** A call $`v`$ of $`x`$ with the arguments $`\bar t`$, where $`E(x)`$ is a macro with the body $`b`$ defined at $`d`$:

```math
\mathbb{A}⟦x\,\bar t\,⟧(D) = D \text{ with } \begin{cases} I := b[\bar t / \#] \cdot I \\ G := G \oplus_C v, \quad v \xrightarrow{\text{expands}} d, \quad v \xrightarrow{\text{argument}} \bar t \end{cases}
```

For line 7, $`x`$ is `\greet`, $`\bar t`$ is `World`, and the input now starts with `Hello, World!`. If $`x`$ has several meanings, each gives a path of its own ([stage 5](#5-both-arms-of-an-undecided-conditional)). In Lean: [`Expand`](../../semantics/lean/Satex/Concrete.lean#Satex.Concrete.Expand), [`MatchParams`](../../semantics/lean/Satex/Concrete.lean#Satex.Concrete.MatchParams).

**More:** [the gullet](../../SEMANTICS.md#8-the-gullet), [tracing a run](queries.md#trace), [stubs, which you add for a macro you want to model](../../SEMANTICS.md#16-stubs).

## 4. Commands that change state

<img src="img/how-stages.svg#s4" width="900" height="118" alt="Stage 4: execution">

A token that does not expand is executed: it assigns a register, defines a macro, opens a group, adds text to the paragraph ([SEMANTICS § 10](../../SEMANTICS.md#10-grouping-and-the-save-stack), [§ 11](../../SEMANTICS.md#11-base-types)).
The store of meanings and values is the main part of the state, and the document rewrites it as it runs.

```text
$ satex query explain \stars -f doc/src/wiki/how/example.tex
\stars @ example.tex:3:10
  tag        register
  context    outside environments
  usage      \stars
  signature  [=]⟨number⟩
  takes      0
  uses       1 time, in this run
  value      0
  by         \newcount
  file       doc/src/wiki/how/example.tex:3
```

**The effect.** A definition $`d`$ of $`x`$ with the body $`b`$:

```math
\mathbb{A}⟦\texttt{\textbackslash def}\,x\{b\}⟧(D) = D \text{ with } \begin{cases} E := E[x \mapsto b] \\ S := S \text{ with the old } E(x) \text{ saved in the innermost group} & \text{if the definition is local} \\ G := G \oplus_C d, \quad d \xrightarrow{\text{side-effect-on-call}} v & \text{if a call } v \text{ made it} \end{cases}
```

For line 1, $`x`$ is `\greet` and $`b`$ is `Hello, #1!`. The end of a group puts the saved values back. In Lean: [`AState.assign`](../../semantics/lean/Satex/Abstract.lean#Satex.Abstract.AState.assign).

**More:** [what a name or register holds](domains.md#values), [which primitives are followed exactly](primitive-coverage.md).

## 5. Both arms of an undecided conditional

<img src="img/how-stages.svg#s5" width="900" height="118" alt="Stage 5: both arms, then a join">

Line 8 tests a random number. A TeX run takes one **arm**, the text between `\if…`, `\else` and `\fi`. SaTeX must answer for every run, so it takes both arms. Each gets a path of its own, and the start of the second path is a **fork** (`limits.site_forks`) ([`src/analysis/machine/explore.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/machine/explore.rs), `Machine::branch`).
Paths that reach the same place are joined into one. A **join** makes one state that describes all of them. A value both arms left alike stays exact. A value they left different becomes a set: here `\parity` has two definitions.

```text
$ satex query typeset -f doc/src/wiki/how/example.tex
6:16  paragraph  1 Intro
7:14  paragraph  Hello, World! The draw is {even|odd}. {*…|}See 1 and ??.
7:14  page  page 1 → 2 maybe by here
13:15  page  page 1–2
13:15  assumption  forced-page-breaks
assumption  page-one-arm
assumption  clock-assumed
```

`{even|odd}` is a choice, and a `·` inside a word a possible hyphen. `{*…|}` is the stars of the loop on line 4: any number of them, or none. `??` is `\ref{sec:outro}`. No line defines that label, so TeX prints `??` too. The [notation table](challenges.md) lists every mark. How arms join inside an `\edef` and how many paths a place may start is in [SEMANTICS § 14](../../SEMANTICS.md#14-where-satex-is-not-exact).

**The effect.** An undecided test $`t`$ gives one state per arm. Each stands under $`t`$, so all it defines depends on $`t`$:

```math
\mathbb{A}⟦t⟧(D) = \{\, D_{\text{true}},\; D_{\text{false}} \,\} \qquad \begin{aligned} D_{\text{true}} &= D\,[C := C \cdot t,\; E := E \sqcap t] \\ D_{\text{false}} &= D\,[C := C \cdot \neg t,\; E := E \sqcap \neg t] \end{aligned}
```

Where both have the same input left, the same groups and the same conditionals, they become one state. Its store has for each name what either had:

```math
\mathbb{A}⟦\texttt{\textbackslash fi}⟧ = D_{\text{true}} \sqcup D_{\text{false}} \qquad \text{with } E(x) = E_{\text{true}}(x) \cup E_{\text{false}}(x), \quad C \text{ without } t
```

| | `\parity` | `\greet` |
|---|---|---|
| true arm | `odd` | `Hello, #1!` |
| false arm | `even` | `Hello, #1!` |
| joined | `odd` or `even` | `Hello, #1!` |

`\greet` is the same in both arms, so the join keeps it exact.

In Lean: [`branch_sound`](../../semantics/lean/Satex/Soundness.lean#Satex.Soundness.branch_sound), [`astate_join_sound`](../../semantics/lean/Satex/Soundness.lean#Satex.Soundness.astate_join_sound).

**More:** [the join](domains.md#the-join-in-general), [joins at `\fi`](domains.md#joins-at-fi), [names with several meanings](domains.md#meaning-sets).

## 6. Unknown values

<img src="img/how-stages.svg#s6" width="900" height="118" alt="Stage 6: unknown values">

A value no analysis can know keeps a type and a range instead of becoming "anything". Line 10 stores a number from 0 to 3 in `\stars`.
A test on it is decided where the range allows and undecided where it does not. An arm that is taken narrows the range.

```text
$ satex trace --lines 10:11 -f doc/src/wiki/how/example.tex
index  step       name                detail           file         
0      execute    \pdfuniformdeviate                   example.tex  @ example.tex:10:8
2      execute    \relax                               example.tex  @ example.tex:10:28
3      expand     \rate                                example.tex  @ example.tex:11:1
4      execute    \ifnum                               example.tex  @ example.tex:4:11
5      condition  \ifnum              undecided        example.tex  @ example.tex:4:11
6      branch     \ifnum              0..3 > 0: true   example.tex  @ example.tex:4:11
7      execute    \ifnum                               example.tex  @ example.tex:4:11
8      condition  \ifnum              undecided        example.tex  @ example.tex:4:11
9      branch     \ifnum              0..3 > 0: false  example.tex  @ example.tex:4:11
10     execute    \advance                             example.tex  @ example.tex:4:27
12     execute    \expandafter                         example.tex  @ example.tex:4:44
… 56 more lines omitted
```

Numbers are intervals or small sets, text is a class of characters, a name may have several meanings. The [domains page](domains.md) defines each of them and its join.

**The effect.** A test compares the two ranges. It is decided if every number in them gives the same answer. Else both arms run, and each keeps only the numbers that lead into it:

| `\stars` before | test | true arm | false arm |
|---|---|---|---|
| 0..3 | `\stars>0` undecided | 1..3 | 0 |
| 1..3 | `\stars>0` decided | 1..3 | does not run |
| 0 | `\stars>0` decided | does not run | 0 |

In Lean: [`Itv.compare`](../../semantics/lean/Satex/Abstract.lean#Satex.Abstract.Itv.compare), [`narrow_sound`](../../semantics/lean/Satex/Soundness.lean#Satex.Soundness.narrow_sound).

**More:** [unknown text](domains.md#unknown-text), [argument types](domains.md#argument-types), [where the domains stop being precise](domains.md#where-precision-is-lost).

## 7. Loops and recursion

<img src="img/how-stages.svg#s7" width="900" height="118" alt="Stage 7: loops">

`\rate` calls itself while `\stars` is positive. With an unknown count the loop has no fixed number of **passes**, the iterations of a TeX loop, and following every pass would never end.
SaTeX follows a loop for a few passes, joins them, and then widens what still changes (`limits.widen_after`). The result stands for every number of passes. Such a result is a summary.

![The loop of line 4 with an unknown count](img/how-loop.svg)

The run reports the place, so you know where a result is wider than a real run:

```text
$ satex query diagnostics -f doc/src/wiki/how/example.tex
severity     code                count  message                        file            
imprecision  undecided-loop      2      \ifnum decides a loop and co…  example.tex     @ example.tex:4:11
imprecision  undecided-loop      1      \ifnum decides a loop and co…  example.tex     @ example.tex:4:11
assumption   forced-page-breaks  1      the page fills or may fill h…  example.tex     @ example.tex:13:15
assumption   page-one-arm        1      an undecided choice while a …  latex.ltx       @ latex.ltx:20715:3
assumption   page-one-arm        1      an undecided choice while a …  latex.ltx       @ latex.ltx:20717:7
assumption   clock-assumed       1      the document is assumed to b…  expl3-code.tex  @ expl3-code.tex:8203:38
```

Two more mechanisms end what widening does not:

- A call seen twice with unknown arguments is summarized by its effect, and the third call applies the summary instead of running the body ([call summaries](domains.md#call-summaries)).
- Every step is charged to the source line being read. Past `limits.line_steps` the line's expansion is cut, its effect is over-approximated and reported, and reading goes on with the next line.

Every run therefore ends, whatever the document does. The run above reports `undecided-loop` on line 4 with the severity `imprecision`. The other rows are `assumption`s, about the page and the clock. They say where SaTeX had to choose.

### When the passes do not settle

The loop above settles because its test bounds the count. The second document `grow.tex` has no such bound: its loop goes on as long as a random test comes out true.

```tex
\documentclass{article}
\newcount\hits
\def\try{\ifnum\hits<0 \relax\fi \ifnum\pdfuniformdeviate 2>0
  \advance\hits1 \expandafter\try\fi}
\begin{document}
\try
Hits: \the\hits.
\end{document}
```

![A counter without an upper bound, pass by pass](img/how-grow.svg)

**The effect.** $`D_n`$ is the state at the start of pass $`n`$, and $`b`$ the body of the loop. The loop is done when $`D_{n+1} = D_n`$:

```math
D_{n+1} = \begin{cases} D_n \sqcup \mathbb{A}⟦b⟧(D_n) & \text{in the first passes} \\ D_n \mathbin{\nabla} \mathbb{A}⟦b⟧(D_n) & \text{after } \texttt{limits.widen\_after} \text{ passes that grew} \end{cases}
```

The widening $`\nabla`$ gives up a bound that still moves. A bound of a range that still moves becomes the largest or smallest number of its type. A set of meanings that still grows becomes the set of all meanings. That can happen only a few times per value, so the passes end. A loop that still grows after that is replaced by a summary of all it can do. In Lean: [`loopHead_sound`](../../semantics/lean/Satex/Soundness.lean#Satex.Soundness.loopHead_sound), [`widen_chain_changes_le_two`](../../semantics/lean/Satex/Soundness.lean#Satex.Soundness.widen_chain_changes_le_two).

**More:** [termination](domains.md#the-step-limit-of-a-line), [learned effects](domains.md#learned-effects).

## 8. Typesetting

<img src="img/how-stages.svg#s8" width="900" height="118" alt="Stage 8: typesetting">

A document can ask how large its text came out, and how far the page is filled. Packages do so all the time: a table measures its columns, a float looks for room on the page. So SaTeX sets boxes, breaks paragraphs and fills pages with TeX's own rules, as far as a later command can read the result. It draws nothing and writes no PDF.

This document measures a word and decides by its width:

```tex
\documentclass{article}
\newsavebox\word
\newdimen\size
\begin{document}
\sbox\word{Hello}\size=\wd\word
\ifdim\size>1cm wide\else narrow\fi
\end{document}
```

![The width of the box decides the test](img/how-size.svg)

```text
$ satex query typeset -f doc/src/wiki/how/size.tex
5:18  paragraph  ⟦Hello⟧narrow
7:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

`Hello` is narrower than 1cm, so the test is false and the run prints `narrow`. `⟦Hello⟧` is the text of the box. The document never places the box, so the text does not reach the page, but the test still reads its width.

- **Boxes.** Width, height and depth are intervals. Known material gives one number, an unknown character the range over all it may be.
- **Paragraphs.** The line breaker is TeX's, with the format's hyphenation patterns. Where an item is unknown, the paragraph has a range of line counts.
- **Pages.** The page builder collects lines, breaks the page and runs the document's output routine, which is macro code like any other. In the running example the stars of line 11 may or may not fill a line, and the result is a range of pages.

**The effect.** A character or box goes on the list being built, so only $`M`$ changes. Boxes side by side add their widths and take the larger height and depth, with unknown sizes as intervals. Let box $`i`$ have the width $`[w_i, w_i']`$, the height $`[h_i, h_i']`$ and the depth $`[d_i, d_i']`$. The two boxes side by side have:

```math
\begin{aligned} \text{width} &= [w_1 + w_2,\ w_1' + w_2'] \\ \text{height} &= [\max(h_1, h_2),\ \max(h_1', h_2')] \\ \text{depth} &= [\max(d_1, d_2),\ \max(d_1', d_2')] \end{aligned}
```

A `5pt` wide box beside one of `2pt` to `4pt` is `7pt` to `9pt` wide. The Lean model stops here: it has boxes as values ([`AVal.γ`](../../semantics/lean/Satex/Abstract.lean#Satex.Abstract.AVal.γ)), but no lists, lines or pages. The [domains page](domains.md#paragraphs-and-line-breaking) defines those.

**More:** [boxes](domains.md#boxes), [line breaking](domains.md#paragraphs-and-line-breaking), [modes and sizes](domains.md#modes-and-box-dimensions), [pages past a budget](domains.md#pages-past-a-budget), [`satex query typeset`](queries.md#typeset).

## 9. Files and repeated runs

<img src="img/how-stages.svg#s9" width="900" height="118" alt="Stage 9: files and repeated runs">

One run is not the whole program. `\label` writes the section's number to the `.aux` file, `\section` writes a line to the `.toc` file, and the next run reads them back for `\ref` and `\tableofcontents`. So LaTeX is run until these files stop changing. One such run is a **round**, and the rounds together are the **build**. The files a round writes and the next reads are the **auxiliary files**: `.aux`, `.toc`, `.bbl` and more.
SaTeX builds the same way. The files a round writes live in memory, and the first round of a new build starts without any. It never needs a file an engine wrote. Files an engine left on disk are read only with `load.build_files`.

Line 6 writes the label `sec:intro`. The next round reads it, so the first reference on line 12 is `1`. No line writes `sec:outro`, so the second one stays `??` in every round.

- **When another round runs.** Only if a changed line names something the last round read: a label, a citation or a macro. A line that only changes what the table of contents typesets needs no round.
- **Where it starts.** A new round resumes from the last state saved before the first read of a changed file. Where its state equals the last round's state again, it takes the rest of that round instead of running it (`cache.rejoin`).
- **When the rounds stop.** A file whose lines still change after `limits.build_widen_after` (3) rounds is read as the join of its texts, so the result covers each of the values it alternates between. Past `limits.build_runs` (5) rounds the build stops and reports the limit `build_runs`.

**The effect.** Let $`\mathcal{B}(\mathit{aux})`$ be the auxiliary files a round leaves when it finds the files $`\mathit{aux}`$, with $`\mathcal{B}`$ for **b**uild. SaTeX runs rounds until the files stay the same:

| Round | finds | leaves |
|---|---|---|
| 1 | nothing | `sec:intro` is 1 |
| 2 | `sec:intro` is 1 | `sec:intro` is 1 |

```math
\mathit{aux}_0 = \emptyset, \qquad \mathit{aux}_{n+1} = \mathcal{B}(\mathit{aux}_n), \qquad \text{done when } \mathit{aux}_{n+1} = \mathit{aux}_n
```

Round 2 changes nothing, so the build is done. This is a second fixpoint around the one of [stage 7](#7-loops-and-recursion): each round runs the whole document, and the loops inside it settle on their own. The Lean model covers one round, not the build.

**Where the rounds show.** A **finding** is what a lint rule reports at a place, with the severity error, warning or info. The findings, the trace and the queries all show the last round. A file an earlier round wrote is read as that round left it. With `-v`, `satex lint` prints one line per round (`build run 2 took …, changed: example.aux`), and `-vv` also prints the lines that changed. In the editor, the findings of a round that another round follows are shown as provisional until the last round replaces them (`lsp.provisional`). [`satex query files`](queries.md#files) lists the files a round read, the `.aux` among them.

**More:** [files written in the run](domains.md#files-written-in-the-run), [the build as a fixpoint](challenges.md#11-a-document-is-a-fixpoint-computation), [stepping through a run](queries.md#the-stepper).

## 10. The graph of definitions and uses

<img src="img/how-stages.svg#s10" width="900" height="118" alt="Stage 10: the record">

While it runs, SaTeX records which use read which definition and which test a definition stands under ([`src/analysis/graph.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/graph.rs)).
The graph describes what the run did, not the source text. Every edge is one the run took.

![Two definitions of one name, the test that decides and the use that reads both](img/how-parity.svg)

The test of line 8 decides which definition of `\parity` runs (dashed). The use on line 9 may read either one.

The same for the loop of line 4, with the count set on line 10:

![The count of the loop, its test and its change](img/how-count.svg)

The count the test reads is set on line 10 or by the `\advance` of an earlier pass. The test then decides whether another pass runs.

**The effect.** A use $`u`$ of $`x`$ gets an edge to each definition that can reach it. These are the ones $`E(x)`$ holds at that point, since a certain definition replaces the earlier ones and a join keeps both:

```math
\mathbb{A}⟦u⟧(D) = D \text{ with }\; G := G \oplus_C u, \quad u \xrightarrow{\text{reads}} d \text{ for each } d \in E(x)
```

The pictures draw the edges in the direction of time, from the definition to its use. A [slice](queries.md#slice) of a name is everything one reaches from it over these edges. The graph is not part of the Lean model.

**More:** [dependencies](queries.md#dependencies), [several definitions of one name](queries.md#several-definitions), `satex query dependency-graph --format dot -f doc/src/wiki/how/example.tex` for the whole graph.

## 11. Results read off the run

<img src="img/how-stages.svg#s11" width="900" height="118" alt="Stage 11: what reads the record">

Nothing below runs the document again. Each is a view of the facts and the graph one run left.

| Reader | What it says about the example |
|---|---|
| lint | `12:25: warning undefined-reference` |
| query | at 9:1 in scope: `macro \parity` |
| editor | the same over the language server, with the type of each argument |
| PDF side | page 1–2 |

```text
$ satex lint --format compact -f doc/src/wiki/how/example.tex
example.tex:4:27: info primitive-tex-command `\advance` is plain TeX, and LaTeX has its own interface for this
example.tex:12:4: warning missing-nonbreaking-space missing tie before the reference: an ordinary space lets the line break there
example.tex:12:5: info bare-reference `\ref{sec:intro}` sets only the number of a section, not what it numbers
example.tex:12:24: warning missing-nonbreaking-space missing tie before the reference: an ordinary space lets the line break there
example.tex:12:25: warning undefined-reference the run defines no label `sec:outro`
```

**When a finding is certain.** Each rule has a severity of its own. An error stays an error only if it holds on every path. `undefined-reference` is a warning by itself, since TeX only warns there too. On line 12 `sec:outro` has no label on any path, so this warning is certain.

- **Lints** are rules over the facts ([lint rules](lints.md)). A finding on an undecided path or after an assumption carries a note and is a warning, not an error. A finding after a [gap](queries.md#gaps), a place where SaTeX lost a value, is info ([when a finding is certain](domains.md#when-a-finding-is-certain)).
- **Queries** print the facts as records ([queries](queries.md)). A **diagnostic** is a row of [`satex query diagnostics`](queries.md#diagnostics): an engine message, or a place where SaTeX approximated or assumed.
- **Editor features** are the language server, a front end to the lints and queries ([language server](lsp.md)). Its offers at a place follow the type the run gave the text there ([editor plugins](type-plugins.md)).
- **The PDF side.** SaTeX computes the text a document typesets and a range for its pages. It writes no PDF. `satex compile` builds with the installed engine and explains the log by what the run found ([command line](cli.md)).

## 12. Caches and the run after an edit

<img src="img/how-stages.svg#s12" width="900" height="118" alt="Stage 12: kept effects">

Running the kernel and the packages costs time, and an editor asks again after every key. So SaTeX keeps what a run did in a **cache** on disk and runs again only what an edit can change. The answer is always the one a full run gives.

### The caches at a glance

![The caches, what each one is keyed on, when it is stale and how a run uses it](img/how-caches.svg)

Think of a cache as a note that says "when you see this, the answer is that". The **key** is the "this". A cache file is keyed on the SaTeX build, the analysis settings and the ambient environment, which is the installation, the clock and the job name. Inside it, each cache adds what its own answer depends on.

| Cache | Holds | Used as |
|---|---|---|
| kernel format | the state after `latex.ltx` | the start of every run |
| exports index | what installed packages define and load | a proposal for `load.expect`, which the run confirms and never trusts |
| package segments | the effect of a stretch of a package, with every value it read | **replayed** where all of it still holds |
| saved states | the state at a line of the document | the run after an edit is **resumed** from one, if the text before the line, the settings, the setup (project files, magic comments, kernel, format line) and the files read all match |
| document run | the whole analysis | **served** without executing anything |

A cache never decides alone. A package segment replays only if each value it read is still the same. A saved state is used only if the text before it is the same. A document run is served only if the text, the settings, the trees and every file it read or looked for are the same. Where a key does not match, the file is read again and the new result is stored, so the answer is the one a full run gives. [Configuration](configuration.md#format-and-package-caches) lists the settings.

### The first run

The kernel is read once per installation and engine. Each class and package is read once and cached in segments. The document itself runs, and saves its state from time to time. Such a copy of the state at a line is a **saved state**. A later round or the run after an edit resumes from it (`limits.checkpoint…`).

A package does not always do the same: what it finds already loaded changes it. So a segment is cached with everything it read, and replayed only where all of that still holds ([`src/analysis/machine/package_cache.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/machine/package_cache.rs)).

### The run after an edit

![An edit in line 5, the saved state before it, and the state that meets the last run](img/how-edit.svg)

The example is `edit.tex`. It has three pages, and the edit changes `World` on line 5:

```tex
\documentclass{article}
\newcommand\greet[1]{Hello, #1!}
\begin{document}
\section{First}
\greet{World}
\newpage
\section{Second}
This page stays.
\newpage
\section{Third}
So does this one.
\end{document}
```

| Part | What happens | Why |
|---|---|---|
| kernel, class, lines 1 to 3 | not run | a saved state behind line 3 holds all they did |
| lines 4 to 6 | run again | they stand after the last state saved before the edit that can still be used |
| behind line 6 | the two states are compared | the page was shipped there, and the edited text with it |
| lines 7 to 12 | not run | the state is the same, and so is the text still to read |

The comparison takes in the store, the groups, the tests, the lists being typeset and all the run remembers of places in the edited lines ([`src/analysis/machine/checkpoint.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/machine/checkpoint.rs), `Machine::differs_from`).
If one name differs, the rest is still reused as long as the last run never used that name after this point.

**Why this is safe.** The state holds the input still to read, so the rest of a run depends on its state alone. Write $`\mathbb{A}^{*}(D)`$ for the rest of the run from $`D`$. If the new run reaches a state the old run had, the old results from there on hold:

```math
D_{\mathrm{new}} = D_{\mathrm{old}} \implies \mathbb{A}^{*}(D_{\mathrm{new}}) = \mathbb{A}^{*}(D_{\mathrm{old}})
```

How soon the states are equal depends on the edit. A changed word changes the state only up to the end of its paragraph or page. After that the states are equal again. A new `\newcommand` stays in the store: the rest is still reused if it never used that name. A new `\label` changes what later labels are counted from, so the run goes on to the end.

`satex cache` prints what the caches hold.

- **Nothing changed.** An unchanged document under unchanged settings and files is answered from its stored run and executes nothing ([`src/caches/document.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/caches/document.rs)).
- **Repeated rounds.** A round of the build resumes before the first read of a changed file and meets the last round's state again in the same way ([stage 9](#9-files-and-repeated-runs)). After an edit, the first round starts from the files the last build left, not from none.
- **In the editor.** The language server and `satex lint --watch` keep the last run at hand ([language server](lsp.md)).

**More:** [after an edit, step by step](domains.md#after-an-edit), [package caches](domains.md#package-caches), [what invalidates a cache](../../SEMANTICS.md#15-caches), [`src/analysis/machine/checkpoint.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/machine/checkpoint.rs).
