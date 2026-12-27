<!-- generated from doc/src/wiki/other-tools.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# SaTeX and other tools

This page helps you decide whether you need SaTeX or whether another LaTeX tool fits better. It compares what each kind of tool reads, what it can tell you, and where SaTeX is weaker. [How SaTeX works](how-satex-works.md) shows how SaTeX does it.

| Tool | Reads | Follows your macros and category code changes | Tells you about | Typesets |
|---|---|---|---|---|
| Line and pattern linters ([ChkTeX](https://www.nongnu.org/chktex/), lacheck) | the source text. lacheck skips `.sty` files | [ChkTeX](https://www.nongnu.org/chktex/): no | the text as written | no |
| Parsers ([TexLab](https://github.com/latex-lsp/texlab), [unified-latex](https://github.com/siefkenj/unified-latex), tree-sitter grammars) | the source text, turned into a syntax tree | no. unified-latex: not in general | the text as written | no |
| TeX engines (pdfTeX, XeTeX, LuaTeX) | the document, the kernel, the packages | yes, exactly | one compile with one set of inputs | yes |
| SaTeX | the document, the kernel, the packages | yes, by TeX's rules | all possible compiles at once, with some precision lost | only as far as a test asks, such as the width of a box |

A category code says what a character means to TeX, such as the start of a command or a letter. Documents and packages change these codes while they run (with `\catcode`).

Analyzers for ordinary programming languages also study all possible runs at once (the method is called abstract interpretation). They first split the whole program into its syntax and then analyze that. This does not work for TeX, because a changed category code changes how the text after it is read, which is known only while the code runs.

Three more tools cover one part each. [Featherweight TeX](https://doi.org/10.1007/978-3-642-19440-5_26) is a formal model of TeX macros and does not read real documents. [Tylax](https://github.com/scipenai/tylax) converts between LaTeX and Typst and expands simple macros. [unravel](https://ctan.org/pkg/unravel) shows the expansion of one compile step by step.

## What SaTeX shares with other tools

If you use another tool now, you do not give up its basics by using SaTeX.

- It covers most of [ChkTeX](https://www.nongnu.org/chktex/)'s warnings. The [coverage table](../chktex-coverage.md) lists the SaTeX rule for each, with a dash where there is none.
- It reads and expands TeX by the same rules as TeX, built-in command (primitive) by primitive ([primitive coverage](primitive-coverage.md)). If all values are known and the primitive is implemented exactly, the result is what the engine gives.
- It works in any editor that supports the Language Server Protocol (LSP), the common way for editors to get errors and completion from a separate program ([language server](lsp.md)).

## Where SaTeX is weaker

Running the code has a price, and for some jobs a simpler tool is the better choice.

- **Speed.** SaTeX runs all your packages and keeps track of unknown values. A first run takes longer than with a linter that only reads lines, with a parser, or a compile with a TeX engine.
- **It needs your packages.** It runs the LaTeX kernel and your packages, so these must be installed, or lie in a folder of TeX files that you point SaTeX to ([`texmf.bundle`](configuration.md)).
- **No PDF.** It computes sizes, lines and pages only as far as a command can ask for them ([typesetting](how-satex-works.md#8-typesetting)). The page itself comes from the engine.
- **Precision.** An answer for all compiles says less than the answer for one compile. For a random number, SaTeX may only know that it is between 0 and 3. Where SaTeX had to give up precision, findings can be false alarms.
- **Engines.** LuaTeX's primitives are covered least ([primitive coverage](primitive-coverage.md)).
