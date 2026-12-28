<!-- generated from doc/src/wiki/intellij.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# IntelliJ plugin

With the plugin [installed](#install), IntelliJ-based IDEs, including the free Community editions, underline SaTeX's findings in your LaTeX files. It runs `satex lsp`, SaTeX's [language server](lsp.md), through LSP4IJ, a free plugin by Red Hat. Other editors: [VS Code](vscode.md), and any editor with a language server client ([editor setup](lsp.md#editor-setup)).

In `.tex`, `.sty`, `.cls`, `.dtx`, `.ins`, `.ltx` and `.bib` files you get [errors and warnings (*findings*) with quick fixes, hover, go to definition, completion and color previews](lsp.md#capabilities). `satex.yaml` gets completion and checking. The server only starts in projects you trust, because it reads their files and settings. IntelliJ asks you whether you trust a project when you first open it.

There are no dialogs, status bar, expansion trace or PDF build as in [VS Code](vscode.md), and links that would open a dialog do nothing.

## Install

The plugin is not on the JetBrains Marketplace yet, so you build it yourself. You need JDK 21, an installed `satex` and a TeX distribution.

1. Install LSP4IJ from the Marketplace.
2. Run `./gradlew buildPlugin --no-daemon` in `editors/intellij/`.
3. In Settings, Plugins, click the gear, choose Install Plugin from Disk and pick `build/distributions/satex-intellij-<version>.zip`, where `<version>` is the `version` in `build.gradle.kts`.
4. Restart the IDE.

## Settings

They are under Settings, Tools, SaTeX. A running server restarts when you confirm a change.

| Setting | Meaning |
| --- | --- |
| Path to satex | The `satex` program. Empty: `satex` on the `PATH`. |
| Memory limit | The most memory the server may use for an analysis. Default: `2GiB`. Empty: SaTeX's own limit (`limits.memory`, see [configuration](configuration.md#configurable-limits-for-the-analysis)). |
| Threads | How many threads the server uses. Default: `2`. With 0, SaTeX chooses. |
