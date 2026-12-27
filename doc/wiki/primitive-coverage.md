<!-- generated from doc/src/wiki/primitive-coverage.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# Primitive coverage

Look a command up here if you want to know whether SaTeX can be trusted with it. The page lists every command that is built into TeX and how closely SaTeX follows it.

A **primitive** is a command built into the TeX engine, such as `\def`, `\advance` or `\pdfuniformdeviate`. The engines are TeX and its successors eTeX, pdfTeX, XeTeX and LuaTeX, and the successors add primitives of their own. Other commands, such as `\section`, are defined in TeX code by the LaTeX format and by packages. SaTeX runs macros from your installed files, but it has to imitate each primitive itself.

Each primitive is marked as one of these:

- **exact**: SaTeX does what the engine does.
- **approximated**: SaTeX allows more results than the engine has, and should never miss one (the [soundness invariant](domains.md#soundness-invariant)). The **how** column says what is left open.
- **unsupported + diagnostic**: SaTeX does not imitate it. It assumes that everything the primitive could change may have changed, and says so in a message in its output.

Some answers in the **how** column stand for many primitives:

- **stored parameter table**: a setting such as `\hsize` or `\tolerance`. SaTeX stores the value you assign and returns it when it is read.
- **scanned, not built**: SaTeX reads the arguments exactly. The effect is only on the typeset page or the PDF file, and SaTeX's analysis makes neither. `satex compile` makes the PDF with your installed LaTeX.
- **scanned, answer unknown**: SaTeX reads the arguments, but the answer needs something it does not have, such as the number of pages of a PDF or a clock. So the answer is unknown.
- **the font's real tables**: SaTeX reads the value from the installed font file (a TeX font metric file, TFM, or an OpenType font). It is unknown if the font or the table cannot be found.

The small lowered number after a primitive's name counts the test cases in which SaTeX's result was compared with what the real engine does, for example inside math, in an alignment, in an expanded definition or with a missing argument. The engine's result must be one of the results SaTeX allows. Where the primitive is marked exact, the two must be equal, except in test cases that are marked as allowing a wider answer. The [tests for each primitive](https://github.com/EagleoutIce/satex-analyzer/blob/main/tests/compliance/probes.txt), the [places they are tried in](https://github.com/EagleoutIce/satex-analyzer/blob/main/tests/compliance/contexts.txt) and the [pairs of primitives that are tried together](https://github.com/EagleoutIce/satex-analyzer/blob/main/tests/compliance/combinations.txt) are in the repository.

The primitives are defined in [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web), TeX's own source code (parts 24-49), in the the [eTeX manual](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf), the [pdfTeX manual](https://mirrors.ctan.org/systems/doc/pdftex/manual/pdftex-a.pdf), the [XeTeX reference](https://tug.org/xetex/) and the [LuaTeX manual](https://mirrors.ctan.org/systems/doc/luatex/luatex.pdf). This page is generated from SaTeX's source code (`crates/tex/src/engine/engines`, `crates/tex/src/engine/builtins`), and each word in the **fidelity** column links to the line that sets it. The [formal model](formal-semantics.md) states the rules in Lean, and [how SaTeX works](how-satex-works.md#4-execution) shows where primitives run. See [Abstract domains](domains.md) for how SaTeX stores values that it does not know, [Lints](lints.md) for the checks that use them and [ChkTeX coverage](../chktex-coverage.md) for a comparison with the LaTeX linter [ChkTeX](https://www.nongnu.org/chktex/).

## TeX82 & eTeX ✓

**All modeled**: 392 primitives, 232 of them exactly. Source: [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web) parts 24-49. eTeX is in every engine but Knuth's `tex` (`Engine::has_etex`), so its primitives are listed with TeX82's, not apart.

| primitives | fidelity | how |
| --- | --- | --- |
| `\ ` (control space) <sub>83</sub>, `\beginL` <sub>43</sub>, `\beginR` <sub>41</sub>, `\char` <sub>83</sub>, `\discretionary` <sub>83</sub>, `\endL` <sub>42</sub>, `\endR` <sub>41</sub>, `\hfil` <sub>64</sub>, `\hfill` <sub>62</sub>, `\hfilneg` <sub>63</sub>, `\hrule` <sub>94</sub>, `\hskip` <sub>93</sub>, `\hss` <sub>62</sub>, `\noboundary` <sub>83</sub>, `\vfil` <sub>64</sub>, `\vfill` <sub>62</sub>, `\vfilneg` <sub>63</sub>, `\vskip` <sub>94</sub>, `\vss` <sub>62</sub> | [exact][verdict-494] | Real item, appended to the list satex tracks |
| `\-` <sub>83</sub> | [exact][verdict-508] | [tex.web § 1117](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21396): a discretionary that breaks before the font's `\hyphenchar` |
| `\/` <sub>83</sub> | [exact][verdict-364] | [tex.web § 1113](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21365): a kern of the last character's italic correction, from the font's real tables |
| `\TeXXeTstate` <sub>16</sub>, `\abovedisplayshortskip` <sub>26</sub>, `\abovedisplayskip` <sub>25</sub>, `\adjdemerits` <sub>17</sub>, `\baselineskip` <sub>24</sub>, `\belowdisplayshortskip` <sub>24</sub>, `\belowdisplayskip` <sub>24</sub>, `\binoppenalty` <sub>17</sub>, `\boxmaxdepth` <sub>16</sub>, `\brokenpenalty` <sub>17</sub>, `\clubpenalty` <sub>17</sub>, `\day` <sub>17</sub>, `\deadcycles` <sub>17</sub>, `\defaulthyphenchar` <sub>17</sub>, `\defaultskewchar` <sub>17</sub>, `\delimiterfactor` <sub>17</sub>, `\delimitershortfall` <sub>16</sub>, `\displayindent` <sub>16</sub>, `\displaywidowpenalty` <sub>17</sub>, `\displaywidth` <sub>16</sub>, `\doublehyphendemerits` <sub>17</sub>, `\emergencystretch` <sub>16</sub>, `\endlinechar` <sub>17</sub>, `\errorcontextlines` <sub>17</sub>, `\escapechar` <sub>17</sub>, `\exhyphenpenalty` <sub>17</sub>, `\fam` <sub>17</sub>, `\finalhyphendemerits` <sub>17</sub>, `\floatingpenalty` <sub>17</sub>, `\globaldefs` <sub>17</sub>, `\hangafter` <sub>17</sub>, `\hangindent` <sub>15</sub>, `\hbadness` <sub>17</sub>, `\hfuzz` <sub>16</sub>, `\hoffset` <sub>16</sub>, `\holdinginserts` <sub>17</sub>, `\hsize` <sub>17</sub>, `\hyphenpenalty` <sub>17</sub>, `\insertpenalties` <sub>17</sub>, `\interactionmode` <sub>17</sub>, `\interlinepenalty` <sub>17</sub>, `\language` <sub>17</sub>, `\lastlinefit` <sub>17</sub>, `\lefthyphenmin` <sub>17</sub>, `\leftskip` <sub>26</sub>, `\linepenalty` <sub>17</sub>, `\lineskip` <sub>26</sub>, `\lineskiplimit` <sub>17</sub>, `\looseness` <sub>17</sub>, `\mag` <sub>17</sub>, `\mathsurround` <sub>17</sub>, `\maxdeadcycles` <sub>16</sub>, `\maxdepth` <sub>17</sub>, `\medmuskip` <sub>79</sub>, `\month` <sub>16</sub>, `\newlinechar` <sub>16</sub>, `\nulldelimiterspace` <sub>17</sub>, `\outputpenalty` <sub>16</sub>, `\overfullrule` <sub>17</sub>, `\pagedepth` <sub>17</sub>, `\pagefilllstretch` <sub>17</sub>, `\pagefillstretch` <sub>17</sub>, `\pagefilstretch` <sub>17</sub>, `\pagegoal` <sub>17</sub>, `\pageshrink` <sub>17</sub>, `\pagestretch` <sub>17</sub>, `\pagetotal` <sub>17</sub>, `\parfillskip` <sub>26</sub>, `\parindent` <sub>17</sub>, `\parskip` <sub>26</sub>, `\pausing` <sub>16</sub>, `\postdisplaypenalty` <sub>16</sub>, `\predisplaydirection` <sub>16</sub>, `\predisplaypenalty` <sub>16</sub>, `\predisplaysize` <sub>16</sub>, `\pretolerance` <sub>16</sub>, `\prevdepth` <sub>16</sub>, `\prevgraf` <sub>16</sub>, `\relpenalty` <sub>16</sub>, `\righthyphenmin` <sub>16</sub>, `\rightskip` <sub>26</sub>, `\savinghyphcodes` <sub>16</sub>, `\savingvdiscards` <sub>16</sub>, `\scriptspace` <sub>16</sub>, `\showboxbreadth` <sub>16</sub>, `\showboxdepth` <sub>16</sub>, `\spacefactor` <sub>16</sub>, `\spaceskip` <sub>26</sub>, `\splitmaxdepth` <sub>16</sub>, `\splittopskip` <sub>26</sub>, `\tabskip` <sub>26</sub>, `\thickmuskip` <sub>79</sub>, `\thinmuskip` <sub>79</sub>, `\time` <sub>16</sub>, `\tolerance` <sub>16</sub>, `\topskip` <sub>26</sub>, `\tracingassigns` <sub>16</sub>, `\tracingcommands` <sub>16</sub>, `\tracinggroups` <sub>16</sub>, `\tracingifs` <sub>16</sub>, `\tracinglostchars` <sub>16</sub>, `\tracingmacros` <sub>16</sub>, `\tracingnesting` <sub>16</sub>, `\tracingonline` <sub>16</sub>, `\tracingoutput` <sub>16</sub>, `\tracingpages` <sub>16</sub>, `\tracingparagraphs` <sub>16</sub>, `\tracingrestores` <sub>16</sub>, `\tracingscantokens` <sub>16</sub>, `\tracingstacklevels` <sub>16</sub>, `\tracingstats` <sub>16</sub>, `\uchyph` <sub>16</sub>, `\vbadness` <sub>16</sub>, `\vfuzz` <sub>16</sub>, `\voffset` <sub>16</sub>, `\vsize` <sub>16</sub>, `\widowpenalty` <sub>16</sub>, `\xspaceskip` <sub>26</sub>, `\year` <sub>16</sub> | [exact][verdict-101] | Stored parameter table |
| `\above` <sub>94</sub>, `\abovewithdelims` <sub>94</sub>, `\atop` <sub>84</sub>, `\atopwithdelims` <sub>84</sub>, `\over` <sub>84</sub>, `\overwithdelims` <sub>84</sub> | [approximated][verdict-357] | List so far becomes the numerator and the list starts afresh ([tex.web § 1181](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22252)). The fraction's size widens |
| `\accent` <sub>96</sub> | [exact][verdict-137] | [tex.web §§ 1123](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21488)–[1125](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21526) for TFM fonts: the accent box, its shift by the x-height, the kerns and the character after the assignments. Widens where the font, either character or what follows is not known |
| `\advance` <sub>85</sub>, `\divide` <sub>85</sub>, `\multiply` <sub>85</sub> | [approximated][verdict-96] | Exact for known operands. Interval arithmetic and [tex.web § 222](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L4513)'s zero default otherwise |
| `\afterassignment` <sub>96</sub>, `\aftergroup` <sub>79</sub>, `\begingroup` <sub>97</sub>, `\endgroup` <sub>97</sub> | [exact][verdict-82] | [tex.web §§ 1211](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22720), [1](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L95) (semi-simple groups, `\aftergroup`/`\afterassignment`) |
| `\badness` <sub>76</sub> | [approximated][verdict-229] | [tex.web § 646](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L12878) `last_badness` of the last box packed to a size. Unknown where its list's glue is not known |
| `\batchmode` <sub>60</sub>, `\errorstopmode` <sub>57</sub>, `\nonstopmode` <sub>60</sub>, `\scrollmode` <sub>60</sub> | [exact][verdict-361] | Sets `\interactionmode` |
| `\botmark` <sub>44</sub>, `\botmarks` <sub>44</sub>, `\firstmark` <sub>46</sub>, `\firstmarks` <sub>46</sub>, `\splitbotmark` <sub>46</sub>, `\splitbotmarks` <sub>46</sub>, `\splitfirstmark` <sub>47</sub>, `\splitfirstmarks` <sub>47</sub>, `\topmark` <sub>46</sub>, `\topmarks` <sub>46</sub> | [approximated][verdict-445] | Scanned, answer unknown |
| `\box` <sub>84</sub>, `\chardef` <sub>93</sub>, `\count` <sub>98</sub>, `\countdef` <sub>93</sub>, `\dimen` <sub>95</sub>, `\dimendef` <sub>93</sub>, `\mathchardef` <sub>93</sub>, `\muskip` <sub>85</sub>, `\muskipdef` <sub>93</sub>, `\skip` <sub>95</sub>, `\skipdef` <sub>93</sub>, `\toks` <sub>86</sub>, `\toksdef` <sub>93</sub> | [approximated][verdict-87] | Exact for a known register index. An unknown index joins the value into every register it could name (`weaken_registers`) |
| `\catcode` <sub>79</sub> | [approximated][verdict-107] | Exact for one known character and category. Through an unknown character or value (`unknown-catcode`) each character it may name keeps its category or takes one it may be given, structural ones included. The reader splits the path on such a character |
| `\cleaders` <sub>75</sub>, `\leaders` <sub>73</sub>, `\xleaders` <sub>73</sub> | [approximated][verdict-465] | Box or rule is scanned exactly. [tex.web § 1078](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20920)'s repeated copies are not laid out, since satex tracks natural size, not a page |
| `\closein` <sub>84</sub>, `\openin` <sub>84</sub>, `\read` <sub>71</sub> | [approximated][verdict-92] | [tex.web § 1351](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L24696). Exact for a known stream number. One satex cannot pin down leaves every stream's state unknown |
| `\closeout` <sub>79</sub>, `\openout` <sub>76</sub> | [approximated][verdict-370] | Tracks the stream state a later `\input` of the written file reads back. A stream number satex cannot pin down widens every stream |
| `\clubpenalties` <sub>58</sub>, `\displaywidowpenalties` <sub>57</sub>, `\interlinepenalties` <sub>59</sub>, `\parshape` <sub>78</sub>, `\widowpenalties` <sub>59</sub> | [approximated][verdict-298] | Table satex stores and reads back exactly for a known entry. One it cannot pin down widens every entry the write may have reached |
| `\copy` <sub>83</sub>, `\hbox` <sub>93</sub>, `\vbox` <sub>94</sub>, `\vcenter` <sub>83</sub>, `\vtop` <sub>94</sub> | [exact][verdict-522] | Real box machinery |
| `\cr` <sub>22</sub>, `\crcr` <sub>22</sub>, `\omit` <sub>23</sub>, `\overline` <sub>23</sub>, `\span` <sub>22</sub>, `\underline` <sub>21</sub> | [approximated][verdict-312] | No operand. The size of what `\span` or `\overline`/`\underline` builds is widened, not computed |
| `\csname` <sub>78</sub> | [approximated][verdict-64] | Exact once the name is resolved. A bounded join of candidate meanings when it is built from unknown digits (`one_of_names`) |
| `\currentgrouplevel` <sub>79</sub>, `\currentgrouptype` <sub>79</sub>, `\eTeXversion` <sub>77</sub>, `\inputlineno` <sub>77</sub> | [exact][verdict-234] | Read from state satex already tracks |
| `\currentifbranch` <sub>79</sub>, `\currentiflevel` <sub>79</sub>, `\currentiftype` <sub>79</sub> | [approximated][verdict-237] | Exact once the conditional stack has settled. Unknown while a branch is undecided |
| `\def` <sub>78</sub>, `\edef` <sub>78</sub>, `\gdef` <sub>78</sub>, `\xdef` <sub>78</sub> | [exact][verdict-55] | [tex.web § 476](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9357). An unterminated definition is diagnosed, not read past the file's end |
| `\delcode` <sub>93</sub>, `\lccode` <sub>93</sub>, `\mathcode` <sub>93</sub>, `\sfcode` <sub>93</sub>, `\uccode` <sub>93</sub> | [approximated][verdict-111] | Exact for one known character and code. Through an unknown character or value (`unknown-char-code`) each entry it may name holds its old code or the new, read back as that set |
| `\delimiter` <sub>23</sub>, `\mark` <sub>27</sub>, `\marks` <sub>84</sub>, `\mathaccent` <sub>24</sub>, `\mathchar` <sub>23</sub>, `\radical` <sub>25</sub>, `\showbox` <sub>25</sub>, `\showtokens` <sub>29</sub> | [approximated][verdict-390] | Scanned, not built |
| `\detokenize` <sub>64</sub>, `\meaning` <sub>74</sub>, `\number` <sub>95</sub>, `\romannumeral` <sub>75</sub>, `\string` <sub>74</sub>, `\the` <sub>91</sub> | [approximated][verdict-161] | Exact for a known operand. Widens when the token's meaning or a register's digits are unresolved |
| `\dimexpr` <sub>86</sub>, `\glueexpr` <sub>86</sub>, `\muexpr` <sub>76</sub>, `\numexpr` <sub>76</sub> | [exact][verdict-131] | [eTeX manual § 3.5](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf) |
| `\displaylimits` <sub>84</sub>, `\limits` <sub>84</sub>, `\nolimits` <sub>84</sub> | [approximated][verdict-321] | No operand. Where the scripts go is not followed, so the formula's size widens |
| `\displaystyle` <sub>33</sub>, `\scriptscriptstyle` <sub>34</sub>, `\scriptstyle` <sub>35</sub>, `\textstyle` <sub>35</sub> | [approximated][verdict-478] | [tex.web § 1171](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22139): the style of the atoms after it in inline math. Scripts in display style widen |
| `\dp` <sub>94</sub>, `\ht` <sub>94</sub>, `\wd` <sub>94</sub> | [approximated][verdict-281] | Round-trips through the register consistently. The box behind it is never built |
| `\dump` <sub>1</sub>, `\end` <sub>1</sub> | [exact][verdict-125] | [tex.web § 1054](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20477) (`its_all_over`) |
| `\eTeXrevision` <sub>75</sub>, `\fontname` <sub>75</sub> | [exact][verdict-407] | Real constant or stored name |
| `\else` <sub>79</sub>, `\fi` <sub>79</sub>, `\or` <sub>78</sub> | [exact][verdict-75] | [tex.web § 510](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9892), including `insert_relax` for an else or fi met mid-test |
| `\endcsname` <sub>79</sub> | [exact][verdict-68] | [LuaTeX manual, "Macros"](https://ctan.org/pkg/luatex) |
| `\endinput` <sub>52</sub> | [exact][verdict-124] | [tex.web § 362](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7563): under an undecided conditional each path ends its own file |
| `\eqno` <sub>85</sub>, `\leqno` <sub>85</sub> | [approximated][verdict-454] | Opens the equation number. The display's placement ([tex.web § 1199](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22500)) is widened |
| `\errhelp` <sub>19</sub>, `\everycr` <sub>19</sub>, `\everydisplay` <sub>18</sub>, `\everyeof` <sub>18</sub>, `\everyhbox` <sub>18</sub>, `\everyjob` <sub>18</sub>, `\everymath` <sub>19</sub>, `\everypar` <sub>19</sub>, `\everyvbox` <sub>19</sub>, `\output` <sub>19</sub> | [approximated][verdict-103] | Stored parameter table, but setting any `\every…` list widens the dimensions of boxes that were already packed before it was read |
| `\errmessage` <sub>80</sub>, `\message` <sub>79</sub> | [exact][verdict-126] | [tex.web § 1279](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23541) |
| `\expandafter` <sub>75</sub> | [exact][verdict-59] | [tex.web § 367](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7681) |
| `\font` <sub>79</sub> | [exact][verdict-91] | [tex.web § 1257](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23346) (`\font`) |
| `\fontchardp` <sub>76</sub>, `\fontcharht` <sub>77</sub>, `\fontcharic` <sub>76</sub> | [approximated][verdict-249] | Exact for a TFM font ([etex_man § 3.10](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf)). A native font's height, depth and italic correction are not read, so it widens to Unknown |
| `\fontcharwd` <sub>77</sub> | [exact][verdict-248] | TFM's or a native font's real glyph advance |
| `\fontdimen` <sub>90</sub>, `\hyphenchar` <sub>93</sub>, `\skewchar` <sub>93</sub> | [approximated][verdict-116] | Reads the stored font table. A read past the last-loaded font's dimensions is discarded, matching [tex.web § 580](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L11284)'s own recovery. An entry satex cannot pin down widens every one it may name |
| `\futurelet` <sub>79</sub>, `\let` <sub>79</sub> | [exact][verdict-57] | [tex.web § 1221](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22838), including the two-token `\futurelet` lookahead |
| `\global` <sub>97</sub>, `\immediate` <sub>79</sub>, `\long` <sub>79</sub>, `\outer` <sub>79</sub>, `\protected` <sub>79</sub> | [exact][verdict-58] | [tex.web § 1211](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22720) |
| `\glueshrink` <sub>92</sub>, `\glueshrinkorder` <sub>91</sub>, `\gluestretch` <sub>92</sub>, `\gluestretchorder` <sub>91</sub>, `\gluetomu` <sub>92</sub>, `\mutoglue` <sub>82</sub> | [exact][verdict-246] | Computed from a known glue spec |
| `\halign` <sub>82</sub>, `\valign` <sub>81</sub> | [approximated][verdict-514] | Cells set by their templates ([tex.web §§ 777](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15367)–[791](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15592)), `\valign` size unknown |
| `\hyphenation` <sub>83</sub>, `\patterns` <sub>83</sub> | [exact][verdict-334] | Stored for `\language` |
| `\if` <sub>69</sub>, `\ifcat` <sub>69</sub> | [approximated][verdict-188] | Exact for known characters. Undecided when either operand is an unresolved character |
| `\ifcase` <sub>92</sub> | [approximated][verdict-191] | [tex.web § 509](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9875). Every arm is analyzed as its own path when the selector is unknown |
| `\ifcsname` <sub>69</sub> | [exact][verdict-183] | Builds the name and looks it up |
| `\ifdefined` <sub>78</sub> | [approximated][verdict-181] | Exact for a known name. Narrowed by which names could still be undefined otherwise |
| `\ifdim` <sub>89</sub>, `\ifnum` <sub>92</sub>, `\ifodd` <sub>83</sub> | [approximated][verdict-185] | Exact for known operands. Narrows the interval on each branch otherwise |
| `\ifeof` <sub>84</sub> | [approximated][verdict-193] | Satex resolves the real file, so end-of-file is known for a known stream number. One it cannot pin down leaves the test undecided |
| `\iffalse` <sub>68</sub>, `\iftrue` <sub>79</sub> | [exact][verdict-175] | Constant |
| `\iffontchar` <sub>68</sub> | [exact][verdict-210] | [eTeX manual § 3.10](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf): read from the font's real character table |
| `\ifhbox` <sub>84</sub>, `\ifvbox` <sub>73</sub>, `\ifvoid` <sub>73</sub> | [approximated][verdict-202] | Exact for a known box state (void, `\hbox`, `\vbox`). Undecided once the register is Unknown |
| `\ifhmode` <sub>68</sub>, `\ifinner` <sub>79</sub>, `\ifmmode` <sub>68</sub>, `\ifvmode` <sub>79</sub> | [approximated][verdict-198] | Decided from the mode satex tracks through the run. Open groups the run couldn't follow leave it undecided |
| `\ifx` <sub>68</sub> | [approximated][verdict-176] | Exact for known meanings ([tex.web § 507](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9840)'s `original` handles a redefined primitive). Member-by-member across a set of possible meanings otherwise, decided only when they agree |
| `\ignorespaces` <sub>79</sub> | [exact][verdict-133] | [tex.web § 1045](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20377) |
| `\indent` <sub>79</sub>, `\lower` <sub>93</sub>, `\moveleft` <sub>93</sub>, `\moveright` <sub>93</sub>, `\noindent` <sub>79</sub>, `\par` <sub>79</sub>, `\raise` <sub>93</sub> | [exact][verdict-457] | [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web)'s own mode-transition rules |
| `\input` <sub>70</sub> | [exact][verdict-123] | [tex.web § 537](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L10365) (`\input`) |
| `\insert` <sub>94</sub>, `\vadjust` <sub>94</sub> | [approximated][verdict-471] | Opens the insert's own list. Not told apart from the vertical list around it |
| `\jobname` <sub>75</sub> | [exact][verdict-160] | Run's real main file name |
| `\kern` <sub>94</sub>, `\mkern` <sub>84</sub> | [approximated][verdict-540] | `\kern` is exact. `\mkern` in math units of the formula's style ([tex.web § 717](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14117)). Unknown where the formula is not followed |
| `\lastbox` <sub>94</sub> | [approximated][verdict-523] | Real box machinery for the one box of a vertical list. A box taken from a horizontal list widens |
| `\lastkern` <sub>76</sub>, `\lastpenalty` <sub>76</sub>, `\lastskip` <sub>76</sub> | [approximated][verdict-223] | Reads the tail of the list satex tracks. Unknown once the tail itself is |
| `\lastnodetype` <sub>76</sub> | [approximated][verdict-225] | Reads the tail of the list: a character, a ligature, glue, a kern or a penalty, and -1 for the empty main list (etex.ch). Unknown otherwise |
| `\left` <sub>84</sub>, `\middle` <sub>84</sub>, `\right` <sub>84</sub> | [approximated][verdict-482] | Math left group is kept ([tex.web § 1191](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22367)). The size of the list it delimits widens |
| `\lowercase` <sub>78</sub>, `\uppercase` <sub>78</sub> | [exact][verdict-115] | [tex.web § 1288](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23608). Widens a code an unknown token was assigned |
| `\mathbin` <sub>34</sub>, `\mathclose` <sub>31</sub>, `\mathinner` <sub>30</sub>, `\mathop` <sub>30</sub>, `\mathopen` <sub>33</sub>, `\mathord` <sub>34</sub>, `\mathpunct` <sub>35</sub>, `\mathrel` <sub>35</sub> | [approximated][verdict-316] | Sets the class of the next atom, whose size and spacing are followed. An operator whose nucleus is a list widens ([tex.web § 749](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14663) centres a one-character list) |
| `\mathchoice` <sub>83</sub> | [exact][verdict-477] | [tex.web § 1172](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22146): opens all four styles in sequence |
| `\mskip` <sub>84</sub> | [approximated][verdict-548] | `\mskip` in math units of the formula's style ([tex.web §§ 716](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14093), [732](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14391)). Unknown where the formula is not followed |
| `\noalign` <sub>94</sub> | [approximated][verdict-474] | Cells set by their templates ([tex.web §§ 777](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15367)–[791](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15592)), `\valign` size unknown |
| `\noexpand` <sub>76</sub> | [exact][verdict-60] | [tex.web §§ 367](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7681), [358](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7503) |
| `\nonscript` <sub>84</sub> | [approximated][verdict-352] | Glue of no size in math ([tex.web § 1171](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22139)). Script styles, which cancel the next glue, widen |
| `\nullfont` <sub>76</sub> | [exact][verdict-120] | [tex.web § 1217](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22811): selecting a font is a local assignment |
| `\pagediscards` <sub>85</sub>, `\splitdiscards` <sub>94</sub> | [approximated][verdict-509] | etex.ch: the items the page builder or `\vsplit` discarded while `\savingvdiscards` was positive. Unknown where those are not known |
| `\parshapedimen` <sub>76</sub>, `\parshapeindent` <sub>77</sub>, `\parshapelength` <sub>77</sub> | [exact][verdict-253] | Read from the stored `\parshape` |
| `\penalty` <sub>96</sub> | [exact][verdict-539] | Penalty is appended as scanned |
| `\readline` <sub>71</sub> | [approximated][verdict-378] | [eTeX manual § 3.2](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf), including the terminal-fatal case. A stream number satex cannot pin down gives an unknown line and does not end the job |
| `\relax` <sub>79</sub> | [exact][verdict-132] | [tex.web § 1211](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22720) |
| `\scantokens` <sub>80</sub> | [exact][verdict-71] | [eTeX manual § 3.9](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf). A capacity overflow (`max_in_open`) is diagnosed, not assumed away |
| `\scriptfont` <sub>79</sub>, `\scriptscriptfont` <sub>79</sub>, `\textfont` <sub>79</sub> | [approximated][verdict-374] | Stored and consumed by satex's own font and math-code tables. An operand satex cannot pin down leaves the entry, or the font the name means, unknown |
| `\setbox` <sub>83</sub> | [exact][verdict-369] | Forwarded to the real box-scanning path |
| `\setlanguage` <sub>83</sub> | [exact][verdict-356] | Whatsit in horizontal mode, an illegal case elsewhere ([tex.web § 1377](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L24970)) |
| `\shipout` <sub>83</sub> | [exact][verdict-469] | Removes the box from the list, [tex.web § 1073](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20853)'s own effect on it |
| `\show` <sub>79</sub> | [exact][verdict-362] | `\show` |
| `\showgroups` <sub>83</sub>, `\showifs` <sub>83</sub>, `\showlists` <sub>83</sub> | [exact][verdict-363] | No operand. What it shows goes to the log alone ([tex.web § 1293](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23663)) |
| `\showthe` <sub>97</sub> | [exact][verdict-368] | `\showthe` |
| `\special` <sub>84</sub> | [approximated][verdict-145] | Manual's keywords are scanned exactly. No PDF is built, so the payload is recorded as an occurrence, not replayed |
| `\unexpanded` <sub>64</sub> | [exact][verdict-69] | [eTeX manual § 3.4](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf) |
| `\unhbox` <sub>84</sub>, `\unhcopy` <sub>84</sub>, `\unvbox` <sub>85</sub>, `\unvcopy` <sub>85</sub> | [approximated][verdict-496] | Void register adds nothing. A real one becomes Unknown, since its content is not tracked once boxed |
| `\unkern` <sub>83</sub>, `\unpenalty` <sub>83</sub>, `\unskip` <sub>83</sub> | [exact][verdict-538] | `\unskip`, `\unkern` and `\unpenalty` remove the real tail item |
| `\unless` <sub>79</sub> | [approximated][verdict-77] | etex.ch. Exact before a conditional. Before a name of unknown meaning the conditional it may open is left undecided |
| `\vrule` <sub>95</sub> | [approximated][verdict-459] | Real rule item in a horizontal list, but a `\vrule` met in a vertical list starts a paragraph and widens the enclosing box's dimensions rather than answering them exactly |
| `\vsplit` <sub>94</sub> | [approximated][verdict-527] | [tex.web §§ 970](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L18896)–[979](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19081) on a recorded list, and a void register stays void. A list not recorded splits into parts of unknown size |
| `\write` <sub>79</sub> | [approximated][verdict-127] | `\immediate\write` is exact. A deferred `\write`'s text is recorded unexpanded, since satex never reaches shipout to expand it |

## pdfTeX extensions ✓

**All modeled**: 162 primitives, 82 of them exactly. Source: the [pdfTeX manual, "Primitives"](https://ctan.org/pkg/pdftex).

| primitives | fidelity | how |
| --- | --- | --- |
| `\efcode` <sub>31</sub>, `\knaccode` <sub>30</sub>, `\knbccode` <sub>30</sub>, `\knbscode` <sub>30</sub>, `\lpcode` <sub>31</sub>, `\rpcode` <sub>31</sub>, `\shbscode` <sub>32</sub>, `\stbscode` <sub>32</sub>, `\tagcode` <sub>76</sub> | [approximated][verdict-116] | Reads the stored font table. A read past the last-loaded font's dimensions is discarded, matching [tex.web § 580](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L11284)'s own recovery. An entry satex cannot pin down widens every one it may name |
| `\expanded` <sub>64</sub> | [exact][verdict-73] | Interface3, "Selecting tokens", and [pdfTeX manual, "\expanded"](https://ctan.org/pkg/pdftex) |
| `\ifincsname` <sub>68</sub>, `\ifpdfabsdim` <sub>88</sub>, `\ifpdfabsnum` <sub>91</sub>, `\ifpdfprimitive` <sub>71</sub> | [exact][verdict-207] | Computed from state satex already tracks (`eval_extra_condition`) |
| `\ignoreprimitiveerror` <sub>17</sub>, `\partokencontext` <sub>16</sub>, `\pdfadjustinterwordglue` <sub>16</sub>, `\pdfadjustspacing` <sub>16</sub>, `\pdfappendkern` <sub>16</sub>, `\pdfcompresslevel` <sub>16</sub>, `\pdfdecimaldigits` <sub>16</sub>, `\pdfdestmargin` <sub>17</sub>, `\pdfdraftmode` <sub>16</sub>, `\pdfeachlinedepth` <sub>17</sub>, `\pdfeachlineheight` <sub>17</sub>, `\pdffirstlineheight` <sub>17</sub>, `\pdfforcepagebox` <sub>16</sub>, `\pdfgamma` <sub>16</sub>, `\pdfgentounicode` <sub>16</sub>, `\pdfhorigin` <sub>17</sub>, `\pdfignoreddimen` <sub>17</sub>, `\pdfimageapplygamma` <sub>16</sub>, `\pdfimagegamma` <sub>16</sub>, `\pdfimagehicolor` <sub>16</sub>, `\pdfimageresolution` <sub>16</sub>, `\pdfinclusioncopyfonts` <sub>16</sub>, `\pdfinclusionerrorlevel` <sub>15</sub>, `\pdfinfoomitdate` <sub>15</sub>, `\pdflastlinedepth` <sub>17</sub>, `\pdflinkmargin` <sub>17</sub>, `\pdfmajorversion` <sub>15</sub>, `\pdfminorversion` <sub>16</sub>, `\pdfmovechars` <sub>16</sub>, `\pdfobjcompresslevel` <sub>16</sub>, `\pdfomitcharset` <sub>16</sub>, `\pdfomitinfodict` <sub>16</sub>, `\pdfomitprocset` <sub>16</sub>, `\pdfoptionalwaysusepdfpagebox` <sub>16</sub>, `\pdfoptionpdfinclusionerrorlevel` <sub>16</sub>, `\pdfoptionpdfminorversion` <sub>16</sub>, `\pdfoutput` <sub>16</sub>, `\pdfpagebox` <sub>16</sub>, `\pdfpageheight` <sub>17</sub>, `\pdfpagewidth` <sub>17</sub>, `\pdfpkresolution` <sub>16</sub>, `\pdfprependkern` <sub>16</sub>, `\pdfprotrudechars` <sub>16</sub>, `\pdfptexuseunderscore` <sub>16</sub>, `\pdfpxdimen` <sub>17</sub>, `\pdfsuppressptexinfo` <sub>16</sub>, `\pdfsuppresswarningdupdest` <sub>16</sub>, `\pdfsuppresswarningdupmap` <sub>16</sub>, `\pdfsuppresswarningpagegroup` <sub>16</sub>, `\pdfthreadmargin` <sub>16</sub>, `\pdftracingfonts` <sub>16</sub>, `\pdfuniqueresname` <sub>16</sub>, `\pdfvorigin` <sub>16</sub>, `\showstream` <sub>16</sub>, `\synctex` <sub>16</sub> | [exact][verdict-101] | Stored parameter table |
| `\leftmarginkern` <sub>70</sub>, `\pdfcreationdate` <sub>75</sub>, `\pdfinsertht` <sub>75</sub>, `\pdflastmatch` <sub>75</sub>, `\pdfmatch` <sub>63</sub>, `\pdfnormaldeviate` <sub>76</sub>, `\pdfpageref` <sub>63</sub>, `\pdftexbanner` <sub>75</sub>, `\pdfuniformdeviate` <sub>75</sub>, `\pdfxformname` <sub>54</sub>, `\pdfximagebbox` <sub>55</sub>, `\rightmarginkern` <sub>70</sub> | [approximated][verdict-445] | Scanned, answer unknown |
| `\letterspacefont` <sub>67</sub>, `\pdfcopyfont` <sub>79</sub> | [approximated][verdict-374] | Stored and consumed by satex's own font and math-code tables. An operand satex cannot pin down leaves the entry, or the font the name means, unknown |
| `\partokenname` <sub>75</sub> | [exact][verdict-362] | `\show` |
| `\pdfannot` <sub>94</sub>, `\pdfcatalog` <sub>84</sub>, `\pdfdest` <sub>72</sub>, `\pdffontattr` <sub>72</sub>, `\pdfglyphtounicode` <sub>73</sub>, `\pdfincludechars` <sub>72</sub>, `\pdfinfo` <sub>26</sub>, `\pdfmapfile` <sub>26</sub>, `\pdfmapline` <sub>25</sub>, `\pdfnames` <sub>26</sub>, `\pdfoutline` <sub>72</sub>, `\pdfrefobj` <sub>20</sub>, `\pdfrefxform` <sub>20</sub>, `\pdfrefximage` <sub>32</sub>, `\pdfsetmatrix` <sub>25</sub>, `\pdfsetrandomseed` <sub>36</sub>, `\pdfsnapy` <sub>92</sub>, `\pdfsnapycomp` <sub>38</sub>, `\pdfspacefont` <sub>27</sub>, `\pdfstartlink` <sub>56</sub>, `\pdfstartthread` <sub>56</sub>, `\pdfthread` <sub>72</sub>, `\pdftrailer` <sub>27</sub>, `\pdftrailerid` <sub>28</sub> | [approximated][verdict-390] | Scanned, not built |
| `\pdfcolorstack` <sub>84</sub> | [approximated][verdict-383] | Operation and stack id are tracked. The color text itself is a recorded occurrence, not replayed |
| `\pdfcolorstackinit` <sub>64</sub> | [approximated][verdict-435] | `\pdfcolorstackinit` hands out the next color stack number, widened rather than counted exactly. The color text is a recorded occurrence, not replayed |
| `\pdfelapsedtime` <sub>22</sub>, `\pdfrandomseed` <sub>76</sub> | [approximated][verdict-256] | Genuinely unknowable without the real engine's clock or RNG. Widens to Unknown |
| `\pdfendlink` <sub>22</sub>, `\pdfendthread` <sub>26</sub>, `\pdfrestore` <sub>25</sub>, `\pdfsave` <sub>26</sub>, `\pdfsavepos` <sub>38</sub>, `\pdfsnaprefpoint` <sub>36</sub> | [exact][verdict-351] | No operand, a whatsit on the current list |
| `\pdfescapehex` <sub>65</sub>, `\pdfescapename` <sub>64</sub>, `\pdfescapestring` <sub>64</sub>, `\pdfstrcmp` <sub>63</sub>, `\pdfunescapehex` <sub>65</sub> | [exact][verdict-410] | Manual's own algorithm, run for real |
| `\pdffakespace` <sub>23</sub>, `\pdfinterwordspaceoff` <sub>23</sub>, `\pdfinterwordspaceon` <sub>23</sub>, `\pdfrunninglinkoff` <sub>23</sub>, `\pdfrunninglinkon` <sub>21</sub> | [approximated][verdict-312] | No operand. The size of what `\span` or `\overline`/`\underline` builds is widened, not computed |
| `\pdffiledump` <sub>65</sub>, `\pdfmdfivesum` <sub>65</sub> | [exact][verdict-412] | Reads the real file |
| `\pdffilemoddate` <sub>64</sub> | [approximated][verdict-418] | Form of a date, its digits unknown: satex does not read file modification times |
| `\pdffilesize` <sub>65</sub> | [approximated][verdict-413] | Project file's size: only whether it is empty, so an edit leaves what was read before standing |
| `\pdffontexpand` <sub>71</sub> | [approximated][verdict-339] | Its limits are read. Stretching glyphs on a line is not followed |
| `\pdffontname` <sub>62</sub>, `\pdffontobjnum` <sub>62</sub> | [approximated][verdict-434] | Widens to Unknown. No PDF font object is built |
| `\pdffontsize` <sub>63</sub> | [exact][verdict-421] | Font's real design size |
| `\pdflastannot` <sub>25</sub>, `\pdflastlink` <sub>25</sub>, `\pdflastobj` <sub>24</sub>, `\pdflastxform` <sub>23</sub>, `\pdflastximage` <sub>22</sub>, `\pdflastximagecolordepth` <sub>24</sub>, `\pdflastximagepages` <sub>24</sub>, `\pdflastxpos` <sub>25</sub>, `\pdflastypos` <sub>76</sub>, `\pdfretval` <sub>25</sub> | [approximated][verdict-258] | Assumed 0 (`analysis.assume_positions`, `position-assumed`), else Unknown: the page builder places marks |
| `\pdfliteral` <sub>84</sub>, `\pdfobj` <sub>76</sub> | [approximated][verdict-145] | Manual's keywords are scanned exactly. No PDF is built, so the payload is recorded as an occurrence, not replayed |
| `\pdfnobuiltintounicode` <sub>72</sub>, `\pdfnoligatures` <sub>84</sub> | [approximated][verdict-335] | Font is read. Without its ligatures (`\ignoreligaturesinfont`, `\pdfnoligatures`) its text has no known size |
| `\pdfpageattr` <sub>19</sub>, `\pdfpageresources` <sub>19</sub>, `\pdfpagesattr` <sub>19</sub>, `\pdfpkmode` <sub>19</sub> | [approximated][verdict-103] | Stored parameter table, but setting any `\every…` list widens the dimensions of boxes that were already packed before it was read |
| `\pdfprimitive` <sub>74</sub> | [exact][verdict-440] | Re-injects the frozen meaning for normal expansion to re-process, as `\pdfprimitive` does |
| `\pdfresettimer` <sub>83</sub> | [exact][verdict-311] | No operand, no effect |
| `\pdfshellescape` <sub>77</sub> | [exact][verdict-254] | Configuration's own setting |
| `\pdftexrevision` <sub>76</sub> | [exact][verdict-407] | Real constant or stored name |
| `\pdftexversion` <sub>77</sub> | [exact][verdict-234] | Read from state satex already tracks |
| `\pdfxform` <sub>80</sub> | [approximated][verdict-346] | Takes the box. Its size is kept in LuaTeX, its object number is unknown |
| `\pdfximage` <sub>64</sub> | [exact][verdict-382] | File name reaches `observe::image` |
| `\quitvmode` <sub>79</sub> | [exact][verdict-457] | [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web)'s own mode-transition rules |

## XeTeX extensions ✓

**All modeled**: 94 primitives, 24 of them exactly. Source: the [XeTeX reference](https://tug.org/xetex/).

| primitives | fidelity | how |
| --- | --- | --- |
| `\Uchar` <sub>76</sub>, `\Ucharcat` <sub>76</sub> | [exact][verdict-420] | [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web), eTeX and XeTeX's character and category-code construction rules |
| `\Udelcode` <sub>79</sub>, `\Udelcodenum` <sub>93</sub>, `\Umathcode` <sub>79</sub>, `\Umathcodenum` <sub>93</sub>, `\XeTeXcharclass` <sub>79</sub>, `\XeTeXdelcode` <sub>79</sub>, `\XeTeXdelcodenum` <sub>93</sub>, `\XeTeXinterchartoks` <sub>80</sub>, `\XeTeXmathcode` <sub>79</sub>, `\XeTeXmathcodenum` <sub>93</sub> | [approximated][verdict-298] | Table satex stores and reads back exactly for a known entry. One it cannot pin down widens every entry the write may have reached |
| `\Udelimiter` <sub>44</sub>, `\Umathaccent` <sub>84</sub>, `\Umathchar` <sub>44</sub>, `\Umathcharnum` <sub>57</sub>, `\XeTeXdefaultencoding` <sub>79</sub>, `\XeTeXdelimiter` <sub>42</sub>, `\XeTeXinputencoding` <sub>78</sub>, `\XeTeXlinebreaklocale` <sub>84</sub>, `\XeTeXmathaccent` <sub>84</sub>, `\XeTeXmathchar` <sub>42</sub>, `\XeTeXmathcharnum` <sub>55</sub>, `\XeTeXpdffile` <sub>84</sub>, `\XeTeXpicfile` <sub>84</sub>, `\setrandomseed` <sub>37</sub> | [approximated][verdict-390] | Scanned, not built |
| `\Umathchardef` <sub>79</sub>, `\Umathcharnumdef` <sub>93</sub>, `\XeTeXmathchardef` <sub>79</sub>, `\XeTeXmathcharnumdef` <sub>93</sub> | [approximated][verdict-374] | Stored and consumed by satex's own font and math-code tables. An operand satex cannot pin down leaves the entry, or the font the name means, unknown |
| `\Uradical` <sub>84</sub>, `\XeTeXradical` <sub>84</sub> | [approximated][verdict-329] | `\radical` with no large variant. A slot no TFM font has widens the size |
| `\XeTeXOTcountfeatures` <sub>76</sub>, `\XeTeXOTcountlanguages` <sub>76</sub>, `\XeTeXOTcountscripts` <sub>77</sub>, `\XeTeXOTfeaturetag` <sub>76</sub>, `\XeTeXOTlanguagetag` <sub>76</sub>, `\XeTeXOTscripttag` <sub>77</sub>, `\XeTeXcharglyph` <sub>76</sub>, `\XeTeXcountfeatures` <sub>76</sub>, `\XeTeXcountglyphs` <sub>77</sub>, `\XeTeXcountselectors` <sub>76</sub>, `\XeTeXcountvariations` <sub>76</sub>, `\XeTeXfeaturecode` <sub>76</sub>, `\XeTeXfindfeaturebyname` <sub>76</sub>, `\XeTeXfindselectorbyname` <sub>76</sub>, `\XeTeXfindvariationbyname` <sub>76</sub>, `\XeTeXfirstfontchar` <sub>77</sub>, `\XeTeXfonttype` <sub>77</sub>, `\XeTeXglyphbounds` <sub>76</sub>, `\XeTeXglyphindex` <sub>76</sub>, `\XeTeXisdefaultselector` <sub>76</sub>, `\XeTeXisexclusivefeature` <sub>76</sub>, `\XeTeXlastfontchar` <sub>77</sub>, `\XeTeXselectorcode` <sub>76</sub>, `\XeTeXvariation` <sub>76</sub>, `\XeTeXvariationdefault` <sub>76</sub>, `\XeTeXvariationmax` <sub>76</sub>, `\XeTeXvariationmin` <sub>76</sub> | [approximated][verdict-270] | Font's real tables |
| `\XeTeXdashbreakstate` <sub>16</sub>, `\XeTeXgenerateactualtext` <sub>16</sub>, `\XeTeXhyphenatablelength` <sub>16</sub>, `\XeTeXinputnormalization` <sub>16</sub>, `\XeTeXinterchartokenstate` <sub>16</sub>, `\XeTeXinterwordspaceshaping` <sub>17</sub>, `\XeTeXlinebreakpenalty` <sub>17</sub>, `\XeTeXlinebreakskip` <sub>26</sub>, `\XeTeXprotrudechars` <sub>17</sub>, `\XeTeXtracingfonts` <sub>17</sub>, `\XeTeXupwardsmode` <sub>17</sub>, `\XeTeXuseglyphmetrics` <sub>17</sub>, `\suppressfontnotfounderror` <sub>16</sub> | [exact][verdict-101] | Stored parameter table |
| `\XeTeXfeaturename` <sub>75</sub>, `\XeTeXglyphname` <sub>75</sub>, `\XeTeXselectorname` <sub>75</sub>, `\XeTeXvariationname` <sub>75</sub> | [approximated][verdict-443] | Exact from a loaded font's real tables. Unknown once they aren't resolved |
| `\XeTeXglyph` <sub>97</sub> | [approximated][verdict-513] | Glyph of unknown size. An error in a TFM font |
| `\XeTeXpdfpagecount` <sub>70</sub> | [approximated][verdict-268] | Widens to Unknown. The file's page count needs parsing a PDF satex does not read |
| `\XeTeXrevision` <sub>75</sub> | [exact][verdict-407] | Real constant or stored name |
| `\XeTeXversion` <sub>76</sub> | [exact][verdict-262] | Constant |
| `\creationdate` <sub>75</sub>, `\normaldeviate` <sub>76</sub>, `\uniformdeviate` <sub>75</sub> | [approximated][verdict-445] | Scanned, answer unknown |
| `\elapsedtime` <sub>22</sub>, `\randomseed` <sub>76</sub> | [approximated][verdict-256] | Genuinely unknowable without the real engine's clock or RNG. Widens to Unknown |
| `\filedump` <sub>65</sub>, `\mdfivesum` <sub>65</sub> | [exact][verdict-412] | Reads the real file |
| `\filemoddate` <sub>64</sub> | [approximated][verdict-418] | Form of a date, its digits unknown: satex does not read file modification times |
| `\filesize` <sub>65</sub> | [approximated][verdict-413] | Project file's size: only whether it is empty, so an edit leaves what was read before standing |
| `\ifprimitive` <sub>71</sub> | [exact][verdict-207] | Computed from state satex already tracks (`eval_extra_condition`) |
| `\primitive` <sub>74</sub> | [exact][verdict-440] | Re-injects the frozen meaning for normal expansion to re-process, as `\pdfprimitive` does |
| `\resettimer` <sub>83</sub> | [exact][verdict-311] | No operand, no effect |
| `\shellescape` <sub>77</sub> | [exact][verdict-254] | Configuration's own setting |
| `\strcmp` <sub>63</sub> | [exact][verdict-410] | Manual's own algorithm, run for real |

## LuaTeX extensions ✓

**All modeled**: 306 primitives, 108 of them exactly. Source: the [LuaTeX manual](https://ctan.org/pkg/luatex).

| primitives | fidelity | how |
| --- | --- | --- |
| `\Udelimiterover` <sub>65</sub>, `\Udelimiterunder` <sub>63</sub>, `\Uhextensible` <sub>94</sub>, `\Unosubscript` <sub>84</sub>, `\Unosuperscript` <sub>84</sub>, `\Uoverdelimiter` <sub>63</sub>, `\Uroot` <sub>84</sub>, `\Uskewed` <sub>84</sub>, `\Uskewedwithdelims` <sub>84</sub>, `\Ustack` <sub>84</sub>, `\Uunderdelimiter` <sub>63</sub>, `\Uvextensible` <sub>94</sub> | [approximated][verdict-331] | Scanned as texmath.c does. The size of what it builds widens |
| `\Uleft` <sub>83</sub>, `\Umiddle` <sub>83</sub>, `\Uright` <sub>83</sub> | [approximated][verdict-482] | Math left group is kept ([tex.web § 1191](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22367)). The size of the list it delimits widens |
| `\Umathaxis` <sub>14</sub>, `\Umathbinbinspacing` <sub>4</sub>, `\Umathbinclosespacing` <sub>4</sub>, `\Umathbininnerspacing` <sub>4</sub>, `\Umathbinopenspacing` <sub>4</sub>, `\Umathbinopspacing` <sub>4</sub>, `\Umathbinordspacing` <sub>5</sub>, `\Umathbinpunctspacing` <sub>5</sub>, `\Umathbinrelspacing` <sub>5</sub>, `\Umathclosebinspacing` <sub>5</sub>, `\Umathcloseclosespacing` <sub>5</sub>, `\Umathcloseinnerspacing` <sub>5</sub>, `\Umathcloseopenspacing` <sub>5</sub>, `\Umathcloseopspacing` <sub>5</sub>, `\Umathcloseordspacing` <sub>4</sub>, `\Umathclosepunctspacing` <sub>4</sub>, `\Umathcloserelspacing` <sub>4</sub>, `\Umathconnectoroverlapmin` <sub>14</sub>, `\Umathfractiondelsize` <sub>14</sub>, `\Umathfractiondenomdown` <sub>14</sub>, `\Umathfractiondenomvgap` <sub>14</sub>, `\Umathfractionnumup` <sub>14</sub>, `\Umathfractionnumvgap` <sub>14</sub>, `\Umathfractionrule` <sub>14</sub>, `\Umathinnerbinspacing` <sub>4</sub>, `\Umathinnerclosespacing` <sub>4</sub>, `\Umathinnerinnerspacing` <sub>4</sub>, `\Umathinneropenspacing` <sub>4</sub>, `\Umathinneropspacing` <sub>4</sub>, `\Umathinnerordspacing` <sub>4</sub>, `\Umathinnerpunctspacing` <sub>4</sub>, `\Umathinnerrelspacing` <sub>4</sub>, `\Umathlimitabovebgap` <sub>14</sub>, `\Umathlimitabovekern` <sub>14</sub>, `\Umathlimitabovevgap` <sub>14</sub>, `\Umathlimitbelowbgap` <sub>14</sub>, `\Umathlimitbelowkern` <sub>14</sub>, `\Umathlimitbelowvgap` <sub>14</sub>, `\Umathnolimitsubfactor` <sub>14</sub>, `\Umathnolimitsupfactor` <sub>14</sub>, `\Umathopbinspacing` <sub>4</sub>, `\Umathopclosespacing` <sub>4</sub>, `\Umathopenbinspacing` <sub>4</sub>, `\Umathopenclosespacing` <sub>4</sub>, `\Umathopeninnerspacing` <sub>4</sub>, `\Umathopenopenspacing` <sub>4</sub>, `\Umathopenopspacing` <sub>4</sub>, `\Umathopenordspacing` <sub>4</sub>, `\Umathopenpunctspacing` <sub>4</sub>, `\Umathopenrelspacing` <sub>4</sub>, `\Umathoperatorsize` <sub>14</sub>, `\Umathopinnerspacing` <sub>4</sub>, `\Umathopopenspacing` <sub>4</sub>, `\Umathopopspacing` <sub>4</sub>, `\Umathopordspacing` <sub>4</sub>, `\Umathoppunctspacing` <sub>4</sub>, `\Umathoprelspacing` <sub>4</sub>, `\Umathordbinspacing` <sub>4</sub>, `\Umathordclosespacing` <sub>4</sub>, `\Umathordinnerspacing` <sub>4</sub>, `\Umathordopenspacing` <sub>4</sub>, `\Umathordopspacing` <sub>4</sub>, `\Umathordordspacing` <sub>4</sub>, `\Umathordpunctspacing` <sub>4</sub>, `\Umathordrelspacing` <sub>4</sub>, `\Umathoverbarkern` <sub>14</sub>, `\Umathoverbarrule` <sub>14</sub>, `\Umathoverbarvgap` <sub>14</sub>, `\Umathoverdelimiterbgap` <sub>14</sub>, `\Umathoverdelimitervgap` <sub>14</sub>, `\Umathpunctbinspacing` <sub>4</sub>, `\Umathpunctclosespacing` <sub>4</sub>, `\Umathpunctinnerspacing` <sub>4</sub>, `\Umathpunctopenspacing` <sub>4</sub>, `\Umathpunctopspacing` <sub>4</sub>, `\Umathpunctordspacing` <sub>4</sub>, `\Umathpunctpunctspacing` <sub>4</sub>, `\Umathpunctrelspacing` <sub>4</sub>, `\Umathquad` <sub>14</sub>, `\Umathradicaldegreeafter` <sub>14</sub>, `\Umathradicaldegreebefore` <sub>14</sub>, `\Umathradicaldegreeraise` <sub>17</sub>, `\Umathradicalkern` <sub>14</sub>, `\Umathradicalrule` <sub>14</sub>, `\Umathradicalvgap` <sub>14</sub>, `\Umathrelbinspacing` <sub>4</sub>, `\Umathrelclosespacing` <sub>4</sub>, `\Umathrelinnerspacing` <sub>4</sub>, `\Umathrelopenspacing` <sub>4</sub>, `\Umathrelopspacing` <sub>4</sub>, `\Umathrelordspacing` <sub>4</sub>, `\Umathrelpunctspacing` <sub>4</sub>, `\Umathrelrelspacing` <sub>4</sub>, `\Umathskewedfractionhgap` <sub>14</sub>, `\Umathskewedfractionvgap` <sub>14</sub>, `\Umathspaceafterscript` <sub>14</sub>, `\Umathstackdenomdown` <sub>14</sub>, `\Umathstacknumup` <sub>14</sub>, `\Umathstackvgap` <sub>14</sub>, `\Umathsubshiftdown` <sub>14</sub>, `\Umathsubshiftdrop` <sub>14</sub>, `\Umathsubsupshiftdown` <sub>15</sub>, `\Umathsubsupvgap` <sub>15</sub>, `\Umathsubtopmax` <sub>15</sub>, `\Umathsupbottommin` <sub>14</sub>, `\Umathsupshiftdrop` <sub>13</sub>, `\Umathsupshiftup` <sub>13</sub>, `\Umathsupsubbottommax` <sub>13</sub>, `\Umathunderbarkern` <sub>14</sub>, `\Umathunderbarrule` <sub>14</sub>, `\Umathunderbarvgap` <sub>14</sub>, `\Umathunderdelimiterbgap` <sub>14</sub>, `\Umathunderdelimitervgap` <sub>14</sub> | [approximated][verdict-283] | mlist.c `fixup_math_parameters`: each style's value, taken from the math fonts as a family gets them. An unknown style or font leaves every parameter unknown |
| `\Umathcharclass` <sub>76</sub>, `\Umathcharfam` <sub>75</sub>, `\Umathcharslot` <sub>76</sub> | [exact][verdict-433] | Read from the character's math code |
| `\Ustartdisplaymath` <sub>85</sub>, `\Ustopdisplaymath` <sub>85</sub> | [approximated][verdict-325] | Opens and closes a formula as `$$` does. The line's width is known up to `\hsize` |
| `\Ustartmath` <sub>83</sub>, `\Ustopmath` <sub>83</sub> | [exact][verdict-327] | Opens and closes a formula as `$` and `$$` do |
| `\Usubscript` <sub>83</sub>, `\Usuperscript` <sub>83</sub> | [exact][verdict-323] | Read as `^` or `_` |
| `\adjustspacing` <sub>17</sub>, `\automatichyphenmode` <sub>17</sub>, `\automatichyphenpenalty` <sub>17</sub>, `\breakafterdirmode` <sub>17</sub>, `\compoundhyphenmode` <sub>17</sub>, `\discretionaryligaturemode` <sub>17</sub>, `\draftmode` <sub>17</sub>, `\exceptionpenalty` <sub>17</sub>, `\exhyphenchar` <sub>17</sub>, `\explicithyphenpenalty` <sub>17</sub>, `\firstvalidlanguage` <sub>17</sub>, `\fixupboxesmode` <sub>17</sub>, `\glyphdimensionsmode` <sub>17</sub>, `\hyphenationbounds` <sub>17</sub>, `\hyphenpenaltymode` <sub>17</sub>, `\localbrokenpenalty` <sub>17</sub>, `\localinterlinepenalty` <sub>17</sub>, `\luacopyinputnodes` <sub>17</sub>, `\mathdefaultsmode` <sub>16</sub>, `\mathdelimitersmode` <sub>16</sub>, `\mathdisplayskipmode` <sub>16</sub>, `\mathemptydisplaymode` <sub>16</sub>, `\matheqdirmode` <sub>16</sub>, `\matheqnogapstep` <sub>16</sub>, `\mathflattenmode` <sub>16</sub>, `\mathitalicsmode` <sub>16</sub>, `\mathnolimitsmode` <sub>16</sub>, `\mathpenaltiesmode` <sub>16</sub>, `\mathrulesfam` <sub>16</sub>, `\mathrulesmode` <sub>16</sub>, `\mathrulethicknessmode` <sub>16</sub>, `\mathscriptboxmode` <sub>16</sub>, `\mathscriptcharmode` <sub>16</sub>, `\mathscriptsmode` <sub>16</sub>, `\mathsurroundmode` <sub>16</sub>, `\mathsurroundskip` <sub>26</sub>, `\nokerns` <sub>16</sub>, `\noligs` <sub>16</sub>, `\nospaces` <sub>16</sub>, `\outputbox` <sub>16</sub>, `\outputmode` <sub>16</sub>, `\pagebottomoffset` <sub>17</sub>, `\pageheight` <sub>17</sub>, `\pageleftoffset` <sub>17</sub>, `\pagerightoffset` <sub>17</sub>, `\pagetopoffset` <sub>17</sub>, `\pagewidth` <sub>17</sub>, `\prebinoppenalty` <sub>16</sub>, `\predisplaygapfactor` <sub>16</sub>, `\prerelpenalty` <sub>16</sub>, `\protrudechars` <sub>16</sub>, `\pxdimen` <sub>16</sub>, `\shapemode` <sub>16</sub>, `\suppressifcsnameerror` <sub>16</sub>, `\suppresslongerror` <sub>16</sub>, `\suppressmathparerror` <sub>16</sub>, `\suppressoutererror` <sub>16</sub>, `\suppressprimitiveerror` <sub>16</sub>, `\tracingfonts` <sub>16</sub>, `\variablefam` <sub>16</sub> | [exact][verdict-101] | Stored parameter table |
| `\alignmark` <sub>71</sub> | [exact][verdict-153] | `#`: in a template or a definition the parameter, elsewhere dropped |
| `\aligntab` <sub>69</sub> | [exact][verdict-152] | `&`: ends the cell, or begins one between rows ([tex.web § 785](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15499)) |
| `\attribute` <sub>98</sub>, `\attributedef` <sub>93</sub> | [approximated][verdict-87] | Exact for a known register index. An unknown index joins the value into every register it could name (`weaken_registers`) |
| `\automaticdiscretionary` <sub>84</sub> | [approximated][verdict-503] | `\exhyphenchar`, then as `\-` |
| `\begincsname` <sub>67</sub>, `\lastnamedcs` <sub>76</sub> | [exact][verdict-68] | [LuaTeX manual, "Macros"](https://ctan.org/pkg/luatex) |
| `\bodydir` <sub>41</sub>, `\bodydirection` <sub>41</sub>, `\linedir` <sub>41</sub>, `\linedirection` <sub>41</sub>, `\mathdir` <sub>41</sub>, `\mathdirection` <sub>41</sub>, `\pagedir` <sub>40</sub>, `\pagedirection` <sub>40</sub>, `\pardir` <sub>40</sub>, `\pardirection` <sub>40</sub>, `\textdir` <sub>40</sub>, `\textdirection` <sub>40</sub> | [approximated][verdict-287] | directions.c `scan_direction`: stored and read back exactly. A vertical direction turns boxes, whose sizes are unknown from there on |
| `\boundary` <sub>96</sub>, `\protrusionboundary` <sub>96</sub>, `\wordboundary` <sub>83</sub> | [exact][verdict-501] | No ligature across it. In math it is nothing and its number is read on (maincontrol.c) |
| `\boxdir` <sub>80</sub>, `\boxdirection` <sub>80</sub> | [approximated][verdict-294] | Exact for a void box, one given its direction in the register, and while only `TLT` was used. Unknown otherwise |
| `\catcodetable` <sub>79</sub>, `\initcatcodetable` <sub>31</sub>, `\luaescapestring` <sub>64</sub>, `\savecatcodetable` <sub>79</sub> | [exact][verdict-570] | Real string escape or catcode-table operation |
| `\clearmarks` <sub>84</sub> | [approximated][verdict-333] | Every class loses its order, and may be empty or hold an earlier text |
| `\copyfont` <sub>79</sub>, `\setfontid` <sub>84</sub> | [approximated][verdict-374] | Stored and consumed by satex's own font and math-code tables. An operand satex cannot pin down leaves the entry, or the font the name means, unknown |
| `\crampeddisplaystyle` <sub>34</sub>, `\crampedscriptscriptstyle` <sub>31</sub>, `\crampedscriptstyle` <sub>30</sub>, `\crampedtextstyle` <sub>30</sub> | [approximated][verdict-478] | [tex.web § 1171](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22139): the style of the atoms after it in inline math. Scripts in display style widen |
| `\csstring` <sub>74</sub> | [approximated][verdict-161] | Exact for a known operand. Widens when the token's meaning or a register's digits are unresolved |
| `\deferred` <sub>83</sub> | [exact][verdict-340] | Undoes `\immediate`. Without it extensions wait for `\shipout` too |
| `\directlua` <sub>97</sub>, `\latelua` <sub>84</sub> | [approximated][verdict-559] | Chunk runs for real where a Lua host is available. A failed or unavailable run is diagnosed and widened |
| `\dviextension` <sub>23</sub> | [approximated][verdict-312] | No operand. The size of what `\span` or `\overline`/`\underline` builds is widened, not computed |
| `\dvifeedback` <sub>75</sub>, `\dvivariable` <sub>75</sub> | [exact][verdict-422] | Error that expands to nothing, as in a PDF run |
| `\eTeXVersion` <sub>76</sub>, `\fontid` <sub>75</sub>, `\luatexbanner` <sub>75</sub>, `\luatexrevision` <sub>75</sub> | [exact][verdict-407] | Real constant or stored name |
| `\eTeXglueshrinkorder` <sub>91</sub>, `\eTeXgluestretchorder` <sub>91</sub> | [exact][verdict-246] | Computed from a known glue spec |
| `\eTeXminorversion` <sub>77</sub> | [exact][verdict-234] | Read from state satex already tracks |
| `\endlocalcontrol` <sub>83</sub> | [exact][verdict-311] | No operand, no effect |
| `\etoksapp` <sub>86</sub>, `\etokspre` <sub>86</sub>, `\gtoksapp` <sub>86</sub>, `\gtokspre` <sub>86</sub>, `\toksapp` <sub>86</sub>, `\tokspre` <sub>86</sub>, `\xtoksapp` <sub>86</sub>, `\xtokspre` <sub>86</sub> | [approximated][verdict-347] | Ltx `combine_the_toks`: exact for a known register and text. An unpinned register number weakens every one it may name |
| `\expandglyphsinfont` <sub>71</sub> | [approximated][verdict-339] | Its limits are read. Stretching glyphs on a line is not followed |
| `\explicitdiscretionary` <sub>83</sub> | [exact][verdict-508] | [tex.web § 1117](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21396): a discretionary that breaks before the font's `\hyphenchar` |
| `\formatname` <sub>75</sub> | [approximated][verdict-428] | Name TeX Live gives the format of the kernel the run starts from |
| `\gleaders` <sub>73</sub> | [approximated][verdict-465] | Box or rule is scanned exactly. [tex.web § 1078](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20920)'s repeated copies are not laid out, since satex tracks natural size, not a page |
| `\glet` <sub>79</sub> | [exact][verdict-57] | [tex.web § 1221](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22838), including the two-token `\futurelet` lookahead |
| `\hjcode` <sub>93</sub>, `\hyphenationmin` <sub>93</sub>, `\postexhyphenchar` <sub>93</sub>, `\posthyphenchar` <sub>93</sub>, `\preexhyphenchar` <sub>93</sub>, `\prehyphenchar` <sub>93</sub> | [approximated][verdict-292] | Stored by language and read back exactly. Where words then break is unknown |
| `\hpack` <sub>93</sub>, `\tpack` <sub>94</sub>, `\vpack` <sub>94</sub> | [exact][verdict-522] | Real box machinery |
| `\ifabsdim` <sub>88</sub>, `\ifabsnum` <sub>91</sub> | [exact][verdict-207] | Computed from state satex already tracks (`eval_extra_condition`) |
| `\ifcondition` <sub>78</sub> | [exact][verdict-209] | Nothing where it is read, a conditional where one is skipped (conditional.c) |
| `\ignoreligaturesinfont` <sub>84</sub> | [approximated][verdict-335] | Font is read. Without its ligatures (`\ignoreligaturesinfont`, `\pdfnoligatures`) its text has no known size |
| `\immediateassigned` <sub>89</sub>, `\immediateassignment` <sub>90</sub> | [approximated][verdict-423] | Assignments run where they expand (textoken.c). A `\setbox` runs too, where LuaTeX refuses it |
| `\insertht` <sub>75</sub> | [approximated][verdict-445] | Scanned, answer unknown |
| `\lastsavedboxresourceindex` <sub>67</sub>, `\lastsavedimageresourceindex` <sub>68</sub>, `\lastsavedimageresourcepages` <sub>76</sub> | [exact][verdict-265] | Images and boxes saved in this run, counted together. The pages of a PDF are not |
| `\lastxpos` <sub>25</sub>, `\lastypos` <sub>76</sub> | [approximated][verdict-258] | Assumed 0 (`analysis.assume_positions`, `position-assumed`), else Unknown: the page builder places marks |
| `\lateluafunction` <sub>83</sub> | [exact][verdict-567] | Whatsit. What the function does at shipout reaches no later input |
| `\leftghost` <sub>84</sub>, `\rightghost` <sub>84</sub> | [approximated][verdict-504] | Its token is read. What it kerns with widens |
| `\letcharcode` <sub>79</sub> | [approximated][verdict-332] | `\let` of the active character. An unknown number is a gap |
| `\localleftbox` <sub>84</sub>, `\localrightbox` <sub>84</sub> | [approximated][verdict-476] | Box is run. The paragraphs whose lines get it have no known height |
| `\luabytecode` <sub>65</sub>, `\luabytecodecall` <sub>65</sub>, `\luafunction` <sub>68</sub>, `\luafunctioncall` <sub>68</sub> | [approximated][verdict-563] | Function runs for real where a Lua host is available. A failed or unavailable run is diagnosed and widened |
| `\luadef` <sub>79</sub> | [exact][verdict-568] | Names a Lua function, expandable unless `\protected` |
| `\luatexversion` <sub>77</sub> | [exact][verdict-263] | Probed from the real `luatex --version` for this run, 124 without one |
| `\mathoption` <sub>11</sub> | [exact][verdict-345] | Up to 1.22 reads `old⟨number⟩`, since 1.24 ends the run, as LuaTeX does |
| `\mathstyle` <sub>75</sub> | [approximated][verdict-429] | Style of the formula satex follows. Digits of unknown value where it is not followed |
| `\nohrule` <sub>94</sub> | [exact][verdict-494] | Real item, appended to the list satex tracks |
| `\novrule` <sub>95</sub> | [approximated][verdict-459] | Real rule item in a horizontal list, but a `\vrule` met in a vertical list starts a paragraph and widens the enclosing box's dimensions rather than answering them exactly |
| `\pdfextension` <sub>84</sub> | [approximated][verdict-145] | Manual's keywords are scanned exactly. No PDF is built, so the payload is recorded as an occurrence, not replayed |
| `\pdffeedback` <sub>75</sub> | [approximated][verdict-427] | pdfTeX's query of that name, or a number in the object table |
| `\pdfvariable` <sub>79</sub> | [approximated][verdict-141] | Expands to a token of its own that is the parameter the manual names, set, read and undone as one. No PDF is built, so no setting shows |
| `\saveboxresource` <sub>82</sub> | [approximated][verdict-346] | Takes the box. Its size is kept in LuaTeX, its object number is unknown |
| `\saveimageresource` <sub>67</sub> | [exact][verdict-382] | File name reaches `observe::image` |
| `\savepos` <sub>36</sub> | [exact][verdict-351] | No operand, a whatsit on the current list |
| `\scantextokens` <sub>79</sub> | [exact][verdict-71] | [eTeX manual § 3.9](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf). A capacity overflow (`max_in_open`) is diagnosed, not assumed away |
| `\useboxresource` <sub>72</sub>, `\useimageresource` <sub>82</sub> | [approximated][verdict-341] | Rule of the saved box's or image's size, scaled to the lengths given within a scaled point |

**All 954 primitives are modeled.**

[verdict-101]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L101
[verdict-103]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L103
[verdict-107]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L107
[verdict-111]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L111
[verdict-115]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L115
[verdict-116]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L116
[verdict-120]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L120
[verdict-123]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L123
[verdict-124]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L124
[verdict-125]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L125
[verdict-126]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L126
[verdict-127]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L127
[verdict-131]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L131
[verdict-132]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L132
[verdict-133]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L133
[verdict-137]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L137
[verdict-141]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L141
[verdict-145]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L145
[verdict-152]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L152
[verdict-153]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L153
[verdict-160]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L160
[verdict-161]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L161
[verdict-175]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L175
[verdict-176]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L176
[verdict-181]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L181
[verdict-183]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L183
[verdict-185]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L185
[verdict-188]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L188
[verdict-191]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L191
[verdict-193]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L193
[verdict-198]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L198
[verdict-202]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L202
[verdict-207]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L207
[verdict-209]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L209
[verdict-210]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L210
[verdict-223]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L223
[verdict-225]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L225
[verdict-229]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L229
[verdict-234]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L234
[verdict-237]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L237
[verdict-246]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L246
[verdict-248]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L248
[verdict-249]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L249
[verdict-253]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L253
[verdict-254]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L254
[verdict-256]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L256
[verdict-258]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L258
[verdict-262]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L262
[verdict-263]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L263
[verdict-265]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L265
[verdict-268]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L268
[verdict-270]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L270
[verdict-281]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L281
[verdict-283]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L283
[verdict-287]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L287
[verdict-292]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L292
[verdict-294]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L294
[verdict-298]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L298
[verdict-311]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L311
[verdict-312]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L312
[verdict-316]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L316
[verdict-321]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L321
[verdict-323]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L323
[verdict-325]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L325
[verdict-327]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L327
[verdict-329]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L329
[verdict-331]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L331
[verdict-332]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L332
[verdict-333]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L333
[verdict-334]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L334
[verdict-335]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L335
[verdict-339]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L339
[verdict-340]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L340
[verdict-341]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L341
[verdict-345]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L345
[verdict-346]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L346
[verdict-347]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L347
[verdict-351]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L351
[verdict-352]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L352
[verdict-356]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L356
[verdict-357]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L357
[verdict-361]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L361
[verdict-362]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L362
[verdict-363]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L363
[verdict-364]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L364
[verdict-368]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L368
[verdict-369]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L369
[verdict-370]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L370
[verdict-374]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L374
[verdict-378]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L378
[verdict-382]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L382
[verdict-383]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L383
[verdict-390]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L390
[verdict-407]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L407
[verdict-410]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L410
[verdict-412]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L412
[verdict-413]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L413
[verdict-418]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L418
[verdict-420]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L420
[verdict-421]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L421
[verdict-422]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L422
[verdict-423]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L423
[verdict-427]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L427
[verdict-428]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L428
[verdict-429]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L429
[verdict-433]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L433
[verdict-434]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L434
[verdict-435]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L435
[verdict-440]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L440
[verdict-443]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L443
[verdict-445]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L445
[verdict-454]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L454
[verdict-457]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L457
[verdict-459]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L459
[verdict-465]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L465
[verdict-469]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L469
[verdict-471]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L471
[verdict-474]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L474
[verdict-476]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L476
[verdict-477]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L477
[verdict-478]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L478
[verdict-482]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L482
[verdict-494]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L494
[verdict-496]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L496
[verdict-501]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L501
[verdict-503]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L503
[verdict-504]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L504
[verdict-508]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L508
[verdict-509]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L509
[verdict-513]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L513
[verdict-514]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L514
[verdict-522]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L522
[verdict-523]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L523
[verdict-527]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L527
[verdict-538]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L538
[verdict-539]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L539
[verdict-540]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L540
[verdict-548]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L548
[verdict-55]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L55
[verdict-559]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L559
[verdict-563]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L563
[verdict-567]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L567
[verdict-568]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L568
[verdict-57]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L57
[verdict-570]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L570
[verdict-58]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L58
[verdict-59]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L59
[verdict-60]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L60
[verdict-64]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L64
[verdict-68]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L68
[verdict-69]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L69
[verdict-71]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L71
[verdict-73]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L73
[verdict-75]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L75
[verdict-77]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L77
[verdict-82]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L82
[verdict-87]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L87
[verdict-91]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L91
[verdict-92]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L92
[verdict-96]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L96
