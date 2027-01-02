<!-- generated from doc/src/wiki/how-satex-works.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# How SaTeX works

SaTeX finds mistakes in a LaTeX document without making its PDF. It runs your code and the code of every package the way TeX does. Where a value is only known at compile time, such as a random number or the date, it keeps every value it can be, so it also sees what a text search and a single compile miss.

![SaTeX runs the example line by line](img/how-run.svg)

The animation runs this page's example, ten lines of LaTeX, one step per picture:

- The labels on top show which stage is at work.
- Blue marks what the step changed. Violet marks what SaTeX could not decide, with the possibilities listed.
- The right column shows the definitions and values, the middle the text still to read with its file and line, the bottom which command used which definition.

On the site, hover over any part to see what it is. Links such as [step 10](#run-10) jump to one picture.

## The core ideas

| Idea | What you get |
|---|---|
| [SaTeX runs the real LaTeX code](#3-macro-expansion) | A command from any package does what it does in LaTeX. SaTeX needs no description of a package. |
| [An unknown value stands for all it can be](#6-unknown-values) | The answer holds whatever the date or a random number turns out to be. |
| [An undecided `\if` is followed both ways](#5-undecided-conditionals) | No arm is forgotten, and after the `\fi` the rest is usually analyzed once. |
| [Every loop stops](#7-loops-and-recursion) | You get an answer also for a loop with no known end. |
| [Boxes are measured, but no page is drawn](#8-typesetting) | A test on the width of a word is decided from its real width. |
| [Work is reused while its inputs stay the same](#12-caches-and-edits) | After an edit, only what the edit can change runs again. |
| [One run answers everything](#11-lints-queries-and-editor-features) | Linter, queries and editor agree with each other. |

One such run of the document, from the first line to the last, notes which command used which definition, which labels there are, which text was typeset and which errors occurred. These notes are the **record**.

SaTeX promises that nothing a compile can do is left out. This is called [soundness](domains.md#soundness-invariant). Where it cannot keep a value exact, its answer may include values that no compile has. Where it cannot even do that, it takes something for granted and says so by name, as an **assumption**. [`satex query diagnostics`](queries.md#diagnostics) lists both. The places where the promise is not kept yet are the [known limits](domains.md#known-limits).

## The whole run

SaTeX reads characters, groups them into tokens, expands macros, carries out commands and typesets. All of these read and change the **state**, and every step adds to the record. In the picture, each box links to its section below. The playground is the same program compiled to WebAssembly, and nothing you type there leaves the browser.

![The architecture of SaTeX, from the files on disk to the editor](img/how-arch.svg)

### The crates

For people who change SaTeX, this shows the Rust libraries (crates) of the program.

![The crates of SaTeX and which needs which. The linter, the editor and the comparison with TeX stand side by side](img/how-crates.svg)

An arrow points at what a crate needs, and an edit rebuilds the crate and everything above it. Lint rules, editor and the comparison with real TeX do not need one another, so a change to a rule rebuilds neither the editor nor the analysis.

| Crate | What it is |
|---|---|
| [`satex-analyzer`](../../src) | Static analyzer for TeX/LaTeX: lints, explains, slices and caches documents by interpreting the real kernel |
| [`satex-cli`](../../crates/cli) | Commands of `satex`, their output and the server of `satex gui` |
| [`satex-editor`](../../crates/editor) | Language server: diagnostics, hovers, completion, renames and fixes in an editor |
| [`satex-rules`](../../crates/rules) | Lint rules, one function each over an analysis |
| [`satex-reports`](../../crates/reports) | Reads an analysis: queries, and what a lint rule and its fix are |
| [`satex-core`](../../crates/core) | Runs a document on known and unknown values, joins its paths and keeps the result: definitions, uses, facts |
| [`satex-tex`](../../crates/tex) | What TeX works with: tokens, values, the environment, fonts, the record of a run, configuration and installed files |
| [`satex-base`](../../crates/base) | Helpers and shared collections that know nothing of TeX |
| [`satex-docs`](../../crates/docs) | Writes the README and the wiki pages from their templates (for developers, not published) |
| [`satex-oracle`](../../crates/oracle) | Compares SaTeX with real TeX runs (for developers, not published) |

Inside a crate, a module may only use modules of its own layer or below, so the analysis never depends on a lint rule ([`tests/it/layering.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/tests/it/layering.rs)).

## What SaTeX keeps track of

The formulas in the stages use this notation. You can skip them and still follow the text.

SaTeX may follow several **paths** at once, one for each way an undecided test can go ([stage 5](#5-undecided-conditionals)). The state of one path is $`D = \langle I, S, G, C, M \rangle`$, and the record shared by all paths is $`\langle U, F \rangle`$. The record only grows.

| Part | Holds | After line 7 of the example |
|---|---|---|
| $`I`$ [input](#1-characters) | the tokens and characters still to read, and where they come from | line 8 and the rest of the file |
| $`S`$ [store](#4-execution) | for each name its possible meanings, for each register its value, for each character its code | `\parity` is `odd` or `even`, `\stars` is 0..3 |
| $`G`$ [groups](#groups) | the open groups, each with the old values its end puts back | the group of `document` |
| $`C`$ [conditionals](#5-undecided-conditionals) | the open conditionals, and the undecided tests this path stands under | none: both arms of line 6 are joined |
| $`M`$ [mode](#8-typesetting) | the mode, and the boxes, lines and page being built | vertical mode: the paragraph starts on line 8 |
| $`U`$ [uses](#10-definitions-and-uses) | which use read which definition, and which test decided it | the uses of `\section` and `\label`, none yet of `\parity` |
| $`F`$ [facts](#11-lints-queries-and-editor-features) | calls, labels, files, typeset text, errors | the label `sec:intro` |

Where a value is unknown, the state holds everything it can be. So one state $`D`$ of SaTeX stands for many real TeX states, and $`\gamma(D)`$ is the set of those. $`\mathbb{T}[\![c]\!](\sigma)`$ is what TeX does with the command $`c`$ in a real state $`\sigma`$, and $`\mathbb{A}[\![c]\!](D)`$ what SaTeX does with it. SaTeX is **sound** if its result includes everything TeX can do:

```math
\sigma \in \gamma(D) \quad\Longrightarrow\quad \mathbb{T}[\![c]\!](\sigma) \in \gamma\bigl(\mathbb{A}[\![c]\!](D)\bigr)
```

A proof in the Lean proof language covers the commands listed in [PROOF-STATUS](../../semantics/PROOF-STATUS.md) ([`step_covered`](../../semantics/lean/Satex/Global.lean#Satex.Soundness.step_covered), [`AState.γ`](../../semantics/lean/Satex/Abstract.lean#Satex.Abstract.AState.γ)). It is about a [model of SaTeX](formal-semantics.md), so it shows that the method is right, not that the program code follows it. Tests also compare SaTeX's final values with pdfTeX runs that use several random seeds ([`oracle`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/oracle/src/lib.rs)).

| Notation | Meaning |
|---|---|
| $`D[S := \dots]`$ | $`D`$ with another store, the rest as before |
| $`t \cdot I`$ | input that starts with $`t`$ |
| $`S[x \mapsto v]`$ | the store with $`x`$ set to $`v`$ |
| $`U \oplus_C v`$ | the uses with the use $`v`$ added, and an edge `control-dependency` from $`v`$ to each test in $`C`$ |
| $`u \to d`$ | an edge: $`u`$ depends on $`d`$. The pictures draw it the other way, from the definition to its use |
| $`D_1 \sqcup D_2`$ | the join: one state that describes all that $`D_1`$ and $`D_2`$ describe |
| $`D_1 \mathbin{\nabla} D_2`$ | the widening: a join that gives up a bound that still moves, so a loop ends |

## 1. Characters

TeX has no fixed syntax. Each character has a **category code** that says what it is: the start of a command, a brace, a letter. A document can change these codes while it runs, so the same text can read differently further on ([example](challenges.md#1-a-document-can-change-its-own-syntax)).

So SaTeX does not parse the file in advance. Like TeX, it reads one character at a time with the codes in force at that moment ([`mouth.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/mouth.rs)). [Step 1](#run-1) shows line 1 of the example split into tokens, each with its category code below it.

Reading the character $`c`$ at the front of the input $`I = c \cdot I'`$ gives the token $`(c, \mathrm{code}_S(c))`$ and the state $`D[I := I']`$. After `` \catcode`\$=0 `` the same text gives other tokens, because $`S`$ differs. In Lean: [`LineTok`](../../semantics/lean/Satex/Concrete.lean#Satex.Concrete.LineTok), [`alineTok_sound`](../../semantics/lean/Satex/Mouth.lean#Satex.Soundness.alineTok_sound).

**More:** [tokenizing](../../SEMANTICS.md#2-category-codes), [category codes as a domain](domains.md#category-codes).

## 2. Tokens

A token is a command name (control sequence) or a single character with its category code. From here on SaTeX works with tokens, and reads characters again only from a file (`\input`, `\read`) and by `\scantokens`. Each token remembers where it was read, so every finding can name its file, line and column.

## 3. Macro expansion

Most commands are macros, which stand for other text. No list says what each one does. A class defines `\section`, your document may change it, and a package may change it again:

```tex
\documentclass{article}
\let\old\section \def\section#1{\old{#1!}}
\begin{document}\section{Intro}\end{document}
```

Line 2 keeps the original command as `\old` and defines `\section` anew: it calls `\old` with a `!` added to the title. SaTeX needs no knowledge of this, because it runs the code in force. It replaces each call by the macro's body with the arguments filled in, and reads on. So the heading is typeset as `1 Intro!`.

SaTeX is a TeX engine of its own. The built-in commands (primitives) of TeX, e-TeX, pdfTeX, XeTeX, LuaTeX and pTeX (for Japanese) are written into it, after [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web) and the engines' manuals ([primitive coverage](primitive-coverage.md)). Everything else comes from the files of your TeX installation: `latex.ltx`, the class, the packages. `satex trace` prints the calls, and "Step inside" in the animation shows the first steps of `article.cls` ([step 2](#run-2)).

A call $`v`$ of $`x`$ with the arguments $`\bar t`$, where $`S(x)`$ is a macro with the body $`b`$ defined at $`d`$:

```math
\mathbb{A}[\![x\,\bar t\,]\!](D) = D \text{ with } \begin{cases} I := b[\bar t / \#] \cdot I \\ U := U \oplus_C v, \quad v \xrightarrow{\text{expands}} d, \quad v \xrightarrow{\text{argument}} \bar t \end{cases}
```

In the example, $`x`$ is `\section` and $`\bar t`$ is `Intro`. If $`x`$ has several possible meanings, each gets a path of its own, up to a limit. Past it, the call is treated as unknown. In Lean: [`Expand`](../../semantics/lean/Satex/Concrete.lean#Satex.Concrete.Expand), [`MatchParams`](../../semantics/lean/Satex/Concrete.lean#Satex.Concrete.MatchParams).

**Arguments.** Where a command ends is also decided while it runs, since it may look at the next character ([example](challenges.md#3-how-many-arguments-a-command-takes-is-decided-while-it-runs)). SaTeX reads arguments as TeX does. Of text it does not know, it still remembers which kinds of characters it can hold, so some tests can be decided. After a `\catcode` change to an unknown character, `\`, `{`, `}` and `%` are assumed to keep their category (`analysis.assume_unknown_char_catcode`). This is wrong for a document that really changes one of them that way.

You can replace a macro by a short description of what it does, a [stub](../../SEMANTICS.md#16-stubs), in `satex.yaml`. None is set by default.

**More:** [the gullet](../../SEMANTICS.md#8-the-gullet), [tracing a run](queries.md#trace).

## 4. Execution

A token that does not expand is carried out: it sets a register, defines a macro, opens a group or adds text to the paragraph. All settings are global or bound to a group, and none has a type, so any command may change what an earlier one set up. SaTeX keeps them as TeX does ([SEMANTICS § 10](../../SEMANTICS.md#10-grouping-and-the-save-stack), [§ 11](../../SEMANTICS.md#11-base-types)). [Step 4](#run-4) stores the definition of `\rate`. A definition $`d`$ of $`x`$ with the body $`b`$:

```math
\mathbb{A}[\![\texttt{\textbackslash def}\,x\{b\}]\!](D) = D \text{ with } \begin{cases} S := S[x \mapsto b] \\ G := G \text{ with the old } S(x) \text{ in the top group} & \text{if local} \\ U := U \oplus_C d, \quad d \xrightarrow{\text{side-effect-on-call}} v & \text{if a call } v \text{ made it} \end{cases}
```

In Lean: [`AState.assign`](../../semantics/lean/Satex/Abstract.lean#Satex.Abstract.AState.assign).

Code can also run later than where it is written, with `\aftergroup`, `\afterassignment` or hooks ([example](challenges.md#13-code-runs-later-than-where-it-is-written)). SaTeX remembers such commands and runs them when TeX would. After an error it repairs the input as TeX does, reports the error with its line and goes on ([example](challenges.md#14-an-error-does-not-end-the-run)).

### Groups

A group is what `{…}` or an environment opens, and local changes made inside it end with it. So $`G`$ holds, for each open group, the values to restore at its end. `\begin{document}` opens a group in [step 5](#run-5), and `\end{document}` closes it in [step 20](#run-20).

**More:** [what a name or register holds](domains.md#values-of-registers), [which primitives are followed exactly](primitive-coverage.md).

## 5. Undecided conditionals

A TeX run takes one **arm** of each `\if`. When SaTeX cannot know which, it follows both. In this example `\pdfuniformdeviate 2` draws 0 or 1, and `\ifodd` is true for 1:

```tex
\ifodd\pdfuniformdeviate 2 \def\way{up}\else \def\way{down}\fi
Go \way.
\bye
```

SaTeX runs each arm on a path of its own. Starting the second path is called a **fork**. At the `\fi` the two paths **join** into one state, so ten such tests in a row do not give 1024 runs. A value that both arms left alike stays exact. `\way` has both meanings, and line 2 is typeset as `Go {down|up}.`, that is, "Go up." or "Go down." If only one arm defines a name, the name is that definition or undefined afterwards ([`explore.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/explore.rs)).

An undecided test $`t`$ gives one state per arm. Each stands under $`t`$, so everything it defines depends on $`t`$:

```math
\mathbb{A}[\![t]\!](D) = \{\, D\,[C := C \cdot t],\; D\,[C := C \cdot \neg t] \,\}
```

The two states join where both have the same input left, the same open groups and the same open conditionals:

```math
\mathbb{A}[\![\texttt{\textbackslash fi}]\!] = D_{\text{true}} \sqcup D_{\text{false}} \qquad \text{with } S(x) = S_{\text{true}}(x) \cup S_{\text{false}}(x), \quad C \text{ without } t
```

In Lean: [`branch_sound`](../../semantics/lean/Satex/Soundness.lean#Satex.Soundness.branch_sound), [`astate_join_sound`](../../semantics/lean/Satex/Soundness.lean#Satex.Soundness.astate_join_sound).

What can be lost:

- Which values belonged to the same arm. If one arm sets `\a` to 1 and `\b` to `one`, and the other sets them to 2 and `two`, SaTeX remembers the pairs only up to a limit.
- Exactness, when too many paths pile up. SaTeX then joins early or gives up a result as unknown, and reports it. A line that keeps forking is reported as `site-forks-widened`, and SaTeX records everything either arm could change. The [limits](configuration.md#configurable-limits-for-the-analysis) set how many paths are kept.
- Text, in one case that breaks the promise of soundness: if one path is inside a paragraph and the other between paragraphs, the typeset text SaTeX reports may miss some of it ([known limits](domains.md#known-limits)).

**More:** [the join](domains.md#the-join-in-general), [joins at `\fi`](domains.md#joins-at-fi), [names with several meanings](domains.md#commands-with-several-definitions), [where SaTeX is not exact](../../SEMANTICS.md#14-where-satex-is-not-exact).

## 6. Unknown values

A document reads things that are not written in it: random numbers, the date, the job name, files that may be missing. SaTeX has to answer for every run, so it keeps what the value can be. Here `\pdfuniformdeviate 4` draws a number from 0 to 3 and stores it in the counter `\n`:

```tex
\newcount\n \n=\pdfuniformdeviate 4
\ifnum\n<9 small\else large\fi
\bye
```

SaTeX writes `\n` as 0..3. So `\ifnum\n<9` is true in every run, and SaTeX typesets `small`. A test also narrows the value inside its arms: after `\ifnum\n>0`, `\n` is 1..3 in the true arm and 0 in the false one.

In the same way a number can be a small set, unknown text is a kind of characters, and a command name may have several meanings. A range holds every value a run can give, and an error that SaTeX calls certain happens in every run, apart from the assumptions and the known limits ([`value.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/value.rs), [`env.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/env.rs)). In Lean: [`Itv.compare`](../../semantics/lean/Satex/Abstract.lean#Satex.Abstract.Itv.compare), [`narrow_sound`](../../semantics/lean/Satex/Soundness.lean#Satex.Soundness.narrow_sound).

**More:** [unknown text](domains.md#unknown-text), [argument types](domains.md#argument-types), [where precision is lost](domains.md#where-precision-is-lost).

## 7. Loops and recursion

TeX has no loop statement. A macro calls itself until a test fails, and the test may depend on a value nobody knows before the run. In this document `\try` draws 0 or 1 with `\pdfuniformdeviate 2`. On a 1 it adds one to the counter `\hits` and calls itself again (`\expandafter` closes the test with `\fi` first). So there is no highest count. The first test, `\ifnum\hits<0 \relax\fi`, does nothing (`\relax` is the empty command). It is there so that `satex trace` prints what `\hits` can be at the start of each pass.

```tex
\documentclass{article}
\newcount\hits
\def\try{\ifnum\hits<0 \relax\fi \ifnum\pdfuniformdeviate 2>0
  \advance\hits1 \expandafter\try\fi}
\begin{document}
Go. \try
Hits: \the\hits.
\end{document}
```

![A counter without an upper bound, pass by pass](img/how-grow.svg)

SaTeX follows the loop for `limits.widen_after` passes (3 by default). If the upper end moved in each of them, SaTeX replaces it by TeX's largest number, 2147483647. This is called **widening**. Each number is judged on its own: one that stops moving keeps its exact range, even if another one in the same loop is widened.

Here the lower end has to go too. `\advance` does not check for overflow, so one more than 2147483647 is -2147483648 ([tex.web § 1238](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web)). The next pass can therefore hold any number, and SaTeX typesets `Hits: ⟨any number⟩.`. The run reports the place:

```text
$ satex query diagnostics -f doc/src/wiki/how/grow.tex
severity     code                count  message                                 file            
imprecision  undecided-loop      1      \ifnum decides a loop and could not b…  grow.tex        @ grow.tex:3:10
imprecision  undecided-loop      1      \ifnum decides a loop and could not b…  grow.tex        @ grow.tex:3:34
imprecision  undecided-loop      2      \ifnum decides a loop and could not b…  grow.tex        @ grow.tex:3:34
assumption   forced-page-breaks  1      the page fills or may fill here, and …  grow.tex        @ grow.tex:8:15
assumption   clock-assumed       1      the document is assumed to be compile…  expl3-code.tex  @ expl3-code.tex:8203:38
```

`undecided-loop` means that SaTeX could not tell how often this loop runs. Its result covers every count, so it says less than the result of one compile. The `assumption` rows list what SaTeX took for granted, and you need to act only if one of them is wrong for your document:

- `forced-page-breaks`: for page numbers and floats a page breaks only where the document forces it, although the text here may fill one. `satex query typeset` shows where pdfTeX would break it.
- `page-one-arm`: at a test it could not decide while LaTeX was building a page, it took one arm, so that floats fit.
- `clock-assumed`: the compile happens at a certain date and time.

In symbols, $`D_n`$ is the state at the start of pass $`n`$, $`b`$ is the loop body, $`D_1 \sqcup D_2`$ (the join) is one state that covers both, and $`D_1 \nabla D_2`$ (the widening) does the same but raises a bound that keeps growing to the largest number:

```math
D_{n+1} = \begin{cases} D_n \sqcup \mathbb{A}[\![b]\!](D_n) & \text{in the first passes} \\ D_n \mathbin{\nabla} \mathbb{A}[\![b]\!](D_n) & \text{after } \texttt{limits.widen\_after} \text{ passes that grew} \end{cases}
```

In Lean, a [model of SaTeX](formal-semantics.md) shows that the loop result covers every run of the body and that a range is widened at most twice: [`loopHead_sound`](../../semantics/lean/Satex/Soundness.lean#Satex.Soundness.loopHead_sound), [`widen_chain_changes_le_two`](../../semantics/lean/Satex/Soundness.lean#Satex.Soundness.widen_chain_changes_le_two).

Widening is not the only way out:

- A command that already ran a few times at the same place is not run again when its arguments are unknown. SaTeX assigns what the earlier calls assigned, combined so that it covers each of them, and reports `call-summarized` ([`calls.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/calls.rs)).
- A source line that takes too many steps is cut off. What the rest of the line could assign is unknown from then on, and SaTeX reads on (`line-budget-cut`, [`stepping.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/stepping.rs)).
- A run that exceeds its limit on steps, time or memory stops early and reports `budget-exhausted`.

A cut relies on assumptions. For example, SaTeX assumes that the skipped rest of a line writes nothing more to a file the document has open (`region-writes`), and misses those lines if it would have. A problem that may come only from lost exactness is reported as a warning or note instead of an error ([when a finding is certain](domains.md#when-a-finding-is-certain)). The [limits](configuration.md#configurable-limits-for-the-analysis) can be changed.

**More:** [the step limit of a line](domains.md#the-step-limit-of-a-line), [reusing what a macro did in earlier calls](domains.md#effects-learned-from-earlier-calls).

## 8. Typesetting

A test on the width of a word, or on how full a page is, decides what the document does next. An analysis that skips typesetting cannot decide such a test ([typesetting feeds back into control flow](challenges.md#4-tests-can-depend-on-the-typeset-result)).

So SaTeX builds boxes, breaks paragraphs into lines and collects pages with TeX's rules, and keeps what a command can ask for: sizes, the last items of a list, line counts and how full the page is. It draws nothing and writes no PDF. This document measures a word and decides by its width:

```tex
\documentclass{article}
\newsavebox\word
\newdimen\size
\begin{document}
\sbox\word{Hello}\size=\wd\word
\ifdim\size>1cm wide\else narrow\fi
\end{document}
```

![Line 5 stores the width of the box, line 6 compares it with 1cm](img/how-size.svg)

`\newsavebox\word` names a box and `\newdimen\size` a length. `\sbox\word{Hello}` puts `Hello` into the box without printing it. TeX keeps three sizes of a box: `\wd\word` is its width, `\ht\word` its height above the line and `\dp\word` its depth below it. Line 5 stores the width in `\size`, and line 6 compares it with 1cm.

SaTeX gets the width as TeX does, from the sizes of each letter in the metrics file of the font (`cmr10.tfm` here), which pdfTeX reads too. The widths add up (the last digit is rounded), and for height and depth the largest letter counts. A font may also move some pairs of letters closer together, but not the ones in `Hello`:

| Text | last letter adds | width so far | height so far | depth so far |
|---|---|---|---|---|
| H | 7.50002pt | 7.50002pt | 6.83331pt | 0.0pt |
| He | 4.44444pt | 11.94446pt | 6.83331pt | 0.0pt |
| Hel | 2.77779pt | 14.72224pt | 6.94444pt | 0.0pt |
| Hell | 2.77779pt | 17.50003pt | 6.94444pt | 0.0pt |
| Hello | 5.00002pt | 22.50005pt | 6.94444pt | 0.0pt |

1cm is 28.45274pt. `22.50005pt` is less, so `\ifdim\size>1cm` is false and the document typesets `narrow`.

When a part is unknown, its sizes are ranges, and SaTeX calculates with both ends. Here `\tail` is `p` or `lo`, by a random number, so the box holds `Help` or `Hello`:

```tex
\documentclass{article}
\newsavebox\word
\newcommand\tail{\ifnum\pdfuniformdeviate2=0 p\else lo\fi}
\begin{document}
\sbox\word{Hel\tail}

\noindent \ifdim\wd\word>1cm wide\else narrow\fi

\noindent \ifdim\wd\word>20pt long\else short\fi

\noindent \ifdim\wd\word>21pt long\else short\fi
\end{document}
```

The sizes of the parts and of the two possible words are:

| Text | width | height | depth |
|---|---|---|---|
| Hel | 14.72224pt | 6.94444pt | 0.0pt |
| p | 5.55557pt | 4.30554pt | 1.94444pt |
| lo | 7.7778pt | 6.94444pt | 0.0pt |
| Help | 20.27782pt | 6.94444pt | 1.94444pt |
| Hello | 22.50005pt | 6.94444pt | 0.0pt |

So `\wd\word` lies between 20.27782pt and 22.50005pt. `\dp\word` lies between 0.0pt and 1.94444pt. The height is 6.94444pt either way, because the `l` is the tallest letter in both words. A range is enough to decide a test when all of it lies on one side:

| Test | Where the range of the width lies | SaTeX's answer |
|---|---|---|
| `\wd\word>1cm` | all below 28.45274pt | false |
| `\wd\word>20pt` | all above 20pt | true |
| `\wd\word>21pt` | 21pt lies inside | undecided, so it prints `{long|short}` |

Boxes side by side add their widths and take the larger height and depth, both for the lower and for the upper end. Lines and pages are built from such boxes ([`mode.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/engine/mode.rs), [`linebreak.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/engine/linebreak.rs)):

- **Paragraphs.** SaTeX breaks lines the way TeX does, with the hyphenation patterns of the format. If part of the paragraph is unknown, it gives a range for the number of lines.
- **Pages.** SaTeX collects the lines into a page and, when it is complete, runs the output routine, the code of LaTeX that adds header and footer. By default it breaks a page only where the document forces it, for example with `\newpage`, and reports `forced-page-breaks` where a page may be full. `satex query typeset` shows that place as `page 1 → 2 by here`. Page numbers after it may be larger in the PDF, and floats that did not fit wait until `\clearpage`.

SaTeX does not work out where on a page things land. A float (a figure or table that LaTeX moves to a free spot) is assumed to fit where LaTeX first tries it (`page-one-arm`). Code that asks for a position with `\pdfsavepos` always gets the middle of the page (`position-assumed`). See [where floats and marks land](domains.md#where-floats-and-marks-land).

**More:** [boxes](domains.md#boxes), [line breaking](domains.md#paragraphs-and-line-breaking), [modes and sizes](domains.md#modes-and-box-dimensions), [`satex query typeset`](queries.md#typeset).

## 9. Files and rounds

`\label` writes the section number to the `.aux` file, and `\ref` reads it back only on the next compile. LaTeX has to run until these files stop changing ([example](challenges.md#11-a-document-needs-several-runs)).

SaTeX does the same. One run over the document is a **round**, and all rounds together are the **build**. It keeps the files it writes in memory and needs no `.aux` file from LaTeX. Without an earlier SaTeX build, the first round sees none. Files that LaTeX left on disk are read only with `load.build_files: true`.

Line 5 of the example writes the label `sec:intro`. The second round reads it, so the first reference on line 9 is `1` ([step 18](#run-18)). Nothing writes `sec:outro`, so the second stays `??` ([step 19](#run-19)).

| Round | knows at the start | writes |
|---|---|---|
| 1 | nothing | `sec:intro` is 1 |
| 2 | `sec:intro` is 1 | `sec:intro` is 1 |

Round 2 writes the same as round 1, so the build is done.

- **When another round runs.** Only if a change in a written file can matter: a line with a label, citation or macro that the last round used, or a file it looked for and did not find. A later round does not run again what would come out the same: once its state matches that of the round before, it takes over that round's result, up to the next place that reads something changed (`cache.rejoin`, on by default).
- **Values that keep moving.** If a line still changes after `limits.build_widen_after` rounds (2 by default), for example a page number that shifts, SaTeX lets the next round read a value that may be either. A page number that was 3 in one round and 4 in the next is read as 3 or 4. In the last round, a number that still moves is read as any number. It reports this as `build-widened`.
- **When the rounds stop.** After `limits.build_runs` rounds (4 by default) the build stops, even if files still change, and reports `build_runs`. You then see the findings of the last round.

Findings, queries and `satex trace` (the list of macro calls) show the last round. `satex lint -v` prints one line per round. The editor can show the findings of an early round, marked as provisional, while a long build is still running (`lsp.provisional`).

Programs outside TeX are not run. SaTeX writes the `.bbl` file itself from your `.bib` files and the bibliography style ([`plugins/bib`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/plugins/bib/mod.rs)). For BibTeX it runs your `.bst` file. It writes the `.ind` file as makeindex does, with the style and options that `$makeindex` in `latexmkrc` names, or `JOB.mst`. Where it cannot follow a style, the file is unknown. After a `\write18` that your settings allow to run, the files that the command names as output are unknown. If it names none, any file may hold unknown text from then on. Lua code in LuaTeX documents is run, but it only reads files. Writes and program starts are noted, not done.

### Documented sources

Package authors often write code and manual in one `.dtx` file. SaTeX can check such a file as it is, and reads it twice.

![A .dtx read as written, and the files docstrip makes of it](img/how-products.svg)

The **documentation run** reads the `.dtx` as `latex` does when it typesets the manual. The **batch run** runs the real `docstrip.tex`, with the `.ins` files as input. Each file that writes, such as a `.sty`, is called a **product**. Each line of a product remembers the `.dtx` line it came from, so a problem in `my.sty` is shown on a line of `my.dtx`. A product that is a package, a class or a document is also run and linted on its own ([`literate.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/project/literate.rs), [`lint_products`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/reports/src/linter/mod.rs), [domains](domains.md)).

**More:** [files written in the run](domains.md#files-written-in-the-run), [`satex query files`](queries.md#files), [stepping through a run](queries.md#the-stepper).

## 10. Definitions and uses

While it runs, SaTeX notes for each use of a command or value which definition it got. For a definition inside a conditional it also notes which test decides whether the definition happens ([`crates/tex/src/analysis/graph.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/analysis/graph.rs)). These links are what lets your editor jump from a command to the definition it really uses. They form a graph, drawn at the bottom of the animation at the top of the page. In [step 12](#run-12) the use of `\parity` on line 8 reads both definitions from line 6, and the random test decides which one applies (dashed). In [step 14](#run-14) the loop's test reads the value set on line 7, and in [step 16](#run-16) also the value `\advance` left.

Every edge is one the run really took, not one guessed from the source text. A use $`u`$ of a name $`x`$ gets an edge to each definition $`x`$ may have at that moment. In the formula, $`S(x)`$ is that set of definitions, $`U`$ the uses noted so far and $`\oplus_C`$ adds a use together with the tests it stands under (the [notation](#what-satex-keeps-track-of)):

```math
\mathbb{A}[\![u]\!](D) = D \text{ with }\; U := U \oplus_C u, \quad u \xrightarrow{\text{reads}} d \text{ for each } d \in S(x)
```

A [slice](queries.md#slice) of a name is everything you reach from it by following the edges, that is, what the name depends on.

**More:** [dependencies](queries.md#dependencies), [several definitions of one name](queries.md#several-definitions), `satex query dependency-graph --format dot -f doc/src/wiki/how/example.tex` for the whole graph.

## 11. Lints, queries and editor features

The command line and your editor agree with each other because all answers come from the record of one build. A tool that only reads the text would need to be told what your own commands do. Here `\see` is defined to call `\ref`:

```tex
\documentclass{article}
\newcommand\see[1]{\ref{#1}}
\begin{document}\see{sec:outro}\end{document}
```

Line 3 has no `\ref` on it. The run sees that `\see` calls `\ref` and notes a reference to `sec:outro` on that line. The linter therefore reports `undefined-reference` there ([`graph.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/analysis/graph.rs), [`facts.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/analysis/facts.rs)).

- **Lints** are rules that report problems ([lint rules](lints.md)). A finding is an error only if it happens in every possible compile. If it depends on an undecided test or an assumption, it is a warning. If SaTeX lost track of a value before it ([gap](queries.md#gaps)), it is only info ([when a finding is certain](domains.md#when-a-finding-is-certain)).
- **Queries** print what SaTeX found as tables or JSON ([queries](queries.md)).
- **Editor features** come from the language server ([language server](lsp.md)). What it offers depends on the kind of text at a place, such as a color or a length ([editor plugins](type-plugins.md)). To explain and suggest, it also reads the text of installed packages (which one defines a name), manuals and `.dtx` sources (what a command is for) and your `.bib` files. These do not change how the run goes.
- **The PDF.** `satex compile` runs your installed LaTeX and uses what SaTeX found to explain the log ([command line](cli.md)).

Two things do not wait for the run or go beyond it:

- While you type, the editor and `satex lint` show some findings early. They come from a quick look at the text that takes for granted that commands such as `\label` were not redefined (`early-standard-names`). A wrong one is withdrawn when the analysis is done ([`early.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/reports/src/linter/early.rs)).
- To find out which arguments a command takes, SaTeX also runs it on made-up arguments, in a copy that does not change your results ([`probe.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/probe.rs)).

## 12. Caches and edits

Running the LaTeX kernel and your packages takes time, and an editor asks again after every key. So SaTeX stores results in a **cache** on disk and runs again only what an edit can change. A cached result is meant to equal the result of a full run. Tests check this, but it is not proven. With the default setting `clock: now` (the document sees the current date and time), a stored result that used the date is shown only while that part of the date is the same: one with `\today` until midnight, one with `\time` for a minute. A package that only stores the time, as TikZ does for its random numbers, does not count.

SaTeX stores, with the result of a piece of code, everything that code looked at and what it found there. It reuses the result only where all of that is still the same. For example, this line of a package does one thing with `xcolor` loaded and another without:

```tex
% a line of mine.sty
\@ifpackageloaded{xcolor}{\let\paint\textcolor}{\let\paint\@secondoftwo}
```

With `xcolor`, `\paint` means `\textcolor`. Without it, `\paint{red}{Hi}` drops the color and prints `Hi`. So the stored result of this line notes whether `xcolor` was loaded.

Such a result is called an **effect** $`e = \langle R, \Delta, \Gamma \rangle`$: $`R`$ is the names the code **r**ead, with their values, $`\Delta`$ the **d**ifference it made to the definitions and registers, and $`\Gamma`$ what it added to the record. Replaying it applies $`\Delta`$ and copies $`\Gamma`$ to the place of the new call:

```math
\mathbb{A}[\![c]\!](D) = D\,[\,S := S[\Delta],\; U := U \cup \Gamma_{\text{moved}}\,] \qquad \text{if } S \text{ agrees with } R
```

This serves a single call ([reusing calls](domains.md#calls-answered-from-an-earlier-run)) and a part of a package ([package caches](domains.md#package-caches)).

![The caches, what each one is keyed on, when it is stale and how a run uses it](img/how-caches.svg)

A cached result is used again only if nothing it depends on changed: the SaTeX version, the analysis settings, your TeX installation and the files it read. The date and the job name are not part of this check. Where your code reads them, they are compared like any other value. [Configuration](configuration.md#format-and-package-caches) lists the settings ([`package_cache.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/package_cache.rs)).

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

SaTeX saved its state after line 3 and after line 6, so it runs only lines 4 to 6 again. TeX has then just finished the page with the edited text, and the state after line 6 is the same as last time. So lines 7 to 12 are taken from the last run.

The state is everything a later line can see: definitions, open groups and conditionals, the paragraph and page being built ([`checkpoint.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/checkpoint.rs), `Machine::differs_from`). If only a name differs that the old run never used after this point, the rest is still reused.

A changed word usually changes the state only until its paragraph or page ends. A new `\label` or a new command changes what later lines see, so the run goes on to the end. `satex cache` shows what is stored. An unchanged document is answered from the stored result without running anything ([`document.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/caches/document.rs)).

**More:** [after an edit, step by step](domains.md#reanalyzing-after-an-edit), [package caches](domains.md#package-caches), [what invalidates a cache](../../SEMANTICS.md#15-caches).
