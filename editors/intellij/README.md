# SaTeX for IntelliJ

IntelliJ Platform plugin for the SaTeX language server (`satex lsp`, stdio).

## Choice of LSP client

The plugin uses LSP4IJ (Red Hat, `com.redhat.devtools.lsp4ij`) as a dependency.
The platform's own LSP API is Ultimate-only (and in some IDEs paid-only), and LSP4IJ also runs in Community editions.
LSP4IJ provides diagnostics, hover, completion, go to definition, code actions and document colors without more code.

## What it does

- Starts `satex lsp` (`--max-memory` from the settings), in a trusted project only, for `.tex .sty .cls .dtx .ins .ltx` and `.bib`.
- Maps these extensions to the server by name only. It registers no file type, so another LaTeX plugin (TeXiFy) keeps its own.
- Maps `satex.yaml` to the bundled `satex.schema.json` (copied from the repo root at build time).
- Settings: Tools, SaTeX. Path to the binary (empty: `satex` on the PATH), memory limit and threads. OK restarts a running server.

## Build

    ./gradlew buildPlugin --no-daemon

The zip lands in `build/distributions/`. Needs JDK 21. Test in a sandbox IDE with `./gradlew runIde`.

## Not covered (VS Code only)

Status bar, trace stepping, compile command, systemd cgroup wrapper, `satex/status` notifications, and the widgets: the client commands `satex.openView`, `satex.openDialog` and `satex.applyEdit` have no handler, so lenses, hover links and the code actions that use them do nothing.
