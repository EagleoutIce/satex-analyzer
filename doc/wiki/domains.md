<!-- generated from doc/src/wiki/domains.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# Abstract domains

Why is a result of SaTeX vague, and where did the detail go? `\n=\pdfuniformdeviate 10` sets `\n` to a random number. One `pdflatex` run gets one number. SaTeX answers for every run, so it stores "a number from 0 to 9". Such a stored set of possibilities is an **abstract value**, and each kind of it is a **domain**.

The words used here:

- A **path** is one possible course of a run, with one answer for each test SaTeX cannot decide. A **fork** splits a path at such a test.
- A **join** makes one state out of several paths. `1` on one path and `2` on the other become "`1` or `2`".
- A **widening** is a join that gives up detail so that a loop ends. A counter that was 1, 2, 3 becomes "1 or more".
- A loop returns to its **head**. Each return is a **pass**. A recursion counts as a loop.

Forking is limited: `limits.choices` undecided tests in one command and `limits.site_forks` paths from one place in a source line. Where this page says that SaTeX **may not fork**, such a limit is reached. `limits.*` names are settings in `satex.yaml`, listed under [where precision is lost](#where-precision-is-lost).

[How SaTeX works](how-satex-works.md#6-unknown-values) walks through one example. [What TeX does](../../SEMANTICS.md) describes TeX itself and the [formal model](formal-semantics.md) states part of it in Lean. Joins and widenings are in [`value.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/value.rs), [`env.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/env.rs) and [`explore.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/explore.rs).

## Values of registers

Which numbers can `\count`, `\dimen`, `\skip` or a parameter hold here?

```latex
\newcount\n \n=\pdfuniformdeviate 10
\newdimen\d \ifnum\n<5 \d=10pt \else \d=100pt \fi
\ifdim\d>50pt big\fi
```

`\n` is a number from 0 to 9. `\ifnum\n<5` cannot be decided, so each arm runs on its own path. After `\fi`, `\d` is "10pt or 100pt", and the typeset text is `{big|}`, which means `big` or nothing.

A register holds the exact value, a range (a **hull**, `Num { lo, hi }`), a [set](#sets-of-values) of values and ranges, or anything. Counts, dimensions (in scaled points, 65536sp = 1pt), glue (one range per component, [tex.web § 150](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L3147)), colors and token lists all follow this scheme. Token lists have no ranges.

A dimension may be anything in the whole 32-bit range, beyond `\maxdimen`, because `\advance` and sums of box sizes may pass `\maxdimen` ([tex.web §§ 656](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L13018), [1238](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23134)).

### Unknown numbers printed as text

Macros often print a number with `\the` or `\number` and read the text back later. If the range got lost there, a recursion that counts with macros would never end.

```latex
\count0=\pdfuniformdeviate 100 \edef\a{\the\count0}
Value \a. \ifnum\a<100 small\else big\fi
```

SaTeX typesets `Value ⟨0 to 99⟩. small`. `\a` holds one token of **typed digits**: unknown digits that remember the range of the number they spell. `\ifnum` reads the range and decides the test.

- Typed digits show as `⟨0 or 1⟩`, `⟨0 to 1999⟩`, `⟨2 or more⟩` or `⟨any number⟩`. Other unknown text shows as `⟨?⟩`.
- Known and typed digits read in a row give one number: `9` followed by a number from 331 to 350 is a number from 9331 to 9350. TeX reads no number above 2147483647 ([tex.web § 445](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L8773)), so the range ends there.
- `\edef` of a macro that holds `7` or `70` keeps those two numbers, up to `limits.value_set` of them, and not the range 7 to 70.
- `\ifx` calls two macros equal if they hold the same tokens and their only unknown parts are typed digits.
- `\meaning` and `\string` give typed digits back with their range ([tex.web § 465](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9172)). xcolor cleans specifications this way.
- `\write`, `\message` and `\scantokens` depend on `\escapechar`, `\newlinechar` and on which characters are letters. If such a setting has several values and the text shows the difference, SaTeX forks per value.

### Loops that count

A loop can give a counter a new value in every pass, for ever.

```latex
\newcount\n
\loop\ifnum\pdfuniformdeviate2=0 \advance\n by 1 \repeat
Count: \the\n. \ifnum\n<0 negative\else fine\fi
```

SaTeX typesets `Count: ⟨any number⟩. {negative|fine}`. It follows the loop for `limits.widen_after` passes. A bound that moved the same way in each of them jumps to the end of TeX's 32-bit range, so `[0,1]` widened with `[1,2]` is `[0,2147483647]`. Any other bound stays. What still changes after one more pass is widened too, whichever way it moved. The next `\advance` may pass 2147483647, and TeX then wraps around to −2147483648 without an error ([tex.web § 1238](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23134)). So the count can be any number, and `negative` can no longer be ruled out. A loop with a known bound, such as `\ifnum\n<10`, gives exactly `10`.

`satex trace` shows each widening as a `widen` event. If two passes differ in some digits of a number, the digits they share at the start and end stay known. A test on a number that a macro kept from an earlier pass is treated as one possibility, since the loop may have moved on.

### Reading unknown digits one at a time

`\def\first#1#2\stop{#1}` applied to an unknown number takes its first digit, because TeX reads an argument without delimiter one token at a time ([tex.web § 392](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L8022)). SaTeX then forks: one path reads `-`, one reads `0`, and the others start with 1 to 9, one path per number of digits. All numbers longer than `limits.digit_lengths` digits share one path, which forks again as it reads on. A delimiter that is a digit, as in pgfmath's `##1#1##2##3\stop`, matches only if the number can be that digit, and each path remembers what it learned.

A macro that only puts the argument together again (`#1#2\sep`) gets the number whole. If SaTeX may not fork, the number is one argument (`digits-read-as-one-token`, `digits-read-longest`). If the rest after the first token may be empty and SaTeX may not fork on that, it reports `rest-or-next-argument`.

### Arithmetic and tests

`\ifnum` and `\ifdim` are decided if every value in the range gives the same answer. Otherwise SaTeX forks, and each path keeps the part of the range that gives its answer.

A range does not say that two values are the same number. So SaTeX also remembers how a count or dimension was computed, as `k·x + m·y + c` with at most two unknowns:

```latex
\newcount\n \n=\pdfuniformdeviate 10
\newcount\m \m=\n \advance\m by -\n
\ifnum\m=0 zero\else other\fi
```

SaTeX typesets `zero`, although `\n` may be anything from 0 to 9. The formula survives `\advance`, `\multiply`, `\divide` and `\numexpr` as long as nothing overflows, wraps around or leaves a remainder. Glue and box sizes have no formula.

## Sets of values

Is a value one of a few, or anything in between?

```latex
\newdimen\d \ifodd\pdfuniformdeviate 2 \d=10pt \else \d=100pt \fi
\ifdim\d=50pt fifty\else not fifty\fi
```

SaTeX typesets `not fifty`, because it keeps the two values 10pt and 100pt. A range from 10pt to 100pt would have to allow 50pt. (`\the\d` still prints the range, as typed digits from 10 to 100.) The type is `Value::OneOf`, one for all kinds of register.

A join takes all members of both sides, and ranges that overlap or touch become one. A test checks each member, and each path keeps those that pass. So `\ifnum\numexpr\count1-10>0` narrows `\count1`. Past `limits.value_set` exact members, or `limits.interval_set` with ranges among them, the set becomes one range around all members. Only the gaps are lost.

### Assignments to an unknown register

In `\count#1=5` the number may be unknown. If it covers at most `limits.value_set` registers, each of them may hold the old or the new value. Otherwise every register of that kind may have changed. `\fontdimen⟨n⟩⟨font⟩` with an unknown `n` likewise may change any parameter of the font. A font with more than `limits.text_names` parameters is used as an array, so its written values are kept together.

## Category codes

How will TeX read a character? Its category code decides that ([The TeXbook, chapter 7](https://ctan.org/pkg/texbook)). Other pages link to these rows by number.

| Code | Category |
|---|---|
| <a id="catcode-0"></a>0 | escape character |
| <a id="catcode-1"></a>1 | begin group |
| <a id="catcode-2"></a>2 | end group |
| <a id="catcode-3"></a>3 | math shift |
| <a id="catcode-4"></a>4 | alignment tab |
| <a id="catcode-5"></a>5 | end of line |
| <a id="catcode-6"></a>6 | parameter |
| <a id="catcode-7"></a>7 | superscript |
| <a id="catcode-8"></a>8 | subscript |
| <a id="catcode-9"></a>9 | ignored |
| <a id="catcode-10"></a>10 | space |
| <a id="catcode-11"></a>11 | letter |
| <a id="catcode-12"></a>12 | other character |
| <a id="catcode-13"></a>13 | active character |
| <a id="catcode-14"></a>14 | comment |
| <a id="catcode-15"></a>15 | invalid |

A document starts with the codes LaTeX has set. Under pdfTeX the bytes 128 to 255 are active, as `utf8.def` defines them.

### Characters with an unknown category code

```latex
\ifodd\pdfuniformdeviate2 \catcode`\@=11 \fi
Code: \the\catcode`\@.
```

SaTeX typesets `Code: {11|12}.` For each character it stores the set of codes it may have (`CatcodeTable`, [tex.web § 232](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L4811)).

A join takes the union of the sets, and a group end restores the saved set. Reading a character with several categories forks, one path per category. With more than four, the character becomes unknown text. A letter or "other" character does not fork in running text, only inside a command name, where it decides where the name ends.

A code assigned to an unknown character leaves every entry it may name with the old or the new code. Characters such as `{` or `%` keep their category if the range of codes is too wide to list (`unknown-char-catcode`, `analysis.assume_unknown_char_catcode`).

## Case, math and spacing codes

Which letter does `\lowercase` give if a test changed its code?

```latex
\ifodd\pdfuniformdeviate2 \lccode`\A=`\b \fi
\lowercase{A}
```

SaTeX typesets `{a|b}`. `\lccode`, `\uccode`, `\sfcode`, `\mathcode` and `\delcode` entries are stored and joined like registers, except that `\mathcode` keeps only one known code.

## Colors

Which color is set here? An xcolor color is a color model and one number per component. After a test SaTeX cannot decide, red on one path and blue on the other are kept as a set of two colors. When the set gets too large, SaTeX keeps a range per component. With two different models it keeps no range, since converting would invent a value xcolor never stored, and the color is anything.

## Commands with several definitions

How does a command run if paths defined it differently?

```latex
\def\foo{F}\def\bar{B}
\ifodd\pdfuniformdeviate 2 \let\next\foo \else \let\next\bar \fi
Next: \next.
```

SaTeX typesets `Next: {B|F}.` The name keeps a list of its **meanings** (a macro body, a primitive, a character or "undefined"), up to `limits.meaning_set` of them. Running `\next` forks, one path per meaning, and the paths join again.

`\ifx` is decided if all meanings agree. `\meaning`, `\if`, `\edef` and the scans that expand a command fork per meaning where the meanings give different results. `\let` and the format cache copy the whole list. If SaTeX may not fork, it assumes one kind of command (`undecided-kind`, `unknown-kind`) or reports `unexpanded-name` or `undecided-keyword`.

### Widening definitions in loops

```latex
\def\l{a}\def\s{a}
\loop\ifnum\pdfuniformdeviate 5>0 \edef\l{\l,a}\repeat
\ifx\l\s single\else longer\fi
```

`\l` gets a longer text in every pass, so its list would never stop growing. SaTeX widens it and still typesets `{single|longer}`. It keeps the shape the texts share. `\pgf@x=1.5pt` and `\pgf@x=2pt` become one text with unknown digits, and `/a/` and `/a/b/` become `/a`, unknown text, `/`, so a macro that reads up to a `/` still finds one. Lists of command names, such as LaTeX's float queues, become one text that may hold the names in any order.

After a [loop or call summary](#call-summaries), SaTeX has not run everything that may write the macro. The widened text then allows any text of the same [kinds](#unknown-text), or the meaning becomes unknown.

## Modes and box dimensions

Is TeX in a paragraph, between paragraphs or in a formula, and how large is this box?

```latex
\ifodd\pdfuniformdeviate2 x\fi
\ifvmode between\else inside\fi
```

SaTeX typesets `{xinside|between}`. `Modes` ([`mode.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/engine/mode.rs)) is the set of TeX's six modes the run may be in ([tex.web § 211](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L4220)). A join takes the union, and `\ifvmode`, `\ifhmode`, `\ifmmode` and `\ifinner` are decided only if all modes in it agree.

A length is a range `Dim { lo, hi }`. A join takes the smallest range that covers both. Box sizes are added up as TeX does it ([tex.web §§ 649](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L12910), [668](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L13152)). If SaTeX cannot tell what an item adds, the size is any length. It never leaves the item out.

- **Unknown digits** are as wide as the narrowest to the widest digit they may be, with kerns. In `cmr10` every digit is 5.00002pt wide, so a number from 10 to 99 has the known width 10.00003pt.
- **Kerns and ligatures** depend on the next letter. If paths differ in it, SaTeX first adds every kern the font could put there. A possible ligature makes the sizes unknown.

`\lastskip`, `\lastbox` and `\unskip` read the end of the current list. SaTeX keeps the last four items. If paths end in different kinds of item, the kind is unknown.

### Boxes

```latex
\ifodd\pdfuniformdeviate2 \def\t{ii}\else\def\t{WW}\fi
\setbox0\hbox{\t}\the\wd0
```

`\wd0` is the width of box 0. SaTeX prints it as a number from 5 to 20 with unknown decimals, followed by `pt`. Width, height and depth are joined one by one, so an unknown height does not blur the width. Sizes come from the font metrics and TeX's packing rules ([tex.web §§ 649](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L12910), [668](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L13152)). A box without metrics, a formula whose font families change midway or a display fraction has an unknown size. A box also keeps its deferred `\write`s, which every `\box` or `\copy` writes again. They run when a page with the box is shipped, so a `\label` in a float gets the float's page. If the content of a used box is unknown, waiting `\write`s run with an unknown page number.

SaTeX follows TeX's page from the start ([tex.web §§ 991](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19369)–[1005](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19552)) and runs the output routine, but it does not end a page that text alone fills. `satex query typeset` still says where pdfTeX breaks it (`page 1 → 2 by here`), while page numbers and the output routine go by the breaks the document forces. So `\pagetotal` past the page goal is a range that starts at 0. A page counts as surely full only by what stands up to its last box, as the space after that may vanish at the break ([§ 1000](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19481)). Where a full page breaks is known only as a lowest height: the last legal break before the page got full, or an earlier one that its stretch can reach ([§ 1007](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19593)). A `\write` below that height may be on a later page, so `satex query outline` shows its page as `3+`, as it does after a choice the output routine is assumed to take.

Some things are read but not measured: several kanji in a row (pTeX and upTeX), top-to-bottom directions and `\Uroot`-like math commands in LuaTeX, and line breaks after `\hjcode` or `\hyphenationmin`. Their sizes are unknown.

### Paragraphs and line breaking

SaTeX keeps what a vertical list holds, item by item, for `\vsplit`, for marks and for the page. An item of unknown size, such as a formula of unknown height or a box around a picture that is not there, stays in the list with a range for its size, and an exact item next to it stays exact. A split is decided if every value in the ranges gives the same break ([tex.web §§ 970](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L18896)–[979](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19081)): with `\vsplit0 to 300pt`, a list that is at most 200pt tall leaves box 0 void. A running head gets the marks of its page either way. The glue around a display is the long or the short one by `\predisplaysize`, the reach of the line before it ([tex.web §§ 1146](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21781)–[1149](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21836) and [tex.web § 1203](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22572)). If that line is not known, both are joined.

The number of lines decides `\prevgraf` and page breaks. If everything in a paragraph in a vertical box is known, SaTeX breaks it as TeX does ([tex.web §§ 813](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15997)–[890](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L17438)). Under pdfTeX and LuaTeX that includes protruding margins and font expansion as in `try_break` (pdftex.web), also of OpenType fonts, whose own kerns and ligatures set the parts of a hyphenated word. A character under `\accent` is known too ([tex.web § 1125](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21526)), except in LuaTeX and with margins or expansion that move breaks. Every box remembers what stands at its two ends, since a margin looks into it. Where that is not known, or a formula may use a font that stretches, a line's cost is a range, and the breaks are known only if that range decides none of them. Otherwise it keeps a range from one line to one per breakpoint, rounded up to a power of two, so that one more word usually gives the same range and later work can be [reused](#reanalyzing-after-an-edit). A paragraph that needs hyphenation also has an unknown number of lines. With `\parshape` or `\hangindent` the line width is unknown, unless all lines are the same (`limits.parshape_lines`).

## Unknown text

SaTeX cannot know what a user types for `\read-1 to\name`. Which tokens may such text contain?

```latex
\scrollmode\read-1 to\name
Hello \name.
```

SaTeX typesets `Hello ⟨?⟩.` and reports that `\name` runs although its meaning is unknown (`unknown-text-run`).

Unknown text still has a **class**: the kinds of tokens it may hold. That decides many things. A macro that waits for a `}` cannot find one in digits.

| Kind | Letter | Tokens |
| --- | --- | --- |
| `DIGIT` | `d` | `0`–`9`, category 12 |
| `SIGN` | `s` | `+ - . ,`, category 12 |
| `LETTER` | `l` | category 11 |
| `OTHER` | `o` | any other character except an opening brace |
| `SPACE` | `_` | category 10 |
| `BRACE` | `b` | balanced braces |
| `CS` | `c` | control sequences and active characters, so anything |
| `HEX` | `h` | a restriction: its letters and other characters are `0`–`9`, `A`–`F`, `a`–`f` |

Number text is `d s`, dimension text `d s l`, and text without commands is everything but `c`. A join takes the union of the kinds. So a scan that ends at `}` needs `b`, `\ifx` against a letter needs `l`, and a delimiter is found only if the kinds allow each of its tokens. Typed text may list the commands it can hold (`limits.text_names`).

`\the` of an unknown dimension prints digits, a point, decimals and a unit, and SaTeX remembers the range behind them, so pgfmath's `round` keeps its bounds. [Stubs](configuration.md#stubs) name these classes as results.

### Text with several possible values

```latex
\ifodd\pdfuniformdeviate2 \def\x{Alice}\else\def\x{Bob}\fi
Hello \x! \ifx\x\empty empty\else full\fi
```

SaTeX typesets `Hello {Bob|Alice}! full`. It keeps both texts, so it knows that `\x` is not empty. When a test, `\csname` or a scan reads such a text, the path picks one and keeps that choice in every copy. This is **narrowing**. Past `limits.meaning_set` texts, those with unknown parts in the same places are joined, and then all become typed text.

### Names from unknown text

`\csname MT@inh@\x\endcsname` with unknown `\x` reads or defines a name of which only `MT@inh@` is known. All names that fit form a **family**, which keeps the meanings given to any of them. A definition of such a name may redefine every existing name that fits. If more than `limits.text_names` fit, or nothing of the name is known, SaTeX assumes it redefines none (`unknown-name-defines-fresh`).

## Properties of the document

Is the document tagged, and what are its language and PDF version? SaTeX asks TeX at `\begin{document}` and keeps one of: empty (no code set it), one text, one of several texts (one may be empty), or unknown. A join is the union, and more than `limits.value_set` values become unknown, so no widening is needed.

A rule asking about such a property gets yes, no or not decided. It reports a fault as certain for yes, adds "only if …" for not decided, and stays silent only for no. So a document tagged on one path still gets the tagging findings.

A rule that reads a package warning must not be fooled by your own `\typeout` of the same words. Every token knows its file, so SaTeX counts a message as a package's only if the phrase comes from package code.

## Argument types

Does a command expect a color or a length? An editor can offer color names only if it knows. With `\newcommand\gap[1]{\vspace{#1}}` and a call `\gap{2pt}`, `satex query explain gap` prints `#1 glue`: a length that may stretch, because `\vspace` reads it as one. A command that your document never calls may show no type. The types are in [`roles.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/roles.rs).

A type is the set of texts an argument may hold. The types form a tree from `any` down to `nothing`, following what TeX accepts when it reads a number ([tex.web § 440](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L8701)), dimension ([§ 448](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L8829)) or glue ([§ 461](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9064)). A register name stands for its value ([§ 413](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L8345)), so `\parindent` is a dimension, and a dimension is accepted as glue.

![The types as a tree, the most general one at the left](img/types.svg)

The [types page](types.md#all-types) gives an example per type. Two uses that disagree get the nearest type above both: a dimen register and a skip register give `glue`. A name can be any text, so next to a stricter use it does not count: `\label{#1}\vspace{#1}` gives `glue` and `\label{#1}\includegraphics{#1}` a graphic file. A command that passes an argument on gets its type, so with `\newcommand\col[1]{\textcolor{#1}{x}}`, `\col` takes a color. The types only change what the editor offers, not the analysis.

## Which arguments a command takes

How many arguments does a command have, and which are optional? SaTeX does not read this off the definition. It runs the command on a copy of the state, followed by `*`, `[…]` or nothing and then ten groups `{X}`, and records what it reads ([`probe.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/probe.rs)). So `\section` is found to take a star, an optional and a mandatory argument, although its definition shows none. An optional argument's default is what the command got in its place.

A trial that hits `limits.probe_steps`, or reads all ten groups, shows the arguments followed by `…`. A trial that cannot tell shows the name alone.

## Files written in the run

A document writes files and reads them back, as LaTeX does with `.aux` and `.toc`. Which text do they hold? SaTeX does not write it to disk. It keeps the content in memory, per path.

`\immediate\write\f{a}` adds the line `a`. If only one path of an undecided test wrote a file, it **may exist**, and `\openin` answers both ways. If paths wrote different lines, reading forks per text. Past `limits.meaning_set` texts, the two most alike are joined: lines that differ only in numbers become ranges, so 40 and 41 give `40..41`. A `\write18` program that names no output file may have written any file, and no later error on that path is certain.

Each [round of the build](how-satex-works.md#9-files-and-rounds) sees what earlier ones wrote. If a round writes the same files as an earlier one, with others between, `pdflatex` would cycle for ever, and each alternating reference is reported (`build-never-settles`).

## How SaTeX finds labels, citations and other uses

A rule for unused labels needs to know where each name is really used. SaTeX records what a command did, not its name: your own command ending in `\ref`, a `\let` copy and `\ref` are the same use. Text skipped by a conditional is no use ([`facts.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/analysis/facts.rs)).

For a label or citation SaTeX also records where your call spells the key, so that a rename can rewrite it. A key built inside a macro has no such place. An `\input` of a missing file is reported as `unresolved-input`, and the text after it is in doubt because TeX stops there.

## Call summaries

How can a parser written in TeX end on input SaTeX does not know? It reads one token at a time, for ever. SaTeX notes what the first calls of a macro assign, and later calls assign the same without running it ([`calls.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/calls.rs)). This is what keeps `\pgfmathparse{\x}`, l3fp, calc and listings finite.

A **summary** is shared by calls of one macro at one place with the same command names in the arguments. After `limits.call_summary_after` runs on unknown values, later calls skip the body, and each name it wrote gets a value that covers all those runs (`call-summarized`). The body runs in full if a value it read changed, the argument tokens, mode or category codes differ, or the runs read on in the file, left a group or conditional, typeset something, or changed a stack.

### Effects learned from earlier calls

A parser forks at every digit of an unknown number. If the same macro has ended `limits.call_learn_after` times on other arguments, SaTeX stops it at the second undecided test and assumes it leaves what those runs left, with unknown values of the same type. This cannot be proven and is reported as `call-learned-effect` (`analysis.assume_call_learned_effect`). Calls with known values always run.

### Calls answered from an earlier run

This only saves time. If a call in the body has the same code and arguments as an earlier one, and every name that one read still holds the same value, SaTeX makes its assignments and `\write`s again without running it. A run that forked, reported something or read the clock or random generator is not kept. Calls shorter than `limits.call_memo_steps` are not worth keeping.

### Package caches

Loading a package is slow and mostly gives the same result, so SaTeX stores it in **segments** and reuses a segment if the values it looked at lead to the same result.

| What the load did with a value | Stored | Reused when |
| --- | --- | --- |
| passed it on: copy, `\advance`, `\the` in `\edef`, into a macro | a formula such as "value plus 2" | the formula has a result without overflow |
| tested it with `\ifnum` | comparison and outcome | the outcome is the same |
| used it any other way | the exact value | the value is the same |

So one cache serves every date and job, and `datetime2` still prints the new date. A package's Lua code runs again, since Lua state cannot be stored.

### What a package reads and writes

Do two packages conflict? For each package and class, SaTeX notes the names it reads and writes while loading, its **footprint**. Two packages can be loaded in either order if neither writes a name the other reads or writes.

`\def\x` is a blind write, so the last package wins. `\newcommand\x` asks first. `\patchcmd\x` reads the old body and writes a patched one. A command in a macro body is only mentioned, until the body runs. A footprint is complete only if the run reached the end and followed everything.

## Limits that end a loop or line

### The step limit of a line

The analysis ends even on a runaway loop because the work per source line is limited. A **step** is one unit of work, such as reading a token.

Past `limits.line_steps` (in the body `limits.text_line_steps`) the running commands are abandoned, what they assigned is unknown, and the rest of the line is read (`line-budget-cut`). If the line runs over again, it is skipped (`stalled-line-skipped`), and after `limits.line_overruns` cuts the run stops (`budget-exhausted`).

Once `limits.site_forks` widened a choice on a line, the line works on unknown values and finds little more. Each further step then counts `limits.widened_step_cost` times.

### Where floats and marks land

SaTeX does not place lines on pages, so it cannot know where a float fits or where `\pdfsavepos` ends up. These points are assumed.

- **Floats.** A test in an output routine or around `\clearpage` takes its first arm, so a float fits where it is tried (`page-one-arm`, `analysis.assume_page_one_arm`). A command that asks how full the page is takes the last arm. A loop that such arms bring back to an earlier state tries their other combinations next, and is only possibly endless if none ends it. Errors in skipped arms are not reported.
- **Positions.** `\pdflastxpos` reads the middle of the page (`position-assumed`, `analysis.assume_positions`).
- **Random numbers** are any number in their range. One drawn while a package loads is the middle of the range (`random-assumed`, `analysis.assume_package_random`), because packages build names from it.

### How loops and recursion are cut off

**Cutting** a loop means to stop following it and to go on with unknown values. A counting loop is exact for `limits.count_rounds` passes, a loop with an unknown bound widens after `limits.widen_after`, a macro that calls itself under an undecided test is approximated past `limits.recursion_depth`, and one place in a line forks at most `limits.site_forks` times. A loop over a known list runs exactly. At a cut, only what was written since the loop began is widened. A name the skipped text would define gets an unknown meaning, so it still exists, and groups and conditionals it opened are closed (`unbalanced-path`).

## Reanalyzing after an edit

How does your editor answer quickly after a change? SaTeX does not start over. It continues from a saved state before your change and stops as soon as the new run reaches the same state as the old one. The result is that of a full run. A **saved state** is a copy of the run at one line ([`checkpoint.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/checkpoint.rs)).

The new run resumes at the last state that read nothing you changed. It can reuse the old results once it has the same remaining text, definitions, open groups and page as the old run. An edit that adds a `\label` or a use of a command shifts the numbering, and SaTeX runs to the end. [Caches and edits](how-satex-works.md#12-caches-and-edits) shows an example. `limits.checkpoints` and the other `limits.checkpoint_*` settings bound the saved states, never a result.

## The join, in general

How do ten undecided tests not give 1024 paths? A join makes one path of them that covers all.

```latex
\ifnum\pdfuniformdeviate2=0 \def\x{yes}\else \def\x{no}\def\y{maybe}\fi
Answer: \x.
\y
```

SaTeX typesets `Answer: {no|yes}.` and warns that `\y` is undefined on an undecided path. Every domain keeps exact values while there are few enough of them, and past its limit one coarser description that contains them all. So two values can always be joined, at worst to "anything".

### What a join keeps

- **All arms.** A conditional, a name with several meanings and a test of the mode run every arm and join everything, global assignments too. With `arm_joins` (on by default), arms in an `\edef` join inside its body, so twelve tests there are twelve forks and not 4096 runs.
- **Names** that only one arm defined are "that definition or undefined". `\ifx` on such a name forks by its answer.
- **Registers** keep every value they got on some path.
- **Groups.** At a group end each path restores what TeX would ([tex.web § 283](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L6070)).
- **Text set so far** belongs to the path, so paths that set different text keep both. Paths in different modes are an exception, see [known limits](#known-limits).

### Which paths can join

Two paths join between two commands if they have the same input, open conditionals, open groups and pending scans. The path furthest behind runs next, so that paths can meet. Input that differs only in text joins around one token for either part: `Hello Alice!` and `Hello Bob!` become `Hello ⟨Alice or Bob⟩!`. Paths stay apart if their category codes, pending prefixes (`\global`), open boxes or remaining code differ.

### What hover and lints learn from all paths

Hover and `explain` list every text any path gave a name at a definition site. This list does not change the run. With different parameters, or more than `limits.meaning_set` texts, the listed text is unknown.

An `Overfull \hbox` is reported at the command that finished the line. It is skipped by layout lints unless every run of the call was exact (one path, all widths known).

### Loops

A loop joins each pass into the state at its head until a pass adds nothing. `limits.site_forks` counts anew after a pass that changed only the text left to read. After `limits.widen_after` passes it widens, as for [numbers](#loops-that-count) and [definitions](#widening-definitions-in-loops), and reports `undecided-loop`. A loop still growing after twice as many passes is summarized: everything it writes may hold anything (`recursion-widened`).

### Values that belong together after a join

Joining each name alone forgets which values came from the same arm.

```latex
\ifnum\pdfuniformdeviate2=0 \def\a{1}\def\b{one}\else\def\a{2}\def\b{two}\fi
\ifnum\a=1 First: \b.\else Second: \b.\fi
```

SaTeX typesets `First: one.` or `Second: two.`, never `First: two.` It remembers which value of one name goes with which of another (`Corr` in [`env.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/env.rs)). pgfmath needs this: without it SaTeX could take an operator off a stack that never held it and report a missing number that no run has.

A test that tells which arm ran also fixes the paired names. A name written after the join leaves the pairing. Past `limits.join_arms` arms, the name with the most values leaves first.

### Joins at `\fi`

The arms of an undecided conditional that reach its `\fi` continue as one path ([tex.web §§ 489](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9601), [498](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9711)). Arms that remove their `\fi` first, as `\expandafter\@firstoftwo` does, join where they meet again. A test on a range splits it: a length from 0pt to 345pt against 100pt gives a path above and a path up to 100pt. A loop that opens one more group in every pass would never join, so one open group may stand for any number of copies, and `\currentgrouplevel` gives a range. [`satex query controls`](queries.md#controls) can leave a switch undecided so that both arms run.

### Assignments that may be global

If only one path says `\global`, or `\globaldefs` is unknown ([tex.web §§ 279](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L6010), [283](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L6070)), the value saved for each open group becomes the old or the new one.

### Paths dropped because of an error

With `analysis.assume_compiles` (on by default), a path on which package or kernel code raises a certain error is dropped if another path compiles (`assumed-compiles`). When one of several texts is expanded, a text it fails on is left out in the same way. Your own files never drop a path. This is wrong if your document does take the path, and then values from it are missing.

## Where precision is lost

Past a limit a value gets less precise, and SaTeX reports it. [Configuration](configuration.md#configurable-limits-for-the-analysis) tells which limits to change. Time and memory limits only stop the run. All limits and their defaults:

| setting | default | what it bounds |
| --- | --- | --- |
| [`limits.choices`](configuration.md#configurable-limits-for-the-analysis) | 8 | Undecided `\if`s one command may split into separate paths. Past them its result is unknown text, reported as an `assumption`. Raise it if a command with many conditionals gives unknown text. Runs get slower. |
| [`limits.site_forks`](configuration.md#configurable-limits-for-the-analysis) | 64 | Paths one place in a source line may start. Past them an `\if` there is not followed both ways, and SaTeX assumes the effects of either arm (`site-forks-widened`). Lower it if a `\foreach` with unknown bounds takes too long. 0 turns the limit off. |
| [`limits.digit_lengths`](configuration.md#configurable-limits-for-the-analysis) | 3 | A number of unknown size read digit by digit, as by `\the`, is split by its number of digits, one path each, up to this many. With 3, a count from 0 to 214 gives a path each for one, two and three digits. Raise it if code that compares such a number is reported as imprecise. Wide ranges then cost more paths. |
| [`limits.parshape_lines`](configuration.md#configurable-limits-for-the-analysis) | 64 | Lines of a `\parshape` whose indent and length are kept. Later lines are unknown. Raise it for a longer shape. |
| [`limits.paths`](configuration.md#configurable-limits-for-the-analysis) | 16 | Paths kept apart at the same time. Past them two paths at one place are merged. Raise it for more precise results at the cost of time and memory. |
| [`limits.meaning_splits`](configuration.md#configurable-limits-for-the-analysis) | 4 | How often one command may split the run by the meanings of a name, such as `\x` defined differently in two branches. Past it, or at 0, the name reads as unknown. |
| [`limits.widen_after`](configuration.md#configurable-limits-for-the-analysis) | 3 | Passes of a loop followed exactly before values that still change become ranges. With 3, a counter in a `\loop` with an unknown end is a range after the third pass. Raise it if short loops come out imprecise. |
| [`limits.recursion_depth`](configuration.md#configurable-limits-for-the-analysis) | 100 | Rounds of a recursion under an undecided `\if` that are followed before the deeper ones are approximated. Raise it if a deep recursion comes out imprecise. |
| [`limits.loop_heads`](configuration.md#configurable-limits-for-the-analysis) | 512 | Loops whose merged state is remembered. Past them the oldest is forgotten. Raise it for documents with very many loops. |
| [`limits.call_summary_after`](configuration.md#configurable-limits-for-the-analysis) | 2 | Runs of one call at one place after which a call with unknown arguments reuses their merged result, so a repeated `\pgfmathparse{\x}` costs one step. 0 always runs the call. |
| [`limits.rest_splits`](configuration.md#configurable-limits-for-the-analysis) | 8 | How often a macro that takes unknown text apart may split the same remainder at a delimiter before it counts as holding no more. Raise it if long lists of unknown text come out short. |
| [`limits.scan_forks`](configuration.md#configurable-limits-for-the-analysis) | 64 | Undecided choices one number scan may meet before the expansion around it is cut. 0 for no limit. |
| [`limits.call_learn_after`](configuration.md#configurable-limits-for-the-analysis) | 2 | Runs of a definition on different arguments after which `analysis.assume_call_learned_effect` may reuse what they left behind. 0 never does. |
| [`limits.call_learn_forks`](configuration.md#configurable-limits-for-the-analysis) | 2 | Undecided choices a call of such a definition may meet before it takes over the learned effect. Raise it to run more of each call. |
| [`limits.name_spellings`](configuration.md#configurable-limits-for-the-analysis) | 100 | Names a `\csname` containing unknown digits is looked up as one by one. Two digits give 100. Past them it may be any name with the same surrounding text. |
| [`limits.meaning_set`](configuration.md#configurable-limits-for-the-analysis) | 8 | Meanings a name keeps after branches join. Past them its meaning is unknown. |
| [`limits.value_set`](configuration.md#configurable-limits-for-the-analysis) | 8 | Exact values a count or length keeps after branches join. With 8, a ninth value turns the set into the range from the smallest to the largest. Raise it if a finding needs the exact values. |

Past `limits.choices` undecided conditionals in one command, both arms are skipped and one unknown token stands for them (`undecided-condition`). SaTeX still walks skipped and cut code and notes what it could change (`joined-code-may-define`): names it defines may be defined, registers it assigns may hold anything. Unknown text that may hold any name is reported as `unknown-text-run`, and `satex lint` calls the run incomplete.

### `.dtx` and `.ins` files

SaTeX [runs docstrip](how-satex-works.md#documented-sources) and checks each written file. If no batch file makes any file, it turns on every guard except `driver` and reports `product-assumed`.

## Known limits

SaTeX aims to miss nothing. Here it can.

| Case | What can be missed |
| --- | --- |
| running a character whose category is unknown | only its active definition runs ([tex.web §§ 232](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L4811), [344](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7286)), not opening a group or math |
| running unknown text, or a `\csname` of it | it may be any command. SaTeX assumes it changes nothing (`unknown-text-run`) |
| a recursion cut at its bound | lines it would still write to open files |
| a file written with unknown text that also exists on disk | the file on disk is read |
| a byte that is not UTF-8 in the main file under pdfTeX | LaTeX's `Invalid UTF-8 byte` error |
| a loop through several places in the code | recognized only through an undecided conditional, otherwise stopped by the step limit |
| paths in different modes joined at `\fi` | text set afterwards may be lost on both |
| a definition first run before `\begin{document}` or loaded from the cache | it counts as the first path's |
| a list of names widened without running the loop again | names a further pass would add |

## Soundness invariant

Every value SaTeX keeps is exact or contains every value a real run could have. Where SaTeX cannot follow something, it makes the value less precise and records why. So every construct is handled in one of three ways:

- exactly as TeX does it,
- with more results than TeX has, reported as a diagnostic (a message in the output),
- under a named assumption (an `analysis.assume_*` setting), which is reported.

A finding can therefore be a false alarm where a limit was reached. The cases where something can be missed are under [known limits](#known-limits). [SEMANTICS § 14](https://eagleoutice.github.io/satex-analyzer/SEMANTICS#14-where-satex-is-not-exact) lists where SaTeX allows more results than TeX.

### When a finding is certain

An **error** means that every run of your document has it. A warning or info means SaTeX is not sure. One mechanism decides this for every rule. A fact is certain if no undecided conditional or forked path encloses it and the mode is known. Some events make everything after them uncertain: something SaTeX could not follow, and assumptions that stand in for lost state such as `unknown-text-run` (the list is `rest` in [`facts.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/analysis/facts.rs)).

| What SaTeX knows at the place | Finding | Note |
|---|---|---|
| all certain | error | none |
| an undecided path | warning | "(possibly)" |
| after an assumption | warning | "(if the assumption at … holds)" |
| after something SaTeX could not follow, such as a missing file | withheld | "may follow from the analysis gap at …: check that first" |
| an undecided path after an approximation | withheld | "(possibly, after the approximation at …)" |

A withheld finding has the category `precision`. `satex lint` only counts these, and `--filter category=precision` lists them.

Such uncertainty lasts for the rest of the run, because unknown text that SaTeX treated as doing nothing may have defined a name or ended the job. A missing `\end{document}` after such an event is reported as `analysis-ended-early`, not as `missing-end`. Settings about the surroundings in `satex.yaml`, such as the clock or stubs, and that package code compiles, are taken as given.
