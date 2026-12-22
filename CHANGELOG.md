# Changelog

Every entry has a badge: `feat` a feature, `fix` a bug fix, `perf` speed, `docs` documentation.
An entry that matters only on some TeX Live versions has a second badge naming them, such as `TL 2019` or `TL ≤ 2022`.

## Unreleased

### Site and docs

- `fix` **Still films.** Debugger films stand at their key frame and move only on hover or click. [`e17d228`](https://github.com/EagleoutIce/satex-analyzer/commit/e17d228)
- `fix` **Terms inline.** Wiki terms are defined where they first appear, without a glossary table. [`e17d228`](https://github.com/EagleoutIce/satex-analyzer/commit/e17d228)
- `fix` **Docs build memory.** The wiki build keeps only the trace fields its films read and fits its memory cap. [`29f0909`](https://github.com/EagleoutIce/satex-analyzer/commit/29f0909)
- `docs` **Step debugger.** How SaTeX works and the examples step through a run and show each step's tokens, state and graph. [`69f9bea`](https://github.com/EagleoutIce/satex-analyzer/commit/69f9bea) [`f1f3df7`](https://github.com/EagleoutIce/satex-analyzer/commit/f1f3df7) [`ff526d1`](https://github.com/EagleoutIce/satex-analyzer/commit/ff526d1)
- `docs` **How SaTeX works.** The page gives the dataflow and the formal rule of each stage. [`cb15efc`](https://github.com/EagleoutIce/satex-analyzer/commit/cb15efc)
- `docs` **Inferred types.** A page lists the types SaTeX infers, draws their lattice and says what an editor does with each. [`99e5dd2`](https://github.com/EagleoutIce/satex-analyzer/commit/99e5dd2)
- `docs` **Query groups.** The queries are grouped by what they are asked for. [`99e5dd2`](https://github.com/EagleoutIce/satex-analyzer/commit/99e5dd2)
- `docs` **Exact verdicts.** Examples compare SaTeX's texts with pdflatex runs under other random numbers and show the typeset page. [`99e5dd2`](https://github.com/EagleoutIce/satex-analyzer/commit/99e5dd2)
- `feat` **Docs search.** The search button, `/` or Ctrl+K finds text in every page, suggests queries and marks the found words. [`99e5dd2`](https://github.com/EagleoutIce/satex-analyzer/commit/99e5dd2)
- `fix` **Wide tables.** One long cell pushed the other columns of a table off the page, and long cells now wrap. [`99e5dd2`](https://github.com/EagleoutIce/satex-analyzer/commit/99e5dd2)

### Playground

- `fix` **Fresh TikZ names.** A new node gets a name nothing in the picture uses yet. [`84326d2`](https://github.com/EagleoutIce/satex-analyzer/commit/84326d2)
- `fix` **Drags in scopes.** A node dragged inside a scaled, flipped or turned scope landed elsewhere, and the first node after `\begin{scope}` could not be dragged at all. [`8877c66`](https://github.com/EagleoutIce/satex-analyzer/commit/8877c66)
- `fix` **Edge names.** "Add edge" between two unnamed nodes gave both the same name, and could reuse an existing coordinate's name. [`8877c66`](https://github.com/EagleoutIce/satex-analyzer/commit/8877c66)
- `fix` **Escape keeps edits.** Escape on the unsaved bar discarded a dialog's edits, and reopening a dialog dropped unwritten ones. [`5373884`](https://github.com/EagleoutIce/satex-analyzer/commit/5373884)
- `fix` **One engine rule.** The playground guessed the engine from packages, and now takes the `% !TeX program` comment or pdfTeX, as the CLI does. [`5373884`](https://github.com/EagleoutIce/satex-analyzer/commit/5373884)
- `fix` **PDF draws while typing.** A build that landed mid-draw threw the drawn page away. [`5373884`](https://github.com/EagleoutIce/satex-analyzer/commit/5373884)
- `fix` **Typing PDF.** While you typed nonstop, the page you typed on showed no new build until you paused, and now updates at least once a second. [`ae7a1fa`](https://github.com/EagleoutIce/satex-analyzer/commit/ae7a1fa)
- `fix` **Lost drafts.** Closing an idle second tab deleted the first tab's drafts, and an uploaded project was lost on reload. [`f057246`](https://github.com/EagleoutIce/satex-analyzer/commit/f057246)
- `perf` **Big views.** The Files diff is about 20 times faster at 4000 lines, and the Typeset view places findings about 70 times faster. [`f057246`](https://github.com/EagleoutIce/satex-analyzer/commit/f057246)
- `fix` **Format-aware writing.** Ctrl+B, Ctrl+M and the Format and Insert menus wrote `\textbf`, `\(` or environments into plain TeX files, and now write `{\bf …}`, `$…$` or nothing. [`fb81022`](https://github.com/EagleoutIce/satex-analyzer/commit/fb81022)
- `fix` **Package loads.** Shapes, tips, presets and the Format menu wrote commands whose package or TikZ library they could not load, and a commented `\begin{document}` cut the preamble. [`fb81022`](https://github.com/EagleoutIce/satex-analyzer/commit/fb81022)
- `fix` **Run-aware writers.** Extract to `\newcommand` took names the run defines, Blackboard bold added amssymb under unicode-math, and color changes did not load xcolor for `\colorlet`. [`fb81022`](https://github.com/EagleoutIce/satex-analyzer/commit/fb81022)
- `fix` **Plain TeX formulas.** A drawn or composed formula in plain TeX was written with `\frac` and `\(…\)` instead of `\over` and `$…$`. [`fb81022`](https://github.com/EagleoutIce/satex-analyzer/commit/fb81022)
- `fix` **Escaped imports.** GitHub and CITATION.cff imports did not escape `_ & % #`, and a font size the fonts lack was set at the nearest size instead of loading anyfontsize. [`fb81022`](https://github.com/EagleoutIce/satex-analyzer/commit/fb81022)
- `fix` **Special glyphs.** Typing or importing `<`, `>`, `|` or `"` gave ¡ or ¿ under OT1 or set off a babel shorthand, and now writes `\textless{}` and its kin. [`fb81022`](https://github.com/EagleoutIce/satex-analyzer/commit/fb81022)
- `feat` **Document information.** One dialog edits the title, author and date, the PDF's title, author, subject and keywords, and its language. [`e2de6f8`](https://github.com/EagleoutIce/satex-analyzer/commit/e2de6f8) [`8e61244`](https://github.com/EagleoutIce/satex-analyzer/commit/8e61244)
- `feat` **Figures by hand.** The TikZ editor's new Draw tool (D) turns a pen stroke into a line, arrow, box, circle or curve in the picture's own style. [`51aa7a1`](https://github.com/EagleoutIce/satex-analyzer/commit/51aa7a1)
- `feat` **Formulas by hand.** In Draw a symbol, ∑ (F) reads a whole drawn formula, with scripts, fractions and roots, and offers other readings of each symbol. [`51aa7a1`](https://github.com/EagleoutIce/satex-analyzer/commit/51aa7a1)
- `fix` **Caret keys.** In the PDF, Home, End, the arrows and the Page keys could open a menu or leave a heading, and Shift or Ctrl+A selected the wrong text. [`4760676`](https://github.com/EagleoutIce/satex-analyzer/commit/4760676)
- `fix` **Lost clicks.** A click in the PDF was lost when its page was redrawn under the pointer. [`4760676`](https://github.com/EagleoutIce/satex-analyzer/commit/4760676)
- `fix` **Backspace after groups.** Backspace did nothing after a typed `\textbf{x}`. [`4760676`](https://github.com/EagleoutIce/satex-analyzer/commit/4760676)
- `fix` **Slide titles.** A `\frametitle` was taken for a running head and could not be edited in the PDF. [`baf2c5d`](https://github.com/EagleoutIce/satex-analyzer/commit/baf2c5d)
- `fix` **Focus after dialogs.** A closed dialog did not give the keys back to the PDF. [`0520132`](https://github.com/EagleoutIce/satex-analyzer/commit/0520132)
- `fix` **Clicks in columns.** A click in two-column text could put the caret in the next paragraph. [`4760676`](https://github.com/EagleoutIce/satex-analyzer/commit/4760676)
- `fix` **Pasted LaTeX.** LaTeX pasted into the PDF was escaped, and one undo did not take it back. [`4760676`](https://github.com/EagleoutIce/satex-analyzer/commit/4760676)
- `fix` **Font sizes.** Some documents got false errors that a font such as `cmex8` is not loadable. [`99e5dd2`](https://github.com/EagleoutIce/satex-analyzer/commit/99e5dd2)
- `fix` **Page layout dialog.** Changing one margin rewrote all of them and dropped options like `includefoot`. [`d716bd4`](https://github.com/EagleoutIce/satex-analyzer/commit/d716bd4)
- `fix` **Colour dialog.** It showed colours with an umlaut in their name as grey and changed `rgb` definitions to `HTML` when nothing was edited. [`d716bd4`](https://github.com/EagleoutIce/satex-analyzer/commit/d716bd4) [`48aeebe`](https://github.com/EagleoutIce/satex-analyzer/commit/48aeebe)
- `fix` **PDF arrow keys.** The arrow keys got stuck at `\%` and other escaped characters, and dragged nodes with an `inner sep` or a minimum size landed in the wrong place. [`b78fbfd`](https://github.com/EagleoutIce/satex-analyzer/commit/b78fbfd)
- `fix` **File handling.** A renamed file kept its old name in some commands, a deleted example file came back on reload, and a running build could not be stopped. [`b78fbfd`](https://github.com/EagleoutIce/satex-analyzer/commit/b78fbfd)
- `fix` **Build results.** An older PDF shown after a failed build was not marked as old, and a finished PDF build could hang for minutes. [`58d7e08`](https://github.com/EagleoutIce/satex-analyzer/commit/58d7e08) [`2393998`](https://github.com/EagleoutIce/satex-analyzer/commit/2393998)
- `fix` **Image dialog.** It lost small values like `scale=0.004`, reordered options, widened the crop frame and wrote invalid sizes. [`d119833`](https://github.com/EagleoutIce/satex-analyzer/commit/d119833) [`fb8f922`](https://github.com/EagleoutIce/satex-analyzer/commit/fb8f922)
- `fix` **Frame menu.** "Compile only this frame" was listed twice, and two entries read "Edit new tree…" and "Edit compile only frame 3…". [`d119833`](https://github.com/EagleoutIce/satex-analyzer/commit/d119833)
- `fix` **Console commands.** Typing `constructor` raised an error, `compile`, `new`, `updates` and `gui` were offered, and `satex cache build` was explained as `satex build`. [`57baa4f`](https://github.com/EagleoutIce/satex-analyzer/commit/57baa4f)
- `fix` **Typeset drawing.** Typeset showed a `\colorbox` as a black block, dropped list margins, `\ss`, `\ae`, `\oe` and `\o`, and showed `\textendash` as `{`. [`57baa4f`](https://github.com/EagleoutIce/satex-analyzer/commit/57baa4f) [`7db3e1c`](https://github.com/EagleoutIce/satex-analyzer/commit/7db3e1c)
- `fix` **Contents clicks.** A click on a contents line in Typeset went to `\tableofcontents` instead of the heading. [`9618b0b`](https://github.com/EagleoutIce/satex-analyzer/commit/9618b0b)
- `fix` **Lost focus.** The file tree and the tabs lost the keyboard focus whenever new findings arrived. [`57baa4f`](https://github.com/EagleoutIce/satex-analyzer/commit/57baa4f)
- `fix` **Drawing editor.** It ignored `rotate`, `xscale`, `yscale`, `x` and `y`, presets could not be switched off, a tiny grid froze the page and Mermaid import overlapped long labels. [`5764e4e`](https://github.com/EagleoutIce/satex-analyzer/commit/5764e4e) [`ad81c50`](https://github.com/EagleoutIce/satex-analyzer/commit/ad81c50) [`8eac167`](https://github.com/EagleoutIce/satex-analyzer/commit/8eac167)
- `fix` **Analyzer crash.** A document using `forest` or TikZ could end the analyzer when its packages were still loading. [`fab7f1b`](https://github.com/EagleoutIce/satex-analyzer/commit/fab7f1b)
- `fix` **Insert and unwrap.** The Insert menu put tables and figures after `\end{document}`, and Unwrap figure broke figures with subfigures. [`8d4c702`](https://github.com/EagleoutIce/satex-analyzer/commit/8d4c702) [`9e514bc`](https://github.com/EagleoutIce/satex-analyzer/commit/9e514bc)
- `fix` **Dialog edits.** Dialogs and the Format menu lost or doubled letters near umlauts or emoji, wrote `fill={`, and the color picker dropped the name of a `\definecolor` and the text of a `\textcolor`. [`bf56b81`](https://github.com/EagleoutIce/satex-analyzer/commit/bf56b81) [`d09cfdb`](https://github.com/EagleoutIce/satex-analyzer/commit/d09cfdb) [`12cb702`](https://github.com/EagleoutIce/satex-analyzer/commit/12cb702)
- `fix` **Table and circuit editors.** Table buttons ignored the mouse, `\endhead` was lost, circuit fields lost focus while typing and parts ran away while dragged. [`7e31e1f`](https://github.com/EagleoutIce/satex-analyzer/commit/7e31e1f) [`d09cfdb`](https://github.com/EagleoutIce/satex-analyzer/commit/d09cfdb)
- `fix` **PDF typing.** The preview garbled text after edits in several paragraphs, Ctrl+X did nothing, typing `\)` left a second one, and a right-click beside a short line found no text. [`6733e99`](https://github.com/EagleoutIce/satex-analyzer/commit/6733e99) [`5baaa9c`](https://github.com/EagleoutIce/satex-analyzer/commit/5baaa9c)
- `fix` **PDF lists.** The preview indented a new paragraph in a list wrongly, and a hint covered the line above. [`5baaa9c`](https://github.com/EagleoutIce/satex-analyzer/commit/5baaa9c)
- `fix` **Outline and glossary.** Headings lost `\&`, `\%` and other escaped characters, and TikZ nodes were listed as glossary entries. [`d009bc5`](https://github.com/EagleoutIce/satex-analyzer/commit/d009bc5) [`7828986`](https://github.com/EagleoutIce/satex-analyzer/commit/7828986)
- `perf` **Long documents.** Typing in the PDF no longer slows down towards the end of a long file. [`8a495d6`](https://github.com/EagleoutIce/satex-analyzer/commit/8a495d6)
- `perf` **Browser speed.** A tab takes less than half the memory, typing beside long PDFs lags less and a finished build blocks the page less than half as long. [`c589705`](https://github.com/EagleoutIce/satex-analyzer/commit/c589705) [`8a495d6`](https://github.com/EagleoutIce/satex-analyzer/commit/8a495d6) [`d25eeb6`](https://github.com/EagleoutIce/satex-analyzer/commit/d25eeb6)

### Command line

- `fix` **Two crashes.** `l3doc.dtx` and a package that clears `\title` during a cached load both reach their end now. [`f18063c`](https://github.com/EagleoutIce/satex-analyzer/commit/f18063c) [`cb8e82c`](https://github.com/EagleoutIce/satex-analyzer/commit/cb8e82c)
- `fix` **Compile exit code.** The docs say a failed `compile` exits 1, as it does. [`258c211`](https://github.com/EagleoutIce/satex-analyzer/commit/258c211)
- `fix` **File end after approximation.** Only a run with nothing approximated stops with TeX's `File ended` error. [`38fc8c5`](https://github.com/EagleoutIce/satex-analyzer/commit/38fc8c5)
- `fix` **Recursion in packages.** A recursion that never returns in package code warns of TeX's capacity again. [`d99209f`](https://github.com/EagleoutIce/satex-analyzer/commit/d99209f)
- `fix` **File times.** Under LuaLaTeX a file's modification time is unknown, so a cache never serves an old one. [`7618aa1`](https://github.com/EagleoutIce/satex-analyzer/commit/7618aa1)
- `fix` **Sharp s in messages.** A message quoting T1 text shows `ß` where it showed `ÿ`. [`1a0e896`](https://github.com/EagleoutIce/satex-analyzer/commit/1a0e896)
- `fix` **Roman labels.** A list label from `cd` (400) up reads as TeX writes it, so `cccc` is no number. [`5f7cc36`](https://github.com/EagleoutIce/satex-analyzer/commit/5f7cc36)
- `fix` **Parallel cache writes.** Two satex processes writing one cache no longer share a temporary file, and `satex cache` no longer counts `koma` caches as `koma-script` ones. [`dd041b7`](https://github.com/EagleoutIce/satex-analyzer/commit/dd041b7)
- `fix` **Status lines.** A build elsewhere in the process no longer silences the editor's status line. [`c5fba8b`](https://github.com/EagleoutIce/satex-analyzer/commit/c5fba8b)
- `fix` **Unknown text.** `satex query typeset` shows text the analysis cannot know as `⟨?⟩`, never as nothing. [`bb9bf2e`](https://github.com/EagleoutIce/satex-analyzer/commit/bb9bf2e)
- `fix` **Unicode ligatures.** Under LuaLaTeX and XeLaTeX, typeset text shows the quotes and dashes the font's TeX ligatures make. [`bb9bf2e`](https://github.com/EagleoutIce/satex-analyzer/commit/bb9bf2e)
- `fix` **LuaLaTeX build files.** Under LuaLaTeX, `\IfFileExists` sees the `.bbl`, `.aux` and `.toc` satex models, so citations, references and the contents are no longer definite placeholders. [`97ecde1`](https://github.com/EagleoutIce/satex-analyzer/commit/97ecde1)
- `fix` **Bibliography labels.** The modelled `.bbl` follows biber's name order and turns `and others` into et al. [`97ecde1`](https://github.com/EagleoutIce/satex-analyzer/commit/97ecde1)
- `fix` **Text symbols.** `\textendash` and T1 quotes are set with hyperref loaded, where they were dropped. [`97ecde1`](https://github.com/EagleoutIce/satex-analyzer/commit/97ecde1)
- `fix` **Number reading.** pgfmath reads a typed signed number without false errors, since paths at different digits no longer join. [`47f1d86`](https://github.com/EagleoutIce/satex-analyzer/commit/47f1d86)
- `perf` **Checkpoint memory.** Writing checkpoints streams them, so a thesis run peaks about 35% lower. [`10f2dde`](https://github.com/EagleoutIce/satex-analyzer/commit/10f2dde)
- `fix` **Cancel inserts nothing.** Closing the Table or TikZ widget of a fresh Insert without Apply takes the template back out. [`581260d`](https://github.com/EagleoutIce/satex-analyzer/commit/581260d)
- `fix` **Help program name.** `satex lint --help` in the playground console says `satex`, not `this.program`. [`581260d`](https://github.com/EagleoutIce/satex-analyzer/commit/581260d)
- `fix` **Hundredth error.** A run stops at TeX's hundredth error in a paragraph, as TeX does. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26)
- `fix` **Engine choice.** The engine set in `satex.yaml` wins over a `% !TEX program` comment. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26)
- `fix` **Table cells.** Each `tabular` cell is a group of its own, so a `\multicolumn` row no longer causes a false `Missing {`. [`1402cfb`](https://github.com/EagleoutIce/satex-analyzer/commit/1402cfb)
- `fix` **Math choices.** `\text` in math shows one of its four styles where the style is known. [`1402cfb`](https://github.com/EagleoutIce/satex-analyzer/commit/1402cfb)
- `fix` **Frozen errors.** An error in a frozen file that stops the build, such as a missing image, is reported. [`63cb761`](https://github.com/EagleoutIce/satex-analyzer/commit/63cb761)
- `fix` **Several keys.** `\cref{a,b}` names every undefined key, and `\hyperref[key]` counts as a reference. [`63cb761`](https://github.com/EagleoutIce/satex-analyzer/commit/63cb761)
- `fix` **Box labels.** A `\label` inside a box that is used twice is reported as defined twice. [`63cb761`](https://github.com/EagleoutIce/satex-analyzer/commit/63cb761)
- `fix` **Query memory.** `satex query` holds its records once, a third less memory on a thesis. [`83042a8`](https://github.com/EagleoutIce/satex-analyzer/commit/83042a8)
- `fix` **Macro-made et al.** A period that a macro adds after `et al` no longer counts as missing. [`dcd1896`](https://github.com/EagleoutIce/satex-analyzer/commit/dcd1896)
- `fix` **Links from macros.** A URL that a macro supplies is no longer judged by its source text. [`dcd1896`](https://github.com/EagleoutIce/satex-analyzer/commit/dcd1896)
- `fix` **Bracket counts.** Brackets set by a macro body or a list label format no longer unbalance the file. [`4e5d9c8`](https://github.com/EagleoutIce/satex-analyzer/commit/4e5d9c8)
- `fix` **Math accents.** `\vec` and other accents are no longer suggested as operator names. [`4e5d9c8`](https://github.com/EagleoutIce/satex-analyzer/commit/4e5d9c8)
- `fix` **Extended names.** Biber names in `key=value` form are no longer checked for commas. [`c407621`](https://github.com/EagleoutIce/satex-analyzer/commit/c407621)
- `fix` **Data model fields.** A missing biblatex date is a note unless the build runs biber with model validation. [`c407621`](https://github.com/EagleoutIce/satex-analyzer/commit/c407621)
- `fix` **Editor status lines.** Two language servers in one process both receive progress updates. [`d974c67`](https://github.com/EagleoutIce/satex-analyzer/commit/d974c67)
- `fix` **Escaped identifiers.** The fix for `my_value` in text writes `my\_value`, never a formula that splits the word. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26)
- `fix` **Dependent fixes.** `--fix` applies a correctness fix before an overlapping style fix and keeps a label a reference fix names. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26)
- `feat` **Percent signs.** The new rule `unescaped-percent` reports a `%` after a number in text that drops the rest of the line. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26)
- `fix` **Open stdin.** Without `-f`, a folder's root documents are read and an open stdin no longer holds the run. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26)
- `fix` **Stopped runs.** A run a limit stopped is a finding where it stopped, never "no findings". [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26)
- `fix` **Unread inputs.** `load.inputs: false` still reads the files a class reads from the installation. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26)
- `fix` **Eaten shorthand space.** An active character such as ngerman's `"` that eats the space after it is reported. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26)
- `fix` **Rows of align.** `\intertext` raises no false error, and a label repeated inside one `align` is reported. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26)
- `fix` **Library-local names.** A name only library code defines inside its own group is reported as never defined. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26)
- `fix` **Undefined in a body.** A compile error names the undefined command inside a macro's body. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26)
- `fix` **Unlike errors shown.** Grouped output folds only errors like those shown, so a different error is never hidden. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26)
- `fix` **Broken entries.** A `.bib` entry with a missing comma no longer counts its fields as missing. The quick fix adds the comma. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26)
- `fix` **Skipped entries.** A name list biber skips the entry for is an error that says so. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26)
- `fix` **Tool messages.** `satex compile` shows BibTeX's and biber's messages at their `.bib` lines. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26)
- `fix` **One missing package.** `satex compile` lists a missing package once, whatever an earlier build left behind. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26)
- `fix` **Second fatal error.** `satex compile` explains a missing `\input` file after another error too. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26)
- `fix` **Left-out chapters.** `satex lint -f` on a chapter `\includeonly` leaves out reads it through its root. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26)
- `fix` **Runaway recursion.** A recursion cut at a limit with nothing to stop it is an error, as TeX runs out of memory there. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26)
- `fix` **Missing input fatal.** A primitive `\input` of a missing file is an error, since TeX stops there. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26)
- `fix` **Unclosed frames.** A beamer frame never closed is an error, as pdflatex stops at the end of the file. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26)
- `perf` **Warm lint.** A lint of an unchanged document no longer runs again the packages it asks about an undefined command, about 10 times faster for a KOMA report. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26)
- `fix` **Cite after umlauts.** Lint no longer crashes on a `\cite` after a non-ASCII word in a caption. [`04b1607`](https://github.com/EagleoutIce/satex-analyzer/commit/04b1607)
- `fix` **Kernel cache roots.** A kernel cache built with an extra search path serves every project again. [`ffa1ee3`](https://github.com/EagleoutIce/satex-analyzer/commit/ffa1ee3)
- `fix` **Lint roots.** `satex lint` picks the file that reads a chapter as its root and rejects conflicting format flags. [`1b2f3d1`](https://github.com/EagleoutIce/satex-analyzer/commit/1b2f3d1)
- `fix` **Compat table.** `satex compat` prints one text table and leaves out what the kernel loads. [`1b2f3d1`](https://github.com/EagleoutIce/satex-analyzer/commit/1b2f3d1)
- `feat` **TeX Live releases.** `satex compat` extracts missing releases from local installations and checks their fonts. [`fd7ebec`](https://github.com/EagleoutIce/satex-analyzer/commit/fd7ebec)
- `fix` **Tool-written files.** Files a shell-escape tool writes count as build files, not project code. [`cd46f41`](https://github.com/EagleoutIce/satex-analyzer/commit/cd46f41)
- `feat` **Widen steps.** `satex trace` shows where a loop's values are widened. [`153eda8`](https://github.com/EagleoutIce/satex-analyzer/commit/153eda8)
- `fix` **Run-read structure.** Table, list, label and accent rules ignore commands in `\verb`, under `\makeatletter` and in expl3 code. [`4e83af6`](https://github.com/EagleoutIce/satex-analyzer/commit/4e83af6)
- `feat` **Bytes read as Latin-1.** A new rule warns when UTF-8 text is read under an 8-bit `inputenc` and prints as mojibake. [`151f57d`](https://github.com/EagleoutIce/satex-analyzer/commit/151f57d)
- `fix` **Explain usage.** `satex explain` shows environments as `\begin{…}`, does not count a star as an argument and hides internal names. [`00ce398`](https://github.com/EagleoutIce/satex-analyzer/commit/00ce398)
- `fix` **Own plain.tex.** A document's own `plain.tex` is no longer taken for the kernel. [`00ce398`](https://github.com/EagleoutIce/satex-analyzer/commit/00ce398)
- `fix` **Number ranges.** `\the` of a number with several values prints its range, such as `⟨2 or more⟩`. [`125f9cb`](https://github.com/EagleoutIce/satex-analyzer/commit/125f9cb)
- `feat` **TeX Live versions.** The `texlive-compat` rule and `satex compat` check a document against TeX Live 2019 to 2026. [`5441068`](https://github.com/EagleoutIce/satex-analyzer/commit/5441068)
- `fix` **Url nesting.** A `{` or `%` inside `\verb` no longer marks later `\url` links as nested. [`f0ce5f2`](https://github.com/EagleoutIce/satex-analyzer/commit/f0ce5f2)
- `fix` **Tie fix.** The tie fix no longer writes `~` where `~` is not the tie. [`f0ce5f2`](https://github.com/EagleoutIce/satex-analyzer/commit/f0ce5f2)
- `fix` **One column.** Every output format gives a finding the same column and lists findings in source order. [`81a3410`](https://github.com/EagleoutIce/satex-analyzer/commit/81a3410)
- `fix` **Nested inputs.** A missing `\input` in a subfolder file is reported again. [`81a3410`](https://github.com/EagleoutIce/satex-analyzer/commit/81a3410)
- `fix` **Diff paths.** `satex lint --diff` names files below the working directory as git does. [`3b26176`](https://github.com/EagleoutIce/satex-analyzer/commit/3b26176)
- `fix` **Lists after wrapfig.** Lists in a float with wrapfig loaded no longer give a false "missing \item". [`f704f74`](https://github.com/EagleoutIce/satex-analyzer/commit/f704f74)
- `fix` **Unnumbered labels.** A `\label` before `\caption` now says its `\ref` prints nothing. [`f704f74`](https://github.com/EagleoutIce/satex-analyzer/commit/f704f74)
- `fix` **Empty title.** `\title{}` after `\title{Old}` now clears the title in the summary. [`388c2cc`](https://github.com/EagleoutIce/satex-analyzer/commit/388c2cc)
- `fix` **Legend braces.** pgfplots legends and error messages in TikZ matrix cells no longer raise false brace errors. [`22aa475`](https://github.com/EagleoutIce/satex-analyzer/commit/22aa475)
- `fix` **Unit reads.** `12pt` and `'90s` are no longer read as SI quantities. [`4eee3f6`](https://github.com/EagleoutIce/satex-analyzer/commit/4eee3f6)
- `fix` **Apostrophes.** `'twas` and `'em` are no opening quotes. [`4eee3f6`](https://github.com/EagleoutIce/satex-analyzer/commit/4eee3f6)
- `fix` **Appendix references.** `Appendix~\ref` to a section before `\appendix` is reported. [`4f943ea`](https://github.com/EagleoutIce/satex-analyzer/commit/4f943ea)
- `fix` **Script braces.** Math set from a macro body no longer flags every `_` in that macro's expl3 definition. [`42258c4`](https://github.com/EagleoutIce/satex-analyzer/commit/42258c4)
- `fix` **Malformed input.** A NUL byte or Latin-1 on stdin no longer stops the run. [`df52c48`](https://github.com/EagleoutIce/satex-analyzer/commit/df52c48)
- `fix` **Input error places.** Errors in an `\input` file are placed in that file, not at the `\input` line. [`df52c48`](https://github.com/EagleoutIce/satex-analyzer/commit/df52c48)
- `fix` **Load order.** babel after amsmath no longer gets a load-order warning, since the document's `\[` reads amsmath's meaning. [`3677607`](https://github.com/EagleoutIce/satex-analyzer/commit/3677607)
- `fix` **Quote language.** Quote rules and sentence-capital read the language each mark is set in, not the one at the end of the run. [`3677607`](https://github.com/EagleoutIce/satex-analyzer/commit/3677607)
- `fix` **Geometry kept.** unused-package no longer offers to delete a package such as `[margin=3cm]{geometry}` whose text width the page uses. [`3677607`](https://github.com/EagleoutIce/satex-analyzer/commit/3677607)
- `fix` **Order checks.** `cleveref must be loaded after hyperref` now carries a safe fix that moves the load, so `--fix` repairs it. [`3677607`](https://github.com/EagleoutIce/satex-analyzer/commit/3677607)
- `perf` **expl3 step loops.** `\int_step_inline` with an unknown bound forks a third less and keeps 40 % fewer slots. [`dae1a57`](https://github.com/EagleoutIce/satex-analyzer/commit/dae1a57)
- `perf` **Counting loops.** A nested `\loop` with an unknown bound settles about 60 times faster, from 53M steps to under 1M. [`2db8258`](https://github.com/EagleoutIce/satex-analyzer/commit/2db8258)
- `fix` **Bibliography model.** Plain style did not sort or set titles in sentence case, authoryear citations were empty, and `@string`, `#` and `crossref` were ignored. [`3a9d6f9`](https://github.com/EagleoutIce/satex-analyzer/commit/3a9d6f9)
- `fix` **Failed builds.** `satex compile` said "settled" and exited 0 when pdflatex failed and wrote no PDF. [`39e91b5`](https://github.com/EagleoutIce/satex-analyzer/commit/39e91b5)
- `fix` **TeX's stop.** Findings past TeX's fatal stop were reported, and the end of a run used satex's own words for an open group, `\iffalse` or `\endinput`. [`39e91b5`](https://github.com/EagleoutIce/satex-analyzer/commit/39e91b5)
- `fix` **Tool reruns.** BibTeX and makeindex did not rerun after a `.bst` edit, an edit to a dotted `.bib` name or an emptied index. [`39e91b5`](https://github.com/EagleoutIce/satex-analyzer/commit/39e91b5)
- `fix` **Pragmas in comments only.** A `%` inside verbatim or `\verb` could silence a file or set the engine, and a code list after `satex-disable` kept only its first code. [`ba444d3`](https://github.com/EagleoutIce/satex-analyzer/commit/ba444d3)
- `fix` **Subfiles, import loads.** `subfiles` and `import` were offered for deletion though the document calls `\subfile` or `\import`. [`ba444d3`](https://github.com/EagleoutIce/satex-analyzer/commit/ba444d3)
- `fix` **Includeonly references.** A reference into a chapter `\includeonly` leaves out was reported as undefined. [`ba444d3`](https://github.com/EagleoutIce/satex-analyzer/commit/ba444d3)
- `perf` **Reference rules.** Hand-written reference checks are up to 290 times faster on big documents, duplicate bibliography entries up to 55 times. [`db45497`](https://github.com/EagleoutIce/satex-analyzer/commit/db45497)
- `fix` **Fix loop.** `--fix` wrote a load after `\begin{document}` or above the class on a one-line preamble, and wrote the same line again each round. [`df91326`](https://github.com/EagleoutIce/satex-analyzer/commit/df91326)
- `fix` **Tie list.** Dropping `\ref` from `conventions.ties.before` did not stop the `\ref` findings. [`df91326`](https://github.com/EagleoutIce/satex-analyzer/commit/df91326)
- `perf` **Edits in arguments.** After an edit inside a macro's argument, the rest of the last run is reused once the run meets it again. [`c45c4fc`](https://github.com/EagleoutIce/satex-analyzer/commit/c45c4fc)
- `feat` **LuaTeX math.** The `\Umath` parameters are read, set and used for the size of formulas. [`dfe92f9`](https://github.com/EagleoutIce/satex-analyzer/commit/dfe92f9)
- `feat` **LuaTeX primitives.** All of them are modeled: attributes, directions, `\U…` math, `\toksapp`, `\luadef`, saved boxes and the rest. [`dfe92f9`](https://github.com/EagleoutIce/satex-analyzer/commit/dfe92f9)
- `fix` **LuaTeX and XeTeX formulas.** A formula with a plain letter had no known size. [`dfe92f9`](https://github.com/EagleoutIce/satex-analyzer/commit/dfe92f9)
- `feat` **Trace stepper.** `satex trace -i` is now a full screen with the document, each step and its state, and it also steps back. `i` opens the kernel's steps behind a step such as `\begin{document}`. [`ff526d1`](https://github.com/EagleoutIce/satex-analyzer/commit/ff526d1) [`f1f3df7`](https://github.com/EagleoutIce/satex-analyzer/commit/f1f3df7)
- `fix` **LuaTeX files.** `\input` under LuaTeX did not find a file the document itself wrote. [`1506441`](https://github.com/EagleoutIce/satex-analyzer/commit/1506441)
- `fix` **Accents and spaces.** The typeset text shows accented letters and drops spaces that `\unskip` removed. [`4790c53`](https://github.com/EagleoutIce/satex-analyzer/commit/4790c53)
- `fix` **Explained arguments.** `satex explain` listed keywords such as `plus` as arguments of a macro. [`96df164`](https://github.com/EagleoutIce/satex-analyzer/commit/96df164) [`0eccfc8`](https://github.com/EagleoutIce/satex-analyzer/commit/0eccfc8)
- `fix` **Column loops.** A loop in an output routine that tries one unknown height after the other ended only at the step limit. [`4790c53`](https://github.com/EagleoutIce/satex-analyzer/commit/4790c53)
- `fix` **Unclosed formulas.** A forgotten `$` is shown where the formula starts instead of at the paragraph's end. [`4790c53`](https://github.com/EagleoutIce/satex-analyzer/commit/4790c53)
- `fix` **Missing images.** The message says the image was not found and what to do. [`3859abd`](https://github.com/EagleoutIce/satex-analyzer/commit/3859abd)
- `fix` **Half-typed names.** A name being typed no longer counts as a use of itself, so `\t` offers `\textbf` first. [`bb3c740`](https://github.com/EagleoutIce/satex-analyzer/commit/bb3c740)
- `fix` **Closed files.** The editor kept the findings of a file after it was closed. [`36eada3`](https://github.com/EagleoutIce/satex-analyzer/commit/36eada3)
- `fix` **Broken settings.** A fault in `satex.yaml` is told in the editor, not only in the server's log. [`7ea03cf`](https://github.com/EagleoutIce/satex-analyzer/commit/7ea03cf)
- `fix` **Two columns.** Every document with `multicols` got false "Missing number" errors and took half a minute. [`2cc427c`](https://github.com/EagleoutIce/satex-analyzer/commit/2cc427c)
- `fix` **Labels and counters.** A label named like a counter or theorem was taken for it, so duplicate and undefined ones went unreported. [`1506441`](https://github.com/EagleoutIce/satex-analyzer/commit/1506441)
- `fix` **One error each.** A missing package showed as four errors in `satex compile`. [`be5a85d`](https://github.com/EagleoutIce/satex-analyzer/commit/be5a85d)
- `fix` **Missing chapters.** A missing `\include` file was not reported. [`9bb3cbc`](https://github.com/EagleoutIce/satex-analyzer/commit/9bb3cbc)
- `fix` **Repeated blocks.** The fix for repeated floats put their `[t]` into the text. [`2b0bd18`](https://github.com/EagleoutIce/satex-analyzer/commit/2b0bd18)
- `fix` **Tables with dashes.** Every table under `arydshln`, and `\cventry` of `moderncv`, gave a false "Missing {". [`b82a467`](https://github.com/EagleoutIce/satex-analyzer/commit/b82a467) [`97d7903`](https://github.com/EagleoutIce/satex-analyzer/commit/97d7903)
- `fix` **Numbers in columns.** A `\section` in `multicols` was taken for a number of the columns. [`2cc427c`](https://github.com/EagleoutIce/satex-analyzer/commit/2cc427c)
- `fix` **Empty citations.** `\cite{}` and `\cite{a,}` were not reported. [`9bb3cbc`](https://github.com/EagleoutIce/satex-analyzer/commit/9bb3cbc)
- `fix` **Own commands.** `explain` described a redefined `\bar` as the kernel's. [`3fef7ca`](https://github.com/EagleoutIce/satex-analyzer/commit/3fef7ca)
- `fix` **Misspelled ends.** `\end{documnet}` is told which name it means, and no second `\end{document}` is appended. [`3859abd`](https://github.com/EagleoutIce/satex-analyzer/commit/3859abd)
- `fix` **False alarms.** `unicode-math` gave a category code warning, links continued after a `%` were said to hold a space, and `2N` in a formula was taken for newtons. [`3859abd`](https://github.com/EagleoutIce/satex-analyzer/commit/3859abd)
- `fix` **Empty references.** An empty `\ref{}` gave no finding. [`9bb3cbc`](https://github.com/EagleoutIce/satex-analyzer/commit/9bb3cbc)
- `fix` **Overwritten document.** `satex lint --output` replaced the document itself when given its name. [`36eada3`](https://github.com/EagleoutIce/satex-analyzer/commit/36eada3)
- `fix` **Shared folders.** `satex compile` ran BibTeX on another document's `.aux` in the same folder. [`36eada3`](https://github.com/EagleoutIce/satex-analyzer/commit/36eada3)
- `fix` **Umlauts in names.** Files, packages and job names with non-ASCII letters were not found under pdfTeX. [`1506441`](https://github.com/EagleoutIce/satex-analyzer/commit/1506441)
- `fix` **UTF-8 errors.** Characters LaTeX does not know and invalid bytes in included files gave no finding under pdfTeX. [`ccfad81`](https://github.com/EagleoutIce/satex-analyzer/commit/ccfad81) [`7b91a14`](https://github.com/EagleoutIce/satex-analyzer/commit/7b91a14)
- `fix` **Lost output.** A full disk or a closed pipe still exited 0, and `--output` refused devices and pipes. [`36eada3`](https://github.com/EagleoutIce/satex-analyzer/commit/36eada3)
- `fix` **Skipped files.** An `\input` in skipped text was reported as never read. [`1506441`](https://github.com/EagleoutIce/satex-analyzer/commit/1506441)
- `fix` **Repeated labels.** Of a label set twice the first one named what a reference points to, and two labels in one `align` could be mixed up. [`1506441`](https://github.com/EagleoutIce/satex-analyzer/commit/1506441)
- `fix` **Error order.** The error that comes first in the document is listed first, and one error is no longer listed twice. [`4790c53`](https://github.com/EagleoutIce/satex-analyzer/commit/4790c53)
- `fix` **Missing project files.** The advice for a missing project file was to install it. [`ce2b1fe`](https://github.com/EagleoutIce/satex-analyzer/commit/ce2b1fe)
- `fix` **Lua errors.** `satex compile` did not list errors of Lua code in a LuaLaTeX build. [`412bdcf`](https://github.com/EagleoutIce/satex-analyzer/commit/412bdcf)
- `fix` **Settings ranges.** Values outside their documented range, such as `conventions.lengths.unit: furlong`, were accepted without a warning. [`7ea03cf`](https://github.com/EagleoutIce/satex-analyzer/commit/7ea03cf)
- `fix` **Formats after an update.** A prepared format of another TeX Live version made `satex compile` end without a PDF. [`1bdd38b`](https://github.com/EagleoutIce/satex-analyzer/commit/1bdd38b)
- `fix` **Piped documents.** `satex lint -f -` missed errors that the same text gave as a file. [`5d8aff4`](https://github.com/EagleoutIce/satex-analyzer/commit/5d8aff4)
- `fix` **Number errors.** Register numbers, category codes and character codes out of their range were not reported. [`5bfff68`](https://github.com/EagleoutIce/satex-analyzer/commit/5bfff68)
- `fix` **Package hints.** The fix for an unknown command could offer an old copy of a package or one that does not accept the options used. [`dd35af8`](https://github.com/EagleoutIce/satex-analyzer/commit/dd35af8)
- `fix` **Empty queries.** `satex query` and `satex trace` printed nothing at all when they found nothing. [`a0abf12`](https://github.com/EagleoutIce/satex-analyzer/commit/a0abf12)
- `fix` **Silent failures.** `satex install --format json` and `satex lint --output` exited 0 on a failed write, and `satex install` accepted unknown names. [`60f86d9`](https://github.com/EagleoutIce/satex-analyzer/commit/60f86d9)
- `fix` **Thread count.** `--threads 0` meant one thread instead of as many as fit. [`60f86d9`](https://github.com/EagleoutIce/satex-analyzer/commit/60f86d9)
- `fix` **Leftover watcher.** `satex compile --watch` left a second satex rebuilding the document after Ctrl+C. [`36eada3`](https://github.com/EagleoutIce/satex-analyzer/commit/36eada3)
- `fix` **Many documents.** Compiling many documents at once ran one analysis for each side by side and could use up the memory. [`36eada3`](https://github.com/EagleoutIce/satex-analyzer/commit/36eada3)
- `fix` **Report paths.** `--format github` and `--format sarif` named included files by absolute paths and did not escape commas or spaces. [`36eada3`](https://github.com/EagleoutIce/satex-analyzer/commit/36eada3)
- `fix` **Nested files.** More than 15 files open at a time, where TeX stops, gave no finding. [`5bfff68`](https://github.com/EagleoutIce/satex-analyzer/commit/5bfff68)
- `fix` **Zsh completion.** `satex completions install` ignored `ZDOTDIR`. [`60f86d9`](https://github.com/EagleoutIce/satex-analyzer/commit/60f86d9)
- `fix` **ConTeXt documents.** `satex compile` ran pdflatex on them, Lua and MetaPost code got typography findings and project files were read as LaTeX. [`514ba79`](https://github.com/EagleoutIce/satex-analyzer/commit/514ba79)
- `fix` **Wrong branch.** A macro called again with another letter could be given the result of its earlier calls. [`ced230f`](https://github.com/EagleoutIce/satex-analyzer/commit/ced230f)
- `fix` **Early stops.** Text cut at `limits.expansion_tokens` counted as complete, and an undefined command inside a number or a test ended the reading too early. [`97d7903`](https://github.com/EagleoutIce/satex-analyzer/commit/97d7903)
- `feat` **Option typos.** An unknown `--set` option names the nearest one. [`60f86d9`](https://github.com/EagleoutIce/satex-analyzer/commit/60f86d9)
- `feat` **Shorter output.** Findings no longer end with a hint which `satex` command to run next. [`b9643b5`](https://github.com/EagleoutIce/satex-analyzer/commit/b9643b5)
- `feat` **Summary environment.** `satex summary --format json` contains the environment. [`60f86d9`](https://github.com/EagleoutIce/satex-analyzer/commit/60f86d9)
- `perf` **Macro calls.** A macro called in the document text takes 19 to 38% less work, and a `\csname` inside another macro 27% less. [`9d8ccda`](https://github.com/EagleoutIce/satex-analyzer/commit/9d8ccda) [`e073a5d`](https://github.com/EagleoutIce/satex-analyzer/commit/e073a5d)
- `feat` **Costly images.** A new rule reports large transparent PNGs, which pdfTeX and LuaTeX compress again in every build. [`8652894`](https://github.com/EagleoutIce/satex-analyzer/commit/8652894)
- `feat` **Repeated tests.** A new rule reports a switch that is tested again inside its own arm. [`8652894`](https://github.com/EagleoutIce/satex-analyzer/commit/8652894)
- `fix` **Rule groups.** `package-after-preamble` is a correctness rule, and all rules are listed by number. [`3859abd`](https://github.com/EagleoutIce/satex-analyzer/commit/3859abd)
- `fix` **Shell completions.** `satex completions bash` in a terminal prints the one line to add to your shell's setup file, not the whole script. [`60f86d9`](https://github.com/EagleoutIce/satex-analyzer/commit/60f86d9)
- `fix` **Manual links.** Links to a package's documentation lead to the right manual more often. [`88b892d`](https://github.com/EagleoutIce/satex-analyzer/commit/88b892d)
- `fix` **Global settings.** A `\global\catcode`, and a local setting after a `\global` one, had the wrong value after the group. [`4790c53`](https://github.com/EagleoutIce/satex-analyzer/commit/4790c53)
- `fix` **Written text.** `\typeout` and `\write` lost backslashes, braces and doubled `#`. [`4790c53`](https://github.com/EagleoutIce/satex-analyzer/commit/4790c53)
- `fix` **Protected names.** `\the\noexpand\x` was taken for an endless loop, and everything after it was skipped. [`4790c53`](https://github.com/EagleoutIce/satex-analyzer/commit/4790c53)
- `fix` **Explain crash.** `satex explain` could crash under large classes, such as `beamer` with the Madrid theme. [`96df164`](https://github.com/EagleoutIce/satex-analyzer/commit/96df164)
- `fix` **Table cells.** A name `\let` to a space before `\multicolumn` gave a false "Misplaced \omit" error. [`4790c53`](https://github.com/EagleoutIce/satex-analyzer/commit/4790c53)
- `fix` **TeX errors.** Many rare errors went unreported, such as `\def 1`, an extra `\right`, a bad font size or an unbalanced `\write`. [`4790c53`](https://github.com/EagleoutIce/satex-analyzer/commit/4790c53) [`5bfff68`](https://github.com/EagleoutIce/satex-analyzer/commit/5bfff68)
- `fix` **Unclosed align.** An `align` without its `\end` gave three findings, one telling you to delete `\end{document}` and one to append it. [`4790c53`](https://github.com/EagleoutIce/satex-analyzer/commit/4790c53)
- `fix` **Hyphens in choices.** `satex query typeset` marked a hyphen inside `odd` where an undecided test sets one of two words. [`4790c53`](https://github.com/EagleoutIce/satex-analyzer/commit/4790c53)
- `fix` **Unknown arguments.** `satex explain` said that `\part` and `\sqrt` take no argument. It now gives the range it can tell, such as `0+`. [`0eccfc8`](https://github.com/EagleoutIce/satex-analyzer/commit/0eccfc8)

### Editors

- `fix` **Colour hover.** Hover names colour arguments by their role and explains `\begin`. [`72dd2b7`](https://github.com/EagleoutIce/satex-analyzer/commit/72dd2b7)
- `fix` **Offers on dead text.** Image, heading and frame offers also appeared in comments, listings and skipped code. [`4452bf8`](https://github.com/EagleoutIce/satex-analyzer/commit/4452bf8)
- `fix` **Citation keys.** Commands that only have `cite` in their name, such as `\citestyle`, completed citation keys. [`4452bf8`](https://github.com/EagleoutIce/satex-analyzer/commit/4452bf8)
- `fix` **Renaming keys.** Renaming a citation left its `.bib` entry behind, and renaming a label also renamed citations and counters of the same name. [`044d027`](https://github.com/EagleoutIce/satex-analyzer/commit/044d027)
- `fix` **Server robustness.** A malformed message ended the server, and changes of `satex.yaml` or of files on disk went unnoticed. [`36eada3`](https://github.com/EagleoutIce/satex-analyzer/commit/36eada3)
- `perf` **Idle server.** The server computes hovers ahead for at most 15 seconds, set by `lsp.ahead_ms`. [`36eada3`](https://github.com/EagleoutIce/satex-analyzer/commit/36eada3)
- `fix` **Findings after an edit.** An edit in an included file left old findings in the open main file, and spaces before the first command left a finding at its old place. [`044d027`](https://github.com/EagleoutIce/satex-analyzer/commit/044d027)
- `fix` **Jumps in packages.** A jump from an opened package or `latex.ltx` found nothing at first, or took minutes. [`759c4f6`](https://github.com/EagleoutIce/satex-analyzer/commit/759c4f6)
- `fix` **ConTeXt hover.** Commands were explained as LaTeX's. [`514ba79`](https://github.com/EagleoutIce/satex-analyzer/commit/514ba79)
- `fix` **Umlauts and emoji.** Links, color swatches and completions were shifted on lines with umlauts or emoji. [`80f6778`](https://github.com/EagleoutIce/satex-analyzer/commit/80f6778)
- `fix` **Signature help.** Nothing was shown with the cursor right before a closing brace. [`80f6778`](https://github.com/EagleoutIce/satex-analyzer/commit/80f6778)
- `fix` **Inline file.** Inlining an `\include` or `\subfile` changed the document. [`80f6778`](https://github.com/EagleoutIce/satex-analyzer/commit/80f6778)
- `perf` **Lazy managers.** Hovers and code lenses no longer build the whole bibliography or index manager just to offer a link. [`80f6778`](https://github.com/EagleoutIce/satex-analyzer/commit/80f6778)

### VS Code

- `fix` **Dead clicks.** "Manage bibliography…", "Definition history…" and "Page layout…" in a hover did nothing, nor did a click on a listed use or a command with no server. [`70cbf79`](https://github.com/EagleoutIce/satex-analyzer/commit/70cbf79)
- `fix` **Widget fixes.** A widget in an `\input` file lacked its package, a stale one wrote to the wrong place and the light bulb listed widgets twice. [`70cbf79`](https://github.com/EagleoutIce/satex-analyzer/commit/70cbf79)
- `fix` **Unsaved files.** Compile and trace read the files on disk without the unsaved changes. [`70cbf79`](https://github.com/EagleoutIce/satex-analyzer/commit/70cbf79)
- `feat` **Accessibility manager.** `satex: Manage…` and `satex: Open Widget…` open it. [`70cbf79`](https://github.com/EagleoutIce/satex-analyzer/commit/70cbf79)

### IntelliJ

- `fix` **Live settings.** A new path or memory limit only took effect after restarting the IDE. [`23ff7d0`](https://github.com/EagleoutIce/satex-analyzer/commit/23ff7d0)
- `feat` **Thread limit.** The settings limit the server's threads, 2 by default. [`23ff7d0`](https://github.com/EagleoutIce/satex-analyzer/commit/23ff7d0)

### Benchmarks

- `fix` **Slow measurement.** Published times were up to 45% too high because the benchmark switched on counters that normal runs do not use. [`9aa0de1`](https://github.com/EagleoutIce/satex-analyzer/commit/9aa0de1)
- `perf` **Package index.** Documents with different packages no longer rebuild each other's index of package contents. [`3c27ddf`](https://github.com/EagleoutIce/satex-analyzer/commit/3c27ddf)

## v0.2.10 (2026-12-17)

- `perf` **Faster builds.** Against v0.2.9 a run takes 19% less CPU, and an edit builds 1.4× as fast as with latexmk.

### Playground

- `fix` **Typing over a selection.** Words in commands, paste and triple-click replace the selection.
- `fix` **Edit colors.** Text typed since the last build keeps its link or text color.
- `fix` **Local files safe.** `satex gui` refuses chunked uploads, dangling links and deleting through a link.
- `fix` **Feature model buttons.** Only a `fm feature` preset shows them, and a child without a group says "no group".
- `fix` **Clicks while typing.** A click on text typed since the last build lands in that text.
- `fix` **Clicks on math.** Formulas, exponents, equation numbers and accents place the caret.
- `fix` **Typing beside units.** Typing next to `\qty`, `\num` or a footnote mark no longer shifts them.
- `fix` **BibTeX by URL.** Imports from ACM, Nature and other script-blocking sites work.
- `feat` **GitHub citations.** A repository URL imports its `CITATION.cff`, preferring the paper it names.
- `feat` **Reference search.** Typing a title or name lists matches from dblp, Crossref and GitHub.
- `fix` **Table editor.** The first click selects its cell, Tab and Enter move one cell.
- `fix` **TikZ handles.** The rotation line starts at the node, the grip leaves its text visible.
- `fix` **Drawing editor.** TikZpingus and other macro-drawn pictures open with their shapes.
- `fix` **Style questions.** At most one per visit, and "Never ask" means never.
- `fix` **Key families.** `\pgfkeys{/demo/.cd,…}` no longer shows up as a glossary entry.
- `feat` **Link targets.** Alt+click edits a link's text, "Edit link target…" its URL.
- `feat` **Library search.** `/search/` finds installed commands, environments, keys and manual text, typos too.
- `feat` **Color choices.** A new color goes here only, redefines the named color, or becomes a named color.
- `feat` **Pingu previews.** Completion of a `\pingu` key shows the pingu wearing it.
- `feat` **Move text.** Drag a selection in the PDF, or a section in the outline, to move its source.
- `feat` **Inline a file.** Refactor inlines an `\input` file, splits a section into a file, renames files.
- `feat` **Move to file.** Refactor moves a selection into a new file behind `\input` or `\include`.
- `feat` **CSV columns.** The import picks columns, or keeps the file for `pgfplotstable`.
- `feat` **Keyboard selection.** Shift with arrows, Home or End extends a PDF selection.
- `feat` **TikZ in Typeset.** Rotated, scaled, sloped, dashed, clipped and inline `\tikz` drawings render.
- `feat` **Rotated text.** Typeset renders `\rotatebox` and `\scalebox` content turned and scaled.
- `feat` **Console control.** Running commands show their time, can be stopped, and queue the next.
- `perf` **Big documents.** A keystroke in a 300-page document costs less than half as much.

### Command line

- `fix` **`satex gui` from crates.io.** The crate ships the page files, no checkout needed.
- `fix` **Piped output.** `satex compile | head` exits quietly instead of panicking.
- `fix` **Filled glossaries.** `satex compile` runs makeglossaries, so `\printglossaries` is filled.
- `fix` **Clearer compile view.** Compact, labelled rows that fit any terminal size, down to one line.
- `fix` **Every tool.** `satex compile` also runs nomencl, bib2gls, each imakeidx index and each multibib BibTeX.
- `fix` **No stray `.fls`.** Resumed passes write the job's `.fls`, not a `pdflatex<pid>.fls` in the project.
- `fix` **Aligned passes.** Every pass row starts its file names in the same column.
- `fix` **Tool failures.** A missing Biber or a `.bib` it cannot read is an error of the build, in every output.
- `fix` **Compile findings.** The build lists only the findings in your own files, as `satex lint` does.
- `fix` **Missing packages.** A package no distribution ships is an error, not "everything is installed".
- `fix` **Moved main file.** A main file moved away pauses the watch until it is back, with no failed build.
- `fix` **Preamble formats.** A hung or failed format build is stopped and retried, three times per preamble, and its errors are kept in a log.
- `fix` **Narrow header.** On a narrow terminal the time of the last build yields to the title.
- `fix` **Error columns.** Build errors point at the column TeX stopped at, not at column 1.
- `fix` **First steps.** A bare `satex` ends with the commands to run next.
- `perf` **Tools side by side.** Index, glossary and bibliography tools start together.
- `feat` **Lints in compile.** `satex compile` lists what `satex lint` finds below TeX's messages.
- `feat` **Build files.** The files pane lists every file of the job, `.bbl`, `.blg` and Biber errors included.
- `feat` **Last build time.** The header shows how long the last build took and when it ended.
- `feat` **Measured releases.** Each release runs both benchmarks and adds its gains to its notes.
- `feat` **Cut-off builds.** A build stopped mid-pass is noticed by the next one, which remakes the files it was writing.

### Analysis

- `fix` **Tagged documents.** No false "sequence misused" error from `tagpdf`.
- `fix` **Odd input files.** BOMs are ignored, NUL bytes and empty main files are reported.
- `fix` **Undefined expl3 names.** `\prop_bogus:Nn` is an error now, not silently skipped.

### Lints

- `fix` **Hidden errors.** A missing image no longer hides a misspelled `\includegraphics` key.
- `fix` **Package suggestions.** "Load X" only when X defines the name, no more stray pdfpages.
- `fix` **Eaten spaces.** A command inside a word, as in `Gr\"u{}\ss e`, is no longer "fixed" into two words.
- `fix` **XeLaTeX fonts.** A font found by name, as in `\setmainfont{DejaVu Serif}`, no longer gives false errors.
- `fix` **Bookmark fixes.** Headings of math alone get the `\texorpdfstring` fix, and text already wrapped is left as it is.
- `feat` **Bookmark text.** A PDF bookmark that drops math or `\\` gets a `\texorpdfstring` fix.

### VS Code

- `fix` **No fold markers.** `% #region` and other `docs.comment_markers` lines are not documentation.
- `fix` **Jumps in the kernel.** Ctrl+click inside `latex.ltx` or a package finds definitions again.
- `feat` **Option docs.** Package options and keys show their manual text, e.g. graphicx, KOMA, TikZpingus, fancyqr.

### Editor

- `fix` **Placement card.** A key list such as tcolorbox's `[title=Hi]` is no longer edited as float placement.
- `fix` **Option hovers.** Options a package declares as keys, such as hyperref's `colorlinks` or xcolor's `dvipsnames`, show where they are declared.
- `fix` **No lost edits.** `satex gui` never saves over a file another program changed on disk.
- `fix` **Table rows.** A row added under a header goes below its rule.
- `fix` **Colour packages.** Colouring text no longer adds `color` when xcolor or TikZ is loaded.
- `fix` **Hover after a jump.** A Ctrl+click into another file no longer fails on a stale hover.
- `fix` **Bibliography search.** Arrow up from the search field picks the last result.
- `fix` **Resumed recorder.** A build resumed from a snapshot lists every file it read in its `.fls`.
- `fix` **Web links.** Ctrl+click on a `\url` or `\href` address opens it.
- `perf` **Chapter snapshots.** `satex compile` resumes at the `\input` before an edit, or a few hundred lines before it, about 5 times faster.

## v0.2.9 (2026-12-16)

### Playground

- `feat` **Tags layer.** View draws each tag on the page, figures without alt text in red.
- `feat` **Tagging example.** `tagging.tex` replaces `drawing.tex`.
- `fix` **Tagged PDFs.** Compile in the browser has the files tagging needs, also with downloads off.
- `fix` **ConTeXt builds.** Compile in the browser sets ConTeXt documents, with MkII.
- `fix` **Build errors.** A failed build's message no longer covers menus, and one click allows downloads.

### Lints

- `fix` **Tagged documents.** No false "missing `\end{document}`" where the document has one.
- `fix` **Tagged paragraphs.** Their text stays known, and runs are much shorter.
- `fix` **Alt text.** The playground reports every tagged picture without it.

### Site and docs

- `fix` **Benchmark figures.** Every percentage compares the same documents, and the compile times are those of 0.2.8.
- `fix` **Version on phones.** The header shows it there too.
- `fix` **Hover cards.** `\alphalph`, `\uncover` and similar have one, undefined names none.
- `docs` **Shorter changelog.** Every entry is a banner and one sentence.

## v0.2.8 (2026-12-16)

### Editor and playground

#### Typing in the PDF

- `feat` **Movable PDF.** The PDF left of the editor, or in a tab of its own.
- `fix` **Typing in lists.** The preview keeps up in new lists and sums.
- `feat` **Tags view.** Shows the structure tree of a tagged PDF and marks figures without alt text.
- `fix` **Tab indents.** Tab enters a tab.
- `feat` **Auto-compile.** Auto-compile is on by default.
- `fix` **Look-ahead citations.** Citation commands that look ahead.
- `fix` **Completion order.** Completion prefers the name you began.
- `fix` **Kept layout.** The layout survives a reload.
- `feat` **Locate in PDF.** Alt+click in the editor scrolls the PDF to that place and marks it.
- `fix` **Precise PDF clicks.** Clicks and selections in the PDF land on what you meant.
- `fix` **Steady PDF.** The PDF keeps its place and its look while you type.
- `fix` **Closer toolbars.** The forest toolbar and TikZ grips sit closer to their node.
- `feat` **Live typesetting.** Editor edits typeset live.
- `feat` **Own shortcuts.** `playground.shortcuts` binds keys to actions.
- `feat` **Crop and bend.** Crop an image and bend a TikZ line on the page.

#### Editor and widgets

- `fix` **Length fields.** Length and size fields accept every TeX unit.
- `fix` **Symbol drawing.** Drawing a symbol finds the everyday ones.
- `fix` **Steady zoom.** Zooming in the PDF keeps the place.
- `fix` **Text block layer.** The text block layer shows the page's text area.
- `fix` **Smaller widget fixes.** Menus, style toggles and the TikZ grid button do what they say.
- `fix` **Other repositories.** Findings appear for a document of another repository.
- `fix` **Display fixes.** Font rows, the prompt and macro arguments display correctly.
- `fix` **Arrow tips.** Arrow tips on the drawing canvas stand at the end of their edge.
- `fix` **Turned nodes.** Turned TikZ nodes show their turn.
- `fix` **Gutter right click.** A right click on a gutter mark only opens the context menu.
- `fix` **Alignment title.** An align environment's dialog is titled "Edit alignment".
- `fix` **Beamer frames.** A beamer frame in Typeset shows its items from the left and its title first.
- `fix` **Key chips.** Key chips no longer cover words.
- `fix` **Contents lines.** Contents and list lines are marked as read back from build files.
- `fix` **Line handles.** The + on a hovered TikZ line stays under the pointer.
- `fix` **Math symbols.** Math symbols show as their characters.
- `fix` **Table buttons.** A table's × buttons stay reachable.
- `fix` **Card sources.** Cards say which sources were asked.
- `fix` **Odd names.** A name with a byte that is no UTF-8 prints escaped.
- `fix` **Primitive cards.** Site cards say what a primitive does.
- `fix` **Formula typing.** Typing in a displayed formula no longer refuses.
- `fix` **Steady rebuilds.** A rebuild no longer moves the pages you scrolled.
- `fix` **Bend points.** A + click on a TikZ line shows the new bend point.
- `fix` **Arrow ends.** Arrows meet turned nodes.
- `fix` **Figure graphics.** A graphic in a figure stays in the figure.
- `fix` **Read-only folders.** A read-only project folder says what it could not create.
- `fix` **Table syntax.** The table dialog reads `\tabularnewline` rows and `w{c}{3cm}` columns.
- `fix` **Alignment menus.** No "Edit table" on `alignat{2}` or an `align` whose next line opens with a group.
- `fix` **Two settings.** Two settings changed at once both stay.
- `fix` **Input completion.** `\input{` offers the project's files.
- `fix` **Tree renames.** A file name typed in the tree survives the findings.
- `feat` **Possible text.** The Typeset view shows text that only some paths typeset by default.

#### Site and landing page

- `fix` **Complete projects.** `satex gui` builds and opens projects more completely.
- `fix` **Project root.** The root of a project is the thesis, not a figure beside it.
- `fix` **Playground start.** The playground starts and runs in the browser.
- `fix` **Picker fixes.** Number clicks, colour pickers and package completion are fixed.
- `fix` **Environment cards.** The site card of an environment no longer shows its start macro's copy.
- `feat` **Project search.** Go to a file and search the project.

### Findings and lints

#### While a run goes on

- `fix` **Cached packages.** A package served from a cache keeps all it found.
- `fix` **Error places.** Errors are reported where they stand.
- `fix` **LuaTeX setup.** LuaTeX documents lint right without a `luatex` on `PATH`, so in the playground too.
- `fix` **Busy completion.** Completion of math commands and references works while a run is busy.
- `fix` **Kernel builds.** Kernel builds always end and name what is missing.
- `feat` **Lint watch.** `satex lint --watch` lints again at every change of a file the run read.
- `feat` **One progress bar.** A command on a terminal shows one bar for all of its work.
- `feat` **Live findings.** Findings appear while a long run goes on.
- `perf` **Cheaper reruns.** Reruns after an edit are cheaper.

#### Rules

- `fix` **Color names.** `low-contrast-color` names each color once.
- `fix` **Style question.** The question about a project's style is asked of its root document.
- `fix` **Note labels.** Labels in margin and column notes are found.
- `fix` **Document language.** `tagging-without-language` sees a language set later.
- `fix` **Tagging code.** `package-load-order` leaves the kernel's tagging code alone.
- `fix` **URL parameters.** `malformed-url` leaves a macro's parameter alone.
- `fix` **Unprinted text.** Text that never reaches the page gets no contrast finding.
- `fix` **Package offers.** An undefined name offers every installed package that defines it.
- `fix` **Dependency file.** `lint --fix` adds a missing package to the dependency file once.
- `fix` **Lemma references.** `bare-reference` leaves `Lemma~\ref{l}` alone.
- `fix` **Alt text.** `graphic-without-alt` says what it covers.
- `fix` **Wiki links.** The wiki no longer links an ISO clause into tex.web.
- `feat` **Test phases.** `tagging-testphase` reports test phases the LaTeX in use no longer loads.
- `feat` **Package advice.** `package-successor` follows the LaTeX team's advice.
- `feat` **Needless long.** `long-without-arguments` reports a `\long\def` that takes no arguments.
- `feat` **ACM descriptions.** acmart's `\Description` becomes alternative text.
- `feat` **Link checks.** Link rules check URLs and DOIs.
- `feat` **Package clones.** `satex clones` finds code copied between TeX packages.

### Compile

#### Builds

- `fix` **Output folders.** `satex gui` shows the PDF of a project with its own output folder.
- `feat` **Set as root.** "Set as root" in `satex gui` stays.
- `fix` **Breakable boxes.** Breakable `tcolorbox`es no longer stall the analysis.
- `fix` **Prompt PDF.** `satex gui` shows a finished PDF at once.
- `fix` **Same PDF.** A build on the preamble's format gives the PDF LaTeX gives.
- `fix` **Page lookup.** `satex gui` finds the pages of the last `cargo playground`.
- `fix` **Terminal output.** One writer on the terminal at a time.
- `fix` **Build status.** A long document no longer stands at "compiling" after its PDF is done.
- `fix` **Preamble formats.** Preamble formats dump where pdflatex builds.
- `fix` **Parallel builds.** Builds of one document and of one user do not collide.
- `fix` **Cut code.** No false errors from cut or widened code.
- `fix` **Exact replays.** Replays keep the facts a full run records and steps count right.
- `fix` **Command fixes.** `satex explain`, `satex cache status` and latexmkrc are read right.
- `feat` **Build progress.** `satex compile` says what the build does, and `--watch` rebuilds on each change.
- `feat` **Full-screen builds.** `satex compile --tui` shows a full-screen overview, the default of `--watch`.
- `feat` **Memoized pictures.** The board shows the format's state, and `compile.memoize` is applied to TikZ pictures.
- `feat` **Build view.** `satex compile` opens a full-screen view on a terminal.
- `perf` **Lighter start.** A run starts with less of the kernel.
- `perf` **Lighter loop.** The expansion loop does less bookkeeping.
- `perf` **Call effects.** Kept call effects cost less to record.
- `perf` **Cache settings.** Settings that change nothing in a cache no longer rebuild it.
- `perf` **Resumed reruns.** Build reruns resume far more often and from less work.
- `perf` **Skipped work.** Builds skip work that cannot change the output.
- `perf` **Chapter rebuilds.** An edit in one chapter rebuilds from that chapter on.

#### Reruns

- `fix` **Separate projects.** A package's cache no longer leads one project to another's files.
- `fix` **Ending reruns.** Reruns end that did not end before.
- `fix` **Sound reuse.** Reruns reuse caches and resumed states only where they hold.
- `fix` **Kept states.** A run cut by a budget keeps its states on disk.
- `feat` **Build files.** Build files are read back more exactly.
- `feat` **Statistics.** New statistics and tools.
- `perf` **Body reruns.** Reruns go on from the last run's state in the body, too.
- `perf` **Timely reruns.** A rerun that may rejoin is started while time is left.
- `perf` **Smaller checkpoints.** Checkpoints are 4 to 8 times faster to write and 60 % smaller.

### Analysis

#### Speed

- `perf` **Freed memory.** Long runs keep the memory they free.
- `fix` **Replay state.** Replays keep local, global and group state right.
- `fix` **Complete graph.** The graph is complete when calls are reused.
- `fix` **Sound caches.** Caches are used only where they hold.
- `fix` **Stack independence.** Results no longer depend on the stack.
- `perf` **Faster rules.** The lint rules take about an eighth of their former time on running text.
- `perf` **Cheaper commands.** Plain text and common commands cost about 3 to 9 % fewer instructions each.
- `perf` **Paragraph replays.** Paragraphs, lists and alignments replay.
- `perf` **More replays.** More kinds of calls keep and replay their effects.
- `perf` **Better replays.** Replays are cheaper and fewer bad ones are recorded.
- `perf` **Fast path.** The fast path of the expansion loop runs in more places.
- `perf` **Kernel cache.** The kernel cache builds faster and is smaller.
- `perf` **Shared caches.** Caches are reused across documents and settings.
- `perf` **Faster start.** A run starts faster and uses less memory.
- `perf` **Fewer forks.** Unknown numbers and project files fork less.
- `perf` **Build tools.** Build tools for speed.

#### Loops and values

- `fix` `TL ≥ 2022` **Own paragraph ends.** A redefined `\par` runs where a box ends a paragraph.
- `fix` **Infinite shrinkage.** Infinite glue shrinkage in a paragraph or a split box is reported.
- `fix` **Loop ends.** Loops and recursion end where TeX ends them.
- `fix` **False errors.** Fewer false errors from unknown values.
- `fix` **Paragraph sizes.** Paragraphs keep a known size.
- `fix` **Sizes and order.** biblatex's list order and formula sizes are right.
- `fix` **Cache states.** Package caches serve only the state they were recorded in.
- `fix` **LuaTeX values.** LuaTeX values for kerns, font parameters and `tex.*` are set.
- `fix` **Page forks.** `\ifcsname` over a page number and written lines apart in a group fork less.
- `fix` **Line breaking.** Line breaking of unknown paragraphs is known.
- `fix` **Text sizes.** Sizes of math and text match TeX.
- `fix` **Slices.** `satex slice` ends on any graph and keeps `\begin{document}`.
- `perf` **Fewer paths.** Joins keep paths few.

### Smaller fixes

- `fix` **Files without extension.** `\input{notes}` reads a file named `notes` where there is no `notes.tex`.
- `fix` **Tidier pages.** The file tree and the landing page are tidier.
- `fix` **Run fixes.** Small fixes while a run goes on.
- `fix` **Small build fixes.** Warm engines end in time, and `.latexmkrc` comments are no values.
- `fix` **Smaller analysis fixes.** Progress counts, stops and pgfmath bounds are right.
- `fix` **Release steps.** Release steps are repeatable and honest.
- `fix` **Wrong settings.** A `satex.yaml` setting of the wrong type is named and dropped alone.
- `fix` **Small memory limits.** A memory limit too small to run is a sentence.
- `fix` **Missing TeX.** `satex compile` without TeX on the PATH reports that TeX is missing.
- `fix` **Cache details.** `satex cache show NAME` of an uncached package names only that package.
- `fix` **Clear output.** The inspection commands print what they mean.
- `fix` **Spaces in names.** A document with a space in its file name no longer raises "Missing \begin{document}".
- `fix` **Unknown requests.** An unknown request to the language server gets `MethodNotFound`.
- `fix` **Failed builds.** The playground's failed build says how `satex compile` ended.
- `fix` **Compact format.** `--format compact` prints one whole line per finding.
- `fix` **Missing files.** A missing file is reported without `(os error 2)`.
- `fix` **Quiet terminals.** `satex compile --tui` shows its board on terminals that never answer the cursor query.
- `fix` **Own logs.** Each `satex gui` has its own log.
- `fix` **Misspelled rules.** A misspelled rule in `lint_off` is named.
- `fix` **Byte order marks.** `DEPENDS.txt` with a byte order mark is read right.
- `fix` **Dependency order.** `lint --fix` adds a missing dependency before another package's lines.
- `fix` **Failing scripts.** A failing `build.lua` is named.
- `fix` **Warm engines.** A warm pdfTeX engine ends with its reaper.
- `feat` **Smaller changes.** Dependency rules say when the file is not satex's to edit.
- `docs` **Linked benchmarks.** The compile benchmarks are linked, not quoted.

### Security and projects

- `feat` **Security rules.** New security rules `foreign-read` and `runnable-write`.
- `fix` **Project settings.** A project's `satex.yaml` no longer decides what runs or where satex writes.
- `fix` **Own settings.** `ignore_other_configs` keeps what only you set.
- `fix` **Build permission.** Previews and builds run only what you allowed.
- `fix` **Local servers.** The local page servers answer their own page only.
- `fix` **Safe text.** Document text cannot act as live content or as terminal control.

## v0.2.7 (2026-11-25)

### CLI

- `feat` **Incremental builds.** `satex compile DOCUMENT` and `--incremental`.
- `fix` **ARM binary.** The Linux ARM binary builds again.

## v0.2.6 (2026-11-25)

### Site

- `feat` **Offline examples.** The playground's examples compile without a download.
- `feat` **Font samples.** The font picker offers what the engine can set, each with a sample.
- `fix` **Showcase recording.** The showcase videos are recorded on an idle machine only.
- `fix` **Command echo.** A command typed into the PDF echoes what it typesets.
- `fix` **Date clicks.** A click on the date of a title page puts the caret into `\date`.
- `fix` **Steady cards.** A finding's hover card no longer flickers while runs come and go.
- `fix` **Hover controls.** Controls that show on hover keep their place.
- `fix` **Page selection.** The PDF bar's page selection looks like the bar's other buttons.
- `perf` **Benchmark results.** The benchmark page shows the results for 0.2.5.
- `fix` **Empty cells.** A click into an empty table cell in the PDF puts the caret there.
- `feat` **Rows and columns.** Rows and columns change from the PDF and the Typeset view.
- `feat` **Compile numbers.** The landing page's compile numbers.
- `feat` **Paragraph cells.** Typing in a table wraps paragraph cells.
- `feat` **Cell typing.** Typing in a table cell moves the whole table at once. [`23e17a3`](https://github.com/EagleoutIce/satex-analyzer/commit/23e17a3)
- `feat` **Compile benchmarks.** Compile benchmarks: `satex compile` against latexmk and plain engine runs.
### VS Code

- `fix` **Server restart.** A server restart no longer fails with "command 'satex/query' already exists".

### LSP

- `fix` **Server exit.** The language server exits when its editor is gone.
- `perf` **Lazy samples.** Math font samples are drawn only when the font view asks for one.
- `perf` **Paragraph reuse.** Typing into a paragraph between generated text reuses the rest of the last run.
- `feat` **Math commands.** A math command typed in text is set in math.
- `feat` **Ignore buttons.** Every finding offers "Ignore here" and "Ignore rule".
- `fix` **Preview storage.** TikZ previews are kept per installation.
- `fix` `TL 2019` **Older dvisvgm.** TikZ previews draw with TeX Live 2019's dvisvgm, which has no `--exact-bbox`.
- `fix` **Preview cache.** TikZ previews are kept in the run's cache directory.
- `perf` **Local analysis.** A word typed into a paragraph of a long chapter is analyzed in its paragraph.
- `perf` **First word.** The first word typed at a place no longer waits for the text before it.
- `perf` **Quick typing.** A typed character no longer waits for the last one's findings.
- `fix` **Alias hovers.** An alias's hover shows its manual once mined.
- `fix` **Caption completion.** `\caption` completes with its shape.
- `fix` **Chapter root.** A chapter whose root stopped at a budget keeps its root.
- `perf` **Provisional findings.** Each build run's findings reach the editor at once, marked provisional.
- `fix` **Command shapes.** Completions show a command's whole shape.
- `fix` **Unknown digits.** Editors: a name built around unknown digits is the same name after an edit.
- `fix` **Open files.** Editors read the open `.bib` and root, not the files on disk.
- `fix` **Fresh findings.** Editors: an edited `.bib` or a commented-out `\include` gives the findings a fresh lint gives.
- `perf` **Faster edits.** Playground edits about a fifth faster again.
- `perf` **Faster findings.** Edits in the playground show findings twice as fast.
- `fix` **Changed files.** Editors rerun when a file the document reads changes on disk.
- `fix` **Current findings.** Editors: findings follow edits, closes and reopens.

### Compile

- `fix` **Downloads return.** Compile in the browser finds packages again after downloads were switched off.
- `fix` `TL 2019` **Older latexmk.** `satex compile` rests on TeX Live 2019.
- `perf` **Warm builds.** `compile.warm` is on by default on Linux.
- `perf` **XeLaTeX builds.** XeLaTeX builds make the PDF once, at the end.
- `perf` **Prompt return.** `satex compile` returns with the PDF.
- `perf` **No draft pass.** `satex compile` runs no draft pass and never waits for the preamble format.
- `fix` **Process group.** A build ends whole when a newer one replaces it.
- `perf` **Explained logs.** `satex compile` runs the analysis only for log messages it can explain.
- `fix` **Package count.** The progress bar counts packages built into caches, not only those loaded from them.
- `perf` **PDF first.** `satex compile`: the PDF first, the analysis only where a message needs it.
- `feat` **Memoize externs.** memoize: `satex compile` extracts memoize's externs itself.

### CLI

- `feat` **Package updates.** `satex updates` says which loaded packages have a newer release, and what changed in it.
- `fix` **Kernel declarations.** `satex explain` places a kernel command at its declaration.
- `fix` **Slice files.** `satex slice` run from the document's folder embeds each local file once, under its relative name.
- `fix` **Bare lines.** A position may be a bare line.
- `fix` **Chapter files.** `satex -f chapter.tex` reads a chapter through the document that `\input`s it.
- `fix` **Set anywhere.** `--set` before the command and after it both apply. [`23e17a3`](https://github.com/EagleoutIce/satex-analyzer/commit/23e17a3)

### Analysis

- `perf` **Bibliography order.** A bibliography after its citations settles a run sooner.
- `feat` **Widening limit.** `limits.build_widen_after` names the build run after which changing lines are widened.
- `fix` **Beamer pictures.** A beamer slide repeats a picture exactly.
- `fix` **Cached reports.** A run served from the package cache reports what a run that reads the packages reports.
- `fix` **Stack stops.** A run that ran out of Rust stack is not cached.
- `perf` **Nested packages.** A package that loads other packages replays whole from its cache.
- `fix` **Budget cuts.** A line-budget cut inside library code drops the whole call. [`23e17a3`](https://github.com/EagleoutIce/satex-analyzer/commit/23e17a3)
- `fix` **Cache keys.** The kernel cache is keyed on the settings that change what it holds.
- `fix` `TL ≤ 2021` **Creation date.** `\creationdate` under an older XeTeX may print more than the date.
- `fix` **Defined names.** The names a file defines are found again for other definers.
- `fix` **Paragraph shapes.** `\parshape` with an unknown count stays within the budgets.
- `fix` **Bounded probes.** A lint probe is bounded by steps, not the clock.
- `fix` **TeX Live choice.** Without a configured year, satex reads the TeX Live on `PATH`.
- `perf` **Forked calls.** A call that forked learns its effect even where its runs wrote different names.
- `fix` **Variable kinds.** A widened expl3 variable keeps the form of its kind.
- `fix` **LuaTeX fonts.** LuaTeX finds a font by its name.
- `fix` **Moved lines.** A package cache stays served when lines above the load move.
- `fix` `TL 2019` **Class caches.** A class whose last line inputs a project file is cached to its end.
- `fix` `TL 2019` **Repeated options.** Options of a repeated load reach the option-clash check on TeX Live 2019.
- `fix` `TL 2019` **Unicode symbols.** `\{` and other symbols work under TeX Live 2019.
- `fix` **Log reading.** `\openin` of the job's log is not at its end.
- `fix` **Glyph names.** `\XeTeXglyphname` on a TFM font leaves the number unread.
- `fix` **Digit widths.** A digit slice open to the end of a number has no known width.
- `fix` `TL 2019` **Biber dates.** Biber's `datatype=date` constraint no longer flags dates.
- `fix` `TL 2019` **Package completion.** Package completion works on TeX Live 2019.
- `fix` **Error count.** A replayed package load counts its errors toward TeX's hundred.
- `fix` `TL 2022` **Job log.** The job's log exists while the job runs.
- `fix` `TL 2022` **Cut kernels.** A kernel cut by `limits.format_steps` no longer leaves its files to the document.
- `perf-fix` **Opened packages.** A package the document or kernel opens before loading it is cached again.
- `fix` **File opening.** `\openin` only opens a file, and its text is read at the first `\read`.
- `perf-fix` **Open streams.** A package that opens its own stream is served from its cache.
- `fix` **Engine primitives.** satex asks the installed engine which primitives it has.
- `fix` `TL ≤ 2022` **Repeated packages.** Older kernels report a repeated `\usepackage` and its option clash.
- `perf` **Bounded memory.** The call memo is bounded by bytes.
- `feat-fix` **Time limits.** `limits.seconds` defaults to 600.
- `fix` **Joined texts.** A walk through joined texts no longer hangs inside one step.
- `fix` **Cut recursion.** A cut recursion no longer hangs counting what the dropped text would close.
- `fix` **Accented keys.** A key with non-ASCII letters matches its `.bib` entry under pdfTeX.
- `fix` **Braced cells.** siunitx `S` columns with braced cells (`{B}`) no longer give false errors.
- `fix` **Own labels.** A label that a macro or a `\foreach` refers to itself is no longer reported as never referenced.
- `fix` **Unknown names.** A `\csname` name with an unknown character keeps every possible meaning.
- `fix` **Outer names.** An `\outer` name in a macro's argument gives TeX's one error.
- `fix` **ACM papers.** ACM papers end again, in seconds.
- `fix` **Page tests.** A test assumed while a page is made teaches no value.
- `fix` **Cold classes.** No false "loaded after `\begin{document}`" (P001) for a class on a cold cache.
- `fix` **Two-column pages.** Two-column classes ship the page at `\clearpage`.
- `fix` **Ignored tokens.** Tokens TeX ignores before a command no longer change the findings.
- `fix` **Cache time.** Building package caches no longer counts toward `limits.seconds`.
- `fix` **Long assignments.** Long assigning code no longer aborts on memory.
- `fix` **Last allocation.** A run past `limits.memory` stops with a report, not an abort.
- `feat` **Nesting limit.** `limits.nesting` bounds how deeply steps nest.
- `fix` **Unclosed arguments.** An argument the document begins and never closes is an error.
- `fix` **Negative numbers.** A negative integer's printed digits stay in its own range.
- `fix` **Bounded logs.** A long run's logs of raised findings and memo uses stay bounded.
- `feat` **Undecided sites.** `-vv` names the sites with the most undecided choices.
- `fix` **Nested expressions.** A deeply nested `\numexpr` no longer overflows the stack.
- `fix` **Graphic folders.** A graphic named with a folder is found in the TeX installation.
- `perf` **Repeated calls.** A thesis with unknown box sizes and marks replays its repeated calls.
- `perf` **Name lookups.** `\csname` of wholly unknown text no longer walks every known name.
- `fix` **Stopped Lua.** A Lua run that stops leaves what its rest would have written unknown.
- `fix` **Package index.** The package index reads the code files a package inputs, and ltcmd's environments.
- `fix` **Undecided names.** No "`\` is never used" for a name the run could not decide.
- `fix` **ACM errors.** No false errors on ACM (acmart) documents.
- `fix` **Build rounds.** A build file read back line by line sends the build round again.
- `fix` **Long paragraphs.** A paragraph too long to record is reported.
- `fix` **Kept braces.** A loop cut at the start of an expansion keeps the braces the scan copied.
- `fix` **Lua outcomes.** A Lua run that stops at a test of an unknown value and wrote nothing runs once per outcome.
- `fix` **Nested choices.** The cover of nested one-of texts is bounded.
- `fix` **Loop bound.** One of several texts counts as its longest text in a loop's pass bound.
- `fix` **List limit.** Reaching `limits.list_items` is reported.
- `perf` **Resumed edits.** Edits in large documents resume at the edit and meet the last run.
- `fix` **Dimension bounds.** A printed dimension read back keeps its bound.
- `fix` **Argument ends.** The rest of an argument that ended inside one of several texts keeps their control sequences.
- `fix` **Resumed names.** A name built around unknown digits is spelled alike after a resume.
- `fix` **Listed names.** Unknown text that lists command names is never taken for one name.
- `fix` **Endless recursion.** Endless recursion is TeX's "capacity exceeded" error.
- `fix` **Cache parameters.** Package caches are parameterized by the clock and the job name.
- `fix` **Missing braces.** Missing braces after `^`, `_`, `\sqrt`, `\bar` and `\left` are errors.
- `perf` **Hyphenation.** Hyphenation finds a word's points once per pattern set.
- `perf` **Macro calls.** Macro calls allocate a third less.
- `perf` **Table lookups.** Typesetting reads font and code tables without building their names.
- `perf` **Call sites.** Macro calls look up their site in one probe.
- `fix` **Approximated ends.** A doubtful missing `\end{document}` is a note, never an error.
- `fix` **Cache dates.** Package caches never replay another date.
- `fix` **Split arms.** Arms that leave the input at different places are followed.
- `perf` **Kernel build.** Cold kernel build 5% fewer instructions, big documents 2–3%.
- `perf` **Font lookups.** Typesetting no longer looks up the font file per character.
- `fix` **Refused forks.** An argument end the fork limit refuses is still covered.
- `fix` **Lua state.** A stopped `\directlua` keeps the other paths' Lua state.
- `fix` **Integer products.** fp products of unknown integers keep their values.
- `fix` **Loop bounds.** Package caches are no longer keyed by open `\read` streams through loop bounds.
- `fix` **Digit runs.** An unknown run of digits is no longer one argument.
- `perf` **Stable numbers.** Numbers satex names stay the same across edits.
- `fix` **Later arms.** After a refuted arm, the later arms of the same choice are still run.
- `fix` **Glue ranges.** Glue arithmetic on ranges.
- `fix` **Equal states.** A package read and the same package served from a cache leave the run in the same state.
- `fix` **Cell ends.** A cell's `&` given back behind its v part is marked, not recognised by its place.
- `fix` **Coarser reruns.** A rerun that ends coarser than the run it repeats keeps every arm.
- `fix` **Nested scans.** A refuted last rerun of a nested scan no longer drops the command around it.
- `fix` **Box contents.** Boxes remember what lies under their last item.
- `fix` **Equal starts.** A start from scratch, from a cache and from a truncated kernel reach the document alike.
- `perf` **Faster edits.** Findings after an edit in a third of the time.
- `perf` **Shared checkpoints.** Checkpoints share what they did not change.
- `perf` **Fewer instructions.** Up to a quarter fewer instructions on big documents.
- `fix` **Grouped packages.** A package loaded in a group says the same cold and from a cache.
- `perf` **Frozen projects.** Package caches are shared between projects that set `project.frozen`.
- `fix` **Delimiters.** A delimiter that stands for several values matches where it may.
- `fix` **Skipped cells.** An `&` in skipped text ends a `tabular` cell too.
- `fix` **Every graphic.** Every `\includegraphics` of a file is seen, not only the first.
- `fix` **Nested references.** Rules and rename find a `\ref` or accent inside another command's argument.
- `fix` **Package definers.** Quick fix: a command a package makes with its own definer loads that package.
- `perf` **Kernel build.** Cold kernel build 3.6% fewer instructions.
- `fix` **Unknown arithmetic.** Arithmetic on unknown values: certain and possible overflows, l3fp sums.
- `fix` **Separate Lua states.** LuaTeX: forked paths no longer share one Lua state.
- `fix` **Times sign.** `dimension-times` (S003) no longer fires inside names like `w120x5`.
- `fix` **Exact errors.** TeX errors where TeX has them, none after a gap.
- `fix` **Error certainty.** One rule says when an error is certain.
- `fix` **Possible redefinitions.** A definition of a name built from unknown text may redefine the names it can spell.
- `fix` **Possible errors.** An error on an undecided arm is a possible error.
- `feat` **Memoized pictures.** memoize: memoized pictures are read from their memos.

### Lints

- `feat` **Tagging query.** `satex query tagging` says more.
- `fix` **Untagged graphics.** `graphic-without-alt` follows the tagging state where the graphic stands.
- `fix` **Tagging state.** Tagging lints ask the tagging code whether it tags.
- `fix` `TL ≤ 2020` **Quantity fix.** The hand-set quantity fix writes `\SI` where the installed siunitx is version 2.
- `fix` **Undecided text.** Prose rules skip text only an undecided path sets.
- `fix` **Unknown values.** Values the run did not know read as one `…` in every finding.
- `fix` **Stopped runs.** A stopped run no longer calls names absent from the document.
- `fix` **Preamble cost.** `preamble-cost` names the class when the document loads no package itself.
- `fix` **Partial runs.** A run that did not read everything no longer offers to delete a package as unused.
- `fix` **Project packages.** `primitive-tex-command` no longer reports the project's own packages and classes.
- `fix` **Written colors.** Color findings show the color's written name.
- `fix` **Definition files.** A file that only defines (statistics a script writes) is one finding, not hundreds.
- `fix` **Font encoding.** `\usepackage[T1]{fontenc}` is no longer reported as unused.
- `fix` **Style findings.** Fewer false style findings.
- `fix` **Writable fixes.** No finding or fix names a command the author cannot write.
- `feat` **Spelled-out macros.** New info `spelled-out-macro` (S070).
- `fix` **Missing fields.** `bibliography-entry-missing-field` follows each reader's rules.
- `fix` **BibTeX grammar.** A `.bib` entry is read by BibTeX's grammar.
- `fix` **Cite everything.** `\nocite{*}` with biblatex cites every entry for the rules on databases.
- `feat` **Broken entries.** Six rules for broken `.bib` entries, checked against BibTeX and biber.
- `feat` **Ignored fields.** `ignored-bibliography-field` notes a field the style never reads for that entry.

### Playground

- `fix` **Filling lists.** Caches, library and other lists fill when opened while typing.
- `fix` **Steady menus.** The editor menu's rows stay where they are.
- `fix` **Turned outlines.** A turned TikZ node's outline and handles turn with it.
- `feat` **Theorem manager.** The theorem manager lists every instance.
- `feat` **Feature toggles.** Feature models are edited with toggles.
- `fix` **Fewer examples.** The playground no longer ships a feature-model example.
- `fix` **Node toolbar.** A forest node's toolbar in the PDF stands above the node.
- `fix` **Node frames.** A forest tree's sketch draws each node's frame around the node.
- `fix` **Theorem icons.** Theorem-like environments have a gutter icon.
- `feat` **Label list.** A reference's completion browses all labels.
- `feat` **Font query.** `satex/fontAt` gives the font at a place.
- `feat` **Math fonts.** The font widget lists the installation's math fonts.
- `fix` **Style echo.** Letters typed in the PDF inside a new `\textbf{…}` or `\textit{…}` echo bold or italic at once.
- `fix` **Argument marks.** A finding on a command's argument marks only its words on the page.
- `feat` **Math samples.** In math, Font ▸ Custom… offers the installation's math fonts.
- `fix` **Source clicks.** Bibliography and contents rows on the PDF go to their source.
- `fix` **Page numbers.** A click on the footer's page number draws no second number.
- `fix` **Clean echo.** The typing echo never shows an environment's arguments.
- `fix` **Steady buttons.** A forest node's buttons in the PDF stay while the pointer moves to them.
- `feat` **Node actions.** A forest node's actions float beside it.
- `feat` **Tree edges.** A forest tree's edges are edited by a click.
- `feat` **Tree arrows.** Lines and arrows between any two nodes of a forest tree.
- `feat` **Level styles.** Strut every node, and style the nodes of one level.
- `feat` **Font samples.** The family dropdown shows each family's sample.
- `feat` **Emphasis button.** An E button for `\emph` beside B, I and T, which sit closer together.
- `feat` **Math alphabets.** In math, Font ▸ lists the math alphabets with the selection set in each.
- `fix` **Typeset clicks.** Clicks and keys in the Typeset view work on every row, at once.
- `fix` **Short buttons.** Fix and ignore buttons are short pills.
- `feat-fix` **TikZ insert.** Insert ▸ TikZ picture writes at once; the package load follows in the same undo step.
- `fix` **Lighter insert.** Insert ▸ TikZ picture loads only tikz, and writes at once.
- `feat-fix` **Quiet learning.** Learning command arguments no longer shows as a running step.
- `feat-fix` **Color menu.** The editor's Color menu is the pages' color picker.
- `feat-fix` **Footnote typing.** Typing in a footnote shows the text at the page foot.
- `feat-fix` **Fold button.** The PDF bar's fold button is a small chevron, and it takes no room while hidden.
- `feat-fix` **Footnote paragraphs.** Enter in a footnote starts a paragraph inside it.
- `feat-fix` **First key.** The first key typed into a row shows the moved words in the same frame.
- `feat-fix` **Sample paper.** The sample paper builds without an error.
- `feat-fix` **Formula neighbours.** Typing beside a formula keeps it whole.
- `feat-fix` **No blinking.** The page no longer blinks when a build lands while typing.
- `feat-fix` **Landing caret.** The landing claim shows its typing caret from the first letter.
- `feat` **Word jumps.** Ctrl+Left and Ctrl+Right move the Type caret by words.
- `feat` **PDF fixes.** A finding on the PDF offers its quick fix.
- `feat-fix` **Formula caret.** The Type caret stays at the end of an inline formula when the build lands.
- `feat-fix` **Instant hovers.** Hovers during a run answer at once from the last one.
- `feat-fix` **Context menu.** The editor's context menu opens at once again, also while an analysis runs.
- `feat-fix` **Right clicks.** A right click on the pages or the Typeset view always opens the menu.
- `feat` **Shared menus.** The editor's and the pages' context menus share one look.
- `feat` **Format bar.** A selection's menu starts with style toggles, size and family.
- `feat-fix` **Math tint.** The math layer no longer tints a title's author.
- `feat-fix` **Plain clicks.** A click on the page only places the caret.
- `feat-fix` **Symbol preview.** The typing preview shows math symbols.
- `feat-fix` **Half names.** A command name half typed on the page no longer flashes "1 error".
- `perf-fix` **Live pages.** Typing into the PDF: the pages follow each key also with automatic compile on.
- `feat` **Bundled penguins.** tikzpingus comes with the first download, cached like tikz.
- `feat-fix` **Framed environments.** The envs layer frames a picture, minipage or float whole.
- `feat-fix` **End completion.** `\end{` offers the open environments, innermost first.
- `feat-fix` **Steady PDF.** Enter in the editor no longer scrolls the PDF away.
- `feat-fix` **Keys with spaces.** Keys with spaces complete in a key list: `pingu[left wi` offers `left wing wave`.
- `feat-fix` **Equation menus.** No table widget on `\begin{equation}`.
- `feat-fix` **Formula tint.** The math layer tints displayed formulas too.
- `feat` **Kept preview.** A typing preview stays when the caret moves on.
- `feat-fix` **Math preview.** Math typed on the page previews once.
- `feat-fix` **Centered text.** Typing on the page keeps centered text centered.
- `feat` **Page jump.** Go to a page directly.
- `feat` **Build status.** The build status names the file the analysis is in.
- `feat-fix` **Package completion.** `\usepackage{…}` offers every bundled package during a run.
- `feat` **Dummy text.** blindtext and lipsum come with the first download.
- `feat` **Case completion.** Completion prefers the case typed.
- `feat` **Mix completion.** The color widget's mix field completes color names.
- `feat` **Word selection.** A drag on the page can start and end inside a word.
- `feat` **One color menu.** A selection's Color offers what TikZ's does.
- `feat` **Typed style.** The typing echo follows the style typed at the caret.
- `feat` **Math conversion.** Math ▸ Selection as text / Back to text / To inline math in the editor's and the page's menu.
- `feat` **Custom size.** Size ▸ Custom size… asks for any size with its unit.
- `fix` **Group ends.** Coloring, formatting or resizing a selection that crosses the end of a group no longer breaks the source.
- `feat` **Math shortcut.** Ctrl/Cmd+M puts a selection into math, or takes it out.
- `fix` **Probe phase.** The status line says what the probe phase is for.
- `fix` **Unfetched graphics.** A graphic the playground has not fetched yet no longer makes Insert load graphics.
- `fix` **Calm typing.** The PDF no longer blanks, dims or loses its layers while you type.
- `fix` **Unfetched packages.** A package the playground has not fetched yet is preferred to one that rejects the call.
- `fix` **First list.** The page's first command list after `\` is the right one.
- `fix` **New paragraphs.** The caret stays in a new paragraph begun by a command.
- `fix` **Sum glyph.** `\sum` is no longer echoed as a wrong glyph while typing.
- `fix` **Steady hovers.** Hover cards stay put while a build lands.
- `feat` **Description lists.** Insert ▸ Lists offers a description list.
- `fix` **Needed packages.** A figure inserted in the playground loads graphicx, a forest tree loads forest.
- `perf` **Unchanged rows.** Unchanged Typeset rows are not sent again.
- `fix` **Long documents.** The playground no longer runs out of memory on very long documents (700+ pages).
- `fix` **Playground builds.** The playground builds again: the browser build no longer calls native-only process-group and warm-engine code.
- `feat` **New documents.** Templates and a New document dialog.
- `perf` **Split transfers.** A big build reaches the page in parts, so a 737-page document lands without stalls.
- `perf` **Whole books.** Long PDFs keep layers only for the pages in view.
- `fix` **Style prompt.** The style prompt shows the count per file and up to three places.
- `fix` **Common commands.** Completion ranks common commands after the document's own uses.
- `fix` **Teletype typing.** Typed teletype text is drawn in a fixed-width face.
- `fix` **Visual lines.** In Type mode, Up, Down, Home and End move by visual line.
- `fix` **Macro edges.** A macro's output edges belong to its call.
- `fix` **Page inserts.** Insert ▸ Math from the page keeps the caret, and every block builds.
- `fix` **Page styles.** Header and footer fields show what the page style prints.
- `fix` **Self-healing start.** A playground that fails to start heals itself.
- `fix` **Ties and words.** A typed `~` stays a tie, and a double click selects a word.
- `fix` **Cleared roots.** A root cleared and written again is no longer flagged as a file no root reads.
- `feat` **Same menus.** Insert, Format, Color, Font and Size menus in the page and the editor alike.
- `fix` **Library lists.** A widget's package or TikZ library joins the preamble's existing list.
- `fix` **Narrow toolbar.** The PDF toolbar takes less room.
- `feat` **Modern tables.** `tblr` and `longtblr` open the table widget and convert to other tables.
- `fix` **Line spacing.** Text typed into a line re-spaces the whole line.
- `fix` **Catcode-aware completion.** Completion and command colors follow the catcodes where you type.
- `fix` **Steady caret.** The page's caret stays on the line you type in.
- `fix` **Macro punctuation.** Typing after a macro's punctuation no longer draws the comma twice.
- `fix` **Landing demo.** The landing page's live demo shows the typeset paragraph again.
- `fix` **Enter after arguments.** Enter at an argument's end starts a paragraph after the command.
- `fix` **Root preamble.** A widget's write in an `\input` file loads its package in the root document's preamble.
- `feat` **Reference numbers.** A `\ref`, `\eqref`, `\pageref` or `\cite` typed shows its number at once.
- `fix` **Page overflow.** Text typed at a full page's foot goes on at the next page's top.
- `fix` **Formula breaks.** A formula in text breaks after a relation or binary operator.
- `feat` **Picture typing.** Typing in a TikZ picture draws it at once.
- `fix` **Prose macros.** Widgets write the document's macros only where the run typeset that text as prose.
- `fix` **Drawing indent.** A drawing on an indented line is written at that indent.
- `feat` **Formula bar.** The ∑ toggle in the draw widget opens a formula bar with templates.
- `fix` **Unedited pictures.** Drawing: an unedited picture stays as it was; the pad takes dots and undo.
- `fix` **Cell editing.** Table dialog: a double click edits the cell.
- `fix` **Whole characters.** Backspace, Delete and the arrows move by whole characters.
- `fix` **Insert place.** Insert menu: a block lands after the math, table or picture the caret is in.
- `fix` **Table preview.** Table widget: the dialog fits its table, rules line up with the cells.
- `feat` **Font widget.** Font and size widget.
- `feat` **Own macros.** Widgets write the document's own LaTeX (`conventions.writing.macros`, off by default).
- `fix` **Nested cells.** Table dialog: a tabular nested in a cell stays one cell.

### Build and infrastructure

- `fix` **Cache status.** `satex cache status` no longer says "running" right after the background builder ended.
- `fix` **Cache keys.** Caches are keyed on the build's source digest alone.
- `feat` **Container image.** `ghcr.io/eagleoutice/satex` runs satex in Docker.

## v0.2.5 (2026-11-20)

### Compile

- `perf` **Skipped builds.** `satex compile --system satex`: no build when nothing it reads changed.
- `feat` **Build system.** `satex compile` picks the build system.
- `feat-fix` **Settings lookup.** CLI: settings found from any directory.
- `perf` **Warm engine.** Playground PDF: a warm engine per build.
- `perf` **Kept pages.** Playground PDF: no build where pdfTeX reads no edit, unchanged pages kept.
- `perf` **Incremental build.** `satex compile --system satex`: incremental build.

### Caches

- `feat` **Cache reports.** Cache reports and background setup.
- `perf` **Smaller caches.** Smaller, faster package caches. datatool-base −56%, scrbook −38%, warm glossary replay 20% faster.

### Lints

- `fix` **First package.** A package a fix loads goes right after `\documentclass` when there is none yet.
- `fix` **Lone packages.** A package analyzed alone is read like a loaded one.
- `fix` **Recursion findings.** No "recursion that never stops" for recursion that ends.
- `fix` **Private names.** A library's private name is used where a text names it.
- `fix` **Package findings.** Package and class files get no document-only findings.
- `fix` **Dead definitions.** No dead-definition for a definition `\meaning` reads or an empty declaration.
- `fix` **Load order.** No package-load-order finding for a scratch name or an unchanged meaning.
- `fix` **Local packages.** LuaLaTeX finds a package beside the document from any directory.
- `fix` **Progress lines.** The progress lines are never taller than the terminal.
- `fix` **Grouped definitions.** A definition read before its group closes is not "lost".
- `fix` **Early findings.** No early "File not found" for an `\input` the installation has.
- `fix` **Sentence ends.** A `!`, `?` or `.` with no word before it ends no sentence.
- `fix` **Cell references.** No bare-reference finding in a table cell.
- `fix` **ACM bibliographies.** No false "lacks `editor`, required for `@article`" with ACM's bibliography style.
- `feat-fix` **Table precision.** Table precision with TeX Live 2025.
- `feat-fix` **Missing packages.** No false "never defined" after a missing package.
- `feat` **Package fixes.** Quick fixes for package, reference and citation errors.
- `feat` **Error fixes.** Quick fixes for TeX errors.
- `feat` **Package checks.** Packages checked like libraries.
- `feat` **`misspelled-magic-comment`.** `% !rex program = tex` or `% !TeX progam` is reported early, with a fix to `!TeX` or `program`.
- `feat` **`low-contrast-color`.** Text below WCAG's 4.5:1 contrast (3:1 for large text) against its background is reported.
- `feat` **`indistinct-colors`.** Colors side by side that look alike under protanopia, deuteranopia or tritanopia are reported.
- `feat` **Package rules.** `package-load-order` finds a later package that redefines a command.
- `feat` **Tagging lints.** PDF tagging lints and accessibility manager.
- `feat` **Early findings.** Text-only rules report before the run.
- `feat` **Overfull preflight.** Three rules report pdfTeX's overfull boxes by the same amount.
- `feat` **Rule metadata.** `satex lint --explain`, `--rules`, `satex query --list`, the editor and the wiki show `since`.
- `feat` **Package augmentations.** Per-package lint knowledge is switchable in `satex.yaml`.
- `feat` **Spacing fixes.** `primitive-tex-command` rewrites `\vskip` to `\vspace` and `\hskip` to `\hspace`.
- `fix` **Counted references.** A `\ref` inside an argument counts, and every cleveref form.
- `fix` **Skipped text.** Prose rules skip math, code, keys and URLs.
- `fix` **Stopped runs.** No findings from a run stopped before the body.

### Playground

- `feat-fix` **Steady tables.** Tables: nested tables, starred row ends, steady pages.
- `feat` **Typeset lines.** Typeset view: TeX's lines.
- `feat` **Missing packages.** Missing packages in the playground.
- `feat` **Smart wrap.** With `playground.smart_wrap` a long line breaks at its best space.
- `feat` **PDF layers.** PDF layers: math, macros, origin kinds, themed legend.
- `feat` **Refactor menu.** The menu wraps figures, converts math and tables, and extracts commands.
- `feat` **Page inserts.** Insert from the page.
- `feat` **Scratch documents.** Work on this in a scratch document.
- `feat` **Type mode.** Type mode in the PDF and Typeset views.
- `feat` **Generated text.** Type mode reaches generated and special text.
- `feat` **Table typing.** Tab and Shift+Tab move between cells, Enter adds a row, typeset cells get TeX's padding.
- `feat` **TikZ nodes.** A node's text types again and the drag starts at its frame (or with Alt).
- `feat` **Optional words.** An undecided word shows as "is [not] a leap year".
- `feat` **Layers menu.** The Typeset view has the PDF view's layers menu.
- `feat` **Cards and hovers.** Resting on a finding shows the rule's full card.
- `feat` **Definition timeline.** Each definition is a dot on one line, the one in force filled, undone ones dashed.
- `feat` **YAML settings.** The YAML tab and the export write block lists, nested maps, unquoted text and folded long text.
- `feat` **Status line.** The run pop-up is one two-column list of label and value rows.
- `feat` **Example resets.** Examples reset on a new build.
- `feat` **Set the root.** A file's menu sets the root.
- `feat` **Tree widget.** Tree widget: form layout and feature models.
- `feat` **Circuit widget.** Edits a `circuitikz` environment on a grid.
- `feat` **Page layout.** The Page tab sets numbering, headings, color, columns and binding.
- `feat` **Page facts.** Page and Typeset facts.
- `feat` **Kind completion.** Completion finds by what a name is.
- `feat` **Preview cache contents.** The cache row counts its arrow tips, patterns and shapes.
- `feat` **Column alignment.** PDF column menu: a paragraph's alignment.
- `feat` **PDF column spacing.** The column menu sets the table's `\tabcolsep`.
- `feat-fix` **Typing in PDFs.** Typing in the PDF: keys land at once, in the right place and font.
- `perf` **Paragraph reruns.** A typed word reruns its paragraph, not the rest.
- `fix` **Page menu.** A page menu between paragraphs names the right line.
- `fix` **Copied links.** "Link copied" only when it was.
- `fix` **Insert button.** The Insert button says all it inserts.
- `fix` **Image clicks.** A click on an image is the image's.
- `fix` **Find references.** Find references only where there are some.
- `fix` **Menu focus.** Menus give the focus back.
- `fix` **Rename focus.** Enter or Escape in the rename box returns to the editor.
- `fix` **Empty widgets.** A widget that waited for the analysis says when it found nothing.
- `fix` **Argument inserts.** Insert at the caret never splits a macro's argument.
- `fix` **Page undo.** Ctrl+Z works where you edit from the page.
- `fix` **Right names.** A picture or list is not called a paragraph.
- `fix` **Line clicks.** A click on a line number keeps the keys in the editor.
- `fix` **Dialog focus.** Keys work after closing a dialog opened from the overflow menu.
- `fix` **Read again.** An edit a later line reads again is run.
- `fix` **Extracted commands.** Extract to \newcommand loads no package.
- `fix` **Uncited entries.** Every uncited bibliography entry is reported.
- `perf` **Quick menu.** The editor menu opens without waiting for a rename plan.
- `perf` **Quick editing.** Edit → findings −55% on a small hyperref document, −32% on the thesis example.
- `perf` **Fast rebuilds.** `cargo playground` shows a change fast.
- `perf` **Included files.** An edit in an included file runs once.
- `fix` **Remote fixes.** A fix in another file shows where it went.
- `fix` **Held findings.** A finding held back while typing comes back.
- `fix` **Clear notes.** Notes in the playground say what they should.
- `fix` **Table packages.** Table edits load their packages and say when the build fails.
- `fix` **Single clicks.** A single click never opens the Page layout widget.
- `fix` **Whole sketches.** Typeset sketches show whole texts and solid arrow tips.
- `fix` **KOMA-Script pages.** KOMA-Script classes in the page widget.
- `fix` **Kept structure.** Type mode keeps the source's structure.
- `fix` **Node macros.** Macro text in TikZ nodes is tinted.
- `fix` **Table views.** Tables in the views.
- `fix` **Busy hovers.** A held list or card opens once the answer comes.
- `fix` **Undo history.** Each file keeps its undo history when you switch between files.
- `fix` **Fix all.** Fix all edits every file it needs.
- `fix` **Appendix outline.** The outline numbers appendix chapters A, B, ….
- `fix` **Console and links.** The console names `satex`, not `this.program`.
- `fix` **Keys layer.** Keys layer follows the shown project.
- `fix` **Parallel compile.** The PDF pane says when an analysis runs alongside a build.
- `fix` **Whole tokens.** Numbers, colors and expl3 names highlighted whole.
- `fix` **Page hints.** Preview rows never replace the final rows of the same text.
- `fix` **Trace panes.** The input pane grows with its tokens.
- `fix` **Environment names.** Explain and rename at `\begin`.
- `fix` **Crash recovery.** A crashed analyzer restarts by itself with the open files and text.
- `fix` **Column chips.** Column chips show for a pointer at rest.
- `fix` **Sketch texts.** Typeset sketches keep node texts off their edges.
- `fix` **Readable status.** The status line keeps the run's state readable.
- `fix` **View bars.** Layers, Show, Type, Insert, View and the view menu share one outline.
- `fix` **Row rules.** Table widget: a row rule ends at the table's edge.
- `fix` **Column widths.** PDF table columns as wide as their widest cell.
- `fix` **Column fields.** Table widget: column fields stay put.
- `fix` **Cell typing.** A short row's missing cells show as empty cells.
- `fix` **Trace focus.** The trace opens without a stray focus ring around its title.
- `test` **Browser tests.** Browser tests of the playground in the repository.

### VS Code

- `perf` **Parallel requests.** Requests no longer queue behind each other.
- `fix` **Open dialogs.** "Open widget", dialogs and "Show caches" answer during a run.

### CLI

- `fix` **Frozen templates.** `satex new` freezes the provider's fetched files.
- `fix` **Run verdict.** The verdict names where the run gave up.
- `fix` **Input rule.** An empty stdin reads the folder's root documents.
- `fix` **Unknown filters.** A lint filter on an unknown field is reported.
- `fix` **Flags and config.** `--format` is checked everywhere.
- `fix` **Column numbers.** Under pdfTeX a column counts bytes.
- `fix` **Line and column.** CSV and Markdown findings carry line and column.
- `fix` **Query arguments.** Query arguments are checked first.
- `fix` **Undefined names.** `satex explain` answers for a name nothing defines.
- `fix` **Installed graphics.** An installed graphic is no early `missing-graphic`.
- `fix` **Singular counts.** Counts read in the singular.
- `fix` **Possible pages.** Pages only some paths ship read `maybe`.

### Site and docs

- `feat-fix` **Site scripts.** The Pages build's type-check passes again.
- `feat` **Landing page.** A typing animation shows the Type mode and becomes the live editor on click.
- `feat` **Demo clip.** A clip shows an unclosed `\textbf{` being fixed.
- `feat` **Thesis example.** A fuller thesis example.
- `perf` **Faster builds.** Up to 6 browsers record in parallel (was 3), one per two idle cores and 3 GB.
- `fix` **Landing page polish.** The typing demo keeps its size and wraps its lines.
- `fix` **Dialog polish.** Tabs, plugin cards and buttons share one flat hover.
- `docs` **License claim.** The license joins the rotating claims.
- `docs` **Plainer docs.** Plainer docs and a clearer front page.

### Analysis

- `feat-fix` **Unknown text.** No false certain errors from guesses inside unknown text.
- `perf` **Leaner checkpoints.** Checkpoints share the expansion sites: −6% peak memory.
- `feat` **More manuals.** Manuals for TikZ, pgf, primitives and more packages.
- `feat-fix` **Option completion.** `\begin{lstlisting}[` completes listings' keys.
- `perf` **Cold runs.** The kernel cache loads into one name table (format phase −32% on every run).
- `perf` **OpenType boxes.** Box sizes for OpenType fonts.
- `perf` **Closer resumes.** Edits in a long thesis resume closer.
- `perf` **Bounded checkpoints.** Saved states no longer copy the whole graph.
- `perf` **Fewer splits.** l3fp over an aux position: −98% time.
- `perf` **Faster steps.** Faster steps and long documents.
- `perf` **Kept call effects.** Long calls replay when arguments and state match.
- `fix` **Control characters.** `^^@` is invalid, `^^L` and the other control characters are active, as latex.ltx sets them.
- `fix` **Runaway fix.** A runaway's paragraph fix stops before a heading.
- `fix` **Split errors.** No certain error from a split satex made.
- `fix` **Shell files.** Files a shell program may write.
- `fix` **Dumped preambles.** A document started from its own dumped preamble.
- `fix` **Expansion errors.** An undefined name inside `\edef` is reported.
- `fix` **Conditional prefixes.** A prefix on one arm of an undecided conditional.
- `fix` **Paragraph counters.** `\prevgraf` belongs to its own vertical list.
- `fix` **Last box.** `\lastbox` takes a plain box after `\unvbox`.
- `fix` **Possible errors.** A possible error of the document is reported.
- `fix` **Fresh edits.** An edit is read anew when a run resumes.
- `fix` **Every error.** Every TeX error of the document is reported.
- `fix` **Numbered alignments.** Numbered `align` runs to the end.
- `fix` **Stray parameters.** A `#` with no parameter stays a `#`.
- `fix` **Build files.** Build files give no entries or pictures.
- `fix` **Definition errors.** A stray `#` in a definition is reported there.
- `fix` **Real memory.** `limits.memory` counts what the process really holds.
- `fix` **Property lists.** No false errors from a joined property list.
- `fix` **Ending loops.** Loops over unknown text end.
- `fix` **No stalls.** Runs no longer stall or loop.
- `fix` **Number precision.** pgfmath, stack and unknown-number precision.
- `fix` **Text colors.** Later text and page colors reach the Typeset view and color lints.
- `fix` **Math sizes.** Sizes in math and on the page.

## v0.2.4 (2026-11-15)

### Lints

- `feat` **New lints.** Four new lints for references and sentences. [#44](https://github.com/EagleoutIce/satex-analyzer/pull/44)

### Site and docs

- `feat` **Showcase links.** Each entry on the front page has an anchor, such as `#shot-table`. [#44](https://github.com/EagleoutIce/satex-analyzer/pull/44)

### Build and infrastructure

- `perf` **Benchmark results.** The benchmark page shows the 0.2.3 release. [`bcf2cf4`](https://github.com/EagleoutIce/satex-analyzer/commit/bcf2cf4)

### Analysis

- `perf` **Faster analysis.** Fewer copies and lookups in hot paths. [#44](https://github.com/EagleoutIce/satex-analyzer/pull/44)

## v0.2.3 (2026-11-13)

### Playground

- `feat` **Trace text.** Trace steps show the text set so far. [`b92d718`](https://github.com/EagleoutIce/satex-analyzer/commit/b92d718)
- `fix` **Definition history.** Its dialog opened empty in the playground and in VS Code. [`0ddb302`](https://github.com/EagleoutIce/satex-analyzer/commit/0ddb302)

### VS Code

- `fix` **Devcontainers.** The server starts in devcontainers and WSL. [`786e1e0`](https://github.com/EagleoutIce/satex-analyzer/commit/786e1e0) [`3f34cf0`](https://github.com/EagleoutIce/satex-analyzer/commit/3f34cf0)
- `fix` **Start problems.** If one binary cannot run, the next is tried. [`786e1e0`](https://github.com/EagleoutIce/satex-analyzer/commit/786e1e0) [`3f34cf0`](https://github.com/EagleoutIce/satex-analyzer/commit/3f34cf0)
- `fix` **Windows package.** The Windows package is published again. [`802cbdf`](https://github.com/EagleoutIce/satex-analyzer/commit/802cbdf)

### Site and docs

- `docs` **Fair benchmarks.** Charts and deltas count only documents that every compared release analyzed to the end. [`899a58b`](https://github.com/EagleoutIce/satex-analyzer/commit/899a58b)

## v0.2.2 (2026-11-12)

### VS Code

- `fix` **Restart loop.** No restart loop when memory runs out. [`28cfe0d`](https://github.com/EagleoutIce/satex-analyzer/commit/28cfe0d)

### Build and infrastructure

- `fix` **Windows stack.** No stack overflow on Windows. [`9029e53`](https://github.com/EagleoutIce/satex-analyzer/commit/9029e53)
- `fix` **Site version.** The site shows the new version after a release. [`e6b2357`](https://github.com/EagleoutIce/satex-analyzer/commit/e6b2357)

### Site and docs

- `docs` **Clearer front page.** The rotating claims are full sentences. [`d8cb335`](https://github.com/EagleoutIce/satex-analyzer/commit/d8cb335)

## v0.2.1 (2026-11-12)

### Analysis

- `fix` **Progress output.** Progress output no longer changes results.
- `fix` **Library scans.** No false "missing `\end{document}`" after a library scan that read past the end of the main file.
- `fix` **Large diagrams.** `limits.line_steps` is raised from 100M to 500M steps.
- `fix` **Same results.** Cold and warm caches give the same results.
- `fix` **Unknown integers.** No false errors from `\int_case:nn` and `\int_to_alph:n` on unknown values.
- `fix` **Long preambles.** Long preambles no longer lose definitions.
- `fix` **Long tables.** No false runaway error in every `longtable`.
- `perf` **Much faster joins.** Merging two paths took half the run time on a thesis with thousands of loops.
- `fix` **Floating point.** l3fp `exp`, `ln` and `^` give TeX's values.
- `fix` **Skipped lines.** No false "missing `\end{document}`" after a skipped line.
- `fix` **Raised boxes.** `\raise` and `\lower` in inline math keep the formula's size.
- `feat` **Unread documents.** It reports named files the analysis never read.
- `perf` **Many labels.** Documents with many labels run three times faster.
- `perf` **Plot tables.** pgfplotstable no longer stalls the analysis.
- `fix` **Process rounding.** No false errors from `\pgfprocessround`.
- `fix` **More precise joins.** pgfmath on random numbers is exact again and faster.
- `fix` **Float text.** Floats keep their exact text where all branches agree.
- `fix` **Cut includes.** A line cut inside `\include` no longer breaks the following chapters.
- `fix` **Stuck paths.** A stuck path inside a command ends only that path.
- `fix` **Unknown colors.** `\color{blue!\w!red}` with an unknown `\w` no longer swallows the rest of the document.
- `fix` **Unknown macros.** A macro called through an unknown name no longer eats the code after it.
- `fix` **Long loops.** Long loops over known values are no longer cut, which made names look undefined later.
- `fix` **LuaTeX primitives.** LuaTeX's `\pdfvariable`, `\pdfextension` and `\pdffeedback` are read correctly.
- `fix` **Box sizes.** `\ ` in math and `\unhbox` keep box sizes correct.
- `perf` **Long bibliographies.** Splits over unknown key lists are limited by `limits.rest_splits`.
- `fix` **Lone dollars.** A `$` with no formula to close leaves math mode, so a following `\par` no longer loops.
- `fix` **Note columns.** `\clearnotecolumns` no longer sets hundreds of pages.
- `feat` **Reached ends.** Long documents reach their end.
- `fix` **Chapter definitions.** A cut inside `\include` no longer forgets the chapter's definitions.
- `fix` **Skipped lines.** A line that hits its step limit is skipped and the analysis continues.
- `perf` **Less work.** Less work per path switch and per written line.
- `fix` **Joined conditionals.** No false loops after a joined `\fi`. [`0da79ed`](https://github.com/EagleoutIce/satex-analyzer/commit/0da79ed) [`71c673d`](https://github.com/EagleoutIce/satex-analyzer/commit/71c673d)
- `fix` **Typed numbers.** Numbers keep their type through pgfmath, and copies of one number compare equal. [`4536f7f`](https://github.com/EagleoutIce/satex-analyzer/commit/4536f7f) [`cde8a60`](https://github.com/EagleoutIce/satex-analyzer/commit/cde8a60) [`4084ec7`](https://github.com/EagleoutIce/satex-analyzer/commit/4084ec7)
- `fix` **Float lists.** Float lists keep their names, and scans over unknown text no longer end paths early. [`29bd2bb`](https://github.com/EagleoutIce/satex-analyzer/commit/29bd2bb) [`93e8242`](https://github.com/EagleoutIce/satex-analyzer/commit/93e8242) [`9336d57`](https://github.com/EagleoutIce/satex-analyzer/commit/9336d57) [`601f0a7`](https://github.com/EagleoutIce/satex-analyzer/commit/601f0a7)
- `fix` **Fallback runs.** The report names a build that fell back to an earlier run. [`57a6b6b`](https://github.com/EagleoutIce/satex-analyzer/commit/57a6b6b)
- `fix` **Number parsers.** Number parsers on unknown values finish.
- `fix` **Quantity errors.** No false pgfmath errors around siunitx `\qty`. [`da70671`](https://github.com/EagleoutIce/satex-analyzer/commit/da70671)
- `fix` **Impossible branches.** No crash when every branch of a choice is ruled out. [`bf50fd5`](https://github.com/EagleoutIce/satex-analyzer/commit/bf50fd5)

### CLI

- `fix` **Calm progress.** Progress bars no longer flicker, and they count the package caches loaded.
- `fix` **Root detection.** Better root document detection.
- `fix` **Steady progress.** Counts read like `1.2B`, and a split package counts once.

### Lints

- `feat` **Skipped arguments.** Set them in `lints.quiet-arguments.commands`.
- `fix` **Rounded columns.** `inconsistent-precision` suggests the one `S` column option to set.
- `fix` **Braced names.** `{{GCC Development Team}}` and `Alexander {von Rhein}` are split as BibTeX splits them.
- `fix` **Citation spaces.** `missing-nonbreaking-space` ignores commands that print names.
- `fix` **Month constants.** `undefined-bibliography-string` no longer reports month constants.
- `fix` **Created macros.** Macros that packages create per call are no longer reported as dead definitions.
- `fix` **Useful clones.** `clones` reports only blocks worth a macro.
- `feat` **Earlier definitions.** `already-defined` names the earlier definition.
- `feat` **List lints.** An `itemize` numbered by hand becomes an `enumerate`.
- `feat` **Package successors.** `package-successor` suggests successors for outdated packages.
- `fix` **Repeated registers.** `new-redefines` accepts a register declared twice.
- `fix` **False errors.** Fewer false errors after `\newif` and around colors.
- `fix` **Clones switch.** Editors no longer offer to turn off `clones`. [`1cdd3cc`](https://github.com/EagleoutIce/satex-analyzer/commit/1cdd3cc)
- `fix` **Code spacing.** No spacing findings in TikZ code. [`5d61ec1`](https://github.com/EagleoutIce/satex-analyzer/commit/5d61ec1)

### VS Code

- `fix` **Server restart.** The server restarts after the client gave up on it. [`096dc93`](https://github.com/EagleoutIce/satex-analyzer/commit/096dc93)
- `fix` **Steady findings.** Findings no longer flicker during an analysis.

### Playground

- `feat` **Relative nodes.** Relative node placement in the TikZ widget.
- `feat` **Shared layout.** The bibliography, glossary and index views share one layout.
- `feat` **Console tips.** Tips in the closed console bar.
- `feat` **Draw pad.** The draw pad can be resized, and its size is kept in the link. [`190bf16`](https://github.com/EagleoutIce/satex-analyzer/commit/190bf16)
- `feat` **Package hovers.** Hovers list downloaded packages, and dialogs can show another tip. [`149d779`](https://github.com/EagleoutIce/satex-analyzer/commit/149d779) [`ef9b92c`](https://github.com/EagleoutIce/satex-analyzer/commit/ef9b92c)
- `fix` **Header menu.** The header menu stays until the links fit, and go-to-definition works after downloads. [`28837d2`](https://github.com/EagleoutIce/satex-analyzer/commit/28837d2) [`b55e95f`](https://github.com/EagleoutIce/satex-analyzer/commit/b55e95f)
- `fix` **Kept arguments.** `\begin` completion keeps arguments already written. [`0ba4807`](https://github.com/EagleoutIce/satex-analyzer/commit/0ba4807)
- `fix` **Style prompt.** The style prompt moved to the lint settings. [`03ad504`](https://github.com/EagleoutIce/satex-analyzer/commit/03ad504)
- `feat` **Browser compile.** pdfTeX runs in the web playground.
- `feat` **Loading tips.** Loading screens show tips.
- `fix` **Version star.** Docs and CI changes no longer star the version.
- `feat` **Entry managers.** Entries have search, filters and a detail view.
- `feat` **Entry uses.** See every use of an entry, with file and line, and jump to it.
- `perf` **Shared caches.** Packages loaded at `\begin{document}` were rebuilt for every example. [`1fbd322`](https://github.com/EagleoutIce/satex-analyzer/commit/1fbd322)

### Site and docs

- `fix` **Text cases.** Choosing a case of uncertain text works.
- `fix` **Separate screenshots.** Before and after screenshots no longer overlap.
- `fix` **Whole pictures.** Showcase pictures are no longer cut off.
- `feat` **TypeScript site.** The site scripts are TypeScript.
- `fix` **Release totals.** The benchmark page shows totals per release. [`9322ee0`](https://github.com/EagleoutIce/satex-analyzer/commit/9322ee0) [`5e39b65`](https://github.com/EagleoutIce/satex-analyzer/commit/5e39b65) [`4c5e651`](https://github.com/EagleoutIce/satex-analyzer/commit/4c5e651)
- `fix` **Site deployment.** The site deploys again. [`d2c8c13`](https://github.com/EagleoutIce/satex-analyzer/commit/d2c8c13) [`6702be3`](https://github.com/EagleoutIce/satex-analyzer/commit/6702be3) [`7ab2503`](https://github.com/EagleoutIce/satex-analyzer/commit/7ab2503) [`37a5812`](https://github.com/EagleoutIce/satex-analyzer/commit/37a5812)

### Build and infrastructure

- `fix` **Site builds.** The site builds in CI again.

## v0.2.0 (2026-11-07)

Usable on real documents: faster and more precise analysis, the playground and `satex gui`, editor widgets, VS Code and IntelliJ plugins, and latexmk builds.

### Playground

- `fix` **Uncertain text.** Clearer display of uncertain text. [`1403031`](https://github.com/EagleoutIce/satex-analyzer/commit/1403031)
- `fix` **Loading widgets.** A loading widget shows that it is loading. [`55f7986`](https://github.com/EagleoutIce/satex-analyzer/commit/55f7986)
- `fix` **Aligned screenshots.** Showcase screenshots line up. [`45ba047`](https://github.com/EagleoutIce/satex-analyzer/commit/45ba047) [`1c31cb6`](https://github.com/EagleoutIce/satex-analyzer/commit/1c31cb6) [`b95ee96`](https://github.com/EagleoutIce/satex-analyzer/commit/b95ee96) [`d190837`](https://github.com/EagleoutIce/satex-analyzer/commit/d190837) [`6867c3d`](https://github.com/EagleoutIce/satex-analyzer/commit/6867c3d)
- `feat` **Front page.** The showcase stands on a rotating ring. [`22939fd`](https://github.com/EagleoutIce/satex-analyzer/commit/22939fd) [`b711b33`](https://github.com/EagleoutIce/satex-analyzer/commit/b711b33) [`e553530`](https://github.com/EagleoutIce/satex-analyzer/commit/e553530) [`884dcba`](https://github.com/EagleoutIce/satex-analyzer/commit/884dcba) [`0de0584`](https://github.com/EagleoutIce/satex-analyzer/commit/0de0584) [`e6a0098`](https://github.com/EagleoutIce/satex-analyzer/commit/e6a0098) [`9128f0d`](https://github.com/EagleoutIce/satex-analyzer/commit/9128f0d)
- `fix` **Detached server.** `satex gui` keeps running when its terminal closes or its output is piped. [`bf8c194`](https://github.com/EagleoutIce/satex-analyzer/commit/bf8c194)
- `fix` **Open file.** `satex gui` analyzes the open file first and no longer freezes after a large compile. [`ff00464`](https://github.com/EagleoutIce/satex-analyzer/commit/ff00464)
- `fix` **Playground start.** The playground no longer hangs at start. [`5a702f4`](https://github.com/EagleoutIce/satex-analyzer/commit/5a702f4) [`82d7c20`](https://github.com/EagleoutIce/satex-analyzer/commit/82d7c20) [`c0ff841`](https://github.com/EagleoutIce/satex-analyzer/commit/c0ff841) [`5e722f1`](https://github.com/EagleoutIce/satex-analyzer/commit/5e722f1)
- `fix` **Package reruns.** Everything reruns after a package download. [`6ee8c88`](https://github.com/EagleoutIce/satex-analyzer/commit/6ee8c88) [`d1aa312`](https://github.com/EagleoutIce/satex-analyzer/commit/d1aa312)
- `fix` **Stepper place.** The trace stepper keeps its place, and the phone toolbar fits. [`0a45669`](https://github.com/EagleoutIce/satex-analyzer/commit/0a45669) [`11edabd`](https://github.com/EagleoutIce/satex-analyzer/commit/11edabd) [`f832d13`](https://github.com/EagleoutIce/satex-analyzer/commit/f832d13) [`88f8f79`](https://github.com/EagleoutIce/satex-analyzer/commit/88f8f79)
- `feat` **Local playground.** `satex gui` runs the playground on your own files, without uploading them. [`73f101b`](https://github.com/EagleoutIce/satex-analyzer/commit/73f101b)
- `feat` **Live example.** A live example on the front page and a carousel of the widgets. [`d2d6c19`](https://github.com/EagleoutIce/satex-analyzer/commit/d2d6c19) [`d820715`](https://github.com/EagleoutIce/satex-analyzer/commit/d820715) [`ad58d41`](https://github.com/EagleoutIce/satex-analyzer/commit/ad58d41) [`c149ca2`](https://github.com/EagleoutIce/satex-analyzer/commit/c149ca2)
- `feat` **Trace stepper.** Step through a macro's expansion. [`50058c3`](https://github.com/EagleoutIce/satex-analyzer/commit/50058c3) [`cdc1835`](https://github.com/EagleoutIce/satex-analyzer/commit/cdc1835) [`30955ff`](https://github.com/EagleoutIce/satex-analyzer/commit/30955ff)
- `feat` **Draw page.** Find a symbol by drawing it. [`cbbaf15`](https://github.com/EagleoutIce/satex-analyzer/commit/cbbaf15) [`85fb7ec`](https://github.com/EagleoutIce/satex-analyzer/commit/85fb7ec) [`618019b`](https://github.com/EagleoutIce/satex-analyzer/commit/618019b)
- `feat` **Package library.** The first download has the most used packages. [`dbfec82`](https://github.com/EagleoutIce/satex-analyzer/commit/dbfec82) [`ae5e2f0`](https://github.com/EagleoutIce/satex-analyzer/commit/ae5e2f0) [`67750d8`](https://github.com/EagleoutIce/satex-analyzer/commit/67750d8)
- `feat` **Settings and outline.** Settings, outline, cache dialog, timings and a typeset view. [`ef94a13`](https://github.com/EagleoutIce/satex-analyzer/commit/ef94a13) [`e65d145`](https://github.com/EagleoutIce/satex-analyzer/commit/e65d145) [`2ae687e`](https://github.com/EagleoutIce/satex-analyzer/commit/2ae687e)
- `perf` **Smaller download.** First download is 95% smaller. [`6528842`](https://github.com/EagleoutIce/satex-analyzer/commit/6528842) [`d38a268`](https://github.com/EagleoutIce/satex-analyzer/commit/d38a268)
- `perf` **All cores.** Builds use every core that memory allows. [`f587917`](https://github.com/EagleoutIce/satex-analyzer/commit/f587917) [`29042c5`](https://github.com/EagleoutIce/satex-analyzer/commit/29042c5)

### Editor plugins and widgets

- `fix` **Package names.** Hovers name the right package, and say where they looked when no documentation is found. [`eeeb418`](https://github.com/EagleoutIce/satex-analyzer/commit/eeeb418)
- `fix` **Dashed arrows.** TikZ arrows keep their dash pattern. [`3fad770`](https://github.com/EagleoutIce/satex-analyzer/commit/3fad770)
- `fix` **Touching arrows.** TikZ arrows touch their nodes in the drawing widget. [`10431bc`](https://github.com/EagleoutIce/satex-analyzer/commit/10431bc)
- `fix` **Paper sizes.** Paper sizes are known without geometry. [`06e4a47`](https://github.com/EagleoutIce/satex-analyzer/commit/06e4a47)
- `fix` **Free requests.** Requests no longer wait for a running analysis. [`fc5dda3`](https://github.com/EagleoutIce/satex-analyzer/commit/fc5dda3) [`30b2124`](https://github.com/EagleoutIce/satex-analyzer/commit/30b2124) [`40ae0c9`](https://github.com/EagleoutIce/satex-analyzer/commit/40ae0c9)
- `fix` **Kept edits.** Dialogs keep every edit, ask before discarding, and undo in one step. [`91b5239`](https://github.com/EagleoutIce/satex-analyzer/commit/91b5239) [`c6a80ef`](https://github.com/EagleoutIce/satex-analyzer/commit/c6a80ef)
- `fix` **Color completion.** Colors are completed only in color arguments. [`5e6ecba`](https://github.com/EagleoutIce/satex-analyzer/commit/5e6ecba) [`59e9afa`](https://github.com/EagleoutIce/satex-analyzer/commit/59e9afa) [`d05aa00`](https://github.com/EagleoutIce/satex-analyzer/commit/d05aa00)
- `fix` **Fresh marks.** Code lenses and widget marks update after each run. [`7518997`](https://github.com/EagleoutIce/satex-analyzer/commit/7518997) [`4431378`](https://github.com/EagleoutIce/satex-analyzer/commit/4431378) [`c48fea9`](https://github.com/EagleoutIce/satex-analyzer/commit/c48fea9) [`ff01740`](https://github.com/EagleoutIce/satex-analyzer/commit/ff01740)
- `fix` **Signature first.** Hovers start with the signature. [`4c2984d`](https://github.com/EagleoutIce/satex-analyzer/commit/4c2984d) [`9aa8577`](https://github.com/EagleoutIce/satex-analyzer/commit/9aa8577)
- `feat` **Node shapes.** The drawing widget knows every pgf node shape. [`e1b165a`](https://github.com/EagleoutIce/satex-analyzer/commit/e1b165a)
- `feat` **Bibliography manager.** Searches, filters, imports and checks bibliography entries. [`eb65d13`](https://github.com/EagleoutIce/satex-analyzer/commit/eb65d13)
- `feat` **Definition history.** Every redefinition of a command, newest first. [`b29128f`](https://github.com/EagleoutIce/satex-analyzer/commit/b29128f)
- `feat` **Draggable margins.** Margins are dragged in the page layout widget. [`3fad770`](https://github.com/EagleoutIce/satex-analyzer/commit/3fad770)
- `feat` **Minimal edits.** Widgets change only what you edited. [`d3c4880`](https://github.com/EagleoutIce/satex-analyzer/commit/d3c4880) [`c5be515`](https://github.com/EagleoutIce/satex-analyzer/commit/c5be515) [`decf572`](https://github.com/EagleoutIce/satex-analyzer/commit/decf572)
- `feat` **Class layouts.** Page layout per class. [`cf4243a`](https://github.com/EagleoutIce/satex-analyzer/commit/cf4243a)
- `feat` **Index manager.** Index and bibliography managers, and length fields that take any unit. [`06e4a47`](https://github.com/EagleoutIce/satex-analyzer/commit/06e4a47)
- `feat` **More managers.** Managers for glossaries, index terms, bibliographies and theorems. [`e22a899`](https://github.com/EagleoutIce/satex-analyzer/commit/e22a899)
- `feat` **Keys layer.** Shows labels, citations, glossary and index keys. [`ff00464`](https://github.com/EagleoutIce/satex-analyzer/commit/ff00464)
- `feat` **Type plugins.** Each editor feature is a plugin, triggered by what the analysis finds. [`75d96fd`](https://github.com/EagleoutIce/satex-analyzer/commit/75d96fd)
- `feat` **TikZ widget.** Has a canvas, properties, styles and layers. [`2a79cfa`](https://github.com/EagleoutIce/satex-analyzer/commit/2a79cfa) [`5e87296`](https://github.com/EagleoutIce/satex-analyzer/commit/5e87296) [`990c691`](https://github.com/EagleoutIce/satex-analyzer/commit/990c691) [`ff00464`](https://github.com/EagleoutIce/satex-analyzer/commit/ff00464)
- `feat` **Widget dialogs.** Table, image, page layout and color dialogs. [`3c2a595`](https://github.com/EagleoutIce/satex-analyzer/commit/3c2a595) [`d07e6b7`](https://github.com/EagleoutIce/satex-analyzer/commit/d07e6b7) [`bcadebc`](https://github.com/EagleoutIce/satex-analyzer/commit/bcadebc) [`b74130c`](https://github.com/EagleoutIce/satex-analyzer/commit/b74130c)
- `feat` **Page layers.** Typeset and PDF layers. [`d16d209`](https://github.com/EagleoutIce/satex-analyzer/commit/d16d209) [`71cbd9f`](https://github.com/EagleoutIce/satex-analyzer/commit/71cbd9f)
- `feat` **More hovers.** Forest trees, beamer overlays and biblatex style hovers. [`0c4d45a`](https://github.com/EagleoutIce/satex-analyzer/commit/0c4d45a) [`c923274`](https://github.com/EagleoutIce/satex-analyzer/commit/c923274) [`6eecfa0`](https://github.com/EagleoutIce/satex-analyzer/commit/6eecfa0)
- `feat` **Gutter widgets.** Open widgets from the gutter. [`4e60fbf`](https://github.com/EagleoutIce/satex-analyzer/commit/4e60fbf) [`7319b01`](https://github.com/EagleoutIce/satex-analyzer/commit/7319b01)
- `feat` **Go to.** Go to options, colors and column types, and package documentation in completions. [`6ee8c88`](https://github.com/EagleoutIce/satex-analyzer/commit/6ee8c88) [`4fbd4cd`](https://github.com/EagleoutIce/satex-analyzer/commit/4fbd4cd)
- `feat` **TikZ previews.** Completions preview TikZ drawings and suggest the closest name. [`760b810`](https://github.com/EagleoutIce/satex-analyzer/commit/760b810) [`a5f832c`](https://github.com/EagleoutIce/satex-analyzer/commit/a5f832c)

### VS Code and other editors

- `feat` **VS Code.** Gets every widget, the library and settings. [`40174d7`](https://github.com/EagleoutIce/satex-analyzer/commit/40174d7) [`20c6d00`](https://github.com/EagleoutIce/satex-analyzer/commit/20c6d00) [`da25261`](https://github.com/EagleoutIce/satex-analyzer/commit/da25261)
- `feat` **Extension build.** `cargo vscode` builds and installs the extension. [`640f1e5`](https://github.com/EagleoutIce/satex-analyzer/commit/640f1e5)
- `feat` **IntelliJ plugin.** Based on LSP4IJ. [`05dfeee`](https://github.com/EagleoutIce/satex-analyzer/commit/05dfeee)

### Lints

- `fix` **Graphics paths.** A missing image suggests `\graphicspath` instead of reporting a missing package. [`5cca876`](https://github.com/EagleoutIce/satex-analyzer/commit/5cca876)
- `fix` **Fewer false positives.**  [`be400e6`](https://github.com/EagleoutIce/satex-analyzer/commit/be400e6) [`cd0354b`](https://github.com/EagleoutIce/satex-analyzer/commit/cd0354b) [`0909180`](https://github.com/EagleoutIce/satex-analyzer/commit/0909180) [`bedf0ef`](https://github.com/EagleoutIce/satex-analyzer/commit/bedf0ef)
- `fix` **Uncertain findings.** Uncertain findings are notes, not errors. [`cde9439`](https://github.com/EagleoutIce/satex-analyzer/commit/cde9439) [`86359a0`](https://github.com/EagleoutIce/satex-analyzer/commit/86359a0) [`90f5393`](https://github.com/EagleoutIce/satex-analyzer/commit/90f5393)
- `fix` **Clever references.** Typed references become `\cref`, loading cleveref when needed. [`442ee8e`](https://github.com/EagleoutIce/satex-analyzer/commit/442ee8e) [`1a1da0b`](https://github.com/EagleoutIce/satex-analyzer/commit/1a1da0b)
- `fix` **One finding.** One finding per `\cite`, and duplicate labels only where LaTeX warns. [`aead4e8`](https://github.com/EagleoutIce/satex-analyzer/commit/aead4e8) [`3d5d4b7`](https://github.com/EagleoutIce/satex-analyzer/commit/3d5d4b7) [`e548a61`](https://github.com/EagleoutIce/satex-analyzer/commit/e548a61)
- `fix` **Undefined colors.** Undefined colors only where xcolor reports them. [`8bf8a22`](https://github.com/EagleoutIce/satex-analyzer/commit/8bf8a22)
- `feat` **Clone lint.** `clones` reports near-duplicate blocks. [`b28c7c1`](https://github.com/EagleoutIce/satex-analyzer/commit/b28c7c1)
- `feat` **Citation lints.** Lints for `et al.` and biblatex, and a BibTeX to biblatex migration. [`f60be55`](https://github.com/EagleoutIce/satex-analyzer/commit/f60be55) [`45ceb45`](https://github.com/EagleoutIce/satex-analyzer/commit/45ceb45)
- `feat` **Table lints.** Rules check table typography and undefined cref formats. [`572442f`](https://github.com/EagleoutIce/satex-analyzer/commit/572442f) [`abde87a`](https://github.com/EagleoutIce/satex-analyzer/commit/abde87a) [`3617ffa`](https://github.com/EagleoutIce/satex-analyzer/commit/3617ffa)
- `feat` **Rule numbers.** Rules keep their numbers, and findings are grouped by rule. [`261a0e7`](https://github.com/EagleoutIce/satex-analyzer/commit/261a0e7) [`f3ac51b`](https://github.com/EagleoutIce/satex-analyzer/commit/f3ac51b) [`960d8c0`](https://github.com/EagleoutIce/satex-analyzer/commit/960d8c0)

### Analysis

- `fix` **Huge boxes.** No crash on boxes of huge size. [`199ef55`](https://github.com/EagleoutIce/satex-analyzer/commit/199ef55)
- `fix` **Exact pdfTeX.** More primitives match pdfTeX exactly. [`15e2c6b`](https://github.com/EagleoutIce/satex-analyzer/commit/15e2c6b)
- `fix` **Unknown catcodes.** A catcode change for an unknown character leaves `{`, `}` and `\` alone. [`9327f51`](https://github.com/EagleoutIce/satex-analyzer/commit/9327f51)
- `fix` **Built names.** Fewer paths for names built from unknown text. [`5703f45`](https://github.com/EagleoutIce/satex-analyzer/commit/5703f45)
- `fix` **Class options.** Class options no longer invalidate every package cache. [`7c6fe9c`](https://github.com/EagleoutIce/satex-analyzer/commit/7c6fe9c)
- `fix` **Note columns.** No false errors with KOMA-Script's notecolumn. [`a3be187`](https://github.com/EagleoutIce/satex-analyzer/commit/a3be187) [`7eda937`](https://github.com/EagleoutIce/satex-analyzer/commit/7eda937)
- `fix` **Float captions.** Captions of `[h]` floats stay in the typeset text. [`c510435`](https://github.com/EagleoutIce/satex-analyzer/commit/c510435)
- `fix` **More precise numbers.** See [typed unknown text](doc/wiki/domains.md#unknown-text). [`e6255b9`](https://github.com/EagleoutIce/satex-analyzer/commit/e6255b9) [`52f1c7a`](https://github.com/EagleoutIce/satex-analyzer/commit/52f1c7a) [`5352e4f`](https://github.com/EagleoutIce/satex-analyzer/commit/5352e4f) [`a796fe0`](https://github.com/EagleoutIce/satex-analyzer/commit/a796fe0)
- `fix` **More precise joins.** See [the join](doc/wiki/domains.md#the-join-in-general). [`f827f03`](https://github.com/EagleoutIce/satex-analyzer/commit/f827f03) [`f47ac1b`](https://github.com/EagleoutIce/satex-analyzer/commit/f47ac1b) [`3495a7d`](https://github.com/EagleoutIce/satex-analyzer/commit/3495a7d) [`0e47ccb`](https://github.com/EagleoutIce/satex-analyzer/commit/0e47ccb)
- `fix` **Loops end.** See [call summaries](doc/wiki/domains.md#call-summaries). [`d4b6fa3`](https://github.com/EagleoutIce/satex-analyzer/commit/d4b6fa3) [`af60255`](https://github.com/EagleoutIce/satex-analyzer/commit/af60255) [`1adff24`](https://github.com/EagleoutIce/satex-analyzer/commit/1adff24) [`6b50406`](https://github.com/EagleoutIce/satex-analyzer/commit/6b50406)
- `fix` **Certain errors.** See [soundness invariant](doc/wiki/domains.md#soundness-invariant). [`8ff098e`](https://github.com/EagleoutIce/satex-analyzer/commit/8ff098e) [`0d387ac`](https://github.com/EagleoutIce/satex-analyzer/commit/0d387ac) [`5712ab7`](https://github.com/EagleoutIce/satex-analyzer/commit/5712ab7)
- `fix` **Restored state.** Groups and output routines restore what they saved. [`59d1ae1`](https://github.com/EagleoutIce/satex-analyzer/commit/59d1ae1) [`cf04851`](https://github.com/EagleoutIce/satex-analyzer/commit/cf04851) [`e5d53f0`](https://github.com/EagleoutIce/satex-analyzer/commit/e5d53f0) [`04b0533`](https://github.com/EagleoutIce/satex-analyzer/commit/04b0533)
- `fix` **Closer typesetting.** Alignments, math styles and hyphenation are closer to TeX. [`e38b36f`](https://github.com/EagleoutIce/satex-analyzer/commit/e38b36f) [`484f4d6`](https://github.com/EagleoutIce/satex-analyzer/commit/484f4d6) [`884f40f`](https://github.com/EagleoutIce/satex-analyzer/commit/884f40f) [`3b8ae10`](https://github.com/EagleoutIce/satex-analyzer/commit/3b8ae10) [`4331fe3`](https://github.com/EagleoutIce/satex-analyzer/commit/4331fe3) [`27d3cf4`](https://github.com/EagleoutIce/satex-analyzer/commit/27d3cf4)
- `fix` **Page breaks.** See [deferred material](doc/wiki/domains.md#files-written-in-the-run). [`b3abcbc`](https://github.com/EagleoutIce/satex-analyzer/commit/b3abcbc) [`7e5acb5`](https://github.com/EagleoutIce/satex-analyzer/commit/7e5acb5) [`0d4c944`](https://github.com/EagleoutIce/satex-analyzer/commit/0d4c944) [`f49169a`](https://github.com/EagleoutIce/satex-analyzer/commit/f49169a)
- `fix` **Exact scans.** See [one-of values](doc/wiki/domains.md#sets-of-values). [`a6a7830`](https://github.com/EagleoutIce/satex-analyzer/commit/a6a7830) [`d9e4316`](https://github.com/EagleoutIce/satex-analyzer/commit/d9e4316) [`490a0f5`](https://github.com/EagleoutIce/satex-analyzer/commit/490a0f5) [`5b62065`](https://github.com/EagleoutIce/satex-analyzer/commit/5b62065)
- `fix` **Missing packages.** A missing package no longer ends the analysis. [`bc78fff`](https://github.com/EagleoutIce/satex-analyzer/commit/bc78fff) [`18d31c8`](https://github.com/EagleoutIce/satex-analyzer/commit/18d31c8)
- `fix` **Magic comments.** Magic comments can select plain TeX. [`ed98f45`](https://github.com/EagleoutIce/satex-analyzer/commit/ed98f45) [`53c3d56`](https://github.com/EagleoutIce/satex-analyzer/commit/53c3d56)
- `fix` **Written files.** Every written file reaches the next run. [`94760be`](https://github.com/EagleoutIce/satex-analyzer/commit/94760be) [`9875e23`](https://github.com/EagleoutIce/satex-analyzer/commit/9875e23) [`06d6afe`](https://github.com/EagleoutIce/satex-analyzer/commit/06d6afe) [`49d686e`](https://github.com/EagleoutIce/satex-analyzer/commit/49d686e)
- `fix` **Complete replays.** Cache replays are complete. [`54bfbc2`](https://github.com/EagleoutIce/satex-analyzer/commit/54bfbc2) [`7ea0631`](https://github.com/EagleoutIce/satex-analyzer/commit/7ea0631) [`fbc7634`](https://github.com/EagleoutIce/satex-analyzer/commit/fbc7634)
- `fix` **Portable caches.** Cache keys are the same on every platform. [`b65d1b1`](https://github.com/EagleoutIce/satex-analyzer/commit/b65d1b1) [`c85d25f`](https://github.com/EagleoutIce/satex-analyzer/commit/c85d25f) [`a686f08`](https://github.com/EagleoutIce/satex-analyzer/commit/a686f08) [`4973535`](https://github.com/EagleoutIce/satex-analyzer/commit/4973535)
- `fix` **Lock-free caches.** Caches work without file locks, for example on network drives. [`a8c7530`](https://github.com/EagleoutIce/satex-analyzer/commit/a8c7530) [`a0d9fc8`](https://github.com/EagleoutIce/satex-analyzer/commit/a0d9fc8) [`e1220cb`](https://github.com/EagleoutIce/satex-analyzer/commit/e1220cb)
- `fix` **Clean limits.** Memory and time limits stop a build cleanly with its last complete run. [`5832594`](https://github.com/EagleoutIce/satex-analyzer/commit/5832594) [`e8362b4`](https://github.com/EagleoutIce/satex-analyzer/commit/e8362b4) [`71a431b`](https://github.com/EagleoutIce/satex-analyzer/commit/71a431b) [`26fa2db`](https://github.com/EagleoutIce/satex-analyzer/commit/26fa2db)
- `fix` **Configured engine.** `satex compile` uses the engine set in latexmkrc. [`ce581f1`](https://github.com/EagleoutIce/satex-analyzer/commit/ce581f1)
- `fix` **Sandboxed scripts.** `build.lua` runs sandboxed. [`29ae6e3`](https://github.com/EagleoutIce/satex-analyzer/commit/29ae6e3) [`4354840`](https://github.com/EagleoutIce/satex-analyzer/commit/4354840)
- `feat` **Colors are tracked.** See [colors](doc/wiki/domains.md#colors). [`aed0ae1`](https://github.com/EagleoutIce/satex-analyzer/commit/aed0ae1)
- `feat` **Memory limit.** Memory is limited per run and per process. [`6fde68e`](https://github.com/EagleoutIce/satex-analyzer/commit/6fde68e)
- `feat` **Build order.** Builds follow latexmk, with output directories and resumed reruns. [`816fdad`](https://github.com/EagleoutIce/satex-analyzer/commit/816fdad) [`a101964`](https://github.com/EagleoutIce/satex-analyzer/commit/a101964)
- `feat` **Join report.** Report why two paths were not joined. [`303f218`](https://github.com/EagleoutIce/satex-analyzer/commit/303f218)
- `perf` **Cached documents.** Unchanged documents come straight from the cache. [`d2dbb95`](https://github.com/EagleoutIce/satex-analyzer/commit/d2dbb95) [`8e378c3`](https://github.com/EagleoutIce/satex-analyzer/commit/8e378c3) [`46842cf`](https://github.com/EagleoutIce/satex-analyzer/commit/46842cf)

### CLI

- `feat` **Compile command.** `satex compile` builds with latexmk and explains the log. [`28e9bc1`](https://github.com/EagleoutIce/satex-analyzer/commit/28e9bc1)
- `feat` **Progress report.** Progress, hotspots and a cache report. [`ddee2ce`](https://github.com/EagleoutIce/satex-analyzer/commit/ddee2ce)
- `feat` **Shell completions.** Shells complete satex's commands. [`f0699ca`](https://github.com/EagleoutIce/satex-analyzer/commit/f0699ca)

### Site and docs

- `fix` **Site deployment.** The site deploys again.
- `fix` **Page links.** Every in-page link works. [`8028fda`](https://github.com/EagleoutIce/satex-analyzer/commit/8028fda)
- `fix` **Exact semantics.** The semantics pages match tex.web and the code. [`2e43003`](https://github.com/EagleoutIce/satex-analyzer/commit/2e43003) [`566fb52`](https://github.com/EagleoutIce/satex-analyzer/commit/566fb52) [`74777e5`](https://github.com/EagleoutIce/satex-analyzer/commit/74777e5) [`6d534b2`](https://github.com/EagleoutIce/satex-analyzer/commit/6d534b2) [`23e02be`](https://github.com/EagleoutIce/satex-analyzer/commit/23e02be) [`2be133d`](https://github.com/EagleoutIce/satex-analyzer/commit/2be133d) [`8757fc4`](https://github.com/EagleoutIce/satex-analyzer/commit/8757fc4)
- `feat` **Highlighted output.** Highlighted command output on the docs pages. [`b0d090f`](https://github.com/EagleoutIce/satex-analyzer/commit/b0d090f)
- `feat` **Front page.** More of the showcase stands on the first screen. [`2f8a357`](https://github.com/EagleoutIce/satex-analyzer/commit/2f8a357) [`fd50308`](https://github.com/EagleoutIce/satex-analyzer/commit/fd50308) [`3e8a887`](https://github.com/EagleoutIce/satex-analyzer/commit/3e8a887) [`641737d`](https://github.com/EagleoutIce/satex-analyzer/commit/641737d)
- `docs` **Wiki pages.** New pages explain the type lattice, precision and why TeX is hard. [`5083317`](https://github.com/EagleoutIce/satex-analyzer/commit/5083317) [`3a04299`](https://github.com/EagleoutIce/satex-analyzer/commit/3a04299) [`85e15a6`](https://github.com/EagleoutIce/satex-analyzer/commit/85e15a6)
- `feat` **Hover cards.** Control sequences on the pages have hover cards. [`3b86d4b`](https://github.com/EagleoutIce/satex-analyzer/commit/3b86d4b)
- `docs` **This changelog.** It is also on the site. [`4e72dd7`](https://github.com/EagleoutIce/satex-analyzer/commit/4e72dd7)

### Build and infrastructure

- `build` **Faster CI.** Shards reuse one build. [`03858a7`](https://github.com/EagleoutIce/satex-analyzer/commit/03858a7) [`61992f1`](https://github.com/EagleoutIce/satex-analyzer/commit/61992f1) [`31d41cf`](https://github.com/EagleoutIce/satex-analyzer/commit/31d41cf) [`b8031fc`](https://github.com/EagleoutIce/satex-analyzer/commit/b8031fc)
- `build` **Incremental CI.** Pages are built from `main`. [`ff16822`](https://github.com/EagleoutIce/satex-analyzer/commit/ff16822) [`7397e7c`](https://github.com/EagleoutIce/satex-analyzer/commit/7397e7c)
- `build` **Benchmarks across releases.** A page compares the releases. [`9a9de54`](https://github.com/EagleoutIce/satex-analyzer/commit/9a9de54)
- `build` **Developer tools.** They stand behind a `tools` feature. [`8bfbc07`](https://github.com/EagleoutIce/satex-analyzer/commit/8bfbc07)

## v0.1.0 (2026-09-25)

First public version: the abstract interpreter for (La)TeX with lints, a language server, a CLI for Windows, macOS and Linux, and the wiki. [`5af9583`](https://github.com/EagleoutIce/satex-analyzer/commit/5af9583) [`5570f80`](https://github.com/EagleoutIce/satex-analyzer/commit/5570f80)**The completion list on the page never covers the picture, the formula being typed or a heading.** It opens below, above or beside the caret, narrowed into free room if needed, wherever it hides the least page text.
