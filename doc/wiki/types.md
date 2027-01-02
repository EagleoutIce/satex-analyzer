<!-- generated from doc/src/wiki/types.md.in by satex-doc; do not edit -->

# Types

In your own `\newcommand\note[2]{\textcolor{#1}{#2}}`, the editor offers color names and a color picker for the first argument, without any declaration. TeX has no types, only text. But `\note` passes `#1` on to `\textcolor`, which reads a color. SaTeX runs the command, watches how each argument is read and gives it that **type**. The example defines two such commands:

```tex
\documentclass{article}
\usepackage{xcolor}
\newcommand\note[2]{\textcolor{#1}{#2}}
\newcommand\gap[1]{\vspace{#1}}
\begin{document}
\note{red}{Read this.}
\gap{2pt}
\end{document}
```

`satex query explain` shows what SaTeX found out about them. `signature` has one letter for each argument: `m` is required, `o` optional, `s` a star ([more](queries.md#which-arguments-a-command-takes)).

```text
$ satex query explain '\note' -f doc/src/wiki/types/own.tex
\note @ own.tex:3:12
  tag        macro
  context    outside environments
  usage      \note{⟨color name⟩}{⟨arg2⟩}
  signature  mm
  types      #1 color name
  takes      2
  uses       1 time, in this run
  by         \newcommand
  expands    \textcolor
  body       \textcolor {#1}{#2}
  file       doc/src/wiki/types/own.tex:3
```

```text
$ satex query explain '\gap' -f doc/src/wiki/types/own.tex
\gap @ own.tex:4:12
  tag        macro
  context    outside environments
  usage      \gap{⟨glue⟩}
  signature  m
  types      #1 glue
  takes      1
  uses       1 time, in this run
  by         \newcommand
  expands    \vspace
  body       \vspace {#1}
  file       doc/src/wiki/types/own.tex:4
```

The `types` row names the type of `#1`: a color name for `\note` and glue (a length that may stretch) for `\gap`. So `\gap{…}` gets the unit converter.

## What your editor does with a type

| Type of the argument | What you get |
|---|---|
| color | a preview of the color, color names, [color picker](type-plugins.md#color) |
| length | the value in other units, [converter](type-plugins.md#units) |
| label, citation key | completion that shows the target's text, go to definition, rename |
| file, package, class | completion of the files that exist, go to the file |
| key list | the keys SaTeX found, with their values and documentation ([keys](type-plugins.md#keys)) |

The same works for a package's command and for a TikZ option such as `color=red` ([all editor plugins](type-plugins.md)).

## All types

In the pictures' examples, the text in ⟨…⟩ is the argument with the type. A label is a special key, and a key a special name.

![The types as a tree, the most general one at the left](img/types.svg)

A `dimen` is a length such as `2pt`, `glue` one that may stretch, such as `2pt plus 1pt`. An argument used in two ways gets the closest type that covers both, written $`\sqcup`$:

$`\texttt{dimen} \sqcup \texttt{glue} = \texttt{glue} \qquad \texttt{label} \sqcup \texttt{citation key} = \texttt{key} \qquad \texttt{glue} \sqcup \texttt{number} = \texttt{quantity}`$

A name can be any text. So if one use takes a name and the other reads a number, a length or a file, that other use decides: with `\label{#1}\vspace{#1}` the argument is a `glue`.

`nothing` means that no command has read the argument yet. For `nothing` and `any` the editor offers no help ([how types are found](domains.md#argument-types)).

### The table

| Label | Meaning | Example |
|---|---|---|
| `any` | no information, the join of unrelated types |  |
| `quantity` | a number, dimen, glue or muglue | `\numexpr1+⟨\dimexpr 1pt\relax⟩` is read as a quantity |
| `number` | ⟨number⟩, read by `scan_int`, below `quantity` | `\penalty⟨100⟩` |
| `dimen` | ⟨dimen⟩, read by `scan_dimen`, below `glue` | `\kern⟨2pt⟩` |
| `glue` | ⟨glue⟩, a dimen with optional stretch and shrink, below `quantity` | `\hskip⟨1pt plus 1fil⟩` |
| `muglue` | ⟨mudimen⟩ or ⟨muglue⟩, below `quantity` | `\mskip⟨3mu⟩` |
| `box` | a box register's number, below `number` | `\setbox⟨0⟩\hbox{}` |
| `register` | a register of a kind the text does not fix, what a body assigns `#1` to | `\def\x#1#2{\advance⟨#1⟩ by #2}` |
| `control sequence` | a control sequence an assignment defines | `\def⟨\foo⟩{}` |
| `conditional` | a conditional `\newif` defines, `\if⟨name⟩`, below `control sequence` | `\newif⟨\ifdraft⟩` |
| `options` | the key list a load takes in its optional argument | `\usepackage⟨[a,b]⟩{x}` |
| `date, at least` | a release date a body compares with the one a file provides, read as a number, below `text` |  |
| `text` | balanced text of any kind | `\textbf{⟨a name or code⟩}` |
| `name` | characters forming a name, below `text` | `\csname ⟨foo⟩\endcsname` |
| `definition body` | a definition's replacement text, code, below `text` | `\def\x{⟨\kern1pt⟩}` |
| `overlay specification` | text a command reads between `<` and `>`, beamer's overlay specification, below `text` | `\only<⟨2-⟩>{x}` |
| `tl variable`, `seq variable`, `prop variable`, `fp variable`, `bool variable`, `regex variable`, `coffin variable`, `flag variable`, `intarray variable`, `cctab variable` | an expl3 variable, by the module of the function that made or set it in the run (`\tl_set:Nn`, `\seq_new:N`), below `control sequence` | `\tl_set:Nn⟨\l_my_tl⟩{x}` |
| `str variable`, `clist variable` | a string or comma list, which expl3 keeps as token lists, below `tl variable` | `\str_set:Nn⟨\l_my_str⟩{x}` |
| `int variable` | an expl3 variable, by the module of the function that made or set it in the run (`\tl_set:Nn`, `\seq_new:N`), below `count register` | `\tl_set:Nn⟨\l_my_tl⟩{x}` |
| `dim variable` | an expl3 variable, by the module of the function that made or set it in the run (`\tl_set:Nn`, `\seq_new:N`), below `dimen register` | `\tl_set:Nn⟨\l_my_tl⟩{x}` |
| `skip variable` | an expl3 variable, by the module of the function that made or set it in the run (`\tl_set:Nn`, `\seq_new:N`), below `skip register` | `\tl_set:Nn⟨\l_my_tl⟩{x}` |
| `muskip variable` | an expl3 variable, by the module of the function that made or set it in the run (`\tl_set:Nn`, `\seq_new:N`), below `muskip register` | `\tl_set:Nn⟨\l_my_tl⟩{x}` |
| `count register` | a count register an assignment names, below `number` | `\advance⟨\count@⟩ by 1` |
| `dimen register` | a dimen register an assignment names, below `dimen` | `\advance⟨\parindent⟩ by 1pt` |
| `skip register` | a skip register an assignment names, below `glue` | `\advance⟨\parskip⟩ by 1pt` |
| `muskip register` | a muskip register an assignment names, below `muglue` | `\advance⟨\medmuskip⟩ by 1mu` |
| `toks register`, `attribute register`, `box register`, `read register`, `write register` | the other registers an assignment names | `⟨\toks@⟩={a}` |
| `counter` | the name of a LaTeX counter, `c@⟨counter⟩`, below `name` | `\setcounter{⟨section⟩}{1}` |
| `dimen name`, `skip name`, `muskip name`, `toks name`, `attribute name`, `box name`, `read name`, `write name` | the name of a register of that kind a `\csname` forms, below `name` | `\csname dimen⟨foo⟩\endcsname` |
| `key` | a key of no known kind, below `name` | `\mykey{⟨x⟩}` of unknown role |
| `label` | a label a command defines or references, below `key` | `\ref{⟨sec:intro⟩}` |
| `citation key` | a bibliography entry's key, below `key` | `\cite{⟨knuth84⟩}` |
| `option key` | an option or key a key list names, below `key` | `\usepackage[⟨draft⟩]{x}` |
| `pgf key` | a key pgfkeys stores under its family's path, below `key` | `\draw[⟨thick⟩]` is `/tikz/thick` |
| `environment name` | an environment's name, below `key` | `\begin{⟨itemize⟩}` |
| `declared key` | a key a document command declares and others read by its name, below `key` | `\gls{⟨graph⟩}` after `\newglossaryentry{graph}` |
| `index entry` | a term an index or glossary program sorts, below `key` | `\index{⟨source⟩}` |
| `color name` | a color's name, which a `\csname` forms for its definition, below `key` | `\color{⟨brand⟩}` |
| `code language` | a programming language a code listing highlights, below `key` | `\begin{lstlisting}[language=⟨Python⟩]`, `\begin{minted}{⟨python⟩}` |
| `file` | a file of no known kind, below `name` | `\input{⟨a⟩}` read as `.bib` and `.tex` |
| `TeX file (.tex)` | a file read as TeX source, below `file` | `\input{⟨chapter1⟩}` |
| `package (.sty)` | a package, below `file` | `\usepackage{⟨amsmath⟩}` |
| `class (.cls)` | a document class, below `file` | `\documentclass{⟨article⟩}` |
| `bibliography database (.bib)` | a BibTeX database, below `file` | `\bibliography{⟨refs⟩}` |
| `bibliography style (.bst)` | a BibTeX style, below `file` | `\bibliographystyle{⟨plain⟩}` |
| `biblatex bibliography style (.bbx)` | a biblatex bibliography style, below `file` | `\usepackage[style=⟨authoryear⟩]{biblatex}` |
| `biblatex citation style (.cbx)` | a biblatex citation style, below `file` | `\usepackage[citestyle=⟨numeric⟩]{biblatex}` |
| `theme (.sty)` | a package the code names by a prefix around the text, below `file` | `\usetheme{⟨Madrid⟩}` |
| `graphic file` | a figure, its extension decided by the run, below `file` | `\includegraphics{⟨fig⟩}` |
| `nothing` | no text, below every type |  |
