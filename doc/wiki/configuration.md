<!-- generated from doc/src/wiki/configuration.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# Configuration

SaTeX works without any configuration. To change a setting, put it into a file named `satex.yaml` next to your document. Write only what you change:

```yaml
search_paths: [styles]
lint_off: [analysis-imprecision]
limits:
  memory: 2GiB
```

The commented [`satex.yaml`](../../satex.yaml) has an example for every setting.

## Where settings come from

A later place wins over an earlier one:

1. the built-in [defaults](#settings),
2. your global config (`~/.config/satex/satex.yaml`, `%APPDATA%\satex\satex.yaml` on Windows),
3. every `satex.yaml` from the filesystem root down to the document's folder, the closest last,
4. the [profile](#profiles) for the kind of file,
5. `--config FILE`,
6. `--set PATH=VALUE`, as in `--set limits.memory=8GiB`.

A comment `%\satex@configure{…}` changes settings for part of a document ([assertions](lints.md#assertions)).

Mappings merge key by key. A list replaces the earlier one, unless its key ends in `+` (`load.skip+: [extra]`). An unknown key or a wrong value is ignored with a warning and the rest applies. A file that is not valid YAML is ignored. `satex --version` lists the files read, and `--no-config` ignores them.

**A project's `satex.yaml` may come from someone else.** So it cannot set a program to run, a file SaTeX writes, the cache folder or its size, a network address, the number of threads, or anything that uses the network or runs in the background. It can only lower limits. In a folder you trust (`satex compile --trust`) it may raise them.

## Settings

Every key with its default. `load.packages` means `packages:` under `load:`. Lint settings are explained with the [lint rules](lints.md), `lsp` with the [language server](lsp.md).

| Setting | Default | What it does |
| --- | --- | --- |
| `answer` | `""` | the line typed at each prompt (\read from the terminal) in scrollmode and errorstopmode. Empty: what is typed is unknown |
| `arm_joins` | `true` | inside an \edef or \csname, merge both branches of an undecided \if where they meet. Off, the whole command runs once per branch |
| `at_letter` | `false` | treat @ as a letter from the start, as .sty files do |
| `call_rows` | `true` | answer a macro call met again at a site from one row of the dependency graph. Off, every call looks its vertex and edges up |
| `clock` | `"now"` | sets the date \year, \month, \day, \time and \pdfcreationdate report: now, unknown, or an ISO date-time |
| `editors` | `{}` | how `$VISUAL` / `$EDITOR` is told the line of a finding, by program name: its arguments with {file} and {line}, only your own config sets it |
| `engine` | `null` | the engine whose primitives exist: tex, pdftex, luatex, xetex, luahbtex, luajittex, luajithbtex, ptex, eptex, uptex or euptex, or a program that runs on one: pdflatex, lualatex, xelatex, platex, uplatex, … |
| `expand_in_reports` | `[]` | macros to show expanded in reports |
| `fast` | `true` | expand a macro whose arguments lie whole in a token list by TeX's rules alone, without the full machine's records. Off, every call uses it |
| `interaction` | `"nonstopmode"` | the engine's -interaction: batchmode … errorstopmode |
| `keep_freed` | `true` | keep the memory a run frees for its next allocations instead of handing it back to the system: a run that frees and grows big tables then faults no page in again. The editor server and the playground always hand it back, as they idle between requests. Off, a run shrinks sooner |
| `kernel` | `null` | the format the engine starts with: latex2e, plain, context (experimental) or none |
| `latex_alternatives` | `{}` | primitives the primitive-tex-command rule reports, each with the command to suggest instead |
| `lint_off` | `["analysis-imprecision", "assertion-proved"]` | rules that never report, by code or number |
| `opaque_conditionals` | `[]` | conditionals to leave undecided, so both branches are checked |
| `output` | `null` | what the build produces: pdf, dvi, ps or html |
| `platform` | `null` | the operating system the build runs on: linux, macos or windows |
| `preload` | `null` | a preamble the build dumps as its own format, as mylatexformat does. A %& line or -fmt= in the build files names it otherwise |
| `pretex` | `""` | TeX code read before the document, as latexmk -usepretex passes it |
| `profile` | `null` | the kind of input whose defaults apply: document, package, class, literate, test or plain. Detected when unset. `document`: an ordinary LaTeX document, a .tex file with a body. `package`: a style file (.sty), analyzed as a package. `class`: a document class (.cls). `literate`: a documented source (.dtx or .ins), read with its driver. `test`: an l3build test (.lvt), a document built by l3build. `plain`: plain TeX, no LaTeX |
| `provider` | `null` | the TeX distribution: texlive, miktex or tectonic |
| `record_arguments` | `false` | keep the argument text of every call, for the options query |
| `search_paths` | `[]` | folders searched for files before the installation |
| `shell_escape` | `null` | which programs \write18 may run: none, restricted or full. Unset: what the build files ask for |
| `stubs` | `{}` | your own effect summaries for macros SaTeX should not follow, each said once per run as an assumption |
| `timings` | `false` | measure where the time goes |
| `trace` | `false` | record every step of the run, for satex trace |
| `trace_state` | `false` | dev mode: each trace step carries the abstract state it ran in (paths, stacks, bindings) |

<details><summary><code>analysis</code> where paths join, and what the run assumes</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `analysis.assume_call_learned_effect` | `true` | assume a call that keeps forking on unknown values leaves what other runs of its definition left, values widened to their type |
| `analysis.assume_compiles` | `true` | assume the document compiles: drop a path where package code raises a TeX error. Your own errors are always kept |
| `analysis.assume_environment` | `true` | assume the build runs with this machine's environment variables |
| `analysis.assume_forced_page_breaks` | `true` | assume pages break only where a penalty forces it |
| `analysis.assume_messages_output_only` | `true` | assume wrapping a message for the terminal or log changes nothing but the text written |
| `analysis.assume_package_random` | `true` | assume a random number a package draws while it loads is the middle of its range: such a number is an id |
| `analysis.assume_packages_close_groups` | `true` | assume a package closes every group it opens |
| `analysis.assume_page_one_arm` | `true` | assume a choice undecided while a page is made may take one arm: where floats and page parts land is not followed |
| `analysis.assume_positions` | `true` | assume every position \pdfsavepos saves is the page's middle: marks compare as one point, where they land is not followed |
| `analysis.assume_unknown_char_catcode` | `true` | assume a \catcode of a character satex could not pin down never changes a structural one |
| `analysis.assume_variable_kind_shape` | `true` | assume a widened expl3 variable holds a value of its kind (an fp stays an fp), as the module's functions write |
| `analysis.file_size_digits` | `true` | know how many digits the size of a project file has (`\pdffilesize`), not only that it is not empty |
| `analysis.join_paths_at` | `[{"command":"\\document", "hook":null}]` | where all paths still apart are merged into one, reported as paths-joined-at |

</details>

<details><summary><code>archive</code> what a package given as an archive may unpack to (`satex lint pkg.zip`). A project you do not trust only lowers it</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `archive.max_file` | `"128.0 MiB"` | most bytes one file of an archive may have |
| `archive.max_files` | `20000` | most files and folders an archive may hold |
| `archive.max_size` | `"512.0 MiB"` | most bytes all files of an archive may have together once unpacked. A larger one is refused |

</details>

<details><summary><code>bib</code> the bibliography as the build makes it</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `bib.backend` | `"biber"` | what makes a biblatex document's .bbl when neither its backend= option nor % !BIB program names one: biber or bibtex |
| `bib.corporate` | `["Collaboration", "Consortium", "Group", "Team"]` | words that make an imported author an organisation, kept whole |
| `bib.early` | `true` | make the .bbl in a build run from what it cited so far, so a bibliography after its citations settles sooner. Off, the tool runs between runs only |
| `bib.style` | `"plain"` | the \bibliographystyle quick fixes write where the document names none and no class or package chooses one |

</details>

<details><summary><code>cache</code> the interpreted kernel and packages kept between runs</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `cache.answers` | `false` | keep what a command was found to take, for every run that binds all it reads alike |
| `cache.background` | `"ask"` | prepare kernels and packages in a background process: ask, yes or no. Only your own config sets it. Unset: ask once. `ask`: ask once, on the first run in a terminal or in the editor. `yes`: prepare caches in a low-priority background process. `no`: never |
| `cache.dir` | `null` | where caches are kept. Unset: $SATEX_CACHE, else the platform's cache folder. Only your own config sets it |
| `cache.document` | `true` | keep each document's whole analysis: an unchanged rerun executes nothing |
| `cache.enabled` | `true` | keep the interpreted kernel and packages between runs. Off, every run starts from scratch |
| `cache.index.auto` | `true` | every run stores the packages it reads, so the next run starts faster |
| `cache.index.class` | `"article"` | the class the prepared packages are loaded after |
| `cache.index.common` | `[]` | packages of yours prepared first while packages is empty, where installed |
| `cache.index.engines` | `[]` | engines to prepare for. Empty: the engine in use. `tex`: the original TeX engine, 8-bit input. `pdftex`: pdfTeX, the default for LaTeX, 8-bit input. `luatex`: LuaTeX, UTF-8 input and Lua. `xetex`: XeTeX, UTF-8 input and system fonts. `luahbtex`: LuaHBTeX, LuaTeX with HarfBuzz, which `lualatex` runs in TeX Live. `luajittex`: LuaTeX with LuaJIT. `luajithbtex`: LuaHBTeX with LuaJIT. `ptex`: pTeX, Japanese in EUC-JP inside, without e-TeX. `eptex`: e-pTeX, which `platex` runs. `uptex`: upTeX, Chinese, Japanese and Korean in Unicode, without e-TeX. `euptex`: e-upTeX, which `uplatex` runs |
| `cache.index.most_loaded` | `200` | installed packages the background builder prepares, those most loaded first |
| `cache.index.packages` | `[]` | the packages satex cache build prepares. Empty: the ones runs found slow |
| `cache.keep_versions` | `4` | kernels of other satex builds that pruning keeps with their packages, the latest used first. Only your own config sets it |
| `cache.kernel_build` | `true` | build a kernel cache the cache folder lacks. Off, such a run goes on with what the kernel defines unknown, and ends incomplete |
| `cache.rejoin` | `true` | a build's rerun goes on from a later state of the last run once its own state equals the last run's |
| `cache.rejoin_apart` | `50000` | the most vertices a rerun's state may hold to rejoin a last run that numbered them otherwise. 0: never |
| `cache.rejoin_steps` | `524288` | the fewest steps left of the last run for which a run looks for a state to go on from. 0: always look, as the language server and `--watch` do |
| `cache.tail` | `256` | characters before a package's end where a run may resume from a saved state |

</details>

<details><summary><code>compile</code> what satex compile runs and shows</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `compile.clock` | `"minute"` | the clock a document may read for the build's skip: minute (TeX's \time, sound) or day (assumes only \today reads it). SOURCE_DATE_EPOCH does not change the skip key |
| `compile.explain` | `true` | explain the build's messages by a full analysis. false explains by rule only |
| `compile.format_days` | `30` | days a preamble format stays unused in the cache. A project keeps two. 0: no limit. Only your own config sets it |
| `compile.format_size` | `"1.0 GiB"` | the most the preamble formats in the cache (cache.dir, else .satex-build) take together. Past it those one build alone made go first, then the longest unused. One in use stays. Only your own config sets it |
| `compile.format_timeout` | `120` | seconds one run of a preamble format's dump may take: a dump past four times this is stopped and tried again, after six tries once an hour. 0: no limit. Only your own config sets it |
| `compile.lint` | `true` | list the analysis's own findings (style, spelling, typography: every rule of satex lint) beside the build's messages |
| `compile.max_request` | `"256.0 MiB"` | the largest request the local page servers (satex gui, the playground's) take: a project sent to compile, its images included. Only your own config sets it |
| `compile.memoize` | `true` | extract memoize's externs between passes with its TeX method (no shell escape, Perl or Python) and tell memoize not to. false: memoize extracts as the document says |
| `compile.memoize_pictures` | `5` | with memoize on, load memoize for a pdfLaTeX document with at least this many TikZ pictures and none memoize would set otherwise. 0: never |
| `compile.passes` | `4` | engine passes at most of the satex build, until the build files rest |
| `compile.preview_timeout` | `120` | seconds a TeX run that draws previews (arrow tips, shapes, fonts) may take before it is stopped. 0: no limit. Only your own config sets it |
| `compile.skip` | `true` | a watch skips a rebuild when pdfTeX provably reads no changed byte, as for an edit inside a comment of the main file |
| `compile.snapshot_holders` | `64` | snapshots kept at most. Past it the one that saves the least CPU time ends. Only your own config sets it |
| `compile.snapshot_hours` | `8` | hours a snapshot waits for a build before it ends. Only your own config sets it |
| `compile.snapshot_lines` | `500` | lines of the project's .tex files between two snapshots. 0: at .aux files and \input only |
| `compile.snapshot_memory` | `0.25` | share of the RAM the snapshots take together at most, their disk copies counted. Past it the one that saves the least CPU time ends. Only your own config sets it |
| `compile.snapshot_ms` | `1000` | CPU milliseconds of typesetting after which the next line takes a snapshot, however few lines it was. 0: by lines alone |
| `compile.snapshots` | `"day"` | engine snapshots at each .aux the engine writes, each \input and every snapshot_lines lines (Linux x86-64): an edit resumes at the last matching one. day or minute: the clock a resumed pass keeps. off |
| `compile.system` | `"auto"` | the build system: auto, latexmk, arara, tectonic, make, l3build, engine or satex. auto takes arara directives, Tectonic.toml, latexmkrc, then satex's build. Only your own config sets it |
| `compile.timeout` | `600` | seconds a build asked for by a page (satex gui, the playground's server) may run before the server stops it. 0: no limit. Only your own config sets it |
| `compile.trust` | `false` | run what each project's build files say (latexmkrc, arara directives, xindy styles), which are programs, and let its settings raise a limit. false: only in a folder trusted by satex compile --trust or a build in satex gui. Only your own config sets it |
| `compile.viewer` | `"none"` | a PDF viewer `satex compile --view` opens: none or auto (the system's opener) or a program. Only your own config sets it |
| `compile.wait` | `false` | wait for the analysis that explains the build's messages. false: the build returns with the PDF, explained by rules and the last analysis |
| `compile.warm` | `true` | keep pdfTeX waiting on a named pipe under .satex-build (Linux), so the next build in the same clock minute saves the engine's start. false starts none |

</details>

<details><summary><code>conventions</code> how TeX is usually written, where the text alone does not say</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `conventions.completion.body` | `80` | characters of an undocumented body its hover shows as what the command expands to |
| `conventions.completion.calls` | `4` | calls of a command its hover shows |
| `conventions.completion.common` | `["textbf", "emph", "textit", "section", "subsec…` | commands authors type most, most first: among equally close names these lead (\textb takes \textbf before \textbackslash) |
| `conventions.completion.identified` | `400` | installed files whose identification line is read for the list |
| `conventions.completion.key_depth` | `3` | levels below a key family that are listed, so a subkey is found by any part of its path |
| `conventions.completion.math_environments` | `["equation", "align", "gather", "multline", "fl…` | environments whose body is math (starred too): completion ranks math commands first there |
| `conventions.completion.pick` | `["begin", "end", "usepackage", "documentclass",…` | commands whose argument is picked from a list, so completion opens again inside the braces |
| `conventions.completion.shown` | `300` | items one answer lists: commands, and packages, files, labels or citations found by what was typed. The editor asks again as more is typed |
| `conventions.completion.signatures` | `4` | items, best first, whose signature a probe reads where the listing has none |
| `conventions.completion.tiers.document` | `0` | the project's own commands |
| `conventions.completion.tiers.internal` | `3` | internal names |
| `conventions.completion.tiers.package` | `1` | documented commands of packages and the kernel |
| `conventions.completion.tiers.primitive` | `2` | the engine's primitives |
| `conventions.completion.unloaded` | `20` | names of packages not loaded yet that one completion offers (\begin{tikzpic} offers tikzpicture), below those in scope. Taking one loads it |
| `conventions.completion.unloaded_min` | `3` | letters typed before names of packages not loaded are offered |
| `conventions.completion.unloaded_seed` | `{}` | names of yours whose package the installation's index does not tell, commands with their backslash, each with the package to load. Used where installed |
| `conventions.completion.wrap_math` | `true` | a math-only command completed in text is set in math (math.inline), the caret inside |
| `conventions.csname.def` | `["csdef", "@namedef"]` | defining one by name |
| `conventions.csname.edef` | `["csedef"]` | defining one by name with \edef |
| `conventions.csname.gdef` | `["csgdef"]` | defining one by name globally |
| `conventions.csname.let` | `["cslet"]` | letting one named by text |
| `conventions.csname.let_to` | `["letcs"]` | letting one to another named by text |
| `conventions.csname.test` | `["ifcsundef", "@ifundefined"]` | testing whether one is undefined |
| `conventions.csname.use` | `["csuse", "@nameuse"]` | using a control sequence by name |
| `conventions.csname.xdef` | `["csxdef"]` | defining one by name with \xdef |
| `conventions.definers` | `["NewDocumentEnvironment", "NewDocumentEnvironm…` | commands that define the name written after them, like \newcommand, besides those the runs show (`X end`: also `end` + the name) |
| `conventions.fonts.roman` | `"cmr"` | the kernel's roman family, which a font package replaces |
| `conventions.fonts.slanted` | `["itdefault", "sldefault"]` | macros naming the shapes LaTeX gives a slanted face |
| `conventions.internal` | `["@", "^__", "_.*:"]` | names matching these patterns count as internal: hidden in completion, private to lints |
| `conventions.lengths.decimals` | `1` | the decimals such a length is written with |
| `conventions.lengths.unit` | `"cm"` | the unit of a new TikZ coordinate, column width or margin: cm, mm, pt, in or bp. `cm`: centimetres. `mm`: millimetres. `pt`: TeX points, 72.27 to the inch. `in`: inches. `bp`: big points, 72 to the inch |
| `conventions.lines.length` | `0` | where smart wrap breaks a typed line, in characters. 0 takes the document's own habit, else 80 |
| `conventions.math.accents` | `["mathaccent", "Umathaccent"]` | commands that set a math accent |
| `conventions.math.after` | `24` | characters past a display its sentence's punctuation is looked for |
| `conventions.math.inline` | `"auto"` | the inline math delimiters satex writes: \(, $, or auto, which takes $ in a file that sets formulas with $ and never \(, else \( |
| `conventions.math.lexemes` | `400000` | source tokens a file is read for when looking for math delimiters |
| `conventions.math.near` | `400` | tokens from a formula its delimiter is looked for |
| `conventions.math.tags` | `["notag", "nonumber", "tag"]` | commands that say whether a display line is numbered |
| `conventions.quotes.english` | `["english", "american", "USenglish", "canadian"…` | babel's names of the languages that quote with `` and '' |
| `conventions.quotes.languages` | `["babel", "polyglossia"]` | packages that set the language in force |
| `conventions.quotes.ligature` | `3` | quote characters in a row from which a thin space between them is advised |
| `conventions.quotes.low` | `["german", "ngerman", "austrian", "naustrian", …` | babel's names of the languages that open a quotation with „ |
| `conventions.signatures.D` | `"do not use: a primitive's wrapper"` |  |
| `conventions.signatures.F` | `"code run when the test is false"` |  |
| `conventions.signatures.N` | `"one token, usually a control sequence"` |  |
| `conventions.signatures.T` | `"code run when the test is true"` |  |
| `conventions.signatures.V` | `"the value of a variable, given by its name"` |  |
| `conventions.signatures.c` | `"a control sequence name, built as with \\csnam…` |  |
| `conventions.signatures.e` | `"a token list expanded fully, # kept"` | kept' |
| `conventions.signatures.f` | `"a token list expanded until the first unexpand…` |  |
| `conventions.signatures.n` | `"a braced token list, taken as it is"` |  |
| `conventions.signatures.o` | `"a token list expanded once"` |  |
| `conventions.signatures.p` | `"a parameter text, such as #1#2"` |  |
| `conventions.signatures.v` | `"the value of a variable whose name is built as…` |  |
| `conventions.signatures.w` | `"an argument read to a delimiter of its own"` |  |
| `conventions.signatures.x` | `"a token list expanded fully, as \\edef does"` |  |
| `conventions.tables.numbers` | `2` | numbers a column needs to count as a column of numbers |
| `conventions.tables.plain_rules` | `["\\hline"]` | commands whose rule across a table booktabs replaces, and commands that come down to them |
| `conventions.tables.unit_length` | `6` | longest unit after a number in a cell |
| `conventions.ties.abbreviations` | `["Dr.", "Prof.", "Mr.", "Mrs.", "Ms."]` | abbreviations whose period ends no sentence, whatever follows, so they want \ after them |
| `conventions.ties.bare` | `["\\ref"]` | references that set the number alone, asked only where the run kept no text to tell |
| `conventions.ties.before` | `["\\ref", "\\pageref", "\\eqref", "\\cite", "\\…` | commands a tie belongs in front of |
| `conventions.ties.footnote` | `["\\footnote", "\\footnotemark"]` | footnote commands, which no space may stand in front of either |
| `conventions.ties.hard` | `["~", "\\nobreakspace"]` | what sets a hard space, so two in a row are reported |
| `conventions.ties.learned` | `2` | references by number one word must stand before to count as the document's name for their kind |
| `conventions.ties.naming` | `["\\cref", "\\Cref", "\\crefrange", "\\Crefrang…` | references that set the name in front of the number themselves, so no tie goes before them |
| `conventions.ties.unspaced` | `["\\index"]` | commands no space may stand in front of, beside \label |
| `conventions.units.legacy` | `"SI"` | the older name of quantity, used where only it is defined |
| `conventions.units.plural` | `3` | digits from which a number before s is a plural such as 1980s, not seconds |
| `conventions.units.quantity` | `"qty"` | the command a quantity is written with |
| `conventions.units.unprefixed` | `["min", "h", "d", "ha", "%", "°", "°C", "℃", "°…` | symbols no prefix may stand in front of |
| `conventions.writing.macros` | `false` | write inserted text that is the whole body of a command without arguments as that command (\model for TinyNet), where prose stands beside it |
| `conventions.writing.repeat_min` | `16` | characters a written call needs for a note when it then stands twice, offering to extract it |

</details>

<details><summary><code>depp</code> how the files a run reads map to TeX Live packages, for the dependency file depp writes</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `depp.file` | `null` | the dependency file, when depp's options name none. Only your own config sets it |
| `depp.rules` | `[".+/tex/[^/]+/([^/]+)", ".+/fonts/.+/([^/]+)"]` | patterns over a file's folder whose last group names its package, tried in order |

</details>

<details><summary><code>docs</code> where a package's documentation is looked for and which conventions of it are read</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `docs.comment_markers` | `["#region", "#endregion", "region", "endregion"…` | comment lines starting with one of these are no documentation (editors' fold markers), matched as plain prefixes |
| `docs.declaration_environments` | `["Declaration"]` | the environments that declare what the prose after them documents |
| `docs.declare_environments` | `["declcs"]` | the environments that declare a command by its name without the backslash, its arguments inside |
| `docs.depth` | `3` | how deep those reads are followed |
| `docs.describe` | `["DescribeMacro", "DescribeEnv", "DescribeOptio…` | the commands that announce the documentation of a command or environment, without the backslash |
| `docs.doc_root` | `"doc"` | the folder of a TDS tree that holds the manuals |
| `docs.engine_manuals` | `["doc/pdftex/manual", "doc/etex/base", "doc/pla…` | the folders of the TeX installation that document its primitives, searched in this order |
| `docs.example_environments` | `[]` | more environments of a manual whose body is an example of use, besides those defined to show their body as it is |
| `docs.example_lines` | `20` | the most lines of an example of use, a longer one is left out |
| `docs.extensions` | `["dtx", "tex", "satex-docs"]` | the extensions of the files mined |
| `docs.inline` | `false` | also read the package's own .sty comments for what its commands do. Not supported yet: it changes nothing |
| `docs.l3doc_environments` | `["function", "variable"]` | the l3doc environments that document a function or variable |
| `docs.labels` | `["item", "section", "subsection", "subsubsectio…` | the headings and list items whose label is one command they document, without the backslash |
| `docs.ltxdoc_environments` | `["macro"]` | the ltxdoc environments that document a command's code |
| `docs.option_declarers` | `["DeclareOption", "DeclareBoolOption", "Declare…` | the commands that declare an option in a documented source's code, documented by the comment paragraph above its code block |
| `docs.option_tables` | `["Option", "Key"]` | the first header cells of tables that document one option or key per row, its prose in the last cell |
| `docs.reads` | `["\\DocInput", "\\DocInclude", "\\input", "\\in…` | the commands with which a manual reads another file, so its PDF documents that file too |
| `docs.source_root` | `"source"` | the folder of a TDS tree that holds the documented sources |
| `docs.usage_blocks` | `["desc"]` | the environments whose body is a verbatim usage line, the prose after them |
| `docs.usage_environments` | `["command", "environment", "key", "stylekey"]` | the environments whose argument is a command or environment followed by its usage |
| `docs.usage_lines` | `12` | how many lines after a describe command its usage line may stand |

</details>

<details><summary><code>gaps</code> what SaTeX could not follow, and how it reports that</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `gaps.file` | `null` | where gaps.log writes. Unset: the cache folder. Only your own config sets it |
| `gaps.log` | `true` | write what a run could not follow to a file, for bug reports |
| `gaps.report` | `true` | print what a run could not follow after its findings |

</details>

<details><summary><code>l3build</code> how an l3build bundle's configuration is read (satex query type-plugins: category build)</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `l3build.checks` | `false` | analyze the regression tests as documents of the bundle too |
| `l3build.config` | `[]` | Lua files read after the build file, as l3build --config names them |
| `l3build.enabled` | `true` | read the bundle's build file for its module, files and engines |
| `l3build.engines` | `[]` | the engines that check, instead of the build file's checkengines |
| `l3build.files` | `["build.lua"]` | the build files looked for, in this order, here and in the directories above |
| `l3build.module` | `null` | the module's name, instead of the build file's module |
| `l3build.seconds` | `10` | how long a build file may run before satex stops it and reads only its plain assignments. 0 for no limit. Only your own config sets it |
| `l3build.tests` | `["*.lvt", "*.pvt"]` | the regression tests in testfiledir, as patterns |

</details>

<details><summary><code>lints</code> what a single rule reads, under its code</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `lints.abbreviation-space.languages` | `["german", "ngerman", "austrian", "naustrian", …` | babel's names of the languages that want it |
| `lints.build-cost.characters` | `500000` | text the body must set before \includeonly is suggested, about 200 pages |
| `lints.build-cost.share` | `0.5` | the share of the whole run the part must take |
| `lints.build-cost.tokens` | `2000000` | a part smaller than this reads in well under a second and is never suggested |
| `lints.clones.enabled` | `true` | look for clones at all |
| `lints.clones.ignore` | `[]` | regexes on environment names whose bodies are never read for clones |
| `lints.clones.max_parameters` | `9` | the most holes the macro a fix writes may take, as TeX allows |
| `lints.clones.max_value_share` | `0.5` | share of a clone its differing values may take |
| `lints.clones.min_lines` | `1` | source lines a clone must span |
| `lints.clones.min_occurrences` | `2` | places a block must stand at |
| `lints.clones.min_tokens` | `40` | tokens a clone must share, its differing values not counted |
| `lints.clones.partners` | `32` | later places with the same window one place is compared with |
| `lints.clones.scope` | `"both"` | where to look. `body`: after \begin{document}. `preamble`: before it, and the document's own packages. `both`: everywhere |
| `lints.clones.seed` | `8` | tokens of the window whose hash finds candidates |
| `lints.clones.similarity` | `0.85` | share of matching tokens two near-identical blocks need, 1 for values only |
| `lints.comment-marker.markers` | `["TODO", "FIXME", "XXX", "HACK"]` | words in a comment that get a finding |
| `lints.count-mismatch.loose` | `["of", "or", "and", "to", "least", "most", "tha…` | words that, beside the number, leave the count open or count something else |
| `lints.count-mismatch.words` | `2` | words between the number and the colon at most |
| `lints.early.bibliographies` | `["bibliography", "addbibresource"]` | commands it reads as naming .bib databases |
| `lints.early.citations` | `["cite", "citep", "citet", "parencite", "textci…` | commands it reads as citing keys |
| `lints.early.enabled` | `true` | show these findings before the run ends |
| `lints.early.graphic_extensions` | `["pdf", "png", "jpg", "jpeg", "mps", "eps"]` | extensions it tries for a graphic named without one |
| `lints.early.graphics` | `["includegraphics", "adjincludegraphics"]` | commands it reads as including a graphic file |
| `lints.early.inline_verbatim` | `["verb", "lstinline", "mintinline"]` | commands the sketch reads verbatim to their delimiter |
| `lints.early.inputs` | `["input", "include", "subfile"]` | commands the sketch follows into the file they name |
| `lints.early.labels` | `["label"]` | commands the sketch reads as defining a label |
| `lints.early.packages` | `["usepackage", "RequirePackage"]` | commands it reads as loading packages |
| `lints.early.references` | `["ref", "eqref", "pageref", "autoref", "nameref…` | commands it reads as referring to labels |
| `lints.early.verbatim` | `["verbatim", "verbatim*", "Verbatim", "lstlisti…` | environments the sketch reads verbatim |
| `lints.ellipsis-dots.center` | `"=+-<>"` | after or before these, an ellipsis should be \cdots, as chktex's CenterDots |
| `lints.fail-on` | `"error"` | what makes `satex lint` exit 1: error \| warning \| incomplete \| never. A finding that a comment or a satex.yaml switched off does not count |
| `lints.footnote-before-punctuation.languages` | `["english", "american", "british", "USenglish",…` | babel's names of the languages that set the mark after the punctuation |
| `lints.foreign-read.kinds` | `["tex", "ltx", "sty", "cls", "clo", "def", "cfg…` | endings of files that projects share. Only your own config sets them, so a document cannot turn the finding off |
| `lints.hand-set-ordinal.languages` | `["english", "american", "british", "USenglish",…` | babel's names of the languages whose ordinals end in st, nd, rd and th |
| `lints.ignored-request.messages` | `["Unused global option", "but the (package\|clas…` | regular expressions on the text of a warning, its lines joined |
| `lints.indistinct-colors.apart` | `30.0` | CIELAB distance from which two colors differ for normal vision |
| `lints.indistinct-colors.below` | `15.0` | CIELAB distance under which two simulated colors look alike |
| `lints.links.cache_days` | `7` | days an answer is kept in the cache folder before the link is asked again. Only your own config sets it |
| `lints.links.commands` | `["url", "href"]` | commands whose first braced argument is a URL |
| `lints.links.concurrency` | `8` | requests at once. Only your own config sets it |
| `lints.links.doi_commands` | `["doi"]` | commands whose first braced argument is a DOI |
| `lints.links.doi_resolver` | `"https://doi.org/"` | where a DOI is resolved, the DOI appended. Its host and subdomains mark a url that is a DOI's link. Only your own config sets it |
| `lints.links.host_interval_ms` | `500` | milliseconds between two requests to one host. Only your own config sets it |
| `lints.links.network` | `false` | ask the hosts for dead-link and moved-link. Only your own config or --set turns it on, never a project's |
| `lints.links.private_hosts` | `false` | also ask hosts on this machine and its network (loopback, private, link-local addresses). Only your own config or --set turns it on |
| `lints.links.redirects` | `5` | redirects followed before a link counts as giving no answer. Only your own config sets it |
| `lints.links.timeout` | `10` | seconds one request may take. Only your own config sets it |
| `lints.links.wait` | `30` | seconds satex lint waits for the answers in all. An editor waits none and shows them at its next lint. Only your own config sets it |
| `lints.low-contrast-color.large` | `18.0` | font size in points from which text is large |
| `lints.low-contrast-color.large_bold` | `14.0` | font size in points from which bold text is large |
| `lints.low-contrast-color.large_ratio` | `3.0` | the ratio large text needs |
| `lints.low-contrast-color.ratio` | `4.5` | the contrast ratio text needs |
| `lints.microtype-available.characters` | `2500` | justified text the body must set before microtype is suggested, about a page |
| `lints.runnable-write.endings` | `["sh", "bash", "zsh", "fish", "bat", "cmd", "ps…` | file endings without the dot. Only your own config sets them |
| `lints.runnable-write.names` | `["latexmkrc", ".latexmkrc", "arararc.yaml", ".a…` | whole file names. Only your own config sets them |
| `lints.spelled-out-macro.equivalence` | `"glyphs"` | when a typed word is the command's: exact, glyphs, case or letters |
| `lints.spelled-out-macro.min_length` | `3` | words shorter than this are left alone |
| `lints.style-prompt.categories` | `["style"]` | rule categories the editor may ask about |
| `lints.style-prompt.enabled` | `true` | false: never ask |
| `lints.style-prompt.keep` | `[]` | rules the project keeps and is never asked about again |
| `lints.style-prompt.min_findings` | `10` | how many findings of one rule in your own files before the editor asks. Higher asks less often |
| `lints.table-rules.rows` | `3` | rows with text, header included, before booktabs rules are suggested |
| `lints.unused-definition.ignore` | `[]` | patterns on command names the rule leaves alone |
| `lints.unused-definition.pgf_keys` | `false` | also report a pgf key that is never used |
| `lints.unused-definition.private` | `["@", "__"]` | patterns on the names that are private, which the rule reports also with report_public off |
| `lints.unused-definition.report_public` | `true` | also report an unused command with a public name. Off for packages, whose commands are their interface |
| `lints.user-pattern.patterns` | `[]` | literal text to report wherever the document has it |
| `lints.user-pattern.regexes` | `[]` | regular expressions to report the same way |
| `lints.wrong-dash.digits` | `[2]` | allowed between digits, as chktex's NumDash: an en-dash for a range |
| `lints.wrong-dash.except` | `["Birch--Swinnerton-Dyer"]` | spellings to leave alone, as chktex's DashExcpt |
| `lints.wrong-dash.letters` | `[1,3]` | allowed between letters, as chktex's HyphDash: a hyphen or an em-dash |
| `lints.wrong-dash.names` | `[1,2,3]` | allowed between two capitalized words: an en-dash marks a route or a pair of names |
| `lints.wrong-dash.words` | `[3,2]` | allowed between spaces, as chktex's WordDash: an em-dash, or a spaced en-dash |

</details>

<details><summary><code>load</code> which files the run follows from the document</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `load.alone` | `"article"` | the class a file analyzed alone is read under: a package by \usepackage, a chapter no document reads in the body. Empty reads the file by itself |
| `load.build_extensions` | `["aux", "toc", "lof", "lot", "loa", "lol", "out…` | endings of files an earlier build left on disk. Read only with build_files on |
| `load.build_files` | `false` | read the .aux, .toc, .bbl and others an earlier build left. Off, satex works them out itself |
| `load.classes` | `true` | read the class \documentclass loads. Off, \section and friends look undefined |
| `load.expect` | `[]` | classes and packages a package or class needs loaded before it, when you analyze that file alone |
| `load.expect_detect` | `true` | guess those from what the installed packages define, and say which it picked |
| `load.format` | `true` | start from the installation's LaTeX format. Off, only TeX's primitives are known |
| `load.inputs` | `true` | read the files \input and \include name. Off, their labels and definitions are missing |
| `load.packages` | `true` | read the packages \usepackage loads. Off, their commands look undefined |
| `load.product` | `""` | the file docstrip makes of a .dtx that the run reads: one a batch file beside it generates, or the .dtx itself when it unpacks itself. Empty reads the .dtx as written, as latex typesets its documentation |
| `load.skip` | `[]` | packages to leave unread, their commands then look undefined |
| `load.unpack` | `[]` | docstrip batch files (.ins) whose products the run may read. A package given as an archive or folder sets them to the ones it ships |

</details>

<details><summary><code>lsp</code> how satex lsp serves an editor</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `lsp.ahead_ms` | `2000` | how long an idle server computes hovers ahead after a run, the most used names first. 0 computes none ahead |
| `lsp.answer_ms` | `600` | how long an answer someone waits for takes at most: a completion, a hover, a signature, a definition, a code action, the start of a rename. Then what is known so far answers. 0 always waits for the full answer |
| `lsp.client_check_ms` | `2000` | how often the server checks that its editor still runs, and exits when it is gone. 0 never checks |
| `lsp.debounce_ms` | `100` | how long to wait after an edit before analyzing again. Lower answers sooner but runs more often |
| `lsp.files_check_ms` | `2000` | how often an idle server looks whether a file its findings stand on changed on disk. 0 only listens to the editor |
| `lsp.host` | `"127.0.0.1"` | the address --port listens on. Only your own config sets it |
| `lsp.pause_ms` | `10` | how long a run goes on at most before it answers hover, completion and widgets from the last run. Lower answers sooner |
| `lsp.port` | `null` | a TCP port to serve on instead of stdio. Only your own config sets it |
| `lsp.probe_ms` | `3000` | how long those trials take at most per opened file |
| `lsp.probe_names` | `32` | commands an idle server tries out at most per opened file, to know what they take. 0 tries none |
| `lsp.provisional` | `true` | a build run that another run follows publishes its findings at once, marked provisional (dimmed). The build's last run replaces them |
| `lsp.provisional_after_ms` | `2000` | only a run that took at least this long publishes provisional findings: a short build's final ones come soon anyway |
| `lsp.rows_per_message` | `256` | most rows of the Typeset view in one message, each built, sent and dropped before the next. 0 sends them in one message |

</details>

<details><summary><code>lua</code> \directlua code, run by satex's own Lua 5.3 with no io, os or debug library</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `lua.depth` | `16` | how deep runs nest, as when Lua scans TeX that runs Lua again |
| `lua.environment` | `["TEX*", "LUAOTFLOAD_*", "SOURCE_DATE_EPOCH", "…` | the environment variables `os.getenv` answers in a document's Lua, `*` at the end for any rest, `NAME=value` answers that value, `NAME=` none. Another one is unknown, since what the code prints ends in reports. Only your own config sets them |
| `lua.memory` | `"256.0 MiB"` | memory of the Lua state, at most a quarter of limits.memory. A file Lua reads is at most a quarter of it |
| `lua.modules` | `8` | how deep modules may require each other |
| `lua.outcomes` | `8` | runs one piece of Lua code gets at most when it tests unknown values: one per outcome of its tests |
| `lua.run` | `true` | run the code. Off, every \directlua result is unknown |
| `lua.steps` | `200000` | steps one run may take, 1000 Lua instructions each, beside what limits.steps leaves |

</details>

<details><summary><code>magic</code> which comments are magic</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `magic.arara` | `true` | read % arara: lines as the build's steps |
| `magic.prefixes` | `["!TeX", "!BIB"]` | heads of key = value comments, matched ignoring case |

</details>

<details><summary><code>package_clones</code> what `satex query clones` reads and reports of the code packages share. A command, a brace and a run of text are one token each</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `package_clones.definers` | `"\\\\(\\w*@)?(\\w*def\|g?let\|futurelet\|(re)?new\…` | a regex on the commands that define the name after them. A copy may rename such a name |
| `package_clones.family_share` | `0.5` | packages that share at least this part of the larger one are one family |
| `package_clones.files` | `["*.sty", "*.cls", "*.def", "*.tex", "*.ldf", "…` | globs on the names of the files read. Font definitions (*.fd) are written by tools and left out |
| `package_clones.folders` | `["tex"]` | the folders of a TEXMF tree that are read |
| `package_clones.ignore` | `["**/latex-dev/**"]` | globs on paths that are not read. TeX Live installs the pre-releases in latex-dev beside the releases |
| `package_clones.jobs` | `0` | threads that read and compare. 0 takes limits.threads, and half the cores if that is 0 too. Only your own config sets it |
| `package_clones.max_changed` | `0.3` | the share of a copy's commands and values that may be changed |
| `package_clones.min_tokens` | `60` | tokens a copied block or file must hold |
| `package_clones.min_variety` | `0.3` | a stretch of 256 tokens is a table of data, no block, when fewer than this share of its windows differ in more than their values |
| `package_clones.partners` | `32` | how many files with the same window one file is compared with. The report counts the windows more files share |
| `package_clones.rows` | `20` | the most rows each part of the text report shows. --format json lists all |
| `package_clones.seed` | `12` | tokens of a window whose hash finds candidates |
| `package_clones.similarity` | `0.8` | the share of matching tokens two copies need. Inserted and deleted tokens count against it |
| `package_clones.window` | `13` | of this many windows in a row one is kept. Equal runs of seed + window - 1 tokens are always found |
| `package_clones.within` | `false` | report copies within one package too |

</details>

<details><summary><code>paths</code> where kpathsea looks, used after the environment and the project's latexmkrc or Makefile</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `paths.bibinputs` | `[]` | extra folders for .bib files, as BIBINPUTS |
| `paths.bstinputs` | `[]` | extra folders for .bst styles, as BSTINPUTS |
| `paths.encfonts` | `[]` | extra folders for font encodings, as ENCFONTS |
| `paths.output_directory` | `""` | the build's -output-directory. Files the run writes are looked up there first |
| `paths.texinputs` | `[]` | extra folders for TeX files, as TEXINPUTS. A trailing // searches below too |
| `paths.tfmfonts` | `[]` | extra folders for font metrics, as TFMFONTS |

</details>

<details><summary><code>playground</code> what only the web playground reads</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `playground.check_delay` | `400` | how long the analysis waits after the last key, in ms. A finding at the command being typed shows once the keys rested as long |
| `playground.compile_after` | `1000` | how long the edits rest before a PDF build, in ms. 0 builds only on request. The Compile menu sets it too |
| `playground.compile_rest` | `0` | with automatic compile on: how long the edits rest before a build on this machine's TeX (satex gui), in ms. 0 waits for the analysis |
| `playground.complete_while_typing` | `true` | the completion list opens while typing. Off, only Ctrl+Space opens it |
| `playground.font` | `""` | the editor's font family, as CSS names it. Empty takes the site's monospace font |
| `playground.font_size` | `14` | the editor's font size in px |
| `playground.lenses` | `false` | a button line above each table, figure and drawing besides the mark in the gutter |
| `playground.line_numbers` | `true` | line numbers in the editor's gutter |
| `playground.live_editor` | `true` | editor edits build the PDF at once, as typing in the PDF does, while builds are fast. Off, the editor builds as compile_after says |
| `playground.math_inline` | `"\\("` | the inline math delimiters typing into the PDF or Typeset view writes: `\(` (LaTeX's), `$` or `auto` (the document's most used). `\(`: LaTeX's own. `$`: TeX's own. `auto`: the ones the document uses most |
| `playground.pdf_zoom` | `"actual"` | the PDF's zoom when no zoom was chosen before. `width`: the page as wide as the pane. `page`: the whole page in view. `actual`: 100 % |
| `playground.smart_scripts` | `true` | typing `_` or `^` into math in the PDF or Typeset view opens a group a space or operator closes |
| `playground.smart_wrap` | `true` | a line typed past conventions.lines.length breaks at its best space: a sentence's end, a closing brace, a comma, else the last space |
| `playground.theme` | `"site"` | the editor's colors. `site`: as the site, light or dark. `light`: always light. `dark`: always dark |
| `playground.tint_argument` | `""` | Type mode's tint of text from an argument, a CSS color. Empty takes the theme's cyan |
| `playground.tint_macro` | `""` | Type mode's tint of text a macro wrote, a CSS color. Empty takes the theme's violet |
| `playground.tint_moved` | `""` | Type mode's tint of text written elsewhere, a CSS color. Empty takes the theme's amber |
| `playground.tips` | `true` | tips in the loading banners and the console bar |
| `playground.type_mode` | `true` | Type mode on in the Typeset view from the start: a click on a word puts the caret at its place in the source |
| `playground.typeset_layers` | `["maybe"]` | the Typeset view's layers on at the start. A layer switched in the view stays as switched. `envs`: environments. `keys`: key-value options. `boxes`: boxes. `glue`: glue. `ligs`: ligatures. `findings`: findings. `maybe`: what only some paths typeset |
| `playground.widget_marks` | `true` | a mark in the gutter on each line a widget edits: a table, a figure, a color |
| `playground.wrap` | `false` | long lines go on below instead of scrolling sideways |

</details>

<details><summary><code>plugins</code> </summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `plugins.augment` | `["siunitx"]` | the packages whose knowledge the lint rules ask. Leave one out to switch it off |
| `plugins.discovery` | `true` | walk the project for other files, skipping what .gitignore excludes |
| `plugins.docs` | `true` | read the packages' manuals for what their commands do, in the background, for hovers |
| `plugins.magic` | `true` | read % !TeX and % arara: lines |
| `plugins.packages` | `false` | ask tlmgr which package ships a missing file. Needs the network. Only your own config sets it |
| `plugins.preload` | `true` | honor %& lines and -fmt= in the build files |
| `plugins.tools` | `true` | work out which tools the build runs: biber, makeindex and others |

</details>

<details><summary><code>profiles</code> the settings each kind of input (document, package, class, literate, test, plain) changes</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `profiles.document` | `null` | a LaTeX document: every default above already fits it |
| `profiles.literate.answer` | `"y"` | docstrip's "Overwrite it? [y/n]" |
| `profiles.literate.interaction` | `"errorstopmode"` | a batch file is run at a terminal |
| `profiles.package.at_letter` | `true` | @ is a letter, as in every .sty |
| `profiles.package.lint_off` | `["analysis-imprecision", "template-setting", "u…` |  rules that do not fit a library: it has no document of its own to build or typeset, it programs in primitives, loads each package its users' macros need, and defines colors for them |
| `profiles.plain.lint_off` | `["analysis-imprecision", "template-setting", "u…` | rules that do not fit plain TeX |
| `profiles.test.lint_off` | `["analysis-imprecision", "template-setting", "p…` |  rules that read a test as a hand-built document: it sets sentinels it overwrites before reading, programs in primitives, and l3build, not its preamble, decides how it is built |

</details>

<details><summary><code>project</code> which files are the project's own, and which are someone else's</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `project.depth` | `8` | folder levels below the project that are searched for documents, inputs and bibliographies |
| `project.freeze_other_repositories` | `true` | files from another git repository (a submodule, a nested clone) count as frozen too |
| `project.frozen` | `[]` | globs of files that are read and analyzed but get only the findings of errors that stop the build and no fixes, relative to this file |
| `project.ignore_other_configs` | `false` | true: read only this satex.yaml, not the ones above it nor the global one. What only your own config sets still comes from there |

</details>

<details><summary><code>slice</code> what satex slice leaves out</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `slice.standalone` | `true` | make the slice one file that compiles in an empty directory, local files as filecontents and graphics as example-image |
| `slice.trim` | `true` | leave out the packages, libraries, labels and headings the criterion uses nothing of. Off also keeps what \begin{document} reads |

</details>

<details><summary><code>stream</code> findings while a run goes on, marked provisional in the editor and playground. The run's end replaces them</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `stream.after_ms` | `1000` | how long a run goes on before its first findings show. An error on a line just edited shows as soon as the line is read |
| `stream.command_line` | `false` | show all of them on the command line, also piped. Off, a terminal lists the certain ones as they are found |
| `stream.enabled` | `true` | hand on what a run found so far |
| `stream.every_ms` | `2000` | how long a run goes on between two updates at least |
| `stream.share_percent` | `5` | the share of a run's time the updates may take at most: after an update that took t, the next waits t * (100 - share) / share |

</details>

<details><summary><code>templates</code> where satex new and the New document dialog get the provider files the TeX installation lacks</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `templates.fetch` | `true` | fetch a template's files from its provider and an archive from its URL over HTTPS. Off, only the cache and installation serve. Only your own config sets it |
| `templates.max_bytes` | `"50.0 MiB"` | the most an imported archive may unpack to |
| `templates.max_files` | `2000` | the most files an imported archive may hold |
| `templates.refresh_days` | `7` | days a fetched template is used before it is fetched again. Offline the cached copy serves |
| `templates.timeout` | `20` | seconds a download may take before it is given up |

</details>

<details><summary><code>texmf</code> where a run looks for the installation besides texlive</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `texmf.bundle` | `null` | one file that holds a TeX tree, searched before the installation. Only your own config sets it |
| `texmf.fallback` | `true` | may look in well-known install paths when nothing else finds TeX |
| `texmf.kpsewhich` | `true` | may run kpsewhich to find the installation |
| `texmf.missing` | `"ask"` | packages the installation lacks: ask before downloading them, yes or no. Only your own config sets it. Unset: ask once. `ask`: ask once, after a run in a terminal or in the editor that lacked a package. `yes`: download them into satex's own cache folder and run again. `no`: never download a package |
| `texmf.packages` | `"installed"` | which packages a run reads: installed ones first, or downloaded ones alone. Only your own config sets it. `installed`: the installation's, then the downloaded ones. `downloaded`: only the downloaded ones, as if no TeX were installed |
| `texmf.repository` | `"https://mirrors.ctan.org/systems/texlive/tlnet"` | the TeX Live repository packages come from. Only your own config sets it |
| `texmf.roots` | `[]` | TeX trees to search instead of the ones kpsewhich names. Only your own config sets it |

</details>

<details><summary><code>updates</code> how `satex query updates` learns the newest release of each package the document loads, and what changed in it</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `updates.archives` | `["https://mirrors.ctan.org/install{install}", "…` | where a release's files come from, tried in order: a zip or a file:// folder, with {install} and {path} from the record. Only your own config sets it |
| `updates.changes` | `false` | run the newest release of each outdated package and list what it defines differently: commands, environments, options |
| `updates.fetch` | `false` | ask the index and the archives over HTTPS. Off, only the cache and file:// sources serve. Only your own config sets it |
| `updates.index` | `"https://ctan.org/json/2.0/pkg/{name}"` | the release record of package {name}, with its version number and date. A file:// path serves a local copy. Only your own config sets it |
| `updates.max_bytes` | `"50.0 MiB"` | the most a release archive may unpack to |
| `updates.max_files` | `5000` | the most files a release archive may hold |
| `updates.refresh_days` | `1` | days a fetched record counts as current. Past that a package is outdated or unknown, never current |
| `updates.timeout` | `20` | seconds a download may take before it is given up |

</details>

<details><summary><code>watch</code> how satex lint --watch and satex compile --watch wait for an edit</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `watch.poll_ms` | `100` | how often the files the last run read are looked at for a change. Lower answers sooner but reads the files more often |
| `watch.settle_ms` | `120` | how long the files must hold still after a change before a run starts, so a save in parts is one change |

</details>

## Plugins

SaTeX detects how your document is built. If it picks the wrong engine, kernel or build tool, set the value in `satex.yaml`. Each detector is a plugin with a switch under `plugins:`, and `satex query plugins -f FILE` shows what each chose and why ([adding one](../developing.md#plugins)).

| Plugin | Values | Detected from |
| --- | --- | --- |
| provider | `texlive`, `miktex`, `tectonic` | `kpsewhich` (TeX's program that finds files) or `tectonic` on `PATH`, else the usual install folders. With `texmf.kpsewhich: false` and `texmf.fallback: false` (do not search the usual folders), SaTeX behaves as if no TeX were installed and reports `no-format` |
| platform | `linux`, `macos`, `windows` | the system SaTeX was built for |
| engine | `tex`, `pdftex`, `luatex`, `xetex`, `luahbtex`, `luajittex`, `luajithbtex`, `ptex`, `eptex`, `uptex`, or `euptex`, or a program that runs on one (`engine: lualatex`) | `latexmkrc` (`$pdf_mode`), `% !TeX program`, else the document's class, see below |
| kernel | `latex2e`, `plain`, `amstex`, `context`, or `none` | the document's code, see below |
| output | `pdf`, `dvi`, `ps`, or `html` | `$pdf_mode` in `latexmkrc`. It decides which graphics files `\includegraphics` can load |
| build system | `latexmk`, `make`, `tectonic`, or `arara` | the build file beside the document |
| tools | `biber`, `bibtex`, `makeindex`, `xindy`, `makeglossaries`, … | the commands the document uses (`plugins.tools`) |
| magic | `% !TeX`, `% !BIB`, `% arara:` | the comment lines at the top of the file. An engine named there wins over the build file, but not over one you configured |
| packages | the distribution's package manager (`tlmgr`) | off unless your own config turns it on. It names the package that ships a missing file |
| docs | the packages' own manuals | `plugins.docs`: hovers can say what a command does |
| discovery | main documents, your own classes and packages, build files, bibliographies | a search of the project folder that respects `.gitignore` |

### How the kernel is chosen

The kernel is the format your document is written for. SaTeX looks at the main file, then at the project files it inputs:

- **ConTeXt:** `% !TeX program = context`, or `\starttext`, `\usemodule`, `\startproduct` and the like before any `\documentclass`.
- **AMS-TeX:** `% !TeX program = amstex`, or `\input amstex`.
- **LaTeX:** `\documentclass`, `\documentstyle` or `\begin{document}`.
- **plain TeX:** the code ends with `\bye` or `\end` (not `\end{…}`), or inputs `plain`, `eplain` or `texinfo`.
- **None of these:** plain TeX if the file uses a command only plain TeX has, such as `\magnification`, and nothing it lacks. Else LaTeX (`kernel-assumed`).

A `.tex` file without `\documentclass` that no document reads, such as a lone chapter, is analyzed as the body of a document with class `load.alone`. SaTeX does not know your real preamble, so it reports no undefined commands there (`preamble-unknown`).

### Which build tools a document needs

SaTeX sees which files the run writes and asks for: a `.bcf` and `.bbl` mean biber, an `.idx` and `.ind` mean makeindex. This also decides whether `%` before a field in a `.bib` file is a comment (biber) or an error (BibTeX). Where the run does not show it, `% !BIB program = biber` decides, then `bib.backend`. For a package whose code SaTeX does not read, name the tool:

```yaml
bib:
  backend: bibtex
load:
  tools:
    mypackage: makeindex
```

### How a class chooses the engine

Some classes run on some engines only, such as the Japanese ones. If neither your settings, the build file nor a comment names an engine, SaTeX takes, in this order: an option of `\documentclass` naming a program (`[uplatex]`), the folder of the class (`tex/platex/`), the format it asks for (`\NeedsTeXFormat{pLaTeX2e}`), or the first engine option it declares if `pdflatex` is none of them. So `jsarticle` is read with `platex`, and `jlreq` with `uplatex`.

### How a run chooses the engine

A document that names no engine is read with `pdflatex`. If that run fails in the preamble, or meets a primitive that only another engine has (`\directlua`), SaTeX runs the document with `xelatex`, then with `lualatex`, and keeps the first that gets past that place. `xelatex` comes first because SaTeX reads its runs more precisely. The finding `expected-load` names the engine taken, and `satex query summary` shows it. `satex compile` uses the same one.

To choose yourself, write `% !TeX program = lualatex` on the first line, or set `engine`. SaTeX never overrides an engine you name. If every engine fails, the error of `pdflatex` stays. `load.expect_detect: false` turns the choice off.

### Engines and other special support

- **Engines.** TeX, e-TeX and pdfTeX are fully supported. **LuaTeX and XeTeX are experimental**: SaTeX knows all their primitives but not all they do. LuaHBTeX and LuaJIT variants count as LuaTeX. pTeX and upTeX, for Japanese, are read with their character classes, writing directions and font metrics, and what SaTeX lacks there is unknown rather than undefined. `pdflatex-dev` and the like read `tex/latex-dev`.
- **ConTeXt** is **experimental**: SaTeX does not read its format, reports nothing about its commands, and every run ends as incomplete (`context-kernel`). `satex compile` builds it with `context`.
- **Lua.** `\directlua` code runs in SaTeX's own Lua (off with `lua.run: false`). What needs something SaTeX lacks, and `\latelua`, is unknown (`lua-output`).
- **l3build.** SaTeX reads your `build.lua`, unpacks `.ins` and `.dtx` files and takes the engine from it. The `l3build:` settings override what it says.
- **Package dependencies.** If your document loads [`depp`](https://gitlab.com/islandoftex/texmf/depp) or has its `DEPENDS.txt`, the rules `missing-dependency` and `unused-dependency` compare it with what is read (`depp.rules`, `depp.renames`, `depp.file`).
- **Single packages.** Some lint rules follow a package's setup, so far siunitx: an `S` column that rounds silences `inconsistent-precision` (`plugins.augment`).
- **Preview of typed text.** The playground shows what you type before the next analysis, with the fonts of the last one. Each part under `plugins.typeset` can be turned off:

| Part | Shows |
| --- | --- |
| `hyphenate` | where each word may be hyphenated (`satex/hyphenate`) |
| `linebreak` | the lines a paragraph breaks into, by TeX's algorithm, [tex.web §§ 813](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15997)–[890](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L17438) (`satex/break`) |
| `mathwidths` | the size of each math symbol you type, such as `a` or `\alpha` (`satex/mathwidths`) |
| `commands` | what a command without arguments prints, such as `\LaTeX` or your own logo (`satex/commandText`) |
| `fonts` | the font of the text before a position, also inside a command's argument (`satex/fontAt`) |

- **Precompiled preambles.** A `%&fmt` line, `-fmt=` or `preload:` names a preamble dumped into a format, and SaTeX reads that preamble up to `\endofdump`. `pretex:` is TeX code read before the first line, like latexmk's `-usepretex`.

### Format and package caches

A second run is much faster because SaTeX stores the LaTeX kernel, your packages and whole documents. `satex cache` shows them, `satex cache clear` deletes them.

**Prepare them** so that the first run does not wait:

```sh
satex cache build tikz siunitx                             # these packages
satex cache build ./mypackage.tar.gz --engine lualatex           # one no TeX installation has
satex cache build                                          # what cache.index.packages lists
satex cache fetch                                          # download ready-made kernels (CI page)
```

The first run in a terminal or editor also asks whether to prepare caches in a low-priority background process (`cache.background: ask|yes|no`). `satex cache stop` stops it. It never makes a run wait, and `SATEX_NO_SETUP` or `CI` suppresses the question.

```yaml
cache:
  index:
    packages: [tikz, pgfplots, xcolor, hyperref, xparse, forest]  # what cache build prepares
    engines: [pdftex, luatex]   # empty: the engine in use
    class: article              # the class the packages load after
    auto: true                  # every run stores what it reads
    most_loaded: 200            # installed packages the background process adds
  background: ask               # ask | yes | no: prepare caches in the background
```

**What is reused.** A stored package is used only if everything it read is as before, so redefining a command it tests makes SaTeX read it again. `-v` says why, and `satex query summary` shows `cached`, `stored` or `stale: …`. A package loaded inside a conditional, one that ran into a limit and one that left a group open are not stored.

A whole document's result is reused (`cache.document`) if nothing that went into it changed: its text, the settings, the TeX installation, `HOME`, `PATH`, `TEX*`, `KPSE*` and every file read or searched for. An edit inside a comment also keeps it, unless it adds or removes a line, touches a `%\satex@` or magic comment, or the document reads its own file. `--set cache.document=false` runs again.

**Build rounds.** Like latexmk, SaTeX runs a document until its `.aux` and similar files stop changing ([stage 9](how-satex-works.md#9-files-and-rounds)). A later round, and a run after an edit, starts from a saved state before the first change and takes over the last round's result where nothing differs (`cache.rejoin`). `-vv` says why it could not.

**Size.** The caches are kept below `limits.cache_size`, least recently used deleted first, but those of the last `cache.keep_versions` other SaTeX versions stay. `satex cache prune` does this now (`--size 500MiB` trims further) and `satex cache verify` removes damaged files. Kernel and package caches are checked by content, so they can be copied to another machine. On CI, keep the cache folder (`SATEX_CACHE`) between runs.

## Profiles

A package needs other settings than a document: in a `.sty`, `@` is a letter, and rules about a document's body make no sense. SaTeX picks such a group of settings for each kind of file:

| Profile | Chosen for |
| --- | --- |
| `package` | a `.sty`, or a file starting with `\ProvidesPackage` |
| `class` | a `.cls`, or a file starting with `\ProvidesClass` |
| `literate` | a `.ins` |
| `test` | a `.lvt` or `.pvt` (an l3build test) |
| `document` | code with `\documentclass` or `\begin{document}` |
| `plain` | none of the above |

The file name decides first, then the code outside comments. A `.dtx` is read as `latex` typesets its documentation, and `satex lint` also checks each file docstrip makes of it. The rules a profile turns off also report nothing in a file of that kind that your document loads, such as your own `.sty`.

`--profile NAME` or `profile:` forces one. `profiles.NAME` overrides the built-in settings:

```yaml
profile: package
profiles:
  package:
    at_letter: true
    lints: {unused-definition: {report_public: false}}
    lint_off: [unused-label, microtype-available, build-engine-mismatch]
```

## Your project

`project.frozen` (default `[]`): Files you cannot or do not want to change, as globs such as `["_config/**", "*.cls"]`. Their macros and labels still count, but only errors that stop the build are reported there, without fixes. A glob is relative to the `satex.yaml` that sets it and `*` also matches `/`.

`project.freeze_other_repositories` (default `true`): Treats files of other git repositories, such as submodules, like `frozen` ones. Turn it off if you want findings there.

`project.ignore_other_configs` (default `false`): Ignores the global `satex.yaml` and those in folders above this one, like `root = true` in `.editorconfig`. `--config` and `--set` still apply.

`project.root`: The main document, relative to the project folder, used when you name none. Set it when SaTeX picks the wrong one. It wins over `% !TeX root`.

`project.depth` (default `8`): Folder levels searched for documents, inputs and bibliographies. Raise it for deeply nested projects. `satex query project` lists what was left out.

## Lint rule settings

The settings of one rule are under `lints.⟨name⟩`.

`lints.unused-definition.report_public` (default `true`): Also reports unused names that are not `private`. The package and class profiles turn it off, as such names are for the users of the package.

`lints.unused-definition.private` (default `[@, __]`): Regexes, on the name without backslash, for names only your own code uses: those with `@`, or with expl3's `__`.

`lints.unused-definition.ignore` (default `[]`): Regexes on the name as written, such as `\\my@hook`, for definitions that are never reported.

`lints.unused-definition.pgf_keys` (default `false`): Also reports unused pgf keys. Off, since keys are usually there for the user of a package to set.

`lints.wrong-dash.letters` (default `[1, 3]`): Allowed hyphens in a row between letters. A fix writes the first one.

`lints.wrong-dash.names` (default `[1, 2, 3]`): Allowed between two capitalized words, as in `Baden-Baden` or `Berlin--Hamburg`.

`lints.wrong-dash.digits` (default `[2]`): Allowed between numbers. ISBNs, dates and other identifiers are left alone.

`lints.wrong-dash.words` (default `[3, 2]`): Allowed between spaces.

`lints.wrong-dash.except` (default `[Birch--Swinnerton-Dyer]`): Spellings that are never reported. Add names that need an unusual dash.

`lints.user-pattern.patterns` (default `[]`): Texts to report wherever your document has them, such as words you want to avoid.

`lints.user-pattern.regexes` (default `[]`): Regular expressions to report in the same way.

`lints.comment-marker.markers` (default `[TODO, FIXME, XXX, HACK]`): Words in a comment that are reported. Add your own, such as `CHECK`.

`lints.early.enabled` (default `true`): Shows the findings of rules that need no run before the run ends.

`lints.early.inputs` (default `[input, include, subfile]`): Commands, without backslash, that read the file named in their argument. Add your own `\input` wrappers to this and the lists below.

`lints.early.verbatim` (default `[verbatim, verbatim*, Verbatim, lstlisting, minted, comment]`): Environments whose body is verbatim.

`lints.early.inline_verbatim` (default `[verb, lstinline, mintinline]`): Commands that read verbatim text up to a delimiter, as `\verb` does.

`lints.early.labels` (default `[label]`): Commands that define a label.

`lints.early.references` (default `[ref, eqref, pageref, autoref, nameref, cref, Cref, vref]`): Commands that refer to labels.

`lints.early.citations` (default `[cite, citep, citet, parencite, textcite, autocite, footcite, nocite]`): Commands that cite bibliography keys.

`lints.early.bibliographies` (default `[bibliography, addbibresource]`): Commands that name a bibliography file.

`lints.early.packages` (default `[usepackage, RequirePackage]`): Commands that load packages.

`lints.early.graphics` (default `[includegraphics, adjincludegraphics]`): Commands that include a graphics file.

`lints.early.graphic_extensions` (default `[pdf, png, jpg, jpeg, mps, eps]`): Extensions tried for a graphics file named without one.

`lints.clones.enabled` (default `true`): Whether the rule looks for repeated blocks at all.

`lints.clones.min_tokens` (default `40`): Tokens two blocks must share, not counting the values that differ. Raise it to see only long repetitions.

`lints.clones.min_lines` (default `1`): Source lines a repeated block must have.

`lints.clones.similarity` (default `0.85`): Share of tokens that must match. 1 finds only blocks that differ in nothing but values.

`lints.clones.max_parameters` (default `9`): Most arguments of a suggested macro. TeX allows 9.

`lints.clones.max_value_share` (default `0.5`): Largest share of a block that may differ, so that two paragraphs or lists with different text do not count.

`lints.clones.ignore` (default `[]`): Regexes on names of environments that are not searched.

`lints.clones.scope` (default `both`): Where to search: `body`, `preamble` or `both`.

`lints.clones.min_occurrences` (default `2`): How often a block must appear.

`lints.clones.seed` (default `8`): Tokens that must match exactly to compare two places. Lower it to find shorter blocks.

`lints.clones.partners` (default `32`): Later places each place is compared with.

`lints.clones.min_saved` (default `20`): Characters a macro must save to be suggested. The repeated text counts as saved, each argument costs `parameter_cost` per call.

`lints.clones.parameter_cost` (default `12`): Characters one argument costs at each call.

## TeX Live releases

These settings control the rule `texlive-compat` and `satex query compat` ([version database](tlver.md)). `--texlive 2019..2026` replaces `min`, `max` and `years`.

`texlive.root`: The folder that holds one folder per release, such as `/usr/local/texlive`. Set it if SaTeX does not find your TeX Live.

`texlive.year`: The release to run your document against, if several are installed.

`texlive.min`: The oldest release your document has to work with, as `--texlive 2020..`. Without `min`, `max` and `years` the check is off.

`texlive.max`: The newest such release. Unset or `latest` means the newest one in the version database.

`texlive.years` (default `[]`): Exactly these releases, instead of `min` and `max`.

`texlive.private` (default `false`): Also checks internal names (`\@...`, `\__...`), for package authors.

`texlive.clash_files` (default `3`): Other files a `texlive-name-clash` finding names.

## Packages as shipped

`satex lint PKG` checks a package before you install it, straight from its download: a folder, `.zip`, `.tar` (plain, `.gz`, `.xz`, `.bz2`), `.dtx`, `.ins`, `.sty` or `.cls`. `lint` checks every `.dtx` and the files made of it, each other `.sty` or `.cls` and each document. Other commands, as `satex query compat -f pkg.tar.gz`, take one of these files. SaTeX runs the `.ins` files itself and finds the package's files before the installed ones. An archive with absolute or `..` paths is refused, and `archive:` limits what is unpacked.

## Packages that are not installed

When your installation lacks a package, SaTeX asks once whether it may download it and saves the answer as `texmf.missing` in your own config. The download comes from `texmf.repository`, is checked by SHA-512 and goes into SaTeX's cache, so pdfLaTeX does not see it. Installed files are read first (`texmf.packages: downloaded` uses only downloads). Without a terminal nothing is downloaded unless the setting is `yes`.

## Search paths

If SaTeX does not find a file that your build finds, set `TEXINPUTS` (LaTeX files), `BIBINPUTS`, `BSTINPUTS` (BibTeX), `TFMFONTS` or `ENCFONTS` (fonts), written as for TeX: `:` separates folders and `//` includes subfolders. SaTeX takes each from the first of your environment, `latexmkrc`, Makefile and `paths.*` that sets it. `satex --version` shows the values. An output folder (`-outdir`, `paths.output_directory`) is searched first.

## The clock

Some documents print the date or behave differently on certain days. `clock` sets the `\year`, `\month`, `\day`, `\time` and `\pdfcreationdate` SaTeX assumes.

| Value | Meaning |
| --- | --- |
| `now` (default) | the time of the analysis (`clock-assumed`) |
| `2026-09-29`, `2026-09-29T14:30+02:00` | a fixed date |
| `unknown` | every outcome of code that depends on the date is analyzed |

## Where paths join

At an `\if` SaTeX cannot decide, it follows both arms as two paths and joins them again, usually at the `\fi` ([domains](domains.md)). The `analysis` settings say where else paths join and what SaTeX assumes to avoid following every case:

```yaml
analysis:
  join_paths_at:
    - command: \document
    - hook: begindocument
```

`analysis.join_paths_at` (default `[{command: \document}]`): Places where all paths are joined into one. A `command` is matched by its meaning, so `\document` is `\begin{document}`. A `hook` is the name of a LaTeX hook. Add one if paths stay apart and the run is slow. Each join is reported as `paths-joined-at`.

`analysis.assume_compiles` (default `true`): Assumes your document compiles, so a path on which a package or the kernel raises an error is dropped, but never the last one. Errors caused by your own text are still reported. `false` keeps every path.

`analysis.assume_packages_close_groups` (default `true`): Assumes a package closes the groups it opens. `false` keeps paths apart that differ only in open groups.

`analysis.assume_environment` (default `true`): Assumes the build sees the same environment variables as this machine. `false` makes them unknown, for a document built elsewhere.

`analysis.assume_forced_page_breaks` (default `true`): Assumes pages break only where a command forces it, such as `\newpage`. `false` also follows a break wherever a page may be full, which is slower.

`analysis.assume_page_one_arm` (default `true`): While a page is put together, follows only one arm of a conditional SaTeX cannot decide. `false` follows both.

`analysis.assume_positions` (default `true`): Assumes that every position saved with `\pdfsavepos` is the middle of the page, so a test of positions takes one arm (`position-assumed`). `false` reads a position as any number.

`analysis.assume_package_random` (default `true`): Assumes a random number a package draws while loading is the middle of its range, as such numbers are only used as ids (`random-assumed`). `false` reads it as any number.

`analysis.assume_messages_output_only` (default `true`): Assumes that wrapping a message for the log (expl3's `\iow_wrap:nnnN`) has no other effect. `false` follows the wrapping, one path per way to break the text.

`analysis.assume_unknown_char_catcode` (default `true`): Assumes that `\catcode` of a character SaTeX does not know changes letters or other characters only, never `\ { } % $ & # ^ _` or the space (`unknown-char-catcode`). `false` considers every character.

`analysis.assume_call_learned_effect` (default `true`): Assumes that a call which keeps splitting on unknown values does what earlier calls of the same macro did, and raises no error (`call-learned-effect`). `false` runs every call.

`analysis.assume_variable_kind_shape` (default `true`): Assumes an expl3 variable of unknown value still holds its kind of value, such as a floating point number for `\l_x_fp` (`variable-kind-shape`). `false` allows any text.

`analysis.file_size_digits` (default `true`): Knows how many digits the size of a project file has, so that `\file_if_exist:nTF` takes one arm. `false` only knows that the file is not empty.

## Stubs

If SaTeX is slow or wrong on one command and you know what it does, describe it in a stub. SaTeX then reads the arguments but does not run the code (reported as an `assumption`). A definition in your document takes precedence.

```yaml
stubs:
  \includegraphics: { args: "som", result: box }
  \xinttheexpr: { until: \relax, result: { text: number } }
```

- `args`: one letter per argument, `s` a star, `o` an optional `[..]`, `m` a mandatory one. Or `until`: read up to this delimiter.
- `result`: `nothing`, `number` (or `{ number: [lo, hi] }`), `dimen`, `text` (or `{ text: digits | number | dimension | cs-free | any }`), `box` (or `{ box: { width: [lo, hi], height: […], depth: […] } }`) ([unknown text](domains.md#unknown-text)).
- `sets`: names it assigns, as `{ \pgfmathresult: number }`.

## Configurable limits for the analysis

Raise a limit if a large document stops early, lower it if a run takes more time or memory than you have. Where SaTeX reaches one, it says so.

The ones that stop a run:

- `limits.seconds`: wall-clock time, by default 600 seconds.
- `limits.memory`: by default 8GiB, also `--max-memory`.
- `limits.steps`: units of TeX's work such as reading a token, by default 4000000000, also `--max-steps`. Steps count the same on every machine.
- `limits.line_steps` and `limits.text_line_steps`: steps for one source line, so that an endless loop does not stop the run.

The ones that trade precision for time:

| setting | default | what it bounds |
| --- | --- | --- |
| [`limits.choices`](configuration.md#configurable-limits-for-the-analysis) | 8 | Undecided `\if`s one command may split into separate paths. Past them its result is unknown text, reported as an `assumption`. Raise it if a command with many conditionals gives unknown text. Runs get slower. |
| [`limits.site_forks`](configuration.md#configurable-limits-for-the-analysis) | 64 | Paths one place in a source line may start. Past them an `\if` there is not followed both ways, and SaTeX assumes the effects of either arm (`site-forks-widened`). Lower it if a `\foreach` with unknown bounds takes too long. 0 turns the limit off. |
| [`limits.digit_lengths`](configuration.md#configurable-limits-for-the-analysis) | 3 | A number of unknown size read digit by digit, as by `\the`, is split by its number of digits, one path each, up to this many. With 3, a count from 0 to 214 gives a path each for one, two and three digits. Raise it if code that compares such a number is reported as imprecise. Wide ranges then cost more paths. |
| [`limits.parshape_lines`](configuration.md#configurable-limits-for-the-analysis) | 64 | Lines of a `\parshape` whose indent and length are kept. Later lines are unknown. Raise it for a longer shape. |
| [`limits.paths`](configuration.md#configurable-limits-for-the-analysis) | 16 | Paths kept apart at the same time. Past them two paths at one place are merged. Raise it for more precise results at the cost of time and memory. |
| [`limits.meaning_splits`](configuration.md#configurable-limits-for-the-analysis) | 4 | How often one command may split the run by the meanings of a name, such as `\x` defined differently in two branches. Past it, or at 0, the name reads as unknown. |
| [`limits.widen_after`](configuration.md#configurable-limits-for-the-analysis) | 3 | Passes of a loop followed exactly before values that still change become ranges. With 3, a counter in a `\loop` with an unknown end is a range after the third pass. Raise it if short loops come out imprecise. |
| [`limits.recursion_depth`](configuration.md#configurable-limits-for-the-analysis) | 100 | Rounds of a recursion under an undecided `\if` that are followed before the deeper ones are approximated. Raise it if a deep recursion comes out imprecise. |
| [`limits.loop_heads`](configuration.md#configurable-limits-for-the-analysis) | 512 | Loops whose merged state is remembered. Past them the oldest is forgotten. Raise it for documents with very many loops. |
| [`limits.call_summary_after`](configuration.md#configurable-limits-for-the-analysis) | 2 | Runs of one call at one place after which a call with unknown arguments reuses their merged result, so a repeated `\pgfmathparse{\x}` costs one step. 0 always runs the call. |
| [`limits.rest_splits`](configuration.md#configurable-limits-for-the-analysis) | 8 | How often a macro that takes unknown text apart may split the same remainder at a delimiter before it counts as holding no more. Raise it if long lists of unknown text come out short. |
| [`limits.scan_forks`](configuration.md#configurable-limits-for-the-analysis) | 64 | Undecided choices one number scan may meet before the expansion around it is cut. 0 for no limit. |
| [`limits.call_learn_after`](configuration.md#configurable-limits-for-the-analysis) | 2 | Runs of a definition on different arguments after which `analysis.assume_call_learned_effect` may reuse what they left behind. 0 never does. |
| [`limits.call_learn_forks`](configuration.md#configurable-limits-for-the-analysis) | 2 | Undecided choices a call of such a definition may meet before it takes over the learned effect. Raise it to run more of each call. |
| [`limits.name_spellings`](configuration.md#configurable-limits-for-the-analysis) | 100 | Names a `\csname` containing unknown digits is looked up as one by one. Two digits give 100. Past them it may be any name with the same surrounding text. |
| [`limits.meaning_set`](configuration.md#configurable-limits-for-the-analysis) | 8 | Meanings a name keeps after branches join. Past them its meaning is unknown. |
| [`limits.value_set`](configuration.md#configurable-limits-for-the-analysis) | 8 | Exact values a count or length keeps after branches join. With 8, a ninth value turns the set into the range from the smallest to the largest. Raise it if a finding needs the exact values. |

The commented [`satex.yaml`](../../satex.yaml) lists all others.
