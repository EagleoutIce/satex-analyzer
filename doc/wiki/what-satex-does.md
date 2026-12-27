<!-- generated from doc/src/wiki/what-satex-does.md.in by satex-doc; do not edit -->

# What SaTeX does on your machine

SaTeX has no telemetry. It sends nothing about you or your documents unless you ask for something that needs the network.

## Programs it starts

| Program | When | How to turn it off |
|---|---|---|
| `kpsewhich`, or MiKTeX's | to find the installation and its files | `texmf.kpsewhich: false` stops the search for the installation |
| a TeX engine, in a temporary folder | once per installation, to ask which version and primitives it has | no setting |
| `fc-list` | to find a system font a document names, and to list fonts in the editor | no setting |
| `pygmentize` | to list the languages of `minted` | `type_plugins.language.pygmentize: ''` |
| TeX, `latexmk` and their tools, `gzip`, `mkfifo`, your viewer and editor | `satex compile` | do not use `satex compile` |
| TeX, `dvisvgm`, `pdftocairo`, `pdftotext`, `qpdf` | previews and the pages of `satex gui` | do not ask for them |
| `curl` | the downloads below | see below |
| the package manager | `satex install` | do not use `satex install` |
| SaTeX itself | the background builder, warm engines of `satex compile`, the runs of `satex gui` | `cache.background: no` for the builder |
| `ps`, `kill`, `tasklist`, `taskkill`, `nice`, `date` | to manage the processes above | no setting |
| `xdg-open`, `open` or `cmd /C start` | `satex gui` opens its page | `satex gui --no-open` |

`satex lint`, `satex query` and the language server read what a document says about shell escape. They do not run the commands it names.
`satex compile` runs TeX, so a document can do there what TeX lets it do. A `latexmkrc` or other file of a project that names programs runs only in a folder you trust (`satex compile --trust`), or when you choose `make`, `l3build` or `arara` yourself.
Document code in `\directlua` runs in a sandbox inside SaTeX. `lua.run: false` turns it off.

## Files it writes

- **Cache folder** (`~/.cache/satex`, `SATEX_CACHE`): interpreted kernels and packages, downloads, previews, the trusted folders and `gaps.ndjson`. `cache.enabled: false` keeps no kernels, `gaps.log: false` keeps no gap log.
- **Your config** (`~/.config/satex/satex.yaml`): your answer about the background builder.
- **Temporary folder**: new folders under names of their own.
- **Your project**: what `satex compile` builds, with its state in `.satex-build`. The files that `--fix`, `satex new` and the editor's actions change.
- **Your shell's startup file**: only when you ask to install completions.

## When it uses the network

Only `curl` reaches other machines.

| What | When | Setting |
|---|---|---|
| kernels and the version database from SaTeX's releases, checked by SHA-256 | `satex cache fetch`, `satex cache tlver fetch` | only when you run them |
| templates from their providers | `satex new` and the New document dialog, for what the installation lacks | `templates.fetch: false` |
| package releases from CTAN | `satex query updates` | off by default (`updates.fetch`) |
| the links of your project | the link rules | off by default (`lints.links.network`) |

The bibliography manager of `satex gui` and of the VS Code extension asks services such as dblp and Crossref when you press its search or check buttons. It can also ask Zotero on your machine.

`satex gui` listens on `127.0.0.1` only and asks for the secret in its address. `satex lsp` listens only with `--port`, and asks for a secret too.

## What a test holds to this page

`tests/it/trust.rs` lists the source files that start a program, open a socket or run `curl`. A new one fails until the list and this page name it. Clippy denies writes that follow links (`clippy.toml`).
