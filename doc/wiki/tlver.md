<!-- generated from doc/src/wiki/tlver.md.in by satex-doc; do not edit -->

# The TeX Live version database

A document that runs on this machine's TeX Live may fail on an older or newer one. `\NewDocumentCommand` is in the kernel only since 2020. A package option may be new, or a package may be gone.
SaTeX answers this for many TeX Live releases at once, without a TeX run per release. It asks a database built offline from real TeX Live trees.
Two lint rules ask it. `texlive-compat` checks what a document or package uses. `texlive-name-clash` names, for a package or class analyzed alone, the other files that define the same names.

The site's [TeX Live page](https://eagleoutice.github.io/satex-analyzer/texlive/) lists every release and every package with its versions and documentation.

## What it holds

Per release (one TeX Live year), the database knows:

| Fact | Source |
|---|---|
| every file below `texmf-dist/tex`, `bibtex` and `makeindex`, whatever its ending: its TeX Live package and its content digest | the tree, `tlpkg/texlive.tlpdb` |
| each file's identification: date and version of `\ProvidesPackage` and relatives | the file's first lines |
| the kernel's date and patch level | `\fmtversion` in `latex.ltx` |
| the control sequences each file defines, with their kind (macro, register, expl3 function, …) and how it wrote them | a SaTeX run of the file on that tree |
| a package's options declared with `\DeclareOption` | the `\ds@option` definitions of that run, kept although `\ProcessOptions` relaxes them |
| the files each file loads | the loads of that run |
| the names each file reads without defining them first | the footprint of that run (a section the extractor fills once runs record reads) |
| how many runs settled, stopped early or failed, and which files were never run | the runs |
| the names a file's macros define when they run (`\draw` at the start of `tikzpicture`) | the `\def` and `\let` in those macros' texts |
| the releases a package declares for a rollback (`\usepackage{array}[=v2.4]`) | its `\DeclareRelease` lines |
| the primitives of `pdftex`, `xetex` and `luatex` | an INITEX run of that release's own binary |
| what a package's library or option files define (`tcbtheorems.code.tex`, `blx-mcite.def`) | a run that loads the package named like its TeX Live package, then reads the file |

Nothing is typed by hand. Every name comes from running the real kernel and package code of that release, the same way a document's analysis runs it.
SaTeX's own names never count as a file's. A register allocated by number is kept under such a name, and stored as one it would make every two packages that allocate registers share names.

## Three answers, never a guess

Each fact holds two sets of releases: those where it was seen (`present`) and those whose extraction settled it (`known`).
A release in `known` but not in `present` is a definite "no". A release outside `known` is "unknown".

A release settles a name of a file when:

- the release does not ship the file there, and every file of that name it does ship was settled (TeX finds a file by its name, and releases move files), or
- SaTeX ran the file on that release and the run reached the document's end with the whole kernel read.

A run that stopped early, timed out or crashed settles nothing: its names count as present, everything else stays unknown.
A name a macro defines when it runs is never settled absent: the run did not call the macro.
An option is "no" only where its package is missing. A package that is present may take any option as a key or through `\DeclareOption*`.

A key the document gives is the macro its family stores it in: `\includegraphics[alt=…]` asks for `\KV@Gin@alt`.
A key the run lacks is named as its family stores the other keys, so a release that had it answers (fancyvrb's `file_ext`). A name no release defines gives no row.
A load option no file declares is a key of the package's option families (biblatex's `pluralothers`).
A value is the macro the key's code builds from it, such as `\pgfk@/pgfplots/compat/general/1.18/.@cmd` for `compat=1.18`.
It is "no" only where that code tests for the macro.
Options explain an absence only through the files they load: a name the optionless run of a file the document gives options saw that file define is "no" where it is missing.

## How it is built

Extraction runs once per release, offline:

1. Refuse a tree without `texmf-dist/fonts/tfm`: the kernel's expl3 keeps integer arrays in `\fontdimen`s of `cmr10`, and the 2022 to 2024 kernels end early without the metrics. Walk `texmf-dist/tex`, `bibtex` and `makeindex`, digest every file, read identification lines, and attribute files to packages through the TeX Live database.
2. Run the kernel (`\documentclass{article}`) and then each `.sty` and `.cls` alone (`\usepackage{p}` in an article), each in a child process with a time limit. Every definition is attributed to the file its defining code stands in, so one run also covers the files the package loads.
   A package also provides every name its run defines in the files it loads, as that release splits them: `babel.sty` gives what `babel.def` defines.
   Plain TeX runs as its own probe (`\bye`), so a plain document's names come from `plain.tex`, never from `latex.ltx`.
   Any other TeX file of a TeX Live package that no run read (a library, an option's or a language's file) runs after the package named like the TeX Live package: `\usepackage{tcolorbox}` and then `\input{tcbtheorems.code.tex}`.
   The kernel's cache keeps no definition sites. In the kernel's own run, a name with no site of its own is the format's, `tex/latex/base/latex.ltx`, which stands for the whole kernel with the expl3 code it loads. In a package's run such names are left out, never given to the package.
3. Ask each engine binary of the tree (`bin/*/pdftex`, `xetex`, `luatex`) in INITEX which primitives of SaTeX's catalog it has. A tree copied without its binaries says nothing about primitives.
4. Store what each file defined, keyed by the file's digest and the kernel's date. The same bytes under another kernel run again: a file may define other names after `\IfFormatAtLeast`.

