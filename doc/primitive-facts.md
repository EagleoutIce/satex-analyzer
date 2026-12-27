# Primitive facts: what the engines register, measured

The tables in `doc/primitive-facts/` say which primitives each engine has, of what kind they are and where they start.
They were measured on real engines, not read off a manual. `tests/it/primitives.rs` holds satex's own table (`crates/tex/src/engine/engines`, `crates/tex/src/engine/builtins`) to them.

## Method

Engines (TeX Live 2023, Debian): `TeX 3.141592653 (TeX Live 2023/Debian)`, `pdfTeX 3.141592653-2.6-1.40.25 (TeX Live 2023/Debian)`, `XeTeX 3.141592653-2.6-0.999995 (TeX Live 2023/Debian)`, `This is LuaTeX, Version 1.17.0 (TeX Live 2023/Debian)`.

1. **Candidate names**: every `[A-Za-z]+` string in the four engine binaries (`strings`), every name satex registered then, and every name `tex.primitives()` lists in LuaTeX (15.9k names). A first pass (`\ifx\name\undefined`) in `-ini` mode keeps the ones the engine defines: in iniTeX every defined control sequence is a primitive. The three non-letter primitives (`\ `, `\/`, `\-`) exist in every engine and are not probed.
2. **Per-name probe** (one engine process per name, so a primitive that derails the input cannot hide its neighbours): `\meaning` (a primitive prints as `\name`; a different print name marks an alias, `\XeTeXdelcode` → `\Udelcode`), expandability (`\expandafter\ifx\noexpand\n\n` is false exactly for expandable commands) and `\showthe\name 0 ` for the non-expandable ones, whose reply (`0`, `0.0pt`, `0pt plus 1fil`, a token list) gives the value class and the iniTeX initial value. Names that are not internal quantities answer "You can't use … after \the" and have no value.
3. **Command code** (`command` column): LuaTeX only, from `token.create(name).cmdname` after `tex.enableprimitives('', tex.extraprimitives())` (these are LuaTeX's own `cmdname`s, e.g. `assign_int`, `if_test`; they follow tex.web's command codes). The other engines do not expose command codes to the document; their column is filled from LuaTeX where the same name exists there and is blank for engine-specific names (`pdf*`, `XeTeX*`).
4. **LaTeX values**: the same probe in the body of a document (`\documentclass{article}\begin{document}`, no packages) on formats built from TeX Live's own `pdflatex.ini`, `xelatex.ini`, `lualatex.ini`. There is no LaTeX format for Knuth's `tex`, so its LaTeX columns are empty. `meaning_latex` shows where LaTeX replaced a primitive (`\everypar` is `\toks12`, `\par` is a macro).

Engines probed (`doc/primitive-facts/<engine>.tsv`):

| file | how it was run | the satex engine held to it |
|---|---|---|
| `tex.tsv` | `tex -ini` (Knuth TeX 3.14159265) | `tex` |
| `pdftex.tsv` | `pdftex -ini` (compatibility mode, no eTeX) | none (informative) |
| `etex.tsv` | `pdftex -ini -etex` (what `pdflatex` runs) | `pdftex` |
| `xetex.tsv` | `xetex -ini -etex` | `xetex` |
| `luatex.tsv` | `luatex -ini`, extra primitives enabled | `luatex` |

TSV columns: `name`, `command` (LuaTeX cmdname, see above), `value_class` (`int`, `dimen`, `glue`, `muglue`, `toks`, `toks/other`, `expandable`, `nonvalue`, `crash`), `expandable`, `meaning_ini`, `initial_ini` (value in iniTeX; dimens in sp, glue as the engine prints it), `meaning_latex`, `initial_latex` (empty when not measured or not a value).

## Primitive counts

| engine | primitives (letters only) |
|---|---:|
| tex | 322 |
| etex | 545 |
| xetex | 498 |
| luatex | 721 |
| pdftex (compat, no eTeX) | 476 |

The three non-letter primitives (`\ `, `\/`, `\-`) exist in every engine.

## Under the LaTeX format

Primitives whose meaning is not the primitive any more in the pdfLaTeX/XeLaTeX/LuaLaTeX body (`meaning_latex` column):

