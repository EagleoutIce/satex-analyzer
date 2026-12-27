<!-- generated from doc/src/wiki/tlver.md.in by satex-doc; do not edit -->

# The TeX Live version database

SaTeX can tell you whether your document will also work with an older or newer TeX Live than yours, without installing that release. A new TeX Live comes out every year, and the people who compile your document may not have the same one. A command, a package or an option that exists on your machine can be missing on theirs.

A typical case: you write a paper with the newest TeX Live, and the journal or arXiv compiles it with an older one. `\NewDocumentCommand`, for example, is in the LaTeX kernel only since 2020. You name the releases that matter, and SaTeX lists what your document uses that some of them lack. Then you can fix it before you submit. The same check helps the author of a package or class who wants to support several releases.

SaTeX does not compile your document with each release. It looks up a database that was built in advance from real TeX Live installations. The site's [Database](https://eagleoutice.github.io/satex-analyzer/texlive/) lets you browse the releases, and every package of CTAN with its versions, commands and documentation.

## Checking your document

Checking takes two steps: you download the database once, then you say which releases your document has to work with. The findings then appear with your other lint findings, on the lines that use the missing names.

Get the database once:

```sh
satex cache tlver fetch
```

Then say which releases you want to support, on the command line or in `satex.yaml`:

```sh
satex lint --texlive 2020.. -f main.tex
```

```yaml
texlive: {min: 2020, max: latest}
```

Without such a range the check is off. Without a database, SaTeX says that compatibility was not checked.

Two lint rules use the database:

