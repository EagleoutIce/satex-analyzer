<!-- generated from doc/src/wiki/what-satex-does.md.in by satex-doc; do not edit -->

# What SaTeX does on your machine

You can run `satex lint` on a document from someone else, but think before you run `satex compile` on it: only the latter [runs TeX](#programs-it-starts). SaTeX has no telemetry and sends nothing about you or your documents unless you ask for something that needs the network.

## Programs it starts

| Program | When | How to turn it off |
|---|---|---|
| `kpsewhich` (TeX Live's or MiKTeX's) | to find your TeX installation, its files and settings | `texmf.kpsewhich: false` stops the search for the installation |
| a TeX engine, in a temporary folder | once per installation, to ask which version and commands it has | no setting |
| `fc-list` | to find a system font that a document names, and to list fonts in the editor | no setting |
| `pygmentize` | to list the languages that `minted` knows | `type_plugins.language.pygmentize: ''` |
| TeX, `latexmk` and their tools, `gzip`, `mkfifo`, your viewer and editor | `satex compile` | do not use `satex compile` |
| TeX, `dvisvgm`, `pdftocairo`, `pdftotext`, `qpdf` | previews and the pages of `satex gui` | do not ask for them |
| `curl` | the downloads listed below | see below |
| your TeX package manager | `satex install` | do not use `satex install` |
| SaTeX itself | the background preparation of caches, the waiting engines of `satex compile`, the analyses of `satex gui` | `cache.background: no` stops the background preparation |
| `ps`, `kill`, `tasklist`, `taskkill`, `nice`, `date` | to manage the programs above | no setting |
| `xdg-open`, `open` or `cmd /C start` | `satex gui` opens its page | `satex gui --no-open` |

- `satex lint`, `satex query` and the language server only note what your document asks for with shell escape (`\write18`) and run none of it.
- `satex compile` runs TeX, so there your document can do what TeX lets it do. A `latexmkrc` is used only in a folder you trust (`--trust`), or when you choose `make`, `l3build` or `arara`.
- Lua code in `\directlua` runs in a sandbox inside SaTeX. `lua.run: false` turns it off.

## Files it writes

- **Cache folder** (`~/.cache/satex`, or `SATEX_CACHE`): the analyzed LaTeX kernels and packages, downloads, previews, the list of trusted folders, and `gaps.ndjson`, a log of what SaTeX could not follow. `cache.enabled: false` keeps no kernels, and `gaps.log: false` keeps no log.
- **Your config** (`~/.config/satex/satex.yaml`): your answer to the question about preparing caches in the background.
- **Temporary folder**: new folders with names of their own.
- **Your project**: what `satex compile` builds, with its working files in `.satex-build`, and the files that `--fix`, `satex new` and the editor's actions change.
- **Your shell's startup file**: only when you ask to install completions.

## When it uses the network

The `satex` program itself downloads only through `curl`:

| What | When | Setting |
|---|---|---|
| prepared kernels and the TeX version database from SaTeX's releases, checked by SHA-256 | `satex cache fetch`, `satex cache tlver fetch` | only when you run them |
| packages your installation lacks, from `texmf.repository`, checked by SHA-512 | when a run lacked one and you said yes (`texmf.missing`) | `texmf.missing: no` |
| templates from their providers | `satex new` and the New document dialog, for what your installation lacks | `templates.fetch: false` |
| package releases from CTAN | `satex query updates` | off by default (`updates.fetch`) |
| the links in your project | the link rules | off by default (`lints.links.network`) |

Three other things can use the network: your package manager during `satex install`, programs that TeX starts during `satex compile`, and the search and check buttons of the bibliography list, which ask dblp, Crossref or your Zotero.

`satex gui` listens on `127.0.0.1` only and asks for the secret in its address. `satex lsp` opens a port only with `--port`, and then asks for a secret too.

## How this page is kept complete

A test (`tests/it/trust.rs`) fails when new code starts a program or opens a connection, until the test and this page name it.