- **etex**: `\end` → `macro:->\romannumeral \ifx \protect \@typeset@prot`, `\eqno` → `\protected macro:->\@kernel@eqno \aftergroup \igno`, `\everydisplay` → `\toks14`, `\everymath` → `\toks13`, `\everypar` → `\toks12`, `\input` → `macro:->\@ifnextchar \bgroup \@iinput \@@input`, `\leqno` → `\protected macro:->\@kernel@leqno \aftergroup \ign`, `\par` → `\protected\long macro:->\scan_stop: \mode_if_horiz`, `\shipout` → `\protected\long macro:->\tl_set:Nx \l__shipout_gro`, `\underline` → `macro:->\protect \underline`
- **xetex**: `\end` → `macro:->\romannumeral \ifx \protect \@typeset@prot`, `\eqno` → `\protected macro:->\@kernel@eqno \aftergroup \igno`, `\everydisplay` → `\toks14`, `\everymath` → `\toks13`, `\everypar` → `\toks12`, `\input` → `macro:->\@ifnextchar \bgroup \@iinput \@@input`, `\leqno` → `\protected macro:->\@kernel@leqno \aftergroup \ign`, `\par` → `\protected\long macro:->\scan_stop: \mode_if_horiz`, `\shipout` → `\protected\long macro:->\tl_set:Nx \l__shipout_gro`, `\underline` → `macro:->\protect \underline`
- **luatex**: `\end` → `macro:->\romannumeral \ifx \protect \@typeset@prot`, `\eqno` → `\protected macro:->\@kernel@eqno \aftergroup \igno`, `\everydisplay` → `\toks14`, `\everymath` → `\toks13`, `\everypar` → `\toks12`, `\input` → `macro:->\@ifnextchar \bgroup \@iinput \@@input`, `\leqno` → `\protected macro:->\@kernel@leqno \aftergroup \ign`, `\par` → `\protected\long macro:->\scan_stop: \mode_if_horiz`, `\shipout` → `\protected\long macro:->\tl_set:Nx \l__shipout_gro`, `\tracingfonts` → `macro:->\@font@warning {Command \noexpand \tracing`, `\underline` → `macro:->\protect \underline`

Initial values that LaTeX changes are in the `initial_ini` vs `initial_latex` columns (e.g. `\tolerance` 10000 → 200, `\hsize` 0 → 345pt, `\baselineskip` 0 → 12pt).

## Notes on the measurements

- **LuaTeX math spacing**: `\Umath…spacing` (64 names) crash LuaTeX 1.17 on `\showthe` in iniTeX; they are reported as `value_class=crash` and carry no value. The command code (`set_math_param`) comes from `tex.primitives()` and is reliable.
- **List- and page-owned quantities** (`\prevdepth`, `\spacefactor`, `\prevgraf`, `\deadcycles`, the page dimens, `\insertpenalties`) answer "Improper …"/no value from the probe's vertical-mode context, so their `value_class` is `nonvalue`; satex models them through `builtins::owned`.
- **Aliases**: XeTeX's `\XeTeX…math…` names print as `\U…`.
- **Date-dependent**: `\year`, `\month`, `\day`, `\time` in the TSV hold the date of this run.

## Reproducing

Candidate names: `strings` of the four binaries, the satex names and `tex.primitives()`. Defined-name filter: `\ifx\name\undefined` in `-ini`. Probe per name: `\def\sh{\showthe\name 0 \relax}`, `\expandafter\ifx\noexpand\name\name` (expandability), `\meaning`, one process per name; LaTeX columns use `-fmt=` on `pdflatex.ini`/`xelatex.ini`/`lualatex.ini` formats built with `-ini -etex`, then `\documentclass{article}\begin{document}`.

## How satex's tables follow these facts

`tests/it/primitives.rs` reads the TSV files: every engine registers the measured names (`every_engine_registers_the_measured_primitives`), parameters have the measured value class (`parameter_kinds_match_the_measured_value_classes`) and start at the measured iniTeX value (`parameters_start_where_the_measured_engines_start_them`). What satex deliberately keeps apart from the TeX Live 2023 measurement:

- **Newer than TeX Live 2023** (satex targets current engines, the whole list is `newer_than_the_facts` in that file): `\ignoreprimitiveerror` (pdfTeX, XeTeX, LuaTeX) and `\pdfptexuseunderscore` (pdfTeX), new in TeX Live 2025; LuaTeX's `\mathemptydisplaymode`, new in TeX Live 2025; LuaTeX's `\mathdefaultsmode`, writable and 0 in LuaTeX 1.17, a fixed 1 in the newer LuaTeX `builtins::limit` was measured on.
- **Effects of the probe**: `\setlanguage` outside LuaTeX ("You can't use `\setlanguage' after \the". Its `assign_int` is LuaTeX's.), `\spacefactor` (owned by the current list), `\catcodetable` (a Lua op in satex that reads back as the table in force, initially 0).
- **Set by the run, not by iniTeX**: `\pdfoutput` and `\outputmode` come from the output plugin.
- **Alias**: `\pdfoptionpdfminorversion` is `\pdfminorversion` under a second name; satex leaves it unmodeled rather than keep a second value.
