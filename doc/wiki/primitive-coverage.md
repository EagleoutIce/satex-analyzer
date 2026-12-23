<!-- generated from doc/src/wiki/primitive-coverage.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# Primitive coverage

The [formal model](formal-semantics.md) gives each primitive a rule. This chapter says what the interpreter does with it: exactly, approximated or not at all. It is the reference for the executing stage of [how SaTeX works](how-satex-works.md#4-commands-that-change-state).

[tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web) parts 24-49 define TeX82's primitives. The [eTeX manual](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf), the [pdfTeX manual](https://mirrors.ctan.org/systems/doc/pdftex/manual/pdftex-a.pdf), the [XeTeX reference](https://tug.org/xetex/) and the [LuaTeX manual](https://mirrors.ctan.org/systems/doc/luatex/luatex.pdf) add the rest.

`src/engine/builtins.rs` maps every one of these names to a `Primitive`, and `builtins::verdict` judges each `Primitive` from what `src/engine/exec.rs`, `src/engine/mode.rs` and `src/engine/commands.rs` do with it. This page is generated from both, so it cannot drift from the interpreter. Each **modeled as** cell links to the code that decides the primitive's fidelity. See [Domains](domains.md) for the values a primitive's operands and results are tracked as, and [Lints](lints.md) and [Chktex-Coverage](../chktex-coverage.md) for what a lint rule builds on top of a primitive's real effect.

Each primitive is modeled with one of three fidelities:

- **exact**: satex reproduces the engine's behavior.
- **approximated**: a sound over-approximation. The table says how.
- **unsupported + diagnostic**: not modeled, but everything it could affect is widened, with a diagnostic.

Five answers in the **how** column repeat over many rows. They are written out once here and abbreviated in the table:

- **widens the mode**: `Machine::note_gap` plus widening the mode. The primitive is a meaning of its own for `\ifx`, nothing else.
- **the stored parameter table**: the value is read and written from the parameter table satex stores.
- **scanned, not built**: the operand is scanned exactly. The effect is typesetting or PDF output satex does not build, so nothing reads the result back.
- **scanned, answer unknown**: operands are scanned per the manual. The answer needs state satex does not build (regex captures, PDF pages, the page builder's marks, a clock, an RNG), so it widens to Unknown.
- **the font's real tables**: read from a loaded font's real TFM or OpenType tables. Unknown once the font or its tables aren't resolved.

A primitive that scans its operands and drops their effect with neither of the last two is a bug, not a fourth kind. satex never leaves a construct "unsupported" without a diagnostic ([Domains § Soundness invariant](domains.md#soundness-invariant)). Such cases are fixed, not documented.

## TeX82 & eTeX ✓

**All modeled**: 392 primitives, 230 of them exactly. Source: [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web) parts 24-49. eTeX is in every engine but Knuth's `tex` (`Engine::has_etex`), so its primitives are listed with TeX82's, not apart.

| primitives | fidelity | how |
| --- | --- | --- |
| `\ ` (control space), `\beginL`, `\beginR`, `\char`, `\discretionary`, `\endL`, `\endR`, `\hfil`, `\hfill`, `\hfilneg`, `\hrule`, `\hskip`, `\hss`, `\noboundary`, `\vfil`, `\vfill`, `\vfilneg`, `\vskip`, `\vss` | [exact][builtins-3130] | Real item, appended to the list satex tracks |
| `\-` | [exact][builtins-3141] | [tex.web § 1117](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21396): a discretionary that breaks before the font's `\hyphenchar` |
| `\/` | [exact][builtins-3001] | [tex.web § 1113](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21365): a kern of the last character's italic correction, from the font's real tables |
| `\TeXXeTstate`, `\abovedisplayshortskip`, `\abovedisplayskip`, `\adjdemerits`, `\baselineskip`, `\belowdisplayshortskip`, `\belowdisplayskip`, `\binoppenalty`, `\boxmaxdepth`, `\brokenpenalty`, `\clubpenalty`, `\day`, `\deadcycles`, `\defaulthyphenchar`, `\defaultskewchar`, `\delimiterfactor`, `\delimitershortfall`, `\displayindent`, `\displaywidowpenalty`, `\displaywidth`, `\doublehyphendemerits`, `\emergencystretch`, `\endlinechar`, `\errorcontextlines`, `\escapechar`, `\exhyphenpenalty`, `\fam`, `\finalhyphendemerits`, `\floatingpenalty`, `\globaldefs`, `\hangafter`, `\hangindent`, `\hbadness`, `\hfuzz`, `\hoffset`, `\holdinginserts`, `\hsize`, `\hyphenpenalty`, `\insertpenalties`, `\interactionmode`, `\interlinepenalty`, `\language`, `\lastlinefit`, `\lefthyphenmin`, `\leftskip`, `\linepenalty`, `\lineskip`, `\lineskiplimit`, `\looseness`, `\mag`, `\mathsurround`, `\maxdeadcycles`, `\maxdepth`, `\medmuskip`, `\month`, `\newlinechar`, `\nulldelimiterspace`, `\outputpenalty`, `\overfullrule`, `\pagedepth`, `\pagefilllstretch`, `\pagefillstretch`, `\pagefilstretch`, `\pagegoal`, `\pageshrink`, `\pagestretch`, `\pagetotal`, `\parfillskip`, `\parindent`, `\parskip`, `\pausing`, `\postdisplaypenalty`, `\predisplaydirection`, `\predisplaypenalty`, `\predisplaysize`, `\pretolerance`, `\prevdepth`, `\prevgraf`, `\relpenalty`, `\righthyphenmin`, `\rightskip`, `\savinghyphcodes`, `\savingvdiscards`, `\scriptspace`, `\showboxbreadth`, `\showboxdepth`, `\spacefactor`, `\spaceskip`, `\splitmaxdepth`, `\splittopskip`, `\tabskip`, `\thickmuskip`, `\thinmuskip`, `\time`, `\tolerance`, `\topskip`, `\tracingassigns`, `\tracingcommands`, `\tracinggroups`, `\tracingifs`, `\tracinglostchars`, `\tracingmacros`, `\tracingnesting`, `\tracingonline`, `\tracingoutput`, `\tracingpages`, `\tracingparagraphs`, `\tracingrestores`, `\tracingscantokens`, `\tracingstacklevels`, `\tracingstats`, `\uchyph`, `\vbadness`, `\vfuzz`, `\voffset`, `\vsize`, `\widowpenalty`, `\xspaceskip`, `\year` | [exact][builtins-2758] | Stored parameter table |
| `\above`, `\abovewithdelims`, `\atop`, `\atopwithdelims`, `\over`, `\overwithdelims` | [approximated][builtins-2994] | List so far becomes the numerator and the list starts afresh ([tex.web § 1181](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22252)). The fraction's size widens |
| `\accent` | [exact][builtins-2794] | [tex.web §§ 1123](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21488)–[1125](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21526) for TFM fonts: the accent box, its shift by the x-height, the kerns and the character after the assignments. Widens where the font, either character or what follows is not known |
| `\advance`, `\divide`, `\multiply` | [approximated][builtins-2753] | Exact for known operands. Interval arithmetic and [tex.web § 222](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L4513)'s zero default otherwise |
| `\afterassignment`, `\aftergroup`, `\begingroup`, `\endgroup` | [exact][builtins-2739] | [tex.web §§ 1211](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22720), [1](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L95) (semi-simple groups, `\aftergroup`/`\afterassignment`) |
| `\badness` | [approximated][builtins-2875] | [tex.web § 646](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L12878) `last_badness` of the last box packed to a size. Unknown where its list's glue is not known |
| `\batchmode`, `\errorstopmode`, `\nonstopmode`, `\scrollmode` | [exact][builtins-2998] | Sets `\interactionmode` |
| `\botmark`, `\botmarks`, `\firstmark`, `\firstmarks`, `\splitbotmark`, `\splitbotmarks`, `\splitfirstmark`, `\splitfirstmarks`, `\topmark`, `\topmarks` | [approximated][builtins-3081] | Scanned, answer unknown |
| `\box`, `\chardef`, `\count`, `\countdef`, `\dimen`, `\dimendef`, `\mathchardef`, `\muskip`, `\muskipdef`, `\skip`, `\skipdef`, `\toks`, `\toksdef` | [approximated][builtins-2744] | Exact for a known register index. An unknown index joins the value into every register it could name (`weaken_registers`) |
| `\catcode` | [approximated][builtins-2764] | Exact for one known character and category. Through an unknown character or value (`unknown-catcode`) each character it may name keeps its category or takes one it may be given, structural ones included. The reader splits the path on such a character |
| `\cleaders`, `\leaders`, `\xleaders` | [approximated][builtins-3101] | Box or rule is scanned exactly. [tex.web § 1078](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20920)'s repeated copies are not laid out, since satex tracks natural size, not a page |
| `\closein`, `\openin`, `\read` | [approximated][builtins-2749] | [tex.web § 1351](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L24696). Exact for a known stream number. One satex cannot pin down leaves every stream's state unknown |
| `\closeout`, `\openout` | [approximated][builtins-3007] | Tracks the stream state a later `\input` of the written file reads back. A stream number satex cannot pin down widens every stream |
| `\clubpenalties`, `\displaywidowpenalties`, `\interlinepenalties`, `\parshape`, `\widowpenalties` | [approximated][builtins-2942] | Table satex stores and reads back exactly for a known entry. One it cannot pin down widens every entry the write may have reached |
| `\copy`, `\hbox`, `\vbox`, `\vcenter`, `\vtop` | [exact][builtins-3154] | Real box machinery |
| `\cr`, `\crcr`, `\omit`, `\overline`, `\span`, `\underline` | [approximated][builtins-2953] | No operand. The size of what `\span` or `\overline`/`\underline` builds is widened, not computed |
| `\csname` | [approximated][builtins-2721] | Exact once the name is resolved. A bounded join of candidate meanings when it is built from unknown digits (`one_of_names`) |
| `\currentgrouplevel`, `\currentgrouptype`, `\eTeXversion`, `\inputlineno` | [exact][builtins-2880] | Read from state satex already tracks |
| `\currentifbranch`, `\currentiflevel`, `\currentiftype` | [approximated][builtins-2883] | Exact once the conditional stack has settled. Unknown while a branch is undecided |
| `\def`, `\edef`, `\gdef`, `\xdef` | [exact][builtins-2712] | [tex.web § 476](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9357). An unterminated definition is diagnosed, not read past the file's end |
| `\delcode`, `\lccode`, `\mathcode`, `\sfcode`, `\uccode` | [approximated][builtins-2768] | Exact for one known character and code. Through an unknown character or value (`unknown-char-code`) each entry it may name holds its old code or the new, read back as that set |
| `\delimiter`, `\hyphenation`, `\mark`, `\marks`, `\mathaccent`, `\mathchar`, `\patterns`, `\radical`, `\showbox`, `\showtokens` | [approximated][builtins-3027] | Scanned, not built |
| `\detokenize`, `\meaning`, `\number`, `\romannumeral`, `\string`, `\the` | [approximated][builtins-2814] | Exact for a known operand. Widens when the token's meaning or a register's digits are unresolved |
| `\dimexpr`, `\glueexpr`, `\muexpr`, `\numexpr` | [exact][builtins-2788] | [eTeX manual § 3.5](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf) |
| `\displaylimits`, `\limits`, `\nolimits` | [approximated][builtins-2962] | No operand. Where the scripts go is not followed, so the formula's size widens |
| `\displaystyle`, `\scriptscriptstyle`, `\scriptstyle`, `\textstyle` | [approximated][builtins-3114] | [tex.web § 1171](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22139): the style of the atoms after it in inline math. Scripts in display style widen |
| `\dp`, `\ht`, `\wd` | [approximated][builtins-2925] | Round-trips through the register consistently. The box behind it is never built |
| `\dump`, `\end` | [exact][builtins-2782] | [tex.web § 1054](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20477) (`end_job`) |
| `\eTeXrevision`, `\fontname` | [exact][builtins-3043] | Real constant or stored name |
| `\else`, `\fi`, `\or` | [exact][builtins-2732] | [tex.web § 510](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9892), including `insert_relax` for an else or fi met mid-test |
| `\endcsname` | [exact][builtins-2725] | [LuaTeX manual, "Macros"](https://ctan.org/pkg/luatex) |
| `\endinput` | [exact][builtins-2781] | [tex.web § 362](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7563): under an undecided conditional each path ends its own file |
| `\eqno`, `\leqno` | [approximated][builtins-3090] | Opens the equation number. The display's placement ([tex.web § 1199](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22500)) is widened |
| `\errhelp`, `\everycr`, `\everydisplay`, `\everyeof`, `\everyhbox`, `\everyjob`, `\everymath`, `\everypar`, `\everyvbox`, `\output` | [approximated][builtins-2760] | Stored parameter table, but setting any `\every…` list widens the dimensions of boxes that were already packed before it was read |
| `\errmessage`, `\message` | [exact][builtins-2783] | [tex.web § 1279](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23541) |
| `\expandafter` | [exact][builtins-2716] | [tex.web § 367](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7681) |
| `\font` | [exact][builtins-2748] | [tex.web § 1257](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23346) (`\font`) |
| `\fontchardp`, `\fontcharht`, `\fontcharic` | [approximated][builtins-2895] | Exact for a TFM font ([etex_man § 3.10](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf)). A native font's height, depth and italic correction are not read, so it widens to Unknown |
| `\fontcharwd` | [exact][builtins-2894] | TFM's or a native font's real glyph advance |
| `\fontdimen`, `\hyphenchar`, `\skewchar` | [approximated][builtins-2773] | Reads the stored font table. A read past the last-loaded font's dimensions is discarded, matching [tex.web § 580](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L11284)'s own recovery. An entry satex cannot pin down widens every one it may name |
| `\futurelet`, `\let` | [exact][builtins-2714] | [tex.web § 1221](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22838), including the two-token `\futurelet` lookahead |
| `\global`, `\immediate`, `\long`, `\outer`, `\protected` | [exact][builtins-2715] | [tex.web § 1211](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22720) |
| `\glueshrink`, `\glueshrinkorder`, `\gluestretch`, `\gluestretchorder`, `\gluetomu`, `\mutoglue` | [exact][builtins-2892] | Computed from a known glue spec |
| `\halign`, `\valign` | [approximated][builtins-3146] | Cells set by their templates ([tex.web §§ 777](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15367)–[791](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15592)), `\valign` size unknown |
| `\if`, `\ifcat` | [approximated][builtins-2838] | Exact for known characters. Undecided when either operand is an unresolved character |
| `\ifcase` | [approximated][builtins-2841] | [tex.web § 509](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9875). Every arm is analyzed as its own path when the selector is unknown |
| `\ifcsname` | [exact][builtins-2833] | Builds the name and looks it up |
| `\ifdefined` | [approximated][builtins-2831] | Exact for a known name. Narrowed by which names could still be undefined otherwise |
| `\ifdim`, `\ifnum`, `\ifodd` | [approximated][builtins-2835] | Exact for known operands. Narrows the interval on each branch otherwise |
| `\ifeof` | [approximated][builtins-2843] | Satex resolves the real file, so end-of-file is known for a known stream number. One it cannot pin down leaves the test undecided |
| `\iffalse`, `\iftrue` | [exact][builtins-2825] | Constant |
| `\iffontchar` | [exact][builtins-2860] | [eTeX manual § 3.10](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf): read from the font's real character table |
| `\ifhbox`, `\ifvbox`, `\ifvoid` | [approximated][builtins-2852] | Exact for a known box state (void, `\hbox`, `\vbox`). Undecided once the register is Unknown |
| `\ifhmode`, `\ifinner`, `\ifmmode`, `\ifvmode` | [approximated][builtins-2848] | Decided from the mode satex tracks through the run. Open groups the run couldn't follow leave it undecided |
| `\ifx` | [approximated][builtins-2826] | Exact for known meanings ([tex.web § 507](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9840)'s `original` handles a redefined primitive). Member-by-member across a set of possible meanings otherwise, decided only when they agree |
| `\ignorespaces` | [exact][builtins-2790] | [tex.web § 1045](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20377) |
| `\indent`, `\lower`, `\moveleft`, `\moveright`, `\noindent`, `\par`, `\raise` | [exact][builtins-3093] | [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web)'s own mode-transition rules |
| `\input` | [exact][builtins-2780] | [tex.web § 537](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L10365) (`\input`) |
| `\insert`, `\vadjust` | [approximated][builtins-3107] | Opens the insert's own list. Not told apart from the vertical list around it |
| `\jobname` | [exact][builtins-2813] | Run's real main file name |
| `\kern`, `\mkern` | [approximated][builtins-3172] | `\kern` is exact. `\mkern` in math units of the formula's style ([tex.web § 717](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14117)). Unknown where the formula is not followed |
| `\lastbox` | [approximated][builtins-3155] | Real box machinery for the one box of a vertical list. A box taken from a horizontal list widens |
| `\lastkern`, `\lastpenalty`, `\lastskip` | [approximated][builtins-2869] | Reads the tail of the list satex tracks. Unknown once the tail itself is |
| `\lastnodetype` | [approximated][builtins-2871] | Reads the tail of the list: a character, a ligature, glue, a kern or a penalty, and -1 for the empty main list (etex.ch). Unknown otherwise |
| `\left`, `\middle`, `\right` | [approximated][builtins-3118] | Math left group is kept ([tex.web § 1191](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22367)). The size of the list it delimits widens |
| `\lowercase`, `\uppercase` | [exact][builtins-2772] | [tex.web § 1288](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23608). Widens a code an unknown token was assigned |
| `\mathbin`, `\mathclose`, `\mathinner`, `\mathop`, `\mathopen`, `\mathord`, `\mathpunct`, `\mathrel` | [approximated][builtins-2957] | Sets the class of the next atom, whose size and spacing are followed. An operator whose nucleus is a list widens ([tex.web § 749](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14663) centres a one-character list) |
| `\mathchoice` | [exact][builtins-3113] | [tex.web § 1172](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22146): opens all four styles in sequence |
| `\mskip` | [approximated][builtins-3180] | `\mskip` in math units of the formula's style ([tex.web §§ 716](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14093), [732](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14391)). Unknown where the formula is not followed |
| `\noalign` | [approximated][builtins-3110] | Cells set by their templates ([tex.web §§ 777](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15367)–[791](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15592)), `\valign` size unknown |
| `\noexpand` | [exact][builtins-2717] | [tex.web §§ 367](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7681), [358](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7503) |
| `\nonscript` | [approximated][builtins-2989] | Glue of no size in math ([tex.web § 1171](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22139)). Script styles, which cancel the next glue, widen |
| `\nullfont` | [exact][builtins-2777] | [tex.web § 1217](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22811): selecting a font is a local assignment |
| `\pagediscards`, `\splitdiscards` | [approximated][builtins-3142] | etex.ch: the items the page builder or `\vsplit` discarded while `\savingvdiscards` was positive. Unknown where those are not known |
| `\parshapedimen`, `\parshapeindent`, `\parshapelength` | [exact][builtins-2899] | Read from the stored `\parshape` |
| `\penalty` | [exact][builtins-3171] | Penalty is appended as scanned |
| `\readline` | [approximated][builtins-3015] | [eTeX manual § 3.2](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf), including the terminal-fatal case. A stream number satex cannot pin down gives an unknown line and does not end the job |
| `\relax` | [exact][builtins-2789] | [tex.web § 1211](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22720) |
| `\scantokens` | [exact][builtins-2728] | [eTeX manual § 3.9](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf). A capacity overflow (`MAX_IN_OPEN`) is diagnosed, not assumed away |
| `\scriptfont`, `\scriptscriptfont`, `\textfont` | [approximated][builtins-3011] | Stored and consumed by satex's own font and math-code tables. An operand satex cannot pin down leaves the entry, or the font the name means, unknown |
| `\setbox` | [exact][builtins-3006] | Forwarded to the real box-scanning path |
| `\setlanguage` | [exact][builtins-2993] | Whatsit in horizontal mode, an illegal case elsewhere ([tex.web § 1377](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L24970)) |
| `\shipout` | [exact][builtins-3105] | Removes the box from the list, [tex.web § 1073](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20853)'s own effect on it |
| `\show` | [exact][builtins-2999] | `\show` |
| `\showgroups`, `\showifs`, `\showlists` | [exact][builtins-3000] | No operand. What it shows goes to the log alone ([tex.web § 1293](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23663)) |
| `\showthe` | [exact][builtins-3005] | `\showthe` |
| `\special` | [approximated][builtins-2798] | Manual's keywords are scanned exactly. No PDF is built, so the payload is recorded as an occurrence, not replayed |
| `\unexpanded` | [exact][builtins-2726] | [eTeX manual § 3.4](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf) |
| `\unhbox`, `\unhcopy`, `\unvbox`, `\unvcopy` | [approximated][builtins-3132] | Void register adds nothing. A real one becomes Unknown, since its content is not tracked once boxed |
| `\unkern`, `\unpenalty`, `\unskip` | [exact][builtins-3170] | `\unskip`, `\unkern` and `\unpenalty` remove the real tail item |
| `\unless` | [approximated][builtins-2734] | etex.ch. Exact before a conditional. Before a name of unknown meaning the conditional it may open is left undecided |
| `\vrule` | [approximated][builtins-3095] | Real rule item in a horizontal list, but a `\vrule` met in a vertical list starts a paragraph and widens the enclosing box's dimensions rather than answering them exactly |
| `\vsplit` | [approximated][builtins-3159] | [tex.web §§ 970](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L18896)–[979](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19081) on a recorded list, and a void register stays void. A list not recorded splits into parts of unknown size |
| `\write` | [approximated][builtins-2784] | `\immediate\write` is exact. A deferred `\write`'s text is recorded unexpanded, since satex never reaches shipout to expand it |

## pdfTeX extensions ✓

**All modeled**: 162 primitives, 81 of them exactly. Source: the [pdfTeX manual, "Primitives"](https://ctan.org/pkg/pdftex).

| primitives | fidelity | how |
| --- | --- | --- |
| `\efcode`, `\knaccode`, `\knbccode`, `\knbscode`, `\lpcode`, `\rpcode`, `\shbscode`, `\stbscode`, `\tagcode` | [approximated][builtins-2773] | Reads the stored font table. A read past the last-loaded font's dimensions is discarded, matching [tex.web § 580](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L11284)'s own recovery. An entry satex cannot pin down widens every one it may name |
| `\expanded` | [exact][builtins-2730] | Interface3, "Selecting tokens", and [pdfTeX manual, "\expanded"](https://ctan.org/pkg/pdftex) |
| `\ifincsname`, `\ifpdfabsdim`, `\ifpdfabsnum`, `\ifpdfprimitive` | [exact][builtins-2857] | Computed from state satex already tracks (`eval_extra_condition`) |
| `\ignoreprimitiveerror`, `\partokencontext`, `\pdfadjustinterwordglue`, `\pdfadjustspacing`, `\pdfappendkern`, `\pdfcompresslevel`, `\pdfdecimaldigits`, `\pdfdestmargin`, `\pdfdraftmode`, `\pdfeachlinedepth`, `\pdfeachlineheight`, `\pdffirstlineheight`, `\pdfforcepagebox`, `\pdfgamma`, `\pdfgentounicode`, `\pdfhorigin`, `\pdfignoreddimen`, `\pdfimageapplygamma`, `\pdfimagegamma`, `\pdfimagehicolor`, `\pdfimageresolution`, `\pdfinclusioncopyfonts`, `\pdfinclusionerrorlevel`, `\pdfinfoomitdate`, `\pdflastlinedepth`, `\pdflinkmargin`, `\pdfmajorversion`, `\pdfminorversion`, `\pdfmovechars`, `\pdfobjcompresslevel`, `\pdfomitcharset`, `\pdfomitinfodict`, `\pdfomitprocset`, `\pdfoptionalwaysusepdfpagebox`, `\pdfoptionpdfinclusionerrorlevel`, `\pdfoptionpdfminorversion`, `\pdfoutput`, `\pdfpagebox`, `\pdfpageheight`, `\pdfpagewidth`, `\pdfpkresolution`, `\pdfprependkern`, `\pdfprotrudechars`, `\pdfptexuseunderscore`, `\pdfpxdimen`, `\pdfsuppressptexinfo`, `\pdfsuppresswarningdupdest`, `\pdfsuppresswarningdupmap`, `\pdfsuppresswarningpagegroup`, `\pdfthreadmargin`, `\pdftracingfonts`, `\pdfuniqueresname`, `\pdfvorigin`, `\showstream`, `\synctex` | [exact][builtins-2758] | Stored parameter table |
| `\leftmarginkern`, `\pdfcreationdate`, `\pdfinsertht`, `\pdflastmatch`, `\pdfmatch`, `\pdfnormaldeviate`, `\pdfpageref`, `\pdftexbanner`, `\pdfuniformdeviate`, `\pdfxformname`, `\pdfximagebbox`, `\rightmarginkern` | [approximated][builtins-3081] | Scanned, answer unknown |
| `\letterspacefont`, `\pdfcopyfont` | [approximated][builtins-3011] | Stored and consumed by satex's own font and math-code tables. An operand satex cannot pin down leaves the entry, or the font the name means, unknown |
| `\partokenname` | [exact][builtins-2999] | `\show` |
| `\pdfannot`, `\pdfcatalog`, `\pdfdest`, `\pdffontattr`, `\pdfglyphtounicode`, `\pdfincludechars`, `\pdfinfo`, `\pdfmapfile`, `\pdfmapline`, `\pdfnames`, `\pdfoutline`, `\pdfrefobj`, `\pdfrefxform`, `\pdfrefximage`, `\pdfsetmatrix`, `\pdfsetrandomseed`, `\pdfsnapy`, `\pdfsnapycomp`, `\pdfspacefont`, `\pdfstartlink`, `\pdfstartthread`, `\pdfthread`, `\pdftrailer`, `\pdftrailerid` | [approximated][builtins-3027] | Scanned, not built |
| `\pdfcolorstack` | [approximated][builtins-3020] | Operation and stack id are tracked. The color text itself is a recorded occurrence, not replayed |
| `\pdfcolorstackinit` | [approximated][builtins-3071] | `\pdfcolorstackinit` hands out the next color stack number, widened rather than counted exactly. The color text is a recorded occurrence, not replayed |
| `\pdfelapsedtime`, `\pdfrandomseed` | [approximated][builtins-2902] | Genuinely unknowable without the real engine's clock or RNG. Widens to Unknown |
| `\pdfendlink`, `\pdfendthread`, `\pdfrestore`, `\pdfsave`, `\pdfsavepos`, `\pdfsnaprefpoint` | [exact][builtins-2988] | No operand, a whatsit on the current list |
| `\pdfescapehex`, `\pdfescapename`, `\pdfescapestring`, `\pdfstrcmp`, `\pdfunescapehex` | [exact][builtins-3046] | Manual's own algorithm, run for real |
| `\pdffakespace`, `\pdfinterwordspaceoff`, `\pdfinterwordspaceon`, `\pdfresettimer`, `\pdfrunninglinkoff`, `\pdfrunninglinkon` | [approximated][builtins-2953] | No operand. The size of what `\span` or `\overline`/`\underline` builds is widened, not computed |
| `\pdffiledump`, `\pdfmdfivesum` | [exact][builtins-3048] | Reads the real file |
| `\pdffilemoddate` | [approximated][builtins-3054] | Form of a date, its digits unknown: satex does not read file modification times |
| `\pdffilesize` | [approximated][builtins-3049] | Project file's size: only whether it is empty, so an edit leaves what was read before standing |
| `\pdffontexpand` | [approximated][builtins-2976] | Its limits are read. Stretching glyphs on a line is not followed |
| `\pdffontname`, `\pdffontobjnum` | [approximated][builtins-3070] | Widens to Unknown. No PDF font object is built |
| `\pdffontsize` | [exact][builtins-3057] | Font's real design size |
| `\pdflastannot`, `\pdflastlink`, `\pdflastobj`, `\pdflastxform`, `\pdflastximage`, `\pdflastximagecolordepth`, `\pdflastximagepages`, `\pdflastxpos`, `\pdflastypos`, `\pdfretval` | [approximated][builtins-2904] | Assumed 0 (`analysis.assume_positions`, `position-assumed`), else Unknown: the page builder places marks |
| `\pdfliteral`, `\pdfobj`, `\pdfpageresources` | [approximated][builtins-2798] | Manual's keywords are scanned exactly. No PDF is built, so the payload is recorded as an occurrence, not replayed |
| `\pdfnobuiltintounicode`, `\pdfnoligatures` | [approximated][builtins-2972] | Font is read. Without its ligatures (`\ignoreligaturesinfont`, `\pdfnoligatures`) its text has no known size |
| `\pdfpageattr`, `\pdfpagesattr`, `\pdfpkmode` | [approximated][builtins-2760] | Stored parameter table, but setting any `\every…` list widens the dimensions of boxes that were already packed before it was read |
| `\pdfprimitive` | [exact][builtins-3076] | Re-injects the frozen meaning for normal expansion to re-process, as `\pdfprimitive` does |
| `\pdfshellescape` | [exact][builtins-2900] | Configuration's own setting |
| `\pdftexrevision` | [exact][builtins-3043] | Real constant or stored name |
| `\pdftexversion` | [exact][builtins-2880] | Read from state satex already tracks |
| `\pdfxform` | [approximated][builtins-2983] | Takes the box. Its size is kept in LuaTeX, its object number is unknown |
| `\pdfximage` | [exact][builtins-3019] | File name reaches `observe::image` |
| `\quitvmode` | [exact][builtins-3093] | [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web)'s own mode-transition rules |

## XeTeX extensions ✓

**All modeled**: 94 primitives, 24 of them exactly. Source: the [XeTeX reference](https://tug.org/xetex/).

| primitives | fidelity | how |
| --- | --- | --- |
| `\Uchar`, `\Ucharcat` | [exact][builtins-3056] | [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web), eTeX and XeTeX's character and category-code construction rules |
| `\Udelcode`, `\Udelcodenum`, `\Umathcode`, `\Umathcodenum`, `\XeTeXcharclass`, `\XeTeXdelcode`, `\XeTeXdelcodenum`, `\XeTeXinterchartoks`, `\XeTeXmathcode`, `\XeTeXmathcodenum` | [approximated][builtins-2942] | Table satex stores and reads back exactly for a known entry. One it cannot pin down widens every entry the write may have reached |
| `\Udelimiter`, `\Umathaccent`, `\Umathchar`, `\Umathcharnum`, `\Uradical`, `\XeTeXdefaultencoding`, `\XeTeXdelimiter`, `\XeTeXinputencoding`, `\XeTeXlinebreaklocale`, `\XeTeXmathaccent`, `\XeTeXmathchar`, `\XeTeXmathcharnum`, `\XeTeXpdffile`, `\XeTeXpicfile`, `\XeTeXradical`, `\setrandomseed` | [approximated][builtins-3027] | Scanned, not built |
| `\Umathchardef`, `\Umathcharnumdef`, `\XeTeXmathchardef`, `\XeTeXmathcharnumdef` | [approximated][builtins-3011] | Stored and consumed by satex's own font and math-code tables. An operand satex cannot pin down leaves the entry, or the font the name means, unknown |
| `\XeTeXOTcountfeatures`, `\XeTeXOTcountlanguages`, `\XeTeXOTcountscripts`, `\XeTeXOTfeaturetag`, `\XeTeXOTlanguagetag`, `\XeTeXOTscripttag`, `\XeTeXcharglyph`, `\XeTeXcountfeatures`, `\XeTeXcountglyphs`, `\XeTeXcountselectors`, `\XeTeXcountvariations`, `\XeTeXfeaturecode`, `\XeTeXfindfeaturebyname`, `\XeTeXfindselectorbyname`, `\XeTeXfindvariationbyname`, `\XeTeXfirstfontchar`, `\XeTeXfonttype`, `\XeTeXglyphbounds`, `\XeTeXglyphindex`, `\XeTeXisdefaultselector`, `\XeTeXisexclusivefeature`, `\XeTeXlastfontchar`, `\XeTeXselectorcode`, `\XeTeXvariation`, `\XeTeXvariationdefault`, `\XeTeXvariationmax`, `\XeTeXvariationmin` | [approximated][builtins-2916] | Font's real tables |
| `\XeTeXdashbreakstate`, `\XeTeXgenerateactualtext`, `\XeTeXhyphenatablelength`, `\XeTeXinputnormalization`, `\XeTeXinterchartokenstate`, `\XeTeXinterwordspaceshaping`, `\XeTeXlinebreakpenalty`, `\XeTeXlinebreakskip`, `\XeTeXprotrudechars`, `\XeTeXtracingfonts`, `\XeTeXupwardsmode`, `\XeTeXuseglyphmetrics`, `\suppressfontnotfounderror` | [exact][builtins-2758] | Stored parameter table |
| `\XeTeXfeaturename`, `\XeTeXglyphname`, `\XeTeXselectorname`, `\XeTeXvariationname` | [approximated][builtins-3079] | Exact from a loaded font's real tables. Unknown once they aren't resolved |
| `\XeTeXglyph` | [exact][builtins-3130] | Real item, appended to the list satex tracks |
| `\XeTeXpdfpagecount` | [approximated][builtins-2914] | Widens to Unknown. The file's page count needs parsing a PDF satex does not read |
| `\XeTeXrevision` | [exact][builtins-3043] | Real constant or stored name |
| `\XeTeXversion` | [exact][builtins-2908] | Constant |
| `\creationdate`, `\normaldeviate`, `\uniformdeviate` | [approximated][builtins-3081] | Scanned, answer unknown |
| `\elapsedtime`, `\randomseed` | [approximated][builtins-2902] | Genuinely unknowable without the real engine's clock or RNG. Widens to Unknown |
| `\filedump`, `\mdfivesum` | [exact][builtins-3048] | Reads the real file |
| `\filemoddate` | [approximated][builtins-3054] | Form of a date, its digits unknown: satex does not read file modification times |
| `\filesize` | [approximated][builtins-3049] | Project file's size: only whether it is empty, so an edit leaves what was read before standing |
| `\ifprimitive` | [exact][builtins-2857] | Computed from state satex already tracks (`eval_extra_condition`) |
| `\primitive` | [exact][builtins-3076] | Re-injects the frozen meaning for normal expansion to re-process, as `\pdfprimitive` does |
| `\resettimer` | [approximated][builtins-2953] | No operand. The size of what `\span` or `\overline`/`\underline` builds is widened, not computed |
| `\shellescape` | [exact][builtins-2900] | Configuration's own setting |
| `\strcmp` | [exact][builtins-3046] | Manual's own algorithm, run for real |

## LuaTeX extensions ✓

**All modeled**: 306 primitives, 113 of them exactly. Source: the [LuaTeX manual](https://ctan.org/pkg/luatex).

| primitives | fidelity | how |
| --- | --- | --- |
| `\Udelimiterover`, `\Udelimiterunder`, `\Uhextensible`, `\Unosubscript`, `\Unosuperscript`, `\Uoverdelimiter`, `\Uroot`, `\Uskewed`, `\Uskewedwithdelims`, `\Ustack`, `\Uunderdelimiter`, `\Uvextensible` | [approximated][builtins-2969] | Scanned as texmath.c does. The size of what it builds widens |
| `\Uleft`, `\Umiddle`, `\Uright` | [approximated][builtins-3118] | Math left group is kept ([tex.web § 1191](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22367)). The size of the list it delimits widens |
| `\Umathaxis`, `\Umathbinbinspacing`, `\Umathbinclosespacing`, `\Umathbininnerspacing`, `\Umathbinopenspacing`, `\Umathbinopspacing`, `\Umathbinordspacing`, `\Umathbinpunctspacing`, `\Umathbinrelspacing`, `\Umathclosebinspacing`, `\Umathcloseclosespacing`, `\Umathcloseinnerspacing`, `\Umathcloseopenspacing`, `\Umathcloseopspacing`, `\Umathcloseordspacing`, `\Umathclosepunctspacing`, `\Umathcloserelspacing`, `\Umathconnectoroverlapmin`, `\Umathfractiondelsize`, `\Umathfractiondenomdown`, `\Umathfractiondenomvgap`, `\Umathfractionnumup`, `\Umathfractionnumvgap`, `\Umathfractionrule`, `\Umathinnerbinspacing`, `\Umathinnerclosespacing`, `\Umathinnerinnerspacing`, `\Umathinneropenspacing`, `\Umathinneropspacing`, `\Umathinnerordspacing`, `\Umathinnerpunctspacing`, `\Umathinnerrelspacing`, `\Umathlimitabovebgap`, `\Umathlimitabovekern`, `\Umathlimitabovevgap`, `\Umathlimitbelowbgap`, `\Umathlimitbelowkern`, `\Umathlimitbelowvgap`, `\Umathnolimitsubfactor`, `\Umathnolimitsupfactor`, `\Umathopbinspacing`, `\Umathopclosespacing`, `\Umathopenbinspacing`, `\Umathopenclosespacing`, `\Umathopeninnerspacing`, `\Umathopenopenspacing`, `\Umathopenopspacing`, `\Umathopenordspacing`, `\Umathopenpunctspacing`, `\Umathopenrelspacing`, `\Umathoperatorsize`, `\Umathopinnerspacing`, `\Umathopopenspacing`, `\Umathopopspacing`, `\Umathopordspacing`, `\Umathoppunctspacing`, `\Umathoprelspacing`, `\Umathordbinspacing`, `\Umathordclosespacing`, `\Umathordinnerspacing`, `\Umathordopenspacing`, `\Umathordopspacing`, `\Umathordordspacing`, `\Umathordpunctspacing`, `\Umathordrelspacing`, `\Umathoverbarkern`, `\Umathoverbarrule`, `\Umathoverbarvgap`, `\Umathoverdelimiterbgap`, `\Umathoverdelimitervgap`, `\Umathpunctbinspacing`, `\Umathpunctclosespacing`, `\Umathpunctinnerspacing`, `\Umathpunctopenspacing`, `\Umathpunctopspacing`, `\Umathpunctordspacing`, `\Umathpunctpunctspacing`, `\Umathpunctrelspacing`, `\Umathquad`, `\Umathradicaldegreeafter`, `\Umathradicaldegreebefore`, `\Umathradicaldegreeraise`, `\Umathradicalkern`, `\Umathradicalrule`, `\Umathradicalvgap`, `\Umathrelbinspacing`, `\Umathrelclosespacing`, `\Umathrelinnerspacing`, `\Umathrelopenspacing`, `\Umathrelopspacing`, `\Umathrelordspacing`, `\Umathrelpunctspacing`, `\Umathrelrelspacing`, `\Umathskewedfractionhgap`, `\Umathskewedfractionvgap`, `\Umathspaceafterscript`, `\Umathstackdenomdown`, `\Umathstacknumup`, `\Umathstackvgap`, `\Umathsubshiftdown`, `\Umathsubshiftdrop`, `\Umathsubsupshiftdown`, `\Umathsubsupvgap`, `\Umathsubtopmax`, `\Umathsupbottommin`, `\Umathsupshiftdrop`, `\Umathsupshiftup`, `\Umathsupsubbottommax`, `\Umathunderbarkern`, `\Umathunderbarrule`, `\Umathunderbarvgap`, `\Umathunderdelimiterbgap`, `\Umathunderdelimitervgap` | [approximated][builtins-2927] | mlist.c `fixup_math_parameters`: each style's value, taken from the math fonts as a family gets them. An unknown style or font leaves every parameter unknown |
| `\Umathcharclass`, `\Umathcharfam`, `\Umathcharslot` | [exact][builtins-3069] | Read from the character's math code |
| `\Ustartdisplaymath`, `\Ustartmath`, `\Ustopdisplaymath`, `\Ustopmath` | [exact][builtins-2965] | Opens and closes a formula as `$` and `$$` do |
| `\Usubscript`, `\Usuperscript` | [exact][builtins-2964] | Read as `^` or `_` |
| `\adjustspacing`, `\automatichyphenmode`, `\automatichyphenpenalty`, `\breakafterdirmode`, `\compoundhyphenmode`, `\discretionaryligaturemode`, `\draftmode`, `\exceptionpenalty`, `\exhyphenchar`, `\explicithyphenpenalty`, `\firstvalidlanguage`, `\fixupboxesmode`, `\glyphdimensionsmode`, `\hyphenationbounds`, `\hyphenpenaltymode`, `\localbrokenpenalty`, `\localinterlinepenalty`, `\luacopyinputnodes`, `\mathdefaultsmode`, `\mathdelimitersmode`, `\mathdisplayskipmode`, `\mathemptydisplaymode`, `\matheqdirmode`, `\matheqnogapstep`, `\mathflattenmode`, `\mathitalicsmode`, `\mathnolimitsmode`, `\mathpenaltiesmode`, `\mathrulesfam`, `\mathrulesmode`, `\mathrulethicknessmode`, `\mathscriptboxmode`, `\mathscriptcharmode`, `\mathscriptsmode`, `\mathsurroundmode`, `\mathsurroundskip`, `\nokerns`, `\noligs`, `\nospaces`, `\outputbox`, `\outputmode`, `\pagebottomoffset`, `\pageheight`, `\pageleftoffset`, `\pagerightoffset`, `\pagetopoffset`, `\pagewidth`, `\postexhyphenchar`, `\posthyphenchar`, `\prebinoppenalty`, `\predisplaygapfactor`, `\preexhyphenchar`, `\prehyphenchar`, `\prerelpenalty`, `\protrudechars`, `\pxdimen`, `\shapemode`, `\suppressifcsnameerror`, `\suppresslongerror`, `\suppressmathparerror`, `\suppressoutererror`, `\suppressprimitiveerror`, `\tracingfonts`, `\variablefam` | [exact][builtins-2758] | Stored parameter table |
| `\alignmark` | [exact][builtins-2806] | `#`: in a template or a definition the parameter, elsewhere dropped |
| `\aligntab` | [exact][builtins-2805] | `&`: ends the cell, or begins one between rows ([tex.web § 785](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15499)) |
| `\attribute`, `\attributedef` | [approximated][builtins-2744] | Exact for a known register index. An unknown index joins the value into every register it could name (`weaken_registers`) |
| `\automaticdiscretionary` | [approximated][builtins-3139] | `\exhyphenchar`, then as `\-` |
| `\begincsname`, `\lastnamedcs` | [exact][builtins-2725] | [LuaTeX manual, "Macros"](https://ctan.org/pkg/luatex) |
| `\bodydir`, `\bodydirection`, `\linedir`, `\linedirection`, `\mathdir`, `\mathdirection`, `\pagedir`, `\pagedirection`, `\pardir`, `\pardirection`, `\textdir`, `\textdirection` | [approximated][builtins-2931] | directions.c `scan_direction`: stored and read back exactly. A vertical direction turns boxes, whose sizes are unknown from there on |
| `\boundary`, `\protrusionboundary`, `\wordboundary` | [exact][builtins-3137] | No ligature across it. In math it is nothing and its number is read on (maincontrol.c) |
| `\boxdir`, `\boxdirection` | [approximated][builtins-2938] | Exact for a void box, one given its direction in the register, and while only `TLT` was used. Unknown otherwise |
| `\catcodetable`, `\initcatcodetable`, `\luaescapestring`, `\savecatcodetable` | [exact][builtins-3202] | Real string escape or catcode-table operation |
| `\clearmarks` | [approximated][builtins-2971] | Every class loses its order, and may be empty or hold an earlier text |
| `\copyfont`, `\setfontid` | [approximated][builtins-3011] | Stored and consumed by satex's own font and math-code tables. An operand satex cannot pin down leaves the entry, or the font the name means, unknown |
| `\crampeddisplaystyle`, `\crampedscriptscriptstyle`, `\crampedscriptstyle`, `\crampedtextstyle` | [approximated][builtins-3114] | [tex.web § 1171](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22139): the style of the atoms after it in inline math. Scripts in display style widen |
| `\csstring` | [approximated][builtins-2814] | Exact for a known operand. Widens when the token's meaning or a register's digits are unresolved |
| `\deferred` | [exact][builtins-2977] | Undoes `\immediate`. Without it extensions wait for `\shipout` too |
| `\directlua`, `\latelua` | [approximated][builtins-3191] | Chunk runs for real where a Lua host is available. A failed or unavailable run is diagnosed and widened |
| `\dviextension`, `\endlocalcontrol` | [approximated][builtins-2953] | No operand. The size of what `\span` or `\overline`/`\underline` builds is widened, not computed |
| `\dvifeedback`, `\dvivariable` | [exact][builtins-3058] | Error that expands to nothing, as in a PDF run |
| `\eTeXVersion`, `\fontid`, `\luatexbanner`, `\luatexrevision` | [exact][builtins-3043] | Real constant or stored name |
| `\eTeXglueshrinkorder`, `\eTeXgluestretchorder` | [exact][builtins-2892] | Computed from a known glue spec |
| `\eTeXminorversion` | [exact][builtins-2880] | Read from state satex already tracks |
| `\etoksapp`, `\etokspre`, `\gtoksapp`, `\gtokspre`, `\toksapp`, `\tokspre`, `\xtoksapp`, `\xtokspre` | [approximated][builtins-2984] | Ltx `combine_the_toks`: exact for a known register and text. An unpinned register number weakens every one it may name |
| `\expandglyphsinfont` | [approximated][builtins-2976] | Its limits are read. Stretching glyphs on a line is not followed |
| `\explicitdiscretionary` | [exact][builtins-3141] | [tex.web § 1117](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21396): a discretionary that breaks before the font's `\hyphenchar` |
| `\formatname` | [approximated][builtins-3064] | Name TeX Live gives the format of the kernel the run starts from |
| `\gleaders` | [approximated][builtins-3101] | Box or rule is scanned exactly. [tex.web § 1078](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20920)'s repeated copies are not laid out, since satex tracks natural size, not a page |
| `\glet` | [exact][builtins-2714] | [tex.web § 1221](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22838), including the two-token `\futurelet` lookahead |
| `\hjcode`, `\hyphenationmin` | [approximated][builtins-2936] | Stored by language and read back exactly. Where words then break is unknown |
| `\hpack`, `\tpack`, `\vpack` | [exact][builtins-3154] | Real box machinery |
| `\ifabsdim`, `\ifabsnum` | [exact][builtins-2857] | Computed from state satex already tracks (`eval_extra_condition`) |
| `\ifcondition` | [exact][builtins-2859] | Nothing where it is read, a conditional where one is skipped (conditional.c) |
| `\ignoreligaturesinfont` | [approximated][builtins-2972] | Font is read. Without its ligatures (`\ignoreligaturesinfont`, `\pdfnoligatures`) its text has no known size |
| `\immediateassigned`, `\immediateassignment` | [approximated][builtins-3059] | Assignments run where they expand (textoken.c). A `\setbox` runs too, where LuaTeX refuses it |
| `\insertht` | [approximated][builtins-3081] | Scanned, answer unknown |
| `\lastsavedboxresourceindex`, `\lastsavedimageresourceindex`, `\lastsavedimageresourcepages` | [exact][builtins-2911] | Images and boxes saved in this run, counted together. The pages of a PDF are not |
| `\lastxpos`, `\lastypos` | [approximated][builtins-2904] | Assumed 0 (`analysis.assume_positions`, `position-assumed`), else Unknown: the page builder places marks |
| `\lateluafunction` | [exact][builtins-3199] | Whatsit. What the function does at shipout reaches no later input |
| `\leftghost`, `\rightghost` | [approximated][builtins-3140] | Its token is read. What it kerns with widens |
| `\letcharcode` | [approximated][builtins-2970] | `\let` of the active character. An unknown number is a gap |
| `\localleftbox`, `\localrightbox` | [approximated][builtins-3112] | Box is run. The paragraphs whose lines get it have no known height |
| `\luabytecode`, `\luabytecodecall`, `\luafunction`, `\luafunctioncall` | [approximated][builtins-3195] | Function runs for real where a Lua host is available. A failed or unavailable run is diagnosed and widened |
| `\luadef` | [exact][builtins-3200] | Names a Lua function, expandable unless `\protected` |
| `\luatexversion` | [exact][builtins-2909] | Probed from the real `luatex --version` for this run, 124 without one |
| `\mathoption` | [exact][builtins-2982] | Ends the run, as LuaTeX does |
| `\mathstyle` | [approximated][builtins-3065] | Style of the formula satex follows. Digits of unknown value where it is not followed |
| `\nohrule` | [exact][builtins-3130] | Real item, appended to the list satex tracks |
| `\novrule` | [approximated][builtins-3095] | Real rule item in a horizontal list, but a `\vrule` met in a vertical list starts a paragraph and widens the enclosing box's dimensions rather than answering them exactly |
| `\pdfextension`, `\pdfvariable` | [approximated][builtins-2798] | Manual's keywords are scanned exactly. No PDF is built, so the payload is recorded as an occurrence, not replayed |
| `\pdffeedback` | [approximated][builtins-3063] | pdfTeX's query of that name, or a number in the object table |
| `\saveboxresource` | [approximated][builtins-2983] | Takes the box. Its size is kept in LuaTeX, its object number is unknown |
| `\saveimageresource` | [exact][builtins-3019] | File name reaches `observe::image` |
| `\savepos` | [exact][builtins-2988] | No operand, a whatsit on the current list |
| `\scantextokens` | [exact][builtins-2728] | [eTeX manual § 3.9](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf). A capacity overflow (`MAX_IN_OPEN`) is diagnosed, not assumed away |
| `\useboxresource`, `\useimageresource` | [approximated][builtins-2978] | Rule of the saved box's or image's size, scaled to the lengths given within a scaled point |

**All 954 primitives are modeled.**

[builtins-2712]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2712
[builtins-2714]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2714
[builtins-2715]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2715
[builtins-2716]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2716
[builtins-2717]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2717
[builtins-2721]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2721
[builtins-2725]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2725
[builtins-2726]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2726
[builtins-2728]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2728
[builtins-2730]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2730
[builtins-2732]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2732
[builtins-2734]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2734
[builtins-2739]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2739
[builtins-2744]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2744
[builtins-2748]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2748
[builtins-2749]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2749
[builtins-2753]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2753
[builtins-2758]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2758
[builtins-2760]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2760
[builtins-2764]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2764
[builtins-2768]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2768
[builtins-2772]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2772
[builtins-2773]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2773
[builtins-2777]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2777
[builtins-2780]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2780
[builtins-2781]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2781
[builtins-2782]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2782
[builtins-2783]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2783
[builtins-2784]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2784
[builtins-2788]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2788
[builtins-2789]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2789
[builtins-2790]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2790
[builtins-2794]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2794
[builtins-2798]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2798
[builtins-2805]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2805
[builtins-2806]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2806
[builtins-2813]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2813
[builtins-2814]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2814
[builtins-2825]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2825
[builtins-2826]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2826
[builtins-2831]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2831
[builtins-2833]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2833
[builtins-2835]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2835
[builtins-2838]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2838
[builtins-2841]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2841
[builtins-2843]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2843
[builtins-2848]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2848
[builtins-2852]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2852
[builtins-2857]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2857
[builtins-2859]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2859
[builtins-2860]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2860
[builtins-2869]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2869
[builtins-2871]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2871
[builtins-2875]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2875
[builtins-2880]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2880
[builtins-2883]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2883
[builtins-2892]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2892
[builtins-2894]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2894
[builtins-2895]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2895
[builtins-2899]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2899
[builtins-2900]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2900
[builtins-2902]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2902
[builtins-2904]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2904
[builtins-2908]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2908
[builtins-2909]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2909
[builtins-2911]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2911
[builtins-2914]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2914
[builtins-2916]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2916
[builtins-2925]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2925
[builtins-2927]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2927
[builtins-2931]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2931
[builtins-2936]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2936
[builtins-2938]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2938
[builtins-2942]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2942
[builtins-2953]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2953
[builtins-2957]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2957
[builtins-2962]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2962
[builtins-2964]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2964
[builtins-2965]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2965
[builtins-2969]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2969
[builtins-2970]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2970
[builtins-2971]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2971
[builtins-2972]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2972
[builtins-2976]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2976
[builtins-2977]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2977
[builtins-2978]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2978
[builtins-2982]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2982
[builtins-2983]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2983
[builtins-2984]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2984
[builtins-2988]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2988
[builtins-2989]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2989
[builtins-2993]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2993
[builtins-2994]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2994
[builtins-2998]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2998
[builtins-2999]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2999
[builtins-3000]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3000
[builtins-3001]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3001
[builtins-3005]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3005
[builtins-3006]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3006
[builtins-3007]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3007
[builtins-3011]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3011
[builtins-3015]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3015
[builtins-3019]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3019
[builtins-3020]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3020
[builtins-3027]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3027
[builtins-3043]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3043
[builtins-3046]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3046
[builtins-3048]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3048
[builtins-3049]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3049
[builtins-3054]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3054
[builtins-3056]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3056
[builtins-3057]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3057
[builtins-3058]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3058
[builtins-3059]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3059
[builtins-3063]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3063
[builtins-3064]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3064
[builtins-3065]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3065
[builtins-3069]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3069
[builtins-3070]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3070
[builtins-3071]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3071
[builtins-3076]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3076
[builtins-3079]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3079
[builtins-3081]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3081
[builtins-3090]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3090
[builtins-3093]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3093
[builtins-3095]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3095
[builtins-3101]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3101
[builtins-3105]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3105
[builtins-3107]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3107
[builtins-3110]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3110
[builtins-3112]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3112
[builtins-3113]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3113
[builtins-3114]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3114
[builtins-3118]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3118
[builtins-3130]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3130
[builtins-3132]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3132
[builtins-3137]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3137
[builtins-3139]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3139
[builtins-3140]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3140
[builtins-3141]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3141
[builtins-3142]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3142
[builtins-3146]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3146
[builtins-3154]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3154
[builtins-3155]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3155
[builtins-3159]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3159
[builtins-3170]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3170
[builtins-3171]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3171
[builtins-3172]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3172
[builtins-3180]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3180
[builtins-3191]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3191
[builtins-3195]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3195
[builtins-3199]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3199
[builtins-3200]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3200
[builtins-3202]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3202
