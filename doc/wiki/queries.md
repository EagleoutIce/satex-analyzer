<!-- generated from doc/src/wiki/queries.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# Queries

This page is the reference for the queries. A query prints facts one run of the document left. It does not run the document again ([how SaTeX works](how-satex-works.md#11-results)).

`satex query NAME -f FILE` runs a query and prints its records. `satex query --list` names them all. A query answers with records: rows of named fields. Every query takes `--filter EXPR` over those fields, such as `'tag=macro and arity>0'`, and `--format json`/`csv`. An unknown field in a filter is an error, as is comparing a field that is not a number with `<`, `<=`, `>` or `>=`, or giving a name to a query that takes none. Three queries take one more flag: `produces` needs `--text TEXT`, `options` needs `--for NAME` and `keys` takes `--prefix PATH`. The other flags are refused for any other query. Input, configuration, output and exit codes work as for every command, see the [command line page](cli.md). The examples analyze `samples/paper.tex`.

A value the run does not know shows as what it may be, alike in every query: `⟨0 to 9⟩` is a number in that range, `{a|b}` one of these texts, `⟨?⟩` or `…` any text.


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
- [project](#project): document class, engine and build settings detected or assumed
- [distribution](#distribution): the detected TeX installation, version and searched trees
- [compat](#compat): per TeX Live release (`--texlive`), whether it has each command, package, option and package date the document uses: `ok`, `no` or `?` (since 0.2.11)
- [summary](#summary): what the document and every file it loads contribute (since 0.2.11)
- [updates](#updates): whether each loaded package is its newest release (since 0.2.11)
- [clones](#clones): code that stands in more than one package (since 0.2.11)
- [tlver](#tlver): which TeX Live releases ship each named control sequence, package or file, from the version database (since 0.2.11)

**[The typeset result](#the-typeset-result)**

- [typeset](#typeset): the text the document typesets, one row per paragraph (since 0.2.0)
- [previews](#previews): arrow tips and patterns the run declared, drawn by TeX (since 0.2.0)
- [tagging](#tagging): PDF tagging: whether it is on, the standard, language, title and each package's status (since 0.2.5)

**[What SaTeX itself decided](#what-satex-itself-decided)**

- [diagnostics](#diagnostics): what satex noticed while interpreting, apart from lint rules
- [gaps](#gaps): constructs the run could not interpret, grouped by cause
- [plugins](#plugins): what each plugin chose for this run, and why
- [type-plugins](#type-plugins): the editor's type plugins: the types each triggers on and its features (since 0.2.0)

## Names

### definitions

Every name the document or its packages define. `origin` is `document` for files in the main file's directory tree, `library` otherwise. A file the run or a program it ran wrote is `library` wherever it lies. `package` names the package or class.

```text
$ satex query definitions -f samples/paper.tex --filter 'tag=macro and arity>0'
tag    name                      paramet…  comment                   arguments                 body      file                  
macro  \__sys_tmp:w              #1                                                            \str_if…  expl3-code.tex        @ expl3-code.tex:8182:19
macro  \sys_gset_rand_seed:n     #1                                                            \tex_se…  expl3-code.tex        @ expl3-code.tex:8226:27
macro  \reserved@c               #1.sty\…                                                      \def \r…  latex.ltx             @ latex.ltx:18742:20
macro  \reserved@a               #10#2#{                                                       \expand…  latex.ltx             @ latex.ltx:1277:3
macro  \reserved@a               #1\@nil                                                       \@for \…  latex.ltx             @ latex.ltx:18611:3
… 2592 more lines omitted
```

### letters

Where a punctuation character becomes a letter (catcode 11) or stops being one, per file of the project, at the user's line that caused it (`\makeatletter`, `\ExplSyntaxOn`). Line 0 holds the letters a file opened with (`@` in a package). Replayed up to a place, the records give the characters a command's name may hold there. Completion uses them to end the name typed (after `\sum_` in a body none is typed) and to offer only names typeable there, and the playground's editor colors command names by them.

### scope

The control sequences visible at `--at [FILE:]LINE:COL`, for completion. `--all` adds internals.

### explain

What each named control sequence means and where it comes from: see [Explain](#explain).

### controls

What a switch, option or conditional governs: see [Controls](#controls).

### tokens

The token stream the mouth produces under the LaTeX category codes, before anything is expanded.

### options

`--for NAME` lists the keys an environment's or command's optional argument accepts. SaTeX follows what the command's code calls until it reaches a key-setting call (keyval, xkeyval, pgfkeys, l3keys, or a package's own copy such as enumitem's) and lists the keys of the family it used, with their `choices` where the code picks among values. Where the document calls the command with keys, the families its calls looked those keys up in decide, so a setter that dispatches through a scratch macro (`\KOMAoptions`, beamer's `frame`, `\chemsetup`) lists its keys too. Internal keys (with `@`) are left out. An optional argument that takes no keys (enumerate's label template) is reported as `positional`.

This needs call arguments recorded (`record_arguments`). `satex query options`, `controls` and `keys` and such entries in a [request](#json-requests) turn that on. So does a `trace` entry.

`mybanner` in `samples/mypackage.sty` takes an optional argument but reads it directly (`[plain]`, no keys), so it comes back `positional`:

```text
$ satex query options --for mybanner -f samples/mypackage.sty
kind        name       detail                                                                                           
positional  \mybanner  takes an optional argument (\begin{mybanner}[⟨arg1⟩ = plain] … \end{mybanner}) not read throug…  
```

### keys

Every key defined at the end of the run, whichever system stores it (`dialect`: `pgfkeys`, `l3keys`, or `keyval` for `\define@key`, kvoptions and xkeyval, as `family/key`), and what each does (`initial`, `code`, `code args`, `style`, `style args` (`.style n args`, where `.append style` leaves a `style`), `is family`, `is choice`, `is if`, `store in`, `estore in`, `forward to`, `link`, `search also`, l3keys' `choice`). `target` names what a handler points at: the macro `.store in` sets, the key `.forward to` and `.link` reach, the paths `.search also` tries. `initial` is the value the key held before the document set it (pgf's `.initial`, l3keys' `.initial:n`, a package's own setting at load). A choice lists its values in `choices` (the values' own rows carry `value_of`), `argument` says when a key needs a value (`required`) or takes none (`forbidden`, also for a kvoptions void option, whose stored `\KVO@VOID@` is no default), `defined` is the line that declared it, `package` the package whose load did, `may` that it was defined on undecided paths only, and `internal` that no key list can set it (a part with `@` or `__`, a handler such as `.unknown`). `--prefix PATH` narrows to one path, e.g. `/tikz/pingu`, `siunitx/round-mode` or `Hyp/`.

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

### exports

The names the installed packages define, read off their text, each with the file to load for it: the package most files use that defines the name itself, or the TikZ library that declares an arrow tip, shape or key. Names with `@` or `_` are internals and left out. `=name` is a further package or class that defines the name. A row without a name says what a file loads whatever its options (`always`).

### library

Every name a document or a package author writes that the installation defines (no `@` internals, no expl3 `__` privates), and the run's pgfkeys and l3keys, each with its kind (`command`, `environment`, `key`), the files that define it and what its package's documentation says: the first sentence (`text`), the usage line (`usage`) and the manual (`link`). The first file is the one to load, or the one the run itself read the name from: the kernel's `\textbf`, the class's `\section`. The site's [library search](https://eagleoutice.github.io/satex-analyzer/search/) ranks these rows as you type.

### feature-model

A package's options and keys as a feature model. `satex query feature-model PKG…` covers each named package or class, loaded by the document or not. Without a name it covers the packages the document loads, and a `.sty` or `.cls` analyzed alone covers itself. Features are `\DeclareOption`s, keyval, kvoptions and xkeyval keys, pgfkeys and l3keys, each with its `type` (`flag`, `bool`, `choice`, `value`, `style`) and default. A choice's values stand under it as alternatives. So do `true` and `false` under a switch whose `false` does more than undo `true`. `*` is the package's `\DeclareOption*`: any other option. A default is what the package stored for the key. It is `unknown` where the stored default is code SaTeX cannot read as a value.

**The model is the package's.** SaTeX loads the package alone, without options, under the class `load.alone` names (`article`), and reads the model off that run. A package that needs others first, as a beamer theme needs beamer, is loaded after them. So every document gets the same model. Only two fields are the document's. `value` is the state a feature writes as the document leaves it, `?` where paths differ. `applied` lists the places the document set the feature.

**What one feature does.** SaTeX sets each feature alone, with an unknown value where it takes one, and records what the code read and wrote. Then it runs those statements of the package again that read what the feature changed, and the code left to `\begin{document}`. The fields are:

| Field | What it says |
| --- | --- |
| `implies` | the features whose code it ran or whose value it stored |
| `applies` | the values it gave them: `a5paper` shows `paper=a5` |
| `sets` | the switches it sets, as `\ifpkg@draft=true` |
| `loads` | the packages it asks for, itself or by the code that reads what it stored |
| `passes` | the options it hands to another package, as `babel: ngerman` |
| `governs` | the names the package's load defines differently once it is given |
| `errors` | the errors it raises whatever else is set |
| `overrides` | the features that replace what it writes, as it replaces what they write: the later one holds |
| `group`, `alternatives` | the names several features write, each its own value, and the other features of these groups |
| `excludes` | the features it raises an error with that neither raises alone |
| `may_exclude` | the same where the error hangs on a value SaTeX does not know |
| `initial` | true for the options the package's own `\ExecuteOptions` runs before the document's |
| `usage` | `load` for a key that may only be set while its package loads (l3keys' `.usage = load`): its effects are those of the code it had at load |
| `may` | true when the feature is not defined on every path |
| `effects` | how sure this is: `exact`, `may` where the run passed unknown values, `unknown` where it was cut short or met code it could not follow, `none` for a feature without code of its own |
| `note` | how many features it was not tried with |

Groups come from what features write, not from their names: article's `10pt`, `11pt` and `12pt` (`\@ptsize`) or amsart's `leqno` and `reqno` (`\iftagsleft@`). The document may give several, and the last that runs holds. `\ProcessOptions` runs options in the order the package declared them, `\ProcessOptions*` and key setters in the order given, and SaTeX tries them in that order. Names that hold nothing from one use to the next tie no features: those defined over and over (`\reserved@a`, `\@gtempa`) and those every macro defines before it reads them.

To find what features exclude each other, SaTeX sets two together where the second reads what the first wrote. Any other pair does what each does alone. A `\DeclareOption{x}` beside a key `x` is one feature, the one the load ran. `limits.feature_steps` bounds the trial runs of one query, shared by its packages. A feature whose run was cut short, or that was not tried with others, says so in `note`. To have more tried, name one package and raise the limit.

`--format uvl` writes the model in the [Universal Variability Language](https://universal-variability-language.github.io/), and `--format dot` as a Graphviz graph. Constraints that only may hold are UVL comments and dashed edges, so are overrides and groups: a configurator may select both, the later one wins. A feature that always raises an error is ruled out. UVL names hold no dot, so `_` stands for it and the attribute `name` has the name as the package spells it.

```text
$ satex query feature-model -f samples/mypackage.sty --format uvl
features
    "mypackage"
        optional
            "mypackage/*"
            "mypackage/draft"
            "mypackage/final"
            "mypackage/wide"
    // one holds, the last set (mypackage/\ifmy@draft): "mypackage/draft" | "mypackage/final"
    // overrides: "mypackage/draft" "mypackage/final"
```

## What the run did

### trace

Every step: which macro expanded, which primitive ran, what changed. Use `satex trace`. [Debugging](debugging.md) shows how to use it to find a fault. `satex query trace` is empty unless `trace: true` is set.

**Where the steps come from.** The machine logs one event per step while it runs the document. The `trace` query turns those events into records (`crates/reports/src/queries/query.rs`, `trace`). Every front end asks this one query. The command line prints the records. The language server answers the same query through `satex/query`. The playground sends `satex/query` with `trace: true` and shows the records as a tree. The VS Code command runs `satex trace --inject TEXT --at PLACE --format json`. `--inject` reads TEXT at PLACE as if it stood in the file, so you see what a command does in the state there.

A record has the `step` kind (`expand`, `execute`, `define`, `assign`, `open-group`, `close-group`, `branch`, ...), the `name`, the place, and the `depth` of the call it ran in. A step one level deeper ran inside the call before it. When a conditional could not be decided, the paths each log their steps and a `fork` field names the path, for example `1.0`.

```text
$ satex trace -f samples/paper.tex
index  step         name                        detail          arguments           file           
0      expand       \documentclass                                                  paper.tex      @ paper.tex:1:1
2      open-file    article                     /usr/local/te…                      paper.tex      @ paper.tex:1:1
3      expand       \par                                                            paper.tex      @ paper.tex:2:1
4      expand       \newif                                      \ifdraft            paper.tex      @ paper.tex:3:1
6      define       \ifdraft                    iffalse                             paper.tex      @ paper.tex:3:7
… 198 more lines omitted
```

Range options:

- `--lines FROM:TO` records only those lines of the main file and what their calls do.
- `--steps FROM:TO` records only the steps whose `index` lies in the range. Either end may be left out (`40:`, `:60`). Nothing outside the range is recorded. It is the `index` the whole trace shows: `--lines`, `--from` and `--to` number none anew. `--include-internal` adds steps, so its numbers differ.
- `--from [FILE:]LINE[:COL]` starts at a position and runs to the end. `FILE` is a trailing part of a path, for a subfile. `--to` and `--lines` take it too.
- `--to [FILE:]LINE[:COL]` ends at a position.

Other options:

- `--interactive` (`-i`) opens the [stepper](#the-stepper).
- `--state` adds the state each step ran in, for `--format json` and `csv`.
- `--include-internal` adds packages, classes and the kernel. Only the document's own files are shown by default.
- `--format compact` prints at most 8 text lines: what each top-level call of the main file (or of `FILE:`) expands to, each conditional's outcome and each undefined command. `--filter` and the ranges pick the steps, as in the other formats.

```text
$ satex trace -f samples/paper.tex --lines 10:11
index  step    name         detail                        file       
34     expand  \newcommand                                paper.tex  @ paper.tex:11:1
35     define  \highlight   \long macro:#1->\textbf {#1}  paper.tex  @ paper.tex:11:13
```

#### The stepper

`satex trace -i` steps through the document on the terminal. It shows the line with the current token lit, what the step does, and the state it ran in. A dot marks what changed since the step before. A step is one event of the run. A call is a step that expanded a macro, and the steps it caused stand one level deeper.

| Key | Goes to |
|---|---|
| Right, Enter, Space, `n`, `e` | the next step, into a call |
| Left, Backspace, `p`, `b` | the step before |
| `o` | over the call: the next step at the same depth or higher |
| `u` | out of the call it is in |
| `i` | into the kernel and package steps a step stands for, and back |
| Down, `l`, `j` | the next line |
| Up, `k` | the line before |
| PageDown, PageUp, Home, End | 20 steps, the first and the last step |
| `g` or `s`, then a number | the first step at that line of the current file |
| `/`, then a name | the next step that names it |
| `f`, `F` | the next and the previous step of that name |
| `?` or `h` | all keys |
| `q`, Esc | quit |

The mouse wheel steps too. `--lines`, `--from` and `--to` set the part to step through. A step of the document that runs kernel or package code, such as `\begin{document}`, says how many steps it skipped. `--include-internal` steps into packages, classes and the kernel everywhere.

Without a terminal, or on a terminal that cannot draw the screen, `-i` falls back to a line mode. It prints one step at a time with the macro, its arguments and what it inserts, then reads one line: Enter (or `e`) takes the next step, `o` over the call, `l` the next line of the main file, `s N` up to line N, `c` runs on to the end, `q` quits. `?` lists the keys, and an unknown key says so and steps nowhere. Keys from a pipe work, and the end of the input runs on.

In the playground, right-click a command and choose **Trace expansion**. The dialog shows the call's steps as a tree by `depth`. Steps of packages and the kernel fold into one row per call until *show package and kernel steps* is on, as `--include-internal` does. When the run forked, a menu picks one path or the joined view, which holds the steps all paths share and then those after the last choice. Right steps to the next step, Shift+Right over a call, Up out of it and Left back. The steps export as JSON or CSV.

A run records at most `limits.trace` steps (200000). Past that it stops recording and reports `trace-truncated`. Narrow the range with `--lines` or `--steps` instead of raising it.

#### The state at each step

`--state` (or `trace_state: true`) gives each step the analysis state it ran in, to track down where a result lost precision. It costs nothing while off. With `--format json` each record has a `state` object. With `--format csv` it is one JSON cell in the `state` column. A text table leaves it out.

| Key | What it contains |
| --- | --- |
| `paths` | `live` paths, `forks` made so far, the `peak`, and `apart`: why the waiting paths do not join (progress, stacks, tags), as `SATEX_WHY_APART` prints it |
| `choices` | the undecided choices this path took: the command, its place, `arm` of `arms`, and `joined` when the choice splits a joined meaning set |
| `mode` | the modes the path may be in |
| `conditionals`, `groups` | the conditional and group stacks, innermost first. `many` marks a widened entry |
| `input` | the input stack, top first: a file and position, a token list and the macro it expands, a `\scantokens` text |
| `bindings` | the step's own name and the names ahead, then the paired ones: `meaning`, the meaning set `may` a join left (`maybe_undefined` when one member is undefined), `certain`, `global`, and a register's `value` |
| `paired` | the names a join kept paired across its arms, and how many arms |
| `catcodes` | the catcode of each non-alphanumeric character in the file text ahead |

A `value` names its type in the [`Ty` lattice](domains.md#argument-types) (`number`, `dimen`, `glue`, `muglue`, `quantity`, `text`, `any`) and what is known about its value: `exact`, an `interval` `[lo, hi]`, a `set`, or `unknown`. Typed unknown text appears as its own names (`unknown digits:0..1439`). `limits.trace_state` caps each list. In the playground, *dev mode* in the settings turns this on: the trace shows the domains of the selected step, the editor menu offers *Inspect state here*, and the trace exports as JSON or CSV.

### expansions

Every macro call, with how many times it was expanded.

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

The call graph: which control sequences a macro's replacement text invokes.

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

Macros that call themselves, directly or through another macro.

`doc/src/wiki/queries/demo.tex` defines `\countdown`, which calls itself:

```text
$ satex query recursion -f doc/src/wiki/queries/demo.tex --filter 'name=\countdown'
name        kind    cycle       file      
\countdown  direct  \countdown  demo.tex  @ demo.tex:8:12
```

### side-effects

Definitions and assignments a macro makes as a side effect of being called. A direct `\def` or `\newcommand` at that point does not count.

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

Explicit category code assignments (`\catcode`) the document makes. `doc/src/wiki/queries/demo.tex` makes `!` active:

```text
$ satex query catcodes -f doc/src/wiki/queries/demo.tex
code  kind    key  detail     
13    Active  !    was Other  
```

### occurrences

Package and class identification banners, passed options, and other one-off events.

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

Where a piece of text can come from, with or without expansion. `--text` is a literal, case-sensitive substring. `kind` says how: `source` (a literal in a file, with the `tag` `comment` when it is commented out), `macro body` (at the definition), `value` (a register, counter or length, dimensions in points), `occurrence` (a label, section title, …), `metadata` (`\title`, `\author`, `\date`), or `expansion` (a call the run expanded).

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

Text the document never writes out appears only through an expansion. These rows show where it comes from:

```text
$ satex query produces -f samples/paper.tex --text Introduction --filter 'kind!=source'
kind        tag      name                                                       detail    file       
macro body  macro    \r@sec:intro                                               {1}{1}{…  paper.aux  @ paper.aux:6:11
occurrence  section  Introduction                                               Introdu…  paper.tex  @ paper.tex:33:1
occurrence  write    \@writefiletoccontentslinesectionnumberline1Introduction…  \@write…  latex.ltx  @ latex.ltx:9552:34
occurrence  write    \newlabelsec:intro11Introductionsection.1                  \newlab…  latex.ltx  @ latex.ltx:9552:34
```

## Files and setup

### files

Every file read while analyzing the document, in the order it was opened.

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

What the document and every file it loads contribute. `--all` lists every file and the names each one defines, `--depth N` limits the load tree.

### updates

Whether each package the document loads is its newest release (`updates.index`), and with `updates.changes` what the newest defines differently. See the [command line](cli.md).

### clones

Code that stands in more than one package. Its paths are arguments: `satex query clones --installed`, `satex query clones mypackage/ --installed`. See the [command line](cli.md).

### compat

One row per use the document makes of a command, package, option or package date, with one field per TeX Live release: `ok`, `no`, or `?` where the [version database](tlver.md) cannot say. The releases are `texlive: {min, max, years}` of `satex.yaml` or `--texlive 2019..2026`. Narrow the rows with the filter: `--filter '2019=no'` lists what TeX Live 2019 lacks. The query needs the database (`satex cache tlver fetch`) and fails without one. It does not set an exit status: the `texlive-compat` lint rule fails a build.

### tlver

Which TeX Live releases ship each name given: a control sequence (`\NewDocumentCommand`), a package or a file (`tikz.sty`). One row per name and file that defines it, with one field per release of the [version database](tlver.md): `ok`, `no`, or `?` where it cannot say. Its names are arguments: `satex query tlver '\NewDocumentCommand' tikz.sty`. The query needs the database (`satex cache tlver fetch`) and fails without one.

### dependencies

The files, packages and classes the document reads, and what loaded each. Lua modules loaded by `\directlua` chunks appear with kind `lua`. `texlive` names each file's TeX Live package (see [configuration](configuration.md#plugins)).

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

The dependency graph as records. `--format dot` renders it as DOT.

```text
$ satex query dependency-graph -f samples/paper.tex --filter 'file=paper.tex'
tag                  name                                                                   file       
macro-call           \documentclass                                                         paper.tex  @ paper.tex:1:1
variable-definition  \pkgcls@targetdate                                                     paper.tex  @ paper.tex:1:1
use                  @                                                                      paper.tex  @ paper.tex:1:1
use                  11pt                                                                   paper.tex  @ paper.tex:1:1
macro-call           \par                                                                   paper.tex  @ paper.tex:2:1
… 545 more lines omitted
```

### project

The document class, engine, and build configuration SaTeX detected or was told to assume (see [profiles](configuration.md#profiles)).
The first row's `kernel` is the LaTeX kernel's release the run read (`\fmtversion`). The playground uses it to decide whether `\mathcolor` exists (LaTeX 2022-06 and later).

The rows below list what the project scan found, without what `.gitignore` excludes.
`unreachable` lists the inputs, packages, classes and bibliographies no root reads.
Without `-f`, each root document is analyzed on its own.

```text
$ satex query project -f samples/paper.tex
kind       name                                                      count  detail    message                           
document   article [2025/01/22 v1.4n Standard LaTeX document class]         LaTeX2e…  engine pdflatex (build configur…  
latexmk    samples/latexmkrc                                                pdf_mod…                                    
documents                                                            3      samples…                                    
inputs                                                               1      samples…                                    
packages                                                             1      samples…                                    
… 1 more line omitted
```

### distribution

The detected TeX installation: provider, version, and the texmf trees searched.

```text
$ satex query distribution -f samples/paper.tex
kind        name                                                 count  message   root                                  
                                                                        TeX Liv…                                        
texmf-tree                                                                        ~/texmf                   
texmf-tree                                                                        ~/.texliveYYYY/texmf-var  
texmf-tree                                                                        /usr/local/texlive/texmf-local        
texmf-tree                                                                        /usr/local/texlive/YYYY/texmf-config  
… 5383 more lines omitted
```

## The typeset result

### typeset

The text satex computes for the typeset document, one row per paragraph, then the named assumptions it rests on. `{a|b}` is a choice between the arms of an undecided conditional, `{a|b|c}` of an `\ifcase`. `⟦x⟧` is text set in a box: it reaches the page only if the box is used. `⟨?⟩` is a character the run could not know. `│` is a table's `|`, `―` an `\hline` or other `\hrule`, `▬` a `\rule` bar. Rules of no width (struts) are left out. The [challenges](challenges.md) compare it with what pdflatex sets.

```text
$ satex query typeset -f doc/src/wiki/challenges/04-typesetting.tex
3:25  paragraph  ⟦f⟧wide, {empty page|page started}
6:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

In JSON each row also says where its characters came from. `sites` gives where each was set. `origins` gives where a character was read, when that is elsewhere. Its `source` names who wrote that text: `document`, `class`, `package` or `kernel`. `def` and `def_line` name the macro whose replacement text held it. `generated` marks text made by expanding a primitive there, such as `\number\year` in `\today` or the digits of `\thepage`. `math` marks where the math mode changes: `inline`, `display`, `math` when either may hold, and an empty mode where math ends. The playground's origins and math layers draw these.

### previews

The arrow tips and fill patterns the run declared, each drawn by TeX (`latex` and `dvisvgm`) as SVG. The names are `arrow:SPEC` and `pattern:NAME`. The pictures are kept in `previews.json` in the cache directory, where completion reads them. `doc/src/wiki/queries/demo.tex` loads the `arrows.meta` and `patterns` libraries:

```text
$ satex query previews -f doc/src/wiki/queries/demo.tex
name                                      
arrow:-.                                  
arrow:-<                                  
arrow:->                                  
arrow:->|                                 
arrow:-Bar                                
… 349 more lines omitted
```

### tagging

PDF tagging as `\DocumentMetadata` set it up, read from the run with the kernel's own `\GetDocumentProperties`: whether tagging is on and under which engine, the PDF standards claimed (`UA-2`, `A-4F`), the language (and, under `set`, the one the preamble wrote, before LaTeX guesses one), the title the XMP gets, and the PDF version. `running` is the tagging code's own answer at `\begin{document}` (`\tag_if_active:TF`), which `\tagpdfsetup` can turn against the declaration. `modules` are the tagging code's files the run read, `marked` the marked-content sequences it wrote by tag (pdfTeX). Then each loaded package and class with its status in TeX Live's `latex-tagging-status.ltx`, which satex runs as TeX: `unlisted` where the list has no entry. Without `\DocumentMetadata` the query gives only these statuses, which show what turning tagging on would meet. An installation without the list gives none. The tagging lints read the same facts.

## What SaTeX itself decided

### diagnostics

Everything SaTeX noticed while interpreting the document: widened conditionals, extra `\else`, and other internal diagnostics that are not [lint rules](lints.md). `satex lint` and the editor show the findings that matter.

```text
$ satex query diagnostics -f samples/paper.tex
severity    code                count  message                                  file            
assumption  page-one-arm        1      an undecided choice while a page is ma…  latex.ltx       @ latex.ltx:9350:12
assumption  page-one-arm        1      an undecided choice while a page is ma…  latex.ltx       @ latex.ltx:20715:3
assumption  page-one-arm        1      an undecided choice while a page is ma…  latex.ltx       @ latex.ltx:20717:7
assumption  forced-page-breaks  1      the page fills or may fill here, and p…  paper.tex       @ paper.tex:82:15
assumption  clock-assumed       1      the document is assumed to be compiled…  expl3-code.tex  @ expl3-code.tex:8203:38
```

### gaps

Lists the places the run could not interpret, grouped by cause. Widened recursion and undecided conditionals are not gaps: both stay sound. `satex --stats` and `gaps.log` use the same list. Most documents have none, and the answer is empty.

### plugins

The provider, platform, engine, output target, and build system plugins chose for this run, and why. The values and what they are detected from are in [configuration](configuration.md#plugins).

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

The editor plugins this run would offer: each plugin, its category, the types it triggers on and its features. See [editor plugins](type-plugins.md) for what each does.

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

`satex query explain NAME…` shows what a control sequence means: where it is defined, what it takes, what it does. Without `-f` it explains against the smallest LaTeX document.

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

## Several definitions

If the preamble meaning differs from the one at the end of the run, both are shown. `--all` lists every definition with its place.

Where paths of an undecided conditional left a name several meanings, `body` shows all of them (`Alice | Bob`), `one_of` holds each with its line, and `defined` says `on some paths` if one path left the name undefined.

## Contexts

A name can mean different things in different places: `\item` outside a list is the kernel's error, inside `enumerate` it starts an item. Each definition records the environments open where it was made, and `explain` shows one record per distinct meaning. `context` says where it applies (`"outside environments"`, `"in enumerate, itemize"`, …).

A name without its own redefinitions can still behave differently by context. `error` is the error a real use raised there, or, without a real use, what running the command in that context raises.

## Signatures

`signature` spells what a command reads, one letter per argument, in the notation of LaTeX's `\NewDocumentCommand` ([usrguide](https://ctan.org/pkg/usrguide)):

| key | reads |
|---|---|
| `m` | a mandatory argument: a braced group or one token |
| `o` | an optional `[…]` argument, absent when no `[` follows |
| `O{default}` | an optional `[…]` argument with the default it takes when left out |
| `s` | an optional star `*` |
| `t⟨c⟩` | an optional token `⟨c⟩` |
| `r⟨a⟩⟨b⟩`, `R⟨a⟩⟨b⟩{default}` | a mandatory argument delimited by `⟨a⟩…⟨b⟩` |
| `d⟨a⟩⟨b⟩`, `D⟨a⟩⟨b⟩{default}` | an optional argument delimited by `⟨a⟩…⟨b⟩` |
| `u⟨tokens⟩` | everything up to `⟨tokens⟩` |
| `v` | verbatim text |
| `e{…}`, `E{…}{…}` | embellishments such as `^` and `_` |
| `+`, `!`, `>{…}` | before a letter: may contain `\par`, no spaces before it, a processor applied to it |
| `…` | the probe could not decide the rest |

`effective` writes the call in the signature notation: `\section*?[1]{2}` is `som` (optional star, optional argument, mandatory argument). `[default]` shows a default. `takes` is the least and most arguments a call reads.

SaTeX finds a signature by running the command on probe input and watching what it reads ([SEMANTICS § 13](https://eagleoutice.github.io/satex-analyzer/SEMANTICS#13-expl3), "What a command takes").

## Locations

`--at WHERE` asks for the meaning at one place instead of the default preamble/document view (a suffix on the name would be ambiguous, since `@` is a letter in LaTeX's internal names):

* `--at preamble`: the meaning right before `\begin{document}`.
* `--at document`: the meaning at the end of the run.
* `--at 302`: the meaning at line 302 of the main file.
* `--at somefile.tex:302`: the meaning at line 302 of `somefile.tex`, a file the run read.
* `--at after:enumitem`: the meaning right after the `enumitem` package finished contributing what it defines.

In a [request](#json-requests), an `explain` entry takes the same place as `"at"`.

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

`satex slice NAME…` keeps what a name, environment or label depends on (`--forward`: what depends on it) and prints it as a compilable LaTeX document. `--list` or `--format json`/`csv`/`markdown` prints the records instead.

The criterion is a name, `--at [FILE:]LINE:COL[-LINE[:COL]]` (a range, to the end of the last line without a column), or `--where EXPR` over the `occurrences`/`definitions` records, e.g. `--where 'kind=begin-environment and key=figure'` for every figure.

**What a slice keeps.** The slice holds the document's lines that SaTeX cannot show to be unneeded, so that the criterion comes out the same, its number included:

- The lines the criterion stands on, for a label the command that sets it, and all of the environment around them. A `\ref` to the label depends on the label, not the other way round, so it is part of the forward slice only.
- What these lines read: definitions, registers, counters, options and packages, with everything those read in turn. A name a group gave back when it ended is traced to the call before the group.
- What they read from the `.aux` file: the commands that wrote those lines, wherever they stand.
- What makes a kept line stand in the same place: the environment and the group around it, and the rest of its paragraph. A float or a footnote is no part of the paragraph it stands in. Of a conditional all of `\if`, `\else` and `\fi` stays, or none.
- The class, `\begin{document}` and `\end{document}`.

A number counts what stood before it, so the commands that stepped the counter stay, and so does what these read. A heading leaves settings behind that the next block reads (whether a page may break there, for one), so a float or heading often keeps the heading before it.

A forward slice starts from the commands the criterion can reach, through the `.aux` file too, and adds what those need to compile.

```text
$ satex slice -f samples/paper.tex '\ifdraft'
\begin{filecontents*}[overwrite]{mypackage.sty}
\NeedsTeXFormat{LaTeX2e}
\ProvidesPackage{mypackage}[2024/01/01 v1.0 Sample package for satex]

\RequirePackage{xcolor}

… 58 more lines omitted
```

```text
$ satex slice -f samples/paper.tex --where 'kind=begin-environment and key=figure'
\begin{filecontents*}[overwrite]{mypackage.sty}
\NeedsTeXFormat{LaTeX2e}
\ProvidesPackage{mypackage}[2024/01/01 v1.0 Sample package for satex]

\RequirePackage{xcolor}

… 109 more lines omitted
```

`--out DIR` writes the slice as a standalone project: the main file plus the local packages, classes, graphics and bibliographies it needs, paths preserved.

## Scratch documents in the playground

*Work on this in a scratch document* slices some lines into a document of their own, for a faster cycle on one figure, table, equation or paragraph. The playground offers it in three places:

- the editor's context menu: the selected lines, else the block around the cursor,
- the bubble beside a selection of a line or more,
- a right click on the PDF or the Typeset view: the paragraph, figure, table or equation there. The page action `slice` switches it in the playground's settings.

The scratch document is the root's preamble as written, the body definitions the chosen lines need (from the slice of the run the page already has), and the chosen lines between two marker comments, `%\satex@scratch{begin chapter.tex:17-27}` and `%\satex@scratch{end}`. They are a satex directive, so the editor shows them as one and the run reads past them. Without a finished run it falls back to the whole `satex slice`. It opens as a tab and is the root while it is open, so checks and builds run on the small document. The banner names where it came from, `Scratch slice of chapter.tex:17–27`, and offers *Merge back* and *Discard*.

*Merge back* shows the region's changes as a diff, then writes the lines between the markers where they came from, as one undo step. Lines added or removed above them meanwhile are followed. When the original lines changed too, the preview shows both sides: *Merge* writes the scratch version over them, *Keep the original* drops it. *Discard* closes the scratch document and writes nothing. Either way the root before comes back.

<picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/merge-diff-dark.png"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/merge-diff-light.png" alt="Merge back: the scratch document's new row as a diff, written as one undo step" width="560"></picture>

# Controls

`satex query controls NAME…` shows what a switch, package option or conditional governs. With several names, the `for` column says which. It shows what stands in the project's files (`--all` adds the kernel's and packages' code). Without a name it lists the switches in effect, the options each load passed (`given at load`), the options a setter called later changes (`set later`, as `\KOMAoptions{paper=letter}` does, with the call in `by`) and the options each package offers, `(default)` on those its `\ExecuteOptions` runs (`--all` includes the kernel's and packages'). That analyzes the document's own switches as undecided and is slower. The kernel's and the packages' switches keep their values.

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

# JSON requests

`satex query --request FILE` (`-` for stdin) runs several queries on one analysis and prints one JSON answer per query. The request is a JSON object:

* `file`: the document to analyze. Falls back to `-f` when omitted.
* `config`: optional overrides, the same dotted paths `--set` takes (the keys are on the [configuration page](configuration.md)): `{"limits.memory": "1GiB", "load.packages": false}`.
* `inject`: optional `{"text": …, "at": "LINE[:COL]"}`. The text is read there as if it stood in the main file, as `--inject` does, and the trace covers just it. Cannot be combined with a cached analysis in the language server, so it runs a fresh one.
* `queries`: an array of query objects, each with a `type`: any name from the query list above (`definitions`, `keys`, `gaps`, …), or `explain`, `controls`, `scope`, `slice`, `providers` or `docs`. Every entry may carry a `filter`. The ones that need an argument take it as a field:
  * `produces`: `text` (required).
  * `keys`: `prefix`.
  * `options`: `name` (required).
  * `explain`: `names` (array), `all` (bool), `at` (a place as in [Locations](#locations)). Its answer also holds `hints`, the notes the CLI prints as a footer.
  * `controls`: `names` (array), `all` (bool).
  * `feature-model`: `names` (array).
  * `scope`: `all` (bool), `lean` (bool), `at` (a place as in [Locations](#locations)). Every name in force there, else at the document's end, as `satex query scope` lists them. `lean` gives the short form completion uses, without `at`.
  * `slice`: `names` (array), `at` (a range as for `--at`), `forward` (bool). One of `names` and `at` is required.
  * `providers`: `names` (array). For each name, the installed package or class that defines it while loading the fewest files.
  * `docs`: no arguments. What the manuals of the packages and classes the run read say about their commands, one record per command with the directory it was mined from.

Each answer is `{"type": …, "records": […]}`, or `{"type": …, "error": …}` for a query that named something wrong. One bad query in the batch does not stop the rest of it. A field the type does not take, or of the wrong JSON type, is such an error. A request of the wrong shape ends the run with exit code 1.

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
