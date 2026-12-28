<!-- generated from doc/src/wiki/lsp.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# Language Server

Install the [VS Code extension](vscode.md) or the [IntelliJ plugin](intellij.md), or point any other editor at `satex lsp` ([editor setup](#editor-setup)). Mistakes are then underlined while you type, and hover, completion, go to definition and rename work on your own macros too. SaTeX gets this by running your document without making a PDF ([how SaTeX works](how-satex-works.md#11-lints-queries-and-editor-features)).

## While you type

The results update shortly after you stop typing. Until the new ones are ready, hover and completion show the old ones. To wait longer before each analysis, raise `lsp.debounce_ms` ([configuration](configuration.md)).

A file is analyzed together with the main document that reads it. If no document reads it, you get `unreachable-file`. If a document names it but never gets there, for example because of an unclosed brace, you get `unread-document`.

If you break one style rule on purpose and often, SaTeX asks once whether to turn it off. *Yes* adds it to `lint_off+` in your `satex.yaml` ([suppressing findings](lints.md#suppressing-findings)).

## Capabilities

Which of these you see depends on your editor.

| What you do | What you get |
| --- | --- |
| type | the findings of [`satex lint`](lints.md), with [quick fixes](lints.md#quick-fixes) |
| hover | what a command does, where it is defined and its arguments ([`query explain`](queries.md#explain)). On a citation key, its `.bib` entry |
| type `{` after a command | the usage line of the command |
| go to definition | the definition. If the analysis never got there, SaTeX searches the files your document loads |
| find references on a name | every place that uses it |
| rename | the command, environment, label or key is renamed everywhere. `\newcounter{step}` also renames `\thestep` and every `{step}` |
| change a `\begin` name | the `\end` changes with it |
| open the outline or search symbols | sections, labels and your macros |
| click `\input{…}` or `\usepackage{…}` | the file that was read |
| look at a color | a swatch and a color picker ([color](type-plugins.md#color)) |
| click a line above a table, figure or picture | a dialog ([editor plugins](type-plugins.md)) |

## Completion

| Where you type | What is offered |
| --- | --- |
| after `\` | the commands defined at that point. With 3 letters also commands of packages you have not loaded, which adds the `\usepackage` |
| a math command such as `\sum` in text | the command put into math: `\(\sum\)` (turn off: `completion.wrap_math`) |
| `\begin{` | environments |
| `\ref{`, `\cite{` | labels, citation keys |
| a file argument | files of the right kind |
| `\tikzset{` and other key lists | the keys, with their values |
| `\usepackage[` | the package's options |

This works for your own commands: after `\newcommand\secref[1]{\ref{sec:#1}}`, typing `\secref{` offers `intro` for the label `sec:intro`.

## Where the description in a hover comes from

A comment above your definition becomes its description:

```tex
% Draws a frame around its argument.
% #1: the text to box
\newcommand{\mybox}[1]{\fbox{#1}}
```

Hover `\mybox` to read the first line, with "the text to box" for its argument. For package and LaTeX commands the hover quotes their manuals, if they are installed. If nothing describes a command, the hover says `No documentation found` and where it looked.

## Running the server

```sh
satex lsp                    # stdio, what editors use
satex lsp --port 9257        # TCP, reachable from this machine only
SATEX_LSP_TOKEN=secret satex lsp --port 9257 --host 0.0.0.0
```

A TCP client can read and write files as you, so it has to send a secret as `initializationOptions.token`. You set the secret in `SATEX_LSP_TOKEN`. Without it, on `127.0.0.1` SaTeX makes one up and prints it on stderr.

## Custom messages

Only for authors of editor clients. Standard editors ignore these. Requests are answered from the last finished analysis.

| Request | Params | Answer |
| --- | --- | --- |
| `satex/typeset` | `{textDocument}` | the paragraphs your own files set, as rows ([`typeset`](queries.md#typeset)) |
| `satex/commandText` | `{textDocument, …}` | what a command typesets by itself: characters, kerns and raised or lowered boxes ([typesetting plugins](configuration.md#plugins)) |
| `satex/written` | `{textDocument}` | per file that the compilation writes: `{name, texts, runs}`, its possible contents and the contents of each run |
| `satex/caches` | `{textDocument}` | lines for the timing pop-up: size of the run, slowest files, limits hit, time per lint rule, cache use |
| `satex/holds` | `{file, built, now, others?}` | the name of the check that shows that compiling the text `now` gives the same result as compiling `built`, else `null`. `others` maps other files' paths to their text |
| `satex/dialog` | `{textDocument, position}` | the state of the table or image dialog at the position, or `null` |
| `satex/dialogApply` | `{textDocument, kind, range, state, op}` | the edit the dialog makes. `kind: "snapshot"` with `nodes` prints widget nodes instead. With `later: true` the answer has only the text, and its `later` field is what a second request (`loads`) needs to pick packages. `again: true` means something newer arrived, so ask again |
| `satex/style` | `{code, answer}` | stores the answer to the style prompt (`off` or `keep`) in `satex.yaml`. Also a `workspace/executeCommand` |

The three `workspace/executeCommand` commands are `satex/query`, `satex/style` and `satex/newDocument`.

| Notification | Direction | Params |
| --- | --- | --- |
| `satex/status` | server to client | what the server is doing: `text` (empty when idle) and, if known, `phase` (`format`, `package`, `preamble`, `document`, `lint`, `probe`), `file`, `line`, `files`, `lines`, `ms`, `paths`, `run`, `runs`. A status bar shows `text` |
| `satex/runInfo` | server to client | how much of the last run was reused: `{uri, version, ms, resumedLine, ranSteps, steps, placedSteps}` |
| `satex/settled` | server to client | `{uri, diagnostics, version}`: findings while the analysis is going on, including [early findings](lints.md#early-findings). Those that may still change are marked provisional. Complete results come with `publishDiagnostics` |
| `satex/styleCandidates` | server to client | `{candidates}`: the rules that may be your style, for the prompt above |
| `satex/typesetRows` | server to client | rows of the Typeset view while a run goes on and when it ends: `{uri, version, rows, part, more}`. `preview` marks rows that a later set replaces, `serial` a final set. `keep` and `base` say that the first `keep` rows of the set with `serial = base` stay. `patch` replaces a paragraph of it. Sent only for the document named with `typeset` in `satex/analyze` |
| `satex/analyze` | client to server | `{first?, typeset?, files?}`. `first`: analyze this document before the others. `typeset`: send its rows early. `files: true`: files outside the documents changed, so analyze again only the documents that read or looked for one of them. A document that was analyzed before runs again only when asked here, and earlier requests are answered from the last run. Used by the playground |
| `satex/more` | server to client | other documents, or background work (the arguments of the commands offered first), still wait for a `satex/analyze`. Playground only |

## Editor setup

An editor without a ready-made extension only has to start `satex lsp`.

### VS Code (generic client)

Use this only to write your own client, since the [VS Code extension](vscode.md) already does it.

A minimal client with `vscode-languageclient`:

```js
const { LanguageClient } = require("vscode-languageclient/node");

const client = new LanguageClient(
  "satex",
  { command: "satex", args: ["lsp"] },
  { documentSelector: [{ scheme: "file", language: "latex" }] },
);
client.start();
```

### Neovim (`lspconfig`)

Add this to your Neovim configuration to get SaTeX in `.tex` files.

```lua
local lspconfig = require("lspconfig")
local configs = require("lspconfig.configs")

if not configs.satex then
  configs.satex = {
    default_config = {
      cmd = { "satex", "lsp" },
      filetypes = { "tex", "plaintex" },
      root_dir = lspconfig.util.root_pattern("satex.yaml", ".git"),
      single_file_support = true, -- also a file outside a project
    },
  }
end
lspconfig.satex.setup({})
```

With Neovim's built-in client (`vim.lsp.config`, 0.11+) instead of `lspconfig`:

```lua
vim.lsp.config.satex = {
  cmd = { "satex", "lsp" },
  filetypes = { "tex", "plaintex" },
  root_markers = { "satex.yaml", ".git" },
}
vim.lsp.enable("satex")
```

### TeXstudio

TeXstudio cannot talk to a language server, but it shows the problems in the LaTeX log. `satex lint --format texlog` writes findings in the style of that log: errors as `! Package satex Error: …` with `l.⟨line⟩`, the rest as `Package satex Warning: … on input line ⟨line⟩.` Append them to the log after compiling and let TeXstudio show the log. Under *Options → Configure TeXstudio → Build*, set *Build & View* to

```text
txs:///compile | sh -c "satex lint -f '?m.tex' --format texlog >> '?m.log'; true" | txs:///view-log | txs:///view
```

TeXstudio runs commands without a shell and cannot redirect into a file, so the `sh -c` is needed. `?m` is the document's name without the added quotes of `%`, and `true` keeps TeXstudio from reporting a failed command when there are findings. On Windows use `cmd /c "satex lint -f ?m.tex --format texlog >> ?m.log"` (a name without spaces).

The findings then appear in the log panel and as error and warning marks in the editor.


