<!-- generated from doc/src/wiki/primitive-coverage.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# Primitive coverage

Look a command up here when a finding or value involves it and you want to know whether SaTeX follows it exactly. The page lists every **primitive**, a command built into TeX, eTeX, pdfTeX, XeTeX or LuaTeX, such as `\def` or `\advance`. Commands such as `\section` are not listed: SaTeX runs their code from your installation, but has to imitate each primitive itself.

- **exact**: SaTeX does what the engine does.
- **approximated**: SaTeX allows more results than the engine has, and should never miss one ([soundness invariant](domains.md#soundness-invariant)). The **how** column says what is left open.
- **unsupported + diagnostic**: SaTeX assumes that everything the primitive could change may have changed, and says so.

Entries of the **how** column that stand for many primitives:

- **stored parameter table**: a setting such as `\hsize`, stored and returned.
- **scanned, not built**: the arguments are read exactly, the effect on the page or PDF file is not built.
- **scanned, answer unknown**: the answer needs something SaTeX lacks, such as the page count of a PDF.
- **the font's real tables**: read from the installed TFM or OpenType font, unknown if it is not found.

The small number after a name counts the [test cases](https://github.com/EagleoutIce/satex-analyzer/blob/main/tests/compliance/probes.txt) that compare SaTeX with the real engine, in different [places](https://github.com/EagleoutIce/satex-analyzer/blob/main/tests/compliance/contexts.txt) and [combinations](https://github.com/EagleoutIce/satex-analyzer/blob/main/tests/compliance/combinations.txt). The engine's result must be among SaTeX's, and equal to it where marked exact. Each word in the **fidelity** column links to the line of source that sets it. The primitives are defined in [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web) (parts 24-49) and the manuals of [eTeX](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf), [pdfTeX](https://mirrors.ctan.org/systems/doc/pdftex/manual/pdftex-a.pdf), [XeTeX](https://tug.org/xetex/) and [LuaTeX](https://mirrors.ctan.org/systems/doc/luatex/luatex.pdf).

## TeX82 & eTeX ✓

**All modeled**: 392 primitives, 232 of them exactly. Source: [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web) parts 24-49. eTeX is in every engine but Knuth's `tex` (`Engine::has_etex`), so its primitives are listed with TeX82's, not apart.

| primitives | fidelity | how |
| --- | --- | --- |
| `\ ` (control space) <sub>82</sub>, `\beginL` <sub>43</sub>, `\beginR` <sub>40</sub>, `\char` <sub>82</sub>, `\discretionary` <sub>82</sub>, `\endL` <sub>41</sub>, `\endR` <sub>40</sub>, `\hfil` <sub>64</sub>, `\hfill` <sub>61</sub>, `\hfilneg` <sub>62</sub>, `\hrule` <sub>93</sub>, `\hskip` <sub>92</sub>, `\hss` <sub>61</sub>, `\noboundary` <sub>82</sub>, `\vfil` <sub>64</sub>, `\vfill` <sub>61</sub>, `\vfilneg` <sub>62</sub>, `\vskip` <sub>93</sub>, `\vss` <sub>61</sub> | [exact][verdict-476] | Real item, appended to the list satex tracks |
| `\-` <sub>82</sub> | [exact][verdict-490] | [tex.web § 1117](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21396): a discretionary that breaks before the font's `\hyphenchar` |
| `\/` <sub>82</sub> | [exact][verdict-346] | [tex.web § 1113](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21365): a kern of the last character's italic correction, from the font's real tables |
| `\TeXXeTstate` <sub>16</sub>, `\abovedisplayshortskip` <sub>26</sub>, `\abovedisplayskip` <sub>25</sub>, `\adjdemerits` <sub>17</sub>, `\baselineskip` <sub>24</sub>, `\belowdisplayshortskip` <sub>23</sub>, `\belowdisplayskip` <sub>23</sub>, `\binoppenalty` <sub>17</sub>, `\boxmaxdepth` <sub>16</sub>, `\brokenpenalty` <sub>17</sub>, `\clubpenalty` <sub>17</sub>, `\day` <sub>17</sub>, `\deadcycles` <sub>17</sub>, `\defaulthyphenchar` <sub>17</sub>, `\defaultskewchar` <sub>17</sub>, `\delimiterfactor` <sub>17</sub>, `\delimitershortfall` <sub>16</sub>, `\displayindent` <sub>16</sub>, `\displaywidowpenalty` <sub>17</sub>, `\displaywidth` <sub>16</sub>, `\doublehyphendemerits` <sub>17</sub>, `\emergencystretch` <sub>16</sub>, `\endlinechar` <sub>17</sub>, `\errorcontextlines` <sub>17</sub>, `\escapechar` <sub>17</sub>, `\exhyphenpenalty` <sub>17</sub>, `\fam` <sub>17</sub>, `\finalhyphendemerits` <sub>17</sub>, `\floatingpenalty` <sub>17</sub>, `\globaldefs` <sub>17</sub>, `\hangafter` <sub>17</sub>, `\hangindent` <sub>15</sub>, `\hbadness` <sub>17</sub>, `\hfuzz` <sub>16</sub>, `\hoffset` <sub>16</sub>, `\holdinginserts` <sub>17</sub>, `\hsize` <sub>17</sub>, `\hyphenpenalty` <sub>16</sub>, `\insertpenalties` <sub>17</sub>, `\interactionmode` <sub>17</sub>, `\interlinepenalty` <sub>17</sub>, `\language` <sub>17</sub>, `\lastlinefit` <sub>17</sub>, `\lefthyphenmin` <sub>17</sub>, `\leftskip` <sub>25</sub>, `\linepenalty` <sub>17</sub>, `\lineskip` <sub>26</sub>, `\lineskiplimit` <sub>17</sub>, `\looseness` <sub>17</sub>, `\mag` <sub>17</sub>, `\mathsurround` <sub>17</sub>, `\maxdeadcycles` <sub>16</sub>, `\maxdepth` <sub>17</sub>, `\medmuskip` <sub>78</sub>, `\month` <sub>16</sub>, `\newlinechar` <sub>16</sub>, `\nulldelimiterspace` <sub>17</sub>, `\outputpenalty` <sub>16</sub>, `\overfullrule` <sub>17</sub>, `\pagedepth` <sub>17</sub>, `\pagefilllstretch` <sub>17</sub>, `\pagefillstretch` <sub>17</sub>, `\pagefilstretch` <sub>17</sub>, `\pagegoal` <sub>17</sub>, `\pageshrink` <sub>17</sub>, `\pagestretch` <sub>17</sub>, `\pagetotal` <sub>16</sub>, `\parfillskip` <sub>26</sub>, `\parindent` <sub>17</sub>, `\parskip` <sub>26</sub>, `\pausing` <sub>16</sub>, `\postdisplaypenalty` <sub>16</sub>, `\predisplaydirection` <sub>16</sub>, `\predisplaypenalty` <sub>16</sub>, `\predisplaysize` <sub>16</sub>, `\pretolerance` <sub>16</sub>, `\prevdepth` <sub>16</sub>, `\prevgraf` <sub>16</sub>, `\relpenalty` <sub>16</sub>, `\righthyphenmin` <sub>16</sub>, `\rightskip` <sub>26</sub>, `\savinghyphcodes` <sub>16</sub>, `\savingvdiscards` <sub>16</sub>, `\scriptspace` <sub>16</sub>, `\showboxbreadth` <sub>16</sub>, `\showboxdepth` <sub>16</sub>, `\spacefactor` <sub>16</sub>, `\spaceskip` <sub>26</sub>, `\splitmaxdepth` <sub>16</sub>, `\splittopskip` <sub>26</sub>, `\tabskip` <sub>26</sub>, `\thickmuskip` <sub>78</sub>, `\thinmuskip` <sub>78</sub>, `\time` <sub>16</sub>, `\tolerance` <sub>16</sub>, `\topskip` <sub>26</sub>, `\tracingassigns` <sub>16</sub>, `\tracingcommands` <sub>16</sub>, `\tracinggroups` <sub>16</sub>, `\tracingifs` <sub>16</sub>, `\tracinglostchars` <sub>16</sub>, `\tracingmacros` <sub>16</sub>, `\tracingnesting` <sub>16</sub>, `\tracingonline` <sub>16</sub>, `\tracingoutput` <sub>16</sub>, `\tracingpages` <sub>16</sub>, `\tracingparagraphs` <sub>16</sub>, `\tracingrestores` <sub>16</sub>, `\tracingscantokens` <sub>16</sub>, `\tracingstacklevels` <sub>16</sub>, `\tracingstats` <sub>16</sub>, `\uchyph` <sub>16</sub>, `\vbadness` <sub>16</sub>, `\vfuzz` <sub>16</sub>, `\voffset` <sub>16</sub>, `\vsize` <sub>16</sub>, `\widowpenalty` <sub>16</sub>, `\xspaceskip` <sub>26</sub>, `\year` <sub>16</sub> | [exact][verdict-86] | Stored parameter table |
| `\above` <sub>93</sub>, `\abovewithdelims` <sub>93</sub>, `\atop` <sub>83</sub>, `\atopwithdelims` <sub>83</sub>, `\over` <sub>83</sub>, `\overwithdelims` <sub>83</sub> | [approximated][verdict-339] | List so far becomes the numerator and the list starts afresh ([tex.web § 1181](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22252)). The fraction's size widens |
| `\accent` <sub>95</sub> | [exact][verdict-119] | [tex.web §§ 1123](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21488)–[1125](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21526) for TFM fonts: the accent box, its shift by the x-height, the kerns and the character after the assignments. Widens where the font, either character or what follows is not known |
| `\advance` <sub>84</sub>, `\divide` <sub>84</sub>, `\multiply` <sub>84</sub> | [approximated][verdict-81] | Exact for known operands. Interval arithmetic and [tex.web § 222](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L4513)'s zero default otherwise |
| `\afterassignment` <sub>95</sub>, `\aftergroup` <sub>78</sub>, `\begingroup` <sub>96</sub>, `\endgroup` <sub>96</sub> | [exact][verdict-68] | [tex.web §§ 1211](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22720), [1](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L95) (semi-simple groups, `\aftergroup`/`\afterassignment`) |
| `\badness` <sub>75</sub> | [approximated][verdict-211] | [tex.web § 646](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L12878) `last_badness` of the last box packed to a size. Unknown where its list's glue is not known |
| `\batchmode` <sub>60</sub>, `\errorstopmode` <sub>56</sub>, `\nonstopmode` <sub>59</sub>, `\scrollmode` <sub>59</sub> | [exact][verdict-343] | Sets `\interactionmode` |
| `\botmark` <sub>43</sub>, `\botmarks` <sub>43</sub>, `\firstmark` <sub>45</sub>, `\firstmarks` <sub>45</sub>, `\splitbotmark` <sub>45</sub>, `\splitbotmarks` <sub>45</sub>, `\splitfirstmark` <sub>47</sub>, `\splitfirstmarks` <sub>47</sub>, `\topmark` <sub>46</sub>, `\topmarks` <sub>46</sub> | [approximated][verdict-427] | Scanned, answer unknown |
| `\box` <sub>83</sub>, `\chardef` <sub>92</sub>, `\count` <sub>97</sub>, `\countdef` <sub>92</sub>, `\dimen` <sub>94</sub>, `\dimendef` <sub>92</sub>, `\mathchardef` <sub>92</sub>, `\muskip` <sub>84</sub>, `\muskipdef` <sub>92</sub>, `\skip` <sub>94</sub>, `\skipdef` <sub>92</sub>, `\toks` <sub>85</sub>, `\toksdef` <sub>92</sub> | [approximated][verdict-72] | Exact for a known register index. An unknown index joins the value into every register it could name (`weaken_registers`) |
| `\catcode` <sub>78</sub> | [approximated][verdict-92] | Exact for one known character and category. Through an unknown character or value (`unknown-catcode`) each character it may name keeps its category or takes one it may be given, structural ones included. The reader splits the path on such a character |
| `\cleaders` <sub>75</sub>, `\leaders` <sub>72</sub>, `\xleaders` <sub>72</sub> | [approximated][verdict-447] | Box or rule is scanned exactly. [tex.web § 1078](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20920)'s repeated copies are not laid out, since satex tracks natural size, not a page |
| `\closein` <sub>83</sub>, `\openin` <sub>83</sub>, `\read` <sub>70</sub> | [approximated][verdict-77] | [tex.web § 1351](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L24696). Exact for a known stream number. One satex cannot pin down leaves every stream's state unknown |
| `\closeout` <sub>78</sub>, `\openout` <sub>75</sub> | [approximated][verdict-352] | Tracks the stream state a later `\input` of the written file reads back. A stream number satex cannot pin down widens every stream |
| `\clubpenalties` <sub>58</sub>, `\displaywidowpenalties` <sub>56</sub>, `\interlinepenalties` <sub>58</sub>, `\parshape` <sub>77</sub>, `\widowpenalties` <sub>58</sub> | [approximated][verdict-280] | Table satex stores and reads back exactly for a known entry. One it cannot pin down widens every entry the write may have reached |
| `\copy` <sub>82</sub>, `\hbox` <sub>92</sub>, `\vbox` <sub>93</sub>, `\vcenter` <sub>82</sub>, `\vtop` <sub>93</sub> | [exact][verdict-504] | Real box machinery |
| `\cr` <sub>22</sub>, `\crcr` <sub>22</sub>, `\omit` <sub>23</sub>, `\overline` <sub>23</sub>, `\span` <sub>21</sub>, `\underline` <sub>20</sub> | [approximated][verdict-294] | No operand. The size of what `\span` or `\overline`/`\underline` builds is widened, not computed |
| `\csname` <sub>77</sub> | [approximated][verdict-50] | Exact once the name is resolved. A bounded join of candidate meanings when it is built from unknown digits (`one_of_names`) |
| `\currentgrouplevel` <sub>78</sub>, `\currentgrouptype` <sub>78</sub>, `\eTeXversion` <sub>76</sub>, `\inputlineno` <sub>76</sub> | [exact][verdict-216] | Read from state satex already tracks |
| `\currentifbranch` <sub>78</sub>, `\currentiflevel` <sub>78</sub>, `\currentiftype` <sub>78</sub> | [approximated][verdict-219] | Exact once the conditional stack has settled. Unknown while a branch is undecided |
| `\def` <sub>77</sub>, `\edef` <sub>77</sub>, `\gdef` <sub>77</sub>, `\xdef` <sub>77</sub> | [exact][verdict-41] | [tex.web § 476](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9357). An unterminated definition is diagnosed, not read past the file's end |
| `\delcode` <sub>92</sub>, `\lccode` <sub>92</sub>, `\mathcode` <sub>92</sub>, `\sfcode` <sub>92</sub>, `\uccode` <sub>92</sub> | [approximated][verdict-96] | Exact for one known character and code. Through an unknown character or value (`unknown-char-code`) each entry it may name holds its old code or the new, read back as that set |
| `\delimiter` <sub>23</sub>, `\mark` <sub>27</sub>, `\marks` <sub>83</sub>, `\mathaccent` <sub>24</sub>, `\mathchar` <sub>23</sub>, `\radical` <sub>25</sub>, `\showbox` <sub>25</sub>, `\showtokens` <sub>29</sub> | [approximated][verdict-372] | Scanned, not built |
| `\detokenize` <sub>63</sub>, `\meaning` <sub>73</sub>, `\number` <sub>94</sub>, `\romannumeral` <sub>74</sub>, `\string` <sub>73</sub>, `\the` <sub>90</sub> | [approximated][verdict-143] | Exact for a known operand. Widens when the token's meaning or a register's digits are unresolved |
| `\dimexpr` <sub>85</sub>, `\glueexpr` <sub>85</sub>, `\muexpr` <sub>75</sub>, `\numexpr` <sub>75</sub> | [exact][verdict-115] | [eTeX manual § 3.5](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf) |
| `\displaylimits` <sub>83</sub>, `\limits` <sub>83</sub>, `\nolimits` <sub>83</sub> | [approximated][verdict-303] | No operand. Where the scripts go is not followed, so the formula's size widens |
| `\displaystyle` <sub>33</sub>, `\scriptscriptstyle` <sub>34</sub>, `\scriptstyle` <sub>35</sub>, `\textstyle` <sub>35</sub> | [approximated][verdict-460] | [tex.web § 1171](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22139): the style of the atoms after it in inline math. Scripts in display style widen |
| `\dp` <sub>93</sub>, `\ht` <sub>93</sub>, `\wd` <sub>93</sub> | [approximated][verdict-263] | Round-trips through the register consistently. The box behind it is never built |
| `\dump` <sub>1</sub>, `\end` <sub>1</sub> | [exact][verdict-109] | [tex.web § 1054](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20477) (`its_all_over`) |
| `\eTeXrevision` <sub>74</sub>, `\fontname` <sub>74</sub> | [exact][verdict-389] | Real constant or stored name |
| `\else` <sub>78</sub>, `\fi` <sub>78</sub>, `\or` <sub>77</sub> | [exact][verdict-61] | [tex.web § 510](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9892), including `insert_relax` for an else or fi met mid-test |
| `\endcsname` <sub>78</sub> | [exact][verdict-54] | [LuaTeX manual, "Macros"](https://ctan.org/pkg/luatex) |
| `\endinput` <sub>51</sub> | [exact][verdict-108] | [tex.web § 362](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7563): under an undecided conditional each path ends its own file |
| `\eqno` <sub>84</sub>, `\leqno` <sub>84</sub> | [approximated][verdict-436] | Opens the equation number. The display's placement ([tex.web § 1199](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22500)) is widened |
| `\errhelp` <sub>19</sub>, `\everycr` <sub>18</sub>, `\everydisplay` <sub>17</sub>, `\everyeof` <sub>17</sub>, `\everyhbox` <sub>18</sub>, `\everyjob` <sub>18</sub>, `\everymath` <sub>19</sub>, `\everypar` <sub>19</sub>, `\everyvbox` <sub>19</sub>, `\output` <sub>19</sub> | [approximated][verdict-88] | Stored parameter table, but setting any `\every…` list widens the dimensions of boxes that were already packed before it was read |
| `\errmessage` <sub>79</sub>, `\message` <sub>78</sub> | [exact][verdict-110] | [tex.web § 1279](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23541) |
| `\expandafter` <sub>74</sub> | [exact][verdict-45] | [tex.web § 367](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7681) |
| `\font` <sub>78</sub> | [exact][verdict-76] | [tex.web § 1257](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23346) (`\font`) |
| `\fontchardp` <sub>75</sub>, `\fontcharht` <sub>76</sub>, `\fontcharic` <sub>75</sub> | [approximated][verdict-231] | Exact for a TFM font ([etex_man § 3.10](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf)). A native font's height, depth and italic correction are not read, so it widens to Unknown |
| `\fontcharwd` <sub>76</sub> | [exact][verdict-230] | TFM's or a native font's real glyph advance |
| `\fontdimen` <sub>89</sub>, `\hyphenchar` <sub>92</sub>, `\skewchar` <sub>92</sub> | [approximated][verdict-101] | Reads the stored font table. A read past the last-loaded font's dimensions is discarded, matching [tex.web § 580](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L11284)'s own recovery. An entry satex cannot pin down widens every one it may name |
| `\futurelet` <sub>78</sub>, `\let` <sub>78</sub> | [exact][verdict-43] | [tex.web § 1221](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22838), including the two-token `\futurelet` lookahead |
| `\global` <sub>96</sub>, `\immediate` <sub>78</sub>, `\long` <sub>78</sub>, `\outer` <sub>78</sub>, `\protected` <sub>78</sub> | [exact][verdict-44] | [tex.web § 1211](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22720) |
| `\glueshrink` <sub>91</sub>, `\glueshrinkorder` <sub>90</sub>, `\gluestretch` <sub>91</sub>, `\gluestretchorder` <sub>90</sub>, `\gluetomu` <sub>91</sub>, `\mutoglue` <sub>81</sub> | [exact][verdict-228] | Computed from a known glue spec |
| `\halign` <sub>81</sub>, `\valign` <sub>80</sub> | [approximated][verdict-496] | Cells set by their templates ([tex.web §§ 777](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15367)–[791](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15592)), `\valign` size unknown |
| `\hyphenation` <sub>82</sub>, `\patterns` <sub>82</sub> | [exact][verdict-316] | Stored for `\language` |
| `\if` <sub>68</sub>, `\ifcat` <sub>68</sub> | [approximated][verdict-170] | Exact for known characters. Undecided when either operand is an unresolved character |
| `\ifcase` <sub>91</sub> | [approximated][verdict-173] | [tex.web § 509](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9875). Every arm is analyzed as its own path when the selector is unknown |
| `\ifcsname` <sub>68</sub> | [exact][verdict-165] | Builds the name and looks it up |
| `\ifdefined` <sub>77</sub> | [approximated][verdict-163] | Exact for a known name. Narrowed by which names could still be undefined otherwise |
| `\ifdim` <sub>88</sub>, `\ifnum` <sub>91</sub>, `\ifodd` <sub>82</sub> | [approximated][verdict-167] | Exact for known operands. Narrows the interval on each branch otherwise |
| `\ifeof` <sub>83</sub> | [approximated][verdict-175] | Satex resolves the real file, so end-of-file is known for a known stream number. One it cannot pin down leaves the test undecided |
| `\iffalse` <sub>67</sub>, `\iftrue` <sub>78</sub> | [exact][verdict-157] | Constant |
| `\iffontchar` <sub>67</sub> | [exact][verdict-192] | [eTeX manual § 3.10](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf): read from the font's real character table |
| `\ifhbox` <sub>83</sub>, `\ifvbox` <sub>72</sub>, `\ifvoid` <sub>72</sub> | [approximated][verdict-184] | Exact for a known box state (void, `\hbox`, `\vbox`). Undecided once the register is Unknown |
| `\ifhmode` <sub>67</sub>, `\ifinner` <sub>78</sub>, `\ifmmode` <sub>67</sub>, `\ifvmode` <sub>78</sub> | [approximated][verdict-180] | Decided from the mode satex tracks through the run. Open groups the run couldn't follow leave it undecided |
| `\ifx` <sub>67</sub> | [approximated][verdict-158] | Exact for known meanings ([tex.web § 507](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9840)'s `original` handles a redefined primitive). Member-by-member across a set of possible meanings otherwise, decided only when they agree |
| `\ignorespaces` <sub>78</sub> | [exact][verdict-117] | [tex.web § 1045](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20377) |
| `\indent` <sub>78</sub>, `\lower` <sub>92</sub>, `\moveleft` <sub>92</sub>, `\moveright` <sub>92</sub>, `\noindent` <sub>78</sub>, `\par` <sub>78</sub>, `\raise` <sub>92</sub> | [exact][verdict-439] | [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web)'s own mode-transition rules |
| `\input` <sub>67</sub> | [exact][verdict-107] | [tex.web § 537](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L10365) (`\input`) |
| `\insert` <sub>93</sub>, `\vadjust` <sub>93</sub> | [approximated][verdict-453] | Opens the insert's own list. Not told apart from the vertical list around it |
| `\jobname` <sub>74</sub> | [exact][verdict-142] | Run's real main file name |
| `\kern` <sub>93</sub>, `\mkern` <sub>83</sub> | [approximated][verdict-522] | `\kern` is exact. `\mkern` in math units of the formula's style ([tex.web § 717](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14117)). Unknown where the formula is not followed |
| `\lastbox` <sub>93</sub> | [approximated][verdict-505] | Real box machinery for the one box of a vertical list. A box taken from a horizontal list widens |
| `\lastkern` <sub>75</sub>, `\lastpenalty` <sub>75</sub>, `\lastskip` <sub>75</sub> | [approximated][verdict-205] | Reads the tail of the list satex tracks. Unknown once the tail itself is |
| `\lastnodetype` <sub>75</sub> | [approximated][verdict-207] | Reads the tail of the list: a character, a ligature, glue, a kern or a penalty, and -1 for the empty main list (etex.ch). Unknown otherwise |
| `\left` <sub>83</sub>, `\middle` <sub>83</sub>, `\right` <sub>83</sub> | [approximated][verdict-464] | Math left group is kept ([tex.web § 1191](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22367)). The size of the list it delimits widens |
| `\lowercase` <sub>77</sub>, `\uppercase` <sub>77</sub> | [exact][verdict-100] | [tex.web § 1288](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23608). Widens a code an unknown token was assigned |
| `\mathbin` <sub>34</sub>, `\mathclose` <sub>30</sub>, `\mathinner` <sub>29</sub>, `\mathop` <sub>29</sub>, `\mathopen` <sub>33</sub>, `\mathord` <sub>34</sub>, `\mathpunct` <sub>35</sub>, `\mathrel` <sub>35</sub> | [approximated][verdict-298] | Sets the class of the next atom, whose size and spacing are followed. An operator whose nucleus is a list widens ([tex.web § 749](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14663) centres a one-character list) |
| `\mathchoice` <sub>82</sub> | [exact][verdict-459] | [tex.web § 1172](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22146): opens all four styles in sequence |
| `\mskip` <sub>83</sub> | [approximated][verdict-530] | `\mskip` in math units of the formula's style ([tex.web §§ 716](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14093), [732](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L14391)). Unknown where the formula is not followed |
| `\noalign` <sub>93</sub> | [approximated][verdict-456] | Cells set by their templates ([tex.web §§ 777](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15367)–[791](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15592)), `\valign` size unknown |
| `\noexpand` <sub>75</sub> | [exact][verdict-46] | [tex.web §§ 367](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7681), [358](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7503) |
| `\nonscript` <sub>83</sub> | [approximated][verdict-334] | Glue of no size in math ([tex.web § 1171](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22139)). Script styles, which cancel the next glue, widen |
| `\nullfont` <sub>75</sub> | [exact][verdict-105] | [tex.web § 1217](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22811): selecting a font is a local assignment |
| `\pagediscards` <sub>84</sub>, `\splitdiscards` <sub>93</sub> | [approximated][verdict-491] | etex.ch: the items the page builder or `\vsplit` discarded while `\savingvdiscards` was positive. Unknown where those are not known |
| `\parshapedimen` <sub>75</sub>, `\parshapeindent` <sub>76</sub>, `\parshapelength` <sub>76</sub> | [exact][verdict-235] | Read from the stored `\parshape` |
| `\penalty` <sub>95</sub> | [exact][verdict-521] | Penalty is appended as scanned |
| `\readline` <sub>70</sub> | [approximated][verdict-360] | [eTeX manual § 3.2](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf), including the terminal-fatal case. A stream number satex cannot pin down gives an unknown line and does not end the job |
| `\relax` <sub>78</sub> | [exact][verdict-116] | [tex.web § 1211](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22720) |
| `\scantokens` <sub>79</sub> | [exact][verdict-57] | [eTeX manual § 3.9](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf). A capacity overflow (`max_in_open`) is diagnosed, not assumed away |
| `\scriptfont` <sub>78</sub>, `\scriptscriptfont` <sub>78</sub>, `\textfont` <sub>78</sub> | [approximated][verdict-356] | Stored and consumed by satex's own font and math-code tables. An operand satex cannot pin down leaves the entry, or the font the name means, unknown |
| `\setbox` <sub>82</sub> | [exact][verdict-351] | Forwarded to the real box-scanning path |
| `\setlanguage` <sub>82</sub> | [exact][verdict-338] | Whatsit in horizontal mode, an illegal case elsewhere ([tex.web § 1377](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L24970)) |
| `\shipout` <sub>82</sub> | [exact][verdict-451] | Removes the box from the list, [tex.web § 1073](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20853)'s own effect on it |
| `\show` <sub>78</sub> | [exact][verdict-344] | `\show` |
| `\showgroups` <sub>82</sub>, `\showifs` <sub>82</sub>, `\showlists` <sub>82</sub> | [exact][verdict-345] | No operand. What it shows goes to the log alone ([tex.web § 1293](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23663)) |
| `\showthe` <sub>96</sub> | [exact][verdict-350] | `\showthe` |
| `\special` <sub>83</sub> | [approximated][verdict-127] | Manual's keywords are scanned exactly. No PDF is built, so the payload is recorded as an occurrence, not replayed |
| `\unexpanded` <sub>63</sub> | [exact][verdict-55] | [eTeX manual § 3.4](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf) |
| `\unhbox` <sub>83</sub>, `\unhcopy` <sub>83</sub>, `\unvbox` <sub>84</sub>, `\unvcopy` <sub>84</sub> | [approximated][verdict-478] | Void register adds nothing. A real one becomes Unknown, since its content is not tracked once boxed |
| `\unkern` <sub>82</sub>, `\unpenalty` <sub>82</sub>, `\unskip` <sub>82</sub> | [exact][verdict-520] | `\unskip`, `\unkern` and `\unpenalty` remove the real tail item |
| `\unless` <sub>78</sub> | [approximated][verdict-63] | etex.ch. Exact before a conditional. Before a name of unknown meaning the conditional it may open is left undecided |
| `\vrule` <sub>94</sub> | [approximated][verdict-441] | Real rule item in a horizontal list, but a `\vrule` met in a vertical list starts a paragraph and widens the enclosing box's dimensions rather than answering them exactly |
| `\vsplit` <sub>93</sub> | [approximated][verdict-509] | [tex.web §§ 970](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L18896)–[979](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L19081) on a recorded list, and a void register stays void. A list not recorded splits into parts of unknown size |
| `\write` <sub>78</sub> | [approximated][verdict-111] | `\immediate\write` is exact. A deferred `\write`'s text is recorded unexpanded, since satex never reaches shipout to expand it |

## pdfTeX extensions ✓

**All modeled**: 162 primitives, 82 of them exactly. Source: the [pdfTeX manual, "Primitives"](https://ctan.org/pkg/pdftex).

| primitives | fidelity | how |
| --- | --- | --- |
| `\efcode` <sub>31</sub>, `\knaccode` <sub>29</sub>, `\knbccode` <sub>29</sub>, `\knbscode` <sub>29</sub>, `\lpcode` <sub>31</sub>, `\rpcode` <sub>31</sub>, `\shbscode` <sub>32</sub>, `\stbscode` <sub>32</sub>, `\tagcode` <sub>75</sub> | [approximated][verdict-101] | Reads the stored font table. A read past the last-loaded font's dimensions is discarded, matching [tex.web § 580](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L11284)'s own recovery. An entry satex cannot pin down widens every one it may name |
| `\expanded` <sub>63</sub> | [exact][verdict-59] | Interface3, "Selecting tokens", and [pdfTeX manual, "\expanded"](https://ctan.org/pkg/pdftex) |
| `\ifincsname` <sub>67</sub>, `\ifpdfabsdim` <sub>87</sub>, `\ifpdfabsnum` <sub>90</sub>, `\ifpdfprimitive` <sub>70</sub> | [exact][verdict-189] | Computed from state satex already tracks (`eval_extra_condition`) |
| `\ignoreprimitiveerror` <sub>16</sub>, `\partokencontext` <sub>16</sub>, `\pdfadjustinterwordglue` <sub>16</sub>, `\pdfadjustspacing` <sub>16</sub>, `\pdfappendkern` <sub>16</sub>, `\pdfcompresslevel` <sub>16</sub>, `\pdfdecimaldigits` <sub>16</sub>, `\pdfdestmargin` <sub>17</sub>, `\pdfdraftmode` <sub>16</sub>, `\pdfeachlinedepth` <sub>17</sub>, `\pdfeachlineheight` <sub>17</sub>, `\pdffirstlineheight` <sub>17</sub>, `\pdfforcepagebox` <sub>16</sub>, `\pdfgamma` <sub>16</sub>, `\pdfgentounicode` <sub>16</sub>, `\pdfhorigin` <sub>17</sub>, `\pdfignoreddimen` <sub>17</sub>, `\pdfimageapplygamma` <sub>16</sub>, `\pdfimagegamma` <sub>16</sub>, `\pdfimagehicolor` <sub>16</sub>, `\pdfimageresolution` <sub>16</sub>, `\pdfinclusioncopyfonts` <sub>16</sub>, `\pdfinclusionerrorlevel` <sub>15</sub>, `\pdfinfoomitdate` <sub>15</sub>, `\pdflastlinedepth` <sub>17</sub>, `\pdflinkmargin` <sub>17</sub>, `\pdfmajorversion` <sub>15</sub>, `\pdfminorversion` <sub>16</sub>, `\pdfmovechars` <sub>16</sub>, `\pdfobjcompresslevel` <sub>16</sub>, `\pdfomitcharset` <sub>16</sub>, `\pdfomitinfodict` <sub>16</sub>, `\pdfomitprocset` <sub>16</sub>, `\pdfoptionalwaysusepdfpagebox` <sub>16</sub>, `\pdfoptionpdfinclusionerrorlevel` <sub>16</sub>, `\pdfoptionpdfminorversion` <sub>16</sub>, `\pdfoutput` <sub>16</sub>, `\pdfpagebox` <sub>16</sub>, `\pdfpageheight` <sub>17</sub>, `\pdfpagewidth` <sub>17</sub>, `\pdfpkresolution` <sub>16</sub>, `\pdfprependkern` <sub>16</sub>, `\pdfprotrudechars` <sub>16</sub>, `\pdfptexuseunderscore` <sub>16</sub>, `\pdfpxdimen` <sub>17</sub>, `\pdfsuppressptexinfo` <sub>16</sub>, `\pdfsuppresswarningdupdest` <sub>16</sub>, `\pdfsuppresswarningdupmap` <sub>16</sub>, `\pdfsuppresswarningpagegroup` <sub>16</sub>, `\pdfthreadmargin` <sub>16</sub>, `\pdftracingfonts` <sub>16</sub>, `\pdfuniqueresname` <sub>16</sub>, `\pdfvorigin` <sub>16</sub>, `\showstream` <sub>16</sub>, `\synctex` <sub>16</sub> | [exact][verdict-86] | Stored parameter table |
| `\leftmarginkern` <sub>69</sub>, `\pdfcreationdate` <sub>74</sub>, `\pdfinsertht` <sub>74</sub>, `\pdflastmatch` <sub>74</sub>, `\pdfmatch` <sub>62</sub>, `\pdfnormaldeviate` <sub>75</sub>, `\pdfpageref` <sub>62</sub>, `\pdftexbanner` <sub>74</sub>, `\pdfuniformdeviate` <sub>74</sub>, `\pdfxformname` <sub>53</sub>, `\pdfximagebbox` <sub>54</sub>, `\rightmarginkern` <sub>69</sub> | [approximated][verdict-427] | Scanned, answer unknown |
| `\letterspacefont` <sub>66</sub>, `\pdfcopyfont` <sub>78</sub> | [approximated][verdict-356] | Stored and consumed by satex's own font and math-code tables. An operand satex cannot pin down leaves the entry, or the font the name means, unknown |
| `\partokenname` <sub>74</sub> | [exact][verdict-344] | `\show` |
| `\pdfannot` <sub>93</sub>, `\pdfcatalog` <sub>83</sub>, `\pdfdest` <sub>71</sub>, `\pdffontattr` <sub>71</sub>, `\pdfglyphtounicode` <sub>72</sub>, `\pdfincludechars` <sub>71</sub>, `\pdfinfo` <sub>26</sub>, `\pdfmapfile` <sub>26</sub>, `\pdfmapline` <sub>25</sub>, `\pdfnames` <sub>26</sub>, `\pdfoutline` <sub>71</sub>, `\pdfrefobj` <sub>20</sub>, `\pdfrefxform` <sub>20</sub>, `\pdfrefximage` <sub>31</sub>, `\pdfsetmatrix` <sub>24</sub>, `\pdfsetrandomseed` <sub>35</sub>, `\pdfsnapy` <sub>91</sub>, `\pdfsnapycomp` <sub>37</sub>, `\pdfspacefont` <sub>26</sub>, `\pdfstartlink` <sub>55</sub>, `\pdfstartthread` <sub>55</sub>, `\pdfthread` <sub>71</sub>, `\pdftrailer` <sub>26</sub>, `\pdftrailerid` <sub>28</sub> | [approximated][verdict-372] | Scanned, not built |
| `\pdfcolorstack` <sub>83</sub> | [approximated][verdict-365] | Operation and stack id are tracked. The color text itself is a recorded occurrence, not replayed |
| `\pdfcolorstackinit` <sub>63</sub> | [approximated][verdict-417] | `\pdfcolorstackinit` hands out the next color stack number, widened rather than counted exactly. The color text is a recorded occurrence, not replayed |
| `\pdfelapsedtime` <sub>21</sub>, `\pdfrandomseed` <sub>75</sub> | [approximated][verdict-238] | Genuinely unknowable without the real engine's clock or RNG. Widens to Unknown |
| `\pdfendlink` <sub>22</sub>, `\pdfendthread` <sub>25</sub>, `\pdfrestore` <sub>24</sub>, `\pdfsave` <sub>25</sub>, `\pdfsavepos` <sub>38</sub>, `\pdfsnaprefpoint` <sub>36</sub> | [exact][verdict-333] | No operand, a whatsit on the current list |
| `\pdfescapehex` <sub>64</sub>, `\pdfescapename` <sub>63</sub>, `\pdfescapestring` <sub>63</sub>, `\pdfstrcmp` <sub>62</sub>, `\pdfunescapehex` <sub>64</sub> | [exact][verdict-392] | Manual's own algorithm, run for real |
| `\pdffakespace` <sub>23</sub>, `\pdfinterwordspaceoff` <sub>23</sub>, `\pdfinterwordspaceon` <sub>23</sub>, `\pdfrunninglinkoff` <sub>23</sub>, `\pdfrunninglinkon` <sub>20</sub> | [approximated][verdict-294] | No operand. The size of what `\span` or `\overline`/`\underline` builds is widened, not computed |
| `\pdffiledump` <sub>64</sub>, `\pdfmdfivesum` <sub>64</sub> | [exact][verdict-394] | Reads the real file |
| `\pdffilemoddate` <sub>63</sub> | [approximated][verdict-400] | Form of a date, its digits unknown: satex does not read file modification times |
| `\pdffilesize` <sub>64</sub> | [approximated][verdict-395] | Project file's size: only whether it is empty, so an edit leaves what was read before standing |
| `\pdffontexpand` <sub>70</sub> | [approximated][verdict-321] | Its limits are read. Stretching glyphs on a line is not followed |
| `\pdffontname` <sub>61</sub>, `\pdffontobjnum` <sub>61</sub> | [approximated][verdict-416] | Widens to Unknown. No PDF font object is built |
| `\pdffontsize` <sub>62</sub> | [exact][verdict-403] | Font's real design size |
| `\pdflastannot` <sub>25</sub>, `\pdflastlink` <sub>25</sub>, `\pdflastobj` <sub>24</sub>, `\pdflastxform` <sub>23</sub>, `\pdflastximage` <sub>21</sub>, `\pdflastximagecolordepth` <sub>23</sub>, `\pdflastximagepages` <sub>23</sub>, `\pdflastxpos` <sub>25</sub>, `\pdflastypos` <sub>75</sub>, `\pdfretval` <sub>25</sub> | [approximated][verdict-240] | Assumed 0 (`analysis.assume_positions`, `position-assumed`), else Unknown: the page builder places marks |
| `\pdfliteral` <sub>83</sub>, `\pdfobj` <sub>75</sub> | [approximated][verdict-127] | Manual's keywords are scanned exactly. No PDF is built, so the payload is recorded as an occurrence, not replayed |
| `\pdfnobuiltintounicode` <sub>71</sub>, `\pdfnoligatures` <sub>83</sub> | [approximated][verdict-317] | Font is read. Without its ligatures (`\ignoreligaturesinfont`, `\pdfnoligatures`) its text has no known size |
| `\pdfpageattr` <sub>19</sub>, `\pdfpageresources` <sub>19</sub>, `\pdfpagesattr` <sub>19</sub>, `\pdfpkmode` <sub>19</sub> | [approximated][verdict-88] | Stored parameter table, but setting any `\every…` list widens the dimensions of boxes that were already packed before it was read |
| `\pdfprimitive` <sub>73</sub> | [exact][verdict-422] | Re-injects the frozen meaning for normal expansion to re-process, as `\pdfprimitive` does |
| `\pdfresettimer` <sub>82</sub> | [exact][verdict-293] | No operand, no effect |
| `\pdfshellescape` <sub>76</sub> | [exact][verdict-236] | Configuration's own setting |
| `\pdftexrevision` <sub>75</sub> | [exact][verdict-389] | Real constant or stored name |
| `\pdftexversion` <sub>76</sub> | [exact][verdict-216] | Read from state satex already tracks |
| `\pdfxform` <sub>79</sub> | [approximated][verdict-328] | Takes the box. Its size is kept in LuaTeX, its object number is unknown |
| `\pdfximage` <sub>63</sub> | [exact][verdict-364] | File name reaches `observe::image` |
| `\quitvmode` <sub>78</sub> | [exact][verdict-439] | [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web)'s own mode-transition rules |

## XeTeX extensions ✓

**All modeled**: 94 primitives, 24 of them exactly. Source: the [XeTeX reference](https://tug.org/xetex/).

| primitives | fidelity | how |
| --- | --- | --- |
| `\Uchar` <sub>75</sub>, `\Ucharcat` <sub>75</sub> | [exact][verdict-402] | [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web), eTeX and XeTeX's character and category-code construction rules |
| `\Udelcode` <sub>78</sub>, `\Udelcodenum` <sub>92</sub>, `\Umathcode` <sub>78</sub>, `\Umathcodenum` <sub>92</sub>, `\XeTeXcharclass` <sub>78</sub>, `\XeTeXdelcode` <sub>78</sub>, `\XeTeXdelcodenum` <sub>92</sub>, `\XeTeXinterchartoks` <sub>79</sub>, `\XeTeXmathcode` <sub>78</sub>, `\XeTeXmathcodenum` <sub>92</sub> | [approximated][verdict-280] | Table satex stores and reads back exactly for a known entry. One it cannot pin down widens every entry the write may have reached |
| `\Udelimiter` <sub>44</sub>, `\Umathaccent` <sub>83</sub>, `\Umathchar` <sub>44</sub>, `\Umathcharnum` <sub>57</sub>, `\XeTeXdefaultencoding` <sub>78</sub>, `\XeTeXdelimiter` <sub>41</sub>, `\XeTeXinputencoding` <sub>77</sub>, `\XeTeXlinebreaklocale` <sub>83</sub>, `\XeTeXmathaccent` <sub>83</sub>, `\XeTeXmathchar` <sub>41</sub>, `\XeTeXmathcharnum` <sub>54</sub>, `\XeTeXpdffile` <sub>83</sub>, `\XeTeXpicfile` <sub>83</sub>, `\setrandomseed` <sub>37</sub> | [approximated][verdict-372] | Scanned, not built |
| `\Umathchardef` <sub>78</sub>, `\Umathcharnumdef` <sub>92</sub>, `\XeTeXmathchardef` <sub>78</sub>, `\XeTeXmathcharnumdef` <sub>92</sub> | [approximated][verdict-356] | Stored and consumed by satex's own font and math-code tables. An operand satex cannot pin down leaves the entry, or the font the name means, unknown |
| `\Uradical` <sub>83</sub>, `\XeTeXradical` <sub>83</sub> | [approximated][verdict-311] | `\radical` with no large variant. A slot no TFM font has widens the size |
| `\XeTeXOTcountfeatures` <sub>75</sub>, `\XeTeXOTcountlanguages` <sub>75</sub>, `\XeTeXOTcountscripts` <sub>76</sub>, `\XeTeXOTfeaturetag` <sub>75</sub>, `\XeTeXOTlanguagetag` <sub>75</sub>, `\XeTeXOTscripttag` <sub>76</sub>, `\XeTeXcharglyph` <sub>75</sub>, `\XeTeXcountfeatures` <sub>75</sub>, `\XeTeXcountglyphs` <sub>76</sub>, `\XeTeXcountselectors` <sub>75</sub>, `\XeTeXcountvariations` <sub>75</sub>, `\XeTeXfeaturecode` <sub>75</sub>, `\XeTeXfindfeaturebyname` <sub>75</sub>, `\XeTeXfindselectorbyname` <sub>75</sub>, `\XeTeXfindvariationbyname` <sub>75</sub>, `\XeTeXfirstfontchar` <sub>76</sub>, `\XeTeXfonttype` <sub>76</sub>, `\XeTeXglyphbounds` <sub>75</sub>, `\XeTeXglyphindex` <sub>75</sub>, `\XeTeXisdefaultselector` <sub>75</sub>, `\XeTeXisexclusivefeature` <sub>75</sub>, `\XeTeXlastfontchar` <sub>76</sub>, `\XeTeXselectorcode` <sub>75</sub>, `\XeTeXvariation` <sub>75</sub>, `\XeTeXvariationdefault` <sub>75</sub>, `\XeTeXvariationmax` <sub>75</sub>, `\XeTeXvariationmin` <sub>75</sub> | [approximated][verdict-252] | Font's real tables |
| `\XeTeXdashbreakstate` <sub>16</sub>, `\XeTeXgenerateactualtext` <sub>16</sub>, `\XeTeXhyphenatablelength` <sub>16</sub>, `\XeTeXinputnormalization` <sub>16</sub>, `\XeTeXinterchartokenstate` <sub>16</sub>, `\XeTeXinterwordspaceshaping` <sub>17</sub>, `\XeTeXlinebreakpenalty` <sub>17</sub>, `\XeTeXlinebreakskip` <sub>26</sub>, `\XeTeXprotrudechars` <sub>17</sub>, `\XeTeXtracingfonts` <sub>17</sub>, `\XeTeXupwardsmode` <sub>17</sub>, `\XeTeXuseglyphmetrics` <sub>17</sub>, `\suppressfontnotfounderror` <sub>16</sub> | [exact][verdict-86] | Stored parameter table |
| `\XeTeXfeaturename` <sub>74</sub>, `\XeTeXglyphname` <sub>74</sub>, `\XeTeXselectorname` <sub>74</sub>, `\XeTeXvariationname` <sub>74</sub> | [approximated][verdict-425] | Exact from a loaded font's real tables. Unknown once they aren't resolved |
| `\XeTeXglyph` <sub>96</sub> | [approximated][verdict-495] | Glyph of unknown size. An error in a TFM font |
| `\XeTeXpdfpagecount` <sub>69</sub> | [approximated][verdict-250] | Widens to Unknown. The file's page count needs parsing a PDF satex does not read |
| `\XeTeXrevision` <sub>74</sub> | [exact][verdict-389] | Real constant or stored name |
| `\XeTeXversion` <sub>75</sub> | [exact][verdict-244] | Constant |
| `\creationdate` <sub>74</sub>, `\normaldeviate` <sub>75</sub>, `\uniformdeviate` <sub>74</sub> | [approximated][verdict-427] | Scanned, answer unknown |
| `\elapsedtime` <sub>21</sub>, `\randomseed` <sub>75</sub> | [approximated][verdict-238] | Genuinely unknowable without the real engine's clock or RNG. Widens to Unknown |
| `\filedump` <sub>64</sub>, `\mdfivesum` <sub>64</sub> | [exact][verdict-394] | Reads the real file |
| `\filemoddate` <sub>63</sub> | [approximated][verdict-400] | Form of a date, its digits unknown: satex does not read file modification times |
| `\filesize` <sub>64</sub> | [approximated][verdict-395] | Project file's size: only whether it is empty, so an edit leaves what was read before standing |
| `\ifprimitive` <sub>70</sub> | [exact][verdict-189] | Computed from state satex already tracks (`eval_extra_condition`) |
| `\primitive` <sub>73</sub> | [exact][verdict-422] | Re-injects the frozen meaning for normal expansion to re-process, as `\pdfprimitive` does |
| `\resettimer` <sub>82</sub> | [exact][verdict-293] | No operand, no effect |
| `\shellescape` <sub>76</sub> | [exact][verdict-236] | Configuration's own setting |
| `\strcmp` <sub>62</sub> | [exact][verdict-392] | Manual's own algorithm, run for real |

## LuaTeX extensions ✓

**All modeled**: 306 primitives, 108 of them exactly. Source: the [LuaTeX manual](https://ctan.org/pkg/luatex).

| primitives | fidelity | how |
| --- | --- | --- |
| `\Udelimiterover` <sub>65</sub>, `\Udelimiterunder` <sub>62</sub>, `\Uhextensible` <sub>93</sub>, `\Unosubscript` <sub>83</sub>, `\Unosuperscript` <sub>83</sub>, `\Uoverdelimiter` <sub>62</sub>, `\Uroot` <sub>83</sub>, `\Uskewed` <sub>83</sub>, `\Uskewedwithdelims` <sub>83</sub>, `\Ustack` <sub>83</sub>, `\Uunderdelimiter` <sub>62</sub>, `\Uvextensible` <sub>93</sub> | [approximated][verdict-313] | Scanned as texmath.c does. The size of what it builds widens |
| `\Uleft` <sub>82</sub>, `\Umiddle` <sub>82</sub>, `\Uright` <sub>82</sub> | [approximated][verdict-464] | Math left group is kept ([tex.web § 1191](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22367)). The size of the list it delimits widens |
| `\Umathaxis` <sub>13</sub>, `\Umathbinbinspacing` <sub>3</sub>, `\Umathbinclosespacing` <sub>4</sub>, `\Umathbininnerspacing` <sub>4</sub>, `\Umathbinopenspacing` <sub>4</sub>, `\Umathbinopspacing` <sub>4</sub>, `\Umathbinordspacing` <sub>5</sub>, `\Umathbinpunctspacing` <sub>5</sub>, `\Umathbinrelspacing` <sub>5</sub>, `\Umathclosebinspacing` <sub>5</sub>, `\Umathcloseclosespacing` <sub>5</sub>, `\Umathcloseinnerspacing` <sub>5</sub>, `\Umathcloseopenspacing` <sub>5</sub>, `\Umathcloseopspacing` <sub>5</sub>, `\Umathcloseordspacing` <sub>4</sub>, `\Umathclosepunctspacing` <sub>4</sub>, `\Umathcloserelspacing` <sub>4</sub>, `\Umathconnectoroverlapmin` <sub>14</sub>, `\Umathfractiondelsize` <sub>14</sub>, `\Umathfractiondenomdown` <sub>14</sub>, `\Umathfractiondenomvgap` <sub>14</sub>, `\Umathfractionnumup` <sub>14</sub>, `\Umathfractionnumvgap` <sub>14</sub>, `\Umathfractionrule` <sub>14</sub>, `\Umathinnerbinspacing` <sub>4</sub>, `\Umathinnerclosespacing` <sub>4</sub>, `\Umathinnerinnerspacing` <sub>4</sub>, `\Umathinneropenspacing` <sub>4</sub>, `\Umathinneropspacing` <sub>4</sub>, `\Umathinnerordspacing` <sub>4</sub>, `\Umathinnerpunctspacing` <sub>4</sub>, `\Umathinnerrelspacing` <sub>4</sub>, `\Umathlimitabovebgap` <sub>14</sub>, `\Umathlimitabovekern` <sub>14</sub>, `\Umathlimitabovevgap` <sub>14</sub>, `\Umathlimitbelowbgap` <sub>14</sub>, `\Umathlimitbelowkern` <sub>14</sub>, `\Umathlimitbelowvgap` <sub>14</sub>, `\Umathnolimitsubfactor` <sub>14</sub>, `\Umathnolimitsupfactor` <sub>14</sub>, `\Umathopbinspacing` <sub>4</sub>, `\Umathopclosespacing` <sub>4</sub>, `\Umathopenbinspacing` <sub>4</sub>, `\Umathopenclosespacing` <sub>4</sub>, `\Umathopeninnerspacing` <sub>4</sub>, `\Umathopenopenspacing` <sub>4</sub>, `\Umathopenopspacing` <sub>4</sub>, `\Umathopenordspacing` <sub>4</sub>, `\Umathopenpunctspacing` <sub>4</sub>, `\Umathopenrelspacing` <sub>4</sub>, `\Umathoperatorsize` <sub>14</sub>, `\Umathopinnerspacing` <sub>4</sub>, `\Umathopopenspacing` <sub>4</sub>, `\Umathopopspacing` <sub>4</sub>, `\Umathopordspacing` <sub>4</sub>, `\Umathoppunctspacing` <sub>4</sub>, `\Umathoprelspacing` <sub>4</sub>, `\Umathordbinspacing` <sub>4</sub>, `\Umathordclosespacing` <sub>4</sub>, `\Umathordinnerspacing` <sub>4</sub>, `\Umathordopenspacing` <sub>4</sub>, `\Umathordopspacing` <sub>4</sub>, `\Umathordordspacing` <sub>4</sub>, `\Umathordpunctspacing` <sub>4</sub>, `\Umathordrelspacing` <sub>4</sub>, `\Umathoverbarkern` <sub>14</sub>, `\Umathoverbarrule` <sub>14</sub>, `\Umathoverbarvgap` <sub>14</sub>, `\Umathoverdelimiterbgap` <sub>14</sub>, `\Umathoverdelimitervgap` <sub>14</sub>, `\Umathpunctbinspacing` <sub>4</sub>, `\Umathpunctclosespacing` <sub>4</sub>, `\Umathpunctinnerspacing` <sub>4</sub>, `\Umathpunctopenspacing` <sub>4</sub>, `\Umathpunctopspacing` <sub>4</sub>, `\Umathpunctordspacing` <sub>4</sub>, `\Umathpunctpunctspacing` <sub>4</sub>, `\Umathpunctrelspacing` <sub>4</sub>, `\Umathquad` <sub>14</sub>, `\Umathradicaldegreeafter` <sub>14</sub>, `\Umathradicaldegreebefore` <sub>14</sub>, `\Umathradicaldegreeraise` <sub>17</sub>, `\Umathradicalkern` <sub>14</sub>, `\Umathradicalrule` <sub>14</sub>, `\Umathradicalvgap` <sub>14</sub>, `\Umathrelbinspacing` <sub>4</sub>, `\Umathrelclosespacing` <sub>4</sub>, `\Umathrelinnerspacing` <sub>4</sub>, `\Umathrelopenspacing` <sub>4</sub>, `\Umathrelopspacing` <sub>4</sub>, `\Umathrelordspacing` <sub>4</sub>, `\Umathrelpunctspacing` <sub>4</sub>, `\Umathrelrelspacing` <sub>4</sub>, `\Umathskewedfractionhgap` <sub>14</sub>, `\Umathskewedfractionvgap` <sub>14</sub>, `\Umathspaceafterscript` <sub>14</sub>, `\Umathstackdenomdown` <sub>14</sub>, `\Umathstacknumup` <sub>14</sub>, `\Umathstackvgap` <sub>14</sub>, `\Umathsubshiftdown` <sub>14</sub>, `\Umathsubshiftdrop` <sub>14</sub>, `\Umathsubsupshiftdown` <sub>15</sub>, `\Umathsubsupvgap` <sub>15</sub>, `\Umathsubtopmax` <sub>15</sub>, `\Umathsupbottommin` <sub>14</sub>, `\Umathsupshiftdrop` <sub>13</sub>, `\Umathsupshiftup` <sub>13</sub>, `\Umathsupsubbottommax` <sub>13</sub>, `\Umathunderbarkern` <sub>14</sub>, `\Umathunderbarrule` <sub>14</sub>, `\Umathunderbarvgap` <sub>14</sub>, `\Umathunderdelimiterbgap` <sub>14</sub>, `\Umathunderdelimitervgap` <sub>13</sub> | [approximated][verdict-265] | mlist.c `fixup_math_parameters`: each style's value, taken from the math fonts as a family gets them. An unknown style or font leaves every parameter unknown |
| `\Umathcharclass` <sub>75</sub>, `\Umathcharfam` <sub>74</sub>, `\Umathcharslot` <sub>75</sub> | [exact][verdict-415] | Read from the character's math code |
| `\Ustartdisplaymath` <sub>84</sub>, `\Ustopdisplaymath` <sub>84</sub> | [approximated][verdict-307] | Opens and closes a formula as `$$` does. The line's width is known up to `\hsize` |
| `\Ustartmath` <sub>82</sub>, `\Ustopmath` <sub>82</sub> | [exact][verdict-309] | Opens and closes a formula as `$` and `$$` do |
| `\Usubscript` <sub>82</sub>, `\Usuperscript` <sub>82</sub> | [exact][verdict-305] | Read as `^` or `_` |
| `\adjustspacing` <sub>17</sub>, `\automatichyphenmode` <sub>17</sub>, `\automatichyphenpenalty` <sub>17</sub>, `\breakafterdirmode` <sub>17</sub>, `\compoundhyphenmode` <sub>17</sub>, `\discretionaryligaturemode` <sub>17</sub>, `\draftmode` <sub>17</sub>, `\exceptionpenalty` <sub>17</sub>, `\exhyphenchar` <sub>17</sub>, `\explicithyphenpenalty` <sub>17</sub>, `\firstvalidlanguage` <sub>17</sub>, `\fixupboxesmode` <sub>17</sub>, `\glyphdimensionsmode` <sub>17</sub>, `\hyphenationbounds` <sub>17</sub>, `\hyphenpenaltymode` <sub>16</sub>, `\localbrokenpenalty` <sub>17</sub>, `\localinterlinepenalty` <sub>17</sub>, `\luacopyinputnodes` <sub>17</sub>, `\mathdefaultsmode` <sub>16</sub>, `\mathdelimitersmode` <sub>16</sub>, `\mathdisplayskipmode` <sub>16</sub>, `\mathemptydisplaymode` <sub>16</sub>, `\matheqdirmode` <sub>16</sub>, `\matheqnogapstep` <sub>16</sub>, `\mathflattenmode` <sub>16</sub>, `\mathitalicsmode` <sub>16</sub>, `\mathnolimitsmode` <sub>16</sub>, `\mathpenaltiesmode` <sub>16</sub>, `\mathrulesfam` <sub>16</sub>, `\mathrulesmode` <sub>16</sub>, `\mathrulethicknessmode` <sub>16</sub>, `\mathscriptboxmode` <sub>16</sub>, `\mathscriptcharmode` <sub>16</sub>, `\mathscriptsmode` <sub>16</sub>, `\mathsurroundmode` <sub>16</sub>, `\mathsurroundskip` <sub>26</sub>, `\nokerns` <sub>16</sub>, `\noligs` <sub>16</sub>, `\nospaces` <sub>16</sub>, `\outputbox` <sub>16</sub>, `\outputmode` <sub>16</sub>, `\pagebottomoffset` <sub>17</sub>, `\pageheight` <sub>17</sub>, `\pageleftoffset` <sub>17</sub>, `\pagerightoffset` <sub>17</sub>, `\pagetopoffset` <sub>16</sub>, `\pagewidth` <sub>16</sub>, `\prebinoppenalty` <sub>16</sub>, `\predisplaygapfactor` <sub>16</sub>, `\prerelpenalty` <sub>16</sub>, `\protrudechars` <sub>16</sub>, `\pxdimen` <sub>16</sub>, `\shapemode` <sub>16</sub>, `\suppressifcsnameerror` <sub>16</sub>, `\suppresslongerror` <sub>16</sub>, `\suppressmathparerror` <sub>16</sub>, `\suppressoutererror` <sub>16</sub>, `\suppressprimitiveerror` <sub>16</sub>, `\tracingfonts` <sub>16</sub>, `\variablefam` <sub>16</sub> | [exact][verdict-86] | Stored parameter table |
| `\alignmark` <sub>70</sub> | [exact][verdict-135] | `#`: in a template or a definition the parameter, elsewhere dropped |
| `\aligntab` <sub>68</sub> | [exact][verdict-134] | `&`: ends the cell, or begins one between rows ([tex.web § 785](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15499)) |
| `\attribute` <sub>97</sub>, `\attributedef` <sub>92</sub> | [approximated][verdict-72] | Exact for a known register index. An unknown index joins the value into every register it could name (`weaken_registers`) |
| `\automaticdiscretionary` <sub>83</sub> | [approximated][verdict-485] | `\exhyphenchar`, then as `\-` |
| `\begincsname` <sub>66</sub>, `\lastnamedcs` <sub>75</sub> | [exact][verdict-54] | [LuaTeX manual, "Macros"](https://ctan.org/pkg/luatex) |
| `\bodydir` <sub>41</sub>, `\bodydirection` <sub>41</sub>, `\linedir` <sub>41</sub>, `\linedirection` <sub>41</sub>, `\mathdir` <sub>41</sub>, `\mathdirection` <sub>41</sub>, `\pagedir` <sub>39</sub>, `\pagedirection` <sub>39</sub>, `\pardir` <sub>39</sub>, `\pardirection` <sub>39</sub>, `\textdir` <sub>39</sub>, `\textdirection` <sub>39</sub> | [approximated][verdict-269] | directions.c `scan_direction`: stored and read back exactly. A vertical direction turns boxes, whose sizes are unknown from there on |
| `\boundary` <sub>95</sub>, `\protrusionboundary` <sub>95</sub>, `\wordboundary` <sub>82</sub> | [exact][verdict-483] | No ligature across it. In math it is nothing and its number is read on (maincontrol.c) |
| `\boxdir` <sub>79</sub>, `\boxdirection` <sub>79</sub> | [approximated][verdict-276] | Exact for a void box, one given its direction in the register, and while only `TLT` was used. Unknown otherwise |
| `\catcodetable` <sub>78</sub>, `\initcatcodetable` <sub>30</sub>, `\luaescapestring` <sub>63</sub>, `\savecatcodetable` <sub>78</sub> | [exact][verdict-552] | Real string escape or catcode-table operation |
| `\clearmarks` <sub>83</sub> | [approximated][verdict-315] | Every class loses its order, and may be empty or hold an earlier text |
| `\copyfont` <sub>78</sub>, `\setfontid` <sub>83</sub> | [approximated][verdict-356] | Stored and consumed by satex's own font and math-code tables. An operand satex cannot pin down leaves the entry, or the font the name means, unknown |
| `\crampeddisplaystyle` <sub>34</sub>, `\crampedscriptscriptstyle` <sub>30</sub>, `\crampedscriptstyle` <sub>29</sub>, `\crampedtextstyle` <sub>29</sub> | [approximated][verdict-460] | [tex.web § 1171](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22139): the style of the atoms after it in inline math. Scripts in display style widen |
| `\csstring` <sub>73</sub> | [approximated][verdict-143] | Exact for a known operand. Widens when the token's meaning or a register's digits are unresolved |
| `\deferred` <sub>82</sub> | [exact][verdict-322] | Undoes `\immediate`. Without it extensions wait for `\shipout` too |
| `\directlua` <sub>96</sub>, `\latelua` <sub>83</sub> | [approximated][verdict-541] | Chunk runs for real where a Lua host is available. A failed or unavailable run is diagnosed and widened |
| `\dviextension` <sub>23</sub> | [approximated][verdict-294] | No operand. The size of what `\span` or `\overline`/`\underline` builds is widened, not computed |
| `\dvifeedback` <sub>74</sub>, `\dvivariable` <sub>74</sub> | [exact][verdict-404] | Error that expands to nothing, as in a PDF run |
| `\eTeXVersion` <sub>75</sub>, `\fontid` <sub>74</sub>, `\luatexbanner` <sub>74</sub>, `\luatexrevision` <sub>74</sub> | [exact][verdict-389] | Real constant or stored name |
| `\eTeXglueshrinkorder` <sub>90</sub>, `\eTeXgluestretchorder` <sub>90</sub> | [exact][verdict-228] | Computed from a known glue spec |
| `\eTeXminorversion` <sub>76</sub> | [exact][verdict-216] | Read from state satex already tracks |
| `\endlocalcontrol` <sub>82</sub> | [exact][verdict-293] | No operand, no effect |
| `\etoksapp` <sub>85</sub>, `\etokspre` <sub>85</sub>, `\gtoksapp` <sub>85</sub>, `\gtokspre` <sub>85</sub>, `\toksapp` <sub>85</sub>, `\tokspre` <sub>85</sub>, `\xtoksapp` <sub>85</sub>, `\xtokspre` <sub>85</sub> | [approximated][verdict-329] | Ltx `combine_the_toks`: exact for a known register and text. An unpinned register number weakens every one it may name |
| `\expandglyphsinfont` <sub>70</sub> | [approximated][verdict-321] | Its limits are read. Stretching glyphs on a line is not followed |
| `\explicitdiscretionary` <sub>82</sub> | [exact][verdict-490] | [tex.web § 1117](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21396): a discretionary that breaks before the font's `\hyphenchar` |
| `\formatname` <sub>74</sub> | [approximated][verdict-410] | Name TeX Live gives the format of the kernel the run starts from |
| `\gleaders` <sub>72</sub> | [approximated][verdict-447] | Box or rule is scanned exactly. [tex.web § 1078](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20920)'s repeated copies are not laid out, since satex tracks natural size, not a page |
| `\glet` <sub>78</sub> | [exact][verdict-43] | [tex.web § 1221](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22838), including the two-token `\futurelet` lookahead |
| `\hjcode` <sub>92</sub>, `\hyphenationmin` <sub>92</sub>, `\postexhyphenchar` <sub>92</sub>, `\posthyphenchar` <sub>92</sub>, `\preexhyphenchar` <sub>92</sub>, `\prehyphenchar` <sub>92</sub> | [approximated][verdict-274] | Stored by language and read back exactly. Where words then break is unknown |
| `\hpack` <sub>92</sub>, `\tpack` <sub>93</sub>, `\vpack` <sub>93</sub> | [exact][verdict-504] | Real box machinery |
| `\ifabsdim` <sub>87</sub>, `\ifabsnum` <sub>90</sub> | [exact][verdict-189] | Computed from state satex already tracks (`eval_extra_condition`) |
| `\ifcondition` <sub>77</sub> | [exact][verdict-191] | Nothing where it is read, a conditional where one is skipped (conditional.c) |
| `\ignoreligaturesinfont` <sub>83</sub> | [approximated][verdict-317] | Font is read. Without its ligatures (`\ignoreligaturesinfont`, `\pdfnoligatures`) its text has no known size |
| `\immediateassigned` <sub>88</sub>, `\immediateassignment` <sub>89</sub> | [approximated][verdict-405] | Assignments run where they expand (textoken.c). A `\setbox` runs too, where LuaTeX refuses it |
| `\insertht` <sub>74</sub> | [approximated][verdict-427] | Scanned, answer unknown |
| `\lastsavedboxresourceindex` <sub>66</sub>, `\lastsavedimageresourceindex` <sub>67</sub>, `\lastsavedimageresourcepages` <sub>75</sub> | [exact][verdict-247] | Images and boxes saved in this run, counted together. The pages of a PDF are not |
| `\lastxpos` <sub>25</sub>, `\lastypos` <sub>75</sub> | [approximated][verdict-240] | Assumed 0 (`analysis.assume_positions`, `position-assumed`), else Unknown: the page builder places marks |
| `\lateluafunction` <sub>82</sub> | [exact][verdict-549] | Whatsit. What the function does at shipout reaches no later input |
| `\leftghost` <sub>83</sub>, `\rightghost` <sub>83</sub> | [approximated][verdict-486] | Its token is read. What it kerns with widens |
| `\letcharcode` <sub>78</sub> | [approximated][verdict-314] | `\let` of the active character. An unknown number is a gap |
| `\localleftbox` <sub>83</sub>, `\localrightbox` <sub>83</sub> | [approximated][verdict-458] | Box is run. The paragraphs whose lines get it have no known height |
| `\luabytecode` <sub>64</sub>, `\luabytecodecall` <sub>64</sub>, `\luafunction` <sub>67</sub>, `\luafunctioncall` <sub>67</sub> | [approximated][verdict-545] | Function runs for real where a Lua host is available. A failed or unavailable run is diagnosed and widened |
| `\luadef` <sub>78</sub> | [exact][verdict-550] | Names a Lua function, expandable unless `\protected` |
| `\luatexversion` <sub>76</sub> | [exact][verdict-245] | Probed from the real `luatex --version` for this run, 124 without one |
| `\mathoption` <sub>10</sub> | [exact][verdict-327] | Up to 1.22 reads `old⟨number⟩`, since 1.24 ends the run, as LuaTeX does |
| `\mathstyle` <sub>74</sub> | [approximated][verdict-411] | Style of the formula satex follows. Digits of unknown value where it is not followed |
| `\nohrule` <sub>93</sub> | [exact][verdict-476] | Real item, appended to the list satex tracks |
| `\novrule` <sub>94</sub> | [approximated][verdict-441] | Real rule item in a horizontal list, but a `\vrule` met in a vertical list starts a paragraph and widens the enclosing box's dimensions rather than answering them exactly |
| `\pdfextension` <sub>83</sub> | [approximated][verdict-127] | Manual's keywords are scanned exactly. No PDF is built, so the payload is recorded as an occurrence, not replayed |
| `\pdffeedback` <sub>74</sub> | [approximated][verdict-409] | pdfTeX's query of that name, or a number in the object table |
| `\pdfvariable` <sub>78</sub> | [approximated][verdict-123] | Expands to a token of its own that is the parameter the manual names, set, read and undone as one. No PDF is built, so no setting shows |
| `\saveboxresource` <sub>81</sub> | [approximated][verdict-328] | Takes the box. Its size is kept in LuaTeX, its object number is unknown |
| `\saveimageresource` <sub>66</sub> | [exact][verdict-364] | File name reaches `observe::image` |
| `\savepos` <sub>36</sub> | [exact][verdict-333] | No operand, a whatsit on the current list |
| `\scantextokens` <sub>78</sub> | [exact][verdict-57] | [eTeX manual § 3.9](https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf). A capacity overflow (`max_in_open`) is diagnosed, not assumed away |
| `\useboxresource` <sub>71</sub>, `\useimageresource` <sub>81</sub> | [approximated][verdict-323] | Rule of the saved box's or image's size, scaled to the lengths given within a scaled point |

**All 954 primitives are modeled.**

[verdict-100]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L100
[verdict-101]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L101
[verdict-105]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L105
[verdict-107]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L107
[verdict-108]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L108
[verdict-109]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L109
[verdict-110]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L110
[verdict-111]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L111
[verdict-115]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L115
[verdict-116]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L116
[verdict-117]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L117
[verdict-119]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L119
[verdict-123]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L123
[verdict-127]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L127
[verdict-134]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L134
[verdict-135]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L135
[verdict-142]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L142
[verdict-143]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L143
[verdict-157]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L157
[verdict-158]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L158
[verdict-163]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L163
[verdict-165]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L165
[verdict-167]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L167
[verdict-170]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L170
[verdict-173]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L173
[verdict-175]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L175
[verdict-180]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L180
[verdict-184]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L184
[verdict-189]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L189
[verdict-191]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L191
[verdict-192]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L192
[verdict-205]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L205
[verdict-207]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L207
[verdict-211]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L211
[verdict-216]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L216
[verdict-219]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L219
[verdict-228]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L228
[verdict-230]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L230
[verdict-231]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L231
[verdict-235]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L235
[verdict-236]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L236
[verdict-238]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L238
[verdict-240]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L240
[verdict-244]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L244
[verdict-245]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L245
[verdict-247]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L247
[verdict-250]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L250
[verdict-252]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L252
[verdict-263]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L263
[verdict-265]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L265
[verdict-269]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L269
[verdict-274]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L274
[verdict-276]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L276
[verdict-280]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L280
[verdict-293]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L293
[verdict-294]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L294
[verdict-298]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L298
[verdict-303]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L303
[verdict-305]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L305
[verdict-307]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L307
[verdict-309]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L309
[verdict-311]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L311
[verdict-313]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L313
[verdict-314]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L314
[verdict-315]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L315
[verdict-316]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L316
[verdict-317]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L317
[verdict-321]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L321
[verdict-322]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L322
[verdict-323]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L323
[verdict-327]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L327
[verdict-328]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L328
[verdict-329]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L329
[verdict-333]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L333
[verdict-334]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L334
[verdict-338]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L338
[verdict-339]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L339
[verdict-343]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L343
[verdict-344]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L344
[verdict-345]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L345
[verdict-346]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L346
[verdict-350]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L350
[verdict-351]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L351
[verdict-352]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L352
[verdict-356]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L356
[verdict-360]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L360
[verdict-364]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L364
[verdict-365]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L365
[verdict-372]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L372
[verdict-389]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L389
[verdict-392]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L392
[verdict-394]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L394
[verdict-395]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L395
[verdict-400]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L400
[verdict-402]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L402
[verdict-403]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L403
[verdict-404]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L404
[verdict-405]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L405
[verdict-409]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L409
[verdict-41]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L41
[verdict-410]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L410
[verdict-411]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L411
[verdict-415]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L415
[verdict-416]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L416
[verdict-417]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L417
[verdict-422]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L422
[verdict-425]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L425
[verdict-427]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L427
[verdict-43]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L43
[verdict-436]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L436
[verdict-439]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L439
[verdict-44]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L44
[verdict-441]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L441
[verdict-447]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L447
[verdict-45]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L45
[verdict-451]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L451
[verdict-453]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L453
[verdict-456]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L456
[verdict-458]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L458
[verdict-459]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L459
[verdict-46]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L46
[verdict-460]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L460
[verdict-464]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L464
[verdict-476]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L476
[verdict-478]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L478
[verdict-483]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L483
[verdict-485]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L485
[verdict-486]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L486
[verdict-490]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L490
[verdict-491]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L491
[verdict-495]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L495
[verdict-496]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L496
[verdict-50]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L50
[verdict-504]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L504
[verdict-505]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L505
[verdict-509]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L509
[verdict-520]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L520
[verdict-521]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L521
[verdict-522]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L522
[verdict-530]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L530
[verdict-54]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L54
[verdict-541]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L541
[verdict-545]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L545
[verdict-549]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L549
[verdict-55]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L55
[verdict-550]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L550
[verdict-552]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L552
[verdict-57]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L57
[verdict-59]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L59
[verdict-61]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L61
[verdict-63]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L63
[verdict-68]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L68
[verdict-72]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L72
[verdict-76]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L76
[verdict-77]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L77
[verdict-81]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L81
[verdict-86]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L86
[verdict-88]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L88
[verdict-92]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L92
[verdict-96]: https://github.com/EagleoutIce/satex-analyzer/blob/main/crates/tex/src/engine/builtins/verdict.rs#L96
