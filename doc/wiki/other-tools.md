<!-- generated from doc/src/wiki/other-tools.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# SaTeX and other tools

What each kind of LaTeX tool reads, what it can answer, and where SaTeX is weaker. [How SaTeX works](how-satex-works.md) shows the process itself.

| | reads | follows macros and `\catcode` | answers for | typesets |
|---|---|---|---|---|
| Line and pattern linters ([ChkTeX](https://www.nongnu.org/chktex/), lacheck) | the source text. lacheck leaves out `.sty` files | [ChkTeX](https://www.nongnu.org/chktex/): no | the text as written | no |
| Parsers ([TexLab](https://github.com/latex-lsp/texlab), [unified-latex](https://github.com/siefkenj/unified-latex), tree-sitter grammars) | the source text, into a syntax tree | no. unified-latex: not in general | the text as written | no |
| TeX engines (pdfTeX, XeTeX, LuaTeX) | the document, the kernel, the packages | yes, exactly | one run with one set of inputs | yes |
| Classic abstract interpretation | a program whose syntax is fixed before the analysis | has neither | every run, by over-approximation | has no such step |
| SaTeX | the document, the kernel, the packages | yes, by TeX's rules | every run, by over-approximation | only as far as a test reads it |

Three more tools cover a part each. [Featherweight TeX](https://doi.org/10.1007/978-3-642-19440-5_26) is a formal model of TeX's macro system and reads no real documents. [Tylax](https://github.com/scipenai/tylax) converts between LaTeX and Typst and expands basic macros. [unravel](https://ctan.org/pkg/unravel) steps through the expansion of one concrete run.

## The same as other tools

- It follows [ChkTeX](https://www.nongnu.org/chktex/)'s warnings where they apply. The [coverage table](../chktex-coverage.md) lists the rule for each.
- It follows TeX's rules for reading, expanding and executing, primitive by primitive ([primitive coverage](primitive-coverage.md)). Where every value is known and the primitive is modelled exactly, the result is the engine's.
- It uses the standard tools of abstract interpretation: a lattice per kind of value, a join where paths meet, widening where a loop does not settle ([domains](domains.md)).
- It speaks the Language Server Protocol, like any language server.

## Where SaTeX is weaker

- **Speed.** A linter that reads lines and a parser do less work per document. An engine is also faster: a plain command costs SaTeX tens of times what it costs pdfTeX.
- **It needs the packages.** The kernel and the packages a document loads must be available to be run, from an installation or a bundle.
- **No PDF.** Sizes, lines and pages are computed as far as a command can read them ([typesetting](how-satex-works.md#8-typesetting)). The page is the engine's job.
- **Precision.** An answer for every run is wider than any one run. Findings at a stated limit can be false alarms.
- **Engines.** LuaTeX's primitives are covered least ([primitive coverage](primitive-coverage.md)).
