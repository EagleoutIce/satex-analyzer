<!-- generated from doc/src/wiki/other-tools.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# SaTeX and other tools

- Quick style checks, no TeX installation needed: [ChkTeX](https://www.nongnu.org/chktex/) or lacheck.
- An editor for plain LaTeX with fast completion: [TexLab](https://github.com/latex-lsp/texlab).
- Mistakes that only appear once your macros and packages run: SaTeX.
- The PDF: a TeX engine.
- One expansion step by step, inside a compile: [unravel](https://ctan.org/pkg/unravel). Outside one: [`satex trace`](debugging.md).

## Why it matters that SaTeX runs the code

A line linter and a parser read the source text. A TeX document can change how its own text is read (`\catcode`) and build command names while it runs, so SaTeX executes it instead ([how SaTeX works](how-satex-works.md)). Unlike a compile, one SaTeX run stands for all compiles, including values it cannot know. SaTeX covers most of [ChkTeX](https://www.nongnu.org/chktex/)'s warnings ([which](../chktex-coverage.md)).

## Where SaTeX is weaker

- **Speed.** It runs all your packages, so a first run takes longer than a line linter or a compile.
- **Your packages** have to be installed, or be in a folder that [`texmf.bundle`](configuration.md) names.
- **No PDF.** Sizes, lines and pages are computed only as far as a command [asks for them](how-satex-works.md#8-typesetting).
- **False alarms.** Where SaTeX has to approximate, for example a random number, findings can be wrong.
- **LuaTeX** primitives are [covered least](primitive-coverage.md).
