# Changelog

Every entry has a badge: `feat` a feature, `fix` a bug fix, `perf` speed, `docs` documentation.
An entry that matters only on some TeX Live versions has a second badge naming them, such as `TL 2019` or `TL ≤ 2022`.

## Unreleased

## v0.2.11 (2027-01-02)

SaTeX now checks a document against TeX Live 2019 to 2026, searches all CTAN and TeX Live packages in a package database, runs the real docstrip on `.dtx` sources, ships a GitHub Action and reads hand-drawn figures and formulas in the playground. It fixes security problems, so updating is recommended.

### Changed behavior
- `fix` **Exit codes.** `satex lint` exits 1 on errors only (`lints.fail-on`), `satex compile` when it writes no PDF and `satex query` when it finds nothing of a name you asked for. [`cb1879c`](https://github.com/EagleoutIce/satex-analyzer/commit/cb1879c) [`258c211`](https://github.com/EagleoutIce/satex-analyzer/commit/258c211) [`39e91b5`](https://github.com/EagleoutIce/satex-analyzer/commit/39e91b5) [`951965b`](https://github.com/EagleoutIce/satex-analyzer/commit/951965b)
- `fix` **Own settings.** `compile.system`, TeX trees and timeouts come from your own config, and Lua sees only `lua.environment`. [`88c5475`](https://github.com/EagleoutIce/satex-analyzer/commit/88c5475) [`b46b233`](https://github.com/EagleoutIce/satex-analyzer/commit/b46b233) [`31b18a3`](https://github.com/EagleoutIce/satex-analyzer/commit/31b18a3)
- `fix` **Unsafe fixes.** Edits of `$$`, DOIs, URLs, a stray `}` and new TikZ libraries now need `--unsafe-fixes`. [`5621f58`](https://github.com/EagleoutIce/satex-analyzer/commit/5621f58) [`7b4083a`](https://github.com/EagleoutIce/satex-analyzer/commit/7b4083a) [`dfc409b`](https://github.com/EagleoutIce/satex-analyzer/commit/dfc409b)
- `fix` **Network access.** TCP `satex lsp` needs a token so that a stranger cannot end it, private hosts need `lints.links.private_hosts`, and `tlver fetch --url` needs `--sha256`. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f) [`dffbfdc`](https://github.com/EagleoutIce/satex-analyzer/commit/dffbfdc) [`3a68f89`](https://github.com/EagleoutIce/satex-analyzer/commit/3a68f89) [`88f1b8d`](https://github.com/EagleoutIce/satex-analyzer/commit/88f1b8d)
- `fix` **Prose defaults.** `lints.quiet-arguments.commands` and `cache.index.common` are now empty, so `\todo` text is checked. [`9cf700e`](https://github.com/EagleoutIce/satex-analyzer/commit/9cf700e)
- `feat` **Renamed commands.** `summary`, `scope`, `explain`, `controls`, `tokens`, `updates`, `clones` moved to `satex query`, `distribution` is `query project`, `pgfkeys` is `keys`. [`3159a2c`](https://github.com/EagleoutIce/satex-analyzer/commit/3159a2c) [`2189140`](https://github.com/EagleoutIce/satex-analyzer/commit/2189140) [`90ddc2c`](https://github.com/EagleoutIce/satex-analyzer/commit/90ddc2c)
- `fix` **Exports rows.** `query exports` has one row per name and file, with `role` in place of the marks `+name` and `=name`. [`f2825021`](https://github.com/EagleoutIce/satex-analyzer/commit/f2825021)
- `fix` **Expansion counts.** `query expansions` counts a name per meaning, and loading LaTeX differs from pdfTeX by one of 29 million. [`0174f018e`](https://github.com/EagleoutIce/satex-analyzer/commit/0174f018e) [`450954fa3`](https://github.com/EagleoutIce/satex-analyzer/commit/450954fa3)
- `fix` **Release lookup.** `query tlver booktabs` finds `booktabs.sty`, and a name the data lacks is `?` and not `no`. [`989e5777c`](https://github.com/EagleoutIce/satex-analyzer/commit/989e5777c)
- `fix` **Playground manuals.** The online playground quotes the manuals of its packages, and the explain card shows those that load after the first run. [`3da3e4058`](https://github.com/EagleoutIce/satex-analyzer/commit/3da3e4058) [`21feba7`](https://github.com/EagleoutIce/satex-analyzer/commit/21feba7)
- `feat` **Trusted folders.** A project runs build files and raises limits only if trusted (`--trust` or a build in `satex gui`). [`88c5475`](https://github.com/EagleoutIce/satex-analyzer/commit/88c5475) [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f) [`3a68f89`](https://github.com/EagleoutIce/satex-analyzer/commit/3a68f89)
- `feat` **Package downloads.** `satex` asks once to download missing packages (`texmf.missing`, `texmf.packages`, `texmf.repository`). [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842)
- `feat` **Setting names.** `clones` is now `package_clones` and multi-word keys use underscores (`lints.links.cache_days`), and SaTeX names the new key for an old one. [`05a81d8c7`](https://github.com/EagleoutIce/satex-analyzer/commit/05a81d8c7) [`f3c18398b`](https://github.com/EagleoutIce/satex-analyzer/commit/f3c18398b)
- `perf` **Build rounds.** `limits.build_runs` now defaults to 4 and `limits.build_widen_after` to 2. [`0ff86fb37`](https://github.com/EagleoutIce/satex-analyzer/commit/0ff86fb37)
- `fix` **Query options.** An option of another query, such as `--depth` or `--installed`, is refused, not ignored. [`bcd0275`](https://github.com/EagleoutIce/satex-analyzer/commit/bcd0275)
- `fix` **Wrong settings.** A negative number, and a wrong key or value under `profiles.*`, is refused by name. [`88f1b8d`](https://github.com/EagleoutIce/satex-analyzer/commit/88f1b8d)
- `fix` **Guessed names.** An automatic fix writes a similar name only for a clear typo, and otherwise only suggests it. [`bcd0275`](https://github.com/EagleoutIce/satex-analyzer/commit/bcd0275)
- `fix` **Covered slides.** `query typeset` marks text that a slide hides, such as a later `\item`, as `covered`. [`bcd0275`](https://github.com/EagleoutIce/satex-analyzer/commit/bcd0275)

### Lints
- `fix` **Loop variables.** `group-local-definition` no longer reports a name a loop binds for its body. [`0cdd592`](https://github.com/EagleoutIce/satex-analyzer/commit/0cdd592)
- `fix` **False findings.** Many rules reported correct code in prose, tables, `.bib` files, pictures and packages. [`dcd1896`](https://github.com/EagleoutIce/satex-analyzer/commit/dcd1896) [`5621f58`](https://github.com/EagleoutIce/satex-analyzer/commit/5621f58) [`1402cfb`](https://github.com/EagleoutIce/satex-analyzer/commit/1402cfb)
- `fix` **Missed errors.** Some TeX, Lua, citation, label, reference and missing-file errors went unreported. [`63cb761`](https://github.com/EagleoutIce/satex-analyzer/commit/63cb761) [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26) [`4ba94c9`](https://github.com/EagleoutIce/satex-analyzer/commit/4ba94c9)
- `fix` **Stopped runs.** A run cut off by a limit is marked incomplete in JSON and SARIF, and a file too large to read is no empty file. [`88297fe`](https://github.com/EagleoutIce/satex-analyzer/commit/88297fe)
- `fix` **Unsafe edits.** `satex lint --fix` no longer joins words, breaks tables, loses the space before `...` or a paragraph break at `\vskip`, deletes a `}` that ended a broken call or keeps a fix that adds an error. [`5621f58`](https://github.com/EagleoutIce/satex-analyzer/commit/5621f58) [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26) [`95d3924`](https://github.com/EagleoutIce/satex-analyzer/commit/95d3924)
- `fix` **Finding places.** Rename, fixes and findings stood at a wrong line or column or came twice, after letters such as `ö` or a byte order mark and in macros too, and `--fix` now keeps columns right in Latin-1 files. [`4790c53`](https://github.com/EagleoutIce/satex-analyzer/commit/4790c53) [`3eea640`](https://github.com/EagleoutIce/satex-analyzer/commit/3eea640) [`97e0ad6`](https://github.com/EagleoutIce/satex-analyzer/commit/97e0ad6)
- `fix` **Rule fixes.** Fixed: `missing-bibliography`, `overfull-line`, `expl3-signature-mismatch`, `ot1-font-encoding`, `package-load-order`. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51) [`b122c0b6`](https://github.com/EagleoutIce/satex-analyzer/commit/b122c0b6) [`c02aae5`](https://github.com/EagleoutIce/satex-analyzer/commit/c02aae5)
- `fix` **No installation.** Without a TeX installation `satex lint` now says so instead of calling `\documentclass` undefined. [`84f311f`](https://github.com/EagleoutIce/satex-analyzer/commit/84f311f)
- `feat` **New rules.** Added `template-setting` (changed internals of a class or package, tuned by `report` and `allow`), `build-never-settles`, `text-after-end`, `open-at-end`, `preamble-unknown`, `at-outside-makeatletter`, `old-font-command`, `printed-no-value`, `write-without-open`, `unnumbered-label`, `ignored-request`, `missing-anchor`, `missing-character`, `missing-database`, `missing-bibliography-style`, `utf8-read-as-bytes`, `transparent-image`, `repeated-test`. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26) [`1a8dad2`](https://github.com/EagleoutIce/satex-analyzer/commit/1a8dad2) [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `feat` **Deprecated expl3.** `expl3-deprecated` names the replacement the installed kernel gives, as expltools does. [`8285575`](https://github.com/EagleoutIce/satex-analyzer/commit/8285575)
- `feat` **Security and prose.** Added `build-runs-code`, `hidden-characters`, `pdf-action`, `misleading-link`, `unread-lua`, `lua-comment-eats-code`, `comment-eats-space`, `unescaped-percent`, `abbreviation-space`, `hand-set-ordinal`, `footnote-before-punctuation` and `count-mismatch`, and `satex lint` first lists what leaves the project. [`aaac5ce`](https://github.com/EagleoutIce/satex-analyzer/commit/aaac5ce) [`04415f1`](https://github.com/EagleoutIce/satex-analyzer/commit/04415f1) [`47d7340`](https://github.com/EagleoutIce/satex-analyzer/commit/47d7340)
- `feat` **Plain messages.** Messages are shorter, say "possibly" when unsure, and what only follows from a missing file is counted, not listed. [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `feat` **Missing letters.** `letter-outside-encoding` names Greek, Cyrillic or other letters the font encoding lacks, and fixes it. [`b9b8721`](https://github.com/EagleoutIce/satex-analyzer/commit/b9b8721)
- `fix` **All TeX errors.** Errors before an argument left open on the same line are reported too. [`951965b`](https://github.com/EagleoutIce/satex-analyzer/commit/951965b)
- `fix` **Wide displays.** A formula in `\[…\]`, `$$…$$` or `equation` that is wider than its line is reported with its excess. [`bcd0275`](https://github.com/EagleoutIce/satex-analyzer/commit/bcd0275)
- `fix` **Overfull `\verb`.** A line with `\verb` that sticks out is reported by its excess. [`516cbd0`](https://github.com/EagleoutIce/satex-analyzer/commit/516cbd0)
- `fix` **Open displays.** A display that a missing `$` closes also reports "Display math should end with $$", as TeX does. [`bcd0275`](https://github.com/EagleoutIce/satex-analyzer/commit/bcd0275)
- `fix` **Running heads.** An error in the head of a page, such as a raw `&` in `\markright`, is reported on pages with text before the mark too. [`bcd0275`](https://github.com/EagleoutIce/satex-analyzer/commit/bcd0275)
- `fix` **Heads after displays.** An error in the head of a page is also reported if the page holds a display or a footnote. [`516cbd0`](https://github.com/EagleoutIce/satex-analyzer/commit/516cbd0)
- `fix` **Bibliography errors.** A raw `_`, `&` or `%` in a `.bib` field is reported at that field, as biber hands it to TeX unchanged. [`bcd0275`](https://github.com/EagleoutIce/satex-analyzer/commit/bcd0275)
- `fix` **Unreadable inputs.** A damaged image, a missing `.bst` or index style and a broken version database are reported. [`88f1b8d`](https://github.com/EagleoutIce/satex-analyzer/commit/88f1b8d)
- `fix` **Missing listings.** `\lstinputlisting` of a missing file names the file. [`bcd0275`](https://github.com/EagleoutIce/satex-analyzer/commit/bcd0275)
- `fix` **No PDF.** When TeX finds no legal `\end`, the last line of `satex lint` says that no PDF is written. [`bcd0275`](https://github.com/EagleoutIce/satex-analyzer/commit/bcd0275)
- `fix` **Cut runs.** A label or citation is not called undefined where the run left code out. [`bcd0275`](https://github.com/EagleoutIce/satex-analyzer/commit/bcd0275)
- `fix` **Index entries.** A command of your own that writes an index entry no longer counts as a citation. [`bcd0275`](https://github.com/EagleoutIce/satex-analyzer/commit/bcd0275)
- `fix` **Borrowed names.** A name that a package only binds while it looks at the next token gets no `group-local-definition`. [`bcd0275`](https://github.com/EagleoutIce/satex-analyzer/commit/bcd0275)
- `fix` **Ellipsis commas.** A comma beside `...` is no doubled punctuation. [`bcd0275`](https://github.com/EagleoutIce/satex-analyzer/commit/bcd0275)
- `fix` **Low contrast.** `low-contrast-color` no longer takes a page with filled shapes, such as a `\beamerbutton`, for white, or a thin rule for the background of the box after it.
- `fix` **Shell input.** The shell escape rule also reports `\input{|...}` in a file that the document writes itself. [`b9b8721`](https://github.com/EagleoutIce/satex-analyzer/commit/b9b8721)
- `fix` **Package suggestions.** A package is offered for an undefined name only if a trial shows that it works, and these trials no longer delay every run.
- `fix` **Used packages.** A package whose length or command the sources still name is not deleted. [`bcd0275`](https://github.com/EagleoutIce/satex-analyzer/commit/bcd0275)
- `fix` **Unwanted additions.** Automatic fixes add no unused package for quotes, and no `\end{document}` to a file without `\begin{document}`. [`88f1b8d`](https://github.com/EagleoutIce/satex-analyzer/commit/88f1b8d)
- `fix` **Included parts.** The fix that writes `\includeonly` lists the parts by the names LaTeX compares, not `.aux` files. [`bcd0275`](https://github.com/EagleoutIce/satex-analyzer/commit/bcd0275)
- `fix` **Reference names.** A reference after a word is no longer rewritten to add its name again. [`bcd0275`](https://github.com/EagleoutIce/satex-analyzer/commit/bcd0275)
- `fix` **Fonts under XeTeX.** A font that only METAFONT source gives is no longer reported as missing. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Abbreviations.** A capitalized abbreviation such as `Univ.` no longer counts as the end of a sentence. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Merged citations.** Merging two bibliography entries no longer leaves a citation that names one work twice. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Duplicate labels.** The fix renames the earlier label, so every reference prints as before. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Field findings.** A repeated field or a malformed DOI in a database is marked at its field, not at the entry. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **KOMA classes.** Commands of packages you forgot to load are checked under `scrbook` too. [`c09204eb2`](https://github.com/EagleoutIce/satex-analyzer/commit/c09204eb2)
- `fix` **Package trials.** A check that runs out of time is made again later, not kept as its answer. [`a767ecd43`](https://github.com/EagleoutIce/satex-analyzer/commit/a767ecd43)

### Analysis
- `perf` **LuaLaTeX caches.** A second LuaLaTeX run takes its preamble from the caches, and an edit in the body goes on near the edit. [`625b249`](https://github.com/EagleoutIce/satex-analyzer/commit/625b249)
- `feat` **Partly cached.** The progress line names packages that still loaded for long although a part was cached. [`625b249`](https://github.com/EagleoutIce/satex-analyzer/commit/625b249)
- `fix` **Wrapper signatures.** `\newcommand\logo[1]{\includegraphics{#1}}` takes one argument, not three. [`0cdd592`](https://github.com/EagleoutIce/satex-analyzer/commit/0cdd592)
- `fix` **Crashes and hangs.** SaTeX crashed or ran for minutes on `l3doc.dtx`, `pgfplots`, acmart, named pipes and more. [`f18063c`](https://github.com/EagleoutIce/satex-analyzer/commit/f18063c) [`a304a4b`](https://github.com/EagleoutIce/satex-analyzer/commit/a304a4b) [`b122c0b6`](https://github.com/EagleoutIce/satex-analyzer/commit/b122c0b6)
- `fix` **Undecided code.** What one branch or skipped code may set is no longer taken as sure, and a counter one arm sets is zero in the other. [`a304a4b`](https://github.com/EagleoutIce/satex-analyzer/commit/a304a4b) [`acbe80a`](https://github.com/EagleoutIce/satex-analyzer/commit/acbe80a) [`5003b43`](https://github.com/EagleoutIce/satex-analyzer/commit/5003b43)
- `fix` **Roman numbers.** `\Roman` of an unknown counter no longer cuts the run. [`516cbd0`](https://github.com/EagleoutIce/satex-analyzer/commit/516cbd0)
- `fix` **TeX behavior.** Page breaks, fonts, encodings, formats, tagged, Chinese and LuaTeX documents follow TeX more closely. [`b122c0b6`](https://github.com/EagleoutIce/satex-analyzer/commit/b122c0b6) [`0416f6a`](https://github.com/EagleoutIce/satex-analyzer/commit/0416f6a) [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Input files.** Missing inputs are reported, `\input{x}` no longer reads `x.sty`, and chapters find their root. [`5e7b44f`](https://github.com/EagleoutIce/satex-analyzer/commit/5e7b44f) [`8c4f4fe`](https://github.com/EagleoutIce/satex-analyzer/commit/8c4f4fe) [`7ae0f46`](https://github.com/EagleoutIce/satex-analyzer/commit/7ae0f46)
- `feat` **Exact margins.** With microtype, paragraphs in pdfTeX and LuaTeX break where TeX breaks them, so boxes and TikZ nodes keep their height. [`f98c2b6`](https://github.com/EagleoutIce/satex-analyzer/commit/f98c2b6)
- `perf` **Faster edits.** A check after an edit in a LuaLaTeX document reuses more of the last one. [`f98c2b6`](https://github.com/EagleoutIce/satex-analyzer/commit/f98c2b6)
- `fix` **Primitives.** `true` units, `\parshape`, `\pagetotal`, marks, `\pdflastxpos` and delayed `\write` give the values TeX gives. [`f98c2b6`](https://github.com/EagleoutIce/satex-analyzer/commit/f98c2b6)
- `fix` **Missing files.** One missing package or input no longer makes every length after it unknown. [`f98c2b6`](https://github.com/EagleoutIce/satex-analyzer/commit/f98c2b6)
- `fix` **OpenType text.** LuaTeX paragraphs, margin kerns and glyph names of OpenType fonts are measured, so microtype no longer derails a run. [`4e16321`](https://github.com/EagleoutIce/satex-analyzer/commit/4e16321)
- `fix` **Hyphenation.** pdfLaTeX documents in German, French, Swedish and other languages now break lines where TeX does. [`2ab09d05`](https://github.com/EagleoutIce/satex-analyzer/commit/2ab09d05)
- `feat` **More engines.** pTeX, upTeX, LuaHBTeX, AMSTeX and Japanese classes run, and `engine` takes a program name. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f) [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51) [`dfe92f9`](https://github.com/EagleoutIce/satex-analyzer/commit/dfe92f9)
- `feat` **Real tools.** SaTeX runs docstrip and your `.bst` file, and sorts the index as makeindex does with your `.ist`. [`3cf6a71`](https://github.com/EagleoutIce/satex-analyzer/commit/3cf6a71) [`ca381e1`](https://github.com/EagleoutIce/satex-analyzer/commit/ca381e1)
- `fix` **One date.** All runs of a build see the same date and time, so a passing minute repeats nothing. [`b2de38b61`](https://github.com/EagleoutIce/satex-analyzer/commit/b2de38b61)
- `fix` **Newest LuaLaTeX.** LaTeX 2026-11-01 documents for LuaLaTeX are analyzed to the end. [`43eab4efd`](https://github.com/EagleoutIce/satex-analyzer/commit/43eab4efd)
- `perf` **Misspelt commands.** The fix for a typo no longer waits for an index of all packages, and what a package defines is kept past the minute it was tried in. [`1c46745b8`](https://github.com/EagleoutIce/satex-analyzer/commit/1c46745b8)
- `perf` **Command start.** Several `--set` are read once and the program ends at once. [`b126ab410`](https://github.com/EagleoutIce/satex-analyzer/commit/b126ab410)
- `perf` **Faster runs.** Thesis runs peak 35% lower, `align*` pages take 9 times fewer instructions, warm KOMA lints are 10 times faster. [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26) [`10f2dde`](https://github.com/EagleoutIce/satex-analyzer/commit/10f2dde) [`0416f6a`](https://github.com/EagleoutIce/satex-analyzer/commit/0416f6a)
- `feat` **Engine choice.** A document that names no engine and fails with `pdflatex` is read and compiled with `xelatex` or `lualatex`, and `expected-load` says so. [`b9b8721`](https://github.com/EagleoutIce/satex-analyzer/commit/b9b8721)
- `fix` **Outside files.** A file read from a parent or sibling folder gets its findings. [`bcd0275`](https://github.com/EagleoutIce/satex-analyzer/commit/bcd0275)
- `fix` **Picture extensions.** A JPEG or PDF named `.png` is read by its content for pdfTeX and LuaTeX, and XeTeX gets a report for a PDF named `.png` or a JPEG named `.pdf`.
- `fix` **Page counts.** Accented text such as `\"u`, LuaLaTeX documents, and short documents with `\unvbox` on the page or `\lastbox` in a vertical box no longer count far too many possible pages. [`951965b`](https://github.com/EagleoutIce/satex-analyzer/commit/951965b) [`b9b8721`](https://github.com/EagleoutIce/satex-analyzer/commit/b9b8721)
- `fix` **Image sizes.** An image declared with a width or height, as by `\pgfimage`, has that size. [`516cbd0`](https://github.com/EagleoutIce/satex-analyzer/commit/516cbd0)
- `fix` **Space around displays.** SaTeX tells `\abovedisplayshortskip` from `\abovedisplayskip` as TeX does, and the rows of `align` and `eqnarray` count for the height of a box and for `\pagetotal`. A beamer frame with displays and `allowframebreaks` has the pages pdfLaTeX makes, and takes less time. [`516cbd0`](https://github.com/EagleoutIce/satex-analyzer/commit/516cbd0)
- `fix` **Unsettled page numbers.** An edit no longer hides a page number that never settles. [`b9b8721`](https://github.com/EagleoutIce/satex-analyzer/commit/b9b8721)
- `fix` **Outdated findings.** A finding about a missing file goes once the file is there, and findings follow a TeX Live database that is installed or removed. [`b9b8721`](https://github.com/EagleoutIce/satex-analyzer/commit/b9b8721)
- `fix` **Line ends.** A file whose lines end in a carriage return alone no longer counts as one line. [`bcd0275`](https://github.com/EagleoutIce/satex-analyzer/commit/bcd0275)
- `fix` **File encodings.** A UTF-16 file says to save it as UTF-8, and NUL bytes after `\end{document}` are no text.
- `fix` **Package loading.** `rgltxdoc`, `hanoi` and `treetex` load. [`88f1b8d`](https://github.com/EagleoutIce/satex-analyzer/commit/88f1b8d)
- `fix` **Registers of stored packages.** A package loaded inside a stored one no longer keeps the register numbers of another document. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Options of stored packages.** What a package option stands for is found at the line of this document, not of the one that stored the package. [`afadb0c`](https://github.com/EagleoutIce/satex-analyzer/commit/afadb0c)
- `fix` **Signatures in packages.** `\caption` and `\section` keep their arguments with hyperref and cleveref, as trials that break at the end of the document are made in its body. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Everyday signatures.** `\caption` and `\textcolor` show their optional argument and text, not the recovery from an error or a bare brace. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Keys a command sets.** `\captionsetup` and `\microtypesetup` no longer offer keys that TeX calls undefined. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Keys offered once.** A key that two families declare is completed only once. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Loop signatures.** `\forallglossaries` shows its optional argument and the command it assigns to.
- `fix` **Endless signatures.** A command whose trial calls never stop reading is shown with unknown arguments, not eleven optional ones. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Cold definitions.** Go to definition on a command answers at once, also for biblatex citation commands. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Wrapper keys.** Go to definition works on the key of a command around `\ref`, such as `\myref{intro}`. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Option help.** A comment above a block of options is no longer shown for options it does not describe. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Option help.** Tables, `classoption` environments and `\DescribeOption` of manuals now describe options. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Delimited macro snippets.** Completing a macro whose first argument is delimited no longer glues the argument to its name. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **References of lengths.** References and highlights find reads such as `\the\mylen`. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Duplicate references.** Each place is listed once. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Passed options.** `\PassOptionsToPackage` offers and explains options like `\usepackage` does. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Pages of slides.** The page count of a frame with a footnote, a display or a box of unknown height no longer starts too high. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Beamer bibliographies.** A `thebibliography` in a frame has the pages pdfLaTeX makes with `allowframebreaks`, and its keys are no longer called undefined labels. [`516cbd0`](https://github.com/EagleoutIce/satex-analyzer/commit/516cbd0)
- `fix` **Option list.** Options that only warn are marked deprecated, and options that raise an error are not offered. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Option list.** `graphicx` and `mathtools` no longer offer keys of their commands as package options. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Passed options.** Options a package passes on behind `\expandafter` are offered. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Keys behind macros.** Keys are offered in empty braces when a macro holds the family name. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Linked environments.** Editing an environment name ignores `\end` in verbatim text. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Option and command help.** The text from a package manual is no longer cut off at a colon, skipped for a missing period or mixed with margin notes. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Stopped Lua.** What stopped Lua may have written is told in half the time or less with `luatexja`. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **lualibs.** ConTeXt's Lua libraries, which `ctex` and others load under LuaTeX, run to their end. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Old dates.** A stored result with `\today` or `\time` is no longer shown on another date. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Shipped boxes.** A `\write` in a box register that is shipped directly, copied or set on some paths only is no longer lost. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Values of keys.** Behind `key=` in square brackets only values are completed, never the keys again. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Captions.** The lines of a caption or a `\parbox` no longer count for the paragraph around it. [`17963272c`](https://github.com/EagleoutIce/satex-analyzer/commit/17963272c)
- `fix` **Table cells.** A `p` column keeps its text in the LaTeX of 2026-11-01. [`3907f4a9d`](https://github.com/EagleoutIce/satex-analyzer/commit/3907f4a9d)
- `fix` **Parallel runs.** Runs that unpack the same archive at once all succeed. [`bb3cd29cc`](https://github.com/EagleoutIce/satex-analyzer/commit/bb3cd29cc)
- `fix` **Engine choice.** Errors before `\begin{document}` count in an input file too. [`c8c4e323a`](https://github.com/EagleoutIce/satex-analyzer/commit/c8c4e323a)

### Queries
- `fix` **Default options.** `query feature-model` finds the defaults a package executes by any command.
- `feat` **Possible errors.** `query occurrences` marks an error that depends on a value SaTeX does not know.
- `perf` **Scope listing.** `query scope --all` often takes less than half the CPU time.
- `fix` **Typeset places.** `query typeset` gives the line and column where a row begins, from 1. [`0cdd592`](https://github.com/EagleoutIce/satex-analyzer/commit/0cdd592)
- `fix` **Query answers.** Fixed wrong results and crashes of `query controls`, `outline`, `typeset`, `files`, `dependencies` and `explain`. [`9cf700e`](https://github.com/EagleoutIce/satex-analyzer/commit/9cf700e) [`1aa49a8`](https://github.com/EagleoutIce/satex-analyzer/commit/1aa49a8) [`4790c53`](https://github.com/EagleoutIce/satex-analyzer/commit/4790c53)
- `feat` **Package options.** New `query feature-model` (`limits.feature_steps`, UVL, DOT) and `query package-list`, and `query keys` lists l3keys too. [`2d513b48`](https://github.com/EagleoutIce/satex-analyzer/commit/2d513b48) [`90ddc2c`](https://github.com/EagleoutIce/satex-analyzer/commit/90ddc2c) [`70afb47`](https://github.com/EagleoutIce/satex-analyzer/commit/70afb47)
- `feat` **TeX Live compat.** `query compat` and `texlive-compat` check TeX Live 2019 to 2026, with data from `satex cache tlver fetch`. [`5441068`](https://github.com/EagleoutIce/satex-analyzer/commit/5441068) [`1b2f3d1`](https://github.com/EagleoutIce/satex-analyzer/commit/1b2f3d1) [`11dea62`](https://github.com/EagleoutIce/satex-analyzer/commit/11dea62)
- `feat` **More facts.** New `query outline`, `definitions` columns `means` and `part_of`, and `explain` field `left_out`. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f) [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `feat` **Command lookup.** `satex query explain '\includegraphics'` works without a document and names the package to load. [`b9b8721`](https://github.com/EagleoutIce/satex-analyzer/commit/b9b8721)
- `fix` **Argument hints.** `query explain` takes a document command's arguments from its own specification, so `\qty` and `\SI` gain none, and a key list such as `[width=2cm]` is typed `options`, not `dimen`. [`b9b8721`](https://github.com/EagleoutIce/satex-analyzer/commit/b9b8721)
- `fix` **Look-ahead arguments.** `query explain` shows the `(trim)` of `\cmidrule` and alike from installed packages. [`bcd0275`](https://github.com/EagleoutIce/satex-analyzer/commit/bcd0275)
- `fix` **Outline pages.** `query outline` gives a float the page it is printed on, and `3+` where a heading may be on a later page. [`bcd0275`](https://github.com/EagleoutIce/satex-analyzer/commit/bcd0275)
- `fix` **Columns and long tables.** A short document with `multicols`, a `longtable` or upLaTeX text counts as one page, and a kanji box that upLaTeX only measures is not shown. `query typeset` writes `maybe` at a page that depends on an assumed choice, and a full column of `twocolumn` is no longer a page of its own. A top float no longer adds a page to the count. A display before a float or a heading no longer makes the page unsure, and `3–?` is shown where floats still wait. [`516cbd0`](https://github.com/EagleoutIce/satex-analyzer/commit/516cbd0)
- `fix` **Arguments.** `\pgfuseimage` and other commands that work only in an environment show the arguments they take. [`52108f9f4`](https://github.com/EagleoutIce/satex-analyzer/commit/52108f9f4)
- `fix` **Smaller slices.** `satex slice` drops definitions and calls that only `\begin{document}` or the `.aux` file reads, forwards too.
- `fix` **Unknown dates.** `query typeset` with `clock=unknown` splits paragraphs, counts pages and sets spaces as on a known day.
- `fix` **Argument types.** `query explain '\includegraphics'` names the type of its argument from every folder.
- `fix` **Option order.** `query feature-model` says which option wins whatever order they come in.

### Compile
- `fix` **Build tools.** `satex compile` runs the right tools and passes, finds a `.bib` from an output folder and loses no `\input` text (`load.tools`). [`9098c26`](https://github.com/EagleoutIce/satex-analyzer/commit/9098c26) [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842) [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `feat` **Build report.** `satex compile` names the PDF, its pages, the log and settings files and the program it runs, `--view-log` opens the log, and `-vvv` says why it ran again. [`4ba79e2`](https://github.com/EagleoutIce/satex-analyzer/commit/4ba79e2) [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51) [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842) [`88f1b8d`](https://github.com/EagleoutIce/satex-analyzer/commit/88f1b8d)
- `perf` **Watched builds.** `satex compile` resumes a waiting engine even without its preamble format, and starts second passes past the preamble. [`b9b8721`](https://github.com/EagleoutIce/satex-analyzer/commit/b9b8721)
- `fix` **Unfinished builds.** A killed engine, a full disk or a file saved while a pass ran no longer counts as up to date, and the last good PDF stays.
- `fix` **Preamble formats.** Other documents no longer push out a format in use, and a failed format build says why and when it is tried again. [`b9b8721`](https://github.com/EagleoutIce/satex-analyzer/commit/b9b8721)
- `fix` **Old labels.** After an edit, a document that tests a label no longer relies on the label of its last build. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)

### Command line and configuration
- `fix` **Verbose output.** `satex lint -v` no longer lists texts of its own as files read. [`0cdd592`](https://github.com/EagleoutIce/satex-analyzer/commit/0cdd592)
- `fix` **Stale caches.** Stale, damaged or shared caches could change findings. [`7618aa1`](https://github.com/EagleoutIce/satex-analyzer/commit/7618aa1) [`47e61d3`](https://github.com/EagleoutIce/satex-analyzer/commit/47e61d3) [`3a0ada1`](https://github.com/EagleoutIce/satex-analyzer/commit/3a0ada1)
- `fix` **Command line.** Fixed watch mode, shell completion, config files, `--threads 0`, piped input, wide characters and progress. [`c5dc93fe`](https://github.com/EagleoutIce/satex-analyzer/commit/c5dc93fe) [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f) [`5b8e865`](https://github.com/EagleoutIce/satex-analyzer/commit/5b8e865)
- `fix` **Clear words.** Messages say undefined for names nobody defined and unknown for what SaTeX cannot tell, and `query explain` quotes manuals. [`33af896e`](https://github.com/EagleoutIce/satex-analyzer/commit/33af896e)
- `feat` **Query help.** `satex query NAME --help` explains one query with examples, `--list` has an example each, and every query takes names: `satex query exports tikz`. [`f2825021`](https://github.com/EagleoutIce/satex-analyzer/commit/f2825021)
- `feat` **Cache commands.** New `satex cache fetch`, `verify`, `build` for any package, `prune --size` and `cache.keep_versions`. [`d924482`](https://github.com/EagleoutIce/satex-analyzer/commit/d924482) [`7fb2fcb`](https://github.com/EagleoutIce/satex-analyzer/commit/7fb2fcb) [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `feat` **CI and packaging.** New GitHub Action (inputs like `kernel`), an Arch `PKGBUILD` and the agent skill `skills/satex`. [`cc2175c`](https://github.com/EagleoutIce/satex-analyzer/commit/cc2175c) [`d924482`](https://github.com/EagleoutIce/satex-analyzer/commit/d924482) [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `feat` **Package archives.** `satex lint` checks a package folder or archive (`archive.max_size`, `archive.max_files`). [`5d701249`](https://github.com/EagleoutIce/satex-analyzer/commit/5d701249) [`ced46ba`](https://github.com/EagleoutIce/satex-analyzer/commit/ced46ba) [`b46b233`](https://github.com/EagleoutIce/satex-analyzer/commit/b46b233)
- `feat` **Live insight.** `satex trace -i` steps through a run, and `satex lint` lists findings while it still runs. [`ff526d1`](https://github.com/EagleoutIce/satex-analyzer/commit/ff526d1) [`f1f3df7`](https://github.com/EagleoutIce/satex-analyzer/commit/f1f3df7) [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `feat` **Settings.** New or fixed: `limits.loop_steps`, `limits.file`, `limits.memory`, `limits.seconds`, `limits.threads`, `limits.cache_size`, `limits.search_entries`, `limits.name_spellings`, `limits.widened_step_cost`, `lints.wrong-dash.names`, `limits.rule_steps`, `limits.count_rounds`, `lsp.files_check_ms`, `cache.kernel_build`, `bib.style`, `editors`, `texlive.root`, `cache.dir`, and a `test` profile for l3build tests. [`33f2bcb`](https://github.com/EagleoutIce/satex-analyzer/commit/33f2bcb) [`b46b233`](https://github.com/EagleoutIce/satex-analyzer/commit/b46b233) [`e89ca63`](https://github.com/EagleoutIce/satex-analyzer/commit/e89ca63)
- `feat` **Settings list.** `satex query config` lists the config files that apply and each setting that differs from its default, with the place that set it. [`88f1b8d`](https://github.com/EagleoutIce/satex-analyzer/commit/88f1b8d)
- `fix` **Long stalls.** `--threads 5000`, a huge `\romannumeral` number or a config file full of wrong values no longer stalls a run, and no more threads start than the machine has cores. [`88f1b8d`](https://github.com/EagleoutIce/satex-analyzer/commit/88f1b8d)
- `fix` **Deep search paths.** A project's `//` search path keeps one folder for 25 of `limits.search_entries`, so a huge tree no longer stalls the run. [`88f1b8d`](https://github.com/EagleoutIce/satex-analyzer/commit/88f1b8d)
- `fix` **Endless slices.** `satex slice` no longer hangs on a file that writes a file and reads it back. [`951965b`](https://github.com/EagleoutIce/satex-analyzer/commit/951965b)
- `fix` **Written commands.** A slice keeps the definition of a protected command that `\typeout` or `\write` only names.
- `fix` **Kept pages.** The playground's PDF no longer vanishes for a moment while you type.
- `fix` **Half formulas.** A formula you are still typing no longer breaks the page for a moment.
- `fix` **Stopped builds.** A build stopped from outside is built again, not remembered as a failure.
- `fix` **Slice contents.** A preamble macro no longer pulls later paragraphs into a slice, and two kept paragraphs stay two. [`b9b8721`](https://github.com/EagleoutIce/satex-analyzer/commit/b9b8721)
- `fix` **Profile settings.** `--set profiles.document.…` of the profile in force now changes the run. [`bcd0275`](https://github.com/EagleoutIce/satex-analyzer/commit/bcd0275)
- `fix` **Piped input.** `-f -` shows the text of a file without a preamble, and JSON findings of a piped document carry `edits` and `applicability`. [`4b443c9`](https://github.com/EagleoutIce/satex-analyzer/commit/4b443c9)
- `fix` **Cache cleanup.** `satex cache` also counts, prunes and clears the caches of other TeX Live releases. [`2deebe831`](https://github.com/EagleoutIce/satex-analyzer/commit/2deebe831)

### Playground
- `fix` **Tab.** Tab right after a command name takes the command of the finished list, also while satex is busy.
- `fix` **Table cells.** Text typed into a table cell stays whole and in its place while a build of its first letters lands.
- `fix` **Completion.** The list of a project just opened no longer offers the half-typed command itself.
- `fix` **Package search.** Every package found says where the words stand, also when only its manual or description has them.
- `fix` **Place kept.** The PDF page in view stays where it is when a build changes the paper size, and a click counts where it was pressed.
- `fix` **Typing and dialogs.** Typing and clicking in the PDF, dialogs and menus could lose or garble text. [`4760676`](https://github.com/EagleoutIce/satex-analyzer/commit/4760676) [`5373884`](https://github.com/EagleoutIce/satex-analyzer/commit/5373884) [`dce0af6`](https://github.com/EagleoutIce/satex-analyzer/commit/dce0af6)
- `fix` **Typed rows.** Text typed at the foot of a page or above a picture keeps its line and covers nothing. [`19082b5f`](https://github.com/EagleoutIce/satex-analyzer/commit/19082b5f)
- `fix` **Browser builds.** Fixed lost drafts, crashes, babel, plain TeX and XeLaTeX builds, text symbols and the phone layout. [`f057246`](https://github.com/EagleoutIce/satex-analyzer/commit/f057246) [`1e1e20b`](https://github.com/EagleoutIce/satex-analyzer/commit/1e1e20b) [`263787d`](https://github.com/EagleoutIce/satex-analyzer/commit/263787d)
- `feat` **Drawing by hand.** Draw figures with a pen, turn strokes into TikZ and have drawn formulas read. [`f04ebea`](https://github.com/EagleoutIce/satex-analyzer/commit/f04ebea) [`51aa7a1`](https://github.com/EagleoutIce/satex-analyzer/commit/51aa7a1) [`c4da2f51`](https://github.com/EagleoutIce/satex-analyzer/commit/c4da2f51)
- `feat` **New helpers.** A document information dialog, checks against older TeX Live, and snow and penguins until January 6. [`e2de6f8`](https://github.com/EagleoutIce/satex-analyzer/commit/e2de6f8) [`7683acb`](https://github.com/EagleoutIce/satex-analyzer/commit/7683acb) [`5942c01e`](https://github.com/EagleoutIce/satex-analyzer/commit/5942c01e)
- `perf` **Browser speed.** A tab takes half the memory, the Files diff is 20 and Typeset 70 times faster. [`f057246`](https://github.com/EagleoutIce/satex-analyzer/commit/f057246) [`4f00e7e`](https://github.com/EagleoutIce/satex-analyzer/commit/4f00e7e) [`5315d26`](https://github.com/EagleoutIce/satex-analyzer/commit/5315d26)
- `fix` **Typing in PDF.** Text typed after Enter stays, titles keep their font and place, and a caption typed past one line stands at once where the build sets it. [`951965b`](https://github.com/EagleoutIce/satex-analyzer/commit/951965b) [`b9b8721`](https://github.com/EagleoutIce/satex-analyzer/commit/b9b8721)
- `fix` **Stopped PDF builds.** A PDF build that dies says so, and the next one starts afresh. [`b9b8721`](https://github.com/EagleoutIce/satex-analyzer/commit/b9b8721)
- `fix` **Cancelled inserts.** Cancel after Insert takes back only the template, never text typed since. [`b9b8721`](https://github.com/EagleoutIce/satex-analyzer/commit/b9b8721)
- `fix` **Playground Draw.** Opening Draw on a large document no longer restarts the analyzer. [`bcd0275`](https://github.com/EagleoutIce/satex-analyzer/commit/bcd0275)
- `fix` **Symbol search.** The Draw page searches all tables of the symbol list again. [`88f1b8d`](https://github.com/EagleoutIce/satex-analyzer/commit/88f1b8d)
- `fix` **Slanted symbols.** The drawn symbol search also reads a drawing leaned either way, so a slanted `+` is not taken for `\ne`. [`868143a`](https://github.com/EagleoutIce/satex-analyzer/commit/868143a)
- `fix` **PDF tab.** The first click on it no longer blocks the page for up to two seconds. [`88f1b8d`](https://github.com/EagleoutIce/satex-analyzer/commit/88f1b8d)
- `fix` **Loading bar.** It ends with the run of the open document, not with that of the project's other files. [`b9b8721`](https://github.com/EagleoutIce/satex-analyzer/commit/b9b8721)
- `fix` **Findings count.** It shows `…` instead of `0` until the first check is done. [`88f1b8d`](https://github.com/EagleoutIce/satex-analyzer/commit/88f1b8d)
- `fix` **Lint rules.** The menu opens the table of rules. [`88f1b8d`](https://github.com/EagleoutIce/satex-analyzer/commit/88f1b8d)
- `fix` **File menu.** The `+` menu of the playground's file tree is no longer cut off. [`88f1b8d`](https://github.com/EagleoutIce/satex-analyzer/commit/88f1b8d)
- `fix` **Playground header.** It is as wide as the window, like the editor below it. [`88f1b8d`](https://github.com/EagleoutIce/satex-analyzer/commit/88f1b8d)
- `fix` **First findings.** Findings appear even when checking a package takes long. [`ef6091f2a`](https://github.com/EagleoutIce/satex-analyzer/commit/ef6091f2a)
- `fix` **Macro tints.** They no longer vanish when two builds follow each other quickly. [`4eee231a2`](https://github.com/EagleoutIce/satex-analyzer/commit/4eee231a2)
- `fix` **Restarts.** The analyzer no longer restarts for no reason after a pause. [`89003e498`](https://github.com/EagleoutIce/satex-analyzer/commit/89003e498)
- `fix` **Typeset view.** A letter typed beside a space no longer shows twice. [`fc9ff06b3`](https://github.com/EagleoutIce/satex-analyzer/commit/fc9ff06b3)
- `fix` **Typing preview.** Lines break as in the PDF in short documents and in captions too. [`634e5fbae`](https://github.com/EagleoutIce/satex-analyzer/commit/634e5fbae)
- `fix` **Tab key.** Tab and the keys after it wait for a slow answer. [`b58baf917`](https://github.com/EagleoutIce/satex-analyzer/commit/b58baf917)
- `fix` **Two windows.** Builds of two `satex gui` on one project no longer mix their files. [`6f0853dac`](https://github.com/EagleoutIce/satex-analyzer/commit/6f0853dac)
- `fix` **Undo.** Ctrl+Z after typing in the PDF puts the cursor back where you typed. [`7932a076c`](https://github.com/EagleoutIce/satex-analyzer/commit/7932a076c)
- `fix` **Broken words.** Typing into a heading or a narrow table cell keeps every word in its line. [`7932a076c`](https://github.com/EagleoutIce/satex-analyzer/commit/7932a076c)
- `fix` **Automatic compile.** Switched off, it no longer builds on each key in the editor. [`7932a076c`](https://github.com/EagleoutIce/satex-analyzer/commit/7932a076c)
- `fix` **Package loads.** A command picked while a check runs, or one that opens a list as `\includegraphics` does, adds its `\usepackage`. [`7932a076c`](https://github.com/EagleoutIce/satex-analyzer/commit/7932a076c) [`dd9bf3292`](https://github.com/EagleoutIce/satex-analyzer/commit/dd9bf3292)
- `fix` **New paragraphs.** Text typed after `\textbf{` in a new paragraph no longer shows in the one before. [`dd9bf3292`](https://github.com/EagleoutIce/satex-analyzer/commit/dd9bf3292)
- `fix` **Color menu.** It loads only `xcolor`, no longer `color` too. [`7932a076c`](https://github.com/EagleoutIce/satex-analyzer/commit/7932a076c)

### Editors
- `fix` **Own macros.** Under LuaTeX, `satex query explain` and completion now show the arguments of your own macros, such as `\logo{...}`. [`b599006`](https://github.com/EagleoutIce/satex-analyzer/commit/b599006)
- `fix` **Braces while typing.** Offers such as `\footnote` keep their braces with every key and have them from the first one. [`a55f36d`](https://github.com/EagleoutIce/satex-analyzer/commit/a55f36d)
- `feat` **Better hovers.** A hover names the arguments, what the command does and where it comes from. [`ade50dd`](https://github.com/EagleoutIce/satex-analyzer/commit/ade50dd)
- `fix` **Editing help.** Completion, hovers, quick fixes, renames and the outline land right, also after umlauts and unsaved. [`53de339`](https://github.com/EagleoutIce/satex-analyzer/commit/53de339) [`044d027`](https://github.com/EagleoutIce/satex-analyzer/commit/044d027) [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Offer order.** VS Code lists text commands such as `\section` before math symbols, packages not yet loaded get their braces, and own names show during the first run. [`aa271cd`](https://github.com/EagleoutIce/satex-analyzer/commit/aa271cd)
- `fix` **Server and plugins.** Bad messages no longer end the server, and the VS Code and IntelliJ plugins work and respect trust. [`36eada3`](https://github.com/EagleoutIce/satex-analyzer/commit/36eada3) [`679cc8b6`](https://github.com/EagleoutIce/satex-analyzer/commit/679cc8b6) [`dffbfdc`](https://github.com/EagleoutIce/satex-analyzer/commit/dffbfdc)
- `feat` **Editor additions.** Hovers show the examples of manuals (`docs.example_environments`, `docs.example_lines`), and VS Code gets `satex: Manage…` and `satex: Open Widget…`. [`70cbf79`](https://github.com/EagleoutIce/satex-analyzer/commit/70cbf79) [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `perf` **Faster editor.** Completion is 15 times faster than v0.2.10 on the example thesis (`lsp.answer_ms`, `lsp.ahead_ms`, `lsp.probe_ms`, `lsp.probe_names`). [`1aa49a8`](https://github.com/EagleoutIce/satex-analyzer/commit/1aa49a8) [`c38e78d`](https://github.com/EagleoutIce/satex-analyzer/commit/c38e78d) [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51)
- `fix` **Complete renames.** A rename reaches every place that builds the name, names places no run reached, and is refused if the document would change.
- `fix` **Command completion.** Completion always lists a command typed in full and knows late names such as `\ps` of siunitx. [`88f1b8d`](https://github.com/EagleoutIce/satex-analyzer/commit/88f1b8d) [`b9b8721`](https://github.com/EagleoutIce/satex-analyzer/commit/b9b8721)
- `fix` **First findings.** An editor shows findings before the index of all installed packages is built, and fixes that load a package follow. [`b9b8721`](https://github.com/EagleoutIce/satex-analyzer/commit/b9b8721)
- `fix` **Editor problems.** Problems of a closed `\input` chapter and second places in another file are shown, and a failing `kpsewhich` or `pdftocairo` is reported. [`88f1b8d`](https://github.com/EagleoutIce/satex-analyzer/commit/88f1b8d)
- `fix` **Editor references.** A file the document stopped reading no longer answers from the older run. [`bcd0275`](https://github.com/EagleoutIce/satex-analyzer/commit/bcd0275)
- `fix` **Empty braces.** Completion in `\setcounter{}`, `\setlength{}`, `\pagestyle{}` and a preamble `\geometry{}` works before the first letter is typed. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Float letters.** Completion offers `htbp` only where a float reads it, not after `\begin{tcolorbox}[`. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Own snippets.** Completion writes the arguments of all commands of the document, not only of the first four names. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Snippet before empty braces.** Completion fills an empty pair of braces instead of skipping its field. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Counter hover.** A counter is headed by its name, not by its register. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Key manuals.** Hovering a key looks in its package's manual, not in that of the key-value package it uses. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Rename.** Commands made by `\NewDocumentCommand` and its relatives can be renamed. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Theorem arguments.** Hover, signature help and `explain` no longer show what a theorem typesets as the default of its optional argument. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Option list.** Completion says what an option takes without a value instead of calling it the default. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Option documentation.** Hover on a package option shows what the manual says of it, not a comment on its code or the text of a command's key. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Option values.** Completion behind `key=` of a package option offers the values its code accepts and says if others are possible. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Options naming a file.** Completion offers the encodings of `fontenc` and `inputenc` and the languages of `babel` that load without an error. Until all are tried, the list grows. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Options offered.** Completion shows each package option's documentation and also works in lists over several lines. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)
- `fix` **Options of lists.** Hovering an option given to several packages says what each of them does with it. [`7b058cd`](https://github.com/EagleoutIce/satex-analyzer/commit/7b058cd)

### Site and package database
- `fix` **Database entries.** Fixed tagging status and colors, environment search, library loading, shared commands and a jumping filter bar. [`45eb5c8`](https://github.com/EagleoutIce/satex-analyzer/commit/45eb5c8)
- `fix` **Docs pages.** Published benchmark times, up to 45% too high, match normal runs, and keyboard use works. [`e17d228`](https://github.com/EagleoutIce/satex-analyzer/commit/e17d228) [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842) [`29f0909`](https://github.com/EagleoutIce/satex-analyzer/commit/29f0909)
- `feat` **Package database.** It searches all CTAN and TeX Live packages, shows commands, their bracket arguments (also for `\draw[line w` in the search), options, programs and findings, and shows loading sizes, percent and any file that did not come. [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f) [`e4e5b51`](https://github.com/EagleoutIce/satex-analyzer/commit/e4e5b51) [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842) [`b9b8721`](https://github.com/EagleoutIce/satex-analyzer/commit/b9b8721) [`88f1b8d`](https://github.com/EagleoutIce/satex-analyzer/commit/88f1b8d)
- `feat` **Docs and releases.** Plain-worded wiki, full-text docs search, benchmark graphs, build provenance and an SBOM. [`6a61842`](https://github.com/EagleoutIce/satex-analyzer/commit/6a61842) [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f) [`e309716`](https://github.com/EagleoutIce/satex-analyzer/commit/e309716)
- `fix` **Benchmark chart.** Releases that were not measured are only greyed out, and the long explanation is gone. [`88f1b8d`](https://github.com/EagleoutIce/satex-analyzer/commit/88f1b8d)
- `fix` **Search results.** Each command has one short line with its packages and where it works. [`a961ec776`](https://github.com/EagleoutIce/satex-analyzer/commit/a961ec776)
- `feat` **Database pages.** Related commands are grouped, long lists fold, each command has its own page, and all of it works on phones.

### Security
- `fix` **Security fixes.** Fixes for untrusted projects, archives, fonts and PDFs, so updating is recommended. [`88c5475`](https://github.com/EagleoutIce/satex-analyzer/commit/88c5475) [`95d3924`](https://github.com/EagleoutIce/satex-analyzer/commit/95d3924) [`00c341f`](https://github.com/EagleoutIce/satex-analyzer/commit/00c341f)
- `fix` **Untrusted settings.** A project's `compile.snapshots` could run commands under latexmk since v0.2.8, and now takes only `day`, `minute` or `off`. [`dc0807d`](https://github.com/EagleoutIce/satex-analyzer/commit/dc0807d)
- `fix` **Untrusted names.** A file name or a latexmkrc output folder could run commands under latexmk, so `satex` now builds such names itself. [`88f1b8d`](https://github.com/EagleoutIce/satex-analyzer/commit/88f1b8d)
- `fix` **Untrusted biber.conf.** A project's `biber.conf` could name any file for biber to write, so an untrusted build reads your own or none. [`88f1b8d`](https://github.com/EagleoutIce/satex-analyzer/commit/88f1b8d)
- `fix` **Local pages.** `satex gui` opens the browser through a private file, and no other port can frame it. [`88f1b8d`](https://github.com/EagleoutIce/satex-analyzer/commit/88f1b8d)
- `fix` **Security updates.** The Docker image, the editor extensions and the GitHub Action use current versions of what they build on. [`21feba7`](https://github.com/EagleoutIce/satex-analyzer/commit/21feba7)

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
