# Changelog

Every entry has a badge: `feat` a feature, `fix` a bug fix, `perf` speed, `docs` documentation.
An entry that matters only on some TeX Live versions has a second badge naming them, such as `TL 2019` or `TL ≤ 2022`.

## Unreleased

SaTeX now checks a document against TeX Live 2019 to 2026, runs the real docstrip on `.dtx` sources, ships a GitHub Action and reads hand-drawn figures and formulas in the playground. `satex compile` runs a project's own build files only in folders you trust, safe fixes no longer change the page, and what only one branch or a skipped part may set is no longer taken as sure.

### Changed behavior
- `feat` **Template settings.** The new lint rule `template-setting`, off by default, names each place where a document changes a length of its class or a package, such as `\itemsep`.
- `feat` **Plain messages.** Findings and warnings are shorter and say "possibly" where SaTeX is not sure.
- `fix` **Lengths in slices.** `satex slice` and the dependency graph keep assignments to `\parindent`, `\hsize` and TeX's other dimensions.
- `fix` **Typing after umlauts.** The language server no longer stops when letters are typed or deleted after an umlaut or emoji.
- `fix` **Tagging status.** The package database also takes the status of a package from the LaTeX Project's own list.
- `fix` **Shared caches.** A package that another document stored brings no false errors any more.
- `fix` **Narrow database page.** The chart of changed commands keeps its numbers apart, and the logo keeps its width.
- `feat` **Packages per release.** The first chart of the database page shows new, updated and unchanged packages again.
- `fix` **Folded filters.** A search folds the filters of the database page, and only the search box stays in view.
- `feat` **One search.** The search in the header finds documentation, lint rules, commands and packages on every page.
- `fix` **Cut-off builds.** `satex compile` and the playground build again after a build was killed.
- `fix` **Babel languages.** The playground loads every babel language on demand, also for Compile.
- `fix` **Page frame.** All pages keep one width, and Draw has the header of the other pages.
- `fix` **Environment search.** The package database lists each environment by itself and finds it as `env:NAME`.
- `feat` **Plain engines.** The package database says for each file for plain TeX in which engines it loads.
- `feat` **Inner commands.** The package database finds commands that work only inside an environment or a command, such as `\draw`.
- `feat` **Inner meanings.** The database page shows where a command works or means something else, and the search names the place.
- `feat` **Manual examples.** Hovers and `query docs` show how a package's manual uses a command.
- `fix` **Group ends.** `explain --at` and `scope --at` drop what a group's end undid.
- `fix` **Trial errors.** `explain` no longer blames a command for the preamble it is tried in.
- `fix` **Use counts.** A use counts for every definition in force at it.
- `perf` **PSTricks under LuaTeX.** Packages that load PSTricks end in seconds, as SaTeX runs its Lua to the end, and Lua that stops no longer makes other Lua functions unknown.
- `feat` **Bibliography styles.** SaTeX runs your `.bst` file and writes the list that BibTeX writes.
- `feat` **Index styles.** The index is sorted and written as makeindex does it, with your `.ist` file and options.
- `feat` **Early widening.** A number that moves in every pass of a loop gets its full range in the third pass, and the others in that loop stay exact.
- `fix` **Unset registers.** A counter or length that only one arm of an undecided test sets counts as zero in the other arm, as in TeX. It was unknown before.
- `fix` **Shared ends.** An undecided choice between three texts keeps an end that two of them share with those two only.
- `feat` **Package lists.** `satex query package-list -f texlive.tlpdb` lists the packages of a TeX distribution with their files.
- `fix` **Page loops.** A loop that waits for the page builder, as in `multicols`, is no longer reported as endless.
- `fix` **Outline.** Chapters and parts keep their number and title in every class, and notes a class writes into the `.toc` file are no headings.
- `feat` **Launched programs.** The package database says which programs a package runs and whether TeX Live allows them all.
- `fix` **Loading libraries.** The package database loads a library through the package that reads it and says what a refusing package asks for.
- `fix` **Missing packages.** `query dependencies` also lists a package or file that was not found, and names the package behind a load that waits for `\begin{document}`.
- `fix` **Options that work together.** `query feature-model` no longer says that two options exclude each other when one of them only acts while the package loads.
- `fix` **Real options only.** `query feature-model` tries the options of a package, and a key that only a command such as `\setlist` takes is listed as a key.
- `fix` **cleveref.** The advice to use `\cref` no longer claims which word it prints.
- `fix` **Texts before a brace.** The usage of a macro defined with `#1#2#{` shows its first argument as required. It was shown as optional.
- `fix` **Quotation marks.** A double quote after a closing brace is counted too.
- `feat` **Aliases.** `query definitions` has the column `means`: what an alias stands for.
- `fix` **Resumed builds.** `satex compile` waits for its own signal at each pause of the engine and no longer keeps files of a later moment.
- `fix` **Formula caret.** In a formula typed on the page, the caret stands at its superscript or subscript, and large operators have the width of the document's font.
- `docs` **Shorter texts.** The documentation, help texts and hover notes say the same in fewer and clearer sentences.
- `fix` **Load order.** `package-load-order` names the other order of two packages only where a run of it keeps the command and brings no new error or warning.
- `fix` **Shared commands.** The page of a package says of a command that another package also defines `one loads the other` where one does, no longer `wraps it`, which no run showed.
- `fix` **Lone files.** A `.tex` file without `\documentclass` is read through another document only if a path in that document leads to it. Folders below it are searched only inside a project.
- `fix` **Lost input.** `satex compile` started by `make -j` or `flock` could write a PDF without the text of an `\input` file. It no longer does. [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842)
- `fix` **Plain LuaTeX.** `dviluatex` starts with the plain TeX format, no longer with LaTeX. [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842)
- `feat` **Missing packages.** `satex` asks once whether it may download the packages your installation lacks, in the terminal and in the editor, and keeps them in its own folder. `texmf.missing`, `texmf.packages` and `texmf.repository` set this. [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842)
- `perf` **LuaLaTeX packages.** A package opened where it is installed uses the same prepared kernel as every other project, and a package loaded in one folder is not run again in another. [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842)
- `perf` **Trial calls.** With `cache.answers`, what a trial call of a command found also serves other TeX Live releases, unless the call asked the installation. [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842)
- `fix` **Environment braces.** Completing `\begin{align}` writes no braces. An environment gets one pair for each argument its `\begin` reads, your own environments included. [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842)
- `fix` **Fonts without a mapping.** A font whose `mapping=` file is not installed keeps the exact sizes of its letters. Before, a drawing in XeLaTeX could take minutes.
- `perf` **Unknown sizes.** A line that works on values SaTeX does not know gives up 16 times sooner, set by `limits.widened_step_cost`.
- `fix` **XeLaTeX in the playground.** The sample thesis is read to its end with XeLaTeX and LuaLaTeX.
- `fix` **Suggestions.** The playground refreshes an open suggestion list also when the word was typed during a run.
- `fix` **Menu cursor.** The cursor keeps its place when a menu or dialog of the playground closes on a slow machine.
- `perf` **Page count.** An edit that changes the number of pages shows its findings about 13 % faster in the playground.
- `perf` **First check.** Learning what each installed file defines now uses up to 8 threads, 5 times faster on a machine that has them. [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842)
- `fix` **Nesting.** Deeply nested code in `\everyjob` no longer crashes SaTeX. [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842)
- `fix` **Interrupted trials.** Folders left by a stopped SaTeX are removed by the next trial call of the engine. [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842)
- `fix` **Phones.** The copy button no longer covers the code in the documentation. [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842)
- `fix` **Any file name.** A file your document loads is linted, searched for clones and listed as part of the project, whatever it ends in. [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842)
- `fix` **pTeX primitives.** `explain` no longer crashes on a primitive of pTeX or e-pTeX and links its manual. [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842)
- `fix` **Later passes.** A build pass no longer runs a chapter again only because the number of pages changed. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **No guessing from words.** Rules that read a package's message no longer take the same words in your own `\typeout` for it, and a tagging state, language or title that only some paths set is reported as undecided, not skipped. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Unknown file names.** A test for a file whose name is not known runs both of its arms. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **`expl3-signature-mismatch`.** A function whose parameters match its name is fine, whatever its last call reads after it. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **`write-without-open`.** A boolean is no longer taken for the stream a message goes to. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Unknown numbers.** Packages that read a number digit by digit no longer lose the end of a conditional. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Links and lists.** `missing-anchor` also checks links made by your own commands, and `missing-bibliography` asks biblatex whether a list was set, whatever the command is called. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Errors deep in a package.** An error in a file whose name a package computes, such as a `ctex` fontset, is reported at your `\usepackage`. It was left out before. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **A package on its own.** `satex lint x.sty` reads the file under another class, after other packages or with another engine only when its own code asks for it, no longer because some class loads it. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Renaming a counter.** Its register moves too: `\c@step` in `\let` and `\advance`. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `feat` **Missing or empty.** `explain` (`left_out`), hovers and signature help tell an optional argument with no value from one with an empty or another default, and show `={key}` and `!`. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `feat` **Counter aliases.** Two names of one counter (`\newcounteralias`, `aliascnt`, `\let`) are shown as one in `explain`, `query definitions`, hover, completion and references. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Counter renames.** A rename also reaches the counter in `\newcounter{sub}[main]`. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `feat` **Japanese classes.** A document that names no engine runs on the one its class is written for: `jsarticle` on pLaTeX, `ujarticle`, `utarticle` and `jlreq` on upLaTeX. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `feat` **Engine by program.** The setting `engine` also takes the name of a program, such as `lualatex` or `uplatex`. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **DVI builds.** `satex compile` turns the DVI file of pLaTeX and upLaTeX into a PDF with `dvipdfmx`, and `$pdf_mode = 3` counts as a DVI run. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Vertical boxes.** `\wd`, `\ht` and `\dp` of a `\tate` or `\yoko` box are exact, as seen from the text that asks. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Stored Japanese runs.** A pLaTeX or upLaTeX run read from the cache names the same columns as a new one. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Development formats.** `pdflatex-dev` and the like read the kernel and packages from `tex/latex-dev`. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `feat` **Caches for any package.** `satex cache build` also takes the folder or archive of a package that no installation has. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Classes run as LaTeX.** `satex lint article.cls` reads a class or package with LaTeX also when its code uses `\end` without a brace. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `feat` **Database search.** It finds packages, commands, topics and words of the descriptions while you type, and a browser can add it to its own search. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Colours.** A colour now means the same in the terminal and on the site, and `NO_COLOR` also covers compile status lines. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `perf` **PSTricks under LuaTeX.** Packages that load PSTricks end in seconds, as SaTeX runs its Lua to the end, and Lua that stops no longer makes other Lua functions unknown.
- `perf` **Tagged PDF under LuaTeX.** Paths that ran different Lua code still know the Lua values that no other path changed, so documents with `tagpdf` or `acmart` end. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **LuaLaTeX packages.** `luacolor`, `lua-ul` and `luamplib` load without a false error: callbacks on typeset lists no longer stop a package's Lua, and `node.subtypes`, `kpse.new` and an unknown random seed are followed. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Lua registers.** A register no one set is 0 in Lua too, and `arg` holds the command line. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Lua arithmetic.** `tex.sp`, `tex.round` and `tex.scale` give their values in `\directlua` instead of an unknown. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **One installation.** With `texlive.root` set, engine versions, banners, primitives and build tools come from that installation, not from `PATH`. [`2189140`](https://github.com/EagleoutIce/satex-analyzer/commit/2189140)
- `feat` **Main names.** `satex query definitions --filter "part_of=''"` lists one name per call, not also `\drafttrue` and `\draftfalse` beside `\ifdraft`. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `feat` **Old commands.** Commands that only repeat a `satex query` are gone from help, completion and suggestions, and still run. [`2189140`](https://github.com/EagleoutIce/satex-analyzer/commit/2189140)
- `feat` **Installation.** `satex query project` and `satex --version` name the TeX installation. `project` replaces `query distribution`, and scripts that call the old name keep working. [`2189140`](https://github.com/EagleoutIce/satex-analyzer/commit/2189140)
- `fix` **Dependency graph.** It shows your own files and sums each package into one node, and takes names, files, `--at` and `--all`. [`2189140`](https://github.com/EagleoutIce/satex-analyzer/commit/2189140)
- `fix` **Exit codes.** `satex lint` exits 1 on errors only (`lints.fail-on`), and `satex compile` exits 1 when no PDF is written. [`cb1879c`](https://github.com/EagleoutIce/satex-analyzer/commit/cb1879c) [`258c211`](https://github.com/EagleoutIce/satex-analyzer/commit/258c211) [`39e91b5`](https://github.com/EagleoutIce/satex-analyzer/commit/39e91b5)
- `fix` **Input names.** `\input{x}` finds `x.tex` or `x` and no longer reads an installed `x.sty`. [`5e7b44f`](https://github.com/EagleoutIce/satex-analyzer/commit/5e7b44f)
- `fix` **Missing inputs.** A missing input file, package or class is reported and leaves the run incomplete, and later findings of unused or missing names are only notes without a fix. [`5e7b44f`](https://github.com/EagleoutIce/satex-analyzer/commit/5e7b44f) [`8c4f4fe`](https://github.com/EagleoutIce/satex-analyzer/commit/8c4f4fe)
- `feat` **Lone chapters.** A chapter that no document reads is checked as the body of an unknown document, noted by rule A004 `preamble-unknown`. [`1a8dad2`](https://github.com/EagleoutIce/satex-analyzer/commit/1a8dad2)
- `fix` **Empty defaults.** `lints.quiet-arguments.commands` and `cache.index.common` are empty by default, so prose rules read `\todo` and `\href` arguments. [`9cf700e`](https://github.com/EagleoutIce/satex-analyzer/commit/9cf700e)
- `feat` **New settings.** `limits.loop_steps`, `lsp.answer_ms` and `lints.wrong-dash.names` bound long loops, editor answers and dashes between names. [`33f2bcb`](https://github.com/EagleoutIce/satex-analyzer/commit/33f2bcb) [`e89ca63`](https://github.com/EagleoutIce/satex-analyzer/commit/e89ca63) [`7b4083a`](https://github.com/EagleoutIce/satex-analyzer/commit/7b4083a)
- `feat` **Shipped kernels.** `satex cache fetch` downloads the kernel caches of a release, so a first run can skip building them. [`d924482`](https://github.com/EagleoutIce/satex-analyzer/commit/d924482) [`84d3aee`](https://github.com/EagleoutIce/satex-analyzer/commit/84d3aee)
- `feat` **Action caches.** The CI action takes an input `kernel`, sets the output `cache-changed` and saves its caches only when they changed. [`d924482`](https://github.com/EagleoutIce/satex-analyzer/commit/d924482)
- `fix` **Own settings.** `compile.system`, the TeX trees, timeouts and snapshot limits are read from your own config, not from a project's `satex.yaml`. [`88c5475`](https://github.com/EagleoutIce/satex-analyzer/commit/88c5475)
- `fix` **Unsafe fixes.** `$$` at a paragraph's start, DOI and URL edits, deleting a stray `}` and new TikZ libraries need `--unsafe-fixes`. [`5621f58`](https://github.com/EagleoutIce/satex-analyzer/commit/5621f58) [`7b4083a`](https://github.com/EagleoutIce/satex-analyzer/commit/7b4083a) [`dfc409b`](https://github.com/EagleoutIce/satex-analyzer/commit/dfc409b) [`32dc82a`](https://github.com/EagleoutIce/satex-analyzer/commit/32dc82a)
- `fix` **Error places.** An error in a macro or frame stands at the document's own line, and each group left open is named where it began. [`97e0ad6`](https://github.com/EagleoutIce/satex-analyzer/commit/97e0ad6) [`cc75143`](https://github.com/EagleoutIce/satex-analyzer/commit/cc75143)
- `fix` **Incomplete runs.** `satex lint` reports a run as incomplete when it met commands it could not know. [`4ba94c9`](https://github.com/EagleoutIce/satex-analyzer/commit/4ba94c9)
- `fix` **Network access.** The link check asks hosts on your own network only with `lints.links.private_hosts`, and `satex cache tlver fetch --url` needs `--sha256`. [`dffbfdc`](https://github.com/EagleoutIce/satex-analyzer/commit/dffbfdc)
- `fix` **Slice contents.** `satex slice --out` copies files of the project only, and keeps pictures named without extension and `\title` for `\maketitle`. [`1a55d89`](https://github.com/EagleoutIce/satex-analyzer/commit/1a55d89) [`3a68f89`](https://github.com/EagleoutIce/satex-analyzer/commit/3a68f89) [`95d3924`](https://github.com/EagleoutIce/satex-analyzer/commit/95d3924)
- `fix` **Built pages.** `satex gui` shows the HTML files of a build as text, and its console builds only after your first Compile click. [`3a68f89`](https://github.com/EagleoutIce/satex-analyzer/commit/3a68f89)
- `feat` **Trusted folders.** `satex compile` runs a project's latexmkrc, arara lines and xindy styles only after `--trust` or a build in `satex gui`. [`88c5475`](https://github.com/EagleoutIce/satex-analyzer/commit/88c5475)
- `feat` **Server token.** `satex lsp` on an address other machines reach needs `SATEX_LSP_TOKEN`, and the Docker image runs as user `satex`, not root. [`3a68f89`](https://github.com/EagleoutIce/satex-analyzer/commit/3a68f89) [`dffbfdc`](https://github.com/EagleoutIce/satex-analyzer/commit/dffbfdc)
- `feat` **Lua access.** A document's Lua sees only the variables in `lua.environment`, and `build.lua` runs in SaTeX's own Lua and reads only its bundle. [`b46b233`](https://github.com/EagleoutIce/satex-analyzer/commit/b46b233) [`31b18a3`](https://github.com/EagleoutIce/satex-analyzer/commit/31b18a3)
- `fix` **Server secrets.** `satex lsp` on TCP always asks for a token, and `cargo playground` builds only for the one in its printed address. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Hover text.** Text of a project or a manual stays text in hovers and cards, and its links go only to web pages and files. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Page scripts.** `satex gui` escapes the names of built files, and its pages run only their own scripts. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **CI safety.** The action lets no file name command the runner, and releases use pinned images and exact artifacts. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `feat` **Named limits.** A file longer than `limits.file` is left out, `limits.memory` and `limits.seconds` also stop work inside one step, and `satex lint` names the limit. [`b46b233`](https://github.com/EagleoutIce/satex-analyzer/commit/b46b233) [`80dd98e`](https://github.com/EagleoutIce/satex-analyzer/commit/80dd98e) [`95d3924`](https://github.com/EagleoutIce/satex-analyzer/commit/95d3924) [`28981a6`](https://github.com/EagleoutIce/satex-analyzer/commit/28981a6)
- `feat` **Fewer commands.** `summary`, `scope`, `explain`, `controls`, `tokens`, `updates` and `clones` are `satex query` names, and the old commands stay hidden for one release. [`3159a2c`](https://github.com/EagleoutIce/satex-analyzer/commit/3159a2c)

### Lints and fixes
- `fix` **Umlauts in file names.** The finding for a missing file shows its name as you typed it.
- `fix` **Comments in databases.** A `%` before a field of a `.bib` entry is a comment to biber and an error to BibTeX. SaTeX reads the file as the document's own tool does.
- `fix` **Loaded again.** Loading `fontenc` twice with new options is no option clash, as LaTeX reads it again.
- `fix` **Severity names.** The text output says `info`, as every other format does. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **`ot1-font-encoding`.** It names the place of the accented letter, not the command around it. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Fix buttons.** The playground shows the fixes of a finding again, in its list, on hover and on the page. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Table edits.** A row without `\\` is ended before a rule or a row is written after it, and rows on the `\begin` line show in the table dialog. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **SARIF places.** A finding without a place has no region, and a `:` in the first folder of a path is escaped. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `feat` **Prose slips.** New rules report `2nd` typed by hand, spaces lost to a comment, footnote marks before a period and lists whose lead-in names another count. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `feat` **More units.** `20°C`, `5µm`, `m/s²`, `GiB`, `ppm` and units repeated down a table column are reported, with fixes that print what you typed. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **False alarms.** Macro brackets, `'twas`, `et al`, eaten spaces, `.bib` commas, `unicode-math`, `cmex8`, reference wrappers and `crossref` give no false findings. [`dcd1896`](https://github.com/EagleoutIce/satex-analyzer/commit/dcd1896) [`f0ce5f2`](https://github.com/EagleoutIce/satex-analyzer/commit/f0ce5f2) [`4e5d9c8`](https://github.com/EagleoutIce/satex-analyzer/commit/4e5d9c8) [`22aa475`](https://github.com/EagleoutIce/satex-analyzer/commit/22aa475) [`42258c4`](https://github.com/EagleoutIce/satex-analyzer/commit/42258c4) [`c407621`](https://github.com/EagleoutIce/satex-analyzer/commit/c407621) [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26) [`4eee3f6`](https://github.com/EagleoutIce/satex-analyzer/commit/4eee3f6) [`3677607`](https://github.com/EagleoutIce/satex-analyzer/commit/3677607) [`ba444d3`](https://github.com/EagleoutIce/satex-analyzer/commit/ba444d3) [`3859abd`](https://github.com/EagleoutIce/satex-analyzer/commit/3859abd) [`4e83af6`](https://github.com/EagleoutIce/satex-analyzer/commit/4e83af6) [`47f1d86`](https://github.com/EagleoutIce/satex-analyzer/commit/47f1d86) [`99e5dd2`](https://github.com/EagleoutIce/satex-analyzer/commit/99e5dd2) [`1506441`](https://github.com/EagleoutIce/satex-analyzer/commit/1506441) [`c519663`](https://github.com/EagleoutIce/satex-analyzer/commit/c519663) [`62a5264`](https://github.com/EagleoutIce/satex-analyzer/commit/62a5264) [`ad4ab4e`](https://github.com/EagleoutIce/satex-analyzer/commit/ad4ab4e) [`ac7a41a`](https://github.com/EagleoutIce/satex-analyzer/commit/ac7a41a) [`09671d0`](https://github.com/EagleoutIce/satex-analyzer/commit/09671d0) [`11eb52d`](https://github.com/EagleoutIce/satex-analyzer/commit/11eb52d) [`80d9a91`](https://github.com/EagleoutIce/satex-analyzer/commit/80d9a91) [`23501f7`](https://github.com/EagleoutIce/satex-analyzer/commit/23501f7) [`6938831`](https://github.com/EagleoutIce/satex-analyzer/commit/6938831) [`847cfc5`](https://github.com/EagleoutIce/satex-analyzer/commit/847cfc5)
- `fix` **Package alarms.** `\MakeShortVerb`, `\setmathfont`, `\endNAME` macros, a second xcolor load, umlauts in listings `\colorlet` loops and computed lengths give no false findings. [`5621f58`](https://github.com/EagleoutIce/satex-analyzer/commit/5621f58) [`0416f6a`](https://github.com/EagleoutIce/satex-analyzer/commit/0416f6a) [`4c52c0f`](https://github.com/EagleoutIce/satex-analyzer/commit/4c52c0f) [`c02aae5`](https://github.com/EagleoutIce/satex-analyzer/commit/c02aae5)
- `fix` **Prose rules.** `\O rsta`, `$H_2O$`, `Berlin--Hamburg` and numbered labels are fine, while `Hello,, there` and `http:/host` are reported. [`5621f58`](https://github.com/EagleoutIce/satex-analyzer/commit/5621f58) [`7b4083a`](https://github.com/EagleoutIce/satex-analyzer/commit/7b4083a)
- `fix` **Missed errors.** Mode errors, errors in frozen files, missing `\include` files or packages are reported, and one bad bibliography entry hides no citations. [`63cb761`](https://github.com/EagleoutIce/satex-analyzer/commit/63cb761) [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26) [`4790c53`](https://github.com/EagleoutIce/satex-analyzer/commit/4790c53) [`5bfff68`](https://github.com/EagleoutIce/satex-analyzer/commit/5bfff68) [`ba444d3`](https://github.com/EagleoutIce/satex-analyzer/commit/ba444d3) [`9bb3cbc`](https://github.com/EagleoutIce/satex-analyzer/commit/9bb3cbc) [`b122c0b6`](https://github.com/EagleoutIce/satex-analyzer/commit/b122c0b6) [`b0da27f`](https://github.com/EagleoutIce/satex-analyzer/commit/b0da27f) [`95cf2bd`](https://github.com/EagleoutIce/satex-analyzer/commit/95cf2bd) [`b8dcc34`](https://github.com/EagleoutIce/satex-analyzer/commit/b8dcc34)
- `fix` **TeX errors.** `_` in a table cell without `$`, `\advance` on an undefined name and a missing `\end` on one path are errors, as are double superscripts behind an unknown width. [`0416f6a`](https://github.com/EagleoutIce/satex-analyzer/commit/0416f6a) [`4c52c0f`](https://github.com/EagleoutIce/satex-analyzer/commit/4c52c0f) [`b8dcc34`](https://github.com/EagleoutIce/satex-analyzer/commit/b8dcc34) [`551e8ba`](https://github.com/EagleoutIce/satex-analyzer/commit/551e8ba)
- `fix` **Duplicate reports.** Redefined document commands, late package loads and colors in frames and missing characters in a row get one finding, and a `%` that hides a closing brace is named. [`7193dc8`](https://github.com/EagleoutIce/satex-analyzer/commit/7193dc8) [`99294eb`](https://github.com/EagleoutIce/satex-analyzer/commit/99294eb) [`37e028d`](https://github.com/EagleoutIce/satex-analyzer/commit/37e028d) [`32dc82a`](https://github.com/EagleoutIce/satex-analyzer/commit/32dc82a)
- `fix` **References.** References resolve on every path, `\cref{a,b}` names each undefined key, wrappers count and `conventions.ties.learned` is set. [`63cb761`](https://github.com/EagleoutIce/satex-analyzer/commit/63cb761) [`9bb3cbc`](https://github.com/EagleoutIce/satex-analyzer/commit/9bb3cbc) [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26) [`1506441`](https://github.com/EagleoutIce/satex-analyzer/commit/1506441) [`4f943ea`](https://github.com/EagleoutIce/satex-analyzer/commit/4f943ea) [`f704f74`](https://github.com/EagleoutIce/satex-analyzer/commit/f704f74) [`cdb1a6c`](https://github.com/EagleoutIce/satex-analyzer/commit/cdb1a6c) [`7ca97e0`](https://github.com/EagleoutIce/satex-analyzer/commit/7ca97e0) [`9cf700e`](https://github.com/EagleoutIce/satex-analyzer/commit/9cf700e) [`3fc5ca9`](https://github.com/EagleoutIce/satex-analyzer/commit/3fc5ca9)
- `fix` **Misplaced labels.** `unnumbered-label` reports a figure label that takes the section's number, and labels in opposite branches are no duplicates. [`c02aae5`](https://github.com/EagleoutIce/satex-analyzer/commit/c02aae5) [`7193dc8`](https://github.com/EagleoutIce/satex-analyzer/commit/7193dc8) [`b8dcc34`](https://github.com/EagleoutIce/satex-analyzer/commit/b8dcc34)
- `fix` **Citation keys.** Keys match as BibTeX or biber compares them, and biblatex aliases, keys with a blank and databases named by a macro are checked. [`4ba94c9`](https://github.com/EagleoutIce/satex-analyzer/commit/4ba94c9) [`4c52c0f`](https://github.com/EagleoutIce/satex-analyzer/commit/4c52c0f) [`98df9af`](https://github.com/EagleoutIce/satex-analyzer/commit/98df9af)
- `fix` **Missing files.** A `\verbatiminput` file, a bibliography database or style, or a `\printbibliography` that is missing is reported. [`1a55d89`](https://github.com/EagleoutIce/satex-analyzer/commit/1a55d89) [`4ba94c9`](https://github.com/EagleoutIce/satex-analyzer/commit/4ba94c9) [`c02aae5`](https://github.com/EagleoutIce/satex-analyzer/commit/c02aae5) [`14837c5`](https://github.com/EagleoutIce/satex-analyzer/commit/14837c5)
- `fix` **Lint fixes.** `satex lint --fix` spares shared and read-only files, orders overlaps and writes `\dots{}`, `\[ \]` pairs, `~` and `\usepackage` correctly. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26) [`df91326`](https://github.com/EagleoutIce/satex-analyzer/commit/df91326) [`f0ce5f2`](https://github.com/EagleoutIce/satex-analyzer/commit/f0ce5f2) [`2b0bd18`](https://github.com/EagleoutIce/satex-analyzer/commit/2b0bd18) [`dd35af8`](https://github.com/EagleoutIce/satex-analyzer/commit/dd35af8) [`ce2b1fe`](https://github.com/EagleoutIce/satex-analyzer/commit/ce2b1fe) [`3859abd`](https://github.com/EagleoutIce/satex-analyzer/commit/3859abd) [`c38d5ac4`](https://github.com/EagleoutIce/satex-analyzer/commit/c38d5ac4) [`c5dc93fe`](https://github.com/EagleoutIce/satex-analyzer/commit/c5dc93fe) [`57c3d435`](https://github.com/EagleoutIce/satex-analyzer/commit/57c3d435) [`00e3a5d`](https://github.com/EagleoutIce/satex-analyzer/commit/00e3a5d)
- `fix` **Safe fixes.** Safe fixes no longer join words, drop spaces, delete tested definitions or remove a word's space after `~`. [`5621f58`](https://github.com/EagleoutIce/satex-analyzer/commit/5621f58) [`30edf49`](https://github.com/EagleoutIce/satex-analyzer/commit/30edf49) [`6090112`](https://github.com/EagleoutIce/satex-analyzer/commit/6090112) [`7b4083a`](https://github.com/EagleoutIce/satex-analyzer/commit/7b4083a)
- `fix` **Undone fixes.** `satex lint --fix` takes back a fix that leaves its finding, adds an error or changes what the pages read. [`5621f58`](https://github.com/EagleoutIce/satex-analyzer/commit/5621f58) [`95d3924`](https://github.com/EagleoutIce/satex-analyzer/commit/95d3924) [`6090112`](https://github.com/EagleoutIce/satex-analyzer/commit/6090112) [`f96a5a4`](https://github.com/EagleoutIce/satex-analyzer/commit/f96a5a4)
- `fix` **Finding places.** Columns count characters, umlauts and nested XeTeX runs no longer shift findings, errors show where they start and `--diff` works on Windows. [`4790c53`](https://github.com/EagleoutIce/satex-analyzer/commit/4790c53) [`81a3410`](https://github.com/EagleoutIce/satex-analyzer/commit/81a3410) [`df52c48`](https://github.com/EagleoutIce/satex-analyzer/commit/df52c48) [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26) [`80fb209`](https://github.com/EagleoutIce/satex-analyzer/commit/80fb209) [`1954b0d0`](https://github.com/EagleoutIce/satex-analyzer/commit/1954b0d0) [`dec2ed75`](https://github.com/EagleoutIce/satex-analyzer/commit/dec2ed75) [`551e8ba`](https://github.com/EagleoutIce/satex-analyzer/commit/551e8ba) [`c02af49`](https://github.com/EagleoutIce/satex-analyzer/commit/c02af49)
- `fix` **Box and width rules.** `overfull-line` works under microtype, boxes show only the hyphen TeX sets, and `missing-character` reports glyphs a font lacks, OpenType fonts included. [`b122c0b6`](https://github.com/EagleoutIce/satex-analyzer/commit/b122c0b6) [`83405d6`](https://github.com/EagleoutIce/satex-analyzer/commit/83405d6) [`0b2e415c`](https://github.com/EagleoutIce/satex-analyzer/commit/0b2e415c) [`99294eb`](https://github.com/EagleoutIce/satex-analyzer/commit/99294eb)
- `fix` **Package findings.** Undefined commands in package code are errors, `\node` stays with tikz, hints skip broken packages, and BibTeX findings stand at their line. [`3cebe10`](https://github.com/EagleoutIce/satex-analyzer/commit/3cebe10) [`c8c4df4`](https://github.com/EagleoutIce/satex-analyzer/commit/c8c4df4) [`5f7dcb4`](https://github.com/EagleoutIce/satex-analyzer/commit/5f7dcb4) [`92d57bc`](https://github.com/EagleoutIce/satex-analyzer/commit/92d57bc) [`9f6c5597`](https://github.com/EagleoutIce/satex-analyzer/commit/9f6c5597)
- `fix` **Tables and columns.** Tables, `multicols`, wrapfig lists, a `\vspace` at a row start and a second longtable give no false errors. [`1402cfb`](https://github.com/EagleoutIce/satex-analyzer/commit/1402cfb) [`b82a467`](https://github.com/EagleoutIce/satex-analyzer/commit/b82a467) [`97d7903`](https://github.com/EagleoutIce/satex-analyzer/commit/97d7903) [`4790c53`](https://github.com/EagleoutIce/satex-analyzer/commit/4790c53) [`f704f74`](https://github.com/EagleoutIce/satex-analyzer/commit/f704f74) [`2cc427c`](https://github.com/EagleoutIce/satex-analyzer/commit/2cc427c) [`b4edf482`](https://github.com/EagleoutIce/satex-analyzer/commit/b4edf482) [`975f1c5`](https://github.com/EagleoutIce/satex-analyzer/commit/975f1c5) [`a5f0b05`](https://github.com/EagleoutIce/satex-analyzer/commit/a5f0b05)
- `feat` **New rules.** Rules report a line-eating `%`, 8-bit `inputenc` faults, costly PNGs, repeated tests, `build-never-settles`, `text-after-end` and `open-at-end`. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26) [`151f57d`](https://github.com/EagleoutIce/satex-analyzer/commit/151f57d) [`ccfad81`](https://github.com/EagleoutIce/satex-analyzer/commit/ccfad81) [`7b91a14`](https://github.com/EagleoutIce/satex-analyzer/commit/7b91a14) [`8652894`](https://github.com/EagleoutIce/satex-analyzer/commit/8652894) [`83405d6`](https://github.com/EagleoutIce/satex-analyzer/commit/83405d6) [`5f7dcb4`](https://github.com/EagleoutIce/satex-analyzer/commit/5f7dcb4) [`32dc82a`](https://github.com/EagleoutIce/satex-analyzer/commit/32dc82a) [`80d9a91`](https://github.com/EagleoutIce/satex-analyzer/commit/80d9a91) [`2b729f9`](https://github.com/EagleoutIce/satex-analyzer/commit/2b729f9)
- `feat` **Ignored requests.** Rules report requests without effect, such as unused class options, writes to a closed stream and `\hyperlink`s without a target. [`14837c5`](https://github.com/EagleoutIce/satex-analyzer/commit/14837c5) [`47d7340`](https://github.com/EagleoutIce/satex-analyzer/commit/47d7340)
- `feat` **Lua errors.** Errors in `\directlua` are reported, and so is a `--` comment that hides the lines after it. [`14837c5`](https://github.com/EagleoutIce/satex-analyzer/commit/14837c5)
- `feat` **Style rules.** Rules report `z.B.` without its space, `-40` with a hyphen and old names such as `\bf` or `a4wide`. [`47d7340`](https://github.com/EagleoutIce/satex-analyzer/commit/47d7340) [`4c52c0f`](https://github.com/EagleoutIce/satex-analyzer/commit/4c52c0f) [`fac807c`](https://github.com/EagleoutIce/satex-analyzer/commit/fac807c)
- `feat` **Rule reach.** Links, footnotes and spaces are also checked inside your own macros, and the expl3 rules check registers and split sequences. [`7b4083a`](https://github.com/EagleoutIce/satex-analyzer/commit/7b4083a) [`99294eb`](https://github.com/EagleoutIce/satex-analyzer/commit/99294eb)
- `feat` **Security rules.** Rules report programs started by pipes or Lua, PDF actions, links that name another host, invisible characters and a latexmkrc that runs code. [`aaac5ce`](https://github.com/EagleoutIce/satex-analyzer/commit/aaac5ce) [`04415f1`](https://github.com/EagleoutIce/satex-analyzer/commit/04415f1)
- `feat` **Report header.** `satex lint` begins with what a document runs, reads and writes outside its project, even where the project switched the rule off. [`aaac5ce`](https://github.com/EagleoutIce/satex-analyzer/commit/aaac5ce) [`04415f1`](https://github.com/EagleoutIce/satex-analyzer/commit/04415f1) [`5f36833`](https://github.com/EagleoutIce/satex-analyzer/commit/5f36833)
- `feat` **Profiles per file.** A `.sty` a document loads is styled as a package, and l3build tests get a `test` profile. [`e3546c4`](https://github.com/EagleoutIce/satex-analyzer/commit/e3546c4)
- `fix` **Equal figures.** `clones` groups all figures that are equal, not only those next to each other. [`e40baaf`](https://github.com/EagleoutIce/satex-analyzer/commit/e40baaf)
- `fix` **Table hints.** The table rule suggests `booktabs` only where its rules are missing, and a missing picture gets one finding. [`e40baaf`](https://github.com/EagleoutIce/satex-analyzer/commit/e40baaf)
- `fix` **Unmatched ends.** The fix for a wrong `\end` names the environment you opened and never turns a stray `\end` into `\end{document}`. [`d4877f5`](https://github.com/EagleoutIce/satex-analyzer/commit/d4877f5)
- `fix` **Named causes.** Only an error that came before can be named as the cause of another one. [`7b35429`](https://github.com/EagleoutIce/satex-analyzer/commit/7b35429)
- `fix` **Missing files.** An undefined command before a missing `\input` is an error again, only one after it may come from the file. [`39fe920`](https://github.com/EagleoutIce/satex-analyzer/commit/39fe920)
- `fix` **expl3 names.** A name with `_` or `:` outside `\ExplSyntaxOn` is reported with the name you meant. [`8475421`](https://github.com/EagleoutIce/satex-analyzer/commit/8475421)
- `fix` **Lua errors.** Lua errors in your own code are reported, also inside `\luaexec`. [`1d44dfc`](https://github.com/EagleoutIce/satex-analyzer/commit/1d44dfc)
- `fix` **Finding places.** Findings in titles, hooks, frames and macro bodies stand where the text is written. [`3eea640`](https://github.com/EagleoutIce/satex-analyzer/commit/3eea640)
- `fix` **Build rules.** `latexmkrc` files are read statement by statement, with documentation skipped. [`50a6487`](https://github.com/EagleoutIce/satex-analyzer/commit/50a6487)
- `fix` **Later guesses.** An undefined command stays an error when the only guess of the run came after it. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Bibliographies.** A document that reads its bibliography is no longer called incomplete, which withheld every finding about citations. [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842)

### Queries
- `perf` **Margin notes.** A long document with many notes ends each pass sooner, since notes no label needs are not run a second time. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `perf` **Compatibility.** `satex query compat` is about 7 times faster on a cold start for documents with trees or formulas as arguments, such as `\xytree`. [`2189140`](https://github.com/EagleoutIce/satex-analyzer/commit/2189140)
- `fix` **Controls and options.** `satex query controls` stays within conditionals, follows toggles, keeps cached defaults and finds `\KOMAoptions`, pgfopts and l3keys options. [`4f90f005`](https://github.com/EagleoutIce/satex-analyzer/commit/4f90f005) [`90ddc2c`](https://github.com/EagleoutIce/satex-analyzer/commit/90ddc2c) [`2d513b48`](https://github.com/EagleoutIce/satex-analyzer/commit/2d513b48) [`b444e6ed`](https://github.com/EagleoutIce/satex-analyzer/commit/b444e6ed) [`9cf700e`](https://github.com/EagleoutIce/satex-analyzer/commit/9cf700e)
- `fix` **Query arguments.** Queries name unknown arguments, `scope` takes `after:PKG`, `--at` reads `[FILE:]LINE[:COL]`, and `satex -f` without a command is an error. [`05a81d8c`](https://github.com/EagleoutIce/satex-analyzer/commit/05a81d8c) [`6e88359b`](https://github.com/EagleoutIce/satex-analyzer/commit/6e88359b) [`57c3d435`](https://github.com/EagleoutIce/satex-analyzer/commit/57c3d435)
- `fix` **Query output.** `satex query typeset` prints `ß` and `⟨?⟩` right, `satex explain` hides internal names, `satex updates` reads `file://` and `slice` spares sources. [`bb9bf2e`](https://github.com/EagleoutIce/satex-analyzer/commit/bb9bf2e) [`97ecde1`](https://github.com/EagleoutIce/satex-analyzer/commit/97ecde1) [`4790c53`](https://github.com/EagleoutIce/satex-analyzer/commit/4790c53) [`1402cfb`](https://github.com/EagleoutIce/satex-analyzer/commit/1402cfb) [`125f9cb`](https://github.com/EagleoutIce/satex-analyzer/commit/125f9cb) [`1a0e896`](https://github.com/EagleoutIce/satex-analyzer/commit/1a0e896) [`5f7cc36`](https://github.com/EagleoutIce/satex-analyzer/commit/5f7cc36) [`81a3410`](https://github.com/EagleoutIce/satex-analyzer/commit/81a3410) [`3b26176`](https://github.com/EagleoutIce/satex-analyzer/commit/3b26176) [`36eada3`](https://github.com/EagleoutIce/satex-analyzer/commit/36eada3) [`60f86d9`](https://github.com/EagleoutIce/satex-analyzer/commit/60f86d9) [`00ce398`](https://github.com/EagleoutIce/satex-analyzer/commit/00ce398) [`96df164`](https://github.com/EagleoutIce/satex-analyzer/commit/96df164) [`0eccfc8`](https://github.com/EagleoutIce/satex-analyzer/commit/0eccfc8) [`3fef7ca`](https://github.com/EagleoutIce/satex-analyzer/commit/3fef7ca) [`a0abf12`](https://github.com/EagleoutIce/satex-analyzer/commit/a0abf12) [`388c2cc`](https://github.com/EagleoutIce/satex-analyzer/commit/388c2cc) [`b9643b5`](https://github.com/EagleoutIce/satex-analyzer/commit/b9643b5) [`3859abd`](https://github.com/EagleoutIce/satex-analyzer/commit/3859abd) [`05a81d8c`](https://github.com/EagleoutIce/satex-analyzer/commit/05a81d8c) [`6e88359b`](https://github.com/EagleoutIce/satex-analyzer/commit/6e88359b) [`4fbab397`](https://github.com/EagleoutIce/satex-analyzer/commit/4fbab397) [`31b18a3`](https://github.com/EagleoutIce/satex-analyzer/commit/31b18a3)
- `fix` **Unknown names.** Queries print `…` for a name the run does not know, registers by number, and `satex explain` shows when a name may be defined. [`70afb47`](https://github.com/EagleoutIce/satex-analyzer/commit/70afb47) [`1aa49a8`](https://github.com/EagleoutIce/satex-analyzer/commit/1aa49a8) [`43aeb67`](https://github.com/EagleoutIce/satex-analyzer/commit/43aeb67) [`b8dcc34`](https://github.com/EagleoutIce/satex-analyzer/commit/b8dcc34)
- `feat` **Feature models.** `satex query feature-model` groups package options and keys with what each implies or excludes, exports UVL or DOT and ends within `limits.feature_steps`. [`2d513b48`](https://github.com/EagleoutIce/satex-analyzer/commit/2d513b48) [`70afb47`](https://github.com/EagleoutIce/satex-analyzer/commit/70afb47) [`1434811`](https://github.com/EagleoutIce/satex-analyzer/commit/1434811)
- `fix` **Version database.** `satex cache tlver fetch` finds a published database: each release updates it, and unchanged data is neither built nor uploaded again. [`2a23ff9`](https://github.com/EagleoutIce/satex-analyzer/commit/2a23ff9)
- `feat` **TeX Live compat.** `texlive-compat` and `satex query compat` check a document and its fonts against TeX Live 2019 to 2026, down to values such as `compat=1.18`. [`5441068`](https://github.com/EagleoutIce/satex-analyzer/commit/5441068) [`1b2f3d1`](https://github.com/EagleoutIce/satex-analyzer/commit/1b2f3d1) [`fd7ebec`](https://github.com/EagleoutIce/satex-analyzer/commit/fd7ebec) [`0c624bf3`](https://github.com/EagleoutIce/satex-analyzer/commit/0c624bf3) [`d20019a`](https://github.com/EagleoutIce/satex-analyzer/commit/d20019a)
- `feat` **Every package key.** `satex query keys` (was `pgfkeys`) also lists keyval, kvoptions, xkeyval and l3keys keys with choices, defaults and targets such as `.store in`. [`90ddc2c`](https://github.com/EagleoutIce/satex-analyzer/commit/90ddc2c) [`2d513b48`](https://github.com/EagleoutIce/satex-analyzer/commit/2d513b48)
- `feat` **Version database.** The TeX Live database records which files read and load each name, and `report --files` names partly extracted files. [`11dea62`](https://github.com/EagleoutIce/satex-analyzer/commit/11dea62)
- `perf` **Manual index.** `satex query library` and `docs` read a package's manuals again only after they changed. [`fe9794c`](https://github.com/EagleoutIce/satex-analyzer/commit/fe9794c) [`2e0b49a`](https://github.com/EagleoutIce/satex-analyzer/commit/2e0b49a)
- `fix` **Small slices.** `satex slice` leaves out more text and floats the criterion does not need, and notes an empty slice on stderr. [`db52d68`](https://github.com/EagleoutIce/satex-analyzer/commit/db52d68) [`c38e78d`](https://github.com/EagleoutIce/satex-analyzer/commit/c38e78d)
- `feat` **Outline.** `satex query outline` lists headings, captions and `\addtocontents` lines with number, page and label. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Your release.** `satex query compat` recognizes the TeX Live you run by its folder, also when its LaTeX is dated the year before. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)

### Compile
- `fix` **Build tools.** The files a document writes and asks for name its tools. `load.tools` names them for packages SaTeX does not read.
- `feat` **Why a build ran again.** `compile -vvv` names what parted it: the clock, an option or the changed file. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Compile runs.** `satex compile` redumps stale preambles, reruns tools after `.bib` edits, keeps `\cref` current and leaves ConTeXt alone. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26) [`be5a85d`](https://github.com/EagleoutIce/satex-analyzer/commit/be5a85d) [`00b973c3`](https://github.com/EagleoutIce/satex-analyzer/commit/00b973c3) [`c5dc93fe`](https://github.com/EagleoutIce/satex-analyzer/commit/c5dc93fe) [`36eada3`](https://github.com/EagleoutIce/satex-analyzer/commit/36eada3) [`1bdd38b`](https://github.com/EagleoutIce/satex-analyzer/commit/1bdd38b) [`412bdcf`](https://github.com/EagleoutIce/satex-analyzer/commit/412bdcf) [`514ba79`](https://github.com/EagleoutIce/satex-analyzer/commit/514ba79) [`643788c`](https://github.com/EagleoutIce/satex-analyzer/commit/643788c) [`581a8af`](https://github.com/EagleoutIce/satex-analyzer/commit/581a8af) [`144c761`](https://github.com/EagleoutIce/satex-analyzer/commit/144c761)
- `fix` **File names.** A document whose name begins with a dash builds, and folders from `ensure_path` no longer hide TeX's own. [`88c5475`](https://github.com/EagleoutIce/satex-analyzer/commit/88c5475) [`95d3924`](https://github.com/EagleoutIce/satex-analyzer/commit/95d3924)
- `feat` **AMSTeX documents.** `\input amstex` and `% !TeX program = amstex` read amstex.tex and amsppt.sty, and `satex compile` runs `amstex`. [`011858fa`](https://github.com/EagleoutIce/satex-analyzer/commit/011858fa)
- `feat` **No snapshot.** When `satex compile` cannot go on from a snapshot, it says why: the edit came before the first one, or a restart ended them all. [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842)
- `feat` **Written PDF.** `satex compile` names the PDF it wrote and its page count. [`4ba79e2`](https://github.com/EagleoutIce/satex-analyzer/commit/4ba79e2)

### Analysis
- `fix` **Same reading in every build run.** Text joined from several paths no longer becomes an undefined command in the second build run, which could take minutes and change the page. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Chinese documents.** `ctexart` runs to its end without false errors under XeTeX, as `\XeTeXglyphbounds` is measured on the font's outlines. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `feat` **pTeX and upTeX.** `ptex`, `platex`, `uptex` and `uplatex` documents run with kanji tokens, `\kcatcode`, directions, JFM fonts and EUC-JP, Shift_JIS or ISO-2022-JP files. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `feat` **LuaHBTeX.** `lualatex` is the program `fmtutil.cnf` names, and `luahbtex`, `luajittex` and `luajithbtex` answer as themselves. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Unknown digits.** A calculation given up on an unknown number, such as `\fpeval{\u+1}`, prints unknown text and no leftover `1@`. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Library tests.** The `\else` arm behind a decided test such as `\FPifgt{7}{5}` no longer runs too. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Undecided switches.** A test of one switch no longer fixes the value of another undecided switch. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **No crash.** An empty name such as `and and` in a `.bib` file is reported as a finding, and a fault inside one check no longer ends the run. [`2189140`](https://github.com/EagleoutIce/satex-analyzer/commit/2189140)
- `fix` **Crashes and exits.** `l3doc.dtx` no longer crashes, named pipes work, runs stop where TeX stops, and every command has an exit code and names a hit limit. [`f18063c`](https://github.com/EagleoutIce/satex-analyzer/commit/f18063c) [`cb8e82c`](https://github.com/EagleoutIce/satex-analyzer/commit/cb8e82c) [`fab7f1b`](https://github.com/EagleoutIce/satex-analyzer/commit/fab7f1b) [`04b1607`](https://github.com/EagleoutIce/satex-analyzer/commit/04b1607) [`96df164`](https://github.com/EagleoutIce/satex-analyzer/commit/96df164) [`38fc8c5`](https://github.com/EagleoutIce/satex-analyzer/commit/38fc8c5) [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26) [`39e91b5`](https://github.com/EagleoutIce/satex-analyzer/commit/39e91b5) [`d99209f`](https://github.com/EagleoutIce/satex-analyzer/commit/d99209f) [`97d7903`](https://github.com/EagleoutIce/satex-analyzer/commit/97d7903) [`5bfff68`](https://github.com/EagleoutIce/satex-analyzer/commit/5bfff68) [`41f9e0d`](https://github.com/EagleoutIce/satex-analyzer/commit/41f9e0d) [`ba66ed5`](https://github.com/EagleoutIce/satex-analyzer/commit/ba66ed5) [`57c3d435`](https://github.com/EagleoutIce/satex-analyzer/commit/57c3d435)
- `fix` **Endless runs and forks.** Numbered and unknown file names end in few steps (`limits.name_spellings`), and acmart title pages no longer fork or raise "Division by 0". [`b122c0b6`](https://github.com/EagleoutIce/satex-analyzer/commit/b122c0b6) [`b6ddc9de`](https://github.com/EagleoutIce/satex-analyzer/commit/b6ddc9de) [`498d9d4`](https://github.com/EagleoutIce/satex-analyzer/commit/498d9d4) [`e01c413`](https://github.com/EagleoutIce/satex-analyzer/commit/e01c413)
- `fix` **Endless loops.** Loops that only count, typeset math or open groups are reported as endless, and TeX's limit of open groups ends the run. [`a304a4b`](https://github.com/EagleoutIce/satex-analyzer/commit/a304a4b) [`30edf49`](https://github.com/EagleoutIce/satex-analyzer/commit/30edf49) [`1aa49a8`](https://github.com/EagleoutIce/satex-analyzer/commit/1aa49a8) [`d50de8e`](https://github.com/EagleoutIce/satex-analyzer/commit/d50de8e)
- `fix` **Undecided branches.** Values, boxes, marks, files and category codes set in one branch only are no longer lost or taken as sure. [`a304a4b`](https://github.com/EagleoutIce/satex-analyzer/commit/a304a4b) [`30edf49`](https://github.com/EagleoutIce/satex-analyzer/commit/30edf49) [`acbe80a`](https://github.com/EagleoutIce/satex-analyzer/commit/acbe80a) [`a6c89cf`](https://github.com/EagleoutIce/satex-analyzer/commit/a6c89cf)
- `fix` **Skipped code.** What code skipped at a limit, or a `\directlua` chunk SaTeX gave up, may set is no longer taken as unchanged. [`5003b43`](https://github.com/EagleoutIce/satex-analyzer/commit/5003b43) [`acbe80a`](https://github.com/EagleoutIce/satex-analyzer/commit/acbe80a) [`1aa49a8`](https://github.com/EagleoutIce/satex-analyzer/commit/1aa49a8) [`2e1ef8e`](https://github.com/EagleoutIce/satex-analyzer/commit/2e1ef8e)
- `fix` **TeX precision.** Refused assignments, `\ifodd` and unknown digits, `\vsplit`, plain TeX jobs, font loads and repeated macro calls behave as in TeX. [`b122c0b6`](https://github.com/EagleoutIce/satex-analyzer/commit/b122c0b6) [`6534ab1`](https://github.com/EagleoutIce/satex-analyzer/commit/6534ab1) [`4790c53`](https://github.com/EagleoutIce/satex-analyzer/commit/4790c53) [`ced230f`](https://github.com/EagleoutIce/satex-analyzer/commit/ced230f) [`1506441`](https://github.com/EagleoutIce/satex-analyzer/commit/1506441) [`ccf8cfa`](https://github.com/EagleoutIce/satex-analyzer/commit/ccf8cfa) [`193aa58`](https://github.com/EagleoutIce/satex-analyzer/commit/193aa58) [`00b973c3`](https://github.com/EagleoutIce/satex-analyzer/commit/00b973c3) [`c5dc93fe`](https://github.com/EagleoutIce/satex-analyzer/commit/c5dc93fe) [`cc8fe98c`](https://github.com/EagleoutIce/satex-analyzer/commit/cc8fe98c) [`a5f0b05`](https://github.com/EagleoutIce/satex-analyzer/commit/a5f0b05) [`1d35c7c`](https://github.com/EagleoutIce/satex-analyzer/commit/1d35c7c) [`064278e`](https://github.com/EagleoutIce/satex-analyzer/commit/064278e) [`afdca77`](https://github.com/EagleoutIce/satex-analyzer/commit/afdca77)
- `fix` **Page breaks.** Forced breaks in tables and boxes, split footnotes, output routines and `\end` ship the pages TeX ships. [`94f113e`](https://github.com/EagleoutIce/satex-analyzer/commit/94f113e) [`acbe80a`](https://github.com/EagleoutIce/satex-analyzer/commit/acbe80a) [`2e6f208`](https://github.com/EagleoutIce/satex-analyzer/commit/2e6f208) [`c56f908`](https://github.com/EagleoutIce/satex-analyzer/commit/c56f908)
- `fix` **Engine rules.** `^^` notation, `\mag`, `\noexpand`, `\inputlineno`, `\overfullrule`, `\ifx` on primitives and LuaTeX's `\font` follow each engine. [`a313f2f`](https://github.com/EagleoutIce/satex-analyzer/commit/a313f2f) [`0416f6a`](https://github.com/EagleoutIce/satex-analyzer/commit/0416f6a) [`c56f908`](https://github.com/EagleoutIce/satex-analyzer/commit/c56f908) [`acbe80a`](https://github.com/EagleoutIce/satex-analyzer/commit/acbe80a)
- `fix` **Real formats.** A document starts from the format TeX Live makes, and `\magnification` or `\beginsection` marks a file without `\bye` as plain TeX. [`d04efa3`](https://github.com/EagleoutIce/satex-analyzer/commit/d04efa3) [`fac807c`](https://github.com/EagleoutIce/satex-analyzer/commit/fac807c)
- `fix` **Font sizes.** microtype under XeTeX raises no false "Missing number", and LuaTeX fonts given by name or family have known sizes. [`0416f6a`](https://github.com/EagleoutIce/satex-analyzer/commit/0416f6a) [`2e6f208`](https://github.com/EagleoutIce/satex-analyzer/commit/2e6f208) [`c56f908`](https://github.com/EagleoutIce/satex-analyzer/commit/c56f908) [`28981a6`](https://github.com/EagleoutIce/satex-analyzer/commit/28981a6)
- `fix` **Unicode and XeTeX.** `\définir` is one name under XeLaTeX and LuaLaTeX, symbols follow the encodings, and `\XeTeXinterchartoks` works for xeCJK. [`f21d8be3`](https://github.com/EagleoutIce/satex-analyzer/commit/f21d8be3) [`4ba8dfb`](https://github.com/EagleoutIce/satex-analyzer/commit/4ba8dfb) [`8b87ea6`](https://github.com/EagleoutIce/satex-analyzer/commit/8b87ea6) [`9646e60`](https://github.com/EagleoutIce/satex-analyzer/commit/9646e60) [`74c93cf5`](https://github.com/EagleoutIce/satex-analyzer/commit/74c93cf5) [`15c2532`](https://github.com/EagleoutIce/satex-analyzer/commit/15c2532)
- `fix` **Engines and inputs.** Piped `\input`, Latin-1 stdin, doc indexes and unreadable files work, `satex.yaml`'s engine beats `% !TEX program`, and `.bbl` follows biber. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26) [`df52c48`](https://github.com/EagleoutIce/satex-analyzer/commit/df52c48) [`5d8aff4`](https://github.com/EagleoutIce/satex-analyzer/commit/5d8aff4) [`1b2f3d1`](https://github.com/EagleoutIce/satex-analyzer/commit/1b2f3d1) [`cd46f41`](https://github.com/EagleoutIce/satex-analyzer/commit/cd46f41) [`00ce398`](https://github.com/EagleoutIce/satex-analyzer/commit/00ce398) [`5373884`](https://github.com/EagleoutIce/satex-analyzer/commit/5373884) [`ba444d3`](https://github.com/EagleoutIce/satex-analyzer/commit/ba444d3) [`b4edf482`](https://github.com/EagleoutIce/satex-analyzer/commit/b4edf482) [`97ecde1`](https://github.com/EagleoutIce/satex-analyzer/commit/97ecde1) [`3a9d6f9`](https://github.com/EagleoutIce/satex-analyzer/commit/3a9d6f9) [`395db5aa`](https://github.com/EagleoutIce/satex-analyzer/commit/395db5aa)
- `fix` **Input pipes.** A named pipe that nothing writes to ends the run with an error, and pipes in the project folder no longer stop it. [`95d3924`](https://github.com/EagleoutIce/satex-analyzer/commit/95d3924)
- `feat` **LuaTeX and ConTeXt.** LuaTeX primitives and `\Umath` are modelled, and ConTeXt runs under `\ctxcatcodes`, with `tex.extraprimitives` and one finding per error. [`dfe92f9`](https://github.com/EagleoutIce/satex-analyzer/commit/dfe92f9) [`1506441`](https://github.com/EagleoutIce/satex-analyzer/commit/1506441) [`003ccb9`](https://github.com/EagleoutIce/satex-analyzer/commit/003ccb9) [`d06aee4a`](https://github.com/EagleoutIce/satex-analyzer/commit/d06aee4a) [`aaf78ea`](https://github.com/EagleoutIce/satex-analyzer/commit/aaf78ea) [`4250df2`](https://github.com/EagleoutIce/satex-analyzer/commit/4250df2) [`527731e`](https://github.com/EagleoutIce/satex-analyzer/commit/527731e) [`3e79f9f`](https://github.com/EagleoutIce/satex-analyzer/commit/3e79f9f) [`d22af2d`](https://github.com/EagleoutIce/satex-analyzer/commit/d22af2d)
- `feat` **Linear numbers.** Numbers are linear forms over unknowns, so a value minus itself is zero and its test takes one arm. [`3e35693`](https://github.com/EagleoutIce/satex-analyzer/commit/3e35693)
- `feat` **Package footprints.** SaTeX records what each package read and wrote while it loaded, and names a package's definitions from it. [`51f74c2`](https://github.com/EagleoutIce/satex-analyzer/commit/51f74c2)
- `fix` **Tagged documents.** Pictures and headings in tagged documents are read to their end without a false runaway argument. [`a4b3c73`](https://github.com/EagleoutIce/satex-analyzer/commit/a4b3c73) [`d28ced1`](https://github.com/EagleoutIce/satex-analyzer/commit/d28ced1)
- `feat` **Docstrip runs.** `.ins` and `.dtx` files run the real docstrip, so products and lines match TeX Live, and the editor checks them too. [`3cf6a71`](https://github.com/EagleoutIce/satex-analyzer/commit/3cf6a71) [`ca381e1`](https://github.com/EagleoutIce/satex-analyzer/commit/ca381e1)
- `fix` **Active characters.** An active character does what its definition says, like any command. [`8174114`](https://github.com/EagleoutIce/satex-analyzer/commit/8174114)
- `fix` **Unknown digits.** A number with unknown digits keeps every value its digits allow. [`9061b03`](https://github.com/EagleoutIce/satex-analyzer/commit/9061b03)
- `fix` **Lua methods.** Loading `pgfplots` under LuaTeX no longer crashes the analysis. [`3c38eba`](https://github.com/EagleoutIce/satex-analyzer/commit/3c38eba)
- `fix` **Printed names.** `\string` of one of several names prints one of them, so `satex query files` lists only names a file can have. [`3e519ab`](https://github.com/EagleoutIce/satex-analyzer/commit/3e519ab)
- `fix` **Braces in formulas.** A `{...}` in a formula no longer hides the line break before it. [`f712dbc`](https://github.com/EagleoutIce/satex-analyzer/commit/f712dbc)
- `fix` **Long tables.** A rule row no longer makes the widths of a `longtable` unknown. [`50a997e`](https://github.com/EagleoutIce/satex-analyzer/commit/50a997e)
- `fix` **BibTeX backend.** `biblatex` options such as `useprefix` are read with `backend=bibtex` too. [`68bbbfa`](https://github.com/EagleoutIce/satex-analyzer/commit/68bbbfa)
- `fix` **Missing fonts.** A font that LuaTeX cannot find is reported as missing, and the names of OpenType fonts are known. [`0fffedf`](https://github.com/EagleoutIce/satex-analyzer/commit/0fffedf) [`c0caeb4`](https://github.com/EagleoutIce/satex-analyzer/commit/c0caeb4)
- `fix` **Trial runs.** Running `\author` or `\title` as a PDF string leaves nothing behind, which crashed some KOMA documents. [`b7e375b`](https://github.com/EagleoutIce/satex-analyzer/commit/b7e375b)

### Speed and caches
- `perf` **Timed runs.** With `--timings` a new kernel is built about four times faster, at the speed of a run without it.
- `perf` **Boxed listings.** `tcolorbox` listings with broken lines take less work, and no longer report a division by zero that TeX does not raise. [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842)
- `perf` **Later build runs.** A later run also takes over what stands before a package load, which leaves out a tenth of the work of a long thesis' last two runs. [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842)
- `perf` **Glossary and index lines.** Lines written only for makeindex are no longer run as TeX. [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842)
- `perf` **Fix rounds.** `lint --fix` starts each round from the build files the last one left, which saves a build run. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `perf` **Repeated questions.** A query on an unchanged document no longer indexes the TeX installation again. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `perf` **Filtered scope.** `satex query scope --filter name=…` tries and looks up only the commands it shows. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `perf` **Index in one run.** The `.ind` is made when `\printindex` looks for it, which saves a build run for documents with an index. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **First run.** The run that builds the caches reports the same as the next one, and an open editor keeps its findings between them. [`2189140`](https://github.com/EagleoutIce/satex-analyzer/commit/2189140)
- `perf` **Repeated errors.** A package that raises an error already raised before its load is stored in the cache. [`2189140`](https://github.com/EagleoutIce/satex-analyzer/commit/2189140)
- `fix` **Cache safety.** Caches are not shared across `HOME`s, settings, `TEXINPUTS` or parallel runs, serve no stale LuaLaTeX files and follow `cache.dir`. [`7618aa1`](https://github.com/EagleoutIce/satex-analyzer/commit/7618aa1) [`dd041b7`](https://github.com/EagleoutIce/satex-analyzer/commit/dd041b7) [`ffa1ee3`](https://github.com/EagleoutIce/satex-analyzer/commit/ffa1ee3) [`7fb2fcb`](https://github.com/EagleoutIce/satex-analyzer/commit/7fb2fcb) [`e9cddc9`](https://github.com/EagleoutIce/satex-analyzer/commit/e9cddc9) [`4fbab397`](https://github.com/EagleoutIce/satex-analyzer/commit/4fbab397) [`8913a6ef`](https://github.com/EagleoutIce/satex-analyzer/commit/8913a6ef)
- `fix` **Stale caches.** A package installed after a run, a changed time zone and two saves of the same size within a moment are noticed. [`9ca8779`](https://github.com/EagleoutIce/satex-analyzer/commit/9ca8779) [`fe9794c`](https://github.com/EagleoutIce/satex-analyzer/commit/fe9794c)
- `fix` **Damaged caches.** A damaged cache is recognized and built again, and a crashed run is never stored. [`47e61d3`](https://github.com/EagleoutIce/satex-analyzer/commit/47e61d3) [`b46b233`](https://github.com/EagleoutIce/satex-analyzer/commit/b46b233)
- `fix` **Cache bounds.** Caches stay within `limits.cache_size`, and `limits.seconds` no longer cuts the kernel while it is built. [`7fb2fcb`](https://github.com/EagleoutIce/satex-analyzer/commit/7fb2fcb) [`593647a`](https://github.com/EagleoutIce/satex-analyzer/commit/593647a) [`d2c63bfe`](https://github.com/EagleoutIce/satex-analyzer/commit/d2c63bfe) [`4fbab397`](https://github.com/EagleoutIce/satex-analyzer/commit/4fbab397) [`28981a6`](https://github.com/EagleoutIce/satex-analyzer/commit/28981a6)
- `fix` **Shared caches.** Two SaTeX versions or a shell and an editor on one cache folder keep their runs, and a new file beside the document drops none. [`3a0ada1`](https://github.com/EagleoutIce/satex-analyzer/commit/3a0ada1) [`0b5b7b6`](https://github.com/EagleoutIce/satex-analyzer/commit/0b5b7b6) [`0272014`](https://github.com/EagleoutIce/satex-analyzer/commit/0272014)
- `feat` **Cache for CI.** `satex cache verify` removes broken caches, `prune --size` trims once, and `cache.keep_versions` keeps kernels of other builds. [`7fb2fcb`](https://github.com/EagleoutIce/satex-analyzer/commit/7fb2fcb) [`0b5b7b6`](https://github.com/EagleoutIce/satex-analyzer/commit/0b5b7b6)
- `perf` **Warm runs.** Lint results, typed names and restored caches are reused, so an unchanged KOMA report lints about 10 times faster. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26) [`c45c4fc`](https://github.com/EagleoutIce/satex-analyzer/commit/c45c4fc) [`3c27ddf`](https://github.com/EagleoutIce/satex-analyzer/commit/3c27ddf) [`85bd7ef`](https://github.com/EagleoutIce/satex-analyzer/commit/85bd7ef) [`e58f532`](https://github.com/EagleoutIce/satex-analyzer/commit/e58f532) [`0fd1549`](https://github.com/EagleoutIce/satex-analyzer/commit/0fd1549) [`7fb2fcb`](https://github.com/EagleoutIce/satex-analyzer/commit/7fb2fcb)
- `perf` **Slow spots.** Nested `\loop`s settle 60 times faster, reference rules up to 290 times, `xcolor.dtx` 35 times and undefined-command lints up to 8 times. [`dae1a57`](https://github.com/EagleoutIce/satex-analyzer/commit/dae1a57) [`2db8258`](https://github.com/EagleoutIce/satex-analyzer/commit/2db8258) [`db45497`](https://github.com/EagleoutIce/satex-analyzer/commit/db45497) [`3729904`](https://github.com/EagleoutIce/satex-analyzer/commit/3729904) [`7b00062b`](https://github.com/EagleoutIce/satex-analyzer/commit/7b00062b)
- `perf` **Memory and calls.** Thesis runs peak 35% lower, `satex query` and forks need less memory, macro calls 19 to 38% less work and LuaLaTeX reruns 4 times fewer steps. [`10f2dde`](https://github.com/EagleoutIce/satex-analyzer/commit/10f2dde) [`83042a8`](https://github.com/EagleoutIce/satex-analyzer/commit/83042a8) [`aa2cf47`](https://github.com/EagleoutIce/satex-analyzer/commit/aa2cf47) [`9d8ccda`](https://github.com/EagleoutIce/satex-analyzer/commit/9d8ccda) [`e073a5d`](https://github.com/EagleoutIce/satex-analyzer/commit/e073a5d) [`6a1f1e8`](https://github.com/EagleoutIce/satex-analyzer/commit/6a1f1e8) [`85cf3b5`](https://github.com/EagleoutIce/satex-analyzer/commit/85cf3b5) [`05a81d8c`](https://github.com/EagleoutIce/satex-analyzer/commit/05a81d8c)
- `perf` **Package caches.** A package's cache serves every document in which the package reads the same, so 31% of loads are reused instead of 20%. [`3a0ada1`](https://github.com/EagleoutIce/satex-analyzer/commit/3a0ada1) [`1aa49a8`](https://github.com/EagleoutIce/satex-analyzer/commit/1aa49a8) [`14cdefe`](https://github.com/EagleoutIce/satex-analyzer/commit/14cdefe)
- `perf` **Kernel builds.** Parallel runs wait for one kernel build, and an unknown command no longer starts a second one. [`3a0ada1`](https://github.com/EagleoutIce/satex-analyzer/commit/3a0ada1) [`b6cc375`](https://github.com/EagleoutIce/satex-analyzer/commit/b6cc375)
- `perf` **Long displays.** A page of `align*` with matrices takes 9 times fewer instructions, and a row costs the same on a longer page. [`0416f6a`](https://github.com/EagleoutIce/satex-analyzer/commit/0416f6a) [`33f2bcb`](https://github.com/EagleoutIce/satex-analyzer/commit/33f2bcb)
- `perf` **Undecided loops.** A `\foreach` around an undecided `\if` costs the same in every pass instead of slowing down after a few. [`1c4861c`](https://github.com/EagleoutIce/satex-analyzer/commit/1c4861c) [`45e17a8`](https://github.com/EagleoutIce/satex-analyzer/commit/45e17a8)
- `perf` **Missing packages.** The packages for all missing commands are tried together, once each, and the answers hold in every folder. [`d20019a`](https://github.com/EagleoutIce/satex-analyzer/commit/d20019a) [`fe9794c`](https://github.com/EagleoutIce/satex-analyzer/commit/fe9794c)
- `perf` **Fewer trials.** `satex lint --filter` runs only the rules that can match, and a package's commands are tried again only where an edit reaches them. [`d20019a`](https://github.com/EagleoutIce/satex-analyzer/commit/d20019a) [`d09069c`](https://github.com/EagleoutIce/satex-analyzer/commit/d09069c) [`30edf49`](https://github.com/EagleoutIce/satex-analyzer/commit/30edf49) [`6090112`](https://github.com/EagleoutIce/satex-analyzer/commit/6090112)
- `perf` **Replay memory.** tabularray calls that never repeat are no longer recorded for replay, and a macro grown entry by entry keeps only its last text. [`64ae75e`](https://github.com/EagleoutIce/satex-analyzer/commit/64ae75e) [`28981a6`](https://github.com/EagleoutIce/satex-analyzer/commit/28981a6)
- `perf` **Build reruns.** The analysis of a biblatex document takes one build run fewer, and reruns resume inside `\begin{document}`. [`1c4861c`](https://github.com/EagleoutIce/satex-analyzer/commit/1c4861c) [`d50de8e`](https://github.com/EagleoutIce/satex-analyzer/commit/d50de8e)
- `fix` **Cached packages.** Runs on cached tagging packages no longer start again without the cache. [`68e9e55`](https://github.com/EagleoutIce/satex-analyzer/commit/68e9e55)
- `fix` **Open files.** A long editor session holds a limited number of cache files open. [`2b80149`](https://github.com/EagleoutIce/satex-analyzer/commit/2b80149)
- `perf` **Typing.** A key in a paragraph of a long document takes about a fortieth of the steps it took. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `perf` **Quick edits.** More kinds of edits go on from the last run. [`434b1db`](https://github.com/EagleoutIce/satex-analyzer/commit/434b1db)
- `perf` **Editor start.** The first start in an editor builds its kernel cache about three times faster. [`e785676`](https://github.com/EagleoutIce/satex-analyzer/commit/e785676)
- `fix` **Empty files.** A cached result no longer survives when a missing file appears as an empty one. [`c6af713`](https://github.com/EagleoutIce/satex-analyzer/commit/c6af713)
- `perf` **Long theses.** The rules for old packages and unnumbered labels no longer reread the whole document for each name. [`6e6f81a`](https://github.com/EagleoutIce/satex-analyzer/commit/6e6f81a) [`a77c752`](https://github.com/EagleoutIce/satex-analyzer/commit/a77c752) [`9190e9e`](https://github.com/EagleoutIce/satex-analyzer/commit/9190e9e)
- `perf` **Less memory.** States kept for reruns share what they hold, and at `limits.memory` a run drops them before it stops. [`6e6f81a`](https://github.com/EagleoutIce/satex-analyzer/commit/6e6f81a)
- `fix` **Edited runs.** A run that goes on after an edit reports the same as a new one in more documents. [`2452e27`](https://github.com/EagleoutIce/satex-analyzer/commit/2452e27)
- `fix` **Cached findings.** A finding of a cached package keeps its place in the run, so the rest is judged as in a fresh run. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **One build run.** With `limits.build_runs: 1`, a document that needs another run is no longer called complete. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Cached arguments.** Answers no longer depend on which query filled the package cache. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)

### Command line and configuration
- `fix` **Lint by name.** `satex lint geometry` reads the installed package or class where no file has that name. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Held limits.** One short line says it, and only where a document is run, not on `-V` or `--explain`. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Narrow terminals.** The line of early findings fits 60 columns. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Watch.** It names the files it watches and says once that Ctrl+C stops it. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Formats.** Where `dot` or `uvl` does not apply, the error names the command that writes it. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Cache size.** `--stats` no longer counts billions of source lines. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Shell completion.** bash quotes a completed path with a blank, and zsh no longer needs your own `compinit`. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Watch.** `satex lint --watch` notices a file that is created after the first run looked for it. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Setup line.** `satex completions bash` names the startup file with `/` on Windows too. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Config files.** `--config` files are read like `satex.yaml`, faulty settings are reported and root search honors `--no-config`, `--config` and `--set`. [`c5dc93fe`](https://github.com/EagleoutIce/satex-analyzer/commit/c5dc93fe) [`4fbab397`](https://github.com/EagleoutIce/satex-analyzer/commit/4fbab397) [`57c3d435`](https://github.com/EagleoutIce/satex-analyzer/commit/57c3d435)
- `fix` **Options and settings.** `--threads 0` uses all cores, `limits.threads` bounds every pool, zsh honors `ZDOTDIR`, and `satex clones` settings are `package_clones`. [`60f86d9`](https://github.com/EagleoutIce/satex-analyzer/commit/60f86d9) [`05a81d8c`](https://github.com/EagleoutIce/satex-analyzer/commit/05a81d8c) [`581a8af`](https://github.com/EagleoutIce/satex-analyzer/commit/581a8af)
- `fix` **Project roots.** A chapter such as `chapters/intro` finds its root, and copies of a project below its root use their own root. [`7ae0f46`](https://github.com/EagleoutIce/satex-analyzer/commit/7ae0f46) [`3437b71`](https://github.com/EagleoutIce/satex-analyzer/commit/3437b71) [`6e88359b`](https://github.com/EagleoutIce/satex-analyzer/commit/6e88359b)
- `fix` **Completions install.** `satex completions install` keeps every line of a startup file that is not UTF-8. [`dffbfdc`](https://github.com/EagleoutIce/satex-analyzer/commit/dffbfdc)
- `fix` **Verbatim directives.** A `% satex-` comment in your own verbatim environment is no longer obeyed. [`9cf700e`](https://github.com/EagleoutIce/satex-analyzer/commit/9cf700e)
- `feat` **Trace stepper.** `satex trace -i` is a full-screen stepper that steps back, and `satex trace` shows widening and counts only the document's own steps. [`ff526d1`](https://github.com/EagleoutIce/satex-analyzer/commit/ff526d1) [`f1f3df7`](https://github.com/EagleoutIce/satex-analyzer/commit/f1f3df7) [`153eda8`](https://github.com/EagleoutIce/satex-analyzer/commit/153eda8) [`d20019a`](https://github.com/EagleoutIce/satex-analyzer/commit/d20019a) [`581a8af`](https://github.com/EagleoutIce/satex-analyzer/commit/581a8af) [`c8c3477`](https://github.com/EagleoutIce/satex-analyzer/commit/c8c3477) [`cb2123f`](https://github.com/EagleoutIce/satex-analyzer/commit/cb2123f)
- `docs` **Compile delay.** `satex.yaml` states the built-in `playground.compile_after` of 1000. [`4fbab397`](https://github.com/EagleoutIce/satex-analyzer/commit/4fbab397)
- `feat` **GitHub Action.** An action runs `satex lint` in CI, annotates the pull request and installs only a release with a matching checksum. [`cc2175c`](https://github.com/EagleoutIce/satex-analyzer/commit/cc2175c) [`dffbfdc`](https://github.com/EagleoutIce/satex-analyzer/commit/dffbfdc) [`3a68f89`](https://github.com/EagleoutIce/satex-analyzer/commit/3a68f89)
- `feat` **Package archives.** `satex lint` checks a package folder, `.zip`, `.tar.gz`, `.xz` or `.bz2`, its documentation and `.ins` products, and reports name clashes. [`5d701249`](https://github.com/EagleoutIce/satex-analyzer/commit/5d701249) [`ced46ba`](https://github.com/EagleoutIce/satex-analyzer/commit/ced46ba) [`b46b233`](https://github.com/EagleoutIce/satex-analyzer/commit/b46b233)
- `fix` **Input files.** A leading `~` names your home directory, the verdict names an unread file, and MetaPost or BibTeX sources are refused by name. [`9694696`](https://github.com/EagleoutIce/satex-analyzer/commit/9694696)
- `fix` **Piped documents.** A document from standard input is built like a file, with its references and bibliography. [`5b8e865`](https://github.com/EagleoutIce/satex-analyzer/commit/5b8e865)
- `fix` **Build files.** In a `latexmkrc` or Makefile the last value of a setting counts, and a wrong `clock` is an error instead of a crash. [`9246e5c`](https://github.com/EagleoutIce/satex-analyzer/commit/9246e5c)
- `fix` **Wide characters.** Tables and source lines with emoji or East Asian text line up and fit the terminal. [`2afe45c`](https://github.com/EagleoutIce/satex-analyzer/commit/2afe45c)
- `feat` **Nested files.** The progress line names the nested file being read, and a colored line sums up the cached packages. [`7810c6c`](https://github.com/EagleoutIce/satex-analyzer/commit/7810c6c)
- `fix` **Finding list.** While `satex lint` runs, `l` opens and closes the list of early findings in place instead of printing it again. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Load times.** The row of loaded packages shows each load's real time, and says how many were cached and why none were. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Time left.** The estimate uses this run's pace and is left out where the last run's times say too little. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Findings while it runs.** On a terminal, `satex lint` adds what is certain about the lines read so far to the list, without waiting for the last pass. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `feat` **Earlier findings.** Hidden direction overrides are reported before the run. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Planted links.** No file SaTeX writes goes through a link, and `satex compile` refuses output files that link out of a folder you do not trust. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Private state.** `.satex-build` keeps a digest of the environment instead of its values and is ignored by git. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Preview names.** Only plain names of arrows, shapes, patterns and fonts enter a preview's TeX source, and it reads only plain paths. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Link requests.** `lints.links` asks only for links written in the project's files, one request per link, and only your own config sets how many. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Cache pruning.** `satex cache prune` and `clear` delete only files with names SaTeX gives. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Stale dumps.** A format dump that ended long ago no longer gets another program stopped. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Private folders.** `satex gui` keeps its copies where only you can read them, and no temporary folder has a fixed name. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **One-file slices.** A slice that is one file no longer holds a picture's bytes, and has your bibliography style and the files your packages read. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `feat` **Arch package.** Each release carries a `PKGBUILD` with fixed checksums and shell completion, started by gigalasr in [#16](https://github.com/EagleoutIce/satex-analyzer/pull/16). [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `feat` **Agent skill.** `skills/satex` tells coding agents when and how to use `satex`. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Wrong values.** A setting with a wrong value names the values it takes. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)

### Playground
- `feat` **Same buttons.** A finding offers Fix, Ignore here, Ignore in project and Explain rule wherever it is shown. [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842)
- `fix` **Locate in PDF.** The mark on the located word no longer vanishes at once on a slow computer.
- `fix` **Keys in the PDF.** Enter in a table adds a row, and typing `\[` adds its `\]`. [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842)
- `fix` **Plain TeX.** The browser builds a plain TeX document with plain TeX's own format. [`1e1e20b`](https://github.com/EagleoutIce/satex-analyzer/commit/1e1e20b)
- `fix` **Local file names.** The browser's TeX no longer asks a server for files named like the project's own. [`1e1e20b`](https://github.com/EagleoutIce/satex-analyzer/commit/1e1e20b)
- `fix` **Failed builds.** The findings on the pages stay while a half-typed line does not build. [`1e1e20b`](https://github.com/EagleoutIce/satex-analyzer/commit/1e1e20b)
- `fix` **Clicked words.** A click on the page places the cursor only in a file the build read. [`1e1e20b`](https://github.com/EagleoutIce/satex-analyzer/commit/1e1e20b)
- `perf` **Idle work.** `satex gui` works out arguments only for commands an author can type. [`2189140`](https://github.com/EagleoutIce/satex-analyzer/commit/2189140)
- `fix` **Editing dialogs.** Dialogs keep edits and umlauts and close with ×, menus keep focus and write valid TeX, and Insert, Unwrap and Cancel leave documents intact. [`5373884`](https://github.com/EagleoutIce/satex-analyzer/commit/5373884) [`bf56b81`](https://github.com/EagleoutIce/satex-analyzer/commit/bf56b81) [`d09cfdb`](https://github.com/EagleoutIce/satex-analyzer/commit/d09cfdb) [`12cb702`](https://github.com/EagleoutIce/satex-analyzer/commit/12cb702) [`7e31e1f`](https://github.com/EagleoutIce/satex-analyzer/commit/7e31e1f) [`d716bd4`](https://github.com/EagleoutIce/satex-analyzer/commit/d716bd4) [`48aeebe`](https://github.com/EagleoutIce/satex-analyzer/commit/48aeebe) [`d119833`](https://github.com/EagleoutIce/satex-analyzer/commit/d119833) [`fb8f922`](https://github.com/EagleoutIce/satex-analyzer/commit/fb8f922) [`0520132`](https://github.com/EagleoutIce/satex-analyzer/commit/0520132) [`57baa4f`](https://github.com/EagleoutIce/satex-analyzer/commit/57baa4f) [`581260d`](https://github.com/EagleoutIce/satex-analyzer/commit/581260d) [`fb81022`](https://github.com/EagleoutIce/satex-analyzer/commit/fb81022) [`8d4c702`](https://github.com/EagleoutIce/satex-analyzer/commit/8d4c702) [`9e514bc`](https://github.com/EagleoutIce/satex-analyzer/commit/9e514bc) [`f7013fc`](https://github.com/EagleoutIce/satex-analyzer/commit/f7013fc)
- `fix` **Typing in the PDF.** Keys and clicks work in the PDF, the caret and formulas stay put, and Typeset and outline show `\colorbox`, `\ss` and `\&`. [`4760676`](https://github.com/EagleoutIce/satex-analyzer/commit/4760676) [`b78fbfd`](https://github.com/EagleoutIce/satex-analyzer/commit/b78fbfd) [`6733e99`](https://github.com/EagleoutIce/satex-analyzer/commit/6733e99) [`5baaa9c`](https://github.com/EagleoutIce/satex-analyzer/commit/5baaa9c) [`5373884`](https://github.com/EagleoutIce/satex-analyzer/commit/5373884) [`ae7a1fa`](https://github.com/EagleoutIce/satex-analyzer/commit/ae7a1fa) [`baf2c5d`](https://github.com/EagleoutIce/satex-analyzer/commit/baf2c5d) [`d2c63bfe`](https://github.com/EagleoutIce/satex-analyzer/commit/d2c63bfe) [`c4da2f51`](https://github.com/EagleoutIce/satex-analyzer/commit/c4da2f51) [`978249b1`](https://github.com/EagleoutIce/satex-analyzer/commit/978249b1) [`57baa4f`](https://github.com/EagleoutIce/satex-analyzer/commit/57baa4f) [`7db3e1c`](https://github.com/EagleoutIce/satex-analyzer/commit/7db3e1c) [`9618b0b`](https://github.com/EagleoutIce/satex-analyzer/commit/9618b0b) [`d009bc5`](https://github.com/EagleoutIce/satex-analyzer/commit/d009bc5) [`7828986`](https://github.com/EagleoutIce/satex-analyzer/commit/7828986) [`7fcc87d`](https://github.com/EagleoutIce/satex-analyzer/commit/7fcc87d) [`6700806`](https://github.com/EagleoutIce/satex-analyzer/commit/6700806) [`7a44b14`](https://github.com/EagleoutIce/satex-analyzer/commit/7a44b14) [`2108f06`](https://github.com/EagleoutIce/satex-analyzer/commit/2108f06)
- `fix` **Typing preview.** Text typed in the PDF breaks and aligns as TeX sets that paragraph, and Typeset shows `p` columns at their width. [`dce0af6`](https://github.com/EagleoutIce/satex-analyzer/commit/dce0af6) [`1059122`](https://github.com/EagleoutIce/satex-analyzer/commit/1059122) [`b66f0f8`](https://github.com/EagleoutIce/satex-analyzer/commit/b66f0f8) [`e08d8a5`](https://github.com/EagleoutIce/satex-analyzer/commit/e08d8a5)
- `fix` **Files and browser.** Drafts survive reloads, builds can be stopped, and browser runs wait for packages, report lost workers and no longer crash on nesting or hashing. [`f057246`](https://github.com/EagleoutIce/satex-analyzer/commit/f057246) [`b78fbfd`](https://github.com/EagleoutIce/satex-analyzer/commit/b78fbfd) [`58d7e08`](https://github.com/EagleoutIce/satex-analyzer/commit/58d7e08) [`2393998`](https://github.com/EagleoutIce/satex-analyzer/commit/2393998) [`4fbab397`](https://github.com/EagleoutIce/satex-analyzer/commit/4fbab397) [`c4da2f51`](https://github.com/EagleoutIce/satex-analyzer/commit/c4da2f51) [`1c99e477`](https://github.com/EagleoutIce/satex-analyzer/commit/1c99e477) [`ba0b067`](https://github.com/EagleoutIce/satex-analyzer/commit/ba0b067) [`418e03f`](https://github.com/EagleoutIce/satex-analyzer/commit/418e03f) [`d2ade3a`](https://github.com/EagleoutIce/satex-analyzer/commit/d2ade3a) [`f3c1839`](https://github.com/EagleoutIce/satex-analyzer/commit/f3c1839) [`7a44b14`](https://github.com/EagleoutIce/satex-analyzer/commit/7a44b14) [`f099ea2`](https://github.com/EagleoutIce/satex-analyzer/commit/f099ea2)
- `fix` **Editors and panels.** Keyboard focus, completion rows, the PDF bar, the names page and the forest, colour and TikZ editors work as expected. [`978249b1`](https://github.com/EagleoutIce/satex-analyzer/commit/978249b1) [`3fbfea9`](https://github.com/EagleoutIce/satex-analyzer/commit/3fbfea9) [`8c6cab7`](https://github.com/EagleoutIce/satex-analyzer/commit/8c6cab7) [`84326d2`](https://github.com/EagleoutIce/satex-analyzer/commit/84326d2) [`8877c66`](https://github.com/EagleoutIce/satex-analyzer/commit/8877c66) [`5764e4e`](https://github.com/EagleoutIce/satex-analyzer/commit/5764e4e) [`ad81c50`](https://github.com/EagleoutIce/satex-analyzer/commit/ad81c50) [`8eac167`](https://github.com/EagleoutIce/satex-analyzer/commit/8eac167)
- `fix` **Links and uploads.** A shared link keeps your own settings, a figure upload asks before it replaces a file, and Report an issue leaves your file out. [`3a68f89`](https://github.com/EagleoutIce/satex-analyzer/commit/3a68f89)
- `fix` **Inline verbatim.** `%` and `$` inside `\verb`, `\lstinline` and `\mintinline` are no longer colored as comment or math. [`5315d26`](https://github.com/EagleoutIce/satex-analyzer/commit/5315d26)
- `fix` **Drawn symbols.** A drawn `+`, `=` or `<` ranks like LaTeX's commands again, and drawn symbols come first 81 % of the time instead of 77 %. [`154b7ebe`](https://github.com/EagleoutIce/satex-analyzer/commit/154b7ebe)
- `fix` **Phone layout.** Nothing on the site scrolls sideways or overlaps on a phone, and the rules page lists each category once. [`263787d`](https://github.com/EagleoutIce/satex-analyzer/commit/263787d) [`bbaba1e`](https://github.com/EagleoutIce/satex-analyzer/commit/bbaba1e) [`57ec193`](https://github.com/EagleoutIce/satex-analyzer/commit/57ec193)
- `fix` **Text symbols.** Symbols of text fonts, such as `$` in `\lstinline`, show in the playground instead of `�`. [`1b79c07`](https://github.com/EagleoutIce/satex-analyzer/commit/1b79c07)
- `feat` **Drawing by hand.** Insert > Pictures > Draw a figure opens a pen editor, TikZ Draw (D) turns strokes into shapes, and ∑ (F) reads drawn formulas. [`f04ebea`](https://github.com/EagleoutIce/satex-analyzer/commit/f04ebea) [`51aa7a1`](https://github.com/EagleoutIce/satex-analyzer/commit/51aa7a1) [`f04ebea0`](https://github.com/EagleoutIce/satex-analyzer/commit/f04ebea0) [`c4da2f51`](https://github.com/EagleoutIce/satex-analyzer/commit/c4da2f51)
- `feat` **Document information.** One dialog edits title, author, date, PDF metadata and language. [`e2de6f8`](https://github.com/EagleoutIce/satex-analyzer/commit/e2de6f8) [`8e61244`](https://github.com/EagleoutIce/satex-analyzer/commit/8e61244)
- `feat` **Older releases.** The playground checks a package against older TeX Live releases and shows it on a new example `package.sty`. [`7683acb`](https://github.com/EagleoutIce/satex-analyzer/commit/7683acb)
- `feat` **Christmas penguins.** From December 1 to January 6 snow falls and tikzpingus penguins stand on the boxes of the landing page. The snowflake in the header turns them off. [`5942c01e`](https://github.com/EagleoutIce/satex-analyzer/commit/5942c01e)
- `perf` **Browser speed.** A tab takes half the memory, and the Files diff and Typeset are 20 and 70 times faster. [`f057246`](https://github.com/EagleoutIce/satex-analyzer/commit/f057246) [`8a495d6`](https://github.com/EagleoutIce/satex-analyzer/commit/8a495d6) [`c589705`](https://github.com/EagleoutIce/satex-analyzer/commit/c589705) [`d25eeb6`](https://github.com/EagleoutIce/satex-analyzer/commit/d25eeb6)
- `perf` **First visit.** Examples ship with their finished run, so their first findings are final and the first edit goes on from there. [`4f00e7e`](https://github.com/EagleoutIce/satex-analyzer/commit/4f00e7e) [`7b64eb5`](https://github.com/EagleoutIce/satex-analyzer/commit/7b64eb5) [`0dfedc6`](https://github.com/EagleoutIce/satex-analyzer/commit/0dfedc6) [`ececcec`](https://github.com/EagleoutIce/satex-analyzer/commit/ececcec)
- `perf` **First view.** The start document shows its text, findings and PDF while the analyzer still loads. [`5315d26`](https://github.com/EagleoutIce/satex-analyzer/commit/5315d26)
- `perf` **Command list.** The list after a `\` no longer waits for a run, and commands such as `\section` are written with their braces. [`b4f9fa8`](https://github.com/EagleoutIce/satex-analyzer/commit/b4f9fa8) [`1aa49a8`](https://github.com/EagleoutIce/satex-analyzer/commit/1aa49a8) [`bec6d33`](https://github.com/EagleoutIce/satex-analyzer/commit/bec6d33) [`b6cc375`](https://github.com/EagleoutIce/satex-analyzer/commit/b6cc375)
- `fix` **Folder upload.** The editor shows the uploaded file at once, and no longer keeps the text of the file before under its name. [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842)

### Editors
- `fix` **Hover.** Under OT1 it shows `ü` as typeset, not `u`. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Snippets and colors.** `abstract` no longer comes with an `\item`, and no color name is offered behind a model such as `[HTML]`. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Unsaved documents.** A file never saved gets findings, hover and completion. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Braces of `\textcolor`.** Completion writes its braces also when xcolor is not loaded yet, and so for every command defined with `#1#{`. [`7841908`](https://github.com/EagleoutIce/satex-analyzer/commit/7841908)
- `fix` **Typing in the PDF.** Letters typed show with the widths TeX gives them, also before every page is read. [`7841908`](https://github.com/EagleoutIce/satex-analyzer/commit/7841908)
- `perf` **Idle server.** After opening a file it tries only commands the text calls, within `lsp.probe_names` and `lsp.probe_ms`. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Completion.** A file name with a blank is replaced whole, and arguments already behind the cursor are not written again. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Spelled paths.** Quick fixes are offered however the editor escapes a file's URI. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Trial runs.** A quick fix on trial is reported as phase `probe`, not as a new analysis. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Unsaved files.** `satex gui` says when a file cannot be written and keeps the page's text. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Completion cards.** A command's card has one backslash, and a colour no longer shows the manual of an accent. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Outline.** It keeps umlauts under OT1 and no longer lists names a definer makes beside the one written, such as `\c@step`. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `feat` **ConTeXt pictures.** `\externalfigure` offers `descriptiontext` and `alternativetext`, never `alt`. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Language server.** Bad messages no longer end the server, findings follow edits and undo, status lines and `satex.yaml` faults show, and early requests wait. [`36eada3`](https://github.com/EagleoutIce/satex-analyzer/commit/36eada3) [`044d027`](https://github.com/EagleoutIce/satex-analyzer/commit/044d027) [`b743bcf4`](https://github.com/EagleoutIce/satex-analyzer/commit/b743bcf4) [`c5fba8b`](https://github.com/EagleoutIce/satex-analyzer/commit/c5fba8b) [`d974c67`](https://github.com/EagleoutIce/satex-analyzer/commit/d974c67) [`7ea03cf`](https://github.com/EagleoutIce/satex-analyzer/commit/7ea03cf) [`8913a6ef`](https://github.com/EagleoutIce/satex-analyzer/commit/8913a6ef) [`95890d7`](https://github.com/EagleoutIce/satex-analyzer/commit/95890d7)
- `fix` **Editing help.** Quick fixes, offers, hovers, `\input{` completion, renames, long `{…}` lists and the information lens land right, also after umlauts. [`53de339`](https://github.com/EagleoutIce/satex-analyzer/commit/53de339) [`fb03cb1`](https://github.com/EagleoutIce/satex-analyzer/commit/fb03cb1) [`80f6778`](https://github.com/EagleoutIce/satex-analyzer/commit/80f6778) [`044d027`](https://github.com/EagleoutIce/satex-analyzer/commit/044d027) [`759c4f6`](https://github.com/EagleoutIce/satex-analyzer/commit/759c4f6) [`2e8caf4`](https://github.com/EagleoutIce/satex-analyzer/commit/2e8caf4) [`72dd2b7`](https://github.com/EagleoutIce/satex-analyzer/commit/72dd2b7) [`4452bf8`](https://github.com/EagleoutIce/satex-analyzer/commit/4452bf8) [`514ba79`](https://github.com/EagleoutIce/satex-analyzer/commit/514ba79) [`88b892d`](https://github.com/EagleoutIce/satex-analyzer/commit/88b892d) [`bb3c740`](https://github.com/EagleoutIce/satex-analyzer/commit/bb3c740) [`2c9ac63`](https://github.com/EagleoutIce/satex-analyzer/commit/2c9ac63) [`b743bcf4`](https://github.com/EagleoutIce/satex-analyzer/commit/b743bcf4) [`7a44b14`](https://github.com/EagleoutIce/satex-analyzer/commit/7a44b14) [`56a03d8`](https://github.com/EagleoutIce/satex-analyzer/commit/56a03d8) [`4347515`](https://github.com/EagleoutIce/satex-analyzer/commit/4347515) [`c38e78d`](https://github.com/EagleoutIce/satex-analyzer/commit/c38e78d)
- `fix` **Edited runs.** Call graphs, line breaks and side effects after an edit are the same as in a fresh run. [`2e5ef48`](https://github.com/EagleoutIce/satex-analyzer/commit/2e5ef48) [`31b18a3`](https://github.com/EagleoutIce/satex-analyzer/commit/31b18a3) [`3e22c31`](https://github.com/EagleoutIce/satex-analyzer/commit/3e22c31) [`1772410`](https://github.com/EagleoutIce/satex-analyzer/commit/1772410)
- `fix` **Editor plugins.** VS Code workspaces no longer set server limits, and the IntelliJ plugin starts in trusted projects only. [`dffbfdc`](https://github.com/EagleoutIce/satex-analyzer/commit/dffbfdc)
- `fix` **VS Code and IntelliJ.** The bundled `satex gui` has its pages, unsaved files and widget links work, and IntelliJ settings apply without a restart. [`679cc8b6`](https://github.com/EagleoutIce/satex-analyzer/commit/679cc8b6) [`80fb209`](https://github.com/EagleoutIce/satex-analyzer/commit/80fb209) [`70cbf79`](https://github.com/EagleoutIce/satex-analyzer/commit/70cbf79) [`23ff7d0`](https://github.com/EagleoutIce/satex-analyzer/commit/23ff7d0)
- `feat` **Accessibility manager.** `satex: Manage…` and `satex: Open Widget…` open it in VS Code. [`70cbf79`](https://github.com/EagleoutIce/satex-analyzer/commit/70cbf79)
- `perf` **Faster answers.** After a pause, completion on the example thesis answers 15 times faster than in v0.2.10, and waits at most `lsp.answer_ms` for a run before it lists what it knows. [`1aa49a8`](https://github.com/EagleoutIce/satex-analyzer/commit/1aa49a8) [`3e22c31`](https://github.com/EagleoutIce/satex-analyzer/commit/3e22c31) [`e89ca63`](https://github.com/EagleoutIce/satex-analyzer/commit/e89ca63) [`b6cc375`](https://github.com/EagleoutIce/satex-analyzer/commit/b6cc375)
- `perf` **Long documents.** A key in a paragraph numbers only what it changed, no longer the whole document. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `perf` **Second keystroke.** A key near a footnote or formula, or after an edit elsewhere, reuses the rest of the last run. [`7b1a48d`](https://github.com/EagleoutIce/satex-analyzer/commit/7b1a48d) [`9c92356`](https://github.com/EagleoutIce/satex-analyzer/commit/9c92356) [`d09069c`](https://github.com/EagleoutIce/satex-analyzer/commit/d09069c) [`3e22c31`](https://github.com/EagleoutIce/satex-analyzer/commit/3e22c31)
- `perf` **Rules after edits.** A rule keeps its findings without running again when an edit changes nothing it read. [`c38e78d`](https://github.com/EagleoutIce/satex-analyzer/commit/c38e78d)
- `perf` **Highlight and rename.** Highlighting a name takes 60 times fewer instructions, and renaming reads fewer files. [`c38e78d`](https://github.com/EagleoutIce/satex-analyzer/commit/c38e78d)
- `perf` **Undo.** An edit taken back is answered by the run before it, without running the document again. [`6717d74`](https://github.com/EagleoutIce/satex-analyzer/commit/6717d74) [`53a92fc`](https://github.com/EagleoutIce/satex-analyzer/commit/53a92fc)
- `perf` **Reopening.** The language server keeps the files of the last build, so opening a document again takes one run. [`3fc5ca9`](https://github.com/EagleoutIce/satex-analyzer/commit/3fc5ca9) [`c38e78d`](https://github.com/EagleoutIce/satex-analyzer/commit/c38e78d)
- `perf` **Mistyped commands.** A mistyped command is marked first, and the package to load follows without holding up your typing. [`5315d26`](https://github.com/EagleoutIce/satex-analyzer/commit/5315d26) [`2e0b49a`](https://github.com/EagleoutIce/satex-analyzer/commit/2e0b49a) [`1aa49a8`](https://github.com/EagleoutIce/satex-analyzer/commit/1aa49a8)
- `perf` **Idle server.** Hovers are computed ahead only for commands near the caret, for at most `lsp.ahead_ms`, and long lists of meanings are counted. [`36eada3`](https://github.com/EagleoutIce/satex-analyzer/commit/36eada3) [`80f6778`](https://github.com/EagleoutIce/satex-analyzer/commit/80f6778) [`d09069c`](https://github.com/EagleoutIce/satex-analyzer/commit/d09069c)

### Site and docs
- `feat` **Benchmarks.** One page shows the time, steps and memory of each release as graphs, with every document behind them. [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842)
- `fix` **Keyboard.** Tabs answer to the arrow keys, code blocks have a copy button, and a wide table shows that it scrolls. [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842)
- `docs` **Section intros.** Every page and section of the docs now starts by saying what it is about and when you need it.
- `feat` **Verifiable releases.** Releases carry build provenance and an SBOM, and the Linux x86_64 binary is optimized with a profile that changes no finding. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `feat` **Machine access.** A wiki page lists every program SaTeX starts, file it writes and network use. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Contents list.** Long code in a paragraph wraps and no longer runs over the contents list. [`2189140`](https://github.com/EagleoutIce/satex-analyzer/commit/2189140)
- `docs` **Crates.** The wiki shows the crates as a graph of what each one needs.
- `fix` **Whole site.** The deployment turns red when a part of the site is missing or a page does not answer, and the TeX Live page also builds from TeX Live's own archive. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `docs` **TeX formats.** The website lists every TeX format SaTeX reads and how far its support goes.
- `docs` **Plain wiki.** Every wiki page is rewritten in plain words, and claims the code does not keep are gone.
- `fix` **Film controls.** The step button stands between Pause and Over. [`2189140`](https://github.com/EagleoutIce/satex-analyzer/commit/2189140)
- `feat` **Package database.** The site's Database searches all packages of CTAN and TeX Live, says whether TeX Live or MiKTeX ships them, and gives each a page of commands, history and findings. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `feat` **Search language.** The Database search highlights your query and takes `or`, `not`, brackets and fields such as `kind:class`.
- `feat` **Database table columns.** The result table chooses, orders and sorts its columns, marks every program, and filters leave values out.
- `feat` **Package page sections.** Each section is switched off and folded on its own, and option lists stand in columns.
- `feat` **One site search.** The header search finds docs, lint rules, commands and packages on every page.
- `fix` **Docs pages.** Debugger films hold still until hovered, long table cells wrap and published benchmark times, up to 45% too high, match normal runs. [`e17d228`](https://github.com/EagleoutIce/satex-analyzer/commit/e17d228) [`29f0909`](https://github.com/EagleoutIce/satex-analyzer/commit/29f0909) [`99e5dd2`](https://github.com/EagleoutIce/satex-analyzer/commit/99e5dd2) [`9aa0de1`](https://github.com/EagleoutIce/satex-analyzer/commit/9aa0de1) [`2c72a11`](https://github.com/EagleoutIce/satex-analyzer/commit/2c72a11)
- `feat` **Docs search.** The search button, `/` or Ctrl+K finds text in every page and marks the found words. [`99e5dd2`](https://github.com/EagleoutIce/satex-analyzer/commit/99e5dd2)
- `docs` **How SaTeX works.** The wiki page opens with seven core ideas and steps through a run, as do the examples, and one page draws the inferred types. [`e309716`](https://github.com/EagleoutIce/satex-analyzer/commit/e309716) [`bac1af69`](https://github.com/EagleoutIce/satex-analyzer/commit/bac1af69) [`69f9bea`](https://github.com/EagleoutIce/satex-analyzer/commit/69f9bea) [`f1f3df7`](https://github.com/EagleoutIce/satex-analyzer/commit/f1f3df7) [`ff526d1`](https://github.com/EagleoutIce/satex-analyzer/commit/ff526d1) [`cb15efc`](https://github.com/EagleoutIce/satex-analyzer/commit/cb15efc) [`99e5dd2`](https://github.com/EagleoutIce/satex-analyzer/commit/99e5dd2)
- `docs` **Short README.** The README holds the install, the main commands and links, and details moved to the wiki. [`f4b0e1d0`](https://github.com/EagleoutIce/satex-analyzer/commit/f4b0e1d0)
- `docs` **Pages checked.** Docs are checked for flags the program lacks and for paragraphs repeated on two pages. [`e66665b`](https://github.com/EagleoutIce/satex-analyzer/commit/e66665b) [`4fdbe42`](https://github.com/EagleoutIce/satex-analyzer/commit/4fdbe42) [`7c4fca3`](https://github.com/EagleoutIce/satex-analyzer/commit/7c4fca3)
- `feat` **Package options.** The page of a package shows its options, what each sets, implies and excludes, and which release brought it. Work in progress: what options do together can still be wrong. [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842)

### Security
- `fix` **Security fixes.** This release contains security fixes, so updating is recommended. [`88c5475`](https://github.com/EagleoutIce/satex-analyzer/commit/88c5475) [`95d3924`](https://github.com/EagleoutIce/satex-analyzer/commit/95d3924) [`3a68f89`](https://github.com/EagleoutIce/satex-analyzer/commit/3a68f89) [`dffbfdc`](https://github.com/EagleoutIce/satex-analyzer/commit/dffbfdc)
- `fix` **Project limits.** A project's `satex.yaml` and a document's `%\satex@configure` only lower a limit, unless you trust the folder (`satex compile --trust`). [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Linked folders.** A search below a project's `//` entry looks at `limits.search_entries` files and folders at most, links out of the project included. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Packed archives.** A `.tar.xz` stops at `archive.max_size` before it fills the memory, and `archive.max_files` counts folders too. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Damaged fonts.** A font whose tables map or list more than a font can hold is not read. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Damaged PDFs.** An included PDF is read in time that grows with its size, however its objects end or refer to each other. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)

## v0.2.10 (2026-12-17)

`satex compile` runs every index, glossary and bibliography tool, lists lint findings and fits any terminal, and the playground imports references by URL, title or GitHub repository. Against v0.2.9 a run takes 19% less CPU, and an edit builds 1.4× as fast as with latexmk.

### Playground

- `fix` **Typing and clicks.** Typing over a selection, clicks on math or new text, and typing beside `\qty` land right.
- `fix` **Page editors.** The table editor moves one cell per key, TikZ handles sit at their node and TikZpingus opens.
- `fix` **BibTeX by URL.** Imports from ACM, Nature and other script-blocking sites work.
- `fix` **Quiet prompts.** Style questions come at most once a visit, and "Never ask" means never.
- `fix` **Local files safe.** `satex gui` refuses chunked uploads, dangling links and deletes through a link.
- `feat` **Reference import.** A GitHub URL imports its `CITATION.cff`, and a typed title searches dblp, Crossref and GitHub.
- `feat` **Library search.** `/search/` finds installed commands, environments, keys and manual text, typos too.
- `feat` **Refactoring.** Refactor inlines or splits `\input` files, moves a selection to a new file and renames files.
- `feat` **Moving text.** Drag a PDF selection or an outline section to move its source, and Shift+arrows select.
- `feat` **Typeset drawings.** Typeset renders rotated, scaled, clipped and inline TikZ, `\rotatebox` and `\scalebox`.
- `feat` **Links and colors.** Alt+click edits a link's text, and a new color stays local or redefines a named one.
- `perf` **Big documents.** A keystroke in a 300-page document costs less than half as much.

### Command line

- `fix` **Build tools.** `satex compile` runs makeglossaries, nomencl, bib2gls and every imakeidx and multibib index.
- `fix` **Build errors.** A missing Biber, an unreadable `.bib` and a package no distribution ships are build errors.
- `fix` **Compile view.** The view fits any terminal, aligns its rows and points errors at TeX's column.
- `fix` **Robust builds.** Piped output, a moved main file, hung format builds and resumed `.fls` files break no build.
- `fix` **Crate install.** `satex gui` installed from crates.io ships its page files, so no checkout is needed.
- `feat` **Lints in compile.** `satex compile` lists the lint findings in your own files below TeX's messages.
- `feat` **Build files.** The files pane lists every file of the job, and the header shows the last build's time.
- `feat` **Cut-off builds.** A build stopped mid-pass is noticed by the next one, which remakes the files it was writing.
- `perf` **Faster rebuilds.** Index and bibliography tools start together, and a rebuild resumes near the edit, about 5× faster.

### Analysis and lints

- `fix` **False findings.** `tagpdf`, XeLaTeX font names and `Gr\"u{}\ss e` no longer give false findings or bad fixes.
- `fix` **Odd input files.** BOMs are ignored, and NUL bytes, empty main files and `\prop_bogus:Nn` are reported.
- `fix` **Hints.** A missing image no longer hides a bad key, and "Load X" appears only when X defines the name.
- `feat` **Bookmark text.** A PDF bookmark that drops math or `\\` gets a `\texorpdfstring` fix.

### Editors

- `fix` **Jumps and links.** Ctrl+click works in `latex.ltx`, on web addresses and after a jump to another file.
- `fix` **Option hovers.** Options declared as keys, such as hyperref's `colorlinks`, show where they are declared.
- `fix` **No lost edits.** `satex gui` never saves over a file another program changed on disk.
- `fix` **Edits in place.** New table rows go below the header rule, and colouring adds no `color` beside xcolor.
- `feat` **Option docs.** Package options and keys show their manual text, e.g. graphicx, KOMA, TikZpingus, fancyqr.

## v0.2.9 (2026-12-16)

The playground gets a tags layer and a tagging example, and builds tagged PDFs and ConTeXt documents in the browser. Lints on tagged documents give fewer false findings and report every picture without alt text.

### Playground

- `fix` **Browser builds.** Compile in the browser builds tagged PDFs, also with downloads off, and ConTeXt with MkII.
- `fix` **Build errors.** A failed build's message no longer covers menus, and one click allows downloads.
- `feat` **Tags layer.** View draws each tag on the page, figures without alt text in red, shown in `tagging.tex`.

### Lints

- `fix` **Tagged documents.** No false missing `\end{document}`, paragraph text stays known and runs are much shorter.
- `fix` **Alt text.** The playground reports every tagged picture without it.

### Site and docs

- `fix` **Site fixes.** Benchmark percentages compare the same documents, and phones show the version.

## v0.2.8 (2026-12-16)

The playground typesets edits live in a movable PDF with locate-in-PDF and auto-compile, and `satex lint --watch` shows findings while a run goes on. `satex compile` opens a full-screen build view and rebuilds from the edited chapter, and project settings can no longer decide what runs.

### Playground

- `fix` **Typing in the PDF.** Clicks and selections land right, and the PDF keeps its place, zoom and look while you type.
- `fix` **Widget input.** Length fields take every TeX unit, and the table dialog reads `\tabularnewline` and `w{c}{3cm}`.
- `fix` **TikZ editing.** Arrow tips, turned nodes, bend points and line handles show where they belong.
- `fix` **Completion.** Completion prefers the begun name, and `\input{` offers the project's files.
- `fix` **Projects.** `satex gui` roots a project at the thesis, opens more of it and keeps its layout.
- `feat` **Live typesetting.** Edits typeset live in a PDF left of the editor or in its own tab.
- `feat` **Locate in PDF.** Alt+click in the editor scrolls the PDF to that place and marks it.
- `feat` **Auto-compile.** Auto-compile is on by default, and `playground.shortcuts` binds keys to actions.
- `feat` **Crop and bend.** Crop an image and bend a TikZ line on the page.
- `feat` **Tags and text.** The Tags view shows a PDF's structure tree, and Typeset shows text only some paths set.
- `feat` **Project search.** Go to a file and search the project.

### Lints

- `fix` **Run fixes.** Cached packages keep their findings, LuaTeX lints without `luatex` on `PATH` and kernel builds end.
- `fix` **Rule fixes.** `bare-reference`, `low-contrast-color` and `malformed-url` give fewer false findings.
- `fix` **Labels and language.** Labels in margin and column notes are found, and a later document language is seen.
- `fix` **Package offers.** An undefined name offers every installed package that defines it, and `--fix` adds it once.
- `feat` **Lint watch.** `satex lint --watch` lints again on every change, with live findings and one progress bar.
- `feat` **New rules.** Rules report stale tagging test phases, needless `\long\def`s and broken URLs and DOIs.
- `feat` **Package clones.** `satex clones` finds code copied between TeX packages.
- `feat` **ACM descriptions.** acmart's `\Description` becomes alternative text.

### Compile

- `fix` **Builds in `satex gui`.** The PDF shows at once, also from its own output folder, and never sticks at "compiling".
- `fix` **Same PDF.** A build on the preamble's format gives the PDF LaTeX gives, and parallel builds no longer collide.
- `fix` **Breakable boxes.** Breakable `tcolorbox`es no longer stall the analysis.
- `fix` **Sound reuse.** Reruns reuse caches and resumed states only where they hold, and reruns end that did not.
- `feat` **Build view.** `satex compile` shows a full-screen build view, and `--watch` rebuilds on each change.
- `feat` **Memoized pictures.** `compile.memoize` is applied to TikZ pictures.
- `perf` **Chapter rebuilds.** An edit in one chapter rebuilds from that chapter on, and reruns resume far more often.
- `perf` **Smaller checkpoints.** Checkpoints are 4 to 8 times faster to write and 60% smaller.

### Analysis

- `fix` `TL ≥ 2022` **Own paragraph ends.** A redefined `\par` runs where a box ends a paragraph.
- `fix` **Loops and values.** Loops end where TeX ends them, infinite shrinkage is reported and paragraphs keep a known size.
- `fix` **LuaTeX values.** LuaTeX kerns, font parameters and `tex.*` values are set.
- `fix` **File names.** `\input{notes}` reads an extensionless `notes`, and a space in a file name no longer breaks a run.
- `perf` **Faster runs.** Lint rules on running text take an eighth of their time, common commands 3 to 9% less.
- `perf` **Replays.** Paragraphs, lists and alignments replay their effects, and caches are shared across documents.

### Command line

- `fix` **Clear messages.** Missing TeX, a too small memory limit and a missing file are named in plain sentences.
- `fix` **Settings checks.** A wrong-typed `satex.yaml` setting or a misspelled `lint_off` rule is named and dropped alone.
- `fix` **Compact format.** `--format compact` prints one whole line per finding.
- `fix` **Dependency files.** `lint --fix` reads `DEPENDS.txt` with a byte order mark and adds dependencies in order.

### Security and projects

- `fix` **Project settings.** A project's `satex.yaml` no longer decides what runs or where satex writes.
- `fix` **Safe text.** Document text cannot act as live content or terminal control, and local servers serve only their page.
- `feat` **Security rules.** The new rules `foreign-read` and `runnable-write` report risky file access.

## v0.2.7 (2026-11-25)

A follow-up release that adds incremental `satex compile DOCUMENT` builds and fixes the Linux ARM binary.

### CLI

- `fix` **ARM binary.** The Linux ARM binary builds again.
- `feat` **Incremental builds.** `satex compile DOCUMENT` and `--incremental`.

## v0.2.6 (2026-11-25)

Typing in the playground PDF gains forest tree editing, math fonts, shared menus and new-document templates, and `satex compile` returns with the PDF first. New rules check `.bib` entries against BibTeX and biber, and `satex updates` reports newer releases of loaded packages.

### Playground

- `fix` **Typing in the PDF.** Typed text keeps its style, spacing and centring, and the page no longer blinks or blanks.
- `fix` **Clicks and menus.** Right clicks always open the menu, a click only places the caret and menus open at once.
- `fix` **Long documents.** Documents of 700+ pages no longer run out of memory and land without stalls.
- `fix` **Widget writes.** Widgets load packages in the root preamble, join library lists and keep indents and nested cells.
- `fix` **Completion.** `\end{` offers open environments, keys with spaces complete and the list hides little page text.
- `feat` **Forest trees.** Forest nodes get floating actions, edge clicks, arrows between nodes and per-level styles.
- `feat` **Fonts.** The font widget and Font menu offer the installed math fonts and alphabets, each with a sample.
- `feat` **Shared menus.** Insert, Format, Color, Font and Size menus match on the page and in the editor, Ctrl+M sets math.
- `feat` **Typing extras.** A typed `\ref` or `\cite` shows its number, TikZ pictures redraw and Ctrl+arrows jump words.
- `feat` **Rows and columns.** Rows and columns change from the PDF, and `tblr` and `longtblr` open the table widget. [`23e17a3`](https://github.com/EagleoutIce/satex-analyzer/commit/23e17a3)
- `feat` **New documents.** Templates and a New document dialog, and the examples compile without a download.
- `feat` **Ignore buttons.** Every finding offers "Ignore here" and "Ignore rule", and its quick fix in the PDF.
- `feat` **Theorem manager.** The theorem manager lists every instance, and reference completion browses all labels.
- `perf` **Faster edits.** Findings show twice as fast, and a typed word is analyzed in its paragraph only.

### Editors

- `fix` **Fresh findings.** Editors read open `.bib` files, rerun on disk changes and keep findings in step with edits.
- `fix` **Server lifecycle.** The server exits with its editor, and a VS Code restart no longer fails on `satex/query`.
- `fix` **TikZ previews.** Previews draw with TeX Live 2019's dvisvgm and are kept per installation.
- `fix` **Completion shapes.** Completions show a command's whole shape, `\caption` included.

### Compile

- `fix` `TL 2019` **Older latexmk.** `satex compile` runs on TeX Live 2019's latexmk.
- `fix` **Builds end whole.** A replaced build ends whole, and browser compile finds packages after downloads were off.
- `feat` **Memoize externs.** `satex compile` extracts memoize's externs, and the analysis reads memoized pictures.
- `perf` **PDF first.** `satex compile` returns with the PDF, runs no draft pass and analyzes only unexplained messages.
- `perf` **Warm builds.** `compile.warm` is on by default on Linux.

### CLI

- `fix` **Chapter files.** `satex -f chapter.tex` reads a chapter through its root, and `--set` works on either side.
- `fix` **Slice and explain.** `satex slice` embeds each local file once, and `satex explain` finds kernel declarations.
- `feat` **Package updates.** `satex updates` says which loaded packages have a newer release, and what changed in it.

### Analysis

- `fix` `TL 2019` **TeX Live 2019.** Class caches, repeated options, `\{` and Biber dates work on TeX Live 2019.
- `fix` `TL ≤ 2022` **Repeated packages.** Older kernels report a repeated `\usepackage` and its option clash.
- `fix` **Cache soundness.** Package caches report what a cold run reports and never replay another date or job.
- `fix` **Hangs and aborts.** Joined texts, cut recursion, deep `\numexpr` and long assignments no longer hang or abort.
- `fix` **TeX errors.** Missing braces after `^` or `\sqrt`, endless recursion and unclosed arguments are TeX's errors.
- `fix` **False errors.** ACM papers, siunitx `S` columns and self-referring labels no longer give false errors.
- `fix` **LuaTeX.** LuaTeX finds fonts by name, and forked paths keep separate Lua states.
- `fix` **Unknown values.** Unknown names, digits and arithmetic keep every possible value.
- `feat` **Limits.** `limits.seconds` defaults to 600, and `limits.nesting` bounds how deeply steps nest.
- `perf` **Faster analysis.** Big documents take up to a quarter fewer instructions, and findings after an edit a third of the time.
- `perf` **Shared caches.** Nested packages replay whole, and `project.frozen` shares package caches between projects.

### Lints

- `fix` `TL ≤ 2020` **Quantity fix.** The hand-set quantity fix writes `\SI` where the installed siunitx is version 2.
- `fix` **Tagging lints.** `graphic-without-alt` and the tagging rules ask the tagging code whether it tags.
- `fix` **Fewer false findings.** `fontenc`, project packages and partial runs no longer get unused or primitive findings.
- `feat` **Bibliography rules.** Six rules check `.bib` entries against BibTeX and biber, and one notes unread fields.
- `feat` **Spelled-out macros.** New info `spelled-out-macro` (S070).

### Build and infrastructure

- `feat` **Container image.** `ghcr.io/eagleoutice/satex` runs satex in Docker.
- `feat` **Compile benchmarks.** Benchmarks compare `satex compile` with latexmk and plain engine runs.

## v0.2.5 (2026-11-20)

`satex compile --system satex` builds incrementally and skips unchanged builds, and the playground gains Type mode in the PDF and Typeset views, a refactor menu and circuit and tree widgets. New accessibility rules check color contrast and color blindness, and quick fixes cover package and TeX errors.

### Compile

- `feat` **Build system.** `satex compile` picks the build system, and the CLI finds settings from any directory.
- `perf` **Incremental builds.** `satex compile --system satex` builds incrementally and skips builds nothing affects.
- `perf` **Playground PDF.** A warm engine serves each build, and pages that read no edit are kept.
- `perf` **Smaller caches.** Package caches shrink, datatool-base by 56% and scrbook by 38%, and report their state.

### Lints

- `fix` **False findings.** Ending recursion, read definitions, table cells and ACM bibliographies get no false findings.
- `fix` **Package files.** Package and class files get no document-only findings and are read like loaded ones.
- `fix` **Early findings.** No early "File not found" for an installed `\input`, and no findings from runs stopped early.
- `feat` **Quick fixes.** Package, reference, citation and TeX errors get quick fixes.
- `feat` **Color rules.** `low-contrast-color` checks WCAG contrast, and `indistinct-colors` checks color-blind confusion.
- `feat` **Tagging lints.** Tagging rules and an accessibility manager check PDF accessibility.
- `feat` **Early rules.** Text-only rules, such as `misspelled-magic-comment`, report before the run.
- `feat` **Rule metadata.** `satex lint --explain` and `--rules` show each rule's `since`, and package knowledge is switchable.
- `feat` **Overfull preflight.** Three rules report pdfTeX's overfull boxes by the same amount.

### Playground

- `fix` **Focus and menus.** Menus, dialogs and the rename box return the focus to the editor.
- `fix` **Undo.** Ctrl+Z works on page edits, and each file keeps its undo history.
- `fix` **Crash recovery.** A crashed analyzer restarts by itself with the open files and text.
- `fix` **Table widget.** Rules end at the table's edge, columns fit their widest cell and fields stay put.
- `feat` **Type mode.** Type in the PDF and Typeset views, also in generated text and table cells.
- `feat` **Refactor menu.** The menu wraps figures, converts math and tables, and extracts commands.
- `feat` **New widgets.** A circuit widget edits `circuitikz`, and the tree widget edits feature models.
- `feat` **Page tab.** The Page tab sets numbering, headings, color, columns and binding.
- `feat` **PDF layers.** PDF and Typeset layers show math, macros and origin kinds.
- `feat` **Definition timeline.** Each definition is a dot on one line, the one in force filled, undone ones dashed.
- `perf` **Quick editing.** Edit to findings is 55% faster on a small hyperref document and 32% on the thesis example.

### CLI and VS Code

- `fix` **Checked input.** `--format`, query arguments and lint filters are checked, and CSV and Markdown carry columns.
- `fix` **Run verdict.** The verdict names where the run gave up, and pages only some paths ship read `maybe`.
- `perf` **Parallel requests.** VS Code requests no longer queue, and dialogs answer during a run.

### Analysis

- `fix` **Fewer false errors.** Guesses in unknown text, joined property lists and splits give no certain errors.
- `fix` **TeX errors.** Every TeX error is reported, an undefined name in `\edef` and a stray `#` included.
- `fix` **No stalls.** Runs no longer stall, and loops over unknown text end.
- `fix` **Control characters.** `^^@` is invalid, and `^^L` and the other control characters are active.
- `feat` **More manuals.** Hovers show manuals for TikZ, pgf, primitives and more packages.
- `perf` **Cold runs.** The kernel cache loads into one name table, a 32% shorter format phase.
- `perf` **Faster steps.** Checkpoints take 6% less memory, and l3fp over an aux position takes 98% less time.

### Site and docs

- `feat` **Landing page.** A typing animation shows Type mode and becomes the live editor on click.

## v0.2.4 (2026-11-15)

Four new lints for references and sentences, and faster analysis in hot paths.

### Lints

- `feat` **New lints.** Four new lints for references and sentences. [#44](https://github.com/EagleoutIce/satex-analyzer/pull/44)

### Site and docs

- `feat` **Showcase links.** Each entry on the front page has an anchor, such as `#shot-table`. [#44](https://github.com/EagleoutIce/satex-analyzer/pull/44)

### Build and infrastructure

- `perf` **Benchmark results.** The benchmark page shows the 0.2.3 release. [`bcf2cf4`](https://github.com/EagleoutIce/satex-analyzer/commit/bcf2cf4)

### Analysis

- `perf` **Faster analysis.** Fewer copies and lookups in hot paths. [#44](https://github.com/EagleoutIce/satex-analyzer/pull/44)

## v0.2.3 (2026-11-13)

VS Code starts in devcontainers and WSL and the Windows package is published again. Trace steps show the text set so far.

### Playground

- `fix` **Definition history.** Its dialog opened empty in the playground and in VS Code. [`0ddb302`](https://github.com/EagleoutIce/satex-analyzer/commit/0ddb302)
- `feat` **Trace text.** Trace steps show the text set so far. [`b92d718`](https://github.com/EagleoutIce/satex-analyzer/commit/b92d718)

### VS Code

- `fix` **Server start.** The server starts in devcontainers and WSL, and the next binary is tried if one cannot run. [`786e1e0`](https://github.com/EagleoutIce/satex-analyzer/commit/786e1e0) [`3f34cf0`](https://github.com/EagleoutIce/satex-analyzer/commit/3f34cf0)
- `fix` **Windows package.** The Windows package is published again. [`802cbdf`](https://github.com/EagleoutIce/satex-analyzer/commit/802cbdf)

### Site and docs

- `docs` **Fair benchmarks.** Charts and deltas count only documents that every compared release analyzed to the end. [`899a58b`](https://github.com/EagleoutIce/satex-analyzer/commit/899a58b)

## v0.2.2 (2026-11-12)

A fix release against a VS Code restart loop and a stack overflow on Windows.

### VS Code

- `fix` **Restart loop.** No restart loop when memory runs out. [`28cfe0d`](https://github.com/EagleoutIce/satex-analyzer/commit/28cfe0d)

### Build and infrastructure

- `fix` **Windows stack.** No stack overflow on Windows. [`9029e53`](https://github.com/EagleoutIce/satex-analyzer/commit/9029e53)
- `fix` **Site version.** The site shows the new version after a release. [`e6b2357`](https://github.com/EagleoutIce/satex-analyzer/commit/e6b2357)

### Site and docs

- `docs` **Clearer front page.** The rotating claims are full sentences. [`d8cb335`](https://github.com/EagleoutIce/satex-analyzer/commit/d8cb335)

## v0.2.1 (2026-11-12)

Long documents reach their end, with exact and faster joins, loops and pgfmath and no false errors from `longtable`, siunitx or colors. pdfTeX runs in the web playground, and the entry managers gain search, filters and every use.

### Analysis

- `fix` **Reaching the end.** Long documents reach their end, with no false missing `\end{document}` after scans or cuts.
- `fix` **Lost text.** Unknown colors and macros called through unknown names no longer swallow the code after them.
- `fix` **False errors.** `longtable`, `\newif`, `\int_case:nn`, `\pgfprocessround` and siunitx `\qty` give no false errors. [`da70671`](https://github.com/EagleoutIce/satex-analyzer/commit/da70671)
- `fix` **Exact values.** l3fp, pgfmath on random numbers and typed numbers give TeX's values. [`4536f7f`](https://github.com/EagleoutIce/satex-analyzer/commit/4536f7f) [`cde8a60`](https://github.com/EagleoutIce/satex-analyzer/commit/cde8a60) [`4084ec7`](https://github.com/EagleoutIce/satex-analyzer/commit/4084ec7)
- `fix` **Joins and scans.** No false loops after a joined `\fi`, and float lists keep their names. [`0da79ed`](https://github.com/EagleoutIce/satex-analyzer/commit/0da79ed) [`71c673d`](https://github.com/EagleoutIce/satex-analyzer/commit/71c673d) [`29bd2bb`](https://github.com/EagleoutIce/satex-analyzer/commit/29bd2bb) [`93e8242`](https://github.com/EagleoutIce/satex-analyzer/commit/93e8242) [`9336d57`](https://github.com/EagleoutIce/satex-analyzer/commit/9336d57) [`601f0a7`](https://github.com/EagleoutIce/satex-analyzer/commit/601f0a7)
- `fix` **Crash and fallback.** No crash when every branch is ruled out, and the report names a fallback to an earlier run. [`bf50fd5`](https://github.com/EagleoutIce/satex-analyzer/commit/bf50fd5) [`57a6b6b`](https://github.com/EagleoutIce/satex-analyzer/commit/57a6b6b)
- `fix` **Box sizes.** `\raise`, `\lower`, `\ ` and `\unhbox` in math keep box sizes right.
- `feat` **Unread documents.** It reports named files the analysis never read.
- `perf` **Faster joins.** Joins no longer take half a run, many labels run 3× faster and pgfplotstable never stalls.

### Lints

- `fix` **BibTeX names.** `{{GCC Development Team}}` and `Alexander {von Rhein}` are split as BibTeX splits them.
- `fix` **Fewer findings.** Month constants, created macros, TikZ code and name commands get no false findings. [`5d61ec1`](https://github.com/EagleoutIce/satex-analyzer/commit/5d61ec1) [`1cdd3cc`](https://github.com/EagleoutIce/satex-analyzer/commit/1cdd3cc)
- `feat` **Rule details.** `already-defined` names the earlier definition, and `package-successor` suggests newer packages.

### Editors and playground

- `fix` **Server restart.** The VS Code server restarts after the client gave up on it, and findings no longer flicker. [`096dc93`](https://github.com/EagleoutIce/satex-analyzer/commit/096dc93)
- `fix` **Playground fixes.** The header menu fits, go to definition works after downloads and `\begin` completion keeps arguments. [`28837d2`](https://github.com/EagleoutIce/satex-analyzer/commit/28837d2) [`b55e95f`](https://github.com/EagleoutIce/satex-analyzer/commit/b55e95f) [`0ba4807`](https://github.com/EagleoutIce/satex-analyzer/commit/0ba4807) [`03ad504`](https://github.com/EagleoutIce/satex-analyzer/commit/03ad504)
- `feat` **Browser compile.** pdfTeX runs in the web playground.
- `feat` **Entry managers.** Bibliography, glossary and index managers share one layout with search, filters and every use.
- `feat` **Draw pad and hovers.** The draw pad resizes, and hovers list downloaded packages. [`190bf16`](https://github.com/EagleoutIce/satex-analyzer/commit/190bf16) [`149d779`](https://github.com/EagleoutIce/satex-analyzer/commit/149d779) [`ef9b92c`](https://github.com/EagleoutIce/satex-analyzer/commit/ef9b92c)
- `perf` **Shared caches.** Packages loaded at `\begin{document}` were rebuilt for every example. [`1fbd322`](https://github.com/EagleoutIce/satex-analyzer/commit/1fbd322)

### CLI

- `fix` **Calm progress.** Progress bars no longer flicker, and root documents are found more reliably.

### Site and docs

- `fix` **Site deployment.** The site builds and deploys again, and the benchmark page shows totals per release. [`9322ee0`](https://github.com/EagleoutIce/satex-analyzer/commit/9322ee0) [`5e39b65`](https://github.com/EagleoutIce/satex-analyzer/commit/5e39b65) [`4c5e651`](https://github.com/EagleoutIce/satex-analyzer/commit/4c5e651) [`d2c8c13`](https://github.com/EagleoutIce/satex-analyzer/commit/d2c8c13) [`6702be3`](https://github.com/EagleoutIce/satex-analyzer/commit/6702be3) [`7ab2503`](https://github.com/EagleoutIce/satex-analyzer/commit/7ab2503) [`37a5812`](https://github.com/EagleoutIce/satex-analyzer/commit/37a5812)

## v0.2.0 (2026-11-07)

Usable on real documents: faster and more precise analysis, the playground and `satex gui`, editor widgets, VS Code and IntelliJ plugins, and latexmk builds.

### Playground

- `fix` **Playground start.** The playground no longer hangs at start, and everything reruns after a package download. [`5a702f4`](https://github.com/EagleoutIce/satex-analyzer/commit/5a702f4) [`82d7c20`](https://github.com/EagleoutIce/satex-analyzer/commit/82d7c20) [`c0ff841`](https://github.com/EagleoutIce/satex-analyzer/commit/c0ff841) [`5e722f1`](https://github.com/EagleoutIce/satex-analyzer/commit/5e722f1) [`6ee8c88`](https://github.com/EagleoutIce/satex-analyzer/commit/6ee8c88) [`d1aa312`](https://github.com/EagleoutIce/satex-analyzer/commit/d1aa312)
- `fix` **`satex gui` runs.** `satex gui` survives a closed terminal, analyzes the open file first and no longer freezes. [`bf8c194`](https://github.com/EagleoutIce/satex-analyzer/commit/bf8c194) [`ff00464`](https://github.com/EagleoutIce/satex-analyzer/commit/ff00464)
- `fix` **Display fixes.** Uncertain text, loading widgets, the trace stepper and the phone toolbar display right. [`1403031`](https://github.com/EagleoutIce/satex-analyzer/commit/1403031) [`55f7986`](https://github.com/EagleoutIce/satex-analyzer/commit/55f7986) [`0a45669`](https://github.com/EagleoutIce/satex-analyzer/commit/0a45669) [`11edabd`](https://github.com/EagleoutIce/satex-analyzer/commit/11edabd) [`f832d13`](https://github.com/EagleoutIce/satex-analyzer/commit/f832d13) [`88f8f79`](https://github.com/EagleoutIce/satex-analyzer/commit/88f8f79)
- `feat` **Local playground.** `satex gui` runs the playground on your own files, without uploading them. [`73f101b`](https://github.com/EagleoutIce/satex-analyzer/commit/73f101b)
- `feat` **Trace stepper.** Step through a macro's expansion. [`50058c3`](https://github.com/EagleoutIce/satex-analyzer/commit/50058c3) [`cdc1835`](https://github.com/EagleoutIce/satex-analyzer/commit/cdc1835) [`30955ff`](https://github.com/EagleoutIce/satex-analyzer/commit/30955ff)
- `feat` **Draw page.** Find a symbol by drawing it. [`cbbaf15`](https://github.com/EagleoutIce/satex-analyzer/commit/cbbaf15) [`85fb7ec`](https://github.com/EagleoutIce/satex-analyzer/commit/85fb7ec) [`618019b`](https://github.com/EagleoutIce/satex-analyzer/commit/618019b)
- `feat` **Package library.** The first download is 95% smaller and has the most used packages. [`dbfec82`](https://github.com/EagleoutIce/satex-analyzer/commit/dbfec82) [`ae5e2f0`](https://github.com/EagleoutIce/satex-analyzer/commit/ae5e2f0) [`67750d8`](https://github.com/EagleoutIce/satex-analyzer/commit/67750d8) [`6528842`](https://github.com/EagleoutIce/satex-analyzer/commit/6528842) [`d38a268`](https://github.com/EagleoutIce/satex-analyzer/commit/d38a268)
- `feat` **Settings and outline.** Settings, outline, cache dialog, timings and a typeset view. [`ef94a13`](https://github.com/EagleoutIce/satex-analyzer/commit/ef94a13) [`e65d145`](https://github.com/EagleoutIce/satex-analyzer/commit/e65d145) [`2ae687e`](https://github.com/EagleoutIce/satex-analyzer/commit/2ae687e)
- `perf` **All cores.** Builds use every core that memory allows. [`f587917`](https://github.com/EagleoutIce/satex-analyzer/commit/f587917) [`29042c5`](https://github.com/EagleoutIce/satex-analyzer/commit/29042c5)

### Editor plugins and widgets

- `fix` **Hovers.** Hovers start with the signature and name the right package, or where they looked. [`eeeb418`](https://github.com/EagleoutIce/satex-analyzer/commit/eeeb418) [`4c2984d`](https://github.com/EagleoutIce/satex-analyzer/commit/4c2984d) [`9aa8577`](https://github.com/EagleoutIce/satex-analyzer/commit/9aa8577)
- `fix` **Drawing widget.** TikZ arrows keep their dashes and touch their nodes, and paper sizes are known without geometry. [`3fad770`](https://github.com/EagleoutIce/satex-analyzer/commit/3fad770) [`10431bc`](https://github.com/EagleoutIce/satex-analyzer/commit/10431bc) [`06e4a47`](https://github.com/EagleoutIce/satex-analyzer/commit/06e4a47)
- `fix` **Free requests.** Requests no longer wait for a run, and code lenses and widget marks update after each run. [`fc5dda3`](https://github.com/EagleoutIce/satex-analyzer/commit/fc5dda3) [`30b2124`](https://github.com/EagleoutIce/satex-analyzer/commit/30b2124) [`40ae0c9`](https://github.com/EagleoutIce/satex-analyzer/commit/40ae0c9) [`7518997`](https://github.com/EagleoutIce/satex-analyzer/commit/7518997) [`4431378`](https://github.com/EagleoutIce/satex-analyzer/commit/4431378) [`c48fea9`](https://github.com/EagleoutIce/satex-analyzer/commit/c48fea9) [`ff01740`](https://github.com/EagleoutIce/satex-analyzer/commit/ff01740)
- `fix` **Kept edits.** Dialogs keep every edit and undo in one step, and colors complete only in color arguments. [`91b5239`](https://github.com/EagleoutIce/satex-analyzer/commit/91b5239) [`c6a80ef`](https://github.com/EagleoutIce/satex-analyzer/commit/c6a80ef) [`5e6ecba`](https://github.com/EagleoutIce/satex-analyzer/commit/5e6ecba) [`59e9afa`](https://github.com/EagleoutIce/satex-analyzer/commit/59e9afa) [`d05aa00`](https://github.com/EagleoutIce/satex-analyzer/commit/d05aa00)
- `feat` **Widgets.** Table, image, page layout, color and TikZ widgets change only what you edited. [`3c2a595`](https://github.com/EagleoutIce/satex-analyzer/commit/3c2a595) [`d07e6b7`](https://github.com/EagleoutIce/satex-analyzer/commit/d07e6b7) [`bcadebc`](https://github.com/EagleoutIce/satex-analyzer/commit/bcadebc) [`b74130c`](https://github.com/EagleoutIce/satex-analyzer/commit/b74130c) [`2a79cfa`](https://github.com/EagleoutIce/satex-analyzer/commit/2a79cfa) [`5e87296`](https://github.com/EagleoutIce/satex-analyzer/commit/5e87296) [`990c691`](https://github.com/EagleoutIce/satex-analyzer/commit/990c691) [`d3c4880`](https://github.com/EagleoutIce/satex-analyzer/commit/d3c4880) [`c5be515`](https://github.com/EagleoutIce/satex-analyzer/commit/c5be515) [`decf572`](https://github.com/EagleoutIce/satex-analyzer/commit/decf572) [`4e60fbf`](https://github.com/EagleoutIce/satex-analyzer/commit/4e60fbf) [`7319b01`](https://github.com/EagleoutIce/satex-analyzer/commit/7319b01) [`e1b165a`](https://github.com/EagleoutIce/satex-analyzer/commit/e1b165a) [`cf4243a`](https://github.com/EagleoutIce/satex-analyzer/commit/cf4243a)
- `feat` **Managers.** Managers for bibliographies, glossaries, index terms and theorems, and a definition history. [`eb65d13`](https://github.com/EagleoutIce/satex-analyzer/commit/eb65d13) [`b29128f`](https://github.com/EagleoutIce/satex-analyzer/commit/b29128f) [`e22a899`](https://github.com/EagleoutIce/satex-analyzer/commit/e22a899)
- `feat` **Type plugins.** Each editor feature is a plugin triggered by what the analysis finds, with keys and page layers. [`75d96fd`](https://github.com/EagleoutIce/satex-analyzer/commit/75d96fd) [`d16d209`](https://github.com/EagleoutIce/satex-analyzer/commit/d16d209) [`71cbd9f`](https://github.com/EagleoutIce/satex-analyzer/commit/71cbd9f)
- `feat` **Hovers and go to.** Hovers cover forest, beamer and biblatex, and completions preview TikZ and link documentation. [`0c4d45a`](https://github.com/EagleoutIce/satex-analyzer/commit/0c4d45a) [`c923274`](https://github.com/EagleoutIce/satex-analyzer/commit/c923274) [`6eecfa0`](https://github.com/EagleoutIce/satex-analyzer/commit/6eecfa0) [`4fbd4cd`](https://github.com/EagleoutIce/satex-analyzer/commit/4fbd4cd) [`760b810`](https://github.com/EagleoutIce/satex-analyzer/commit/760b810) [`a5f832c`](https://github.com/EagleoutIce/satex-analyzer/commit/a5f832c)

### VS Code and other editors

- `feat` **VS Code.** The extension gets every widget, the library and settings, and `cargo vscode` installs it. [`40174d7`](https://github.com/EagleoutIce/satex-analyzer/commit/40174d7) [`20c6d00`](https://github.com/EagleoutIce/satex-analyzer/commit/20c6d00) [`da25261`](https://github.com/EagleoutIce/satex-analyzer/commit/da25261) [`640f1e5`](https://github.com/EagleoutIce/satex-analyzer/commit/640f1e5)
- `feat` **IntelliJ plugin.** Based on LSP4IJ. [`05dfeee`](https://github.com/EagleoutIce/satex-analyzer/commit/05dfeee)

### Lints

- `fix` **Fewer false positives.** Uncertain findings are notes, and `\cite`, labels and colors are reported where LaTeX warns. [`be400e6`](https://github.com/EagleoutIce/satex-analyzer/commit/be400e6) [`cd0354b`](https://github.com/EagleoutIce/satex-analyzer/commit/cd0354b) [`0909180`](https://github.com/EagleoutIce/satex-analyzer/commit/0909180) [`bedf0ef`](https://github.com/EagleoutIce/satex-analyzer/commit/bedf0ef) [`cde9439`](https://github.com/EagleoutIce/satex-analyzer/commit/cde9439) [`86359a0`](https://github.com/EagleoutIce/satex-analyzer/commit/86359a0) [`90f5393`](https://github.com/EagleoutIce/satex-analyzer/commit/90f5393) [`aead4e8`](https://github.com/EagleoutIce/satex-analyzer/commit/aead4e8) [`3d5d4b7`](https://github.com/EagleoutIce/satex-analyzer/commit/3d5d4b7) [`e548a61`](https://github.com/EagleoutIce/satex-analyzer/commit/e548a61) [`8bf8a22`](https://github.com/EagleoutIce/satex-analyzer/commit/8bf8a22)
- `fix` **Better fixes.** A missing image suggests `\graphicspath`, and typed references become `\cref`. [`5cca876`](https://github.com/EagleoutIce/satex-analyzer/commit/5cca876) [`442ee8e`](https://github.com/EagleoutIce/satex-analyzer/commit/442ee8e) [`1a1da0b`](https://github.com/EagleoutIce/satex-analyzer/commit/1a1da0b)
- `feat` **New rules.** Rules for clones, `et al.`, biblatex migration and table typography, with stable numbers. [`b28c7c1`](https://github.com/EagleoutIce/satex-analyzer/commit/b28c7c1) [`f60be55`](https://github.com/EagleoutIce/satex-analyzer/commit/f60be55) [`45ceb45`](https://github.com/EagleoutIce/satex-analyzer/commit/45ceb45) [`572442f`](https://github.com/EagleoutIce/satex-analyzer/commit/572442f) [`abde87a`](https://github.com/EagleoutIce/satex-analyzer/commit/abde87a) [`3617ffa`](https://github.com/EagleoutIce/satex-analyzer/commit/3617ffa) [`261a0e7`](https://github.com/EagleoutIce/satex-analyzer/commit/261a0e7) [`f3ac51b`](https://github.com/EagleoutIce/satex-analyzer/commit/f3ac51b) [`960d8c0`](https://github.com/EagleoutIce/satex-analyzer/commit/960d8c0)

### Analysis

- `fix` **Precision.** Numbers, joins, scans and page breaks are more precise, see [the domains](doc/wiki/domains.md). [`e6255b9`](https://github.com/EagleoutIce/satex-analyzer/commit/e6255b9) [`52f1c7a`](https://github.com/EagleoutIce/satex-analyzer/commit/52f1c7a) [`5352e4f`](https://github.com/EagleoutIce/satex-analyzer/commit/5352e4f) [`a796fe0`](https://github.com/EagleoutIce/satex-analyzer/commit/a796fe0) [`f827f03`](https://github.com/EagleoutIce/satex-analyzer/commit/f827f03) [`f47ac1b`](https://github.com/EagleoutIce/satex-analyzer/commit/f47ac1b) [`3495a7d`](https://github.com/EagleoutIce/satex-analyzer/commit/3495a7d) [`0e47ccb`](https://github.com/EagleoutIce/satex-analyzer/commit/0e47ccb) [`a6a7830`](https://github.com/EagleoutIce/satex-analyzer/commit/a6a7830) [`d9e4316`](https://github.com/EagleoutIce/satex-analyzer/commit/d9e4316) [`490a0f5`](https://github.com/EagleoutIce/satex-analyzer/commit/490a0f5) [`5b62065`](https://github.com/EagleoutIce/satex-analyzer/commit/5b62065) [`b3abcbc`](https://github.com/EagleoutIce/satex-analyzer/commit/b3abcbc) [`7e5acb5`](https://github.com/EagleoutIce/satex-analyzer/commit/7e5acb5) [`0d4c944`](https://github.com/EagleoutIce/satex-analyzer/commit/0d4c944) [`f49169a`](https://github.com/EagleoutIce/satex-analyzer/commit/f49169a) [`5703f45`](https://github.com/EagleoutIce/satex-analyzer/commit/5703f45) [`15e2c6b`](https://github.com/EagleoutIce/satex-analyzer/commit/15e2c6b)
- `fix` **Soundness.** Loops end, certain errors are certain, and groups and output routines restore their state. [`d4b6fa3`](https://github.com/EagleoutIce/satex-analyzer/commit/d4b6fa3) [`af60255`](https://github.com/EagleoutIce/satex-analyzer/commit/af60255) [`1adff24`](https://github.com/EagleoutIce/satex-analyzer/commit/1adff24) [`6b50406`](https://github.com/EagleoutIce/satex-analyzer/commit/6b50406) [`8ff098e`](https://github.com/EagleoutIce/satex-analyzer/commit/8ff098e) [`0d387ac`](https://github.com/EagleoutIce/satex-analyzer/commit/0d387ac) [`5712ab7`](https://github.com/EagleoutIce/satex-analyzer/commit/5712ab7) [`59d1ae1`](https://github.com/EagleoutIce/satex-analyzer/commit/59d1ae1) [`cf04851`](https://github.com/EagleoutIce/satex-analyzer/commit/cf04851) [`e5d53f0`](https://github.com/EagleoutIce/satex-analyzer/commit/e5d53f0) [`04b0533`](https://github.com/EagleoutIce/satex-analyzer/commit/04b0533) [`9327f51`](https://github.com/EagleoutIce/satex-analyzer/commit/9327f51) [`199ef55`](https://github.com/EagleoutIce/satex-analyzer/commit/199ef55)
- `fix` **Typesetting.** Alignments, math styles, hyphenation, `[h]` captions and notecolumn are closer to TeX. [`e38b36f`](https://github.com/EagleoutIce/satex-analyzer/commit/e38b36f) [`484f4d6`](https://github.com/EagleoutIce/satex-analyzer/commit/484f4d6) [`884f40f`](https://github.com/EagleoutIce/satex-analyzer/commit/884f40f) [`3b8ae10`](https://github.com/EagleoutIce/satex-analyzer/commit/3b8ae10) [`4331fe3`](https://github.com/EagleoutIce/satex-analyzer/commit/4331fe3) [`27d3cf4`](https://github.com/EagleoutIce/satex-analyzer/commit/27d3cf4) [`c510435`](https://github.com/EagleoutIce/satex-analyzer/commit/c510435) [`a3be187`](https://github.com/EagleoutIce/satex-analyzer/commit/a3be187) [`7eda937`](https://github.com/EagleoutIce/satex-analyzer/commit/7eda937)
- `fix` **Missing packages.** A missing package no longer ends the analysis, and magic comments can select plain TeX. [`bc78fff`](https://github.com/EagleoutIce/satex-analyzer/commit/bc78fff) [`18d31c8`](https://github.com/EagleoutIce/satex-analyzer/commit/18d31c8) [`ed98f45`](https://github.com/EagleoutIce/satex-analyzer/commit/ed98f45) [`53c3d56`](https://github.com/EagleoutIce/satex-analyzer/commit/53c3d56)
- `fix` **Caches.** Cache replays are complete, keys are portable and need no file locks or every class option. [`54bfbc2`](https://github.com/EagleoutIce/satex-analyzer/commit/54bfbc2) [`7ea0631`](https://github.com/EagleoutIce/satex-analyzer/commit/7ea0631) [`fbc7634`](https://github.com/EagleoutIce/satex-analyzer/commit/fbc7634) [`b65d1b1`](https://github.com/EagleoutIce/satex-analyzer/commit/b65d1b1) [`c85d25f`](https://github.com/EagleoutIce/satex-analyzer/commit/c85d25f) [`a686f08`](https://github.com/EagleoutIce/satex-analyzer/commit/a686f08) [`4973535`](https://github.com/EagleoutIce/satex-analyzer/commit/4973535) [`a8c7530`](https://github.com/EagleoutIce/satex-analyzer/commit/a8c7530) [`a0d9fc8`](https://github.com/EagleoutIce/satex-analyzer/commit/a0d9fc8) [`e1220cb`](https://github.com/EagleoutIce/satex-analyzer/commit/e1220cb) [`7c6fe9c`](https://github.com/EagleoutIce/satex-analyzer/commit/7c6fe9c)
- `fix` **Builds.** Written files reach the next run, limits stop cleanly and `build.lua` runs sandboxed. [`94760be`](https://github.com/EagleoutIce/satex-analyzer/commit/94760be) [`9875e23`](https://github.com/EagleoutIce/satex-analyzer/commit/9875e23) [`06d6afe`](https://github.com/EagleoutIce/satex-analyzer/commit/06d6afe) [`49d686e`](https://github.com/EagleoutIce/satex-analyzer/commit/49d686e) [`5832594`](https://github.com/EagleoutIce/satex-analyzer/commit/5832594) [`e8362b4`](https://github.com/EagleoutIce/satex-analyzer/commit/e8362b4) [`71a431b`](https://github.com/EagleoutIce/satex-analyzer/commit/71a431b) [`26fa2db`](https://github.com/EagleoutIce/satex-analyzer/commit/26fa2db) [`29ae6e3`](https://github.com/EagleoutIce/satex-analyzer/commit/29ae6e3) [`4354840`](https://github.com/EagleoutIce/satex-analyzer/commit/4354840) [`ce581f1`](https://github.com/EagleoutIce/satex-analyzer/commit/ce581f1)
- `feat` **Colors and limits.** [Colors](doc/wiki/domains.md#colors) are tracked, memory is limited per run and unjoined paths are explained. [`aed0ae1`](https://github.com/EagleoutIce/satex-analyzer/commit/aed0ae1) [`6fde68e`](https://github.com/EagleoutIce/satex-analyzer/commit/6fde68e) [`303f218`](https://github.com/EagleoutIce/satex-analyzer/commit/303f218)
- `feat` **Build order.** Builds follow latexmk, with output directories and resumed reruns. [`816fdad`](https://github.com/EagleoutIce/satex-analyzer/commit/816fdad) [`a101964`](https://github.com/EagleoutIce/satex-analyzer/commit/a101964)
- `perf` **Cached documents.** Unchanged documents come straight from the cache. [`d2dbb95`](https://github.com/EagleoutIce/satex-analyzer/commit/d2dbb95) [`8e378c3`](https://github.com/EagleoutIce/satex-analyzer/commit/8e378c3) [`46842cf`](https://github.com/EagleoutIce/satex-analyzer/commit/46842cf)

### CLI

- `feat` **Compile command.** `satex compile` builds with latexmk and explains the log, with progress and shell completions. [`28e9bc1`](https://github.com/EagleoutIce/satex-analyzer/commit/28e9bc1) [`ddee2ce`](https://github.com/EagleoutIce/satex-analyzer/commit/ddee2ce) [`f0699ca`](https://github.com/EagleoutIce/satex-analyzer/commit/f0699ca)

### Site and docs

- `fix` **Site fixes.** The site deploys again, every in-page link works and the semantics pages match tex.web. [`8028fda`](https://github.com/EagleoutIce/satex-analyzer/commit/8028fda) [`2e43003`](https://github.com/EagleoutIce/satex-analyzer/commit/2e43003) [`566fb52`](https://github.com/EagleoutIce/satex-analyzer/commit/566fb52) [`74777e5`](https://github.com/EagleoutIce/satex-analyzer/commit/74777e5) [`6d534b2`](https://github.com/EagleoutIce/satex-analyzer/commit/6d534b2) [`23e02be`](https://github.com/EagleoutIce/satex-analyzer/commit/23e02be) [`2be133d`](https://github.com/EagleoutIce/satex-analyzer/commit/2be133d) [`8757fc4`](https://github.com/EagleoutIce/satex-analyzer/commit/8757fc4)
- `feat` **Front page.** A rotating showcase, a live example and a widget carousel, more of it on the first screen. [`22939fd`](https://github.com/EagleoutIce/satex-analyzer/commit/22939fd) [`b711b33`](https://github.com/EagleoutIce/satex-analyzer/commit/b711b33) [`e553530`](https://github.com/EagleoutIce/satex-analyzer/commit/e553530) [`884dcba`](https://github.com/EagleoutIce/satex-analyzer/commit/884dcba) [`0de0584`](https://github.com/EagleoutIce/satex-analyzer/commit/0de0584) [`e6a0098`](https://github.com/EagleoutIce/satex-analyzer/commit/e6a0098) [`9128f0d`](https://github.com/EagleoutIce/satex-analyzer/commit/9128f0d) [`d2d6c19`](https://github.com/EagleoutIce/satex-analyzer/commit/d2d6c19) [`d820715`](https://github.com/EagleoutIce/satex-analyzer/commit/d820715) [`ad58d41`](https://github.com/EagleoutIce/satex-analyzer/commit/ad58d41) [`c149ca2`](https://github.com/EagleoutIce/satex-analyzer/commit/c149ca2) [`2f8a357`](https://github.com/EagleoutIce/satex-analyzer/commit/2f8a357) [`fd50308`](https://github.com/EagleoutIce/satex-analyzer/commit/fd50308) [`3e8a887`](https://github.com/EagleoutIce/satex-analyzer/commit/3e8a887) [`641737d`](https://github.com/EagleoutIce/satex-analyzer/commit/641737d) [`45ba047`](https://github.com/EagleoutIce/satex-analyzer/commit/45ba047) [`1c31cb6`](https://github.com/EagleoutIce/satex-analyzer/commit/1c31cb6) [`b95ee96`](https://github.com/EagleoutIce/satex-analyzer/commit/b95ee96) [`d190837`](https://github.com/EagleoutIce/satex-analyzer/commit/d190837) [`6867c3d`](https://github.com/EagleoutIce/satex-analyzer/commit/6867c3d)
- `feat` **Hover cards.** Control sequences on the pages have hover cards, and command output is highlighted. [`3b86d4b`](https://github.com/EagleoutIce/satex-analyzer/commit/3b86d4b) [`b0d090f`](https://github.com/EagleoutIce/satex-analyzer/commit/b0d090f)
- `docs` **Wiki pages.** New pages explain the type lattice, precision and why TeX is hard, and this changelog is online. [`5083317`](https://github.com/EagleoutIce/satex-analyzer/commit/5083317) [`3a04299`](https://github.com/EagleoutIce/satex-analyzer/commit/3a04299) [`85e15a6`](https://github.com/EagleoutIce/satex-analyzer/commit/85e15a6) [`4e72dd7`](https://github.com/EagleoutIce/satex-analyzer/commit/4e72dd7)

### Build and infrastructure

- `build` **CI.** Shards reuse one build, Pages are built from `main`, and a page compares the releases. [`03858a7`](https://github.com/EagleoutIce/satex-analyzer/commit/03858a7) [`61992f1`](https://github.com/EagleoutIce/satex-analyzer/commit/61992f1) [`31d41cf`](https://github.com/EagleoutIce/satex-analyzer/commit/31d41cf) [`b8031fc`](https://github.com/EagleoutIce/satex-analyzer/commit/b8031fc) [`ff16822`](https://github.com/EagleoutIce/satex-analyzer/commit/ff16822) [`7397e7c`](https://github.com/EagleoutIce/satex-analyzer/commit/7397e7c) [`9a9de54`](https://github.com/EagleoutIce/satex-analyzer/commit/9a9de54) [`8bfbc07`](https://github.com/EagleoutIce/satex-analyzer/commit/8bfbc07)

## v0.1.0 (2026-09-25)

First public version: the abstract interpreter for (La)TeX with lints, a language server, a CLI for Windows, macOS and Linux, and the wiki. [`5af9583`](https://github.com/EagleoutIce/satex-analyzer/commit/5af9583) [`5570f80`](https://github.com/EagleoutIce/satex-analyzer/commit/5570f80)