- [`texlive-compat`](lints.md#texlive-compat) reports commands, environments, keys, packages, options and package dates that your document uses and some release in the range lacks.
- [`texlive-name-clash`](lints.md#texlive-name-clash) is for package and class authors. It reports names that your package defines and other TeX Live files define too.

You can also see the answers as a table, which shows the releases side by side. `satex query compat` prints it for everything your document uses. To ask about single names or files, even ones your document does not use yet:

```sh
satex query tlver tikz.sty '\NewDocumentCommand'
```

The answer has one field per release: `ok`, `no` or `?` (unknown). `--format json` gives the same for scripts.

## What the answers mean

The answers tell you how much to trust a finding: `no` means the name is really missing, and `?` means SaTeX does not know. `no` is only given if SaTeX is sure. SaTeX ran that file of that release to the end and did not see the name, or the release does not ship the file.
If it could not run the file completely, because the run stopped early, timed out or crashed, the answer for anything it did not see is `?`.

## Limits

The check can miss some things, and in one case it can report a name as missing that is there. These are the cases:

- Some commands exist only while another command runs, such as `\draw` inside `tikzpicture`. SaTeX does not call every command when it builds the database, so it never reports such a command as missing.
- An option is only `no` if its whole package is missing, because a package may accept any option as a key.
- A package stores each of its keys, such as `alt` in `\includegraphics[alt=…]`, as a macro (here `\KV@Gin@alt`). SaTeX checks whether each release defines that macro. A key that no release has is not checked.
- The check looks for a command only in files that your own run reads. If an older release defines it in another file, which that release would load for you, the answer can wrongly be `no`.
- The check skips what your document defines itself and what you use inside a version test such as `\IfFormatAtLeastTF`.
- When you check a package or class, parts of its code never run, such as the body of a command that nothing calls. `texlive-compat` also reads the source text of these parts and looks up the command names in them. It reports such a name only if one release has it and another does not.

## What the database holds

This section shows what SaTeX can compare between releases, so you know which questions the database can answer. For each TeX Live release (one year) it records:

- every file under `texmf-dist/tex`, `bibtex` and `makeindex`, with its package and a checksum of its content
- each file's `\ProvidesPackage` date and version, and the LaTeX kernel's date
- the commands each file defines, the files it loads, and its `\DeclareOption` options
- which older versions of itself a package can load on request (a rollback), such as `\usepackage{array}[=v2.4]`
- which built-in commands (primitives) `pdftex`, `xetex` and `luatex` of that release have

No names are typed in by hand. SaTeX runs the real kernel and package code of each release and records what it defines.

## Building your own

The downloaded database may not contain your installation, for example a local TeX Live with your own changes. You can add it yourself, so that the check also covers it. This works for any installation you have, such as a local TeX Live 2026:

```sh
satex cache tlver extract /usr/local/texlive/2026 --only tikz --only siunitx
```

`ROOT` is the folder that holds `texmf-dist` and `tlpkg`. `--only` limits the runs to some packages. Facts that were never computed stay unknown, so a partial database never claims that something is missing without having checked it. After an update with TeX Live's package manager (`tlmgr update`), SaTeX treats it as a new installation. Files that did not change and already ran to the end are not run again.

Building the data of an installation is called extraction. It does this, one release at a time:

1. It lists and checksums all files and reads their `\ProvidesPackage` lines. It needs the folder `texmf-dist/fonts/tfm`, which holds the font metrics (the sizes of the characters). Without them the LaTeX kernel of 2022 to 2024 ends with an error before it is fully loaded.
2. It runs the kernel, then each package and class alone, each in a separate process with a time limit. Each command is recorded for the file whose code defines it, so one run also covers the files that a package loads. Plain TeX is run separately. Some files are read only on request, such as the tcolorbox library `tcbtheorems.code.tex`. SaTeX reads each after loading its package.
3. It asks each TeX program of the installation which primitives it has.

A release with less than half the files of the one before is left out, since it probably comes from a broken copy. `satex cache tlver build --force` keeps it.

## Where the database lives

You need this section to move, copy or replace the database, or to use it on a machine without network access. It is in the cache directory, `<cache>/tlver/`, in SaTeX's own file formats:

| Path | What it is |
|---|---|
| `base/*.tlp` | the downloaded database |
| `local/*.shard`, `local/blobs.tlb` | what you extracted on this machine |
| `db.tlv` | both joined, which the lint rules read |

For the same release, what you extracted replaces the downloaded data.

`satex cache tlver fetch` downloads `tlver-base.tlp` from the GitHub release named after the database format (`tlver-5`). It checks the file's SHA-256, from the `.sha256` file beside it or from `--sha256`. With `--url` you can give another `https://` address, then `--sha256` is required, or a local file. A database written in another format is refused.

The GitHub workflow `.github/workflows/tlver.yml` builds and publishes this file after each SaTeX release, monthly and on request. It only extracts what changed.

`SATEX_CACHE=DIR` before any command reads the database under `DIR/tlver`.

## In the playground

The playground is SaTeX in your browser, on the project's website, and it can run the same check without any installation. It downloads the database only when you open a package or class, or set a release. It then checks packages and classes from the oldest release it has data for, and a list above the findings lets you pick another oldest release. If the site was built without data, it says that nothing was checked.

## Commands

This table lists every command that downloads, builds or asks the database.

| Command | Does |
|---|---|
| `satex cache tlver fetch [--url U] [--sha256 H]` | download the database and check it |
| `satex cache tlver extract ROOT [--only P] [--files-only] [--unseen] [--jobs N] [--timeout S]` | add one installation. `--files-only` lists files without running them, `--unseen` runs only files not yet answered |
| `satex cache tlver build [--force]` | join downloaded and local data into `db.tlv` |
| `satex cache tlver build --files LIST --out FILE` | write a database with only the files named in `LIST` |
| `satex cache tlver pack OUT` | write downloaded and local data as one file |
| `satex cache tlver report [--files]` | show the releases, their kernels and how many runs finished. `--files` names the files only partly extracted |
| `satex query tlver NAME...` | each release's answer for commands and files |
| `satex cache tlver query --loads FILE...` | the files each file loads, per release |
| `satex cache tlver query --readers NAME...` | the files that use a name without defining it. The extraction does not record this yet, so there is no data |
