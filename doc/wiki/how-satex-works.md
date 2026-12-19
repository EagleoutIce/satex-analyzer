<!-- generated from doc/src/wiki/how-satex-works.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# How SaTeX works

SaTeX runs a document the way TeX does, but on values that may be unknown, and keeps a record of what happened.
Every finding, query answer and editor feature is read from that record.
This page follows one small document through each stage and then names the [ideas](#ideas-and-contributions) behind the design.
The other pages are the reference for one stage each.

```mermaid
flowchart TB
  subgraph run["Run the document as TeX does"]
    direction LR
    s1["1 characters"]:::src --> s2["2 tokens"]:::src --> s3["3 expansion"]:::exact --> s4["4 commands<br/>change state"]:::exact
  end
  subgraph sound["Where one run cannot know"]
    direction LR
    s5["5 both arms,<br/>then a join"]:::open --> s6["6 unknown<br/>values"]:::open --> s7["7 loops end<br/>by a summary"]:::open
  end
  subgraph use["Keep and use what happened"]
    direction LR
    s8["8 graph of<br/>definitions and uses"]:::out --> s9["9 lints, queries,<br/>editor, PDF side"]:::out --> s10["10 caches,<br/>after an edit"]:::out
  end
  run --> sound --> use
  classDef src fill:#eef0f2,stroke:#8a8f98,color:#1f2328
  classDef exact fill:#dcfce7,stroke:#22c55e,color:#1f2328
  classDef open fill:#ffedd5,stroke:#f97316,color:#1f2328
  classDef out fill:#dbeafe,stroke:#3b82f6,color:#1f2328
```

*In words:* three rows of stages. SaTeX reads [1 characters](#1-characters-and-category-codes) into [2 tokens](#2-tokens), [3 expands macros](#3-macro-expansion) and [4 runs the commands that change state](#4-commands-that-change-state). Where a real run depends on something the analysis cannot know, it [5 takes both arms and joins them](#5-both-arms-of-an-undecided-conditional), [6 computes with unknown values](#6-unknown-values) and [7 ends loops by a summary](#7-loops-and-recursion). It records an [8 graph of definitions and uses](#8-the-graph-of-definitions-and-uses), [9 answers from it](#9-results-read-off-the-run) and [10 reuses earlier work](#10-caches-and-the-run-after-an-edit).

Colors in the pictures: grey is source text, green is exact, orange is undecided or unknown, blue is a result.
Every label that shows data of the example is taken from the output of a `satex` command when this page is generated. The command is shown below its picture.

## The running example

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

Line 8 draws a random number, so no analysis can know which arm a run takes. Line 10 draws another one, and the loop of line 4 runs that many times. Line 12 refers to a label that does not exist.

## 1. Characters and category codes

TeX has no fixed syntax. Each character has a category code that says what it is: an escape character, a brace, a letter, a parameter sign. A document can change the codes while it runs ([SEMANTICS § 2](../../SEMANTICS.md#2-category-codes)).
So SaTeX does not parse the file first. It reads characters with the codes in force at that moment, as TeX's mouth does ([`src/analysis/machine/mouth.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/machine/mouth.rs)).

```mermaid
flowchart LR
  line["#92;def#92;greet#35;1{Hello, #35;1!}"]:::src
  cs["cs #92;def<br/>cs #92;greet"]:::exact
  st["char #35; cat 6<br/>char { cat 1"]:::exact
  tx["char H cat 11<br/>char , cat 12"]:::exact
  line -->|"read with the<br/>codes in force"| cs --> st --> tx
  classDef src fill:#eef0f2,stroke:#8a8f98,color:#1f2328
  classDef exact fill:#dcfce7,stroke:#22c55e,color:#1f2328
  classDef open fill:#ffedd5,stroke:#f97316,color:#1f2328
  classDef out fill:#dbeafe,stroke:#3b82f6,color:#1f2328
```

*In words:* line 1 becomes a row of tokens, six of them shown. `\def` and `\greet` are control sequences. `#` has code 6 (parameter), `{` code 1 (group start), `H` code 11 (letter) and `,` code 12 (other).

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

## 2. Tokens

A token is a control sequence or a character with its code. From here on TeX never looks at the file's characters again, only at tokens.
The tokens of line 1 above are all there is to the definition of `\greet`: a parameter `#1` and a body.
A token also remembers where it was read, so every later result can name its line and column.

## 3. Macro expansion

A macro call is replaced by the macro's body, with the arguments put in ([SEMANTICS § 8](../../SEMANTICS.md#8-the-gullet)). The body becomes new input, so there is nothing to return from.
SaTeX expands with TeX's own rules and with the definition in force at the call.

```mermaid
flowchart LR
  use["#92;greet{World}"]:::src
  body["#92;greet takes 1<br/>body: Hello, #35;1!"]:::exact
  text["Hello, World!"]:::exact
  use -->|"looks up"| body -->|"body replaces<br/>the call"| text
  classDef src fill:#eef0f2,stroke:#8a8f98,color:#1f2328
  classDef exact fill:#dcfce7,stroke:#22c55e,color:#1f2328
  classDef open fill:#ffedd5,stroke:#f97316,color:#1f2328
  classDef out fill:#dbeafe,stroke:#3b82f6,color:#1f2328
```

*In words:* the call on line 7 looks up `\greet`, which takes one argument, and is replaced by the body with `World` in place of `#1`.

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

## 4. Commands that change state

A token that does not expand is executed: it assigns a register, defines a macro, opens a group, adds text to the paragraph ([SEMANTICS § 10](../../SEMANTICS.md#10-grouping-and-the-save-stack), [§ 11](../../SEMANTICS.md#11-base-types)).
The store of meanings and values is the program's whole state, and the document rewrites it as it runs.

```mermaid
flowchart LR
  c1["#92;newcount#92;stars"]:::src -->|"executes"| v1["#92;stars: register<br/>value 0"]:::exact
  c2["#92;def#92;greet#35;1{Hello, #35;1!}"]:::src -->|"executes"| v2["#92;greet: macro<br/>takes 1"]:::exact
  subgraph store["the store later lines read"]
    v1
    v2
  end
  classDef src fill:#eef0f2,stroke:#8a8f98,color:#1f2328
  classDef exact fill:#dcfce7,stroke:#22c55e,color:#1f2328
  classDef open fill:#ffedd5,stroke:#f97316,color:#1f2328
  classDef out fill:#dbeafe,stroke:#3b82f6,color:#1f2328
```

*In words:* `\newcount\stars` leaves a register named `\stars` with the value 0. `\def\greet` leaves a macro with one argument. Later lines read both from the store.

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

## 5. Both arms of an undecided conditional

Line 8 tests a random number. A TeX run takes one arm. SaTeX must answer for every run, so it takes both arms, each on a path of its own ([`src/analysis/machine/explore.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/machine/explore.rs), `Machine::branch`).
Paths that reach the same place are joined into one. A value both arms left alike stays exact. A value they left different becomes a set: here `\parity` has two definitions.

```mermaid
flowchart TB
  test(["#92;ifodd#92;pdfuniformdeviate ⇒ undecided"]):::open
  a["#92;def#92;parity{odd}"]:::src
  b["#92;def#92;parity{even}"]:::src
  use["line 9<br/>#92;parity ⇒ even<br/>#92;parity ⇒ odd"]:::exact
  join["join: #92;parity has 2 definitions"]:::open
  text["even or odd:<br/>The draw is {even|o·dd}."]:::out
  test -->|"true arm"| a --> join
  test -->|"false arm"| b --> join
  join --> use --> text
  classDef src fill:#eef0f2,stroke:#8a8f98,color:#1f2328
  classDef exact fill:#dcfce7,stroke:#22c55e,color:#1f2328
  classDef open fill:#ffedd5,stroke:#f97316,color:#1f2328
  classDef out fill:#dbeafe,stroke:#3b82f6,color:#1f2328
```

*In words:* the test is undecided. One path defines `\parity` as `odd`, the other as `even`. They join after the `\fi`, where `\parity` has two definitions. The use on line 9 expands each, and the typeset text holds both words as a choice.

```text
$ satex query typeset -f doc/src/wiki/how/example.tex
6:16  paragraph  1 Intro
7:14  paragraph  Hello, World! The draw is {even|o·dd}. {*…|}See 1 and ??.
7:14  page  page 1 → 2 maybe by here
13:15  page  page 1–2
13:15  assumption  forced-page-breaks
assumption  page-one-arm
assumption  clock-assumed
```

`{even|o·dd}` is a choice, and `·` a possible hyphen. The [notation table](challenges.md) lists every mark. How arms join inside an `\edef` and how many paths a place may start is in [SEMANTICS § 14](../../SEMANTICS.md#14-where-satex-is-not-exact).

## 6. Unknown values

A value no analysis can know keeps a type and a range instead of becoming "anything". Line 10 stores a number from 0 to 3 in `\stars`.
A test on it is decided where the range allows and undecided where it does not. An arm that is taken narrows the range.

```mermaid
flowchart LR
  set["#92;stars=#92;pdfuniformdeviate 4"]:::src -->|"stores a range"| test(["#92;ifnum#92;stars#62;0"]):::open
  test --> t["0..3 #62; 0: true"]:::open
  test --> f["0..3 #62; 0: false"]:::open
  classDef src fill:#eef0f2,stroke:#8a8f98,color:#1f2328
  classDef exact fill:#dcfce7,stroke:#22c55e,color:#1f2328
  classDef open fill:#ffedd5,stroke:#f97316,color:#1f2328
  classDef out fill:#dbeafe,stroke:#3b82f6,color:#1f2328
```

*In words:* after line 10 `\stars` is the range 0..3. The test `\stars>0` can be true and can be false, so both arms run.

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

## 7. Loops and recursion

`\rate` calls itself while `\stars` is positive. With an unknown count the loop has no fixed number of passes, and following every pass would never end.
SaTeX follows a loop for a few rounds, joins the rounds, and then widens what still changes (`limits.widen_after`). The result stands for every number of passes.

```mermaid
flowchart LR
  p1["pass 1<br/>0..3 #62; 0: true"]:::open --> p2["pass 2<br/>0..2 #62; 0: true"]:::open
  p2 -->|"rounds joined, then widened"| d["undecided-loop"]:::open
  d --> text["any number of stars:<br/>{*…|}"]:::out
  classDef src fill:#eef0f2,stroke:#8a8f98,color:#1f2328
  classDef exact fill:#dcfce7,stroke:#22c55e,color:#1f2328
  classDef open fill:#ffedd5,stroke:#f97316,color:#1f2328
  classDef out fill:#dbeafe,stroke:#3b82f6,color:#1f2328
```

*In words:* the first pass tests 0..3, the second 0..2. The rounds are joined and reported as `undecided-loop`. The typeset text is one or more stars, or none.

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

- A call seen twice with unknown arguments is summarized by its effect, and the third call applies the summary instead of running the body ([call summaries](domains.md#call-summaries-what-a-call-did-twice)).
- Every step is charged to the source line being read. Past `limits.line_steps` the line's expansion is cut, its effect is over-approximated and reported, and reading goes on with the next line.

Every run therefore ends, whatever the document does. The rows above are of severity `imprecision` and `assumption`: SaTeX says where a result is wider than a real run's.

## 8. The graph of definitions and uses

While it runs, SaTeX records which use read which definition and which test a definition stands under ([`src/analysis/graph.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/graph.rs)).
The graph describes what the run did, not the source text. Every edge is one the run took.

```mermaid
flowchart LR
  l8c1("#92;ifodd<br/>line 8:1"):::use
  l8c28["#92;parity<br/>line 8:28"]:::definition
  l8c50["#92;parity<br/>line 8:50"]:::definition
  l9c13("#92;parity<br/>line 9:13"):::use
  l8c28 -->|"control-dependency"| l8c1
  l8c50 -->|"control-dependency"| l8c1
  l9c13 -->|"reads"| l8c28
  l9c13 -->|"reads"| l8c50
  classDef definition fill:#dbeafe,stroke:#3b82f6,color:#1f2328
  classDef use fill:#eef0f2,stroke:#8a8f98,color:#1f2328
```

*In words:* the use of `\parity` on line 9 reads both definitions of line 8. Each definition depends on the `\ifodd` test of line 8.

The loop of line 4, with the count set on line 10 and the call on line 11:

```mermaid
flowchart LR
  l4c1["#92;rate<br/>line 4:1"]:::definition
  l4c11("#92;ifnum<br/>line 4:11"):::use
  l4c17("#92;stars<br/>line 4:17"):::use
  l4c27["#92;stars<br/>line 4:27"]:::definition
  l4c56("#92;rate<br/>line 4:56"):::use
  l10c1["#92;stars<br/>line 10:1"]:::definition
  l11c1("#92;rate<br/>line 11:1"):::use
  l4c17 -->|"reads"| l4c27
  l4c17 -->|"reads"| l10c1
  l4c27 -->|"control-dependency"| l4c11
  l4c27 -->|"reads"| l4c27
  l4c27 -->|"reads"| l10c1
  l4c56 -->|"reads"| l4c1
  l11c1 -->|"reads"| l4c1
  l11c1 -->|"expands"| l4c11
  l11c1 -->|"expands"| l4c17
  l11c1 -->|"expands"| l4c27
  l11c1 -->|"expands"| l4c56
  classDef definition fill:#dbeafe,stroke:#3b82f6,color:#1f2328
  classDef use fill:#eef0f2,stroke:#8a8f98,color:#1f2328
```

*In words:* the call of `\rate` on line 11 reads the definition on line 4 and expands to the test, the `\advance` and the inner call. The count read at 4:17 comes from line 10 or from the `\advance` at 4:27, which depends on the test.

Both pictures are the part of `satex dependencies -f doc/src/wiki/how/example.tex` on the named lines. A [slice](queries.md#slice) walks these edges.

## 9. Results read off the run

Nothing below runs the document again. Each is a view of the facts and the graph one run left.

```mermaid
flowchart LR
  run["one run:<br/>facts and graph"]:::exact
  run --> lint["lint<br/>12:25: warning undefined-reference"]:::out
  run --> query["queries<br/>macro #92;parity in scope at 9:1"]:::out
  run --> editor["editor<br/>the same over the language server"]:::out
  run --> pdf["PDF side<br/>page 1–2"]:::out
  classDef src fill:#eef0f2,stroke:#8a8f98,color:#1f2328
  classDef exact fill:#dcfce7,stroke:#22c55e,color:#1f2328
  classDef open fill:#ffedd5,stroke:#f97316,color:#1f2328
  classDef out fill:#dbeafe,stroke:#3b82f6,color:#1f2328
```

*In words:* one run feeds four consumers. The lint reports the missing label of line 12. `satex scope` lists `\parity` as visible on line 9. The language server serves the same answers to an editor. The page count is a range.

```text
$ satex lint --format compact -f doc/src/wiki/how/example.tex
example.tex:12:25: warning undefined-reference no `\label{sec:outro}` anywhere in the document
example.tex:4:27: info primitive-tex-command `\advance` is plain TeX, and LaTeX has its own interface for this
example.tex:12:24: warning missing-nonbreaking-space missing tie before the reference: an ordinary space lets the line break there
example.tex:12:4: warning missing-nonbreaking-space missing tie before the reference: an ordinary space lets the line break there
example.tex:12:5: info bare-reference `\ref{sec:intro}` sets only the number of a section, not what it numbers
```

- **Lints** are rules over the facts ([lint rules](lints.md)). A finding on an undecided path or after an assumption says so, and is a warning, not an error ([when a finding is certain](domains.md#when-a-finding-is-certain)).
- **Queries** print the facts as records ([queries](queries.md)).
- **Editor features** are the language server, a facade over lints and queries ([language server](lsp.md)). Its offers at a place follow the type the run gave the text there ([type plugins](type-plugins.md)).
- **The PDF side.** SaTeX computes the text a document typesets and a range for its pages. It writes no PDF. `satex compile` builds with the installed engine and explains the log by what the run found ([command line](cli.md)).

## 10. Caches and the run after an edit

Running the real kernel and packages costs time, so SaTeX keeps what a run did and reuses it only where that is provably the same.

```mermaid
flowchart TB
  subgraph first["a first run"]
    direction LR
    k["kernel cache<br/>once per installation<br/>and engine"]:::out --> p["package caches<br/>one per class<br/>and package"]:::out --> d["document run<br/>saves its state<br/>as it reads"]:::exact
  end
  subgraph next["the run after an edit"]
    direction LR
    r["resume at the last<br/>state before the edit"]:::exact --> c["run the<br/>changed part"]:::exact --> m["states meet:<br/>reuse the last run's rest"]:::out
  end
  first -->|"edit"| next
  classDef src fill:#eef0f2,stroke:#8a8f98,color:#1f2328
  classDef exact fill:#dcfce7,stroke:#22c55e,color:#1f2328
  classDef open fill:#ffedd5,stroke:#f97316,color:#1f2328
  classDef out fill:#dbeafe,stroke:#3b82f6,color:#1f2328
```

*In words:* the kernel is read once per installation and engine, each class and package once. A document run saves its state from time to time. After an edit the next run resumes at the last saved state before the edit and runs the changed part. When its state equals the last run's at the same place, the rest of the last run is reused.

This picture shows no data of the example: what a cache holds belongs to the machine, and `satex cache` prints it.

- A package cache is a chain of segments. A segment is replayed only if the state agrees with what it read when it was recorded ([`src/analysis/machine/package_cache.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/machine/package_cache.rs)).
- An unchanged document under unchanged settings and files is served from its stored run and executes nothing ([`src/caches/document.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/caches/document.rs)).
- After an edit nothing is approximated: the result is the full run's ([after an edit](domains.md#after-an-edit-the-last-runs-rest), [`src/analysis/machine/checkpoint.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/machine/checkpoint.rs)).
- The files a build writes (`.aux`, `.toc`, `.bbl`) live in a virtual file system, and SaTeX repeats the run until they settle, as a build tool does ([challenge 11](challenges.md#11-a-document-is-a-fixpoint-computation)).

A cache never changes an answer ([SEMANTICS § 15](../../SEMANTICS.md#15-caches)).

# Ideas and contributions

Each idea below names the problem, what tools usually do, what SaTeX does, and what that costs.

## By kind of tool

| | reads | follows macros and `\catcode` | answers for | typesets |
|---|---|---|---|---|
| Line and pattern linters ([ChkTeX](https://www.nongnu.org/chktex/), lacheck) | the source text. lacheck leaves out `.sty` files | [ChkTeX](https://www.nongnu.org/chktex/): no | the text as written | no |
| Parsers ([TexLab](https://github.com/latex-lsp/texlab), [unified-latex](https://github.com/siefkenj/unified-latex), tree-sitter grammars) | the source text, into a syntax tree | no. unified-latex: not in general | the text as written | no |
| TeX engines (pdfTeX, XeTeX, LuaTeX) | the document, the kernel, the packages | yes, exactly | one run with one set of inputs | yes |
| Classic abstract interpretation | a program whose syntax is fixed before the analysis | has neither | every run, by over-approximation | has no such step |
| SaTeX | the document, the kernel, the packages | yes, by TeX's rules | every run, by over-approximation | only as far as a test reads it |

The same as other tools:

- It follows [ChkTeX](https://www.nongnu.org/chktex/)'s warnings where they apply. The [coverage table](../chktex-coverage.md) lists the rule for each.
- It follows TeX's rules for reading, expanding and executing, primitive by primitive ([primitive coverage](primitive-coverage.md)). Where every value is known and the primitive is modelled exactly, the result is the engine's.
- It uses the standard tools of abstract interpretation: a lattice per kind of value, a join where paths meet, widening where a loop does not settle ([domains](domains.md)).
- It speaks the Language Server Protocol, like any language server.

Where SaTeX is weaker:

- **Speed.** A linter that reads lines and a parser do less work per document. An engine is also faster: a plain command costs SaTeX tens of times what it costs pdfTeX ([direction](challenges.md#direction)).
- **It needs the packages.** The kernel and the packages a document loads must be available to be run, from an installation or a bundle.
- **No PDF.** Typesetting is modelled only where a conditional reads it. The page is the engine's job.
- **Precision.** An answer for every run is wider than any one run. Findings at a stated limit can be false alarms.
- **Engines.** LuaTeX's primitives are covered least ([primitive coverage](primitive-coverage.md)).

## The ideas

### Run the document instead of matching its text

- **Problem.** The meaning of a character or command is decided while the document runs. `\catcode` and `\def` change it.
- **Usual approach.** Match patterns in the source, or parse it with a fixed grammar and a list of known commands.
- **SaTeX.** Mouth, gullet and stomach as in TeX, over abstract values. A user macro, an environment built with `\csname` and a changed catcode are followed like any other code.
- **Cost.** A run costs more than a scan. The first run on an installation reads the kernel, which takes 10 to 20 seconds.
- **More.** [Stages 1 to 4](#1-characters-and-category-codes), [`src/analysis/machine.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/machine.rs), [what TeX does](../../SEMANTICS.md).

### The real kernel and packages

- **Problem.** A LaTeX document is mostly library code. A small one runs hundreds of thousands of lines of it.
- **Usual approach.** Describe the common commands by hand: their arguments and what they do.
- **SaTeX.** It reads `latex.ltx`, the class and the packages from the installation and runs them. A package is understood from its code that ran. No list of known packages is involved.
- **Cost.** Time, which caches reduce.
- **More.** [Stage 10](#10-caches-and-the-run-after-an-edit), [challenge 5](challenges.md#5-packages-are-interpreters), [stubs](../../SEMANTICS.md#16-stubs).

### Every choice is taken and the arms are joined

- **Problem.** A run depends on what an analysis cannot know: the clock, random numbers, files of an earlier run.
- **Usual approach.** An engine takes the one arm its inputs give. A classic abstract interpreter joins at the merge points of a control-flow graph it has before it starts.
- **SaTeX.** TeX has no such graph before it runs. Each arm runs as a path. Paths join where they stand at the same place with the same input, conditionals and groups, and at the `\fi` both arms close.
- **Cost.** Paths multiply where arms leave different code. Bounds on forks per place turn that into an over-approximation.
- **More.** [Stage 5](#5-both-arms-of-an-undecided-conditional), [`src/analysis/machine/explore.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/machine/explore.rs), [the join](domains.md#the-join-in-general).

### Unknown values keep a type

- **Problem.** One unknown value read by library code, digit by digit, would make everything after it unknown.
- **Usual approach.** Intervals for numbers, and a single "unknown" for the rest.
- **SaTeX.** The same intervals, and typed unknowns for what TeX adds: digits that carry their range through text, a text of a character class, a name with a set of meanings, a box with a size range.
- **Cost.** Many domains, each with a join that must be sound. They fill the longest page of this wiki.
- **More.** [Stage 6](#6-unknown-values), [`src/engine/value.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/value.rs), [domains](domains.md).

### Every run ends

- **Problem.** Loops are recursion through expansion, and their length may depend on an unknown.
- **Usual approach.** Widening at the loop heads a control-flow graph names.
- **SaTeX.** A place that branches again is a loop head, found while running. Rounds are joined and widened. Repeated calls are summarized by their effect. A budget per source line ends what is left, with a report.
- **Cost.** A summary loses the exact count, and a cut line loses its exact effect.
- **More.** [Stage 7](#7-loops-and-recursion), [`src/analysis/machine/calls.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/machine/calls.rs), [challenge 7](challenges.md#7-termination-is-not-structural).

### Exact, or over-approximated and said so

- **Problem.** A tool that guesses is wrong without notice.
- **Usual approach.** Heuristics, tuned to be right most of the time.
- **SaTeX.** A construct is followed exactly, or its result covers every real outcome and a diagnostic records why. Where covering every outcome is useless, a named assumption stands in, and findings after it say they rest on it.
- **Cost.** More warnings that begin with "may". An error is reported as certain only if every run has it.
- **More.** [Soundness invariant](domains.md#soundness-invariant), [SEMANTICS § 14](../../SEMANTICS.md#14-where-satex-is-not-exact), [`src/linter/shared.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/linter/shared.rs) (`Index::unsure`).

### One run, many readers

- **Problem.** A linter, a language server and a query tool each need the same facts about a document.
- **Usual approach.** Each tool has its own parser and its own idea of a command.
- **SaTeX.** One run leaves facts and a dependency graph. Lints, queries, slices and the language server read them and agree by construction.
- **Cost.** The run must record more than any one reader needs.
- **More.** [Stages 8 and 9](#8-the-graph-of-definitions-and-uses), [`src/analysis/graph.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/graph.rs), [`src/analysis/facts.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/facts.rs).

### The build is part of the program

- **Problem.** A document is built by several runs that read each other's files until they stop changing.
- **Usual approach.** Read the `.aux` an earlier build left, or ignore references.
- **SaTeX.** The files a run writes live in a virtual file system. SaTeX repeats the run as a build tool does and needs no file an engine wrote.
- **Cost.** More than one run per document, bounded by `limits.build_runs`.
- **More.** [Challenge 11](challenges.md#11-a-document-is-a-fixpoint-computation).

### Reuse that cannot change an answer

- **Problem.** Running the kernel for every keystroke is too slow for an editor.
- **Usual approach.** Parse again only the changed text. That works because a parse has no state to carry.
- **SaTeX.** State is saved while reading. An edit resumes before it and stops when the state meets the last run's. A cached segment is replayed only if what it read is unchanged.
- **Cost.** Saved states take memory and disk, and deciding that two states are equal is work of its own.
- **More.** [Stage 10](#10-caches-and-the-run-after-an-edit), [`src/analysis/machine/checkpoint.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/src/analysis/machine/checkpoint.rs), [SEMANTICS § 15](../../SEMANTICS.md#15-caches).

### A model that can be checked

- **Problem.** "Sound" is a claim about every document, and tests cover only some.
- **Usual approach.** Tests and comparison with the engine.
- **SaTeX.** Both of those, and a Lean model of a part of the rules and domains with a soundness theorem. Tests compare the Rust code with the model.
- **Cost.** The model states what SaTeX computes. It does not check the Rust code.
- **More.** [The Lean model](formal-semantics.md).

The research each idea builds on is cited where the problem is described, on the [challenges page](challenges.md).
