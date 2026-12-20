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
| `\ ` (control space), `\beginL`, `\beginR`, `\char`, `\discretionary`, `\endL`, `\endR`, `\hfil`, `\hfill`, `\hfilneg`, `\hrule`, `\hskip`, `\hss`, `\noboundary`, `\vfil`, `\vfill`, `\vfilneg`, `\vskip`, `\vss` | [exact][builtins-3017] | Real item, appended to the list satex tracks |
| `\-`, `\pagediscards`, `\splitdiscards` | [approximated][builtins-3024] | Widens to Unknown. A rarely-taken [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web) path this pass does not distinguish further |
| `\/`, `\cr`, `\crcr`, `\omit`, `\overline`, `\showgroups`, `\showifs`, `\showlists`, `\span`, `\underline` | [approximated][builtins-2888] | No operand. The size of what `\span`, a fraction or `\overline`/`\underline` builds is widened, not computed |
| `\TeXXeTstate`, `\abovedisplayshortskip`, `\abovedisplayskip`, `\adjdemerits`, `\baselineskip`, `\belowdisplayshortskip`, `\belowdisplayskip`, `\binoppenalty`, `\boxmaxdepth`, `\brokenpenalty`, `\clubpenalty`, `\day`, `\deadcycles`, `\defaulthyphenchar`, `\defaultskewchar`, `\delimiterfactor`, `\delimitershortfall`, `\displayindent`, `\displaywidowpenalty`, `\displaywidth`, `\doublehyphendemerits`, `\emergencystretch`, `\endlinechar`, `\errorcontextlines`, `\escapechar`, `\exhyphenpenalty`, `\fam`, `\finalhyphendemerits`, `\floatingpenalty`, `\globaldefs`, `\hangafter`, `\hangindent`, `\hbadness`, `\hfuzz`, `\hoffset`, `\holdinginserts`, `\hsize`, `\hyphenpenalty`, `\insertpenalties`, `\interactionmode`, `\interlinepenalty`, `\language`, `\lastlinefit`, `\lefthyphenmin`, `\leftskip`, `\linepenalty`, `\lineskip`, `\lineskiplimit`, `\looseness`, `\mag`, `\mathsurround`, `\maxdeadcycles`, `\maxdepth`, `\medmuskip`, `\month`, `\newlinechar`, `\nulldelimiterspace`, `\outputpenalty`, `\overfullrule`, `\pagedepth`, `\pagefilllstretch`, `\pagefillstretch`, `\pagefilstretch`, `\pagegoal`, `\pageshrink`, `\pagestretch`, `\pagetotal`, `\parfillskip`, `\parindent`, `\parskip`, `\pausing`, `\postdisplaypenalty`, `\predisplaydirection`, `\predisplaypenalty`, `\predisplaysize`, `\pretolerance`, `\prevdepth`, `\prevgraf`, `\relpenalty`, `\righthyphenmin`, `\rightskip`, `\savinghyphcodes`, `\savingvdiscards`, `\scriptspace`, `\showboxbreadth`, `\showboxdepth`, `\spacefactor`, `\spaceskip`, `\splitmaxdepth`, `\splittopskip`, `\tabskip`, `\thickmuskip`, `\thinmuskip`, `\time`, `\tolerance`, `\topskip`, `\tracingassigns`, `\tracingcommands`, `\tracinggroups`, `\tracingifs`, `\tracinglostchars`, `\tracingmacros`, `\tracingnesting`, `\tracingonline`, `\tracingoutput`, `\tracingpages`, `\tracingparagraphs`, `\tracingrestores`, `\tracingscantokens`, `\tracingstacklevels`, `\tracingstats`, `\uchyph`, `\vbadness`, `\vfuzz`, `\voffset`, `\vsize`, `\widowpenalty`, `\xspaceskip`, `\year` | [exact][builtins-2718] | Stored parameter table |
| `\above`, `\abovewithdelims`, `\atop`, `\atopwithdelims`, `\over`, `\overwithdelims` | [approximated][builtins-2905] | List so far becomes the numerator and the list starts afresh ([tex.web § 1181](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22252)). The fraction's size widens |
| `\accent` | [exact][builtins-2754] | [tex.web §§ 1123](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21488)–[1125](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21526) for TFM fonts: the accent box, its shift by the x-height, the kerns and the character after the assignments. Widens where the font, either character or what follows is not known |
| `\advance`, `\divide`, `\multiply` | [approximated][builtins-2713] | Exact for known operands. Interval arithmetic and [tex.web § 222](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L4513)'s zero default otherwise |
| `\afterassignment`, `\aftergroup`, `\begingroup`, `\endgroup` | [exact][builtins-2699] | [tex.web §§ 1211](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22720), [1](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L95) (semi-simple groups, `\aftergroup`/`\afterassignment`) |
| `\badness` | [approximated][builtins-2837] | Always Unknown. Badness needs the line-breaking satex does not run |
| `\batchmode`, `\errorstopmode`, `\nonstopmode`, `\scrollmode` | [exact][builtins-2909] | Sets `\interactionmode` |
| `\botmark`, `\botmarks`, `\firstmark`, `\firstmarks`, `\splitbotmark`, `\splitbotmarks`, `\splitfirstmark`, `\splitfirstmarks`, `\topmark`, `\topmarks` | [approximated][builtins-2969] | Scanned, answer unknown |
| `\box`, `\chardef`, `\count`, `\countdef`, `\dimen`, `\dimendef`, `\mathchardef`, `\muskip`, `\muskipdef`, `\skip`, `\skipdef`, `\toks`, `\toksdef` | [approximated][builtins-2704] | Exact for a known register index. An unknown index joins the value into every register it could name (`weaken_registers`) |
| `\catcode` | [approximated][builtins-2724] | Exact for one known character and category. Through an unknown character or value (`unknown-catcode`) each character it may name keeps its category or takes one it may be given, structural ones included. The reader splits the path on such a character |
| `\cleaders`, `\leaders`, `\xleaders` | [approximated][builtins-2989] | Box or rule is scanned exactly. [tex.web § 1078](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20920)'s repeated copies are not laid out, since satex tracks natural size, not a page |
| `\closein`, `\openin`, `\read` | [approximated][builtins-2709] | [tex.web § 1351](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L24696). Exact for a known stream number. One satex cannot pin down leaves every stream's state unknown |
| `\closeout`, `\openout` | [approximated][builtins-2913] | Tracks the stream state a later `\input` of the written file reads back. A stream number satex cannot pin down widens every stream |
| `\clubpenalties`, `\displaywidowpenalties`, `\interlinepenalties`, `\parshape`, `\widowpenalties` | [approximated][builtins-2877] | Table satex stores and reads back exactly for a known entry. One it cannot pin down widens every entry the write may have reached |
| `\copy`, `\hbox`, `\vbox`, `\vcenter`, `\vtop` | [exact][builtins-3037] | Real box machinery |
| `\csname` | [approximated][builtins-2681] | Exact once the name is resolved. A bounded join of candidate meanings when it is built from unknown digits (`one_of_names`) |
| `\currentgrouplevel`, `\currentgrouptype`, `\eTeXversion`, `\inputlineno` | [exact][builtins-2839] | Read from state satex already tracks |
| `\currentifbranch`, `\currentiflevel`, `\currentiftype` | [approximated][builtins-2842] | Exact once the conditional stack has settled. Unknown while a branch is undecided |
| `\def`, `\edef`, `\gdef`, `\xdef` | [exact][builtins-2672] | [tex.web § 476](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9357). An unterminated definition is diagnosed, not read past the file's end |
| `\delcode`, `\lccode`, `\mathcode`, `\sfcode`, `\uccode` | [approximated][builtins-2728] | Exact for one known character and code. Through an unknown character or value (`unknown-char-code`) each entry it may name holds its old code or the new, read back as that set |
| `\delimiter`, `\hyphenation`, `\mark`, `\marks`, `\mathaccent`, `\mathchar`, `\patterns`, `\radical`, `\showbox`, `\showtokens` | [approximated][builtins-2933] | Scanned, not built |
| `\detokenize`, `\meaning`, `\number`, `\romannumeral`, `\string`, `\the` | [approximated][builtins-2777] | Exact for a known operand. Widens when the token's meaning or a register's digits are unresolved |
| `\dimexpr`, `\glueexpr`, `\muexpr`, `\numexpr` | [exact][builtins-2748] | [eTeX manual § 3.5](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf) |
| `\displaylimits`, `\limits`, `\nolimits` | [approximated][builtins-2897] | No operand. Where the scripts go is not followed, so the formula's size widens |
| `\displaystyle`, `\scriptscriptstyle`, `\scriptstyle`, `\textstyle` | [approximated][builtins-3001] | [tex.web § 1171](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22139): the style of the atoms after it in inline math. Scripts in display style widen |
| `\dp`, `\ht`, `\wd` | [approximated][builtins-2875] | Round-trips through the register consistently. The box behind it is never built |
| `\dump`, `\end` | [exact][builtins-2742] | [tex.web § 1054](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20477) (`end_job`) |
| `\eTeXrevision`, `\fontname` | [exact][builtins-2942] | Real constant or stored name |
| `\else`, `\fi`, `\or` | [exact][builtins-2692] | [tex.web § 510](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9892), including `insert_relax` for an else or fi met mid-test |
| `\endcsname` | [exact][builtins-2685] | [LuaTeX manual, "Macros"](https://ctan.org/pkg/luatex) |
| `\endinput` | [exact][builtins-2741] | [tex.web § 362](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7563): under an undecided conditional each path ends its own file |
| `\eqno`, `\leqno` | [approximated][builtins-2978] | Opens the equation number. The display's placement ([tex.web § 1199](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22500)) is widened |
| `\errhelp`, `\everycr`, `\everydisplay`, `\everyeof`, `\everyhbox`, `\everyjob`, `\everymath`, `\everypar`, `\everyvbox`, `\output` | [approximated][builtins-2720] | Stored parameter table, but setting any `\every…` list widens the dimensions of boxes that were already packed before it was read |
| `\errmessage`, `\message` | [exact][builtins-2743] | [tex.web § 1279](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23541) |
| `\expandafter` | [exact][builtins-2676] | [tex.web § 367](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7681) |
| `\font` | [exact][builtins-2708] | [tex.web § 1257](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23346) (`\font`) |
| `\fontchardp`, `\fontcharht`, `\fontcharic` | [approximated][builtins-2848] | Exact for a TFM font ([etex_man § 3.10](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf)). A native font's height, depth and italic correction are not read, so it widens to Unknown |
| `\fontcharwd` | [exact][builtins-2847] | TFM's or a native font's real glyph advance |
| `\fontdimen`, `\hyphenchar`, `\skewchar` | [approximated][builtins-2733] | Reads the stored font table. A read past the last-loaded font's dimensions is discarded, matching [tex.web § 580](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L11284)'s own recovery. An entry satex cannot pin down widens every one it may name |
| `\futurelet`, `\let` | [exact][builtins-2674] | [tex.web § 1221](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22838), including the two-token `\futurelet` lookahead |
| `\global`, `\immediate`, `\long`, `\outer`, `\protected` | [exact][builtins-2675] | [tex.web § 1211](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22720) |
| `\glueshrink`, `\glueshrinkorder`, `\gluestretch`, `\gluestretchorder`, `\gluetomu`, `\mutoglue` | [exact][builtins-2845] | Computed from a known glue spec |
| `\halign`, `\valign` | [approximated][builtins-3029] | Cells run in the alignment's own list, not distinguished from the preamble |
| `\if`, `\ifcat` | [approximated][builtins-2801] | Exact for known characters. Undecided when either operand is an unresolved character |
| `\ifcase` | [approximated][builtins-2804] | [tex.web § 509](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9875). Every arm is analyzed as its own path when the selector is unknown |
| `\ifcsname` | [exact][builtins-2796] | Builds the name and looks it up |
| `\ifdefined` | [approximated][builtins-2794] | Exact for a known name. Narrowed by which names could still be undefined otherwise |
| `\ifdim`, `\ifnum`, `\ifodd` | [approximated][builtins-2798] | Exact for known operands. Narrows the interval on each branch otherwise |
| `\ifeof` | [approximated][builtins-2806] | Satex resolves the real file, so end-of-file is known for a known stream number. One it cannot pin down leaves the test undecided |
| `\iffalse`, `\iftrue` | [exact][builtins-2788] | Constant |
| `\iffontchar` | [exact][builtins-2822] | [eTeX manual § 3.10](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf): read from the font's real character table |
| `\ifhbox`, `\ifvbox`, `\ifvoid` | [approximated][builtins-2815] | Exact for a known box state (void, `\hbox`, `\vbox`). Undecided once the register is Unknown |
| `\ifhmode`, `\ifinner`, `\ifmmode`, `\ifvmode` | [approximated][builtins-2811] | Decided from the mode satex tracks through the run. Open groups the run couldn't follow leave it undecided |
| `\ifx` | [approximated][builtins-2789] | Exact for known meanings ([tex.web § 507](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9840)'s `original` handles a redefined primitive). Member-by-member across a set of possible meanings otherwise, decided only when they agree |
| `\ignorespaces` | [exact][builtins-2750] | [tex.web § 1045](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20377) |
| `\indent`, `\lower`, `\moveleft`, `\moveright`, `\noindent`, `\par`, `\raise` | [exact][builtins-2981] | [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web)'s own mode-transition rules |
| `\input` | [exact][builtins-2740] | [tex.web § 537](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L10365) (`\input`) |
| `\insert`, `\vadjust` | [approximated][builtins-2995] | Opens the insert's own list. Not told apart from the vertical list around it |
| `\jobname` | [exact][builtins-2776] | Run's real main file name |
| `\kern`, `\mkern` | [approximated][builtins-3055] | `\kern` is exact. `\mkern`'s math-unit dimension always widens to Unknown, since it needs math-font setup satex does not run |
| `\lastbox` | [approximated][builtins-3038] | Real box machinery for the one box of a vertical list. A box taken from a horizontal list widens |
| `\lastkern`, `\lastpenalty`, `\lastskip` | [approximated][builtins-2831] | Reads the tail of the list satex tracks. Unknown once the tail itself is |
| `\lastnodetype` | [approximated][builtins-2833] | Reads the tail of the list: a character, a ligature, glue, a kern or a penalty, and -1 for the empty main list (etex.ch). Unknown otherwise |
| `\left`, `\middle`, `\right` | [approximated][builtins-3005] | Math left group is kept ([tex.web § 1191](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22367)). The size of the list it delimits widens |
| `\lowercase`, `\uppercase` | [exact][builtins-2732] | [tex.web § 1288](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23608). Widens a code an unknown token was assigned |
| `\mathbin`, `\mathclose`, `\mathinner`, `\mathop`, `\mathopen`, `\mathord`, `\mathpunct`, `\mathrel` | [approximated][builtins-2892] | Sets the class of the next atom, whose size and spacing are followed. An operator whose nucleus is a list widens ([tex.web § 749](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14663) centres a one-character list) |
| `\mathchoice` | [exact][builtins-3000] | [tex.web § 1172](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22146): opens all four styles in sequence |
| `\mskip` | [approximated][builtins-3063] | `\mskip` appends an item of unknown size: its glue is in math units, which need math-font setup satex does not run |
| `\noalign` | [approximated][builtins-2998] | Cells run in the alignment's own list, not distinguished from the preamble |
| `\noexpand` | [exact][builtins-2677] | [tex.web §§ 367](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7681), [358](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7503) |
| `\nonscript` | [approximated][builtins-2900] | Glue of no size in math ([tex.web § 1171](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22139)). Script styles, which cancel the next glue, widen |
| `\nullfont` | [exact][builtins-2737] | [tex.web § 1217](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22811): selecting a font is a local assignment |
| `\parshapedimen`, `\parshapeindent`, `\parshapelength` | [exact][builtins-2852] | Read from the stored `\parshape` |
| `\penalty` | [exact][builtins-3054] | Penalty is appended as scanned |
| `\readline` | [approximated][builtins-2921] | [eTeX manual § 3.2](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf), including the terminal-fatal case. A stream number satex cannot pin down gives an unknown line and does not end the job |
| `\relax` | [exact][builtins-2749] | [tex.web § 1211](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22720) |
| `\scantokens` | [exact][builtins-2688] | [eTeX manual § 3.9](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf). A capacity overflow (`MAX_IN_OPEN`) is diagnosed, not assumed away |
| `\scriptfont`, `\scriptscriptfont`, `\textfont` | [approximated][builtins-2917] | Stored and consumed by satex's own font and math-code tables. An operand satex cannot pin down leaves the entry, or the font the name means, unknown |
| `\setbox` | [exact][builtins-2912] | Forwarded to the real box-scanning path |
| `\setlanguage` | [exact][builtins-2904] | Whatsit in horizontal mode, an illegal case elsewhere ([tex.web § 1377](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L24970)) |
| `\shipout` | [exact][builtins-2993] | Removes the box from the list, [tex.web § 1073](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20853)'s own effect on it |
| `\show` | [exact][builtins-2910] | `\show` |
| `\showthe` | [exact][builtins-2911] | `\showthe` |
| `\special` | [approximated][builtins-2758] | Manual's keywords are scanned exactly. No PDF is built, so the payload is recorded as an occurrence, not replayed |
| `\unexpanded` | [exact][builtins-2686] | [eTeX manual § 3.4](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf) |
| `\unhbox`, `\unhcopy`, `\unvbox`, `\unvcopy` | [approximated][builtins-3019] | Void register adds nothing. A real one becomes Unknown, since its content is not tracked once boxed |
| `\unkern`, `\unpenalty`, `\unskip` | [exact][builtins-3053] | `\unskip`, `\unkern` and `\unpenalty` remove the real tail item |
| `\unless` | [approximated][builtins-2694] | etex.ch. Exact before a conditional. Before a name of unknown meaning the conditional it may open is left undecided |
| `\vrule` | [approximated][builtins-2983] | Real rule item in a horizontal list, but a `\vrule` met in a vertical list starts a paragraph and widens the enclosing box's dimensions rather than answering them exactly |
| `\vsplit` | [approximated][builtins-3042] | Result always widens to Unknown, even from a void register. A real split's remainder is not tracked |
| `\write` | [approximated][builtins-2744] | `\immediate\write` is exact. A deferred `\write`'s text is recorded unexpanded, since satex never reaches shipout to expand it |

## pdfTeX extensions ✓

**All modeled**: 158 primitives, 80 of them exactly. Source: the [pdfTeX manual, "Primitives"](https://ctan.org/pkg/pdftex).

| primitives | fidelity | how |
| --- | --- | --- |
| `\efcode`, `\knaccode`, `\knbccode`, `\knbscode`, `\lpcode`, `\rpcode`, `\shbscode`, `\stbscode`, `\tagcode` | [approximated][builtins-2733] | Reads the stored font table. A read past the last-loaded font's dimensions is discarded, matching [tex.web § 580](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L11284)'s own recovery. An entry satex cannot pin down widens every one it may name |
| `\expanded` | [exact][builtins-2690] | Interface3, "Selecting tokens", and [pdfTeX manual, "\expanded"](https://ctan.org/pkg/pdftex) |
| `\ifincsname`, `\ifpdfabsdim`, `\ifpdfabsnum`, `\ifpdfprimitive` | [exact][builtins-2820] | Computed from state satex already tracks (`eval_extra_condition`) |
| `\ignoreprimitiveerror`, `\partokencontext`, `\pdfadjustinterwordglue`, `\pdfadjustspacing`, `\pdfappendkern`, `\pdfcompresslevel`, `\pdfdecimaldigits`, `\pdfdestmargin`, `\pdfdraftmode`, `\pdfeachlinedepth`, `\pdfeachlineheight`, `\pdffirstlineheight`, `\pdfforcepagebox`, `\pdfgamma`, `\pdfgentounicode`, `\pdfhorigin`, `\pdfignoreddimen`, `\pdfimageapplygamma`, `\pdfimagegamma`, `\pdfimagehicolor`, `\pdfimageresolution`, `\pdfinclusioncopyfonts`, `\pdfinclusionerrorlevel`, `\pdfinfoomitdate`, `\pdflastlinedepth`, `\pdflinkmargin`, `\pdfmajorversion`, `\pdfminorversion`, `\pdfmovechars`, `\pdfobjcompresslevel`, `\pdfomitcharset`, `\pdfomitinfodict`, `\pdfomitprocset`, `\pdfoptionalwaysusepdfpagebox`, `\pdfoptionpdfinclusionerrorlevel`, `\pdfoptionpdfminorversion`, `\pdfoutput`, `\pdfpagebox`, `\pdfpageheight`, `\pdfpagewidth`, `\pdfpkresolution`, `\pdfprependkern`, `\pdfprotrudechars`, `\pdfptexuseunderscore`, `\pdfpxdimen`, `\pdfsuppressptexinfo`, `\pdfsuppresswarningdupdest`, `\pdfsuppresswarningdupmap`, `\pdfsuppresswarningpagegroup`, `\pdfthreadmargin`, `\pdftracingfonts`, `\pdfuniqueresname`, `\pdfvorigin`, `\showstream`, `\synctex` | [exact][builtins-2718] | Stored parameter table |
| `\leftmarginkern`, `\pdfcreationdate`, `\pdfinsertht`, `\pdflastmatch`, `\pdfmatch`, `\pdfnormaldeviate`, `\pdfpageref`, `\pdftexbanner`, `\pdfuniformdeviate`, `\pdfxformname`, `\pdfximagebbox`, `\rightmarginkern` | [approximated][builtins-2969] | Scanned, answer unknown |
| `\letterspacefont`, `\pdfcopyfont` | [approximated][builtins-2917] | Stored and consumed by satex's own font and math-code tables. An operand satex cannot pin down leaves the entry, or the font the name means, unknown |
| `\partokenname` | [exact][builtins-2910] | `\show` |
| `\pdfannot`, `\pdfcatalog`, `\pdfdest`, `\pdffontattr`, `\pdffontexpand`, `\pdfglyphtounicode`, `\pdfincludechars`, `\pdfinfo`, `\pdfmapfile`, `\pdfmapline`, `\pdfnames`, `\pdfnobuiltintounicode`, `\pdfnoligatures`, `\pdfoutline`, `\pdfrefobj`, `\pdfrefxform`, `\pdfrefximage`, `\pdfsetmatrix`, `\pdfsetrandomseed`, `\pdfstartlink`, `\pdfstartthread`, `\pdfthread`, `\pdftrailer`, `\pdftrailerid`, `\pdfxform` | [approximated][builtins-2933] | Scanned, not built |
| `\pdfcolorstack` | [approximated][builtins-2926] | Operation and stack id are tracked. The color text itself is a recorded occurrence, not replayed |
| `\pdfcolorstackinit` | [approximated][builtins-2959] | `\pdfcolorstackinit` hands out the next color stack number, widened rather than counted exactly. The color text is a recorded occurrence, not replayed |
| `\pdfelapsedtime`, `\pdfrandomseed` | [approximated][builtins-2855] | Genuinely unknowable without the real engine's clock or RNG. Widens to Unknown |
| `\pdfendlink`, `\pdfendthread`, `\pdfrestore`, `\pdfsave`, `\pdfsavepos` | [exact][builtins-2899] | No operand, a whatsit on the current list |
| `\pdfescapehex`, `\pdfescapename`, `\pdfescapestring`, `\pdfstrcmp`, `\pdfunescapehex` | [exact][builtins-2945] | Manual's own algorithm, run for real |
| `\pdffakespace`, `\pdfinterwordspaceoff`, `\pdfinterwordspaceon`, `\pdfresettimer`, `\pdfrunninglinkoff`, `\pdfrunninglinkon` | [approximated][builtins-2888] | No operand. The size of what `\span`, a fraction or `\overline`/`\underline` builds is widened, not computed |
| `\pdffiledump`, `\pdfmdfivesum` | [exact][builtins-2947] | Reads the real file |
| `\pdffilemoddate` | [approximated][builtins-2953] | Form of a date, its digits unknown: satex does not read file modification times |
| `\pdffilesize` | [approximated][builtins-2948] | Project file's size: only whether it is empty, so an edit leaves what was read before standing |
| `\pdffontname`, `\pdffontobjnum` | [approximated][builtins-2958] | Widens to Unknown. No PDF font object is built |
| `\pdffontsize` | [exact][builtins-2956] | Font's real design size |
| `\pdflastannot`, `\pdflastlink`, `\pdflastobj`, `\pdflastxform`, `\pdflastximage`, `\pdflastximagecolordepth`, `\pdflastximagepages`, `\pdflastxpos`, `\pdflastypos`, `\pdfretval` | [approximated][builtins-2857] | Assumed 0 (`analysis.assume_positions`, `position-assumed`), else Unknown: the page builder places marks |
| `\pdfliteral`, `\pdfobj`, `\pdfpageresources` | [approximated][builtins-2758] | Manual's keywords are scanned exactly. No PDF is built, so the payload is recorded as an occurrence, not replayed |
| `\pdfpageattr`, `\pdfpagesattr`, `\pdfpkmode` | [approximated][builtins-2720] | Stored parameter table, but setting any `\every…` list widens the dimensions of boxes that were already packed before it was read |
| `\pdfprimitive` | [exact][builtins-2964] | Re-injects the frozen meaning for normal expansion to re-process, as `\pdfprimitive` does |
| `\pdfshellescape` | [exact][builtins-2853] | Configuration's own setting |
| `\pdftexrevision` | [exact][builtins-2942] | Real constant or stored name |
| `\pdftexversion` | [exact][builtins-2839] | Read from state satex already tracks |
| `\pdfximage` | [exact][builtins-2925] | File name reaches `observe::image` |
| `\quitvmode` | [exact][builtins-2981] | [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web)'s own mode-transition rules |

## XeTeX extensions ✓

**All modeled**: 94 primitives, 24 of them exactly. Source: the [XeTeX reference](https://tug.org/xetex/).

| primitives | fidelity | how |
| --- | --- | --- |
| `\Uchar`, `\Ucharcat` | [exact][builtins-2955] | [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web), eTeX and XeTeX's character and category-code construction rules |
| `\Udelcode`, `\Udelcodenum`, `\Umathcode`, `\Umathcodenum`, `\XeTeXcharclass`, `\XeTeXdelcode`, `\XeTeXdelcodenum`, `\XeTeXinterchartoks`, `\XeTeXmathcode`, `\XeTeXmathcodenum` | [approximated][builtins-2877] | Table satex stores and reads back exactly for a known entry. One it cannot pin down widens every entry the write may have reached |
| `\Udelimiter`, `\Umathaccent`, `\Umathchar`, `\Umathcharnum`, `\Uradical`, `\XeTeXdefaultencoding`, `\XeTeXdelimiter`, `\XeTeXinputencoding`, `\XeTeXlinebreaklocale`, `\XeTeXmathaccent`, `\XeTeXmathchar`, `\XeTeXmathcharnum`, `\XeTeXpdffile`, `\XeTeXpicfile`, `\XeTeXradical`, `\setrandomseed` | [approximated][builtins-2933] | Scanned, not built |
| `\Umathchardef`, `\Umathcharnumdef`, `\XeTeXmathchardef`, `\XeTeXmathcharnumdef` | [approximated][builtins-2917] | Stored and consumed by satex's own font and math-code tables. An operand satex cannot pin down leaves the entry, or the font the name means, unknown |
| `\XeTeXOTcountfeatures`, `\XeTeXOTcountlanguages`, `\XeTeXOTcountscripts`, `\XeTeXOTfeaturetag`, `\XeTeXOTlanguagetag`, `\XeTeXOTscripttag`, `\XeTeXcharglyph`, `\XeTeXcountfeatures`, `\XeTeXcountglyphs`, `\XeTeXcountselectors`, `\XeTeXcountvariations`, `\XeTeXfeaturecode`, `\XeTeXfindfeaturebyname`, `\XeTeXfindselectorbyname`, `\XeTeXfindvariationbyname`, `\XeTeXfirstfontchar`, `\XeTeXfonttype`, `\XeTeXglyphbounds`, `\XeTeXglyphindex`, `\XeTeXisdefaultselector`, `\XeTeXisexclusivefeature`, `\XeTeXlastfontchar`, `\XeTeXselectorcode`, `\XeTeXvariation`, `\XeTeXvariationdefault`, `\XeTeXvariationmax`, `\XeTeXvariationmin` | [approximated][builtins-2866] | Font's real tables |
| `\XeTeXdashbreakstate`, `\XeTeXgenerateactualtext`, `\XeTeXhyphenatablelength`, `\XeTeXinputnormalization`, `\XeTeXinterchartokenstate`, `\XeTeXinterwordspaceshaping`, `\XeTeXlinebreakpenalty`, `\XeTeXlinebreakskip`, `\XeTeXprotrudechars`, `\XeTeXtracingfonts`, `\XeTeXupwardsmode`, `\XeTeXuseglyphmetrics`, `\suppressfontnotfounderror` | [exact][builtins-2718] | Stored parameter table |
| `\XeTeXfeaturename`, `\XeTeXglyphname`, `\XeTeXselectorname`, `\XeTeXvariationname` | [approximated][builtins-2967] | Exact from a loaded font's real tables. Unknown once they aren't resolved |
| `\XeTeXglyph` | [exact][builtins-3017] | Real item, appended to the list satex tracks |
| `\XeTeXpdfpagecount` | [approximated][builtins-2864] | Widens to Unknown. The file's page count needs parsing a PDF satex does not read |
| `\XeTeXrevision` | [exact][builtins-2942] | Real constant or stored name |
| `\XeTeXversion` | [exact][builtins-2861] | Constant |
| `\creationdate`, `\normaldeviate`, `\uniformdeviate` | [approximated][builtins-2969] | Scanned, answer unknown |
| `\elapsedtime`, `\randomseed` | [approximated][builtins-2855] | Genuinely unknowable without the real engine's clock or RNG. Widens to Unknown |
| `\filedump`, `\mdfivesum` | [exact][builtins-2947] | Reads the real file |
| `\filemoddate` | [approximated][builtins-2953] | Form of a date, its digits unknown: satex does not read file modification times |
| `\filesize` | [approximated][builtins-2948] | Project file's size: only whether it is empty, so an edit leaves what was read before standing |
| `\ifprimitive` | [exact][builtins-2820] | Computed from state satex already tracks (`eval_extra_condition`) |
| `\primitive` | [exact][builtins-2964] | Re-injects the frozen meaning for normal expansion to re-process, as `\pdfprimitive` does |
| `\resettimer` | [approximated][builtins-2888] | No operand. The size of what `\span`, a fraction or `\overline`/`\underline` builds is widened, not computed |
| `\shellescape` | [exact][builtins-2853] | Configuration's own setting |
| `\strcmp` | [exact][builtins-2945] | Manual's own algorithm, run for real |

## LuaTeX extensions

102 of 306 primitives are modeled, 84 of them exactly. The others end in a diagnostic. Source: the [LuaTeX manual](https://ctan.org/pkg/luatex).

| primitives | fidelity | how |
| --- | --- | --- |
| `\Udelimiterover`, `\Udelimiterunder`, `\Uhextensible`, `\Uleft`, `\Umathaxis`, `\Umathbinbinspacing`, `\Umathbinclosespacing`, `\Umathbininnerspacing`, `\Umathbinopenspacing`, `\Umathbinopspacing`, `\Umathbinordspacing`, `\Umathbinpunctspacing`, `\Umathbinrelspacing`, `\Umathcharclass`, `\Umathcharfam`, `\Umathcharslot`, `\Umathclosebinspacing`, `\Umathcloseclosespacing`, `\Umathcloseinnerspacing`, `\Umathcloseopenspacing`, `\Umathcloseopspacing`, `\Umathcloseordspacing`, `\Umathclosepunctspacing`, `\Umathcloserelspacing`, `\Umathconnectoroverlapmin`, `\Umathfractiondelsize`, `\Umathfractiondenomdown`, `\Umathfractiondenomvgap`, `\Umathfractionnumup`, `\Umathfractionnumvgap`, `\Umathfractionrule`, `\Umathinnerbinspacing`, `\Umathinnerclosespacing`, `\Umathinnerinnerspacing`, `\Umathinneropenspacing`, `\Umathinneropspacing`, `\Umathinnerordspacing`, `\Umathinnerpunctspacing`, `\Umathinnerrelspacing`, `\Umathlimitabovebgap`, `\Umathlimitabovekern`, `\Umathlimitabovevgap`, `\Umathlimitbelowbgap`, `\Umathlimitbelowkern`, `\Umathlimitbelowvgap`, `\Umathnolimitsubfactor`, `\Umathnolimitsupfactor`, `\Umathopbinspacing`, `\Umathopclosespacing`, `\Umathopenbinspacing`, `\Umathopenclosespacing`, `\Umathopeninnerspacing`, `\Umathopenopenspacing`, `\Umathopenopspacing`, `\Umathopenordspacing`, `\Umathopenpunctspacing`, `\Umathopenrelspacing`, `\Umathoperatorsize`, `\Umathopinnerspacing`, `\Umathopopenspacing`, `\Umathopopspacing`, `\Umathopordspacing`, `\Umathoppunctspacing`, `\Umathoprelspacing`, `\Umathordbinspacing`, `\Umathordclosespacing`, `\Umathordinnerspacing`, `\Umathordopenspacing`, `\Umathordopspacing`, `\Umathordordspacing`, `\Umathordpunctspacing`, `\Umathordrelspacing`, `\Umathoverbarkern`, `\Umathoverbarrule`, `\Umathoverbarvgap`, `\Umathoverdelimiterbgap`, `\Umathoverdelimitervgap`, `\Umathpunctbinspacing`, `\Umathpunctclosespacing`, `\Umathpunctinnerspacing`, `\Umathpunctopenspacing`, `\Umathpunctopspacing`, `\Umathpunctordspacing`, `\Umathpunctpunctspacing`, `\Umathpunctrelspacing`, `\Umathquad`, `\Umathradicaldegreeafter`, `\Umathradicaldegreebefore`, `\Umathradicaldegreeraise`, `\Umathradicalkern`, `\Umathradicalrule`, `\Umathradicalvgap`, `\Umathrelbinspacing`, `\Umathrelclosespacing`, `\Umathrelinnerspacing`, `\Umathrelopenspacing`, `\Umathrelopspacing`, `\Umathrelordspacing`, `\Umathrelpunctspacing`, `\Umathrelrelspacing`, `\Umathskewedfractionhgap`, `\Umathskewedfractionvgap`, `\Umathspaceafterscript`, `\Umathstackdenomdown`, `\Umathstacknumup`, `\Umathstackvgap`, `\Umathsubshiftdown`, `\Umathsubshiftdrop`, `\Umathsubsupshiftdown`, `\Umathsubsupvgap`, `\Umathsubtopmax`, `\Umathsupbottommin`, `\Umathsupshiftdrop`, `\Umathsupshiftup`, `\Umathsupsubbottommax`, `\Umathunderbarkern`, `\Umathunderbarrule`, `\Umathunderbarvgap`, `\Umathunderdelimiterbgap`, `\Umathunderdelimitervgap`, `\Umiddle`, `\Unosubscript`, `\Unosuperscript`, `\Uoverdelimiter`, `\Uright`, `\Uroot`, `\Uskewed`, `\Uskewedwithdelims`, `\Ustack`, `\Ustartdisplaymath`, `\Ustartmath`, `\Ustopdisplaymath`, `\Ustopmath`, `\Usubscript`, `\Usuperscript`, `\Uunderdelimiter`, `\Uvextensible`, `\alignmark`, `\automaticdiscretionary`, `\bodydir`, `\boundary`, `\boxdir`, `\boxdirection`, `\clearmarks`, `\crampeddisplaystyle`, `\crampedscriptscriptstyle`, `\crampedscriptstyle`, `\crampedtextstyle`, `\deferred`, `\dviextension`, `\dvifeedback`, `\dvivariable`, `\eTeXVersion`, `\eTeXglueshrinkorder`, `\eTeXgluestretchorder`, `\eTeXminorversion`, `\endlocalcontrol`, `\etoksapp`, `\etokspre`, `\explicitdiscretionary`, `\formatname`, `\gleaders`, `\gtoksapp`, `\gtokspre`, `\hjcode`, `\hpack`, `\hyphenationmin`, `\ifcondition`, `\immediateassigned`, `\immediateassignment`, `\insertht`, `\lastsavedboxresourceindex`, `\lastsavedimageresourceindex`, `\lastsavedimageresourcepages`, `\lastxpos`, `\lastypos`, `\leftghost`, `\letcharcode`, `\linedir`, `\localleftbox`, `\localrightbox`, `\luatexbanner`, `\luatexrevision`, `\mathdir`, `\mathoption`, `\mathstyle`, `\nohrule`, `\novrule`, `\pagedir`, `\pardir`, `\protrusionboundary`, `\rightghost`, `\saveboxresource`, `\savepos`, `\textdir`, `\toksapp`, `\tokspre`, `\tpack`, `\useboxresource`, `\useimageresource`, `\vpack`, `\wordboundary`, `\xtoksapp`, `\xtokspre` | [unsupported + diagnostic][builtins-2766] | Widens the mode |
| `\adjustspacing`, `\automatichyphenmode`, `\automatichyphenpenalty`, `\bodydirection`, `\breakafterdirmode`, `\compoundhyphenmode`, `\discretionaryligaturemode`, `\draftmode`, `\exceptionpenalty`, `\exhyphenchar`, `\explicithyphenpenalty`, `\firstvalidlanguage`, `\fixupboxesmode`, `\glyphdimensionsmode`, `\hyphenationbounds`, `\hyphenpenaltymode`, `\linedirection`, `\localbrokenpenalty`, `\localinterlinepenalty`, `\luacopyinputnodes`, `\mathdefaultsmode`, `\mathdelimitersmode`, `\mathdirection`, `\mathdisplayskipmode`, `\mathemptydisplaymode`, `\matheqdirmode`, `\matheqnogapstep`, `\mathflattenmode`, `\mathitalicsmode`, `\mathnolimitsmode`, `\mathpenaltiesmode`, `\mathrulesfam`, `\mathrulesmode`, `\mathrulethicknessmode`, `\mathscriptboxmode`, `\mathscriptcharmode`, `\mathscriptsmode`, `\mathsurroundmode`, `\mathsurroundskip`, `\nokerns`, `\noligs`, `\nospaces`, `\outputbox`, `\outputmode`, `\pagebottomoffset`, `\pagedirection`, `\pageheight`, `\pageleftoffset`, `\pagerightoffset`, `\pagetopoffset`, `\pagewidth`, `\pardirection`, `\postexhyphenchar`, `\posthyphenchar`, `\prebinoppenalty`, `\predisplaygapfactor`, `\preexhyphenchar`, `\prehyphenchar`, `\prerelpenalty`, `\protrudechars`, `\pxdimen`, `\shapemode`, `\suppressifcsnameerror`, `\suppresslongerror`, `\suppressmathparerror`, `\suppressoutererror`, `\suppressprimitiveerror`, `\textdirection`, `\tracingfonts`, `\variablefam` | [exact][builtins-2718] | Stored parameter table |
| `\aligntab` | [exact][builtins-2765] | `&`: ends the cell, or begins one between rows ([tex.web § 785](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15499)) |
| `\attribute`, `\attributedef`, `\expandglyphsinfont`, `\ignoreligaturesinfont`, `\lateluafunction`, `\luabytecode`, `\luabytecodecall`, `\luadef`, `\luafunction`, `\luafunctioncall` | [approximated][builtins-2933] | Scanned, not built |
| `\begincsname`, `\lastnamedcs` | [exact][builtins-2685] | [LuaTeX manual, "Macros"](https://ctan.org/pkg/luatex) |
| `\catcodetable`, `\initcatcodetable`, `\luaescapestring`, `\savecatcodetable` | [exact][builtins-3079] | Real string escape or catcode-table operation |
| `\copyfont`, `\setfontid` | [approximated][builtins-2917] | Stored and consumed by satex's own font and math-code tables. An operand satex cannot pin down leaves the entry, or the font the name means, unknown |
| `\csstring` | [approximated][builtins-2777] | Exact for a known operand. Widens when the token's meaning or a register's digits are unresolved |
| `\directlua`, `\latelua` | [approximated][builtins-3074] | Chunk runs for real where a Lua host is available. A failed or unavailable run is diagnosed and widened |
| `\fontid` | [exact][builtins-2942] | Real constant or stored name |
| `\glet` | [exact][builtins-2674] | [tex.web § 1221](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22838), including the two-token `\futurelet` lookahead |
| `\ifabsdim`, `\ifabsnum` | [exact][builtins-2820] | Computed from state satex already tracks (`eval_extra_condition`) |
| `\luatexversion` | [exact][builtins-2862] | Probed from the real `luatex --version` for this run, 124 without one |
| `\pdfextension`, `\pdfvariable` | [approximated][builtins-2758] | Manual's keywords are scanned exactly. No PDF is built, so the payload is recorded as an occurrence, not replayed |
| `\pdffeedback` | [approximated][builtins-2957] | pdfTeX's query of that name, or a number in the object table |
| `\saveimageresource` | [exact][builtins-2925] | File name reaches `observe::image` |
| `\scantextokens` | [exact][builtins-2688] | [eTeX manual § 3.9](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf). A capacity overflow (`MAX_IN_OPEN`) is diagnosed, not assumed away |

**746 of 950 primitives are modeled. The others end in a diagnostic.**

[builtins-2672]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2672
[builtins-2674]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2674
[builtins-2675]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2675
[builtins-2676]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2676
[builtins-2677]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2677
[builtins-2681]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2681
[builtins-2685]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2685
[builtins-2686]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2686
[builtins-2688]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2688
[builtins-2690]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2690
[builtins-2692]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2692
[builtins-2694]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2694
[builtins-2699]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2699
[builtins-2704]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2704
[builtins-2708]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2708
[builtins-2709]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2709
[builtins-2713]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2713
[builtins-2718]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2718
[builtins-2720]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2720
[builtins-2724]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2724
[builtins-2728]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2728
[builtins-2732]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2732
[builtins-2733]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2733
[builtins-2737]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2737
[builtins-2740]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2740
[builtins-2741]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2741
[builtins-2742]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2742
[builtins-2743]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2743
[builtins-2744]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2744
[builtins-2748]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2748
[builtins-2749]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2749
[builtins-2750]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2750
[builtins-2754]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2754
[builtins-2758]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2758
[builtins-2765]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2765
[builtins-2766]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2766
[builtins-2776]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2776
[builtins-2777]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2777
[builtins-2788]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2788
[builtins-2789]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2789
[builtins-2794]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2794
[builtins-2796]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2796
[builtins-2798]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2798
[builtins-2801]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2801
[builtins-2804]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2804
[builtins-2806]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2806
[builtins-2811]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2811
[builtins-2815]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2815
[builtins-2820]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2820
[builtins-2822]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2822
[builtins-2831]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2831
[builtins-2833]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2833
[builtins-2837]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2837
[builtins-2839]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2839
[builtins-2842]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2842
[builtins-2845]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2845
[builtins-2847]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2847
[builtins-2848]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2848
[builtins-2852]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2852
[builtins-2853]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2853
[builtins-2855]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2855
[builtins-2857]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2857
[builtins-2861]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2861
[builtins-2862]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2862
[builtins-2864]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2864
[builtins-2866]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2866
[builtins-2875]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2875
[builtins-2877]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2877
[builtins-2888]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2888
[builtins-2892]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2892
[builtins-2897]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2897
[builtins-2899]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2899
[builtins-2900]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2900
[builtins-2904]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2904
[builtins-2905]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2905
[builtins-2909]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2909
[builtins-2910]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2910
[builtins-2911]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2911
[builtins-2912]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2912
[builtins-2913]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2913
[builtins-2917]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2917
[builtins-2921]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2921
[builtins-2925]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2925
[builtins-2926]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2926
[builtins-2933]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2933
[builtins-2942]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2942
[builtins-2945]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2945
[builtins-2947]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2947
[builtins-2948]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2948
[builtins-2953]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2953
[builtins-2955]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2955
[builtins-2956]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2956
[builtins-2957]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2957
[builtins-2958]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2958
[builtins-2959]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2959
[builtins-2964]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2964
[builtins-2967]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2967
[builtins-2969]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2969
[builtins-2978]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2978
[builtins-2981]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2981
[builtins-2983]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2983
[builtins-2989]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2989
[builtins-2993]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2993
[builtins-2995]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2995
[builtins-2998]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L2998
[builtins-3000]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3000
[builtins-3001]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3001
[builtins-3005]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3005
[builtins-3017]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3017
[builtins-3019]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3019
[builtins-3024]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3024
[builtins-3029]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3029
[builtins-3037]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3037
[builtins-3038]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3038
[builtins-3042]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3042
[builtins-3053]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3053
[builtins-3054]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3054
[builtins-3055]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3055
[builtins-3063]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3063
[builtins-3074]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3074
[builtins-3079]: https://github.com/EagleoutIce/satex-analyzer/blob/main/src/engine/builtins.rs#L3079
