<!-- generated from doc/src/wiki/how-satex-works.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# How SaTeX works

SaTeX runs a document the way TeX does, but on values that may be unknown, and keeps a record of what happened.
Every finding, query answer and editor feature is read from that record.
[Why TeX is hard to analyze](challenges.md) says why it takes a run, and the [comparison page](other-tools.md) what other tools do.

## The running example

![SaTeX reads the example line by line](img/how-run.svg)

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

## What SaTeX knows at a point

At each point of the run a path has a state $`D = \langle W, E, S, C, M \rangle`$. All paths share one record $`\langle G, F \rangle`$, which only grows.

| Part | Holds | In the example, after line 10 |
|---|---|---|
| $`W`$ input | the tokens and characters still to read | line 11 and the rest of the file |
| $`E`$ store | for each name its possible meanings, for each register its value, for each character its code | `\parity` is `odd` or `even`, `\stars` is 0..3 |
| $`S`$ groups | the open groups, each with the old values its end puts back | the group of `document` |
| $`C`$ control | the open conditionals, and the undecided tests this path stands under | empty: both arms of line 8 have been joined |
| $`M`$ mode | the mode, and the boxes, lines and page being built | a paragraph with `The draw is …` |
| $`G`$ graph | which use read which definition, which test decided it | `\parity` on line 9 reads both definitions of line 8 |
| $`F`$ facts | calls, labels, files, typeset text, errors | the label `sec:intro` |

Where a value is unknown, the state holds a description of all values it can have: an interval, a set, a text with gaps. $`\gamma(D)`$ is the set of real TeX states that $`D`$ describes.
The analysis is **sound** if every step a real run can make is covered by a step of SaTeX:

```math
\sigma \in \gamma(D) \;\text{ and }\; \sigma \to \sigma' \quad\text{imply}\quad \sigma' \in \gamma(D') \;\text{ for some }\; D' \in \mathrm{step}(D)
```

For `\stars` on line 10 this says: whichever of 0, 1, 2, 3 the engine draws, it lies in 0..3.
A part of TeX's commands has this proven in Lean, for a model of SaTeX not for the Rust code ([`step_covered`](../../semantics/lean/Satex/Global.lean#Satex.Soundness.step_covered), [`AState.γ`](../../semantics/lean/Satex/Abstract.lean#Satex.Abstract.AState.γ)). [The Lean model](formal-semantics.md) says which part.

## How a command takes effect

Each stage gives the effect of its commands as a small definition. It lists only the parts of $`D`$ and of the record that change. The notation:

| Notation | Meaning |
|---|---|
| $`t \cdot W`$ | input that starts with $`t`$ |
| $`E[x \mapsto v]`$ | the store with $`x`$ set to $`v`$ |
| $`G \oplus v`$ | the graph with the vertex $`v`$, which depends on the tests in $`C`$ |
| $`u \to d`$ | an edge: $`u`$ depends on $`d`$. Its kind is `reads`, `expands`, `argument`, `defined-by`, `side-effect-on-call` or `control-dependency`. The pictures draw it the other way, from the definition to its use |
| $`D_1 \sqcup D_2`$ | the join: one state that describes all that $`D_1`$ and $`D_2`$ describe |

An effect $`e = \langle R, \Delta, \Gamma \rangle`$ has the names it read with their values, the changes it made to the store, and what it added to the record. SaTeX gets an effect in one of three ways:

