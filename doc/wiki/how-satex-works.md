<!-- generated from doc/src/wiki/how-satex-works.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# How SaTeX works

![SaTeX runs the example line by line](img/how-run.svg)

SaTeX runs a document the way TeX does, but on values that may be unknown. The film runs this page's example, ten lines long, one step per frame. The chips on top are the stages at work. The right column is the state, the middle the input with its file and line, the bottom which use read which definition. On the site, hover any part to see what it is, and links such as [step 10](#run-10) jump to a frame.

A **run** reads the document once, from its first line to its end. It leaves a **record**: which use read which definition, and the facts, such as labels, typeset text and errors. Lints, queries and the editor read their answers from that record. [Why TeX is hard to analyze](challenges.md) says why it takes a run, and the [comparison page](other-tools.md) what other tools do.

## The whole run

![The architecture of SaTeX, from the files on disk to the editor](img/how-arch.svg)

Each step reads the next characters, makes tokens, expands macros, executes commands and typesets. All of it reads and changes the **state** of the path. Where a test cannot be decided, the path is copied, and copies are joined again later. Every step adds to the record. Each box links to its section below.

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

A module may use modules of its own layer or below, never above. So the analysis never knows a lint rule, and a lint rule never knows the editor. Conventions and assumptions are named in `analysis`, so a rule or an editor feature can say where SaTeX had to choose. The test [`tests/it/layering.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/tests/it/layering.rs) enforces the order.

## The state of a path

A TeX run has one state at each point. SaTeX may follow several **paths**, one per way an undecided test can go ([stage 5](#5-both-arms-of-an-undecided-conditional)). Each path has a state $`D = \langle I, S, G, C, M \rangle`$, named by first letters. All paths add to one record $`\langle U, F \rangle`$, which only grows.

| Part | Holds | After line 7 of the example |
|---|---|---|
| $`I`$ [input](#1-characters-and-category-codes) | the tokens and characters still to read, and where they come from | line 8 and the rest of the file |
| $`S`$ [store](#4-commands-that-change-state) | for each name its possible meanings, for each register its value, for each character its code | `\parity` is `odd` or `even`, `\stars` is 0..3 |
| $`G`$ [groups](#groups) | the open groups, each with the old values its end puts back | the group of `document` |
| $`C`$ [conditionals](#5-both-arms-of-an-undecided-conditional) | the open conditionals, and the undecided tests this path stands under | none: both arms of line 6 are joined |
| $`M`$ [mode](#8-typesetting) | the mode, and the boxes, lines and page being built | vertical mode: the paragraph starts on line 8 |
| $`U`$ [uses](#10-the-graph-of-definitions-and-uses) | which use read which definition, and which test decided it | the uses of `\section` and `\label`, none yet of `\parity` |
| $`F`$ [facts](#11-results-read-off-the-run) | calls, labels, files, typeset text, errors | the label `sec:intro` |

Where a value is unknown, the state holds all values it can have: an interval, a set, a text with gaps. So one $`D`$ describes many real states. $`\gamma(D)`$ is the set of real TeX states $`D`$ describes.

$`\mathbb{T}⟦c⟧(\sigma)`$ is what TeX does with the command $`c`$ in a real state $`\sigma`$, and $`\mathbb{A}⟦c⟧(D)`$ what SaTeX does with it. SaTeX is **sound** if it covers all that TeX can do:

```math
\sigma \in \gamma(D) \quad\Longrightarrow\quad \mathbb{T}⟦c⟧(\sigma) \in \gamma\bigl(\mathbb{A}⟦c⟧(D)\bigr)
```

For `\stars` on line 7 this says: whichever of 0, 1, 2, 3 the engine draws, it lies in 0..3.
The Lean model proves this for the commands listed in [PROOF-STATUS](../../semantics/PROOF-STATUS.md) ([`step_covered`](../../semantics/lean/Satex/Global.lean#Satex.Soundness.step_covered), [`AState.γ`](../../semantics/lean/Satex/Abstract.lean#Satex.Abstract.AState.γ)). It names the parts as TeX's code does: `input` is $`I`$, `eqtb` is $`S`$, `save` is $`G`$, `cond` is $`C`$ and `modes` is $`M`$. The proof is about the model of SaTeX, not the Rust code ([the Lean model](formal-semantics.md)).

## Modeling a command's effect

Each stage below gives $`\mathbb{A}`$ for its commands, and names only the parts that change. The notation:

| Notation | Meaning |
|---|---|
| $`D[S := \dots]`$ | $`D`$ with another store, the rest as before |
| $`t \cdot I`$ | input that starts with $`t`$ |
| $`S[x \mapsto v]`$ | the store with $`x`$ set to $`v`$ |
| $`U \oplus_C v`$ | the uses with the vertex $`v`$ added, and an edge `control-dependency` from $`v`$ to each test in $`C`$ |
| $`u \to d`$ | an edge: $`u`$ depends on $`d`$. The pictures draw it the other way, from the definition to its use |
| $`D_1 \sqcup D_2`$ | the join: one state that describes all that $`D_1`$ and $`D_2`$ describe |
| $`D_1 \mathbin{\nabla} D_2`$ | the widening: a join that gives up a bound that still moves, so a loop ends |

An **effect** $`e = \langle R, \Delta, \Gamma \rangle`$ is what a command or a package did: $`R`$ the names it **r**ead with their values, $`\Delta`$ the **d**ifference it made to the store, and $`\Gamma`$ what it added to the record. SaTeX gets an effect in one of three ways:

| | When | Result |
|---|---|---|
| **run it** | always possible | the command's own code is executed |
| **replay it** | the same code ran before, and every name it read holds what it held then | the same as a run, only faster ([kept effects](domains.md#kept-effects), [package caches](domains.md#package-caches)) |
| **summarize it** | a loop or call on unknown values does not end by itself | covers every run, less precise, and reported ([call summaries](domains.md#call-summaries), [learned effects](domains.md#learned-effects)) |

A replay applies $`\Delta`$ and moves $`\Gamma`$ to the place of the new call:

```math
\mathbb{A}⟦c⟧(D) = D\,[\,S := S[\Delta],\; U := U \cup \Gamma_{\text{moved}}\,] \qquad \text{if } S \text{ agrees with } R
```

## Where its knowledge comes from

SaTeX has no list of what LaTeX commands do. It knows TeX's primitives, and learns everything else by running or reading what is installed.

| Source | What it tells | Used by |
|---|---|---|
| [the primitives](primitive-coverage.md), [`src/engine`](https://github.com/EagleoutIce/satex-analyzer/tree/main/src/engine) | what TeX's own commands do, after [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web) and the engines' manuals | every stage |
| the LaTeX kernel, classes and packages | what all other commands do: their code is run | stages [3](#3-macro-expansion) and [4](#4-commands-that-change-state) |
| font metrics (`.tfm`, OpenType) and `\patterns` | the size of each character, where a word may break | stage [8](#8-typesetting) |
| the file database of the TeX installation | where a file is, which package it belongs to | `\input`, links to CTAN |
| the text of all installed packages | which package defines a name | the fix that adds a `\usepackage` |
| manuals and commented sources (`.dtx`) | what a command is for, and the page that documents it | hover, [`satex query explain`](queries.md#explain) |
| the `.bib` files of the project | keys and fields | citation lints and completion |

Only the primitives, the installed code, the fonts and the file database decide which path the run takes. The rest explains or suggests.

### Documented sources

A `.dtx` holds the package and its manual in one file. SaTeX reads it twice.

![A .dtx read as written, and the files docstrip makes of it](img/how-products.svg)

The **documentation run** reads the `.dtx` as `latex` typesets its manual. The **batch run** runs the real `docstrip.tex`, with the `.ins` files as batch programs. Each file it writes is a **product**. Every line of a product keeps the `.dtx` line it came from, so a finding in `my.sty` appears on a line of `my.dtx`. A product that is a package, a class or a document is run and linted apart ([`src/project/literate.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/project/literate.rs), [`lint_products`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/linter/mod.rs), [docstrip in the domains page](domains.md)).

