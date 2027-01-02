<!-- generated from doc/src/wiki/tlver.md.in by satex-doc; do not edit -->

# The TeX Live version database

Use it to check that your document still compiles where an older or newer TeX Live is installed. A journal may compile your paper with an older release than yours: `\NewDocumentCommand`, for example, is in the LaTeX kernel only since 2020. SaTeX lists what your document uses that a release lacks, without installing that release. Package authors use it to support several releases.

## Checking your document

Download the database once, then name the releases that must work:

```sh
satex cache tlver fetch
satex lint --texlive 2020.. -f main.tex
```

or in `satex.yaml`:

```yaml
texlive: {min: 2020, max: latest}
```

The rule [`texlive-compat`](lints.md#texlive-compat) then reports the commands, environments, keys, packages, options and package dates that a release lacks, on the lines that use them. Package authors also get [`texlive-name-clash`](lints.md#texlive-name-clash): names your package defines that other TeX Live files define too.

For a table with one column per release, use `satex query compat -f main.tex` (all your document uses) or ask about single names:

```sh
satex query tlver tikz.sty '\NewDocumentCommand'
```

## What the answers mean

- `ok`: the release has it.
- `no`: SaTeX ran the file of that release to the end and did not see the name, or the release does not ship the file.
- `?`: SaTeX does not know, for example because the run stopped early.

The check has gaps:

- A command that exists only inside another, such as `\draw` in `tikzpicture`, is never reported.
- An option is `no` only if its whole package is missing, as a package may accept any key.
- A package option or key such as `alt` in `\includegraphics` is looked up as the macro that stores it. A key no release has is not checked.
- If an older release defines a command in another file than yours, the answer can wrongly be `no`.
- What your document defines itself, and what stands in a version test such as `\IfFormatAtLeastTF`, is skipped.
- For a package or class, code that never runs is only read as text: a name in it is reported if one release has it and another does not.

## What the database holds

It is built by running the real kernel and packages of each release, not typed by hand. Per release it records the files with their versions and `\ProvidesPackage` dates, the commands and options each defines, the files each loads, rollbacks such as `\usepackage{array}[=v2.4]`, and the primitives of `pdftex`, `xetex` and `luatex`. You can browse it in the site's [Database](https://eagleoutice.github.io/satex-analyzer/db/).

## Adding your own installation

A TeX Live with local changes, or one the download lacks, can be added:

```sh
satex cache tlver extract /usr/local/texlive/2026 --only tikz --only siunitx
```

The folder holds `texmf-dist` and `tlpkg`. `--only` limits the work to some packages, and what was not run stays `?`. SaTeX runs the kernel and then each package and class alone, so this takes long for a whole installation. After `tlmgr update`, only changed files run again.

## Where the database lives

It is in `<cache>/tlver/` (`SATEX_CACHE=DIR` uses `DIR/tlver`). Copy that folder to use it on a machine without network access. `base/` is the download, `local/` what you extracted, which wins for the same release, and `db.tlv` both joined. What the runs found is kept apart for each release, so working on one release reads only that one.

`fetch` downloads from SaTeX's GitHub releases and checks the SHA-256. `--url` takes another address or a local file, with `--sha256` for an `https://` one. The playground on the website downloads the database itself when you open a package or set a release.

## Commands

| Command | Does |
|---|---|
| `satex cache tlver fetch [--url U] [--sha256 H]` | download the database |
| `satex cache tlver extract ROOT [--only P] [--files-only] [--unseen] [--jobs N] [--timeout S]` | add an installation. `--files-only` lists files without running them, `--unseen` runs only files not yet answered |
| `satex cache tlver build [--force]` | join downloaded and local data. `--force` keeps a release that looks incomplete |
| `satex cache tlver build --files LIST --out FILE` | write a database of the files in `LIST` only |
| `satex cache tlver pack OUT` | write everything as one file |
| `satex cache tlver report [--files]` | the releases and how far each is extracted |
| `satex query tlver NAME...` | each release's answer for commands and files |
| `satex cache tlver query --loads FILE...` | the files each file loads |
