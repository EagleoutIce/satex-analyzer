<!-- generated from doc/src/wiki/challenges.md.in by satex-doc; do not edit -->

# Why TeX is hard to analyze

This page lists what makes TeX harder to analyze than other languages. Each problem comes with what SaTeX does about it and the research behind that.
[How SaTeX works](how-satex-works.md) shows the whole process on one example and comes first. [What TeX does](../../SEMANTICS.md) is the next chapter.
Every example is a complete document, run through both pdflatex and SaTeX. Below it stands whether they typeset the same text. Where they differ, a table shows both paragraph by paragraph, and a list says which undecided test is the reason. The collapsed block has the commands to try it yourself.

SaTeX's notation is **bold** in a table, so a literal `{`, `|` or `…` in the text stays plain:

| Notation | Meaning |
|---|---|
| `⟦x⟧` | text in a box satex cannot place: never shipped, or placed only on some paths. A box that is placed (`\box`, `\copy`, `\unhbox`, `\raise` and relatives) reads as plain text in order. A box that is never shipped does not count against equality, its row keeps the mark ⊇ |
| `{a\|b}` | a choice: an undecided conditional or another place paths part, one arm each |
| `⟨?⟩` | an unknown character |
| `c…` | `c` repeated one or more times by a summarized loop |
| `de·pen` | `·` is a hyphenation point where the line breaker may set a hyphen |
| `a ¶ b` | a paragraph end some paths make and others do not: `a` may go on into `b` |
| ✓ | equal |
| = | exact: the document draws random numbers, and satex's choices are just the texts pdflatex typesets over 24 runs |
| ⊇ | covers: satex's choices have every text pdflatex typesets, and others. The result is sound but less precise |
| ✗ | differs: unsound, a bug |
| `▢ name` | a picture the text stands for, here a tikz picture |

## An abstract machine with reflection

λ-calculus is close in one respect: there are no real calls or return values, only rewriting, and loops are tail recursion through `\expandafter`.
But TeX has no binding and no hygiene, and arguments are token streams.
An abstract machine fits better:

| TeX | machine |
|---|---|
| the input stack, the token stream | the continuation |
| `eqtb`, registers, macros | the store |
| the save stack, groups | dynamic extent |
| `\def`, `\let` at run time | reflection, as in 3-Lisp or fexprs |

λ-calculus tools still apply to control flow: k-CFA style contexts and pushdown precision for calls and returns.
The machine view shows how to make the analysis stop: keep only finitely many places for the pending input and the stored values.

## Relations to other formalisms

