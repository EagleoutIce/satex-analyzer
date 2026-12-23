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
| `\ ` (control space), `\beginL`, `\beginR`, `\char`, `\discretionary`, `\endL`, `\endR`, `\hfil`, `\hfill`, `\hfilneg`, `\hrule`, `\hskip`, `\hss`, `\noboundary`, `\vfil`, `\vfill`, `\vfilneg`, `\vskip`, `\vss` | [exact][builtins-3147] | Real item, appended to the list satex tracks |
| `\-` | [exact][builtins-3158] | [tex.web § 1117](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21396): a discretionary that breaks before the font's `\hyphenchar` |
| `\/` | [exact][builtins-3018] | [tex.web § 1113](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21365): a kern of the last character's italic correction, from the font's real tables |
| `\TeXXeTstate`, `\abovedisplayshortskip`, `\abovedisplayskip`, `\adjdemerits`, `\baselineskip`, `\belowdisplayshortskip`, `\belowdisplayskip`, `\binoppenalty`, `\boxmaxdepth`, `\brokenpenalty`, `\clubpenalty`, `\day`, `\deadcycles`, `\defaulthyphenchar`, `\defaultskewchar`, `\delimiterfactor`, `\delimitershortfall`, `\displayindent`, `\displaywidowpenalty`, `\displaywidth`, `\doublehyphendemerits`, `\emergencystretch`, `\endlinechar`, `\errorcontextlines`, `\escapechar`, `\exhyphenpenalty`, `\fam`, `\finalhyphendemerits`, `\floatingpenalty`, `\globaldefs`, `\hangafter`, `\hangindent`, `\hbadness`, `\hfuzz`, `\hoffset`, `\holdinginserts`, `\hsize`, `\hyphenpenalty`, `\insertpenalties`, `\interactionmode`, `\interlinepenalty`, `\language`, `\lastlinefit`, `\lefthyphenmin`, `\leftskip`, `\linepenalty`, `\lineskip`, `\lineskiplimit`, `\looseness`, `\mag`, `\mathsurround`, `\maxdeadcycles`, `\maxdepth`, `\medmuskip`, `\month`, `\newlinechar`, `\nulldelimiterspace`, `\outputpenalty`, `\overfullrule`, `\pagedepth`, `\pagefilllstretch`, `\pagefillstretch`, `\pagefilstretch`, `\pagegoal`, `\pageshrink`, `\pagestretch`, `\pagetotal`, `\parfillskip`, `\parindent`, `\parskip`, `\pausing`, `\postdisplaypenalty`, `\predisplaydirection`, `\predisplaypenalty`, `\predisplaysize`, `\pretolerance`, `\prevdepth`, `\prevgraf`, `\relpenalty`, `\righthyphenmin`, `\rightskip`, `\savinghyphcodes`, `\savingvdiscards`, `\scriptspace`, `\showboxbreadth`, `\showboxdepth`, `\spacefactor`, `\spaceskip`, `\splitmaxdepth`, `\splittopskip`, `\tabskip`, `\thickmuskip`, `\thinmuskip`, `\time`, `\tolerance`, `\topskip`, `\tracingassigns`, `\tracingcommands`, `\tracinggroups`, `\tracingifs`, `\tracinglostchars`, `\tracingmacros`, `\tracingnesting`, `\tracingonline`, `\tracingoutput`, `\tracingpages`, `\tracingparagraphs`, `\tracingrestores`, `\tracingscantokens`, `\tracingstacklevels`, `\tracingstats`, `\uchyph`, `\vbadness`, `\vfuzz`, `\voffset`, `\vsize`, `\widowpenalty`, `\xspaceskip`, `\year` | [exact][builtins-2775] | Stored parameter table |
| `\above`, `\abovewithdelims`, `\atop`, `\atopwithdelims`, `\over`, `\overwithdelims` | [approximated][builtins-3011] | List so far becomes the numerator and the list starts afresh ([tex.web § 1181](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22252)). The fraction's size widens |
| `\accent` | [exact][builtins-2811] | [tex.web §§ 1123](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21488)–[1125](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21526) for TFM fonts: the accent box, its shift by the x-height, the kerns and the character after the assignments. Widens where the font, either character or what follows is not known |
| `\advance`, `\divide`, `\multiply` | [approximated][builtins-2770] | Exact for known operands. Interval arithmetic and [tex.web § 222](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L4513)'s zero default otherwise |
| `\afterassignment`, `\aftergroup`, `\begingroup`, `\endgroup` | [exact][builtins-2756] | [tex.web §§ 1211](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22720), [1](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L95) (semi-simple groups, `\aftergroup`/`\afterassignment`) |
| `\badness` | [approximated][builtins-2892] | [tex.web § 646](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L12878) `last_badness` of the last box packed to a size. Unknown where its list's glue is not known |
| `\batchmode`, `\errorstopmode`, `\nonstopmode`, `\scrollmode` | [exact][builtins-3015] | Sets `\interactionmode` |
| `\botmark`, `\botmarks`, `\firstmark`, `\firstmarks`, `\splitbotmark`, `\splitbotmarks`, `\splitfirstmark`, `\splitfirstmarks`, `\topmark`, `\topmarks` | [approximated][builtins-3098] | Scanned, answer unknown |
| `\box`, `\chardef`, `\count`, `\countdef`, `\dimen`, `\dimendef`, `\mathchardef`, `\muskip`, `\muskipdef`, `\skip`, `\skipdef`, `\toks`, `\toksdef` | [approximated][builtins-2761] | Exact for a known register index. An unknown index joins the value into every register it could name (`weaken_registers`) |
| `\catcode` | [approximated][builtins-2781] | Exact for one known character and category. Through an unknown character or value (`unknown-catcode`) each character it may name keeps its category or takes one it may be given, structural ones included. The reader splits the path on such a character |
| `\cleaders`, `\leaders`, `\xleaders` | [approximated][builtins-3118] | Box or rule is scanned exactly. [tex.web § 1078](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20920)'s repeated copies are not laid out, since satex tracks natural size, not a page |
| `\closein`, `\openin`, `\read` | [approximated][builtins-2766] | [tex.web § 1351](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L24696). Exact for a known stream number. One satex cannot pin down leaves every stream's state unknown |
| `\closeout`, `\openout` | [approximated][builtins-3024] | Tracks the stream state a later `\input` of the written file reads back. A stream number satex cannot pin down widens every stream |
| `\clubpenalties`, `\displaywidowpenalties`, `\interlinepenalties`, `\parshape`, `\widowpenalties` | [approximated][builtins-2959] | Table satex stores and reads back exactly for a known entry. One it cannot pin down widens every entry the write may have reached |
| `\copy`, `\hbox`, `\vbox`, `\vcenter`, `\vtop` | [exact][builtins-3171] | Real box machinery |
| `\cr`, `\crcr`, `\omit`, `\overline`, `\span`, `\underline` | [approximated][builtins-2970] | No operand. The size of what `\span` or `\overline`/`\underline` builds is widened, not computed |
| `\csname` | [approximated][builtins-2738] | Exact once the name is resolved. A bounded join of candidate meanings when it is built from unknown digits (`one_of_names`) |
| `\currentgrouplevel`, `\currentgrouptype`, `\eTeXversion`, `\inputlineno` | [exact][builtins-2897] | Read from state satex already tracks |
| `\currentifbranch`, `\currentiflevel`, `\currentiftype` | [approximated][builtins-2900] | Exact once the conditional stack has settled. Unknown while a branch is undecided |
| `\def`, `\edef`, `\gdef`, `\xdef` | [exact][builtins-2729] | [tex.web § 476](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9357). An unterminated definition is diagnosed, not read past the file's end |
| `\delcode`, `\lccode`, `\mathcode`, `\sfcode`, `\uccode` | [approximated][builtins-2785] | Exact for one known character and code. Through an unknown character or value (`unknown-char-code`) each entry it may name holds its old code or the new, read back as that set |
| `\delimiter`, `\hyphenation`, `\mark`, `\marks`, `\mathaccent`, `\mathchar`, `\patterns`, `\radical`, `\showbox`, `\showtokens` | [approximated][builtins-3044] | Scanned, not built |
| `\detokenize`, `\meaning`, `\number`, `\romannumeral`, `\string`, `\the` | [approximated][builtins-2831] | Exact for a known operand. Widens when the token's meaning or a register's digits are unresolved |
| `\dimexpr`, `\glueexpr`, `\muexpr`, `\numexpr` | [exact][builtins-2805] | [eTeX manual § 3.5](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf) |
| `\displaylimits`, `\limits`, `\nolimits` | [approximated][builtins-2979] | No operand. Where the scripts go is not followed, so the formula's size widens |
| `\displaystyle`, `\scriptscriptstyle`, `\scriptstyle`, `\textstyle` | [approximated][builtins-3131] | [tex.web § 1171](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22139): the style of the atoms after it in inline math. Scripts in display style widen |
| `\dp`, `\ht`, `\wd` | [approximated][builtins-2942] | Round-trips through the register consistently. The box behind it is never built |
| `\dump`, `\end` | [exact][builtins-2799] | [tex.web § 1054](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20477) (`end_job`) |
| `\eTeXrevision`, `\fontname` | [exact][builtins-3060] | Real constant or stored name |
| `\else`, `\fi`, `\or` | [exact][builtins-2749] | [tex.web § 510](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9892), including `insert_relax` for an else or fi met mid-test |
| `\endcsname` | [exact][builtins-2742] | [LuaTeX manual, "Macros"](https://ctan.org/pkg/luatex) |
| `\endinput` | [exact][builtins-2798] | [tex.web § 362](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7563): under an undecided conditional each path ends its own file |
| `\eqno`, `\leqno` | [approximated][builtins-3107] | Opens the equation number. The display's placement ([tex.web § 1199](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22500)) is widened |
| `\errhelp`, `\everycr`, `\everydisplay`, `\everyeof`, `\everyhbox`, `\everyjob`, `\everymath`, `\everypar`, `\everyvbox`, `\output` | [approximated][builtins-2777] | Stored parameter table, but setting any `\every…` list widens the dimensions of boxes that were already packed before it was read |
| `\errmessage`, `\message` | [exact][builtins-2800] | [tex.web § 1279](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23541) |
| `\expandafter` | [exact][builtins-2733] | [tex.web § 367](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7681) |
| `\font` | [exact][builtins-2765] | [tex.web § 1257](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23346) (`\font`) |
| `\fontchardp`, `\fontcharht`, `\fontcharic` | [approximated][builtins-2912] | Exact for a TFM font ([etex_man § 3.10](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf)). A native font's height, depth and italic correction are not read, so it widens to Unknown |
| `\fontcharwd` | [exact][builtins-2911] | TFM's or a native font's real glyph advance |
| `\fontdimen`, `\hyphenchar`, `\skewchar` | [approximated][builtins-2790] | Reads the stored font table. A read past the last-loaded font's dimensions is discarded, matching [tex.web § 580](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L11284)'s own recovery. An entry satex cannot pin down widens every one it may name |
| `\futurelet`, `\let` | [exact][builtins-2731] | [tex.web § 1221](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22838), including the two-token `\futurelet` lookahead |
| `\global`, `\immediate`, `\long`, `\outer`, `\protected` | [exact][builtins-2732] | [tex.web § 1211](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22720) |
| `\glueshrink`, `\glueshrinkorder`, `\gluestretch`, `\gluestretchorder`, `\gluetomu`, `\mutoglue` | [exact][builtins-2909] | Computed from a known glue spec |
| `\halign`, `\valign` | [approximated][builtins-3163] | Cells set by their templates ([tex.web §§ 777](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15367)–[791](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15592)), `\valign` size unknown |
| `\if`, `\ifcat` | [approximated][builtins-2855] | Exact for known characters. Undecided when either operand is an unresolved character |
| `\ifcase` | [approximated][builtins-2858] | [tex.web § 509](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9875). Every arm is analyzed as its own path when the selector is unknown |
| `\ifcsname` | [exact][builtins-2850] | Builds the name and looks it up |
| `\ifdefined` | [approximated][builtins-2848] | Exact for a known name. Narrowed by which names could still be undefined otherwise |
| `\ifdim`, `\ifnum`, `\ifodd` | [approximated][builtins-2852] | Exact for known operands. Narrows the interval on each branch otherwise |
| `\ifeof` | [approximated][builtins-2860] | Satex resolves the real file, so end-of-file is known for a known stream number. One it cannot pin down leaves the test undecided |
| `\iffalse`, `\iftrue` | [exact][builtins-2842] | Constant |
| `\iffontchar` | [exact][builtins-2877] | [eTeX manual § 3.10](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf): read from the font's real character table |
| `\ifhbox`, `\ifvbox`, `\ifvoid` | [approximated][builtins-2869] | Exact for a known box state (void, `\hbox`, `\vbox`). Undecided once the register is Unknown |
| `\ifhmode`, `\ifinner`, `\ifmmode`, `\ifvmode` | [approximated][builtins-2865] | Decided from the mode satex tracks through the run. Open groups the run couldn't follow leave it undecided |
| `\ifx` | [approximated][builtins-2843] | Exact for known meanings ([tex.web § 507](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9840)'s `original` handles a redefined primitive). Member-by-member across a set of possible meanings otherwise, decided only when they agree |
| `\ignorespaces` | [exact][builtins-2807] | [tex.web § 1045](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20377) |
| `\indent`, `\lower`, `\moveleft`, `\moveright`, `\noindent`, `\par`, `\raise` | [exact][builtins-3110] | [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web)'s own mode-transition rules |
| `\input` | [exact][builtins-2797] | [tex.web § 537](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L10365) (`\input`) |
| `\insert`, `\vadjust` | [approximated][builtins-3124] | Opens the insert's own list. Not told apart from the vertical list around it |
| `\jobname` | [exact][builtins-2830] | Run's real main file name |
| `\kern`, `\mkern` | [approximated][builtins-3189] | `\kern` is exact. `\mkern` in math units of the formula's style ([tex.web § 717](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14117)). Unknown where the formula is not followed |
| `\lastbox` | [approximated][builtins-3172] | Real box machinery for the one box of a vertical list. A box taken from a horizontal list widens |
| `\lastkern`, `\lastpenalty`, `\lastskip` | [approximated][builtins-2886] | Reads the tail of the list satex tracks. Unknown once the tail itself is |
| `\lastnodetype` | [approximated][builtins-2888] | Reads the tail of the list: a character, a ligature, glue, a kern or a penalty, and -1 for the empty main list (etex.ch). Unknown otherwise |
| `\left`, `\middle`, `\right` | [approximated][builtins-3135] | Math left group is kept ([tex.web § 1191](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22367)). The size of the list it delimits widens |
| `\lowercase`, `\uppercase` | [exact][builtins-2789] | [tex.web § 1288](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23608). Widens a code an unknown token was assigned |
| `\mathbin`, `\mathclose`, `\mathinner`, `\mathop`, `\mathopen`, `\mathord`, `\mathpunct`, `\mathrel` | [approximated][builtins-2974] | Sets the class of the next atom, whose size and spacing are followed. An operator whose nucleus is a list widens ([tex.web § 749](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14663) centres a one-character list) |
| `\mathchoice` | [exact][builtins-3130] | [tex.web § 1172](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22146): opens all four styles in sequence |
| `\mskip` | [approximated][builtins-3197] | `\mskip` in math units of the formula's style ([tex.web §§ 716](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14093), [732](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14391)). Unknown where the formula is not followed |
| `\noalign` | [approximated][builtins-3127] | Cells set by their templates ([tex.web §§ 777](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15367)–[791](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15592)), `\valign` size unknown |
| `\noexpand` | [exact][builtins-2734] | [tex.web §§ 367](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7681), [358](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7503) |
| `\nonscript` | [approximated][builtins-3006] | Glue of no size in math ([tex.web § 1171](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22139)). Script styles, which cancel the next glue, widen |
| `\nullfont` | [exact][builtins-2794] | [tex.web § 1217](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22811): selecting a font is a local assignment |
| `\pagediscards`, `\splitdiscards` | [approximated][builtins-3159] | etex.ch: the items the page builder or `\vsplit` discarded while `\savingvdiscards` was positive. Unknown where those are not known |
| `\parshapedimen`, `\parshapeindent`, `\parshapelength` | [exact][builtins-2916] | Read from the stored `\parshape` |
| `\penalty` | [exact][builtins-3188] | Penalty is appended as scanned |
| `\readline` | [approximated][builtins-3032] | [eTeX manual § 3.2](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf), including the terminal-fatal case. A stream number satex cannot pin down gives an unknown line and does not end the job |
| `\relax` | [exact][builtins-2806] | [tex.web § 1211](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22720) |
| `\scantokens` | [exact][builtins-2745] | [eTeX manual § 3.9](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf). A capacity overflow (`MAX_IN_OPEN`) is diagnosed, not assumed away |
| `\scriptfont`, `\scriptscriptfont`, `\textfont` | [approximated][builtins-3028] | Stored and consumed by satex's own font and math-code tables. An operand satex cannot pin down leaves the entry, or the font the name means, unknown |
| `\setbox` | [exact][builtins-3023] | Forwarded to the real box-scanning path |
| `\setlanguage` | [exact][builtins-3010] | Whatsit in horizontal mode, an illegal case elsewhere ([tex.web § 1377](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L24970)) |
| `\shipout` | [exact][builtins-3122] | Removes the box from the list, [tex.web § 1073](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20853)'s own effect on it |
| `\show` | [exact][builtins-3016] | `\show` |
| `\showgroups`, `\showifs`, `\showlists` | [exact][builtins-3017] | No operand. What it shows goes to the log alone ([tex.web § 1293](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23663)) |
| `\showthe` | [exact][builtins-3022] | `\showthe` |
| `\special` | [approximated][builtins-2815] | Manual's keywords are scanned exactly. No PDF is built, so the payload is recorded as an occurrence, not replayed |
| `\unexpanded` | [exact][builtins-2743] | [eTeX manual § 3.4](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf) |
| `\unhbox`, `\unhcopy`, `\unvbox`, `\unvcopy` | [approximated][builtins-3149] | Void register adds nothing. A real one becomes Unknown, since its content is not tracked once boxed |
| `\unkern`, `\unpenalty`, `\unskip` | [exact][builtins-3187] | `\unskip`, `\unkern` and `\unpenalty` remove the real tail item |
| `\unless` | [approximated][builtins-2751] | etex.ch. Exact before a conditional. Before a name of unknown meaning the conditional it may open is left undecided |
| `\vrule` | [approximated][builtins-3112] | Real rule item in a horizontal list, but a `\vrule` met in a vertical list starts a paragraph and widens the enclosing box's dimensions rather than answering them exactly |
| `\vsplit` | [approximated][builtins-3176] | [tex.web §§ 970](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L18896)–[979](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19081) on a recorded list, and a void register stays void. A list not recorded splits into parts of unknown size |
| `\write` | [approximated][builtins-2801] | `\immediate\write` is exact. A deferred `\write`'s text is recorded unexpanded, since satex never reaches shipout to expand it |

## pdfTeX extensions ✓

**All modeled**: 162 primitives, 81 of them exactly. Source: the [pdfTeX manual, "Primitives"](https://ctan.org/pkg/pdftex).

| primitives | fidelity | how |
| --- | --- | --- |
| `\efcode`, `\knaccode`, `\knbccode`, `\knbscode`, `\lpcode`, `\rpcode`, `\shbscode`, `\stbscode`, `\tagcode` | [approximated][builtins-2790] | Reads the stored font table. A read past the last-loaded font's dimensions is discarded, matching [tex.web § 580](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L11284)'s own recovery. An entry satex cannot pin down widens every one it may name |
| `\expanded` | [exact][builtins-2747] | Interface3, "Selecting tokens", and [pdfTeX manual, "\expanded"](https://ctan.org/pkg/pdftex) |
| `\ifincsname`, `\ifpdfabsdim`, `\ifpdfabsnum`, `\ifpdfprimitive` | [exact][builtins-2874] | Computed from state satex already tracks (`eval_extra_condition`) |
| `\ignoreprimitiveerror`, `\partokencontext`, `\pdfadjustinterwordglue`, `\pdfadjustspacing`, `\pdfappendkern`, `\pdfcompresslevel`, `\pdfdecimaldigits`, `\pdfdestmargin`, `\pdfdraftmode`, `\pdfeachlinedepth`, `\pdfeachlineheight`, `\pdffirstlineheight`, `\pdfforcepagebox`, `\pdfgamma`, `\pdfgentounicode`, `\pdfhorigin`, `\pdfignoreddimen`, `\pdfimageapplygamma`, `\pdfimagegamma`, `\pdfimagehicolor`, `\pdfimageresolution`, `\pdfinclusioncopyfonts`, `\pdfinclusionerrorlevel`, `\pdfinfoomitdate`, `\pdflastlinedepth`, `\pdflinkmargin`, `\pdfmajorversion`, `\pdfminorversion`, `\pdfmovechars`, `\pdfobjcompresslevel`, `\pdfomitcharset`, `\pdfomitinfodict`, `\pdfomitprocset`, `\pdfoptionalwaysusepdfpagebox`, `\pdfoptionpdfinclusionerrorlevel`, `\pdfoptionpdfminorversion`, `\pdfoutput`, `\pdfpagebox`, `\pdfpageheight`, `\pdfpagewidth`, `\pdfpkresolution`, `\pdfprependkern`, `\pdfprotrudechars`, `\pdfptexuseunderscore`, `\pdfpxdimen`, `\pdfsuppressptexinfo`, `\pdfsuppresswarningdupdest`, `\pdfsuppresswarningdupmap`, `\pdfsuppresswarningpagegroup`, `\pdfthreadmargin`, `\pdftracingfonts`, `\pdfuniqueresname`, `\pdfvorigin`, `\showstream`, `\synctex` | [exact][builtins-2775] | Stored parameter table |
| `\leftmarginkern`, `\pdfcreationdate`, `\pdfinsertht`, `\pdflastmatch`, `\pdfmatch`, `\pdfnormaldeviate`, `\pdfpageref`, `\pdftexbanner`, `\pdfuniformdeviate`, `\pdfxformname`, `\pdfximagebbox`, `\rightmarginkern` | [approximated][builtins-3098] | Scanned, answer unknown |
| `\letterspacefont`, `\pdfcopyfont` | [approximated][builtins-3028] | Stored and consumed by satex's own font and math-code tables. An operand satex cannot pin down leaves the entry, or the font the name means, unknown |
| `\partokenname` | [exact][builtins-3016] | `\show` |
| `\pdfannot`, `\pdfcatalog`, `\pdfdest`, `\pdffontattr`, `\pdfglyphtounicode`, `\pdfincludechars`, `\pdfinfo`, `\pdfmapfile`, `\pdfmapline`, `\pdfnames`, `\pdfoutline`, `\pdfrefobj`, `\pdfrefxform`, `\pdfrefximage`, `\pdfsetmatrix`, `\pdfsetrandomseed`, `\pdfsnapy`, `\pdfsnapycomp`, `\pdfspacefont`, `\pdfstartlink`, `\pdfstartthread`, `\pdfthread`, `\pdftrailer`, `\pdftrailerid` | [approximated][builtins-3044] | Scanned, not built |
| `\pdfcolorstack` | [approximated][builtins-3037] | Operation and stack id are tracked. The color text itself is a recorded occurrence, not replayed |
| `\pdfcolorstackinit` | [approximated][builtins-3088] | `\pdfcolorstackinit` hands out the next color stack number, widened rather than counted exactly. The color text is a recorded occurrence, not replayed |
| `\pdfelapsedtime`, `\pdfrandomseed` | [approximated][builtins-2919] | Genuinely unknowable without the real engine's clock or RNG. Widens to Unknown |
| `\pdfendlink`, `\pdfendthread`, `\pdfrestore`, `\pdfsave`, `\pdfsavepos`, `\pdfsnaprefpoint` | [exact][builtins-3005] | No operand, a whatsit on the current list |
| `\pdfescapehex`, `\pdfescapename`, `\pdfescapestring`, `\pdfstrcmp`, `\pdfunescapehex` | [exact][builtins-3063] | Manual's own algorithm, run for real |
| `\pdffakespace`, `\pdfinterwordspaceoff`, `\pdfinterwordspaceon`, `\pdfresettimer`, `\pdfrunninglinkoff`, `\pdfrunninglinkon` | [approximated][builtins-2970] | No operand. The size of what `\span` or `\overline`/`\underline` builds is widened, not computed |
| `\pdffiledump`, `\pdfmdfivesum` | [exact][builtins-3065] | Reads the real file |
| `\pdffilemoddate` | [approximated][builtins-3071] | Form of a date, its digits unknown: satex does not read file modification times |
| `\pdffilesize` | [approximated][builtins-3066] | Project file's size: only whether it is empty, so an edit leaves what was read before standing |
| `\pdffontexpand` | [approximated][builtins-2993] | Its limits are read. Stretching glyphs on a line is not followed |
| `\pdffontname`, `\pdffontobjnum` | [approximated][builtins-3087] | Widens to Unknown. No PDF font object is built |
| `\pdffontsize` | [exact][builtins-3074] | Font's real design size |
| `\pdflastannot`, `\pdflastlink`, `\pdflastobj`, `\pdflastxform`, `\pdflastximage`, `\pdflastximagecolordepth`, `\pdflastximagepages`, `\pdflastxpos`, `\pdflastypos`, `\pdfretval` | [approximated][builtins-2921] | Assumed 0 (`analysis.assume_positions`, `position-assumed`), else Unknown: the page builder places marks |
| `\pdfliteral`, `\pdfobj`, `\pdfpageresources` | [approximated][builtins-2815] | Manual's keywords are scanned exactly. No PDF is built, so the payload is recorded as an occurrence, not replayed |
| `\pdfnobuiltintounicode`, `\pdfnoligatures` | [approximated][builtins-2989] | Font is read. Without its ligatures (`\ignoreligaturesinfont`, `\pdfnoligatures`) its text has no known size |
| `\pdfpageattr`, `\pdfpagesattr`, `\pdfpkmode` | [approximated][builtins-2777] | Stored parameter table, but setting any `\every…` list widens the dimensions of boxes that were already packed before it was read |
| `\pdfprimitive` | [exact][builtins-3093] | Re-injects the frozen meaning for normal expansion to re-process, as `\pdfprimitive` does |
| `\pdfshellescape` | [exact][builtins-2917] | Configuration's own setting |
| `\pdftexrevision` | [exact][builtins-3060] | Real constant or stored name |
| `\pdftexversion` | [exact][builtins-2897] | Read from state satex already tracks |
| `\pdfxform` | [approximated][builtins-3000] | Takes the box. Its size is kept in LuaTeX, its object number is unknown |
| `\pdfximage` | [exact][builtins-3036] | File name reaches `observe::image` |
| `\quitvmode` | [exact][builtins-3110] | [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web)'s own mode-transition rules |

## XeTeX extensions ✓

**All modeled**: 94 primitives, 24 of them exactly. Source: the [XeTeX reference](https://tug.org/xetex/).

| primitives | fidelity | how |
| --- | --- | --- |
| `\Uchar`, `\Ucharcat` | [exact][builtins-3073] | [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web), eTeX and XeTeX's character and category-code construction rules |
| `\Udelcode`, `\Udelcodenum`, `\Umathcode`, `\Umathcodenum`, `\XeTeXcharclass`, `\XeTeXdelcode`, `\XeTeXdelcodenum`, `\XeTeXinterchartoks`, `\XeTeXmathcode`, `\XeTeXmathcodenum` | [approximated][builtins-2959] | Table satex stores and reads back exactly for a known entry. One it cannot pin down widens every entry the write may have reached |
| `\Udelimiter`, `\Umathaccent`, `\Umathchar`, `\Umathcharnum`, `\Uradical`, `\XeTeXdefaultencoding`, `\XeTeXdelimiter`, `\XeTeXinputencoding`, `\XeTeXlinebreaklocale`, `\XeTeXmathaccent`, `\XeTeXmathchar`, `\XeTeXmathcharnum`, `\XeTeXpdffile`, `\XeTeXpicfile`, `\XeTeXradical`, `\setrandomseed` | [approximated][builtins-3044] | Scanned, not built |
| `\Umathchardef`, `\Umathcharnumdef`, `\XeTeXmathchardef`, `\XeTeXmathcharnumdef` | [approximated][builtins-3028] | Stored and consumed by satex's own font and math-code tables. An operand satex cannot pin down leaves the entry, or the font the name means, unknown |
| `\XeTeXOTcountfeatures`, `\XeTeXOTcountlanguages`, `\XeTeXOTcountscripts`, `\XeTeXOTfeaturetag`, `\XeTeXOTlanguagetag`, `\XeTeXOTscripttag`, `\XeTeXcharglyph`, `\XeTeXcountfeatures`, `\XeTeXcountglyphs`, `\XeTeXcountselectors`, `\XeTeXcountvariations`, `\XeTeXfeaturecode`, `\XeTeXfindfeaturebyname`, `\XeTeXfindselectorbyname`, `\XeTeXfindvariationbyname`, `\XeTeXfirstfontchar`, `\XeTeXfonttype`, `\XeTeXglyphbounds`, `\XeTeXglyphindex`, `\XeTeXisdefaultselector`, `\XeTeXisexclusivefeature`, `\XeTeXlastfontchar`, `\XeTeXselectorcode`, `\XeTeXvariation`, `\XeTeXvariationdefault`, `\XeTeXvariationmax`, `\XeTeXvariationmin` | [approximated][builtins-2933] | Font's real tables |
| `\XeTeXdashbreakstate`, `\XeTeXgenerateactualtext`, `\XeTeXhyphenatablelength`, `\XeTeXinputnormalization`, `\XeTeXinterchartokenstate`, `\XeTeXinterwordspaceshaping`, `\XeTeXlinebreakpenalty`, `\XeTeXlinebreakskip`, `\XeTeXprotrudechars`, `\XeTeXtracingfonts`, `\XeTeXupwardsmode`, `\XeTeXuseglyphmetrics`, `\suppressfontnotfounderror` | [exact][builtins-2775] | Stored parameter table |
| `\XeTeXfeaturename`, `\XeTeXglyphname`, `\XeTeXselectorname`, `\XeTeXvariationname` | [approximated][builtins-3096] | Exact from a loaded font's real tables. Unknown once they aren't resolved |
| `\XeTeXglyph` | [exact][builtins-3147] | Real item, appended to the list satex tracks |
| `\XeTeXpdfpagecount` | [approximated][builtins-2931] | Widens to Unknown. The file's page count needs parsing a PDF satex does not read |
| `\XeTeXrevision` | [exact][builtins-3060] | Real constant or stored name |
| `\XeTeXversion` | [exact][builtins-2925] | Constant |
| `\creationdate`, `\normaldeviate`, `\uniformdeviate` | [approximated][builtins-3098] | Scanned, answer unknown |
| `\elapsedtime`, `\randomseed` | [approximated][builtins-2919] | Genuinely unknowable without the real engine's clock or RNG. Widens to Unknown |
| `\filedump`, `\mdfivesum` | [exact][builtins-3065] | Reads the real file |
| `\filemoddate` | [approximated][builtins-3071] | Form of a date, its digits unknown: satex does not read file modification times |
| `\filesize` | [approximated][builtins-3066] | Project file's size: only whether it is empty, so an edit leaves what was read before standing |
| `\ifprimitive` | [exact][builtins-2874] | Computed from state satex already tracks (`eval_extra_condition`) |
| `\primitive` | [exact][builtins-3093] | Re-injects the frozen meaning for normal expansion to re-process, as `\pdfprimitive` does |
| `\resettimer` | [approximated][builtins-2970] | No operand. The size of what `\span` or `\overline`/`\underline` builds is widened, not computed |
| `\shellescape` | [exact][builtins-2917] | Configuration's own setting |
| `\strcmp` | [exact][builtins-3063] | Manual's own algorithm, run for real |

## LuaTeX extensions ✓

**All modeled**: 306 primitives, 113 of them exactly. Source: the [LuaTeX manual](https://ctan.org/pkg/luatex).

| primitives | fidelity | how |
| --- | --- | --- |
| `\Udelimiterover`, `\Udelimiterunder`, `\Uhextensible`, `\Unosubscript`, `\Unosuperscript`, `\Uoverdelimiter`, `\Uroot`, `\Uskewed`, `\Uskewedwithdelims`, `\Ustack`, `\Uunderdelimiter`, `\Uvextensible` | [approximated][builtins-2986] | Scanned as texmath.c does. The size of what it builds widens |
| `\Uleft`, `\Umiddle`, `\Uright` | [approximated][builtins-3135] | Math left group is kept ([tex.web § 1191](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22367)). The size of the list it delimits widens |
| `\Umathaxis`, `\Umathbinbinspacing`, `\Umathbinclosespacing`, `\Umathbininnerspacing`, `\Umathbinopenspacing`, `\Umathbinopspacing`, `\Umathbinordspacing`, `\Umathbinpunctspacing`, `\Umathbinrelspacing`, `\Umathclosebinspacing`, `\Umathcloseclosespacing`, `\Umathcloseinnerspacing`, `\Umathcloseopenspacing`, `\Umathcloseopspacing`, `\Umathcloseordspacing`, `\Umathclosepunctspacing`, `\Umathcloserelspacing`, `\Umathconnectoroverlapmin`, `\Umathfractiondelsize`, `\Umathfractiondenomdown`, `\Umathfractiondenomvgap`, `\Umathfractionnumup`, `\Umathfractionnumvgap`, `\Umathfractionrule`, `\Umathinnerbinspacing`, `\Umathinnerclosespacing`, `\Umathinnerinnerspacing`, `\Umathinneropenspacing`, `\Umathinneropspacing`, `\Umathinnerordspacing`, `\Umathinnerpunctspacing`, `\Umathinnerrelspacing`, `\Umathlimitabovebgap`, `\Umathlimitabovekern`, `\Umathlimitabovevgap`, `\Umathlimitbelowbgap`, `\Umathlimitbelowkern`, `\Umathlimitbelowvgap`, `\Umathnolimitsubfactor`, `\Umathnolimitsupfactor`, `\Umathopbinspacing`, `\Umathopclosespacing`, `\Umathopenbinspacing`, `\Umathopenclosespacing`, `\Umathopeninnerspacing`, `\Umathopenopenspacing`, `\Umathopenopspacing`, `\Umathopenordspacing`, `\Umathopenpunctspacing`, `\Umathopenrelspacing`, `\Umathoperatorsize`, `\Umathopinnerspacing`, `\Umathopopenspacing`, `\Umathopopspacing`, `\Umathopordspacing`, `\Umathoppunctspacing`, `\Umathoprelspacing`, `\Umathordbinspacing`, `\Umathordclosespacing`, `\Umathordinnerspacing`, `\Umathordopenspacing`, `\Umathordopspacing`, `\Umathordordspacing`, `\Umathordpunctspacing`, `\Umathordrelspacing`, `\Umathoverbarkern`, `\Umathoverbarrule`, `\Umathoverbarvgap`, `\Umathoverdelimiterbgap`, `\Umathoverdelimitervgap`, `\Umathpunctbinspacing`, `\Umathpunctclosespacing`, `\Umathpunctinnerspacing`, `\Umathpunctopenspacing`, `\Umathpunctopspacing`, `\Umathpunctordspacing`, `\Umathpunctpunctspacing`, `\Umathpunctrelspacing`, `\Umathquad`, `\Umathradicaldegreeafter`, `\Umathradicaldegreebefore`, `\Umathradicaldegreeraise`, `\Umathradicalkern`, `\Umathradicalrule`, `\Umathradicalvgap`, `\Umathrelbinspacing`, `\Umathrelclosespacing`, `\Umathrelinnerspacing`, `\Umathrelopenspacing`, `\Umathrelopspacing`, `\Umathrelordspacing`, `\Umathrelpunctspacing`, `\Umathrelrelspacing`, `\Umathskewedfractionhgap`, `\Umathskewedfractionvgap`, `\Umathspaceafterscript`, `\Umathstackdenomdown`, `\Umathstacknumup`, `\Umathstackvgap`, `\Umathsubshiftdown`, `\Umathsubshiftdrop`, `\Umathsubsupshiftdown`, `\Umathsubsupvgap`, `\Umathsubtopmax`, `\Umathsupbottommin`, `\Umathsupshiftdrop`, `\Umathsupshiftup`, `\Umathsupsubbottommax`, `\Umathunderbarkern`, `\Umathunderbarrule`, `\Umathunderbarvgap`, `\Umathunderdelimiterbgap`, `\Umathunderdelimitervgap` | [approximated][builtins-2944] | mlist.c `fixup_math_parameters`: each style's value, taken from the math fonts as a family gets them. An unknown style or font leaves every parameter unknown |
| `\Umathcharclass`, `\Umathcharfam`, `\Umathcharslot` | [exact][builtins-3086] | Read from the character's math code |
| `\Ustartdisplaymath`, `\Ustartmath`, `\Ustopdisplaymath`, `\Ustopmath` | [exact][builtins-2982] | Opens and closes a formula as `$` and `$$` do |
| `\Usubscript`, `\Usuperscript` | [exact][builtins-2981] | Read as `^` or `_` |
| `\adjustspacing`, `\automatichyphenmode`, `\automatichyphenpenalty`, `\breakafterdirmode`, `\compoundhyphenmode`, `\discretionaryligaturemode`, `\draftmode`, `\exceptionpenalty`, `\exhyphenchar`, `\explicithyphenpenalty`, `\firstvalidlanguage`, `\fixupboxesmode`, `\glyphdimensionsmode`, `\hyphenationbounds`, `\hyphenpenaltymode`, `\localbrokenpenalty`, `\localinterlinepenalty`, `\luacopyinputnodes`, `\mathdefaultsmode`, `\mathdelimitersmode`, `\mathdisplayskipmode`, `\mathemptydisplaymode`, `\matheqdirmode`, `\matheqnogapstep`, `\mathflattenmode`, `\mathitalicsmode`, `\mathnolimitsmode`, `\mathpenaltiesmode`, `\mathrulesfam`, `\mathrulesmode`, `\mathrulethicknessmode`, `\mathscriptboxmode`, `\mathscriptcharmode`, `\mathscriptsmode`, `\mathsurroundmode`, `\mathsurroundskip`, `\nokerns`, `\noligs`, `\nospaces`, `\outputbox`, `\outputmode`, `\pagebottomoffset`, `\pageheight`, `\pageleftoffset`, `\pagerightoffset`, `\pagetopoffset`, `\pagewidth`, `\postexhyphenchar`, `\posthyphenchar`, `\prebinoppenalty`, `\predisplaygapfactor`, `\preexhyphenchar`, `\prehyphenchar`, `\prerelpenalty`, `\protrudechars`, `\pxdimen`, `\shapemode`, `\suppressifcsnameerror`, `\suppresslongerror`, `\suppressmathparerror`, `\suppressoutererror`, `\suppressprimitiveerror`, `\tracingfonts`, `\variablefam` | [exact][builtins-2775] | Stored parameter table |
| `\alignmark` | [exact][builtins-2823] | `#`: in a template or a definition the parameter, elsewhere dropped |
| `\aligntab` | [exact][builtins-2822] | `&`: ends the cell, or begins one between rows ([tex.web § 785](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15499)) |
| `\attribute`, `\attributedef` | [approximated][builtins-2761] | Exact for a known register index. An unknown index joins the value into every register it could name (`weaken_registers`) |
| `\automaticdiscretionary` | [approximated][builtins-3156] | `\exhyphenchar`, then as `\-` |
| `\begincsname`, `\lastnamedcs` | [exact][builtins-2742] | [LuaTeX manual, "Macros"](https://ctan.org/pkg/luatex) |
| `\bodydir`, `\bodydirection`, `\linedir`, `\linedirection`, `\mathdir`, `\mathdirection`, `\pagedir`, `\pagedirection`, `\pardir`, `\pardirection`, `\textdir`, `\textdirection` | [approximated][builtins-2948] | directions.c `scan_direction`: stored and read back exactly. A vertical direction turns boxes, whose sizes are unknown from there on |
| `\boundary`, `\protrusionboundary`, `\wordboundary` | [exact][builtins-3154] | No ligature across it. In math it is nothing and its number is read on (maincontrol.c) |
| `\boxdir`, `\boxdirection` | [approximated][builtins-2955] | Exact for a void box, one given its direction in the register, and while only `TLT` was used. Unknown otherwise |
| `\catcodetable`, `\initcatcodetable`, `\luaescapestring`, `\savecatcodetable` | [exact][builtins-3219] | Real string escape or catcode-table operation |
| `\clearmarks` | [approximated][builtins-2988] | Every class loses its order, and may be empty or hold an earlier text |
| `\copyfont`, `\setfontid` | [approximated][builtins-3028] | Stored and consumed by satex's own font and math-code tables. An operand satex cannot pin down leaves the entry, or the font the name means, unknown |
| `\crampeddisplaystyle`, `\crampedscriptscriptstyle`, `\crampedscriptstyle`, `\crampedtextstyle` | [approximated][builtins-3131] | [tex.web § 1171](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22139): the style of the atoms after it in inline math. Scripts in display style widen |
| `\csstring` | [approximated][builtins-2831] | Exact for a known operand. Widens when the token's meaning or a register's digits are unresolved |
| `\deferred` | [exact][builtins-2994] | Undoes `\immediate`. Without it extensions wait for `\shipout` too |
| `\directlua`, `\latelua` | [approximated][builtins-3208] | Chunk runs for real where a Lua host is available. A failed or unavailable run is diagnosed and widened |
| `\dviextension`, `\endlocalcontrol` | [approximated][builtins-2970] | No operand. The size of what `\span` or `\overline`/`\underline` builds is widened, not computed |
| `\dvifeedback`, `\dvivariable` | [exact][builtins-3075] | Error that expands to nothing, as in a PDF run |
| `\eTeXVersion`, `\fontid`, `\luatexbanner`, `\luatexrevision` | [exact][builtins-3060] | Real constant or stored name |
| `\eTeXglueshrinkorder`, `\eTeXgluestretchorder` | [exact][builtins-2909] | Computed from a known glue spec |
| `\eTeXminorversion` | [exact][builtins-2897] | Read from state satex already tracks |
| `\etoksapp`, `\etokspre`, `\gtoksapp`, `\gtokspre`, `\toksapp`, `\tokspre`, `\xtoksapp`, `\xtokspre` | [approximated][builtins-3001] | Ltx `combine_the_toks`: exact for a known register and text. An unpinned register number weakens every one it may name |
| `\expandglyphsinfont` | [approximated][builtins-2993] | Its limits are read. Stretching glyphs on a line is not followed |
| `\explicitdiscretionary` | [exact][builtins-3158] | [tex.web § 1117](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21396): a discretionary that breaks before the font's `\hyphenchar` |
| `\formatname` | [approximated][builtins-3081] | Name TeX Live gives the format of the kernel the run starts from |
| `\gleaders` | [approximated][builtins-3118] | Box or rule is scanned exactly. [tex.web § 1078](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20920)'s repeated copies are not laid out, since satex tracks natural size, not a page |
| `\glet` | [exact][builtins-2731] | [tex.web § 1221](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22838), including the two-token `\futurelet` lookahead |
| `\hjcode`, `\hyphenationmin` | [approximated][builtins-2953] | Stored by language and read back exactly. Where words then break is unknown |
| `\hpack`, `\tpack`, `\vpack` | [exact][builtins-3171] | Real box machinery |
| `\ifabsdim`, `\ifabsnum` | [exact][builtins-2874] | Computed from state satex already tracks (`eval_extra_condition`) |
| `\ifcondition` | [exact][builtins-2876] | Nothing where it is read, a conditional where one is skipped (conditional.c) |
| `\ignoreligaturesinfont` | [approximated][builtins-2989] | Font is read. Without its ligatures (`\ignoreligaturesinfont`, `\pdfnoligatures`) its text has no known size |
| `\immediateassigned`, `\immediateassignment` | [approximated][builtins-3076] | Assignments run where they expand (textoken.c). A `\setbox` runs too, where LuaTeX refuses it |
| `\insertht` | [approximated][builtins-3098] | Scanned, answer unknown |
| `\lastsavedboxresourceindex`, `\lastsavedimageresourceindex`, `\lastsavedimageresourcepages` | [exact][builtins-2928] | Images and boxes saved in this run, counted together. The pages of a PDF are not |
| `\lastxpos`, `\lastypos` | [approximated][builtins-2921] | Assumed 0 (`analysis.assume_positions`, `position-assumed`), else Unknown: the page builder places marks |
| `\lateluafunction` | [exact][builtins-3216] | Whatsit. What the function does at shipout reaches no later input |
| `\leftghost`, `\rightghost` | [approximated][builtins-3157] | Its token is read. What it kerns with widens |
| `\letcharcode` | [approximated][builtins-2987] | `\let` of the active character. An unknown number is a gap |
| `\localleftbox`, `\localrightbox` | [approximated][builtins-3129] | Box is run. The paragraphs whose lines get it have no known height |
| `\luabytecode`, `\luabytecodecall`, `\luafunction`, `\luafunctioncall` | [approximated][builtins-3212] | Function runs for real where a Lua host is available. A failed or unavailable run is diagnosed and widened |
| `\luadef` | [exact][builtins-3217] | Names a Lua function, expandable unless `\protected` |
| `\luatexversion` | [exact][builtins-2926] | Probed from the real `luatex --version` for this run, 124 without one |
| `\mathoption` | [exact][builtins-2999] | Ends the run, as LuaTeX does |
| `\mathstyle` | [approximated][builtins-3082] | Style of the formula satex follows. Digits of unknown value where it is not followed |
| `\nohrule` | [exact][builtins-3147] | Real item, appended to the list satex tracks |
| `\novrule` | [approximated][builtins-3112] | Real rule item in a horizontal list, but a `\vrule` met in a vertical list starts a paragraph and widens the enclosing box's dimensions rather than answering them exactly |
| `\pdfextension`, `\pdfvariable` | [approximated][builtins-2815] | Manual's keywords are scanned exactly. No PDF is built, so the payload is recorded as an occurrence, not replayed |
| `\pdffeedback` | [approximated][builtins-3080] | pdfTeX's query of that name, or a number in the object table |
| `\saveboxresource` | [approximated][builtins-3000] | Takes the box. Its size is kept in LuaTeX, its object number is unknown |
| `\saveimageresource` | [exact][builtins-3036] | File name reaches `observe::image` |
| `\savepos` | [exact][builtins-3005] | No operand, a whatsit on the current list |
| `\scantextokens` | [exact][builtins-2745] | [eTeX manual § 3.9](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf). A capacity overflow (`MAX_IN_OPEN`) is diagnosed, not assumed away |
| `\useboxresource`, `\useimageresource` | [approximated][builtins-2995] | Rule of the saved box's or image's size, scaled to the lengths given within a scaled point |

**All 954 primitives are modeled.**

[builtins-2729]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2729
[builtins-2731]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2731
[builtins-2732]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2732
[builtins-2733]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2733
[builtins-2734]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2734
[builtins-2738]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2738
[builtins-2742]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2742
[builtins-2743]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2743
[builtins-2745]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2745
[builtins-2747]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2747
[builtins-2749]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2749
[builtins-2751]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2751
[builtins-2756]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2756
[builtins-2761]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2761
[builtins-2765]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2765
[builtins-2766]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2766
[builtins-2770]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2770
[builtins-2775]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2775
[builtins-2777]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2777
[builtins-2781]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2781
[builtins-2785]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2785
[builtins-2789]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2789
[builtins-2790]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2790
[builtins-2794]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2794
[builtins-2797]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2797
[builtins-2798]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2798
[builtins-2799]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2799
[builtins-2800]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2800
[builtins-2801]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2801
[builtins-2805]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2805
[builtins-2806]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2806
[builtins-2807]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2807
[builtins-2811]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2811
[builtins-2815]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2815
[builtins-2822]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2822
[builtins-2823]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2823
[builtins-2830]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2830
[builtins-2831]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2831
[builtins-2842]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2842
[builtins-2843]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2843
[builtins-2848]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2848
[builtins-2850]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2850
[builtins-2852]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2852
[builtins-2855]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2855
[builtins-2858]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2858
[builtins-2860]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2860
[builtins-2865]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2865
[builtins-2869]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2869
[builtins-2874]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2874
[builtins-2876]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2876
[builtins-2877]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2877
[builtins-2886]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2886
[builtins-2888]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2888
[builtins-2892]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2892
[builtins-2897]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2897
[builtins-2900]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2900
[builtins-2909]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2909
[builtins-2911]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2911
[builtins-2912]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2912
[builtins-2916]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2916
[builtins-2917]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2917
[builtins-2919]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2919
[builtins-2921]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2921
[builtins-2925]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2925
[builtins-2926]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2926
[builtins-2928]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2928
[builtins-2931]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2931
[builtins-2933]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2933
[builtins-2942]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2942
[builtins-2944]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2944
[builtins-2948]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2948
[builtins-2953]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2953
[builtins-2955]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2955
[builtins-2959]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2959
[builtins-2970]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2970
[builtins-2974]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2974
[builtins-2979]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2979
[builtins-2981]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2981
[builtins-2982]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2982
[builtins-2986]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2986
[builtins-2987]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2987
[builtins-2988]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2988
[builtins-2989]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2989
[builtins-2993]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2993
[builtins-2994]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2994
[builtins-2995]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2995
[builtins-2999]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2999
[builtins-3000]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3000
[builtins-3001]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3001
[builtins-3005]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3005
[builtins-3006]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3006
[builtins-3010]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3010
[builtins-3011]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3011
[builtins-3015]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3015
[builtins-3016]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3016
[builtins-3017]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3017
[builtins-3018]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3018
[builtins-3022]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3022
[builtins-3023]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3023
[builtins-3024]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3024
[builtins-3028]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3028
[builtins-3032]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3032
[builtins-3036]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3036
[builtins-3037]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3037
[builtins-3044]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3044
[builtins-3060]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3060
[builtins-3063]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3063
[builtins-3065]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3065
[builtins-3066]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3066
[builtins-3071]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3071
[builtins-3073]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3073
[builtins-3074]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3074
[builtins-3075]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3075
[builtins-3076]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3076
[builtins-3080]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3080
[builtins-3081]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3081
[builtins-3082]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3082
[builtins-3086]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3086
[builtins-3087]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3087
[builtins-3088]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3088
[builtins-3093]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3093
[builtins-3096]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3096
[builtins-3098]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3098
[builtins-3107]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3107
[builtins-3110]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3110
[builtins-3112]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3112
[builtins-3118]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3118
[builtins-3122]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3122
[builtins-3124]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3124
[builtins-3127]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3127
[builtins-3129]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3129
[builtins-3130]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3130
[builtins-3131]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3131
[builtins-3135]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3135
[builtins-3147]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3147
[builtins-3149]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3149
[builtins-3154]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3154
[builtins-3156]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3156
[builtins-3157]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3157
[builtins-3158]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3158
[builtins-3159]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3159
[builtins-3163]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3163
[builtins-3171]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3171
[builtins-3172]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3172
[builtins-3176]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3176
[builtins-3187]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3187
[builtins-3188]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3188
[builtins-3189]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3189
[builtins-3197]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3197
[builtins-3208]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3208
[builtins-3212]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3212
[builtins-3216]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3216
[builtins-3217]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3217
[builtins-3219]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3219
