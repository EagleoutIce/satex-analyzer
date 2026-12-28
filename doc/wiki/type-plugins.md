<!-- generated from doc/src/wiki/type-plugins.md.in by satex-doc; do not edit -->

# Editor plugins

Point at `red` in `\textcolor{red}{…}` and a color picker is there. Point at `12pt` and you get a unit converter. Click "Edit table…" above a `tabular` and a grid opens. This also works for your own commands: after `\newcommand{\note}[2]{\textcolor{#1}{#2}}`, the first argument of `\note` gets the color picker.

To turn one of these helpers off, set `enabled: false` under its name in `satex.yaml`, such as `type_plugins.color.enabled: false` ([all settings](configuration.md#plugins)). `l3build` is set under `l3build:` instead.

<div class="plugin-tiles" data-plugin-tiles></div>

`satex query type-plugins --format json` lists them too, with which are on ([queries](queries.md)).

## How each editor shows the features

In the playground, `satex gui` and VS Code, dialogs open from a line above the code (a code lens), from a link in the hover or from the light bulb. In VS Code there is also `satex: Open Widget…`. Other editors show no dialogs but still get hover, completion and code actions. [Where each plugin works](#where-each-plugin-works) lists this per plugin.

## keys

Inside `[width=3cm, …]` or `\tikzset{…}`, completion lists the keys that the loaded packages and your own code define. Accepting a group of keys such as `/demo` inserts `/demo/` and lists what is below it. Hover on a key shows its default, where it was defined and, if a key is set twice, which value wins. The hover link "Edit keys…" opens the list.

## units

<picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/units-dark.png"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/units-light.png" alt="Lengths: the units plugin in the playground" width="640"></picture>

Hover `12pt` or `\textwidth` to see it in other units. A click on a value writes it into your source. TeX stores lengths as whole numbers of scaled points (65536 sp are 1pt), so a value in another unit can differ slightly, and the hover then says by how many sp. `type_plugins.units.units` chooses the units.

## color

<picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/color-dark.png"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/color-light.png" alt="Colors: the color plugin in the playground" width="640"></picture>

On a color name or a mix such as `red!40!blue`, hover shows the value in each color model and completion lists the defined colors with swatches. The picker writes `\color[HTML]{1F77B4}` where the command takes a model. Elsewhere, for example in a TikZ key, it adds a `\definecolor` to the preamble and writes the new name.

## language

After `language=` of listings and in `\begin{minted}{…}`, completion lists the languages. For minted it asks `pygmentize`, and without it offers a short built-in list. The [rule](lints.md) `unknown-code-language` reports a listings language that nothing defines.

## listing

Inside `lstlisting` and similar, LaTeX commands are [plain text](how-satex-works.md#1-characters), so SaTeX does not complete them there. Within an escape (`escapeinside`, `escapechar`, `mathescape`) it does.

## environment

On the name in `\begin{itemize}`, the code action "Change environment…" offers the other lists, such as `enumerate`, and changes `\begin` and `\end` together. Tables, centered blocks and floats work the same way, your own environments included.

## table

<a href="https://github.com/EagleoutIce/satex-analyzer/blob/main/doc/site/showcase/img/table-light.webm" title="Play the clip"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/table-dark.png"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/table-light.png" alt="Tables: the table plugin in the playground" width="640"></picture></a>

"Edit table…" above a `tabular`, `tabularx`, `array` or a table of your own opens a grid: cells, rows, columns, alignment, rules and `\multicolumn`. Rows you do not touch keep their text and comments. Two buttons rewrite the table to booktabs rules or to siunitx `S` columns. A package the result needs is added to the preamble.

## image

<a href="https://github.com/EagleoutIce/satex-analyzer/blob/main/doc/site/showcase/img/image-light.webm" title="Play the clip"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/image-dark.png"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/image-light.png" alt="Images: the image plugin in the playground" width="640"></picture></a>

"Edit image…" above `\includegraphics` lets you crop, rotate and resize, and writes the graphicx options (`trim`, `angle`, `width`). The order of the options matters: `angle=90,width=3cm` is 3 cm wide, `width=3cm,angle=90` is 3 cm high. The field *applies to* chooses between them. *Trim to content* cuts off empty margins. An `\includegraphics` inside a command of your own has no dialog.

A PDF figure is only shown if `pdftocairo` is installed.

## float

<picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/float-dark.png"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/float-light.png" alt="Float placement: the float plugin in the playground" width="640"></picture>

Hover `[htbp]` on a `figure` or `table` to read what each letter allows. "Edit placement…" switches the letters on and off. `H` (from the float package) cannot be combined with the others.

## tikz

<a href="https://github.com/EagleoutIce/satex-analyzer/blob/main/doc/site/showcase/img/tikz-light.webm" title="Play the clip"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/tikz-dark.png"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/tikz-light.png" alt="TikZ drawings: the tikz plugin in the playground" width="640"></picture></a>

"Edit drawing…" above a `tikzpicture` opens a canvas with the nodes where TikZ puts them. Drag them, connect them or delete them. With *Draw* (key D) you sketch a box, circle or arrow by hand. Statements you do not change stay as they are, and code the canvas cannot edit, such as `\foreach`, is shown read-only. You can also paste a Mermaid flowchart (`graph TD`) to get its nodes, and export one.

On a blank line, "Insert tikzpicture" and "New drawing" start a picture.

## forest

<picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/forest-dark.png"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/forest-light.png" alt="Trees: the forest plugin in the playground" width="640"></picture>

"Edit tree…" above a `forest` environment draws the tree. Drag a node onto the middle of another to make it a child, or onto its left or right third to make it a sibling. Paste an indented list to add it as a subtree. "Insert forest tree" on a blank line starts one.

## savebox

The code action "Store in a box" on a `\begin` saves the environment once in the preamble and writes `\usebox` in its place. Identical copies share the box. It refuses content that would be wrong when reused, such as a label or `\footnote`.

## history

A command does not do what you expect? "Definition history…" on it lists every place that defined or changed it, newest first, with what changed: `\def`, `\let`, `\renewcommand`, patches. Definitions that apply only in some conditional arm are listed with that condition.

## pretty

Set `type_plugins.pretty.enabled: true` to have hover show a definition with one statement per line and conditionals indented. It is off by default.

## overlay

Hover on `\only<2->{…}` in a beamer frame lists the slides that show the text. Completion offers the slide numbers inside `<…>`.

## frame

"Compile only this frame" above a beamer frame writes `\includeonlyframes{…}` into the preamble and gives the frame a label if it has none.

## page

<picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/page-dark.png"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/page-light.png" alt="Page layout: the page plugin in the playground" width="640"></picture>

"Page layout…" on `\documentclass` or a `geometry` command draws the page with margins, header, footer and margin notes, and writes your changes as `geometry` options. It also has:

- headers and footers, through fancyhdr or scrlayer-scrpage,
- columns, page color and binding offset,
- the font, color and numbering of headings,
- a new layout for only part of the document (`\newgeometry`),
- style sets, which save the headings and page color in your browser for another document.

With KOMA-Script's typearea you set `DIV` and `BCOR` instead of margins.

## class

"Class options…" on `\documentclass` lists the options the class declares, with the ones you use ticked. *Copy* gives you the resulting line, for example for a submission system. A style file that your project ships gets "Style options…".

## font

"Font and size…" on `\documentclass` changes the base size and the main font. With pdfLaTeX it swaps the font package, with LuaLaTeX and XeLaTeX it writes `\setmainfont`. `type_plugins.font.fonts` sets the fonts on offer.

## How dialogs write your LaTeX

Only what you change is rewritten. If the text changed since the dialog read it, the edit is refused. With `conventions.writing.macros: true`, inserted text that equals the body of one of your commands is written as that command: after `\newcommand{\model}{TinyNet}`, a dialog writes `\model` for `TinyNet`.

## Lists of all entries: glossary, bibliography, index and more

A list shows every entry of one kind, with search and sort, and editing a field changes your source. Open it with the "Manage …" line above the code, with `satex: Manage…` in VS Code, or type `manage glossary` in the playground.

### glossary

<picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/glossary-dark.png"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/glossary-light.png" alt="Glossary, index, bibliography: the glossary plugin in the playground" width="640"></picture>

The `glossary` list holds all `\newglossaryentry`, `\newacronym` and `\DeclareAcronym` entries. Unused ones are marked. To remove one that is still used, *Replace uses and delete* first points its uses at another entry.

### bibliography

The `bibliography` list shows the entries of your `.bib` files and edits them there. An entry can be deleted only if nothing cites it. A new entry gets the fields your bibliography style reads for its type.

### index

The `index` list shows every `\index` term with its places. You can rename a term in all calls at once, or change its sort key and page format.

### theorem

<picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/theorem-dark.png"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/theorem-light.png" alt="Theorems: the theorem plugin in the playground" width="640"></picture>

The `theorem` list ("Manage theorem-like environments…") shows each theorem environment, its counter and every use with its number. You can rename a kind, change its numbering or add a new one.

### labels

Do not remember a label? While completing `\ref{` or `\cref{`, choose "Browse all labels…". It shows each label with its number and caption and writes the one you pick.

### tagging

"Accessibility…" on `\DocumentMetadata` switches tagging on and sets the PDF standard, language and title. It lists packages that do not support tagging and each figure's alternative text.

### information

"Document information…" on `\title` or `\hypersetup` edits title, author and date, and the title, author, subject and keywords that PDF viewers show.

## Moving sections and inlining input files

On a heading, the code actions "Move section up" and "Move section down" swap it, with its subsections, with its neighbor. On `\input{file}`, "Inline file" replaces the command with the file's text. Neither has a setting.

## Edits that need no new analysis

Typing in a comment (`comment_edit`), adding a space where TeX already skips one (`whitespace_edit`) and typing on in a command name that is not defined yet (`typing`) show results at once, without a new analysis. The first two cannot change the result. The third is a guess, and SaTeX analyzes again when you pause (`type_plugins.typing.pause_ms`).

`satex compile --watch` likewise skips the build for an edit that pdfTeX would not read, such as in a comment (`compile.skip`).

## Where each plugin works

*full* means everything appears, *partial* that something is missing, and `-` that there is nothing to see. In IntelliJ the lines above the code appear but do nothing yet. TeXstudio shows findings only.

| Plugin | Features | Playground | satex gui | VS Code | IntelliJ | Neovim / LSP |
|---|---|---|---|---|---|---|
| `keys` | hover, complete, view | full | full | full | partial | partial |
| `units` | hover, complete, view | full | full | full | partial | partial |
| `color` | hover, complete, view, colors | full | full | full | partial | partial |
| `language` | hover, complete | full | full | full | full | full |
| `listing` | complete | full | full | full | full | full |
| `environment` | view | full | full | full | partial | partial |
| `table` | lens, actions, dialog | full | full | full | partial | partial |
| `image` | lens, actions, dialog | full | full | full | partial | partial |
| `float` | lens, hover, complete, dialog | full | full | full | partial | partial |
| `tikz` | lens, actions, view | full | full | full | partial | partial |
| `forest` | lens, actions, view | full | full | full | partial | partial |
| `savebox` | hover, actions | full | full | full | full | full |
| `history` | actions, view, hover | full | full | full | partial | partial |
| `glossary` | complete, view, manage, lens, hover | full | full | full | partial | partial |
| `bibliography` | view, manage, lens, hover | full | full | full | partial | partial |
| `index` | view, manage, lens, hover | full | full | full | partial | partial |
| `theorem` | view, manage, lens | full | full | full | partial | partial |
| `labels` | view, complete | full | full | full | partial | partial |
| `overlay` | hover, complete | full | full | full | full | full |
| `frame` | actions, view, lens | full | full | full | partial | partial |
| `page` | lens, hover, view | full | full | full | partial | partial |
| `font` | lens, actions, view | full | full | full | partial | partial |
| `pretty` | hover | full | full | full | full | full |
| `tagging` | lens, manage, hover | full | full | full | partial | partial |
| `information` | lens, manage, hover | full | full | full | partial | partial |
| `class` | lens, view | full | full | full | partial | partial |
| `comment_edit` | reuse | - | - | - | - | - |
| `whitespace_edit` | reuse | - | - | - | - | - |
| `typing` | reuse | - | - | - | - | - |
| `l3build` | build | - | - | - | - | - |
