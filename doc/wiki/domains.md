<!-- generated from doc/src/wiki/domains.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# Abstract domains

This page is for people who change SaTeX, or who want to know exactly why a result is vague. It describes how SaTeX stores a value that it does not know exactly.

An example: `\count1=\pdfuniformdeviate 10` sets a random number. `pdflatex` gets one number per run. SaTeX has to answer for every run, so it stores "a number from 0 to 9". Such a stored set of possibilities is an **abstract value**, and each kind of it is a **domain**. Each section below says what one domain can hold and how two of its values are combined. [How SaTeX works](how-satex-works.md#6-unknown-values) shows one example step by step. [What TeX does](../../SEMANTICS.md) describes TeX itself, and the [formal model](formal-semantics.md) states part of it in Lean. The places where SaTeX allows more results than TeX has are listed in [SEMANTICS § 14](https://eagleoutice.github.io/satex-analyzer/SEMANTICS#14-where-satex-is-not-exact).

SaTeX handles every construct in one of three ways:

- It does exactly what TeX does.
- It allows more results than TeX has and reports a diagnostic (a message in the output).
- It relies on a named assumption (an `analysis.assume_*` setting) and reports that.

The [soundness invariant](#soundness-invariant) states this in full.

These words are used on the whole page:

- A **path** is one possible course of a run, with one answer for each test SaTeX cannot decide.
- A **fork** splits a path into several at such a test.
- A **join** makes one state out of several paths. The state covers all of them. For example, `1` on one path and `2` on the other become "`1` or `2`".
- A **widening** is a join that gives up detail so that a loop ends. For example, a counter that was 1, 2, 3 becomes "1 or more".
- A **head** is the place a loop returns to. Each return is a **pass**. A recursion counts as a loop.

SaTeX limits forking. One command forks on at most `limits.choices` tests (default 8), and one place in a source line starts at most `limits.site_forks` paths (default 64). Where this page says that SaTeX **may not fork**, such a limit is reached. The `limits.*` names are settings in `satex.yaml`, listed with their defaults under [where precision is lost](#where-precision-is-lost).

The code for joining and widening:

| What is joined | Functions and file |
| --- | --- |
| numbers, sets of values, colors, glue | `Value::join`, `Num::widen` in [`crates/tex/src/engine/value.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/value.rs) |
| names and what they mean | `join`, `widen_slot` in [`crates/tex/src/engine/env.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/env.rs). The value of a register is joined as a `Value` |
| input that TeX has not read yet | `join_texts`, `widen_text` in [`crates/core/src/analysis/machine/explore.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/explore.rs) |
| files the document writes | `join_written`, `either_text` in [`crates/core/src/analysis/machine.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine.rs). That file has its own `join_texts`, which works on lines and not on tokens |
| effects of macro calls | `widen_slot`, called from [`crates/core/src/analysis/machine/calls.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/calls.rs) |

Sections:

- [Values of registers](#values-of-registers) and [sets of values](#sets-of-values)
- [Category codes](#category-codes), [other character codes](#case-math-and-spacing-codes), [colors](#colors), [commands with several definitions](#commands-with-several-definitions)
- [Modes and boxes](#modes-and-box-dimensions), [unknown text](#unknown-text), [argument types](#argument-types)
- [Files written in the run](#files-written-in-the-run), [names from unknown text](#names-from-unknown-text), [call summaries](#call-summaries)
- [The join](#the-join-in-general), [where precision is lost](#where-precision-is-lost), [known limits](#known-limits), [the soundness invariant](#soundness-invariant)

## Values of registers

Registers are where TeX keeps numbers, lengths and similar values, and many tests depend on them.

A register or parameter such as `\count1`, `\parindent` or `\toks0` may hold different values on different runs. SaTeX stores one of four things for it: the exact value, a range (`lo` to `hi`, called a **hull**), a few separate values or ranges (a **set**), or "anything". With only exact values, SaTeX would have to fork for every possible number.

| Kind | Exact | Range | Anything |
| --- | --- | --- | --- |
| count (`\count`, `\numexpr`) | `Int(i64)` | `Num { lo, hi }` | `[-2^31, 2^31-1]` |
| dimension (`\dimen`, `\dimexpr`) | `Dimen(Scaled)` | `Num`, in scaled points (65536sp = 1pt) | `[-2^31, 2^31-1]` (`Dim::ANY`) |
| glue, muglue (`\skip`, `\muskip`, `\glueexpr`) | `Glue` | `GlueHull`, one `Num` per component ([tex.web § 150](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L3147)) | `GlueHull::full()` |
| token list (`\toks`) | `Toks` | none. A list that no set can hold is `Unknown` | `Unknown` |
| color (`\color@⟨name⟩`) | `Color` | `Colors`, one `Num` per component | the full range of the color model |

The range of a dimension is the whole 32-bit range and not just up to `\maxdimen`, because `\advance` and sums of box sizes may pass `\maxdimen` ([tex.web §§ 656](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L13018), [1238](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23134)). A dimension that TeX reads from the input stays within `±\maxdimen` ([tex.web § 461](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9064)). `\advance` checks no glue component either and wraps around ([tex.web § 1239](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23143)). For a `\glueexpr` with unknown parts, SaTeX keeps a range for the width and allows anything for the rest.

One type, `OneOf`, holds the sets for all these kinds ([below](#sets-of-values)). Code that does not look at ranges and sets reads them as `Unknown` (`Env::value`). `Machine::int_parameter` returns a number only where there is exactly one. The source is [`crates/tex/src/engine/value.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/value.rs).

### Unknown numbers printed as text

Documents often print a number and read it again later, and the range must survive that.

TeX turns numbers into text with `\the` and `\number` and reads that text back as a number. If SaTeX forgot the range there, a recursion that counts with macros would never end. So `\the` of a number in a known range gives one token of **typed digits**. It stands for unknown digits and remembers the range of the number they spell. When TeX later reads these digits as a number, SaTeX uses that range.

- In the typeset text, typed digits show as `⟨0 or 1⟩`, `⟨0 to 1999⟩`, `⟨2 or more⟩` or `⟨any number⟩` (`Text::numbers`). Other unknown text shows as `⟨?⟩`.
- What `\write`, `\message` and `\scantokens` make of a text depends on `\escapechar`, `\newlinechar` and on whether a one-character name is a letter ([tex.web §§ 59](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L1514), [63](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L1590), [262](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L5588)). If such a setting has several possible values and the text shows the difference, SaTeX forks, one path per value (`Machine::settled`). Where it may not fork, the text is unknown.
- Texts that each spell one number join into one token of typed digits. While there are at most `limits.value_set` numbers, the token keeps them one by one. An `\edef` of a macro that may hold `7` or `70` gives `7` or `70`, not the range 7 to 70. `\ifnum` then decides each number on its own, and `\the` of a count register with such a set does the same.
- `\ifx` calls two macros equal when they hold the same tokens and the only unknown parts are typed digits. Other unknown text may differ between two copies.
- TeX reads no number above 2147483647 ([tex.web § 445](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L8773)), and the range is cut off there too. So `1` followed by the digits of any count from 0 up is a number from 10 to 2147483647.
- Known and typed digits read one after the other give one number: `9` followed by typed digits from 331 to 350 is a number from 9331 to 9350.
- `\meaning` and `\string` of a macro that holds typed digits give them back unchanged, as characters of category 12 ([tex.web § 465](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9172)). So a specification that xcolor cleans with `\meaning` keeps its range. `\meaning` of a register name whose number is a range, as after `\newcount` when the allocation counter is a range, prints typed digits.

### Loops that count

A counter in a loop takes a new value in every pass, so SaTeX has to stop following each one at some point.

Each pass of a loop may produce a new number. SaTeX follows a loop exactly for `limits.widen_after` passes and then widens.

- Widening a range keeps a bound that did not move. A bound that moved jumps to the end of TeX's 32-bit range: `[1,3]` widened with `[1,4]` is `[1,2147483647]` (`Num::widen`). `\advance` past 2147483647 wraps around to −2147483648 without an error ([tex.web § 1238](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23134)), so a count that a loop keeps advancing ends up as "any number". `satex trace` shows each widening as a `widen` event.
- A typed digits token is made with a range. Tests and joins never take it outside that range.
- If two passes differ only in digits, the tokens that both passes share at the start and end of the number stay. Only the middle becomes a typed token.
- A number that differs between passes gets a new token. The token of the first pass may be shared with a register: after `\edef\n{\the\K}`, a test on `\n` also tells SaTeX about `\K`. Reused for the loop's number, a test on that number would wrongly decide `\K` too.
- A macro that keeps the token from one pass to the next may hold an older number than the loop's. So SaTeX treats the answer of a test on such a number as one possibility, not as settled.

### Reading unknown digits one at a time

Some macros take a number apart digit by digit, which is hard when the digits are unknown.

TeX reads an argument without delimiter one token at a time ([tex.web § 392](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L8022)). Code such as `\def\first#1#2\stop` takes the first digit of an unknown number apart, so SaTeX has to fork by what the first digit is.

- One path reads `-` and then the digits, one reads `0`, and the others start with 1 to 9, one path per number of digits (`part_signs`, `digit_arms`). Beyond `limits.digit_lengths` digits, all longer numbers share one path. Reading on in that path forks the same way: the number ends here, or more digits follow (`rest_arms`). Each path narrows the range.
- Where SaTeX may not fork, the whole number is one argument. SaTeX reports this as the assumption `digits-read-as-one-token`: the macro is assumed to put the digits back together.
- A macro that only puts the argument back together (`#1#2\sep`) or tests its first character (`\if #1-`) gets the number whole, as TeX would produce the same text (`rejoined_params`).
- If the rest after the first token may be empty, SaTeX forks into "empty" and "not empty" (`split_rest`). Where it may not fork, SaTeX reports the assumption `rest-or-next-argument`: if the rest is empty, the next argument is read a second time.
- Where a fraction may have fewer digits than the macro reads (`#1.#2#3#4#5#6` behind a printed number with `00000` appended), no fork happens. The argument is one unknown digit.
- A delimiter may be a typed digit, as in pgfmath's `##1#1##2##3\stop`. It matches a digit of the text only if the number can be that digit. If it cannot, nothing forks. Otherwise SaTeX forks, and each path remembers what it learned about the number (`digit_delimiter`).

### Other places where unknown text meets a number

Unknown text can also stand inside or next to a number, and SaTeX has to allow for what it may add.

- In `\numexpr1\u\relax` with unknown `\u`, the unknown text may be absent, empty, or a whole part of the expression with operators and numbers. SaTeX takes one path for each. In the last case the result is anything.
- A `-` ends a run of digits, so `\numexpr 1\x` with a signed `\x` forks by sign: `1` minus the magnitude, or more digits. The result may be below 0 (`part_sign`).
- When `\number` prints digits followed by one typed number, it gives the same tokens again and not a new number. TeX drops leading zeros ([tex.web § 65](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L1613)). This keeps l3fp's trick of adding a leading `1` and taking it off again. Where the number may be larger than TeX's limit, this holds only for digits that a macro read whole to put them back together.
- Typed digits may be followed by one token that stands for several texts, as for the fraction that `\strip@pt` prints. SaTeX then reads each text separately. A text with unknown digits, such as a printed fraction, is read in full, so a set of printed dimensions keeps the range of each. Other unknown text may hold more digits, and then the number is unknown.
- In an undecided `\ifcase` whose arms are one character each (as in `\alphalph`), SaTeX does not fork. It produces one token that stands for any of these characters. The conditional stays open until its `\fi`. Arms with commands, empty arms and longer arms still fork.
- Token lists that are too many for a set keep their common outline. pgfmath's stacks with different top entries join into one stack with an unknown top, so reading an entry still finds its braces.

### Arithmetic and tests

This is what lets SaTeX decide a test although a value is unknown.

- `\ifnum` and `\ifdim` are decided if every value in the range gives the same answer. Otherwise SaTeX forks. `\ifpdfabsnum` does the same with the absolute values.
- SaTeX also remembers how a count or dimension was computed, as a sum of at most two unknown values, each times a factor, plus a constant: `k·x + m·y + c` (`Lin`). So `x - x` is 0 even when `x` is random, although its range says only that both sides lie between, say, 0 and 9. This survives `\advance`, `\multiply`, `\divide`, register reads and `\numexpr` as long as TeX's arithmetic is exact: no overflow ([tex.web §§ 104](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L2225)–[105](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L2254)), no wrap-around ([§ 1238](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23134)) and no division with a remainder. With more than two unknowns, or inexact arithmetic, only the range stays. Glue and box sizes have no formula. A join keeps a formula only if both paths computed the same one.
- A range around 0 can be marked as not containing 0 (`Num::nz`), for example after `\ifnum\x=0` was false. So the join of `[-6,-1]` and `[1,6]` still answers `\ifnum\x=0` with no.

## Sets of values

Often a value is one of a few and not anything in a range, and keeping them apart gives sharper answers.

If two paths set `\dimen0` to `[0pt,10pt]` and `[100pt,110pt]`, the join keeps both ranges. A single range `[0pt,110pt]` would allow 50pt, which no run produces. The type is `Value::OneOf`.

| Operation | What happens |
| --- | --- |
| join | All members of both sides. Ranges that overlap or touch become one. At most `limits.value_set` (8) exact members, or `limits.interval_set` (4) if a range is among them |
| widening | Beyond these limits, the set becomes one range around all members (`Value::join_hulls`). Only the gaps are lost. A side that is anything gives anything |
| test | `\ifnum` and `\ifdim` check each member. If the members disagree, SaTeX forks, and each path keeps the members that pass (`Num::narrow`). The paths join again at `\fi` |
| arithmetic | On the range around the set: exact for a single number, otherwise from the ends (`Num::lift`). A result that may wrap around the 32 bits ([tex.web § 1238](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23134)) becomes anything |

A test can also narrow the register behind an expression or a measurement. `\ifnum\numexpr\count1-10>0` narrows `\count1`, and so do the arms of `\ifcase`. A test of `\wd`, `\ht` or `\dp`, or of a dimension that `\the` printed into a macro, narrows that length.

Macro definitions use the same idea, see [commands with several definitions](#commands-with-several-definitions) (`limits.meaning_set`).

## Category codes

Category codes decide how TeX reads each character, so SaTeX has to know them before it can read your text.

The category code of a character decides how TeX reads it, for example as a letter or as the start of a command ([The TeXbook, chapter 7](https://ctan.org/pkg/texbook)). Other pages link to the rows of this table by their number.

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

Your document starts with the category codes that LaTeX has set for the ASCII characters once it is loaded. SaTeX loads LaTeX once, saves the result (the format cache) and starts from it. Under pdfTeX the bytes 128 to 255 are active, as `utf8.def` defines them. XeTeX and LuaTeX read characters and set their codes themselves.

### Characters with an unknown category code

Sometimes a test that SaTeX cannot decide changes how a character is read.

`\ifnum\x=1 \catcode`\@=11 \fi` with unknown `\x` leaves two ways to read `@`. SaTeX stores, for each character, the set of categories it may have (`CatcodeTable`, tex.web § 232).

- A join takes the union of both sets. At the end of a group, the saved set comes back. A code set with `\global` or under `\globaldefs` stays. If only some paths set it globally, both sets remain.
- `\the\catcode` gives the set of numbers.
- When TeX reads a character with several possible categories, SaTeX forks, one path per category. This applies in text, in command names and to the `\endlinechar` character. With more than four categories, the character becomes unknown text.
- A character that is either a letter or an "other" character does not fork in running text, because it is one of two tokens. Inside a command name it does fork, because it decides where the name ends.
- `\catcodetable` stores the sets with the table.

A number that names a register, a character or a stream must be in TeX's range, or TeX reports an error and uses 0 (tex.web §§ 433–437, 1232). For a range or set, SaTeX keeps the part inside the limits and adds 0 if some of it lies outside (`limit_open`). So `\count\n` with `\n` from -1 to 1 may write `\count0`.

## Case, math and spacing codes

TeX keeps more tables with one entry per character, for example for upper case and for math symbols.

`\lccode`, `\uccode`, `\sfcode`, `\mathcode` and `\delcode` are tables with one number per character ([tex.web § 1232](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23040)). Each entry is stored as a value like a register and joined the same way.

- A character code that may be one of several characters is read as their range and their set (`abs_exact`, [`crates/core/src/engine/scan.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/engine/scan.rs)).
- `\mathcode` keeps only one known code. A range or set written to it becomes unknown. A code that a table does not accept is TeX's "Invalid code" error, and 0 is used.
- `\lowercase` and `\uppercase` ([tex.web § 1288](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23608)) turn a character with a few possible codes into one token that stands for the converted characters. The category stays. An unknown code gives unknown text. Unknown text stays the same length, and the [kinds of characters](#unknown-text) it may hold grow to include what the conversion can produce. A digit or other character may then be any character of category 12. Digits that no code changes stay as they are.

## Colors

Colors are values too, and a document may set one color in one case and another in the other.

An xcolor color is a color model and one number per component, in xcolor's units. If two paths set a color differently, SaTeX keeps a range per component. With two different models it keeps no range, because converting would invent a value that xcolor never stored. The color is then anything. A few exact colors are kept as a set, as for any other value.

## Commands with several definitions

A command of yours may be defined differently depending on a test, and SaTeX has to remember all the possibilities.

After paths that define `\next` differently join, SaTeX does not give up on `\next`. It keeps the list of definitions it may have, up to `limits.meaning_set` of them ([`crates/tex/src/engine/env.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/env.rs)). A **meaning** is what a name stands for: a macro with its body, a primitive, a character or "undefined".

```tex
\ifx\a\b \let\next\foo \else \let\next\bar \fi
```

If SaTeX cannot decide the `\ifx`, `\next` may afterwards be `\foo` or `\bar`. If they are defined differently, `\ifx\next\foo` cannot be decided. Running `\next` forks into two paths that join again later. Code that does not look at the list treats the meaning as unknown.

What the commands do with such a name:

| Situation | What SaTeX does |
| --- | --- |
| `\ifx`, `\ifdefined`, `\ifcsname` | Decides the test if all definitions give the same answer. A list that was cut off at `limits.meaning_set` may include "undefined", so the test stays open |
| `\meaning` | One path per definition, including "undefined" ([tex.web § 296](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L6320)), also for active characters. Where it may not fork, it prints unknown text |
| running the command | One path per definition, up to `limits.meaning_splits` forks in one command. Beyond that the meaning is unknown |
| TeX only checks what kind of command it is: in skipped conditional code, where `\outer` is forbidden, at a `#` in a definition | One path per kind, if the kinds differ. Where it may not fork, one kind is assumed (`undecided-kind`). A name with unknown meaning, or unknown text in skipped code, is assumed to be no conditional (`unknown-kind`) |
| a scan that expands: a number, a keyword such as `plus`, an operand of `\if`, the `{` of a box | One path per definition, if one may expand ([tex.web § 380](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7821)). Where it may not fork, a value is unknown, and any other scan reports `unexpanded-name`. If unknown text may go on with a keyword outside a value, the assumption is `undecided-keyword` |
| `\ifx` against one definition | Forks into "equal" and "not equal". Each path keeps the definitions that give its answer |
| `\if`, `\ifcat` | Each definition gives its character code and category, or counts as a command. Decided if all agree. A definition that expands forks, unless `\noexpand` stops it ([tex.web § 506](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9814)) |
| `\expandafter`, `\edef` | If none of the definitions expands (a font, `\relax`, a register, or in `\edef` a `\protected` macro), the token stays as it is |
| expansion in `\edef`, `\write`, `\expanded` | If all definitions are macros without parameters whose texts finish expanding on their own, the results form one token. Otherwise SaTeX takes a path per definition and joins at the end of the text. Where it may not fork, the rest of the text is unknown (`end_expansion`) |
| `\let` | Copies the whole list |
| saved format cache | Stores the list with the name. Otherwise a LaTeX command such as LuaLaTeX's `para/end` hook would be unknown, or a possibly undefined one would look defined |

### Widening definitions in loops

This section is about commands that change their definition again in every pass of a loop.

A loop may give a macro a new body in every pass, for example a list that grows by one entry. The list of definitions would then never stop growing. So SaTeX widens definitions, but only where a later pass runs from the joined result.

- If the only new thing is "undefined" (a name defined on one pass and not yet on another), nothing is widened. The list cannot grow further, so running such a name still runs its known definitions.
- At the head of a loop, and when a loop is summarized and its body runs once more from the summary, SaTeX tries to keep the structure of the texts:
  - Texts that differ only in numbers used as data (`{1.5pt}`, `\pgf@x=1.5pt`) become one text with typed digits (`numbers_join`). pgf's list of path coordinates would otherwise need one path per definition. So `\pgf@x=1.5pt` and `\pgf@x=2pt` become one text, while the `1` in `\count1` names a register and stays.
  - A text of command names only, such as LaTeX's float queues (`\@elt\bx@A…`), stays a list of definitions while it fits `limits.meaning_set`. Then it becomes one typed text that may hold the names seen in any order and number (`names_hull`, at most `limits.text_names` names). A float moved between queues remains a box.
  - Texts with the same operators (`+`, `.`) in the same places keep them. `12+1` and `345+1` become a number, `+`, `1`.
  - Texts keep the start and end they share (`common_ends`, `keep_ends`): `/a/` and `/a/b/` become `/a`, unknown text, `/`. So a pgfkeys path that grows by `piece/` in each pass still ends in `/`, and a macro that reads its argument up to a `/` still finds one.
  - Integers as `\the` prints them widen to an integer of the largest length, with an unknown sign if one may be negative (`printed_hull`). They never widen to digits that could read `08`.
- In other places SaTeX has not run everything that may write the macro, so the result must allow any text of the same [kinds](#unknown-text). This holds where SaTeX records only the [effect of a loop or call](#call-summaries) instead of running it: a loop summary toward the loop's start, a summary that was cut short, a call summarized by its effect and a group end that is not followed. Macros with the same parameters become one macro with unknown text. A macro whose texts are each one known command name (microtype's `\MT@font`) stays one of those names. The length that all texts share is kept. Anything else becomes an unknown meaning.

A widened macro of this kind is still a macro without parameters. So `\ifx` can still tell it apart from a primitive, a character or a macro with parameters.
## Modes and box dimensions

Sizes and spaces in TeX depend on where you are: in a paragraph, between paragraphs or in a formula.

TeX behaves differently in horizontal, vertical and math mode, and many packages measure boxes. [Path, fork and join](#abstract-domains) are explained at the top of the page. After a conditional that SaTeX cannot decide, one path may be inside a paragraph and the other between paragraphs. SaTeX then remembers both modes, so a later `\ifvmode` forks instead of guessing. Sizes work the same way: where the paths disagree, SaTeX keeps a range.

`Modes` ([`crates/core/src/engine/mode.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/engine/mode.rs)) is the set of TeX's six modes the run may be in ([tex.web § 211](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L4220)). `\ifvmode`, `\ifhmode`, `\ifmmode` and `\ifinner` are decided when all modes in the set give the same answer. A join takes the modes of both paths.

`Dim { lo, hi }` is one length, from `lo` to `hi`. Box sizes are added up as TeX does it (`hpack`, [tex.web § 649](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L12910), and `vpack`, [§ 668](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L13152)). If SaTeX cannot tell what an item adds, the size becomes any length (`Dim::ANY`). The item is never left out.

- **Join.** Each length becomes the smallest range that covers both paths. A font may move two letters closer (a kern) or replace them by one sign, such as fi (a ligature), so the width of a word's last letter depends on the next one ([§ 1034](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20114)). If the paths differ in that letter, SaTeX first adds every kern the font could put after it (`settled_for_join`). If it could start a ligature, the sizes become any length.
- **Unknown digits.** The width of an unknown digit ranges from the narrowest to the widest digit it may be. Kerns that the font may add before or after it are included. If it could form a ligature, the width is unknown. An unknown number is as many such digits as it may have. It has a sign only if it may be negative. In `cmr10` every digit is 5.00002pt wide, so `\the\count0` with a value between 10 and 99 still has a known width, 10.00003pt.

The end of the current list is what `\lastskip`, `\lastkern`, `\lastpenalty`, `\lastnodetype` and `\lastbox` read:

| Last item | What SaTeX keeps |
| --- | --- |
| glue | its width, its specification and whether it is math glue ([tex.web § 424](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L8517)) |
| character | its box, and whether it is a ligature (exact if the font's ligature and kern program was followed, [§§ 1034](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20114)–[1040](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20271)) |
| rule, insert, adjust, whatsit (a deferred command such as `\write`), math switch, math mode item | only the number `\lastnodetype` gives for it (3, 4, 6, 9, 10, 15) |
| box | hbox or vbox, so that `\lastbox` can take it back ([tex.web § 1080](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20962)), also after `\unvbox`. See below. |
| different kinds on different paths | the kind is unknown. Each of `\lastskip`, `\lastkern` and `\lastpenalty` reads the join of its values on the paths, with zero for a path whose item is of another kind |

Where the last item is not known at all, each query still gives only values that the engine can give: `\lastnodetype` is at least −1, `\badness` lies from 0 to 1000000, `\currentifbranch` from −1 to 1, and a glue order (0 for finite stretch, higher for `fil`, `fill`, `filll`) from 0 to 4.

- **Lines of a paragraph.** A paragraph that SaTeX broke completely keeps every line, with the interline glue and the penalties between lines ([tex.web §§ 889](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L17420)–[890](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L17438)). So `\lastbox` takes the lines back one by one with their sizes, and `\unhbox` of a line adds its width.
- **A box as the last item.** A paragraph's last line, an alignment row and an `\hbox` on a vertical list are the last item, unless a mark, insertion or `\vadjust` material may follow them ([tex.web § 655](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L12999)). Then `\lastnodetype` is unknown, and `\lastskip`, `\lastkern` and `\lastpenalty` range from zero to what that material may end with.
- **Alignments.** The last row keeps its size and column widths where all are known. `\lastbox` then gives the row and each cell, with a height between 0pt and the row's height ([tex.web § 809](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15920)). A `\valign` adds a list of unknown size, because its column sizes are not followed ([§ 774](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15318)).
- **One-line paragraphs.** A paragraph with no place where TeX may break it, and nothing else in its vertical box, is one line, whatever it contains ([tex.web § 863](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L16982)). If its size is unknown, the line has the list's height and depth as ranges. A mark, insertion or `\vadjust` in it keeps the line unknown.
- **Inline formulas** go into line breaking as pieces, split where a line may break inside the formula ([tex.web §§ 760](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14963)–[767](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15091), [866](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L17054)). If a piece is unknown, the whole formula counts as one item of unknown size.
- A list emptied by `\lastbox` is 0pt wide. An item that may be a box is never treated as "no box".

SaTeX also keeps the least number of items a list holds. While that number is above zero, the list is not empty, so in a vertical box `\lastnodetype` cannot be `-1`, the value for an empty list ([tex.web §§ 1080](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20962), [1105](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21264)).

SaTeX remembers the last four items of a list, so `\unskip`, `\unkern`, `\unpenalty` and `\lastbox` can step back through them. A box that follows another box on a vertical list adds the glue between lines before it, which counts as an item ([tex.web § 679](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L13312)). A box register keeps its own last item and the glue, kerns and penalties just before it. `\unvbox` and `\unhbox` put these items back, and `\box` and `\copy` carry them along. So `\unskip`, `\unkern`, `\unpenalty` and `\lastbox` after `\unvbox` see what TeX would see ([tex.web §§ 1105](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21264), [1110](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21332)).

For the last glue or kern added to a vertical list, SaTeX also remembers the list's size before it, so removing it restores that size exactly ([tex.web § 668](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L13152)). Removing another glue or kern that directly follows glue or a kern only reduces the height. In other cases the height and depth become unknown.

### Boxes

Packages often put text into a box to measure it.

After `\setbox0=\hbox{Hello}`, `\the\wd0` prints a width. SaTeX computes it from the font's metrics the way TeX does. A font without metrics, or an item it cannot follow, gives an unknown size.

A box register holds width, height and depth as ranges, read by `\wd`, `\ht` and `\dp`. With them SaTeX stores the box's list of items and its natural size (the size before glue stretches or shrinks). Groups save and restore all of this like the box itself ([tex.web § 1077](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20915)). When paths are joined, each of these is joined on its own, so one unknown does not make the others unknown.

The register also keeps the `\write`s that were deferred while the box was built. The first `\box`, `\copy` or `\unhbox` adds nothing, since building the box already recorded them. Each later use writes them again ([tex.web § 1374](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L24914)). A `\label` in an `\sbox` used twice therefore defines its label twice. Because building the box already records the writes, a box that you never use still writes once in SaTeX, but not in TeX.

| Material | How its size is computed |
| --- | --- |
| characters | widths, heights, depths, kerns and ligatures from the font's metrics (TFM). Without metrics the size is unknown. |
| XeTeX and LuaTeX (luaotfload) fonts | read from the font file, see "Native fonts" below |
| `\hbox`, `\vbox`, `\vtop`, `\vcenter` | as TeX packs them ([tex.web §§ 649](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L12910), [668](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L13152), [736](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14454)). `vpack` moves depth beyond `\boxmaxdepth` into the height. `\vtop` is as high as the first item if that is a box or rule, else 0pt ([§ 1087](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21078)). |
| inline math | characters, `\mathchardef` atoms, italic corrections, spacing by atom class ([tex.web §§ 752](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14748)–[766](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15073)), `\mathsurround` at the closing `$` ([§ 1196](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22455)). See below. |
| display math | the lines before it ([tex.web § 1145](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21755)), then penalties, skips and the formula in display style ([§§ 1199](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22500)–[1205](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22604)). `\prevgraf` grows by three. `\predisplaysize` is not followed, so each skip may be the normal or the short one. An equation number is joined with a number on its own line unless it surely fits. A display-style fraction has an unknown size. |
| `\unhbox`, `\unvbox` | the natural size recorded when the box was packed ([tex.web § 1110](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21332)). The items of an hbox return to the list, so a paragraph can break them. |
| `\write`, `\openout`, `\closeout` | nothing if `\immediate`, else a whatsit ([tex.web §§ 1352](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L24702), [1375](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L24937)) |
| `\pdfextension` | a whatsit or nothing, without size ([LuaTeX manual § 3.2.2](https://ctan.org/pkg/luatex)) |
| `\discretionary` | its unbroken text ([tex.web §§ 651](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L12946), [1119](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21419)) |
| unknown box | all three sizes unknown |

**Math.** TeX sets a formula when it ends, with the math fonts (families) that are selected then. SaTeX knows the size only if no family changes after the formula's first symbol. SaTeX follows operators with scripts or limits ([tex.web §§ 749](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14663)–[751](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14725)), `\left`…`\right` delimiters ([§§ 706](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L13890)–[714](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14042), [760](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14963)–[762](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15009)), math accents ([§ 738](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14493)), radicals ([§ 737](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14466)) and groups with scripts ([§ 1186](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22324)). Delimiters around a list of unknown height take the range of all sizes that could be picked. A delimiter, accent or radical that differs between paths, `\middle`, and lost groups make the size unknown.

**Native fonts** are the OpenType and system fonts of XeTeX and LuaTeX. SaTeX reads each glyph's width and bounding box, and the pair kerns (`GPOS`) and standard ligatures (`liga`) of the font features that are on in every case. XeTeX rounds a word's width once in single precision. LuaTeX rounds each glyph and kern. If another substitution rule of the font, or a TECkit mapping (XeTeX's `Mapping=tex-text`), may change a glyph, its size covers everything it could become. So does a font with contextual lookups, AAT tables or variations. luaotfload's `\fontdimen`s are ranges.

**Items of a box.** An hbox remembers its items for `\unhbox`. A vertical list remembers its boxes, rules, glue, kerns, penalties, whatsits and marks. With this list, `\vsplit` runs TeX's own algorithm for splitting a box exactly ([tex.web §§ 968](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L18857)–[977](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19032)). Without it, the split part gets the requested height, and SaTeX knows only bounds for the rest. Marks, inserts and `\vadjust` material move out of a line into the surrounding list ([§ 655](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L12999)). A recorded box says whether it is an hbox or a vbox, so `\lastbox` in an output routine finds it on the page.

**Pages.** The lines of a paragraph are also recorded on the main list, so marks and sizes of a page of text are known. SaTeX replaces everything between the first and the last box of a page by one item. So if you edit a line and its height stays the same, the stored page does not change. Where such a page would split is unknown, so `\vsplit` of it is as vague as without a list.

- **The page box.** At a forced page break, such as `\newpage`, `\box255` (the box the output routine reads) gets the page's items. The break penalty is left out, and the glue set by `\topskip` stands before the first box ([tex.web §§ 1001](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19509), [1017](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19791)). This needs a stored list that adds up to the page's natural size. A page that a paragraph made longer than its goal height has no list, because TeX broke it earlier ([§ 1005](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19552)).
- **Forced breaks.** A vbox register knows whether it may contain one. If it may contain one that no stored list shows, any number of breaks may be there. After `\vsplit`, the rest keeps the breaks of its list ([tex.web § 977](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19032)). `\vsplit` to `\maxdimen` of a list without forced breaks takes it whole ([§§ 972](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L18944)–[974](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L18983)).
- **Infinite shrink.** Glue that can shrink without limit, such as `\hskip 0pt minus 1fil`, is an error in a paragraph ([tex.web § 826](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L16287)), on a page ([§ 1004](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19531)) and in a split box ([§ 976](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19008)). SaTeX keeps the least and the most number of such glues. The error is certain if there is at least one, and otherwise only possible. Glue of unknown size is not counted.
- **Output routine.** What it leaves on the page goes in front of what is waiting, and TeX's page builder continues over it ([tex.web § 1026](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19934)). Glue, kerns and penalties on an empty page are dropped ([§ 1000](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19481)). A forced penalty on a page with a box fires the routine again ([§ 1005](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19552)), up to `\maxdeadcycles` times ([§ 1024](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19915)). LaTeX relies on this: the empty box in `\vbox{}\clearpage` makes the output routine run again in the second column and write the page out.
- **`\insertpenalties`** is 0 until an insert comes, then unknown until a page without one has ended ([tex.web §§ 1010](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19654), [1023](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19900)).
- **Overfull rule.** An `\hbox` that is too narrow ends in a rule as wide as `\overfullrule` ([tex.web § 666](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L13130)), which `\unhbox` finds. If the excess is unknown and the rule is wider than 0pt, the box may contain it. Cells and rows of an alignment never get this rule ([§ 804](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15836)).
- **`\vadjust` breaks.** A paragraph keeps the forced page breaks inside its `\vadjust` material in order, each with whether a box comes before it. LaTeX's floats use such breaks. They reach the page after the paragraph's lines ([tex.web § 889](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L17420)). A pattern that repeats is stored once, with its number of repeats, and at most 7 different patterns are kept apart (`FORCED`). If the number of breaks is not known, SaTeX follows each number on its own path. Past 7, or where it may not fork, it reports `page-breaks-cut`: page numbers from there on may differ.
- **Formulas.** The size of a formula is unknown if two paths differ in a superscript or subscript, in the class of a symbol (operator, relation and so on) or in the denominator of a fraction. If they differ only in the symbol itself, the size becomes unknown once a superscript or subscript follows.
- **Main vertical list.** SaTeX follows TeX's page from the start ([tex.web § 991](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19369)): discardable items on an empty page are dropped ([§ 1000](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19481)), the first box takes `\topskip` glue ([§ 1001](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19509)), and `\pagetotal` excludes glue and kerns still waiting ([§§ 1003](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19524), [1004](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19531)). A page starting after a whatsit can break at its `\topskip` ([§ 973](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L18964)), which LaTeX's `\clearpage` relies on. The rows of `\halign` and boxes in `\noalign` start the page like a box does ([§ 812](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15979)). SaTeX does not end a page that text alone fills. The length it keeps then says how many pages the text fills, not where each one ends, so `\pagetotal` past the page's goal is a range that starts at 0.
- **Breaks on the page.** A vertical list keeps its forced breaks in order, and they move with it through `\unvbox`, `\noalign` and `\vadjust`. A page ends at them at once, at the `\unvbox` rather than at the next box or penalty as in TeX ([tex.web § 1110](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21332)). A penalty of unknown value may be a break. An output routine can read the goal and total of the page that fired it ([§ 421](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L8492)). The other page dimensions, such as `\pagestretch`, are unknown there. If paths differ on whether a page holds a box, a forced break splits them.
- **Inserts and floats.** The first box fixes the goal and `\maxdepth` ([tex.web § 987](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19314)). After it, only `\pagegoal=` ([§ 1245](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23248)) and inserts change the goal, so the goal is a range. When the page ends, the box of each kind of insert on it, such as footnotes, gets an unknown size ([§ 1018](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19821)). An insert that is too large may be split across pages ([§§ 1010](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19654), [1020](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19848)). If the rest of a split page is not recorded, the contents of the insert boxes on later pages are unknown.
- **End of the document.** While something is still left to print, `\end` adds an empty line, `\vfill` and a forced page break, and then TeX tries `\end` again ([tex.web § 1054](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20477)). Something is left while the page surely holds material, glue or a kern surely waits to be placed, or `\deadcycles` is not 0. SaTeX repeats this at most `\maxdeadcycles` times. A box that fills a page to the end goes on the next one.
- **`\badness`** tells how far the glue of a box had to stretch or shrink. For a box built to a given size, SaTeX derives it from the glue's stretch and shrink, and whether they are infinite ([tex.web §§ 658](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L13045)–[667](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L13143)).

### Math parameters

The spacing of formulas depends on many lengths that code can read.

TeX spaces formulas with about 50 lengths for each of the styles (display, text, script, scriptscript). SaTeX looks up each one in the place where the engine would (`math_param` in [`crates/core/src/engine/umath.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/engine/umath.rs)).

- **TeX and pdfTeX** read them from the fonts of math families 2 and 3 as they set a formula ([tex.web §§ 700](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L13804)–[701](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L13835)).
- **LuaTeX** keeps one value per parameter and style. A math font assigned to a family copies its values there (`\fontdimen`s of an old font, `MATH` constants of an OpenType one). `\Umath…` changes one. Both end with the group.
- In LuaTeX, the space between two atoms follows `\thinmuskip`, `\medmuskip` and `\thickmuskip` until it is set on its own.
- If the style or value is unknown, every value it may have set becomes unknown. A parameter that was never set reads as `\maxdimen` (16383.99998pt), TeX's largest length.
- TeX reads `\nulldelimiterspace`, `\scriptspace`, `\delimiterfactor`, `\delimitershortfall`, the three math skips, `\binoppenalty` and `\relpenalty` when a formula ends ([tex.web §§ 719](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14140)–[767](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15091)). SaTeX reads them earlier, at the atom that needs them, and keeps the first value of each (`formula_param`). If a parameter has changed by the end of the formula, the size is unknown. Plain TeX's `\big` sets `\nulldelimiterspace` after its `\right.`, so its box size is unknown. amsmath sets it first, so its size is known.

### LuaTeX: attributes, directions and saved boxes

LuaTeX adds its own values to what TeX keeps.

`\attribute1=5` sets an attribute that later Lua code may read. SaTeX keeps the value but does not interpret what Lua does with it.

- **Attributes** are registers like `\count`, with −2147483647 meaning unset.
- **Directions** ([`crates/core/src/engine/direction.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/engine/direction.rs)) are numbers from 0 to 3. A vertical direction, which sets text from top to bottom, turns boxes, so no list has a known size after one is used.
- **Saved boxes and images** share one counter and keep width, height and depth. If you use such a box or image at a size other than its own, the result is a range of 1sp (TeX's smallest length) to each side, because SaTeX does not follow the engine's rounding.
- **`\U…` math commands** that have a classic TeX counterpart act like it. The others (`\Uroot`, `\Uskewed`, `\Uhextensible`, delimiters of a given size) are parsed correctly, but their size is unknown.
- **`\hjcode`, `\hyphenationmin`, `\prehyphenchar`** and related parameters read back exactly for each language. After any of them, where words break is unknown.

### pTeX and upTeX: kanji

This section says what SaTeX knows about Japanese documents.

pTeX and upTeX typeset Japanese. SaTeX reads their input and keeps the kanji as characters, but most sizes of Japanese text are unknown.

- **Kanji tokens** ([`crates/tex/src/engine/kanji.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/kanji.rs)) have the category that `\kcatcode` gives their Unicode block (upTeX) or JIS X 0208 row (pTeX). `\number` of one is its Unicode number in upTeX and its EUC-JP code in pTeX. A line ending in one ends without a space.
- **Input.** Files are read as UTF-8, and ISO-2022-JP is recognized anywhere. pTeX also reads EUC-JP and Shift_JIS. upTeX does not.
- **Directions.** `\tate`, `\yoko` and `\dtou` are tracked for each list. A box keeps the direction it was built in, and `\wd`, `\ht` and `\dp` give its size as seen from the list that asks, so a vertical box in horizontal text has its width and height swapped. If a test SaTeX cannot decide may have turned a list, the sizes of its boxes are unknown.
- **Widths.** One kanji is as wide as its font metric file (JFM) says. Several together have an unknown width, because `\kanjiskip` and the metric file's glue stand between them.
- **Line breaking** at kanji (`\prebreakpenalty`, `\postbreakpenalty`, `\inhibitglue`) is not followed. The lines of such a paragraph are unknown.

### Marks

Marks are how TeX finds out which section a page is in, for its header.

`\firstmark` and `\botmark` feed running headers, for example in `\markboth`. If SaTeX knows the items of the page, it gives the exact marks (`\topmarks`, `\firstmarks`, `\botmarks` for each class, and the split marks after `\vsplit`, [tex.web §§ 979](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19081), [1012](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19693)–[1014](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19744)). Otherwise a class holds any of the texts given so far, or nothing. A mark with an unknown class number makes all classes unknown.

### Paragraphs and line breaking

Code can ask into how many lines a paragraph breaks.

The number of lines of a paragraph decides `\prevgraf`, page breaks and more. If SaTeX knows everything in a paragraph in a vertical box, it breaks it like TeX does ([tex.web §§ 813](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15997)–[890](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L17438)). If it does not, it keeps a range of line counts.

| Case | Result |
| --- | --- |
| forced breaks (penalty at most −10000) | exact ([tex.web §§ 851](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L16750), [879](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L17297)) |
| all items known, plain parameters | TeX's line breaking with all three passes ([tex.web § 863](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L16982), [`linebreak.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/engine/linebreak.rs)): line count, sizes and `\prevgraf` are exact |
| everything fits because of infinite stretch or a low enough badness | one line ([tex.web §§ 817](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L16090), [851](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L16750)–[859](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L16900)) |
| otherwise | from one line up to one per breakpoint, rounded up to a power of two, with sizes between zero and the text's. Because of the rounding, typing one more word usually gives the same range, so SaTeX can [reuse](#reanalyzing-after-an-edit) what it computed after the paragraph. |

- **Counting breakpoints** where items are unknown: glue after an item that is not discardable, a penalty, a hyphen character, and each character after glue (the word may be hyphenated there). TeX gives up on hyphenating a word when a box, rule or formula follows its characters directly ([tex.web §§ 894](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L17540)–[899](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L17636)), so those characters do not count.
- **Line width** is `\hsize`. With `\parshape` or `\hangindent` it is unknown ([tex.web §§ 847](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L16676)–[848](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L16702)), unless all lines of the `\parshape` are the same.
- **`\parshape`** reads every line its count names ([tex.web § 1248](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23272)) but keeps only the first `limits.parshape_lines` (default 64). Later lines read back as unknown.
- **At `\par`**, final glue is dropped and `\parfillskip` added ([tex.web § 816](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L16066)). Interline glue comes from `\baselineskip` or `\lineskip` ([§ 679](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L13312)), and both are kept when either may apply. `\prevdepth` ([§ 219](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L4423)) and `\parskip` ([§ 1091](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21111)) are followed.
- **`\prevgraf`** belongs to the vertical list ([tex.web §§ 216](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L4368), [1244](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23232)). A `\vbox`, insertion, alignment or output routine starts at 0 and restores the outer count at its end.
- **Hyphenation** ([tex.web §§ 919](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L18072)–[965](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L18820)) uses the format's `\patterns` and `\hyphenation` lists ([`hyph.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/engine/hyph.rs)). Each possible hyphen appears as `·` in the typeset view. A paragraph of one line gets none ([§ 902](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L17669)). If a `\lccode` is unknown, a hyphen is assumed possible at every position. The language, `\lefthyphenmin` and `\righthyphenmin` (in LuaTeX also `\uchyph`) are those at the start of the paragraph ([§ 1091](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21111)). If one is unknown, or a word is in another language ([§ 1034](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20114)), a hyphen is again assumed possible everywhere. TeX first breaks a paragraph without hyphenation and tries again with it if the lines are too bad. A paragraph that needs this second try then has an unknown number of lines. A ligature hyphenates by its letters ([§§ 898](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L17617), [913](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L17967)–[916](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L18031)).
- **Changed parameters.** Line parameters are read at `\par`. If they changed after a line had already been set, the sizes become unknown.

## Unknown text

Besides numbers, a document can contain text that SaTeX cannot know, and it still keeps what it can about it.

Some text is only known when the document is compiled, for example what a user types for `\read-1 to\name`. SaTeX cannot know the characters, but it often knows what kind they are. `\the\count0` of an unknown count is digits and maybe a minus sign. That matters: a macro waiting for a `}` cannot find one in digits.

SaTeX calls the set of token kinds a piece of unknown text may hold its *class* ([`crates/tex/src/engine/tex.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/tex.rs)). Unknown text with a class is *typed text*. Typed text that is only digits is *typed digits*.

| Kind | Letter | Tokens |
| --- | --- | --- |
| `DIGIT` | `d` | `0`–`9`, category 12 |
| `SIGN` | `s` | `+ - . ,`, category 12 |
| `LETTER` | `l` | category 11 |
| `OTHER` | `o` | any other character except an opening brace, such as `:` or `$` |
| `SPACE` | `_` | category 10 |
| `BRACE` | `b` | balanced braces |
| `CS` | `c` | control sequences and active characters, so anything |
| `HEX` | `h` | a restriction: its letters and other characters are `0`–`9`, `A`–`F`, `a`–`f` |

```text
unknown text     all kinds
cs-free text     d s l o _ b
dimension text   d s l
number text      d s
typed digits     d, with a range [lo, hi]
```

- **Why the class matters.** A scan that ends at `}` finds nothing in text without `b`. One that ends at a space finds nothing without `_`. `\ifx` against a letter cannot match without `l`. Text without `c` contains no commands.
- **Names.** Typed text may list the commands it may contain (at most `limits.text_names`, beyond that any command). If it has no other kinds, it is a list of names, possibly empty. Joining more lists than `limits.meaning_set` gives one such text with all their names. Running it runs the named commands, each perhaps. A `\def` through it may define any of the names.
- **Delimited scans.** A macro argument ends at its delimiter. Unknown text holds a whole delimiter only if its kinds allow every token of it. Braces in typed text are balanced, so they never match. Text that could hold only the start of a delimiter may end where the rest of the delimiter follows. Text read from a file has one category code per character, so it never holds a delimiter with one character under two codes.
- **Rest of a text.** When a macro takes an argument from typed text, it puts the rest back. If the same place gets that rest again, as in a recursion that peels it off, SaTeX treats the levels as passes of one loop and ends them.
- **Reserved characters.** SaTeX marks unknown text with characters from the end of Unicode's plane 16 (from `U+10FD00`). If your files contain such a character, or create it (`^^^^^^10ffff`, `\Uchar`), SaTeX reads it as any text. A control character in a command name is kept separate from the ones SaTeX uses.
- **Typed digits** keep their range, so `\ifnum`, `\numexpr` and `\csname` can use it.
- **Hex.** `h` is kept only together with `l` or `o` and without `c`. A join keeps it only if both sides are hex. `\detokenize` keeps it unless braces or names are printed. A single `h` character has a code in `0`–`f`, so `` `#1<"80`` is decided.
- **Dropped text.** Where SaTeX dropped text to stay within a limit, an unknown token stands for it. `\ifx` on it is undecided against any token.
- **Joining texts.** Text that stands for several texts may hold every kind and name that any of them holds. Such a text can contain another one, or itself. SaTeX looks at most `limits.meaning_set` levels deep and at `limits.walk_texts` texts in one step, and takes the rest as unknown text, so this always ends.
- **Join and widening** take the union of the kinds. Text is surely non-empty only if both sides are. Widening moves toward "all kinds" and stops there.
- **Printing.** `\detokenize` and `\string` print the class ([tex.web § 464](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9142)).

[Stubs](configuration.md#stubs), your own descriptions in `satex.yaml` of what a command reads and returns, name these classes as results: `nothing`, `number` / `{ number: [lo, hi] }`, `dimen`, `{ text: digits | number | dimension | cs-free | any }`, `box` / `{ box: { width, height, depth } }`.

### Unknown characters and digits

This is the smallest kind of unknown text: one character.

Sometimes only one character is unknown. In `\the\count0` of an unknown count, the first character is a digit or `-`.

| Character | May be |
| --- | --- |
| `UNKNOWN_CHAR` | a digit or `-` (the first character `\the` prints for a number) |
| `UNKNOWN_DIGIT` | `0`–`9` |
| `UNKNOWN_NONZERO` | `1`–`9` |
| `UNKNOWN_HEX_OTHER` | `0`–`9`, `A`–`F`, `a`–`f`, category 12 |
| `UNKNOWN_HEX_LETTER` | `A`–`F`, `a`–`f`, category 11 |

`\the` never prints a number with a leading zero ([tex.web § 65](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L1613)). Reading the first digit of an unknown number therefore forks into `-` (digits follow), `0` (nothing follows) and `1`–`9` (maybe more digits follow). A loop that strips digits ends this way.

- **`\romannumeral`** of an unknown number gives typed text. For a small range it is one of the numerals.
- **End of a number.** Where paths differ only in the number, they join to typed digits over the range.
- **Sign.** A number that starts with a known digit has no sign, so it lies between 0 and 2³¹−1 ([tex.web § 445](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L8773)). A known last digit decides `\ifodd`.
- **Printed dimensions.** `\the` of an unknown dimension, glue or muglue prints digits, a point, up to five decimals and the unit. SaTeX remembers the range behind them. Reading it back gives a range again ([tex.web §§ 448](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L8829)–[458](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9009)), so bounds survive commands like pgfmath's `round`, `floor` and `int`. After `\the` of a dimension between 0pt and 9pt, reading it back is never above 9pt. Without a range, the value is anything up to ±16383pt ([§ 103](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L2199)). A value that may be negative may print as `-0.5pt`. If other digits come first, the decimals are any value.
- **Decimals.** When SaTeX reads a dimension, known and unknown decimal digits give bounds: `.` followed by digits from 8 to 9 is 0.8pt to 0.9pt and a bit more. TeX keeps 17 decimals ([tex.web § 452](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L8902)), so `.99999` followed by one more digit may round to `1pt`.
- **Glue.** `\the` of unknown glue prints a width and optional ` plus` and ` minus` parts ([tex.web § 178](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L3621)). Where a later glue scan reads it, each version is handled separately, so `\vskip\the\skip0` never leaves part of it as typeset text.

### Text with several possible values

Text is not always fully unknown: often it is one of a few texts.

After a conditional that SaTeX cannot decide, `\def\x{a}` on one side and `\def\x{b}` on the other leave a macro that is `a` or `b`. A *one-of token* stands for such a choice of a few texts. Its kinds are those of its texts. When SaTeX reads it, it picks one text, forking where needed, and each path then knows which text the token is. This is called **narrowing**.

- **Too many choices.** Beyond `limits.meaning_set` texts, SaTeX first joins texts of the same shape: unknown parts in the same places. Only if that is still too many does the token become typed text covering all of them. So numbers separated by spaces stay separated by spaces.
- **Expansion.** Where paths may not split, each text is expanded on its own. A text that leads back to itself (`\a` is `x` or `y\a`) is unknown text at that point.
- **Narrowing.** When `\ifx`, `\csname`, a scan or a keyword reads the token, each path keeps only the texts it took, in every copy of the token ([`machine.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine.rs)). Only a token made once is narrowed, because copies made in different passes of a loop may stand for different choices.
- **Macros and token registers** that a join left with several texts are remembered. When reading one of the texts leads to different commands, or a delimited scan would cut them differently, the path splits and the macro or register is narrowed too. Texts that differ only in data, such as digits, stay joined. So a property list you tested still has the same value when it is read again.
- **`\the\toks`** of such a register gives one one-of token on one path. Copying it, `\edef` or typesetting takes it whole.
- **Delimited arguments.** A known text without the delimiter cannot end the argument ([tex.web § 392](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L8022)). SaTeX therefore splits the choices into texts with unknown parts, texts without the delimiter and texts with it. Each text with the delimiter ends the argument at the delimiter it contains.
- **`\csname`.** There is a path per name it can spell, each with the text that spells it. `\ifcsname` parts only where it answers the names differently. The meaning is looked up when the token is read, not when it was made.
- **`\csname` without splitting.** Where no more paths may split, it gives one of the possible names. That name holds one of their meanings. TeX makes an undefined one `\relax` ([tex.web § 372](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7745)). SaTeX notes that each undefined one of them may be `\relax`, and no other name. Past `limits.choices` names that differ in a number, it notes the interval of that number. Past `limits.meaning_set` numbers in one place it notes any digits, so a loop that counts by names adds no name per pass. A later `\ifcsname`, `\ifdefined` or `\ifx` of such a name reads either, and a use of it is reported as undefined on an undecided path.
- **Impossible arms.** A join does not tie two names together, so an arm over joined text may be one that no real run takes. An error there, in package or kernel code, drops the arm if another path goes on (`assume_compiles`). The same holds for texts that could not match a package macro's parameter text, which would stop TeX with "doesn't match its definition".
- **Arguments used twice.** A macro that uses its argument twice makes one choice: reading a text narrows the other copy too.

### Length bounds on typed text

Knowing how long an unknown text can be helps SaTeX stop loops that read it.

`\the\count0` of an unknown count is at most 11 characters long ([tex.web § 65](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L1613)). SaTeX keeps such limits, at most 20 tokens, to know when a loop over the text must end.

| Source | Bound |
| --- | --- |
| `\the` or `\number` of a count | 11 ([tex.web § 65](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L1613)) |
| `\the` of a dimension | 14 ([tex.web § 103](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L2199)) |
| a value in a range | the digits of its larger end |
| the rest after reading one token | one less, where 0 means no text |
| a join | the larger bound |

Where SaTeX replaces several unknown tokens by one, the new bound is the sum of theirs.

SaTeX follows a loop for `limits.widen_after` passes and then widens. A pass that surely leaves less input to read is not counted, so such a loop runs to its end. So a loop that peels records off a list of unknown length, such as expl3's `l3str`, reads every record in order. A [loop summary](#call-summaries), what SaTeX records of a loop instead of running every pass, widens what the loop wrote compared with its start. A bound of a range that no pass changed stays. A changed one jumps to the end of TeX's number range.

### Names from unknown text

Documents build command names out of text, and part of that text may be unknown.

`\csname MT@inh@\x\endcsname` with an unknown `\x` defines or reads a name SaTeX does not fully know. SaTeX keeps the known parts of such a name, here `MT@inh@`, and treats all names that fit as one family ([`Wild` in `machine.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine.rs), [tex.web § 372](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7745)).

- **Reading a name.** A name of a family may be undefined, `\relax`, or one of up to `limits.meaning_set` meanings given to the family. More meanings than that mean it may be anything. Running it forks, one path per meaning. A macro that collects text, for example one note per line of a file, is kept as typed text so that the set does not grow with the input. Past 1024 families, SaTeX keeps only what they share.
- **Unread kernel.** If SaTeX has not loaded the format's own definitions (ConTeXt, or a LaTeX format of which it has no saved copy), every name may have any meaning. No name counts as undefined, and a test of one is undecided.
- **Extra parameters.** A call through such a name may reach a macro with more parameters than the call wrote. The parameters without an argument are unknown text, and the code that follows them in the macro is still run (pgf's `\pgf@colmarshal` needs this).
- **Numbers in names.** A name that contains one unknown number is kept as a name of its own for that number. For example, expl3 numbers its helper commands, and `\tl_map_inline:nn` defines and then calls the same `__tl_map_⟨n⟩:w`. Another definition that may hit this name is joined into it. A small range of numbers gives a path per value. The count register the digits came from is narrowed with it. `\ifcsname` over such names is decided without a split if all are defined or none is.
- **Definitions.** A definition of a partly unknown name may redefine every existing name that fits (known parts, kinds of characters, length). Each such name then may have the old or the new meaning. Past `limits.text_names` names, SaTeX assumes it redefines none of them. A name of entirely unknown text is assumed to be new, because otherwise every `\ifcsname` would be undecided. Both assumptions are reported as `unknown-name-defines-fresh`. After such an assumption, errors found later are reported as warnings ([When a finding is certain](#when-a-finding-is-certain)).
## Properties of the document

Tagging, the language, the title and the PDF version are properties that `\DocumentMetadata` and package code set. SaTeX asks TeX for them at `\begin{document}` and keeps each as one of these values, from the most to the least exact.

| Value | Meaning |
| --- | --- |
| empty | no code set it |
| a text | every path gives this text |
| one of several | each path gives one of these, and one of them may be empty |
| unknown | it may be anything |

The join is the union of the possible values. More values than `limits.value_set` become unknown, so the order has no endless chain and needs no widening.

A question to such a value has three answers: yes, no, and not decided. A rule reports a fault as certain when the answer is yes. It adds "which the run could not decide" when the answer is not decided, and it is silent only when the answer is no. So a document that is tagged on one path only still gets the tagging findings, with that note.

The language is the entry `/Lang` of the PDF catalog, which is what a screen reader gets, whichever code wrote it. Where the installation cannot answer for the catalog, it is the `lang` key.

### Who wrote a message

Some rules read what a package reports, such as "Alternative text for graphic is missing". The words alone prove nothing, because your document can print the same text with `\typeout`.

Every token knows the file it was read from, so SaTeX keeps with each message which parts of its text your files spell. A rule takes a message for a package's own only when the phrase it looks for comes from the package's code. The name in the message, such as the picture's file name, may well be yours. The same record tells a link target that you typed from one that a package built.

## Argument types

An argument type says what a command expects, such as a color or a length.

An editor can offer color names only if it knows that an argument is a color. SaTeX finds this out from how TeX reads the argument. Given `\newcommand\gap[1]{\vspace{#1}}` and a call `\gap{2pt}`, the argument of `\gap` is a length that can stretch (the type `glue`), because `\vspace` reads it as one. Much of this is seen only when a call runs, so a command that your document never calls may show no type.

`satex query explain` prints these types in its `types` field. It numbers the arguments by their place in the `usage` line, optional ones counted. The type lattice is in [`crates/core/src/analysis/roles.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/roles.rs).

A type stands for the set of texts an argument may hold. A type is below another when every text it admits is also admitted by the other.
The types form a tree. `any` is above all others, and `nothing` is below all others. Which type is below which follows what TeX itself accepts when it reads a number (`scan_int`, [tex.web § 440](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L8701)), a dimension (`scan_dimen`, [§ 448](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L8829)), glue (`scan_glue`, [§ 461](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9064)), the register of an assignment ([§ 1224](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22902)), a box number ([§ 1079](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20936)) or the name to define (`get_r_token`, [§ 1215](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22784)).
Where TeX expects a value, a register name stands for the register's value ([tex.web § 413](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L8345)). So `\parindent` counts as a dimension. A dimension is also accepted where glue is expected, as glue that cannot stretch or shrink.

![The types as a tree, the most general one at the left](img/types.svg)

In the diagram above, the most general type, `any`, stands at the left. Each family has one color: quantities (blue), registers (orange), keys and options (purple), files (teal), control sequences (red), expl3 variables (yellow) and text (green). Three or more types of one family with the same parent and no types below them are drawn together in one frame. `nothing` is left out.

The [types page](types.md#all-types) lists each type with an example.

- **Join.** When two uses of an argument disagree, it gets the nearest type above both (`Ty::join`). A dimen register and a skip register give `glue`. A label and a citation key give `key`. A `.bib` file and a `.tex` file give `file`. Because the types form a tree, the result is always one type.
- **expl3 variables.** When a function such as `\tl_new:N` or `\seq_put_right:cn` in your files defines or sets a name, that name gets the variable type of the function's module: a token list for `tl`, a sequence for `seq`. The type comes from the function that ran, not from how the variable's name ends. The `int`, `dim`, `skip` and `muskip` variables, and `box`, `ior` and `iow`, are registers and typed as such.
- **Where types come from.** First, from how TeX actually read the argument during the analysis. Otherwise from what SaTeX saw the argument used for: a label is a `key`, a loaded file is a `file`, the argument of `\bibdata` is a `.bib` file. Otherwise from the macro body: `#1` after `\penalty` is a number, `#1` at the start of an assignment is a `register`, and `#1` inside `\csname` is a `name` ([tex.web §§ 1057](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20524), [1224](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22902)).
- **Overlays and themes.** An argument that a macro reads between `<` and `>` (`\def\a<#1>`) is an overlay specification, beamer's way to say on which slides something appears, as in `<2->`. So the argument of `\newcommand\mine[1]{\only<#1>{y}}` is one, because of what `\only` does with it. A package that a command loads with a fixed prefix in front of its argument, as `\usetheme` loads `beamertheme⟨name⟩.sty`, gives a `theme` argument.
- **Wrappers.** A command that passes an argument on unchanged gets the type of that argument. With `\newcommand\col[1]{\textcolor{#1}{x}}`, `\newcommand\colw[1]{\col{#1}}` and a call `\colw{red}`, the argument of `\colw` is a color.
- **Missing arguments.** The type says what an argument holds when it stands there. What the command gets when it is left out is kept beside the type, as one of three answers: no value, a text (also an empty one), or unknown. In the run itself, no value is the marker text of LaTeX (`-NoValue-`, from the 2026-06-01 kernel on the token `\NoValue`), which is not the empty text. After a test SaTeX cannot decide, an argument that is missing on one path and empty on the other holds one of the two texts, and `\IfNoValueTF` then runs both of its arms.
- **Effect.** The editor uses the types to choose what to offer. They do not change the analysis.

## Which arguments a command takes

Hovers and completion need to know how many arguments a command has and which are optional.

SaTeX does not guess the arguments from the definition. It tries the command: a separate copy of the analysis state runs it and records what it reads. The test input does not come from your document: the command is followed by `*`, `[…]` or nothing, and then by ten groups `{X}`. So `\section` is found to take a star, an optional argument and a mandatory one, although its definition shows no parameter. The completion list, hovers, inserted snippets and the shipped package index all use this result. The code is `takes` in [`crates/core/src/analysis/probe.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/probe.rs).

A left-out optional argument is seen in the same way: SaTeX compares the call that has `[P]` with the call that has nothing, and reads what the command's code got in its place. The marker of LaTeX gives `o`, any other text gives `O{…}`.

A trial has four possible results.

| Result | What it means | What you see |
|---|---|---|
| not known yet | no trial has run for this name | the name alone, without a claim that it takes nothing. Asking about the name runs the trial |
| no answer | the trial ran and could not tell | the name alone, as above |
| incomplete | SaTeX saw these arguments, and there may be more. The trial reached its step limit, or the command read all ten test groups, so it may want more | the arguments followed by `…`, read as "at least these". For `\only`, `explain` prints `takes at least 1, the end not seen` |
| complete | all arguments. After them TeX went back to typesetting the test input as text, so the command reads no more | the whole call |

A trial follows TeX's rules.

- A character matched by a macro's parameter text (the `#1.` in `\def\a#1.{…}`) counts as read, whatever the macro does with it later ([tex.web § 391](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7997)). Looking ahead and then typesetting the same character does not end the call.
- If the command raises an error before it reads anything, the text it reads afterwards is error recovery and does not count. `\caption` outside a float raises an error and swallows one group. SaTeX then tries the command earlier in the document and inside environments that share its code.
- For a conditional, the arguments are what its test reads: tokens, or numbers and a relation ([tex.web §§ 501](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9754)–[509](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9875)). The text in the arms of the conditional is no argument.
- An argument that a macro reads may be put in braces: `\newcommand{\x}` works like `\newcommand\x`. What a primitive such as `\let` reads directly may not be, so SaTeX offers no braces there.
- A group whose text TeX read as a number, dimension or glue is offered as one (`{1}`, `{1pt}`).
- Some commands, such as `\sqrt`, take a piece of a formula. A group right after them belongs to the command ([tex.web § 1151](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21874)).
- A trial stopped by `limits.probe_steps` keeps the complete groups it had read.

SaTeX reuses a result as long as the commands that the trial looked at are defined the same way. While the editor's server is idle, it tries the names that authors type most. `satex query explain` tries the names you ask for, and `satex query scope` tries the most typed ones. The package index (`exports.tsv`) records the same results, and lists the kernel's commands under each class that changes them.

## Files written in the run

References and tables of contents work through files that one run writes and the next one reads.

A document often writes a file and reads it back, as LaTeX does with `.aux` and `.toc`. SaTeX does not write these files to disk. It keeps their contents in memory, separately for each path (`Outputs` in [`crates/core/src/analysis/machine.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine.rs)). If the content is not known exactly, SaTeX keeps what may be there.

| Content | How it arises |
| --- | --- |
| known text | `\immediate\openout` empties the file and each `\write` adds a line |
| may exist | the two [paths](#abstract-domains) of an undecided test were joined, and only one of them wrote the file. `\openin`, `\input` and file tests answer both ways, and the text is unknown |
| deferred | a `\write`, `\openout` or `\closeout` without `\immediate` waits for the page to be shipped out |
| unknown text | a `\write` to a stream number that is not known adds an unknown line to every open file |
| any file | a `\write18` program whose command line names no output (`-o`, `--outfile`) may have written any file |
| several texts | paths wrote the file differently |

**Text written at once.** Unknown parts of a written text are stored as one placeholder character for each [kind of unknown text](#unknown-text), and read back as that kind. An `\immediate\write` of one of several texts splits the path, one per text, so each writes its own exactly. Each time stored unknown digits are read back, they are a new unknown number: two reads are not taken to give the same one. A name built from one read, such as `\csname c@\page\endcsname`, is the name belonging to that number. A whole number whose value lies in a range is stored with that range (`40..41`) and read back as a number in it. `\scantokens` reads its text back the same way.

**Deferred writes.** TeX reads the stream number at once and keeps the rest in the list until the page is written out, so the text is expanded later (a `Whatsit` node, [tex.web § 1352](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L24702)). `\shipout`, a page without an output routine and the end of the run perform the writes in order and expand the text in the environment of that moment ([tex.web §§ 1023](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19900), [1054](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20477), [1370](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L24846), [1374](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L24914)), after the shipout hooks ran. An error raised by the text is reported at the text, since SaTeX only assumes where a page breaks. When paths are joined, their pending writes are kept as alternatives (`join_pending`). Past `limits.meaning_set` alternatives, SaTeX no longer keeps them apart. It assumes that every open file may have got any lines, and that each `\openout` or `\closeout` among them may or may not have happened.

**Programs.** After a `\write18` that may write any file, SaTeX does not follow an `\input` of a file it has no text for, and reports no later error on that path as certain.

**Several texts.** Where paths wrote a file differently and the lines of the texts pair up, each differing line keeps its values, so the file is not stored once per combination of values. Texts that set different things stay apart, up to `limits.meaning_set`. Reading splits the path, one per text.

**Too many texts.** Past `limits.meaning_set` texts, the two that share the most lines are joined into one (`either_text`, `join_written`). Texts of different shape stay apart. The join works like this.

- Lines are matched by what they set, that is the command and its first argument.
- Equal lines stay. Two matched lines that differ keep what they share at the start and at the end, with one unknown character between.
- Lines that differ only in whole numbers are joined number by number. 40 and 41 become the range `40..41`, so `\ifcase` on the number reaches two arms. A range of more than `limits.line_choices` numbers keeps only the sign: any number from 0 up, or any negative one. So repeated joins come to an end.
- Lines that have the same braces join each braced part separately, such as a label's page and value.
- A line that only one text has, or two lines that differ in their commands or braced groups, become a choice of both, up to 4 choices. Reading such a line works like an `\ifcase` over an unknown number.
- Past the bound, the line becomes unknown. An unknown line also swallows the line before it, and the two are stored as one unknown line.

**The build's auxiliary files** (`.aux`, `.toc`, `.bbl`, …) are carried from one round to the next. A round is one pass of SaTeX over the document, like one call of `pdflatex` ([how SaTeX works, stage 9](how-satex-works.md#9-files-and-rounds)).

- **Kept in memory.** Every file a round wrote is visible to the next round, as TeX leaves it on disk. Files that an engine left on disk are read only with `load.build_files`.
- **Rounds.** SaTeX runs rounds until the files stop changing ([challenge 11](challenges.md#11-a-document-needs-several-runs)), at most `limits.build_runs` (4). A changed file starts another round only if the round read it or looked for it. The first round reads none of them. With `bib.early`, the bibliography's `.bbl` and the index's `.ind` are made as soon as the round looks for them, from the keys cited or entries written so far. At the end of the round they are made again from all of them, and if one differs, another round runs.
- **End.** A round also ends the build if it writes an unknown line into a file that had none, because the next round would know less (`build-unsettled`).
- **Last round.** No round follows the last one to correct a number. So there, a number that changed between rounds is read as any number with the same sign. If the last round reads a joined file, SaTeX reports `build-widened`. If it still writes something it did not read, it reports the `build_runs` limit.
- **Cycle.** A round that writes the same files as an earlier round, with other files in between, starts a cycle that `pdflatex` repeats forever. SaTeX reports each reference that alternates, with its values (`build-never-settles`).
- **Forcing an end.** A file in which lines keep changing from round to round, after `limits.build_widen_after` (2) rounds, is joined with what earlier rounds wrote and no longer kept apart. Numbers that keep moving become ranges and then any number with the same sign, so the rounds come to an end.

**Reading.** A read looks at the files the run wrote first, then at the disk ([tex.web § 537](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L10365)). A file that is neither written nor on disk does not exist ([tex.web § 1275](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23509)).

**`\openin` streams** keep the texts they may read and, for each, the range of lines where the stream may be. A join keeps both sides. `\ifeof` and `\read` split the path by position. Past `limits.value_set` positions the stream is unknown. An unknown line stands for any number of lines, including none. A `\read` of it gives unknown text, and before unknown lines `\ifeof` cannot be decided. A stream number that lies in a range splits the path, one per stream ([tex.web § 435](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L8639)).

A `\read` splits the path, one per line that may be read. Where no more paths may be made, the line is unknown. A line that holds a conditional, or that is read where `%` is not a comment, is an unknown line.

## How SaTeX finds labels, citations and other uses

Rules such as the one for unused labels need to know where each name is really used.

A lint rule asks what a command did, not what it is called. A command of yours that ends in `\ref`, a copy made with `\let` and `\ref` itself are all the same use of a label. Text skipped by a conditional is no use. SaTeX records each use where your own text made it ([`crates/tex/src/analysis/facts.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/analysis/facts.rs)).

| Recorded | Meaning |
| --- | --- |
| kind of use | a reference reads a name that a written line declares. A citation or a label is a written line. A graphic is a placed file. A rule is a line drawn in a table |
| `arg` | where your call spells the key, and the delimiter that closes it. A key built inside a macro body has no `arg`, so no automatic rewrite is offered there |
| what a reference printed | whether its characters come from the label's number or its page. Where that cannot be told, a command listed in `conventions.ties.bare` counts as printing a number |
| related commands | a command counts as one of `conventions.ties.naming`, `conventions.ties.bare` or `conventions.tables.plain_rules` if it means the same as a listed one, or if you define it and its body calls one |

**Unread inputs.** A project file is reported as unread only if SaTeX ran its `\input` and did not read the file, or if your text calls a command that is known to read a file and no run of that call read it. That happens with text after a point where the analysis stopped, or text read as an argument that never ended. A command is known to read a file if the analysis saw it do so, if it means the same as such a command, or if `lints.early.inputs` lists it. A call in an arm that SaTeX decided is never taken does not count, unless SaTeX had stopped or widened before that test. Commands defined only in text that did not run are not known.

An `\input` of a file that no folder holds is reported as `unresolved-input`. The text after it is in doubt, since TeX stops there. The text after an `\include` of a missing file is not in doubt, since LaTeX goes on. After a file that is not read (not found, not followed, nested too deeply), the current font and TeX's built-in length parameters, such as `\parindent` and `\hsize`, are unknown until your document sets them. SaTeX assumes that everything else is unchanged: command meanings, category codes, number parameters and registers, including lengths made with `\newlength`.
## Call summaries

Running every macro call in full would sometimes never end, so SaTeX reuses what earlier calls did.

A parser written in TeX reads its input one token at a time. On input SaTeX does not know, it can go on forever. So SaTeX watches what the first calls of a macro at one place assign, and later calls there assign the same without running the macro. Example: after two runs, `\pgfmathparse{\x}` with an unknown `\x` costs one step. This matters for pgfmath, l3fp, calc and listings ([`calls.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/calls.rs)).

An *operand* is a value the call works on. An *unknown* one is a value or text the analysis does not know exactly.

| Step | Rule |
| --- | --- |
| which calls count as the same | the same macro, called at the same place in the source, with the same command names in its arguments. The other characters do not matter here: at one place, `\cnt+1` and `max(\cnt,10)` share one record. The record is only used under the conditions below. |
| watched runs | the first `limits.call_summary_after` (2) runs on unknown operands run the macro, and SaTeX notes the names it read and wrote. Runs on known values are not used. Calls inside an `\edef` or a number scan are not watched. |
| reuse | from the third call on, if an operand is unknown, the macro body is skipped. Each name the watched runs wrote gets a value that covers what all of them wrote: that value if they agree, otherwise a coarser one such as a range or "unknown". SaTeX reports `call-summarized` once. |
| numbers kept | if every watched run stored in a name the number it got as argument, the name gets the number of this call. So a macro that only passes a number on, as some pgfmath helpers do, does not blur it. |

The summary is reused only where it can still be right. The call runs in full in these cases:

- A name that the watched runs read, but did not write, held a known value then and holds another one now. The same holds for a name that was undefined then and is set now.
- No watched run had the same argument tokens. An unknown part of an argument counts as the same if the run's one covered at least as much.
- The TeX mode or the category codes differ.
- A value the runs wrote holds tokens of their arguments, and this call's arguments differ.
- A watched run read on in the file, changed a category code, left a group, conditional or mode, or added to the list being typeset.
- The runs wrote different names, or wrote commands into a macro instead of plain values.
- A run appended to a value (`x`, then `x…`), or changed a macro or token list that it had read first, as a stack push or pop does.
- A run asked where it was (`\inputlineno`, `\currentiflevel`, `\lastskip` and the like).

A macro that splits unknown text at a delimiter puts the rest back and splits it again. After `limits.rest_splits` (8) splits of the same rest, SaTeX assumes it has no more delimiters, so the loop ends.

### Effects learned from earlier calls

This is a second way out for calls that would split the run without end.

A parser that reads an unknown number forks at every digit, without end. If the same macro has already run on other arguments, SaTeX stops such a run and assumes that it leaves what those runs left, with values replaced by unknown ones of the same type where needed. A call with known values never splits, so it always runs for real.

| Step | Rule |
| --- | --- |
| which calls count as the same | the macro's code, not its name or place. Copies made with `\let` count as the same. |
| learning | every run that the document makes outside an `\edef` or number scan is noted, until `limits.call_learn_after` (2) runs on different arguments have ended. A run that split into paths, or that contains a loop summary, teaches too. |
| stopping | a running macro ends at its second test that SaTeX cannot decide (`limits.call_learn_forks`). If several nested calls qualify, the outermost one ends. The rest of its text is skipped, and names that this text may assign become unknown. Where that would lose text that the call adds to (pgf's path buffers), an inner call ends instead. |
| what it leaves | a name that held a number now holds an unknown number, as large as a register allows. A switch, as `\newif` makes, may be true or false. A value the runs agree on is kept only if it does not depend on what differs at this call. So the column widths one `longtable` saved are not reused for the next table. |

A run teaches nothing if it does any of these:

- reads on in the file, changes a category code, leaves a conditional or the mode, or adds to the list,
- writes nothing, or writes a name that it got as part of a longer argument. A name that is a whole argument is fine: after `\def#1{…}` with `\x` as `#1`, a later call writes the name it is given,
- disagrees with the other runs on which names it wrote or on the group it ended in (runs that split or hold a loop summary may disagree on names),
- leaves a value that SaTeX cannot replace by an unknown one of the same type. Each name must hold a number or a flag, or be unchanged, and at least one must hold a number.

This is a shortcut that SaTeX cannot prove, reported as the assumption `call-learned-effect`. The setting `analysis.assume_call_learned_effect` turns it off. If no earlier run has taught anything, the call runs as before.

### Calls answered from an earlier run

This one only saves time and loses no precision.

A drawing calls the same macros again and again: a key handler, a point computation, a loop over the same list. If a call runs on the same arguments while every name it read still holds the same value, its assignments are made directly and the macro is not run. Nothing is approximated: the result is the same as if it had run. Below, such a skipped call is a *replay*.

| Step | Rule |
| --- | --- |
| which calls | calls in the document body that take at least `limits.call_memo_steps` (100) steps, and that are not inside an `\edef` or an `\expandafter`. The preamble is excluded, because package caches handle it. Plain TeX is all body. |
| same call | the same code and the same argument tokens, wherever they stand. A replay gives text from your files the position of its own arguments. A run that cannot be placed that way is not replayed. |
| what is compared | everything the run read, with the value it had before the run first wrote it. Where the run only asked what kind of name it was (undefined, `\outer`, which primitive), only that is compared. So a scratch macro that holds other text does not block reuse. |
| what must match | the mode, the line, paragraph or box being built, the category codes, pending prefixes such as `\global`, and whether SaTeX is sure that this code runs (no undecided test around it, nothing approximated before it). The open conditionals are not compared. |
| what is replayed | each assignment, local or global as the run made it, so the end of a group restores the same values. Category code changes are made again. |
| dependencies | in the graph of definitions and uses, the replayed call gets the same edges as the run. Findings about build cost count the steps of the run, although it was not repeated. |

Special cases:

- **Paragraph commands.** A run may end the word being set, remove an item (`\unskip`, `\unkern`, `\unpenalty`) or end the paragraph (`\par`). The replay runs these commands again on the current paragraph, so it breaks into the same lines as if the macro had run. This is not done if a command also reads or writes a name that the run writes or reads.
- **Groups.** A run may close the group that its caller opened, as `\pgfmathparse` does, or leave groups open that it began with `\begingroup`. The replay closes or opens them the same way. It does not do this for groups of boxes or math, or for a group whose text still has boxes or `\aftergroup` tokens.
- **Lookahead.** A run that would look past its own text (`\futurelet`, `\ignorespaces`) stops just before that. The replay leaves the last tokens to be read as usual.
- **Which runs are kept.** A run is kept only if it ran to its end on one path, made no report, opened no file or stream, and set no box text. It must not read the clock, the random generator or the input line, and must meet no undecided test. It may read unknown values, but it must not create a new unknown value of its own, such as the digits `\the` prints of an unknown number.
- **Written lines.** Each `\write` of the run is made again, with the line number of the replay where `\the\inputlineno` stands in the text. A `\write` without `\immediate` inside a group prevents keeping the run.
- **Names built from arguments.** If the run defines a name from an argument (`\csname x@#1\endcsname`), SaTeX notes that argument as a key. A replay notes the argument of its own call.
- **Colors.** A color change in the run is made again at the new call.
- **`\aftergroup`.** Tokens the run added with `\aftergroup` are added again.
- **Package loads.** While a package is read for its cache, nothing is kept. So a load from the cache and a fresh load give the same result.

Memory is bounded. Each macro keeps at most `limits.call_memo_variants` (128) kept runs for the different values it read, and the least used one is dropped first. Runs that differ in one value only are stored together, with up to `limits.call_memo_values` (16) values. All of them together hold at most `limits.call_memo_bytes`. A macro whose kept results are never reused is no longer recorded, and is tried again later (`limits.call_memo_probes`, `limits.call_memo_dry`).

A *build* reads the document several times, as `latexmk` does, and each time is a *round*. The experimental setting `limits.call_memo_carry`, off by default, lets later rounds reuse the kept results of the first round.

### Package caches

This section explains when a stored package may be used again without reading the package.

Loading a package takes many steps and gives mostly the same result every time. So SaTeX stores what a load did and reuses it in later runs, in pieces called *segments*. A segment is reused only if the values it looked at lead to the same result, as this table says.

| What the load does with a value it found | What is stored | When it is reused |
| --- | --- | --- |
| passes it on: copies a count, uses `\advance`, `\multiply`, `\divide` or `\the` in an `\edef`, or moves characters into a macro | a formula such as "the value plus 2", or the text with a hole where the value goes | whenever the formula has a result. It is computed again |
| tests it with `\ifnum` | the comparison and its outcome | when the outcome is the same |
| looks at it any other way (builds a name from it, `\ifx`, typesets it) | the exact value | when the value is the same |

- The formulas follow TeX's arithmetic. If a formula overflows where the segment is used, the file is read instead.
- The date, the time and the job name count as values the load found. So one cache serves every date and every job.
- Which files were open around the load does not matter, although expl3 keeps a stack of them. SaTeX assumes that only expl3's file module looks at it.
- Other packages loaded before may change what one `\usepackage` line does. Then only that line is recorded again.
- The variables and functions of the Lua interpreter in LuaTeX cannot be stored. So a package's Lua code runs again when a segment is used, and its calls into TeX get the same answers as before. If the code asks for something else, the file is read instead. A load whose Lua draws random numbers, reads the environment or the time zone, or was cut by a limit is not stored.
- SaTeX also notes which characters of a stored macro came from `\pdfcreationdate` or `\jobname`. A package that only stores the date is therefore reused on any day, with the new date filled in, as `datetime2` is.

### What a package reads and writes

Questions such as whether two packages conflict need to know what each one touches.

For each package and class file, SaTeX notes which names it reads and writes while loading. This is its *footprint*. Two packages can be loaded in either order if neither writes a name that the other reads or writes. Questions about conflicts, interfaces and dependencies are answered from footprints, not from how commands are spelled.

| The file | Noted as | Example |
| --- | --- | --- |
| writes a name it never looked at | a blind write: the last package wins | `\def\x`, `\let\x`, `\gdef\x` |
| asks whether the name is defined, then writes it | a tested write | `\newcommand\x`, `\providecommand\x`, `\@ifundefined{x}` |
| reads the name's value, then writes it | a patch | `\let\old\x \def\x{…\old…}`, `\patchcmd\x`, `\g@addto@macro\x` |
| writes it after the load, from a hook or a command | a later write | `\AtBeginDocument{\def\x{…}}` |
| reads a name it does not write | a read | `\@ifpackageloaded{q}` |
| names a command in a macro body or hook | a mention, read only when the body runs | `\def\y{\x}` |

- A read after a local write inside a group still counts as a read of the old value. This errs on the safe side: SaTeX may report a tested write or a patch where the file really overwrites blindly, but never a blind write where the file tests or patches.
- One run cannot tell `\newcommand` (an error on a defined name) from `\providecommand` (skips), because both only ask whether the name is defined. Running both packages together shows which it was.
- The cache stores footprints with the segments, so a cached load has the same footprint.
- The register number that `\newcount` and similar commands take, such as `\count286`, is not listed: it depends on what was loaded before. The footprint only counts how many registers of each kind the file takes.
- A footprint is complete only if the run reached the end, read the whole LaTeX kernel and met nothing it could not follow in the file. Otherwise, a name that is missing may or may not be used.
- Not noted: what a macro reads when it runs later (only the mention), and names in skipped conditional text. Names built from arguments are noted only as a pattern of prefix and suffix. Inside a replayed call, tests of whether a name is defined are not noted.

### The step limit of a line

This limit is why the analysis ends even on a runaway loop.

Every run ends, however imprecise it is, because the work spent on one source line is limited. A line with a runaway loop is cut, and the analysis goes on with the rest of your document. A *step* is one unit of work, such as reading one token.

| The line exceeds its limit | What happens |
| --- | --- |
| the first time | the commands being expanded are abandoned, what they assigned becomes unknown, and the rest of the line is read (`line-budget-cut`) |
| again | the rest of the line is skipped (`stalled-line-skipped`) |
| on a single line whose own text nests deeper than `limits.nesting` | the rest of the line is skipped |
| with no line left to skip to, or after one line was cut `limits.line_overruns` (16) times | the run stops (`budget-exhausted`) |

The limit is `limits.line_steps` in the preamble, where a line may load a package, and at most `limits.text_line_steps` in the body. While many paths wait to be joined, a step counts several times, so a line that keeps parting on text SaTeX does not know ends soon. Each cut halves the limit for what is read afterwards, down to 1/32. The limits are fixed counts, so cuts always happen at the same places. No line of the LaTeX kernel is cut, since everything after it would miss what the line defines. A kernel line over `limits.format_line_steps` stops the run.

Other limits, checked in [`stepping.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/stepping.rs):

- `limits.steps`, `limits.facts` (recorded results), `limits.seconds` (wall-clock time) and `limits.memory` end the whole run with `budget-exhausted`. Before stopping for memory, SaTeX drops what it keeps only to save time. Time and memory depend on the machine, so they only stop a run and never change what was found before.
- `limits.expansion_stack`, `limits.held_tokens` and `limits.save_stack` only cut the part that grew, and the run goes on.
- Past the share `limits.degrade_at_percent` of `limits.steps`, SaTeX halves the limits that only save time: it keeps fewer paths apart and follows loops exactly for fewer passes. The results are less precise, but the run is more likely to end. The default, 100, turns this off.

The name of an expl3 variable ends in its type, such as `_fp` for a floating point number in `\l_x_fp`. When SaTeX makes such a variable unknown, the unknown value is still laid out like a value of that type, so that expl3's code for the type can still split it. This is the assumption `variable-kind-shape` (`analysis.assume_variable_kind_shape`): only the module's functions write such a variable. Variables of type `tl` have no fixed form.

### Where floats and marks land

Some answers depend on where on a page something ends up, which SaTeX does not compute.

SaTeX does not place lines on pages, so it cannot know where a float fits or where a position saved with `\pdfsavepos` ends up. Following every possibility was too expensive on real documents, so these points are assumed.

- **Floats and page breaks.** After `limits.output_forks` (0) undecided tests, a test inside an output routine, or around a `\clearpage`, takes only the first *arm* of the test, the part before `\else` or `\or`. In LaTeX's float code this means that a float fits where it is tried. This is the assumption `page-one-arm` (`analysis.assume_page_one_arm`). A command that asks how full the page is (`\pagetotal`, `\pagegoal`) is different: there SaTeX takes the last arm, the one in which the command's box fits on the page, so a breakable `tcolorbox` goes on the page whole. Errors that only a skipped arm would raise are not reported.
- **Loops over pages.** If such a choice would repeat a loop forever, SaTeX takes the other arm, which leaves the loop. It also switches to the other arm after taking the same one `limits.heads_apart` (32) times at one test without reading any new input. So `multicols`, which tries one column height after another, ends.
- **Positions.** `\pdfsavepos` with `\pdflastxpos` and `\pdflastypos`, also in a `\write` at shipout, reads as the middle of the page (assumption `position-assumed`, `analysis.assume_positions`). So two marks compare as the same point. With the setting off, a position is any number.
- **Random numbers.** A random number is any number in its range. One that a package draws while loading is assumed to be the middle of the range (assumption `random-assumed`, `analysis.assume_package_random`), because packages use it to build command names, which would otherwise be unknown.

### How loops and recursion are cut off

This table lists the ways SaTeX stops a loop, and what each costs you.

To *cut* a loop or recursion means to stop following it and to go on with unknown values. That makes results less precise. It can miss something only where a named assumption applies, which SaTeX reports.

| Situation | What SaTeX does |
| --- | --- |
| calls nested deeper than `limits.call_rec_depth` | they are not learned from or summarized |
| a macro calls itself under a test SaTeX cannot decide, more than `limits.recursion_depth` (100) deep | the deeper calls are approximated |
| a test inside a number scan | the test may split the run up to `limits.site_forks` × `limits.scan_site_factor` times per line, more than elsewhere, because the paths join again when the number is read |
| the same `\csname` splits `limits.meaning_set` times on one line | SaTeX stops splitting and treats all the names built there as one set on one path. Such a name may then be `\relax` or stand for whatever any name in the set stands for |
| one place splits more than `limits.site_forks` times on a line | no more splits there. A loop that still gets closer to its end (a counter compared with new values, or less text left) starts counting again, so a long `amsmath` display is read fully |
| a loop with known values, such as `\foreach` over a known list | each pass runs exactly, even if an `\if` in the body splits and joins again. The loop is summarized if it repeats without getting anywhere, or after `limits.loop_steps` steps without reading source |
| a counting loop | exact for `limits.count_rounds` passes that change only numbers. Then each number that still changes is stored as a range, from a smallest to a largest value. A loop that never tests its count is reported as possibly endless |
| a loop with an unknown bound | after `limits.widen_after` passes, the values that still change become ranges or unknown |
| copies of the same text (beamer slides, `\foreach` bodies) | up to `limits.loop_copies` copies count as separate calls. Further ones count as passes of one loop. Calls on different inputs are never one loop |
| a loop over pages | each page starts the count afresh. Only the outermost loop is summarized |
| the output routine | treated as one unit, with its group and conditionals |

Where a loop or recursion is cut, SaTeX makes unknown what may still change:

- Only what was written since the loop began is widened. A name that a pass restores, as `\thepage` around `\protected@write`, is not.
- A name that the skipped text would define becomes a name of unknown meaning. So a `\newcommand\foo` cut before its definition still exists afterwards. In an `\edef` or `\write` text, `\noexpand\b` counts as `\b`.
- A cut closes the conditionals and groups that the dropped text had opened. If that leaves a `\begingroup` without its end, a later `}` closes it first. SaTeX assumes that the dropped text would have closed these groups, and reports `unbalanced-path`.
- A cut inside an `\edef` or `\expanded` keeps the braces and characters the scan has copied, so `\expanded{ {…} }` still gives one group.
- A macro that splits unknown text at a delimiter is cut after `limits.widen_after` passes, but is not reported as endless, since TeX may end it.
- A recursion that is cut because the same call was open `limits.expansion_depth` times is taken to be endless there. The next time, SaTeX cuts it at half that depth, then at a quarter, and so on, but never below `limits.widen_after`.

As long as a run has one path and no unknown values, it behaves as TeX does, so checking for endless loops only matters if a loop really never ends. These checks therefore start after `limits.loop_watch_after` steps (1000) without new source, or at once after a split, an approximation or unknown arguments. A loop that returns `limits.cycle_after` times to exactly the same state is endless. SaTeX ends its path only if another path already stands for everything that could follow. Otherwise it is summarized and the run goes on.

## Reanalyzing after an edit

Your editor gets quick answers because an edit does not mean starting from the first line.

After you edit a file, SaTeX does not start over. It continues from a saved copy of the run before your change, and stops as soon as the new run reaches the same state as the old one. From there on, the old results are reused. The result is the same as that of a full run. A *saved state* is a copy of the whole run at one line ([`checkpoint.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/checkpoint.rs)).

| Step | Rule |
| --- | --- |
| resume | at the last saved state that read nothing you changed. The part already read of each file that was open then must be unchanged. If the document set an input encoding (`\XeTeXinputencoding`), the new text is read the same way. |
| file size and date | `\pdffilesize` of a file in your project is only known up to its number of digits, and `0` if it is empty. So typing does not change what `\IfFileExists` and `\include` read, unless the number of digits changes. With `analysis.file_size_digits: false` the size is unknown. A file's date is compared with the disk, so a `touch` runs it again. |
| saving near your cursor | the first edit at a place has no saved state nearby, so SaTeX runs the old text once more up to there and saves states around the line (`limits.checkpoints_after_edit`). This second run of the old text goes at most `limits.checkpoint_meet_steps` steps past the edit. The language server does this ahead of time, for the line at your cursor. Before `\begin{document}` nothing is saved for this purpose. |
| when reuse starts | at a line start between paragraphs (the *meeting line*), or inside a line right after a command that ends the paragraph, such as `\section`, where the new run has the same text left to read and the same modes, lists, conditionals, groups, files written and names as the old one. Values that differ are allowed if the rest of the old run never touched them. |
| numbering | names, lists and files get the same numbers as in the old run, so that the two can be compared. The digits of an unknown number are named after the step that made them. An earlier edit that changes the number of steps renames them, so the parts that hold them run again. |
| build rounds | a later round treats a file that the build writes (`load.build_extensions`), such as `.aux`, like an edit: it continues before the file is read and reuses the rest if nothing read it. A build whose `.aux` keeps changing ends with a text that covers its last versions. An edit after such a build adds no round to make that text exact again. |
| results for checks at the end | some findings, such as unused definitions, are decided when the run ends. What the old run noted for them (lines written, names read, keys) is carried over. If it cannot be split at the meeting line, a later line is tried. |
| rest of the document | reused only if every file the old run read after that line is unchanged. Positions in the text move by the length of your edit. |
| changed `.aux` | an edit of a heading or caption writes another `.aux`, which `\end{document}` reads. SaTeX then continues from the state before the file is first used. This needs an edit that does not add or remove lines, which would shift every later position. |
| long lines | in a build, states are also saved inside a line that runs long, such as `\begin{document}`, so that the next round resumes there. One is also saved at the first line after a file that the build writes, such as the table of contents. |
| memory and disk | `limits.checkpoints`, `limits.checkpoint_steps`, `limits.checkpoint_body_share` and `limits.checkpoint_memory` bound the saved states. They change how far a run can resume, never a result. Command line runs keep them on disk (`limits.checkpoint_disk`). |
| when there is little left | a command line run does not look for a meeting point if fewer than `cache.rejoin_steps` remain. The language server, which serves your editor, and `satex lint --watch` always do. |

Results for the edited lines, including which definition each use refers to, come from the new run. SaTeX numbers definitions and uses, and the two runs can only meet while the numbers line up. An edit that adds one, such as a new `\label` or one more use of a command, shifts the numbers, and SaTeX runs to the end. An edited paragraph also changes the page it is on, so the runs can meet only after TeX has output that page.

## The join, in general

Joining is how SaTeX keeps the number of cases small, and it is used by all the domains above.

When SaTeX cannot decide a test, it runs both arms. Without a join, ten such tests in a row would give 1024 paths. A join makes one path of them that covers all of them. Take this document, where `\pdfuniformdeviate2` is a random 0 or 1:

```latex
\ifnum\pdfuniformdeviate2=0 \def\x{yes}\else \def\x{no}\def\y{maybe}\fi
Answer: \x.
\y
```

SaTeX typesets `Answer: {no|yes}.` as the first line. It also warns that `\y` is undefined on a path it could not decide.

Every domain (kind of abstract value, such as numbers or colors) joins the same way. It keeps the exact values while there are few enough of them, for numbers at most `limits.value_set` (8). Past that limit it takes the hull, one coarser description that contains them all, such as the range of the numbers. So two values can always be joined, at worst to "anything".

### What a join keeps

Joining two paths into one must not lose anything that either path could do.

- **Which arms are joined.** A conditional, a name with several meanings and a test of the mode each run every arm, then join everything the arms set, also globally. With `arm_joins` (on by default), arms inside an `\edef` join inside its body. Twelve tests there are twelve splits, not 4096 runs.
- **Names.** A name that only one arm defined is "that definition or undefined". SaTeX runs it with the definition and reports a possible "Undefined control sequence" ([tex.web § 370](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7723)). An `\ifx`, `\ifdefined` or `\ifcsname` on it splits the path again by its answer.
- **Registers** such as `\count` and `\dimen` keep every value they got on some path, as described under [values of registers](#values-of-registers).
- **Groups.** At the end of a group each path restores what TeX would restore on it ([tex.web § 283](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L6070)). The join stores this in the saved entries of the open groups. If two joined paths are in different groups, the result has the groups of the path that continues.
- **Text set so far** (the line, paragraph or box being built) belongs to the state of a path, like its definitions and registers. So two paths that set different text keep both. Paths in different modes are an exception, see [known limits](#known-limits).

### Which paths can join

Not every two paths can become one.

Two paths join between two commands, when they have the same input, open conditionals and open groups, and are in the middle of the same tasks, such as reading a number or an argument (a *scan*). The path that is furthest behind runs next, so that paths that can meet do. At a join point, which is the end of an output routine and each entry of `analysis.join_paths_at` (by default `\document`), a path waits for the running one and then joins it. An output routine that a command fires again and again (a `\clearpage` loop) does not wait. At the end of the document the states of all finished paths are joined.

Input that differs only in text joins as the shared text around one token that stands for either part: `Hello Alice!` and `Hello Bob!` join as `Hello ⟨Alice or Bob⟩!`. Both parts must have balanced braces and closed conditionals. Some differences keep paths apart, up to two per place:

- different category codes, or `\afterassignment` or `\aftergroup` tokens still waiting,
- open groups whose ends do different things, such as `\setbox0\hbox{` and `\setbox1\hbox{`,
- a different number of braces left open in an alignment cell (an `&` ends the cell on one path only, [tex.web § 342](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7257)),
- a prefix (`\global`, `\long`, `\protected`) that only one path has read so far,
- a `_` or `^` that waits for its operand on one path only,
- a switch that is `\iftrue` on one path and `\iffalse` on the other, while both are about to test it. They join after the test.

Paths whose remaining code differs do not join until they reach a common point. Passes of one loop are the exception. The same code is not enough if the paths define its names differently: then each path reads what follows at its own place. Such paths are not joined, not even when more than `limits.alike` (8) paths wait at one place, which normally joins them.

SaTeX may read ahead for an argument and find that it can end in the middle of unknown text. It then gives up and puts the text it took from your file back. The path now stands at the same place as a path that never tried, and the two can join at the end of the statement.

### A joined macro inside `\edef` and `\write`

Commands that expand text at once need one result per possible definition.

When a name with several texts is expanded in an `\edef` or `\write`, and some text holds a token that expands, SaTeX reads one path per text. The stored result is then what TeX's expansion would leave ([tex.web § 477](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9381)). Texts that hold nothing to expand, only plain characters for example, stay one token with several possible texts. If SaTeX may not start another path, it stores the texts unexpanded.

### What hover and lints learn from all paths

Hovers and lint rules combine what every path found.

- **Definitions.** Hover and `explain` list every text that any path gave a name at a definition site. When a path runs the site again, its new text replaces only its own earlier one. When one path is left, its text replaces all of them. This list does not change what the run does. With different parameters, or more than `limits.meaning_set` (8) texts, the listed text is unknown.
- **Too wide lines and boxes**, TeX's `Overfull \hbox` ([tex.web § 666](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L13130)), are reported at the command in your document that finished the line or box. Several runs of one call report the largest amount among the exact ones. A run is exact if no conditional was undecided, one path ran and every width was known. If any run of the call is not exact, the layout lints skip it.

### Loops

Loops use the same join, applied once per pass.

SaTeX runs a loop pass by pass and joins each pass into the state at the start of the loop, until a pass adds nothing. After `limits.widen_after` (3) passes it widens: a bound of a number range that keeps growing jumps to the end of TeX's 32-bit range (2147483647 upward), and other values that keep changing become unknown. A macro that gets a new body in each pass keeps what the bodies share, see [widening definitions in loops](#widening-definitions-in-loops). Each such loop is reported as `undecided-loop`. For example:

```latex
\n=0
\loop\ifnum\n<\pdfuniformdeviate100 \advance\n by 1 \repeat
Count: \the\n
```

SaTeX typesets `Count: ⟨0 or more⟩`. A real run prints at most 99, so the upper bound is lost here.

A loop that still grows after twice that many passes is summarized: everything it writes may hold anything, and its body runs once more from there (`recursion-widened`). The length of a list that keeps growing becomes "any".

### Values that belong together after a join

Some values always go together, and forgetting that leads to false alarms.

An *arm* is one of the alternative parts of a conditional, such as the part before or after `\else`. Joining each name on its own forgets which values came from the same arm. SaTeX therefore remembers which value of one name goes with which value of another ([`env.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/env.rs), `Corr`):

```latex
\ifnum\pdfuniformdeviate2=0 \def\a{1}\def\b{one}\else\def\a{2}\def\b{two}\fi
\ifnum\a=1 First: \b.\else Second: \b.\fi
```

SaTeX typesets `First: one.` or `Second: two.`, never `First: two.` This matters for parsers: pgfmath keeps operators such as a minus sign on a stack, and without the pairing SaTeX could take an operator off a stack that never held it and report a missing number that no real run has.

- A test that tells which arm ran also fixes the names paired with it. This holds for a switch too. An arm where the switch is undecided stays under either answer.
- An `\edef` or `\expanded` that expands paired names checks them when it ends. If all arms give the same text, that text is the result. Else each name stays one token.
- A name written after the join leaves the pairing. Past `limits.join_arms` (32) arms, the name with the most values leaves first.

### Groups and conditionals of unknown depth

A loop can open a group in every pass, which would keep paths apart for ever.

SaTeX stops following a loop once a pass brings nothing new. A loop that opens one more group in every pass would always bring something new. SaTeX therefore lets one open group or conditional stand for any number of copies. It does this only for plain groups that were opened since the paths parted and have the same `\aftergroup` tokens.

- The copies go where the two stacks differ. A group that both paths opened last stays on top, so its `\endgroup` still restores what was set in it.
- `\currentgrouplevel` and `\currentiflevel` then give a range.
- An `\endgroup` or `\fi` that meets such a level splits the path in two: one copy closes, or none is left and the closer acts on the level below.

### Joins at `\fi`

The end of a conditional is the usual place where two paths become one again.

The arms of an undecided conditional that both reach its `\fi` continue as one path ([`crates/core/src/analysis/machine/explore.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/explore.rs), [tex.web §§ 489](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9601), [498](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9711)). Numbers become a range or a set, a macro defined differently gets several meanings, and a macro defined in one arm becomes "that body or undefined". An arm may also skip its `\fi` by removing it before it goes on, as LaTeX's `\expandafter\@firstoftwo` does. Such arms join at the next place they both reach.

A test on a range that crosses its constant splits the range. `\ifdim` with a length from 0pt to 345pt against 100pt gives one path above 100pt and one up to 100pt, joined again at `\fi`.

Lint rules and hover tell apart what always happens from what happens only under a condition. A definition or use counts as conditional only if, every time SaTeX ran that place in the code, it was inside an arm of an undecided test.

A *switch* is a flag such as one made by `\newif`. [`satex query controls`](queries.md#controls), which shows what a switch or option changes, can leave a switch undecided on request, so that both arms run. A test with operands, such as `\ifnum`, is left undecided only in your project's files, because library loops end by their tests. A toggle of your project made with the `etoolbox` package (`\newtoggle`) is treated like a switch: both of the arguments it chooses between run.

### Numbers read digit by digit

This case would split the run very often, so SaTeX treats it specially.

When code reads a number with unknown digits one character at a time, SaTeX splits it into a path per sign, one per single digit and one for each longer length. pgfmath's digit loop needs this. The same happens when a parameter text expects a certain character, as in `\def\a-#1`.

- Arms that learned different values of one number stay apart until the statement ends, or until as many paths wait at one place as the split made.
- Paths whose stack of braced groups differs in depth stay apart too.
- A delimiter is the text that ends an argument. An unknown number is known to be an optional minus sign and digits, so a delimiter of two or more characters without a digit, such as `--`, cannot lie inside it, and SaTeX reads past it.
- `\futurelet` keeps a number that begins with a digit whole. A number that may begin with `-` splits into a path for the `-` and one for the digits.
- If no more paths may part, a read takes the longest spelling the number can have (`digits-read-longest`).

### `.dtx` and `.ins` files: SaTeX runs docstrip

Package sources in this format are checked through the files they produce.

A `.dtx` file holds the code of a package together with its documentation. LaTeX's program docstrip writes the `.sty` and other files from it, as told by a batch file (`.ins`). Marks such as `%<*package>` (*guards*) say which lines go into which file. A guard is not a TeX conditional: docstrip decides it while it writes. SaTeX therefore runs `docstrip.tex` itself, as `tex my.ins` does ([`crates/core/src/analysis/machine/start.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/start.rs), `Machine::unpack`). Commands such as `\generate`, `\from`, `\batchinput` and your preambles behave as in real docstrip. A prompt such as "Overwrite it? [y/n]" is answered `y`.

SaTeX takes the batch programs in this order: the `.ins` files next to the `.dtx`, the `unpackfiles` of l3build, and the `.dtx` itself if it unpacks itself. Every file they write that holds a line of the `.dtx` is then analyzed as that file. Each token keeps the position of the line docstrip copied it from, so findings point into the `.dtx` or `.ins` ([`crates/core/src/project/literate.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/project/literate.rs)). If SaTeX cannot account for every line of a written file, for example because the batch run forked, that file is not analyzed this way.

The documentation is one more program: the `.dtx` as `latex` reads it. SaTeX does not run the code of all guards as one file, because the arms are alternatives that would redefine and break each other. `satex lint` and the editor list the findings of all programs, each once. A written file that no program reads, such as a dvips header, is named as unchecked.

If no batch program makes any file of a `.dtx`, SaTeX assumes one that turns on every guard of the file except `driver`, which by convention marks the code that typesets the manual. It reports `product-assumed`.

### Paths dropped because of an error

SaTeX ignores a case that cannot happen in a document that compiles.

With `analysis.assume_compiles` (on by default), a path on which code from a package or the kernel raises a certain error is dropped, as long as another path compiles (`assumed-compiles`). SaTeX assumes that your document compiles, so no real run takes that path. Your own files never drop a path. An error that comes after SaTeX has approximated something may be caused by SaTeX itself. Such a path is dropped only if there is another path on which nothing was approximated.

This can be wrong where your document really takes the dropped path. For example, if `\FPround` (package `fp`) rounds a product of unknown numbers, the values SaTeX keeps may miss some that a real run can produce.

### What happens at the limits

This table says which result to expect when a limit is reached.

Past these limits SaTeX stops splitting and reports it:

| Limit | What happens past it |
| --- | --- |
| `limits.choices` (8) undecided conditionals in one command | Both arms are skipped and replaced by one unknown token (`undecided-condition`). |
| `limits.choices` inside an `\edef` or `\expanded` | The whole expansion becomes one unknown token (`undecided-condition`). Skipping only the conditional would run the code after `\fi` on text that no arm made. |
| a recursion cut off inside an `\edef` or `\expanded` | The whole expansion becomes one unknown token (`recursion-widened`), unless a loop goes on with one more call or the cut dropped the scan's own text. |
| `limits.scan_forks` (64) undecided choices while reading one number | The expansion around the number is cut: it leaves one unknown token for every list the number was read from, and what it assigned is unknown (`undecided-number`). The path that goes on holds the values of all paths of the number. Without this, l3fp would split at every digit of an unknown number. Outside any expansion, SaTeX skips both arms of the conditionals it reads past and cuts after as many. |
| `limits.alike` (8) paths waiting at one place | Paths whose input differs only in text are joined, unless they are at different stages of reading a split number. |
| `limits.paths` (16) paths | The two that have read least are joined. Each drops the input it had still to read before the part both share. |
| `limits.site_forks` (64) splits at one place in a line | No new path starts there. The exception: paths split by a command that reads ahead, such as `\@ifnextchar`, and that cannot be joined still run both arms. |
| no more paths may part where an argument may end inside unknown text | For the last parameter one path reads on to the real end. The argument is unknown text, what the other end would run may have run, and later errors are only possible ones (`unforked-argument-end`). Inside an `\edef` or `\expanded` the whole expansion becomes unknown. For earlier parameters SaTeX still splits, since no single path covers both ends. |

When a conditional is skipped past `limits.choices`, a `\fi` that may be part of an argument is not lost: it stays in the input and runs. A conditional that a file leaves open stays open behind it, as in TeX ([tex.web §§ 362](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7563), [494](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9653), [510](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9892)). After an approximation inside it, its `\fi` may be what was lost, so it ends with the file (`unbalanced-conditional`). A call that is dropped together with cut text also drops its arguments. A cut inside an output routine ends only the routine ([tex.web § 1100](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21213)). If a skip for such a lost `\fi` reaches the end of the file, it ends there too, while without any approximation SaTeX reads on as TeX does ([tex.web § 336](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7144)). A scan of library code that runs past the end of your main file says that the analysis ended early (`analysis-ended-early`), not that your document has no `\end{document}`.

### Code that no path runs

Code that SaTeX skipped may still change something.

Some code is never run on any path: code that a join made unknown, and text that was cut (a skipped region, a call ended by its learned effect, a line over its step limit, a runaway argument, a missing file). SaTeX does not ignore it. It walks the text and notes what it could change (`joined-code-may-define`, [`may_run.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/analysis/machine/may_run.rs)):

- Names it defines may now be defined, and a name it redefines holds the old and the new meaning. After `\let\if@tempswa\iffalse` there, the switch is undecided. A definition inside a group the code opens and closes itself is left out unless it is `\global`, `\gdef` or `\xdef`.
- Registers, boxes, fonts, parameters and category codes it assigns may hold any value. A register it only reads keeps its value.
- `\csname foo\endcsname` in such code counts as `\foo`. If part of the name is unknown, as in `\csname x@\thing\endcsname`, any name that starts with `x@` may be meant.
- It follows macros `limits.may_run_depth` (3) calls deep and says so when there were more. What the code would typeset, write or load is not followed.
- A cut inside an `\edef` also leads to the dropped code when the text runs, unless its token was joined with other text.
- A name of unknown meaning that runs does the same for each meaning a join left it.
- Lua code that SaTeX cannot run to its end (a missing function, a limit, an error, or running Lua switched off with `lua.run`) is treated the same way: the registers, names and Lua variables it mentions may get any value. A function called by a name that the text does not spell is not seen. This also holds for `\latelua` at the shipout. After `lfs.chdir`, a file outside the TeX installation has unknown content (`lua-directory`).
- All paths share one Lua interpreter. Each Lua variable and table entry carries the number of the run that wrote it last. A path that did not make some of these runs still reads what older runs wrote. What a later run wrote is unknown to it, and if its code writes to older tables, everything that code changes is unknown. At a join, only the runs that both paths made count.

Unknown text that may hold any name is reported as `unknown-text-run`, and a token list that may hold more different texts than SaTeX can follow on separate paths as `unknown-token-list`. Both are assumptions, and `satex lint` then calls the run incomplete.
## Where precision is lost

If a finding or a value is vaguer than you expect, look here for the limit behind it.

To finish in reasonable time, SaTeX limits how much it keeps track of. Past a limit a value becomes less precise, for example a set of numbers becomes a range, and SaTeX reports it. The `limits:` settings in `satex.yaml` set these bounds ([`crates/tex/src/project/config.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/project/config.rs), see [Configuration](configuration.md#configurable-limits-for-the-analysis)). Time, memory and thread limits are different: they never make a result less precise, they only stop the analysis.

| setting | default | what it bounds |
| --- | --- | --- |
| [`limits.choices`](configuration.md#configurable-limits-for-the-analysis) | 8 | How many undecided `\if` one command may split into paths. Past them the result is unknown text, reported as an `assumption`. Higher keeps more combinations apart and costs time. |
| [`limits.site_forks`](configuration.md#configurable-limits-for-the-analysis) | 64 | How many paths one place in a source line may start, over all paths. Past them an `\if` there is no longer followed both ways: the run takes the effects either branch may have (`site-forks-widened`). Lower finishes a `\foreach` with unknown bounds sooner but knows less. 0 turns it off. |
| [`limits.digit_lengths`](configuration.md#configurable-limits-for-the-analysis) | 3 | How many digit counts a number of unknown digits is read apart into, one path each, when TeX reads it digit by digit (`\the\count` of 0..214: one, two, three digits). Past them the longer counts are one path whose count stays open. Higher is more precise where code compares or prints the count, and forks more for wide ranges (`\int_rand:n {16777215}`). |
| [`limits.parshape_lines`](configuration.md#configurable-limits-for-the-analysis) | 64 | How many lines of a `\parshape` satex keeps, each its indent and length. TeX reads every line the count names ([tex.web § 1248](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23272)). Lines past these are read but unknown. A count no budget reads to its end leaves the shape unknown. Higher keeps long shapes. |
| [`limits.paths`](configuration.md#configurable-limits-for-the-analysis) | 16 | How many alternative paths satex keeps at once. Past them the two oldest at one place merge. Higher is more precise, slower and takes more memory. |
| [`limits.meaning_splits`](configuration.md#configurable-limits-for-the-analysis) | 4 | How often one command may split the run per meaning of a name with several, such as `\x` defined differently in two branches. Past them, and with 0, the name reads as unknown. |
| [`limits.widen_after`](configuration.md#configurable-limits-for-the-analysis) | 3 | How many rounds a loop is followed exactly before values that still change become ranges ([SEMANTICS § 14](https://eagleoutice.github.io/satex-analyzer/SEMANTICS#14-where-satex-is-not-exact)). A `\loop` counting to an unknown bound has a range counter after these rounds. |
| [`limits.recursion_depth`](configuration.md#configurable-limits-for-the-analysis) | 100 | How deep a macro that calls itself under an undecided `\if` is followed before the deeper rounds are approximated. |
| [`limits.loop_heads`](configuration.md#configurable-limits-for-the-analysis) | 512 | How many loops one run remembers with their merged states. Past them the oldest is forgotten and summarized when it returns. |
| [`limits.call_summary_after`](configuration.md#configurable-limits-for-the-analysis) | 2 | After this many runs of one call at one place, a call with unknown arguments reuses their merged result instead of running again, so `\pgfmathparse{\x}` with an unknown `\x` is one step. 0 never does. |
| [`limits.rest_splits`](configuration.md#configurable-limits-for-the-analysis) | 8 | How often a macro that peels unknown text may split one rest it put back at a delimiter before the rest counts as holding no more. |
| [`limits.scan_forks`](configuration.md#configurable-limits-for-the-analysis) | 64 | How many undecided choices one number scan may meet, replays and inner scans counted, before the expansion around it is cut (`\romannumeral` around a computation on unknown digits). 0 never. |
| [`limits.call_learn_after`](configuration.md#configurable-limits-for-the-analysis) | 2 | How many runs on different arguments teach what a definition's calls leave, with `analysis.assume_call_learned_effect`. 0 never. |
| [`limits.call_learn_forks`](configuration.md#configurable-limits-for-the-analysis) | 2 | How many undecided choices a run of a definition that was taught may meet before it ends with the learned effect. |
| [`limits.name_spellings`](configuration.md#configurable-limits-for-the-analysis) | 100 | How many names a `\csname` over unknown digits is looked up as, one by one (two digits spell 100). Past them it is one of the names around the digits, whatever stands between. |
| [`limits.meaning_set`](configuration.md#configurable-limits-for-the-analysis) | 8 | How many possible meanings a name keeps after branches merge. Past them its meaning is unknown. |
| [`limits.value_set`](configuration.md#configurable-limits-for-the-analysis) | 8 | How many exact values a count or length keeps after branches merge. Past them only its range is kept, so `{1, 5}` becomes `1..5`. Also the places an `\openin` stream keeps apart (texts and their lines) before it is unknown. |

## Assignments that may be global

SaTeX has to know whether a change stays after its group ends, and sometimes it cannot.

Whether a value survives the end of a group depends on `\global`. Sometimes SaTeX cannot tell: only one path says `\global`, one of several registers is assigned, or `\globaldefs` is unknown ([tex.web §§ 279](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L6010), [283](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L6070)). It then keeps both possibilities.

- Inside the group the value is the one written. The value saved for each open group becomes either the old value or the new one.
- SaTeX marks that some path holds the value at an outer level. A later change to it, such as `\wd`, also reaches the saved values. A plain assignment removes the mark.
- At the start of a loop, the saved values are widened together with the values.
- `\setbox` under an unknown `\globaldefs` splits the path, one per scope, since the box is finished long after the command.

## Assignments to an unknown register, font parameter or character

Sometimes even the target of an assignment is unknown.

If TeX would write to a register, font parameter or character that SaTeX cannot name exactly, every one that may be meant gets the new value as one possibility.

### Registers

The unknown part can be the number of the register.

In `\count#1=5` the number may be unknown (`weaken_registers`, [`crates/core/src/engine/exec.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/core/src/engine/exec.rs)).

- If it lies in a narrow range (at most `limits.value_set` registers), each of those registers may hold the old or the new value.
- Otherwise every register of that kind may have changed. A register never seen before then holds any value. For a count that is any 32-bit number, and the same for a dimension register, because `\advance` and box sums check nothing against `\maxdimen` ([tex.web §§ 651](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L12946), [1238](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23134)). Read as a dimension, it lies within ±`\maxdimen` ([tex.web § 460](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9056)).
- After `\countdef\c=⟨number⟩` with an unknown number, `\c` is one of the registers the number allows. A write through `\c` may change any of them, and a read of `\c` sees what they got since `\c` was defined.
- A number just taken by `\alloc@` has no other name, so the two points above do not apply. Every name `\let` to such a register is the same register.

### Font parameters

Font parameters are sometimes used to store data, so an unknown one matters.

`\fontdimen⟨n⟩⟨font⟩` with an unknown `n` may change any parameter of the font, or of every font if the font is unknown too. For a font with up to `limits.text_names` parameters, each one may have changed. A longer one is used as an array (expl3's integer arrays are fonts with up to 65536 parameters). Its written values are kept together, and every read may give any of them or the parameter's own value.

### Category and other code tables

Here the unknown part is the character whose code is set.

A `\catcode`, `\lccode`, `\uccode`, `\sfcode`, `\mathcode` or `\delcode` assignment to an unknown character ([tex.web § 1232](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23040)) leaves every entry it may name with either its old or its new code.

- **Category codes.** SaTeX keeps the range of codes reached and the categories written. Characters that are neither letters nor "other", such as `{` or `%`, keep their category when the range is too wide to list. This is the assumption `unknown-char-catcode` (setting `analysis.assume_unknown_char_catcode`). With a listed range, or with the assumption off, they change too. Reading a character that may have such a category splits the path, one per category, once per path.
- **Other codes.** The written values are kept together, and an entry reads its own code or one of them.
- `\lowercase` and `\uppercase` split per code where the category matters, and otherwise give one of the possible characters.

## Known limits

Read this before you rely on SaTeX finding everything: these are the cases where it can miss something.

SaTeX aims to miss nothing. In these cases it can.

| Case | What can be missed |
| --- | --- |
| running a character whose category is unknown | SaTeX runs only what the character is defined to do as an active character ([tex.web §§ 232](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L4811), [344](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7286)). What it would do with another category, such as opening a group or starting math, is missed |
| running unknown text, or a name built from unknown text (`\csname`) | it may be any command. SaTeX reports `unknown-text-run` and assumes that it changes nothing |
| a recursion stopped at its bound | SaTeX widens what was assigned and adds what the rest may assign. Groups opened by the recursion stand for any number of them. Lines the rest would write to open files are assumed not written |
| a file written with unknown text that also exists on disk | it is read as the one on disk |
| a byte that is not UTF-8 in the main file, under pdfTeX | LaTeX's error `Invalid UTF-8 byte` is not raised. In other files the document reads, it is |
| a loop that goes through several places in the code | it is recognized only when it comes back through an undecided conditional. Otherwise the stall limit stops it |
| paths in different modes joined at `\fi` | when one path is between paragraphs and one inside a paragraph, their typeset material is joined as one, so text set afterwards may be lost on both |
| a definition first run before `\begin{document}` or loaded from the cache | it counts as the first path's. A later run on that path replaces the text that another path gave it |
| a list of names that was widened without running the loop again | only the names seen so far are kept. A name that a further pass would add is missing |

## Soundness invariant

This is the promise behind every result: what SaTeX reports allows for everything a real compile can do.

Every value SaTeX keeps is either **exact** or **contains every value a real run could have**. When SaTeX cannot follow something, it makes the value less precise and records why. It does not skip it or guess silently: each assumption is reported, and findings after it are weakened. A finding can therefore be a false alarm where a limit was reached. The cases where something can be missed are listed under [Known limits](#known-limits).

### When a finding is certain

The severity of a finding tells you how sure SaTeX is.

An **error** means that every run of your document has it. A warning or an info means that SaTeX is not sure. One mechanism decides this for every rule.

- SaTeX notes for each fact whether it is certain. It is certain if no undecided conditional or split path encloses it and the mode is known.
- Some events make everything after them uncertain: something SaTeX could not follow (`unsupported`, a limit, a cut, a TeX error on a path that was approximated) and assumptions that stand in for lost state (`unknown-text-run`, `region-catcodes`, `unknown-name-defines-fresh`, …). `rest` in [`crates/tex/src/analysis/facts.rs`](https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/analysis/facts.rs) lists which events do.
- Settings in `satex.yaml` about the surroundings, such as the clock, stubs or forced page breaks, are taken as given, and so is that package code compiles without errors. Findings are stated under them.

| What the analysis knows at the place | Finding | Note |
|---|---|---|
| everything certain, nothing uncertain before | error | none |
| on an undecided path | warning | "on a path the run could not decide: TeX may raise it" |
| after an assumption | warning | "holds if the assumption at … holds" |
| after something SaTeX could not follow | info | "may follow from the analysis gap at …: check that first" |

This uncertainty lasts for the rest of the run. An assumption leaves no unknown value behind that would show where it matters, and unknown text that SaTeX treated as doing nothing may have defined a name or ended the job.

The document's end follows the same rule. A missing `\end{document}` after such an event is reported as the analysis ending early (`analysis-ended-early`), not as a certain `missing-end`.
