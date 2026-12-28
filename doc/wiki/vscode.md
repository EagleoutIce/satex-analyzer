<!-- generated from doc/src/wiki/vscode.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# VS Code extension

Install [SaTeX from the Marketplace](https://marketplace.visualstudio.com/items?itemName=eagleoutice.satex) or [Open VSX](https://open-vsx.org/extension/eagleoutice/satex) and open a `.tex` file. Mistakes are underlined while you write and listed in the Problems view. `.sty`, `.cls`, `.dtx`, `.ins` and `.bib` files work too. The extension runs `satex lsp`, SaTeX's [language server](lsp.md). Other editors: [IntelliJ](intellij.md), and any editor with a language server client ([editor setup](lsp.md#editor-setup)).

## What you can do

- Read mistakes in the editor and the Problems view, and apply fixes with the light bulb (`Ctrl+.`).
- Click "Edit table…" or a similar line above a table, figure, drawing or tree to edit it in a dialog. Or run `satex: Open Widget…` ([all of them](type-plugins.md)).
- `satex: Compile` builds the PDF and shows the build's problems as findings. It only works in a trusted workspace, because your `latexmkrc` can run any program.
- `satex: Trace Expansion Here` shows what the command at the cursor expands to. `Alt+]` and `Alt+[` step through it.
- `satex: Library` searches all commands of your document and packages and inserts one.
- `satex: Project Settings` edits `satex.yaml`, with a description of each setting.

The status bar shows the number of errors and warnings. The first analysis takes longer and shows `caching pdftex kernel` while SaTeX reads LaTeX itself, which happens once. If LaTeX Workshop is installed, SaTeX offers once to turn its [ChkTeX](https://www.nongnu.org/chktex/) checks off, so that you do not get problems twice.

## Requirements

SaTeX reads LaTeX and your packages from **your installed TeX distribution**: TeX Live, MiKTeX or MacTeX. It is not part of the extension. The extension warns you if `kpsewhich` or `pdflatex` is not on the `PATH`.

The extension packages for a specific platform include the `satex` program. The universal package does not, so install it yourself (`cargo install satex-analyzer`).

## Settings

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

For the newest, unreleased version:

`cargo vscode` in the repository builds SaTeX and installs the extension with it. You need Rust, Node and VS Code's `code` command. Then reload the VS Code window.

You can also work in `editors/vscode`:

- `npm run package:local` builds `satex` and writes the extension file `satex-local.vsix`, with `satex` inside.
- `npm run try` does the same and also installs it.
