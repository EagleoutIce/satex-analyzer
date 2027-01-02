<!-- generated from doc/src/wiki/queries.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# Queries

A query answers a question about your document, such as where a command comes from or which files it reads. `satex query NAME -f FILE` runs one. `satex query --list` names them all with an example each, and `satex query NAME --help` explains one. A name after the query keeps the rows about it, such as `satex query files article.cls`. The examples analyze `samples/paper.tex`.

The answer is a table. All queries take these options:

- `--filter EXPR` keeps the rows that match, as in `'tag=macro and arity>0'` (only macros that take arguments). A field that the query does not have is an error.
- `--format json` or `csv` changes the output.
- The [general options](cli.md), such as `--set`.

SaTeX does not always know a value, for example one the user types at a prompt. It then shows what the value may be: `⟨0 to 9⟩` is a number in that range, `{a|b}` is one of these two texts, `⟨?⟩` or `…` is any text. In the same way it follows both arms of a conditional (`\if…`) it cannot decide. Each way through the document is called a path.

SaTeX stores the run, so a second query on an unchanged document does not run it again.


**[Names](#names)**

- [definitions](#definitions): every macro, environment and register the document or its packages define
- [letters](#letters): where a punctuation character becomes a letter or stops being one: what names are typeable where (since 0.2.6)
- [options](#options): the keys an environment or command's optional argument accepts
- [keys](#keys): every key defined at the end of the run (pgfkeys, l3keys, keyval) and what each does
- [exports](#exports): the names installed packages define, each with the package or library to load (since 0.2.5)
- [library](#library): every installed name and the run's keys, with their documentation (since 0.2.10)
- [scope](#scope): the control sequences visible at `--at` for completion (since 0.2.11)
- [explain](#explain): what each named control sequence means and where it comes from (since 0.2.11)
- [controls](#controls): everything a switch, option or conditional governs, or without a name the ones in effect (since 0.2.11)
- [feature-model](#feature-model): a package's options and keys as a feature model: types, defaults and what setting each implies, overrides or excludes (since 0.2.11)

**[What the run did](#what-the-run-did)**

- [trace](#trace): every step: macro expansions, primitives run, changes made (only with `trace: true`, or use `satex trace`)
- [expansions](#expansions): how often each macro was expanded during the run
- [calls](#calls): which control sequences each macro's body invokes
- [recursion](#recursion): macros that call themselves, directly or through others
- [side-effects](#side-effects): definitions and assignments a macro makes when called
- [catcodes](#catcodes): explicit \catcode assignments the document makes
- [occurrences](#occurrences): package banners, passed options and other one-off events
- [produces](#produces): where a given text can come from, expanded or not
- [tokens](#tokens): the token stream the mouth produces, before anything is expanded (since 0.2.11)

**[Files and setup](#files-and-setup)**

- [files](#files): every file read, in the order it was opened
- [dependencies](#dependencies): files, packages and classes read, and what loaded each
- [dependency-graph](#dependency-graph): the program dependence graph as records: calls, definitions and uses, and what each depends on
- [project](#project): document class, engine and build settings detected or assumed, and the detected TeX installation with its searched trees
- [config](#config): the `satex.yaml` files that apply, and each setting that differs from the default with the place that set it (since 0.2.11)
- [compat](#compat): per TeX Live release (`--texlive`), whether it has each command, package, option and package date the document uses: `ok`, `no` or `?` (since 0.2.11)
- [summary](#summary): what the document and every file it loads contribute (since 0.2.11)
- [updates](#updates): whether each loaded package is its newest release (since 0.2.11)
- [clones](#clones): code that stands in more than one package (since 0.2.11)
- [tlver](#tlver): which TeX Live releases ship each named control sequence, package or file, from the version database (since 0.2.11)

**[The typeset result](#the-typeset-result)**

- [outline](#outline): headings, captions and what \addcontentsline and \addtocontents add, with number, page and label (since 0.2.11)
- [typeset](#typeset): the text the document typesets, one row per paragraph (since 0.2.0)
- [previews](#previews): every arrow tip, shape, pattern and font sample completion can show, drawn by TeX (since 0.2.0)
- [tagging](#tagging): PDF tagging: whether it is on, the standard, language, title and each package's status (since 0.2.5)

**[What SaTeX itself decided](#what-satex-itself-decided)**

- [diagnostics](#diagnostics): what satex noticed while interpreting, apart from lint rules
- [gaps](#gaps): constructs the run could not interpret, grouped by cause
- [plugins](#plugins): what each plugin chose for this run, and why
- [type-plugins](#type-plugins): the editor's type plugins: the types each triggers on and its features (since 0.2.0)

## Names

### definitions

What do my document and packages define?

```text
$ satex query definitions -f samples/paper.tex --filter "origin=document and part_of=''"
tag          name         signatu…  left_out    paramet…  comment                   arguments                 body      file           
switch       \ifdraft                                                                                                   paper.tex      @ paper.tex:3:7
switch       \ifmy@draft                                                                                                mypackage.sty  @ mypackage.sty:6:7
switch       \ifmy@wide                                                                                                 mypackage.sty  @ mypackage.sty:7:7
option       \ds@draft                                                                                        \my@dra…  mypackage.sty  @ mypackage.sty:9:16
option       \ds@final                                                                                        \my@dra…  mypackage.sty  @ mypackage.sty:10:16
… 16 more lines omitted
```

- `origin` is `document` for files in the folder of the main file or below it, and `library` for all others, including files that the run wrote, such as `.aux`.
- `part_of`: one call can define several names, as `\newif\ifdraft` also defines `\drafttrue`. Such a further name holds the main one here, and `part_of=''` leaves it out.
- `means`: what an alias without a `body` means, as `\relax`, or `undefined` where `\let` copied an undefined name. Empty where a later assignment replaced it.
- `same_counter`: other names of the same counter, made with `\newcounteralias`, `aliascnt` or `\let\c@lemma\c@theorem`. A step of one steps the other.

### letters

Where can `@` or another punctuation character be part of a command name?

Only a letter can be part of a command name. TeX decides what a letter is by the category code of each character, which code such as `\makeatletter` changes. Each row is such a change and the line of yours that caused it. Line 0 lists what is a letter from the start of a file.

```text
$ satex query letters -f samples/paper.tex
char  letter  file           
@     true    paper.tex      @ paper.tex:3:1
@     false   paper.tex      @ paper.tex:3:1
@     true    paper.tex      @ paper.tex:5:12
@     false   paper.tex      @ paper.tex:5:12
@     true    paper.tex      @ paper.tex:6:12
… 78 more lines omitted
```

### scope

Which commands can I write at this place? `--at [FILE:]LINE:COL` names the place, and `--all` adds internal names.

```text
$ satex query scope -f samples/paper.tex --at 11:1
tag          name                                    usage     does      file                
switch       \draftfalse                             \draftf…            paper.tex           @ paper.tex:3:7
switch       \drafttrue                              \draftt…            paper.tex           @ paper.tex:3:7
environment  \endmybanner                            \begin{…            mypackage.sty       @ mypackage.sty:39:17
macro        \hello                                  \hello              preamble.tex        @ preamble.tex:1:1
switch       \ifdraft                                \ifdraft  Always …  paper.tex           @ paper.tex:3:7
… 10747 more lines omitted
```

### explain

What does a command mean and where does it come from? See [Explain](#explain).

### controls

What does a switch, option or conditional change? See [Controls](#controls).

### tokens

Why does TeX read my line differently from how I wrote it? This lists what TeX reads before it expands anything: each command name, and each character with its category code.

```text
$ satex query tokens -f samples/paper.tex
kind  name            detail  
cs    \documentclass          @ 1:1
char  [               cat 12  @ 1:15
char  1               cat 12  @ 1:16
char  1               cat 12  @ 1:17
char  p               cat 11  @ 1:18
… 1209 more lines omitted
```

### options

What can I write in the brackets of a command? `--for NAME` lists the keys, with their `choices` where only some values are allowed. A command with a plain optional argument comes back as `positional`, as `mybanner` in `samples/mypackage.sty` does:

```text
$ satex query options --for mybanner -f samples/mypackage.sty
kind        name       detail                                                                                           
positional  \mybanner  takes an optional argument (\begin{mybanner}[⟨arg1⟩ = plain] … \end{mybanner}) not read throug…
```

SaTeX follows the command's code to the key package that reads the list (keyval, xkeyval, pgfkeys, l3keys or a copy such as the one in enumitem). Keys with `@` in the name are left out.

### keys

Which `key=value` settings exist, and what do they do? `--prefix PATH` keeps the keys below a path, such as `/tikz`.

```text
$ satex query keys -f samples/keys.tex
key                       dialect  kind         target                    argument   default                   initial                   choices                   value                     file            
/demo                     pgfkeys  is family                                                                                                                       \edef \pgfkeysdefaultpa…  keys.tex        @ keys.tex:5:1
/demo/color               pgfkeys  style                                             red                                                                           \pgfkeysalso {fill=#1, …  keys.tex        @ keys.tex:5:1
/demo/draft               pgfkeys  is if                                             true                                                true, false               \pgfkeys@handle@boolean…  keys.tex        @ keys.tex:5:1
/demo/family              pgfkeys  initial                                                                     /demo                                               /demo                     keys.tex        @ keys.tex:5:1
/demo/label               pgfkeys  code args                                                                                                                       \def \demolabel {#1: #2}  keys.tex        @ keys.tex:5:1
… 2083 more lines omitted
```

`dialect` is the key system, `keyval` covering `\define@key`, kvoptions and xkeyval. `target` is the macro or key that the value goes to, and `initial` the value before your document set it. `may` marks a key that only some paths define, and `internal` one you cannot write in a key list. The values of `kind` that are not plain:

| `kind` | The key |
| --- | --- |
| `initial` | only holds a value |
| `code` | runs code with its value |
| `style` | sets other keys |
| `is family` | is a group of keys |
| `is choice`, `choice` | accepts only the listed values |
| `is if` | takes `true` or `false` and sets a TeX switch |
| `store in` | saves the value in a macro |
| `forward to`, `link` | passes the value to another key, or reads that of another |
| `search also` | names other places to look for missing keys |

### exports

Which package do I have to load to get a command? `satex query exports '\toprule'`. And what does a package define? `satex query exports booktabs`

The rows cover the commands, environments, TikZ arrow tips, shapes and keys of all installed packages, read from their files without running them. `file` is what to load. `role` is `first` for the package to load, `fallback` for another to try if that one fails, and `also` for a file that defines the name too. Rows with an empty `name` describe a package: what it always loads (`always`) and how many files load it (`loads`).

### library

I do not know the name of the command I need. This lists every command, environment and key that your installation or document provides, with `usage`, a first sentence (`text`) and a `link` to the manual where the documentation has them. The first file is where your document got the name, or else the package to load. The [library search](https://eagleoutice.github.io/satex-analyzer/search/) on the website searches these rows as you type.

### feature-model

Which options of a package work together and which clash? `satex query feature-model PKG…` takes packages or classes, by default the ones your document loads.

```text
$ satex query feature-model -f samples/mypackage.sty --format uvl
features
    "mypackage"
        optional
            "mypackage/*"
            "mypackage/draft"
            "mypackage/final" {initial true}
            "mypackage/wide"
    // one holds, in whatever order given (mypackage/\ifmy@draft): "mypackage/final" over "mypackage/draft"
    // overrides: "mypackage/draft" "mypackage/final"
```

SaTeX loads the package alone, without options, in the class `load.alone`, sets each option or key by itself and records what changes. Only `value` (what your document leaves it at) and `applied` (where it sets it) come from your document. The columns:

| Field | What it says |
| --- | --- |
| `type`, `initial` | `flag`, `bool`, `choice`, `value` or `style`, and whether the package sets it itself (`unknown` where the run does not show it) |
| `implies`, `applies` | the features it switches on and the values it gives them |
| `sets`, `loads`, `passes` | the switches it sets, the packages it loads, the options it passes on |
| `governs` | the commands that are defined differently when it is set |
| `errors` | errors it always raises |
| `overrides`, `group` | features that replace each other. The one LaTeX runs last wins: `\ProcessOptions` runs options in the order the package declared them (the model says `in whatever order given`), `\ProcessOptions*` and key setters in yours (`the last set`) |
| `excludes`, `may_exclude` | features that raise an error together. `may_exclude` depends on a value SaTeX does not know |
| `usage`, `may` | `load`: may only be set while loading. `may`: exists only on some paths |
| `effects`, `note` | how sure the row is (`exact`, `may`, `unknown`, `none`), and what was not tried |

Not every pair of features is tried. If `note` says that something was left out, name one package and raise `limits.feature_steps`.

`--format uvl` writes the [Universal Variability Language](https://universal-variability-language.github.io/) and `--format dot` a Graphviz graph. Overrides, groups and conditional restrictions become UVL comments or dashed edges, so a UVL tool still lets you pick both.

## What the run did

### trace

What happens, step by step? `satex trace -f FILE` (`satex query trace` answers nothing unless `trace: true` is set). [Debugging](debugging.md) shows how to find a fault with it.

```text
$ satex trace -f samples/paper.tex --lines 10:11
index  step    name         detail                        file       
34     expand  \newcommand                                paper.tex  @ paper.tex:11:1
35     define  \highlight   \long macro:#1->\textbf {#1}  paper.tex  @ paper.tex:11:13
```

A step with a higher `depth` runs inside the call above it. `fork` says which arm of each undecided conditional the step is in, counted from 0: `1.0` is the second arm of the outer one and the first of the inner one.

- `--lines FROM:TO` records these lines of the main file and all their commands do. `--from` and `--to` take `[FILE:]LINE[:COL]`, and `--steps FROM:TO` takes step numbers.
- `--include-internal` also shows the steps inside packages, classes and the kernel.
- `--format compact` shows in at most 8 lines what each command expands to, how conditionals came out and which commands are undefined.
- `--inject TEXT --at PLACE` reads TEXT at PLACE as if it stood there. The file is not changed.

A run records at most `limits.trace` steps and then reports `trace-truncated`. Narrow the range rather than raising the limit.

#### The stepper

`satex trace -i` walks through the run in the terminal. It shows the line, what the step does and what is defined, with a dot on what changed. Enter goes into the next step, `o` over a call, `u` out of it, `p` back and `q` quits. `?` lists all keys. When the input is a pipe, it prints one step at a time and reads commands line by line.

In the playground, right-click a command and choose **Trace expansion** to see the steps as a tree, which you can export as JSON or CSV.

#### The state at each step

Where does a value become vague? `--state` records what SaTeX knew at every step. Use `--format json` or `csv`, the text table does not show it.

| Key | What it contains |
| --- | --- |
| `paths` | paths followed now (`live`), splits (`forks`), the most at once (`peak`), and why waiting paths are not joined (`apart`) |
| `choices` | the undecided conditionals of this path and the arm taken |
| `mode` | the TeX modes the path may be in |
| `conditionals`, `groups` | the open ones, innermost first. `many` stands for any number, even none |
| `input` | what TeX reads next |
| `bindings` | meaning and register value of the current name and the names ahead. `may` lists meanings of joined paths |
| `paired` | names whose values go together: if one arm sets `\a` to 1 and `\b` to x and the other 2 and y, then 1 never comes with y |
| `catcodes` | category codes of the punctuation characters |

A `value` has a type, such as `number` or `dimen` ([argument types](domains.md#argument-types)), and is `exact`, a range `[lo, hi]`, a `set` or `unknown`. `limits.trace_state` shortens long lists. In the playground, switch on *dev mode* in the settings.

### expansions

Which macros ran, and how often?

```text
$ satex query expansions -f samples/paper.tex --filter 'name=\newcommand'
name         count  package         file                
\newcommand  1      article         article.cls         @ article.cls:48:1
\newcommand  1      article         article.cls         @ article.cls:203:3
\newcommand  1      article         article.cls         @ article.cls:268:1
\newcommand  1      article         article.cls         @ article.cls:302:1
\newcommand  1      article         article.cls         @ article.cls:306:1
… 163 more lines omitted
```

### calls

Which commands does the body of a macro use?

```text
$ satex query calls -f samples/paper.tex --filter 'name=\maketitle'
name        callee                  
\maketitle  \@ifnextchar
\maketitle  \let
\maketitle  \@footnotetext
\maketitle  \@footnotemark
\maketitle  \H@@footnotetext
… 6 more lines omitted
```

### recursion

Which macros call themselves, directly or through others? Recursion is listed even when it stops. In `doc/src/wiki/queries/demo.tex`, `\countdown` calls itself until its number reaches 0:

```text
$ satex query recursion -f doc/src/wiki/queries/demo.tex --filter 'name=\countdown'
name        kind    cycle       file      
\countdown  direct  \countdown  demo.tex  @ demo.tex:8:12
```

### side-effects

Where does a command come from that I never defined? This lists what a call defines or assigns, such as the switches of `\newif`. A `\def` or `\newcommand` that you write yourself is not listed.

```text
$ satex query side-effects -f samples/paper.tex --filter 'file=paper.tex'
tag                  name                       detail                       file       
macro-call           \documentclass             while expanding at 731:7     paper.tex  @ paper.tex:1:1
macro-call           \newif                     while expanding at 1:1       paper.tex  @ paper.tex:3:1
variable-definition  \ifdraft                   while expanding at 3:1       paper.tex  @ paper.tex:3:7
variable-definition  \drafttrue                 while expanding at 3:1       paper.tex  @ paper.tex:3:7
variable-definition  \draftfalse                while expanding at 3:1       paper.tex  @ paper.tex:3:7
… 126 more lines omitted
```

### catcodes

Where does my document change what a character means with `\catcode`? `demo.tex` makes `!` active:

```text
$ satex query catcodes -f doc/src/wiki/queries/demo.tex
code  kind    key  detail     
13    Active  !    was Other
```

### occurrences

When did something happen? It lists events with their place: a package identifying itself, an option passed to it, a heading, an environment that opens.

An error is marked `possible: true` where SaTeX did not know a value it depends on. TeX may not raise it then.

```text
$ satex query occurrences -f samples/paper.tex --filter 'kind=identification'
kind            key                   detail                           file                  
identification  article               2025/01/22 v1.4n Standard LaTe…  article.cls           @ article.cls:45:1
identification  size11.clo            2025/01/22 v1.4n Standard LaTe…  size11.clo            @ size11.clo:44:1
identification  amsmath               2025/07/09 v2.17z AMS math fea…  amsmath.sty           @ amsmath.sty:29:1
identification  amstext               2024/11/17 v2.01 AMS text        amstext.sty           @ amstext.sty:26:1
identification  amsgen                1999/11/30 v2.0 generic functi…  amsgen.sty            @ amsgen.sty:26:1
… 38 more lines omitted
```

### produces

Which line wrote this text of the PDF? `--text` is a literal, case-sensitive part of it.

```text
$ satex query produces -f samples/paper.tex --text 1.5em
kind        tag          name           detail                                      file           
source      class                       \vskip 1.5em%                               article.cls    @ article.cls:184:14
source      class                       \vskip 1.5em%                               article.cls    @ article.cls:243:12
source      class                       \vskip 1.5em}                               article.cls    @ article.cls:253:10
source      class                       \itemindent -1.5em%                         article.cls    @ article.cls:392:40
source      class                       \advance\leftmargin 1.5em}%                 article.cls    @ article.cls:395:45
source      class                       {\list{}{\listparindent 1.5em%              article.cls    @ article.cls:399:40
source      class                       \setlength\@tempdima{1.5em}%                article.cls    @ article.cls:532:26
… 11 more lines omitted
```

`kind` says how the text arises: `source` (written in a file, `tag=comment` if commented out), `macro body`, `value` (of a register, counter or length, in pt), `occurrence` (a label or title), `metadata` (`\title`, `\author`, `\date`) or `expansion` (the result of a macro call).

## Files and setup

### files

Which files does my document read, in order?

```text
$ satex query files -f samples/paper.tex
id   kind     file                                      
0    input    paper.tex
1    input    pdflatex.ini
2    input    pdftexconfig.tex
3    input    latex.ltx
4    input    texsys.cfg
… 302 more lines omitted
```

### summary

What does each loaded file add? `--all` lists the names each defines, `--depth N` limits the load tree.

```text
$ satex query summary -f samples/paper.tex
paper.tex
  identified LaTeX2e document, class article [2025/01/22 v1.4n Standard LaTeX document class][11pt]
  title A Sample Document for saTeX
  author satex Test Suite
  engine pdflatex (build configuration)
  provider texlive (TeX 3.141592653 (TeX Live 2026)) (detected)
  platform linux (this machine)
  kernel latex2e (read from the source)
… 29 more lines omitted
```

### updates

Are my packages old? SaTeX asks CTAN only with `updates.fetch: true`, else it knows only what an earlier fetch stored. `updates.changes` also lists the commands the newest release defines differently.

### clones

Which code appears in more than one package? Name the packages: `satex query clones mypackage/ --installed`.

### compat

Would my document work with another TeX Live? `satex query compat -f main.tex --texlive 2019..2026` answers per release `ok`, `no` or `?` for each command, package and option you use. It needs the [version database](tlver.md). To fail a build on it, use the lint rule `texlive-compat`.

### tlver

Which releases have this command or file? `satex query tlver '\NewDocumentCommand' tikz.sty`. It needs the [version database](tlver.md).

`satex query package-list -f LIST` reads the package list of a TeX distribution (TeX Live has it in `tlpkg/texlive.tlpdb`, packed or plain, `-` for stdin). JSON has one row per package with its files.

### dependencies

What do I need to install to compile the document? `by` is who loaded each file, and `texlive` its TeX Live package.

```text
$ satex query dependencies -f samples/paper.tex --filter 'kind=package'
name            kind     options     by              status          file                
amsmath         package                              read            paper.tex           @ paper.tex:4:1
amstext         package              amsmath         read            amsmath.sty         @ amsmath.sty:126:1
amsgen          package              amstext         read            amstext.sty         @ amstext.sty:27:1
amsbsy          package              amsmath         read            amsmath.sty         @ amsmath.sty:127:1
amsgen          package              amsbsy          already-loaded  amsbsy.sty          @ amsbsy.sty:27:1
… 49 more lines omitted
```

### dependency-graph

What does a change to a definition affect? It shows which calls and definitions use which others.

```text
$ satex query dependency-graph -f samples/paper.tex --filter 'file=paper.tex'
tag                  name                                                                   file       
macro-call           \documentclass                                                         paper.tex  @ paper.tex:1:1
variable-definition  \pkgcls@targetdate                                                     paper.tex  @ paper.tex:1:1
use                  @                                                                      paper.tex  @ paper.tex:1:1
use                  11pt                                                                   paper.tex  @ paper.tex:1:1
macro-call           \par                                                                   paper.tex  @ paper.tex:2:1
… 541 more lines omitted
```

The text and `--format dot` outputs show your files in detail and one node per package, `format` standing for the LaTeX kernel. `--all` shows every node. Names, files or `--at [FILE:]LINE` select a part.

### project

Did SaTeX understand my project? It shows the class, engine and build settings it detected ([profiles](configuration.md#profiles)) and your TeX installation. `unreachable` lists inputs, packages and bibliographies that no main document reads.

```text
$ satex query project -f samples/paper.tex
kind          name                                                      count  detail    message                        
document      article [2025/01/22 v1.4n Standard LaTeX document class]         LaTeX2e…  engine pdflatex (build confi…
installation                                                                   TeX Liv…
latexmk       samples/latexmkrc                                                pdf_mod…
documents                                                               3      samples…
inputs                                                                  1      sa…e.tex
… 2 more lines omitted
```

### config

Which settings are in effect, and who set them? `satex query config` lists the `satex.yaml` files that apply, in their order, and each setting that differs from the default with its file and line, `--set` or profile. `refused` rows are what an untrusted project asks for in vain.

## The typeset result

### outline

What is the plan of a long document? Headings and captions in reading order, with number, page and label. SaTeX breaks pages only where a command forces it, so a page `3+` is at least 3.

```text
$ satex query outline -f samples/paper.tex
title                                     kind     number  page  label           file       
Introduction                              section  1       1     sec:intro       paper.tex  @ paper.tex:33:1
Methodology                               section  2       1     sec:method      paper.tex  @ paper.tex:41:1
Placeholder figure for the satex sample.  figure   1       1     fig:main        paper.tex  @ paper.tex:54:3
Results                                   section  3       1     sec:results     paper.tex  @ paper.tex:58:1
Summary of results.                       table    1       1     tab:results     paper.tex  @ paper.tex:66:3
Conclusion                                section  4       1+    sec:conclusion  paper.tex  @ paper.tex:75:1
```

### typeset

What does my document say, without compiling it? One row per paragraph:

```text
$ satex query typeset -f doc/src/wiki/challenges/04-typesetting.tex
3:15  paragraph  ⟦f⟧wide, {empty page|page started}
6:1  page  page 1
assumption  clock-assumed
```

- `⟦f⟧wide`: an italic f was put into a box to measure it, then `wide` was typeset. Boxed text reaches the page only if the box is used.
- `(covered)` or `(partly covered)`: the text takes its space but nobody sees it, such as a later `\item` of a beamer frame (`covered` in JSON).
- `{empty page|page started}`: a conditional SaTeX could not decide.
- `│` is a table line, `―` an `\hline` or `\hrule`, `▬` a `\rule` bar, `⟨?⟩` an unknown character.
- Rows of kind `assumption` name what SaTeX assumed. `page-one-arm` means that SaTeX followed only one arm of a conditional while building the page, `clock-assumed` that it assumed a date.

The [challenges](challenges.md) page compares this with pdfLaTeX. In JSON each row also has `sites` and `origins` (where each character was set and read), `generated` (text made by TeX, such as page numbers) and `math` (where math starts and ends).

### previews

What do my arrow tips and patterns look like? SVG pictures, drawn with `latex` and `dvisvgm`, that completion shows:

```text
$ satex query previews -f doc/src/wiki/queries/demo.tex
name                                      
arrow:-.
arrow:-<
arrow:->
arrow:->|
arrow:-Bar
… 353 more lines omitted
```

### tagging

Is my PDF tagged, so that screen readers can use it? With `\DocumentMetadata` it shows whether tagging is on and actually `running`, the engine, standards such as `UA-2`, language, title and PDF version. It also gives the status of each package and class in LaTeX's `latex-tagging-status.ltx`, which shows what turning tagging on would mean:

```text
$ satex query tagging -f samples/paper.tex
kind    name                detail                
status  article.cls         compatible
status  amsmath.sty         partially compatible
status  amstext.sty         compatible
status  amsgen.sty          compatible
status  amsbsy.sty          partially compatible
… 28 more lines omitted
```

## What SaTeX itself decided

### diagnostics

Where did the run guess or meet an error? These are not [lint rules](lints.md).

```text
$ satex query diagnostics -f samples/paper.tex
severity    code                count  message                                  file            
assumption  forced-page-breaks  1      the page fills or may fill here, and p…  paper.tex       @ paper.tex:82:15
assumption  clock-assumed       1      the document is assumed to be compiled…  expl3-code.tex  @ expl3-code.tex:8203:38
```

### gaps

What could SaTeX not run? An empty answer means it ran everything it met. Undecided conditionals and cut recursions are not gaps, as SaTeX covers their outcomes. The list is also appended to `gaps.ndjson` in the cache folder ([`gaps` settings](configuration.md)).

### plugins

Why did SaTeX pick this engine or build tool? See [configuration](configuration.md#plugins) for the values.

```text
$ satex query plugins -f samples/paper.tex
kind              name                                                                               detail             
provider          texlive (TeX 3.141592653 (TeX Live 2026))                                          detected
platform          linux                                                                              this machine
engine            pdflatex (pdftex primitives)                                                       build configurat…
kernel            latex2e                                                                            read from the so…
output            pdf                                                                                build configurat…
… 4 more lines omitted
```

### type-plugins

Which [editor helpers](type-plugins.md), such as color swatches or a table dialog, does this document get?

```text
$ satex query type-plugins -f samples/paper.tex
category     name             types                                       about                                         
widget       color            color name                                  swatches, colors defined at the position, c…
widget       environment      environment name                            change one environment to another, both end…
widget       table            environment the run met                     a grid dialog for each tabular, booktabs an…
widget       image            graphic file                                a crop, rotate and size dialog for each fig…
widget       float            environment the run met                     a float's placement: what each letter lets …
… 25 more lines omitted
```

# Explain

`satex query explain NAME…` says where a command is defined, which arguments it takes and what it does. Without `-f` it uses the document in the current folder, or an empty LaTeX document if there is none or several.

```text
$ satex query explain '\itshape'
\itshape @ latex.ltx:12499:13
  tag            macro
  context        outside environments
  usage          \itshape
  takes          0
  uses           0 times, in this run
  package        kernel
  by             \def
  does           Switches to italic.
  documentation  The LaTeX2e sources, [source2e](https://ctan.org/pkg/source2e)
… 3 more lines omitted
```

## Commands your document does not load

If the document does not define the command, SaTeX looks for the installed package or class that does and explains the command there. `needs` is the line to add, and `also_in` lists the others that define it. This also looks up a command without any document. The answer names similar commands if none defines yours.

```text
$ satex query explain '\includegraphics'
\includegraphics @ graphics.sty:119:11
  tag            macro
  context        outside environments
  usage          \includegraphics*?[⟨llx,lly⟩][⟨urx,ury⟩]{⟨file⟩}
  needs          \usepackage{graphicx}
  also in        graphics, novel-Images, chickenize, figsize, graphicscache, 5 more
  signature      soom
  left out       #1 {}
… 11 more lines omitted
```

## Several definitions

If the document body redefines a command, you see the meaning at `\begin{document}` and the one at the end. `--all` lists every definition. If an undecided conditional defines `\name` as `Alice` in one arm and `Bob` in the other, `body` shows `Alice | Bob`, `one_of` their lines, and `defined` says `on some paths` if an arm leaves it undefined.

## Meanings that depend on the environment

`\item` outside a list raises an error, inside `enumerate` it starts an item. `explain` shows one record per meaning: `context` says where it applies and `error` what using the command there raises.

## Which arguments a command takes

`usage` shows how to call a command, for `\section`: `\section*?[⟨arg1⟩]{⟨arg2⟩}`. `signature` writes the same in the letters of `\NewDocumentCommand` ([usrguide](https://ctan.org/pkg/usrguide)): `\section` is `som`, an optional star, an optional argument and a mandatory one.

| Letter | The command reads |
|---|---|
| `m` | a mandatory argument: a braced group or one token |
| `o`, `O{default}` | an optional `[…]` argument, without or with a default |
| `s`, `t⟨c⟩` | an optional `*`, or an optional token `⟨c⟩` |
| `r⟨a⟩⟨b⟩`, `R…` | a mandatory argument between `⟨a⟩` and `⟨b⟩`, `R` with a default |
| `d⟨a⟩⟨b⟩`, `D…` | an optional one, `D` with a default |
| `u⟨tokens⟩` | everything up to `⟨tokens⟩` |
| `v`, `e{⟨c⟩}` | verbatim text, or an argument after `⟨c⟩` such as `^` |
| `…` | SaTeX could not work out the rest |

`left_out` says what the command gets without each optional argument: `#1 no value` (test it with `\IfNoValueTF`), `#1 {}`, `#1 {plain}` or `#1 {#2}`. `(!)` means that no space may come before the argument, `(={key})` that it is read as the value of `key` unless it is a key list.

SaTeX finds the arguments by running the command on made-up input in a separate copy of the analysis.

## The meaning at one place

`--at` asks for another place than `\begin{document}` and the end: `preamble`, `document`, a line (`302` or `somefile.tex:302`) or `after:enumitem` (right after that package loads).

```text
$ satex query explain '\itshape' --at preamble
\itshape @ latex.ltx:13803:22
  tag      macro
  when     preamble
  context  outside environments
  usage    \itshape
  takes    0
  package  kernel
  body     \not@math@alphabet \itshape \mathit \fontshape \itdefault \selectfont 
… 1 more line omitted
```

# Slice

A slice is a small document with only what one command, environment or label needs, to debug a figure of a large document or to write a minimal example. `satex slice NAME…` prints one that compiles. You can also choose by `--at [FILE:]LINE:COL[-LINE[:COL]]` or by `--where EXPR` over the `occurrences` or `definitions` rows, as in `'kind=begin-environment and key=figure'`.

```text
$ satex slice -f samples/paper.tex '\ifdraft'
\begin{filecontents*}[overwrite]{mypackage.sty}
\NeedsTeXFormat{LaTeX2e}
\ProvidesPackage{mypackage}[2024/01/01 v1.0 Sample package for satex]

\RequirePackage{xcolor}

… 57 more lines omitted
```

SaTeX keeps every line it cannot show to be unnecessary, so that the target comes out the same, numbers included. That keeps the definitions, packages and `.aux` writers it needs, the surrounding environment and paragraph, and commands that advanced counters.

- `--forward` keeps instead what depends on the target, such as the `\ref`s to a label.
- `--list` or `--format json` prints the records instead of a document.
- `--out DIR` writes the slice as a new project. Local packages go into it as `filecontents` blocks, or are copied next to it with `slice.standalone: false`.

## Scratch documents in the playground

*Work on this in a scratch document* copies one figure, table or paragraph into a small document of its own, which compiles much faster. It is in the editor's context menu, in the bubble next to a selection, and on a right click in the PDF or Typeset view (the `slice` setting). The scratch document has your preamble, the definitions those lines need, and the lines between `%\satex@scratch{begin …}` and `%\satex@scratch{end}`. While the page is still analyzing, it is the whole `satex slice` instead.

*Merge back* shows your changes as a diff and writes them back as one undo step. If the original lines changed too, you choose between *Merge* and *Keep the original*. *Discard* changes nothing.

<picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/merge-diff-dark.png"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/merge-diff-light.png" alt="Merge back: the scratch document's new row as a diff, written as one undo step" width="560"></picture>

# Controls

What will an option or switch change? `satex query controls NAME…` shows it for a switch, package option or conditional, searching your project files (`--all` adds packages and the kernel). With several names, `for` says which one a row belongs to.

```text
$ satex query controls my@draft my@wide -f samples/mypackage.sty
tag     name         for       means                      value  governs  detail    file           
switch  \ifmy@draft  my@draft                             false  4                  mypackage.sty  @ mypackage.sty:6:7
switch  \ifmy@wide   my@wide                              false  0                  mypackage.sty  @ mypackage.sty:7:7
use     \newcommand  my@draft  \ifmy@draft, the switch …                  \ifmy@d…  mypackage.sty  @ mypackage.sty:29:3
macro   \mymode      my@draft  \ifmy@draft, the switch …                  \ifmy@d…  mypackage.sty  @ mypackage.sty:29:15
use     \newcommand  my@draft  \ifmy@draft, the switch …                  \ifmy@d…  mypackage.sty  @ mypackage.sty:31:3
macro   \mymode      my@draft  \ifmy@draft, the switch …                  \ifmy@d…  mypackage.sty  @ mypackage.sty:31:15
```

Without a name you get an overview: the switches in effect, the options given when each package was loaded (`given at load`), those a setter such as `\KOMAoptions` changed later (`set later`) and those each package offers.

# JSON requests

A script that needs several answers about one document can get them from one run. `satex query --request FILE` (`-` for standard input) prints one JSON answer per query. The request is a JSON object:

* `file`: the document, else `-f`.
* `config`: settings by their `--set` names, such as `{"limits.memory": "1GiB"}`.
* `inject`: `{"text": …, "at": "LINE[:COL]"}`, read as if it stood there.
* `queries`: objects with a `type`, which is a query name or `explain`, `controls`, `scope`, `slice`, `providers` or `docs`, and an optional `filter`. Further fields:
  * `produces`: `text`. `keys`: `prefix`. `options`: `name`.
  * `explain`: `names`, `all`, `at`. `controls`: `names`, `all`.
  * `feature-model`, `clones`, `tlver`: `names`.
  * `scope`: `all`, `at`, `lean` (only what completion needs).
  * `dependency-graph`: `names`, `all`, `at`. `slice`: `names` or `at`, and `forward`.
  * `providers`: `names`. The installed package that defines each name and loads the fewest files.
  * `docs`: what the manuals of the loaded packages say about their commands.

A query that fails answers `{"type": …, "error": …}` and the others still run.

```json
{
  "file": "samples/mypackage.sty",
  "queries": [
    {"type": "explain", "names": ["\\mybox"]},
    {"type": "controls", "names": ["my@draft"]},
    {"type": "options", "name": "mybanner"}
  ]
}
```

```text
$ satex query --request doc/src/wiki/request-example.json
[
  {
    "hints": [],
    "records": [
      {
        "args": "m",
        "arguments": [
          "⟨arg1⟩ the text to box"
        ],
        "arity": 1,
        "body": "\\fbox {#1}",
        "by": "\\newcommand",
        "certain": true,
        "col": 13,
        "comment": "Draws a frame around its argument.",
        "context": "outside environments",
        "does": "Draws a frame around its argument.",
        "does_from": "the source comment",
        "effective": "\\mybox{1}",
        "file": "mypackage.sty",
… 44 more lines omitted
```
