# SaTeX for VS Code

Open a `.tex` file and [SaTeX](https://github.com/EagleoutIce/satex-analyzer) underlines mistakes while you write, explains commands on hover and jumps to definitions. `.sty`, `.cls`, `.dtx`, `.ins` and `.bib` files work too.

## What you can do

- Read mistakes in the editor and apply fixes with the light bulb.
- Click the line above a table, figure, drawing or tree, or run `satex: Open Widget…`, to edit it in a dialog.
- `satex: Compile` builds the PDF. The output is in the "satex build" channel.
- `satex: Trace Expansion Here` shows what the command at the cursor expands to.
- `satex: Library` searches all commands of your document and packages.
- `satex: Project Settings` edits `satex.yaml`.

## Requirements

SaTeX uses **your installed TeX distribution** (`kpsewhich`, `pdflatex`, …). TeX Live is **not** bundled, as it is far too large. Install TeX Live, MiKTeX or MacTeX yourself. The extension warns if `kpsewhich` or `pdflatex` is not on the `PATH`.

The platform-specific packages bundle the matching `satex` binary. The universal package does not. It uses `satex` from the `PATH` (`cargo install satex-analyzer`).

## Settings

| Setting | Description |
| --- | --- |
| `satex.path` | Path to the `satex` binary. Empty: bundled binary, then `satex` on the `PATH`. User settings only. |
| `satex.statusBar.enabled` | Show SaTeX in the status bar. |
| `satex.server.maxMemory` | Most memory one analysis may hold (`2GiB`). |
| `satex.server.maxCores` | CPU cores the server may use on Linux, through its cgroup (`2`, 0 for no cap). |
| `satex.server.niceness` | Scheduling priority of the server (`10`). Higher yields more to the editor. |
| `satex.server.cgroup` | On Linux, enforce the memory and core limits in a systemd user scope (`true`). Without a user bus (containers, WSL) `ulimit -d` caps the memory instead. |
| `satex.findings.whileAnalyzing` | What the Problems view shows while an analysis runs. `hide` (default): only findings no pass can change, the rest once the run ends, and the status bar says it runs. `keep`: the last complete findings. `mark`: those, saying they may change. |
| `satex.rootFile` | Root document, relative to the workspace folder (without one, to the active file's folder). Empty: the active file. Used by the trace and compile commands. |
| `satex.trace.server` | `off`, `messages` or `verbose`: trace the language server communication. |

## When the server does not start

A message with buttons that fix the problem appears, and the "satex" output channel logs what happened.

- **No satex binary runs.** On Alpine or with an older C library than the release needs, run `cargo install satex-analyzer` and set `satex.path`.
- **The server keeps stopping.** After several restarts it stays off. Run `satex: Restart Server`.
- **No TeX distribution.** Install TeX Live, MiKTeX or MacTeX where the extension runs, also inside a container.

## Try it locally

`cargo vscode` from the repository builds SaTeX, bundles it and installs the extension (needs Rust, Node and VS Code's `code`). Then reload the VS Code window.

Or from `editors/vscode`:

- `npm run package:local` builds the release binary (`cargo build --release`), bundles it under `bin/<platform>-<arch>/`, compiles and writes `satex-local.vsix`.
- `npm run try` does the same, then installs the VSIX with `code --install-extension --force`.