## 1. Characters and category codes

**Why it is hard.** TeX has no fixed syntax. Each character has a category code that says what it is: an escape character, a brace, a letter. A document can change the codes while it runs, so the same text reads differently further on ([the syntax is not fixed](challenges.md#1-the-syntax-is-not-fixed)).

**What SaTeX does.** It does not parse the file first. It reads characters with the codes in force at that moment, the way TeX's mouth reads them ([`src/analysis/machine/mouth.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/machine/mouth.rs)). [Step 1](#run-1) shows line 1 as tokens, each with its code under it.

Reading the character $`c`$ at the front of the input $`I = c \cdot I'`$ gives the token $`(c, \mathrm{code}_S(c))`$ and the state $`D[I := I']`$. After `` \catcode`\$=0 `` the same text reads as other tokens, because $`S`$ differs. In Lean: [`LineTok`](../../semantics/lean/Satex/Concrete.lean#Satex.Concrete.LineTok), [`alineTok_sound`](../../semantics/lean/Satex/Mouth.lean#Satex.Soundness.alineTok_sound).

**More:** [tokenizing](../../SEMANTICS.md#2-category-codes), [category codes as a domain](domains.md#category-codes).

## 2. Tokens

A token is a control sequence or a character with its code. The rest of the run works with tokens. Only `\input` and `\scantokens` read characters again, and they do so through the mouth as well.
A token remembers where it was read, so every later result can name its file, line and column. Each step of the film shows that place.

## 3. Macro expansion

**Why it is hard.** Most of LaTeX is macros, and packages are programs that define more of them ([packages are interpreters](challenges.md#5-packages-are-interpreters)). What a call means depends on the definition in force when it runs, not on where it stands ([code is data](challenges.md#2-code-is-data)).

**What SaTeX does.** A call is replaced by the macro's body, with the arguments put in ([SEMANTICS § 8](../../SEMANTICS.md#8-the-gullet)). The body goes in front of the rest of the input. SaTeX runs the real code of the kernel, the class and the packages: [step 2](#run-2) runs `article.cls`, and "Step inside" in the film shows its first steps.

```text
$ satex trace --format compact -f doc/src/wiki/how/example.tex
l.2 \newcount ⇒ \e@alloc \count \countdef {\count 10}\in… (defines \stars)
l.5 \section ⇒ \@startsection {section}{1}{\z@ }{-3.5ex… (defines \if@afterindent \reserved@d \reserved@a … 103 more)
l.5 \label ⇒ \@bsphack \begingroup \UseHookWithArgume… (defines \thepage \protect \reserved@a)
l.6 \ifodd\pdfuniformdeviate ⇒ undecided
l.8 \parity ⇒ even
l.8 \parity ⇒ odd
l.8 \rate ⇒ \ifnum \stars >0 *\advance \stars -1 \ex…
… 3 more
```

A call $`v`$ of $`x`$ with the arguments $`\bar t`$, where $`S(x)`$ is a macro with the body $`b`$ defined at $`d`$:

```math
\mathbb{A}⟦x\,\bar t\,⟧(D) = D \text{ with } \begin{cases} I := b[\bar t / \#] \cdot I \\ U := U \oplus_C v, \quad v \xrightarrow{\text{expands}} d, \quad v \xrightarrow{\text{argument}} \bar t \end{cases}
```

For line 5, $`x`$ is `\section` and $`\bar t`$ is `Intro`. If $`x`$ has several meanings, each gives a path of its own. In Lean: [`Expand`](../../semantics/lean/Satex/Concrete.lean#Satex.Concrete.Expand), [`MatchParams`](../../semantics/lean/Satex/Concrete.lean#Satex.Concrete.MatchParams).

**More:** [the gullet](../../SEMANTICS.md#8-the-gullet), [tracing a run](queries.md#trace), [stubs for a macro you want to model](../../SEMANTICS.md#16-stubs).

## 4. Commands that change state

**Why it is hard.** All state is global and untyped: any command may change any register or meaning, and a package may redefine what an earlier one set up ([global, untyped state](challenges.md#8-global-untyped-state)).

**What SaTeX does.** A token that does not expand is executed: it assigns a register, defines a macro, opens a group, adds text to the paragraph ([SEMANTICS § 10](../../SEMANTICS.md#10-grouping-and-the-save-stack), [§ 11](../../SEMANTICS.md#11-base-types)). [Step 4](#run-4) stores `\rate`.

A definition $`d`$ of $`x`$ with the body $`b`$:

```math
\mathbb{A}⟦\texttt{\textbackslash def}\,x\{b\}⟧(D) = D \text{ with } \begin{cases} S := S[x \mapsto b] \\ G := G \text{ with the old } S(x) \text{ saved in the innermost group} & \text{if the definition is local} \\ U := U \oplus_C d, \quad d \xrightarrow{\text{side-effect-on-call}} v & \text{if a call } v \text{ made it} \end{cases}
```

In Lean: [`AState.assign`](../../semantics/lean/Satex/Abstract.lean#Satex.Abstract.AState.assign).

### Groups

`\begin{document}` opens a group in [step 5](#run-5), and `\end{document}` closes it in [step 20](#run-20). A local assignment inside a group saves the old value, and the end of the group puts it back. So $`G`$ holds, for each open group, the values its end restores.

**More:** [what a name or register holds](domains.md#values), [which primitives are followed exactly](primitive-coverage.md).

## 5. Both arms of an undecided conditional

**Why it is hard.** A TeX run takes one **arm** of each test. An analysis must answer for every run, also for tests on values it does not know ([unknown inputs everywhere](challenges.md#6-unknown-inputs-everywhere)).

**What SaTeX does.** Line 6 tests a random number. SaTeX takes both arms, each on a path of its own ([step 7](#run-7) to [step 9](#run-9)). The start of the second path is a **fork** (`limits.site_forks`, [`src/analysis/machine/explore.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/machine/explore.rs)). At `\fi` the paths **join** into one state ([step 10](#run-10)). A value both arms left alike stays exact. A value they left different becomes a set: `\parity` is `odd` or `even`.

```text
$ satex query typeset -f doc/src/wiki/how/example.tex
5:16  paragraph  1 Intro
8:2  paragraph  The draw is {even|odd}: {*…|}See 1 and ??.
10:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

`{even|odd}` is a choice, `{*…|}` is any number of stars or none, and `??` is the reference with no label, as TeX prints it. The [notation table](challenges.md) lists every mark.

An undecided test $`t`$ gives one state per arm. Each stands under $`t`$, so all it defines depends on $`t`$:

```math
\mathbb{A}⟦t⟧(D) = \{\, D\,[C := C \cdot t],\; D\,[C := C \cdot \neg t] \,\}
```

Where both have the same input left, the same groups and the same conditionals, they join. The store keeps for each name what either had:

```math
\mathbb{A}⟦\texttt{\textbackslash fi}⟧ = D_{\text{true}} \sqcup D_{\text{false}} \qquad \text{with } S(x) = S_{\text{true}}(x) \cup S_{\text{false}}(x), \quad C \text{ without } t
```

In Lean: [`branch_sound`](../../semantics/lean/Satex/Soundness.lean#Satex.Soundness.branch_sound), [`astate_join_sound`](../../semantics/lean/Satex/Soundness.lean#Satex.Soundness.astate_join_sound).

**More:** [the join](domains.md#the-join-in-general), [joins at `\fi`](domains.md#joins-at-fi), [names with several meanings](domains.md#meaning-sets), [where SaTeX is not exact](../../SEMANTICS.md#14-where-satex-is-not-exact).

## 6. Unknown values

**Why it is hard.** Random numbers, the date, the job name and files that may be missing are not in the document. Treated as "anything", one of them makes every later test undecided.

**What SaTeX does.** An unknown value keeps a type and a range. Line 7 stores a number from 0 to 3 in `\stars` ([step 11](#run-11)). A test on it is decided where the range allows. An arm that is taken narrows the range: in the true arm of `\stars>0` it is 1..3 ([step 15](#run-15)).

| `\stars` before | test | true arm | false arm |
|---|---|---|---|
| 0..3 | `\stars>0` undecided | 1..3 | 0 |
| 1..3 | `\stars>0` decided | 1..3 | does not run |
| 0 | `\stars>0` decided | does not run | 0 |

Numbers are intervals or small sets, text is a class of characters, a name may have several meanings. The [domains page](domains.md) defines each and its join. In Lean: [`Itv.compare`](../../semantics/lean/Satex/Abstract.lean#Satex.Abstract.Itv.compare), [`narrow_sound`](../../semantics/lean/Satex/Soundness.lean#Satex.Soundness.narrow_sound).

**More:** [unknown text](domains.md#unknown-text), [argument types](domains.md#argument-types), [where precision is lost](domains.md#where-precision-is-lost).

## 7. Loops and recursion

**Why it is hard.** TeX loops by recursion, and nothing in the syntax bounds it ([termination is not structural](challenges.md#7-termination-is-not-structural)). With an unknown count, following every pass would never end.

**What SaTeX does.** `\rate` calls itself while `\stars` is positive ([step 13](#run-13) to [step 17](#run-17)). SaTeX follows a loop for a few passes and joins them. The loop ends when a pass adds nothing new. The result covers every number of passes, and the run reports the place:

```text
$ satex query diagnostics -f doc/src/wiki/how/example.tex
severity     code            count  message                            file            
imprecision  undecided-loop  2      \ifnum decides a loop and could …  example.tex     @ example.tex:3:11
imprecision  undecided-loop  1      \ifnum decides a loop and could …  example.tex     @ example.tex:3:11
assumption   page-one-arm    1      an undecided choice while a page…  latex.ltx       @ latex.ltx:20715:3
assumption   page-one-arm    1      an undecided choice while a page…  latex.ltx       @ latex.ltx:20717:7
assumption   clock-assumed   1      the document is assumed to be co…  expl3-code.tex  @ expl3-code.tex:8203:38
```

`undecided-loop` on line 3 says the result is wider than a real run. The `assumption` rows say where SaTeX had to choose, about the page and the clock.

### A loop without a bound

`grow.tex` adds one as long as a random test comes out true. Its count has no upper bound, so every pass makes the range wider.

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

After `limits.widen_after` passes that grew, a bound that still moves is given up: the upper end becomes TeX's largest count. That can happen only a few times per value, so the passes end. $`D_n`$ is the state at the start of pass $`n`$, and $`b`$ the body:

```math
D_{n+1} = \begin{cases} D_n \sqcup \mathbb{A}⟦b⟧(D_n) & \text{in the first passes} \\ D_n \mathbin{\nabla} \mathbb{A}⟦b⟧(D_n) & \text{after } \texttt{limits.widen\_after} \text{ passes that grew} \end{cases}
```

Two more limits end what widening does not. A call seen twice with unknown arguments is summarized by its effect ([call summaries](domains.md#call-summaries)). And every step is charged to the source line being read: past `limits.line_steps` the line's effect is over-approximated, reported, and reading goes on. So every run ends. In Lean: [`loopHead_sound`](../../semantics/lean/Satex/Soundness.lean#Satex.Soundness.loopHead_sound), [`widen_chain_changes_le_two`](../../semantics/lean/Satex/Soundness.lean#Satex.Soundness.widen_chain_changes_le_two).

**More:** [the step limit of a line](domains.md#the-step-limit-of-a-line), [learned effects](domains.md#learned-effects).

## 8. Typesetting

**Why it is hard.** A document can ask how wide its text came out and how full the page is. Packages do so all the time: a table measures its columns, a float looks for room. So typesetting decides tests, and the analysis cannot leave it out ([typesetting feeds back into control flow](challenges.md#4-typesetting-feeds-back-into-control-flow)).

**What SaTeX does.** It sets boxes, breaks paragraphs and fills pages with TeX's rules, as far as a later command reads the result. It draws nothing and writes no PDF. This document measures a word and decides by its width:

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

`Hello` is narrower than 1cm, so the test is false and the run prints `narrow`.

- **Boxes.** Width, height and depth are intervals. Known material gives one number, an unknown character the range over all it may be.
- **Paragraphs.** The line breaker is TeX's, with the format's hyphenation patterns. Where an item is unknown, the paragraph has a range of line counts.
- **Pages.** The page builder collects lines, breaks the page and runs the output routine, which is macro code like any other.

A box goes on the list being built, so only $`M`$ changes. Boxes side by side add their widths and take the larger height and depth. A `5pt` wide box beside one of `2pt` to `4pt` is `7pt` to `9pt` wide:

```math
\text{width} = [w_1 + w_2,\ w_1' + w_2'], \qquad \text{height} = [\max(h_1, h_2),\ \max(h_1', h_2')]
```

The Lean model has boxes as values ([`AVal.γ`](../../semantics/lean/Satex/Abstract.lean#Satex.Abstract.AVal.γ)), but no lists, lines or pages.

**More:** [boxes](domains.md#boxes), [line breaking](domains.md#paragraphs-and-line-breaking), [modes and sizes](domains.md#modes-and-box-dimensions), [pages past a budget](domains.md#pages-past-a-budget), [`satex query typeset`](queries.md#typeset).

## 9. Files and repeated runs

**Why it is hard.** One run is not the whole program. `\label` writes the section's number to the `.aux` file, and the next run reads it back for `\ref`. LaTeX is run until these files stop changing ([a document is a fixpoint computation](challenges.md#11-a-document-is-a-fixpoint-computation)).

**What SaTeX does.** It builds the same way. One run is a **round**, and the rounds together are the **build**. The files a round writes live in memory, and the first round starts without any. It never needs a file an engine wrote. Files an engine left on disk are read only with `load.build_files`.

Line 5 writes the label `sec:intro`. The next round reads it, so the first reference on line 9 is `1` ([step 18](#run-18)). No line writes `sec:outro`, so the second stays `??` in every round ([step 19](#run-19)).

| Round | finds | leaves |
|---|---|---|
| 1 | nothing | `sec:intro` is 1 |
| 2 | `sec:intro` is 1 | `sec:intro` is 1 |

Round 2 changes nothing, so the build is done. With $`\mathcal{B}`$ for one round of the **b**uild:

```math
\mathit{aux}_0 = \emptyset, \qquad \mathit{aux}_{n+1} = \mathcal{B}(\mathit{aux}_n), \qquad \text{done when } \mathit{aux}_{n+1} = \mathit{aux}_n
```

- **When another round runs.** Only if a changed line names something the last round read: a label, a citation or a macro.
- **Where it starts.** A new round resumes from the last state saved before the first read of a changed file. Where its state equals the last round's again, it takes the rest of that round (`cache.rejoin`).
- **When the rounds stop.** A file whose lines still change after `limits.build_widen_after` (3) rounds is read as the join of its texts. Past `limits.build_runs` (5) rounds the build stops and reports `build_runs`.

The findings, the trace and the queries show the last round. `satex lint -v` prints one line per round. In the editor, findings of a round that another follows show as provisional (`lsp.provisional`). The Lean model covers one round, not the build.

**More:** [files written in the run](domains.md#files-written-in-the-run), [`satex query files`](queries.md#files), [stepping through a run](queries.md#the-stepper).

## 10. The graph of definitions and uses

While it runs, SaTeX records which use read which definition and which test a definition stands under ([`src/analysis/graph.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/graph.rs)). The bottom of the film draws it. In [step 12](#run-12) the use of `\parity` on line 8 reads both definitions of line 6, and the test decides which one runs (dashed). In [step 14](#run-14) the test of the loop reads the count set on line 7, and in [step 16](#run-16) also the one `\advance` left.

Every edge is one the run took, not one the source text suggests. A use $`u`$ of $`x`$ gets an edge to each definition $`S(x)`$ holds at that point:

```math
\mathbb{A}⟦u⟧(D) = D \text{ with }\; U := U \oplus_C u, \quad u \xrightarrow{\text{reads}} d \text{ for each } d \in S(x)
```

A [slice](queries.md#slice) of a name is everything one reaches from it over these edges. The graph is not part of the Lean model.

**More:** [dependencies](queries.md#dependencies), [several definitions of one name](queries.md#several-definitions), `satex query dependency-graph --format dot -f doc/src/wiki/how/example.tex` for the whole graph.

## 11. Results read off the run

Nothing here runs the document again. Each reader is a view of the record one run left.

```text
$ satex lint --format compact -f doc/src/wiki/how/example.tex
example.tex:3:27: info primitive-tex-command `\advance` is plain TeX, and LaTeX has its own interface for this
example.tex:9:4: warning missing-nonbreaking-space missing tie before the reference: an ordinary space lets the line break there
example.tex:9:5: info bare-reference `\ref{sec:intro}` sets only the number of a section, not what it numbers
example.tex:9:24: warning missing-nonbreaking-space missing tie before the reference: an ordinary space lets the line break there
example.tex:9:25: warning undefined-reference the run defines no label `sec:outro`
```

- **Lints** are rules over the facts ([lint rules](lints.md)). Each rule has a severity. An error stays an error only if it holds on every path. A finding on an undecided path or after an assumption is a warning. A finding after a [gap](queries.md#gaps), where SaTeX lost a value, is info ([when a finding is certain](domains.md#when-a-finding-is-certain)). On line 9 `sec:outro` has no label on any path, so this warning is certain.
- **Queries** print the facts as records ([queries](queries.md)). A **diagnostic** is an engine message, or a place where SaTeX approximated or assumed.
- **Editor features** are the language server, a front end to the lints and queries ([language server](lsp.md)). What it offers at a place follows the type the run gave the text there ([editor plugins](type-plugins.md)).
- **The PDF side.** SaTeX computes the text a document typesets and a range for its pages. `satex compile` builds with the installed engine and explains the log by what the run found ([command line](cli.md)).

## 12. Caches and the run after an edit

Running the kernel and the packages costs time, and an editor asks again after every key. So SaTeX keeps what a run did in a **cache** on disk and runs again only what an edit can change. The answer is always the one a full run gives.

![The caches, what each one is keyed on, when it is stale and how a run uses it](img/how-caches.svg)

A cache is a note that says "when you see this, the answer is that". The **key** is the "this". Every cache file is keyed on the SaTeX build, the analysis settings and the installation, the clock and the job name. Each cache adds what its own answer depends on.

| Cache | Holds | Used as |
|---|---|---|
| kernel format | the state after `latex.ltx` | the start of every run |
| exports index | what installed packages define and load | a proposal for `load.expect`, which the run confirms |
| package segments | the effect of a stretch of a package, with every value it read | **replayed** where all of it still holds |
| saved states | the state at a line of the document | the run after an edit is **resumed** from one, if the text before the line, the settings, the setup and the files read all match |
| document run | the whole analysis | **served** without executing anything |

Where a key does not match, the file is read again and the new result is stored. [Configuration](configuration.md#format-and-package-caches) lists the settings. A package does not always do the same: what it finds loaded changes it. So a segment is cached with everything it read ([`package_cache.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/machine/package_cache.rs)).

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
| lines 4 to 6 | run again | they stand after the last usable state saved before the edit |
| behind line 6 | the two states are compared | the page was shipped there, and the edited text with it |
| lines 7 to 12 | not run | the state is the same, and so is the text still to read |

The comparison takes in the store, the groups, the tests, the lists being typeset and what the run remembers of places in the edited lines ([`checkpoint.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/machine/checkpoint.rs), `Machine::differs_from`). If one name differs, the rest is still reused as long as the last run never used that name after this point.

**Why this is safe.** The state holds the input still to read, so the rest of a run depends on its state alone. Write $`\mathbb{A}^{*}(D)`$ for the rest of the run from $`D`$:

```math
D_{\mathrm{new}} = D_{\mathrm{old}} \implies \mathbb{A}^{*}(D_{\mathrm{new}}) = \mathbb{A}^{*}(D_{\mathrm{old}})
```

A changed word changes the state only up to the end of its paragraph or page. A new `\label` changes what later labels are counted from, so the run goes on to the end. An unchanged document is answered from its stored run ([`src/caches/document.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/caches/document.rs)). `satex cache` prints what the caches hold.

**More:** [after an edit, step by step](domains.md#after-an-edit), [package caches](domains.md#package-caches), [what invalidates a cache](../../SEMANTICS.md#15-caches).
