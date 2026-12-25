<!-- generated from doc/src/wiki/lsp.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# Language Server

What `satex lsp` serves, how it decides what to offer and how to start it. For ready-made clients see [VS Code](vscode.md) and [IntelliJ](intellij.md). It serves the Language Server Protocol on top of the existing lints and queries, which read one run of the document ([how SaTeX works](how-satex-works.md#11-results)): diagnostics from [lint](lints.md), hover and definitions from [`explain`](queries.md#explain), completion from [`scope`](queries.md#scope), and any [query request](queries.md#json-requests) through `workspace/executeCommand`.

```sh
satex lsp                    # stdio, the default every editor client speaks
satex lsp --port 9257        # TCP instead, bound to 127.0.0.1
SATEX_LSP_TOKEN=secret satex lsp --port 9257 --host 0.0.0.0
```

A client on TCP can read and write files as you. An address other machines reach therefore needs a secret in `SATEX_LSP_TOKEN`, which the client sends as `initializationOptions.token`. On `127.0.0.1` it is optional.

**How it runs.**

- Edits arrive as changed ranges (incremental sync). A document is re-analyzed `lsp.debounce_ms` after its last edit.
- The run resumes from the last checkpoint whose input is unchanged. An edit late in the document runs again only what follows it, with the same result as a full run.
- An edit taken back runs nothing. The server keeps the run before the last one and answers with it while every file that run read is unchanged.
- Each analysis is the whole build (latexmk-style). Its `.aux` and `.bbl` stay for the next one. Queries and the playground read that one analysis.
- While a run or its lint rules go on, hover, completion, signature help, widgets, colors, lenses and inlay hints answer from the last analysis, at most `lsp.pause_ms` later. Work that cannot stop that often is named: with `-vv` the server notes each stretch of 0.1 s or more without a pause and the two places it lay between.
- An answer someone waits for comes within `lsp.answer_ms`, whatever keeps the server busy (a kernel built for the first time, another process's build). This holds for completion, hover, signature help, definition, code actions and the start of a rename. After that time, what is known answers and the server drops the question:
    - A completion lists the lists given before, the names of the last run and the words of the text. It says that it is not complete, so the next key asks again.
    - A hover shows the command's last card.
    - A code action first gives the fixes known and adds the loads of missing names if the trials end in time.
    - A rename says that the document is still being analyzed. The others answer with nothing.
- A missing name is marked at once. Which package gives it takes trial documents: once the server is idle it runs them, those of all names together, and publishes the findings again with the loads to add. A newer edit stops the trials, and those made stand. A code action on the file asks for them right away.
- Each request is answered on its own. A request that waits for the run, such as a code action or a rename, holds no other.
- A hover over a finding adds its rule's card: number, severity, category, summary, explanation and sources.
- `\input` sees the unsaved text of other open documents. A file without `\documentclass` is analyzed as part of the document that reads it.

**Style prompt.** When a project's own files break one style rule at least `lints.style-prompt.min_findings` times, the server asks once per session through `window/showMessageRequest`, so any client can answer. *Yes* adds the rule to `lint_off+` in the project's `satex.yaml` (made if missing) and takes its findings off at once. *No* asks again in the next session. *Never ask* adds it to `lints.style-prompt.keep`. `lints.style-prompt.enabled: false` turns the prompt off, and `lints.style-prompt.categories` names the categories a project may call its style. `satex lint --style` lists the same rules (see [lints](lints.md#suppressing-findings)).
## Capabilities

| Feature | Request | Backed by |
| --- | --- | --- |
| Diagnostics | `textDocument/publishDiagnostics` | `satex lint --format lsp` |
| Quick fixes | `textDocument/codeAction` | the [fix edits](lints.md#quick-fixes) of a finding |
| Hover | `textDocument/hover` | `satex query explain`, on a citation key its `.bib` entry |
| Definition | `textDocument/definition` | `satex query explain`, else a source scan |
| References | `textDocument/references` | `satex query expansions`/`occurrences` |
| Completion | `textDocument/completion` | `satex query scope`, labels, citation keys, environments, files, stored pgfkeys/l3keys |
| Document symbols | `textDocument/documentSymbol` | sections, labels, document-defined names |
| Rename | `textDocument/prepareRename`, `rename` | `satex query definitions`/`expansions`/`occurrences` |
| Linked editing | `textDocument/linkedEditingRange` | a `\begin` name and its `\end`, paired by nesting in the open text |
| Any query | `workspace/executeCommand` (`satex/query`) | a [query request](queries.md#json-requests). Without `file` it reads the open document |
| New document | `satex/templates`, then `satex/newDocument` (a request, or `workspace/executeCommand`) | the project templates. `{template, options}`, `{from}` (a GitHub URL, a zip URL, a local zip or folder) or `{files}`: the project's files, its main file, its header line and where its files came from. With `dir` it writes them there |
| Colors | `textDocument/documentColor`, `colorPresentation` | the [color plugin](type-plugins.md#color) |
| Dialogs | `satex/view` (`{textDocument, position}`) | the [editor plugins](type-plugins.md)' views: a color picker, a length converter |
| Hyphenation | `satex/hyphenate` (`{textDocument, words}`) | per word the characters a hyphen may precede, from the last run's tables ([typesetting plugins](configuration.md#plugins)) |
| Math symbols | `satex/mathwidths` (`{textDocument, symbols, size}`) | per symbol `[width, height, depth, italic]` in em of its font, from the run's math codes and family fonts (`size` 0 text, 1 script, 2 scriptscript), `null` where not known |
| Font at a place | `satex/fontAt` (`{textDocument, path?, position, char?}`) | the font the run set the character before `position` in (`char` when given): `{style, family, series, shape}`, `style` its family, series and shape among the defaults (`bf it`), `null` where the run set no such character |
| Line breaking | `satex/break` (`{textDocument, path, line, words, indent}`) | the lines the words break into: per line the word and character it ends before, whether at a hyphen, its glue ratio and order. `indent` is a box in sp, or `true` for `\parindent` |

**Roots.** A file is analyzed through the root document that reads it. A file no root reads gets an information diagnostic `unreachable-file`. It is then read after a root's preamble, apart from that root's results. A file the root names, though its run never came to it (an open brace took the rest), gets `unread-document` instead, on the root as well.

**Files on disk.** What the server says depends on the open buffers, the files its runs read or looked for, the installation's trees, the folder's contents and the `satex.yaml` of the root's own folder, as `satex lint` takes them. A change to any of them runs the documents again, without an edit or a restart. The server asks a client that can tell of changed files to do so, and looks itself every `lsp.files_check_ms`. The trees are asked only while the server is idle, so an installed package is found without a restart and no key waits for the look.

**Definition fallback.** When the run stopped before a later file defines a name, the server scans the sources: breadth-first through `\input`, `\include`, `\usepackage`, … (at most 200 files), looking for `\def`, `\newcommand`, `\NewDocumentCommand`, `\cs_new:Npn` and relatives. Hover marks such a site as not reached.

**Rename** moves every name one declaration made: `\newcounter{step}` renames `\c@step`, `\thestep`, `\p@step`, `\cl@step`, `\theHstep` and every `{step}` use. `\newenvironment{note}` renames `\begin{note}`/`\end{note}` too. It is refused, with the site named, when a new name is taken, a file may not be edited, or a built name has no spelled site.

### Custom messages

Besides standard LSP, the server speaks a few `satex/` messages. Standard clients ignore them. The [VS Code extension](vscode.md) and the playground use them. A request is answered from the last finished run unless it says otherwise.

| Request | Params | Answer |
| --- | --- | --- |
| `satex/typeset` | `{textDocument}` | the paragraphs the document's own files set, as rows ([`typeset`](queries.md#typeset)) |
| `satex/commandText` | `{textDocument, …}` | what a control word typesets alone: its characters, kerns and raised or lowered boxes ([typesetting plugins](configuration.md#plugins)) |
| `satex/written` | `{textDocument}` | per file the build wrote: `{name, texts, runs}`, the possible texts and the text of each run |
| `satex/caches` | `{textDocument}` | lines for the timing pop-up: the run's size, the slowest files, limits hit, lint rule times, cache use |
| `satex/holds` | `{file, built, now, others?}` | the incremental plugin that proves a build of the text `built` gives what the text `now` gives, else `null`. `others` maps each other file's path to its text |
| `satex/dialog` | `{textDocument, position}` | the state of the table or image dialog at the position, or `null` |
| `satex/dialogApply` | `{textDocument, kind, range, state, op}` | the edit a dialog writes. `kind: "snapshot"` with `nodes` prints widget nodes instead. With `later: true` the answer holds the text alone. Its `later` is what a second request (`loads`) needs to choose the packages. `again: true` says that something newer came first, so ask once more |
| `satex/style` | `{code, answer}` | records the answer to a style prompt in `satex.yaml` (`off` or `keep`). Also a `workspace/executeCommand` |

The three `workspace/executeCommand` commands are `satex/query`, `satex/style` and `satex/newDocument`.

| Notification | Direction | Params |
| --- | --- | --- |
| `satex/status` | server to client | what the engine is doing now: `text` (empty when idle), and as known `phase` (`format`, `package`, `preamble`, `document`, `lint`, `probe`), `file`, `line`, `files`, `lines`, `ms`, `paths`, `run`, `runs`. A status bar shows `text` |
| `satex/runInfo` | server to client | how incremental a run was: `{uri, version, ms, resumedLine, ranSteps, steps, placedSteps}` |
| `satex/settled` | server to client | `{uri, diagnostics, version}`: the findings of an unfinished run that no later run changes, also the early provisional ones ([lints](lints.md#early-findings)). `publishDiagnostics` stays for complete results |
| `satex/styleCandidates` | server to client | `{candidates}`: the rules that may be the project's style, for the prompt above |
| `satex/typesetRows` | server to client | rows of the Typeset view while a run goes on and once it ends: `{uri, version, rows, part, more}`. A `preview` marks rows a later set replaces, `serial` a final set. `keep` and `base` say that the first `keep` rows of the set `serial = base` stand, `patch` replaces a paragraph of it. Sent only for the document named by `satex/analyze` `typeset` |
| `satex/analyze` | client to server | `{first?, typeset?, files?}`. `first`: analyze this document before the others. `typeset`: send its rows early. `files: true`: files outside the documents changed, and only documents whose run read or missed one of them run again. A document that has run goes again only when this asks: questions before it are answered from the last run. Used by the playground |
| `satex/more` | server to client | other documents, or work for a quiet moment (the arguments of the commands offered first), still wait for a `satex/analyze` of their own. Playground only |

### Completion

| Context | Offers |
| --- | --- |
| after `\` | commands in scope: the signature beside the name (`[⟨options⟩]{⟨label⟩}`), a tab stop per argument named by its type (an optional one with its brackets), the signature help once accepted, the command's card as documentation. `data` carries `args` (`m`, `som`), `math` and a one-line `doc` |
| after `\` or `\begin{` with 3 letters | below the names in scope, those of packages not loaded yet (the installation's index), each with the `\usepackage` it adds as `additionalTextEdits` (`completion.unloaded`) |
| after `\` in math | math commands first (`$…$`, `\(…\)`, `\[…\]`, `completion.math_environments`): a command is math when a call of it in a paragraph raises an error and the same call in a formula raises none |
| after `\` in text | a math command's edit sets it in math, the caret inside: `\(\sum\)`, or `$\sum$` without a LaTeX kernel or in a file that uses `$` (`conventions.math.inline`). The text is offered when the run read the cursor's surroundings as text. `data.wrap` holds the delimiters. Off with `completion.wrap_math: false` |
| `\begin{` | environment names |
| a reference or citation argument | the document's labels or keys, by the argument's key kind (`\ref{` never offers citations) |
| a file argument | matching files of its kind, the project's and the installation's |
| a quantity argument (`\setlength{\`) | names holding a fitting quantity first |
| a key list (`\pgfkeys{`, `\tikzset{`, `\keys_set:nn`) | stored keys of the path or family, `key=` then its choices or `true`/`false` |
| package options | what the package's `\DeclareOption*` hands on, packages needing another engine come last |

Completion and hover ask one query, the **type at the cursor**. It uses what the run found out: how TeX read the text, and what kind of name a `\csname` built from it (`r@` a label, `pgf@sh@ns@` a node, `\color@` a color). For text the run has not read yet, it takes the role of the argument the cursor is in. The names offered are those of the most precise type found: labels, citation keys, colors, nodes and anchors, files and libraries, keys, units after a number. Nothing is offered in a comment, in verbatim text, or where the text defines a name (`\label{`). A command the run never called is probed once with a marker in each argument, so `\usetikzlibrary{` completes libraries before any library is loaded.

An argument's purpose, its **role**, decides the offer. Roles come from, in order: what the run saw calls do, the command's own body (through any number of wrappers, with literal prefixes), and a seed table for kernel and common package commands the project does not redefine. So `\newcommand\secref[1]{\ref{sec:#1}}` completes `intro` for the label `sec:intro` before it is ever used.

Each argument also has a **type** ([`Ty`](domains.md#argument-types)), shown in hover, signature help and the completion's usage line: `\setlength{⟨skip register⟩}{⟨glue⟩}`. A hover adds a short explanation from the built-in knowledge text: of the command itself (`\\` as a line break, `\hfill`, `\vspace`, `\rule`, …) and of the quantities it reads (glue, dimen, number, box).

### Where a card's text comes from

A card shows only what the documentation says about the name. One list of sources serves the editor's hover and the site's cards. The first source that has an answer wins:

1. The built-in description table for primitives and the kernel's user commands.
2. The manual of each package that defines the name, the first definer first: a `\DescribeMacro` paragraph, a `\begin{macro}` section, an l3doc `function` block, a pgf `command` block. Only prose counts: a `\changes` note, a usage line or a fragment never stands in for a description.
3. For an alias (`\let\a\b`), the documentation of the name it copies. The card says `as \b`.
4. The manual of any loaded package that documents the name, unless the format defines it.
5. The kernel's manual for a name the format defines.
6. The comment block right above the definition, or the comment that ends its line. `% #1: the text to box` names the argument.

When none of them has an answer, the card says `No documentation found`, the sources it tried and `Defined at file:line`. The usage line names each argument by the documentation's syntax line, else by the type the run gives it, else by its place (`⟨arg2⟩`). A default is a hint (`[⟨number⟩ = 0]`), never the label. The `from` chip names the package that owns the name: the format, else the first package that defines it. A package that redefines it shows as `redefined by`. A name another package only `\let`s (tikz-timing's `\draw`) belongs to the loaded package whose manual documents it and whose source defines it (TikZ).

A comment above the definition becomes its card:

```tex
% Draws a frame around its argument.
% #1: the text to box
\newcommand{\mybox}[1]{\fbox{#1}}
```

Hover over `\mybox` shows `\mybox{⟨the text to box⟩}`, from `mypackage`.

### Hover extras

- A command with several definitions shows the one in force at the cursor, the rest under `More definitions`.
- `\bibliographystyle` and biblatex's `style=` show the style file and what it does.

## Configuration

```yaml
lsp:
  # port: 2087       # unset: stdio. A number switches to TCP.
  host: 127.0.0.1    # interface `port` binds to
  debounce_ms: 100   # quiet time after an edit before re-analyzing
  pause_ms: 10       # how long a run goes on before requests answer from the last one
```

`--port` and `--host` override these for one run. What completion offers is set under `completion.*`. The rest of the file is described on the [configuration page](configuration.md).

## Editor setup

### VS Code (generic client)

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

```lua
local lspconfig = require("lspconfig")
local configs = require("lspconfig.configs")

if not configs.satex then
  configs.satex = {
    default_config = {
      cmd = { "satex", "lsp" },
      filetypes = { "tex", "plaintex" },
      root_dir = lspconfig.util.root_pattern("satex.yaml", ".git"),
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

TeXstudio has no LSP client. It reads the LaTeX log, so `satex lint --format texlog` writes findings in that form: errors as `! Package satex Error: …` with `l.⟨line⟩`, the rest as `Package satex Warning: … on input line ⟨line⟩.` Append them to the log after compiling, then let TeXstudio show the log. Under *Options → Configure TeXstudio → Build*, set *Build & View* to

```text
txs:///compile | satex lint -f %.tex --format texlog >> %.log | txs:///view-log | txs:///view
```

The findings then appear in the log panel and as error and warning marks in the editor.