`build` joins all releases into one file. For each name and providing file it keeps one bit per release (up to 64 releases), so one lookup answers every release. Files are stored once and rows point at them by number.

The file has a header and three sections. Each section keeps its keys in hash buckets of about 256, each compressed on its own, so a lookup decodes one bucket and takes well under a millisecond.

| Section | Key | Row |
|---|---|---|
| `names` | control sequence | providing file, kind, a flag byte, releases present and settled |
| `reads` | control sequence | reading file, the parts it read, releases |
| `loads` | the loading file's name (`hyperref.sty`) | loaded file, releases |

The flag byte says how the file wrote the name: blind (`\def`), after testing whether it is defined (`\newcommand`), after reading its meaning (a patch), and on every path. Zero means not recorded. Rows of one file that differ in flags stay apart.
The header holds the releases, the files, the packages with their identification lines, and per release the counts of runs that settled, stopped early or failed.
The format is named by its extractor, `tlver-5`. A database, layer or pack of another extractor is refused as stale, before the rest of it is decoded.

A sanity gate leaves out a release with under half the files of the release before. Such a release comes from a broken or partial tree and would otherwise claim that every missing file was removed. Its answers stay unknown, and `build --force` takes it. A release whose runs did not settle needs no gate: an unsettled run claims no absence.

## Layers and where it lives

The database lives in the cache directory, `<cache>/tlver/`:

| Path | What |
|---|---|
| `base/*.tlp` | the base pack, fetched |
| `local/*.shard`, `local/blobs.tlb` | releases and runs extracted on this machine |
| `db.tlv` | the joined database the lint rule reads |

A local shard of a release replaces the base's. Runs already in either layer for the same bytes and kernel are not repeated.

### On demand

`satex cache tlver extract /usr/local/texlive/2026 --only tikz --only siunitx` runs just those packages, with the files and dates of the whole release. Facts that were never computed stay unknown, so a database grows by use without ever claiming an absence it did not check.

A program asks for this with `tlver::extract::on_demand(cache, root, packages)`. An installation is named by its path and the time of its `tlpkg/texlive.tlpdb`, so a `tlmgr update` makes a new snapshot, and a release already walked is not walked again.

### The base pack from GitHub

`satex cache tlver fetch` downloads `tlver-base.tlp` from the release `tlver-5` (the extractor's identity), checks it against the SHA-256 in `tlver-base.tlp.sha256` beside it, or the one given with `--sha256`, and rebuilds `db.tlv`. `--url` takes another `https://` URL, then only with `--sha256`, or a local file.
A database written by another extractor is refused as stale, never read.

The workflow `.github/workflows/tlver.yml` builds the pack and publishes it on that release. It runs after each satex release, monthly and by hand.
It does only what changed:

- A past TeX Live release is downloaded and extracted once, never again. The current one is downloaded only when its image changed.
- Every package and class of a release runs once. A file whose bytes ran before under the same kernel does not run again, even when that run was partial. The published pack supplies those runs.
- A release too long for one job publishes what it has and goes on in the next run.
- The pack holds one entry per release and only the runs these need. The same facts give the same bytes, and those are not uploaded again.

A release whose extraction failed keeps its published facts and is tried again in the next run. A new extractor (`tlver-6`) starts its own release from nothing, so older versions of satex keep the database they can read.

## What a package is asked

`texlive-compat` asks what the run used. A package's commands run only when a document calls them, so for a package or class the rule also asks the names the file's text spells that no run executed. It reports such a name only where one release has it and another lacks it.

## In the playground

The site build cuts the database to the files the playground holds and ships it as one extra download, fetched when a package or class is opened (or a release is set). The first download does not grow. The builder's cache supplies the layers (`SATEX_TLVER` names another directory), else `satex cache tlver fetch` does. The playground checks packages and classes from the oldest release in that data, and the choice above the findings changes it. A build without any data says that nothing was checked.

## Looking inside

`satex cache tlver report` lists the releases with their kernel, file count and how many runs settled. `--files` adds each file that ran only in part, with the reason.
`satex query tlver tikz.sty '\NewDocumentCommand'` prints one row per name and one field per release. `--format json` gives the same for scripts.
`satex cache tlver query --loads hyperref.sty` lists what a file loads per release, and `--readers` which files read a name.
`SATEX_CACHE=DIR` before any of them reads the database under `DIR/tlver`, for example a pack fetched there to compare.

## Commands

| Command | Does |
|---|---|
| `satex cache tlver extract ROOT [--only P] [--files-only] [--unseen] [--jobs N] [--timeout S]` | extract one installation (the folder holding `texmf-dist` and `tlpkg`) and rebuild |
| `satex cache tlver build [--force]` | join the layers into `db.tlv` |
| `satex cache tlver build --files LIST --out FILE` | the database cut to the files LIST names (base names), written to FILE |
| `satex cache tlver pack OUT` | write both layers as one pack |
| `satex cache tlver fetch [--url U] [--sha256 H]` | download and check the base pack, then rebuild |
| `satex cache tlver report [--files]` | the releases, their kernels, file counts, and runs settled, partial and failed. `--files` names the files only partly extracted |
| `satex query tlver NAME...` | each release's answer for control sequences and files: `ok`, `no`, `?` (unknown) |
| `satex cache tlver query --readers NAME...` | the files that read each name without defining it |
| `satex cache tlver query --loads FILE...` | the files each file loads |
