<!-- generated from doc/src/wiki/type-plugins.md.in by satex-doc; do not edit -->

# Editor plugins

This page shows the helpers that SaTeX offers in your editor, and where each one appears. An editor plugin is a small tool that appears where it fits: a color picker on a color, a converter on a length, a table editor on a table. Most plugins are tied to a type, that is, the kind of thing a piece of text stands for: a color, a length, a file name, a label. Such a plugin appears wherever the document has text of its type.

SaTeX finds the type by running the document and watching what the commands do with their arguments ([where types come from](how-satex-works.md#6-unknown-values)), not by looking at a command's name. So a command of your own that takes a color gets the color picker with no setup. [Argument types](domains.md#argument-types) lists the types. To add a plugin, see [Writing an editor plugin](writing-type-plugins.md).

Each plugin has a block under `type_plugins:` in `satex.yaml`, and `enabled: false` there turns it off. The only exception is `l3build`, which reads a package bundle's build file and is set under `l3build:`. The list of plugins sorts them into groups: `widget` (dialogs and pickers), `hover` (the box you see when you point at text), `completion`, `incremental` (skips a new analysis after an edit that cannot change the result) and `build` (reads the build file of a project). All settings are listed in [configuration](configuration.md#plugins).

The tiles show the plugins by group. Each links to its section below and, where the playground has an example, to a demo.

<div class="plugin-tiles" data-plugin-tiles></div>

The same list is available on the command line with `satex query type-plugins --format json` (see [queries](queries.md)). For each plugin it says whether it is on, which editors show it and, as `places`, how many lenses (buttons above a line), color swatches and inlay hints it has in the main file.

## How each editor shows the features

The same plugin looks a little different in each editor, and this table says where to find it.

The first column names a feature a plugin can have. The other columns say what you see of it in each editor. The LSP column is only of interest if you connect another editor: LSP (Language Server Protocol) is how editors talk to SaTeX, and the column names the messages.

Some words in the table: a code action is a change the editor offers in its light bulb menu. A lens (code lens) is a clickable line of text above a line of code. The gutter is the margin beside the line numbers. A hover card is the box that appears when you point at text.

| Feature | LSP | Playground | VS Code | Other clients |
| --- | --- | --- | --- | --- |
| hover | `textDocument/hover` | hover card | hover | hover |
| complete | `textDocument/completion` | completion | completion | completion |
| actions | `textDocument/codeAction` at the cursor | the context menu's Refactor submenu | light bulb | code actions |
| view (a dialog) | `satex/view` | a dialog, first in the context menu and as hover card buttons | a panel beside the editor (light bulb or `satex: Open Picker, Converter or Drawing Here`) | the actions and the hover instead |
| lens | `textDocument/codeLens` | a mark in the gutter. With `playground.lenses: true`, also a button above the line | a code lens | a code lens |
| colors | `textDocument/documentColor`, `colorPresentation` | swatches, a click opens the picker | the native color picker | swatches where supported |
| dialog (table, image, float) | `satex/dialog`, `satex/dialogApply` | a button above the line, a link in the hover | a code lens and a panel beside the editor (`satex: Edit Table or Image…`) | the code actions with their defaults |
| manage (a [list of all entries](#lists-of-all-entries-glossary-bibliography-index-and-more)) | `satex/view` with `plugin`, no `position` | the `manage` command | `satex: Manage…` | no menu for the whole list |

## keys

Many packages take settings as `key=value` lists, and this plugin helps you find the right key without opening the manual.

A key list is a list of `key=value` settings, such as `[width=3cm, draft]`. This plugin works in the key lists that pgfkeys (used by TikZ), l3keys (from LaTeX3), kvoptions and xkeyval read, and in package options. It knows the keys that the packages' own code [defines while the document runs](how-satex-works.md#4-execution), including yours.

- Completion opens after `{`, `[`, `,` or `=` before you type anything. A family is a group of keys with a common path, such as `/demo`. Accepting one inserts `/demo/` and lists its keys (setting `type_plugins.keys.family_continue`).
- Hover shows what kind of key it is, its initial or default value, where it was defined and the comment next to the definition.
- When a list sets a key twice, hover says which value wins. keyval runs the keys in order, so the later one wins.
- "Edit keys…", a link in the hover, opens a list of the same keys. Choosing one writes it at the cursor.

## units

This plugin converts lengths for you, so you can see how big `12pt` is in centimeters and switch the unit.

<picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/units-dark.png"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/units-light.png" alt="Lengths: the units plugin in the playground" width="640"></picture>

This plugin works on a length written in the source (`12pt`, `-2.5cm`) and on a length register (a variable that holds a length, such as `\textwidth`). For a register it shows the value at the end of the document, or a range if the value depends on something SaTeX does not know.

TeX stores every length as a whole number of scaled points (sp, 65536 sp are 1pt). Hover shows the length in sp and in every unit listed in `units` except the one you wrote. It also shows `em` and `ex`, which depend on the font (about the width of an M and the height of an x), when SaTeX knows the sizes of the current font. Clicking a unit rewrites the length in your source. A rounded number in another unit may not give the same number of sp: the hover marks a conversion *exact* if it does, and otherwise says by how many sp it is off. It writes as few decimals as are exact, with at most `decimals`.

Completion offers the units after a number. The dialog is a converter: type a value in any unit, then click a unit to write it.

## color

This plugin shows what a color looks like and lets you pick another one.

<picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/color-dark.png"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/color-light.png" alt="Colors: the color plugin in the playground" width="640"></picture>

This plugin works on a color name, or on a mix in the notation of the xcolor package, such as `red!40!blue` (40% red, 60% blue). It also works in your own commands that pass an argument on to a color command: after `\newcommand{\note}[2]{\textcolor{#1}{#2}}`, the first argument of `\note` is a color.

- Completion lists the colors defined at that place, newest first, each with a swatch.
- Hover shows the value in each color model the document can write. A model is a way to give a color as numbers or a code: `HTML`, `rgb`, `RGB`, `cmyk`, `gray` and `hsb` with xcolor, only `rgb`, `cmyk` and `gray` with the simpler color package. A mix is computed in rgb, as xcolor does it. Other notations, such as `-red` (the complement of red), get no value.
- On a `\definecolor`, a code action converts the color to another model.

The picker has a square for saturation and brightness, a hue strip, the value in each model and the colors defined at that place. The text it writes depends on where you are:

- In the first argument of an xcolor command (`\color`, `\textcolor`, `\colorbox`) it writes the value in place: `\color[HTML]{1F77B4}`.
- Elsewhere (a TikZ key, a command without a model argument, or without xcolor) it adds `\definecolor{mycolor}{…}{…}` before `\begin{document}` and writes the name. If no color package is loaded, it adds `\usepackage{xcolor}` too.

VS Code's own color picker writes the same.

## language

This plugin completes the language names for source code listings, which are easy to misspell.

This plugin works where you name the programming language of source code. listings and minted are two packages that print source code. With listings you write `language=` or `alsolanguage=` (which adds a second language). minted colors the code with the program Pygments, and you give it the name of a Pygments lexer, that is, its rules for one language (`\begin{minted}{python}`, `\mintinline`, `\inputminted`, `\newminted`).

- For listings, completion offers the languages the document defines (`\lstdefinelanguage`) and those in the files of `\lstlanguagefiles`, dialects as `[LaTeX]TeX`.
- For minted, it offers the lexers that the program `pygmentize -L lexers` reports. If there is no such program, or you set `type_plugins.language.pygmentize` to empty, it offers a short built-in list. The document's own languages come first.
- Completion and hover say where each language is defined.
- The [lint rule](lints.md) `unknown-code-language` reports a listings language that nothing defines. It is a warning when SaTeX could read the language files, and only a note, which is less urgent, when it could not.

## listing

This plugin keeps LaTeX help out of source code listings, where it would be wrong.

In a listing such as `lstlisting`, LaTeX commands are [plain text](how-satex-works.md#1-characters), so SaTeX offers no LaTeX completion there. Completion offers only the sequences that the listing's `literate=` key replaces, each with what it turns into.

A listing can switch back to normal LaTeX for a stretch, an escape, set with `escapeinside`, `escapechar` or `mathescape`. Inside one, TeX does run, so completion, hover and lint rules work as anywhere else. SaTeX reads these settings from the listing's own options, and otherwise from the value `\lstset` left at the end of the document, so a later `\lstset` counts too.

## environment

With this plugin you can turn, say, an `itemize` into another kind of list without editing both `\begin` and `\end`.

Put the cursor on the name in `\begin{…}` or `\end{…}` and choose "Change environment…". It lists the environments defined at that place that produce the same kind of output, with their required arguments: a table (`tabular`, `array`, `longtable`), a list (`itemize`), a centered block (`center`) or a float (`figure`, `table`). SaTeX sees the kind from which of LaTeX's internal building blocks (for table columns, lists, centered blocks or floats) the environment's code uses, so your own environments are included. An environment of none of these kinds, such as `document`, offers no change.

Choosing one changes only this occurrence: both names, plus the arguments, which are kept where both environments take them and are otherwise added empty or removed. SaTeX does not let you rename an environment that your project does not define, because only its uses would change.

## table

Editing a LaTeX table by hand is tedious, so this plugin gives you a grid to edit it in.

<a href="https://github.com/EagleoutIce/satex-analyzer/blob/main/doc/site/showcase/img/table-light.webm" title="Play the clip"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/table-dark.png"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/table-light.png" alt="Tables: the table plugin in the playground" width="640"></picture></a>

A table is any environment whose code uses the same internal LaTeX macro as `tabular` (`\@array`): `tabular`, `tabular*`, `tabularx`, `array` and those you define on top of them. A code lens above `\begin` and a link in the hover open a grid dialog. In it you edit cells, add, remove and move rows and columns, set each column's alignment (`l`, `c`, `r`, `p{…}`, or `S` from the siunitx package, which lines numbers up at the decimal point) and set the vertical and horizontal rules. It also merges cells into a `\multicolumn`. Rows you did not change keep their text and comments. New and edited rows follow the table's style: indentation, spaces around `&`, padded columns and where the rules stand.

The dialog also has two rewrites, which are code actions too:

- booktabs: `\toprule` first, `\midrule` between, `\bottomrule` last, `\cmidrule(lr)` for `\cline`, no vertical rules.
- siunitx: a column whose cells below the header are all numbers becomes `S[table-format=I.D]`, and its header cell gets braces.

SaTeX writes back only what you changed. For example, turning `tabular` into `tabularx` also adds `{\linewidth}`, and every other character stays. When an edit needs a package that the document does not load (`\toprule` needs booktabs, the column types `m` and `b` need array), SaTeX adds it before `\begin{document}` and says so.

## image

This plugin lets you crop, rotate and resize a figure by looking at it.

<a href="https://github.com/EagleoutIce/satex-analyzer/blob/main/doc/site/showcase/img/image-light.webm" title="Play the clip"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/image-dark.png"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/image-light.png" alt="Images: the image plugin in the playground" width="640"></picture></a>

A code lens and a hover link on each `\includegraphics` that the document runs open a dialog with the image. An `\includegraphics` inside a command of your own has no dialog yet. PNG and JPEG files are shown as they are. For a PDF the first page is shown when `pdftocairo` is installed (in the playground on the server side, in VS Code), otherwise only its box.

In the dialog you crop with drag handles, rotate in 90° steps or by any angle, and set the size with `width`, `height`, `scale` and `keepaspectratio`. It writes graphicx options:

- `trim=l b r t` in bp with `clip`, or `viewport=llx lly urx ury` if the figure already used it.
- `angle`, counterclockwise.
- graphicx applies the keys in order: `angle=90,width=3cm` makes the rotated figure 3 cm wide, `width=3cm,angle=90` makes it 3 cm high. Choose the order with *size applies to*.
- `decodearray` changes how each color value of the image file is read, which can tint or invert the image. It works for gray or RGB PNG and JPEG files, not for PDF or EPS figures, and not for palette PNGs. The dialog offers it only if the part of LaTeX that writes the output (the graphics driver) supports it. It cannot turn a color image gray.

*Crop to content* cuts off the margins that have the background color of the figure's corners. You can give a padding, also a negative one, which cuts into the content. *Replace…* stores a new PNG, JPEG, PDF or EPS file next to the old one (next to the document if the old one belongs to your TeX installation) and writes its name. *Download* saves the image file.

Keys the dialog does not edit, such as `page` or `draft`, stay where they are. A client without dialogs offers two code actions instead: rotate by 90° and fit to `\linewidth`.

## float

This plugin explains and changes where LaTeX may put a figure or table.

<picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/float-dark.png"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/float-light.png" alt="Float placement: the float plugin in the playground" width="640"></picture>

A float is `figure`, `table` or any environment built on LaTeX's `\@float`. On its `[placement]`, hover says what each letter lets LaTeX do, or what the class's default applies when you wrote none. Completion offers the letters you have not written yet, and `H` when the float package is loaded.

"Edit placement…" is a dialog that switches each letter on or off and removes the brackets when no letter is left. `H` cannot be combined with other letters. A letter that does not exist is refused. The descriptions of the letters are built into SaTeX.

## tikz

This plugin lets you draw and move the parts of a TikZ picture with the mouse.

<a href="https://github.com/EagleoutIce/satex-analyzer/blob/main/doc/site/showcase/img/tikz-light.webm" title="Play the clip"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/tikz-dark.png"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/tikz-light.png" alt="TikZ drawings: the tikz plugin in the playground" width="640"></picture></a>

Each `tikzpicture` that the document runs gets a lens "Edit drawing…" on its `\begin` line. TikZ does its drawing with the package pgf. SaTeX runs that code, so the canvas shows each node with its shape and size where pgf puts it. Plain paths between coordinates show too.

- Add a rectangle or circle node, drag it (snapped to the grid, or type a length such as `0.5cm`), connect two nodes with `->`, `<->` or `--`, delete, or edit a label.
- *Draw* (key D) reads a pen stroke as a line, arrow, corners, curve, box, circle or polygon. A stroke that ends near a node connects to it. A new box copies the style of similar nodes and takes the next free name. *Drawn as* offers other readings of the stroke. Formulas are drawn in *Draw a symbol*, opened with ∑ (key F).
- It writes `\node[draw] (n1) at (x,y) {label};` and `\draw[->] (a) -- (b);`. Statements you did not change stay as they are. A plain `\draw` path can be selected and dragged.
- Other code, such as a `\foreach`, a scope, a node placed relative to another, or a node that pgf places elsewhere than its text says, is shown read-only and kept.
- Mermaid is a separate text notation for diagrams. Paste a Mermaid flowchart (`graph TD`, `A[x] -->|y| B((z))`) to add its nodes, arranged in rows `type_plugins.tikz.spacing` cm apart. Export writes the picture's nodes and arrows as such a flowchart.

On a blank line in the document body, "Insert tikzpicture" writes a small picture and "New drawing" starts an empty one. Both add `\usepackage{tikz}` when tikz is not loaded.

Applying the changes also adds `\usetikzlibrary` and `\tikzset` before `\begin{document}` for libraries and styles you added. Options that span several lines are edited in place.

## savebox

Use this plugin when the same content, such as a picture, appears several times.

On the name in a `\begin` in the document body, "Store in a box" saves the environment's content once in the preamble and writes `\usebox` in its place. It uses `\newsavebox` and `\sbox`, or `lrbox` when the content has characters that would be read differently in a command argument, such as `&` in a TikZ matrix or anything in a listing. Content that is typeset as a paragraph goes into a `minipage` of `\textwidth`. When the document has identical copies, a second action stores one box for all of them.

The action is refused, with the reason, for content whose result depends on where it stands: a label, reference or citation inside it, or a command that reads a counter or a reference. `\thepage` prints the page number and `\footnote` numbers its note, so both would give the same number at every use of the box.

## history

This plugin answers why a command does not do what you expect: it may have been changed after it was defined.

Put the cursor on a command that the document or a package defines and choose "Definition history…". It lists every time the command was defined, redefined, copied or extended, newest first ([how SaTeX records this](how-satex-works.md#10-definitions-and-uses)): `\def`, `\let`, `\renewcommand`, `\appto`, LaTeX's `\g@addto@macro`, a patch such as `\patchcmd` (which replaces part of a definition) and so on. Each entry shows the place, the file or package that made the change, the new definition and what differs from the one before, such as the appended text.

The list follows the meaning that is in force at the end. Definitions that hold only under other conditions follow, each with its condition: for example the other arm of a conditional (`\if…\else`) that SaTeX cannot decide, or a package that is loaded in only one arm of such a conditional. After `\let\old\cmd` and `\def\cmd{\old x}`, the entry says that `\old` holds the earlier text and links to it. Each command that the latest definition calls opens its own history. In the playground, "Trace a call" steps through a call. `entries` limits the number of entries. In VS Code this is also a code action.

## pretty

Long command definitions are hard to read in a hover, and this plugin lays them out.

This plugin changes how hover shows a command's definition: one statement per line, with groups and `\if…\else…\fi` indented and long key lists with one key per line. A definition that fits in `width` characters and has no conditional stays on one line. The plugin is off by default. Turn it on with `type_plugins.pretty.enabled: true`. `lines` limits the lines a hover shows, with or without this plugin. In the playground, the hover card has a button for the unformatted line.

## overlay

This plugin shows on which slides of a beamer frame a piece of text appears.

This plugin works on overlay specifications of beamer, the class for slides: the `<…>` in `\only<2->{…}` or `\item<+->` says on which slides of a frame something shows (`2-` means from slide 2 on). Hover lists the slides of the frame on which the material is visible. Material that is moved off the page, such as covered `\uncover` text, does not count. The material is the braced group after the `>`, else the one before the `<` (`\only{…}<2>`), else the rest of the line. Completion offers each slide number `k` of the frame, and `k-` for "from slide `k` on".

## frame

Compiling a long talk takes a while, so this plugin compiles only the frame you work on.

In a beamer document, each frame has a lens "Compile only this frame", also available as a code action. It writes `\includeonlyframes{label}` before `\begin{document}`, replacing an earlier one, and gives the frame the option `label=frame⟨n⟩` if it has no label. Editors can also take the engine, label, lines and edit from the view and compile the frame themselves.

## page

This plugin lets you set margins, headers and headings without looking up the packages for them.

<picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/page-dark.png"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/page-light.png" alt="Page layout: the page plugin in the playground" width="640"></picture>

"Page layout…" shows the page as LaTeX has set it up at the end of the run (`\paperwidth`, `\textwidth`, the margins, header, footer and margin notes) and changes it. It works with geometry (the package that sets margins), with the KOMA-Script classes (`scrartcl` and others) and with the memoir class. It is a lens on `\documentclass` and on geometry's commands, a link in the hover of geometry's keys, and also opens on a sectioning command or a blank line. The dialog draws the page to scale (both pages if the document is two-sided, that is, has different left and right pages) with each margin labeled in the unit you choose. When SaTeX cannot pin a length to one value, it shows a range, draws the middle of it and says so.

- Margins: paper size, margins (inner and outer when two-sided), text size, header, footer and margin notes.
  - *Apply* sets the geometry keys of each group you changed, such as `left=3cm, right=2cm, top=2cm, bottom=2cm`, and removes that group's other keys. A key you wrote keeps its place, spacing and comments.
  - The paper sizes come from geometry. Without geometry (or in the browser, where it is not available) they come from the class options.
  - Length fields take any TeX unit (`2cm`, `1.5in`, `0.5\textwidth`) and keep it as you typed it. The unit menu applies only to plain numbers and to the values of the run.
  - The keys go into the last `\geometry{…}` of the preamble, else into `\usepackage[…]{geometry}`, else into a new `\usepackage` before `\begin{document}`.
- typearea is the part of KOMA-Script that computes the margins. Instead of margins you set `DIV` (into how many strips the page is divided to make them) and `BCOR` (the width lost in the binding), written as class options. You can choose exact margins through geometry instead.
- Part of the document: from the cursor or a sectioning command up to a later one, or to the end, it writes `\newgeometry{…}` and `\restoregeometry`. Both start a new page. Without geometry it adds `\usepackage[pass]{geometry}`, which leaves the rest of the layout as it was.
- For classes other than KOMA-Script it suggests geometry and says that *Apply* loads it.
- Header and footer: fancyhdr and scrlayer-scrpage are the two common packages for them, and the dialog shows the fields of the one the document loads: fancyhdr's left, center, right, odd and even pages and rule widths, or scrlayer-scrpage's inner, center and outer fields (`\ihead`, `\chead`, `\ohead`, `\ifoot`, `\cfoot`, `\ofoot`). The new commands replace the old ones. Without either package, *Load fancyhdr* adds it with `\pagestyle{fancy}`. The dialog also shows what the current page style prints in the left, center and right of header and footer.
  - With `\DocumentMetadata`, it says whether each package it may load supports PDF tagging.
- Page: one or two columns and the page color (`\pagecolor{…}`, with a color the document defines). Without a color package, *Load xcolor* adds it. With geometry you can set the binding offset: extra space at the inner edge for the part of the paper lost in the binding. It narrows the text and keeps the outer margin.
- Headings: chapter to subsubsection, each with family, series, shape, size, color and alignment, and the numbering depth (`secnumdepth`).
  - A change rewrites only the command for that property and keeps the rest.
  - KOMA-Script classes get `\addtokomafont` and `\raggedsection` or `\raggedchapter`. Standard classes get `\titleformat*`, which loads titlesec.
  - Some headings cannot be changed, for example those of memoir. The dialog says why.
  - A preview shows the change before you apply it. It uses the browser's fonts, so it only approximates the PDF.
- Style sets save the headings, numbering and page color under a name in the browser. Choosing one fills in the dialog, and *Apply* writes it as one undo step. Settings the document cannot take are skipped and listed.

## class

This plugin shows which options your document class offers.

"Class options…", a lens on `\documentclass`, lists the options that the class itself declares, whether with LaTeX's `\DeclareOption` or as `key=value` options (keyval, xkeyval or kvoptions). A style file that your project ships, such as a conference's `acl.sty`, gets "Style options…" on its `\usepackage`.

- Each declared option has a checkbox, and those you already pass are ticked. The usual choices of a publisher's template come first.
- Options with a value, and options the class accepts without declaring them, go into a text field as `natbib=false, screen`.
- A line shows the resulting `\documentclass` or `\usepackage` command. *Copy* puts it on the clipboard, for example for a submission system, and *Write* puts it into your document.
- The dialog shows the version the class file declares (`\ProvidesClass{acmart}[2025/08/27 v2.16 …]`) and which file was read.

## font

This plugin changes the font and text size of the whole document.

"Font and size…", a lens on `\documentclass`, shows the base size and main font of the document. Each choice is also a code action there.

- Base size: one of `sizes`, set as a class option. A size option you already wrote is changed in place. Otherwise a KOMA-Script class gets `fontsize=`, any other class the option `11pt`.
- Font: one of `fonts`. With pdfLaTeX you choose a font by loading its package, so the package of the previous font is replaced. The dialog also adds `\usepackage[T1]{fontenc}` if the document does not use the T1 font encoding (the one with accented letters as single characters) yet. With LuaLaTeX and XeLaTeX it is `\setmainfont` of the fontspec package. A sans serif font also sets `\familydefault` to `\sfdefault` with pdfLaTeX, and choosing another font removes that line.
- The dialog marks the font in use, taken from the package loaded last or from the main font's name.

## How dialogs write your LaTeX

You can use the dialogs without fear of them reformatting your source.

Dialogs change only what you changed. They do not rewrite your whole command.

- A command you did not touch stays character for character.
- A key list keeps its order and its separator style. A removed key goes together with its comma, and a new key follows the style of the list. An empty value is written `{}`.
- A command that the document does not yet define also loads its package.
- If the text changed since the dialog read it, the edit is refused.

Inserted text can also follow the document's own habits. With `conventions.writing.macros: true` in `satex.yaml`, a text that is exactly the body of a command of yours is written as that command: after `\newcommand{\model}{TinyNet}`, `TinyNet` in running text is written as `\model`. Labels, file names, key lists and TikZ names keep the text. If a long command or key list (`repeat_min` characters or more) then appears twice, SaTeX suggests to extract it into a `\newcommand` or a `\tikzset` style. Code actions write in the same way.

## Lists of all entries: glossary, bibliography, index and more

Large documents collect many entries, and these lists let you see and edit them in one place.

A manager is a searchable, sortable list of, for example, all glossary entries or all bibliography entries of the document. There are six: glossary, bibliography, index, theorem, tagging and information. Each opens from a lens, most also from a hover. In VS Code use `satex: Manage…`, and in the playground type `manage glossary` (or `bibliography`, `index`, `theorem`, `tagging`, `information`). Clicking an entry shows its fields, uses and actions, and editing a field changes your source. The `labels` list is similar but opens from the completion of a reference.

### glossary

Use this list to keep your terms and acronyms consistent and to find unused ones.

<picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/glossary-dark.png"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/glossary-light.png" alt="Glossary, index, bibliography: the glossary plugin in the playground" width="640"></picture>

Every entry the document declares with `\newglossaryentry`, `\newacronym` or `\DeclareAcronym` of the acro package for acronyms. The fields are its keys, and a table shows its uses and the stored texts, including the plural and the text printed at the first use. Unused entries are marked. An entry that is still used cannot be deleted. *Replace uses and delete* first moves the uses to another entry. A new entry is written like the first one of the same command in your document.

### bibliography

Use this list to fix or add references without opening the `.bib` file.

The entries of the `.bib` files the document reads. Search and sort by key, author, title, year or type. Editing a field changes the `.bib` file. It opens from the lens and hover of `\cite`, `\bibliography`, `\printbibliography` and `\addbibresource`. An entry can be deleted only when nothing cites it. A new entry gets the fields that your bibliography style (biblatex, or the `.bst` file of BibTeX) reads for an entry of that type, such as `article` or `book`.

### index

Use this list to clean up the index of a book or thesis.

Every index term of the document, sorted as makeindex (the program that sorts the index) does it, with the places of each. In `\index{graph!directed}`, `!` makes `directed` a subentry of `graph`, and the list is grouped by the main entries. You can rename a term (all calls change), edit its sort key and page format or cross-reference, delete it, add a new one at the cursor, and jump to its uses. It opens from the lens and hover of `\index`, `\makeindex` and `\printindex`.

### theorem

Use this list to change how theorems, lemmas and definitions are numbered, or to find one.

<picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/theorem-dark.png"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/theorem-light.png" alt="Theorems: the theorem plugin in the playground" width="640"></picture>

Every theorem-like environment the document defines, with any theorem package: how it is numbered (its own counter, a shared one, or numbered within another) and how it differs in style from the others. Each theorem in the text (an instance) shows its number as typeset, its note, its labels and the lines that reference them.

You can rename a kind (the definition, both ends of each instance and the kinds that share its counter change), change what it is numbered with, set the counter and the counter that resets it, and add a new kind, copied from your first definition. A mark beside the line numbers (in the gutter) on each definition and each instance opens the list at that entry.

### labels

Use this list when you want to reference something and do not remember its label.

Every `\label` in the document with what it points at: the environment, the number that LaTeX gives it, and a caption or title. Each shows where it stands and where it is referenced. Search by label, number, caption or file. While you complete the key of a reference (`\ref`, `\cref`, `\autoref` and others), the last entry "Browse all labels…" opens this list, and choosing a label writes it into the reference.

### tagging

Use this list to work on making your PDF accessible to screen readers.

A tagged PDF records its structure (headings, lists, tables), so that screen readers can read it. This list holds these accessibility settings and is offered in the main file. It opens from the lens and hover of `\DocumentMetadata`, or as a manager. The first entry edits `\DocumentMetadata`: tagging on or off, the PDF standard and the language. If the document has no such call, it is added before `\documentclass`. It also lists the loaded packages that do not support tagging. A second entry holds the PDF title. With tagging on, each figure shows its alternative text (or that it is decoration), and tables show their header rows when tagpdf, the package that writes the tags, is loaded.

### information

Use this list to set the title, author and PDF properties in one go.

The information about the document in one place, offered in the main file. It opens from the lens on `\title` or `\hypersetup`, on `\documentclass` if the document has neither, or as a manager.

- **Title page.** `\title`, `\author`, `\date` and other title commands such as `\subtitle`. A field changes the last call of its command, or adds one before `\begin{document}`.
- **PDF properties.** Title, author, subject and keywords as PDF viewers and search engines show them. They go into `\hypersetup`, which is added with hyperref if missing. An empty field shows what the PDF gets without it.
- **Language, standard, tagging.** The settings of `\DocumentMetadata`, as in [tagging](#tagging).

## forest

This plugin lets you edit a tree drawn with the forest package as a tree, not as nested brackets.

<picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/forest-dark.png"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/forest-light.png" alt="Trees: the forest plugin in the playground" width="640"></picture>

Each `forest` environment gets a lens "Edit tree…" on its `\begin` line. forest is a package that draws trees written in brackets, `[content, options [child] …]`. The dialog draws the tree with the node positions forest computed. If SaTeX could not compute all of them, or once you change the tree, the dialog lays it out itself. A node's `name` shows on hover.

- Select a node to edit its content and options, add a child or sibling, delete it with its subtree, or move it left or right.
- Drag a node onto another one. Dropped on its middle it becomes the last child, on its left or right third a sibling before or after it.
- The `for tree={…}` part of the preamble is edited as one field. The rest of the preamble and the code after the tree stay as they are.
- Paste an indented list (with `-`, `*`, `+` or `1.` markers) to add it below the selected node or to replace the tree. You can also export the tree as such a list.
- Only what you changed is rewritten. A content with a comma or a bracket is put in braces.

On a blank line in the body, "Insert forest tree" writes a small tree and "New tree" starts one. Both add `\usepackage{forest}` if it is not loaded.

## Moving sections and inlining input files

Two actions help you reorganize a document without cutting and pasting.

Two code actions have no setting:

- On a heading line, "Move ⟨name⟩ up" and "Move ⟨name⟩ down" swap the section, with its subsections, with its neighbor of the same level. A heading inside a comment, a listing or an [skipped arm of a conditional](how-satex-works.md#3-macro-expansion) is ignored.
- On a line with `\input{file}`, "Inline ⟨file⟩" replaces the command with the text of the file. There is no such action for `\include`, which also starts a new page, or for `\subfile` (from the subfiles package), whose file has a preamble of its own.

## Edits that need no new analysis

Some edits cannot change anything, so SaTeX answers at once instead of analyzing again.

After an edit SaTeX normally analyzes the document again. Three plugins decide, from what the last run actually read, that for some edits its result still holds:

- `comment_edit`: an edit inside a comment, such as typing after a `%`, which TeX ignores ([tex.web § 347](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7326)). A `%` that is just a character (in verbatim, or after a `\catcode` change) is no comment. Edits of a `%\satex@` line (an instruction to SaTeX) or of a `% !TeX` line (which names the engine or main file) do not count either, since these change the analysis. Lint rules still read the new text, so a `satex-disable` comment takes effect at once.
- `whitespace_edit`: TeX reads several spaces in a row as one and ignores spaces at the start of a line. Typing one more next to such an ignored space changes nothing. So does white space after the last line TeX read (for example after `\end{document}`). Adding a line in the middle of the text always needs a new analysis, because it moves every later line. If you set `lints.user-pattern` (your own text patterns to report), only white space after the last line counts.
- `typing`: letters typed into a command name that was undefined, when the new name is also undefined. The old results stay, marked provisional, until you pause for `pause_ms`. Then SaTeX analyzes again. This one is a guess and is not guaranteed to be right.

When a plugin decides that the old result still holds, the lint rules run again on the new text. Findings, the outline, lenses, color swatches and the hints shown inside lines move with the edit. The server's log names the plugin, and the request `satex/caches` counts how often each one did this. The same question is asked before building a PDF:

- The playground's *Compile* keeps the PDF it shows when pdfTeX would read none of your edits.
- `satex compile --watch` (setting `compile.skip`) prints `unchanged output, skipped` for such an edit of the main file and builds nothing. It does not skip if the document also reads that file as data, for example with `\openin` or `\pdfmdfivesum file` (a checksum of the file), since then a comment can show in the PDF.

## Where each plugin works

Check here whether your editor shows the plugin you want.

The table below says for each plugin which editor shows it: [VS Code](vscode.md), [IntelliJ](intellij.md), the playground, `satex gui` (the playground running on your own machine) and any editor connected to SaTeX's [language server](lsp.md), such as Neovim. *full* means all its features appear, *partial* means some are missing or reduced, *none* means nothing appears, and `-` marks a plugin that shows nothing in an editor, because it only skips a new analysis (feature `reuse`) or reads a build file (`build`).

- TeXstudio reads only the log file, so it shows findings but no plugin.
- In IntelliJ (through LSP4IJ) there are no dialogs, and the lenses show but their buttons do nothing yet.
- A client without dialogs gets the code actions and hovers instead.
- In Neovim and other clients, lenses, colors and inlay hints depend on the client.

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
