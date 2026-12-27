<!-- generated from doc/src/wiki/vscode.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# VS Code extension

The extension shows SaTeX's findings while you write and lets you jump around your `.tex`, `.sty`, `.cls`, `.dtx`, `.ins` and `.bib` files. It starts `satex lsp`, SaTeX's [language server](lsp.md). Its code is in `editors/vscode/`. Other editors: [IntelliJ](intellij.md), and any editor with a language server client ([editor setup](lsp.md#editor-setup)).

## Features

The extension brings what SaTeX knows about your document into the editor, so you do not need a terminal for it.

- **Findings and hovers.** Findings appear in the editor and the Problems view. Hovering works also while your last edit is still being analyzed.
- **Status bar.** It shows what SaTeX is working on, then the number of errors and warnings. For example, `caching pdftex kernel` means that SaTeX is reading LaTeX itself (its *kernel*) for pdfTeX and storing the result. A click opens the Problems view, or the cache report while SaTeX is working. The first analysis takes longer, because SaTeX reads the LaTeX kernel once and stores it.
- **SaTeX view.** An icon in the activity bar leads to widgets, the Library, project settings, findings, caches, compile, trace and restart.
- **Widgets.** Small editors that write the LaTeX for you: for tables, images, where a figure or table is placed, TikZ drawings, trees of the `forest` package, colors and lengths. Open one with the clickable line above the environment (`Edit table…`), the light bulb (`Ctrl+.`), a link in the hover or `satex: Open Widget…`. Managers for the glossary, bibliography, index, theorems and accessibility cover the whole document (`satex: Manage …`). You can turn single widgets off under `type_plugins` in `satex.yaml` ([editor plugins](type-plugins.md)). These are not the [plugins](configuration.md#plugins) that detect how your document is built.
- **`satex: Library`** lists the commands and other names that are defined once your whole document has been read, and those that the manuals of your packages describe. You can search them and insert one with a click.
- **`satex: Project Settings`** shows every key of `satex.yaml` with its description and default, and writes your changes into the file.
- **`satex: Trace Expansion Here`** shows step by step what the selection, or the command at the cursor, expands to at that place. `Alt+]` and `Alt+[` move between steps.
- **`satex: Compile`** builds the PDF with your installed LaTeX and shows the problems of the build as findings. In a workspace you have not trusted, it does not build, because building runs your project's `latexmkrc`, the configuration file of latexmk, which can start any program.
- **LaTeX Workshop.** This other LaTeX extension can check your files with the tool [ChkTeX](https://www.nongnu.org/chktex/). If it is installed, SaTeX offers once to switch these checks off, so that you do not get every problem twice.

## Requirements

Check this before you install, because SaTeX reads LaTeX and your packages from your own machine.

SaTeX uses **your installed TeX distribution** (`pdflatex`, `kpsewhich`, which finds TeX's files, …): TeX Live, MiKTeX or MacTeX. It is not part of the extension. The extension warns you if `kpsewhich` or `pdflatex` is not on the `PATH`.

The extension packages for a specific platform include the `satex` program. The universal package does not, so install it yourself (`cargo install satex-analyzer`).

## Settings

You only need settings if the program is not found, or to limit what it uses or shows.

| Setting | Description |
| --- | --- |
| `satex.path` | Path to the `satex` program. Empty: the included one, else `satex` on the `PATH`. Only your user settings can set it, not a workspace. |
| `satex.statusBar.enabled` | Show SaTeX in the status bar. |
| `satex.server.maxMemory` | Most memory one analysis may use (`2GiB`). |
| `satex.server.maxCores` | Linux only: most CPU cores the server may use (`2`, 0 for no limit). |
| `satex.server.niceness` | The server's scheduling priority. The higher the number, the more other programs go first (default `10`, at most 19). |
| `satex.server.cgroup` | Linux only: let systemd, the system's service manager, enforce the memory and core limits (default `true`). Where that is not possible, for example in a container or in WSL (Linux inside Windows), only the memory is limited. |
| `satex.findings.whileAnalyzing` | Which findings the Problems view shows while an analysis runs. `hide` (default): only the findings that are already certain to stay, and the others when the analysis is done. `keep`: the findings of the last analysis. `mark`: the same, noted as possibly outdated. |
| `satex.rootFile` | The main document, relative to the workspace folder. Empty: the file you are in. Used by trace and compile. |
| `satex.trace.server` | For bug reports: log the messages between VS Code and the server (`off`, `messages`, `verbose`). |

If the server does not start, a message offers ways to fix it, and the "satex" output channel logs what happened.

## Install from the source code

Build the extension yourself if you want the newest, unreleased version or if you change SaTeX.

`cargo vscode` in the repository builds SaTeX and installs the extension with it. You need Rust, Node and VS Code's `code` command. Then reload the VS Code window.

You can also work in `editors/vscode`:

- `npm run package:local` builds `satex` and writes the extension file `satex-local.vsix`, with `satex` inside.
- `npm run try` does the same and also installs it.
