<!-- generated from doc/src/wiki/challenges.md.in by satex-doc; do not edit -->

# Why TeX is hard to analyze

A tool can read most programming languages without running them. It cannot do that for TeX: what a line means depends on everything that ran before it. This page shows the reasons, one example each, and what SaTeX does about them. Read [How SaTeX works](how-satex-works.md) first. [What TeX does](../../SEMANTICS.md) is the next chapter.

Each example is a complete document that is run through both `pdflatex` and SaTeX. The box under it says whether SaTeX found the same text. If SaTeX found more than one possible text, a table compares both paragraph by paragraph, and a list names the tests that SaTeX could not decide. The collapsed block has the commands to try it yourself.

In SaTeX's answers, these marks are **bold** in the tables, so that a `{`, `|` or `…` that the document itself typesets stays plain:

| Mark | Meaning |
|---|---|
| `⟦x⟧` | text in a box that SaTeX cannot say is on the page: the box is never used, or used on some paths only. A *path* is one possible way through a run. A box that is used (`\box`, `\copy`, `\unhbox`, `\raise` and similar) shows as normal text. A box that is never used does not count in the comparison, but its row is marked ⊇ |
| `{a\|b}` | `a` or `b`: SaTeX could not decide a test |
| `⟨?⟩` | a character that SaTeX does not know |
| `c…` | `c` once or more, written by a loop whose number of turns is unknown |
| `de·pen` | the line may be hyphenated at `·` |
| `a ¶ b` | on some paths a paragraph ends here and on others not |
| ✓ | the same text |
| = | the document draws random numbers. `pdflatex` was run 24 times, each time with another random seed, and SaTeX's possible texts are exactly the ones seen. 24 runs are a sample, so this does not prove that there is no other |
| ⊇ | SaTeX's possibilities contain every text that `pdflatex` typesets, and more. The answer is correct but less exact |
| ✗ | SaTeX misses a text that `pdflatex` typesets. This is a bug |
| `▢ name` | a picture, here a TikZ picture, in place of its drawing |

## How SaTeX models a TeX run

Before the single problems, this section says in short how SaTeX deals with all of them. TeX has no functions that return values. A macro only replaces itself in the input by other text, and TeX reads on. So SaTeX does not look at your file as a finished program. It runs TeX step by step and keeps track of this:

| In TeX | What it is |
|---|---|
| the input still to be read | what will happen next |
| definitions and registers | what TeX remembers |
| groups | changes that are undone at the end of the group |
| `\def` and `\let` while the document runs | the program changes itself |

To make sure that this ends, SaTeX keeps only a limited number of different inputs and values. After `limits.widen_after` (default 3) passes of a loop, it combines the values that still change, for example into a range of numbers.

## Related research

Other fields have met parts of this problem, and this list names them for readers who want to go further.

