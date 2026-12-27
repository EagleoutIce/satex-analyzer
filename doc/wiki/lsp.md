<!-- generated from doc/src/wiki/lsp.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# Language Server

This page is about using SaTeX inside your editor, so that mistakes and help appear while you write. `satex lsp` is SaTeX's language server, the part that an editor talks to. An editor that speaks the Language Server Protocol (LSP) gets SaTeX's findings while you type, hovers, completion, go to definition, rename and more. For ready-made setups see [VS Code](vscode.md) and [IntelliJ](intellij.md). To show all this, SaTeX runs your document as LaTeX would, without making a PDF, and answers from what happened in that run ([how SaTeX works](how-satex-works.md#11-lints-queries-and-editor-features)).

```sh
satex lsp                    # stdio, the default every editor client speaks
satex lsp --port 9257        # TCP instead, bound to 127.0.0.1
SATEX_LSP_TOKEN=secret satex lsp --port 9257 --host 0.0.0.0
```

A client connected over TCP can read and write files as you. Every TCP client therefore has to send a secret as `initializationOptions.token`. You set it in `SATEX_LSP_TOKEN`, and you must do so if other machines can reach the address. On `127.0.0.1` without the variable, SaTeX makes a new secret at each start and prints it on stderr.

## While you type

An editor asks for answers all the time, also while your file is half written. This section says what you can expect while SaTeX is still working.

- A document is analyzed again `lsp.debounce_ms` after your last edit. An edit late in a long document only runs again what comes after it, with the same result as analyzing everything. If you undo an edit, nothing runs.
- Like `latexmk`, an analysis repeats the run until cross-references and the bibliography are settled.
- While an analysis is going on, hovers, completion, signature help, color boxes and code lenses answer from the last finished one. A request someone waits for (completion, hover, signature help, definition, code action, start of a rename) is answered within `lsp.answer_ms`, even while SaTeX builds something slow such as the LaTeX kernel for the first time. Then:
    - Completion offers what it offered before, the names from the last run and the words of your text. It says the list is incomplete, so the next key asks again.
    - A hover shows the last answer for that command.
    - A code action first gives the fixes already known and adds package loads if they are ready in time.
    - Rename says that the document is still being analyzed. The other requests give no answer.
- A missing command is marked right away. To find the package that provides it, SaTeX tries loading candidates on the side while it is idle, then updates the findings with the suggested `\usepackage`. A code action on the file asks for this at once.
- A hover over a finding also explains its rule: number, severity, category, summary, explanation and sources.
- `\input` reads the unsaved text of other open files.

**Main files.** A large document has several files, and SaTeX has to know which one they belong to. A file is analyzed as part of the main document that reads it (a file without `\documentclass` is one that another file reads). A file that no document reads gets the information finding `unreachable-file` and is analyzed on its own, after the preamble of a main document. A file that a document names but never reaches, for example because a brace left open swallowed the rest, gets `unread-document`, which is also shown on the main file.

**Changes on disk.** What the server says depends on your open files, the files the analysis read or looked for, your TeX installation, the folder's contents and the `satex.yaml` of the main file's folder. A change to any of them starts the analysis again. The server asks the editor to report changed files and also checks itself every `lsp.files_check_ms`. A package you install is found without restarting the server.

**Style prompt.** SaTeX can offer to turn off a style rule that you break on purpose. If your own files break one style rule at least `lints.style-prompt.min_findings` times, the server asks once per session whether to turn the rule off (through `window/showMessageRequest`, so any editor can show it):

- *Yes, turn it off* adds the rule to `lint_off+` in your project's `satex.yaml` (created if needed) and removes its findings.
- *Show first* jumps to the first place and asks again.
- *No* asks again in the next session.
- *Never ask* adds it to `lints.style-prompt.keep`.

`lints.style-prompt.enabled: false` turns the question off. `lints.style-prompt.categories` names the categories it may ask about. `satex lint --style` lists the same rules ([lint rules](lints.md#suppressing-findings)).

## Capabilities

This table lists what your editor can do once it is connected to SaTeX. Your editor decides which of these it shows.

| Feature | Request | What you get |
| --- | --- | --- |
| Diagnostics | `textDocument/publishDiagnostics` | the findings of [`satex lint`](lints.md) |
| Quick fixes | `textDocument/codeAction` | the [fixes](lints.md#quick-fixes) of a finding |
| Hover | `textDocument/hover` | what a command does, where it is defined and its arguments ([`query explain`](queries.md#explain)). On a citation key, its `.bib` entry |
| Signature help | `textDocument/signatureHelp` | the usage line of the command whose argument you are typing |
| Definition | `textDocument/definition` | where a name is defined, else found by searching the files |
| References | `textDocument/references` | where a name is used |
| Highlight | `textDocument/documentHighlight` | the other places of the name under the cursor in this file |
| Completion | `textDocument/completion` | commands, labels, citation keys, environments, files and option keys |
| Document symbols | `textDocument/documentSymbol` | sections, labels and names your document defines |
| Workspace symbols | `workspace/symbol` | macros, sections, labels and environments of your documents by name |
| Links | `textDocument/documentLink` | click `\usepackage{…}` or `\input{…}` to open the file that was read |
| Code lenses | `textDocument/codeLens` | a button above things such as tables, figures and TikZ pictures that opens their dialog |
| Rename | `textDocument/prepareRename`, `rename` | renames a command, environment, label or key everywhere |
| Linked editing | `textDocument/linkedEditingRange` | changing a `\begin` name changes its `\end` |
| Any query | `workspace/executeCommand` (`satex/query`) | the answer to a [query request](queries.md#json-requests). Without `file` it uses the open document |
| New document | `satex/templates`, then `satex/newDocument` (a request, or `workspace/executeCommand`) | project templates. `satex/newDocument` takes `{template, options}`, `{from}` (a GitHub URL, a zip URL, a local zip or folder) or `{files}` and returns the files, the main file, its header line and where the files came from. With `dir` it writes them there |
| Colors | `textDocument/documentColor`, `colorPresentation` | color boxes and a color picker ([color plugin](type-plugins.md#color)) |
| Dialogs | `satex/view` (`{textDocument, position}`) | dialogs from the [editor plugins](type-plugins.md), such as a color picker or a length converter |
| Hyphenation | `satex/hyphenate` (`{textDocument, words}`) | per word the characters before which TeX may hyphenate ([typesetting plugins](configuration.md#plugins)) |
| Math symbols | `satex/mathwidths` (`{textDocument, symbols, size}`) | per symbol `[width, height, depth, italic]` in em of its font (`size` 0 text, 1 script, 2 scriptscript), `null` where unknown |
| Font at a place | `satex/fontAt` (`{textDocument, path?, position, char?}`) | the font of the character before `position` (`char` if given): `{style, family, series, shape}`, where `style` lists what differs from the defaults (`bf it`). `null` if no character is set there |
| Line breaking | `satex/break` (`{textDocument, path, line, words, indent}`) | how the words break into lines: per line the word and character it ends before, whether at a hyphen, its glue ratio and order. `indent` is a box width in sp, or `true` for `\parindent` |

**Go to definition** still works if the analysis stopped before reaching the definition. The server then searches the files your document loads (`\input`, `\include`, `\usepackage` and so on, at most 200 files) for `\def`, `\newcommand`, `\NewDocumentCommand`, `\cs_new:Npn` and similar. A hover marks such a place as not reached by the analysis.

**Rename** renames every name that one declaration creates. Renaming the counter from `\newcounter{step}` also renames `\c@step`, `\thestep`, `\p@step`, `\cl@step`, `\theHstep` and every `{step}`. Renaming an environment from `\newenvironment{note}` also changes `\begin{note}` and `\end{note}`. It refuses, and names the place, if the new name is taken, a file must not be changed, or a command builds the name in a way whose spelling SaTeX cannot find.

## Custom messages

This section is for people who write an editor client. The server has a few messages of its own, all starting with `satex/`. Standard editors ignore them. The [VS Code extension](vscode.md) and the playground use them. Requests are answered from the last finished analysis unless said otherwise.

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

## Completion

Completion offers what fits at the cursor: commands, labels, files or keys.

| Where you type | What is offered |
| --- | --- |
| after `\` | the commands defined at that point, with their arguments next to the name (`[⟨options⟩]{⟨label⟩}`). Accepting one gives a tab stop for each required argument, signature help and the command's description |
| after `\` or `\begin{` with 3 letters | also, below those, commands of packages you have not loaded. Accepting one adds the `\usepackage` (`completion.unloaded`) |
| after `\` in math | math commands first (`$…$`, `\(…\)`, `\[…\]`, `completion.math_environments`). A command counts as math if it raises an error in a paragraph but not in a formula |
| after `\` in text | a math command is put into math, with the cursor inside: `\(\sum\)`, or `$\sum$` without a LaTeX kernel or in a file that uses `$` (`conventions.math.inline`). Turn this off with `completion.wrap_math: false` |
| `\begin{` | environment names |
| the argument of a reference or citation | the document's labels or citation keys. `\ref{` never offers citations |
| the argument for a file | matching files of the right kind, from your project and the installation |
| a length or number (`\setlength{\`) | names that hold such a value first |
| a key list (`\pgfkeys{`, `\tikzset{`, `\keys_set:nn`) | the keys that exist there, `key=` followed by its choices or `true`/`false` |
| package options | the package's options. Those that need another engine come last |

What is offered depends on what the argument at the cursor is for. SaTeX learns that from how your document's commands were used, from the body of your own commands, and from a built-in list for kernel and common package commands that you do not redefine. So after `\newcommand\secref[1]{\ref{sec:#1}}`, typing `\secref{` offers `intro` for the label `sec:intro`, even before `\secref` is used. A command your document never calls is tried once on test input, apart from your document, so `\usetikzlibrary{` offers libraries before you load any. Nothing is offered in comments, in verbatim text or where you define a new name (`\label{`).

For client authors: each command item has `data` with `args` (letters such as `m` or `som`), `math` and a one-line `doc`, and `data.wrap` holds the math delimiters.

Hovers, signature help and the completion list also show the [type](domains.md#argument-types) of each argument, as in `\setlength{⟨skip register⟩}{⟨glue⟩}`. A hover adds a short explanation of the command (for example `\\` as a line break, `\hfill`, `\vspace` or `\rule`) and of the kinds of value it reads (glue, dimen, number, box).

### Where the description in a hover comes from

When you hover over a command, SaTeX shows what it is for. You can make it say something about your own commands too.

The description comes from documentation, or SaTeX says that it found none. The editor and the website look in the same places. The first one that has an answer wins:

1. SaTeX's own description of primitives and kernel commands. For engine primitives, the engine's manual comes first if it is installed.
2. The manual of each package that defines the command, starting with the first: a `\DescribeMacro` paragraph, a `\begin{macro}` section, an l3doc `function` block or a pgf `command` block. Only running text counts, not a change note or a bare usage line.
3. For a copy made with `\let\a\b`, the description of `\b`. The hover says `as \b`.
4. The manual of any loaded package that describes the name, unless LaTeX itself defines it.
5. The kernel's manual for a name that LaTeX defines.
6. The comment right above the definition, or at the end of its line. A line such as `% #1: the text to box` describes an argument.

For a command that your own files define, no package manual is used. If nothing answers, the hover says `No documentation found`, lists where it looked and gives `Defined at file:line`. The usage line names each argument as the manual writes it, else by its type, else by its position (`⟨arg2⟩`). A default value is shown as a hint (`[⟨number⟩ = 0]`). The hover names the package a command comes from and says if another one redefines it. A command that a package only copies with `\let` (tikz-timing's `\draw`) counts for the loaded package whose manual describes it and whose code defines it (TikZ).

A comment above your definition becomes its description:

```tex
% Draws a frame around its argument.
% #1: the text to box
\newcommand{\mybox}[1]{\fbox{#1}}
```

Hovering over `\mybox` then shows this sentence, and describes its argument as "the text to box".

A hover also shows the definition that applies at the cursor first and the others under `More definitions`. On `\bibliographystyle` and biblatex's `style=` it shows the style file and what it does.

## Configuration

These settings change how the server is reached and how long it waits after you type.

```yaml
lsp:
  # port: 2087       # unset: stdio. A number switches to TCP.
  host: 127.0.0.1    # interface `port` binds to
  debounce_ms: 100   # quiet time after an edit before analyzing again
  pause_ms: 10       # how long a run goes on before requests answer from the last one
```

`--port` and `--host` override these for one start. Settings named `completion.*` control completion. The [configuration page](configuration.md) describes the whole file.

## Editor setup

Connect your editor here if there is no ready-made extension for it. All it has to do is start `satex lsp`.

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

You can also see the findings in TeXstudio, although it cannot talk to a language server. It shows problems from the LaTeX log. `satex lint --format texlog` writes findings in the style of that log: errors as `! Package satex Error: …` with `l.⟨line⟩`, the rest as `Package satex Warning: … on input line ⟨line⟩.` Append them to the log after compiling and let TeXstudio show the log. Under *Options → Configure TeXstudio → Build*, set *Build & View* to

```text
txs:///compile | sh -c "satex lint -f '?m.tex' --format texlog >> '?m.log'; true" | txs:///view-log | txs:///view
```

TeXstudio runs commands without a shell and cannot redirect into a file, so the `sh -c` is needed. `?m` is the document's name without the added quotes of `%`, and `true` keeps TeXstudio from reporting a failed command when there are findings. On Windows use `cmd /c "satex lint -f ?m.tex --format texlog >> ?m.log"` (a name without spaces).

The findings then appear in the log panel and as error and warning marks in the editor.