| | When | Result |
|---|---|---|
| **run it** | always possible | the command's own code is executed |
| **replay it** | the same code ran before, and every name it read holds what it held then | the same as a run, only faster ([kept effects](domains.md#kept-effects), [package caches](domains.md#package-caches)) |
| **summarize it** | a loop or call on unknown values does not end by itself | covers every run, less precise, and reported ([call summaries](domains.md#call-summaries), [learned effects](domains.md#learned-effects)) |

A replay is the definition below. $`\Gamma`$ moves to the place of the new call:

```math
D \triangleright \langle R, \Delta, \Gamma \rangle = D \text{ with } \begin{cases} E := E[\Delta] \\ G := G \cup \Gamma_{\text{moved}} \end{cases} \qquad \text{if } E \text{ agrees with } R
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
| manuals and commented sources (`.dtx`) | what a command is for, and the page that says so | hover, [`satex explain`](queries.md#explain) |
| the `.bib` files of the project | keys and fields | citation lints and completion |

The last four never decide which path the run takes. They explain, suggest, or say where a file is.

## 1. Characters and category codes

<img src="img/how-stages.svg#s1" width="900" height="118" alt="Stage 1: characters">

TeX has no fixed syntax. Each character has a category code that says what it is: an escape character, a brace, a letter, a parameter sign. A document can change the codes while it runs ([SEMANTICS § 2](../../SEMANTICS.md#2-category-codes)).
So SaTeX does not parse the file first. It reads characters with the codes in force at that moment, as TeX's mouth does ([`src/analysis/machine/mouth.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/machine/mouth.rs)).

```mermaid
flowchart LR
  line["#92;def#92;greet#35;1{Hello, #35;1!}"]:::src
  cs["cs #92;def<br/>cs #92;greet"]:::src
  st["char #35; cat 6<br/>char { cat 1"]:::src
  tx["char H cat 11<br/>char , cat 12"]:::src
  line -->|"read with the<br/>codes in force"| cs --> st --> tx
  classDef src fill:#eef0f2,stroke:#8a8f98,color:#1f2328
  classDef open fill:#ffedd5,stroke:#f97316,color:#1f2328
  classDef out fill:#dbeafe,stroke:#3b82f6,color:#1f2328
```

```text
$ satex tokens -f doc/src/wiki/how/example.tex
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

**The effect.** The codes are part of the store. Reading a character $`c`$ takes it off the input as a token with the code it has now:

```math
\mathrm{read}(c \cdot W) = \text{ the token } (c, E(\mathrm{cat}\; c)), \quad \text{leaving } W
```

After `` \catcode`\$=0 `` the same text reads as other tokens, because $`E`$ differs. The Lean model has the same reader ([`LineTok`](../../semantics/lean/Satex/Concrete.lean#Satex.Concrete.LineTok), [`alineTok_sound`](../../semantics/lean/Satex/Mouth.lean#Satex.Soundness.alineTok_sound)).

## 2. Tokens

<img src="img/how-stages.svg#s2" width="900" height="118" alt="Stage 2: tokens">

A token is a control sequence or a character with its code. From here on TeX never looks at the file's characters again, only at tokens.
The tokens of line 1 above are all there is to the definition of `\greet`: a parameter `#1` and a body.
A token also remembers where it was read, so every later result can name its line and column.

**More:** [tokenizing](../../SEMANTICS.md#2-category-codes), [category codes as a domain](domains.md#category-codes).

## 3. Macro expansion

<img src="img/how-stages.svg#s3" width="900" height="118" alt="Stage 3: expansion">

A macro call is replaced by the macro's body, with the arguments put in ([SEMANTICS § 8](../../SEMANTICS.md#8-the-gullet)). The body becomes new input, so there is nothing to return from.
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
\begin{cases} W := b[\bar t / \#] \cdot W \\ G := G \oplus v, \quad v \xrightarrow{\text{expands}} d, \quad v \xrightarrow{\text{argument}} \bar t \end{cases}
```

For line 7, $`x`$ is `\greet`, $`\bar t`$ is `World`, and the input now starts with `Hello, World!`. If $`x`$ has several meanings, each gives a path of its own ([stage 5](#5-both-arms-of-an-undecided-conditional)). In Lean: [`Expand`](../../semantics/lean/Satex/Concrete.lean#Satex.Concrete.Expand), [`MatchParams`](../../semantics/lean/Satex/Concrete.lean#Satex.Concrete.MatchParams).

**More:** [the gullet](../../SEMANTICS.md#8-the-gullet), [tracing a run](queries.md#trace), [stubs, for code that is not there](../../SEMANTICS.md#16-stubs).

## 4. Commands that change state

<img src="img/how-stages.svg#s4" width="900" height="118" alt="Stage 4: execution">

A token that does not expand is executed: it assigns a register, defines a macro, opens a group, adds text to the paragraph ([SEMANTICS § 10](../../SEMANTICS.md#10-grouping-and-the-save-stack), [§ 11](../../SEMANTICS.md#11-base-types)).
The store of meanings and values is the main part of the state, and the document rewrites it as it runs.

```text
$ satex explain \stars -f doc/src/wiki/how/example.tex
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
\begin{cases} E := E[x \mapsto b] \\ S := S \text{ with the old } E(x) \text{ saved in the innermost group} & \text{if the definition is local} \\ G := G \oplus d, \quad d \xrightarrow{\text{side-effect-on-call}} v & \text{if a call } v \text{ made it} \end{cases}
```

For line 1, $`x`$ is `\greet` and $`b`$ is `Hello, #1!`. The end of a group puts the saved values back. In Lean: [`AState.assign`](../../semantics/lean/Satex/Abstract.lean#Satex.Abstract.AState.assign).

**More:** [what a name or register holds](domains.md#values), [which primitives are followed exactly](primitive-coverage.md).

## 5. Both arms of an undecided conditional

<img src="img/how-stages.svg#s5" width="900" height="118" alt="Stage 5: both arms, then a join">

Line 8 tests a random number. A TeX run takes one arm. SaTeX must answer for every run, so it takes both arms, each on a path of its own ([`src/analysis/machine/explore.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/machine/explore.rs), `Machine::branch`).
Paths that reach the same place are joined into one. A value both arms left alike stays exact. A value they left different becomes a set: here `\parity` has two definitions.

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

`{even|o·dd}` is a choice, and `·` a possible hyphen. The [notation table](challenges.md) lists every mark. How arms join inside an `\edef` and how many paths a place may start is in [SEMANTICS § 14](../../SEMANTICS.md#14-where-satex-is-not-exact).

**The effect.** An undecided test $`t`$ gives one state per arm. Each stands under $`t`$, so all it defines depends on $`t`$:

```math
D \;\to\; \begin{cases} D_{\text{true}} = D \text{ with } C := C \cdot t \\ D_{\text{false}} = D \text{ with } C := C \cdot \neg t \end{cases}
```

Where both have the same input left, the same groups and the same conditionals, they become one state. Its store has for each name what either had:

```math
D_{\text{true}} \sqcup D_{\text{false}} \text{ has } E(x) = E_{\text{true}}(x) \cup E_{\text{false}}(x), \qquad C \text{ as before } t
```

| | `\parity` | `\greet` |
|---|---|---|
| true arm | `odd` | `Hello, #1!` |
| false arm | `even` | `Hello, #1!` |
| joined | `odd` or `even` | `Hello, #1!` |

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

`\rate` calls itself while `\stars` is positive. With an unknown count the loop has no fixed number of passes, and following every pass would never end.
SaTeX follows a loop for a few rounds, joins the rounds, and then widens what still changes (`limits.widen_after`). The result stands for every number of passes.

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

Every run therefore ends, whatever the document does. The rows above are of severity `imprecision` and `assumption`: SaTeX says where a result is wider than a real run's.

### When the rounds do not settle

The loop above settles because its test bounds the count. This one has no such bound: it goes on as long as a random test says so.

![A counter without an upper bound, round by round](img/how-grow.svg)

**The effect.** $`D_n`$ is the state at the start of round $`n`$, and $`\mathrm{body}`$ the effect of one round. The loop is done when $`D_{n+1} = D_n`$:

```math
D_{n+1} = \begin{cases} D_n \sqcup \mathrm{body}(D_n) & \text{in the first rounds} \\ D_n \mathbin{\nabla} \mathrm{body}(D_n) & \text{after } \texttt{limits.widen\_after} \text{ rounds that grew} \end{cases}
```

The widening $`\nabla`$ gives up a bound that still moves. A range grows to every number, a set of meanings to any meaning. That can happen only a few times per value, so the rounds end. A loop that still grows after that is replaced by a summary of all it can do. In Lean: [`loopHead_sound`](../../semantics/lean/Satex/Soundness.lean#Satex.Soundness.loopHead_sound), [`widen_chain_changes_le_two`](../../semantics/lean/Satex/Soundness.lean#Satex.Soundness.widen_chain_changes_le_two).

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

```mermaid
flowchart LR
  a["#92;sbox#92;word{Hello}"]:::src -->|"widths, kerns,<br/>ligatures from<br/>the font file"| b["a box with<br/>width, height<br/>and depth"]:::src
  b --> c["#92;ifdim#92;size#62;1cm ⇒ false"]:::src --> d["typeset:<br/>narrow"]:::out
  classDef src fill:#eef0f2,stroke:#8a8f98,color:#1f2328
  classDef open fill:#ffedd5,stroke:#f97316,color:#1f2328
  classDef out fill:#dbeafe,stroke:#3b82f6,color:#1f2328
```

```text
$ satex query typeset -f doc/src/wiki/how/size.tex
5:18  paragraph  ⟦Hello⟧narrow
7:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

`⟦Hello⟧` is text in a box the document never placed.

- **Boxes.** Width, height and depth are intervals. Known material gives one number, an unknown character the range over all it may be.
- **Paragraphs.** The line breaker is TeX's, with the format's hyphenation patterns. Where an item is unknown, the paragraph has a range of line counts.
- **Pages.** The page builder collects lines, breaks the page and runs the document's output routine, which is macro code like any other. In the running example the stars of line 11 may or may not fill a line, and the result is a range of pages.

**The effect.** A character or box goes on the list being built, so only $`M`$ changes. Boxes side by side add their widths and take the larger height and depth, with unknown sizes as intervals:

```math
\begin{aligned} w &= [l_1 + l_2,\ h_1 + h_2] \\ h &= [\max(l_1, l_2),\ \max(h_1, h_2)] \end{aligned}
```

A `5pt` wide box beside one of `2pt` to `4pt` is `7pt` to `9pt` wide. The Lean model stops here: it has boxes as values ([`AVal.γ`](../../semantics/lean/Satex/Abstract.lean#Satex.Abstract.AVal.γ)), but no lists, lines or pages. The [domains page](domains.md#paragraphs-and-line-breaking) defines those.

**More:** [boxes](domains.md#boxes), [line breaking](domains.md#paragraphs-and-line-breaking), [modes and sizes](domains.md#modes-and-box-dimensions), [pages past a budget](domains.md#pages-past-a-budget), [`satex query typeset`](queries.md#typeset).

## 9. Files and repeated runs

<img src="img/how-stages.svg#s9" width="900" height="118" alt="Stage 9: files and repeated runs">

One run is not the whole program. `\label` writes the section's number to the `.aux` file, and the next run reads it for `\ref`. LaTeX therefore runs until the files stop changing.
SaTeX does the same. The files a run writes live in memory, and the first run starts without any. It never needs a file an engine wrote.

Line 6 writes the label `sec:intro`. The next run reads it, so the first reference on line 12 is `1`. No line writes `sec:outro`, so the second one stays `??` in every run.

Another round runs only if a changed line was read, and it starts at the first place that read it. `limits.build_runs` bounds the rounds. Files that never settle are joined, so the result covers each of the values they alternate between.

**The effect.** Let $`R`$ map the files a run finds to the files it leaves. SaTeX runs until they stay the same:

| Run | finds | leaves |
|---|---|---|
| 1 | nothing | `sec:intro` is 1 |
| 2 | `sec:intro` is 1 | `sec:intro` is 1 |

```math
A_0 = \emptyset, \qquad A_{n+1} = R(A_n), \qquad \text{done when } A_{n+1} = A_n
```

Run 2 changes nothing, so the build is done. The Lean model covers one run, not the build.

**More:** [files written in the run](domains.md#files-written-in-the-run), [the build as a fixpoint](challenges.md#11-a-document-is-a-fixpoint-computation).

## 10. The graph of definitions and uses

<img src="img/how-stages.svg#s10" width="900" height="118" alt="Stage 10: the record">

While it runs, SaTeX records which use read which definition and which test a definition stands under ([`src/analysis/graph.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/graph.rs)).
The graph describes what the run did, not the source text. Every edge is one the run took.

```mermaid
flowchart LR
  n0["line 8<br/>#92;ifodd#92;pdfuniformdeviate 2"]:::open
  n1["line 8<br/>#92;def#92;parity{odd}"]:::exact
  n2["line 8<br/>#92;def#92;parity{even}"]:::exact
  n3["line 9<br/>#92;parity"]:::out
  n0 -.->|"decides"| n1
  n0 -.->|"decides"| n2
  n1 -->|"read by"| n3
  n2 -->|"read by"| n3
  classDef src fill:#eef0f2,stroke:#8a8f98,color:#1f2328
  classDef exact fill:#dcfce7,stroke:#22c55e,color:#1f2328
  classDef open fill:#ffedd5,stroke:#f97316,color:#1f2328
  classDef out fill:#dbeafe,stroke:#3b82f6,color:#1f2328
```

The test of line 8 decides which definition of `\parity` runs (dashed). The use on line 9 may read either one.

The same for the loop of line 4, with the count set on line 10:

```mermaid
flowchart LR
  n0["line 10<br/>#92;stars=#92;pdfuniformdeviate 4#92;relax"]:::exact
  n1["line 4<br/>#92;ifnum#92;stars#62;0"]:::open
  n2["line 4<br/>*#92;advance#92;stars-1"]:::exact
  n0 -->|"read by"| n1
  n0 -->|"read by"| n2
  n1 -.->|"decides"| n2
  n2 -->|"read by"| n1
  classDef src fill:#eef0f2,stroke:#8a8f98,color:#1f2328
  classDef exact fill:#dcfce7,stroke:#22c55e,color:#1f2328
  classDef open fill:#ffedd5,stroke:#f97316,color:#1f2328
  classDef out fill:#dbeafe,stroke:#3b82f6,color:#1f2328
```

The count comes from line 10 or from the `\advance` of an earlier round, and the test decides if there is another round.

**The effect.** A use $`u`$ of $`x`$ gets an edge to each definition that can reach it. These are the ones $`E(x)`$ holds at that point, since a certain definition replaces the earlier ones and a join keeps both:

```math
G := G \oplus u, \quad u \xrightarrow{\text{reads}} d \text{ for each } d \in E(x), \qquad u \xrightarrow{\text{control-dependency}} t \text{ for each } t \in C
```

The pictures draw the edges in the direction of time, from the definition to its use. A [slice](queries.md#slice) of a name is everything one reaches from it over these edges. The graph is not part of the Lean model.

**More:** [dependencies](queries.md#dependencies), [several definitions of one name](queries.md#several-definitions), `satex dependencies -f doc/src/wiki/how/example.tex` for the whole graph.

## 11. Results read off the run

<img src="img/how-stages.svg#s11" width="900" height="118" alt="Stage 11: what reads the record">

Nothing below runs the document again. Each is a view of the facts and the graph one run left.

```mermaid
flowchart LR
  run["one run:<br/>facts and graph"]:::src
  run --> lint["lint<br/>12:25: warning undefined-reference"]:::out
  run --> query["queries<br/>macro #92;parity in scope at 9:1"]:::out
  run --> editor["editor<br/>the same over the language server"]:::out
  run --> pdf["PDF side<br/>page 1–2"]:::out
  classDef src fill:#eef0f2,stroke:#8a8f98,color:#1f2328
  classDef open fill:#ffedd5,stroke:#f97316,color:#1f2328
  classDef out fill:#dbeafe,stroke:#3b82f6,color:#1f2328
```

```text
$ satex lint --format compact -f doc/src/wiki/how/example.tex
example.tex:12:25: warning undefined-reference no `\label{sec:outro}` anywhere in the document
example.tex:4:27: info primitive-tex-command `\advance` is plain TeX, and LaTeX has its own interface for this
example.tex:12:24: warning missing-nonbreaking-space missing tie before the reference: an ordinary space lets the line break there
example.tex:12:4: warning missing-nonbreaking-space missing tie before the reference: an ordinary space lets the line break there
example.tex:12:5: info bare-reference `\ref{sec:intro}` sets only the number of a section, not what it numbers
```

**When a finding is certain.** A rule has a severity of its own, and it reports an error only for a finding that holds on every path. A finding that holds on some of them is a warning. On line 12 `sec:outro` has no label on any path. The finding is certain, and still a warning, as TeX only warns there too.

- **Lints** are rules over the facts ([lint rules](lints.md)). A finding on an undecided path or after an assumption says so, and is a warning, not an error ([when a finding is certain](domains.md#when-a-finding-is-certain)).
- **Queries** print the facts as records ([queries](queries.md)).
- **Editor features** are the language server, a front end to the lints and queries ([language server](lsp.md)). Its offers at a place follow the type the run gave the text there ([editor plugins](type-plugins.md)).
- **The PDF side.** SaTeX computes the text a document typesets and a range for its pages. It writes no PDF. `satex compile` builds with the installed engine and explains the log by what the run found ([command line](cli.md)).

## 12. Caches and the run after an edit

<img src="img/how-stages.svg#s12" width="900" height="118" alt="Stage 12: kept effects">

Running the kernel and the packages costs time, and an editor asks again after every key. So SaTeX keeps what a run did and runs again only what an edit can change. The answer is always the one a full run gives.

### The first run

The kernel is read once per installation and engine. Each class and package is read once and cached in segments. The document itself runs, and saves its state from time to time.

A package does not always do the same: what it finds already loaded changes it. So a segment is cached with everything it read, and replayed only where all of that still holds ([`src/analysis/machine/package_cache.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/machine/package_cache.rs)).

### The run after an edit

![After an edit in line 7 only the edited part runs again](img/how-edit.svg)

The next run resumes at the last saved state before the edit and runs on from there. At each line between paragraphs it compares its state with the last run's. Where they are equal, the two runs can only go on alike, so the rest is taken from the last run.

In the example, change `World` on line 7 to `TeX`:

| Part | What happens |
|---|---|
| kernel, class, lines 1 to 6 | kept |
| the paragraph with the edit | runs again |
| from the first line where the states are equal | reused, with its positions moved by the length of the edit |

**Why this is safe.** A run is a function of its state and of the text it still has to read. So if the new run reaches the unread rest $`W`$ in the state $`D`$ that the old run had there, the old results for $`W`$ hold:

```math
D_{\mathrm{new}} = D_{\mathrm{old}} \implies \mathrm{run}(D_{\mathrm{new}}, W) = \mathrm{run}(D_{\mathrm{old}}, W)
```

How soon the states are equal depends on the edit. A changed word is gone after its paragraph or page. A new `\newcommand` stays in the store: the rest is still reused if it never used that name. A new `\label` changes what later labels are counted from, so the run goes on to the end.

`satex cache` prints what the caches hold.

- **Nothing changed.** An unchanged document under unchanged settings and files is answered from its stored run and executes nothing ([`src/caches/document.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/caches/document.rs)).
- **Repeated rounds.** The rounds of [stage 9](#9-files-and-repeated-runs) resume in the same way.
- **In the editor.** The language server and `satex lint --watch` keep the last run at hand ([language server](lsp.md)).

**More:** [after an edit, step by step](domains.md#after-an-edit), [package caches](domains.md#package-caches), [what invalidates a cache](../../SEMANTICS.md#15-caches), [`src/analysis/machine/checkpoint.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/machine/checkpoint.rs).
