<!-- generated from doc/src/README.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

An abstract interpreter for (La)TeX and related engines. It expands macros, executes primitives and tracks catcode changes and recursion. It keeps track of context and of each path through conditionals. It does not typeset the document.
It lints documents (with quick-fixes, and finds unused or missing macros), slices them, analyzes their performance, jumps to definitions and lists package options with what they govern.

<p align="center"><img src="doc/demo.gif" alt="SaTeX demo: version, summary, lint, explain, slice, query, kernel timings and the Vim language server" width="900"></p>

The documentation at
<https://eagleoutice.github.io/satex-analyzer/> covers [how SaTeX works](https://eagleoutice.github.io/satex-analyzer/wiki/how-satex-works) on one example, the assumed [concrete TeX/eTeX semantics][concrete semantics], the [linting rules](https://eagleoutice.github.io/satex-analyzer/wiki/lints), all supported [queries](https://eagleoutice.github.io/satex-analyzer/wiki/queries) and the
[configuration][config].

The first runs of `satex` are slow because it reads, interprets and caches the (La)TeX kernel and the packages it loads. Later runs use the cache.

----

_SaTeX_ is actively developed by [Florian Sihler](https://eagleoutice.github.io/portfolio/) (contact me at: <florian.sihler@uni-ulm.de>) under the [MIT License](LICENSE). Contributions are welcome (see [CONTRIBUTING.md](CONTRIBUTING.md)).

The development and initial Rust codebase is assisted by Claude Code, working from architecture descriptions and TeX semantics. Its design is inspired by [flowR](https://flowr-analysis.github.io/flowr/), a static analyzer for R. SaTeX is still *work in progress*.
Please avoid AI-only contributions. The humans who submit code are responsible for it.

----

## Install

Prebuilt binaries for Linux and macOS (x86-64 and ARM64) and Windows (x86-64) are attached to every [release](../../releases). The [changelog](CHANGELOG.md) lists what changed. With Rust installed, `cargo install satex-analyzer` installs the `satex` command. `cargo install --git https://github.com/EagleoutIce/satex-analyzer` installs the latest version from the repository. To build from source:

```sh
cargo build --release
./target/release/satex --help
```

With Docker, `ghcr.io/eagleoutice/satex` holds `satex` and TeX Live (LaTeX with the recommended packages and fonts, latexmk). The interpreted kernel is built into the image, about 420 MB in all. Mount the project as the working directory:

```sh
docker run --rm -v "$PWD:/work" ghcr.io/eagleoutice/satex lint -f main.tex
docker run --rm -p 2087:2087 -v "$PWD:/work" ghcr.io/eagleoutice/satex lsp --host 0.0.0.0 --port 2087
```

The second line serves the language server over TCP. `docker build -t satex .` builds the image from the repository. `--build-arg TEX_PACKAGES=texlive-full` installs every TeX Live package, at about 5 GB more.

Shell completion: after installing, run `satex completions install` once. It adds the hook to the startup file of your shell (bash, zsh or fish). `satex completions <shell>` prints the script for bash, zsh, fish, elvish or powershell. Query names and `--set` keys complete from the program itself. See the [command line page](doc/wiki/cli.md).

Current version: 0.2.10. `satex --version` also lists the plugins included in this build and the configuration in effect:

```text
$ satex --version
satex 0.2.10
https://github.com/EagleoutIce/satex-analyzer

plugins: 49 in 11 kinds
  provider            3  texlive, miktex, tectonic
  platform            3  linux, macos, windows
  engine              4  tex, pdftex, luatex, xetex
  kernel              4  latex2e, plain, context, none
  output              4  pdf, dvi, ps, html
  build system        5  latexmk, make, tectonic, arara, l3build
  tools               7  biber, bibtex, makeindex, xindy, makeglossaries, dvips, ps2pdf
  magic comments      3  % !TeX, % !BIB, % arara:
… 16 more lines omitted
```

Run `satex --help` for every command and flag.

## Linting

Context-sensitive diagnostics: undefined names, duplicates, dead code and misused conditionals.

```text
$ satex lint -f samples/paper.tex
correctness (1)

  ▲ C018 unguarded-recursion (1)
    paper.tex:24:13  \recurse names itself in its replacement text with no conditional to stop it. Nothing expands it,
                     so this is read off the text
      24 │ \newcommand{\recurse}[1]{#1\recurse{#1}}
         │             ^^^^^^^^
         = hint: add the test that ends the recursion

style (10)

  ● S033 inconsistent-precision (1)
    paper.tex:70:16  numeric column 2 mixes 1 to 2 decimal places: give every number one precision
      70 │     Ours     & 0.92  \\
         │                ^
         = hint: round them by hand, or let siunitx `S` round with `round-mode = places`

  ● S037 numbers-not-aligned (1)
    paper.tex:70:16  numeric column 2 is set `c`: align its decimal separators with siunitx `S`, or at least use `r`
      70 │     Ours     & 0.92  \\
         │                ^
         = hint: add `\usepackage{siunitx}`, set column 2 as `S` and brace its header: `{Score}`

  ● S040 primitive-tex-command (1)
… 52 more lines omitted
```

`satex lint --rules` lists every rule with a description. The [lints page](doc/wiki/lints.md) explains each one.
<details>
<summary>Explain one rule with <code>--explain</code></summary>

```text
$ satex lint --explain unguarded-recursion
C018 unguarded-recursion  correctness / error / since 0.1.0
recursion that never stops

The run saw the macro's expansion reach the macro again, could not see the
recursion end, and found no conditional (no `\if…`, `\else` or `\fi`) to
end it, in any macro of the cycle or in one their replacement texts name.  A
macro nothing expands is judged by the names its replacement text holds, and
it calls a name only where the name stands to be expanded: not inside braces,
not as the target of a definition or after `\string`, and not as a quark
(`\def\q{\q}`, compared and never expanded).  A real run expands until
TeX runs out of memory:
`TeX capacity exceeded, sorry [main memory size]`.

Fix by adding the test that stops it, or by removing the self-reference.
```

</details>

Findings marked `[fix]` are repaired by `satex lint --fix`, those marked `[unsafe fix]` by `--fix --unsafe-fixes` (these may change the resulting document).
You can use `--diff` to show the specific edits. See [quick-fixes](doc/wiki/lints.md#quick-fixes).

For CI, `satex lint` exits 1 on an error finding (`--fail-on warning|incomplete|never` or `lints.fail-on` change that), whatever `--format` says. Output formats include `--format github` (GitHub Actions annotations) and `--format sarif` (code scanning). The [CI page](doc/wiki/ci.md) shows the GitHub Action that runs SaTeX in a workflow, with cache reuse.

<details>
<summary>Show the GitHub Actions with <code>--format github</code></summary>

```text
$ satex lint -f samples/paper.tex --format github
::notice file=samples/paper.tex,line=14,col=1,title=S049 unused-definition::\WeirdMore is never used
::notice file=samples/paper.tex,line=16,col=1,title=S049 unused-definition::\Weird is never used
::notice file=samples/paper.tex,line=22,col=1,title=S040 primitive-tex-command::`\csname` is plain TeX. Here it uses a control sequence by name
::warning file=samples/paper.tex,line=24,col=13,title=C018 unguarded-recursion::\recurse names itself in its replacement text with no conditional to stop it. Nothing expands it, so this is read off the text
::notice file=samples/paper.tex,line=24,col=13,title=S049 unused-definition::\recurse is never used
::notice file=samples/paper.tex,line=26,col=1,title=P003 preamble-cost::4 packages requested directly, 275 files read, 82%25 of the tokens the build takes
… 6 more lines omitted
```

</details>

## Comprehension

These commands explain existing documents and their macros.

### Explaining Macros

With `explain` you can ask SaTeX what a specific macro does.
`explain` may list multiple meanings of a macro if they differ (e.g. in the LaTeX document).
Use `--all` to list every definition and `--at` to ask at a specific place in the document: `preamble`, `document`, `LINE`, `FILE:LINE` or `after:PACKAGE`.

<details>
<summary>Explain the <code>\usepackage</code> macro</summary>

```text
$ satex query explain -f samples/paper.tex '\usepackage'
\usepackage @ latex.ltx:18619:25
  tag            alias
  when           preamble
  context        outside environments
  usage          \usepackage[⟨options⟩]{⟨package (.sty)⟩}[⟨date, at least⟩]
  signature      omo
  roles          #2 package
  types          #1 options, #2 package (.sty), #3 date, at least
  takes          1-3
  uses           4 times, in this run
  package        kernel
  by             \let
  does           Loads packages.
  documentation  The LaTeX2e sources, [source2e](https://ctan.org/pkg/source2e)
  expands        \@fileswithoptions
  body           \@fileswithoptions \@pkgextension 
  reference      https://texdoc.org/serve/source2e/0
  file           /usr/local/texlive/YYYY/texmf-dist/tex/latex/base/latex.ltx:18619

\usepackage @ latex.ltx:18662:15
  tag            alias
  when           document
  context        outside environments
  usage          \usepackage
  error          LaTeX Error: Can be used only in preamble.
  roles          #1 package
  types          #1 package (.sty)
  takes          not known
  uses           0 times, in this run
  package        kernel
  by             \let
  does           Loads packages.
  documentation  The LaTeX2e sources, [source2e](https://ctan.org/pkg/source2e)
  may_expand     \@fileswithoptions
  body           \@latex@error {Can be used only in preamble}\@eha 
  reference      https://texdoc.org/serve/source2e/0
  file           /usr/local/texlive/YYYY/texmf-dist/tex/latex/base/latex.ltx:18662
```
</details>

<details>
<summary>Explain a user-defined macro such as <code>\norm</code></summary>

```text
$ satex query explain -f samples/paper.tex '\norm'
\norm @ paper.tex:12:13
  tag         macro
  context     outside environments
  usage       \norm{⟨arg1⟩}
  signature   m
  takes       1
  uses        1 time, in this run
  by          \newcommand
  expands     \left, \lVert, \right
  may_expand  \hat
  body        \left \lVert #1\right \rVert 
  file        samples/paper.tex:12
```

</details>

See the [explain section](doc/wiki/queries.md#explain) of the queries page, and [signatures](doc/wiki/queries.md#signatures) for what the signature keys mean.

### Document Summaries

A document summary shows the commands, dependencies, and metadata of a document. 

<details>
<summary>What the document contains with <code>summary</code></summary>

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
… 28 more lines omitted
```

</details>

### Package Options

The `controls` command shows the switches and options a package or class defines, and what each governs. You can also use `query options` to see what keys an environment's optional argument takes.

<details>
<summary>Switches and options, and what each one governs, with <code>controls</code></summary>

```text
$ satex query controls -f samples/paper.tex
tag     name            count  value                     governs  detail    file           
option  article                11pt                               given a…  paper.tex      @ paper.tex:1:1
switch  \ifdraft               false                     8                  paper.tex      @ paper.tex:3:7
offers  hyperref        169    CJKbookmarks, UKenglish…                     paper.tex      @ paper.tex:6:1
… 14 more lines omitted
```

</details>
<details>
<summary>The keys an environment's optional argument takes with <code>query options</code></summary>

```text
$ satex query options -f samples/paper.tex --for includegraphics
name                     key              value                     default  file          
\KV@Gin@actualtext       actualtext                                          graphicx.sty  @ graphicx.sty:134:13
\KV@Gin@alt              alt                                                 graphicx.sty  @ graphicx.sty:133:13
\KV@Gin@angle            angle            \Gin@esetsize \@tempswa…           graphicx.sty  @ graphicx.sty:58:13
\KV@Gin@artifact         artifact         \lowercase {\Gin@boolke…  true     graphicx.sty  @ graphicx.sty:135:13
\KV@Gin@bb               bb               \PackageInfo {pdftex.de…           pdftex.def    @ pdftex.def:186:3
… 26 more lines omitted
```

</details>
<details>
<summary>Slice the document around a name, position or query with <code>slice</code></summary>

The slice is a compilable document by default. `--where EXPR` slices to every occurrence or definition a query accepts (`--where 'kind=begin-environment and key=figure'` for every figure), `--list` prints the matching records instead, and `--out DIR` writes the slice out as its own small project.

```text
$ satex slice -f samples/paper.tex '\ifdraft'
\begin{filecontents*}[overwrite]{mypackage.sty}
\NeedsTeXFormat{LaTeX2e}
\ProvidesPackage{mypackage}[2024/01/01 v1.0 Sample package for satex]

\RequirePackage{xcolor}

… 58 more lines omitted
```

</details>
<details>
<summary>What is visible at a position, for completion, with <code>scope</code></summary>

```text
$ satex query scope -f samples/paper.tex --at 20:1
tag          name                           usage     does      file                
macro        \Weird                         \Weird …            paper.tex           @ paper.tex:16:1
macro        \WeirdMore                     \WeirdM…            paper.tex           @ paper.tex:14:1
… 10607 more lines omitted
```

</details>

## Performance

The lints of category `performance` report the packages and files that take most of a build.

```text
$ satex lint -f samples/paper.tex --filter 'category=performance'
performance (1)

  ● P003 preamble-cost (1)
    paper.tex:26:1  4 packages requested directly, 275 files read, 82% of the tokens the build takes
      26 │ \begin{document}
         │ ^^^^^^
… 5 more lines omitted
```

`--timings` breaks the time down per phase and file, `--stats` sums up counts and wall time. Both measure the run itself and change between runs.
The kernel and the packages are interpreted once and cached. `satex cache build` prepares the packages in `cache.index.packages` ahead of time.

<details>
<summary>The cached kernel with <code>cache</code></summary>

```text
$ satex cache
cache ~/.cache/satex
  kernel     pdftex-2025 cached (9.0 MiB), xetex-2025 cached (24.6 MiB)
  size       2.0 GiB in 991 files, 63 documents · limits.cache_size: 2.0 GiB
  packages   192 stored, 263.7 MiB
… 2 more lines omitted
```

</details>

## Queries

Structured facts for other tools. See the [queries wiki page](doc/wiki/queries.md) for more details.

The commands a document defines itself, without packages and without internal `@` names:

```text
$ satex query definitions -f samples/paper.tex --filter 'origin=document and not package~. and not name~@'
tag     name         paramet…  comment                               body      file          
switch  \ifdraft                                                               paper.tex     @ paper.tex:3:7
switch  \drafttrue                                                   \let \i…  paper.tex     @ paper.tex:3:7
switch  \draftfalse                                                  \let \i…  paper.tex     @ paper.tex:3:7
macro   \hello                                                       world     preamble.tex  @ preamble.tex:1:1
macro   \highlight   #1        Standard single-argument macros.      \textbf…  paper.tex     @ paper.tex:11:13
macro   \norm        #1                                              \left \…  paper.tex     @ paper.tex:12:13
macro   \WeirdMore   super #…                                         #1       paper.tex     @ paper.tex:14:1
… 3 more lines omitted
```

<details>
<summary>List all queries with <code>--list</code></summary>

```text
$ satex query --list
name              about                                                                                                 
definitions       every macro, environment and register the document or its packages define                             
letters           where a punctuation character becomes a letter or stops being one: what names are typeable where      
options           the keys an environment or command's optional argument accepts                                        
pgfkeys           every key defined at the end of the run (pgfkeys, l3keys, keyval) and what each does                  
exports           the names installed packages define, each with the package or library to load                         
library           every installed name and the run's keys, with their documentation                                     
scope             the control sequences visible at `--at` for completion                                                
explain           what each named control sequence means and where it comes from                                        
controls          everything a switch, option or conditional governs, or without a name the ones in effect              
feature-model     a package's options and keys as a feature model: types, defaults and what setting each implies, ove…  
trace             every step: macro expansions, primitives run, changes made (only with `trace: true`, or use `satex …  
expansions        how often each macro was expanded during the run                                                      
calls             which control sequences each macro's body invokes                                                     
recursion         macros that call themselves, directly or through others                                               
side-effects      definitions and assignments a macro makes when called                                                 
catcodes          explicit \catcode assignments the document makes                                                      
occurrences       package banners, passed options and other one-off events                                              
produces          where a given text can come from, expanded or not                                                     
tokens            the token stream the mouth produces, before anything is expanded                                      
files             every file read, in the order it was opened                                                           
dependencies      files, packages and classes read, and what loaded each                                                
dependency-graph  the dependency graph between files and packages as records                                            
project           document class, engine and build settings detected or assumed                                         
distribution      the detected TeX installation, version and searched trees                                             
compat            per TeX Live release (`--texlive`), whether it has each command, package, option and package date t…  
summary           what the document and every file it loads contribute                                                  
updates           whether each loaded package is its newest release                                                     
clones            code that stands in more than one package                                                             
tlver             which TeX Live releases ship each named control sequence, package or file, from the version database  
typeset           the text the document typesets, one row per paragraph                                                 
previews          arrow tips and patterns the run declared, drawn by TeX                                                
tagging           PDF tagging: whether it is on, the standard, language, title and each package's status                
diagnostics       what satex noticed while interpreting, apart from lint rules                                          
gaps              constructs the run could not interpret, grouped by cause                                              
plugins           what each plugin chose for this run, and why                                                          
type-plugins      the editor's type plugins: the types each triggers on and its features                                
```

</details>

<details>
<summary>Several queries over one analysis with <code>--request</code></summary>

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

`satex query --request FILE` (or `-` for stdin) answers each in order, as one JSON array. A `config` object overrides settings as `--set` does.

</details>
<details>
<summary>Every step of the run with <code>trace</code></summary>

```text
$ satex trace -f samples/paper.tex
index   step         name                      detail    arguments           file           
678     expand       \documentclass                                          paper.tex      @ paper.tex:1:1
8412    open-file    article                   /usr/lo…                      paper.tex      @ paper.tex:1:1
10261   expand       \par                                                    paper.tex      @ paper.tex:2:1
10268   expand       \newif                              \ifdraft            paper.tex      @ paper.tex:3:1
… 149 more lines omitted
```

</details>
<details>
<summary>The token stream with <code>tokens</code></summary>

```text
$ satex query tokens -f samples/paper.tex
kind  name            detail  
cs    \documentclass          @ 1:1
char  [               cat 12  @ 1:15
char  1               cat 12  @ 1:16
char  1               cat 12  @ 1:17
… 1210 more lines omitted
```

</details>

Every command prints text by default. You can use `--format json`, `csv` or `markdown` whenever it prints rows. `github` and `sarif` are formats of `lint`.

## Editor integration

`satex lsp` runs a Language Server: diagnostics, hover, definitions, references, completion, document symbols and quick fixes, all backed by the commands above. Stdio by default, `--port`/`--host` for TCP. See the [LSP wiki page](doc/wiki/lsp.md) for the protocol details and Neovim setup, and the [VS Code](doc/wiki/vscode.md) and [IntelliJ](doc/wiki/intellij.md) pages for those editors.

`satex gui [DIR]` opens the browser playground on a project of your computer: its files, the TeX packages installed there, the native language server and your TeX for the PDF. Edits are saved to the files. See [the playground on your machine](doc/wiki/cli.md#the-playground-on-your-machine).

## Configuration

SaTeX merges its built-in defaults, your global `~/.config/satex/satex.yaml`, every `satex.yaml` from the filesystem root down to the document, `--config FILE`, and `--set PATH=VALUE`, each overriding the one before. `satex --version` lists what was used. Plugins detect the installation, engine, output and build system (latexmk, make, l3build, …). TeX, e-TeX, pdfTeX and LaTeX2e are modeled, as the [concrete semantics][concrete semantics] sets out. XeTeX, LuaTeX and ConTeXt are experimental. See the [configuration wiki page](doc/wiki/configuration.md). The [command line page](doc/wiki/cli.md) gives the rules every command shares: input, config, output and exit codes.

## How it works

SaTeX has no abstract syntax tree and is not guided by syntax. A token's meaning depends on category codes and on what earlier macros did, so the token stream only exists while the document runs.
Instead SaTeX follows the expansion, using TeX's machine (mouth, gullet, stomach, save stack).

[How SaTeX works](doc/wiki/how-satex-works.md) follows one small document through every stage, with pictures, and compares the approach with other kinds of tools.

In short, SaTeX tracks the meanings, category codes and registers of the run, forks at a test it cannot decide and joins at the `\fi`, and over-approximates with a diagnostic where it cannot follow. Loops are widened and every source line has a step budget (`limits`), so every run ends. The details are in the page above and in the [concrete semantics][concrete semantics].

The [comparison with other tools](doc/wiki/other-tools.md) says where SaTeX is weaker, speed first.

## Gaps

Use `satex query gaps -f <document>` to list the gaps SaTeX noted in the document and its dependencies. The [challenges page](doc/wiki/challenges.md) describes what makes TeX hard to analyze.

## Related Work

Other tools analyze TeX, but none supports macro expansion, catcode changes and build systems together. Depending on what you need, these may help:

- [Featherweight TeX](https://doi.org/10.1007/978-3-642-19440-5_26) is a formal model of TeX's macro system. It targets parser correctness and does not analyze real documents.
- [Tylax](https://github.com/scipenai/tylax) converts between LaTeX and Typst with support for basic macro expansion.
- [unravel](https://ctan.org/pkg/unravel) steps through TeX's expansion as a debugger, but runs one concrete execution for this.
- [TexLab](https://github.com/latex-lsp/texlab) is a language server that gives editor features from a syntax tree, without expanding macros.
- [unified-latex](https://github.com/siefkenj/unified-latex) parses LaTeX into a syntax tree for transformation, and does not expand macros in general.
- [ChkTeX](https://www.nongnu.org/chktex/) is a token-level linter for typographic and style mistakes (it does not expand macros). The [chktex coverage table](https://eagleoutice.github.io/satex-analyzer/chktex-coverage) lists its 49 warnings and the satex rule for each.


[concrete semantics]: https://eagleoutice.github.io/satex-analyzer/SEMANTICS
[config]: https://eagleoutice.github.io/satex-analyzer/wiki/configuration