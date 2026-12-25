# Changelog

Every entry has a badge: `feat` a feature, `fix` a bug fix, `perf` speed, `docs` documentation.
An entry that matters only on some TeX Live versions has a second badge naming them, such as `TL 2019` or `TL ≤ 2022`.

## Unreleased

A GitHub Action, the real docstrip for `.dtx` sources, version checks against TeX Live 2019 to 2026 and hand-drawn figures and formulas in the playground are the biggest additions. Crashes on inputs such as `l3doc.dtx` are gone, a failed `satex compile` exits 1, `satex trace -i` steps through a run, and many false findings, missed errors and slow spots are fixed.

### Playground

- `fix` **Text symbols.** `$` in `\lstinline`, and every other symbol of a text font that LaTeX names a character for, shows in the playground instead of `�`.
- `perf` **First visit.** The page brings each example's finished run along, so the first findings are final without a run, and the first edit goes on from there.
- `perf` **Reopening.** The language server keeps the files of a document's last build, so opening it again takes one run instead of the two or three that settle `.aux` and `.toc`.
- `fix` **Early warnings.** Findings shown while a run reads on no longer ask for `\Cref` before the label they are about is read.
- `fix` **A new list item previews as its own row.** Text typed after an `\item` no longer lands on the item before it, and the next item's words are no longer pulled up.
- `fix` **Node text that outgrows its box** keeps the box and the connector visible in the preview.
- `fix` **A table row typed in the source** no longer shows as written over the page before its build, and the column chips stay on the table.
- `fix` **Slides stay on their step.** Following the cursor no longer jumps to the first overlay step when the shown step already has the word.
- `feat` **Compatibility checks.** The playground checks a package against older TeX Live releases, shown with a new example package.sty.
- `feat` **Fewer examples.** Five small examples are gone, and thesis.tex now shows the repeated-figure finding.
- `fix` **Typed keys are kept while a click is being read.** Keys typed after a click on a PDF page, before the analysis has read that line, now wait for the caret. Before, they went to the page: the space bar scrolled it away and the text was lost.
- `fix` **No doubled text when a build lands.** The new page replaces the old one at once instead of fading over it.
- `fix` **Typing in a TikZ node leaves the other nodes in place** while the picture is not yet drawn again.
- `fix` A page scrolled to and typed on before its first draw is drawn at once, not held blank.
- `feat` **Christmas penguins.** From December 1 to January 6 tikzpingus penguins sit on the landing page and in the empty problems list.
- `fix` **Caret stops.** Arrow keys in the PDF and Typeset views enter empty braces, formulas, cells and items, and the caret shows which side of a brace it is on.
- `fix` **Time limit.** Lint rules share the run's `limits.seconds` instead of starting it again.
- `fix` **Typing preview.** Text typed in the PDF breaks and aligns as TeX sets that paragraph, captions included, and Typeset shows `p` columns at their width.
- `fix` **Typing echo.** Text typed in the Typeset view shows once, and the caret keeps its place after a macro's text and when a build lands.
- `fix` **Draw a figure.** A picture inserted before its package is fetched loads that package alone, and the figure editor opens.
- `fix` **Display formulas.** A formula typed in the PDF stays centred on its row and no longer jumps when the build lands.
- `fix` **Offered names.** Enter, Tab and a click take the name a completion list shows while the list is still being asked for again.
- `fix` **Insert dialogs.** The figure, table and drawing editors open after an insert even while its package is still fetched.
- `fix` **Lost answers.** An analyzer or TeX worker that stops or stays silent ends every request it owes with an error on the page.
- `fix` **Two servers.** A second playground server on one site folder serves at once instead of waiting for the first one's TeX warm-up.
- `feat` **Draw a figure.** Insert > Pictures > Draw a figure and the Figure button of the Draw dialog open the figure editor with the pen. [`f04ebea`](https://github.com/EagleoutIce/satex-analyzer/commit/f04ebea)
- `fix` **No kernel builds.** A run in the browser never builds a kernel its bundle lacks and goes on with that kernel's commands unknown.
- `fix` **Typing in the PDF.** Keys, paste, clicks and slide titles work in the PDF, which updates at least once a second. [`4760676`](https://github.com/EagleoutIce/satex-analyzer/commit/4760676) [`b78fbfd`](https://github.com/EagleoutIce/satex-analyzer/commit/b78fbfd) [`6733e99`](https://github.com/EagleoutIce/satex-analyzer/commit/6733e99) [`5baaa9c`](https://github.com/EagleoutIce/satex-analyzer/commit/5baaa9c) [`5373884`](https://github.com/EagleoutIce/satex-analyzer/commit/5373884) [`ae7a1fa`](https://github.com/EagleoutIce/satex-analyzer/commit/ae7a1fa) [`baf2c5d`](https://github.com/EagleoutIce/satex-analyzer/commit/baf2c5d)
- `fix` **Dialog edits.** Dialogs keep their edits on Escape and write umlauts, emoji, margins and small values back intact. [`5373884`](https://github.com/EagleoutIce/satex-analyzer/commit/5373884) [`bf56b81`](https://github.com/EagleoutIce/satex-analyzer/commit/bf56b81) [`d09cfdb`](https://github.com/EagleoutIce/satex-analyzer/commit/d09cfdb) [`12cb702`](https://github.com/EagleoutIce/satex-analyzer/commit/12cb702) [`7e31e1f`](https://github.com/EagleoutIce/satex-analyzer/commit/7e31e1f) [`d716bd4`](https://github.com/EagleoutIce/satex-analyzer/commit/d716bd4) [`48aeebe`](https://github.com/EagleoutIce/satex-analyzer/commit/48aeebe) [`d119833`](https://github.com/EagleoutIce/satex-analyzer/commit/d119833) [`fb8f922`](https://github.com/EagleoutIce/satex-analyzer/commit/fb8f922)
- `fix` **Menus and focus.** Dialogs, the file tree and tabs keep the focus, and the frame and console menus list real entries. [`0520132`](https://github.com/EagleoutIce/satex-analyzer/commit/0520132) [`57baa4f`](https://github.com/EagleoutIce/satex-analyzer/commit/57baa4f) [`d119833`](https://github.com/EagleoutIce/satex-analyzer/commit/d119833) [`581260d`](https://github.com/EagleoutIce/satex-analyzer/commit/581260d)
- `fix` **Writing commands.** Menus write plain TeX in plain TeX files, load their packages and escape `_ & % # < > |`. [`fb81022`](https://github.com/EagleoutIce/satex-analyzer/commit/fb81022)
- `fix` **Files and builds.** Drafts and uploads survive a reload, renames are followed and builds can be stopped. [`f057246`](https://github.com/EagleoutIce/satex-analyzer/commit/f057246) [`b78fbfd`](https://github.com/EagleoutIce/satex-analyzer/commit/b78fbfd) [`58d7e08`](https://github.com/EagleoutIce/satex-analyzer/commit/58d7e08) [`2393998`](https://github.com/EagleoutIce/satex-analyzer/commit/2393998)
- `fix` **Insert and unwrap.** Insert stays before `\end{document}`, Unwrap keeps subfigures and Cancel undoes a fresh insert. [`8d4c702`](https://github.com/EagleoutIce/satex-analyzer/commit/8d4c702) [`9e514bc`](https://github.com/EagleoutIce/satex-analyzer/commit/9e514bc) [`581260d`](https://github.com/EagleoutIce/satex-analyzer/commit/581260d)
- `fix` **TikZ editor.** New nodes get unused names, drags in turned scopes land right and tiny grids no longer freeze. [`84326d2`](https://github.com/EagleoutIce/satex-analyzer/commit/84326d2) [`8877c66`](https://github.com/EagleoutIce/satex-analyzer/commit/8877c66) [`5764e4e`](https://github.com/EagleoutIce/satex-analyzer/commit/5764e4e) [`ad81c50`](https://github.com/EagleoutIce/satex-analyzer/commit/ad81c50) [`8eac167`](https://github.com/EagleoutIce/satex-analyzer/commit/8eac167)
- `fix` **Outline and Typeset.** Typeset shows `\colorbox` and `\ss`, and outline headings keep `\&` and `\%`. [`57baa4f`](https://github.com/EagleoutIce/satex-analyzer/commit/57baa4f) [`7db3e1c`](https://github.com/EagleoutIce/satex-analyzer/commit/7db3e1c) [`9618b0b`](https://github.com/EagleoutIce/satex-analyzer/commit/9618b0b) [`d009bc5`](https://github.com/EagleoutIce/satex-analyzer/commit/d009bc5) [`7828986`](https://github.com/EagleoutIce/satex-analyzer/commit/7828986)
- `feat` **Document information.** One dialog edits title, author, date, PDF metadata and language. [`e2de6f8`](https://github.com/EagleoutIce/satex-analyzer/commit/e2de6f8) [`8e61244`](https://github.com/EagleoutIce/satex-analyzer/commit/8e61244)
- `fix` **Drawn symbols.** A drawn `+`, `=` or `<` ranks like LaTeX's commands again, and drawn symbols come first 81 % of the time instead of 77 %.
- `feat` **Drawing by hand.** The TikZ Draw tool (D) turns strokes into shapes, and ∑ (F) reads a whole drawn formula. [`51aa7a1`](https://github.com/EagleoutIce/satex-analyzer/commit/51aa7a1)
- `perf` **Browser speed.** A tab takes half the memory, and the Files diff and Typeset are 20 and 70 times faster. [`f057246`](https://github.com/EagleoutIce/satex-analyzer/commit/f057246) [`8a495d6`](https://github.com/EagleoutIce/satex-analyzer/commit/8a495d6) [`c589705`](https://github.com/EagleoutIce/satex-analyzer/commit/c589705) [`d25eeb6`](https://github.com/EagleoutIce/satex-analyzer/commit/d25eeb6)
- `fix` **Packages land whole.** A run waits until every package the project needs has arrived, so forest without tikz no longer ends the analyzer. [`ba0b067`](https://github.com/EagleoutIce/satex-analyzer/commit/ba0b067)
- `fix` **Browser crash.** Hashing no longer overflows the 32-bit address of a browser tab, and a font missing from the bundle is unknown and no error. [`418e03f`](https://github.com/EagleoutIce/satex-analyzer/commit/418e03f) [`d2ade3a`](https://github.com/EagleoutIce/satex-analyzer/commit/d2ade3a)
- `fix` **Nested runs.** A run inside another run in the browser counts stack use from the outermost run. [`f3c1839`](https://github.com/EagleoutIce/satex-analyzer/commit/f3c1839)
- `fix` **Editor widgets.** The forest node toolbar covers no other node, and the colour dialog keeps the spec as typed. [`3fbfea9`](https://github.com/EagleoutIce/satex-analyzer/commit/3fbfea9) [`8c6cab7`](https://github.com/EagleoutIce/satex-analyzer/commit/8c6cab7)
- `fix` **Close buttons.** Dialogs close with a clear ×, and step films say where a macro is used again. [`f7013fc`](https://github.com/EagleoutIce/satex-analyzer/commit/f7013fc)
- `fix` **Typeset clicks.** A click on a heading finds the heading word, a click on text a macro sets twice goes to the call's argument, and a value known only by its range explains itself.
- `fix` **Panel keys.** F6 moves between the editor and the panel tabs, and Tab in the Type view keeps later keys in order.
- `fix` **Completion list.** Every row has one icon cell and the last row is no longer cut.
- `fix` **PDF bar.** The build status and the views menu no longer repeat each other, and the page field shows the page number.
- `fix` **Names index.** The names page has the site header, its true name and a line when nothing matches.

### Command line

- `fix` **Cache preparation.** `cache.index.common` is empty by default, so only what runs measured or you name is prepared first.
- `fix` **Empty traces.** `satex trace` says why it shows no step, keeps a step's number under `--lines` and applies `--filter` to `--format compact`.
- `fix` **Compile errors.** An error points at the cause `satex lint` names, and a refused build writes no file.
- `fix` **Fewer warnings.** A format dump or engine probe stopped from outside is tried again without a warning.
- `fix` **Messages.** A misspelled option names the nearest one, and `new --from` calls a folder a folder.
- `fix` **TeX primitives.** A file ending inside a nested scan, `\relax` before a file name, `\noexpand` in a dimension, `\letterspacefont` names, leaders without glue and `\valign` modes are read as the engines read them.
- `fix` **Unicode letters.** Under XeLaTeX and LuaLaTeX a command name takes the letters the kernel does, so `\définir` is one name and `\LaTeX–` ends at the dash.
- `fix` **Refused assignments.** Mixed glue units, `\advance` on a `\chardef`, an overflow of a glue product and a number that may be out of range are reported as TeX reports them.
- `perf` **Package trials.** A trial run that looks for the package of an undefined command is kept for all documents, so such a lint is up to 8 times faster.
- `fix` **Nested engines.** A XeTeX run inside a pdfTeX lint no longer shifts the columns of later findings.
- `fix` **Findings after umlauts.** Findings and fixes on a line with non-ASCII letters quote and change the right text under pdfTeX.
- `fix` **Search paths.** A stored run is no longer resumed under another `TEXINPUTS`.
- `fix` **Fix runs.** `satex lint --fix` ends like any lint, with the verdict and exit code of the fixed document, and writes nothing where a file is read-only.
- `fix` **Streams.** `/dev/stdin`, `<(…)` and named pipes work like `-f -`, and arguments that are no UTF-8 no longer crash.
- `fix` **Query arguments.** A query names the argument or request field it does not take instead of passing over it, and `scope` takes `--at preamble`, `document` and `after:PKG` in requests too.
- `fix` **No command.** `satex -f main.tex` alone is a usage error that names `satex lint`.
- `fix` **Config files.** A file given with `--config` is read like a `satex.yaml`, with warnings for what does not fit.
- `fix` **Stale format.** `satex compile` dumps the preamble anew after an edit below a comment that names `\begin{document}`.
- `fix` **Dump point.** A comment that names `\dump` no longer ends a `%&` preamble.
- `fix` **Font table.** A font loaded on one branch only no longer hides the fonts loaded before it.
- `fix` **Vspace rows.** A `\vspace` at the start of a table row no longer leaves its cell open and breaks the rows after it.
- `fix` **Doc indexes.** The index a `doc` run reads back follows gind.ist, so entries with `=`, `!` and `>` no longer make garbage.
- `fix` **Piped input.** `\input |"cmd"` reads unknown text up to `\everyeof`, so expl3 shell calls such as stex's no longer fail.
- `fix` **XeTeX character classes.** The token lists of `\XeTeXinterchartoks` run between characters, as xeCJK needs.
- `feat` **AMSTeX documents.** `\input amstex` and `% !TeX program = amstex` read amstex.tex and amsppt.sty, and `satex compile` runs `amstex`.
- `fix` **Unknown font.** A current font satex cannot tell after a conditional no longer reads as no font or the one before.
- `fix` **Unplaced packages.** The enumitem fix is withheld when its `\usepackage` has no place to go.
- `fix` **Config faults.** A bad `profiles` block, `depp.rules` pattern or `internal` pattern is reported.
- `fix` **Picture externs.** `satex compile` leaves pictures naming a label to TeX, so `\cref` numbers stay current.
- `feat` **Package archives.** `satex lint pkg.zip` and `-f` take a folder, `.zip`, `.tar.gz`, `.xz` or `.bz2` of a package and analyze its sources, documentation and `.ins` products.
- `fix` **Diffs on Windows.** `satex lint --diff` names a file below the working directory as `a/x.tex`, as git does.
- `fix` **Library keys.** A pgf key such as `as node` no longer counts as a macro, so tikz stays the package of `\node`.
- `feat` **GitHub Action.** An action runs `satex lint` in CI, annotates the pull request and saves its caches only when they changed. [`cc2175c`](https://github.com/EagleoutIce/satex-analyzer/commit/cc2175c)
- `feat` **Errors fail lint.** `satex lint` exits 1 only on errors by default, and `lints.fail-on` sets the level. [`cb1879c`](https://github.com/EagleoutIce/satex-analyzer/commit/cb1879c)
- `feat` **Docstrip runs.** `.ins` and `.dtx` files run the real docstrip, so products and their lines match what TeX Live installs. [`3cf6a71`](https://github.com/EagleoutIce/satex-analyzer/commit/3cf6a71)
- `feat` **Package footprints.** SaTeX records what each package read and wrote while it loaded, and names a package's definitions from it. [`51f74c2`](https://github.com/EagleoutIce/satex-analyzer/commit/51f74c2)
- `fix` **Exit codes.** A sweep over 300 TeX Live files found no crash, and every command ends with a defined exit code. [`41f9e0d`](https://github.com/EagleoutIce/satex-analyzer/commit/41f9e0d)
- `fix` **What stopped.** A cut run names the limit that stopped it, in the text and in `--stats` JSON. [`ba66ed5`](https://github.com/EagleoutIce/satex-analyzer/commit/ba66ed5)
- `fix` **Tool findings.** BibTeX and biber findings stand at the line the tool names, with the citation as a related place. [`92d57bc`](https://github.com/EagleoutIce/satex-analyzer/commit/92d57bc)
- `fix` **Bibliographies.** One malformed entry no longer hides every undefined citation. [`95cf2bd`](https://github.com/EagleoutIce/satex-analyzer/commit/95cf2bd)
- `fix` **References.** References resolve on every path of the run, and a missing label is never silently dropped. [`cdb1a6c`](https://github.com/EagleoutIce/satex-analyzer/commit/cdb1a6c)
- `fix` **Eaten spaces.** A space a scan swallowed after a number or name is no longer reported as missing. [`11eb52d`](https://github.com/EagleoutIce/satex-analyzer/commit/11eb52d)
- `fix` **Symbol text.** Symbols read as the characters the run's encodings give them, OMS included. [`4ba8dfb`](https://github.com/EagleoutIce/satex-analyzer/commit/4ba8dfb) [`8b87ea6`](https://github.com/EagleoutIce/satex-analyzer/commit/8b87ea6) [`9646e60`](https://github.com/EagleoutIce/satex-analyzer/commit/9646e60)
- `perf` **Lint phase.** Lint results are cached with the run, and `--stats` is served from the stored run. [`85bd7ef`](https://github.com/EagleoutIce/satex-analyzer/commit/85bd7ef) [`e58f532`](https://github.com/EagleoutIce/satex-analyzer/commit/e58f532)
- `perf` **xcolor.** `\multicolumn` keeps column widths known, so `xcolor.dtx` runs about 35 times faster. [`3729904`](https://github.com/EagleoutIce/satex-analyzer/commit/3729904)
- `perf` **Cached names.** Typed names are stored with the caches, which saves their rebuild per probe. [`0fd1549`](https://github.com/EagleoutIce/satex-analyzer/commit/0fd1549)
- `feat` **Every package key.** `satex query keys` (was `pgfkeys`, which still works) lists keyval, kvoptions, xkeyval and l3keys keys too, with their choices, defaults, value rules and declaring line. [`90ddc2c`](https://github.com/EagleoutIce/satex-analyzer/commit/90ddc2c)
- `fix` **Package options.** `controls` lists the options a package passes on or reads through kvoptions or l3keys, and finds a switch by any spelling. [`90ddc2c`](https://github.com/EagleoutIce/satex-analyzer/commit/90ddc2c) [`90ddc2c`](https://github.com/EagleoutIce/satex-analyzer/commit/90ddc2c)
- `feat` **Fewer commands.** `summary`, `scope`, `explain`, `controls`, `tokens`, `updates` and `clones` are `satex query` names, and the old commands stay hidden for one release. [`3159a2c`](https://github.com/EagleoutIce/satex-analyzer/commit/3159a2c)
- `fix` **Option defaults.** `controls` marks the options a package's `\ExecuteOptions` runs as `(default)`.
- `fix` **Setter keys.** `options` lists the keys of `\KOMAoptions`, beamer's `frame`, `\chemsetup` and other setters that dispatch through a scratch macro.
- `feat` **Key handlers.** `keys` names the target of `.store in`, `.forward to`, `.link` and `.search also`, and the initial value of l3keys and keyval keys.
- `fix` **Key options.** `controls` lists options of l3keys modules named unlike their package and no xkeyval keys outside the file's family, and marks `key=value` options as given.
- `feat` **Feature models.** `satex query feature-model` lists a package's options and keys and what each implies, overrides or excludes, also as UVL or DOT.
- `perf` **Sandbox budgets.** Probe and key runs count the work of joining paths as steps, so hyperref's feature model is about 40 times faster (603 s to 13 s).
- `feat` **Option groups.** `feature-model` groups the options that write one name, marks the ones `\ExecuteOptions` runs and keys that only work at load, and names the code under the switch an option sets.
- `fix` **Later options.** `controls` lists the package options a later `\KOMAoptions` or another setter changes.
- `fix` **pgfopts options.** `controls` offers the keys a pgfopts package takes as options.
- `fix` **Void options.** A kvoptions void option shows no `\KVO@VOID@` default, and `.style n args` keys show as `style args`.
- `fix` **Numbered file names.** `\input{part-\the\count0}` with an unknown number reaches the end of the document instead of stopping at the step limit of its line.
- `fix` **Math italic correction.** `\/` in math is a kern of 0, so a URL with a hyphen keeps its size known and an acmart title page forks 20 times less.
- `fix` **Engine banner.** `\pdftexbanner` is the installed pdfTeX's, so hyperxmp's PDF producer no longer forks every acmart document.
- `fix` **Numbered names.** A `\csname` over many unknown digits is one of the names around them, which ends runs that went past `limits.seconds` and reaches every name a definition through it may define. `limits.name_spellings` sets the bound.
- `fix` **Parity tests.** `\ifodd` on a register with an unknown value analyzes both arms instead of deciding by the register's number.
- `fix` **Crashes.** `l3doc.dtx`, cached `\title` changes and three more cases no longer crash the analyzer. [`f18063c`](https://github.com/EagleoutIce/satex-analyzer/commit/f18063c) [`cb8e82c`](https://github.com/EagleoutIce/satex-analyzer/commit/cb8e82c) [`fab7f1b`](https://github.com/EagleoutIce/satex-analyzer/commit/fab7f1b) [`04b1607`](https://github.com/EagleoutIce/satex-analyzer/commit/04b1607) [`96df164`](https://github.com/EagleoutIce/satex-analyzer/commit/96df164)
- `fix` **Failed builds.** `satex compile` exits 1 when pdflatex writes no PDF, and lists a missing package once. [`258c211`](https://github.com/EagleoutIce/satex-analyzer/commit/258c211) [`39e91b5`](https://github.com/EagleoutIce/satex-analyzer/commit/39e91b5) [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26) [`be5a85d`](https://github.com/EagleoutIce/satex-analyzer/commit/be5a85d)
- `fix` **Compile runs.** `satex compile` reruns tools after `.bib` edits, places BibTeX messages and leaves ConTeXt alone. [`36eada3`](https://github.com/EagleoutIce/satex-analyzer/commit/36eada3) [`1bdd38b`](https://github.com/EagleoutIce/satex-analyzer/commit/1bdd38b) [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26) [`412bdcf`](https://github.com/EagleoutIce/satex-analyzer/commit/412bdcf) [`39e91b5`](https://github.com/EagleoutIce/satex-analyzer/commit/39e91b5) [`514ba79`](https://github.com/EagleoutIce/satex-analyzer/commit/514ba79)
- `fix` **Run ends.** A run stops where TeX stops, such as at a missing `\input`, and a cut run says where. [`38fc8c5`](https://github.com/EagleoutIce/satex-analyzer/commit/38fc8c5) [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26) [`39e91b5`](https://github.com/EagleoutIce/satex-analyzer/commit/39e91b5) [`d99209f`](https://github.com/EagleoutIce/satex-analyzer/commit/d99209f) [`97d7903`](https://github.com/EagleoutIce/satex-analyzer/commit/97d7903) [`5bfff68`](https://github.com/EagleoutIce/satex-analyzer/commit/5bfff68)
- `fix` **Input and engine.** Stdin with NUL bytes or Latin-1 is read, and the `satex.yaml` engine beats `% !TEX program`. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26) [`df52c48`](https://github.com/EagleoutIce/satex-analyzer/commit/df52c48) [`5d8aff4`](https://github.com/EagleoutIce/satex-analyzer/commit/5d8aff4) [`1b2f3d1`](https://github.com/EagleoutIce/satex-analyzer/commit/1b2f3d1) [`cd46f41`](https://github.com/EagleoutIce/satex-analyzer/commit/cd46f41) [`00ce398`](https://github.com/EagleoutIce/satex-analyzer/commit/00ce398) [`5373884`](https://github.com/EagleoutIce/satex-analyzer/commit/5373884) [`ba444d3`](https://github.com/EagleoutIce/satex-analyzer/commit/ba444d3)
- `fix` **Cache safety.** Parallel runs no longer share a cache file, and caches never serve stale LuaLaTeX files. [`7618aa1`](https://github.com/EagleoutIce/satex-analyzer/commit/7618aa1) [`dd041b7`](https://github.com/EagleoutIce/satex-analyzer/commit/dd041b7) [`ffa1ee3`](https://github.com/EagleoutIce/satex-analyzer/commit/ffa1ee3)
- `fix` **Build file model.** The modelled `.bbl` follows biber and `crossref`, and LuaLaTeX sees `.bbl`, `.aux` and `.toc`. [`97ecde1`](https://github.com/EagleoutIce/satex-analyzer/commit/97ecde1) [`3a9d6f9`](https://github.com/EagleoutIce/satex-analyzer/commit/3a9d6f9)
- `fix` **Printed text.** `satex query typeset` and messages show `⟨?⟩`, value ranges, `ß` and roman labels right. [`bb9bf2e`](https://github.com/EagleoutIce/satex-analyzer/commit/bb9bf2e) [`97ecde1`](https://github.com/EagleoutIce/satex-analyzer/commit/97ecde1) [`4790c53`](https://github.com/EagleoutIce/satex-analyzer/commit/4790c53) [`1402cfb`](https://github.com/EagleoutIce/satex-analyzer/commit/1402cfb) [`125f9cb`](https://github.com/EagleoutIce/satex-analyzer/commit/125f9cb) [`1a0e896`](https://github.com/EagleoutIce/satex-analyzer/commit/1a0e896) [`5f7cc36`](https://github.com/EagleoutIce/satex-analyzer/commit/5f7cc36)
- `fix` **Tables and columns.** Tables, `multicols` and wrapfig lists give no false errors, and `multicols` is fast again. [`1402cfb`](https://github.com/EagleoutIce/satex-analyzer/commit/1402cfb) [`b82a467`](https://github.com/EagleoutIce/satex-analyzer/commit/b82a467) [`97d7903`](https://github.com/EagleoutIce/satex-analyzer/commit/97d7903) [`4790c53`](https://github.com/EagleoutIce/satex-analyzer/commit/4790c53) [`f704f74`](https://github.com/EagleoutIce/satex-analyzer/commit/f704f74) [`2cc427c`](https://github.com/EagleoutIce/satex-analyzer/commit/2cc427c)
- `fix` **References.** `\cref{a,b}` names each undefined key, and repeated, empty and unnumbered labels are reported. [`63cb761`](https://github.com/EagleoutIce/satex-analyzer/commit/63cb761) [`9bb3cbc`](https://github.com/EagleoutIce/satex-analyzer/commit/9bb3cbc) [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26) [`1506441`](https://github.com/EagleoutIce/satex-analyzer/commit/1506441) [`4f943ea`](https://github.com/EagleoutIce/satex-analyzer/commit/4f943ea) [`f704f74`](https://github.com/EagleoutIce/satex-analyzer/commit/f704f74)
- `fix` **False alarms.** Macro brackets, `'twas`, `et al`, `.bib` commas, `unicode-math` and `cmex8` give no false findings. [`dcd1896`](https://github.com/EagleoutIce/satex-analyzer/commit/dcd1896) [`f0ce5f2`](https://github.com/EagleoutIce/satex-analyzer/commit/f0ce5f2) [`4e5d9c8`](https://github.com/EagleoutIce/satex-analyzer/commit/4e5d9c8) [`22aa475`](https://github.com/EagleoutIce/satex-analyzer/commit/22aa475) [`42258c4`](https://github.com/EagleoutIce/satex-analyzer/commit/42258c4) [`c407621`](https://github.com/EagleoutIce/satex-analyzer/commit/c407621) [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26) [`4eee3f6`](https://github.com/EagleoutIce/satex-analyzer/commit/4eee3f6) [`3677607`](https://github.com/EagleoutIce/satex-analyzer/commit/3677607) [`ba444d3`](https://github.com/EagleoutIce/satex-analyzer/commit/ba444d3) [`3859abd`](https://github.com/EagleoutIce/satex-analyzer/commit/3859abd) [`4e83af6`](https://github.com/EagleoutIce/satex-analyzer/commit/4e83af6) [`47f1d86`](https://github.com/EagleoutIce/satex-analyzer/commit/47f1d86) [`99e5dd2`](https://github.com/EagleoutIce/satex-analyzer/commit/99e5dd2) [`1506441`](https://github.com/EagleoutIce/satex-analyzer/commit/1506441)
- `fix` **Missed errors.** Errors in frozen files, missing `\include` files, `\def 1` and a space-eating `"` are reported. [`63cb761`](https://github.com/EagleoutIce/satex-analyzer/commit/63cb761) [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26) [`4790c53`](https://github.com/EagleoutIce/satex-analyzer/commit/4790c53) [`5bfff68`](https://github.com/EagleoutIce/satex-analyzer/commit/5bfff68) [`ba444d3`](https://github.com/EagleoutIce/satex-analyzer/commit/ba444d3) [`9bb3cbc`](https://github.com/EagleoutIce/satex-analyzer/commit/9bb3cbc)
- `fix` **Mode errors.** Commands TeX refuses in the current mode, such as `\accent` in math, are errors.
- `fix` **Unknown file names.** `\input` of a name built from text the run does not know takes 117 times fewer steps instead of using up the step limit of its line.
- `fix` **Cairo pictures.** A PDF with a comment in its page object, as Inkscape and cairo write it, has a known size, so an acmart title page with a licence logo forks 44 times less and raises no false "Division by 0".
- `fix` **Math ligatures.** Letters of one family in a formula form their ligature as in TeX, so a URL or e-mail address with "fi" in an acmart paper has a known width and its title page forks 118 times less.
- `fix` **Display alignments.** `\halign` after anything else in a display is TeX's "Improper \halign inside $$'s".
- `fix` **Overfull with microtype.** `overfull-line` reports a word without a breakpoint that is wider than the line under microtype too, by at least the amount it names.
- `fix` **Error places.** A forgotten `$`, an unclosed `align` and errors in `\input` files show where they start, once. [`4790c53`](https://github.com/EagleoutIce/satex-analyzer/commit/4790c53) [`81a3410`](https://github.com/EagleoutIce/satex-analyzer/commit/81a3410) [`df52c48`](https://github.com/EagleoutIce/satex-analyzer/commit/df52c48) [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26)
- `fix` **Wrong values.** Global settings after a group, repeated macro calls and umlaut file names got wrong results. [`4790c53`](https://github.com/EagleoutIce/satex-analyzer/commit/4790c53) [`ced230f`](https://github.com/EagleoutIce/satex-analyzer/commit/ced230f) [`1506441`](https://github.com/EagleoutIce/satex-analyzer/commit/1506441)
- `fix` **Fixes and advice.** `--fix` orders overlapping fixes and writes `my\_value` and `~` only where they belong. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26) [`df91326`](https://github.com/EagleoutIce/satex-analyzer/commit/df91326) [`f0ce5f2`](https://github.com/EagleoutIce/satex-analyzer/commit/f0ce5f2) [`2b0bd18`](https://github.com/EagleoutIce/satex-analyzer/commit/2b0bd18) [`dd35af8`](https://github.com/EagleoutIce/satex-analyzer/commit/dd35af8) [`ce2b1fe`](https://github.com/EagleoutIce/satex-analyzer/commit/ce2b1fe) [`3859abd`](https://github.com/EagleoutIce/satex-analyzer/commit/3859abd)
- `fix` **Reports.** Every format lists findings in source order, and `satex explain` hides internal names. [`81a3410`](https://github.com/EagleoutIce/satex-analyzer/commit/81a3410) [`3b26176`](https://github.com/EagleoutIce/satex-analyzer/commit/3b26176) [`36eada3`](https://github.com/EagleoutIce/satex-analyzer/commit/36eada3) [`60f86d9`](https://github.com/EagleoutIce/satex-analyzer/commit/60f86d9) [`00ce398`](https://github.com/EagleoutIce/satex-analyzer/commit/00ce398) [`96df164`](https://github.com/EagleoutIce/satex-analyzer/commit/96df164) [`0eccfc8`](https://github.com/EagleoutIce/satex-analyzer/commit/0eccfc8) [`3fef7ca`](https://github.com/EagleoutIce/satex-analyzer/commit/3fef7ca) [`a0abf12`](https://github.com/EagleoutIce/satex-analyzer/commit/a0abf12) [`388c2cc`](https://github.com/EagleoutIce/satex-analyzer/commit/388c2cc) [`b9643b5`](https://github.com/EagleoutIce/satex-analyzer/commit/b9643b5) [`3859abd`](https://github.com/EagleoutIce/satex-analyzer/commit/3859abd)
- `fix` **Options and shells.** `--threads 0` uses all cores, `--set` typos get a suggestion and zsh completion honors `ZDOTDIR`. [`60f86d9`](https://github.com/EagleoutIce/satex-analyzer/commit/60f86d9)
- `feat` **TeX Live compat.** `texlive-compat` and `satex query compat` check a document and its fonts against TeX Live 2019 to 2026. [`5441068`](https://github.com/EagleoutIce/satex-analyzer/commit/5441068) [`1b2f3d1`](https://github.com/EagleoutIce/satex-analyzer/commit/1b2f3d1) [`fd7ebec`](https://github.com/EagleoutIce/satex-analyzer/commit/fd7ebec)
- `fix` **Compat uses.** Only commands the document spells count, so listing letters and font names give no rows.
- `fix` **Tagged pictures end.** A new register with two names stays one register after `\DocumentMetadata`, so a small `tikzpicture` in a tagged document is read to its end.
- `fix` **Tagged headings.** Page marks satex does not know no longer give a false runaway argument in expl3's list code.
- `fix` **Compat loads.** A package the kernel loads for `\DocumentMetadata` is no requirement of the document.
- `feat` **Compat keys.** Keys such as `\includegraphics[alt=…]`, environments and removed commands get rows.
- `fix` **Compat rollbacks.** `\usepackage{array}[=v2.4]` asks for a declared release instead of a date.
- `fix` **Compat database.** Each release knows its engines' primitives, plain TeX and the commands environments define.
- `fix` **Compat options.** A package loaded with options no longer gives a false "no" for what the option defines.
- `feat` **Compat key values.** Load options, keys a release dropped and values such as `compat=1.18` get rows.
- `fix` **Compat libraries.** Each release knows what library files such as `tcbtheorems.code.tex` define.
- `feat` **New rules.** Rules report a line-eating `%`, UTF-8 under 8-bit `inputenc`, costly PNGs and repeated tests. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26) [`151f57d`](https://github.com/EagleoutIce/satex-analyzer/commit/151f57d) [`ccfad81`](https://github.com/EagleoutIce/satex-analyzer/commit/ccfad81) [`7b91a14`](https://github.com/EagleoutIce/satex-analyzer/commit/7b91a14) [`8652894`](https://github.com/EagleoutIce/satex-analyzer/commit/8652894)
- `feat` **Unsettled builds.** The new `build-never-settles` rule names each reference whose value takes turns between runs. [`83405d6`](https://github.com/EagleoutIce/satex-analyzer/commit/83405d6)
- `fix` **Breaks in boxes.** A paragraph in a box or tikz node shows the hyphen TeX sets, not every possible one. [`83405d6`](https://github.com/EagleoutIce/satex-analyzer/commit/83405d6)
- `fix` **Missing characters.** A character the font lacks is no longer typeset, and the new rule `missing-character` reports it.
- `fix` **Missing text.** Characters missing one after another are one finding that counts them, and text before any font is chosen says so.
- `feat` **Chapters.** A chapter that no document reads is checked as part of an unknown document. Its commands are no longer reported as undefined.
- `feat` **Trace stepper.** `satex trace -i` is a full-screen stepper that steps back, and `satex trace` shows widening. [`ff526d1`](https://github.com/EagleoutIce/satex-analyzer/commit/ff526d1) [`f1f3df7`](https://github.com/EagleoutIce/satex-analyzer/commit/f1f3df7) [`153eda8`](https://github.com/EagleoutIce/satex-analyzer/commit/153eda8)
- `fix` **Lua primitives.** `tex.extraprimitives` names the engine's primitives, so ConTeXt's first Lua chunk runs.
- `feat` **ConTeXt text.** A ConTeXt document starts under `\ctxcatcodes`, and its commands are unknown names, not undefined ones, so `\ifdefined` keeps both arms.
- `feat` **LuaTeX.** The LuaTeX primitives and `\Umath` parameters are modelled, and formulas have a size. [`dfe92f9`](https://github.com/EagleoutIce/satex-analyzer/commit/dfe92f9) [`1506441`](https://github.com/EagleoutIce/satex-analyzer/commit/1506441) [`003ccb9`](https://github.com/EagleoutIce/satex-analyzer/commit/003ccb9)
- `perf` **Memory.** Streaming checkpoints lower a thesis run's peak by about 35%, and `satex query` needs a third less. [`10f2dde`](https://github.com/EagleoutIce/satex-analyzer/commit/10f2dde) [`83042a8`](https://github.com/EagleoutIce/satex-analyzer/commit/83042a8)
- `perf` **Warm runs.** An unchanged KOMA report lints about 10 times faster, and edits in arguments reuse the last run. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26) [`c45c4fc`](https://github.com/EagleoutIce/satex-analyzer/commit/c45c4fc) [`3c27ddf`](https://github.com/EagleoutIce/satex-analyzer/commit/3c27ddf)
- `perf` **Slow spots.** Nested `\loop`s settle 60 times faster, and reference rules run up to 290 times faster. [`dae1a57`](https://github.com/EagleoutIce/satex-analyzer/commit/dae1a57) [`2db8258`](https://github.com/EagleoutIce/satex-analyzer/commit/2db8258) [`db45497`](https://github.com/EagleoutIce/satex-analyzer/commit/db45497)
- `perf` **Macro calls.** A macro called in the text takes 19 to 38% less work. [`9d8ccda`](https://github.com/EagleoutIce/satex-analyzer/commit/9d8ccda) [`e073a5d`](https://github.com/EagleoutIce/satex-analyzer/commit/e073a5d) [`6a1f1e8`](https://github.com/EagleoutIce/satex-analyzer/commit/6a1f1e8) [`85cf3b5`](https://github.com/EagleoutIce/satex-analyzer/commit/85cf3b5)
- `feat` **Written PDF.** `satex compile` names the PDF it wrote and its page count. [`4ba79e2`](https://github.com/EagleoutIce/satex-analyzer/commit/4ba79e2)
- `fix` **Cache keys.** Cached runs are keyed by the analysis settings, and `--stats` shows the phases of the stored run. [`e9cddc9`](https://github.com/EagleoutIce/satex-analyzer/commit/e9cddc9)
- `fix` **Chapter roots.** A chapter finds its root by its path such as `chapters/intro`, and a binary file is refused as not a text file. [`7ae0f46`](https://github.com/EagleoutIce/satex-analyzer/commit/7ae0f46) [`3437b71`](https://github.com/EagleoutIce/satex-analyzer/commit/3437b71)
- `fix` **ConTeXt errors.** Errors of ConTeXt in TeX Live 2025 are one finding with message and place. [`aaf78ea`](https://github.com/EagleoutIce/satex-analyzer/commit/aaf78ea)
- `fix` **Unknown digits.** A number with unknown digits reads the same on every path. [`6534ab1`](https://github.com/EagleoutIce/satex-analyzer/commit/6534ab1)
- `fix` **Lint false alarms.** Ties after reference wrappers, operator names in macro arguments, `crossref` parents and TeX words in text give no false findings. [`c519663`](https://github.com/EagleoutIce/satex-analyzer/commit/c519663) [`62a5264`](https://github.com/EagleoutIce/satex-analyzer/commit/62a5264) [`ad4ab4e`](https://github.com/EagleoutIce/satex-analyzer/commit/ad4ab4e) [`ac7a41a`](https://github.com/EagleoutIce/satex-analyzer/commit/ac7a41a) [`09671d0`](https://github.com/EagleoutIce/satex-analyzer/commit/09671d0)
- `fix` **Package rules.** Hints skip packages that fail to load alone, and packages loaded by other packages count. [`3cebe10`](https://github.com/EagleoutIce/satex-analyzer/commit/3cebe10) [`c8c4df4`](https://github.com/EagleoutIce/satex-analyzer/commit/c8c4df4)
- `perf` **Forks and rewinds.** Forks and rewinds copy less state. [`aa2cf47`](https://github.com/EagleoutIce/satex-analyzer/commit/aa2cf47)
- `fix` **Trees per home.** A cache another user filled made a run read that user's TeX trees, and each `HOME` now has its own. [`7fb2fcb`](https://github.com/EagleoutIce/satex-analyzer/commit/7fb2fcb)
- `perf` **Restored caches.** A TeX tree unpacked again or a moved cache directory no longer voids stored runs and the tree index. [`7fb2fcb`](https://github.com/EagleoutIce/satex-analyzer/commit/7fb2fcb)
- `fix` **Cache bound.** Stored runs piled up past `limits.cache_size`, and the index in use was pruned first. [`7fb2fcb`](https://github.com/EagleoutIce/satex-analyzer/commit/7fb2fcb)
- `feat` **Shipped kernels.** `satex cache fetch` downloads the release's kernel cache, so a first run can skip building it.
- `feat` **Cache for CI.** `satex cache verify` removes broken caches, `prune --size` trims once, and `cache.keep_versions` sets how many other builds' kernels stay. [`7fb2fcb`](https://github.com/EagleoutIce/satex-analyzer/commit/7fb2fcb)
- `feat` **Profiles per file.** A `.sty` a document loads is styled as a package, and l3build tests get a `test` profile. [`e3546c4`](https://github.com/EagleoutIce/satex-analyzer/commit/e3546c4)
- `fix` **Plain TeX jobs.** Alignment templates and `\valign` run as TeX sets them, and a job ending in `\bye` is read as plain TeX. [`ccf8cfa`](https://github.com/EagleoutIce/satex-analyzer/commit/ccf8cfa)
- `fix` **Primitive precision.** `\-`, `\vsplit` and math parameters set after a formula give the sizes TeX gives. [`193aa58`](https://github.com/EagleoutIce/satex-analyzer/commit/193aa58)
- `fix` **Plain TeX packages.** Undefined commands in package code are errors, and miniltx, texinfo and webmac run as TeX runs them. [`5f7dcb4`](https://github.com/EagleoutIce/satex-analyzer/commit/5f7dcb4)
- `feat` **Open at the end.** The new `open-at-end` rule notes groups and conditionals that `\end` finds still open. [`5f7dcb4`](https://github.com/EagleoutIce/satex-analyzer/commit/5f7dcb4)
- `fix` **Docstrip products.** The editor checks the files a `.dtx` makes as `satex lint` does, and names the ones no run reads. [`ca381e1`](https://github.com/EagleoutIce/satex-analyzer/commit/ca381e1)
- `fix` **Reference wrappers.** Rules find references, labels and files by what the run read, so wrappers count, and `conventions.ties.learned` is set. [`7ca97e0`](https://github.com/EagleoutIce/satex-analyzer/commit/7ca97e0)
- `fix` **File dates.** `\pdffilemoddate` gives a file's real date, so an EPS with an up-to-date PDF no longer raises "Division by 0". [`498d9d4`](https://github.com/EagleoutIce/satex-analyzer/commit/498d9d4)
- `fix` **Learned effects.** A call cut short keeps a value from earlier calls only where it read what they read, which ends false "Extra alignment tab" errors in a second longtable. [`975f1c5`](https://github.com/EagleoutIce/satex-analyzer/commit/975f1c5)
- `fix` **Missing packages.** A package that is not installed is an error also where SaTeX names a near or installable one. [`b0da27f`](https://github.com/EagleoutIce/satex-analyzer/commit/b0da27f)
- `fix` **Command line slips.** Columns count characters in every format, line formats lint every root, and `--explain c015` gets an answer. [`80fb209`](https://github.com/EagleoutIce/satex-analyzer/commit/80fb209)
- `feat` **Linear numbers.** Numbers are linear forms over unknowns, so a value minus itself is zero and its test takes one arm. [`3e35693`](https://github.com/EagleoutIce/satex-analyzer/commit/3e35693)
- `feat` **Version database reads.** The TeX Live database records which files read and load each name, and `report --files` names partly extracted files. [`11dea62`](https://github.com/EagleoutIce/satex-analyzer/commit/11dea62)
- `feat` **Package name clashes.** `satex lint -f pkg.sty` names TeX Live files that define the same commands. [`ced46ba`](https://github.com/EagleoutIce/satex-analyzer/commit/ced46ba)
- `fix` **Cache size bound.** Kept lint values no longer push the cache past `limits.cache_size`. [`593647a`](https://github.com/EagleoutIce/satex-analyzer/commit/593647a)
- `fix` **Atomic writes.** Every cache and every file a fix rewrites is written to a temporary of its own and renamed, so two runs never share one.
- `fix` **File URLs.** A `file://` address with `%20` or a drive letter names its path in `satex updates` and the typeset previews.
- `fix` **Root search.** `--no-config`, `--config` and `--set` reach the search for root documents.
- `fix` **Shell escape.** A package cache is rebuilt for a changed `-shell-escape` only if the package asks for it.
- `fix` **Time limit.** `limits.seconds` no longer cuts the kernel or a package cache while it is built, which repeated the cut in every run.
- `fix` **Provider cache.** `satex query providers` follows `cache.dir` and `cache.enabled`.
- `docs` **Compile delay.** `satex.yaml` states the built-in `playground.compile_after` of 1000.
- `perf` **LuaLaTeX caches.** Packages that run Lua are served from the package caches, a rerun of a LuaLaTeX document reads 4 times fewer steps.
- `fix` **Option spelling.** Options of a lint rule are written with `_` like every other setting, the old `-` spelling still reads with a warning.
- `fix` **Clone settings.** The settings of `satex clones` are `package_clones`, apart from the rule's `lints.clones`, and the old name still reads.
- `fix` **Thread limit.** `limits.threads` bounds every pool, also cache builds, package cache reads and `satex clones`.
- `fix` **Places.** `--at`, `--from`, `--to` and `--inject` read `[FILE:]LINE[:COL]` by one rule and refuse line 0, and a line past the end of its file is an error in `scope`, `slice` and `explain` alike.
- `fix` **Explain at.** `explain NAME --at LINE` on a line without a construct answers with what holds there.
- `fix` **JSON line end.** `summary --format json` ends with a line end.
- `fix` **Slice over itself.** `slice --out` refuses the folder of the document it cuts, which it wrote over before.
- `fix` **Project copies.** An input file in a copy of the project below its root is read through the copy's root.
- `fix` **Names given twice.** `explain` answers a name given twice once.
- `fix` **Controls stay scoped.** `satex query controls` no longer lists code that also runs outside the conditional, and a switch at a line start governs its arm.
- `fix` **Toggles govern.** `satex query controls` follows etoolbox toggles and nested switches into both arms.
- `fix` **Library switches.** A switch kvoptions declares for a package is that package's own.
- `fix` **Primitive tests.** `satex query controls '\ifnum'` finishes and lists only the project's tests, and `controls ''` is an error.
- `fix` **Shared files.** A fix that deletes or rewrites text in a file another document reads is no longer offered.
- `fix` **Delimited dots.** A control word written by a fix is followed by `{}` before a letter, so `Wait...then` becomes `Wait\dots{}then`.
- `fix` **Paired displays.** `$$ a $$ $$ b $$` on one line becomes two `\[ \]` pairs.
- `fix` **Recovery brace.** TeX's `}` before `\right` is no longer offered as a fix when the `{` is a misplaced delimiter.
- `fix` **Kept arguments.** A package cache stored by a run that keeps no call arguments is no longer served to `feature-model`, `controls` or the editor, which lost `\ExecuteOptions` defaults.
- `fix` **Unreadable files.** A file that is there but cannot be read is unknown, not absent, and an unreadable `.bib` gives a warning.
- `fix` **Cache bound exact.** The caches stay within `limits.cache_size` to the byte, also when another run holds one of them.

### Lints

- `fix` **Uncited entries.** A `\bibitem` of a document without any `\cite` is reported as an entry never cited, not as an unused label.
- `fix` **Error lines.** "Dimension too large", "Arithmetic overflow" and a wrong `\mag` stand on the line TeX names, not on the one below.
- `fix` **Line budget.** A cut line of the body names `limits.text_line_steps`, the limit that helps, and not `limits.line_steps`.
- `fix` **No end.** A plain TeX file that ends without `\bye` is reported also where only its commands tell that it is plain TeX.
- `fix` **Fonts without TeX.** Where no TeX installation is found, a font satex cannot look up is unknown and no error.
- `fix` **Missing inputs.** After an `\input`, package or class that is not found the run is incomplete, and nothing is reported as unused, uncited or undefined that the missing file may hold.
- `fix` **Switch setters.** A setter written with `\let` copies of `\let` or `\iftrue` belongs to its switch.
- `fix` **Input names.** `\input{appendix}` finds `appendix.tex` or `appendix` and no longer reads an installed `appendix.sty`.
- `feat` **Bibliography failures.** A missing `.bib` file and `\bibliography` without a style are reported.
- `fix` **Copies count.** A `\let` copy of `\ref` or `\bibliography` is treated like the original.
- `fix` **Runaway arguments.** No safe fix deletes the brace that closes an abandoned call, and `\end{document}` it swallowed is not appended again.
- `fix` **False hints.** expl3 declarations, listed dash words, `Appendix~\ref`, inserted `$` signs are no longer flagged.
- `fix` **Directives in verbatim.** A `% satex-` comment inside an environment of your own that reads verbatim is no longer obeyed.
- `fix` **Better places.** Undefined commands, `already defined`, redundant loads and robust commands name the right line, name and type.
- `fix` **Slices.** A slice keeps what a kept command reads, such as `\title` for `\maketitle`.
- `fix` **Small slices.** `satex slice` on a label leaves out what stands after it and more of what stands before it, and keeps the environment around it whole. A slice on a label holds its `\ref` only with `--forward`. A slice through a conditional, or of a document with `\DocumentMetadata`, compiles.
- `fix` **No quiet commands by name.** Prose rules read the arguments of `\todo`, `\href` and others unless `lints.quiet-arguments.commands` names them.
- `fix` **Slice notes.** The note on an empty slice goes to stderr, so `satex slice KEY > part.tex` holds no note.
- `fix` **Files not read.** After a file that is not found or not followed, the current font and every length parameter are unknown. Before, text after a skipped class was reported as lost in `\nullfont`.
- `fix` **Unprinted bibliography.** The missing `\printbibliography` is reported again with a biblatex whose own files expand a helper named after `\footfullcite`.
- `fix` **Errors in captions.** An error a caption raises as its page goes out stands at the caption, not at the end of its figure.
- `fix` **Labels in macros.** A `\label` a macro sets before its `\caption` is reported once, in the macro.
- `fix` **Open listings.** A missing `\end{document}` that an unclosed listing read names the listing and the misspelled `\end`.
- `fix` **Wrapper files.** A file that inputs a whole document by a macro's name is no longer read as a chapter.
- `fix` **Random numbers in l3fp.** `\fp_eval:n` of a random number raises no errors in the text after it.

### Editors

- `perf` **Findings after an edit.** Only the lint rules run again that read something the edit changed. The findings of the others stand.
- `perf` **Undo.** An edit taken back is answered by the run before it, without running the document again.
- `fix` **Undo in chapters.** An edit in an `\include`d chapter that is undone gives the findings of the restored text.
- `fix` **Package loads.** Quick fixes load a package or TikZ library once, planned against the open buffer. [`53de339`](https://github.com/EagleoutIce/satex-analyzer/commit/53de339) [`fb03cb1`](https://github.com/EagleoutIce/satex-analyzer/commit/fb03cb1)
- `fix` **Server robustness.** A malformed message no longer ends the server, and findings follow edits and disk changes. [`36eada3`](https://github.com/EagleoutIce/satex-analyzer/commit/36eada3) [`044d027`](https://github.com/EagleoutIce/satex-analyzer/commit/044d027)
- `fix` **Offers and hovers.** Offers skip comments and skipped code, and hovers explain colour roles and ConTeXt. [`72dd2b7`](https://github.com/EagleoutIce/satex-analyzer/commit/72dd2b7) [`4452bf8`](https://github.com/EagleoutIce/satex-analyzer/commit/4452bf8) [`514ba79`](https://github.com/EagleoutIce/satex-analyzer/commit/514ba79) [`88b892d`](https://github.com/EagleoutIce/satex-analyzer/commit/88b892d) [`bb3c740`](https://github.com/EagleoutIce/satex-analyzer/commit/bb3c740)
- `fix` **Status and settings.** Status lines stay during other builds, and `satex.yaml` faults show in the editor. [`c5fba8b`](https://github.com/EagleoutIce/satex-analyzer/commit/c5fba8b) [`d974c67`](https://github.com/EagleoutIce/satex-analyzer/commit/d974c67) [`7ea03cf`](https://github.com/EagleoutIce/satex-analyzer/commit/7ea03cf)
- `fix` **Positions.** Links and completions on lines with umlauts or emoji land right, and renames take `.bib` entries along. [`80f6778`](https://github.com/EagleoutIce/satex-analyzer/commit/80f6778) [`044d027`](https://github.com/EagleoutIce/satex-analyzer/commit/044d027) [`759c4f6`](https://github.com/EagleoutIce/satex-analyzer/commit/759c4f6)
- `perf` **Idle server.** Hovers are computed ahead for at most 15 seconds, set by `lsp.ahead_ms`. [`36eada3`](https://github.com/EagleoutIce/satex-analyzer/commit/36eada3) [`80f6778`](https://github.com/EagleoutIce/satex-analyzer/commit/80f6778)
- `fix` **Long lists.** Edits print a `{…}` list over 100 characters one key per line. [`2e8caf4`](https://github.com/EagleoutIce/satex-analyzer/commit/2e8caf4)
- `fix` **Information lens.** The document information lens sits at the right place. [`2c9ac63`](https://github.com/EagleoutIce/satex-analyzer/commit/2c9ac63)
- `fix` **Early requests.** Hover, definition and completion asked during a document's first run wait for it.
- `fix` **File completion.** `\input{` lists the files beside the root document, not the server's folder.
- `fix` **Code actions.** An editor gets the fixes of the range it asks about.
- `fix` **Location spans.** Definition and references span the name like highlights do.
- `fix` **Rename names.** A name with an at sign needs it to be a letter at every site, and refusals are failed requests.
- `fix` **Lone files.** A file with no other root in sight is no longer called unreachable.

### VS Code and IntelliJ

- `fix` **Playground from the extension.** The bundled `satex` is the release's own binary, so its `satex gui` has the pages.
- `fix` **Unsaved files.** VS Code asks to save an unsaved document, serves `.dtx` and `.ins`, and counts columns in characters. [`80fb209`](https://github.com/EagleoutIce/satex-analyzer/commit/80fb209)
- `fix` **VS Code widgets.** Hover links and listed uses open, and widgets in `\input` files load their package in place. [`70cbf79`](https://github.com/EagleoutIce/satex-analyzer/commit/70cbf79)
- `fix` **IntelliJ settings.** A new path or memory limit applies without a restart, and server threads default to 2. [`23ff7d0`](https://github.com/EagleoutIce/satex-analyzer/commit/23ff7d0)
- `feat` **Accessibility manager.** `satex: Manage…` and `satex: Open Widget…` open it in VS Code. [`70cbf79`](https://github.com/EagleoutIce/satex-analyzer/commit/70cbf79)

### Site and docs

- `fix` **Page layout.** Nothing on the site scrolls sideways or overlaps on a phone, long tables wrap instead of cutting their text, and the playground's header stays on one line.
- `fix` **Lint rules.** The rules page holds one group per category, so its contents list names each once.
- `docs` **Short README.** The README holds the install, the main commands and links. Details moved to the wiki.
- `docs` **How SaTeX works.** The wiki page steps through one example run, with a sidebar map and challenge labels. [`e309716`](https://github.com/EagleoutIce/satex-analyzer/commit/e309716)
- `docs` **Core ideas.** How SaTeX works opens with seven core ideas, each with an example and its limits.
- `docs` **Pages checked.** Docs are checked for flags the program lacks and for paragraphs repeated on two pages. [`e66665b`](https://github.com/EagleoutIce/satex-analyzer/commit/e66665b) [`4fdbe42`](https://github.com/EagleoutIce/satex-analyzer/commit/4fdbe42)
- `fix` **Docs pages.** Debugger films hold still until hovered, long table cells wrap and the docs build fits its memory. [`e17d228`](https://github.com/EagleoutIce/satex-analyzer/commit/e17d228) [`29f0909`](https://github.com/EagleoutIce/satex-analyzer/commit/29f0909) [`99e5dd2`](https://github.com/EagleoutIce/satex-analyzer/commit/99e5dd2)
- `fix` **Benchmark times.** Published times were up to 45% too high and now match normal runs. [`9aa0de1`](https://github.com/EagleoutIce/satex-analyzer/commit/9aa0de1) [`2c72a11`](https://github.com/EagleoutIce/satex-analyzer/commit/2c72a11)
- `feat` **Docs search.** The search button, `/` or Ctrl+K finds text in every page and marks the found words. [`99e5dd2`](https://github.com/EagleoutIce/satex-analyzer/commit/99e5dd2)
- `docs` **Step debugger.** How SaTeX works and the examples step through a run and show each step's state. [`69f9bea`](https://github.com/EagleoutIce/satex-analyzer/commit/69f9bea) [`f1f3df7`](https://github.com/EagleoutIce/satex-analyzer/commit/f1f3df7) [`ff526d1`](https://github.com/EagleoutIce/satex-analyzer/commit/ff526d1) [`cb15efc`](https://github.com/EagleoutIce/satex-analyzer/commit/cb15efc)
- `docs` **Inferred types.** A page draws the inferred types and their lattice, and examples compare SaTeX with pdflatex. [`99e5dd2`](https://github.com/EagleoutIce/satex-analyzer/commit/99e5dd2)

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
