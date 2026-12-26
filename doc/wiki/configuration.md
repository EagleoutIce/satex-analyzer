<!-- generated from doc/src/wiki/configuration.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# Configuration

Where the settings of `satex.yaml` come from, and the settings with their defaults. The commented [`satex.yaml`](../../satex.yaml) has every limit. The limits and assumptions it sets belong to the stages in [how SaTeX works](how-satex-works.md).

SaTeX builds one config from layers. Each layer only says what it changes, and a later layer wins over an earlier one:

1. the built-in defaults ([below](#settings)),
2. your global config (`~/.config/satex/satex.yaml`, `%APPDATA%\satex\satex.yaml` on Windows),
3. every `satex.yaml` from the filesystem root down to the input file's directory, so the closest file wins,
4. the [profile](#profiles) block for the kind of input (`.sty`, `.cls`, document, …),
5. `--config FILE`,
6. `--set PATH=VALUE` (repeatable, e.g. `--set limits.memory=8GiB`).

A document can also change settings for a stretch of its own text with `%\satex@configure` ([lint rules](lints.md)). That is no layer, it acts while the run reads that text.

Mappings merge recursively. A list replaces the outer one unless its key ends in `+` (`load.skip+: [extra]`). An unknown key or a value of the wrong type is ignored with a warning, and the rest of the file applies. A file that is not valid YAML is ignored as a whole. A `--set` that cannot apply ends the run with exit code 1 instead. A project's `satex.yaml` (3) may be someone else's. It sets no program, no file SaTeX writes, no cache folder, no network address, no port and no bound past which shared caches are deleted: such a setting says "only your own config sets it" below, works in 2, 5 and 6, and is ignored with a warning in 3. A project with `project.ignore_other_configs: true` (like `root = true` in `.editorconfig`) leaves out the rest of 2 and the files above it, never these settings. `--no-config` ignores every file but keeps `--set`. `satex --version` lists the merged files.

Rule settings (`lints`, `lint_off`) belong to the [lint rules](lints.md). The `lsp` and `completion` keys belong to the [language server](lsp.md). `limits` is explained [below](#configurable-limits-for-the-analysis).

Write only what you change. This file reads a local folder of styles, turns one rule off and gives the run less memory:

```yaml
search_paths: [styles]
lint_off: [analysis-imprecision]
limits:
  memory: 2GiB
```

## Settings

A dotted name is a nested key: `load.packages` is `packages:` under `load:`. The commented [`satex.yaml`](../../satex.yaml) holds every default with examples, ready to copy from.

| Setting | Default | What it does |
| --- | --- | --- |
| `answer` | `""` | the line typed at each prompt (\read from the terminal) in scrollmode and errorstopmode. Empty: what is typed is unknown |
| `arm_joins` | `true` | inside an \edef or \csname, merge both branches of an undecided \if where they meet. Off, the whole command runs once per branch |
| `at_letter` | `false` | treat @ as a letter from the start, as .sty files do |
| `call_rows` | `true` | answer a macro call met again at a site from one row of the dependency graph. Off, every call looks its vertex and edges up |
| `clock` | `"now"` | sets the date \year, \month, \day, \time and \pdfcreationdate report: now, unknown, or an ISO date-time |
| `editors` | `{}` | how `$VISUAL` / `$EDITOR` is told the line of a finding, by program name: its arguments with {file} and {line}, only your own config sets it |
| `engine` | `null` | the engine whose primitives exist: tex, pdftex, luatex or xetex |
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
| `analysis.assume_packages_close_groups` | `true` | assume a package closes every group it opens |
| `analysis.assume_page_one_arm` | `true` | assume a choice undecided while a page is made may take one arm: where floats and page parts land is not followed |
| `analysis.assume_positions` | `true` | assume every position \pdfsavepos saves is the page's middle: marks compare as one point, where they land is not followed |
| `analysis.assume_unknown_char_catcode` | `true` | assume a \catcode of a character satex could not pin down never changes a structural one |
| `analysis.assume_variable_kind_shape` | `true` | assume a widened expl3 variable holds a value of its kind (an fp stays an fp), as the module's functions write |
| `analysis.file_size_digits` | `true` | know how many digits the size of a project file has (`\pdffilesize`), not only that it is not empty |
| `analysis.join_paths_at` | `[{"command":"\\document", "hook":null}]` | where all paths still apart are merged into one, reported as paths-joined-at |

</details>

<details><summary><code>archive</code> what a package given as an archive may unpack to (`satex lint pkg.zip`)</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `archive.max_file` | `"128.0 MiB"` | most bytes one file of an archive may have |
| `archive.max_files` | `20000` | most files an archive may hold |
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
| `cache.index.engines` | `[]` | engines to prepare for. Empty: the engine in use. `tex`: the original TeX engine, 8-bit input. `pdftex`: pdfTeX, the default for LaTeX, 8-bit input. `luatex`: LuaTeX, UTF-8 input and Lua. `xetex`: XeTeX, UTF-8 input and system fonts |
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
| `compile.format_timeout` | `120` | seconds one run of a preamble format's dump may take: a dump past four times this is stopped and started again, three tries per preamble. 0: no limit. Only your own config sets it |
| `compile.formats` | `10` | preamble formats the satex build keeps in the cache (cache.dir, else .satex-build), the last used. A project keeps two. Only your own config sets it |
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
| `compile.snapshots` | `"day"` | engine snapshots at each .aux the engine writes, each \input and every snapshot_lines lines (Linux x86-64): an edit resumes at the last matching one. day or minute: the clock a resumed pass keeps. off |
| `compile.system` | `"auto"` | the build system: auto, latexmk, arara, tectonic, make, l3build, engine or satex. auto takes arara directives, Tectonic.toml, latexmkrc, then satex's build. Only your own config sets it |
| `compile.timeout` | `600` | seconds a build asked for by a page (satex gui, the playground's server) may run before the server stops it. 0: no limit. Only your own config sets it |
| `compile.trust` | `false` | run what each project's build files say (latexmkrc, arara directives, xindy styles), which are programs. false: only in a folder trusted by satex compile --trust or a build in satex gui. Only your own config sets it |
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
| `conventions.units.unprefixed` | `["min", "h", "d", "ha", "%", "°", "°C"]` | symbols no prefix may stand in front of |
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
| `docs.describe` | `["DescribeMacro", "DescribeEnv", "cmditem"]` | the commands that announce the documentation of a command or environment, without the backslash |
| `docs.doc_root` | `"doc"` | the folder of a TDS tree that holds the manuals |
| `docs.engine_manuals` | `["doc/pdftex/manual", "doc/etex/base", "doc/pla…` | the folders of the TeX installation that document its primitives, searched in this order |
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
| `lints.foreign-read.kinds` | `["tex", "ltx", "sty", "cls", "clo", "def", "cfg…` | endings of files that projects share. Only your own config sets them, so a document cannot turn the finding off |
| `lints.ignored-request.messages` | `["Unused global option", "but the (package\|clas…` | regular expressions on the text of a warning, its lines joined |
| `lints.indistinct-colors.apart` | `30.0` | CIELAB distance from which two colors differ for normal vision |
| `lints.indistinct-colors.below` | `15.0` | CIELAB distance under which two simulated colors look alike |
| `lints.links.cache_days` | `7` | days an answer is kept in the cache folder before the link is asked again |
| `lints.links.commands` | `["url", "href"]` | commands whose first braced argument is a URL |
| `lints.links.concurrency` | `8` | requests at once |
| `lints.links.doi_commands` | `["doi"]` | commands whose first braced argument is a DOI |
| `lints.links.doi_resolver` | `"https://doi.org/"` | where a DOI is resolved, the DOI appended. Its host and subdomains mark a url that is a DOI's link. Only your own config sets it |
| `lints.links.host_interval_ms` | `500` | milliseconds between two requests to one host |
| `lints.links.network` | `false` | ask the hosts for dead-link and moved-link. Only your own config or --set turns it on, never a project's |
| `lints.links.private_hosts` | `false` | also ask hosts on this machine and its network (loopback, private, link-local addresses). Only your own config or --set turns it on |
| `lints.links.redirects` | `5` | redirects followed before a link counts as giving no answer |
| `lints.links.timeout` | `10` | seconds one request may take |
| `lints.links.wait` | `30` | seconds satex lint waits for the answers in all. An editor waits none and shows them at its next lint |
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
| `lsp.provisional` | `true` | a build run that another run follows publishes its findings at once, marked provisional (dimmed). The build's last run replaces them |
| `lsp.provisional_after_ms` | `2000` | only a run that took at least this long publishes provisional findings: a short build's final ones come soon anyway |
| `lsp.rows_per_message` | `256` | most rows of the Typeset view in one message, each built, sent and dropped before the next. 0 sends them in one message |

</details>

<details><summary><code>lua</code> \directlua code, run by satex's own Lua 5.3 with no io, os or debug library</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| `lua.depth` | `16` | how deep runs nest, as when Lua scans TeX that runs Lua again |
| `lua.environment` | `["TEX*", "LUAOTFLOAD_*", "SOURCE_DATE_EPOCH", "…` | the environment variables `os.getenv` answers in a document's Lua, `*` at the end for any rest. Another one is unknown, since what the code prints ends in reports. Only your own config sets them |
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
| `package_clones.jobs` | `0` | threads that read and compare. 0 takes limits.threads, and half the cores if that is 0 too |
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
| `profiles.package.lint_off` | `["analysis-imprecision", "unused-label", "micro…` |  rules that do not fit a library: it has no document of its own to build or typeset, it programs in primitives, loads each package its users' macros need, and defines colors for them |
| `profiles.plain.lint_off` | `["analysis-imprecision", "unused-label", "micro…` | rules that do not fit plain TeX |
| `profiles.test.lint_off` | `["analysis-imprecision", "preamble-cost", "prim…` |  rules that read a test as a hand-built document: it sets sentinels it overwrites before reading, programs in primitives, and l3build, not its preamble, decides how it is built |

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
| `stream.command_line` | `false` | whether satex lint on the command line shows them too. Off, its rules run once, after the last run of the build |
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

A plugin picks a default from the machine, the installation and the build files. `satex.yaml` can override each. `satex query plugins -f FILE` shows what was chosen and why ([queries](queries.md#plugins)). Each plugin has a switch under `plugins:` that turns it off. How to add one is in the [developer guide](../developing.md#plugins).

| Plugin | Values | Detected from |
| --- | --- | --- |
| provider | `texlive`, `miktex`, `tectonic` | the locator on `PATH` (`kpsewhich`, `tectonic`), else well-known install paths. `texmf.kpsewhich: false` and `texmf.fallback: false` make the machine look TeX-less (`no-format`, `initex`) |
| platform | `linux`, `macos`, `windows` | the build target |
| engine | `tex`, `pdftex`, `luatex`, or `xetex` | `latexmkrc` (`$pdf_mode`), `% !TeX program` |
| kernel | `latex2e`, `plain`, `amstex`, `context`, or `none` | ConTeXt from `% !TeX program = context`, or where a line starts with `\starttext`, `\usemodule` or a project file's `\startproduct`, `\startcomponent`, … before any `\documentclass`. `amstex` from `% !TeX program = amstex` or where the code inputs `amstex`, read from `amstex.ini` (plain TeX with AMS-TeX). Else `latex2e` where the code names `\documentclass`, `\documentstyle` or `\begin{document}`, `plain` where it ends with `\bye` or TeX's own `\end` (no environment's name) or inputs `plain`, `eplain` or `texinfo`: the main file first, then the project files it `\input`s. A job that names none is `plain` where it uses a command only plain TeX defines (`\magnification`, `\headline`) and a run under plain TeX finds every command it uses defined. Else it is read with `latex2e`, the assumption `kernel-assumed`. A `.tex` file with no `\documentclass` that no document of the project reads (a chapter) is read in the body of a document of class `load.alone`. A file that uses a command LaTeX allows only in the preamble, such as `\usepackage`, is read there. Where a macro names the file it inputs, a run without that class tells whether the file is a document. What the real preamble defines is unknown, so a command nobody defines is no error. This is the assumption `preamble-unknown` |
| output | `pdf`, `dvi`, `ps`, or `html` | `$pdf_mode`, decides what `\includegraphics` resolves to |
| build system | `latexmk`, `make`, `tectonic`, or `arara` | the build file beside the document |
| tools | `biber`, `bibtex`, `makeindex`, `xindy`, `makeglossaries`, … | the commands the document uses (`plugins.tools`) |
| magic | `% !TeX`, `% !BIB`, `% arara:` | the leading comment block, only narrows a default |
| packages | the distribution's package manager (`tlmgr`) | off by default, only your own config turns it on: names the package that ships a missing file |
| docs | the packages' own manuals | `plugins.docs`: what a command does, for hovers |
| discovery | root candidates, own classes and packages, build files, bibliographies | a scan like git's (`.gitignore` respected) |

- **Engines.** TeX, e-TeX and pdfTeX are modeled in full. LuaTeX and XeTeX are **experimental**: every primitive is known, but their effects are not modeled. ConTeXt is **experimental** too: its kernel is not interpreted. Nothing is reported about such a document's commands, and every run of it ends as incomplete (`context-kernel`). The run starts under ConTeXt's own catcodes (`\ctxcatcodes`), so `{…}` groups and `_`, `^` and `&` are ordinary characters, and every name may be the kernel's: a command is unknown, never undefined, and `\ifdefined` on it keeps both arms. A buffer (`\startbuffer`), an overlay (`\defineoverlay`) and a layer (`\setlayer`) are such commands. The text in a layer's or overlay's braces is read as text. What a buffer stores and where `\getbuffer` sets it needs ConTeXt's Lua layer, which is not run. `satex compile` builds it with `context`.
- **Lua.** `\directlua` runs in a Lua state of SaTeX's own (`lua.run`). Where it needs what SaTeX lacks, what it may print, set and write is unknown and a `lua-output` gap says so. `\latelua` is not run: at the shipout, what it may do is unknown in the same way. Catcode tables and `\luaescapestring` are interpreted, so `ltluatex`, `luacode` and expl3's Lua bridge run from source.
- **l3build.** A `build.lua` runs in satex's own Lua, which writes nothing, starts no program and reads the bundle's files only (past `l3build.seconds` its plain assignments are read). Its source dirs are searched, `.ins`/`.dtx` pairs read through docstrip, and `typesetexe`/`stdengine` pick the engine. `l3build:` in `satex.yaml` says which build files to look for (`files`), which `--config` files to read after it (`config`), and overrides the `module`, the test patterns (`tests`) and the check engines (`engines`). `checks: true` analyzes the regression tests as documents too. A build file that runs longer than `seconds` is stopped, and only its plain assignments are read. Empty values keep what the bundle says.
- **depp.** Every file read maps to its TeX Live package by TDS path. With depp loaded or its file present, `missing-dependency` and `unused-dependency` compare against it. Rules: `depp.rules`, `depp.renames`, `depp.file`.
- **Package augmentations.** Everything specific to one package lives in one module, outside the lint rules. A rule asks the module, which can veto a finding or rewrite its message and fix. It reads the package's state from the run. siunitx is the first: an `S` column that rounds keeps `inconsistent-precision` quiet, and the fix names `\sisetup{round-mode = ...}`. `plugins.augment` lists the modules that are on.
- **Typesetting.** `plugins.typeset` holds plugins that run TeX's own algorithms again on text the last run did not set, for the playground's echo of typed text. Each reads only the run's end state: fonts, parameters, codes and hyphenation tables. `hyphenate` answers `satex/hyphenate`: where each word may take a hyphen, from the patterns, exceptions, hyphen mins and `\lccode`s in force. `linebreak` answers `satex/break`: the lines a paragraph's words break into, by the run's own Knuth–Plass breaker ([tex.web §§ 813](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15997)–[890](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L17438)). It builds the list as TeX's main loop does: TFM widths, ligatures and kerns, interword glue by space factor. Fonts come from the run's paragraph at the line given, and the parameters from where the run broke that paragraph. `mathwidths` answers `satex/mathwidths`: each math symbol typed (`a`, `+`, `\alpha`) as the run's math fonts set it. Its math code or `\mathchardef` names a family and a slot, the family's `\textfont` the font, and its TFM gives width, height, depth and italic correction. `commands` answers `satex/commandText`: what a control word typesets alone (`\TeX`, `\LaTeX`, a user's logo). A sandbox of the run's end state sets `\hbox{\name}`, and each character comes with its place: the width before it on its list, the kerns, the boxes `\raise` and `\lower` shift and a `\vbox`'s rows. A command that reads an argument or raises an error gives `null`. `fonts` answers `satex/fontAt`: the font the run set the character before a place in, as its family, series and shape among the defaults. It gives the echo the font of letters typed into a command's argument, a user's command too. Anything not known gives `null`. All five are on by default.
- **Preloaded format.** A `%&fmt` line, `-fmt=` or `preload:` names a dumped preamble. SaTeX interprets that preamble instead (up to `\endofdump`). `pretex:` is code read before the first line (latexmk's `-usepretex`).

### Format and package caches

The interpreted kernel is cached after the first run (`satex cache`, `satex cache build`, `satex cache clear`, see the [command line page](cli.md)).

A package is cached per **read set**: the meanings, registers, hooks, options and catcodes it consulted, with the values seen. Its **effect** (bindings, hooks, facts, diagnostics) is replayed in any later run that agrees with the read set. Register allocations are renumbered on replay.

- **Rejected** when a file it read changed, a name now resolves to another file, or the state disagrees. `-v` says why. `satex query summary` shows `cached`, `stored`, `stale: …`.
- **Not cached**: loads under a conditional, or that ran out of budget or left a group open. `-v` names each one and why.
- **In a group** a load is cached apart for each group level. Its local assignments stay local there.
- **Nested loads** have their own entries, also from a file `\input` in between. The outer one resumes at its next line at rest.
- **Project files** (frozen or not) are cached like installed ones. The key holds their content, so an edit reads them again.
- **Lookaheads** that read a line ahead (`\@ifnextchar` after `\RequirePackage`, beamer's `\mode`) give it back to the file. That line then starts at rest too.
- **Steps** stay what reading would take: `--stats-json` gives `served_steps`, the part replayed, beside `steps`.
- **Size**: a text a segment grew or edited is stored as the change to the text it began with. A replay checks that text by digest first. A site defined again in one segment keeps one fact.
- **`satex cache build`** prepares the kernel and `cache.index.packages` (or named packages) for `cache.index.engines`, in parallel on `limits.threads`. It reports progress per package and only rebuilds stale ones (`--refresh` forces).
- **Background builder** (`cache.background: ask|yes|no`, default `ask`). The first run on a terminal asks once whether satex may prepare the kernels and the installed packages in the background. The editor asks the same once. The answer goes into the global config. On yes, a detached process at the lowest priority runs `satex cache build --background`: the kernel of each engine cached here, then `cache.index.common`, then the packages this machine's runs loaded, then the `cache.index.most_loaded` (200) installed packages that load most often. There is one builder per cache directory. It takes no build lock, so a run never waits on it. It ends `full` when the cache directory reaches `limits.cache_size`, and it never evicts another cache to make room. Once it is done, full or failed, it does not start again until a new satex build. Without `nice` in `/usr/bin` or `/bin` it runs at normal priority, which `satex cache` shows. Only a terminal run whose input and output are both terminals asks, and never `install`, `query`, `gui` or an interactive trace. `satex cache` shows its state, `satex cache stop` stops it until `satex cache build --background` resumes it. `SATEX_NO_SETUP` or `CI` set never asks nor starts it.
- **Pruning** keeps this build's kernels and the kernels and packages of the `cache.keep_versions` (4) other satex builds used last. Builds of satex that share a directory, as a shell's and an editor's, keep their caches beside each other. Then it trims to `limits.cache_size` (2 GiB), the least recently used first. Every use of a cache counts, also of a stored run or the trees' index. It runs after each store. `satex cache prune` does only that, and `--size 500MiB` trims further once.
- **Checking** is `satex cache verify`: it reads every cache of this build and removes the damaged ones. Each cache file ends in a digest of its name and bytes, so a run believes none that is damaged. It works as with an empty cache and stores the file again. `satex cache` shows the directory's size, its files and the bound.
- **Keys** hold content, never times or locations. A kernel or package cache names its files relative to their TeX tree and checks each by a digest of its bytes. So it serves a tree at another prefix, a restored archive, another checkout path and another user. The cache directory itself may move. Answers of `kpsewhich` and of the engines are kept per program (by digest) and per environment (`HOME`, `PATH`, `TEX*`, `KPSE*`).
- **Shipped kernels.** `satex cache fetch` downloads the kernel caches of this satex's release for the installed TeX Live, checks their SHA-256 and imports them ([CI page](ci.md#shipped-kernels)). Nothing is downloaded unless you run it.
- **On CI** restore the cache directory (`SATEX_CACHE`) before the run and save it after. A new satex version reads none of an older one's caches: `cache.keep_versions: 0` in the runner's own config drops them at the next prune.

Each further **round** of a build ([stage 9](how-satex-works.md#9-files-and-rounds)) resumes from the last saved state before the first file it reads that changed. An auxiliary file read in the preamble (scrlayer-notecolumn sums and opens its `.slnc` there) would send every round back into the preamble. So once the round is past that read, it compares its state with the last round's on the same line. Where they differ only in names and `\read` streams that a stretch of the last round after that line never read nor set, and every file that stretch read is unchanged, the round goes on from the last round's state at the stretch's end, with its own values of those names (`cache.rejoin`, on by default). The stretch then runs alike in both rounds. The round takes the longest such stretch: up to the first line that reads a name bound otherwise. In the body these are the labels the `.aux` changed, so a round runs only what reads them, and the end of the document, which checks every label. A load served from its cache counts as a read of what its key holds. The cost of comparing two states grows with their size. Where the last round's states ahead lie less than `cache.rejoin_steps` apart, the round compares none and runs on. The language server and `--watch` always compare. `-vv` says why a round did not go on so.

The language server also keeps the files a document's last build left (`.aux`, `.toc`, the `.bbl`), under `cache.document`. The next session's first build starts from them, as latexmk finds them beside the document, and runs until they stand. Files of an older text cost a run and change no finding.

A session can also keep its saved states: the playground's site build opens each example once in the browser's own engine, asks it to (`satex/keep`), and ships what it stored. The first visit then finds what a second one would. The text as shipped runs no step, not even an empty document's for the names to offer before the first run. An edit goes on from the last state before it. The files carry the same keys as any other cache, so another text, other settings or another build of SaTeX takes nothing wrong from them.

**Answers of trial calls** (what arguments a command takes, whether it needs math) are found by running it, which an editor would wait for. They are kept beside the caches with `cache.answers: true` (off by default), one file per engine and settings. Each is held with every name its runs read, a digest of what each name was bound to, and the files they looked for. A name a run sets before it reads it is not among them. A run takes an answer only where all of these are as they were, in whatever document, and asks anew otherwise. So a redefined `\caption`, another class or a changed package file finds no old answer, and no list of commands is needed.

A **document cache** keeps a run's whole analysis, one file per document and settings (`cache.document`, on by default). A run of the edited text replaces it. A query under other settings keeps its own. `satex cache show document` lists the documents with size and age. What a rule asks a package's own run (whether it defines an undefined command) is kept on the same terms, as the verdict alone. So is what a text symbol's character is. Both are kept beside an editor's unsaved texts too, as each file they read is compared as the editor has it.

- **Served** when the document's text and path, the settings of the analysis, the environment (`HOME`, `PATH`, `TEX*`, `KPSE*`), the installation's trees and every file the run read or looked for are unchanged. A tree is its `ls-R`, or without one the listing of every directory, compared by content once a time differs. What else the run asked counts too: a time and its zone, a variable Lua read, the names in a folder. The folder SaTeX was started in does not. Settings that only shape the report or place the caches (`verbose`, `cache.dir`, `limits.cache_size`) are no part of it. A checkout at another path runs the document again from the package caches, as a stored run names its files by their whole paths. Files the run wrote itself (`.aux`, `.toc`) are its output, not its input. A served run executes nothing: `served_steps` equals `steps`, and `satex query summary` shows `cached` for `document`.
- **Exact**: the stored run is served as the bytes it was stored as, so a later run's facts are the first run's, byte for byte. A run a budget stopped is stored once it built no cache. The next run would stop at the same place, so it is served, with the limit's note (`--set cache.document=false` runs again).
- **Comment edits stand**: a changed text is served too when every change lies inside one line behind a `%` that every read of the run took as a comment ([tex.web § 354](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7401)), in the main file or in a project file. Not when the edit touches a `%\satex@` directive or a magic comment, when a line is added or removed, when the file was read raw (`\read`, `\pdffilesize` digits), or when the engine is LuaTeX. The rules read the files as they are, so findings follow the new comment (a suppression, a `TODO`). `-v` says `only comments changed`.
- **A build goes on**: when `limits.seconds` leaves no time for the build's next run, the build keeps the files that run reads (`.aux`, `.toc`). The next `satex` process starts from that run and has the whole time for it.
- **Not used** by `satex trace`, or while another run's files stand in for the disk (`lint --fix`, the language server's unsaved buffers). `-v` says why a stored one was not served.
- Under `clock: now` a served run keeps the date of the run that stored it, with the assumption `clock-assumed`.

Prepare the caches for these packages and engines:

```yaml
cache:
  index:
    packages: [tikz, pgfplots, xcolor, hyperref, xparse, forest]  # what cache build prepares
    engines: [pdftex, luatex]   # empty: the engine in effect
    class: article              # the class the packages load after
    auto: true                  # every run stores what it reads
    most_loaded: 200            # installed packages the background builder adds
  background: ask               # ask | yes | no: prepare caches in the background
```

## Profiles

A profile is a partial config chosen by the input's kind. A `.sty` is read as its author sees it: `@` is a letter, no `\documentclass`, no document-only lints.

| Profile | Chosen for |
| --- | --- |
| `package` | `.sty`, or a file starting with `\ProvidesPackage` |
| `class` | `.cls` |
| `literate` | `.ins` |
| `test` | `.lvt`, `.pvt` (an l3build test) |
| `document` | `\documentclass` or `\begin{document}` anywhere in the code |
| `plain` | none of the above |

The first match in the table wins. A `.dtx` is read as written, as `latex` typesets its documentation, so its driver's `\documentclass` makes it a `document`. `satex lint` also checks each file docstrip makes of it (`load.product`), under that file's profile. Comments are no code: a note that names `\documentclass` makes no file a document. No profile stops the run from loading what the document loads: a main file taken for plain TeX that `\input`s a LaTeX document still loads its class and packages.

A file the run reaches is styled by its own kind as well: the style rules its kind's block turns off (`lint_off`, `lints.<rule>.enabled: false`) report nothing on its lines. A `.sty` a document loads gets no `comment-marker` or `primitive-tex-command` findings, as `satex lint -f` on the `.sty` gives none. What the file uses (`unused-package`) stays the run's to judge: the run knows the users a lone package lacks. `--profile NAME` or `profile:` in a `satex.yaml` forces one instead (`--profile` wins, and a `profile:` in a `--config` file is too late to count). The chosen profile's `profiles.NAME` block merges as layer 4 above: after the `satex.yaml` files, so it wins over their top-level keys, and before `--config` and `--set`. A kind without a block changes nothing. The built-in defaults already hold blocks for `package`, `class`, `literate` (the same as `package`), `test` and `plain`, and an empty one for `document`. Copy them from the commented [`satex.yaml`](../../satex.yaml) to change them.

```yaml
profile: package            # forces one. --profile wins
profiles:
  package:
    at_letter: true
    lints: {unused-definition: {report_public: false}}
    lint_off: [unused-label, microtype-available, build-engine-mismatch]
```

`project.frozen` (default `[]`): Globs of files satex still reads and analyzes, so their macros, counters and labels count, but reports only the errors that stop the build in and offers no fixes for, such as `["_config/**", "*.cls"]`. Each glob is relative to the `satex.yaml` that sets it, and `*` crosses directories.

`project.freeze_other_repositories` (default `true`): Whether the files of every git repository other than the main file's, such as a submodule or a nested clone, are frozen too. A file belongs to the repository of its nearest directory with a `.git` in it. Such code is someone else's, and the document only uses it.

`project.ignore_other_configs` (default `false`): Whether the `satex.yaml` files above this one and the global one are ignored, like `root = true` in `.editorconfig`. `--config` and `--set` still apply.

`project.root`: The root document, relative to the project directory: what a run starts from when none is named, over a `% !TeX root` line and every guess.

`project.depth` (default `8`): How many folder levels below the project directory are searched for documents, inputs and bibliographies. `satex query project` lists the folders left out.

A rule's own settings live under `lints.⟨name⟩`. [Lint rules](lints.md) lists the rules, and `lint_off` turns one off.

`lints.unused-definition.report_public` (default `true`): Whether the rule also reports a name that is not `private`. The package and class profiles turn it off, since such a name is the package's public interface, and the caller, not this run, is the one to use it.

`lints.unused-definition.private` (default `[@, __]`): Regexes on the name (no backslash) of what is private: an `@` ([source2e](https://ctan.org/pkg/source2e) `classes.dtx`), expl3's `__` ([interface3, "The naming scheme"](https://ctan.org/pkg/l3kernel): `\__module_function:n`, `\l__module_name_tl`). A public expl3 function (`\module_function:n`) is other packages' interface.

`lints.unused-definition.ignore` (default `[]`): Regexes on the name as written (`\\my@hook`). A match is never reported.

`lints.unused-definition.pgf_keys` (default `false`): Whether the rule also reports a pgf key nothing uses. Off by default, since the user sets keys.

`lints.wrong-dash.letters` (default `[1, 3]`): How many hyphens in a row belong between letters, as chktex's `HyphDash`. The first entry is what a fix writes.

`lints.wrong-dash.names` (default `[1, 2, 3]`): How many belong between two words that each start with a capital: a compound (`Baden-Baden`), or an en-dash for a route or a pair of names (`Berlin--Hamburg`).

`lints.wrong-dash.digits` (default `[2]`): How many belong between numbers, as chktex's `NumDash`. Hyphens inside an identifier such as an ISBN or a date (another hyphen, a letter or a `/` in the same word) are left alone.

`lints.wrong-dash.words` (default `[3, 2]`): How many belong between spaces, as chktex's `WordDash`. Two is Bringhurst's spaced en-dash.

`lints.wrong-dash.except` (default `[Birch--Swinnerton-Dyer]`): Whole spellings to leave alone, as chktex's `DashExcpt`.

`lints.user-pattern.patterns` (default `[]`): Literal strings reported wherever the document's own text has them, as chktex's `UserWarn`.

`lints.user-pattern.regexes` (default `[]`): Regular expressions reported the same way, as chktex's `UserWarnRegex`.

`lints.comment-marker.markers` (default `[TODO, FIXME, XXX, HACK]`): The markers in a comment worth a finding. This is satex's reading of chktex's warning 22, which prints every comment.

`lints.early.enabled` (default `true`): Whether `satex lint` and the editor show these findings before the run ends.

`lints.early.inputs` (default `[input, include, subfile]`): Commands, without the backslash, assumed to read the file their braced argument names.

`lints.early.verbatim` (default `[verbatim, verbatim*, Verbatim, lstlisting, minted, comment]`): Environments assumed to read their bodies verbatim.

`lints.early.inline_verbatim` (default `[verb, lstinline, mintinline]`): Commands assumed to read verbatim up to their delimiter, as `\verb` does.

`lints.early.labels` (default `[label]`): Commands assumed to define the label their argument names.

`lints.early.references` (default `[ref, eqref, pageref, autoref, nameref, cref, Cref, vref]`): Commands assumed to refer to the labels their argument lists.

`lints.early.citations` (default `[cite, citep, citet, parencite, textcite, autocite, footcite, nocite]`): Commands assumed to cite the bibliography keys their argument lists.

`lints.early.bibliographies` (default `[bibliography, addbibresource]`): Commands assumed to name the bibliography databases their argument lists.

`lints.early.packages` (default `[usepackage, RequirePackage]`): Commands assumed to load the packages their argument lists, options in brackets before it.

`lints.early.graphics` (default `[includegraphics, adjincludegraphics]`): Commands assumed to include the graphic file their argument names, as graphicx's.

`lints.early.graphic_extensions` (default `[pdf, png, jpg, jpeg, mps, eps]`): The extensions graphics tries for a name given without one, as `\Gin@extensions` lists them.

`lints.clones.enabled` (default `true`): Whether the rule looks for clones at all.

`lints.clones.min_tokens` (default `40`): Tokens a clone must share, its differing values not counted.

`lints.clones.min_lines` (default `1`): Source lines a clone must span.

`lints.clones.similarity` (default `0.85`): The share of matching tokens two near-identical blocks need. 1 finds only blocks that differ in their values.

`lints.clones.max_parameters` (default `9`): The most holes a macro the fix writes may take. TeX allows 9.

`lints.clones.max_value_share` (default `0.5`): The share of a clone its differing values may take, so paragraphs and lists of items are no clones.

`lints.clones.ignore` (default `[]`): Regexes on environment names whose bodies are never read for clones.

`lints.clones.scope` (default `both`): Where to look: `body`, `preamble` or `both`.

`lints.clones.min_occurrences` (default `2`): How many places a block must stand at.

`lints.clones.seed` (default `8`): Tokens of a window whose hash finds candidates: smaller finds shorter clones.

`lints.clones.partners` (default `32`): How many later places with the same window one place is compared with.

`lints.clones.min_saved` (default `20`): Characters a macro must save to be worth it: the shared text each further place drops, less `parameter-cost` per argument at every call.

`lints.clones.parameter_cost` (default `12`): Characters one argument costs at a call: its braces, its value's reading, the reader's lookup of what it means.

`texlive-compat` checks the document against the TeX Live releases `texlive` names, with the version database `satex cache tlver` keeps. `satex query compat` prints the whole table, one field per release. `min` and `max` give a range, `years` a list. `--texlive 2019..2026` on `lint` and `query` replaces all three.

`texlive.root`: The folder that holds one folder per release (`/usr/local/texlive`). With `year`, its `texmf-dist` and `texmf-local` are the trees, unless `texmf.roots` names some.

`texlive.year`: The release to run against. Without `root` it picks among the installed ones, else the one whose `tex` is on the path is used.

`texlive.min`: The oldest release to support, as `--texlive 2020..` on `lint` and `query`. Without it or `years` the rule is off.

`texlive.max`: The newest. Without it, or with `latest`, the newest the version database has.

`texlive.years` (default `[]`): Exactly these releases instead of `min`..`max`.

`texlive.private` (default `false`): Check internal names too (`\@…`, `\__…`).

`texlive.clash_files` (default `3`): How many other definers a `texlive-name-clash` finding names, most loaded first.

## Packages as shipped

`satex lint PKG` (or `-f PKG` with any command) takes a package as CTAN or GitHub ships it: a folder, a `.zip`, a `.tar` (plain, `.gz`, `.xz` or `.bz2`) or a single `.dtx`, `.ins`, `.sty` or `.cls`. The kind comes from the first bytes, not the name. An archive is unpacked once, into a folder named by its SHA-256 under the cache folder, and later runs reuse it. An entry with an absolute path, a `..` or a drive refuses the whole archive, and links are never made.

A package is analyzed as itself. `lint` checks each documented source (with each file docstrip makes of it and its documentation), each `.sty` or `.cls` no batch file writes, and each document in it. Any other command, such as `satex query compat -f pkg.tar.gz` (a query takes the input by `-f` only), takes the first of them. The `.ins` files run in the engine (`load.unpack`), so a package with no `.sty` yet has the one docstrip writes, and its folders stand on the search path ahead of the distribution: `\usepackage{pkg}` loads this version. What the run cannot decide of a generated file stays unknown.

`archive:` bounds what unpacks: `max_size` (all files together, which also stops a compression bomb), `max_files` and `max_file`.

## Search paths

`TEXINPUTS` and `BIBINPUTS` (plus `BSTINPUTS`, `TFMFONTS`, `ENCFONTS`, passed on to `kpsewhich`) come from, first wins: the environment, the `latexmkrc` (`ensure_path`, `$ENV{…}`), the Makefile (`export`, inline), then `paths.*` in `satex.yaml`. kpathsea syntax applies (`:`, `//`, an empty component for the default). Relative entries resolve against the build's directory. `satex --version` shows each value and its source.

**Output directory.** With `$aux_dir`/`$out_dir`, `-outdir=` or `paths.output_directory`, relative names open there first (web2c `open_input`), so `build/main.aux` is read, not a stale copy.

## The clock

`clock` sets `\year`, `\month`, `\day`, `\time` and `\pdfcreationdate` ([tex.web § 241](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L5240)).

| Value | Meaning |
| --- | --- |
| `now` (default) | the analysis time, reported once as `clock-assumed` |
| `2026-09-29`, `2026-09-29T14:30+02:00` | a pinned date |
| `unknown` | every digit unknown: date-dependent code is analyzed for every outcome |

A package reads the same clock as the document, as in a TeX job. A package cache is a function of what its load found, the clock and the job name among it:

- A value the load only stores is filled in where the cache is served. `\count@=\time`, arithmetic on it (`\advance`, `\multiply`, `\divide`), and `\the` of it, `\jobname` or `\pdfcreationdate` inside an `\edef` are stored as what they compute.
- A test on such a value (`\ifnum`) is stored with its outcome. The cache is served where the test has the same outcome, for example pgfmath's random seed, which differs only at midnight.
- Anything else that looks at the value keys that part of the load on the exact value. It is read again where the value differs.

One cache file serves every date and every job name. Document caches are kept per setting.

## Where paths join

Undecided tests part the run into paths ([Domains](domains.md)). They join where they stand alike, and at the points `analysis.join_paths_at` names.

```yaml
analysis:
  join_paths_at:
    - command: \document
    - hook: begindocument
```

`analysis.join_paths_at` (default `[{command: \document}]`): Places where all paths still apart are merged into one. A `command` matches by meaning, so `\document` merges at `\begin{document}` however the run gets there. A `hook` is an lthooks name. Values the paths disagree on are merged, no path is dropped, and each merge is reported once as `paths-joined-at`.

`analysis.assume_compiles` (default `true`): Assumes the document compiles. A path where a package or the kernel raises a certain TeX error cannot be a real run, so it is dropped. Errors in your own text are always kept and reported. Each drop is reported once as an `assumption`, the last path is never dropped, and `false` keeps every path.

`analysis.assume_packages_close_groups` (default `true`): Assumes a package closes every group it opens, so paths that differ only in open groups merge. `false` keeps them apart.

`analysis.assume_environment` (default `true`): Assumes the build sees this machine's environment variables, as Lua's `os.getenv` reads them. `false` makes every variable unknown.

`analysis.assume_forced_page_breaks` (default `true`): Assumes pages break only where something forces it (`\clearpage`, `\newpage`, `\end`). `false` also follows a page break wherever the page may have filled, one path each way. A page past `\vsize` stands for several of TeX's: a `\vsplit` in its output routine leaves nothing over. The glue on a page stretches and shrinks by no less than nothing and no more than `\vsize`.

`analysis.assume_page_one_arm` (default `true`): A choice undecided while a page is made takes one arm ([`crate::analysis::machine::Machine`]'s `page_arm`).

`analysis.assume_positions` (default `true`): Assumes every position `\pdfsavepos` saves is the page's middle: marks compare as one point, so a test of two positions (same line?) takes one arm, and room computed against the page's size is on the page. Reported as `position-assumed`. `false` reads each position as any number.

`analysis.assume_package_random` (default `true`): Assumes a random number a package draws while it loads (`\pdfuniformdeviate`, expl3's `\int_rand:n`) is the middle of its range: such a number is an id, as tagpdf's namespace. Reported as `random-assumed`. `false` reads it as any number of the range, as one the document draws always is.

`analysis.assume_messages_output_only` (default `true`): Assumes formatting a message for the terminal or log (expl3's `\iow_wrap:nnnN`) changes nothing but the text it writes. A message over unknown text then writes unknown text, on one path, reported as an `assumption`. `false` wraps it for real, a path per way it may wrap.

`analysis.assume_unknown_char_catcode` (default `true`): Assumes a `\catcode` through a character satex could not pin down (a summarized loop's counter) never names a structural character, one of category neither letter nor other (`\ { } % $ & # ^ _`, space, end of line, active). Reported as `unknown-char-catcode`. `false` lets it reach them: the reader splits a path per category.

`analysis.assume_call_learned_effect` (default `true`): Assumes a call whose run keeps forking on unknown values leaves what runs of its definition on other values left, each value widened to its type, and raises nothing. Reported as `call-learned-effect`. `false` walks every such call.

`analysis.assume_variable_kind_shape` (default `true`): Assumes a widened expl3 variable (`\l_x_fp`) holds a value of its kind: the ends its kind's constants share stay around typed text. Reported as `variable-kind-shape`. `false` widens it to any text.

`analysis.file_size_digits` (default `true`): `\pdffilesize` of a file of the project knows how many digits the size has (`\file_if_exist:nTF` then takes one path). `false`: only that it is not empty. An edit that changes the number of digits is read again from where the file was looked for.

## Stubs

Stubs stand in for a macro SaTeX cannot yet run. Each use is an `assumption`.

```yaml
stubs:
  \includegraphics: { args: "som", result: box }
  \xinttheexpr: { until: \relax, result: { text: number } }
```

`args`: `s` star, `o` optional, `m` mandatory, or `until` a delimiter. `result` is an element of the [unknown-text lattice](domains.md#unknown-text): `nothing`, `number` / `{ number: [lo, hi] }`, `dimen`, `text` / `{ text: digits | number | dimension | cs-free | any }`, `box` / `{ box: { width, height, depth } }`. `sets` names what it assigns (`sets: { \pgfmathresult: number }`). A document that redefines the name gets its own definition.

## Configurable limits for the analysis

| Key | Default | Effect |
| --- | --- | --- |
| `limits.memory` | `8GiB` | stops the run with `budget-exhausted` (`--max-memory`), library users get no limit |
| `limits.stack` | `256MiB` | the stack of a run, whatever the thread or `ulimit -s`. `limits.nesting` cuts deep expansion first, so results do not depend on it. Only touched pages cost memory |
| `limits.checkpoint_memory` | `1GiB` | what the saved states for later rounds and edits may hold together besides the run's own memory, past it every other one goes. Results stay the same, those runs resume further back |
| `limits.checkpoint_disk` | `4GiB` | what the saved states kept on disk may take together, so a run from the command line resumes after an edit as one in the editor does. The least recently used document's go first |
| `limits.checkpoint_disk_steps` | `2097152` | saved states are kept on disk for runs of at least this many steps, those served from caches counted. Writing and reading them takes longer than a shorter run. `0` keeps those of every run |
| `limits.checkpoint_steps` | `2097152` | steps between two saved states at first. Past `limits.checkpoints` of them every other one goes and the spacing doubles |
| `limits.checkpoints` | `64` | saved states a run keeps for later rounds and edits, besides the ones around the last edit and where the document begins |
| `limits.checkpoint_body_share` | `8` | in the body a state is also saved between top-level lines after `limits.checkpoint_steps` divided by this |
| `limits.checkpoints_after_edit` | `2` | states kept on the first lines past an edit and past the next pages shipped, where the next edit's run may meet this one |
| `limits.checkpoint_meet_steps` | `4194304` | after an edit far from every saved state the old text is run again to save states around it, at most this many steps past the edit. `0` never does |
| `limits.seconds` | `600` | stops the run, lints after it share the same budget. Building a shared cache (class, package) is not counted for as long as the limit itself, the kernel's build never |
| `limits.degrade_at_percent` | `100` (off) | past that share of `limits.steps`, halves the time-only limits, reported as `precision-degraded` |
| `limits.threads` | `0` (each kind of work picks: 4 for file scans, 8 for reading caches, every core for `satex cache build`) | all parallel work around the interpreter, which is one thread |
| `limits.build_runs` | `5` | rounds of the build until its auxiliary files (`.aux`, `.toc`, …) stop changing. Past them the build stops and reports `build_runs`. `1` runs once and reads no file an earlier round wrote ([stage 9](how-satex-works.md#9-files-and-rounds)) |
| `limits.build_widen_after` | `3` | the round after which a file whose lines changed in two rounds in a row is read as the join of both texts |
| `limits.widen_after` | `3` | passes of a loop followed exactly before values that still change become ranges ([stage 7](how-satex-works.md#7-loops-and-recursion)) |

`--max-steps`, `--max-memory` and `--threads` set the first, second and last for one run. Steps are counted alike on every machine, so results never depend on speed. Seconds and memory only stop a run. The installation's answers (`kpsewhich --expand-var`, engine version) are cached against the program's path and timestamp.
