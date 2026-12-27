<!-- generated from doc/src/wiki/queries.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# Queries

Queries answer questions about your document, such as where a command comes from or which files it reads. A query lists one kind of thing that SaTeX found while it ran your document: the definitions, the files read, the keys and so on. SaTeX stores the run, so a further query on an unchanged document does not run it again ([how SaTeX works](how-satex-works.md#11-lints-queries-and-editor-features)). This page is the reference for all queries.

`satex query NAME -f FILE` runs a query, and `satex query --list` names them all. The result is a list of records, that is, rows of named fields. `--filter EXPR` keeps the rows that match, as in `'tag=macro and arity>0'` (only macros that take arguments). `--format json` or `csv` changes the output. A filter that names an unknown field is an error, and so is `<`, `<=`, `>` or `>=` on a field that is not a number.

Some queries need more input. `produces` needs `--text TEXT`, `options` needs `--for NAME`, and `keys` accepts `--prefix PATH`. The other queries reject these three flags. The general options are on the [command line page](cli.md). The examples analyze `samples/paper.tex`.

SaTeX does not always know a value, for example one the user types at a prompt. It then shows what the value may be: `⟨0 to 9⟩` is a number in that range, `{a|b}` is one of these two texts, `⟨?⟩` or `…` is any text.

The same holds for a conditional (`\if…`) that SaTeX cannot decide, for example one that tests such a value. SaTeX then follows both arms. Each way through the document is called a path.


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

These queries tell you which commands, keys and options exist, where they come from and what they mean.

### definitions

Use it to see what your document and packages define.

Every name the document or its packages define. `origin` is `document` for files in the folder of the main file or below it, and `library` for all others. A file that the run itself wrote, such as an `.aux` file, is always `library`. `package` names the package or class.

```text
$ satex query definitions -f samples/paper.tex --filter 'tag=macro and arity>0'
tag    name                      signatu…  paramet…  comment                   arguments                 body      file                  
macro  \__sys_tmp:w                        #1                                                            \str_if…  expl3-code.tex        @ expl3-code.tex:8182:19
macro  \sys_gset_rand_seed:n               #1                                                            \tex_se…  expl3-code.tex        @ expl3-code.tex:8226:27
macro  \reserved@c                         #1.sty\…                                                      \def \r…  latex.ltx             @ latex.ltx:18742:20
macro  \reserved@a                         #10#2#{                                                       \expand…  latex.ltx             @ latex.ltx:1277:3
macro  \reserved@a                         #1\@nil                                                       \@for \…  latex.ltx             @ latex.ltx:18611:3
… 2592 more lines omitted
```

One call can define several names: `\newif\ifdraft` also defines `\drafttrue` and `\draftfalse`. In the rows of such further names, `part_of` holds the main one, and `--filter "part_of=''"` leaves them out. The main names are those the call wrote itself. Where it wrote none, as in `\newenvironment{note}`, it is the shortest new name built from the call's arguments (`\note`, not `\endnote`). `\newcounter{x}` so leads with `\c@x`.

Two names can stand for one counter: `\newcounteralias`, the package `aliascnt` and `\let\c@lemma\c@theorem` make a second name for the same register, so a step of one steps the other. `same_counter` lists the other names of a counter, in `query definitions` and in `explain '\c@lemma'`. In the editor, hover and completion name them too, and the references of a counter include those of its other names.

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

### letters

Use it to see where characters such as `@` can be part of a command name.

TeX gives every character a category code (catcode) that says what it is: a letter, a brace, the math `$` and so on. This query lists the places where a punctuation character becomes a letter (catcode 11) or stops being one, such as `\makeatletter` or `\ExplSyntaxOn`. Only a letter can be part of a command name, so completion uses these rows to decide which names you can type at a place. Each row points to your line that caused the change. Line 0 lists the characters that are letters when a file is opened, such as `@` in a package.

### scope

It answers which commands you can write at one place.

The command names you can use at `--at [FILE:]LINE:COL`, as completion offers them. `--all` adds internal names.

### explain

It answers what a command is and where it comes from.

The meaning and origin of each named command. See [Explain](#explain).

### controls

It answers what you change when you set an option or a switch.

The effects of a switch, option or conditional. See [Controls](#controls).

### tokens

Use it when TeX seems to read your text differently from how you wrote it. It lists the pieces TeX reads from your file before it expands anything: each command name, and each character with its category code.

### options

It answers which options you can write in the brackets of a command.

`--for NAME` lists the keys that the optional argument of an environment or command accepts, such as the keys of `\includegraphics[...]`. SaTeX follows the code of the command until it reaches the package that reads the `key=value` list: keyval or xkeyval, pgfkeys (used by TikZ), l3keys (from LaTeX3), or a package's own copy such as the one in enumitem. It then lists the keys of that group (a key family), with their `choices` where only some values are allowed. It also finds keys that only your own calls reveal, as with `\KOMAoptions`, beamer's `frame` or `\chemsetup`. Internal keys, with `@` in the name, are left out. To do this, SaTeX has to record the arguments of calls, which this query switches on (setting `record_arguments`), as `controls` and `keys` do.

An optional argument without keys comes back as `positional`. `mybanner` in `samples/mypackage.sty` is one: you write `[plain]`, not `[key=value]`.

```text
$ satex query options --for mybanner -f samples/mypackage.sty
kind        name       detail                                                                                           
positional  \mybanner  takes an optional argument (\begin{mybanner}[⟨arg1⟩ = plain] … \end{mybanner}) not read throug…
```

### keys

Use it to find a setting of the form `key=value` and see what it does.

Every key that exists at the end of the run. The column `dialect` names the key system: `pgfkeys`, `l3keys`, or `keyval` (keys made with `\define@key`, kvoptions or xkeyval, written `family/key`). `--prefix PATH` keeps the keys below one path, such as `/tikz/pingu`, `siunitx/round-mode` or `Hyp/`.

The other columns are:

| Field | Meaning |
| --- | --- |
| `kind` | what the key does, see the next table |
| `target` | the macro that `.store in` sets, the key that `.forward to` or `.link` passes on to, or the paths that `.search also` tries |
| `initial` | the value the key had before your document set it, for example from pgf's `.initial` or from the package |
| `choices` | the allowed values. Each value also has its own row, with `value_of` naming the key |
| `argument` | `required` if the key needs a value, `forbidden` if it takes none |
| `defined`, `package` | the line that declared the key, and the package that was loading then |
| `may` | the key is defined only on some paths, for example inside a conditional SaTeX could not decide |
| `internal` | you cannot set this key in a key list: a part of its name starts with a dot, as `.unknown` (the code that runs for a key that does not exist), is named `unknown`, or carries `@` or `__`, the usual marks of a package's private names |

The values of `kind`:

| `kind` | The key |
| --- | --- |
| `initial` | only holds a value |
| `code`, `code args` | runs code with its value, or with several arguments |
| `style`, `style args` | sets other keys, without or with several arguments |
| `is family` | is a group of keys |
| `is choice`, `choice` | accepts only the listed values (pgfkeys, l3keys) |
| `is if` | accepts `true` or `false` and sets a TeX switch |
| `store in`, `estore in` | saves the value in a macro, `estore in` after expanding it |
| `forward to` | passes the value on to another key |
| `link` | reads the value of another key |
| `search also` | names other places where a family looks for keys it lacks |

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

It answers which package you need to load to get a command.

Every command, environment, TikZ arrow tip, shape and key that the installed packages define, each with the package or library to load for it. SaTeX reads the names from the package files without running them. Where several files define a name, the row names the one that most other files load. A further row `+name` is another package to try when the first one rejects a call, and `=name` is another package or class that defines the name too. Some rows have an empty `name`: their `file` is a package or class, `always` lists what it loads whatever options you give, and `loads` says how many files load it. Names with `@` or `_` are internal and left out.

### library

It is the list to search when you do not know the name of the command you need.

Every command, environment and key that you can write and that your TeX installation or your document provides. Each row has its `kind`, the files that define it and, where the package documentation has them, the first sentence (`text`), the usage line (`usage`) and a link to the manual (`link`). If your document already has the name, the first file is where it got it from: for `\textbf` the LaTeX kernel (`latex.ltx`, the code every LaTeX document starts from), for `\section` the class (such as `article.cls`). Otherwise it is the package to load. The [library search](https://eagleoutice.github.io/satex-analyzer/search/) on the website searches these rows as you type.

### feature-model

Use it to learn which options of a package work together and which clash.

All options and keys of a package and the rules between them: which one switches on another, which two cannot be used together. Software engineers call such a description a feature model. `satex query feature-model PKG…` covers the named packages or classes, whether your document loads them or not. Without a name it covers the packages your document loads. A `.sty` or `.cls` analyzed on its own covers itself.

Each feature is one option or key: from `\DeclareOption`, keyval, kvoptions, xkeyval, pgfkeys or l3keys. It has a `type` (`flag`, `bool`, `choice`, `value` or `style`) and a default. The values of a choice are listed below it. A switch also gets `true` and `false` entries when `false` does more than undo `true`. `*` stands for any other option, which the package handles with `\DeclareOption*`. A default is `unknown` if the package sets it with code that does not give a fixed value SaTeX can read.

The model describes the package, not your document. SaTeX loads the package alone, without options, in the class that `load.alone` names (`article` by default). Packages that need others, such as a beamer theme, are loaded after them. Only two fields come from your document: `value` is what your document leaves a feature at (`?` if it depends on a condition SaTeX cannot decide), and `applied` lists where your document sets it.

To find out what a feature does, SaTeX sets it alone and records what the code changes. It then runs again the parts of the package that read what was changed, including `\begin{document}` code. The columns are:

| Field | What it says |
| --- | --- |
| `implies` | the other features it switches on |
| `applies` | the values it gives them: `a5paper` shows `paper=a5` |
| `sets` | the switches it sets, as `\ifpkg@draft=true` |
| `loads` | the packages it loads |
| `passes` | the options it passes to another package, as `babel: ngerman` |
| `governs` | the commands that are defined differently when the feature is set |
| `errors` | the errors it always raises |
| `overrides` | the features it replaces and is replaced by: the later one wins |
| `group`, `alternatives` | features that write the same setting, such as `10pt`, `11pt`, `12pt`, and the other members |
| `excludes` | the features that raise an error together with this one, though neither does alone |
| `may_exclude` | the same, where the error depends on a value SaTeX does not know |
| `initial` | true for options the package sets itself with `\ExecuteOptions` |
| `usage` | `load` for a key that may only be set while the package loads |
| `may` | true if the feature exists only on some ways through the package |
| `effects` | how sure the row is: `exact`, `may` (SaTeX had to guess values), `unknown` (SaTeX could not follow the code), `none` (the feature has no code) |
| `note` | what was not tried |

If you give several options of one `group` (see the table), the one that LaTeX runs last wins. `\ProcessOptions` runs options in the order the package declared them. `\ProcessOptions*` and key setters run them in the order you give them.

SaTeX does not try every pair of features. It tries two together only where one reads what the other wrote. The setting `limits.feature_steps` bounds how much work these tries may take. A feature that was not tried completely says so in `note`. Name a single package and raise the limit to try more.

`--format uvl` writes the model in the [Universal Variability Language](https://universal-variability-language.github.io/), and `--format dot` as a Graphviz graph. Restrictions that only hold sometimes, overrides and groups are UVL comments or dashed edges, so a tool that lets you pick options from the UVL file still lets you select both. UVL names cannot contain a dot, so `_` replaces it, and the attribute `name` keeps the original.

```text
$ satex query feature-model -f samples/mypackage.sty --format uvl
features
    "mypackage"
        optional
            "mypackage/*"
            "mypackage/draft"
            "mypackage/final" {initial true}
            "mypackage/wide"
    // one holds, the last set (mypackage/\ifmy@draft): "mypackage/draft" | "mypackage/final"
    // overrides: "mypackage/draft" "mypackage/final"
```

## What the run did

These queries show what happened while SaTeX ran your document, for when you want to know why something came out as it did.

### trace

Use it to follow the run step by step.

Every step of the run: which macro expanded, which TeX command ran, what changed. Use `satex trace`, since `satex query trace` returns nothing unless `trace: true` is set. [Debugging](debugging.md) shows how to find a fault with it.

A record has the `step` kind (`expand`, `execute`, `define`, `assign`, `open-group`, `close-group`, `branch` and others), the `name`, the place and the `depth`. A step with a higher `depth` runs inside the call above it. The field `fork` names the path the step is on: one number for each undecided conditional above it, saying which arm was taken, counted from 0. So `1.0` is the second arm of the first and the first arm of the second.

```text
$ satex trace -f samples/paper.tex
index  step         name                        detail          arguments           file           
0      expand       \documentclass                                                  paper.tex      @ paper.tex:1:1
2      open-file    article                     /usr…ticle.cls                      paper.tex      @ paper.tex:1:1
3      expand       \par                                                            paper.tex      @ paper.tex:2:1
4      expand       \newif                                      \ifdraft            paper.tex      @ paper.tex:3:1
6      define       \ifdraft                    iffalse                             paper.tex      @ paper.tex:3:7
… 198 more lines omitted
```

To see only a part, use these range options:

- `--lines FROM:TO` records only these lines of the main file and everything their commands do.
- `--steps FROM:TO` records only the steps whose `index` is in the range. Either end may be left out (`40:`, `:60`). The `index` is the one of the full trace, which `--lines`, `--from` and `--to` do not change. `--include-internal` adds steps and so changes it.
- `--from [FILE:]LINE[:COL]` starts at a position and runs to the end. `FILE` is the end of a path, such as the name of a subfile.
- `--to [FILE:]LINE[:COL]` stops at a position.

Other options:

- `--interactive` (`-i`) opens the [stepper](#the-stepper).
- `--state` adds what SaTeX knew at each step. Use it with `--format json` or `csv`.
- `--include-internal` also shows the steps inside packages, classes and the LaTeX kernel. Without it you see only your own files.
- `--format compact` prints at most 8 lines: what each top-level command in the main file (or in `FILE:`) expands to, how each conditional came out and which commands are undefined. `--filter` and the ranges work here too.
- `--inject TEXT --at PLACE` reads TEXT at PLACE as if it stood in the file, so you see what a command does there. The file is not changed.

```text
$ satex trace -f samples/paper.tex --lines 10:11
index  step    name         detail                        file       
34     expand  \newcommand                                paper.tex  @ paper.tex:11:1
35     define  \highlight   \long macro:#1->\textbf {#1}  paper.tex  @ paper.tex:11:13
```

#### The stepper

The stepper is for walking through a run by hand, when the full list of steps is too long to read.

`satex trace -i` walks through your document in the terminal, one step at a time. It shows the line with the current token highlighted, what the step does and what is defined at that moment. A dot marks what changed since the step before.

| Key | Goes to |
|---|---|
| Right, Enter, Space, `n`, `e` | the next step, going into a macro call |
| Left, Backspace, `p`, `b` | the step before |
| `o` | the next step after the current call |
| `u` | the next step outside the call you are in |
| `i` | into the skipped kernel and package steps, and back |
| Down, `l`, `j` | the next line |
| Up, `k` | the line before |
| PageDown, PageUp, Home, End | 20 steps forward or back, the first or the last step |
| `g` or `s`, then a number | the first step at that line of the current file |
| `/`, then a name | the next step that names it |
| `f`, `F` | the next or previous step of that name |
| `?` or `h` | all keys |
| `q`, Esc | quit |

The mouse wheel also moves by steps. `--lines`, `--from` and `--to` set the part to walk through. A command such as `\begin{document}` runs much package and kernel code, and the stepper says how many steps it skipped. `--include-internal` always goes into that code.

If the terminal cannot draw this screen, or the keys come from a pipe, `-i` prints one step at a time with the macro, its arguments and its replacement. It then reads one line: Enter (or `e`) takes the next step, `o` skips over a call, `l` goes to the next line of the main file, `s N` to line N, `c` runs to the end and `q` quits. `?` lists these keys.

In the playground, right-click a command and choose **Trace expansion** to see the steps as a tree. Steps inside packages and the kernel are folded into one row per call until you switch on *show package and kernel steps*. If SaTeX followed several paths, a menu picks one of them, or the joined view: the steps all paths share and then the steps after the last choice. Right goes to the next step, Shift+Right skips a call, Up leaves it and Left goes back. You can export the steps as JSON or CSV.

A run records at most `limits.trace` steps (200000). After that it stops recording and reports `trace-truncated`. Narrow the range with `--lines` or `--steps` rather than raising the limit.

#### The state at each step

The state tells you what was defined and known at the moment of a step, not only what the step did.

`--state` (or `trace_state: true`) records with every step what SaTeX knew at that moment. Use it to find the step where a value becomes vague. With `--format json` each record has a `state` object, with `csv` a `state` column. The text table does not show it.

| Key | What it contains |
| --- | --- |
| `paths` | how many paths are being followed (`live`), how often SaTeX split one (`forks`) and the most at once (`peak`). Paths are joined into one again where they reach the same state. `apart` says why the waiting ones have not |
| `choices` | the conditionals SaTeX could not decide on this path: the command, its place, which `arm` of `arms` was taken, and `joined` if the split is between several meanings of a command |
| `mode` | the TeX modes (horizontal, vertical, math) the path may be in |
| `conditionals`, `groups` | the open conditionals and groups, innermost first. `many` marks an entry that stands for any number of them, even none, as after a loop that opens them |
| `input` | what TeX will read next: a file and position, or the text of a macro or `\scantokens` |
| `bindings` | for the current name and the names ahead: `meaning`, `global`, `certain` and the `value` of a register. If joined paths gave a name different meanings, `may` lists them and `maybe_undefined` says whether one is undefined |
| `paired` | names whose values go together, and the number of combinations (`arms`). If one arm of a conditional sets `\a` to 1 and `\b` to x, and the other 2 and y, then 1 never comes with y |
| `catcodes` | the category code of each punctuation character in the file text ahead |

A `value` has a type: `number`, `dimen` (a length), `glue` (a length that can stretch or shrink), `muglue` (the same in math units), `quantity` (one of these four), `text` or `any` (see [argument types](domains.md#argument-types)) and what is known about it: `exact`, a range `[lo, hi]`, a `set`, or `unknown`. The setting `limits.trace_state` cuts each list short. In the playground, switch on *dev mode* in the settings to get the state for the selected step, the menu entry *Inspect state here*, and the state in the JSON or CSV export.

### expansions

It answers which macros the run used, and how often.

Every macro call, with how often the macro was expanded.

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

It answers what a macro does in terms of other commands.

Which commands the body of each macro uses.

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

It helps you find loops.

Macros that call themselves, directly or through another macro. Recursion is listed even when it stops. In `doc/src/wiki/queries/demo.tex`, `\countdown` calls itself until the number reaches 0:

```text
$ satex query recursion -f doc/src/wiki/queries/demo.tex --filter 'name=\countdown'
name        kind    cycle       file      
\countdown  direct  \countdown  demo.tex  @ demo.tex:8:12
```

### side-effects

Use it to find commands that appear although you never defined them.

Definitions and assignments that happen because a command is used, such as the switch that `\newif` creates, together with the calls that make them. A `\def` or `\newcommand` that you write directly is not listed as a side effect.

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

Use it when a character behaves strangely after some line.

The places where the document itself changes a category code with `\catcode`. `doc/src/wiki/queries/demo.tex` makes `!` active:

```text
$ satex query catcodes -f doc/src/wiki/queries/demo.tex
code  kind    key  detail     
13    Active  !    was Other
```

### occurrences

It answers when things happened, for example where each figure begins.

Notable events, such as a package identifying itself, an option passed to it, a heading or an environment that opens.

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

Use it when you see a text in the PDF and do not know which line wrote it.

Where a piece of text can come from. `--text` is a literal, case-sensitive part of the text. The column `kind` says how the text arises:

- `source`: written in a file, with `tag` set to `comment` if the line is commented out
- `macro body`: inside a macro, listed where the macro is defined
- `value`: in a register, counter or length (lengths in pt)
- `occurrence`: a label, section title and the like
- `metadata`: `\title`, `\author` or `\date`
- `expansion`: the result of a macro call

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

Some text never stands in a file and appears only when a macro runs. These rows show where it comes from:

```text
$ satex query produces -f samples/paper.tex --text Introduction --filter 'kind!=source'
kind        tag      name                                                 detail    file       
macro body  macro    \r@sec:intro                                         {1}{1}{…  paper.aux  @ paper.aux:2768693192:11
occurrence  section  Introduction                                         Introdu…  paper.tex  @ paper.tex:33:1
occurrence  write    \@writefiletoccontentslinesectionnumberline1Introd…  \@write…  latex.ltx  @ latex.ltx:9552:34
occurrence  write    \newlabelsec:intro11Introductionsection.1            \newlab…  latex.ltx  @ latex.ltx:9552:34
```

## Files and setup

These queries tell you what your document is made of: the files and packages it reads, and the engine and settings SaTeX chose.

### files

It answers which files your document depends on.

Every file read while SaTeX analyzed the document, in the order opened.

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

It gives an overview of how much each file adds to your document.

The contribution of the document and of each file it loads. `--all` lists every file and the names it defines, `--depth N` limits how deep the load tree goes.

### updates

It tells you whether your packages are old.

Whether each loaded package is its newest release. SaTeX asks CTAN only if you set `updates.fetch: true` (address: `updates.index`). Otherwise it knows only what an earlier fetch stored. With `updates.changes`, also which commands the newest release defines differently. See the [command line](cli.md).

### clones

It helps package authors find code that was copied.

Code that appears in more than one package. You give the packages as arguments: `satex query clones --installed` or `satex query clones mypackage/ --installed`. See the [command line](cli.md).

### compat

It answers whether your document would work with another TeX Live.

One row for each command, package, option or package date your document uses, and one column per TeX Live release: `ok`, `no`, or `?` if the [version database](tlver.md) does not know. Choose the releases with `texlive: {min, max, years}` in `satex.yaml` or with `--texlive 2019..2026`. `--filter '2019=no'` lists what TeX Live 2019 is missing. The query needs the database (`satex cache tlver fetch`). It does not change the exit status. To make a build fail, use the lint rule `texlive-compat`.

### tlver

Use it to look up a single command or file across TeX Live releases.

Which TeX Live releases contain each name you give: a command (`\NewDocumentCommand`), a package or a file (`tikz.sty`). There is one row per name and defining file, and one column per release with `ok`, `no` or `?`. Example: `satex query tlver '\NewDocumentCommand' tikz.sty`. The query needs the [version database](tlver.md) (`satex cache tlver fetch`).

### dependencies

It answers which packages you need to install to compile the document.

The files, packages and classes your document reads, and which of them loaded each one. Lua modules loaded with `\directlua` have the kind `lua`. The column `texlive` names the TeX Live package of each file (see [configuration](configuration.md#plugins)).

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

It answers what else is affected when you change a definition.

Which calls and definitions use which others. `--format dot` writes a Graphviz graph. A graph of everything is too large to read, so the text, markdown and DOT output show your own files in detail and one node per package (`format` stands for the code that is there before any package, that is, the LaTeX kernel), plus a line saying what was left out. `--all` shows every node. To see only part, give names or files (`satex query dependency-graph mycommand chapter.tex`) or lines with `--at [FILE:]LINE`. You then get those nodes and what they are connected to. JSON and CSV contain the whole graph unless you select a part.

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

### project

Use it to check that SaTeX understood your project.

The document class, engine and build settings that SaTeX detected or was told to assume (see [profiles](configuration.md#profiles)). The first row also has the date of the LaTeX release that ran, in the field `kernel`. The `installation` row describes your TeX installation: its release, the LaTeX2e version and the folders searched (`roots`). `satex --version` shows the same.

The other rows summarize the project folder, without what `.gitignore` excludes. `unreachable` lists the input files, packages, classes and bibliographies that no main document reads. Without `-f`, each main document is analyzed on its own.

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

## The typeset result

These queries show what ends up in the output, without making a PDF.

### outline

Use it to see the plan of a long document without opening its files.

It lists headings, captions and the lines `\addcontentsline` and `\addtocontents` add, in reading order, each with the number, page and label of the build. `kind` is the level, such as `section` or `figure`. A line you added yourself has the kind `added`, and `list` names the file it goes to. A heading that stands in no list, such as `\section*`, has the kind `unlisted`. SaTeX breaks pages only where a command forces it, so a page like `3+` is the least it can be.

```text
$ satex query outline -f samples/paper.tex
title                                     kind     number  page  label           file       
Introduction                              section  1       1     sec:intro       paper.tex  @ paper.tex:33:1
Methodology                               section  2       1     sec:method      paper.tex  @ paper.tex:41:1
Placeholder figure for the satex sample.  figure   1       1     fig:main        paper.tex  @ paper.tex:54:3
Results                                   section  3       1     sec:results     paper.tex  @ paper.tex:58:1
Summary of results.                       table    1       1     tab:results     paper.tex  @ paper.tex:66:3
Conclusion                                section  4       1     sec:conclusion  paper.tex  @ paper.tex:75:1
```

### typeset

Use it to read what your document says without compiling it.

The text your document produces, one row per paragraph. SaTeX compares it with pdfLaTeX output on the [challenges](challenges.md) page.

Special marks in the text:

- `{a|b}`: SaTeX could not decide a conditional, so the text is one of these. `{a|b|c}` comes from `\ifcase`.
- `⟦x⟧`: text set into a box. It reaches the page only if the box is used.
- `⟨?⟩`: a character SaTeX could not know.
- `│` a vertical table line, `―` an `\hline` or other `\hrule`, `▬` a `\rule` bar. Invisible rules are left out.

In the example below, `⟦f⟧wide` means: an italic f was put into a box to measure it, and the text `wide` followed. `{empty page|page started}` is a conditional SaTeX could not decide. Rows of kind `assumption` name what SaTeX assumed. `page-one-arm`: LaTeX was building a page, and after `limits.output_forks` conditionals that SaTeX could not decide there, it follows only one arm of further ones. The text then shows one possible page layout. `clock-assumed`: SaTeX assumed a date of compilation.

```text
$ satex query typeset -f doc/src/wiki/challenges/04-typesetting.tex
3:25  paragraph  ⟦f⟧wide, {empty page|page started}
6:15  page  page 1
assumption  page-one-arm
assumption  clock-assumed
```

In JSON, each row also says where its characters come from. `sites` gives where each was set, and `origins` where it was read, if elsewhere: `source` is `document`, `class`, `package` or `kernel`, and `def` and `def_line` name the macro that contained it. `generated` marks text made by a primitive, such as the digits of `\thepage`. `math` lists the places where the text enters or leaves math. Each has a kind: `inline`, `display`, `math` if it may be either, and an empty kind where math ends.

### previews

It shows what the arrow tips and patterns of your document look like.

Small SVG pictures of the arrow tips and fill patterns your document declares. They are drawn with `latex` and `dvisvgm`, saved as `previews.json` in the cache folder and shown by completion. The names are `arrow:SPEC` and `pattern:NAME`. `doc/src/wiki/queries/demo.tex` loads the TikZ libraries `arrows.meta` and `patterns`:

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

It answers whether your PDF will be accessible to screen readers, as far as its tagging goes.

A tagged PDF records its structure (headings, lists, tables) for screen readers. This query reports what `\DocumentMetadata` set up:

- whether tagging is on, and with which engine
- the PDF standards the document claims to follow, such as `UA-2` (PDF/UA, for accessibility) or `A-4F` (PDF/A, for archiving), the language (`set` shows what the preamble wrote), the title stored in the PDF and the PDF version
- the language is the one in the PDF catalog, whichever code wrote it. A property that differs between paths is an array of its possible values. `null` stands for an empty one and `⟨?⟩` for an unknown one
- `running`: whether tagging is actually active at `\begin{document}`, which `\tagpdfsetup` can change
- `modules`: the tagging files read, and `marked`: the tagged content written (pdfTeX only)
- each loaded package and class with its status in the list `latex-tagging-status.ltx` that TeX Live ships: `compatible`, `partially compatible`, `currently incompatible`, `not supported`, `unchecked`, or `unlisted` if the list has no entry

Without `\DocumentMetadata` you get only the package statuses, which show what turning tagging on would mean. An installation without that list gives none. The tagging lint rules use the same data.

## What SaTeX itself decided

Check these when you want to know how far you can trust an answer: what SaTeX assumed, what it could not run and which helpers it chose.

### diagnostics

It shows where the run had to guess or ran into an error.

Notes that SaTeX made while it ran your document, such as assumptions it used or an extra `\else`. These are not [lint rules](lints.md). `satex lint` and the editor show the findings that matter to you.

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

It answers how complete the analysis of your document is.

The places SaTeX could not run, grouped by cause. An empty answer means it ran everything it met. A conditional that SaTeX could not decide is not listed, since both arms were followed. A recursion it cut short is not listed either, since SaTeX then assumes the recursion may have done anything its code allows. By default the same list is also appended to `gaps.ndjson` in the cache folder (see the `gaps` settings on the [configuration page](configuration.md)).

### plugins

Use it when SaTeX picked the wrong engine or build tool.

SaTeX has plugins that detect the TeX installation, the platform, the engine, the output format and the build system. This query shows what each chose for your document and why. See [configuration](configuration.md#plugins) for the possible values.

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

It tells you which editor helpers to expect for this document.

The editor helpers, such as color swatches or a table dialog, that this document would offer, with the kind of argument that triggers each. See [editor plugins](type-plugins.md).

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

Use `explain` when you meet a command and want to know what it is. `satex query explain NAME…` says what a command means: where it is defined, which arguments it takes and what it does. Without `-f`, SaTeX uses the document in the current folder. If there is none or several, it answers for an empty LaTeX document.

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

A command can be defined more than once, so `explain` shows which meaning you get.

If a command is redefined in the document body, you see both the meaning at `\begin{document}` and the one at the end. `--all` lists every definition with its place.

Sometimes SaTeX cannot decide a conditional that defines a command differently in each arm. If `\name` is `Alice` in one arm and `Bob` in the other, `body` shows `Alice | Bob`, `one_of` lists each with its line, and `defined` says `on some paths` if one arm leaves the command undefined.

## Meanings that depend on the environment

The same command can work in one environment and fail in another.

A command can mean different things in different places. `\item` outside a list raises an error, inside `enumerate` it starts an item. `explain` shows one record per meaning, and `context` says where it applies (`"outside environments"`, `"in enumerate, itemize"` and so on). `error` is the error that using the command there raised, or would raise.

## Which arguments a command takes

Use this to learn how to call a command without reading its source.

`usage` shows how to call a command, for `\section`: `\section*?[⟨arg1⟩]{⟨arg2⟩}`. A default value appears as `[⟨arg1⟩ = plain]`. `signature` writes the same as one letter per argument, in the notation of `\NewDocumentCommand` ([usrguide](https://ctan.org/pkg/usrguide)): `\section` is `som`: an optional star, an optional argument and a mandatory one. `takes` is the smallest and largest number of arguments.

| Letter | The command reads |
|---|---|
| `m` | a mandatory argument: a braced group or one token |
| `o` | an optional `[…]` argument. `left_out` says what the command gets without it |
| `O{default}` | an optional `[…]` argument that is `default` when you leave it out |
| `s` | an optional star `*` |
| `t⟨c⟩` | an optional token `⟨c⟩` |
| `r⟨a⟩⟨b⟩`, `R⟨a⟩⟨b⟩{default}` | a mandatory argument between `⟨a⟩` and `⟨b⟩` |
| `d⟨a⟩⟨b⟩`, `D⟨a⟩⟨b⟩{default}` | an optional argument between `⟨a⟩` and `⟨b⟩` |
| `u⟨tokens⟩` | everything up to `⟨tokens⟩` |
| `v` | verbatim text |
| `e{⟨c⟩}` | an embellishment: an argument after `⟨c⟩`, such as `^` or `_` |
| `…` | SaTeX could not work out the rest |

An argument can be missing, empty or have text: `\foo`, `\foo[]` and `\foo[x]` are three different calls. A missing argument can have *no value*, which the command can test with `\IfNoValueTF`. An empty one has a value, and `\IfBlankTF` is true for it. If the command is defined with `O{}`, a missing argument and an empty one are the same. The letters do not show this. `left_out` says for each optional argument what the command gets without it: `#1 no value`, `#1 {}` for an empty text `#1 {plain}` for a default, or `#1 {#2}` for the text of argument 2. After it, `(!)` means that no space may come before the argument, and `(={key})` that LaTeX reads it as the value of `key` unless it is a key list. Commands made with `\newcommand` always have a default, so they never see *no value*.

To find the arguments, SaTeX runs the command on made-up input, such as `*`, `[P]` and a row of `X`s, in a separate copy of the analysis, and sees how much of it the command takes. Your document is not affected.

## The meaning at one place

A meaning can change along the document, so you can ask about one place.

By default `explain` shows the meaning at `\begin{document}` and at the end of the run. `--at WHERE` asks for another place:

* `--at preamble`: right before `\begin{document}`.
* `--at document`: at the end of the run.
* `--at 302`: line 302 of the main file.
* `--at somefile.tex:302`: line 302 of a file that was read.
* `--at after:enumitem`: right after the `enumitem` package is loaded.

In a [request](#json-requests), an `explain` entry takes the same value as `"at"`.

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

Use a slice when one figure or command of a large document causes trouble and you want to work on it alone. A slice is a small document that contains only what one command, environment or label needs. `satex slice NAME…` keeps those lines and prints a document that compiles. It helps to debug one figure or to write a minimal example. `--forward` keeps what depends on the name instead. `--list` or `--format json`, `csv` or `markdown` print the records instead of a document.

You choose what to slice by a name, by `--at [FILE:]LINE:COL[-LINE[:COL]]` (a range, to the end of the last line if you give no column), or by `--where EXPR` over the `occurrences` or `definitions` records. For example `--where 'kind=begin-environment and key=figure'` selects every figure.

SaTeX keeps every line it cannot show to be unnecessary, so that your target comes out the same, numbers included. The slice has:

- The lines of the target and the environment around them. For a label, this is the command that sets it. A `\ref` to the label is kept only with `--forward`.
- What these lines use: definitions, registers, counters, options and packages, and what those use in turn.
- The commands that wrote what these lines read from the `.aux` file.
- What keeps a kept line in place: the environment and group around it and the rest of its paragraph. A float or footnote does not count as part of the paragraph it stands in. A conditional keeps `\if`, `\else` and `\fi` together.
- The class, `\begin{document}` and `\end{document}`.

Because counters depend on what came before, the commands that advanced them stay, often also an earlier heading.

A forward slice starts from the commands your target can reach, also through the `.aux` file, and adds what they need to compile.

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

… 113 more lines omitted
```

`--out DIR` writes the slice into DIR as a new project. By default DIR gets one main file, which contains the local packages it needs as `filecontents` blocks. With `slice.standalone: false` your local packages, classes, graphics and bibliographies are copied next to it instead, keeping their paths.

## Scratch documents in the playground

A scratch document lets you work on one figure or table without waiting for the whole document.

*Work on this in a scratch document* copies part of your document into a small document of its own. You can then compile and check one figure, table, equation or paragraph quickly. You find it:

- in the editor's context menu, for the selected lines or the block around the cursor,
- in the bubble next to a selection of a line or more,
- with a right click on the PDF or the Typeset view, on a paragraph, figure, table or equation there. The `slice` switch in the playground settings turns this one on and off.

The scratch document has your preamble, the definitions in the body that the chosen lines need, and the chosen lines between two marker comments, `%\satex@scratch{begin chapter.tex:17-27}` and `%\satex@scratch{end}`. TeX skips these comments. If the page has not finished analyzing yet, the scratch document is the whole `satex slice` instead. It opens in a new tab and is the main document while open. The banner says where it came from, `Scratch slice of chapter.tex:17–27`, and offers *Merge back* and *Discard*.

*Merge back* shows your changes as a diff and then writes the lines between the markers back where they came from, as one undo step. It finds them even if you added or removed lines above them in the meantime. If the original lines changed too, you see both versions: *Merge* writes the scratch version over them, *Keep the original* drops it. *Discard* closes the scratch document and changes nothing. Afterwards the previous main document is back.

<picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/merge-diff-dark.png"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/merge-diff-light.png" alt="Merge back: the scratch document's new row as a diff, written as one undo step" width="560"></picture>

# Controls

Before you set an option or a switch, you may want to know what it will change. `satex query controls NAME…` shows what a switch, package option or conditional changes. With several names, the column `for` says which one a row belongs to. It searches your project files, and `--all` adds the kernel and packages.

Without a name you get an overview:

- the switches in effect,
- the options given when each package was loaded (`given at load`),
- the options changed later by a setter such as `\KOMAoptions{paper=letter}` (`set later`, with the call in `by`),
- the options each package offers, marked `(default)` if the package sets them with `\ExecuteOptions`.

`--all` includes those of the kernel and the packages.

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

Scripts and tools often need several answers about the same document, and a JSON request gets them all from one run. `satex query --request FILE` (`-` reads standard input) runs several queries on one analysis and prints one JSON answer per query. The request is a JSON object:

* `file`: the document to analyze. If omitted, `-f` is used.
* `config`: optional settings, with the same dotted names as `--set` (see [configuration](configuration.md)): `{"limits.memory": "1GiB", "load.packages": false}`.
* `inject`: optional `{"text": …, "at": "LINE[:COL]"}`. SaTeX reads the text there as if it stood in the main file, and the trace covers just that text. The language server runs the document again for such a request.
* `queries`: a list of query objects, each with a `type`: any query name from the list above, or `explain`, `controls`, `scope`, `slice`, `providers` or `docs`. Every entry may have a `filter`. Some need more fields:
  * `produces`: `text` (required).
  * `keys`: `prefix`.
  * `options`: `name` (required).
  * `explain`: `names` (list), `all` (true or false), `at` (a place as in [The meaning at one place](#the-meaning-at-one-place)). The answer also has `hints`, the notes that the command line prints below the result.
  * `controls`: `names` (list), `all`.
  * `feature-model`, `clones`, `tlver`: `names` (list).
  * `scope`: `all`, `at` and `lean`. The answer lists the names in force at `at`, or at the end of the document without it. `lean: true` without `at` gives for each name only its kind, the shape of its arguments and its package, which is what completion lists.
  * `dependency-graph`: `names` (list), `all`, `at`.
  * `slice`: `names` (list), `at` (a range as for `--at`), `forward`. Give `names` or `at`.
  * `providers`: `names` (list). For each name, the installed package or class that defines it and loads the fewest files.
  * `docs`: no fields. One record per command that the manuals of the loaded packages and classes describe, with the folder it was read from.

Each answer is `{"type": …, "records": […]}`, or `{"type": …, "error": …}` if something is wrong, for example a field that the query does not take. One bad query does not stop the others. A request with the wrong shape ends with exit code 1.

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
