---
name: satex
description: Check, explain and repair TeX and LaTeX documents, packages and classes with the `satex` command. Use for LaTeX errors and warnings, undefined or misbehaving macros, wrong references or citations, a document that fails on another TeX Live release, cutting a document down to a small example, and before and after editing .tex, .sty, .cls, .dtx or .bib files.
license: MIT
compatibility: Needs the satex binary (cargo install satex-analyzer, or a release archive). Reads packages from an installed TeX distribution.
---

# SaTeX

`satex` runs the macros of a document as TeX does, without typesetting it. Its answers hold for this document with these packages, so ask it instead of guessing what a macro means.

Every command takes the root document with `-f main.tex`, not the chapter you edit. Results go to stdout, progress to stderr. `--format json` prints records for a program. The first run reads the LaTeX kernel and takes up to a minute, later ones take seconds.

## Find and repair problems

1. `satex lint -f main.tex --format compact` prints one finding per line: place, severity, rule, message.
2. `satex lint --explain RULE` says why a rule reports and how to fix it. Read it before you change something you do not understand.
3. `satex lint -f main.tex --diff` shows the safe fixes. `--fix` writes them. `--unsafe-fixes` adds those that can change the output: show the user their diff first.
4. Lint again after an edit. Exit status 1 means an error is left.

Fix the cause a finding names. Switch a rule off only if the user asks for that: `% satex-disable-line RULE` at the line's end, or `lint_off` in `satex.yaml`.

## Ask before editing

```sh
satex query explain -f main.tex '\name'       # meaning, arguments, where it is defined
satex query outline -f main.tex               # headings, captions and labels with their numbers
satex query definitions -f main.tex --filter 'tag=macro and file=main.tex'
satex query dependencies -f main.tex          # packages, classes and files, and what loads them
satex query typeset -f main.tex               # the text the document prints
satex query compat -f main.tex --texlive 2022..  # what older TeX Live releases lack
```

`satex query --list` names all queries. A name in quotes keeps its backslash from the shell.

## Try a macro without touching the file

```sh
satex trace -f main.tex --at 12 --inject '\name{x}' --format compact
```

It reads the text at line 12 as if it stood there and prints what each call expands to.

## Cut a document down

`satex slice -f main.tex '\name'` prints the part a macro, environment or label depends on, as a document that compiles. `--at LINE` starts from a place. Use it for a bug report or to find the package at fault.

## Build

`satex compile -f main.tex --no-tui` builds the PDF and explains each error of the log. Do not pass `--trust` unless the user agrees: it runs the project's own build scripts.

## Limits

A finding marked incomplete, or `satex query gaps -f main.tex`, tells what the run could not know. Say so to the user instead of treating the answer as complete.
