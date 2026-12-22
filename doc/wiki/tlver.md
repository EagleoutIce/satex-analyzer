<!-- generated from doc/src/wiki/tlver.md.in by satex-doc; do not edit -->

# The TeX Live version database

A document that runs on this machine's TeX Live may fail on an older or newer one. `\NewDocumentCommand` is in the kernel only since 2020. A package option may be new, or a package may be gone.
SaTeX answers this for many TeX Live releases at once, without a TeX run per release. It asks a database built offline from real TeX Live trees.
Two lint rules ask it. `texlive-compat` checks what a document or package uses. `texlive-name-clash` names, for a package or class analyzed alone, the other files that define the same names.

## What it holds

Per release (one TeX Live year), the database knows:

| Fact | Source |
|---|---|
| every TeX input file below `texmf-dist/tex`, its TeX Live package and its content digest | the tree, `tlpkg/texlive.tlpdb` |
| each file's identification: date and version of `\ProvidesPackage` and relatives | the file's first lines |
| the kernel's date and patch level | `\fmtversion` in `latex.ltx` |
| the control sequences each file defines, with their kind (macro, register, expl3 function, ...) | a SaTeX run of the file on that tree |
| a package's options declared with `\DeclareOption` | the `\ds@option` names that run defines |

Nothing is typed by hand. Every name comes from running the real kernel and package code of that release, the same way a document's analysis runs it.

## Three answers, never a guess

Each fact holds two sets of releases: those where it was seen (`present`) and those whose extraction settled it (`known`).
A release in `known` but not in `present` is a definite "no". A release outside `known` is "unknown".

A release settles a name of a file when:

- the file is missing from the release, so the name is not provided by it, or
- SaTeX ran the file on that release and the run reached the document's end with the whole kernel read.

A run that stopped early, timed out or crashed settles nothing: its names count as present, everything else stays unknown.
An option is "no" only where its package is missing. A package that is present may take any option as a key or through `\DeclareOption*`.

## How it is built

Extraction runs once per release, offline:

1. Refuse a tree without `texmf-dist/fonts/tfm`: the kernel's expl3 keeps integer arrays in `\fontdimen`s of `cmr10`, and the 2022 to 2024 kernels end early without the metrics. Walk `texmf-dist/tex`, digest every `.sty .cls .def .clo .cfg .tex .ltx .fd`, read identification lines, and attribute files to packages through the TeX Live database.
2. Run the kernel (`\documentclass{article}`) and then each `.sty` and `.cls` alone (`\usepackage{p}` in an article), each in a child process with a time limit. Every definition is attributed to the file its defining code stands in, so one run also covers the files the package loads.
   The kernel's cache keeps no definition sites. In the kernel's own run, a name with no site of its own is the format's, `tex/latex/base/latex.ltx`, which stands for the whole kernel with the expl3 code it loads. In a package's run such names are left out, never given to the package.
3. Store what each file defined, keyed by the file's digest and the kernel's date. The same bytes under another kernel run again: a file may define other names after `\IfFormatAtLeast`.

`build` joins all releases into one file. For each name and providing file it keeps one bit per release (up to 64 releases), so one lookup answers every release. Names sit in hash buckets of about 256, each compressed on its own: a lookup decodes one bucket and takes well under a millisecond.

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

`satex cache tlver fetch` downloads `tlver-base.tlp` from the release `tlver-1` (the extractor's identity), checks it against the SHA-256 in `tlver-base.tlp.sha256` beside it, or the one given with `--sha256`, and rebuilds `db.tlv`. `--url` takes another URL or a local file.
A database written by another extractor is refused as stale, never read.

The workflow `.github/workflows/tlver.yml` builds the pack. It runs on a schedule and by hand. Per TeX Live image it copies the tree out of the image, extracts it, and uploads the release's layer. A last job joins the layers, writes the pack and its checksum, and uploads them as a workflow artifact. Publishing them as a release asset is a manual step.

## Commands

| Command | Does |
|---|---|
| `satex cache tlver extract ROOT [--only P] [--files-only] [--jobs N] [--timeout S]` | extract one installation (the folder holding `texmf-dist` and `tlpkg`) and rebuild |
| `satex cache tlver build [--force]` | join the layers into `db.tlv` |
| `satex cache tlver pack OUT` | write both layers as one pack |
| `satex cache tlver fetch [--url U] [--sha256 H]` | download and check the base pack, then rebuild |
| `satex cache tlver report` | the releases, their kernels and file counts |
| `satex query tlver NAME...` | each release's answer for control sequences and files: `ok`, `no`, `?` (unknown) |