- **[λ-calculus](https://en.wikipedia.org/wiki/Lambda_calculus).** Expanding a macro puts its arguments into its body. But TeX has no variables with a scope: an argument is whatever the macro reads next.
- **[Term rewriting](https://en.wikipedia.org/wiki/Rewriting).** A macro is a rule that replaces the start of the input. In TeX the rules change while they are applied.
- **Macro processors** such as [m4](https://en.wikipedia.org/wiki/M4_(computer_language)) and the [C preprocessor](https://en.wikipedia.org/wiki/C_preprocessor) read their own output again, as TeX does. They do not typeset, and their syntax is fixed.
- **Lisp dialects that inspect themselves** have [fexprs](https://en.wikipedia.org/wiki/Fexpr), functions that receive their arguments unevaluated, and [3-Lisp](https://doi.org/10.1145/800017.800513) lets a program change its own interpreter. In TeX, `\meaning` lets a program look at its own code, and `\catcode` changes how it is read.
- **[Abstract interpretation](https://doi.org/10.1145/512950.512973)** runs a program on sets of possible values instead of single values. SaTeX does this with TeX. [SaTeX and other tools](other-tools.md) says more.
- **[Partial evaluation](https://en.wikipedia.org/wiki/Partial_evaluation)** runs the parts of a program that are known and keeps the rest.
- **[Control-flow analysis](https://en.wikipedia.org/wiki/Control-flow_analysis)** finds out which functions can be called where. Its variant k-CFA tells calls of one function apart by the last k calls before them. In TeX, a call is a macro together with its place in the input.

## The problems

Each problem below is one thing that TeX allows and that a tool which only reads the source cannot work out. Each comes with an example that you can try.

### 1. A document can change its own syntax

Even the meaning of single characters is not fixed in TeX.

`\catcode` changes what a character means, such as which character starts a command, while the document runs.
So nobody can split the file into commands before running it.
SaTeX therefore reads one character at a time, with the meanings the characters have at that moment, just as TeX does.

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
assumption  clock-assumed
```

</details>

</div>

### 2. Macros build and change other macros

A document can write its own commands while it runs.

A macro can add to another macro (`\g@addto@macro`), redefine itself, build a command name out of text with `\csname`, or read its own definition (`\meaning`).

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
assumption  clock-assumed
```

</details>

</div>

**What SaTeX does.** A definition made while the document runs changes what SaTeX remembers, and the run goes on with the new definition. Related research on analyzing code that changes itself: [Dalla Preda, Giacobazzi and Debray](https://www2.cs.arizona.edu/~debray/Publications/metamorphism.html).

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
assumption  clock-assumed
```

</details>

</div>

### 3. How many arguments a command takes is decided while it runs

From the source alone you often cannot tell where a command ends.

A command can look at the next character (`\@ifnextchar`), use the argument forms of `xparse`, or take everything up to a marker such as a dot.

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
l.3 \@ifnextchar ⇒ \let \reserved@d =[\def \reserved@a {\op…
l.3 \opt@with ⇒ (a)
l.8 \opt ⇒ \@ifnextchar [\opt@with \opt@without 
l.3 \@ifnextchar ⇒ \let \reserved@d =[\def \reserved@a {\op…
l.3 \opt@without ⇒ (none)
l.8 \upto ⇒ [everything up to the dot]
$ satex query typeset -f 03-arguments.tex --set limits.seconds=60
8:8  paragraph  (a) (none)b [everything up to the dot] after
9:15  page  page 1
assumption  clock-assumed
```

</details>

</div>

**What SaTeX does.** It reads the arguments as TeX does. If it does not know the text, it still remembers which kinds of characters the text can hold, such as digits, letters or braces. So some tests and searches for a marker can still be decided. It also makes an assumption for a `\catcode` change to an unknown character. If there are too many possible characters to list, characters such as `\`, `{`, `}` or `%` are taken to keep their category (`analysis.assume_unknown_char_catcode`). Without this, SaTeX could not reliably read anything after such a change. The assumption is wrong for a document that really changes one of them in this way. The second example has an unknown text `\x`, which is either `ab` or empty. Related work describes unknown strings in other languages as formal languages ([Christensen, Møller and Schwartzbach](https://www.brics.dk/JSA/), [Unevalizer](https://www.cs.au.dk/~amoeller/papers/unevalizer/)).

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

### 4. Tests can depend on the typeset result

A document can decide what to do by how large its own text turns out.

A test can ask how wide a box is or how full the page is.
The width of a box depends on the font, its kerning and ligatures, and much else.
To see what still fits, LaTeX tests `\pagegoal` (the height the page may have) and `\pagetotal` (the height used so far) when it places a float or splits a box over two pages.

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
l.3 \textit ⇒ \protect \textit  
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

In this example the italic `f` of the font `cmti10` is 3.07pt wide, so the first test takes `wide`. The second test asks whether the page is still empty, and SaTeX cannot decide that.

**What SaTeX does.** It computes typesetting only as far as a test needs it. A size it cannot compute exactly is a range, so a test may go both ways.

**How far it goes.** SaTeX does not typeset everything the way TeX does, and these are the differences.

- SaTeX breaks lines like TeX ([tex.web §§ 813](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15997)–[890](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L17438)) if it knows all the text, the font and the line settings. Otherwise it only knows a range for the number of lines.
- TeX breaks a paragraph as a whole, so later lines can change where earlier lines break, even across a forced break such as `\\` ([§ 836](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L16474), `\adjdemerits`). So SaTeX breaks the part before `\\` on its own only where the later text cannot change the result. Otherwise it keeps a range.
- By default, SaTeX assumes that pages break only where the document forces a break. This is the assumption `analysis.assume_forced_page_breaks`. SaTeX reports it as `forced-page-breaks` where a page may be full. Page numbers after that place may then be larger in the PDF.
- Under this assumption, material longer than `\vsize` collects on one page, which then stands for several pages. So when the output routine (the code that builds each page) splits off a part with `\vsplit`, SaTeX gives it the whole box. Otherwise a long column, such as a list of notes, would never fit, and SaTeX would make pages forever.
- With the assumption switched off, a page that may be full forks the run: in one path the output routine runs, in the other the text goes on.
- SaTeX does not choose the best place to break a page ([tex.web §§ 1005](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19552)–[1010](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19654)). So in SaTeX's run, floats that TeX would put on the next pages stay waiting until `\clearpage`, and their page numbers can differ.

**An example where the line breaks must be exact.** A TikZ node with `text width` is as high as its lines, and its rounded corners are drawn from that height. To get the same corners, SaTeX has to break the lines where `pdflatex` does.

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
l.4 \tikzpicture ⇒ \begingroup \tikz@startup@env \tikz@coll…
l.5 \node ⇒ \tikz@path@overlay {node}
$ satex query typeset -f s2-rounded-paragraph.tex --set limits.seconds=60
5:64  paragraph  files, depen-dencies, more
7:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

</details>

</div>

### 5. Packages run programs written in TeX

Much of what you see on a page is computed by packages during the compile.

pgf calculates with loops of macros, tcolorbox splits boxes, and hyperref and biblatex run extra code on every page. SaTeX runs all of this from the installed packages. Here `veclen(3,4)` gives `4.99994` and not 5, in `pdflatex` and in SaTeX, because pgf's arithmetic is only approximate and SaTeX runs the same code.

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
l.4 \pgfmathparse ⇒ \begingroup \pgfmath@catcodes \pgfmath@q…
l.4 \pgfmathresult ⇒ 4.99994
l.5 \tikz ⇒ \begingroup \tikz@startup@env \tikz@coll…
l.5 \draw ⇒ \path [draw]
$ satex query typeset -f 05-packages.tex --set limits.seconds=60
4:41  paragraph  4.99994▢ tikz
6:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

</details>

</div>

### 6. Some values change from run to run

Two compiles of the same files can differ.

The `.aux` file, where LaTeX notes labels and page numbers, does not exist on the first run. The time, `\pdfelapsedtime` and random numbers differ from run to run.
If SaTeX does not know what a macro contains, it cannot know how the text after it is read.
One unknown value can make many more: each undecided test doubles the ways through the document.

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
<ul><li>pdflatex: none</li><li>SaTeX: <code>l.8 (\end occurred when a conditional begun at 06-unknown.tex:6 was incomplete)</code></li></ul>
<figure class="page"><img class="ink" src="img/page-06-unknown.svg" width="118" alt="The page pdflatex makes"><figcaption>pdflatex, page 1</figcaption></figure>

Undecided:

- l.5: a character not known

<details><summary>Step through the run</summary>

<img src="img/steps-06-unknown.svg" alt="The run step by step">

</details>

<details><summary>Commands and output</summary>

```sh
$ satex trace --format compact -f 06-unknown.tex --set limits.seconds=60
l.3 \ref ⇒ \__cmd_start:nNNnnn {s}\ref  \ref code {…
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

**What SaTeX does.** For an undecided test it runs both arms and joins them again at `\fi`. A value that both arms left the same stays exact. Otherwise SaTeX keeps both possibilities. Once the tests at one place in a source line have split the run `limits.site_forks` times (default 64), SaTeX no longer follows both arms there. It records everything either arm could change. It reports this as `site-forks-widened`. Similar ideas are used in tools that analyze configurable C code ([TypeChef](https://doi.org/10.1145/2048066.2048128), [SuperC](https://doi.org/10.1145/2254064.2254103)).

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
assumption  clock-assumed
```

</details>

</div>

**Unknown values keep their relations.** A random number is unknown, but it is one and the same number each time it is used.
So SaTeX knows that a number minus itself is 0, as long as TeX's arithmetic is exact. The test below is therefore decided.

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
assumption  clock-assumed
```

</details>

</div>

**Unknown values must stay cheap.** LaTeX code often reads text one character at a time, for example when pgfmath reads a number or when LaTeX's output routine reads the marks on a page.
If each unknown character split the run, such a loop would run into `limits.site_forks` and lose its detail there.
So SaTeX keeps an unknown value compact: an unknown number as digits with a range, or a value as one of a few known texts. A loop that forks in every pass is a bug in SaTeX.

**An example: a missing label inside a TikZ picture.** Three TikZ nodes are placed relative to each other, and each contains a `\ref` in math. The label of the third one does not exist.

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
l.3 \usetikzlibrary ⇒ \pgfutil@ifnextchar [{\use@tikzlibrary }… (defines \tikz@library@positioning@loaded \tikz@library@positioning@atcode \tikz@library@positioning@barcode … 1 more)
l.6 \enumerate ⇒ \ifnum \@enumdepth >\thr@@ \@toodeep \el…
l.7 \item ⇒ \@hyper@itemfalse \if@nmbrlist \@hyper@i…
l.7 \label ⇒ \@bsphack \begingroup \UseHookWithArgume…
l.8 \item ⇒ \@hyper@itemfalse \if@nmbrlist \@hyper@i…
l.8 \label ⇒ \@bsphack \begingroup \UseHookWithArgume…
l.10 \tikzpicture ⇒ \begingroup \tikz@startup@env \tikz@coll…
… 7 more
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

### 7. It is not clear when a loop ends

A tool that runs a document has to make sure that it comes to an end.

TeX has no loop commands of its own. A loop is a macro that calls itself, often after `\expandafter`. How often it runs can depend on an unknown value.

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

**What SaTeX does.** It follows a loop exactly while it knows the values. A loop that depends on an unknown value is followed for `limits.widen_after` passes. Then SaTeX combines the values of all further passes, so that the result covers any number of passes. A macro that calls itself under an undecided `\if` is followed `limits.recursion_depth` (default 100) levels deep, and deeper levels are approximated. Related: [Van Horn and Might](https://doi.org/10.1145/1863543.1863553) on analyses that always end, [PDCFA](https://arxiv.org/abs/1007.4268) on matching each return with its call, and [Kuznetsov et al.](https://doi.org/10.1145/2254064.2254088) on when to join the states of two paths.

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

The next document has two macros that count the same number down. `\costly` also builds a box in every pass.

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
assumption  clock-assumed
```

</details>

</div>

### 8. Commands change settings for the whole document

A command can have effects far away from where you wrote it.

Registers and `\aftergroup` work on the whole document, and one macro may open a group that another one closes.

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
l.2 \itshape ⇒ \not@math@alphabet \itshape \mathit \fon…
l.6 \close ⇒ \endgroup 
$ satex query typeset -f 08-global-state.tex --set limits.seconds=60
5:42  paragraph  inside after the group italic upright
7:15  page  page 1
assumption  clock-assumed
```

</details>

</div>

### 9. Loops that define their own next step

Some loops do not even look like loops.

Macros can call each other and define the macros that continue the loop, with names built from a counter. Each step can then be a macro with a new name, so looking for a macro that calls itself would not find the loop.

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
assumption  clock-assumed
```

</details>

</div>

**What SaTeX does.** It follows the loop as long as it knows the counter. With an unknown counter, it combines the later passes as in problem 7. Related research is supercompilation, which runs a program on unknown input and stops where a state looks like a grown copy of an earlier one ([Sørensen and Glück](https://arxiv.org/abs/1005.5278), [Leuschel](https://doi.org/10.1007/3-540-36377-7_17)).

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
assumption  clock-assumed
```

</details>

</div>

### 10. pdfTeX, XeTeX and LuaTeX behave differently

The same file can give different results with different TeX programs.

They differ in fonts, line breaking and the Lua code that LuaTeX can run. A document can test which one is running.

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
assumption  clock-assumed
```

</details>

</div>

### 11. A document needs several runs

One compile is often not enough for a LaTeX document.

To get a finished PDF you run `pdflatex`, then perhaps `bibtex` or `biber` and `makeindex`, then `pdflatex` again, until the helper files stop changing. `latexmk` does this for you. Each run reads what the run before wrote: labels and page numbers from the `.aux`, the table of contents, the bibliography, column widths of `longtable` and the positions of TikZ's `remember picture`.

The runs may never agree. If a `\ref` changes from `??` to `12`, a line gets wider, a page break moves and a `\pageref` changes. A `\pageref` can even move its own target: its new number is a little wider, which pushes the label to the next page, and the next run moves it back. Then the two page numbers alternate, and no number of runs settles them.

In this example the label was on page 1 in the kept `.aux` file. So this run starts a new page and writes page 2. The next run reads 2, does not start a new page and writes 1 again.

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
l.4 \pageref ⇒ \__cmd_start:nNNnnn {s}\pageref  \pagere…
l.5 \getpagerefnumber ⇒ \romannumeral \ltx@ifundefined {r@x}{\ex…
l.5 \ifnum\getpagerefnumber{x}=1 ⇒ undecided
l.5 \getpagerefnumber ⇒ \romannumeral \ltx@ifundefined {r@x}{\ex…
l.5 \ifnum\getpagerefnumber{x}=1 ⇒ undecided
l.5 \newpage ⇒ \if@noskipsec \ifx \@nodocument \relax \…
l.6 \label ⇒ \@bsphack \begingroup \UseHookWithArgume…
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

**What SaTeX does.** SaTeX runs all these steps itself and needs no files from an earlier `pdflatex` run. One run of the document is a **round**, and the rounds together are the **build**. The files a round writes are kept in memory, and the first round starts without any. SaTeX ignores the `.aux` and other files that `pdflatex` left on your disk, unless you set `load.build_files: true` in `satex.yaml`.

- Another round starts only if a changed line is one the round used, such as a label, a citation or a macro that the line defines. A line that nobody refers to, or that only changes the table of contents, does not start a new round.
- The new round starts where the document first reads a changed file. The part before that is not run again.
- A line that two rounds in a row change, such as a page number, is followed exactly for `limits.build_widen_after` (default 2) rounds. After that the next round reads the line as "the old value or the new one". The result then covers both, so a further change needs no further round.
- SaTeX does at most `limits.build_runs` rounds (default 4). If the files still change then, it reports this. The report shows the last round.

### 12. When a name is looked up decides what it means

A command inside a definition can be read now or later, and the two differ.

`\def` stores a name in the macro body. `\edef` replaces the name by what it means at that moment. `\expandafter` and `\noexpand` move that moment.
So two macros with the same text can behave differently.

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
assumption  clock-assumed
```

</details>

</div>

**What SaTeX does.** It expands a name when TeX would, with the definition that is valid then. In the [dependency graph](how-satex-works.md#10-definitions-and-uses), each use points to the definition it read.

### 13. Code runs later than where it is written

The order in which code runs is not the order in which you read it.

`\aftergroup` and `\afterassignment` set a command aside to run later. `\everypar` and LaTeX's hooks insert code at places that your document never names.
The place where the code is written and the place where it runs can be in different groups and files.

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
l.6 \itshape ⇒ \not@math@alphabet \itshape \mathit \fon…
l.4 \count ⇒ \advance \notes 1 [\the \notes ]
l.7 \note ⇒ \aftergroup \count 
l.4 \count ⇒ \advance \notes 1 [\the \notes ]
$ satex query typeset -f 13-later.tex --set limits.seconds=60
6:17  paragraph  one[1] two three[2][3]
8:15  page  page 1
assumption  clock-assumed
```

</details>

</div>

**What SaTeX does.** It remembers the commands that were set aside and runs them at the end of the group or after the assignment. A warning or error reported in such a command can still name the command that set it aside.

### 14. An error does not end the run

A tool has to know what TeX does after a mistake, or everything that follows is wrong.

When TeX finds an error, it repairs it and goes on: it inserts a missing number, drops a token or closes a group. The text after the error depends on that repair.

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
assumption  clock-assumed
```

</details>

</div>

**What SaTeX does.** It repairs the error the same way, goes on and reports the error with its line. Here the number is missing, so `pdflatex` and SaTeX both read 0 and print `0.0pt`.