- **[λ-calculus](https://en.wikipedia.org/wiki/Lambda_calculus).** Expansion substitutes arguments into a body, and loops are tail calls. But TeX has no binding, no scope and no values: an argument is whatever tokens the body reads next.
- **[Term rewriting](https://en.wikipedia.org/wiki/Rewriting).** A macro is a rewrite rule on the head of the token stream. The rules change while rewriting, and which rule applies depends on catcodes and the store.
- **Macro processors** such as [m4](https://en.wikipedia.org/wiki/M4_(computer_language)) and the [C preprocessor](https://en.wikipedia.org/wiki/C_preprocessor). They also rescan their output, but they do not typeset, and their syntax is fixed.
- **Reflective Lisps.** [Fexprs](https://en.wikipedia.org/wiki/Fexpr) receive their arguments unevaluated, and [3-Lisp](https://doi.org/10.1145/800017.800513) lets a program inspect and change its own interpreter. `\meaning`, `\catcode` and `\def` at run time play these roles.
- **[Abstract interpretation](https://doi.org/10.1145/512950.512973).** satex executes TeX on abstract values. Soundness comes from over-approximating every concrete run. What it shares with the classic setting and where it differs is in [SaTeX and other tools](other-tools.md).
- **[Partial evaluation](https://en.wikipedia.org/wiki/Partial_evaluation).** Known parts run, unknown parts stay as they are, as with satex's typed unknowns.
- **[Control-flow analysis](https://en.wikipedia.org/wiki/Control-flow_analysis) (k-CFA).** Contexts that keep calls apart. In TeX the call is the macro and its input position.

## The problems

### 1. The syntax is not fixed

`\catcode` changes what a character means while the document runs.
There is no syntax tree before execution, so a graph of tokens fits better than a tree.
Each token is a node. An edge leads to the tokens that can come next: the next character in the file, the body a macro expands to, the arm a conditional takes.
A `\catcode` change alters the edges for every token read after it, and a loop is a cycle.
satex analyzes this graph instead of a parse tree. It terminates because a loop head widens its state after `limits.widen_after` passes and every source line has a step budget (see [the machine](#an-abstract-machine-with-reflection) and [the step limit](domains.md#the-step-limit-of-a-line)).

<div class="ran-both agree-equal">

```tex
\documentclass{article}
\begin{document}
\catcode`\$=0
$def$foo{bar}
$foo
\end{document}
```

<p>✓ Both print <code>bar</code></p>
<figure class="page"><img class="ink" src="img/page-01-catcode.svg" width="43" alt="The page pdflatex makes"><figcaption>pdflatex, page 1</figcaption></figure>

<details><summary>Step through the run</summary>

<img src="img/steps-01-catcode.svg" alt="The run step by step">

</details>

<details><summary>Commands and output</summary>

```sh
$ satex trace --format compact -f 01-catcode.tex --set limits.seconds=60
l.5 \foo ⇒ bar
$ satex query typeset -f 01-catcode.tex --set limits.seconds=60
5:5  paragraph  bar
6:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

</details>

</div>


### 2. Code is data

Macros take token lists, build names with `\csname`, extend themselves (`\g@addto@macro`), redefine themselves, and read their own text (`\meaning`).

<div class="ran-both agree-equal">

```tex
\documentclass{article}
\makeatletter
\def\hook{A}
\g@addto@macro\hook{B}
\def\once{\global\let\once\relax first}
\begin{document}
\hook, \once\once, \csname h\@gobble Xook\endcsname, \meaning\hook
\end{document}
```

<p>✓ Both print <code>AB, first, AB, macro:-&gt;AB</code></p>
<figure class="page"><img class="ink" src="img/page-02-code-is-data.svg" width="205" alt="The page pdflatex makes"><figcaption>pdflatex, page 1</figcaption></figure>

<details><summary>Step through the run</summary>

<img src="img/steps-02-code-is-data.svg" alt="The run step by step">

</details>

<details><summary>Commands and output</summary>

```sh
$ satex trace --format compact -f 02-code-is-data.tex --set limits.seconds=60
l.4 \g@addto@macro ⇒ \begingroup \toks@ \expandafter {\hook B… (defines \hook)
l.7 \hook ⇒ AB
l.7 \once ⇒ \global \let \once \relax first (defines \once)
l.7 \@gobble ⇒ nothing
l.7 \hook ⇒ AB
l.7 \meaning\hook ⇒ macro:->
$ satex query typeset -f 02-code-is-data.tex --set limits.seconds=60
7:6  paragraph  AB, first, AB, macro:->AB
8:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

</details>

</div>

**What SaTeX does.** Code is data in satex too: a definition changes the stored macros, and the run goes on with the changed store. This follows [Dalla Preda, Giacobazzi and Debray](https://www2.cs.arizona.edu/~debray/Publications/metamorphism.html), who track the versions of self-modifying code as abstract values (phase semantics).


<div class="ran-both agree-equal">

```tex
\documentclass{article}
\makeatletter
\def\list@{}
\def\add#1{\g@addto@macro\list@{[#1]}}
\begin{document}
\add a\add b\add c\list@
\end{document}
```

<p>✓ Both print <code>[a][b][c]</code></p>
<figure class="page"><img class="ink" src="img/page-r4-self-modifying.svg" width="69" alt="The page pdflatex makes"><figcaption>pdflatex, page 1</figcaption></figure>

<details><summary>Step through the run</summary>

<img src="img/steps-r4-self-modifying.svg" alt="The run step by step">

</details>

<details><summary>Commands and output</summary>

```sh
$ satex trace --format compact -f r4-self-modifying.tex --set limits.seconds=60
l.6 \add ⇒ \g@addto@macro \list@ {[a]} (defines \list@)
l.6 \add ⇒ \g@addto@macro \list@ {[b]} (defines \list@)
l.6 \add ⇒ \g@addto@macro \list@ {[c]} (defines \list@)
l.6 \list@ ⇒ [a][b][c]
$ satex query typeset -f r4-self-modifying.tex --set limits.seconds=60
6:25  paragraph  [a][b][c]
7:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

</details>

</div>

### 3. Arguments are found at run time

How many arguments a command takes depends on how it reads them: `\@ifnextchar`, xparse, delimited parameters.
Many macros also push their own end markers into the stream, or use `\aftergroup`.

<div class="ran-both agree-equal">

```tex
\documentclass{article}
\makeatletter
\def\opt{\@ifnextchar[\opt@with\opt@without}
\def\opt@with[#1]{(#1)}
\def\opt@without{(none)}
\def\upto#1.{[#1]}
\begin{document}
\opt[a] \opt b \upto everything up to the dot. after
\end{document}
```

<p>✓ Both print <code>(a) (none)b [everything up to the dot] after</code></p>
<figure class="page"><img class="ink" src="img/page-03-arguments.svg" width="322" alt="The page pdflatex makes"><figcaption>pdflatex, page 1</figcaption></figure>

<details><summary>Step through the run</summary>

<img src="img/steps-03-arguments.svg" alt="The run step by step">

</details>

<details><summary>Commands and output</summary>

```sh
$ satex trace --format compact -f 03-arguments.tex --set limits.seconds=60
l.8 \opt ⇒ \@ifnextchar [\opt@with \opt@without 
l.3 \@ifnextchar ⇒ \let \reserved@d =[\def \reserved@a {\op… (defines \reserved@d \reserved@a \reserved@b … 1 more)
l.3 \opt@with ⇒ (a)
l.8 \opt ⇒ \@ifnextchar [\opt@with \opt@without 
l.3 \@ifnextchar ⇒ \let \reserved@d =[\def \reserved@a {\op… (defines \reserved@d \reserved@a \reserved@b … 1 more)
l.3 \opt@without ⇒ (none)
l.8 \upto ⇒ [everything up to the dot]
$ satex query typeset -f 03-arguments.tex --set limits.seconds=60
8:8  paragraph  (a) (none)b [everything up to the dot] after
9:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

</details>

</div>

**What SaTeX does.** An unknown token list is abstracted as a regular language over token classes, as [Christensen, Møller and Schwartzbach](https://www.brics.dk/JSA/) do for strings and [Unevalizer](https://www.cs.au.dk/~amoeller/papers/unevalizer/) for JavaScript's `eval`. So `\ifx` and argument reading still decide what they can, and a catcode write to an unknown character never touches a structural one.


<div class="ran-both agree-equal">

```tex
\documentclass{article}
\begin{document}
\edef\x{\ifodd\pdfuniformdeviate 2 ab\else\fi}
\ifx\x\empty empty\else nonempty\fi
\end{document}
```

<p>= Same texts</p>
<table><tr><th></th><th>pdflatex prints, 24 seeds</th><th>SaTeX: it may print</th></tr>
<tr><td>=</td><td><code>empty</code> or <code>nonempty</code></td><td><code>empty</code> or <code>nonempty</code></td></tr>
</table>
<figure class="page"><img class="ink" src="img/page-r5-token-domain.svg" width="88" alt="The page pdflatex makes"><figcaption>pdflatex, page 1</figcaption></figure>

Undecided:

- l.4: `\ifx\x\empty empty\else nonempty\fi`, reads `\x`, `\empty`, `\else`, `\fi`

<details><summary>Step through the run</summary>

<img src="img/steps-r5-token-domain.svg" alt="The run step by step">

</details>

<details><summary>Commands and output</summary>

```sh
$ satex trace --format compact -f r5-token-domain.tex --set limits.seconds=60
l.3 \ifodd\pdfuniformdeviate ⇒ undecided
l.4 \ifx\x\empty ⇒ undecided
$ satex query typeset -f r5-token-domain.tex --set limits.seconds=60
4:15  paragraph  {empty|nonempty}
5:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

</details>

</div>

### 4. Typesetting feeds back into control flow

Conditionals branch on box sizes and page state.
Whether a box has zero width can depend on fonts, kerning and hundreds of other things.
Floats and breakable boxes read `\pagegoal` and `\pagetotal`, so the page builder's state is part of the control flow.
Without a model of it, every float may land here or later, and every breakable box may split anywhere.

<div class="ran-both agree-covers">

```tex
\documentclass{article}
\begin{document}
\setbox0\hbox{\textit{f}}
\ifdim\wd0>3pt wide\else narrow\fi,
\ifdim\pagegoal=\maxdimen empty page\else page started\fi
\end{document}
```

<p>⊇ SaTeX allows more</p>
<table><tr><th></th><th>pdflatex prints</th><th>SaTeX: it may print</th></tr>
<tr><td>⊇</td><td><code>wide, empty page</code></td><td><code><b>⟦</b>f<b>⟧</b>wide, <b>{</b>empty page<b>|</b>page started<b>}</b></code></td></tr>
</table>
<figure class="page"><img class="ink" src="img/page-04-typesetting.svg" width="142" alt="The page pdflatex makes"><figcaption>pdflatex, page 1</figcaption></figure>

Undecided:

- l.5: `\ifdim\pagegoal=\maxdimen`, reads `\pagegoal`, `\maxdimen`

<details><summary>Step through the run</summary>

<img src="img/steps-04-typesetting.svg" alt="The run step by step">

</details>

<details><summary>Commands and output</summary>

```sh
$ satex trace --format compact -f 04-typesetting.tex --set limits.seconds=60
l.3 \textit ⇒ \protect \textit   (defines \reserved@a \check@icl \check@icr … 40 more)
l.4 \ifdim\wd0>3pt ⇒ true
l.5 \ifdim\pagegoal=\maxdimen ⇒ undecided
$ satex query typeset -f 04-typesetting.tex --set limits.seconds=60
3:25  paragraph  ⟦f⟧wide, {empty page|page started}
6:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

</details>

</div>

**What SaTeX does.** Typesetting is modelled only as far as a decision reads it. Box sizes are intervals, so a test that compares two of them may keep both arms.

**Where the model stands.**
The line breaker follows [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web) ([§§ 813](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15997)–[890](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L17438)) for a paragraph whose items, metrics and parameters are known.
Other paragraphs keep an interval of lines.
A forced break mid-paragraph keeps one active node per fitness class ([§ 836](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L16474)). So with `\adjdemerits`, the lines after it may choose the lines before it.
satex breaks such a segment only when one class ends it, as after `\\`. Otherwise it keeps the interval.
The page builder runs `\output` at forced breaks. This is the assumption `analysis.assume_forced_page_breaks`, on by default, and it is reported as `forced-page-breaks` where a page may fill.
A page past its `\vsize` then stands for several of TeX's pages. So a `\vsplit` in the output routine takes the whole box. Otherwise a note column would overflow, add a page, and never settle.
With the assumption off, a page that may have filled parts the run: one path runs `\output`, the other reads on.
TeX's choice of the best break ([§§ 1005](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19552)–[1010](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19654)) is not modelled yet, so floats that TeX places on the next pages wait for `\clearpage` under the assumption.
The float loops of LaTeX's output routine then run at the end, where unknown box sizes make them converge only by widening.

**A rounded node around a paragraph that breaks.**

The height of a node with `text width` depends on the line breaker, and pgf's rounded corners read it. satex marks each possible hyphen (`·`) but does not choose the breaks, so the height stays unknown, and pgf's math then meets many boxes of unknown height.

<div class="ran-both agree-equal">

```tex
\documentclass{article}
\usepackage{tikz}
\begin{document}
\begin{tikzpicture}
\node[rounded corners=10pt,draw,text width=3cm,align=center] {files, dependencies, more};
\end{tikzpicture}
\end{document}
```

<p>✓ Both print <code>files, depen-dencies, more</code></p>
<figure class="page"><img class="ink" src="img/page-s2-rounded-paragraph.svg" width="168" alt="The page pdflatex makes"><figcaption>pdflatex, page 1</figcaption></figure>

<details><summary>Step through the run</summary>

<img src="img/steps-s2-rounded-paragraph.svg" alt="The run step by step">

</details>

<details><summary>Commands and output</summary>

```sh
$ satex trace --format compact -f s2-rounded-paragraph.tex --set limits.seconds=60
l.4 \tikzpicture ⇒ \begingroup \tikz@startup@env \tikz@coll… (defines ; : | … 327 more)
l.5 \node ⇒ \tikz@path@overlay {node} (defines \tikz@signal@path \pgfutil@reserved@d \pgfutil@reserved@a … 587 more)
$ satex query typeset -f s2-rounded-paragraph.tex --set limits.seconds=60
5:64  paragraph  files, depen-dencies, more
7:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

</details>

</div>

### 5. Packages are interpreters

pgf computes with macro loops, tcolorbox splits boxes, hyperref and biblatex run hooks per page.

<div class="ran-both agree-equal">

```tex
\documentclass{article}
\usepackage{tikz}
\begin{document}
\pgfmathparse{veclen(3,4)}\pgfmathresult
\tikz\draw[->] (0,0) -- (1,1);
\end{document}
```

<p>✓ Both print <code>4.99994</code></p>
<figure class="page"><img class="ink" src="img/page-05-packages.svg" width="120" alt="The page pdflatex makes"><figcaption>pdflatex, page 1</figcaption></figure>

<details><summary>Step through the run</summary>

<img src="img/steps-05-packages.svg" alt="The run step by step">

</details>

<details><summary>Commands and output</summary>

```sh
$ satex trace --format compact -f 05-packages.tex --set limits.seconds=60
l.4 \pgfmathparse ⇒ \begingroup \pgfmath@catcodes \pgfmath@q… (defines " \ifpgfmath@quickparse \pgfmath@parse@next … 202 more)
l.4 \pgfmathresult ⇒ 4.99994
l.5 \tikz ⇒ \begingroup \tikz@startup@env \tikz@coll… (defines ; : | … 341 more)
l.5 \draw ⇒ \path [draw] (defines \tikz@signal@path \pgfutil@reserved@d \pgfutil@reserved@a … 2827 more)
$ satex query typeset -f 05-packages.tex --set limits.seconds=60
4:41  paragraph  4.99994▢ tikz
6:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

</details>

</div>

### 6. Unknown inputs everywhere

The `.aux` file is missing on a first run, and the clock, `\pdfelapsedtime` and random numbers change every run.
Without knowing what a macro contains, SaTeX cannot read the tokens after it.
One unknown spreads: forks multiply, and arms with different code cannot be joined.

<div class="ran-both agree-covers">

```tex
\documentclass{article}
\begin{document}
\ref{later}
\pdfuniformdeviate 100

\def\foo{\ifx\bar\undefined\else\bar\fi}
\def\bar#1{baz}
\foo{x}

\def\possibilityA{1}
\def\possibilityB{12}
\def\doubletaker#1#2{#2#1#2}
\expandafter\expandafter\expandafter\doubletaker
  \csname possibility\ifcsname pdftexversion\endcsname A\else B\fi\endcsname{X}%
Hehe
\section{Later}\label{later}
\end{document}
```

<p>⊇ SaTeX allows more</p>
<table><tr><th></th><th>pdflatex prints, 24 seeds</th><th>SaTeX: it may print</th></tr>
<tr><td>⊇</td><td><code>1 1</code> or <code>1 10</code> or <code>1 15</code> or <code>1 17</code> or <code>1 22</code> or <code>1 29</code> and 18 more</td><td><code>1 <b>⟨0 to 99⟩</b></code></td></tr>
<tr><td>✓</td><td><code>bazx</code></td><td><code>bazx</code></td></tr>
<tr><td>✓</td><td><code>X1XHehe</code></td><td><code>X1XHehe</code></td></tr>
<tr><td>✓</td><td><code>1 Later</code></td><td><code>1 Later</code></td></tr>
</table>
<p>Errors:</p>
<ul><li>pdflatex: none</li><li>SaTeX: <code>l.6 (\end occurred when a conditional begun at 06-unknown.tex:6 was incomplete)</code></li></ul>
<figure class="page"><img class="ink" src="img/page-06-unknown.svg" width="118" alt="The page pdflatex makes"><figcaption>pdflatex, page 1</figcaption></figure>

Undecided:

- l.5: a character not known

<details><summary>Step through the run</summary>

<img src="img/steps-06-unknown.svg" alt="The run step by step">

</details>

<details><summary>Commands and output</summary>

```sh
$ satex trace --format compact -f 06-unknown.tex --set limits.seconds=60
l.3 \ref ⇒ \__cmd_start:nNNnnn {s}\ref  \ref code {… (defines \l__cmd_environment_bool \l__cmd_args_tl \l__cmd_fn_tl … 18 more)
l.4 \pdfuniformdeviate ⇒ 􏿿
l.5 \par ⇒ \scan_stop: \mode_if_horizontal:TF {\mod…
l.8 \foo ⇒ \ifx \bar \undefined \else \bar \fi 
l.6 \bar ⇒ baz
l.9 \par ⇒ \scan_stop: \mode_if_horizontal:TF {\mod…
l.14 \ifcsname ⇒ true
… 4 more
$ satex query typeset -f 06-unknown.tex --set limits.seconds=60
3:12  paragraph  1 ⟨0 to 99⟩
8:5  paragraph  bazx
14:80  paragraph  X1XHehe
16:16  paragraph  1 Later
17:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

</details>

</div>

**What SaTeX does.** Unknown conditions stay as choices, as in [TypeChef](https://doi.org/10.1145/2048066.2048128), [SuperC](https://doi.org/10.1145/2254064.2254103) and variational execution, which keep presence conditions and values as choices. One token stream with a choice node replaces two forked paths, and the rest is shared. After a bounded number of forks at one conditional, the arms are skipped to `\fi` and their effects over-approximated on one path.


<div class="ran-both agree-equal">

```tex
\documentclass{article}
\begin{document}
\ifdefined\unknownmacro 1\else 12\fi X
\end{document}
```

<p>✓ Both print <code>12X</code></p>
<figure class="page"><img class="ink" src="img/page-r3-choice.svg" width="46" alt="The page pdflatex makes"><figcaption>pdflatex, page 1</figcaption></figure>

<details><summary>Step through the run</summary>

<img src="img/steps-r3-choice.svg" alt="The run step by step">

</details>

<details><summary>Commands and output</summary>

```sh
$ satex trace --format compact -f r3-choice.tex --set limits.seconds=60
l.3 \ifdefined\unknownmacro ⇒ false
$ satex query typeset -f r3-choice.tex --set limits.seconds=60
3:33  paragraph  12X
4:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

</details>

</div>

**Unknowns keep their relations.** A random number is unknown, but it is one number.
SaTeX keeps a count or dimension as that unknown times a factor plus a constant, as long as TeX's arithmetic is exact.
So a value minus itself is 0, and the test below takes one arm, as pdflatex does.

<div class="ran-both agree-equal">

```tex
\documentclass{article}
\begin{document}
\dimen0=\pdfuniformdeviate 1000 sp
\dimen2=-\dimen0
\advance\dimen2\dimen0
\ifdim\dimen2=0pt always\else never\fi
\end{document}
```

<p>✓ Both print <code>always</code></p>
<figure class="page"><img class="ink" src="img/page-r6-relational.svg" width="64" alt="The page pdflatex makes"><figcaption>pdflatex, page 1</figcaption></figure>

<details><summary>Step through the run</summary>

<img src="img/steps-r6-relational.svg" alt="The run step by step">

</details>

<details><summary>Commands and output</summary>

```sh
$ satex trace --format compact -f r6-relational.tex --set limits.seconds=60
l.6 \ifdim\dimen2=0pt ⇒ true
$ satex query typeset -f r6-relational.tex --set limits.seconds=60
6:20  paragraph  always
7:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

</details>

</div>

**Unknown must stay cheap.** An unknown value must not cost more than a known one.
Library code reads text one token at a time. pgfmath reads a number digit by digit, expl3 breaks a message into lines by counting its characters, and LaTeX's output routine reads every mark.
Fed one unknown value, each such loop forks at every step and hits a limit instead of ending.
satex keeps unknowns small instead: digits typed with an interval, a value that is one of a few texts, a mark that is one of the texts given to its class.
A small interval is split into its values where a name is spelled from it, so each path builds the name TeX builds.
A loop that forks at every step is a defect of the analysis.

**A reference in math inside positioned nodes.**

A `\ref` to an unknown label in math in a tikz node, with the nodes placed by `positioning`, is sound but far too imprecise: the text of each node becomes a large choice of unknown characters.

<div class="ran-both agree-equal">

```tex
\documentclass{article}
\usepackage{tikz}
\usetikzlibrary{positioning}
\usepackage{hyperref}
\begin{document}
\begin{enumerate}
  \item\label{cell:B-a} first
  \item\label{cell:B-b} second
\end{enumerate}
\begin{tikzpicture}
  \node (a) {$B_{\ref{cell:B-a}}$};
  \node[below left=of a] (b) {$B_{\ref{cell:B-b}}$};
  \node[below right=of a] (c) {$B_{\ref{cell:B-c}}$};
  \draw[->] (a) -- (b);
\end{tikzpicture}
\end{document}
```

<p>✓ Both print <code>1. first</code> ¶ <code>2. second</code> ¶ <code>B1 B2 B??</code></p>
<figure class="page"><img class="ink" src="img/page-s1-tikz-ref.svg" width="200" alt="The page pdflatex makes"><figcaption>pdflatex, page 1</figcaption></figure>

<details><summary>Step through the run</summary>

<img src="img/steps-s1-tikz-ref.svg" alt="The run step by step">

</details>

<details><summary>Commands and output</summary>

```sh
$ satex trace --format compact -f s1-tikz-ref.tex --set limits.seconds=60
l.3 \usetikzlibrary ⇒ \pgfutil@ifnextchar [{\use@tikzlibrary }… (defines \pgfutil@reserved@d \pgfutil@reserved@a \pgfutil@reserved@b … 16 more)
l.6 \enumerate ⇒ \ifnum \@enumdepth >\thr@@ \@toodeep \el… (defines \@enumctr \@itemlabel \makelabel … 7 more)
l.7 \item ⇒ \@hyper@itemfalse \if@nmbrlist \@hyper@i… (defines \if@hyper@item \reserved@d \reserved@a … 31 more)
l.7 \label ⇒ \@bsphack \begingroup \UseHookWithArgume… (defines \label@name \@currentlabelname \thepage … 2 more)
l.8 \item ⇒ \@hyper@itemfalse \if@nmbrlist \@hyper@i… (defines \if@hyper@item \reserved@d \reserved@a … 31 more)
l.8 \label ⇒ \@bsphack \begingroup \UseHookWithArgume… (defines \label@name \@currentlabelname \thepage … 2 more)
l.10 \tikzpicture ⇒ \begingroup \tikz@startup@env \tikz@coll… (defines ; : | … 327 more)
… 6 more
$ satex query typeset -f s1-tikz-ref.tex --set limits.seconds=60
7:14  paragraph  1. first
8:14  paragraph  2. second
11:16  paragraph  B1B2B??
16:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

</details>

</div>

### 7. Termination is not structural

Loops are tail recursion through `\expandafter`, error recovery, or expansion cuts.
Their length can depend on an unknown value.

<div class="ran-both agree-covers">

```tex
\documentclass{article}
\newcount\n
\n=\pdfuniformdeviate 8
\def\down{\ifnum\n>0 .\advance\n-1 \expandafter\down\fi}
\begin{document}
\down
\end{document}
```

<p>⊇ SaTeX allows more</p>
<table><tr><th></th><th>pdflatex prints, 24 seeds</th><th>SaTeX: it may print</th></tr>
<tr><td>⊇</td><td><code>(nothing)</code> or <code>.</code> or <code>....</code> or <code>.....</code> or <code>......</code></td><td><code><b>{</b>.<b>…</b><b>|</b><b>}</b></code></td></tr>
</table>
<figure class="page"><img class="ink" src="img/page-07-termination.svg" width="35" alt="The page pdflatex makes"><figcaption>pdflatex, page 1</figcaption></figure>

Undecided:

- l.4: `\ifnum\n>0`, reads `\n`

<details><summary>Step through the run</summary>

<img src="img/steps-07-termination.svg" alt="The run step by step">

</details>

<details><summary>Commands and output</summary>

```sh
$ satex trace --format compact -f 07-termination.tex --set limits.seconds=60
l.2 \newcount ⇒ \e@alloc \count \countdef {\count 10}\in… (defines \n)
l.6 \down ⇒ \ifnum \n >0 .\advance \n -1 \expandafte…
l.4 \down ⇒ \ifnum \n >0 .\advance \n -1 \expandafte…
$ satex query typeset -f 07-termination.tex --set limits.seconds=60
6:6  paragraph  {.…|}
7:15  page  page 1 maybe
assumption  page-one-arm
assumption  clock-assumed
```

</details>

</div>

**What SaTeX does.** [Van Horn and Might](https://doi.org/10.1145/1863543.1863553) derive an analysis from the concrete machine and keep the continuation in the store under finitely many addresses, so the analysis ends by construction. Pushdown variants ([PDCFA](https://arxiv.org/abs/1007.4268)) keep calls and returns matched. For TeX the pending input of a recursion grows with its depth, so satex bounds it. How many passes a loop on an unknown gets before a summary replaces it is a cost question. [Kuznetsov et al.](https://doi.org/10.1145/2254064.2254088) join states when an estimate says that merging pays.


<div class="ran-both agree-covers">

```tex
\documentclass{article}
\def\nest#1{\ifnum#1>0 (\nest{\numexpr#1-1\relax})\fi}
\begin{document}
\nest{3}
\nest{\pdfuniformdeviate 4}
\end{document}
```

<p>⊇ SaTeX allows more</p>
<table><tr><th></th><th>pdflatex prints, 24 seeds</th><th>SaTeX: it may print</th></tr>
<tr><td>⊇</td><td><code>((()))</code> or <code>((())) ((()))</code> or <code>((())) (())</code> or <code>((())) ()</code></td><td><code>((())) <b>{</b>(<b>…</b>)<b>…</b><b>|</b><b>}</b></code></td></tr>
</table>
<figure class="page"><img class="ink" src="img/page-r1-input-stack.svg" width="74" alt="The page pdflatex makes"><figcaption>pdflatex, page 1</figcaption></figure>

Undecided:

- l.2: `\ifnum#1>0`

<details><summary>Step through the run</summary>

<img src="img/steps-r1-input-stack.svg" alt="The run step by step">

</details>

<details><summary>Commands and output</summary>

```sh
$ satex trace --format compact -f r1-input-stack.tex --set limits.seconds=60
l.4 \nest ⇒ \ifnum 3>0 (\nest {\numexpr 3-1\relax })…
l.5 \nest ⇒ \ifnum \pdfuniformdeviate 4>0 (\nest {\n…
$ satex query typeset -f r1-input-stack.tex --set limits.seconds=60
4:9  paragraph  ((())) {(…)…|}
6:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

</details>

</div>

Both macros count the same register down. `\costly` also builds a box on each pass. Both end with the same text.

<div class="ran-both agree-equal">

```tex
\documentclass{article}
\newcount\n \n=\pdfuniformdeviate 8
\def\cheap{\ifnum\n>0 \advance\n-1 \expandafter\cheap\fi}
\def\costly{\ifnum\n>0 \setbox0\hbox{\tiny long body}\advance\n-1 \expandafter\costly\fi}
\begin{document}
\cheap\costly done
\end{document}
```

<p>✓ Both print <code>done</code></p>
<figure class="page"><img class="ink" src="img/page-r7-merge-cost.svg" width="51" alt="The page pdflatex makes"><figcaption>pdflatex, page 1</figcaption></figure>

<details><summary>Step through the run</summary>

<img src="img/steps-r7-merge-cost.svg" alt="The run step by step">

</details>

<details><summary>Commands and output</summary>

```sh
$ satex trace --format compact -f r7-merge-cost.tex --set limits.seconds=60
l.2 \newcount ⇒ \e@alloc \count \countdef {\count 10}\in… (defines \n)
l.6 \cheap ⇒ \ifnum \n >0 \advance \n -1 \expandafter…
l.6 \costly ⇒ \ifnum \n >0 \setbox 0\hbox {\tiny long …
l.3 \cheap ⇒ \ifnum \n >0 \advance \n -1 \expandafter…
l.6 \costly ⇒ \ifnum \n >0 \setbox 0\hbox {\tiny long …
$ satex query typeset -f r7-merge-cost.tex --set limits.seconds=60
6:16  paragraph  done
7:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

</details>

</div>

### 8. Global, untyped state

Registers and `\aftergroup` act on global state, and one macro may open a group that another closes.
Paragraph and page state change only when the output routine runs.

<div class="ran-both agree-equal">

```tex
\documentclass{article}
\def\open{\begingroup\itshape}
\def\close{\endgroup}
\begin{document}
{\gdef\x{ after the group}\aftergroup\x inside}
\open italic\close{} upright
\end{document}
```

<p>✓ Both print <code>inside after the group italic upright</code></p>
<figure class="page"><img class="ink" src="img/page-08-global-state.svg" width="266" alt="The page pdflatex makes"><figcaption>pdflatex, page 1</figcaption></figure>

<details><summary>Step through the run</summary>

<img src="img/steps-08-global-state.svg" alt="The run step by step">

</details>

<details><summary>Commands and output</summary>

```sh
$ satex trace --format compact -f 08-global-state.tex --set limits.seconds=60
l.5 \x ⇒  after the group
l.6 \open ⇒ \begingroup \itshape 
l.2 \itshape ⇒ \not@math@alphabet \itshape \mathit \fon… (defines \delayed@f@adjustment \f@shape@saved \f@series@saved … 26 more)
l.6 \close ⇒ \endgroup 
$ satex query typeset -f 08-global-state.tex --set limits.seconds=60
5:42  paragraph  inside after the group italic upright
7:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

</details>

</div>

### 9. Progressive recursion

Macros call each other in a cycle and define the macros that continue it. Names are built from a counter, so the cycle never reaches the same macro twice.

<div class="ran-both agree-equal">

```tex
\documentclass{article}
\def\a#1{\ifnum#1<3 \expandafter\def\csname b#1\endcsname{\c{#1}}\csname b#1\endcsname\else end#1\fi}
\def\c#1{\expandafter\def\csname a\the\numexpr#1+1\endcsname{\a{\the\numexpr#1+1}}\csname a\the\numexpr#1+1\endcsname}
\begin{document}
\a{0}
\end{document}
```

<p>✓ Both print <code>end3</code></p>
<figure class="page"><img class="ink" src="img/page-09-progressive.svg" width="53" alt="The page pdflatex makes"><figcaption>pdflatex, page 1</figcaption></figure>

<details><summary>Step through the run</summary>

<img src="img/steps-09-progressive.svg" alt="The run step by step">

</details>

<details><summary>Commands and output</summary>

```sh
$ satex trace --format compact -f 09-progressive.tex --set limits.seconds=60
l.5 \a ⇒ \ifnum 0<3 \expandafter \def \csname b0\… (defines \b0 \a1 \b1 … 3 more)
$ satex query typeset -f 09-progressive.tex --set limits.seconds=60
5:6  paragraph  end3
6:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

</details>

</div>

**What SaTeX does.** Supercompilers ([Sørensen and Glück](https://arxiv.org/abs/1005.5278), [Leuschel](https://doi.org/10.1007/3-540-36377-7_17)) stop when a new configuration embeds an earlier one (homeomorphic embedding) and replace both by their most specific generalization (anti-unification). This catches a loop whose key grows every pass, which an equality test misses. Each new definition makes a new version of the program.


<div class="ran-both agree-equal">

```tex
\documentclass{article}
\def\grow#1{\ifnum\numexpr#1<5 .\grow{\numexpr#1+1\relax}\fi}
\begin{document}
\grow{0}
\end{document}
```

<p>✓ Both print <code>.....</code></p>
<figure class="page"><img class="ink" src="img/page-r2-growing-key.svg" width="40" alt="The page pdflatex makes"><figcaption>pdflatex, page 1</figcaption></figure>

<details><summary>Step through the run</summary>

<img src="img/steps-r2-growing-key.svg" alt="The run step by step">

</details>

<details><summary>Commands and output</summary>

```sh
$ satex trace --format compact -f r2-growing-key.tex --set limits.seconds=60
l.4 \grow ⇒ \ifnum \numexpr 0<5 .\grow {\numexpr 0+1…
$ satex query typeset -f r2-growing-key.tex --set limits.seconds=60
4:9  paragraph  .....
5:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

</details>

</div>

### 10. The engine is not fixed

pdfTeX, XeTeX and LuaTeX differ in fonts, line breaking and Lua callbacks.

<div class="ran-both agree-equal">

```tex
\documentclass{article}
\begin{document}
\ifdefined\directlua LuaTeX\else\ifdefined\XeTeXversion XeTeX\else pdfTeX\fi\fi
\end{document}
```

<p>✓ Both print <code>pdfTeX</code></p>
<figure class="page"><img class="ink" src="img/page-10-engine.svg" width="74" alt="The page pdflatex makes"><figcaption>pdflatex, page 1</figcaption></figure>

<details><summary>Step through the run</summary>

<img src="img/steps-10-engine.svg" alt="The run step by step">

</details>

<details><summary>Commands and output</summary>

```sh
$ satex trace --format compact -f 10-engine.tex --set limits.seconds=60
l.3 \ifdefined\directlua ⇒ false
l.3 \ifdefined\XeTeXversion ⇒ false
$ satex query typeset -f 10-engine.tex --set limits.seconds=60
3:69  paragraph  pdfTeX
4:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

</details>

</div>

### 11. A document is a fixpoint computation

One run is not the program. A build runs pdflatex, bibtex or biber, makeindex, and pdflatex again, until the auxiliary files stop changing. latexmk compares the files after each run and stops at the fixpoint or after a fixed number of runs.
Each run reads what the last one wrote: labels and page numbers from the `.aux`, the table of contents, the bibliography, longtable's column widths, tikz's `remember picture` positions.
A run writes from what it read. A `\ref` that turns `??` into `12` changes a line's width, which moves a page break, which changes a `\pageref`.
The cycle need not converge. A `\pageref` whose own text pushes its target onto the next page oscillates between two values, and varioref reports such a loop.
Inside one run the output routine is a cycle of its own: it runs when a page fills, and what it puts back decides the next break.

In this example the label moves away from the page the last run recorded. The kept `.aux` says page 1, so this run breaks the page and writes page 2. The next run reads 2, does not break, and writes 1 again. latexmk gives up after its maximum number of runs.

<div class="ran-both agree-covers">

```tex
\documentclass{article}
\usepackage{refcount}
\begin{document}
The label was on page \pageref{x}.
\ifnum\getpagerefnumber{x}=1 \newpage\fi
\label{x}Here.
\end{document}
```

<p>⊇ SaTeX allows more</p>
<table><tr><th></th><th>pdflatex prints, 24 seeds</th><th>SaTeX: it may print</th></tr>
<tr><td>⊇</td><td><code>The label was on page 1.</code> or <code>The label was on page 2. Here.</code></td><td><code>The label was on page <b>⟨1 or 2⟩</b>.</code></td></tr>
<tr><td>✓</td><td><code>Here.</code></td><td><code>Here.</code></td></tr>
</table>
<figure class="page"><img class="ink" src="img/page-11-fixpoint.svg" width="192" alt="The page pdflatex makes"><figcaption>pdflatex run 1, page 1</figcaption></figure>
<figure class="page"><img class="ink" src="img/page-11-fixpoint-2.svg" width="235" alt="The page pdflatex makes"><figcaption>pdflatex run 2, page 1</figcaption></figure>

Undecided:

- l.4: the build never settles: `\pageref{x}` alternates between 1 and 2

<details><summary>Step through the run</summary>

<img src="img/steps-11-fixpoint.svg" alt="The run step by step">

</details>

<details><summary>Commands and output</summary>

```sh
$ satex trace --format compact -f 11-fixpoint.tex --set limits.seconds=60
l.4 \pageref ⇒ \__cmd_start:nNNnnn {s}\pageref  \pagere… (defines \l__cmd_environment_bool \l__cmd_args_tl \l__cmd_fn_tl … 18 more)
l.5 \getpagerefnumber ⇒ \romannumeral \ltx@ifundefined {r@x}{\ex…
l.5 \ifnum\getpagerefnumber{x}=1 ⇒ undecided
l.5 \getpagerefnumber ⇒ \romannumeral \ltx@ifundefined {r@x}{\ex…
l.5 \ifnum\getpagerefnumber{x}=1 ⇒ undecided
l.5 \newpage ⇒ \if@noskipsec \ifx \@nodocument \relax \… (defines \par \@outputbox@reinsertbskip \@elt … 147 more)
l.6 \label ⇒ \@bsphack \begingroup \UseHookWithArgume… (defines \thepage \protect \reserved@a)
$ satex query typeset -f 11-fixpoint.tex --set limits.seconds=60
4:2  paragraph  The label was on page ⟨1 or 2⟩.
5:38  page  page 1 → 2 maybe
6:11  paragraph  Here.
7:15  page  page 1–2 → next maybe
7:15  page  page 1–3 maybe
assumption  page-one-arm
assumption  clock-assumed
```

</details>

</div>

**What SaTeX does.** satex runs the build itself, like latexmk, and never needs a file an engine wrote. One run of the document within the build is a *round*. The files a round writes live in a virtual file system, and the first round starts without any. When a round ends, a file it read back starts another round only where a changed line names a key the round read (a reference, a citation, a key it used) or a macro it expanded or defined (`\@abspage@last` at each shipout, a note column's `\slnc@note`), up to `limits.build_runs` rounds. A line nobody refers to, or one that only changes what a table of contents sets, needs no other round: what such a round would refine is typesetting alone. 

A round resumes from the last checkpoint before the first read of a changed file, so the part of the document before it is not analyzed again. A file in which a round changed a line already there (a label's page, a counter written back) is from then on the join of what the rounds wrote, so its text only grows and the build settles. 

Lines only added, as `\bibcite` after the bibliography's first round, stay exact. A build stopped by `limits.build_runs` while files still change reports the limit. Past the last round, what still changes is joined the same way: a [widening](https://doi.org/10.1145/512950.512973) of the [Kleene iteration](https://en.wikipedia.org/wiki/Kleene_fixed-point_theorem) the build is. 

The files an earlier engine run left on disk are read only with `load.build_files`.

### 12. When a name is looked up decides what it means

`\def` keeps a name in the body, `\edef` replaces it by what it means now. `\expandafter` and `\noexpand` move that moment token by token.
Two macros with the same text can therefore differ, and only the order of the run tells which one is meant.

<div class="ran-both agree-equal">

```tex
\documentclass{article}
\begin{document}
\def\who{Ann}
\def\late{Hello, \who}
\edef\early{Hello, \who}
\def\who{Bob}
\late{} and \early
\end{document}
```

<p>✓ Both print <code>Hello, Bob and Hello, Ann</code></p>
<figure class="page"><img class="ink" src="img/page-12-expansion-time.svg" width="205" alt="The page pdflatex makes"><figcaption>pdflatex, page 1</figcaption></figure>

<details><summary>Step through the run</summary>

<img src="img/steps-12-expansion-time.svg" alt="The run step by step">

</details>

<details><summary>Commands and output</summary>

```sh
$ satex trace --format compact -f 12-expansion-time.tex --set limits.seconds=60
l.5 \who ⇒ Ann
l.7 \late ⇒ Hello, \who 
l.4 \who ⇒ Bob
l.7 \early ⇒ Hello, Ann
$ satex query typeset -f 12-expansion-time.tex --set limits.seconds=60
7:6  paragraph  Hello, Bob and Hello, Ann
8:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

</details>

</div>

**What SaTeX does.** It expands at the moment TeX expands, with the definition in force there. Each use in the [graph](how-satex-works.md#10-the-graph-of-definitions-and-uses) points to the definition it read.

### 13. Code runs far from where it stands

`\aftergroup` and `\afterassignment` put a token aside for later, `\everypar` and the LaTeX hooks insert code at places the document never names.
The call and its effect are in different groups, often in different files.

<div class="ran-both agree-equal">

```tex
\documentclass{article}
\newcount\notes
\begin{document}
\def\note{\aftergroup\count}
\def\count{\advance\notes1 [\the\notes]}
{\note\itshape one} {two}
{\note\note three}
\end{document}
```

<p>✓ Both print <code>one[1] two three[2][3]</code></p>
<figure class="page"><img class="ink" src="img/page-13-later.svg" width="163" alt="The page pdflatex makes"><figcaption>pdflatex, page 1</figcaption></figure>

<details><summary>Step through the run</summary>

<img src="img/steps-13-later.svg" alt="The run step by step">

</details>

<details><summary>Commands and output</summary>

```sh
$ satex trace --format compact -f 13-later.tex --set limits.seconds=60
l.2 \newcount ⇒ \e@alloc \count \countdef {\count 10}\in… (defines \notes)
l.6 \note ⇒ \aftergroup \count 
l.6 \itshape ⇒ \not@math@alphabet \itshape \mathit \fon… (defines \delayed@f@adjustment \f@shape@saved \f@series@saved … 26 more)
l.4 \count ⇒ \advance \notes 1 [\the \notes ]
l.7 \note ⇒ \aftergroup \count 
l.4 \count ⇒ \advance \notes 1 [\the \notes ]
$ satex query typeset -f 13-later.tex --set limits.seconds=60
6:17  paragraph  one[1] two three[2][3]
8:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

</details>

</div>

**What SaTeX does.** The tokens put aside are part of the [state](how-satex-works.md#what-satex-knows-at-a-point), and the end of the group or the assignment reads them. So a finding there can still name the command that put them aside.

### 14. An error does not end the run

TeX repairs an error and goes on: it inserts a missing number, drops a token, closes a group. The text after an error depends on the repair.
An analysis that stops at the first error sees nothing of the rest, and one that skips the line gets another document.

<div class="ran-both agree-equal">

```tex
\documentclass{article}
\begin{document}
\dimen0=pt
Width \the\dimen0.
\end{document}
```

<p>✓ Both print <code>Width 0.0pt.</code></p>
<p>Errors:</p>
<ul><li>pdflatex: <code>l.3 Missing number, treated as zero.</code></li><li>SaTeX: <code>l.3 missing number before `p`, treated as zero</code></li></ul>
<figure class="page"><img class="ink" src="img/page-14-recovery.svg" width="110" alt="The page pdflatex makes"><figcaption>pdflatex, page 1</figcaption></figure>

<details><summary>Step through the run</summary>

<img src="img/steps-14-recovery.svg" alt="The run step by step">

</details>

<details><summary>Commands and output</summary>

```sh
$ satex trace --format compact -f 14-recovery.tex --set limits.seconds=60
l.4 \the\dimen0. ⇒ 0.0pt
$ satex query typeset -f 14-recovery.tex --set limits.seconds=60
4:2  paragraph  Width 0.0pt.
5:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

</details>

</div>

**What SaTeX does.** It repairs as [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web) does and goes on, and reports the error with the line that caused it. Here the number is missing, so both read it as 0 and print `0.0pt`.


