<!-- generated from doc/src/wiki/how-satex-works.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# How SaTeX works

![SaTeX runs the example line by line](img/how-run.svg)

SaTeX runs a document the way TeX does, but on values that may be unknown. The film runs this page's example, ten lines long, one step per frame. The chips on top are the stages at work. The right column is the state, the middle the input with its file and line, the bottom which use read which definition. On the site, hover any part to see what it is, and links such as [step 10](#run-10) jump to a frame.

A **run** reads the document once, from its first line to its end. It leaves a **record**: which use read which definition, and the facts, such as labels, typeset text and errors. Lints, queries and the editor read their answers from that record. [Why TeX is hard to analyze](challenges.md) says why it takes a run, and the [comparison page](other-tools.md) what other tools do.

## The core ideas

SaTeX rests on seven ideas. They stand in order of importance, and each needs the ones before it. The numbered [stages](#1-characters) further down show how each one works.

| Idea | Guarantee |
|---|---|
| [Run the installed code](#run-the-installed-code) | a command means what its code does, for any package |
| [A state stands for many runs](#a-state-stands-for-many-runs) | soundness: every real run is covered |
| [Arms join at `\fi`](#arms-join-at-fi) | few paths, and none is dropped |
| [Loops end by force](#loops-end-by-force) | every run ends, whatever the precision |
| [Typesetting as far as code reads it](#typesetting-as-far-as-code-reads-it) | tests on sizes are decided or covered |
| [An effect is kept with what it read](#an-effect-is-kept-with-what-it-read) | the run after an edit gives the answer of a full run |
| [One record answers every question](#one-record-answers-every-question) | lints, queries and the editor agree |

One contract holds for all of them. A construct is followed exactly, or its result is over-approximated and reported, or a named assumption stands in and is reported ([soundness invariant](domains.md#soundness-invariant)). The places where the code does not reach it yet are the [known limits](domains.md#known-limits).

### Run the installed code

```tex
\documentclass{article}
\let\old\section \def\section#1{\old{#1!}}
\begin{document}\section{Intro}\end{document}
```

**Why it is hard.** No table says what `\section` does. The class defines it, line 2 changes it, and a package may change it again. A changed category code changes how the next line is read at all.

**What SaTeX does.** It is a TeX machine. The primitives of TeX, e-TeX, pdfTeX, XeTeX and LuaTeX are written by hand, after [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web) and the engines' manuals ([`crates/tex/src/engine/builtins.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins.rs), [primitive coverage](primitive-coverage.md)). All other code is run from the installed files: `latex.ltx`, the class, the packages ([`crates/core/src/analysis/machine.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine.rs)). The heading here is set as `1 Intro!`.

**Alternatives.** A parser needs a fixed syntax, and TeX has none. A table of commands per package covers the packages someone described, in one version, until a document redefines a command. A run of pdfLaTeX answers for one date, one random seed and one set of `.aux` files, and its log gives no reasons.

**Guarantee.** A package needs no support from SaTeX. The run takes what a command does from the code of this installation alone.

**Limits.** Programs outside TeX are not run. SaTeX writes the `.bbl` itself from the `.bib` files and the style ([`crates/core/src/plugins/bib`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/plugins/bib/mod.rs)), and a `\write18` program may write any file. Lua chunks run in a Lua state without `io` and `os`. A [stub](../../SEMANTICS.md#16-stubs) replaces a macro by a summary where `satex.yaml` asks for one. None is set by default.

### A state stands for many runs

```tex
\newcount\n \n=\pdfuniformdeviate 4
\ifnum\n<9 small\else large\fi
\bye
```

**Why it is hard.** A document reads what is not in it: random numbers, the date, the job name, files that may be missing. An analysis answers for every run, so it cannot pick one value.

**What SaTeX does.** A value may be unknown, and it still has a type and a range. `\n` is 0..3 here, so `\n<9` is decided and the run sets `small`. Numbers are intervals or small sets, text is a class of characters, a name holds a set of meanings ([`crates/tex/src/engine/value.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/value.rs), [`crates/tex/src/engine/env.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/env.rs)). One state $`D`$ then stands for a set $`\gamma(D)`$ of real TeX states, and each command is run so that its result covers what TeX does in every one of them ([the condition](#the-state-of-a-path)).

**Alternatives.** Runs on sample values cover the samples. A single "unknown" without type makes every later test undecided, and the analysis says nothing.

**Guarantee.** Every real run lies in the result. An error SaTeX calls certain happens in every run, and a printed range holds every value a run can give.

**Limits.** The Lean model proves the condition for the commands in [PROOF-STATUS](../../semantics/PROOF-STATUS.md). It is a proof about a model, not about the Rust code. The tests compare end states with pdfTeX runs under several random seeds ([`crates/oracle/src/mod.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/oracle/src/mod.rs)).

### Arms join at `\fi`

```tex
\ifodd\pdfuniformdeviate 2 \def\way{up}\else \def\way{down}\fi
Go \way.
\bye
```

**Why it is hard.** A test on an unknown value has two arms, and a real run takes either. Ten such tests in a row have 1024 ways through.

**What SaTeX does.** It runs both arms, and at their common `\fi` the two states join into one path ([`crates/core/src/analysis/machine/explore.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/explore.rs)). A value both arms left alike stays exact. A name they defined differently holds both meanings. A name only one arm defined is that definition or undefined. Line 2 is set as `Go {down|up}.`.

**Alternatives.** Symbolic execution keeps one path per way through the tests, so the paths double at each test. Following one arm misses every run of the other.

**Guarantee.** The number of paths goes by the tests open at a point, not by the tests passed. The join covers both arms, so no run is dropped.

**Limits.** A join forgets which values came together. Names that differ stay paired per arm only up to `limits.join_arms` ([arms kept paired](domains.md#arms-kept-paired)). Past `limits.choices` a conditional is skipped with one unknown token for both arms, and past `limits.paths` the two paths furthest back are joined early. Both are reported. Paths in different modes joined at `\fi` can lose text ([known limits](domains.md#known-limits)).

### Loops end by force

```tex
\newcount\n \n=\pdfuniformdeviate 1000
\def\row{\ifnum\n>0 .\advance\n-1 \expandafter\row\fi}
\row\bye
```

**Why it is hard.** TeX loops by recursion, and no syntax marks a loop. With an unknown count the passes never run out. A precise fixpoint of a real package, such as a number parser, may not be reached in useful time.

**What SaTeX does.** The end of a run does not depend on its precision. Three bounds see to it, each a fixed count:

- **A loop.** A loop head whose state still grows after `limits.widen_after` passes is widened ([`explore.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/explore.rs)).
- **A call.** A call site that ran `limits.call_summary_after` times on unknown arguments is summarized. The join of what those runs wrote stands for the next call ([`calls.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/calls.rs)).
- **A line.** Every step is charged to the source line being read. Past `limits.line_steps` the expansion is cut, what it wrote becomes unknown of its type, and reading goes on (`Machine::check_budget`, [`stepping.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/stepping.rs)).

`\row` is set as `{.…|}`: any number of dots, or none.

**Alternatives.** Unrolling until nothing changes never ends on an unknown count. Unrolling a fixed number of times and stopping misses the runs with more passes. A timeout leaves the rest of the file without an answer.

**Guarantee.** Every run ends, and the lines after a cut are analyzed too. Each cut is a row of [`satex query diagnostics`](queries.md#diagnostics) (`undecided-loop`, `call-summarized`, `line-budget-cut`), and a finding after it is weakened.

**Limits.** A cut recursion is covered only under named assumptions: the lines it would still write to open files count as not written (`region-writes`). An effect learned from other runs of a definition is an assumption too (`call-learned-effect`). The total budgets (`limits.steps`, `limits.seconds`, `limits.memory`) and the `limits.line_overruns`-th overrun end a run early, with `budget-exhausted`. The build is bounded the same way, in rounds ([stage 9](#9-files-and-rounds)).

### Typesetting as far as code reads it

```tex
\setbox0\hbox{Hello}
\ifdim\wd0>1cm wide\else narrow\fi
\bye
```

**Why it is hard.** TeX code reads what typesetting made: the width of a box, the last item of a list, how full the page is. Tables, floats and many packages decide by it.

**What SaTeX does.** It keeps of the typeset material what code can read back. A box has a width, a height and a depth, each an interval. A list keeps its size and its last items. A paragraph is broken by TeX's own algorithm where all its items are known, and has a range of line counts otherwise. The page builder fires the output routine. No glyph is placed, and no PDF is written ([`crates/core/src/engine/mode.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/engine/mode.rs), [`crates/core/src/engine/linebreak.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/engine/linebreak.rs)). `Hello` is narrower than 1cm, so the run sets `narrow`.

**Alternatives.** Without sizes every `\ifdim` on a box is undecided and parts the paths. Typesetting in full needs every character known, and gives one PDF of one run.

**Guarantee.** A test on a size is decided where the material is known, and covered by an interval where it is not.

**Limits.** Where a float lands and where a mark sits on its page are assumed, not followed (`page-one-arm`, `position-assumed`, [pages past a budget](domains.md#pages-past-a-budget)). Both are reported.

### An effect is kept with what it read

```tex
% a line of mine.sty
\@ifpackageloaded{xcolor}{\let\paint\textcolor}{\let\paint\@secondoftwo}
```

**Why it is hard.** Reading `latex.ltx` alone takes ten seconds or more, and an editor asks again after every key. But the same file does not always do the same: this line does one thing with `xcolor` loaded and another without.

**What SaTeX does.** An [effect](#a-commands-effect) is stored with every name its code read and the value read. It is replayed only where the state agrees with those reads. The machine notes the reads as the code runs. They are never taken from the text. One rule serves three sizes:

- a call in the body of the document ([kept effects](domains.md#kept-effects), [`calls.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/calls.rs)),
- a stretch of a package ([package caches](domains.md#package-caches), [`package_cache.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/package_cache.rs)),
- the rest of a run after an edit, which is the last run's rest from the line on where both states are equal ([after an edit](domains.md#after-an-edit), [`checkpoint.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/checkpoint.rs)).

**Alternatives.** A cache keyed on the file's text replays the wrong arm of this line. A cache keyed on the whole state never hits. Running everything again is right and too slow for an editor.

**Guarantee.** A replay leaves the state a run would leave. So the answer after an edit is the answer of a full run, and no cache has to be cleared by hand.

**Limits.** An edit that adds a label or a command does not meet the last run again, and the run goes on to the end.

### One record answers every question

```tex
\documentclass{article}
\newcommand\see[1]{\ref{#1}}
\begin{document}\see{sec:outro}\end{document}
```

**Why it is hard.** Line 3 refers to a label, and no `\ref` stands on it. A tool that reads the text has to be told about `\see`, and so has every other tool.

**What SaTeX does.** A run leaves one record: which use read which definition, and the facts, such as references, labels, typeset text and errors ([`crates/tex/src/analysis/graph.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/analysis/graph.rs), [`crates/tex/src/analysis/facts.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/analysis/facts.rs)). A fact carries whether it holds on every path. Lint rules and queries read the record, and the language server is a front end to both. The analysis knows none of them ([`tests/it/layering.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/tests/it/layering.rs)). The reference on line 3 is a fact of the run, so the linter reports `undefined-reference` on that line.

**Alternatives.** A check of the source text per rule sees `\see`, not the reference, and two such checks can disagree.

**Guarantee.** The linter, `satex query` and the editor give the same answer. A finding is an error only where its facts are certain ([when a finding is certain](domains.md#when-a-finding-is-certain)).

**Limits.** Three readers do more than read. Early lints report from a sketch of the text before the run ends, under the assumption `early-standard-names`, and the run confirms or retracts each one ([`crates/reports/src/linter/early.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/reports/src/linter/early.rs)). A command's signature comes from running it on probe characters in a copy of the machine ([`crates/core/src/analysis/probe.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/probe.rs)). `satex compile` calls the installed engine.

## The whole run

![The architecture of SaTeX, from the files on disk to the editor](img/how-arch.svg)

Each step reads the next characters, makes tokens, expands macros, executes commands and typesets. All of it reads and changes the **state** of the path. Where a test cannot be decided, the path is copied, and copies are joined again later. Every step adds to the record. Each box links to its section below.

| Part | Source | In detail |
|---|---|---|
| engine | [`crates/core/src/engine`](https://github.com/EagleoutIce/satex-analyzer/tree/main/crates/core/src/engine) | [what TeX does](../../SEMANTICS.md), [primitive coverage](primitive-coverage.md) |
| machine | [`crates/core/src/analysis/machine`](https://github.com/EagleoutIce/satex-analyzer/tree/main/crates/core/src/analysis/machine) | [abstract domains](domains.md), [the Lean model](formal-semantics.md) |
| record | [`crates/tex/src/analysis/graph.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/analysis/graph.rs), [`facts.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/analysis/facts.rs) | [stage 10](#10-definitions-and-uses) |
| kept effects | [`crates/core/src/caches`](https://github.com/EagleoutIce/satex-analyzer/tree/main/crates/core/src/caches), [`package_cache.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/package_cache.rs) | [stage 12](#12-caches-and-edits) |
| what reads the record | [`crates/reports/src/linter`](https://github.com/EagleoutIce/satex-analyzer/tree/main/crates/reports/src/linter), [`crates/reports/src/queries`](https://github.com/EagleoutIce/satex-analyzer/tree/main/crates/reports/src/queries), [`crates/editor/src/lsp`](https://github.com/EagleoutIce/satex-analyzer/tree/main/crates/editor/src/lsp) | [lint rules](lints.md), [queries](queries.md), [in your editor](lsp.md), [types](types.md) |

The playground is the same program compiled to WebAssembly. Nothing you type there leaves the browser.

### The layers of the code

![The layers of the code, each using only itself and those below](img/how-layers.svg)

A module may use modules of its own layer or below, never above. So the analysis never knows a lint rule, and a lint rule never knows the editor. Conventions and assumptions are named in `analysis`, so a rule or an editor feature can say where SaTeX had to choose. The test [`tests/it/layering.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/tests/it/layering.rs) enforces the order.

### The crates

SaTeX is built as several crates, so an edit rebuilds its own crate and those above it, not the rest. The rules know neither the editor nor the commands. The commands use the editor only where the language server is built in. The program puts them together: at its start it gives every other part the list of rules.

```mermaid
flowchart TB
  satex-analyzer --> satex-cli
  satex-analyzer --> satex-rules
  satex-cli --> satex-editor
  satex-editor --> satex-reports
  satex-rules --> satex-reports
  satex-reports --> satex-core
  satex-core --> satex-tex
  satex-tex --> satex-base
  satex-docs -.-> satex-analyzer
  satex-oracle -.-> satex-reports
```

| Crate | What it is | An edit there rebuilds |
|---|---|---|
| `satex-analyzer` | Static analyzer for TeX/LaTeX: lints, explains, slices and caches documents by interpreting the real kernel | only itself |
| `satex-cli` | The commands, their output and the server of `satex gui` | itself, `analyzer` |
| `satex-editor` | The language server and the editor features | itself, `analyzer`, `cli` |
| `satex-rules` | The lint rules | itself, `analyzer` |
| `satex-reports` | What is read from an analysis: queries, and what a lint rule and its fix are | itself, `analyzer`, `cli`, `editor`, `rules` |
| `satex-core` | The interpreter: it runs a document, joins its paths and keeps the result. It ends in an analysis | itself, `analyzer`, `cli`, `editor`, `rules`, `reports` |
| `satex-tex` | What TeX works with: tokens, values, the environment, fonts, the record of a run, configuration and installed files | itself, `analyzer`, `cli`, `editor`, `rules`, `reports`, `core` |
| `satex-base` | Helpers and shared collections that know nothing of TeX | itself, `analyzer`, `cli`, `editor`, `rules`, `reports`, `core`, `tex` |
| `satex-docs` | Writes the README and the wiki pages from their templates (for developers, not published) | only itself |
| `satex-oracle` | Compares SaTeX with real TeX runs (for developers, not published) | only itself |

The compiler rejects a use of a crate above. [`tests/it/interfaces.txt`](https://github.com/EagleoutIce/satex-analyzer/blob/main/tests/it/interfaces.txt) lists every module a crate uses of those below, and [`tests/it/layering.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/tests/it/layering.rs) which crates it may depend on. The commands also build without the language server: `cargo build --no-default-features`. `scripts/check-install.sh` installs SaTeX from its packages alone, as `cargo install` does on another machine.

## The state of a path

A TeX run has one state at each point. SaTeX may follow several **paths**, one per way an undecided test can go ([stage 5](#5-undecided-conditionals)). Each path has a state $`D = \langle I, S, G, C, M \rangle`$, named by first letters. All paths add to one record $`\langle U, F \rangle`$, which only grows.

| Part | Holds | After line 7 of the example |
|---|---|---|
| $`I`$ [input](#1-characters) | the tokens and characters still to read, and where they come from | line 8 and the rest of the file |
| $`S`$ [store](#4-execution) | for each name its possible meanings, for each register its value, for each character its code | `\parity` is `odd` or `even`, `\stars` is 0..3 |
| $`G`$ [groups](#groups) | the open groups, each with the old values its end puts back | the group of `document` |
| $`C`$ [conditionals](#5-undecided-conditionals) | the open conditionals, and the undecided tests this path stands under | none: both arms of line 6 are joined |
| $`M`$ [mode](#8-typesetting) | the mode, and the boxes, lines and page being built | vertical mode: the paragraph starts on line 8 |
| $`U`$ [uses](#10-definitions-and-uses) | which use read which definition, and which test decided it | the uses of `\section` and `\label`, none yet of `\parity` |
| $`F`$ [facts](#11-results) | calls, labels, files, typeset text, errors | the label `sec:intro` |

Where a value is unknown, the state holds all values it can have: an interval, a set, a text with gaps. So one $`D`$ describes many real states. $`\gamma(D)`$ is the set of real TeX states $`D`$ describes.

$`\mathbb{T}⟦c⟧(\sigma)`$ is what TeX does with the command $`c`$ in a real state $`\sigma`$, and $`\mathbb{A}⟦c⟧(D)`$ what SaTeX does with it. SaTeX is **sound** if it covers all that TeX can do:

```math
\sigma \in \gamma(D) \quad\Longrightarrow\quad \mathbb{T}⟦c⟧(\sigma) \in \gamma\bigl(\mathbb{A}⟦c⟧(D)\bigr)
```

For `\stars` on line 7 this says: whichever of 0, 1, 2, 3 the engine draws, it lies in 0..3.
The Lean model proves this for the commands listed in [PROOF-STATUS](../../semantics/PROOF-STATUS.md) ([`step_covered`](../../semantics/lean/Satex/Global.lean#Satex.Soundness.step_covered), [`AState.γ`](../../semantics/lean/Satex/Abstract.lean#Satex.Abstract.AState.γ)). It names the parts as TeX's code does: `input` is $`I`$, `eqtb` is $`S`$, `save` is $`G`$, `cond` is $`C`$ and `modes` is $`M`$. The proof is about the model of SaTeX, not the Rust code ([the Lean model](formal-semantics.md)).

## A command's effect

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

## Sources

SaTeX has no list of what LaTeX commands do. It knows TeX's primitives, and learns everything else by running or reading what is installed.

| Source | What it tells | Used by |
|---|---|---|
| [the primitives](primitive-coverage.md), [`crates/core/src/engine`](https://github.com/EagleoutIce/satex-analyzer/tree/main/crates/core/src/engine) | what TeX's own commands do, after [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web) and the engines' manuals | every stage |
| the LaTeX kernel, classes and packages | what all other commands do: their code is run | stages [3](#3-macro-expansion) and [4](#4-execution) |
| font metrics (`.tfm`, OpenType) and `\patterns` | the size of each character, where a word may break | stage [8](#8-typesetting) |
| the file database of the TeX installation | where a file is, which package it belongs to | `\input`, links to CTAN |
| the text of all installed packages | which package defines a name | the fix that adds a `\usepackage` |
| manuals and commented sources (`.dtx`) | what a command is for, and the page that documents it | hover, [`satex query explain`](queries.md#explain) |
| the `.bib` files of the project | keys and fields | citation lints and completion |

Only the primitives, the installed code, the fonts and the file database decide which path the run takes, together with `satex.yaml` and the named assumptions, each of which is reported. The rest explains or suggests.

### Documented sources

A `.dtx` holds the package and its manual in one file. SaTeX reads it twice.

![A .dtx read as written, and the files docstrip makes of it](img/how-products.svg)

The **documentation run** reads the `.dtx` as `latex` typesets its manual. The **batch run** runs the real `docstrip.tex`, with the `.ins` files as batch programs. Each file it writes is a **product**. Every line of a product keeps the `.dtx` line it came from, so a finding in `my.sty` appears on a line of `my.dtx`. A product that is a package, a class or a document is run and linted apart ([`crates/core/src/project/literate.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/project/literate.rs), [`lint_products`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/reports/src/linter/mod.rs), [docstrip in the domains page](domains.md)).

## 1. Characters

**Why it is hard.** TeX has no fixed syntax. Each character has a category code that says what it is: an escape character, a brace, a letter. A document can change the codes while it runs, so the same text reads differently further on ([the syntax is not fixed](challenges.md#1-the-syntax-is-not-fixed)).

**What SaTeX does.** It does not parse the file first. It reads characters with the codes in force at that moment, the way TeX's mouth reads them ([`crates/core/src/analysis/machine/mouth.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/mouth.rs)). [Step 1](#run-1) shows line 1 as tokens, each with its code under it.

Reading the character $`c`$ at the front of the input $`I = c \cdot I'`$ gives the token $`(c, \mathrm{code}_S(c))`$ and the state $`D[I := I']`$. After `` \catcode`\$=0 `` the same text reads as other tokens, because $`S`$ differs. In Lean: [`LineTok`](../../semantics/lean/Satex/Concrete.lean#Satex.Concrete.LineTok), [`alineTok_sound`](../../semantics/lean/Satex/Mouth.lean#Satex.Soundness.alineTok_sound).

**More:** [tokenizing](../../SEMANTICS.md#2-category-codes), [category codes as a domain](domains.md#category-codes).

## 2. Tokens

A token is a control sequence or a character with its code. The rest of the run works with tokens. Characters are read again only from a file (`\input`, `\read`) and by `\scantokens`, through the mouth as well.
A token remembers where it was read, so every later result can name its file, line and column. Each step of the film shows that place.

## 3. Macro expansion

**Why it is hard.** Most of LaTeX is macros, and packages are programs that define more of them ([packages are interpreters](challenges.md#5-packages-are-interpreters)). The meaning of a call depends on the definition in force when it runs, not on where it stands ([code is data](challenges.md#2-code-is-data)).

**What SaTeX does.** A call is replaced by the macro's body, with the arguments put in ([SEMANTICS § 8](../../SEMANTICS.md#8-the-gullet)). The body goes in front of the rest of the input. SaTeX runs the real code of the kernel, the class and the packages: [step 2](#run-2) runs `article.cls`, and "Step inside" in the film shows its first steps.

```text
$ satex trace --format compact -f doc/src/wiki/how/example.tex
l.2 \newcount ⇒ \e@alloc \count \countdef {\count 10}\in… (defines \stars)
l.5 \section ⇒ \@startsection {section}{1}{\z@ }{-3.5ex…
l.5 \label ⇒ \@bsphack \begingroup \UseHookWithArgume…
l.6 \ifodd\pdfuniformdeviate ⇒ undecided
l.8 \parity ⇒ even
l.8 \parity ⇒ odd
l.8 \rate ⇒ \ifnum \stars >0 *\advance \stars -1 \ex…
… 2 more
```

A call $`v`$ of $`x`$ with the arguments $`\bar t`$, where $`S(x)`$ is a macro with the body $`b`$ defined at $`d`$:

```math
\mathbb{A}⟦x\,\bar t\,⟧(D) = D \text{ with } \begin{cases} I := b[\bar t / \#] \cdot I \\ U := U \oplus_C v, \quad v \xrightarrow{\text{expands}} d, \quad v \xrightarrow{\text{argument}} \bar t \end{cases}
```

For line 5, $`x`$ is `\section` and $`\bar t`$ is `Intro`. If $`x`$ has several meanings, each gives a path of its own. In Lean: [`Expand`](../../semantics/lean/Satex/Concrete.lean#Satex.Concrete.Expand), [`MatchParams`](../../semantics/lean/Satex/Concrete.lean#Satex.Concrete.MatchParams).

**More:** [the gullet](../../SEMANTICS.md#8-the-gullet), [tracing a run](queries.md#trace), [stubs for a macro you want to model](../../SEMANTICS.md#16-stubs).

## 4. Execution

**Why it is hard.** All state is global and untyped: any command may change any register or meaning, and a package may redefine what an earlier one set up ([global, untyped state](challenges.md#8-global-untyped-state)).

**What SaTeX does.** A token that does not expand is executed: it assigns a register, defines a macro, opens a group, adds text to the paragraph ([SEMANTICS § 10](../../SEMANTICS.md#10-grouping-and-the-save-stack), [§ 11](../../SEMANTICS.md#11-base-types)). [Step 4](#run-4) stores `\rate`.

A definition $`d`$ of $`x`$ with the body $`b`$:

```math
\mathbb{A}⟦\texttt{\textbackslash def}\,x\{b\}⟧(D) = D \text{ with } \begin{cases} S := S[x \mapsto b] \\ G := G \text{ with the old } S(x) \text{ in the top group} & \text{if local} \\ U := U \oplus_C d, \quad d \xrightarrow{\text{side-effect-on-call}} v & \text{if a call } v \text{ made it} \end{cases}
```

In Lean: [`AState.assign`](../../semantics/lean/Satex/Abstract.lean#Satex.Abstract.AState.assign).

### Groups

`\begin{document}` opens a group in [step 5](#run-5), and `\end{document}` closes it in [step 20](#run-20). A local assignment inside a group saves the old value, and the end of the group puts it back. So $`G`$ holds, for each open group, the values its end restores.

**More:** [what a name or register holds](domains.md#values), [which primitives are followed exactly](primitive-coverage.md).

## 5. Undecided conditionals

**Why it is hard.** A TeX run takes one **arm** of each test. An analysis must answer for every run, also for tests on values it does not know ([unknown inputs everywhere](challenges.md#6-unknown-inputs-everywhere)).

**What SaTeX does.** Line 6 tests a random number. SaTeX takes both arms, each on a path of its own ([step 7](#run-7) to [step 9](#run-9)). The start of the second path is a **fork** (`limits.site_forks`, [`crates/core/src/analysis/machine/explore.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/explore.rs)). At `\fi` the paths **join** into one state ([step 10](#run-10)). `\parity` is then `odd` or `even`.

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

**What SaTeX does.** An unknown value keeps a type and a range ([a state stands for many runs](#a-state-stands-for-many-runs)). Line 7 stores a number from 0 to 3 in `\stars` ([step 11](#run-11)). A test on it is decided where the range allows. An arm that is taken narrows the range: in the true arm of `\stars>0` it is 1..3 ([step 15](#run-15)).

| `\stars` before | test | true arm | false arm |
|---|---|---|---|
| 0..3 | `\stars>0` undecided | 1..3 | 0 |
| 1..3 | `\stars>0` decided | 1..3 | does not run |
| 0 | `\stars>0` decided | does not run | 0 |

Numbers are intervals or small sets, text is a class of characters, a name may have several meanings. The [domains page](domains.md) defines each and its join. In Lean: [`Itv.compare`](../../semantics/lean/Satex/Abstract.lean#Satex.Abstract.Itv.compare), [`narrow_sound`](../../semantics/lean/Satex/Soundness.lean#Satex.Soundness.narrow_sound).

**More:** [unknown text](domains.md#unknown-text), [argument types](domains.md#argument-types), [where precision is lost](domains.md#where-precision-is-lost).

## 7. Loops and recursion

**Why it is hard.** TeX loops by recursion, and nothing in the syntax bounds it ([termination is not structural](challenges.md#7-termination-is-not-structural)).

**What SaTeX does.** `\rate` calls itself while `\stars` is positive ([step 13](#run-13) to [step 17](#run-17)). SaTeX follows a loop for a few passes and joins them. The loop ends when a pass adds nothing new. The result covers every number of passes, and the run reports the place:

```text
$ satex query diagnostics -f doc/src/wiki/how/example.tex
severity     code            count  message                                     file            
imprecision  undecided-loop  2      \ifnum decides a loop and could not be de…  example.tex     @ example.tex:3:11
imprecision  undecided-loop  1      \ifnum decides a loop and could not be de…  example.tex     @ example.tex:3:11
assumption   page-one-arm    1      an undecided choice while a page is made …  latex.ltx       @ latex.ltx:20715:3
assumption   page-one-arm    1      an undecided choice while a page is made …  latex.ltx       @ latex.ltx:20717:7
assumption   clock-assumed   1      the document is assumed to be compiled at…  expl3-code.tex  @ expl3-code.tex:8203:38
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

Call summaries and the step limit of a line end what widening does not ([loops end by force](#loops-end-by-force)). In Lean: [`loopHead_sound`](../../semantics/lean/Satex/Soundness.lean#Satex.Soundness.loopHead_sound), [`widen_chain_changes_le_two`](../../semantics/lean/Satex/Soundness.lean#Satex.Soundness.widen_chain_changes_le_two).

**More:** [the step limit of a line](domains.md#the-step-limit-of-a-line), [learned effects](domains.md#learned-effects).

## 8. Typesetting

**Why it is hard.** Typesetting decides tests, so the analysis cannot leave it out ([typesetting feeds back into control flow](challenges.md#4-typesetting-feeds-back-into-control-flow)).

**What SaTeX does.** It sets boxes, breaks paragraphs and fills pages with TeX's rules, and keeps of the result what a command can read back: sizes, the last items of a list, line counts, how full the page is. It places no glyph and writes no PDF. This document measures a word and decides by its width:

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

## 9. Files and rounds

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
- **When the rounds stop.** A file whose lines still change after `limits.build_widen_after` (3) rounds is read as the join of its last text and each new one, until a round writes it without a join. Past `limits.build_runs` (5) rounds the build stops and reports `build_runs`: the report is of the last round, not of the ones before it or after it.

The findings, the trace and the queries show the last round. `satex lint -v` prints one line per round. In the editor, findings of a round that another follows show as provisional (`lsp.provisional`). The Lean model covers one round, not the build.

**More:** [files written in the run](domains.md#files-written-in-the-run), [`satex query files`](queries.md#files), [stepping through a run](queries.md#the-stepper).

## 10. Definitions and uses

While it runs, SaTeX records which use read which definition and which test a definition stands under ([`crates/tex/src/analysis/graph.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/analysis/graph.rs)). The bottom of the film draws it. In [step 12](#run-12) the use of `\parity` on line 8 reads both definitions of line 6, and the test decides which one runs (dashed). In [step 14](#run-14) the test of the loop reads the count set on line 7, and in [step 16](#run-16) also the one `\advance` left.

Every edge is one the run took, not one the source text suggests. A use $`u`$ of $`x`$ gets an edge to each definition $`S(x)`$ holds at that point:

```math
\mathbb{A}⟦u⟧(D) = D \text{ with }\; U := U \oplus_C u, \quad u \xrightarrow{\text{reads}} d \text{ for each } d \in S(x)
```

A [slice](queries.md#slice) of a name is everything one reaches from it over these edges. The graph is not part of the Lean model.

**More:** [dependencies](queries.md#dependencies), [several definitions of one name](queries.md#several-definitions), `satex query dependency-graph --format dot -f doc/src/wiki/how/example.tex` for the whole graph.

## 11. Results

Nothing here runs the document again. Each reader is a view of the record one run left. The [exceptions](#one-record-answers-every-question) are early lints, probed signatures and `satex compile`.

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
- **Editor features** are the language server, a front end to the lints and queries ([language server](lsp.md)). Its offers at a place follow the type the run gave the text there ([editor plugins](type-plugins.md)).
- **The PDF side.** SaTeX computes the text a document typesets and a range for its pages. `satex compile` builds with the installed engine and explains the log by what the run found ([command line](cli.md)).

## 12. Caches and edits

Running the kernel and the packages costs time, and an editor asks again after every key. So SaTeX keeps what a run did in a **cache** on disk and runs again only what an edit can change. The answer is always the one a full run gives.

![The caches, what each one is keyed on, when it is stale and how a run uses it](img/how-caches.svg)

A cache is a note that says "when you see this, the answer is that". The **key** is the "this". Every cache file is keyed on the SaTeX build, the analysis settings and the installation with the environment variables that find it. Each cache adds what its own answer depends on. The date and the job name are no key: a package segment reads them like any other value, so one cache file serves every date and every job. A stored document run under `clock: now` keeps the date it was made on, and its `clock-assumed` row names that date.

| Cache | Holds | Used as |
|---|---|---|
| kernel format | the state after `latex.ltx` | the start of every run |
| exports index | what installed packages define and load | a proposal for `load.expect`, which the run confirms |
| package segments | the effect of a stretch of a package, with every value it read | **replayed** where all of it still holds |
| saved states | the state at a line of the document | the run after an edit is **resumed** from one, if the text before the line, the settings, the setup and the files read all match |
| document run | the whole analysis | **served** without executing anything |

Where a key does not match, the file is read again and the new result is stored. [Configuration](configuration.md#format-and-package-caches) lists the settings. A package does not always do the same: what it finds loaded changes it. So a segment is cached with everything it read ([`package_cache.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/package_cache.rs)).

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

The comparison takes in the store, the groups, the tests, the lists being typeset and what the run remembers of places in the edited lines ([`checkpoint.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/checkpoint.rs), `Machine::differs_from`). If one name differs, the rest is still reused as long as the last run never used that name after this point.

**Why this is safe.** The state holds the input still to read, so the rest of a run depends on its state alone. Write $`\mathbb{A}^{*}(D)`$ for the rest of the run from $`D`$:

```math
D_{\mathrm{new}} = D_{\mathrm{old}} \implies \mathbb{A}^{*}(D_{\mathrm{new}}) = \mathbb{A}^{*}(D_{\mathrm{old}})
```

A changed word changes the state only up to the end of its paragraph or page. A new `\label` changes what later labels are counted from, so the run goes on to the end. An unchanged document is answered from its stored run ([`crates/core/src/caches/document.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/caches/document.rs)). `satex cache` prints what the caches hold.

**More:** [after an edit, step by step](domains.md#after-an-edit), [package caches](domains.md#package-caches), [what invalidates a cache](../../SEMANTICS.md#15-caches).
