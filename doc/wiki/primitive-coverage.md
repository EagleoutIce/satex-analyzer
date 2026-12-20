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

**All modeled**: 392 primitives, 225 of them exactly. Source: [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web) parts 24-49. eTeX is in every engine but Knuth's `tex` (`Engine::has_etex`), so its primitives are listed with TeX82's, not apart.

| primitives | fidelity | how |
| --- | --- | --- |
| `\ ` (control space), `\beginL`, `\beginR`, `\char`, `\discretionary`, `\endL`, `\endR`, `\hfil`, `\hfill`, `\hfilneg`, `\hrule`, `\hskip`, `\hss`, `\noboundary`, `\vfil`, `\vfill`, `\vfilneg`, `\vskip`, `\vss` | [exact][builtins-3221] | Real item, appended to the list satex tracks |
| `\-`, `\pagediscards`, `\splitdiscards` | [approximated][builtins-3233] | Widens to Unknown. A rarely-taken [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web) path this pass does not distinguish further |
| `\/`, `\cr`, `\crcr`, `\omit`, `\overline`, `\showgroups`, `\showifs`, `\showlists`, `\span`, `\underline` | [approximated][builtins-3049] | No operand. The size of what `\span`, a fraction or `\overline`/`\underline` builds is widened, not computed |
| `\TeXXeTstate`, `\abovedisplayshortskip`, `\abovedisplayskip`, `\adjdemerits`, `\baselineskip`, `\belowdisplayshortskip`, `\belowdisplayskip`, `\binoppenalty`, `\boxmaxdepth`, `\brokenpenalty`, `\clubpenalty`, `\day`, `\deadcycles`, `\defaulthyphenchar`, `\defaultskewchar`, `\delimiterfactor`, `\delimitershortfall`, `\displayindent`, `\displaywidowpenalty`, `\displaywidth`, `\doublehyphendemerits`, `\emergencystretch`, `\endlinechar`, `\errorcontextlines`, `\escapechar`, `\exhyphenpenalty`, `\fam`, `\finalhyphendemerits`, `\floatingpenalty`, `\globaldefs`, `\hangafter`, `\hangindent`, `\hbadness`, `\hfuzz`, `\hoffset`, `\holdinginserts`, `\hsize`, `\hyphenpenalty`, `\insertpenalties`, `\interactionmode`, `\interlinepenalty`, `\language`, `\lastlinefit`, `\lefthyphenmin`, `\leftskip`, `\linepenalty`, `\lineskip`, `\lineskiplimit`, `\looseness`, `\mag`, `\mathsurround`, `\maxdeadcycles`, `\maxdepth`, `\medmuskip`, `\month`, `\newlinechar`, `\nulldelimiterspace`, `\outputpenalty`, `\overfullrule`, `\pagedepth`, `\pagefilllstretch`, `\pagefillstretch`, `\pagefilstretch`, `\pagegoal`, `\pageshrink`, `\pagestretch`, `\pagetotal`, `\parfillskip`, `\parindent`, `\parskip`, `\pausing`, `\postdisplaypenalty`, `\predisplaydirection`, `\predisplaypenalty`, `\predisplaysize`, `\pretolerance`, `\prevdepth`, `\prevgraf`, `\relpenalty`, `\righthyphenmin`, `\rightskip`, `\savinghyphcodes`, `\savingvdiscards`, `\scriptspace`, `\showboxbreadth`, `\showboxdepth`, `\spacefactor`, `\spaceskip`, `\splitmaxdepth`, `\splittopskip`, `\tabskip`, `\thickmuskip`, `\thinmuskip`, `\time`, `\tolerance`, `\topskip`, `\tracingassigns`, `\tracingcommands`, `\tracinggroups`, `\tracingifs`, `\tracinglostchars`, `\tracingmacros`, `\tracingnesting`, `\tracingonline`, `\tracingoutput`, `\tracingpages`, `\tracingparagraphs`, `\tracingrestores`, `\tracingscantokens`, `\tracingstacklevels`, `\tracingstats`, `\uchyph`, `\vbadness`, `\vfuzz`, `\voffset`, `\vsize`, `\widowpenalty`, `\xspaceskip`, `\year` | [exact][builtins-2854] | Stored parameter table |
| `\above`, `\abovewithdelims`, `\atop`, `\atopwithdelims`, `\over`, `\overwithdelims` | [approximated][builtins-3090] | List so far becomes the numerator and the list starts afresh ([tex.web § 1181](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22252)). The fraction's size widens |
| `\accent` | [exact][builtins-2890] | [tex.web §§ 1123](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21488)–[1125](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21526) for TFM fonts: the accent box, its shift by the x-height, the kerns and the character after the assignments. Widens where the font, either character or what follows is not known |
| `\advance`, `\divide`, `\multiply` | [approximated][builtins-2849] | Exact for known operands. Interval arithmetic and [tex.web § 222](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L4513)'s zero default otherwise |
| `\afterassignment`, `\aftergroup`, `\begingroup`, `\endgroup` | [exact][builtins-2835] | [tex.web §§ 1211](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22720), [1](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L95) (semi-simple groups, `\aftergroup`/`\afterassignment`) |
| `\badness` | [approximated][builtins-2974] | Always Unknown. Badness needs the line-breaking satex does not run |
| `\batchmode`, `\errorstopmode`, `\nonstopmode`, `\scrollmode` | [exact][builtins-3094] | Sets `\interactionmode` |
| `\botmark`, `\botmarks`, `\firstmark`, `\firstmarks`, `\splitbotmark`, `\splitbotmarks`, `\splitfirstmark`, `\splitfirstmarks`, `\topmark`, `\topmarks` | [approximated][builtins-3172] | Scanned, answer unknown |
| `\box`, `\chardef`, `\count`, `\countdef`, `\dimen`, `\dimendef`, `\mathchardef`, `\muskip`, `\muskipdef`, `\skip`, `\skipdef`, `\toks`, `\toksdef` | [approximated][builtins-2840] | Exact for a known register index. An unknown index joins the value into every register it could name (`weaken_registers`) |
| `\catcode` | [approximated][builtins-2860] | Exact for one known character and category. Through an unknown character or value (`unknown-catcode`) each character it may name keeps its category or takes one it may be given, structural ones included. The reader splits the path on such a character |
| `\cleaders`, `\leaders`, `\xleaders` | [approximated][builtins-3192] | Box or rule is scanned exactly. [tex.web § 1078](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20920)'s repeated copies are not laid out, since satex tracks natural size, not a page |
| `\closein`, `\openin`, `\read` | [approximated][builtins-2845] | [tex.web § 1351](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L24696). Exact for a known stream number. One satex cannot pin down leaves every stream's state unknown |
| `\closeout`, `\openout` | [approximated][builtins-3098] | Tracks the stream state a later `\input` of the written file reads back. A stream number satex cannot pin down widens every stream |
| `\clubpenalties`, `\displaywidowpenalties`, `\interlinepenalties`, `\parshape`, `\widowpenalties` | [approximated][builtins-3038] | Table satex stores and reads back exactly for a known entry. One it cannot pin down widens every entry the write may have reached |
| `\copy`, `\hbox`, `\vbox`, `\vcenter`, `\vtop` | [exact][builtins-3246] | Real box machinery |
| `\csname` | [approximated][builtins-2817] | Exact once the name is resolved. A bounded join of candidate meanings when it is built from unknown digits (`one_of_names`) |
| `\currentgrouplevel`, `\currentgrouptype`, `\eTeXversion`, `\inputlineno` | [exact][builtins-2976] | Read from state satex already tracks |
| `\currentifbranch`, `\currentiflevel`, `\currentiftype` | [approximated][builtins-2979] | Exact once the conditional stack has settled. Unknown while a branch is undecided |
| `\def`, `\edef`, `\gdef`, `\xdef` | [exact][builtins-2808] | [tex.web § 476](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9357). An unterminated definition is diagnosed, not read past the file's end |
| `\delcode`, `\lccode`, `\mathcode`, `\sfcode`, `\uccode` | [approximated][builtins-2864] | Exact for one known character and code. Through an unknown character or value (`unknown-char-code`) each entry it may name holds its old code or the new, read back as that set |
| `\delimiter`, `\hyphenation`, `\mark`, `\marks`, `\mathaccent`, `\mathchar`, `\patterns`, `\radical`, `\showbox`, `\showtokens` | [approximated][builtins-3118] | Scanned, not built |
| `\detokenize`, `\meaning`, `\number`, `\romannumeral`, `\string`, `\the` | [approximated][builtins-2913] | Exact for a known operand. Widens when the token's meaning or a register's digits are unresolved |
| `\dimexpr`, `\glueexpr`, `\muexpr`, `\numexpr` | [exact][builtins-2884] | [eTeX manual § 3.5](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf) |
| `\displaylimits`, `\limits`, `\nolimits` | [approximated][builtins-3058] | No operand. Where the scripts go is not followed, so the formula's size widens |
| `\displaystyle`, `\scriptscriptstyle`, `\scriptstyle`, `\textstyle` | [approximated][builtins-3205] | [tex.web § 1171](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22139): the style of the atoms after it in inline math. Scripts in display style widen |
| `\dp`, `\ht`, `\wd` | [approximated][builtins-3021] | Round-trips through the register consistently. The box behind it is never built |
| `\dump`, `\end` | [exact][builtins-2878] | [tex.web § 1054](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20477) (`end_job`) |
| `\eTeXrevision`, `\fontname` | [exact][builtins-3134] | Real constant or stored name |
| `\else`, `\fi`, `\or` | [exact][builtins-2828] | [tex.web § 510](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9892), including `insert_relax` for an else or fi met mid-test |
| `\endcsname` | [exact][builtins-2821] | [LuaTeX manual, "Macros"](https://ctan.org/pkg/luatex) |
| `\endinput` | [exact][builtins-2877] | [tex.web § 362](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7563): under an undecided conditional each path ends its own file |
| `\eqno`, `\leqno` | [approximated][builtins-3181] | Opens the equation number. The display's placement ([tex.web § 1199](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22500)) is widened |
| `\errhelp`, `\everycr`, `\everydisplay`, `\everyeof`, `\everyhbox`, `\everyjob`, `\everymath`, `\everypar`, `\everyvbox`, `\output` | [approximated][builtins-2856] | Stored parameter table, but setting any `\every…` list widens the dimensions of boxes that were already packed before it was read |
| `\errmessage`, `\message` | [exact][builtins-2879] | [tex.web § 1279](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23541) |
| `\expandafter` | [exact][builtins-2812] | [tex.web § 367](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7681) |
| `\font` | [exact][builtins-2844] | [tex.web § 1257](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23346) (`\font`) |
| `\fontchardp`, `\fontcharht`, `\fontcharic` | [approximated][builtins-2991] | Exact for a TFM font ([etex_man § 3.10](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf)). A native font's height, depth and italic correction are not read, so it widens to Unknown |
| `\fontcharwd` | [exact][builtins-2990] | TFM's or a native font's real glyph advance |
| `\fontdimen`, `\hyphenchar`, `\skewchar` | [approximated][builtins-2869] | Reads the stored font table. A read past the last-loaded font's dimensions is discarded, matching [tex.web § 580](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L11284)'s own recovery. An entry satex cannot pin down widens every one it may name |
| `\futurelet`, `\let` | [exact][builtins-2810] | [tex.web § 1221](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22838), including the two-token `\futurelet` lookahead |
| `\global`, `\immediate`, `\long`, `\outer`, `\protected` | [exact][builtins-2811] | [tex.web § 1211](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22720) |
| `\glueshrink`, `\glueshrinkorder`, `\gluestretch`, `\gluestretchorder`, `\gluetomu`, `\mutoglue` | [exact][builtins-2988] | Computed from a known glue spec |
| `\halign`, `\valign` | [approximated][builtins-3238] | Cells run in the alignment's own list, not distinguished from the preamble |
| `\if`, `\ifcat` | [approximated][builtins-2937] | Exact for known characters. Undecided when either operand is an unresolved character |
| `\ifcase` | [approximated][builtins-2940] | [tex.web § 509](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9875). Every arm is analyzed as its own path when the selector is unknown |
| `\ifcsname` | [exact][builtins-2932] | Builds the name and looks it up |
| `\ifdefined` | [approximated][builtins-2930] | Exact for a known name. Narrowed by which names could still be undefined otherwise |
| `\ifdim`, `\ifnum`, `\ifodd` | [approximated][builtins-2934] | Exact for known operands. Narrows the interval on each branch otherwise |
| `\ifeof` | [approximated][builtins-2942] | Satex resolves the real file, so end-of-file is known for a known stream number. One it cannot pin down leaves the test undecided |
| `\iffalse`, `\iftrue` | [exact][builtins-2924] | Constant |
| `\iffontchar` | [exact][builtins-2959] | [eTeX manual § 3.10](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf): read from the font's real character table |
| `\ifhbox`, `\ifvbox`, `\ifvoid` | [approximated][builtins-2951] | Exact for a known box state (void, `\hbox`, `\vbox`). Undecided once the register is Unknown |
| `\ifhmode`, `\ifinner`, `\ifmmode`, `\ifvmode` | [approximated][builtins-2947] | Decided from the mode satex tracks through the run. Open groups the run couldn't follow leave it undecided |
| `\ifx` | [approximated][builtins-2925] | Exact for known meanings ([tex.web § 507](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9840)'s `original` handles a redefined primitive). Member-by-member across a set of possible meanings otherwise, decided only when they agree |
| `\ignorespaces` | [exact][builtins-2886] | [tex.web § 1045](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20377) |
| `\indent`, `\lower`, `\moveleft`, `\moveright`, `\noindent`, `\par`, `\raise` | [exact][builtins-3184] | [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web)'s own mode-transition rules |
| `\input` | [exact][builtins-2876] | [tex.web § 537](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L10365) (`\input`) |
| `\insert`, `\vadjust` | [approximated][builtins-3198] | Opens the insert's own list. Not told apart from the vertical list around it |
| `\jobname` | [exact][builtins-2912] | Run's real main file name |
| `\kern`, `\mkern` | [approximated][builtins-3264] | `\kern` is exact. `\mkern`'s math-unit dimension always widens to Unknown, since it needs math-font setup satex does not run |
| `\lastbox` | [approximated][builtins-3247] | Real box machinery for the one box of a vertical list. A box taken from a horizontal list widens |
| `\lastkern`, `\lastpenalty`, `\lastskip` | [approximated][builtins-2968] | Reads the tail of the list satex tracks. Unknown once the tail itself is |
| `\lastnodetype` | [approximated][builtins-2970] | Reads the tail of the list: a character, a ligature, glue, a kern or a penalty, and -1 for the empty main list (etex.ch). Unknown otherwise |
| `\left`, `\middle`, `\right` | [approximated][builtins-3209] | Math left group is kept ([tex.web § 1191](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22367)). The size of the list it delimits widens |
| `\lowercase`, `\uppercase` | [exact][builtins-2868] | [tex.web § 1288](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23608). Widens a code an unknown token was assigned |
| `\mathbin`, `\mathclose`, `\mathinner`, `\mathop`, `\mathopen`, `\mathord`, `\mathpunct`, `\mathrel` | [approximated][builtins-3053] | Sets the class of the next atom, whose size and spacing are followed. An operator whose nucleus is a list widens ([tex.web § 749](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14663) centres a one-character list) |
| `\mathchoice` | [exact][builtins-3204] | [tex.web § 1172](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22146): opens all four styles in sequence |
| `\mskip` | [approximated][builtins-3272] | `\mskip` appends an item of unknown size: its glue is in math units, which need math-font setup satex does not run |
| `\noalign` | [approximated][builtins-3201] | Cells run in the alignment's own list, not distinguished from the preamble |
| `\noexpand` | [exact][builtins-2813] | [tex.web §§ 367](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7681), [358](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7503) |
| `\nonscript` | [approximated][builtins-3085] | Glue of no size in math ([tex.web § 1171](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22139)). Script styles, which cancel the next glue, widen |
| `\nullfont` | [exact][builtins-2873] | [tex.web § 1217](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22811): selecting a font is a local assignment |
| `\parshapedimen`, `\parshapeindent`, `\parshapelength` | [exact][builtins-2995] | Read from the stored `\parshape` |
| `\penalty` | [exact][builtins-3263] | Penalty is appended as scanned |
| `\readline` | [approximated][builtins-3106] | [eTeX manual § 3.2](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf), including the terminal-fatal case. A stream number satex cannot pin down gives an unknown line and does not end the job |
| `\relax` | [exact][builtins-2885] | [tex.web § 1211](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22720) |
| `\scantokens` | [exact][builtins-2824] | [eTeX manual § 3.9](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf). A capacity overflow (`MAX_IN_OPEN`) is diagnosed, not assumed away |
| `\scriptfont`, `\scriptscriptfont`, `\textfont` | [approximated][builtins-3102] | Stored and consumed by satex's own font and math-code tables. An operand satex cannot pin down leaves the entry, or the font the name means, unknown |
| `\setbox` | [exact][builtins-3097] | Forwarded to the real box-scanning path |
| `\setlanguage` | [exact][builtins-3089] | Whatsit in horizontal mode, an illegal case elsewhere ([tex.web § 1377](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L24970)) |
| `\shipout` | [exact][builtins-3196] | Removes the box from the list, [tex.web § 1073](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20853)'s own effect on it |
| `\show` | [exact][builtins-3095] | `\show` |
| `\showthe` | [exact][builtins-3096] | `\showthe` |
| `\special` | [approximated][builtins-2894] | Manual's keywords are scanned exactly. No PDF is built, so the payload is recorded as an occurrence, not replayed |
| `\unexpanded` | [exact][builtins-2822] | [eTeX manual § 3.4](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf) |
| `\unhbox`, `\unhcopy`, `\unvbox`, `\unvcopy` | [approximated][builtins-3223] | Void register adds nothing. A real one becomes Unknown, since its content is not tracked once boxed |
| `\unkern`, `\unpenalty`, `\unskip` | [exact][builtins-3262] | `\unskip`, `\unkern` and `\unpenalty` remove the real tail item |
| `\unless` | [approximated][builtins-2830] | etex.ch. Exact before a conditional. Before a name of unknown meaning the conditional it may open is left undecided |
| `\vrule` | [approximated][builtins-3186] | Real rule item in a horizontal list, but a `\vrule` met in a vertical list starts a paragraph and widens the enclosing box's dimensions rather than answering them exactly |
| `\vsplit` | [approximated][builtins-3251] | Result always widens to Unknown, even from a void register. A real split's remainder is not tracked |
| `\write` | [approximated][builtins-2880] | `\immediate\write` is exact. A deferred `\write`'s text is recorded unexpanded, since satex never reaches shipout to expand it |

## pdfTeX extensions ✓

**All modeled**: 158 primitives, 80 of them exactly. Source: the [pdfTeX manual, "Primitives"](https://ctan.org/pkg/pdftex).

| primitives | fidelity | how |
| --- | --- | --- |
| `\efcode`, `\knaccode`, `\knbccode`, `\knbscode`, `\lpcode`, `\rpcode`, `\shbscode`, `\stbscode`, `\tagcode` | [approximated][builtins-2869] | Reads the stored font table. A read past the last-loaded font's dimensions is discarded, matching [tex.web § 580](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L11284)'s own recovery. An entry satex cannot pin down widens every one it may name |
| `\expanded` | [exact][builtins-2826] | Interface3, "Selecting tokens", and [pdfTeX manual, "\expanded"](https://ctan.org/pkg/pdftex) |
| `\ifincsname`, `\ifpdfabsdim`, `\ifpdfabsnum`, `\ifpdfprimitive` | [exact][builtins-2956] | Computed from state satex already tracks (`eval_extra_condition`) |
| `\ignoreprimitiveerror`, `\partokencontext`, `\pdfadjustinterwordglue`, `\pdfadjustspacing`, `\pdfappendkern`, `\pdfcompresslevel`, `\pdfdecimaldigits`, `\pdfdestmargin`, `\pdfdraftmode`, `\pdfeachlinedepth`, `\pdfeachlineheight`, `\pdffirstlineheight`, `\pdfforcepagebox`, `\pdfgamma`, `\pdfgentounicode`, `\pdfhorigin`, `\pdfignoreddimen`, `\pdfimageapplygamma`, `\pdfimagegamma`, `\pdfimagehicolor`, `\pdfimageresolution`, `\pdfinclusioncopyfonts`, `\pdfinclusionerrorlevel`, `\pdfinfoomitdate`, `\pdflastlinedepth`, `\pdflinkmargin`, `\pdfmajorversion`, `\pdfminorversion`, `\pdfmovechars`, `\pdfobjcompresslevel`, `\pdfomitcharset`, `\pdfomitinfodict`, `\pdfomitprocset`, `\pdfoptionalwaysusepdfpagebox`, `\pdfoptionpdfinclusionerrorlevel`, `\pdfoptionpdfminorversion`, `\pdfoutput`, `\pdfpagebox`, `\pdfpageheight`, `\pdfpagewidth`, `\pdfpkresolution`, `\pdfprependkern`, `\pdfprotrudechars`, `\pdfptexuseunderscore`, `\pdfpxdimen`, `\pdfsuppressptexinfo`, `\pdfsuppresswarningdupdest`, `\pdfsuppresswarningdupmap`, `\pdfsuppresswarningpagegroup`, `\pdfthreadmargin`, `\pdftracingfonts`, `\pdfuniqueresname`, `\pdfvorigin`, `\showstream`, `\synctex` | [exact][builtins-2854] | Stored parameter table |
| `\leftmarginkern`, `\pdfcreationdate`, `\pdfinsertht`, `\pdflastmatch`, `\pdfmatch`, `\pdfnormaldeviate`, `\pdfpageref`, `\pdftexbanner`, `\pdfuniformdeviate`, `\pdfxformname`, `\pdfximagebbox`, `\rightmarginkern` | [approximated][builtins-3172] | Scanned, answer unknown |
| `\letterspacefont`, `\pdfcopyfont` | [approximated][builtins-3102] | Stored and consumed by satex's own font and math-code tables. An operand satex cannot pin down leaves the entry, or the font the name means, unknown |
| `\partokenname` | [exact][builtins-3095] | `\show` |
| `\pdfannot`, `\pdfcatalog`, `\pdfdest`, `\pdffontattr`, `\pdfglyphtounicode`, `\pdfincludechars`, `\pdfinfo`, `\pdfmapfile`, `\pdfmapline`, `\pdfnames`, `\pdfoutline`, `\pdfrefobj`, `\pdfrefxform`, `\pdfrefximage`, `\pdfsetmatrix`, `\pdfsetrandomseed`, `\pdfstartlink`, `\pdfstartthread`, `\pdfthread`, `\pdftrailer`, `\pdftrailerid` | [approximated][builtins-3118] | Scanned, not built |
| `\pdfcolorstack` | [approximated][builtins-3111] | Operation and stack id are tracked. The color text itself is a recorded occurrence, not replayed |
| `\pdfcolorstackinit` | [approximated][builtins-3162] | `\pdfcolorstackinit` hands out the next color stack number, widened rather than counted exactly. The color text is a recorded occurrence, not replayed |
| `\pdfelapsedtime`, `\pdfrandomseed` | [approximated][builtins-2998] | Genuinely unknowable without the real engine's clock or RNG. Widens to Unknown |
| `\pdfendlink`, `\pdfendthread`, `\pdfrestore`, `\pdfsave`, `\pdfsavepos` | [exact][builtins-3084] | No operand, a whatsit on the current list |
| `\pdfescapehex`, `\pdfescapename`, `\pdfescapestring`, `\pdfstrcmp`, `\pdfunescapehex` | [exact][builtins-3137] | Manual's own algorithm, run for real |
| `\pdffakespace`, `\pdfinterwordspaceoff`, `\pdfinterwordspaceon`, `\pdfresettimer`, `\pdfrunninglinkoff`, `\pdfrunninglinkon` | [approximated][builtins-3049] | No operand. The size of what `\span`, a fraction or `\overline`/`\underline` builds is widened, not computed |
| `\pdffiledump`, `\pdfmdfivesum` | [exact][builtins-3139] | Reads the real file |
| `\pdffilemoddate` | [approximated][builtins-3145] | Form of a date, its digits unknown: satex does not read file modification times |
| `\pdffilesize` | [approximated][builtins-3140] | Project file's size: only whether it is empty, so an edit leaves what was read before standing |
| `\pdffontexpand` | [approximated][builtins-3072] | Its limits are read. Stretching glyphs on a line is not followed |
| `\pdffontname`, `\pdffontobjnum` | [approximated][builtins-3161] | Widens to Unknown. No PDF font object is built |
| `\pdffontsize` | [exact][builtins-3148] | Font's real design size |
| `\pdflastannot`, `\pdflastlink`, `\pdflastobj`, `\pdflastxform`, `\pdflastximage`, `\pdflastximagecolordepth`, `\pdflastximagepages`, `\pdflastxpos`, `\pdflastypos`, `\pdfretval` | [approximated][builtins-3000] | Assumed 0 (`analysis.assume_positions`, `position-assumed`), else Unknown: the page builder places marks |
| `\pdfliteral`, `\pdfobj`, `\pdfpageresources` | [approximated][builtins-2894] | Manual's keywords are scanned exactly. No PDF is built, so the payload is recorded as an occurrence, not replayed |
| `\pdfnobuiltintounicode`, `\pdfnoligatures` | [approximated][builtins-3068] | Font is read. Without its ligatures (`\ignoreligaturesinfont`, `\pdfnoligatures`) its text has no known size |
| `\pdfpageattr`, `\pdfpagesattr`, `\pdfpkmode` | [approximated][builtins-2856] | Stored parameter table, but setting any `\every…` list widens the dimensions of boxes that were already packed before it was read |
| `\pdfprimitive` | [exact][builtins-3167] | Re-injects the frozen meaning for normal expansion to re-process, as `\pdfprimitive` does |
| `\pdfshellescape` | [exact][builtins-2996] | Configuration's own setting |
| `\pdftexrevision` | [exact][builtins-3134] | Real constant or stored name |
| `\pdftexversion` | [exact][builtins-2976] | Read from state satex already tracks |
| `\pdfxform` | [approximated][builtins-3079] | Takes the box. Its size is kept in LuaTeX, its object number is unknown |
| `\pdfximage` | [exact][builtins-3110] | File name reaches `observe::image` |
| `\quitvmode` | [exact][builtins-3184] | [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web)'s own mode-transition rules |

## XeTeX extensions ✓

**All modeled**: 94 primitives, 24 of them exactly. Source: the [XeTeX reference](https://tug.org/xetex/).

| primitives | fidelity | how |
| --- | --- | --- |
| `\Uchar`, `\Ucharcat` | [exact][builtins-3147] | [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web), eTeX and XeTeX's character and category-code construction rules |
| `\Udelcode`, `\Udelcodenum`, `\Umathcode`, `\Umathcodenum`, `\XeTeXcharclass`, `\XeTeXdelcode`, `\XeTeXdelcodenum`, `\XeTeXinterchartoks`, `\XeTeXmathcode`, `\XeTeXmathcodenum` | [approximated][builtins-3038] | Table satex stores and reads back exactly for a known entry. One it cannot pin down widens every entry the write may have reached |
| `\Udelimiter`, `\Umathaccent`, `\Umathchar`, `\Umathcharnum`, `\Uradical`, `\XeTeXdefaultencoding`, `\XeTeXdelimiter`, `\XeTeXinputencoding`, `\XeTeXlinebreaklocale`, `\XeTeXmathaccent`, `\XeTeXmathchar`, `\XeTeXmathcharnum`, `\XeTeXpdffile`, `\XeTeXpicfile`, `\XeTeXradical`, `\setrandomseed` | [approximated][builtins-3118] | Scanned, not built |
| `\Umathchardef`, `\Umathcharnumdef`, `\XeTeXmathchardef`, `\XeTeXmathcharnumdef` | [approximated][builtins-3102] | Stored and consumed by satex's own font and math-code tables. An operand satex cannot pin down leaves the entry, or the font the name means, unknown |
| `\XeTeXOTcountfeatures`, `\XeTeXOTcountlanguages`, `\XeTeXOTcountscripts`, `\XeTeXOTfeaturetag`, `\XeTeXOTlanguagetag`, `\XeTeXOTscripttag`, `\XeTeXcharglyph`, `\XeTeXcountfeatures`, `\XeTeXcountglyphs`, `\XeTeXcountselectors`, `\XeTeXcountvariations`, `\XeTeXfeaturecode`, `\XeTeXfindfeaturebyname`, `\XeTeXfindselectorbyname`, `\XeTeXfindvariationbyname`, `\XeTeXfirstfontchar`, `\XeTeXfonttype`, `\XeTeXglyphbounds`, `\XeTeXglyphindex`, `\XeTeXisdefaultselector`, `\XeTeXisexclusivefeature`, `\XeTeXlastfontchar`, `\XeTeXselectorcode`, `\XeTeXvariation`, `\XeTeXvariationdefault`, `\XeTeXvariationmax`, `\XeTeXvariationmin` | [approximated][builtins-3012] | Font's real tables |
| `\XeTeXdashbreakstate`, `\XeTeXgenerateactualtext`, `\XeTeXhyphenatablelength`, `\XeTeXinputnormalization`, `\XeTeXinterchartokenstate`, `\XeTeXinterwordspaceshaping`, `\XeTeXlinebreakpenalty`, `\XeTeXlinebreakskip`, `\XeTeXprotrudechars`, `\XeTeXtracingfonts`, `\XeTeXupwardsmode`, `\XeTeXuseglyphmetrics`, `\suppressfontnotfounderror` | [exact][builtins-2854] | Stored parameter table |
| `\XeTeXfeaturename`, `\XeTeXglyphname`, `\XeTeXselectorname`, `\XeTeXvariationname` | [approximated][builtins-3170] | Exact from a loaded font's real tables. Unknown once they aren't resolved |
| `\XeTeXglyph` | [exact][builtins-3221] | Real item, appended to the list satex tracks |
| `\XeTeXpdfpagecount` | [approximated][builtins-3010] | Widens to Unknown. The file's page count needs parsing a PDF satex does not read |
| `\XeTeXrevision` | [exact][builtins-3134] | Real constant or stored name |
| `\XeTeXversion` | [exact][builtins-3004] | Constant |
| `\creationdate`, `\normaldeviate`, `\uniformdeviate` | [approximated][builtins-3172] | Scanned, answer unknown |
| `\elapsedtime`, `\randomseed` | [approximated][builtins-2998] | Genuinely unknowable without the real engine's clock or RNG. Widens to Unknown |
| `\filedump`, `\mdfivesum` | [exact][builtins-3139] | Reads the real file |
| `\filemoddate` | [approximated][builtins-3145] | Form of a date, its digits unknown: satex does not read file modification times |
| `\filesize` | [approximated][builtins-3140] | Project file's size: only whether it is empty, so an edit leaves what was read before standing |
| `\ifprimitive` | [exact][builtins-2956] | Computed from state satex already tracks (`eval_extra_condition`) |
| `\primitive` | [exact][builtins-3167] | Re-injects the frozen meaning for normal expansion to re-process, as `\pdfprimitive` does |
| `\resettimer` | [approximated][builtins-3049] | No operand. The size of what `\span`, a fraction or `\overline`/`\underline` builds is widened, not computed |
| `\shellescape` | [exact][builtins-2996] | Configuration's own setting |
| `\strcmp` | [exact][builtins-3137] | Manual's own algorithm, run for real |

## LuaTeX extensions ✓

**All modeled**: 306 primitives, 112 of them exactly. Source: the [LuaTeX manual](https://ctan.org/pkg/luatex).

| primitives | fidelity | how |
| --- | --- | --- |
| `\Udelimiterover`, `\Udelimiterunder`, `\Uhextensible`, `\Unosubscript`, `\Unosuperscript`, `\Uoverdelimiter`, `\Uroot`, `\Uskewed`, `\Uskewedwithdelims`, `\Ustack`, `\Uunderdelimiter`, `\Uvextensible` | [approximated][builtins-3065] | Scanned as texmath.c does. The size of what it builds widens |
| `\Uleft`, `\Umiddle`, `\Uright` | [approximated][builtins-3209] | Math left group is kept ([tex.web § 1191](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22367)). The size of the list it delimits widens |
| `\Umathaxis`, `\Umathbinbinspacing`, `\Umathbinclosespacing`, `\Umathbininnerspacing`, `\Umathbinopenspacing`, `\Umathbinopspacing`, `\Umathbinordspacing`, `\Umathbinpunctspacing`, `\Umathbinrelspacing`, `\Umathclosebinspacing`, `\Umathcloseclosespacing`, `\Umathcloseinnerspacing`, `\Umathcloseopenspacing`, `\Umathcloseopspacing`, `\Umathcloseordspacing`, `\Umathclosepunctspacing`, `\Umathcloserelspacing`, `\Umathconnectoroverlapmin`, `\Umathfractiondelsize`, `\Umathfractiondenomdown`, `\Umathfractiondenomvgap`, `\Umathfractionnumup`, `\Umathfractionnumvgap`, `\Umathfractionrule`, `\Umathinnerbinspacing`, `\Umathinnerclosespacing`, `\Umathinnerinnerspacing`, `\Umathinneropenspacing`, `\Umathinneropspacing`, `\Umathinnerordspacing`, `\Umathinnerpunctspacing`, `\Umathinnerrelspacing`, `\Umathlimitabovebgap`, `\Umathlimitabovekern`, `\Umathlimitabovevgap`, `\Umathlimitbelowbgap`, `\Umathlimitbelowkern`, `\Umathlimitbelowvgap`, `\Umathnolimitsubfactor`, `\Umathnolimitsupfactor`, `\Umathopbinspacing`, `\Umathopclosespacing`, `\Umathopenbinspacing`, `\Umathopenclosespacing`, `\Umathopeninnerspacing`, `\Umathopenopenspacing`, `\Umathopenopspacing`, `\Umathopenordspacing`, `\Umathopenpunctspacing`, `\Umathopenrelspacing`, `\Umathoperatorsize`, `\Umathopinnerspacing`, `\Umathopopenspacing`, `\Umathopopspacing`, `\Umathopordspacing`, `\Umathoppunctspacing`, `\Umathoprelspacing`, `\Umathordbinspacing`, `\Umathordclosespacing`, `\Umathordinnerspacing`, `\Umathordopenspacing`, `\Umathordopspacing`, `\Umathordordspacing`, `\Umathordpunctspacing`, `\Umathordrelspacing`, `\Umathoverbarkern`, `\Umathoverbarrule`, `\Umathoverbarvgap`, `\Umathoverdelimiterbgap`, `\Umathoverdelimitervgap`, `\Umathpunctbinspacing`, `\Umathpunctclosespacing`, `\Umathpunctinnerspacing`, `\Umathpunctopenspacing`, `\Umathpunctopspacing`, `\Umathpunctordspacing`, `\Umathpunctpunctspacing`, `\Umathpunctrelspacing`, `\Umathquad`, `\Umathradicaldegreeafter`, `\Umathradicaldegreebefore`, `\Umathradicaldegreeraise`, `\Umathradicalkern`, `\Umathradicalrule`, `\Umathradicalvgap`, `\Umathrelbinspacing`, `\Umathrelclosespacing`, `\Umathrelinnerspacing`, `\Umathrelopenspacing`, `\Umathrelopspacing`, `\Umathrelordspacing`, `\Umathrelpunctspacing`, `\Umathrelrelspacing`, `\Umathskewedfractionhgap`, `\Umathskewedfractionvgap`, `\Umathspaceafterscript`, `\Umathstackdenomdown`, `\Umathstacknumup`, `\Umathstackvgap`, `\Umathsubshiftdown`, `\Umathsubshiftdrop`, `\Umathsubsupshiftdown`, `\Umathsubsupvgap`, `\Umathsubtopmax`, `\Umathsupbottommin`, `\Umathsupshiftdrop`, `\Umathsupshiftup`, `\Umathsupsubbottommax`, `\Umathunderbarkern`, `\Umathunderbarrule`, `\Umathunderbarvgap`, `\Umathunderdelimiterbgap`, `\Umathunderdelimitervgap` | [approximated][builtins-3023] | mlist.c `fixup_math_parameters`: each style's value, taken from the math fonts as a family gets them. An unknown style or font leaves every parameter unknown |
| `\Umathcharclass`, `\Umathcharfam`, `\Umathcharslot` | [exact][builtins-3160] | Read from the character's math code |
| `\Ustartdisplaymath`, `\Ustartmath`, `\Ustopdisplaymath`, `\Ustopmath` | [exact][builtins-3061] | Opens and closes a formula as `$` and `$$` do |
| `\Usubscript`, `\Usuperscript` | [exact][builtins-3060] | Read as `^` or `_` |
| `\adjustspacing`, `\automatichyphenmode`, `\automatichyphenpenalty`, `\breakafterdirmode`, `\compoundhyphenmode`, `\discretionaryligaturemode`, `\draftmode`, `\exceptionpenalty`, `\exhyphenchar`, `\explicithyphenpenalty`, `\firstvalidlanguage`, `\fixupboxesmode`, `\glyphdimensionsmode`, `\hyphenationbounds`, `\hyphenpenaltymode`, `\localbrokenpenalty`, `\localinterlinepenalty`, `\luacopyinputnodes`, `\mathdefaultsmode`, `\mathdelimitersmode`, `\mathdisplayskipmode`, `\mathemptydisplaymode`, `\matheqdirmode`, `\matheqnogapstep`, `\mathflattenmode`, `\mathitalicsmode`, `\mathnolimitsmode`, `\mathpenaltiesmode`, `\mathrulesfam`, `\mathrulesmode`, `\mathrulethicknessmode`, `\mathscriptboxmode`, `\mathscriptcharmode`, `\mathscriptsmode`, `\mathsurroundmode`, `\mathsurroundskip`, `\nokerns`, `\noligs`, `\nospaces`, `\outputbox`, `\outputmode`, `\pagebottomoffset`, `\pageheight`, `\pageleftoffset`, `\pagerightoffset`, `\pagetopoffset`, `\pagewidth`, `\postexhyphenchar`, `\posthyphenchar`, `\prebinoppenalty`, `\predisplaygapfactor`, `\preexhyphenchar`, `\prehyphenchar`, `\prerelpenalty`, `\protrudechars`, `\pxdimen`, `\shapemode`, `\suppressifcsnameerror`, `\suppresslongerror`, `\suppressmathparerror`, `\suppressoutererror`, `\suppressprimitiveerror`, `\tracingfonts`, `\variablefam` | [exact][builtins-2854] | Stored parameter table |
| `\alignmark` | [exact][builtins-2902] | `#`: in a template or a definition the parameter, elsewhere dropped |
| `\aligntab` | [exact][builtins-2901] | `&`: ends the cell, or begins one between rows ([tex.web § 785](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15499)) |
| `\attribute`, `\attributedef` | [approximated][builtins-2840] | Exact for a known register index. An unknown index joins the value into every register it could name (`weaken_registers`) |
| `\automaticdiscretionary` | [approximated][builtins-3230] | `\exhyphenchar`, then as `\-` |
| `\begincsname`, `\lastnamedcs` | [exact][builtins-2821] | [LuaTeX manual, "Macros"](https://ctan.org/pkg/luatex) |
| `\bodydir`, `\bodydirection`, `\linedir`, `\linedirection`, `\mathdir`, `\mathdirection`, `\pagedir`, `\pagedirection`, `\pardir`, `\pardirection`, `\textdir`, `\textdirection` | [approximated][builtins-3027] | directions.c `scan_direction`: stored and read back exactly. A vertical direction turns boxes, whose sizes are unknown from there on |
| `\boundary`, `\protrusionboundary`, `\wordboundary` | [exact][builtins-3228] | No ligature across it. In math it is nothing and its number is read on (maincontrol.c) |
| `\boxdir`, `\boxdirection` | [approximated][builtins-3034] | Exact for a void box, one given its direction in the register, and while only `TLT` was used. Unknown otherwise |
| `\catcodetable`, `\initcatcodetable`, `\luaescapestring`, `\savecatcodetable` | [exact][builtins-3294] | Real string escape or catcode-table operation |
| `\clearmarks` | [approximated][builtins-3067] | Every class loses its order, and may be empty or hold an earlier text |
| `\copyfont`, `\setfontid` | [approximated][builtins-3102] | Stored and consumed by satex's own font and math-code tables. An operand satex cannot pin down leaves the entry, or the font the name means, unknown |
| `\crampeddisplaystyle`, `\crampedscriptscriptstyle`, `\crampedscriptstyle`, `\crampedtextstyle` | [approximated][builtins-3205] | [tex.web § 1171](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22139): the style of the atoms after it in inline math. Scripts in display style widen |
| `\csstring` | [approximated][builtins-2913] | Exact for a known operand. Widens when the token's meaning or a register's digits are unresolved |
| `\deferred` | [exact][builtins-3073] | Undoes `\immediate`. Without it extensions wait for `\shipout` too |
| `\directlua`, `\latelua` | [approximated][builtins-3283] | Chunk runs for real where a Lua host is available. A failed or unavailable run is diagnosed and widened |
| `\dviextension`, `\endlocalcontrol` | [approximated][builtins-3049] | No operand. The size of what `\span`, a fraction or `\overline`/`\underline` builds is widened, not computed |
| `\dvifeedback`, `\dvivariable` | [exact][builtins-3149] | Error that expands to nothing, as in a PDF run |
| `\eTeXVersion`, `\fontid`, `\luatexbanner`, `\luatexrevision` | [exact][builtins-3134] | Real constant or stored name |
| `\eTeXglueshrinkorder`, `\eTeXgluestretchorder` | [exact][builtins-2988] | Computed from a known glue spec |
| `\eTeXminorversion` | [exact][builtins-2976] | Read from state satex already tracks |
| `\etoksapp`, `\etokspre`, `\gtoksapp`, `\gtokspre`, `\toksapp`, `\tokspre`, `\xtoksapp`, `\xtokspre` | [approximated][builtins-3080] | Ltx `combine_the_toks`: exact for a known register and text. An unpinned register number weakens every one it may name |
| `\expandglyphsinfont` | [approximated][builtins-3072] | Its limits are read. Stretching glyphs on a line is not followed |
| `\explicitdiscretionary` | [approximated][builtins-3233] | Widens to Unknown. A rarely-taken [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web) path this pass does not distinguish further |
| `\formatname` | [approximated][builtins-3155] | Name TeX Live gives the format of the kernel the run starts from |
| `\gleaders` | [approximated][builtins-3192] | Box or rule is scanned exactly. [tex.web § 1078](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20920)'s repeated copies are not laid out, since satex tracks natural size, not a page |
| `\glet` | [exact][builtins-2810] | [tex.web § 1221](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22838), including the two-token `\futurelet` lookahead |
| `\hjcode`, `\hyphenationmin` | [approximated][builtins-3032] | Stored by language and read back exactly. Where words then break is unknown |
| `\hpack`, `\tpack`, `\vpack` | [exact][builtins-3246] | Real box machinery |
| `\ifabsdim`, `\ifabsnum` | [exact][builtins-2956] | Computed from state satex already tracks (`eval_extra_condition`) |
| `\ifcondition` | [exact][builtins-2958] | Nothing where it is read, a conditional where one is skipped (conditional.c) |
| `\ignoreligaturesinfont` | [approximated][builtins-3068] | Font is read. Without its ligatures (`\ignoreligaturesinfont`, `\pdfnoligatures`) its text has no known size |
| `\immediateassigned`, `\immediateassignment` | [approximated][builtins-3150] | Assignments run where they expand (textoken.c). A `\setbox` runs too, where LuaTeX refuses it |
| `\insertht` | [approximated][builtins-3172] | Scanned, answer unknown |
| `\lastsavedboxresourceindex`, `\lastsavedimageresourceindex`, `\lastsavedimageresourcepages` | [exact][builtins-3007] | Images and boxes saved in this run, counted together. The pages of a PDF are not |
| `\lastxpos`, `\lastypos` | [approximated][builtins-3000] | Assumed 0 (`analysis.assume_positions`, `position-assumed`), else Unknown: the page builder places marks |
| `\lateluafunction` | [exact][builtins-3291] | Whatsit. What the function does at shipout reaches no later input |
| `\leftghost`, `\rightghost` | [approximated][builtins-3231] | Its token is read. What it kerns with widens |
| `\letcharcode` | [approximated][builtins-3066] | `\let` of the active character. An unknown number is a gap |
| `\localleftbox`, `\localrightbox` | [approximated][builtins-3203] | Box is run. The paragraphs whose lines get it have no known height |
| `\luabytecode`, `\luabytecodecall`, `\luafunction`, `\luafunctioncall` | [approximated][builtins-3287] | Function runs for real where a Lua host is available. A failed or unavailable run is diagnosed and widened |
| `\luadef` | [exact][builtins-3292] | Names a Lua function, expandable unless `\protected` |
| `\luatexversion` | [exact][builtins-3005] | Probed from the real `luatex --version` for this run, 124 without one |
| `\mathoption` | [exact][builtins-3078] | Ends the run, as LuaTeX does |
| `\mathstyle` | [approximated][builtins-3156] | Style of the formula satex follows. Digits of unknown value where it is not followed |
| `\nohrule` | [exact][builtins-3221] | Real item, appended to the list satex tracks |
| `\novrule` | [approximated][builtins-3186] | Real rule item in a horizontal list, but a `\vrule` met in a vertical list starts a paragraph and widens the enclosing box's dimensions rather than answering them exactly |
| `\pdfextension`, `\pdfvariable` | [approximated][builtins-2894] | Manual's keywords are scanned exactly. No PDF is built, so the payload is recorded as an occurrence, not replayed |
| `\pdffeedback` | [approximated][builtins-3154] | pdfTeX's query of that name, or a number in the object table |
| `\saveboxresource` | [approximated][builtins-3079] | Takes the box. Its size is kept in LuaTeX, its object number is unknown |
| `\saveimageresource` | [exact][builtins-3110] | File name reaches `observe::image` |
| `\savepos` | [exact][builtins-3084] | No operand, a whatsit on the current list |
| `\scantextokens` | [exact][builtins-2824] | [eTeX manual § 3.9](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf). A capacity overflow (`MAX_IN_OPEN`) is diagnosed, not assumed away |
| `\useboxresource`, `\useimageresource` | [approximated][builtins-3074] | Rule of the saved box's or image's size, scaled to the lengths given within a scaled point |

**All 950 primitives are modeled.**

[builtins-2808]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2808
[builtins-2810]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2810
[builtins-2811]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2811
[builtins-2812]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2812
[builtins-2813]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2813
[builtins-2817]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2817
[builtins-2821]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2821
[builtins-2822]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2822
[builtins-2824]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2824
[builtins-2826]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2826
[builtins-2828]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2828
[builtins-2830]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2830
[builtins-2835]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2835
[builtins-2840]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2840
[builtins-2844]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2844
[builtins-2845]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2845
[builtins-2849]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2849
[builtins-2854]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2854
[builtins-2856]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2856
[builtins-2860]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2860
[builtins-2864]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2864
[builtins-2868]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2868
[builtins-2869]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2869
[builtins-2873]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2873
[builtins-2876]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2876
[builtins-2877]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2877
[builtins-2878]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2878
[builtins-2879]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2879
[builtins-2880]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2880
[builtins-2884]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2884
[builtins-2885]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2885
[builtins-2886]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2886
[builtins-2890]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2890
[builtins-2894]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2894
[builtins-2901]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2901
[builtins-2902]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2902
[builtins-2912]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2912
[builtins-2913]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2913
[builtins-2924]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2924
[builtins-2925]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2925
[builtins-2930]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2930
[builtins-2932]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2932
[builtins-2934]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2934
[builtins-2937]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2937
[builtins-2940]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2940
[builtins-2942]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2942
[builtins-2947]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2947
[builtins-2951]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2951
[builtins-2956]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2956
[builtins-2958]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2958
[builtins-2959]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2959
[builtins-2968]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2968
[builtins-2970]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2970
[builtins-2974]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2974
[builtins-2976]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2976
[builtins-2979]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2979
[builtins-2988]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2988
[builtins-2990]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2990
[builtins-2991]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2991
[builtins-2995]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2995
[builtins-2996]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2996
[builtins-2998]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2998
[builtins-3000]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3000
[builtins-3004]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3004
[builtins-3005]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3005
[builtins-3007]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3007
[builtins-3010]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3010
[builtins-3012]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3012
[builtins-3021]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3021
[builtins-3023]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3023
[builtins-3027]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3027
[builtins-3032]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3032
[builtins-3034]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3034
[builtins-3038]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3038
[builtins-3049]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3049
[builtins-3053]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3053
[builtins-3058]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3058
[builtins-3060]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3060
[builtins-3061]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3061
[builtins-3065]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3065
[builtins-3066]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3066
[builtins-3067]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3067
[builtins-3068]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3068
[builtins-3072]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3072
[builtins-3073]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3073
[builtins-3074]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3074
[builtins-3078]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3078
[builtins-3079]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3079
[builtins-3080]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3080
[builtins-3084]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3084
[builtins-3085]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3085
[builtins-3089]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3089
[builtins-3090]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3090
[builtins-3094]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3094
[builtins-3095]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3095
[builtins-3096]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3096
[builtins-3097]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3097
[builtins-3098]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3098
[builtins-3102]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3102
[builtins-3106]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3106
[builtins-3110]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3110
[builtins-3111]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3111
[builtins-3118]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3118
[builtins-3134]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3134
[builtins-3137]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3137
[builtins-3139]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3139
[builtins-3140]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3140
[builtins-3145]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3145
[builtins-3147]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3147
[builtins-3148]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3148
[builtins-3149]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3149
[builtins-3150]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3150
[builtins-3154]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3154
[builtins-3155]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3155
[builtins-3156]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3156
[builtins-3160]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3160
[builtins-3161]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3161
[builtins-3162]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3162
[builtins-3167]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3167
[builtins-3170]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3170
[builtins-3172]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3172
[builtins-3181]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3181
[builtins-3184]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3184
[builtins-3186]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3186
[builtins-3192]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3192
[builtins-3196]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3196
[builtins-3198]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3198
[builtins-3201]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3201
[builtins-3203]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3203
[builtins-3204]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3204
[builtins-3205]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3205
[builtins-3209]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3209
[builtins-3221]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3221
[builtins-3223]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3223
[builtins-3228]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3228
[builtins-3230]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3230
[builtins-3231]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3231
[builtins-3233]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3233
[builtins-3238]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3238
[builtins-3246]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3246
[builtins-3247]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3247
[builtins-3251]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3251
[builtins-3262]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3262
[builtins-3263]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3263
[builtins-3264]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3264
[builtins-3272]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3272
[builtins-3283]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3283
[builtins-3287]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3287
[builtins-3291]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3291
[builtins-3292]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3292
[builtins-3294]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3294
