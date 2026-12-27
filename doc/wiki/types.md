<!-- generated from doc/src/wiki/types.md.in by satex-doc; do not edit -->

# Types

SaTeX works out what each argument of a command is meant to be, such as a color or a length, so that your editor can offer the right help for it. This page shows how that works and lists all these kinds. TeX has no types, only text. But a command that adds its argument to a length takes a length, and one that passes it to `\cite` takes a citation key.
SaTeX runs your command, watches how TeX reads each argument, and gives the argument that **type**. You do not have to declare anything.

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

`satex query explain` shows what SaTeX found out about the two commands. In the output, `signature` has one letter for each argument. `m` is a required argument, so `mm` means two of them and `m` one. (`o` would be an optional argument and `s` a star.) Whether an argument may be missing, and what the command then gets, is not part of the type: `left_out` says it, see [arguments](queries.md#which-arguments-a-command-takes).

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

So in your editor the first argument of `\note` completes color names and opens the color picker, and the argument of `\gap` gets the unit converter. The same works for a package's command, for an option of a TikZ picture (TikZ calls it a key, as in `color=red`) and for your own macro.

## What your editor does with a type

The type decides which help you get when the cursor is in the argument.

| Type of the argument | What you get |
|---|---|
| color | a preview of the color, color names, [color picker](type-plugins.md#color) |
| length | the value in other units, [converter](type-plugins.md#units) |
| label, citation key | completion that shows the target's text, go to definition, rename |
| file, package, class | completion of the files that exist, go to the file |
| key list | the keys SaTeX found, with their values and documentation ([keys](type-plugins.md#keys)) |

The [editor plugins](type-plugins.md) page lists all of them, and [you can write your own](writing-type-plugins.md) for a type.

## All types

This section is the list to look up what a type name in a hover or a query means. In the examples, the text in ⟨…⟩ is the argument that has the type. Some types are special cases of others: a label is a key, and a key is a name.

![The types as a tree, the most general one at the left](img/types.svg)

A `dimen` is a plain length such as `2pt`, and `glue` is a length that may also stretch and shrink, such as `2pt plus 1pt`. If one argument is used in two ways, SaTeX gives it the closest type that covers both (written $`\sqcup`$ below) ([`crates/core/src/analysis/roles.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/roles.rs), `Ty`):

$`\texttt{dimen} \sqcup \texttt{glue} = \texttt{glue} \qquad \texttt{label} \sqcup \texttt{citation key} = \texttt{key} \qquad \texttt{dimen} \sqcup \texttt{label} = \texttt{any}`$

So a length used both ways is `glue`, a key used both ways is just `key`, and two unrelated uses give `any`. `nothing` means that SaTeX has not seen any command read the argument. `any` means that it was read in ways that have nothing in common. The editor offers no help for either. The [domains page](domains.md#argument-types) says how SaTeX finds each type.

### The table

The table shows all types with an example of each at a glance.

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
