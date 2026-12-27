<!-- generated from doc/src/wiki/intellij.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# IntelliJ plugin

The plugin shows SaTeX's findings in IntelliJ-based IDEs, including the free Community editions. It starts `satex lsp`, SaTeX's [language server](lsp.md), and talks to it through LSP4IJ, a free plugin by Red Hat that connects IntelliJ to language servers. Other editors: [VS Code](vscode.md), and any editor with a language server client ([editor setup](lsp.md#editor-setup)).

In `.tex`, `.sty`, `.cls`, `.dtx`, `.ins`, `.ltx` and `.bib` files you get [errors and warnings (*findings*) with quick fixes, hover, go to definition, completion and color previews](lsp.md#capabilities). `satex.yaml` gets completion and checking. The server only starts in projects you trust, because it reads their files and settings. IntelliJ asks you whether you trust a project when you first open it.

Some features exist only in [VS Code](vscode.md): the widgets (small dialogs that edit tables, images and so on), the status bar, showing how a command expands step by step, and building the PDF. Links and actions that would open a widget do nothing in IntelliJ.

## Install

You install the plugin once, and it then uses the `satex` on your machine. The plugin is not on the JetBrains Marketplace yet, so you build it yourself. You need JDK 21, an installed `satex` and a TeX distribution.

1. Install LSP4IJ from the Marketplace.
2. Run `./gradlew buildPlugin --no-daemon` in `editors/intellij/`.
3. In Settings, Plugins, click the gear, choose Install Plugin from Disk and pick `build/distributions/satex-intellij-<version>.zip`, where `<version>` is the `version` in `build.gradle.kts`.
4. Restart the IDE.

## Settings

Change these if `satex` is not found, or if it uses too much memory or too many threads. You find them under Settings, Tools, SaTeX. A running server restarts when you confirm a change.

| Setting | Meaning |
| --- | --- |
| Path to satex | The `satex` program. Empty: `satex` on the `PATH`. |
| Memory limit | The most memory the server may use for an analysis. Default: `2GiB`. Empty: SaTeX's own limit (`limits.memory`, see [configuration](configuration.md#configurable-limits-for-the-analysis)). |
| Threads | How many threads the server uses. Default: `2`. With 0, SaTeX chooses. |
