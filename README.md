<!-- generated from doc/src/README.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

SaTeX finds mistakes in (La)TeX documents by running their macros, without typesetting. Here the typo only exists once `\secref` is expanded to `\ref{sec:intor}`:

```tex
\documentclass{article}
\newcommand\secref[1]{Section~\ref{sec:#1}}
\begin{document}
\section{Introduction}\label{sec:intro}
See \secref{intor}.
\end{document}
```

```text
$ satex lint -f doc/src/readme/typo.tex
correctness (1)

  ▲ C037 undefined-reference (1)
    typo.tex:5:5  label `sec:intor` is never defined
      5 │ See \secref{intor}.
        │     ^^^^^^^
        = hint: add `\label{sec:intor}` where it belongs

style (1)

  ● S050 unused-label (1)
    typo.tex:4:23  label `sec:intro` is never referenced
      4 │ \section{Introduction}\label{sec:intro}
        │                       ^^^^^^
        = unsafe fix: delete `\label{sec:intro}`

1 warning, 1 info · 1 fixable (--unsafe-fixes)
complete: the run reached the end
```

While [ChkTeX](https://www.nongnu.org/chktex/) checks the source text as well, it cannot find this mistake, because the name `sec:intor` appears nowhere in the file. SaTeX sees it because it expands `\secref`. With the same analysis, SaTeX explains what a macro does, cuts out the part of a document behind a name and answers your editor.

<p align="center"><b><a href="https://eagleoutice.github.io/satex-analyzer/">Website</a> · <a href="https://eagleoutice.github.io/satex-analyzer/play/">Try it in the browser</a> · <a href="https://eagleoutice.github.io/satex-analyzer/changelog.html">Changelog</a></b></p>

<p align="center"><img src="doc/demo.gif" alt="SaTeX demo: version, summary, lint, explain, slice, query, kernel timings and the Vim language server" width="900"></p>

----

_SaTeX_ is developed by [Florian Sihler](https://eagleoutice.github.io/portfolio/) (<florian.sihler@uni-ulm.de>) under the [MIT License](LICENSE) and is *work in progress*. Its design follows [flowR](https://flowr-analysis.github.io/flowr/), a static analyzer for R. Claude Code assists the development. Contributions are welcome (see [CONTRIBUTING.md](CONTRIBUTING.md)), but please no AI-only ones: the humans who submit code are responsible for it.

----

## Install

SaTeX is one program, `satex`. It reads LaTeX and your packages from the TeX installation on your machine.

```sh
cargo install satex-analyzer      # installs the `satex` command
satex completions install         # optional: completion for bash, zsh and fish
```

Binaries for Linux, macOS and Windows are attached to every [release](../../releases). With Docker, `ghcr.io/eagleoutice/satex` holds `satex` and TeX Live:

```sh
docker run --rm -v "$PWD:/work" ghcr.io/eagleoutice/satex lint -f main.tex
```

SaTeX is in neither Arch Linux's repositories nor the AUR yet. From the next release on, each release has a `PKGBUILD`: download it into an empty folder and run `makepkg -si` there. For coding agents, copy [`skills/satex`](skills/satex) into `.claude/skills/` of your project: it tells them when and how to ask SaTeX.

## Usage

```sh
satex lint -f main.tex                         # find problems, --fix repairs them
satex query explain -f main.tex '\usepackage'  # what a macro does
satex slice -f main.tex '\foo'                 # the part of the document behind a name
satex compile -f main.tex                      # build the PDF
satex gui                                      # the playground on your own project
```

The first run is slow because it interprets and caches the LaTeX kernel and the packages. `satex --help` lists every command.

## Editor integration

Install SaTeX from the [VS Code Marketplace](https://marketplace.visualstudio.com/items?itemName=eagleoutice.satex) or [Open VSX](https://open-vsx.org/extension/eagleoutice/satex). `satex lsp` serves [any other editor](doc/wiki/lsp.md), such as [IntelliJ](doc/wiki/intellij.md) or Vim. The [GitHub Action](doc/wiki/ci.md) lints pull requests.

## Documentation

- [Lint rules](doc/wiki/lints.md), [queries](doc/wiki/queries.md), [command line](doc/wiki/cli.md) and [configuration](doc/wiki/configuration.md)
- [How SaTeX works](doc/wiki/how-satex-works.md) and the [TeX semantics](SEMANTICS.md) it assumes
- [Comparison with other tools](doc/wiki/other-tools.md) and [what makes TeX hard to analyze](doc/wiki/challenges.md)
