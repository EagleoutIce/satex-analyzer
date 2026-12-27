<!-- generated from doc/src/wiki/how-satex-works.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# How SaTeX works

This page explains how SaTeX can say something about your document without compiling it. Read it if you want to know why a finding appears, or how far you can trust it. The animation shows the whole idea, and the sections below take it apart.

![SaTeX runs the example line by line](img/how-run.svg)

SaTeX runs a document the way TeX does, but without knowing every value. A random number or today's date is known only as "one of these". The animation above runs this page's example, ten lines of LaTeX, one step per picture:

- The labels on top show which part of SaTeX is at work.
- Blue marks what the step changed. Violet marks what SaTeX could not decide, with the possibilities listed.
- The right column shows the definitions and values, the middle the text still to read with its file and line, the bottom which command used which definition.

On the site, hover over any part to see what it is. Links such as [step 10](#run-10) jump to one picture.

A **run** reads the document once, from the first line to the last. While it does, SaTeX notes what happened: which command used which definition, which labels and references there are, which text was typeset and which errors occurred. These notes are the **record**. The linter, the queries and the editor all answer from it. [Why TeX is hard to analyze](challenges.md) says why SaTeX has to run the code, and the [comparison page](other-tools.md) what other tools do.

## The core ideas

Seven ideas explain most of what SaTeX does, and each row says what you get from one of them.

The [numbered stages](#1-characters) further down show how each of these works.

| Idea | What you get |
|---|---|
| [SaTeX runs the real LaTeX code](#satex-runs-the-real-latex-code) | Every command, from any package, does here what it does in LaTeX. SaTeX needs no description of a package. |
| [Unknown values cover every possible run](#unknown-values-cover-every-possible-run) | Whatever the date, a random number or a missing file turns out to be, the answer includes it. |
| [An undecided `\if` is followed both ways](#an-undecided-if-is-followed-both-ways) | Neither arm of the test is forgotten, and after the `\fi` the rest of the document is usually analyzed once, not once for each arm. |
| [Every loop stops](#every-loop-stops) | SaTeX ends on every document, also where a loop has no known end. |
| [SaTeX measures boxes, but draws no page](#satex-measures-boxes-but-draws-no-page) | A test such as "is this word wider than 1cm?" is answered from the real width of the word. |
| [Work is reused as long as its inputs are the same](#work-is-reused-as-long-as-its-inputs-are-the-same) | After an edit, only what the edit can change runs again. |
| [Linter, queries and editor share one result](#linter-queries-and-editor-share-one-result) | They all answer from the same run. |

Where SaTeX does not know something exactly, such as which number a random draw gives, its answer covers every possibility, and may include some that no compile has. Where it cannot do that either, it takes something for granted and says so by name (an assumption such as `page-one-arm`). [`satex query diagnostics`](queries.md#diagnostics) lists both. The promise that nothing a compile can do is left out is called [soundness](domains.md#soundness-invariant). The places where SaTeX does not keep it yet are listed as [known limits](domains.md#known-limits).

### SaTeX runs the real LaTeX code

SaTeX understands your packages because it runs them, so it needs no list of what each command does. In this example the document changes `\section` itself.

```tex
\documentclass{article}
\let\old\section \def\section#1{\old{#1!}}
\begin{document}\section{Intro}\end{document}
```

**Why it is hard.** No list says what `\section` does. The class defines it, line 2 of this example changes it, and a package may change it again. A package can even change what a character means to TeX (its category code, [stage 1](#1-characters)), and so how the following text is read.

**What SaTeX does.** It is a TeX engine of its own. The built-in commands (primitives) of TeX, e-TeX, pdfTeX, XeTeX, LuaTeX and pTeX (for Japanese) are written into SaTeX, after [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web) and the engines' manuals. Everything else is run from the files of your TeX installation: `latex.ltx`, the class, the packages. So the heading here is typeset as `1 Intro!`. The `!` comes from line 2, which redefines `\section` to add it. The [primitive coverage](primitive-coverage.md) lists what each built-in command does in SaTeX ([`builtins.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins.rs), [`machine.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine.rs)).

**Limits.** Programs outside TeX are not run. SaTeX writes the `.bbl` file itself from your `.bib` files and the bibliography style ([`plugins/bib`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/plugins/bib/mod.rs)). After a `\write18` that your settings allow to run, SaTeX treats the files that the command names as output as unknown. If it names none, any file may hold unknown text from then on. LuaTeX documents can run code in the Lua language. SaTeX runs it, but it only reads files: writes and program starts are noted, not done, and the time is unknown. In the configuration file `satex.yaml` you can replace a macro by a short description of what it does, called a [stub](../../SEMANTICS.md#16-stubs). SaTeX then uses the description instead of running the macro. None is set by default.

### Unknown values cover every possible run

A document can turn out differently each time, and SaTeX's answer has to hold for all of these runs. The example draws a random number.

```tex
\newcount\n \n=\pdfuniformdeviate 4
\ifnum\n<9 small\else large\fi
\bye
```

**Why it is hard.** A document reads things that are not written in it: random numbers, the date, the job name, files that may be missing. SaTeX has to answer for every run, so it cannot just pick one value.

**What SaTeX does.** A value may be unknown, and SaTeX still knows what kind it is and what it can be. Here `\n` is a number from 0 to 3, written 0..3. So `\ifnum\n<9` is true in every run, and SaTeX typesets `small`. In the same way an unknown number is a range or a small set, unknown text is a kind of characters, and a command name may have several meanings. Apart from the named assumptions and the known limits, an error that SaTeX calls certain happens in every run, and a range holds every value a run can give ([`value.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/value.rs), [`env.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/env.rs), [the precise condition](#what-satex-keeps-track-of)).

**Limits.** For some TeX commands there is a mathematical proof that SaTeX's answer covers every value a run can give ([PROOF-STATUS](../../semantics/PROOF-STATUS.md)). The proof is about a model of SaTeX written separately for it, so it shows that the method is right, not that the program code follows it. Tests compare the final values of SaTeX with pdfTeX runs that use several random seeds ([`oracle`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/oracle/src/lib.rs)).

### An undecided `\if` is followed both ways

When SaTeX cannot know how a test comes out, it does not guess but follows both arms. The example is a test on a random number.

```tex
\ifodd\pdfuniformdeviate 2 \def\way{up}\else \def\way{down}\fi
Go \way.
\bye
```

**Why it is hard.** A test on an unknown value has two arms, and a real run takes either one. Ten such tests in a row give 1024 ways through the document.

**What SaTeX does.** It runs both arms, each as a **path** of its own. At the `\fi` it **joins** the two paths into one, which remembers what either arm did. A value that both arms left alike stays exact. A command that the arms defined differently has both meanings. If only one arm defined `\x`, then after the `\fi` `\x` either has that definition or is undefined. So line 2 is typeset as `Go {down|up}.`: "Go up." or "Go down." ([`explore.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/explore.rs)).

**Limits.**

- After a join, SaTeX may forget which values belonged to the same arm. For example, one arm sets `\a` to 1 and `\b` to `one`, the other sets them to 2 and `two`. SaTeX remembers that 1 goes with `one`, for at most `limits.join_arms` (32) such combinations ([values that belong together](domains.md#values-that-belong-together-after-a-join)).
- A single command may split into paths at most `limits.choices` (8) times. Past that, its result is unknown text.
- At most `limits.paths` (16) paths are kept at once. Past that, the two oldest at the same place are joined.
- When more than `limits.alike` (8) paths wait to run, SaTeX joins early those that stand at the same place in the file, inside the same conditionals and groups. Where their remaining text differs, SaTeX reads it as text that may be either.
- If after a test one path is inside a paragraph and the other between paragraphs, text set on either path or after the `\fi` may be missing from the typeset text SaTeX reports. This breaks the promise above ([known limits](domains.md#known-limits)).

Each early join or cut is reported.

### Every loop stops

You always get an answer, even for a document with a loop that might go on for a very long time. The example repeats something an unknown number of times.

```tex
\newcount\n \n=\pdfuniformdeviate 1000
\def\row{\ifnum\n>0 .\advance\n-1 \expandafter\row\fi}
\row\bye
```

**Why it is hard.** TeX has loops only as macros that call themselves, so nothing in the syntax marks a loop or says how often it runs. With an unknown count the passes never run out.

**What SaTeX does.** It follows a loop for a few passes. Then it gives up exactness so that the run ends:

- **A loop** that still changes values after `limits.widen_after` passes (3 by default) is widened: the upper end of a number that keeps growing becomes TeX's largest number ([`explore.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/explore.rs)).
- **A command** that already ran `limits.call_summary_after` times (2 by default) at the same place is not run again when its arguments are unknown. SaTeX instead assigns what those earlier calls assigned, combined so that it covers each of them ([`calls.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/calls.rs)).
- **A source line** that takes too many steps is cut off (`limits.line_steps`, and `limits.text_line_steps` in the document body). SaTeX does not run the rest of the line. What that rest could assign is unknown from then on, and SaTeX reads on ([`stepping.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/stepping.rs)).

In the example, `\row` prints a random number of dots. SaTeX typesets `{.…|}`, that is, any number of dots or none. The lines after a loop are analyzed as usual. [`satex query diagnostics`](queries.md#diagnostics) lists each such place (`undecided-loop`, `call-summarized`, `line-budget-cut`). A problem that may come only from the lost exactness is reported as a warning or note instead of an error ([when a finding is certain](domains.md#when-a-finding-is-certain)).

**Limits.** Skipping code relies on named assumptions. For example, SaTeX assumes that the skipped rest of a line writes nothing more to files the document has open for writing (`region-writes`). If it would have, SaTeX misses those lines. The limits on the whole run (`limits.steps`, `limits.seconds`, `limits.memory`) and a line that stays stuck after `limits.line_overruns` cuts stop the run early with `budget-exhausted`. The number of rounds (LaTeX-like runs over the whole document until the `.aux` files settle) is limited too ([stage 9](#9-files-and-rounds)).

### SaTeX measures boxes, but draws no page

Some documents decide what to do by the size of a piece of text, so SaTeX has to know sizes without making a PDF. The example asks how wide a word is.

```tex
\setbox0\hbox{Hello}
\ifdim\wd0>1cm wide\else narrow\fi
\bye
```

**Why it is hard.** TeX code can ask about what was typeset: the width of a box, the last item of a list, how full the page is. Tables, floats and many packages decide by it.

**What SaTeX does.** It computes what code can ask about: the width, height and depth of boxes, how paragraphs break into lines, and when a page is full and the output routine runs. It draws no glyph and writes no PDF ([`mode.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/engine/mode.rs), [`linebreak.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/engine/linebreak.rs)).

Line 2 of the example asks `\ifdim\wd0>1cm`: is the box that holds `Hello` wider than 1cm? The font is Computer Modern at 10pt (`cmr10`). pdfTeX makes `Hello` 22.50005pt wide, and SaTeX, which reads the same font files, gets 22.50005pt too. 1cm is 28.45274pt. The word is not wider, so both take the `\else` arm and typeset `narrow`.

Where part of a box is unknown, its size is a range.

**Limits.** SaTeX does not work out where on a page things land. A float (a figure or table that LaTeX moves to a free spot) is assumed to fit where LaTeX first tries it (`page-one-arm`). When code asks where on the page a spot is (with `\pdfsavepos`), the answer is always the middle of the page (`position-assumed`). Both can differ from the PDF, and both are reported ([where floats and marks land](domains.md#where-floats-and-marks-land)).

### Work is reused as long as its inputs are the same

You get answers soon after an edit because SaTeX does not repeat work whose result cannot have changed. The hard part is knowing when that is so.

```tex
% a line of mine.sty
\@ifpackageloaded{xcolor}{\let\paint\textcolor}{\let\paint\@secondoftwo}
```

**Why it is hard.** An editor wants an answer after every key you press, and most of the work is the same as before. But the same code does not always do the same: the line above does one thing with `xcolor` loaded and another without.

**What SaTeX does.** Together with the result of a piece of code (its [effect](#running-reusing-or-summarizing-a-command)), SaTeX stores everything that code looked at and what it found there, here whether `xcolor` is loaded. It reuses the result only where all of that is still the same. It notes this while the code runs, not by looking at the source text. This applies to

- a single command call ([reusing calls](domains.md#calls-answered-from-an-earlier-run), [`calls.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/calls.rs)),
- a part of a package ([package caches](domains.md#package-caches), [`package_cache.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/package_cache.rs)),
- after an edit, the rest of the document: from the point where the state is the same as in the last run, the last run's result is taken over ([after an edit](domains.md#reanalyzing-after-an-edit), [`checkpoint.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/checkpoint.rs)).

**Limits.** The state is everything that decides what later lines do, such as definitions, registers and the labels seen so far. An edit that adds a `\label`, or changes a definition that is used further down, leaves the state different for the rest of the document. Then everything after the edit runs again.

### Linter, queries and editor share one result

The command line and your editor agree with each other because they all read the same run. In the example, a command of your own refers to a label.

```tex
\documentclass{article}
\newcommand\see[1]{\ref{#1}}
\begin{document}\see{sec:outro}\end{document}
```

**Why it is hard.** Line 3 refers to a label, but there is no `\ref` on it. A tool that only reads the text has to be told that `\see` means `\ref`, and every other tool has to be told again.

**What SaTeX does.** It runs the document once. The run sees that `\see` calls `\ref` and notes a reference to `sec:outro` on line 3. The linter therefore reports `undefined-reference` there. Queries and the editor ([language server](lsp.md)) read the same record. For each thing it notes, the record says whether it happens in every run or only on some paths, and a finding is an error only if it is certain ([when a finding is certain](domains.md#when-a-finding-is-certain)) ([`graph.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/analysis/graph.rs), [`facts.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/analysis/facts.rs)).

**Limits.** There are three exceptions.

- While you type, the editor shows some findings before the analysis has finished, and so does `satex lint` in the terminal. They come from a quick look at the text, which takes for granted that standard commands such as `\label` and `\ref` were not redefined (the assumption `early-standard-names`). A wrong one is withdrawn when the analysis is done ([`early.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/reports/src/linter/early.rs)).
- To find out which arguments a command takes, SaTeX also runs it on made-up arguments, in a copy that does not change the results for your document ([`probe.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/probe.rs)).
- `satex compile` makes the PDF with your installed LaTeX, not with SaTeX.
## The whole run

This picture shows the parts of SaTeX and the way your document goes through them.

![The architecture of SaTeX, from the files on disk to the editor](img/how-arch.svg)

SaTeX reads characters, groups them into tokens (command names and single characters), expands macros, carries out commands and typesets. All of these read and change the **state**: the definitions, registers, open groups and so on at this moment. Where SaTeX cannot decide a test, it copies the state, follows both copies and joins them again later. Every step adds to the record. In the picture, each box links to its section below.

| Part | Source | In detail |
|---|---|---|
| engine: TeX's built-in commands | [`crates/core/src/engine`](https://github.com/EagleoutIce/satex-analyzer/tree/main/crates/core/src/engine) | [what TeX does](../../SEMANTICS.md), [primitive coverage](primitive-coverage.md) |
| machine: runs the code on unknown values | [`crates/core/src/analysis/machine`](https://github.com/EagleoutIce/satex-analyzer/tree/main/crates/core/src/analysis/machine) | [abstract domains](domains.md), [the Lean model](formal-semantics.md) |
| record: what the run noted | [`crates/tex/src/analysis/graph.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/analysis/graph.rs), [`facts.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/analysis/facts.rs) | [stage 10](#10-definitions-and-uses) |
| stored results for reuse | [`crates/core/src/caches`](https://github.com/EagleoutIce/satex-analyzer/tree/main/crates/core/src/caches), [`package_cache.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/package_cache.rs) | [stage 12](#12-caches-and-edits) |
| what reads the record | [`crates/reports/src/linter`](https://github.com/EagleoutIce/satex-analyzer/tree/main/crates/reports/src/linter), [`crates/reports/src/queries`](https://github.com/EagleoutIce/satex-analyzer/tree/main/crates/reports/src/queries), [`crates/editor/src/lsp`](https://github.com/EagleoutIce/satex-analyzer/tree/main/crates/editor/src/lsp) | [lint rules](lints.md), [queries](queries.md), [in your editor](lsp.md), [types](types.md) |

The playground is the same program compiled to WebAssembly. Nothing you type there leaves the browser.

### The crates

This part is for people who change SaTeX. It shows the Rust libraries (crates) the program is split into and which needs which.

![The crates of SaTeX and which needs which. The linter, the editor and the comparison with TeX stand side by side](img/how-crates.svg)

An arrow points at what a crate needs. The lint rules, the editor and the comparison with real TeX do not need one another, so a change to a rule rebuilds neither the editor nor the interpreter.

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

Inside a crate, a module may only use modules of its own layer or below, so the analysis never depends on a lint rule. [`tests/it/interfaces.txt`](https://github.com/EagleoutIce/satex-analyzer/blob/main/tests/it/interfaces.txt) lists which modules each crate uses from the crates below it, and [`tests/it/layering.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/tests/it/layering.rs) which crates it may depend on. The command line tool also builds without the language server: `cargo build --no-default-features`. `scripts/check-install.sh` checks that SaTeX installs from its packages alone, as `cargo install` does on another machine.

## What SaTeX keeps track of

This section names the parts of the state, so that the stages below can say precisely what each step changes. You can skip the formulas and still follow the text.

A LaTeX run is in one state at each moment: the text still to read, the definitions and registers, the open groups and conditionals, and the material being typeset. SaTeX may follow several **paths** at once, one for each way an undecided test can go ([stage 5](#5-undecided-conditionals)). The rest of this page writes the state of one path as $`D = \langle I, S, G, C, M \rangle`$, and the record shared by all paths as $`\langle U, F \rangle`$. The record only grows. The letters are:

| Part | Holds | After line 7 of the example |
|---|---|---|
| $`I`$ [input](#1-characters) | the tokens and characters still to read, and where they come from | line 8 and the rest of the file |
| $`S`$ [store](#4-execution) | for each name its possible meanings, for each register its value, for each character its code | `\parity` is `odd` or `even`, `\stars` is 0..3 |
| $`G`$ [groups](#groups) | the open groups, each with the old values its end puts back | the group of `document` |
| $`C`$ [conditionals](#5-undecided-conditionals) | the open conditionals, and the undecided tests this path stands under | none: both arms of line 6 are joined |
| $`M`$ [mode](#8-typesetting) | the mode, and the boxes, lines and page being built | vertical mode: the paragraph starts on line 8 |
| $`U`$ [uses](#10-definitions-and-uses) | which use read which definition, and which test decided it | the uses of `\section` and `\label`, none yet of `\parity` |
| $`F`$ [facts](#11-lints-queries-and-editor-features) | calls, labels, files, typeset text, errors | the label `sec:intro` |

Where a value is unknown, the state holds everything it can be: a range of numbers, a set, a text with gaps. So one state $`D`$ of SaTeX stands for many real TeX states. $`\gamma(D)`$ is the set of those.

$`\mathbb{T}⟦c⟧(\sigma)`$ is what TeX does with the command $`c`$ in a real state $`\sigma`$, and $`\mathbb{A}⟦c⟧(D)`$ what SaTeX does with it. SaTeX is **sound** if its result includes everything TeX can do:

```math
\sigma \in \gamma(D) \quad\Longrightarrow\quad \mathbb{T}⟦c⟧(\sigma) \in \gamma\bigl(\mathbb{A}⟦c⟧(D)\bigr)
```

For `\stars` on line 7 this means: whichever of 0, 1, 2 or 3 the engine draws, it is within 0..3. A proof of this in the Lean proof language covers the commands listed in [PROOF-STATUS](../../semantics/PROOF-STATUS.md) ([`step_covered`](../../semantics/lean/Satex/Global.lean#Satex.Soundness.step_covered), [`AState.γ`](../../semantics/lean/Satex/Abstract.lean#Satex.Abstract.AState.γ)). It names the parts as TeX's source code does: `input` is $`I`$, `eqtb` is $`S`$, `save` is $`G`$, `cond` is $`C`$ and `modes` is $`M`$. It is about a model of SaTeX, not the program code ([the Lean model](formal-semantics.md)).

## Running, reusing or summarizing a command

A command does not always have to be run to know what it does. This section explains the three ways SaTeX gets its result, and the notation used in the stages.

Each stage below writes down what $`\mathbb{A}`$ does for its commands, naming only the parts that change. The notation:

| Notation | Meaning |
|---|---|
| $`D[S := \dots]`$ | $`D`$ with another store, the rest as before |
| $`t \cdot I`$ | input that starts with $`t`$ |
| $`S[x \mapsto v]`$ | the store with $`x`$ set to $`v`$ |
| $`U \oplus_C v`$ | the uses with the use $`v`$ added, and an edge `control-dependency` from $`v`$ to each test in $`C`$ |
| $`u \to d`$ | an edge: $`u`$ depends on $`d`$. The pictures draw it the other way, from the definition to its use |
| $`D_1 \sqcup D_2`$ | the join: one state that describes all that $`D_1`$ and $`D_2`$ describe |
| $`D_1 \mathbin{\nabla} D_2`$ | the widening: a join that gives up a bound that still moves, so a loop ends |

SaTeX does not always run a command again. Its **effect** $`e = \langle R, \Delta, \Gamma \rangle`$ is what a command or package did: $`R`$ is the names it **r**ead, with their values, $`\Delta`$ the **d**ifference it made to the definitions and registers, and $`\Gamma`$ what it added to the record. SaTeX gets an effect in one of three ways:

| | When | Result |
|---|---|---|
| **run it** | always possible | the command's own code is executed |
| **replay it** | the same code ran before, and every name it read still has the same value | the same result as running it, only faster ([reusing calls](domains.md#calls-answered-from-an-earlier-run), [package caches](domains.md#package-caches)) |
| **summarize it** | a loop or call on unknown values does not end by itself | includes what every run can do, less exact, and reported ([call summaries](domains.md#call-summaries), [learned effects](domains.md#effects-learned-from-earlier-calls)) |

A replay applies the difference $`\Delta`$ and copies the record entries $`\Gamma`$ to the place of the new call:

```math
\mathbb{A}⟦c⟧(D) = D\,[\,S := S[\Delta],\; U := U \cup \Gamma_{\text{moved}}\,] \qquad \text{if } S \text{ agrees with } R
```

## Where SaTeX learns what commands do

This section answers where the knowledge comes from, for example when a hover describes a command of some package.

SaTeX has no list of what LaTeX commands do. It knows TeX's built-in commands, and learns everything else by running or reading what is installed.

| Source | What it tells | Used by |
|---|---|---|
| [the primitives](primitive-coverage.md), [`crates/core/src/engine`](https://github.com/EagleoutIce/satex-analyzer/tree/main/crates/core/src/engine) | what TeX's own commands do, after [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web) and the engines' manuals | every stage |
| the LaTeX kernel, classes and packages | what all other commands do: their code is run | stages [3](#3-macro-expansion) and [4](#4-execution) |
| font metrics (`.tfm`, OpenType) and `\patterns` | the size of each character, where a word may break | stage [8](#8-typesetting) |
| the file database of the TeX installation | where a file is, which package it belongs to | `\input`, links to CTAN |
| the text of all installed packages | which package defines a name | the fix that adds a `\usepackage` |
| manuals and commented sources (`.dtx`) | what a command is for, and the page that documents it | hover, [`satex query explain`](queries.md#explain) |
| the `.bib` files of the project | keys and fields | citation lints and completion |

Only the built-in commands, the installed code, the fonts and the file database decide how the run goes, together with `satex.yaml` and the named assumptions, each of which is reported. The other sources are used to explain or to suggest.

### Documented sources

Package authors often write code and manual in one `.dtx` file, and SaTeX can check such a file as it is.

A `.dtx` file holds a package's code and its manual in one. SaTeX reads it twice.

![A .dtx read as written, and the files docstrip makes of it](img/how-products.svg)

The **documentation run** reads the `.dtx` as `latex` does when it typesets the manual. The **batch run** runs the real `docstrip.tex`, with the `.ins` files as input. Each file that writes, such as a `.sty`, is called a **product**. Each line of a product remembers the `.dtx` line it came from, so a problem in `my.sty` is shown on a line of `my.dtx`. A product that is a package, a class or a document is also run and linted on its own ([`literate.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/project/literate.rs), [`lint_products`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/reports/src/linter/mod.rs), [domains](domains.md)).

## 1. Characters

Everything starts with reading your files, and in TeX even this step depends on what ran before.

**Why it is hard.** TeX has no fixed syntax. Each character has a category code that says what it is: the start of a command, a brace, a letter. A document can change these codes while it runs, so the same text can read differently further on ([the syntax is not fixed](challenges.md#1-a-document-can-change-its-own-syntax)).

**What SaTeX does.** It does not parse the file in advance. Like TeX, it reads characters one by one with the codes that are in force at that moment ([`mouth.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/mouth.rs)). [Step 1](#run-1) shows line 1 split into tokens, each with its category code below it.

Reading the character $`c`$ at the front of the input $`I = c \cdot I'`$ gives the token $`(c, \mathrm{code}_S(c))`$ and the state $`D[I := I']`$. After `` \catcode`\$=0 `` the same text gives other tokens, because $`S`$ differs. In Lean: [`LineTok`](../../semantics/lean/Satex/Concrete.lean#Satex.Concrete.LineTok), [`alineTok_sound`](../../semantics/lean/Satex/Mouth.lean#Satex.Soundness.alineTok_sound).

**More:** [tokenizing](../../SEMANTICS.md#2-category-codes), [category codes as a domain](domains.md#category-codes).

## 2. Tokens

SaTeX groups the characters into units that TeX can act on. This is why a finding can point to the exact place in your file.

A token is a command name (control sequence) or a single character with its category code. From here on, SaTeX works with tokens. Characters are read again only from a file (`\input`, `\read`) and by `\scantokens`.
Each token remembers where it was read, so every later result can name its file, line and column. Each picture of the animation shows that place.

## 3. Macro expansion

Most commands you write are macros, which stand for other text. This stage replaces them, and so finds out what your commands really do.

**Why it is hard.** Most of LaTeX is macros, and packages are programs that define more of them ([packages are interpreters](challenges.md#5-packages-run-programs-written-in-tex)). A call does what the definition in force says when it runs, wherever that call is written ([code is data](challenges.md#2-macros-build-and-change-other-macros)).

**What SaTeX does.** It replaces a call by the macro's body, with the arguments filled in, and puts the body in front of the rest of the input ([SEMANTICS § 8](../../SEMANTICS.md#8-the-gullet)). It does this with the real code of the kernel, the class and the packages: [step 2](#run-2) runs `article.cls`, and "Step inside" in the animation shows its first steps. `satex trace` prints the calls:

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

For line 5, $`x`$ is `\section` and $`\bar t`$ is `Intro`. If $`x`$ has several possible meanings, each gets a path of its own, at most `limits.meaning_splits` times per command. Past that, the call is treated as unknown. In Lean: [`Expand`](../../semantics/lean/Satex/Concrete.lean#Satex.Concrete.Expand), [`MatchParams`](../../semantics/lean/Satex/Concrete.lean#Satex.Concrete.MatchParams).

**More:** [the gullet](../../SEMANTICS.md#8-the-gullet), [tracing a run](queries.md#trace), [stubs for a macro you want to model](../../SEMANTICS.md#16-stubs).

## 4. Execution

The commands left after expansion do the real work, such as defining a command or adding a word to a paragraph.

**Why it is hard.** All of TeX's settings are global and untyped: any command may change any register or definition, and a package may redefine what an earlier one set up ([global, untyped state](challenges.md#8-commands-change-settings-for-the-whole-document)).

**What SaTeX does.** A token that does not expand is carried out: it sets a register, defines a macro, opens a group or adds text to the paragraph ([SEMANTICS § 10](../../SEMANTICS.md#10-grouping-and-the-save-stack), [§ 11](../../SEMANTICS.md#11-base-types)). [Step 4](#run-4) stores the definition of `\rate`.

A definition $`d`$ of $`x`$ with the body $`b`$:

```math
\mathbb{A}⟦\texttt{\textbackslash def}\,x\{b\}⟧(D) = D \text{ with } \begin{cases} S := S[x \mapsto b] \\ G := G \text{ with the old } S(x) \text{ in the top group} & \text{if local} \\ U := U \oplus_C d, \quad d \xrightarrow{\text{side-effect-on-call}} v & \text{if a call } v \text{ made it} \end{cases}
```

In Lean: [`AState.assign`](../../semantics/lean/Satex/Abstract.lean#Satex.Abstract.AState.assign).

### Groups

A group is what `{…}` or an environment opens, and changes made inside it end with it. `\begin{document}` opens a group in [step 5](#run-5), and `\end{document}` closes it in [step 20](#run-20). A local assignment inside a group saves the old value, and the end of the group puts it back. So $`G`$ holds, for each open group, the values to restore at its end.

**More:** [what a name or register holds](domains.md#values-of-registers), [which primitives are followed exactly](primitive-coverage.md).

## 5. Undecided conditionals

A document may behave differently from one compile to the next, and this stage makes sure that no case is left out.

**Why it is hard.** A TeX run takes one **arm** of each `\if`. SaTeX has to answer for every run, also when a test is on a value it does not know ([unknown inputs everywhere](challenges.md#6-some-values-change-from-run-to-run)).

**What SaTeX does.** Line 6 tests a random number. SaTeX follows both arms, each on a path of its own ([step 7](#run-7) to [step 9](#run-9)). Starting the second path is called a **fork**. The number of forks at one place in a line is limited (`limits.site_forks`). At the `\fi` the two paths **join** into one state ([step 10](#run-10)). From then on `\parity` is `odd` or `even` ([`explore.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/explore.rs)).

```text
$ satex query typeset -f doc/src/wiki/how/example.tex
5:16  paragraph  1 Intro
8:2  paragraph  The draw is {even|odd}: {*…|}See 1 and ??.
10:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

`{even|odd}` means one of the two, `{*…|}` means any number of stars or none, and `??` is what TeX prints for a reference to a missing label. The [notation table](challenges.md) lists every such mark.

An undecided test $`t`$ gives one state per arm. Each stands under $`t`$, so everything it defines depends on $`t`$:

```math
\mathbb{A}⟦t⟧(D) = \{\, D\,[C := C \cdot t],\; D\,[C := C \cdot \neg t] \,\}
```

The two states join where both have the same input left, the same open groups and the same open conditionals. For each name, the joined state keeps what either path had:

```math
\mathbb{A}⟦\texttt{\textbackslash fi}⟧ = D_{\text{true}} \sqcup D_{\text{false}} \qquad \text{with } S(x) = S_{\text{true}}(x) \cup S_{\text{false}}(x), \quad C \text{ without } t
```

In Lean: [`branch_sound`](../../semantics/lean/Satex/Soundness.lean#Satex.Soundness.branch_sound), [`astate_join_sound`](../../semantics/lean/Satex/Soundness.lean#Satex.Soundness.astate_join_sound).

**More:** [the join](domains.md#the-join-in-general), [joins at `\fi`](domains.md#joins-at-fi), [names with several meanings](domains.md#commands-with-several-definitions), [where SaTeX is not exact](../../SEMANTICS.md#14-where-satex-is-not-exact).

## 6. Unknown values

When SaTeX does not know a value, it still keeps what it can, and that often settles a later test.

**What SaTeX does.** An unknown value keeps a type and a range ([unknown values](#unknown-values-cover-every-possible-run)). Line 7 stores a number from 0 to 3 in `\stars` ([step 11](#run-11)). A later test is decided if the range allows only one answer. Inside an arm, SaTeX knows more: in the true arm of `\stars>0` the number is 1..3 ([step 15](#run-15)).

| `\stars` before | test | true arm | false arm |
|---|---|---|---|
| 0..3 | `\stars>0` undecided | 1..3 | 0 |
| 1..3 | `\stars>0` decided | 1..3 | does not run |
| 0 | `\stars>0` decided | does not run | 0 |

Numbers are kept as ranges or small sets, text as the kind of characters it may hold, a command name as a set of meanings. The [domains page](domains.md) defines each of these and how they are joined. In Lean: [`Itv.compare`](../../semantics/lean/Satex/Abstract.lean#Satex.Abstract.Itv.compare), [`narrow_sound`](../../semantics/lean/Satex/Soundness.lean#Satex.Soundness.narrow_sound).

**More:** [unknown text](domains.md#unknown-text), [argument types](domains.md#argument-types), [where precision is lost](domains.md#where-precision-is-lost).

## 7. Loops and recursion

A loop whose count is unknown would run forever in an analysis, and this stage is how SaTeX still finishes.

**Why it is hard.** TeX has no loop statement that says how often it runs. A macro calls itself until a test fails, and the test may depend on a value nobody knows before the run ([termination is not structural](challenges.md#7-it-is-not-clear-when-a-loop-ends)).

**What SaTeX does.** `\rate` calls itself while `\stars` is positive ([step 13](#run-13) to [step 17](#run-17)). `\stars` is a random number from 0 to 3, so the number of passes is unknown. SaTeX goes through the loop pass by pass. After each pass it notes for every value all it can be by then: `\stars` is a number in the range 0..3, and the typeset text is any number of stars or none. It stops when another pass adds nothing new, so the result covers every number of passes. The run reports where this happened:

```text
$ satex query diagnostics -f doc/src/wiki/how/example.tex
severity     code            count  message                                     file            
imprecision  undecided-loop  2      \ifnum decides a loop and could not be de…  example.tex     @ example.tex:3:11
imprecision  undecided-loop  1      \ifnum decides a loop and could not be de…  example.tex     @ example.tex:3:11
assumption   page-one-arm    1      an undecided choice while a page is made …  latex.ltx       @ latex.ltx:20715:3
assumption   page-one-arm    1      an undecided choice while a page is made …  latex.ltx       @ latex.ltx:20717:7
assumption   clock-assumed   1      the document is assumed to be compiled at…  expl3-code.tex  @ expl3-code.tex:8203:38
```

`undecided-loop` on line 3 means that SaTeX could not tell how often this loop runs. Its result covers every count, so it says less than the result of one compile. The `assumption` rows list what SaTeX took for granted. `page-one-arm`: where it could not decide a test while LaTeX was building a page, it took one arm, so that floats fit. `clock-assumed`: the compile happens at a certain date and time. You need to act only if one of these is wrong for your document.

### A loop without a bound

Some loops have no highest count at all, and here SaTeX has to give up the exact value. In `grow.tex` the macro `\try` adds one to `\hits` as long as a random test comes out true. There is no largest value.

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

SaTeX does not follow the counter forever. After `limits.widen_after` passes (3 by default) in which the value still grew, it replaces the upper end of the value's range by TeX's largest number, 2147483647. This is called widening. The document then sets `Hits: ⟨any number⟩.`.

In symbols, $`D_n`$ is the state (all definitions, registers and so on) at the start of pass $`n`$, $`b`$ is the loop body and $`\mathbb{A}⟦b⟧(D)`$ the state after SaTeX runs $`b`$ from $`D`$. $`D_1 \sqcup D_2`$ (the join) is one state that covers both, and $`D_1 \nabla D_2`$ (the widening) does the same but raises a bound that keeps growing to the largest number:

```math
D_{n+1} = \begin{cases} D_n \sqcup \mathbb{A}⟦b⟧(D_n) & \text{in the first passes} \\ D_n \mathbin{\nabla} \mathbb{A}⟦b⟧(D_n) & \text{after } \texttt{limits.widen\_after} \text{ passes that grew} \end{cases}
```

Some loops are not ended by this. SaTeX then ends them in other ways, such as a limit on the number of steps one source line may take ([every loop stops](#every-loop-stops)). Two proofs about widening, written in the proof language Lean for a [model of SaTeX](formal-semantics.md), show that the loop result covers every run of the loop body and that a range is widened at most twice: [`loopHead_sound`](../../semantics/lean/Satex/Soundness.lean#Satex.Soundness.loopHead_sound), [`widen_chain_changes_le_two`](../../semantics/lean/Satex/Soundness.lean#Satex.Soundness.widen_chain_changes_le_two).

**More:** [the step limit of a line](domains.md#the-step-limit-of-a-line), [reusing what a macro did in earlier calls](domains.md#effects-learned-from-earlier-calls).

## 8. Typesetting

Documents can react to how large their own content is, so SaTeX has to compute sizes.

**Why it is hard.** LaTeX code asks how large things are. A test on the width of a word, or on how full a page is, decides what the document does next. An analysis that skips typesetting cannot decide such a test ([typesetting feeds back into control flow](challenges.md#4-tests-can-depend-on-the-typeset-result)).

**What SaTeX does.** It builds boxes, breaks paragraphs into lines and collects pages with TeX's rules, and keeps what a command can ask for: sizes, the last items of a list, line counts and how full the page is. It draws nothing and writes no PDF. This document measures a word and decides by its width:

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

SaTeX adds up the widths of the letters, which it reads from the same file as pdfTeX. This metrics file (`cmr10.tfm` here) lists the width, height and depth of every character of the font:

| | SaTeX | pdfTeX |
|---|---|---|
| Font | cmr10 | cmr10 |
| H | 7.50002pt | 7.50002pt |
| e | 4.44444pt | 4.44444pt |
| l | 2.77779pt | 2.77779pt |
| o | 5.00002pt | 5.00002pt |
| Hello | ⟦Hello⟧22.50005pt | 22.50005pt |
| 1cm | 28.45274pt | 28.45274pt |

In the output, `⟦Hello⟧` marks text that was put into a box, here to measure it. `Hello` is 22.50005pt wide, and 1cm is 28.45274pt, so the test is false and the document sets `narrow`.

- **Boxes.** A box has a width, a height and a depth. If everything in it is known, each is one number. If some text is unknown, each is a range.
- **Paragraphs.** SaTeX breaks lines the way TeX does, with the hyphenation patterns of the format. If part of the paragraph is unknown, it gives a range for the number of lines.
- **Pages.** As TeX does, SaTeX collects the finished lines into a page. When a page is complete, it runs the output routine, the macro code of LaTeX that adds header and footer and writes the page out. By default SaTeX breaks a page only where the document forces it, for example with `\newpage`. It reports this as the assumption `forced-page-breaks`.

Which page a float (a figure or table that LaTeX moves to a free spot) lands on is assumed too: it fits where LaTeX first tries it (assumption `page-one-arm`).

Boxes side by side add their widths and take the larger height and depth. A box `5pt` wide beside one of `2pt` to `4pt` is `7pt` to `9pt` wide. In the formula, the first box is between $`w_1`$ and $`w_1'`$ wide and between $`h_1`$ and $`h_1'`$ high, and the second one likewise:

```math
\text{width} = [w_1 + w_2,\ w_1' + w_2'], \qquad \text{height} = [\max(h_1, h_2),\ \max(h_1', h_2')]
```

The [model of SaTeX used for proofs](formal-semantics.md) knows box sizes as values ([`Abstract.lean`](../../semantics/lean/Satex/Abstract.lean#Satex.Abstract.AVal.γ)), but no lines or pages.

**More:** [boxes](domains.md#boxes), [line breaking](domains.md#paragraphs-and-line-breaking), [modes and sizes](domains.md#modes-and-box-dimensions), [where floats and marks land](domains.md#where-floats-and-marks-land), [`satex query typeset`](queries.md#typeset).

## 9. Files and rounds

References and tables of contents are only right after several LaTeX runs, so SaTeX repeats the run too.

**Why it is hard.** `\label` writes the section number to the `.aux` file, and `\ref` reads it back only on the next compile. So one compile is not the whole document. LaTeX has to be run until these files stop changing. Such a point, where one more step changes nothing, is called a fixpoint ([a document is a fixpoint computation](challenges.md#11-a-document-needs-several-runs)).

**What SaTeX does.** It does the same. One pass over the document is a **round**, and all rounds together are the **build**. SaTeX keeps the files it writes in memory and does not need an `.aux` file from LaTeX. Without an earlier SaTeX build to start from, the first round sees no `.aux` at all. Files LaTeX left on disk are read only with `load.build_files: true`.

Line 5 of the example writes the label `sec:intro`. The second round reads it, so the first reference on line 9 is `1` ([step 18](#run-18)). Nothing writes `sec:outro`, so the second stays `??` ([step 19](#run-19)).

| Round | knows at the start | writes |
|---|---|---|
| 1 | nothing | `sec:intro` is 1 |
| 2 | `sec:intro` is 1 | `sec:intro` is 1 |

Round 2 writes the same as round 1, so the build is done. With $`\mathcal{B}`$ for one round:

```math
\mathit{aux}_0 = \emptyset, \qquad \mathit{aux}_{n+1} = \mathcal{B}(\mathit{aux}_n), \qquad \text{done when } \mathit{aux}_{n+1} = \mathit{aux}_n
```

- **When another round runs.** Only if a change in a written file can matter: a line with a label, citation or macro that the last round used, or a file it looked for and did not find. A later round does not run again what would come out the same: once its state matches that of the round before, it takes over that round's result, up to the next place that reads something changed (`cache.rejoin`, on by default).
- **Values that keep moving.** If a line still changes after `limits.build_widen_after` rounds (2 by default), for example a page number that shifts, SaTeX lets the next round read a value that may be either. A page number that was 3 in one round and 4 in the next is read as 3 or 4. In the last round, a number that still moves is read as any number. It reports this as `build-widened`.
- **When the rounds stop.** After `limits.build_runs` rounds (4 by default) the build stops, even if files still change, and reports `build_runs`. You then see the findings of the last round.

Findings, queries and `satex trace` (the list of macro calls) show the last round. `satex lint -v` prints one line per round. The editor can show the findings of an early round, marked as provisional, while a long build is still running (`lsp.provisional`). The Lean model covers one round, not the build.

**More:** [files written in the run](domains.md#files-written-in-the-run), [`satex query files`](queries.md#files), [stepping through a run](queries.md#the-stepper).

## 10. Definitions and uses

This stage is what lets your editor jump from a command to the definition it really uses.

While it runs, SaTeX notes for each use of a command or value which definition it got. For a definition inside a conditional it also notes which test decides whether the definition happens ([`crates/tex/src/analysis/graph.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/analysis/graph.rs)). These links form a graph, drawn at the bottom of the animation at the top of the page. In [step 12](#run-12) the use of `\parity` on line 8 reads both definitions from line 6, and the random test decides which one applies (dashed). In [step 14](#run-14) the loop's test reads the value set on line 7, and in [step 16](#run-16) also the value `\advance` left.

Every edge is one the run really took, not one guessed from the source text. A use $`u`$ of a name $`x`$ gets an edge to each definition $`x`$ may have at that moment. In the formula, $`S(x)`$ is that set of definitions, $`U`$ the uses noted so far and $`\oplus_C`$ adds a use together with the tests it stands under (the [notation](#running-reusing-or-summarizing-a-command)):

```math
\mathbb{A}⟦u⟧(D) = D \text{ with }\; U := U \oplus_C u, \quad u \xrightarrow{\text{reads}} d \text{ for each } d \in S(x)
```

A [slice](queries.md#slice) of a name is everything you reach from it by following the edges, that is, what the name depends on. The graph is not part of the Lean model.

**More:** [dependencies](queries.md#dependencies), [several definitions of one name](queries.md#several-definitions), `satex query dependency-graph --format dot -f doc/src/wiki/how/example.tex` for the whole graph.

## 11. Lints, queries and editor features

This last stage is the one you see: the results of the run become findings, tables and help in the editor.

The linter, the queries and the editor all read the result of the same build. None of them runs your document again. There are [three exceptions](#linter-queries-and-editor-share-one-result): findings shown while you type, finding out which arguments a command takes (SaTeX runs the command on made-up arguments), and `satex compile`.

```text
$ satex lint --format compact -f doc/src/wiki/how/example.tex
example.tex:3:27: info primitive-tex-command `\advance` is plain TeX, and LaTeX has its own interface for this
example.tex:9:4: warning missing-nonbreaking-space missing tie before the reference: an ordinary space lets the line break there
example.tex:9:5: info bare-reference `\ref{sec:intro}` sets only the number of a section, not what it numbers
example.tex:9:24: warning missing-nonbreaking-space missing tie before the reference: an ordinary space lets the line break there
example.tex:9:25: warning undefined-reference the run defines no label `sec:outro`
```

- **Lints** are rules that report problems ([lint rules](lints.md)). A finding is an error only if it happens in every possible compile. If it depends on an undecided test or an assumption, it is a warning. If SaTeX lost track of a value before it ([gap](queries.md#gaps)), it is only info ([when a finding is certain](domains.md#when-a-finding-is-certain)). On line 9 `sec:outro` has no label in any run, so this warning is certain.
- **Queries** print what SaTeX found out as tables or JSON ([queries](queries.md)). The `diagnostics` query shows TeX's own error messages and the places where SaTeX approximated or assumed something.
- **Editor features** come from the language server ([language server](lsp.md)). What it offers at a place depends on the kind of text there, such as a color or a length ([editor plugins](type-plugins.md)).
- **The PDF.** SaTeX computes the text of a document and a range for its number of pages. For a PDF, `satex compile` runs your installed LaTeX and uses what SaTeX found to explain the log ([command line](cli.md)).

## 12. Caches and edits

Running the LaTeX kernel and your packages takes time, and an editor asks again after every key. So SaTeX stores results in a **cache** on disk and runs again only what an edit can change. A cached result is meant to equal the result of a full run. Tests check this, but it is not proven. One exception: with the default setting `clock: now` (the document sees the current date and time), a stored result keeps the date of the run that stored it, and the `clock-assumed` row names that date.

![The caches, what each one is keyed on, when it is stale and how a run uses it](img/how-caches.svg)

A cached result is used again only if nothing it depends on changed: the SaTeX version, the analysis settings, your TeX installation and the files it read. The date and the job name are not part of this check. Where your code reads them, they are compared like any other value.

| Cache | Holds | Used for |
|---|---|---|
| kernel | the state after `latex.ltx` was read | the start of every run |
| package index | which names each installed package defines and loads | suggestions for `load.expect`, checked by a run |
| packages | what each part of a package file (a run of its lines) did, and every value it looked at | repeating that effect when the values are the same |
| saved states | the state at some lines of your document | starting the run after an edit from there |
| whole result | the complete analysis | answering at once if nothing changed, or only a comment |

If a check fails, SaTeX reads the file again and stores the new result. [Configuration](configuration.md#format-and-package-caches) lists the settings. The same package can behave differently depending on what was loaded before it, so it is stored with what it saw ([`package_cache.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/package_cache.rs)).

### The run after an edit

The example below shows which parts of a small document run again when you change one word.

![An edit in line 5, the saved state before it, and the state that meets the last run](img/how-edit.svg)

This example has three pages. The edit changes `World` on line 5:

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
| kernel, class, lines 1 to 3 | not run | a saved state after line 3 holds all they did |
| lines 4 to 6 | run again | they come after the last saved state before the edit |
| after line 6 | SaTeX compares the new state with the old one | TeX has just finished the page that holds the edited text |
| lines 7 to 12 | not run | the state is the same as before, and so is the rest of the file |

The state is everything a later line can see: definitions, open groups and conditionals, the paragraph and page being built ([`checkpoint.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/checkpoint.rs), `Machine::differs_from`). If only a name differs that the old run never used after this point, the rest is still reused.

A changed word usually changes the state only until its paragraph or page ends. A new `\label` or a new command changes what later lines see, so the run goes on to the end. `satex cache` shows what is stored. An unchanged document is answered from the stored result without running anything ([`document.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/caches/document.rs)).

**More:** [after an edit, step by step](domains.md#reanalyzing-after-an-edit), [package caches](domains.md#package-caches), [what invalidates a cache](../../SEMANTICS.md#15-caches).
