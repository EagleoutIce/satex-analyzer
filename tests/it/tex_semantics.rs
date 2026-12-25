//! One pinned case per TeX (tex.web) and e-TeX (etex.ch) primitive that no other test pins. A row runs a
//! primitive-only snippet on the bare machine and compares `\R` (set with `\edef`/`\xdef`, white space
//! ignored) with what `etex -ini` computes. The expectations are TeX's own values, checked by
//! `target/scratch/pin/verify.sh`. Unobservable primitives (tracing, `\show...`, math spacing) are pinned
//! by their parameter value or by the group structure they leave.

use crate::support::{analyze_plain, assert_r};
use satex::analysis::machine::Machine;
use satex::plugins::Kernel;
use satex::project::config::{
    Config,
    Engine::{self, LuaTeX, PdfTeX, XeTeX},
};

/// One test per row: `name: snippet => expected \R;`.
macro_rules! pin {
    ($($(#[$m:meta])* $name:ident: $src:literal => $exp:literal;)*) => {
        $($(#[$m])* #[test] fn $name() { assert_r($src, $exp) })*
    };
}

// Part 17: the table of equivalents, integer parameters (tex.web § 236).
pin! {
    /// `\adjdemerits` (tex.web § 236): an integer parameter.
    p_adjdemerits: r#"\adjdemerits=11 \edef\R{\the\adjdemerits}"# => "11";
    /// `\binoppenalty` (tex.web § 236): an integer parameter.
    p_binoppenalty: r#"\binoppenalty=12 \edef\R{\the\binoppenalty}"# => "12";
    /// `\brokenpenalty` (tex.web § 236): an integer parameter.
    p_brokenpenalty: r#"\brokenpenalty=13 \edef\R{\the\brokenpenalty}"# => "13";
    /// `\clubpenalty` (tex.web § 236): an integer parameter.
    p_clubpenalty: r#"\clubpenalty=14 \edef\R{\the\clubpenalty}"# => "14";
    /// `\defaulthyphenchar` (tex.web § 236): an integer parameter.
    p_defaulthyphenchar: r#"\defaulthyphenchar=45 \edef\R{\the\defaulthyphenchar}"# => "45";
    /// `\delimiterfactor` (tex.web § 236): an integer parameter.
    p_delimiterfactor: r#"\delimiterfactor=901 \edef\R{\the\delimiterfactor}"# => "901";
    /// `\displaywidowpenalty` (tex.web § 236): an integer parameter.
    p_displaywidowpenalty: r#"\displaywidowpenalty=15 \edef\R{\the\displaywidowpenalty}"# => "15";
    /// `\doublehyphendemerits` (tex.web § 236): an integer parameter.
    p_doublehyphendemerits: r#"\doublehyphendemerits=16 \edef\R{\the\doublehyphendemerits}"# => "16";
    /// `\errorcontextlines` (tex.web § 236): an integer parameter.
    p_errorcontextlines: r#"\errorcontextlines=2 \edef\R{\the\errorcontextlines}"# => "2";
    /// `\exhyphenpenalty` (tex.web § 236): an integer parameter.
    p_exhyphenpenalty: r#"\exhyphenpenalty=17 \edef\R{\the\exhyphenpenalty}"# => "17";
    /// `\fam` (tex.web § 236): an integer parameter, assignable outside math.
    p_fam: r#"\fam=5 \edef\R{\the\fam}"# => "5";
    /// `\finalhyphendemerits` (tex.web § 236): an integer parameter.
    p_finalhyphendemerits: r#"\finalhyphendemerits=18 \edef\R{\the\finalhyphendemerits}"# => "18";
    /// `\floatingpenalty` (tex.web § 236): an integer parameter.
    p_floatingpenalty: r#"\floatingpenalty=19 \edef\R{\the\floatingpenalty}"# => "19";
    /// `\hangafter` (tex.web § 236): an integer parameter, negative values allowed.
    p_hangafter: r#"\hangafter=-3 \edef\R{\the\hangafter}"# => "-3";
    /// `\hbadness` (tex.web § 236): an integer parameter.
    p_hbadness: r#"\hbadness=20 \edef\R{\the\hbadness}"# => "20";
    /// `\holdinginserts` (tex.web § 236): an integer parameter.
    p_holdinginserts: r#"\holdinginserts=1 \edef\R{\the\holdinginserts}"# => "1";
    /// `\interlinepenalty` (tex.web § 236): an integer parameter.
    p_interlinepenalty: r#"\interlinepenalty=21 \edef\R{\the\interlinepenalty}"# => "21";
    /// `\language` (tex.web § 236): an integer parameter.
    p_language: r#"\language=3 \edef\R{\the\language}"# => "3";
    /// `\lefthyphenmin` (tex.web § 236): an integer parameter.
    p_lefthyphenmin: r#"\lefthyphenmin=2 \edef\R{\the\lefthyphenmin}"# => "2";
    /// `\linepenalty` (tex.web § 236): an integer parameter.
    p_linepenalty: r#"\linepenalty=22 \edef\R{\the\linepenalty}"# => "22";
    /// `\looseness` (tex.web § 236): an integer parameter.
    p_looseness: r#"\looseness=-1 \edef\R{\the\looseness}"# => "-1";
    /// `\maxdeadcycles` (tex.web § 236): an integer parameter.
    p_maxdeadcycles: r#"\maxdeadcycles=23 \edef\R{\the\maxdeadcycles}"# => "23";
    /// `\month` (tex.web § 236): an integer parameter, assignable.
    p_month: r#"\month=7 \edef\R{\the\month}"# => "7";
    /// `\pausing` (tex.web § 236): an integer parameter.
    p_pausing: r#"\pausing=1 \edef\R{\the\pausing}"# => "1";
    /// `\postdisplaypenalty` (tex.web § 236): an integer parameter.
    p_postdisplaypenalty: r#"\postdisplaypenalty=24 \edef\R{\the\postdisplaypenalty}"# => "24";
    /// `\predisplaypenalty` (tex.web § 236): an integer parameter.
    p_predisplaypenalty: r#"\predisplaypenalty=25 \edef\R{\the\predisplaypenalty}"# => "25";
    /// `\relpenalty` (tex.web § 236): an integer parameter.
    p_relpenalty: r#"\relpenalty=26 \edef\R{\the\relpenalty}"# => "26";
    /// `\righthyphenmin` (tex.web § 236): an integer parameter.
    p_righthyphenmin: r#"\righthyphenmin=3 \edef\R{\the\righthyphenmin}"# => "3";
    /// `\showboxbreadth` (tex.web § 236): an integer parameter.
    p_showboxbreadth: r#"\showboxbreadth=27 \edef\R{\the\showboxbreadth}"# => "27";
    /// `\showboxdepth` (tex.web § 236): an integer parameter.
    p_showboxdepth: r#"\showboxdepth=28 \edef\R{\the\showboxdepth}"# => "28";
    /// `\tracinglostchars` (tex.web § 236): an integer parameter.
    p_tracinglostchars: r#"\tracinglostchars=1 \edef\R{\the\tracinglostchars}"# => "1";
    /// `\tracingoutput` (tex.web § 236): an integer parameter.
    p_tracingoutput: r#"\tracingoutput=1 \edef\R{\the\tracingoutput}"# => "1";
    /// `\tracingpages` (tex.web § 236): an integer parameter.
    p_tracingpages: r#"\tracingpages=1 \edef\R{\the\tracingpages}"# => "1";
    /// `\tracingparagraphs` (tex.web § 236): an integer parameter.
    p_tracingparagraphs: r#"\tracingparagraphs=1 \edef\R{\the\tracingparagraphs}"# => "1";
    /// `\tracingrestores` (tex.web § 236): an integer parameter.
    p_tracingrestores: r#"\tracingrestores=1 \edef\R{\the\tracingrestores}"# => "1";
    /// `\tracingstats` (tex.web § 236): an integer parameter.
    p_tracingstats: r#"\tracingstats=1 \edef\R{\the\tracingstats}"# => "1";
    /// `\uchyph` (tex.web § 236): an integer parameter.
    p_uchyph: r#"\uchyph=1 \edef\R{\the\uchyph}"# => "1";
    /// `\vbadness` (tex.web § 236): an integer parameter.
    p_vbadness: r#"\vbadness=29 \edef\R{\the\vbadness}"# => "29";
    /// `\widowpenalty` (tex.web § 236): an integer parameter.
    p_widowpenalty: r#"\widowpenalty=30 \edef\R{\the\widowpenalty}"# => "30";
    /// `\year` (tex.web § 236): an integer parameter, assignable.
    p_year: r#"\year=1999 \edef\R{\the\year}"# => "1999";
    /// `\hyphenpenalty` (tex.web § 236): an integer parameter.
    p_hyphenpenalty: r#"\hyphenpenalty=31 \edef\R{\the\hyphenpenalty}"# => "31";
    /// `\deadcycles` (tex.web § 421): a special integer, assignable.
    p_deadcycles: r#"\deadcycles=2 \edef\R{\the\deadcycles}"# => "2";
    /// `\insertpenalties` (tex.web § 421): a special integer, assignable.
    p_insertpenalties: r#"\insertpenalties=4 \edef\R{\the\insertpenalties}"# => "4";
    /// `\badness` (tex.web § 424): the badness of the last box, here a hbox of stretch ratio 1/2.
    p_badness: r#"\hbadness=10000 \setbox0\hbox to 10pt{\hskip 0pt plus 20pt}\edef\R{\the\badness}"# => "12";
}

// Part 17: dimension and glue parameters (tex.web § 247, § 224).
pin! {
    /// `\delimitershortfall` (tex.web § 247): a dimension parameter.
    p_delimitershortfall: r#"\delimitershortfall=1pt \edef\R{\the\delimitershortfall}"# => "1.0pt";
    /// `\displayindent` (tex.web § 247): a dimension parameter.
    p_displayindent: r#"\displayindent=2pt \edef\R{\the\displayindent}"# => "2.0pt";
    /// `\displaywidth` (tex.web § 247): a dimension parameter.
    p_displaywidth: r#"\displaywidth=3pt \edef\R{\the\displaywidth}"# => "3.0pt";
    /// `\emergencystretch` (tex.web § 247): a dimension parameter.
    p_emergencystretch: r#"\emergencystretch=4pt \edef\R{\the\emergencystretch}"# => "4.0pt";
    /// `\hangindent` (tex.web § 247): a dimension parameter.
    p_hangindent: r#"\hangindent=5pt \edef\R{\the\hangindent}"# => "5.0pt";
    /// `\hfuzz` (tex.web § 247): a dimension parameter.
    p_hfuzz: r#"\hfuzz=6pt \edef\R{\the\hfuzz}"# => "6.0pt";
    /// `\hoffset` (tex.web § 247): a dimension parameter.
    p_hoffset: r#"\hoffset=7pt \edef\R{\the\hoffset}"# => "7.0pt";
    /// `\lineskiplimit` (tex.web § 247): a dimension parameter.
    p_lineskiplimit: r#"\lineskiplimit=8pt \edef\R{\the\lineskiplimit}"# => "8.0pt";
    /// `\maxdepth` (tex.web § 247): a dimension parameter.
    p_maxdepth: r#"\maxdepth=9pt \edef\R{\the\maxdepth}"# => "9.0pt";
    /// `\nulldelimiterspace` (tex.web § 247): a dimension parameter.
    p_nulldelimiterspace: r#"\nulldelimiterspace=10pt \edef\R{\the\nulldelimiterspace}"# => "10.0pt";
    /// `\overfullrule` (tex.web § 247): a dimension parameter.
    p_overfullrule: r#"\overfullrule=11pt \edef\R{\the\overfullrule}"# => "11.0pt";
    /// `\predisplaysize` (tex.web § 247): a dimension parameter.
    p_predisplaysize: r#"\predisplaysize=12pt \edef\R{\the\predisplaysize}"# => "12.0pt";
    /// `\splitmaxdepth` (tex.web § 247): a dimension parameter.
    p_splitmaxdepth: r#"\splitmaxdepth=13pt \edef\R{\the\splitmaxdepth}"# => "13.0pt";
    /// `\vfuzz` (tex.web § 247): a dimension parameter.
    p_vfuzz: r#"\vfuzz=14pt \edef\R{\the\vfuzz}"# => "14.0pt";
    /// `\voffset` (tex.web § 247): a dimension parameter.
    p_voffset: r#"\voffset=15pt \edef\R{\the\voffset}"# => "15.0pt";
    /// `\vsize` (tex.web § 247): a dimension parameter.
    p_vsize: r#"\vsize=16pt \edef\R{\the\vsize}"# => "16.0pt";
    /// `\parindent` (tex.web § 247): a dimension parameter.
    p_parindent: r#"\parindent=17pt \edef\R{\the\parindent}"# => "17.0pt";
    /// `\mathsurround` (tex.web § 247): a dimension parameter.
    p_mathsurround: r#"\mathsurround=18pt \edef\R{\the\mathsurround}"# => "18.0pt";
    /// `\pagedepth` (tex.web § 982): a page dimension, assignable.
    p_pagedepth: r#"\vsize=100pt \hrule height 1pt \penalty0 \pagedepth=1pt \edef\R{\the\pagedepth}"# => "1.0pt";
    /// `\pageshrink` (tex.web § 982): a page dimension, assignable.
    p_pageshrink: r#"\vsize=100pt \hrule height 1pt \penalty0 \pageshrink=2pt \edef\R{\the\pageshrink}"# => "2.0pt";
    /// `\pagestretch` (tex.web § 982): a page dimension, assignable.
    p_pagestretch: r#"\vsize=100pt \hrule height 1pt \penalty0 \pagestretch=3pt \edef\R{\the\pagestretch}"# => "3.0pt";
    /// `\pagefilstretch` (tex.web § 982): a page dimension, assignable.
    p_pagefilstretch: r#"\vsize=100pt \hrule height 1pt \penalty0 \pagefilstretch=4pt \edef\R{\the\pagefilstretch}"# => "4.0pt";
    /// `\pagefillstretch` (tex.web § 982): a page dimension, assignable.
    p_pagefillstretch: r#"\vsize=100pt \hrule height 1pt \penalty0 \pagefillstretch=5pt \edef\R{\the\pagefillstretch}"# => "5.0pt";
    /// `\pagefilllstretch` (tex.web § 982): a page dimension, assignable.
    p_pagefilllstretch: r#"\vsize=100pt \hrule height 1pt \penalty0 \pagefilllstretch=6pt \edef\R{\the\pagefilllstretch}"# => "6.0pt";
    /// `\pagetotal` (tex.web § 982): a page dimension, assignable.
    p_pagetotal: r#"\vsize=100pt \hrule height 1pt \penalty0 \pagetotal=7pt \edef\R{\the\pagetotal}"# => "7.0pt";
    /// `\prevdepth` (tex.web § 418): inside a vbox it is assignable.
    p_prevdepth: r#"\setbox0\vbox{\prevdepth=3pt \xdef\R{\the\prevdepth}}"# => "3.0pt";
    /// `\abovedisplayshortskip` (tex.web § 224): a glue parameter.
    p_abovedisplayshortskip: r#"\abovedisplayshortskip=1pt plus 2pt minus 3pt \edef\R{\the\abovedisplayshortskip}"# => "1.0ptplus2.0ptminus3.0pt";
    /// `\abovedisplayskip` (tex.web § 224): a glue parameter.
    p_abovedisplayskip: r#"\abovedisplayskip=2pt plus 3pt minus 4pt \edef\R{\the\abovedisplayskip}"# => "2.0ptplus3.0ptminus4.0pt";
    /// `\baselineskip` (tex.web § 224): a glue parameter.
    p_baselineskip: r#"\baselineskip=12pt plus 1fil \edef\R{\the\baselineskip}"# => "12.0ptplus1.0fil";
    /// `\belowdisplayshortskip` (tex.web § 224): a glue parameter.
    p_belowdisplayshortskip: r#"\belowdisplayshortskip=3pt plus 4pt \edef\R{\the\belowdisplayshortskip}"# => "3.0ptplus4.0pt";
    /// `\belowdisplayskip` (tex.web § 224): a glue parameter.
    p_belowdisplayskip: r#"\belowdisplayskip=4pt minus 5pt \edef\R{\the\belowdisplayskip}"# => "4.0ptminus5.0pt";
    /// `\lineskip` (tex.web § 224): a glue parameter.
    p_lineskip: r#"\lineskip=1pt plus 1fill \edef\R{\the\lineskip}"# => "1.0ptplus1.0fill";
    /// `\spaceskip` (tex.web § 224): a glue parameter.
    p_spaceskip: r#"\spaceskip=5pt plus 6pt \edef\R{\the\spaceskip}"# => "5.0ptplus6.0pt";
    /// `\splittopskip` (tex.web § 224): a glue parameter.
    p_splittopskip: r#"\splittopskip=6pt minus 1fil \edef\R{\the\splittopskip}"# => "6.0ptminus1.0fil";
    /// `\topskip` (tex.web § 224): a glue parameter.
    p_topskip: r#"\topskip=7pt plus 8pt \edef\R{\the\topskip}"# => "7.0ptplus8.0pt";
    /// `\xspaceskip` (tex.web § 224): a glue parameter.
    p_xspaceskip: r#"\xspaceskip=8pt plus 1filll \edef\R{\the\xspaceskip}"# => "8.0ptplus1.0filll";
    /// `\medmuskip` (tex.web § 224): a muglue parameter.
    p_medmuskip: r#"\medmuskip=4mu plus 2mu minus 4mu \edef\R{\the\medmuskip}"# => "4.0muplus2.0muminus4.0mu";
    /// `\thickmuskip` (tex.web § 224): a muglue parameter.
    p_thickmuskip: r#"\thickmuskip=5mu plus 5mu \edef\R{\the\thickmuskip}"# => "5.0muplus5.0mu";
}

// Part 17: token list parameters (tex.web § 230) and the register shorthands (§ 1224).
pin! {
    /// `\errhelp` (tex.web § 230): a token list parameter.
    p_errhelp: r#"\errhelp={help me}\edef\R{\the\errhelp}"# => "helpme";
    /// `\everycr` (tex.web § 230): a token list parameter.
    p_everycr: r#"\everycr={\relax}\edef\R{\the\everycr}"# => r"\relax";
    /// `\everyjob` (tex.web § 230): a token list parameter.
    p_everyjob: r#"\everyjob={\relax}\edef\R{\the\everyjob}"# => r"\relax";
    /// `\everydisplay` (tex.web § 230): a token list parameter.
    p_everydisplay: r#"\everydisplay={\relax}\edef\R{\the\everydisplay}"# => r"\relax";
    /// `\everymath` (tex.web § 230): a token list parameter.
    p_everymath: r#"\everymath={\relax}\edef\R{\the\everymath}"# => r"\relax";
    /// `\everyvbox` (tex.web § 230): a token list parameter.
    p_everyvbox: r#"\everyvbox={\relax}\edef\R{\the\everyvbox}"# => r"\relax";
    /// `\dimendef` (tex.web § 1224): binds a name to a dimen register.
    p_dimendef: r#"\dimendef\d=7 \d=2pt \edef\R{\the\dimen7}"# => "2.0pt";
    /// `\skipdef` (tex.web § 1224): binds a name to a skip register.
    p_skipdef: r#"\skipdef\s=8 \s=2pt plus 1pt \edef\R{\the\skip8}"# => "2.0ptplus1.0pt";
    /// `\muskipdef` (tex.web § 1224): binds a name to a muskip register.
    p_muskipdef: r#"\muskipdef\m=9 \m=3mu minus 1mu \edef\R{\the\muskip9}"# => "3.0muminus1.0mu";
    /// `\jobname` (tex.web § 472): the name of the main file, expandable.
    p_jobname: r#"\edef\R{\jobname}"# => "texput";
}

// Part 22-24: interaction, dumping and `\show...` (tex.web § 1265, § 1335, § 1293).
pin! {
    /// `\scrollmode` (tex.web § 1265): sets the interaction mode to 2.
    p_scrollmode: r#"\scrollmode \edef\R{\the\interactionmode}"# => "2";
    /// `\showlists` (tex.web § 1293): writes to the log and changes no state.
    p_showlists: r#"\def\R{a}\showlists \edef\R{\R b}"# => "ab";
    /// `\dump` (tex.web § 1335): ends the run at the outer level.
    p_dump: r#"\def\R{a}\dump \def\R{b}"# => "a";
}

// Part 24: glue, leaders, boxes (tex.web § 1057-1082, § 1110, § 977).
pin! {
    /// `\hfil` (tex.web § 1058): appends glue with one `fil` of stretch.
    p_hfil: r#"\setbox0\hbox{\hfil\xdef\R{\the\lastskip}}"# => "0.0ptplus1.0fil";
    /// `\hfill` (tex.web § 1058): appends glue with one `fill` of stretch.
    p_hfill: r#"\setbox0\hbox{\hfill\xdef\R{\the\lastskip}}"# => "0.0ptplus1.0fill";
    /// `\hfilneg` (tex.web § 1058): appends glue with minus one `fil` of stretch.
    p_hfilneg: r#"\setbox0\hbox{\hfilneg\xdef\R{\the\lastskip}}"# => "0.0ptplus-1.0fil";
    /// `\hss` (tex.web § 1058): appends glue stretching and shrinking by one `fil`.
    p_hss: r#"\setbox0\hbox{\hss\xdef\R{\the\lastskip}}"# => "0.0ptplus1.0filminus1.0fil";
    /// `\vfil` (tex.web § 1058): appends vertical glue with one `fil` of stretch.
    p_vfil: r#"\setbox0\vbox{\vfil\xdef\R{\the\lastskip}}"# => "0.0ptplus1.0fil";
    /// `\vfill` (tex.web § 1058): appends vertical glue with one `fill` of stretch.
    p_vfill: r#"\setbox0\vbox{\vfill\xdef\R{\the\lastskip}}"# => "0.0ptplus1.0fill";
    /// `\vfilneg` (tex.web § 1058): appends vertical glue with minus one `fil` of stretch.
    p_vfilneg: r#"\setbox0\vbox{\vfilneg\xdef\R{\the\lastskip}}"# => "0.0ptplus-1.0fil";
    /// `\vss` (tex.web § 1058): appends vertical glue stretching and shrinking by one `fil`.
    p_vss: r#"\setbox0\vbox{\vss\xdef\R{\the\lastskip}}"# => "0.0ptplus1.0filminus1.0fil";
    /// On the main vertical list, a command that appends nothing keeps the tail (`\setbox`,
    /// tex.web § 1241; `\immediate\write`, § 1375); a `\write` appends a whatsit (§ 1350).
    p_lastkern_after_setbox: r#"\kern3pt\setbox0\hbox{}\edef\R{\the\lastkern}"# => "3.0pt";
    p_lastkern_after_immediate_write: r#"\kern3pt\immediate\write-1{x}\edef\R{\the\lastkern}"# => "3.0pt";
    p_lastkern_after_write: r#"\kern3pt\write-1{x}\edef\R{\the\lastkern}"# => "0.0pt";
    /// `\cleaders` (tex.web § 1078): leader glue keeps its natural skip.
    p_cleaders: r#"\setbox0\hbox{\cleaders\hrule\hskip 5pt plus 1fil\xdef\R{\the\lastskip}}"# => "5.0ptplus1.0fil";
    /// `\xleaders` (tex.web § 1078): leader glue keeps its natural skip.
    p_xleaders: r#"\setbox0\hbox{\xleaders\hrule\hskip 6pt minus 1fill\xdef\R{\the\lastskip}}"# => "6.0ptminus1.0fill";
    /// `\mskip` (tex.web § 1057): math glue in mu units.
    p_mskip: r#"\catcode`\$=3 $\mskip 3mu plus 1mu\xdef\R{\the\lastskip}$"# => "3.0muplus1.0mu";
    /// `\mkern` (tex.web § 1057): math kern in mu units.
    p_mkern: r#"\catcode`\$=3 $\mkern 3mu\xdef\R{\the\lastkern}$"# => "3.0pt";
    /// `\nonscript` (tex.web § 1171): appends conditional math glue.
    p_nonscript: r#"\catcode`\$=3 ${}\nonscript\xdef\R{\the\lastnodetype}$"# => "11";
    /// `\unvbox` (tex.web § 1110): unpacks a vbox and voids the register.
    p_unvbox: r#"\setbox1\vbox{\hrule height 3pt}\setbox2\vbox{\unvbox1 \xdef\R{\the\lastnodetype,\the\ht1}}"# => "3,0.0pt";
    /// `\unvcopy` (tex.web § 1110): unpacks a copy and keeps the register.
    p_unvcopy: r#"\setbox1\vbox{\hrule height 3pt}\setbox2\vbox{\unvcopy1 }\edef\R{\the\ht1,\the\ht2}"# => "3.0pt,3.0pt";
    /// `\vsplit` (tex.web § 977): splits a vbox at the best break below the height.
    p_vsplit: r#"\setbox1\vbox{\hrule height 4pt \penalty0 \hrule height 4pt}\setbox2\vsplit1 to 4pt \edef\R{\the\ht2,\the\ht1}"# => "4.0pt,4.0pt";
    /// `\splitfirstmark` (tex.web § 979): first mark of the box `\vsplit` cut off.
    p_splitfirstmark: r#"\setbox1\vbox{\mark{a}\hrule height 4pt\penalty0\mark{b}\hrule height 4pt}\setbox2\vsplit1 to 4pt \edef\R{\splitfirstmark}"# => "a";
    /// `\splitbotmark` (tex.web § 979): last mark of the box `\vsplit` cut off.
    p_splitbotmark: r#"\setbox1\vbox{\mark{a}\hrule height 4pt\mark{c}\penalty0\mark{b}\hrule height 4pt}\setbox2\vsplit1 to 4pt \edef\R{\splitbotmark}"# => "c";
    /// `\vsplit` (tex.web §§ 968-977): interline glue (§ 679) and `\splittopskip`.
    p_vsplit_baselines: r#"\baselineskip=12pt \setbox8\hbox{\vrule height 3pt depth 1pt}\setbox9\hbox{\vrule height 3pt depth 2pt}\setbox1\vbox{\copy8 \copy8 \penalty0 \copy9 }\splittopskip=10pt \setbox2\vsplit1 to 20pt \edef\R{\the\ht2,\the\dp2,\the\ht1,\the\dp1,\the\badness}"# => "20.0pt,0.0pt,10.0pt,2.0pt,10000";
    /// `\vsplit` (tex.web §§ 974-975): the cheapest break, and the split box's badness.
    p_vsplit_cost: r#"\setbox1\vbox{\hrule height 3pt\vskip 2pt plus 4pt\hrule height 3pt\vskip 2pt\hrule height 3pt\penalty-50\hrule height 9pt}\setbox2\vsplit1 to 12pt \edef\R{\the\ht2,\the\ht1,\the\badness}"# => "12.0pt,12.0pt,100";
    /// `\topmark` (tex.web §§ 1012-1014): marks carry over pages without marks.
    p_marks_carry: r#"\vsize=20pt \output={\xdef\R{\R[\topmark|\firstmark|\botmark]}\setbox0\box255 \deadcycles=0 }\def\R{}\mark{a}\hrule height 5pt\penalty-10000 \hrule height 5pt\penalty-10000 \mark{b}\penalty-10000 \hrule height 5pt\penalty-10000 "# => "[|a|a][a|a|a][a|b|b]";
    /// `\insert` (tex.web § 1099): its material is in an insert group (11).
    p_insert: r#"\setbox0\vbox{\insert100{\xdef\R{\the\currentgrouptype}}}"# => "11";
    /// `\vadjust` (tex.web § 1097): its material is in an insert group (11).
    p_vadjust: r#"\setbox0\hbox{\vadjust{\xdef\R{\the\currentgrouptype}}}"# => "11";
    /// `\setlanguage` (tex.web § 1376): appends a whatsit in unrestricted horizontal mode.
    p_setlanguage: r#"\setbox0\vbox{\noindent\setlanguage5 \xdef\R{\the\lastnodetype,\the\language}}"# => "9,0";
    /// `\ ` (tex.web § 1041): control space appends the interword glue.
    p_ctrl_space: r#"\setbox0\hbox{\spaceskip=3pt \ \ }\edef\R{\the\wd0}"# => "6.0pt";
    /// `\/` (tex.web § 1113): italic correction after no character adds no node.
    p_ctrl_slash: r#"\setbox0\hbox{\/\xdef\R{\the\lastnodetype}}"# => "-1";
    /// `\-` (tex.web § 1117): appends an empty discretionary.
    p_ctrl_hyphen: r#"\setbox0\hbox{\-\xdef\R{\the\lastnodetype}}"# => "8";
}

// Part 37: alignment (tex.web § 768-812).
pin! {
    /// `\vadjust` in a cell (tex.web §§ 796, 1099): the cell keeps its template, so the `v` part still closes the `u` part's group.
    /// Lost, the group stayed open to the end and LaTeX's `\vspace` at a row start (a `\vadjust` there) broke every row after it.
    p_vadjust_cell_template: r#"\setbox0\vbox{\halign{\begingroup#\endgroup\cr\vadjust{}a\cr}\xdef\R{\the\currentgrouptype}}"# => "4";
    /// `\crcr` (tex.web § 785): ignored right after a `\cr`, otherwise ends the row.
    p_crcr: r#"\count1=0 \halign{\global\advance\count1 1 #\cr a\crcr\crcr b\crcr}\edef\R{\the\count1}"# => "2";
    /// `\span` (tex.web § 789): merges two columns, so the second template is used inside the first cell.
    p_span: r#"\catcode`\&=4 \count1=0 \halign{\global\advance\count1 1 #&\global\advance\count1 10 #\cr a\span b\cr}\edef\R{\the\count1}"# => "11";
    /// `\span` (tex.web § 791): puts nothing on the cell's list, so an `\unskip` after it leaves the width known.
    p_span_unskip: r#"\catcode`\&=4 \setbox0\vbox{\halign{#&#\cr\omit\span\omit\unskip\kern50pt\cr\omit\kern5pt&\omit\kern6pt\cr}\setbox1\lastbox\xdef\R{\the\wd1}}"# => "50.0pt";
    /// `\omit` (tex.web § 789): the cell skips its template.
    p_omit: r#"\count1=0 \halign{\global\advance\count1 1 #\cr\omit a\cr b\cr}\edef\R{\the\count1}"# => "1";
    /// `\everycr` (tex.web § 785): inserted after the preamble and after every `\cr`.
    p_everycr_effect: r#"\count1=0 \everycr={\noalign{\global\advance\count1 1 }}\halign{#\cr a\cr b\cr}\edef\R{\the\count1}"# => "3";
    /// The `u` part (tex.web § 791) reads with `align_state` 1000000: a `\cr` its expansion reads ends no cell,
    /// also after a LaTeX-style `u` part's `{`. Pins siunitx 3.2 (TeX Live 2022), whose cell code lets a `\cr`
    /// end the cell, so its `v` part runs in its place.
    p_cr_in_u_part: r#"\def\setup{\global\let\x\cr}\count1=0 \halign{{\setup\global\advance\count1 1 #}\cr a\cr b\cr}\edef\R{\the\count1\ifx\x\cr=\fi}"# => "2=";
}

// Part 48: math (tex.web § 1136-1206).
pin! {
    /// `\eqno` (tex.web § 1140): the equation number is set in a math shift group (15).
    p_eqno: r#"\catcode`\$=3 \hsize=100pt \parindent=0pt $$\eqno\xdef\R{\the\currentgrouptype}$$"# => "15";
    /// `\leqno` (tex.web § 1140): the equation number is set in a math shift group (15).
    p_leqno: r#"\catcode`\$=3 \hsize=100pt \parindent=0pt $$\leqno\xdef\R{\the\currentgrouptype}$$"# => "15";
    /// `\mathord` (tex.web § 1151): its argument is a math group (9).
    p_mathord: r#"\catcode`\$=3 $\mathord{\xdef\R{\the\currentgrouptype}}$"# => "9";
    /// `\mathop` (tex.web § 1151): its argument is a math group (9).
    p_mathop: r#"\catcode`\$=3 $\mathop{\xdef\R{\the\currentgrouptype}}$"# => "9";
    /// `\mathbin` (tex.web § 1151): its argument is a math group (9).
    p_mathbin: r#"\catcode`\$=3 $\mathbin{\xdef\R{\the\currentgrouptype}}$"# => "9";
    /// `\mathrel` (tex.web § 1151): its argument is a math group (9).
    p_mathrel: r#"\catcode`\$=3 $\mathrel{\xdef\R{\the\currentgrouptype}}$"# => "9";
    /// `\mathopen` (tex.web § 1151): its argument is a math group (9).
    p_mathopen: r#"\catcode`\$=3 $\mathopen{\xdef\R{\the\currentgrouptype}}$"# => "9";
    /// `\mathclose` (tex.web § 1151): its argument is a math group (9).
    p_mathclose: r#"\catcode`\$=3 $\mathclose{\xdef\R{\the\currentgrouptype}}$"# => "9";
    /// `\mathpunct` (tex.web § 1151): its argument is a math group (9).
    p_mathpunct: r#"\catcode`\$=3 $\mathpunct{\xdef\R{\the\currentgrouptype}}$"# => "9";
    /// `\mathinner` (tex.web § 1151): its argument is a math group (9).
    p_mathinner: r#"\catcode`\$=3 $\mathinner{\xdef\R{\the\currentgrouptype}}$"# => "9";
    /// `\underline` (tex.web § 1151): its argument is a math group (9).
    p_underline: r#"\catcode`\$=3 $\underline{\xdef\R{\the\currentgrouptype}}$"# => "9";
    /// `\overline` (tex.web § 1151): its argument is a math group (9).
    p_overline: r#"\catcode`\$=3 $\overline{\xdef\R{\the\currentgrouptype}}$"# => "9";
    /// `\radical` (tex.web § 1163): its radicand is a math group (9).
    p_radical: r#"\catcode`\$=3 $\radical"161 {\xdef\R{\the\currentgrouptype}}$"# => "9";
    /// `\mathaccent` (tex.web § 1165): its nucleus is a math group (9).
    p_mathaccent: r#"\catcode`\$=3 $\mathaccent"7016 {\xdef\R{\the\currentgrouptype}}$"# => "9";
    /// `\mathchoice` (tex.web § 1172): each of the four branches is a math choice group (13).
    p_mathchoice: r#"\catcode`\$=3 $\mathchoice{}{}{}{\xdef\R{\the\currentgrouptype}}$"# => "13";
    /// `\left` (tex.web § 1191): the delimited material is a math left group (16).
    p_left: r#"\catcode`\$=3 $\left(\xdef\R{\the\currentgrouptype}\right)$"# => "16";
    /// `\right` (tex.web § 1191): closes a math left group, back to math shift (15).
    p_right: r#"\catcode`\$=3 $\left(\right)\xdef\R{\the\currentgrouptype}$"# => "15";
    /// `\delimiter` (tex.web § 1160): a delimiter in math mode starts no group.
    p_delimiter: r#"\catcode`\$=3 $\delimiter"4162362 \xdef\R{\the\currentgrouptype}$"# => "15";
    /// `\atop` (tex.web § 1178): ends the numerator inside the braces, leaving a fraction as last node.
    p_atop: r#"\catcode`\$=3 ${a\atop b}\xdef\R{\the\lastnodetype}$"# => "15";
    /// `\atopwithdelims` (tex.web § 1178): fraction without rule and with delimiters.
    p_atopwithdelims: r#"\catcode`\$=3 ${a\atopwithdelims() b}\xdef\R{\the\lastnodetype}$"# => "15";
    /// `\abovewithdelims` (tex.web § 1178): fraction with explicit rule thickness and delimiters.
    p_abovewithdelims: r#"\catcode`\$=3 ${a\abovewithdelims() 1pt b}\xdef\R{\the\lastnodetype}$"# => "15";
    /// `\overwithdelims` (tex.web § 1178): fraction with default rule thickness and delimiters.
    p_overwithdelims: r#"\catcode`\$=3 ${a\overwithdelims() b}\xdef\R{\the\lastnodetype}$"# => "15";
    /// `\limits` (tex.web § 1159): only changes how the preceding operator sets its scripts.
    p_limits: r#"\catcode`\$=3 $\mathop{a}\limits\xdef\R{\the\currentgrouptype}$"# => "15";
    /// `\nolimits` (tex.web § 1159): only changes how the preceding operator sets its scripts.
    p_nolimits: r#"\catcode`\$=3 $\mathop{a}\nolimits\xdef\R{\the\currentgrouptype}$"# => "15";
    /// `\displaylimits` (tex.web § 1159): only changes how the preceding operator sets its scripts.
    p_displaylimits: r#"\catcode`\$=3 $\mathop{a}\displaylimits\xdef\R{\the\currentgrouptype}$"# => "15";
    /// `\displaystyle` (tex.web § 1169): a style change starts no group.
    p_displaystyle: r#"\catcode`\$=3 $\displaystyle\xdef\R{\the\currentgrouptype}$"# => "15";
    /// `\textstyle` (tex.web § 1169): a style change starts no group.
    p_textstyle: r#"\catcode`\$=3 $\textstyle\xdef\R{\the\currentgrouptype}$"# => "15";
    /// `\scriptstyle` (tex.web § 1169): a style change starts no group.
    p_scriptstyle: r#"\catcode`\$=3 $\scriptstyle\xdef\R{\the\currentgrouptype}$"# => "15";
    /// `\scriptscriptstyle` (tex.web § 1169): a style change starts no group.
    p_scriptscriptstyle: r#"\catcode`\$=3 $\scriptscriptstyle\xdef\R{\the\currentgrouptype}$"# => "15";
}

// e-TeX (etex.ch).
pin! {
    /// `\TeXXeTstate` (etex.ch): the TeX--XeT switch, an integer parameter.
    p_texxetstate: r#"\TeXXeTstate=1 \edef\R{\the\TeXXeTstate}"# => "1";
    /// `\beginL` (etex.ch): with TeX--XeT on, appends a math node (type 10).
    p_beginl: r#"\TeXXeTstate=1 \setbox0\hbox{\beginL\xdef\R{\the\lastnodetype}}"# => "10";
    /// `\beginR` (etex.ch): with TeX--XeT on, appends a math node (type 10).
    p_beginr: r#"\TeXXeTstate=1 \setbox0\hbox{\beginR\xdef\R{\the\lastnodetype}}"# => "10";
    /// `\endL` (etex.ch): with TeX--XeT on, closes `\beginL` with a math node (type 10).
    p_endl: r#"\TeXXeTstate=1 \setbox0\hbox{\beginL\endL\xdef\R{\the\lastnodetype}}"# => "10";
    /// `\endR` (etex.ch): with TeX--XeT on, closes `\beginR` with a math node (type 10).
    p_endr: r#"\TeXXeTstate=1 \setbox0\hbox{\beginR\endR\xdef\R{\the\lastnodetype}}"# => "10";
    /// `\tracinggroups` (etex.ch): an integer parameter.
    p_tracinggroups: r#"\tracinggroups=1 \edef\R{\the\tracinggroups}"# => "1";
    /// `\tracingifs` (etex.ch): an integer parameter.
    p_tracingifs: r#"\tracingifs=1 \edef\R{\the\tracingifs}"# => "1";
    /// `\tracingnesting` (etex.ch): an integer parameter.
    p_tracingnesting: r#"\tracingnesting=2 \edef\R{\the\tracingnesting}"# => "2";
    /// `\tracingscantokens` (etex.ch): an integer parameter.
    p_tracingscantokens: r#"\tracingscantokens=1 \edef\R{\the\tracingscantokens}"# => "1";
    /// `\predisplaydirection` (etex.ch): an integer parameter.
    p_predisplaydirection: r#"\predisplaydirection=-1 \edef\R{\the\predisplaydirection}"# => "-1";
    /// `\savinghyphcodes` (etex.ch): an integer parameter.
    p_savinghyphcodes: r#"\savinghyphcodes=1 \edef\R{\the\savinghyphcodes}"# => "1";
    /// `\lastlinefit` (etex.ch): an integer parameter.
    p_lastlinefit: r#"\lastlinefit=500 \edef\R{\the\lastlinefit}"# => "500";
    /// `\savingvdiscards` (etex.ch): an integer parameter.
    p_savingvdiscards: r#"\savingvdiscards=1 \edef\R{\the\savingvdiscards}"# => "1";
    /// `\clubpenalties` (etex.ch): index 0 is the count, indexes past the end repeat the last entry.
    p_clubpenalties: r#"\clubpenalties=3 100 200 300 \edef\R{\the\clubpenalties0,\the\clubpenalties2,\the\clubpenalties5}"# => "3,200,300";
    /// `\widowpenalties` (etex.ch): index 0 is the count, indexes past the end repeat the last entry.
    p_widowpenalties: r#"\widowpenalties=2 7 8 \edef\R{\the\widowpenalties0,\the\widowpenalties1,\the\widowpenalties9}"# => "2,7,8";
    /// `\displaywidowpenalties` (etex.ch): index 0 is the count, indexes past the end repeat the last entry.
    p_displaywidowpenalties: r#"\displaywidowpenalties=2 5 6 \edef\R{\the\displaywidowpenalties0,\the\displaywidowpenalties1,\the\displaywidowpenalties4}"# => "2,5,6";
    /// `\mutoglue` (etex.ch): converts a muglue to glue, same numbers in pt.
    p_mutoglue: r#"\edef\R{\the\mutoglue\muexpr 3mu plus 1fill\relax}"# => "3.0ptplus1.0fill";
    /// `\fontcharwd` (etex.ch): width of a character, 0pt when the font lacks it.
    p_fontcharwd: r#"\edef\R{\the\fontcharwd\nullfont 65 }"# => "0.0pt";
    /// `\fontcharht` (etex.ch): height of a character, 0pt when the font lacks it.
    p_fontcharht: r#"\edef\R{\the\fontcharht\nullfont 65 }"# => "0.0pt";
    /// `\fontchardp` (etex.ch): depth of a character, 0pt when the font lacks it.
    p_fontchardp: r#"\edef\R{\the\fontchardp\nullfont 65 }"# => "0.0pt";
    /// `\fontcharic` (etex.ch): italic correction of a character, 0pt when the font lacks it.
    p_fontcharic: r#"\edef\R{\the\fontcharic\nullfont 65 }"# => "0.0pt";
    /// `\marks` (etex.ch): `\marks3` is read back with `\splitfirstmarks3` after a split.
    p_marks: r#"\setbox1\vbox{\marks3{x}\hrule height 5pt}\setbox2\vsplit1 to 5pt \edef\R{\splitfirstmarks3}"# => "x";
    /// `\splitfirstmarks` (etex.ch): first mark of class 3 in the split-off box.
    p_splitfirstmarks: r#"\setbox1\vbox{\marks3{a}\hrule height 4pt\penalty0\marks3{b}\hrule height 4pt}\setbox2\vsplit1 to 4pt \edef\R{\splitfirstmarks3}"# => "a";
    /// `\splitbotmarks` (etex.ch): last mark of class 3 in the split-off box.
    p_splitbotmarks: r#"\setbox1\vbox{\marks3{a}\hrule height 4pt\marks3{c}\penalty0\marks3{b}\hrule height 4pt}\setbox2\vsplit1 to 4pt \edef\R{\splitbotmarks3}"# => "c";
    /// `\firstmarks` (etex.ch): first mark of class 3 on the page, read in the output routine.
    p_firstmarks: r#"\vsize=20pt \output={\xdef\R{\firstmarks3}\setbox0\box255 \deadcycles=0 }\marks3{a}\hrule height 5pt\marks3{b}\penalty-10000 "# => "a";
    /// `\botmarks` (etex.ch): last mark of class 3 on the page, read in the output routine.
    p_botmarks: r#"\vsize=20pt \output={\xdef\R{\botmarks3}\setbox0\box255 \deadcycles=0 }\marks3{a}\hrule height 5pt\marks3{b}\penalty-10000 "# => "b";
    /// `\topmarks` (etex.ch): the previous page's bottom mark of class 3.
    p_topmarks: r#"\vsize=20pt \output={\xdef\R{\topmarks3}\setbox0\box255 \deadcycles=0 }\marks3{a}\hrule height 5pt\penalty-10000 \marks3{b}\hrule height 5pt\penalty-10000 "# => "a";
    /// `\splitdiscards` (etex.ch): the glue discarded at a `\vsplit` break.
    p_splitdiscards: r#"\savingvdiscards=1 \setbox1\vbox{\hrule height 5pt\penalty0\vskip 3pt\hrule height 5pt}\setbox2\vsplit1 to 5pt \setbox3\vbox{\splitdiscards}\edef\R{\the\ht3}"# => "3.0pt";
    /// `\pagediscards` (etex.ch): the glue discarded at a page break, read in the output routine.
    p_pagediscards: r#"\vsize=20pt \savingvdiscards=1 \output={\setbox0\box255 \setbox3\vbox{\pagediscards}\xdef\R{\the\ht3}\deadcycles=0 }\hrule height 5pt\penalty-10000 \vskip 3pt\hrule height 5pt\penalty-10000 "# => "3.0pt";
    /// `\showtokens` (etex.ch): writes to the log and changes no state.
    p_showtokens: r#"\def\R{a}\showtokens{xy}\edef\R{\R b}"# => "ab";
    /// `\showgroups` (etex.ch): writes to the log and changes no state.
    p_showgroups: r#"\def\R{a}\begingroup\showgroups\endgroup\edef\R{\R b}"# => "ab";
    /// `\showifs` (etex.ch): writes to the log and changes no state.
    p_showifs: r#"\def\R{a}\iftrue\showifs\fi\edef\R{\R b}"# => "ab";
    /// `\muexpr` (etex.ch): evaluates a mu expression with glue arithmetic.
    p_muexpr: r#"\edef\R{\the\muexpr 2mu*3+1mu plus 1fil\relax}"# => "7.0muplus1.0fil";
    /// `\middle` (etex.ch): inside `\left...\right` it keeps the math left group (16).
    p_middle: r#"\catcode`\$=3 $\left(\middle|\xdef\R{\the\currentgrouptype}\right)$"# => "16";
    /// `\interactionmode` (etex.ch): assigning it selects the mode, 1 is `\nonstopmode`.
    p_interactionmode: r#"\interactionmode=1 \edef\R{\the\interactionmode}"# => "1";
    /// `\tracingassigns` (etex.ch): an integer parameter.
    p_tracingassigns: r#"\tracingassigns=1 \edef\R{\the\tracingassigns}"# => "1";
}

// More tex.web primitives whose only other mention is incidental.
pin! {
    /// `\outputpenalty` (tex.web § 1012): the penalty at the page break, read in the output routine.
    p_outputpenalty: r#"\vsize=20pt \output={\xdef\R{\the\outputpenalty}\setbox0\box255 \deadcycles=0 }\hrule height 5pt\penalty-10000 "# => "-10000";
    /// `\batchmode` (tex.web § 1265): sets the interaction mode to 0.
    p_batchmode: r#"\batchmode \edef\R{\the\interactionmode}"# => "0";
    /// `\errorstopmode` (tex.web § 1265): sets the interaction mode to 3.
    p_errorstopmode: r#"\errorstopmode \edef\R{\the\interactionmode}"# => "3";
    /// `\boxmaxdepth` (tex.web § 247): a dimension parameter.
    p_boxmaxdepth: r#"\boxmaxdepth=3pt \edef\R{\the\boxmaxdepth}"# => "3.0pt";
    /// `\defaultskewchar` (tex.web § 236): an integer parameter.
    p_defaultskewchar: r#"\defaultskewchar=7 \edef\R{\the\defaultskewchar}"# => "7";
    /// `\skewchar` (tex.web § 1253): a font integer, assignable per font.
    p_skewchar: r#"\skewchar\nullfont=5 \edef\R{\the\skewchar\nullfont}"# => "5";
    /// `\everyhbox` (tex.web § 230): a token list parameter.
    p_everyhbox: r#"\everyhbox={\relax}\edef\R{\the\everyhbox}"# => r"\relax";
    /// `\leftskip` (tex.web § 224): a glue parameter.
    p_leftskip: r#"\leftskip=1pt plus 2pt \edef\R{\the\leftskip}"# => "1.0ptplus2.0pt";
    /// `\rightskip` (tex.web § 224): a glue parameter.
    p_rightskip: r#"\rightskip=2pt minus 1pt \edef\R{\the\rightskip}"# => "2.0ptminus1.0pt";
    /// `\tabskip` (tex.web § 224): a glue parameter.
    p_tabskip: r#"\tabskip=3pt plus 1fil \edef\R{\the\tabskip}"# => "3.0ptplus1.0fil";
    /// `\thinmuskip` (tex.web § 224): a muglue parameter.
    p_thinmuskip: r#"\thinmuskip=3mu minus 1mu \edef\R{\the\thinmuskip}"# => "3.0muminus1.0mu";
    /// `\toksdef` (tex.web § 1224): binds a name to a token register.
    p_toksdef: r#"\toksdef\t=3 \t={ab}\edef\R{\the\toks3}"# => "ab";
    /// `\day` (tex.web § 236): an integer parameter, assignable.
    p_day: r#"\day=9 \edef\R{\the\day}"# => "9";
    /// `\tracingcommands` (tex.web § 236): an integer parameter.
    p_tracingcommands: r#"\tracingcommands=2 \edef\R{\the\tracingcommands}"# => "2";
    /// `\tracingmacros` (tex.web § 236): an integer parameter.
    p_tracingmacros: r#"\tracingmacros=2 \edef\R{\the\tracingmacros}"# => "2";
    /// `\tracingonline` (tex.web § 236): an integer parameter.
    p_tracingonline: r#"\tracingonline=1 \edef\R{\the\tracingonline}"# => "1";
    /// `\show` (tex.web § 1293): writes to the log and changes no state.
    p_show: r#"\def\R{a}\show\R \edef\R{\R b}"# => "ab";
    /// `\showbox` (tex.web § 1296): writes to the log and changes no state.
    p_showbox: r#"\def\R{a}\setbox0\hbox{}\showbox0 \edef\R{\R b}"# => "ab";
    /// `\hyphenation` (tex.web § 934): adds exceptions and changes no macro state.
    p_hyphenation: r#"\def\R{a}\hyphenation{ab-c}\edef\R{\R b}"# => "ab";
    /// `\patterns` (tex.web § 960): in INITEX it adds patterns and changes no macro state.
    p_patterns: r#"\def\R{a}\patterns{a1b}\edef\R{\R b}"# => "ab";
    /// `\scriptfont` (tex.web § 1230): a math font slot, assignable.
    p_scriptfont: r#"\scriptfont3=\nullfont \edef\R{\fontname\scriptfont3}"# => "nullfont";
    /// `\scriptscriptfont` (tex.web § 1230): a math font slot, assignable.
    p_scriptscriptfont: r#"\scriptscriptfont3=\nullfont \edef\R{\fontname\scriptscriptfont3}"# => "nullfont";
    /// `\leaders` (tex.web § 1078): leader glue keeps its natural skip.
    p_leaders: r#"\setbox0\hbox{\leaders\hrule\hskip 5pt\xdef\R{\the\lastskip}}"# => "5.0pt";
    /// `\noboundary` (tex.web § 1045): appends no node.
    p_noboundary: r#"\setbox0\hbox{\noboundary\xdef\R{\the\lastnodetype}}"# => "-1";
    /// `\raise` (tex.web § 1073): shifts a box up, so the enclosing box gets that height.
    p_raise: r#"\setbox0\hbox{\raise3pt\hbox{}}\edef\R{\the\ht0}"# => "3.0pt";
    /// `\lower` (tex.web § 1073): shifts a box down, so the enclosing box gets that depth.
    p_lower: r#"\setbox0\hbox{\lower3pt\hbox{}}\edef\R{\the\dp0}"# => "3.0pt";
    /// `\moveright` (tex.web § 1073): shifts a box right, widening the enclosing vbox.
    p_moveright: r#"\setbox0\vbox{\moveright5pt\hbox to 2pt{}}\edef\R{\the\wd0}"# => "7.0pt";
    /// `\moveleft` (tex.web § 1073): shifts a box left, narrowing the enclosing vbox.
    p_moveleft: r#"\setbox0\vbox{\moveleft5pt\hbox to 8pt{}}\edef\R{\the\wd0}"# => "3.0pt";
}

// Each expectation is the `R=[...]` line `pdftex -ini -etex` logs for the snippet after the prelude,
// with `\immediate\write16{R=[\meaning\R]}` appended.
pin! {
    /// A single `^` stays a superscript character: only a second identical one starts `^^` ([tex.web § 352](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L7371), [tex.web § 355](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L7436)).
    /// Log: `R=[macro:->macro:->^A]`.
    rf_hat_single: r#"\def\a{^A}\edef\R{\meaning\a}"# => r#"macro:->^A"#;
    /// `^^41` is `A` ([tex.web § 352](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L7371)).
    /// Log: `R=[macro:->macro:->A]`.
    rf_hat_double: r#"\def\a{^^41}\edef\R{\meaning\a}"# => r#"macro:->A"#;
    /// `scan_spec` takes an implicit `\bgroup` as the box's `{` ([tex.web § 645](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L12843)).
    /// Log: `R=[macro:->1.0pt]`.
    rf_bgroup_hbox: r#"\let\bgroup={ \let\egroup=} \setbox0\hbox\bgroup\kern1pt\egroup \edef\R{\the\wd0}"# => r#"1.0pt"#;
    /// `scan_toks` reads its `{` with `scan_left_brace`, which takes an implicit `\bgroup` ([tex.web § 473](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L9292), [tex.web § 403](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L8189)).
    /// Log: `R=[macro:->a]`.
    rf_bgroup_toks: r#"\let\bgroup={ \toks0=\bgroup a}\edef\R{\the\toks0}"# => r#"a"#;
    /// `\vtop\bgroup` opens the box ([tex.web § 645](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L12843)).
    /// Log: `R=[macro:->2.0pt]`.
    rf_bgroup_vtop: r#"\let\bgroup={ \let\egroup=} \setbox0\vtop\bgroup\kern2pt\egroup \edef\R{\the\dp0}"# => r#"2.0pt"#;
    /// `}` of a vbox ends the paragraph inside (`end_graf`) before packaging ([tex.web § 1085](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L21051), [tex.web § 1096](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L21177)).
    /// Log: `R=[macro:->v]`.
    rf_vbox_par: r#"\setbox0\vbox{\noindent\kern1pt}\edef\R{\ifvmode v\fi\ifhmode h\fi\ifinner i\fi}"# => r#"v"#;
    /// The paragraph line inside a vbox is packaged with the box ([tex.web § 1085](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L21051)).
    /// Log: `R=[macro:->3.0pt]`.
    rf_vbox_par_ht: r#"\hsize=10pt \setbox0\vbox{\noindent\vrule height 3pt depth 0pt\relax}\edef\R{\the\ht0}"# => r#"3.0pt"#;
    /// `}` of a vtop ends its paragraph and returns to the outer internal vertical mode ([tex.web § 1085](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L21051)).
    /// Log: `R=[macro:->vi]`.
    rf_vtop_par: r#"\setbox0\vbox{\setbox1\vtop{\noindent\kern1pt}\xdef\R{\ifvmode v\fi\ifhmode h\fi\ifinner i\fi}}"# => r#"vi"#;
    /// `$$\eqno(1)$$`: the second `$$` ends the number and the display in one `after_math` ([tex.web § 1194](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L22404)).
    /// Log: `R=[macro:->h]`.
    rf_eqno: r#"\catcode`\$=3 \noindent$$\eqno(1)$$\edef\R{\ifhmode h\fi\ifinner i\fi\ifmmode m\fi}"# => r#"h"#;
    /// The second `$` is checked before `unsave`, so a display's `\aftergroup` token runs after it ([tex.web § 1194](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L22404), [tex.web § 1200](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L22526)).
    /// Log: `R=[macro:->xh]`.
    rf_display_aftergroup: r#"\catcode`\$=3 \def\x{\gdef\R{x}}\noindent$$\aftergroup\x$$\edef\R{\R\ifhmode h\fi}"# => r#"xh"#;
    /// `\afterassignment` with `\setbox\hbox`: the token comes first inside the box ([tex.web § 1241](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L23181), [tex.web § 1269](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L23473)).
    /// Log: `R=[macro:->h]`.
    rf_afterassign_setbox: r#"\def\x{\xdef\R{\ifhmode h\else n\fi}}\afterassignment\x\setbox0\hbox{}"# => r#"h"#;
    /// `\afterassignment` with `\setbox\box`: the token comes after the assignment ([tex.web § 1241](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L23181), [tex.web § 1269](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L23473)).
    /// Log: `R=[macro:->n]`.
    rf_afterassign_setbox_box: r#"\def\x{\xdef\R{\ifhmode h\else n\fi}}\setbox1\hbox{}\afterassignment\x\setbox0\box1"# => r#"n"#;
    /// A `\noexpand`ed macro is `relax` with `no_expand_flag`: `\meaning` prints `\relax` ([tex.web § 358](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L7503), [tex.web § 227](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L4694)).
    /// Log: `R=[macro:->\relax]`.
    rf_meaning_noexpand: r#"\def\a{x}\edef\R{\expandafter\meaning\noexpand\a}"# => r#"\relax"#;
    /// Several prefixes print back to back, one space before `macro` ([etex.ch l. 3053](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/etexdir/etex.ch#L3053)).
    /// Log: `R=[macro:->[\protected\long]]`.
    rf_meaning_prefixes: r#"\protected\long\def\a{x}\edef\m{\meaning\a}\def\f#1 #2\end{\def\R{[#1]}}\expandafter\f\m\end"# => r#"[\protected\long]"#;
    /// `\lowercase` maps an active character too (`t<cs_token_flag+single_base`) ([tex.web § 1289](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L23622)).
    /// Log: `R=[macro:->y]`.
    rf_lowercase_active: r#"\catcode`\~=13 \lccode`\~=`\X \lowercase{\def~{y}}\catcode`\X=13 \edef\R{X}"# => r#"y"#;
    /// `\uppercase` maps an active character too ([tex.web § 1289](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L23622)).
    /// Log: `R=[macro:->Y]`.
    rf_uppercase_active: r#"\catcode`\~=13 \uccode`\~=`\X \uppercase{\def~{y}}\catcode`\X=13 \edef\R{X}"# => r#"Y"#;
    /// `\lastnodetype` of an empty list is -1 ([etex.ch l. 1263](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/etexdir/etex.ch#L1263)).
    /// Log: `R=[macro:->-1]`.
    rf_lastnodetype_empty: r#"\setbox0\hbox{\xdef\R{\the\lastnodetype}}"# => r#"-1"#;
    /// `\lastnodetype` of glue is 11 ([etex.ch l. 1263](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/etexdir/etex.ch#L1263)).
    /// Log: `R=[macro:->11]`.
    rf_lastnodetype_glue: r#"\setbox0\hbox{\hskip1pt\xdef\R{\the\lastnodetype}}"# => r#"11"#;
    /// `\lastnodetype` of a kern is 12 ([etex.ch l. 1263](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/etexdir/etex.ch#L1263)).
    /// Log: `R=[macro:->12]`.
    rf_lastnodetype_kern: r#"\setbox0\hbox{\kern1pt\xdef\R{\the\lastnodetype}}"# => r#"12"#;
    /// `\currentifbranch` in a chosen `\ifcase` branch past `\or` is 1 ([etex.ch l. 3408](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/etexdir/etex.ch#L3408)).
    /// Log: `R=[macro:->1]`.
    rf_ifbranch_case: r#"\edef\R{\ifcase1 \or\the\currentifbranch\fi}"# => r#"1"#;
    /// `\currentifbranch` in `\ifcase` case 0 (limit `or_code`) is 1 ([etex.ch l. 3408](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/etexdir/etex.ch#L3408)).
    /// Log: `R=[macro:->1]`.
    rf_ifbranch_case0: r#"\edef\R{\ifcase0 \the\currentifbranch\or\fi}"# => r#"1"#;
    /// `\currentiftype` of `\ifincsname` is 21 ([pdftex.web l. 38626](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/pdftexdir/pdftex.web#L38626)).
    /// Log: `R=[macro:->21]`.
    rf_iftype_incsname: r#"\edef\R{\ifincsname\else\the\currentiftype\fi}"# => r#"21"#;
    /// `\currentiftype` of `\ifpdfprimitive` is 22 ([pdftex.web l. 11689](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/pdftexdir/pdftex.web#L11689)).
    /// Log: `R=[macro:->22]`.
    rf_iftype_primitive: r#"\edef\R{\ifpdfprimitive\relax\the\currentiftype\fi}"# => r#"22"#;
    /// `\currentiftype` of `\ifpdfabsnum` is 23 ([pdftex.web l. 38627](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/pdftexdir/pdftex.web#L38627)).
    /// Log: `R=[macro:->23]`.
    rf_iftype_absnum: r#"\edef\R{\ifpdfabsnum1=1 \the\currentiftype\fi}"# => r#"23"#;
    /// `\currentiftype` of `\ifpdfabsdim` is 24 ([pdftex.web l. 38628](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/pdftexdir/pdftex.web#L38628)).
    /// Log: `R=[macro:->24]`.
    rf_iftype_absdim: r#"\edef\R{\ifpdfabsdim1pt=1pt \the\currentiftype\fi}"# => r#"24"#;
    /// An illegal unit inserts `pt`, the token stays ([tex.web § 459](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L9042)).
    /// Log: `R=[macro:->5.0pt]`.
    rf_illegal_unit: r#"\dimen0=5 x\edef\R{\the\dimen0}"# => r#"5.0pt"#;
    /// An internal integer as unit counts in sp ([tex.web § 455](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L8965)).
    /// Log: `R=[macro:->0.00009pt]`.
    rf_int_unit: r#"\count0=3 \dimen0=2\count0 \edef\R{\the\dimen0}"# => r#"0.00009pt"#;
    /// `sp` scans the optional space too ([tex.web § 448](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L8829)).
    /// Log: `R=[macro:->12]`.
    rf_sp_space: r#"\setbox0\hbox{\kern5sp \xdef\R{\the\lastnodetype}}"# => r#"12"#;
    /// `\gluestretch` of a muskip reads it with `scan_normal_glue` ([etex.ch l. 5397](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/etexdir/etex.ch#L5397)).
    /// Log: `R=[macro:->2.0pt]`.
    rf_gluestretch_mu: r#"\muskip0=1mu plus 2fil \edef\R{\the\gluestretch\muskip0}"# => r#"2.0pt"#;
    /// After an internal glue `scan_glue` returns: `plus` stays text ([tex.web § 461](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L9064)).
    /// Log: `R=[macro:->1.0pt]`.
    rf_glue_internal_plus: r#"\skip1=1pt \skip0=\skip1 plus 2pt\edef\R{\the\skip0}"# => r#"1.0pt"#;
    /// `\advance` of glue normalizes a zero stretch to order normal ([tex.web § 1239](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L23143)).
    /// Log: `R=[macro:->1.0pt plus 2.0pt]`.
    rf_glue_advance_norm: r#"\skip0=1pt plus 0fil \advance\skip0 by 0pt plus 2pt \edef\R{\the\skip0}"# => r#"1.0pt plus 2.0pt"#;
    /// `\delcode` takes a negative value ([tex.web § 1232](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L23040)).
    /// Log: `R=[macro:->-5]`.
    rf_delcode_neg: r#"\delcode`a=-5 \edef\R{\the\delcode`a}"# => r#"-5"#;
    /// `scan_fifteen_bit_int` rejects 32768 ([tex.web § 436](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L8653)).
    /// Log: `R=[macro:->0]`.
    rf_mathchardef_max: r#"\mathchardef\m=32768 \edef\R{\the\m}"# => r#"0"#;
    /// "Arithmetic overflow" returns before `done:`: the `\afterassignment` token stays pending ([tex.web § 1236](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L23078)).
    /// Log: `R=[macro:->x]`.
    rf_overflow_afterassign: r#"\def\x{\xdef\R{x}}\def\R{n}\count0=1 \afterassignment\x\divide\count0 by 0 \let\Q\R \edef\R{\Q}"# => r#"x"#;
    /// `\ifcsname` without `\endcsname` still looks the name up ([etex.ch l. 4776](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/etexdir/etex.ch#L4776)).
    /// Log: `R=[macro:->\relax y]`.
    rf_ifcsname_missing: r#"\edef\R{\ifcsname relax\relax y\else n\fi}"# => r#"\relax y"#;
    /// `\string` of the null control sequence is `\csname\endcsname` ([tex.web § 263](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L5618)).
    /// Log: `R=[macro:->\csname\endcsname]`.
    rf_string_nullcs: r#"\edef\R{\expandafter\string\csname\endcsname}"# => r#"\csname\endcsname"#;
    /// `\raise` shifts up: the hbox gets the height ([tex.web § 1073](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L20853)).
    /// Log: `R=[macro:->2.0pt]`.
    rf_raise_ht: r#"\setbox1\hbox{\raise2pt\hbox{}}\edef\R{\the\ht1}"# => r#"2.0pt"#;
    /// `\lower` shifts down: the hbox gets the depth ([tex.web § 1073](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L20853)).
    /// Log: `R=[macro:->2.0pt]`.
    rf_lower_dp: r#"\setbox1\hbox{\lower2pt\hbox{}}\edef\R{\the\dp1}"# => r#"2.0pt"#;
    /// `\hbox` in vertical mode opens an `adjusted_hbox_group` (3) ([tex.web § 1083](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L21009)).
    /// Log: `R=[macro:->3]`.
    rf_grouptype_hbox_v: r#"\hbox{\xdef\R{\the\currentgrouptype}}"# => r#"3"#;
    /// `\setbox\hbox` opens an `hbox_group` (2) ([tex.web § 1083](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L21009)).
    /// Log: `R=[macro:->2]`.
    rf_grouptype_setbox: r#"\setbox0\hbox{\xdef\R{\the\currentgrouptype}}"# => r#"2"#;
    /// `scan_int` skips implicit spaces (`cur_cmd=spacer`) ([tex.web § 441](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L8723)).
    /// Log: `R=[macro:->5]`.
    rf_implicit_space_num: r#"\def\:{\let\s= }\: \count0=\s\s 5 \edef\R{\the\count0}"# => r#"5"#;
    /// Entering math sets `\fam` to -1 ([tex.web § 1139](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L21720)).
    /// Log: `R=[macro:->-1]`.
    rf_fam_math: r#"\catcode`\$=3 \fam=3 \setbox0\hbox{$\xdef\R{\the\fam}$}"# => r#"-1"#;
    /// `\deadcycles` is global (`alter_integer`) ([tex.web § 1246](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L23255)).
    /// Log: `R=[macro:->2]`.
    rf_global_deadcycles: r#"{\deadcycles=2 }\edef\R{\the\deadcycles}"# => r#"2"#;
    /// `\spacefactor` is global (`alter_aux`) ([tex.web § 1243](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L23212)).
    /// Log: `R=[macro:->2000]`.
    rf_global_spacefactor: r#"\setbox0\hbox{{\spacefactor=2000 }\xdef\R{\the\spacefactor}}"# => r#"2000"#;
    /// `\prevdepth` is global (`alter_aux`) ([tex.web § 1243](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L23212)).
    /// Log: `R=[macro:->3.0pt]`.
    rf_global_prevdepth: r#"{\prevdepth=3pt}\edef\R{\the\prevdepth}"# => r#"3.0pt"#;
    /// `\prevgraf` is global (`alter_prev_graf`) ([tex.web § 1244](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L23232)).
    /// Log: `R=[macro:->3]`.
    rf_global_prevgraf: r#"{\prevgraf=3 }\edef\R{\the\prevgraf}"# => r#"3"#;
    /// `\insertpenalties` is global (`alter_integer`) ([tex.web § 1246](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L23255)).
    /// Log: `R=[macro:->4]`.
    rf_global_insertpenalties: r#"{\insertpenalties=4 }\edef\R{\the\insertpenalties}"# => r#"4"#;
    /// `\interactionmode` is global ([etex.ch l. 2970](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/etexdir/etex.ch#L2970)).
    /// Log: `R=[macro:->0]`.
    rf_global_interactionmode: r#"{\interactionmode=0 }\edef\R{\the\interactionmode}"# => r#"0"#;
    /// `\ifcat` of `\bgroup` and `\egroup` compares the categories 1 and 2 ([tex.web § 506](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L9814)).
    /// Log: `R=[macro:->n]`.
    rf_ifcat_bgroup: r#"\let\bgroup={ \let\egroup=} \edef\R{\ifcat\bgroup\egroup y\else n\fi}"# => r#"n"#;
    /// `\if\bgroup{`: an implicit character has its code ([tex.web § 506](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L9814)).
    /// Log: `R=[macro:->y]`.
    rf_if_bgroup: r#"\let\bgroup={ \edef\R{\if\bgroup{y\else n\fi}}"# => r#"y"#;
    /// Two `\noexpand`ed macros are `\ifx`-equal ([tex.web § 358](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L7503), [tex.web § 507](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L9840)).
    /// Log: `R=[macro:->y]`.
    rf_ifx_noexpand2: r#"\def\a{x}\def\b{y}\edef\R{\expandafter\expandafter\expandafter\ifx\expandafter\noexpand\expandafter\a\noexpand\b y\else n\fi}"# => r#"y"#;
    /// `}` ends a math group (9) inside math shift (15) ([tex.web § 1085](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L21051), [tex.web § 1100](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L21213)).
    /// Log: `R=[macro:->915]`.
    rf_brace_math: r#"\catcode`\$=3 \setbox0\hbox{${\xdef\R{\the\currentgrouptype}}\xdef\R{\R\the\currentgrouptype}$}"# => r#"915"#;
    /// `}` ends a vcenter group ([tex.web § 1085](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L21051), [tex.web § 1168](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L22117)).
    /// Log: `R=[macro:->15]`.
    rf_brace_vcenter: r#"\catcode`\$=3 \setbox0\hbox{$\vcenter{\kern1pt}\xdef\R{\the\currentgrouptype}$}"# => r#"15"#;
    /// `}` ends an insert group ([tex.web § 1100](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L21213)).
    /// Log: `R=[macro:->0v]`.
    rf_brace_insert: r#"\insert100{\kern1pt}\edef\R{\the\currentgrouptype\ifvmode v\fi}"# => r#"0v"#;
    /// `}` ends an align group ([tex.web § 1085](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L21051)).
    /// Log: `R=[macro:->0v]`.
    rf_brace_align: r#"\halign{#\cr\kern1pt\cr}\edef\R{\the\currentgrouptype\ifvmode v\fi}"# => r#"0v"#;
    /// `\advance` of a dimen passes `\maxdimen` unchecked ([tex.web § 1238](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L23134)).
    /// Log: `R=[macro:->32767.99997pt]`.
    rf_dimen_advance_top: r#"\dimen0=16383.99999pt \advance\dimen0 by\dimen0 \edef\R{\the\dimen0}"# => r#"32767.99997pt"#;
    /// `\advance` of a count reaches -2^31 ([tex.web § 1238](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L23134)).
    /// Log: `R=[macro:->-2147483648]`.
    rf_count_bottom: r#"\count0=-2147483647 \advance\count0 by -1 \edef\R{\the\count0}"# => r#"-2147483648"#;
    /// A control symbol of a category-10 character enters state S ([tex.web § 354](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L7401)).
    /// Log: `R=[macro:->(\~x)]`.
    rf_ctrl_sym_spacer: r#"\catcode`\~=10 \def\b{\~ x y}\def\c#1 #2\end{\def\R{(#1)}}\expandafter\c\b\end"# => r#"(\~x)"#;
    /// `\pdfstrcmp` expands ([pdftex.web l. 11283](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/pdftexdir/pdftex.web#L11283)).
    /// Log: `R=[macro:->-1]`.
    rf_pdfstrcmp: r#"\edef\R{\pdfstrcmp{a}{b}}"# => r#"-1"#;
    /// An illegal `\mag` is reset to 1000 globally ([tex.web § 288](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L6129)).
    /// Log: `R=[macro:->1000]`.
    rf_mag_illegal: r#"\mag=2000 {\mag=0 \dimen0=1truept}\edef\R{\the\mag}"# => r#"1000"#;
    /// `\vskip` in restricted horizontal mode ends the box (`off_save`) ([tex.web § 1095](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L21162)).
    /// Log: `R=[macro:->v]`.
    rf_hmode_vskip: r#"\setbox0\hbox{\vskip1pt\xdef\R{\ifvmode v\fi\ifhmode h\fi}}"# => r#"v"#;
    /// `\noboundary` in vertical mode starts a paragraph ([tex.web § 1090](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L21102)).
    /// Log: `R=[macro:->h]`.
    rf_noboundary_vmode: r#"\noboundary\edef\R{\ifhmode h\fi}"# => r#"h"#;
}

/// `resume_after_display` scans one optional space ([tex.web § 1200](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L22526)).
/// Log: `R=[macro:->-1]`.
/// After a display SaTeX does not follow the list, so `\lastnodetype` is unknown there: sound, never the 11 of a space left on the list.
#[test]
fn rf_display_space() {
    let analysis = crate::support::analyze_plain(r#"\catcode`\$=3 \noindent$$$$ \edef\R{\the\lastnodetype}"#);
    let got: String = crate::support::last_body(&analysis, "R").split_whitespace().collect();
    assert!(got == "-1" || got.contains("unknowndigits:-2147483648..2147483647"), "\\R: {got}");
}

pin! {
    /// A dimension read through `scan_dimen` past `\maxdimen` is "Dimension too large" and `\maxdimen` ([tex.web § 448](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L8829), [tex.web § 460](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L9056)); `\the` prints it unchecked.
    /// Log: `R=[macro:->32767.99997ptnp]`.
    rf_dimen_scan_clamp: r#"\dimen0=16383.99999pt \advance\dimen0 by\dimen0 \edef\R{\the\dimen0 \ifdim\dimen0>16383.99999pt y\else n\fi \ifdim\dimen0>0pt p\fi}"# => r#"32767.99997ptnp"#;
}

/// A dimen register an unpinned `\advance` may have taken past `\maxdimen`:
/// `\the` prints it unchecked, so SaTeX must not print a known value. A scan
/// read is clamped to ±`\maxdimen` instead (`rf_dimen_scan_clamp`) ([tex.web § 1238](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L23134)).
/// Log (`\pdfsetrandomseed 2`, so `\count1=0`): `R=[macro:->32767.99997pt]`.
#[test]
fn rf_dimen_top_unpinned() {
    let analysis = crate::support::analyze_plain(
        r#"\count1=\pdfuniformdeviate 2 \dimen\count1=16383.99999pt \advance\dimen\count1 by\dimen\count1 \edef\R{\the\dimen0}"#,
    );
    let got = crate::support::last_body(&analysis, "R");
    assert!(got.contains("unknown"), "\\R: {got}");
}

pin! {
    /// A token register read as a number is "Missing number": 0, and the register is read again ([tex.web § 413](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L8345)).
    /// Log: `R=[macro:->0b]`.
    rf_toks_as_number: r#"\toks0={a}\count1=7 \count1=\toks0={b}\edef\R{\the\count1 \the\toks0}"# => r#"0b"#;
    /// A font identifier read as a number is "Missing number": 0, and the font is selected after ([tex.web § 413](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L8345)).
    /// Log: `R=[macro:->0]`.
    rf_font_as_number: r#"\count1=7 \count1=\nullfont \edef\R{\the\count1}"# => r#"0"#;
    /// `\ignorespaces` keeps the `\noexpand` mark: the token acts as `\relax` ([tex.web § 1045](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L20377)).
    /// Log: `R=[macro:->N]`.
    rf_ignorespaces_noexpand: r#"\def\foo{\gdef\R{E}}\def\R{N}\ignorespaces\noexpand\foo\edef\R{\R}"# => r#"N"#;
    /// `\ifx` tells apart two primitives that read their operands alike, also inside a macro ([tex.web § 507](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L9840)).
    /// There only the kind of primitive was compared: hyperref took `\mkern` in a title for `\kern`.
    rf_ifx_like_primitives: r#"\def\t#1#2{\ifx#1#2s\else d\fi}\let\k=\kern\edef\R{\t\kern\mkern\t\cr\crcr\t\raise\lower\t\k\mkern\t\k\kern}"# => r#"dddds"#;
    /// `\ifx` compares the parameter characters of two macros ([tex.web § 476](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L9357), [tex.web § 508](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L9856)).
    /// Log: `R=[macro:->d]`.
    rf_ifx_param_char: r#"\catcode`\!=6 \def\a#1{x}\def\b!1{x}\edef\R{\ifx\a\b s\else d\fi}"# => r#"d"#;
    /// A `^^` after a control word's letters is reduced in the buffer at once ([tex.web § 356](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L7464)).
    /// Log: `R=[macro:->*]`.
    rf_hat_after_cs: r#"\def\x{\catcode`\^=12 \y}\def\y#1{\edef\R{\string#1}}\x^^2a"# => r#"*"#;
    /// `\scantokens{}` makes no line, so no `\par` ([etex.ch l. 4613](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/etexdir/etex.ch#L4613)).
    /// Log: `R=[macro:->]`.
    rf_scantokens_empty: r#"\everyeof{\noexpand}\edef\R{\scantokens{}}"# => r#""#;
    /// A final `\newlinechar` makes no extra empty line ([etex.ch l. 4613](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/etexdir/etex.ch#L4613)).
    /// Log: `R=[macro:->a ]`.
    rf_scantokens_final_nl: r#"\everyeof{\noexpand}\newlinechar=10 \edef\R{\scantokens{a^^J}}"# => r#"a "#;
    /// `\long\count`: the prefix error, then the assignment ([tex.web § 1213](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L22759)).
    /// Log: `R=[macro:->5]`.
    rf_long_count: r#"\long\count1=5 \edef\R{\the\count1}"# => r#"5"#;
}

/// `src` run on disk next to `c8.tex`, which holds `\gdef\R{INSIDE}`.
fn with_c8(tag: &str, src: &str) -> String {
    let dir = crate::support::tmp_root().join(format!("satex-rf-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("c8.tex"), "\\gdef\\R{INSIDE}\n").unwrap();
    let main = dir.join("main.tex");
    let source = format!("{}{src}", crate::support::PRELUDE);
    std::fs::write(&main, &source).unwrap();
    let cfg = satex::project::config::Config {
        engine: Some(satex::project::config::Engine::PdfTeX),
        kernel: Some(satex::plugins::Kernel::None),
        ..crate::support::config()
    };
    let analysis = satex::analysis::machine::Machine::analyze(&source, Some(&main), &cfg);
    crate::support::last_body(&analysis, "R").split_whitespace().collect()
}

/// An implicit character belongs to a file name: `cur_cmd<=other_char` ([tex.web § 526](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L10201)).
/// Log of `\def\R{OUT}\let\cc=c \input \cc8 `: `(./c8.tex)`, `R=[macro:->INSIDE]`.
#[test]
fn rf_file_name_implicit_char() {
    assert_eq!(with_c8("implicit", r#"\def\R{OUT}\let\cc=c \input \cc8 \relax"#), "INSIDE");
}

/// `more_name` ends a file name at code 32 of any category ([tex.web § 516](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L10017)).
/// Log of `\def\R{OUT}\def\n{c8}{\catcode32=12 \input\n \relax}`: `(./c8.tex)`, `R=[macro:->INSIDE]`.
#[test]
fn rf_file_name_other_space() {
    assert_eq!(with_c8("space", r#"\def\R{OUT}\def\n{c8}{\catcode32=12 \input\n \relax}"#), "INSIDE");
}

/// A loop `\let`s a name to `\ignorespaces` on odd and `\relax` on even passes, run a count SaTeX does not know: the name
/// ends as one of both. pdftex (`\pdfsetrandomseed 1`, `3`, `\the\count2` prepended)
/// logs `R=[macro:->71o]` and `R=[macro:->64r]` ([tex.web § 1221](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L22838), [§ 507](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L9840)). Audit D3: a summary
/// must not keep one meaning.
#[test]
fn rf_havoc_let() {
    let analysis = crate::support::analyze_plain(
        r#"\let\x=\relax \count2=\pdfuniformdeviate 100 \def\l{\ifnum\count1<\count2 \advance\count1 1 \ifodd\count1 \let\x=\ignorespaces\else\let\x=\relax\fi \expandafter\l\fi}\l \edef\R{\ifx\x\relax r\else o\fi}"#,
    );
    let def = crate::support::last_definition(&analysis, "R").expect("\\R is defined");
    let mut bodies = crate::support::site_bodies(&analysis, def);
    bodies.sort();
    assert_eq!(bodies, ["o", "r"]);
}

/// `\lastnodetype` of an hbox is 1 ([etex.ch l. 1263](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/etexdir/etex.ch#L1263)).
/// Log: `R=[macro:->1]`.
/// SaTeX reads a box tail as some node, 1 to 10: sound, not exact.
#[test]
fn rf_lastnodetype_hlist() {
    covers(r#"\setbox0\hbox{\hbox{}\xdef\R{\the\lastnodetype}}"#, 1);
}

/// `\lastnodetype` of a vbox is 2 ([etex.ch l. 1263](https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/etexdir/etex.ch#L1263)).
/// Log: `R=[macro:->2]`.
/// SaTeX reads a box tail as some node, 1 to 10: sound, not exact.
#[test]
fn rf_lastnodetype_vlist() {
    covers(r#"\setbox0\hbox{\vbox{}\xdef\R{\the\lastnodetype}}"#, 2);
}

/// `\R` is `expected`, or an interval of unknown digits that holds it.
fn covers(src: &str, expected: i64) {
    let analysis = crate::support::analyze_plain(src);
    let got: String = crate::support::last_body(&analysis, "R").split_whitespace().collect();
    let range = got.split("digits:").nth(1).and_then(|r| {
        let (lo, rest) = r.split_once("..")?;
        let hi: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '-').collect();
        Some((lo.parse::<i64>().ok()?, hi.parse::<i64>().ok()?))
    });
    assert!(
        got == expected.to_string() || range.is_some_and(|(lo, hi)| lo <= expected && expected <= hi),
        "\\R: {got}"
    );
}

// Scans reading a character given back, and reading it again (tex.web §§ 325, 407, 453-458): the mouth puts it
// back without a new frame, so these pin the values such reads give.
pin! {
    /// The unit after digits that ended a macro's text: the frame below the put-back token is used up.
    mo_unit_after_list_end: r#"\def\a{1}\dimen0=\a pt \edef\R{\the\dimen0}"# => "1.0pt";
    /// Keywords match either case (tex.web § 407): `em`, `ex`, `px`, `true` are rejected at the given-back `P`.
    mo_unit_upper: r#"\dimen0=2PT \edef\R{\the\dimen0}"# => "2.0pt";
    /// `true` matches after the rejected unit keywords (tex.web § 457).
    mo_unit_true: r#"\dimen0=3truept \edef\R{\the\dimen0}"# => "3.0pt";
    /// A unit other than `pt` after `pt` itself is rejected (tex.web § 458).
    mo_unit_pc: r#"\dimen0=1pc \edef\R{\the\dimen0}"# => "12.0pt";
    /// `sp` after all others (tex.web § 458).
    mo_unit_sp: r#"\dimen0=65536sp \edef\R{\the\dimen0}"# => "1.0pt";
    /// A decimal point after the digits (tex.web § 452).
    mo_unit_point: r#"\dimen0=1.5pt \edef\R{\the\dimen0}"# => "1.5pt";
    /// A blank ends the digits and is no part of the unit (tex.web § 443).
    mo_unit_blank: r#"\dimen0=1 pt \edef\R{\the\dimen0}"# => "1.0pt";
    /// `plus` and `minus` after a unit (tex.web § 461).
    mo_glue_plus: r#"\skip0=1pt plus2pt minus 3pt\edef\R{\the\skip0}"# => "1.0pt plus 2.0pt minus 3.0pt";
    /// `by` rejected at a digit, then read as the number (tex.web § 1237).
    mo_advance_by: r#"\count1=5 \advance\count1 by 2 \advance\count1 3 \edef\R{\the\count1}"# => "10";
    /// Blanks before a braced argument, which is read again after the blank skip (tex.web § 392).
    mo_arg_blanks: r#"\def\f#1#2{\def\R{#1#2}}\f {x} {y}"# => "xy";
    /// A braced argument wholly in a macro's text, nested group and all, read at once (tex.web § 392).
    mo_group_from_list: r#"\def\f#1{\def\R{#1}}\def\g{\f{a{b}\relax c}}\g"# => r#"a{b}\relax c"#;
    /// Skipped text in a macro's text (tex.web § 494): the arm not taken goes.
    mo_skip_else: r#"\def\a{\iffalse x\else y\fi}\edef\R{\a}"# => "y";
    /// Skipping to `\fi` past the arm taken.
    mo_skip_fi: r#"\def\a{\iftrue y\else x\fi z}\edef\R{\a}"# => "yz";
    /// Nested conditionals in skipped text count, braces in it do not close.
    mo_skip_nested: r#"\def\a{\iffalse\iftrue p{\else}q\fi r\else s\fi}\edef\R{\a}"# => "s";
    /// `\or` ends a skipped case.
    mo_skip_case: r#"\def\a{\ifcase 1 a\or b\or c\fi}\edef\R{\a}"# => "b";
    /// Skipped text that runs past the macro's text into what follows.
    mo_skip_past: r#"\def\a{\iffalse x}\edef\R{\a y\else z\fi}"# => "z";
    /// A delimited argument wholly in a macro's text, read at once (tex.web § 392).
    mo_delim_list: r#"\def\f#1.{\def\R{#1}}\def\g{\f ab\relax c.}\g"# => r#"ab\relax c"#;
    /// The delimiter matches only at brace level 0; one group's braces are stripped.
    mo_delim_group: r#"\def\f#1.{\def\R{#1}}\def\g{\f{a.b}.}\g"# => "a.b";
    /// A delimiter of two tokens split between a macro's text and what follows it.
    mo_delim_across: r#"\def\f#1.;{\def\R{#1}}\def\g{\f ab.}\g;"# => "ab";
    /// A delimiter part met and lost, then met whole.
    mo_delim_partial: r#"\def\f#1.;{\def\R{#1}}\def\g{\f a.b.;}\g"# => "a.b";
    /// A conditional in a delimited argument is read, not run.
    mo_delim_cond: r#"\def\f#1.{\def\R{#1}}\def\g{\f\iftrue x\fi.}\g"# => r#"\iftrue x\fi "#;
}

/// What runs before each `\partokencontext` row: a `\par` noting the group it ran in, and `\h`, which starts a
/// paragraph without a font.
const NOTED_PAR: &str = r"\let\e\par \def\R{} \def\par{\xdef\R{\R p\the\currentgrouptype.}\e}\def\h{\noindent\hbox{}}";

/// `\partokencontext` (pdfTeX manual, § 4.21.5) says which groups end an open paragraph on a `\par` token, so a
/// redefined `\par` runs: 0 none, 1 vertical boxes, 2 also insertions and `\noalign`. A group restores it. LaTeX's
/// kernel sets 2, and satex ran no `\par` at all.
#[test]
fn partokencontext_runs_par_where_a_group_ends_a_paragraph() {
    let groups = r"\setbox0\vbox{\h}\setbox0\vtop{\h}\insert100{\h}\setbox0\vbox{\halign{#\cr\noalign{\h}\cr}}\setbox0\vbox{}\setbox0\vbox{\h\par}";
    for (context, expected) in [(0, "p4."), (1, "p4.p5.p4."), (2, "p4.p5.p11.p7.p4.")] {
        assert_r(&format!("{NOTED_PAR}\\partokencontext{context} {groups}"), expected);
    }
    let local = r"\partokencontext2 {\partokencontext0 \setbox0\vbox{\h}}\setbox0\vbox{\h}";
    assert_r(&format!("{NOTED_PAR}{local}"), "p4.");
}

/// `\partokenname` (pdfTeX manual, § 4.21.6) names the token an empty line puts in, for the whole run. The old
/// `\par` is then an ordinary macro, which a non-`\long` argument may hold. satex read the name and ignored it.
#[test]
fn partokenname_names_the_token_of_an_empty_line() {
    let source = r"\let\e\par \def\R{}\def\par{\xdef\R{\R p}\e}\def\mine{\xdef\R{\R m}\e}{\partokenname\mine}\noindent\hbox{}

\noindent\hbox{}\vskip1pt\par \def\x#1{\xdef\R{\R x}}\x{\par}";
    assert_r(source, "mmpx");
}

/// Infinite shrinkage (tex.web §§ 826, 976) is an error; TeX goes on with it made finite, so the split is known.
/// `\ignoreprimitiveerror=1` silences it for a split box, not a paragraph. satex gave up on the list silently.
#[test]
fn infinite_shrinkage_is_an_error_that_a_split_may_ignore() {
    let split = r"\setbox0\vbox{\hrule height10pt\vskip0pt minus 1fil\hrule height10pt\vskip0pt minus1fil\hrule height10pt}\setbox1\vsplit0 to25pt \edef\R{\the\badness,\the\ht1,\the\ht0}";
    assert_r(split, "10000,25.0pt,10.0pt");
    let paragraph = r"\hsize10pt \noindent\hbox{}\hskip0pt minus1fil\hbox{}\par";
    let said = |source: &str| {
        let analysis = analyze_plain(source);
        analysis.facts.diagnostics.iter().filter(|d| d.code == "infinite-shrinkage").count()
    };
    assert_eq!(said(split), 1, "a split box");
    assert_eq!(said(&format!("\\ignoreprimitiveerror1 {split}")), 0, "a split box, ignored");
    assert_eq!(said(&format!("\\ignoreprimitiveerror1 {paragraph}")), 1, "a paragraph");
}

/// Whether `\R` may be `text` after `source`, as satex sees it.
fn may_be(setup: &str, source: &str, text: &str) -> bool {
    let source = format!(r"{setup}{source}\def\W{{{text}}}\ifx\R\W\def\Hit{{}}\fi");
    crate::support::maybe_defined(&analyze_plain(&source), "Hit")
}

/// Fails for each row whose `\R` satex says is never one of the texts TeX gives it. A row: name, source, texts.
fn texts_stay_possible(setup: &str, rows: &[(&str, String, &[&str])]) {
    crate::support::table(
        rows,
        |r| r.0,
        |(_, source, texts)| {
            let missed: Vec<_> = texts.iter().filter(|text| !may_be(setup, source, text)).collect();
            (!missed.is_empty()).then(|| format!("ruled out {missed:?}"))
        },
    );
}

/// Intuition: TeX also reads a name's kind where it does not expand it: in skipped text, to find `\outer` or `#`, and in
/// `\ifdefined`. Where a join left the name several meanings, each of them counts.
/// Bug pinned: one meaning or none stood for all. A set past its limit was surely defined.
#[test]
fn a_kind_read_sees_every_meaning_of_a_name() {
    let rows: [(&str, String, &[&str]); 8] = [
        ("ten texts or none", r"\n=\pdfuniformdeviate 11 \relax \ifcase\n\def\q{\relax}\or\def\q{a\relax}\or\def\q{b\relax}\or\def\q{c\relax}\or\def\q{d\relax}\or\def\q{e\relax}\or\def\q{f\relax}\or\def\q{g\relax}\or\def\q{h\relax}\or\def\q{i\relax}\fi\edef\R{\ifdefined\q d\else u\fi}".into(), &["d", "u"]),
        ("the same by its name", r"\n=\pdfuniformdeviate 11 \relax \ifcase\n\def\q{\relax}\or\def\q{a\relax}\or\def\q{b\relax}\or\def\q{c\relax}\or\def\q{d\relax}\or\def\q{e\relax}\or\def\q{f\relax}\or\def\q{g\relax}\or\def\q{h\relax}\or\def\q{i\relax}\fi\edef\R{\ifcsname q\endcsname d\else u\fi}".into(), &["d", "u"]),
        ("skipped text ends at a name that may be \\fi", r"\def\R{e}\def\m{\let\q\fi}\let\q\relax\ifnum\n=0 \m\fi\iffalse\q\def\R{c}\fi".into(), &["c", "e"]),
        ("or at one that may be \\else", r"\def\R{e}\def\m{\let\q\else}\let\q\relax\ifnum\n=0 \m\fi\iffalse\q\def\R{c}\fi".into(), &["c", "e"]),
        ("or at one that may be \\or", r"\def\m{\let\q\or}\let\q\relax\ifnum\n=0 \m\fi\ifcase1 \q\def\R{b}\or\def\R{c}\fi".into(), &["b", "c"]),
        ("an argument with a name that may be \\outer", r"\ifnum\n=0 \def\o{\outer}\else\def\o{}\fi\o\def\l{}\def\R{f}\def\g#1{\def\R{g}}\g{\l}".into(), &["f", "g"]),
        ("a text of two that holds the \\or", LISTED.into(), &["b", "c"]),
        ("a name that may be a parameter character", r"\ifnum\n=0 \let\h=#\else\let\h=x\fi\def\R{u}\def\j\h1{\def\R{[\h1]}}\j x1".into(), &["[x]", "u"]),
    ];
    texts_stay_possible(ZERO_OR_ONE, &rows);
}

/// `\u`: a line from the terminal, any text (a read in nonstop mode ends the run, tex.web § 484).
const ASKED: &str = r"\errorstopmode\endlinechar=-1 \read16 to\u \endlinechar=13 ";

/// The arms of an `\ifcase` in a macro, of two texts.
const LISTED: &str = r"\chardef\k=2 \edef\l{\ifnum\n=0 \noexpand\or a\noexpand\or b\else\noexpand\or d\noexpand\or c\fi}\edef\R{\ifcase\expandafter\k\l\fi}";

/// Intuition: a skip counts `\if…` and `\fi` by the meanings of the names in it (tex.web § 494). A name of any meaning may
/// be one, so what satex read as skipped or not rests on an assumption, and a row says so once per name.
/// Fault pinned: the name counted for nothing, without a word. pdfTeX: `\x` is `\iftrue` in one of ten runs, and swallows
/// the first `\fi`.
#[test]
fn a_skipped_name_of_any_meaning_is_a_row() {
    // no arm names `\x`: a skip past it would count the `\iftrue` it holds
    let any = r"\def\m{\let\x\iftrue}\def\t#1{\let\x#1}\n=\pdfuniformdeviate 10 \relax\ifcase\n\m\or\t a\or\t b\or\t c\or\t d\or\t e\or\t f\or\t g\or\t h\else\t\relax\fi";
    let rows = |rest: &str| {
        let analysis = analyze_plain(&format!(r"{ZERO_OR_ONE}{any}{rest}"));
        crate::support::diagnosed(&analysis, "unknown-kind")
    };
    let said = rows(r"\iffalse\x a\fi\iffalse\x b\fi");
    assert!(said.len() == 1 && said[0].contains(r"\x"), "{said:?}");
    assert_eq!(rows(r"\iffalse\y\relax a\fi"), Vec::<String>::new(), "known names");
    // The name stands in one of two texts: with `\iftrue` in the first the last `\fi` ends the skip.
    let held = rows(
        r"\def\a{\x a}\def\b{b}\ifnum\n=0 \let\q\a\else\let\q\b\fi\def\s#1{\iffalse#1\fi}\expandafter\s\expandafter{\q}\fi",
    );
    assert_eq!(held.len(), 1, "a text of several: {held:?}");
    // Bug pinned: the texts of a list a loop built were known, yet the skip to an arm took them for unknown text
    assert_eq!(rows(LISTED), Vec::<String>::new(), "known texts");
    let text = crate::support::diagnosed(
        &analyze_plain(&format!(r"{ASKED}\def\skip#1{{\iffalse#1\fi}}\expandafter\skip\expandafter{{\u}}")),
        "unknown-kind",
    );
    assert_eq!(text.len(), 1, "unknown text: {text:?}");
}

/// Intuition: an ε-TeX expression takes a `\relax` behind it (etex.ch `scan_expr`). Behind text that may be empty or go
/// on the expression, that `\relax` goes or stays with the text.
/// Fault pinned: the expression ended at the text, and the `\relax` stayed on every path. ε-TeX, pdfTeX, LuaTeX and
/// XeTeX print these for `\u` empty, `+2` (`+2sp`) and `z`.
#[test]
fn an_expression_takes_the_relax_behind_text_that_may_be_empty() {
    let rows: [(&str, String, &[&str]); 5] = [
        ("integer", r"\edef\R{\number\numexpr1\u\relax}".into(), &["1", "3", r"1z\relax"]),
        ("dimension", r"\edef\R{\number\dimexpr1sp\u\relax}".into(), &["1", "3", r"1z\relax"]),
        ("glue", r"\edef\R{\number\glueexpr1sp\u\relax}".into(), &["1", "3", r"1z\relax"]),
        ("in parentheses", r"\edef\R{\number\numexpr(1\u)*2\relax}".into(), &["2", "6"]),
        ("a digit behind", r"\edef\R{\number\numexpr1\u2\relax}".into(), &["12", "23"]),
    ];
    texts_stay_possible(ASKED, &rows);
}

/// Intuition: `\advance` does not check a sum of dimensions (tex.web § 1238), so a register holds up to twice `\maxdimen`
/// and more. Reading it as a dimension gives `\maxdimen` for each such sum, a negative one too (§ 460).
/// Fault pinned: an unknown dimension was held to `\maxdimen` everywhere, so what only a larger one does was ruled out.
/// `\u` is 1pt, 16383pt or -16383pt in pdfTeX and LuaTeX.
#[test]
fn an_unknown_dimension_may_be_past_maxdimen() {
    let sum = |rest: &str| format!(r"\dimen0=\u\relax\advance\dimen0 by\dimen0 \edef\R{{{rest}}}");
    let rows: [(&str, String, &[&str]); 5] = [
        ("read as a number", sum(r"\ifnum\dimen0>1073741823 p\else w\fi"), &["p", "w"]),
        ("against itself", sum(r"\ifnum\dimen0=\dimexpr\dimen0\relax e\else n\fi"), &["e", "n"]),
        ("below zero and read as the largest", sum(r"\ifdim\dimen0=\maxdimen\ifnum\dimen0<0 m\fi\fi"), &["m", ""]),
        ("its sign", sum(r"\ifdim\dimen0>0pt +\else -\fi"), &["+", "-"]),
        ("a register not pinned", r"\count1=\pdfuniformdeviate 2 \dimen0=\maxdimen\dimen1=\maxdimen\advance\dimen\count1 by\maxdimen\edef\R{\ifnum\dimen0>1073741823 p\else w\fi}".into(), &["p", "w"]),
    ];
    texts_stay_possible(ASKED, &rows);
    assert!(!may_be(ASKED, &sum(r"\ifdim\dimen0>0pt \ifdim\dimen0<0pt b\fi\fi"), "b"), "above and below zero");
}

/// Intuition: an action or destination without its type ends pdfTeX's run (pdftex.web `scan_action`), and the document
/// has no PDF. Fault pinned: satex read on without a word. The texts are pdfTeX's.
#[test]
fn a_pdf_command_without_its_type_ends_the_run() {
    let rows = [
        (r"\pdfoutline{X}", "action type missing"),
        (r"\pdfoutline goto {X}{T}", "identifier type missing"),
        (r"\pdfoutline goto num 0{T}", "num identifier must be positive"),
        (r"\pdfoutline goto page 0{/Fit}{T}", "page number must be positive"),
        (r"\pdfoutline goto file{f} num 3{T}", "`goto' option cannot be used with both `file' and `num'"),
        (r"\pdfoutline goto name{a} newwindow{T}", "must be used with `goto' and `file' option"),
        (r"\pdfoutline goto file{f} name{a} newwindow{T}", ""),
        (r"\pdfoutline goto struct {s} name{a}{T}", "identifier type missing"),
        (r"\pdfoutline goto file{f} struct{s} name{a}{T}", ""),
        (r"\pdfoutline thread {T}", "identifier type missing"),
        (r"\pdfoutline thread page 1{/Fit}{T}", "only GoTo action can be used with `page'"),
        (r"\pdfoutline thread struct name{a} name{a}{T}", "only GoTo action can be used with `struct'"),
        (r"\pdfoutline thread name{a}{T}", ""),
        (r"\pdfoutline attr{/C} GoTo NAME{a} count 0{T}", ""),
        (r"\pdfoutline user{/S /URI}{T}", ""),
        (r"\hbox{\pdfstartlink attr{x} {T}}", "action type missing"),
        (r"\pdfdest {X}", "identifier type missing"),
        (r"\pdfdest name{a}{T}", "destination type missing"),
        (r"\pdfdest struct 0 name{a} fit", "struct identifier must be positive"),
        (r"\pdfdest name{a} fitr", ""),
        (r"\vbox{\pdfthread {T}}", "identifier type missing"),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |(source, fault)| {
            let analysis = analyze_plain(&format!(r"\pdfoutput=1 {source}\def\On{{}}"));
            let said: Vec<_> = analysis.facts.diagnostics.iter().filter(|d| d.message.contains("(ext1)")).collect();
            let right = match fault.is_empty() {
                true => said.is_empty(),
                false => said.len() == 1 && said[0].message.contains(fault),
            };
            let on = crate::support::maybe_defined(&analysis, "On");
            (!right || on != fault.is_empty()).then(|| format!("goes on: {on}, says {said:?}"))
        },
    );
    // Text that may hold the type leaves both open.
    let asked = analyze_plain(&format!(r"{ASKED}\pdfoutput=1 \pdfoutline \u{{T}}\def\On{{}}"));
    assert!(crate::support::maybe_defined(&asked, "On"), "an unknown action may be one");
}

/// Intuition: in an `\edef` a name of several meanings may take what stands behind it: arguments, or the token after
/// `\noexpand`. Each meaning is then a path of its own.
/// Bug pinned: the name became unknown text, or each text was expanded alone, and what it would have taken stayed.
#[test]
fn an_expanding_scan_reads_on_with_each_meaning() {
    let rows: [(&str, String, &[&str]); 6] = [
        ("two macros with arguments", r"\def\a#1#2{#1}\def\b#1#2{#2}\ifnum\n=0 \let\p\a\else\let\p\b\fi\edef\R{\p{A}{B}}".into(), &["A", "B"]),
        ("a text that ends in \\noexpand", r"\def\e{}\def\x{X}\def\z{\x}\edef\p{\ifnum\n=0 \noexpand\noexpand\fi}\edef\y{\p\x}\edef\R{\ifx\y\z e\else n\fi}".into(), &["e", "n"]),
        ("\\noexpand or an empty macro", r"\def\e{}\def\x{X}\def\z{\x}\ifnum\n=0 \let\p\noexpand\else\let\p\e\fi\edef\y{\p\x}\edef\R{\ifx\y\z e\else n\fi}".into(), &["e", "n"]),
        ("\\protected on one path", r"\def\e{}\def\x{X}\def\z{\x}\ifnum\n=0 \protected\def\x{X}\fi\edef\y{\x}\edef\R{\ifx\y\z e\else n\fi}".into(), &["e", "n"]),
        ("\\number or an empty macro", r"\def\e{}\def\x{X}\def\z{\x}\ifnum\n=0 \let\p\number\else\let\p\e\fi\edef\R{\p007}".into(), &["007", "7"]),
        ("a macro without a parameter on one path", r"\ifnum\n=0 \def\p#1{}\else\def\p{}\fi\edef\R{\p ab}".into(), &["ab", "b"]),
    ];
    texts_stay_possible(ZERO_OR_ONE, &rows);
}

/// Intuition: the text behind a glue's width may be the keyword `plus` (tex.web § 461 reads it on through expansion),
/// so with unknown text there the stretch is anything.
/// Fault pinned: the keyword scan ended at such text as at a known letter: the stretch was exactly 0pt. Each row lists what
/// pdfTeX gives for the answers "", "plus1pt", "us1pt" and "2pt".
#[test]
fn unknown_text_may_go_on_with_a_keyword() {
    let stretch = r"\edef\R{\ifdim\gluestretch\skip3=0pt z\else s\fi}";
    let rows: [(&str, String, &[&str]); 4] = [
        ("a whole keyword", format!(r"\skip3=1pt\u {stretch}"), &["s", "z"]),
        ("behind a blank", format!(r"\skip3=1pt \u {stretch}"), &["s", "z"]),
        ("the rest of one", format!(r"\skip3=1pt pl\u {stretch}"), &["s", "z"]),
        (
            "digits or `true` before a unit",
            r"\mag=2000 \dimen3=2\u pt\edef\R{\ifdim\dimen3=2pt s\else o\fi}".into(),
            &["o", "s"],
        ),
    ];
    texts_stay_possible(ASKED, &rows);
}

/// Intuition: digits cannot begin a keyword, so a known scan stays known before them.
/// Bug a wide rule would make: every number before an unknown digit loses its value.
#[test]
fn unknown_digits_end_a_keyword_scan() {
    let source = format!(r"{ZERO_OR_ONE}\skip3=1pt\number\n \edef\R{{\the\skip3}}");
    assert_eq!(crate::support::body(&analyze_plain(&source), "R"), "1.0pt");
}

/// Intuition: an `\ifcase` nobody can decide takes each arm some value picks, read as if the others were not there.
/// Bugs pinned: the values that pick the letter arms were bounded by the last letter although they also pick `\else`;
/// an arm was read with the categories from before its own `\catcode`; an `\else` of the conditional still open in the
/// number counted as the `\ifcase`'s. Each row lists what pdfTeX gives over the seeds.
#[test]
fn an_undecided_ifcase_takes_every_arm_as_tex_reads_it() {
    let rows: [(&str, String, &[&str]); 9] = [
        (
            "past the last letter",
            r"\advance\n by-3 \edef\a{\ifcase\n a\or b\or c\else d\fi}\edef\R{\ifnum\n>2 1\else0\fi}".into(),
            &["0", "1"],
        ),
        (
            "below the first letter",
            r"\advance\n by-3 \edef\a{\ifcase\n a\or b\or c\else d\fi}\edef\R{\ifnum\n<0 1\else0\fi}".into(),
            &["0", "1"],
        ),
        (
            "past the last letter from 0",
            r"\edef\a{\ifcase\n a\or b\else d\fi}\edef\R{\ifnum\n>2 1\else0\fi}".into(),
            &["0", "1"],
        ),
        (
            "an arm makes a comment character",
            r"\def\R{n}\ifcase\n \relax\catcode`\!=14 \edef\R{a!b
}\catcode`\!=12 \or \count3=1 \fi ".into(),
            &["a", "n"],
        ),
        (
            "a second arm makes a letter",
            r"\def\a@{x}\def\R{n}\ifcase\n \count3=1 \or\catcode`\@=11 \def\a@{y}\edef\R{\a@}\catcode`\@=12 \fi ".into(),
            &["y", "n"],
        ),
        (
            "an arm of pseudo text makes a comment character",
            r"\newlinechar=`\| \def\R{n}\scantokens{\ifcase\n \relax\catcode`\!=14 \edef\R{a!b|}\catcode`\!=12 \or \count3=1 \fi}".into(),
            &["a", "n"],
        ),
        (
            "a test open in the number, commands",
            r"\def\R{n}\ifcase\n\if aa\count3=1 \fi\or\def\R{1}\else\def\R{2}\fi".into(),
            &["n", "1", "2"],
        ),
        ("a test open in the number, letters", r"\edef\R{\ifcase\n\if aax\fi\or b\else c\fi}".into(), &["x", "b", "c"]),
        ("the number's test takes its else", r"\edef\R{\ifcase\n\if ab \else y\fi\or b\else c\fi}".into(), &["y", "b", "c"]),
    ];
    texts_stay_possible(r"\countdef\n=20 \n=\pdfuniformdeviate 10 ", &rows);
}

/// Intuition: `\meaning` of an active character is that of a name (tex.web § 296), so each meaning a join left is printed.
/// Fault pinned: it was one unknown text without the word `undefined`. Each row lists what pdfTeX gives over the seeds.
#[test]
fn the_meaning_of_an_active_character_is_each_of_its_meanings() {
    let setup = format!(r"\catcode`\~=13 \catcode`\?=13 {ZERO_OR_ONE}");
    let is = r"\edef\R{\ifx\z\y s\else o\fi}";
    let rows: [(&str, String, &[&str]); 3] = [
        (
            "defined on one path",
            format!(r"\ifnum\n=0 \def~{{T}}\fi\edef\z{{\meaning~}}\edef\y{{\meaning\nosuch}}{is}"),
            &["o", "s"],
        ),
        (
            "two texts",
            format!(r"\ifnum\n=0 \def?{{T}}\else\def?{{U}}\fi\edef\z{{\meaning?}}\def\x{{U}}\edef\y{{\meaning\x}}{is}"),
            &["o", "s"],
        ),
        (
            "a register",
            format!(
                r"\countdef?=3 \ifnum\n=0 \countdef?=4 \fi\edef\z{{\meaning?}}\countdef\x=4 \edef\y{{\meaning\x}}{is}"
            ),
            &["o", "s"],
        ),
    ];
    texts_stay_possible(&setup, &rows);
    // the very set a name of these meanings gives
    let read = |name: &str| {
        let source = format!(r"{setup}\ifnum\n=0 \def{name}{{T}}\else\def{name}{{U}}\fi\edef\R{{\meaning{name}}}");
        crate::support::body(&analyze_plain(&source), "R")
    };
    assert_eq!(read("?"), read(r"\c"));
}

/// Intuition: a token satex keeps for one of several texts is each of them to every command that reads it.
/// Bugs pinned: `\uppercase` left such a token as it was; a delimiter that begins in one printed number and ends after
/// the next was missed; the replays of `\ifcsname` over several names did not part as the first run did, so a name was
/// never tested. Each row lists what pdfTeX gives over the seeds.
#[test]
fn a_token_of_several_texts_is_read_as_each_of_them() {
    let rows: [(&str, String, &[&str]); 10] = [
        (
            "case shift",
            r"\edef\t{\ifnum\n<5 a\else b\fi}\uppercase\expandafter{\expandafter\def\expandafter\R\expandafter{\t}}".into(),
            &["A", "B"],
        ),
        (
            "case shift of one of them",
            r"\edef\t{\ifnum\n<5 a\else b\fi}\lccode`a=`z \lowercase\expandafter{\expandafter\def\expandafter\R\expandafter{\t A}}".into(),
            &["za", "ba"],
        ),
        (
            "case shift of digits",
            r"\edef\t{\number\n}\lccode`1=`+ \lowercase\expandafter{\expandafter\def\expandafter\R\expandafter{\t}}".into(),
            &["+", "7"],
        ),
        (
            "delimiter over a printed dimension",
            r"\lccode`!=`p \lowercase{\def\q#1.0!#2\relax{\edef\R{\ifx\relax#2\relax0\else1\fi}}\def\c{\expandafter\q\the\dimen0 .0!\relax}}\dimen0=\n pt \divide\dimen0 by 2 \c".into(),
            &["0", "1"],
        ),
        (
            "ifcsname of three names",
            r"\def\kA{}\def\R{0}\ifcsname k\ifcase\n A\or B\else C\fi\endcsname\def\R{1}\fi".into(),
            &["0", "1"],
        ),
        (
            "ifcsname of four names",
            r"\def\kC{}\def\R{0}\ifcsname k\ifcase\n A\or B\or C\else D\fi\endcsname\def\R{1}\fi".into(),
            &["0", "1"],
        ),
        (
            "csname of four names",
            r"\def\kA{\def\R{1}}\def\kB{\def\R{2}}\def\kC{\def\R{3}}\def\R{0}\csname k\ifcase\n A\or B\or C\else D\fi\endcsname".into(),
            &["0", "1", "2", "3"],
        ),
        (
            "keyword of a glue",
            r"\edef\t{\ifnum\n<5 pt\else\fi}\dimen0=1\t\relax \skip0=1pt plus 1fi\t l\relax\edef\R{\the\gluestretchorder\skip0}".into(),
            &["1"],
        ),
        (
            "keyword of a box",
            r"\edef\t{\ifnum\n<5 pt\else\fi}\dimen0=1\t\relax \setbox0\hbox t\t o 5pt{}\edef\R{\ifdim\wd0=5pt 1\else0\fi}".into(),
            &["1"],
        ),
        (
            "character that ends its line or not",
            "\\catcode`\\!=\\ifnum\\n<5 5\\else 12\\fi \\edef\\cA{a!b\n}\\catcode`\\!=12 \\def\\cB{a!b }\\edef\\R{\\ifx\\cA\\cB 1\\else0\\fi}".into(),
            &["0", "1"],
        ),
    ];
    texts_stay_possible(r"\countdef\n=20 \n=\pdfuniformdeviate 10 ", &rows);
}

/// Intuition: `\advance` on glue adds plain 32-bit words: neither `\maxdimen` nor an overflow is checked (tex.web § 1239).
/// Fault pinned: an unknown sum was held to ±`\maxdimen`, so a test of its stretch beyond it was decided. Rows as pdfTeX, XeTeX and
/// LuaTeX give them.
#[test]
fn advanced_glue_passes_maxdimen() {
    const MAX: &str = r"\dimendef\m=20 \m=16383.99998pt ";
    let known = |source: &str| crate::support::body(&analyze_plain(&format!(r"{MAX}{source}")), "R");
    assert_eq!(known(r"\skip0=\m plus\m\advance\skip0\skip0 \edef\R{\the\skip0}"), "32767.99997pt plus 32767.99997pt");
    assert_eq!(
        known(r"\skip0=\m plus\m\advance\skip0\skip0 \advance\skip0\skip0 \edef\R{\the\skip0}"),
        "-0.00006pt plus -0.00006pt"
    );
    let sum =
        r"\dimen1=\pdfuniformdeviate 100pt \skip1=\dimen1 plus\dimen1 \skip0=16380pt plus16380pt \advance\skip0\skip1 ";
    let rows: [(&str, String, &[&str]); 2] = [
        ("a width", format!(r"{sum}\edef\R{{\ifnum\skip0>1073741823 b\else s\fi}}"), &["b", "s"]),
        ("a stretch", format!(r"{sum}\edef\R{{\ifnum\gluestretch\skip0>1073741823 b\else s\fi}}"), &["b", "s"]),
    ];
    texts_stay_possible(MAX, &rows);
}

/// Intuition: a mark of a class satex does not know may be in every class, so each text TeX reads for some class
/// must stay possible, in all commands that read marks. A row lists what pdfTeX gives as `\n` runs over 0 to 3.
#[test]
fn a_mark_of_unknown_class_may_be_in_every_class() {
    const SPLIT: &str = r"\setbox2\vsplit1 to 100pt ";
    const TWO: &str = r"\marks\n{a}\hbox{}\marks3{b}\hbox{}";
    let split = |list: &str, read: &str| format!(r"\setbox1\vbox{{{list}}}{SPLIT}\edef\R{{{read}}}");
    let page = |list: &str, read: &str| {
        format!(r"\output={{\xdef\R{{{read}}}\setbox0\box255 \deadcycles=0 }}{list}\penalty-10000 ")
    };
    let rows: [(&str, String, &[&str]); 14] = [
        ("splitfirstmarks", split(TWO, r"\splitfirstmarks3"), &["a", "b"]),
        ("splitbotmarks", split(r"\marks3{b}\hbox{}\marks\n{a}\hbox{}", r"\splitbotmarks3"), &["a", "b"]),
        ("splitfirstmark", split(TWO, r"\splitfirstmark"), &["", "a"]),
        ("the class read", split(r"\marks3{b}\marks2{a}\hbox{}", r"\splitfirstmarks\n"), &["", "a", "b"]),
        ("a mark out of an hbox", split(r"\hbox{\marks\n{a}}", r"\splitfirstmarks3"), &["", "a"]),
        ("a mark out of a cell", split(r"\halign{#\cr\marks\n{a}\cr}", r"\splitfirstmarks3"), &["", "a"]),
        ("firstmarks", page(TWO, r"\firstmarks3"), &["a", "b"]),
        ("botmarks", page(r"\marks3{b}\hbox{}\marks\n{a}\hbox{}", r"\botmarks3"), &["a", "b"]),
        ("firstmark", page(TWO, r"\firstmark"), &["", "a"]),
        ("topmarks", page(TWO, r"\topmarks3"), &[""]),
        (
            "topmarks of the next page",
            page(r"\marks\n{a}\hbox{}", r"\topmarks3") + r"\hbox{}\penalty-10000 ",
            &["", "a"],
        ),
        (
            "firstmarks of the next page",
            page(r"\marks\n{a}\hbox{}", r"\firstmarks3") + r"\hbox{}\penalty-10000 ",
            &["", "a"],
        ),
        ("a page of rows", page(r"\halign{#\cr\marks\n{a}\cr}", r"\firstmarks3"), &["", "a"]),
        ("a page of rows, class known", page(r"\halign{#\cr\marks3{a}\cr}", r"\botmarks3"), &["a"]),
    ];
    texts_stay_possible(r"\vsize=100pt \countdef\n=20 \n=\pdfuniformdeviate 4 ", &rows);
}

/// Intuition: the rows of an `\halign` on the page are boxes on it (tex.web § 812), so they freeze the page goal and
/// a forced break after them fires the output routine. An alignment with no row and no box starts no page, and one
/// in a `\vbox` is not on the page. Each row: the list, the pages pdfTeX fires, `\pagegoal` after the list.
#[test]
fn the_rows_of_an_alignment_start_the_page() {
    const EMPTY: &str = "16383.99998pt";
    let rows = [
        ("a row", r"\halign{#\cr x\cr}", "1", "100.0pt"),
        ("an empty row", r"\halign{#\cr\cr}", "1", "100.0pt"),
        ("a box between rows", r"\halign{#\cr\noalign{\hbox{}}}", "1", "100.0pt"),
        ("a rule between rows", r"\halign{#\cr\noalign{\hrule}}", "1", "100.0pt"),
        ("no row", r"\halign{#\cr}", "0", EMPTY),
        ("a kern between rows", r"\halign{#\cr\noalign{\kern2pt}}", "0", EMPTY),
        ("glue between rows", r"\halign{#\cr\noalign{\vskip2pt\vfil}}", "0", EMPTY),
        ("an empty group between rows", r"\halign{#\cr\noalign{}}", "0", EMPTY),
        ("in a vbox", r"\setbox1\vbox{\halign{#\cr x\cr}}", "0", EMPTY),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |&(_, list, pages, goal)| {
            let source = format!(
                r"\vsize=100pt \count1=0 \output={{\global\advance\count1 by 1 \setbox0\box255 \deadcycles=0 }}{list}\edef\G{{\the\pagegoal}}\penalty-10000 \edef\N{{\the\count1}}"
            );
            let analysis = analyze_plain(&source);
            let got = ["N", "G"].map(|name| crate::support::last_body(&analysis, name));
            (got != [pages, goal]).then(|| format!("{got:?}, expected {:?}", [pages, goal]))
        },
    );
}

/// Intuition: a forced break between the rows of an `\halign` ends the page once the alignment is on it (tex.web
/// §§ 812, 1005). It ends no page that holds nothing yet, and the rows after it begin the next page. Each row: the
/// list, the pages fired by a last forced break, and the text of the first page's marks.
#[test]
fn a_forced_break_between_rows_ends_the_page() {
    let rows = [
        ("a row before", r"\halign{#\cr\marks3{a}\cr\noalign{\penalty-10000}}", "1", "a"),
        ("a row on each side", r"\halign{#\cr\marks3{a}\cr\noalign{\penalty-10000}\marks3{b}\cr}", "2", "a"),
        ("a row after", r"\halign{#\cr\noalign{\penalty-10000}\marks3{a}\cr}", "1", "a"),
        (
            "two breaks, one after glue",
            r"\halign{#\cr\marks3{a}\cr\noalign{\penalty-10000}\cr\noalign{\vskip1pt\penalty-10000}\cr}",
            "3",
            "a",
        ),
        ("a page begun before", r"\marks3{a}\hbox{}\halign{#\cr\noalign{\penalty-10000}\cr}", "2", "a"),
        ("in a vbox", r"\marks3{a}\vbox{\halign{#\cr\cr\noalign{\penalty-10000}\cr}}", "1", "a"),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |&(_, list, pages, first)| {
            let source = format!(
                r"\vsize=100pt \count1=0 \output={{\global\advance\count1 by 1 \ifnum\count1=1 \xdef\R{{\firstmarks3}}\fi\setbox0\box255 \deadcycles=0 }}{list}\penalty-10000 \edef\N{{\the\count1}}\def\W{{{first}}}\ifx\R\W\def\Hit{{}}\fi"
            );
            let analysis = analyze_plain(&source);
            let got = crate::support::last_body(&analysis, "N");
            let hit = crate::support::maybe_defined(&analysis, "Hit");
            (got != pages || !hit).then(|| format!("{got} pages, mark {first} possible: {hit}"))
        },
    );
}

/// Intuition: whatever a paragraph holds, it adds a line to the page (tex.web § 1096), and a display adds its box
/// (§ 1200), so a forced break after it ends a page. Only an empty paragraph adds none. Each row: the list, the pages.
#[test]
fn every_line_reaches_the_page() {
    let rows = [
        ("an indentation", r"\indent\par", "1"),
        ("glue", r"\noindent\hskip1pt\par", "1"),
        ("a kern", r"\noindent\kern0pt\par", "1"),
        ("a penalty", r"\noindent\penalty0\par", "1"),
        ("a whatsit", r"\noindent\write16{}\par", "1"),
        ("a mark", r"\noindent\mark{a}\par", "1"),
        ("an insert", r"\noindent\insert5{}\par", "1"),
        ("a display", r"$$ $$\par", "1"),
        ("nothing", r"\noindent\par", "0"),
        ("in a vbox", r"\setbox1\vbox{\noindent\hskip1pt\par}", "0"),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |&(_, list, pages)| {
            let source = format!(
                r"\vsize=100pt \hsize=50pt \count1=0 \output={{\global\advance\count1 by 1 \setbox0\box255 \deadcycles=0 }}{list}\penalty-10000 \edef\N{{\the\count1}}"
            );
            let got = crate::support::last_body(&analyze_plain(&source), "N");
            (got != pages).then(|| format!("{got} pages, pdfTeX {pages}"))
        },
    );
}

/// Intuition: the first box on a page freezes its goal and largest depth (tex.web § 987): `\vsize` and `\maxdepth`
/// set later are the next page's. Only `\pagegoal=` (§ 1245) and inserts (§ 1009) move the goal of this one, and
/// inserts reach the box of their class when it ends (§ 1018). Each row: the page, what `\R` is, read in the output
/// routine.
#[test]
fn a_page_keeps_the_goal_it_began_with() {
    const PUT: &str = r"\count5=1000 \skip5=2pt \dimen5=99pt ";
    let rows = [
        ("a later \\vsize", String::from(r"\hbox{}\vsize=80pt "), r"\the\ht255", "50.0pt"),
        ("a later \\maxdepth", String::from(r"\hbox{}\maxdepth=1pt \hrule height1pt depth3pt"), r"\the\dp255", "3.0pt"),
        ("a goal assigned", String::from(r"\hbox{}\pagegoal=70pt \hbox{}"), r"\the\ht255", "70.0pt"),
        ("a goal assigned too early", String::from(r"\pagegoal=70pt \hbox{}"), r"\the\ht255", "50.0pt"),
        ("the next page", String::from(r"\hbox{}\penalty-10000 \vsize=80pt \hbox{}"), r"\the\ht255", "80.0pt"),
        (
            "an insert's box",
            format!(r"{PUT}\hbox{{}}\insert5{{\hrule height4pt}}"),
            r"\ifvoid5 void\else full\fi",
            "full",
        ),
        ("no insert", format!(r"{PUT}\hbox{{}}"), r"\ifvoid5 void\else full\fi", "void"),
        (
            "an insert held",
            format!(r"{PUT}\holdinginserts=1 \hbox{{}}\insert5{{\hrule height4pt}}"),
            r"\ifvoid5 void\else full\fi",
            "void",
        ),
        ("the goal in the routine", String::from(r"\hbox{}\vsize=80pt "), r"\the\pagegoal", "50.0pt"),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |(_, page, probe, want)| {
            let source = format!(
                r"\vsize=50pt \maxdepth=5pt \output={{\xdef\R{{{probe}}}\setbox0\box255 \setbox0\box5 \deadcycles=0 }}{page}\penalty-10000 \relax"
            );
            let got = crate::support::last_body(&analyze_plain(&source), "R");
            (got != *want).then(|| format!("{got}, pdfTeX {want}"))
        },
    );
}

/// Intuition: an insert takes its size and its class's `\skip` off the page goal (tex.web § 1009), so the page is
/// lower than `\vsize`. pdfTeX: 44.0pt. satex said 50.0pt.
#[test]
fn an_insert_lowers_the_page() {
    let source = r"\count5=1000 \skip5=2pt \dimen5=99pt \vsize=50pt \output={\xdef\R{\the\ht255}\setbox0\box255 \setbox0\box5 \deadcycles=0 }\hbox{}\insert5{\hrule height4pt}\penalty-10000
        \def\W{44.0pt}\ifx\R\W\def\Hit{}\fi";
    assert!(crate::support::maybe_defined(&analyze_plain(source), "Hit"));
}

/// Intuition: an insert taller than its class's `\dimen` is split (tex.web § 1010), and the rest is on the next page. So
/// the box is not surely void there, though the page has no insert of its own, and `\end` may find one page more. One
/// that fits leaves it void. Each row: the insert, and what pdfTeX's `\box5` is on the second page.
#[test]
fn a_split_insert_goes_on_on_the_next_page() {
    let rows = [
        ("fits", r"\hrule height4pt\penalty0 \hrule height4pt", "void"),
        ("is split", r"\hrule height40pt\penalty0 \hrule height40pt", "full"),
        ("has no break", r"\hrule height80pt", "void"),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |&(_, insert, second)| {
            let source = format!(
                r"\count5=1000 \dimen5=50pt \vsize=500pt \output={{\xdef\R{{\ifvoid5 void\else full\fi}}\setbox0\box255 \setbox0\box5 \deadcycles=0 }}\hbox{{}}\insert5{{{insert}}}\penalty-10000 \hbox{{}}\penalty-10000 \def\W{{{second}}}\ifx\R\W\def\Hit{{}}\fi"
            );
            (!crate::support::maybe_defined(&analyze_plain(&source), "Hit")).then(|| format!("not {second}"))
        },
    );
}

/// Intuition: what an output routine puts back is the next page (tex.web § 1026), so with a forced break in it the
/// routine runs over the same material until it stops. A routine that never stops ends at `\maxdeadcycles` (§ 1024).
/// Each row: the routine, its runs, and the width of the last `\box255`.
#[test]
fn an_output_routine_that_puts_its_page_back_runs_again() {
    let rows = [
        ("three times", r"\unvbox255 \ifnum\count1<3 \penalty-10000 \fi\deadcycles=0 ", "3"),
        ("many times", r"\unvbox255 \ifnum\count1<9 \penalty-10000 \fi\deadcycles=0 ", "9"),
        ("with a box more", r"\unvbox255 \ifnum\count1<4 \hbox{}\penalty-10000 \fi\deadcycles=0 ", "4"),
        ("until the dead cycles run out", r"\unvbox255 \penalty-10000 ", "5"),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |&(_, routine, runs)| {
            let source = format!(
                r"\maxdeadcycles=5 \count1=0 \vsize=100pt \output={{\global\advance\count1 by 1 \xdef\W{{\the\wd255}}{routine}}}\hbox to7pt{{}}\penalty-10000 \edef\N{{\the\count1}}"
            );
            let analysis = analyze_plain(&source);
            let got = ["N", "W"].map(|name| crate::support::last_body(&analysis, name));
            (got != [runs, "7.0pt"]).then(|| format!("{got:?}, pdfTeX {runs} runs, 7.0pt"))
        },
    );
}

/// Intuition: a forced break takes the page up to it (tex.web § 1005), and what a `\vadjust` has behind it is the next
/// page, with its own size (§ 889). Bug pinned: that stood there as an empty box, so the next page was too short for sure.
/// Each row: the pages and the second `\box255`'s natural height, as pdfTeX has it.
#[test]
fn the_adjusts_behind_a_forced_break_are_the_next_page() {
    let rows = [
        ("a box", r"\hbox{}\penalty-10000 \vbox to20pt{}", "20.0pt"),
        ("two boxes", r"\hbox{}\penalty-10000 \vbox to20pt{}\prevdepth=-1000pt \vbox to3pt{}", "23.0pt"),
        ("an adjusted box", r"\noindent\vadjust{\penalty-10000 \vbox to20pt{}}\par", "20.0pt"),
        ("behind a word", r"\noindent a\vadjust{\penalty-10000 \vbox to20pt{}}\par", "20.0pt"),
        ("in a sentence", r"\noindent a\vadjust{\penalty-10000 \vbox to20pt{}} b\par", "20.0pt"),
        ("two adjusts", r"\noindent a\vadjust{\penalty-10000 }b\vadjust{\vbox to20pt{}}\par", "20.0pt"),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |&(_, page, want)| {
            let source = format!(
                r"\topskip=0pt \vsize=100pt \hsize=50pt \parindent=0pt \count1=0 \output={{\global\advance\count1 by 1 \deadcycles=0 \ifnum\count1=1 \setbox0\box255 \else\setbox0\vbox{{\unvbox255 }}\xdef\N{{\the\ht0}}\fi}}{page}\penalty-10000 "
            );
            let got = crate::support::last_body(&analyze_plain(&source), "N");
            (got != want).then(|| format!("{got}, pdfTeX {want}"))
        },
    );
}

/// Intuition: `\end` first empties the page (tex.web § 1054), so the output routine runs once more where anything is
/// on it, and not at all on an empty one. Each row: the document's last page, the routine's runs.
#[test]
fn the_end_empties_the_page() {
    let rows = [
        ("a box", r"\hbox{}", 1),
        ("a paragraph", r"\indent", 1),
        ("a rule", r"\hrule", 1),
        ("a whatsit", r"\write-1{}", 1),
        ("an insert", r"\insert5{}", 1),
        ("a shipped page", r"\hbox{}\penalty-10000 ", 1),
        ("nothing", "", 0),
        ("discarded glue", r"\vskip1pt\penalty0 ", 0),
        ("glue that ended a paragraph", r"\vskip1pt\par", 0),
        ("waiting glue", r"\vskip1pt ", 1),
        ("a waiting kern after a page", r"\hbox{}\penalty-10000 \kern1pt ", 2),
        (
            "pages kept back",
            r"\maxdeadcycles=9 \output={\immediate\write16{ran}\setbox0\box255 \ifnum\deadcycles>2 \deadcycles=0 \fi}\hbox{}",
            3,
        ),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |&(_, page, runs)| {
            let source =
                format!(r"\vsize=100pt \output={{\immediate\write16{{ran}}\setbox0\box255 \deadcycles=0 }}{page}\end");
            let analysis = analyze_plain(&source);
            let got = analysis.facts.occurrences.iter().filter(|o| o.key.contains("ran")).count();
            (got != runs).then(|| format!("{got} runs, pdfTeX {runs}"))
        },
    );
}

/// Intuition: the space that ends a number is the line's own end (tex.web §§ 443, 348), and TeX reads the next line
/// only when it needs a token of it. So what runs before that still sees the old line.
#[test]
fn a_number_at_the_end_of_a_line_reads_no_further() {
    let rows = [
        (
            "an output routine",
            "\\output={\\xdef\\R{\\the\\inputlineno}\\setbox0\\box255 }\n\\hbox{}\\penalty-10000\n\n",
            "2",
        ),
        ("a delimited argument", "\\def\\a#1 {\\edef\\R{\\the\\inputlineno}}\n\\a x\n\n", "2"),
        ("a token of the next line", "\\count1=5\n\\edef\\R{\\the\\inputlineno}\n", "2"),
        ("a number at its line", "\\count1=5 \\edef\\R{\\the\\inputlineno}\n", "1"),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |&(_, source, line)| {
            let got = crate::support::last_body(&analyze_plain(source), "R");
            (got != line).then(|| format!("line {got}, pdfTeX {line}"))
        },
    );
}

/// Intuition: a list moved into another takes its forced breaks along, whichever way it goes: `\unvbox` (tex.web
/// § 1110), `\noalign` (§ 785), and `\vadjust` behind its line, row or box (§§ 889, 796, 655). They end pages once they
/// reach the page (§ 1005), and only in a box of its own does a break stay behind. Each row: the list, the pages.
#[test]
fn a_forced_break_moves_with_its_list() {
    let rows = [
        ("an adjust in a row", r"\halign{#\cr\vadjust{\penalty-10000}\cr}", "1"),
        ("a row after it", r"\halign{#\cr\vadjust{\penalty-10000}\cr\cr}", "2"),
        ("a box behind it", r"\halign{#\cr\vadjust{\penalty-10000\hbox{}}\cr}", "2"),
        ("two adjusts in a row", r"\halign{#\cr\vadjust{\penalty-10000}\vadjust{\hbox{}\penalty-10000}\cr}", "2"),
        ("an adjust in a box in a row", r"\halign{#\cr\hbox{\vadjust{\penalty-10000}}\cr}", "1"),
        ("an adjust in a line", r"\indent\vadjust{\penalty-10000}\par", "1"),
        ("a box behind it in a line", r"\indent\vadjust{\penalty-10000\hbox{}}\par", "2"),
        ("a line after it", r"\indent\vadjust{\penalty-10000}\penalty-10000 \indent\par", "2"),
        ("in the last line", r"\indent\penalty-10000 \indent\vadjust{\penalty-10000}\par", "1"),
        ("an adjust in a box", r"\hbox{\vadjust{\penalty-10000}}", "1"),
        ("boxes around it", r"\hbox{\vadjust{\hbox{}\penalty-10000\hbox{}}}", "2"),
        ("unvbox", r"\setbox1\vbox{\hbox{}\penalty-10000\hbox{}}\unvbox1 ", "2"),
        ("unvbox, the break last", r"\setbox1\vbox{\hbox{}\penalty-10000}\unvbox1 ", "1"),
        ("unvbox, the break first", r"\setbox1\vbox{\penalty-10000\hbox{}}\unvbox1 ", "1"),
        ("unvbox twice", r"\setbox1\vbox{\hbox{}\penalty-10000\hbox{}}\unvcopy1 \unvbox1 ", "3"),
        (
            "unvbox of a copy",
            r"\setbox1\vbox{\halign{#\cr\cr\noalign{\penalty-10000}\cr}}\setbox2\copy1 \unvbox2 ",
            "2",
        ),
        ("unvbox between rows", r"\setbox1\vbox{\hbox{}\penalty-10000\hbox{}}\halign{#\cr\noalign{\unvbox1}\cr}", "2"),
        ("unvbox in an adjust", r"\setbox1\vbox{\hbox{}\penalty-10000\hbox{}}\indent\vadjust{\unvbox1}\par", "2"),
        ("unvbox in a box", r"\setbox1\vbox{\hbox{}\penalty-10000\hbox{}}\setbox2\vbox{\unvbox1}\unvbox2 ", "2"),
        ("unvbox of rows", r"\setbox1\vbox{\halign{#\cr\cr\noalign{\penalty-10000}\cr}}\unvbox1 ", "2"),
        ("unvbox of lines", r"\setbox1\vbox{\indent\vadjust{\penalty-10000}\par\hbox{}}\unvbox1 ", "2"),
        ("a line behind the break", r"\setbox1\vbox{\hbox{}\penalty-10000\indent\par}\unvbox1 ", "2"),
        ("the box itself", r"\setbox1\vbox{\hbox{}\penalty-10000\hbox{}}\box1 ", "1"),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |&(_, list, pages)| {
            let source = format!(
                r"\vsize=100pt \hsize=50pt \count1=0 \output={{\global\advance\count1 by 1 \setbox0\box255 \deadcycles=0 }}{list}\penalty-10000 \edef\N{{\the\count1}}"
            );
            let got = crate::support::last_body(&analyze_plain(&source), "N");
            (got != pages).then(|| format!("{got} pages, pdfTeX {pages}"))
        },
    );
}

/// Intuition: a forced break ends a page only where a box or rule is on it (tex.web § 1000). A box register that may be
/// void, a list that ends in a paragraph without a line, and what a `\vsplit` leaves decide that as much as `\hbox{}`.
/// Bug pinned: what may have come counted as there, and breaks satex had not recorded were none. Each row lists what
/// pdfTeX gives over the seeds.
#[test]
fn a_break_asks_whether_the_page_holds_a_box() {
    let pages = |list: &str| {
        format!(
            r"\vsize=100pt \hsize=50pt \output={{\global\advance\count7 by1 \setbox0\box255 \deadcycles=0 }}{list}\penalty-10000 \edef\R{{\the\count7}}"
        )
    };
    let rows: [(&str, String, &[&str]); 9] = [
        ("a box that may be void", pages(r"\ifnum\n=0 \setbox1\hbox{}\fi\copy1 "), &["0", "1"]),
        (
            "a vbox that may hold one",
            pages(r"\ifnum\n=0 \setbox1\vbox{\hbox{}}\else\setbox1\vbox{}\fi\unvbox1 "),
            &["0", "1"],
        ),
        (
            "a list that may hold a break",
            pages(
                r"\setbox1\vbox{\hbox{}\ifnum\n=0 \setbox3\vbox{\penalty-10000 \hbox{}}\else\setbox3\vbox{\hbox{}}\fi\unvbox3 }\unvbox1 ",
            ),
            &["1", "2"],
        ),
        (
            "what a split leaves",
            pages(r"\setbox1\vbox{\hbox{}\ifnum\n=0 \penalty-10000 \fi\hbox{}}\setbox2\vsplit1 to 100pt \unvbox1 "),
            &["0", "1"],
        ),
        (
            "breaks behind a split",
            pages(
                r"\setbox1\vbox{\hbox{}\penalty-10000 \hbox{}\penalty-10000 \hbox{}}\setbox2\vsplit1 to 100pt \unvbox1 ",
            ),
            &["2"],
        ),
        (
            "rows behind a split",
            pages(
                r"\setbox1\vbox{\halign{#\cr\cr\noalign{\penalty-10000}\cr\noalign{\penalty-10000}\cr}}\setbox2\vsplit1 to 100pt \unvbox1 ",
            ),
            &["2"],
        ),
        (
            "an empty paragraph behind a break",
            pages(r"\setbox1\vbox{\halign{#\cr\cr\noalign{\penalty-10000}}\noindent\par}\unvbox1 "),
            &["1"],
        ),
        (
            "a paragraph behind a break",
            pages(r"\setbox1\vbox{\halign{#\cr\cr\noalign{\penalty-10000}}\indent\par}\unvbox1 "),
            &["2"],
        ),
        (
            "a routine that puts rows back",
r"\vsize=100pt \def\r{\halign{##\cr\cr\noalign{\penalty-10000}\cr}}\output={\global\advance\count7 by1 \setbox0\box255 \deadcycles=0 \r\gdef\r{}}\hbox{}\penalty-10000 \penalty-10000 \edef\R{\the\count7}".to_string(),
            &["3"],
        ),
    ];
    texts_stay_possible(ZERO_OR_ONE, &rows);
    // An alignment's rows are not recorded, so what a split leaves of them stays open.
    for (name, source, texts) in rows.iter().filter(|r| r.2.len() == 1 && r.0 != "rows behind a split") {
        assert_eq!(
            crate::support::last_body(&analyze_plain(&format!("{ZERO_OR_ONE}{source}")), "R"),
            texts[0],
            "{name}"
        );
    }
}

/// Intuition: `\vadjust` material goes behind its line as it is, with no interline glue (tex.web § 888). Bug pinned: the
/// box between two forced breaks in it took some, so the page an output routine puts back was 12pt too long. pdfTeX: 10.0pt.
#[test]
fn an_adjusted_box_takes_no_interline_glue() {
    let source = r"\vsize=100pt \hsize=50pt \topskip=10pt \parskip=0pt \baselineskip=12pt \output={\global\setbox9\vbox{\unvbox255 }\xdef\R{\the\ht9}\unvbox9 }x\vadjust{\penalty-10004 \vbox{}\penalty-10002 }\par";
    assert_eq!(crate::support::last_body(&analyze_plain(source), "R"), "10.0pt");
}

/// Intuition: an insert takes its size, and the first of its class the class's `\skip`, from the page (tex.web §§ 1009,
/// 1010): a page with a small footnote is far from full. Bug pinned: satex read the bounds of what inserts take as
/// unknown, so any footnote might have filled the page. pdfTeX: 87.0pt.
#[test]
fn a_small_insert_leaves_the_page_its_room() {
    let source = r"\vsize=100pt \skip5=9pt plus4pt \count5=1000 \dimen5=80pt \hbox{}\insert5{\hrule height4pt}\ifdim\pagegoal<87pt \def\Less{}\fi\ifdim\pagegoal>87pt \else\def\Hit{}\fi";
    let analysis = analyze_plain(source);
    assert!(crate::support::undefined(&analysis, "Less"));
    assert!(crate::support::maybe_defined(&analysis, "Hit"));
}

/// Intuition: which box a register holds may depend on the path, and with it how many pages `\unvbox` ends and what a
/// second use writes. Neither path's breaks may be forgotten, however many there are. Bug pinned: two boxes' breaks were
/// joined one by one, so the longer list lost its end, and past seven runs the last one stood for all. A box taken out
/// of a register was not seen as one before a break. Each row lists what pdfTeX gives over the seeds.
#[test]
fn a_joined_box_keeps_the_breaks_of_either() {
    const COUNT: &str = r"\vsize=100pt \hsize=50pt \output={\global\advance\count7 by1 \setbox0\box255 \deadcycles=0 }";
    const NINE: &str = r"\hbox{}\penalty-10001 \hbox{}\penalty-10002 \hbox{}\penalty-10003 \hbox{}\penalty-10004 \hbox{}\penalty-10005 \hbox{}\penalty-10006 \hbox{}\penalty-10007 \hbox{}\penalty-10008 \hbox{}\penalty-10009 ";
    const MANY: &str = r"\hbox{}\penalty-10001 \hbox{}\penalty-10002 \hbox{}\penalty-10003 \hbox{}\penalty-10004 \hbox{}\penalty-10005 \hbox{}\penalty-10006 \hbox{}\penalty-10007 \hbox{}\penalty-10008 \hbox{}\penalty-10009 \hbox{}\penalty-10010 \hbox{}\penalty-10011 \hbox{}\penalty-10012 \hbox{}\penalty-10013 \hbox{}\penalty-10014 \hbox{}\penalty-10015 \hbox{}\penalty-10016 \hbox{}\penalty-10017 ";
    let used = |on_0: &str, on_1: &str| {
        format!(
            r"{COUNT}\ifnum\n=0 \setbox1\vbox{{{on_0}}}\else\setbox1\vbox{{{on_1}}}\fi\unvbox1 \penalty-10000 \edef\R{{\the\count7}}"
        )
    };
    let rows: [(&str, String, &[&str]); 11] = [
        ("one break or two", used(r"\hbox{}\penalty-10000 ", r"\hbox{}\penalty-10000 \hbox{}\penalty-10001 "), &["1", "2"]),
        ("two alike or three", used(r"\hbox{}\penalty-10000 \hbox{}\penalty-10000 ", r"\hbox{}\penalty-10000 \hbox{}\penalty-10000 \hbox{}\penalty-10000 "), &["2", "3"]),
        ("none or two", used(r"\hbox{}", r"\hbox{}\penalty-10000 \hbox{}\penalty-10001 \hbox{}"), &["1", "3"]),
        ("an empty box or one with a break", used("", r"\hbox{}\penalty-10000 "), &["0", "1"]),
        ("a register never set", format!(r"{COUNT}\ifnum\n=0 \setbox1\vbox{{\hbox{{}}\penalty-10000 \hbox{{}}}}\fi\unvbox1 \penalty-10000 \edef\R{{\the\count7}}"), &["0", "2"]),
        ("none or six, the last two like the first", used("", r"\hbox{}\penalty-10001 \hbox{}\penalty-10002 \hbox{}\penalty-10003 \hbox{}\penalty-10004 \hbox{}\penalty-10001 \hbox{}\penalty-10002 "), &["0", "6"]),
        ("one break or nine", used(r"\hbox{}\penalty-10000 ", NINE), &["1", "9"]),
        ("one break or seventeen", used(r"\hbox{}\penalty-10000 ", MANY), &["1", "17"]),
        ("seventeen unlike", format!(r"{COUNT}\setbox1\vbox{{\halign{{#\cr\noalign{{{MANY}}}\cr}}}}\unvbox1 \penalty-10000 \edef\R{{\the\count7}}"), &["18"]),
        ("a box taken out before the break", format!(r"{COUNT}\setbox1\vbox{{\hbox{{}}}}\setbox2\vbox{{\unvbox1 \penalty-10000 }}\unvbox2 \penalty-10000 \edef\R{{\the\count7}}"), &["1"]),
        ("a write in one of two boxes, used twice", r"\immediate\openout3=joined.tex \relax\ifnum\n=0 \setbox0\hbox{\write3{i}}\else\setbox0\hbox{}\fi\shipout\copy0 \shipout\box0 \immediate\closeout3 \openin4=joined.tex \relax\endlinechar=-1 \def\R{}\def\z{\ifeof4 \else\read4 to\A \edef\R{\R\A}\expandafter\z\fi}\z".into(), &["", "ii"]),
    ];
    texts_stay_possible(ZERO_OR_ONE, &rows);
    // One break or thirty-four: more ways than satex follows, and it says so.
    let analysis =
        analyze_plain(&format!("{ZERO_OR_ONE}{}", used(r"\hbox{}\penalty-10000 ", &format!("{MANY}{MANY}"))));
    assert!(analysis.facts.diagnostics.iter().any(|d| d.code == "page-breaks-cut"));
}

/// Intuition: a penalty nobody knows may force a break or not, so both page counts are possible, on the page and
/// between rows. pdfTeX gives 1 or 2 with the number, which is 0 or -10000.
#[test]
fn an_unknown_penalty_may_end_the_page() {
    let rows = [
        ("on the page", r"\hbox{}\penalty\count9 \hbox{}"),
        ("between rows", r"\halign{#\cr\cr\noalign{\penalty\count9 }\cr}"),
        ("in an unvboxed box", r"\setbox1\vbox{\hbox{}\penalty\count9 \hbox{}}\unvbox1 "),
        ("in an adjust", r"\indent\vadjust{\penalty\count9 \hbox{}}\par"),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |&(_, list)| {
            let source = format!(
                r"\vsize=100pt \hsize=50pt \count1=0 \output={{\global\advance\count1 by 1 \setbox0\box255 \deadcycles=0 }}\count9=\pdfuniformdeviate 2 \relax\multiply\count9 by-10000 {list}\penalty-10000 \ifnum\count1=1 \def\One{{}}\fi\ifnum\count1=2 \def\Two{{}}\fi"
            );
            let analysis = analyze_plain(&source);
            let missed: Vec<_> =
                ["One", "Two"].into_iter().filter(|n| !crate::support::maybe_defined(&analysis, n)).collect();
            (!missed.is_empty()).then(|| format!("ruled out {missed:?}"))
        },
    );
}

/// Intuition: `\nullfont` has no character and only zero parameters (tex.web § 552), so text set in it measures nothing,
/// whatever it is. TikZ sets stray text of a picture so. Bug pinned: the font had no metrics, so its text was of
/// unknown size, and one stray word in a `\matrix` left the whole picture's size open. Values from pdfTeX.
#[test]
fn text_in_nullfont_measures_nothing() {
    const FONT: &str = r"\font\rm=cmr10 \rm ";
    let rows = [
        ("a word", r"\nullfont\setbox0\hbox{elm f\-g}\edef\R{\the\wd0,\the\ht0}", "0.0pt,0.0pt"),
        ("around a skip", r"\setbox0\hbox{a\nullfont elm\hskip3pt x\rm b}\edef\R{\the\wd0}", "13.55559pt"),
        ("behind a character", r"\setbox0\hbox{a\nullfont\kern2pt}\edef\R{\the\wd0}", "7.00002pt"),
        (
            "unknown digits",
            r"\nullfont\count1=\pdfuniformdeviate100 \setbox0\hbox{\the\count1}\edef\R{\the\wd0}",
            "0.0pt",
        ),
        ("no node", r"\nullfont\setbox0\hbox{\kern3pt x\xdef\R{\the\lastkern}}", "3.0pt"),
        ("in a cell", r"\nullfont\setbox0\vbox{\halign{#&#\hskip3pt\hfil\cr a&b \cr}}\edef\R{\the\wd0}", "3.0pt"),
        ("an accent", r"\nullfont\setbox0\hbox{\accent18 e}\edef\R{\the\wd0}", "0.0pt"),
        (
            "its tables",
            r"\edef\R{\the\fontdimen2\nullfont,\the\hyphenchar\nullfont,\iffontchar\nullfont65 y\else n\fi}",
            "0.0pt,45,n",
        ),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |&(_, text, want)| {
            let got = crate::support::last_body(&analyze_plain(&format!("{FONT}{text}")), "R");
            (got != want).then(|| format!("{got}, pdfTeX {want}"))
        },
    );
}

/// Intuition: a colour or a `\write` in a line stays in it, and only marks, inserts and `\vadjust` material move out
/// behind it (tex.web § 655), also out of a box that `\unhbox` opened. Bug pinned: the record of a box had one kind for
/// all of them, so a `\special` left it open what a paragraph ends in, `\unskip` after it might take anything, and an
/// inline list with coloured labels made a node's height unknown. Values from pdfTeX.
#[test]
fn a_whatsit_stays_in_its_line() {
    const START: &str = r"\hsize100pt \font\rm=cmr10 \rm \parindent0pt \parfillskip0pt plus1fil ";
    let rows = [
        ("nothing", "", "1,0.0pt", false),
        ("a special", r"\special{q}", "1,0.0pt", false),
        ("a write", r"\write1{q}", "1,0.0pt", false),
        ("a mark", r"\mark{m}", "5,0.0pt", true),
        ("an insert", r"\insert100{}", "4,0.0pt", true),
        ("an adjust", r"\vadjust{\kern1pt}", "12,1.0pt", true),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |&(_, item, want, moves)| {
            let text = format!(
                r"{START}\setbox3\hbox{{{item}x}}\setbox1\vbox{{A\unhbox3\par\xdef\R{{\the\lastnodetype,\the\lastkern}}\unskip}}\edef\H{{\the\ht1}}"
            );
            let analysis = analyze_plain(&text);
            let (got, height) = (crate::support::last_body(&analysis, "R"), crate::support::last_body(&analysis, "H"));
            // satex keeps no record of what moves out of an unboxed list, so it may leave that open
            let open = moves && got.contains("unknown");
            (!open && got != want || !moves && height != "6.83331pt").then(|| format!("{got}, {height}, pdfTeX {want}"))
        },
    );
}

/// Intuition: a forced break ends the list it is in, whatever comes after it, so a split keeps what follows for the
/// next one. A paragraph after the break, or an alignment around it, made the list look free of breaks.
#[test]
fn a_forced_break_is_not_forgotten() {
    let rows = [
        ("before a paragraph and rows", r"\hbox{}\penalty-10000 x\par\halign{#\cr\cr}"),
        ("between rows", r"\halign{#\cr\cr\noalign{\penalty-10000}\cr}"),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |&(_, list)| {
            let source = format!(
                r"\hsize=50pt \vbadness=10000 \splitmaxdepth=16383.99998pt \setbox1\vbox{{{list}}}\setbox2\vsplit1 to 16383.99998pt \ifvoid1 \else\def\Rest{{}}\fi"
            );
            let analysis = analyze_plain(&source);
            (!crate::support::maybe_defined(&analysis, "Rest")).then(|| "the rest was taken for void".into())
        },
    );
}

/// Intuition: an output routine reads the sizes of the page that fired it (tex.web § 421), not those of the empty page
/// that comes next. pdfTeX: a goal of 100.0pt, a total of 2.0pt. satex read `\maxdimen` and 0pt.
#[test]
fn an_output_routine_reads_the_page_that_fired_it() {
    let source = r"\vsize=100pt \topskip=0pt \output={\xdef\G{\the\pagegoal}\xdef\T{\the\pagetotal}\setbox0\box255 \deadcycles=0 }\hrule height2pt\penalty-10000 ";
    let analysis = analyze_plain(source);
    for (name, size) in [("G", "100.0pt"), ("T", "2.0pt")] {
        let read = crate::support::last_definition(&analysis, name);
        assert_eq!(crate::support::last_body(&analysis, name), size, "\\{name}");
        assert!(read.is_some_and(|d| d.certain), "\\{name}");
    }
}

/// One rule of one engine per row: the engine, a source and the `\R` that engine gives (`xetex -ini`, white
/// space ignored).
/// `MATH` and `HYPH` stand for [`MATH`] and [`HYPH`].
struct Rule(&'static str, Engine, &'static str, &'static str);

/// Plain TeX's math fonts, as far as a formula needs them.
const MATH: &str = r"\catcode`\$=3 \font\r=cmr10 \font\i=cmmi10 \font\s=cmsy10 \font\x=cmex10 \textfont0\r\textfont1\i\textfont2\s\scriptfont2\s\scriptscriptfont2\s\textfont3\x\scriptfont3\x\scriptscriptfont3\x";

/// A narrow paragraph in a box, where `abab` breaks once in language 0.
const HYPH: &str = r"\font\r=cmr10 \hyphenchar\r45 \patterns{b1a}\r\setbox0\vbox{\hsize9pt\noindent\hskip0pt";

const RULES: &[Rule] = &[
    // web2c's `scan_file_name` skips `\relax`, § 325's mark is lost where a number backs a token up, `\box` assigns
    // nothing, `\letterspacefont` clamps and names the amount.
    Rule("relax before a name", PdfTeX, r"\openin1 \relax\jobname.none \edef\R{\ifeof1 n\else y\fi}", "n"),
    Rule("noexpand in a dimension", PdfTeX, r"\def\q{1}\dimen8=\noexpand\q pt \edef\R{\the\dimen8}", "1.0pt"),
    Rule(
        "box assigns nothing",
        PdfTeX,
        r"\def\w{\def\x{w}}\def\x{}\setbox7=\hbox{}\afterassignment\w\box7 \edef\R{\x}",
        "",
    ),
    Rule("letterspaced name", PdfTeX, r"\font\f=cmr10 \letterspacefont\g\f 2000 \edef\R{\fontname\g}", "cmr10+1000ls"),
    Rule(
        "letterspaced name while scanned",
        PdfTeX,
        r"\font\f=cmr10 \letterspacefont\g=\f\ifdefined\g\def\R{T}\else\def\R{F}\fi",
        "T",
    ),
    Rule(
        "no axis of a font file",
        XeTeX,
        r#"\font\f="[lmroman10-regular.otf]" \edef\R{\the\XeTeXvariation\f 1 X}"#,
        "01X",
    ),
    Rule("copied font", PdfTeX, r"\font\f=cmr10 \pdfcopyfont\h\f \h\edef\R{\fontname\the\pdfcopyfont}", "cmr10"),
    // A `\valign`'s rows are restricted horizontal, leaders without glue are dropped, a formula ends in a math node, a
    // row follows its interline glue (tex.web § 799).
    Rule("valign between rows", PdfTeX, r"\valign{#\cr\noalign{\ifhmode\gdef\R{h}\else\gdef\R{v}\fi}\cr}", "h"),
    Rule("leaders without glue", PdfTeX, r"\setbox0\hbox{\leaders\hrule width5pt\penalty0 }\edef\R{\the\wd0}", "0.0pt"),
    Rule("math node", PdfTeX, r"MATH \setbox0\hbox{\penalty5 $ $\unpenalty\xdef\R{\the\lastnodetype}}", "10"),
    Rule(
        "interline glue of a row",
        PdfTeX,
        r"\setbox0\vbox{\halign{#\cr\cr\cr}\setbox1\lastbox\xdef\R{\the\lastnodetype}}",
        "11",
    ),
    Rule("nullfont", PdfTeX, r"\setbox0\hbox{\penalty1 x}\setbox0\hbox{\unhbox0 \xdef\R{\the\lastpenalty}}", "1"),
    Rule(
        "line height set",
        PdfTeX,
        r"\font\f=cmr10 \f\hsize=100pt \pdfeachlineheight=20pt \setbox0\vbox{\noindent a\par}\edef\R{\the\ht0}",
        "20.0pt",
    ),
    // etex.ch § 362: `\everyeof` is for a text that ran out, `\endinput` ends it at once. satex added a second `!`.
    Rule("everyeof", PdfTeX, r"\everyeof{!}\edef\R{\scantokens{ab}}", "ab !"),
    Rule(
        "everyeof and endinput",
        PdfTeX,
        r"\everyeof{!}\newlinechar=`\J \edef\R{\scantokens{ab\endinput cJd}\noexpand}",
        "abc",
    ),
    // tex.web § 63: an escape character is any character of the engine. satex stopped at 255 everywhere.
    Rule("escapechar 300", XeTeX, r"\escapechar=300 \edef\R{\string\a|\detokenize{\b}}", "Ĭa|Ĭb"),
    Rule("escapechar 300", LuaTeX, r"\escapechar=300 \edef\R{\string\a|\detokenize{\b}}", "Ĭa|Ĭb"),
    Rule("escapechar 300", PdfTeX, r"\escapechar=300 \edef\R{\string\a|\detokenize{\b}}", "a|b"),
    Rule("no escapechar", XeTeX, "\\escapechar=\"110000 \\edef\\R{\\string\\a}", "a"),
    // tex.web § 358: `\noexpand` stops what expands, all else keeps its meaning. satex took each active character for
    // itself.
    Rule("noexpand, a letter", PdfTeX, r"\catcode`\!=13 \let!=a \edef\R{\if\noexpand!aT\else F\fi}", "T"),
    Rule("noexpand, relax", PdfTeX, r"\catcode`\!=13 \let!\relax \edef\R{\ifcat\noexpand!\relax T\else F\fi}", "T"),
    Rule("noexpand, a macro", PdfTeX, r"\catcode`\!=13 \def!{}\edef\R{\ifcat\noexpand!\relax T\else F\fi}", "F"),
    Rule(
        "noexpand, two that expand",
        PdfTeX,
        r"\catcode`\!=13 \catcode`\?=13 \def!{}\edef\R{\ifcat\noexpand!\noexpand?T\else F\fi}",
        "T",
    ),
    // tex.web §§ 433, 1232: a number out of range is 0, also one known only by its interval. satex kept such a write from
    // entry 0 and gave the category every value.
    Rule(
        "catcode below 0",
        PdfTeX,
        r"\count1=\pdfuniformdeviate5 \advance\count1-9 \catcode`\!=\count1 \edef\R{\the\catcode`\!}",
        "0",
    ),
    Rule(
        "sfcode past the last",
        PdfTeX,
        r"\count1=\pdfuniformdeviate5 \advance\count1 32768 \sfcode`\!=\count1 \edef\R{\the\sfcode`\!}",
        "0",
    ),
    Rule(
        "register below 0",
        PdfTeX,
        r"\count0=7 \count1=\pdfuniformdeviate5 \advance\count1-9 \count\count1=3 \edef\R{\the\count0}",
        "3",
    ),
    // XeTeX's and LuaTeX's "Bad character code" gives character 0, XeTeX's "Invalid code" category 12. satex gave unknown
    // text, without an error.
    Rule("Uchar below 0", XeTeX, r"\edef\a{\Uchar-1 }\edef\R{\expandafter\number\expandafter`\a}", "0"),
    Rule(
        "Uchar past the last",
        LuaTeX,
        "\\edef\\a{\\Uchar\"110000 }\\edef\\R{\\expandafter\\number\\expandafter`\\a}",
        "0",
    ),
    Rule("Ucharcat of no category", XeTeX, r"\edef\a{\Ucharcat65 9 }\edef\R{\expandafter\ifcat\a1o\else n\fi}", "o"),
    Rule("Ucharcat, active", XeTeX, r"\catcode`A=13 \def A{x}\catcode`A=11 \edef\R{\Ucharcat65 13 }", "x"),
    // tex.web §§ 774, 785: what stands first in a row is expanded before the row begins, in the mode of the list around
    // the cells. satex took a `\valign`'s for an `\halign`'s.
    Rule("valign, first token", PdfTeX, r"\setbox0\hbox{\valign{#\cr\ifhmode\gdef\R{h}\else\gdef\R{v}\fi\cr}}", "h"),
    Rule(
        "valign, in the cell",
        PdfTeX,
        r"\setbox0\hbox{\valign{#\cr\relax\ifhmode\gdef\R{h}\else\gdef\R{v}\fi\cr}}",
        "v",
    ),
    Rule(
        "valign, second cell",
        PdfTeX,
        r"\catcode`\&=4 \setbox0\hbox{\valign{#&#\cr&\ifhmode\gdef\R{h}\else\gdef\R{v}\fi\cr}}",
        "v",
    ),
    Rule("halign, first token", PdfTeX, r"\setbox0\vbox{\halign{#\cr\ifhmode\gdef\R{h}\else\gdef\R{v}\fi\cr}}", "v"),
    // tex.web § 1132: a `}` in a cell stands behind a missing `\cr`, which brings the cell's `v` part and `\everycr`.
    // satex closed the alignment without them, and without the error.
    Rule(
        "missing cr, v part",
        PdfTeX,
        r"\count1=0 \setbox0\vbox{\halign{#\global\advance\count1 1 \cr a\cr b}}\edef\R{\the\count1}",
        "2",
    ),
    Rule(
        "missing cr, everycr",
        PdfTeX,
        r"\count1=0 \setbox0\vbox{\everycr{\noalign{\global\advance\count1 1 }}\halign{#\cr a}}\edef\R{\the\count1}",
        "2",
    ),
    Rule(
        "missing cr, omit",
        PdfTeX,
        r"\count1=0 \setbox0\vbox{\halign{#\global\advance\count1 1 \cr\omit a}}\edef\R{\the\count1}",
        "0",
    ),
    Rule(
        "missing cr, brace count off",
        PdfTeX,
        r"\let\bgroup={\count1=0 \setbox0\vbox{\halign{#\global\advance\count1 1 \cr\bgroup a}b}}\edef\R{\the\count1}",
        "1",
    ),
    Rule(
        "missing cr, valign",
        PdfTeX,
        r"\count1=0 \setbox0\hbox{\valign{#\global\advance\count1 1 \cr a}}\edef\R{\the\count1}",
        "1",
    ),
    Rule(
        "missing cr, redefined",
        PdfTeX,
        r"\count1=0 \setbox0\vbox{\halign{#\global\advance\count1 1 \cr\noalign{\gdef\cr{}}a}}\edef\R{\the\count1}",
        "1",
    ),
    // pdfTeX manual, `\pdfprimitive`: the primitive itself. satex's copy was lost where a command is told by its name.
    Rule(
        "pdfprimitive, a parameter",
        PdfTeX,
        r"\def\tolerance{}\pdfprimitive\tolerance=7 \edef\R{\the\pdfprimitive\tolerance}",
        "7",
    ),
    Rule("pdfprimitive, unkern", PdfTeX, r"\setbox0\hbox{\kern3pt\pdfprimitive\unkern}\edef\R{\the\wd0}", "0.0pt"),
    Rule(
        "pdfprimitive, cr",
        PdfTeX,
        r"\count1=0 \setbox0\vbox{\halign{#\global\advance\count1 1 \cr a\pdfprimitive\cr}}\edef\R{\the\count1}",
        "1",
    ),
    // LuaTeX with DVI output reads none of a PDF command's operands (`get_o_mode`): they are text. satex took the box and
    // typeset nothing.
    Rule(
        "saveboxresource, DVI",
        LuaTeX,
        r"\outputmode=0 \setbox1\hbox{\kern5pt}\setbox2\hbox{\saveboxresource1 }\edef\R{\ifvoid1 v\else k\fi\the\lastsavedboxresourceindex}",
        "k0",
    ),
    Rule(
        "pdfextension, DVI",
        LuaTeX,
        r"\outputmode=0 \setbox1\vbox{\pdfextension save\relax\xdef\R{\ifvmode v\else h\fi}\par}",
        "h",
    ),
    Rule(
        "pdfextension, PDF",
        LuaTeX,
        r"\outputmode=1 \setbox1\vbox{\pdfextension save\relax\xdef\R{\ifvmode v\else h\fi}\par}",
        "v",
    ),
    Rule("pdffeedback, DVI", LuaTeX, r"\outputmode=0 \edef\R{[\pdffeedback lastobj]}", "[lastobj]"),
    // LuaTeX manual, `\lastnamedcs`: the name the last test found, one expansion away.
    Rule("lastnamedcs", LuaTeX, r"\def\q{q}\ifcsname q\endcsname\fi\edef\R{\expandafter\string\lastnamedcs}", r"\q"),
    // pdftex.web `scan_action`: a tagged PDF's bookmarks name a structure destination before the page's. satex did not
    // know it, and took all that followed for the bookmark's title.
    Rule(
        "goto struct",
        PdfTeX,
        r"\pdfoutput=1 \pdfoutline goto struct name{s} name{a} count 2 {T}\pdfoutline goto struct num 3 page 1{/Fit}{T}\pdfoutline goto file{f} struct{s} name{a} newwindow{T}\def\R{on}",
        "on",
    ),
    Rule("goto struct", LuaTeX, r"\outputmode=1 \pdfextension outline goto struct name{s} name{a}{T}\def\R{on}", "on"),
    // tex.web § 288: the first use of `\mag` fixes it. satex took each new one.
    Rule("mag", PdfTeX, r"\mag=2000 \dimen0=1truept \edef\R{\the\dimen0,\the\mag}", "0.5pt,2000"),
    Rule("mag, used", PdfTeX, r"\dimen0=1truept \mag=2000 \dimen0=1truept \edef\R{\the\dimen0,\the\mag}", "1.0pt,1000"),
    Rule("mag, illegal", PdfTeX, r"\mag=-1 \dimen0=1truept \edef\R{\the\dimen0,\the\mag}", "1.0pt,1000"),
    Rule(
        "mag, shipped",
        XeTeX,
        r"\shipout\hbox{}\mag=2000 \dimen0=1truept \edef\R{\the\dimen0,\the\mag}",
        "1.0pt,1000",
    ),
    Rule("mag, void", XeTeX, r"\shipout\box9 \mag=2000 \dimen0=1truept \edef\R{\the\dimen0,\the\mag}", "0.5pt,2000"),
    // tex.web § 1196: `\mathsurround` is read before the formula's group is undone.
    Rule(
        "mathsurround in the formula",
        PdfTeX,
        r"MATH \setbox0\hbox{$a\mathsurround=5pt$}\edef\R{\the\wd0}",
        "15.28589pt",
    ),
    Rule(
        "mathsurround taken back",
        PdfTeX,
        r"MATH \setbox0\hbox{\mathsurround=5pt$a\mathsurround=0pt$}\edef\R{\the\wd0}",
        "5.28589pt",
    ),
    Rule("family changed first", PdfTeX, r"MATH \setbox0\hbox{$\textfont1\r ab$}\edef\R{\the\wd0}", "10.55559pt"),
    // tex.web §§ 1091, 1034, 1376: the breaker takes the language and `\hyphenmin`s from the list. satex read what they
    // are at `\par`.
    Rule("language after the word", PdfTeX, r"HYPH abab\language1\par\xdef\R{\the\prevgraf}}", "2"),
    Rule(
        "language before the paragraph",
        PdfTeX,
        r"HYPH}\language1\setbox0\vbox{\hsize9pt\noindent\hskip0pt abab\language0\par\xdef\R{\the\prevgraf}}",
        "1",
    ),
    Rule("hyphenmin after the word", PdfTeX, r"HYPH abab\lefthyphenmin9\par\xdef\R{\the\prevgraf}}", "2"),
    Rule(
        "hyphenmin before the paragraph",
        PdfTeX,
        r"\lefthyphenmin9 HYPH abab\lefthyphenmin0\par\xdef\R{\the\prevgraf}}",
        "1",
    ),
    // tex.web § 666: `hpack` puts a rule at the end of an overfull box, which `\unhbox` finds. satex left it out.
    Rule(
        "overfull rule",
        PdfTeX,
        r"\overfullrule5pt\setbox1\hbox to1pt{\kern9pt}\setbox2\hbox{\unhbox1\xdef\R{\the\lastnodetype}}\edef\R{\R,\the\wd2}",
        "3,14.0pt",
    ),
    Rule(
        "overfull rule of a line",
        PdfTeX,
        r"\overfullrule5pt\hsize1pt\setbox0\vbox{\noindent\vrule width9pt\par\setbox1\lastbox\global\setbox2\hbox{\unhbox1}}\edef\R{\the\wd2}",
        "14.0pt",
    ),
    Rule(
        "no rule within hfuzz",
        PdfTeX,
        r"\hfuzz8pt\overfullrule5pt\setbox1\hbox to1pt{\kern9pt}\setbox2\hbox{\unhbox1}\edef\R{\the\wd2}",
        "9.0pt",
    ),
    // tex.web § 656: the glue totals are 32-bit words. satex summed past them and gave badness 4.
    Rule(
        "stretch past a word",
        PdfTeX,
        r"\setbox0\hbox to16383pt{\hskip0pt plus16383pt\hskip0pt plus16383pt\hskip0pt plus16383pt}\edef\R{\the\badness}",
        "10000",
    ),
    // xetex.web § 352: two to six carets, as many digits as carets. satex knew four and six.
    Rule(
        "odd carets",
        XeTeX,
        r"\edef\R{\number`^^^041 ,\number`^^^^^00041 ,\number`^^5e^^^0041 ,\number`^^5e^^^041 }",
        "65,65,65,30^041",
    ),
    // LuaTeX, textoken.w: a `^^^^` without its digits is an error, and in a name read again as `^^`.
    Rule("lacking digits", LuaTeX, r"\def\aA{name}\edef\R{\a^^^^41\number`^^^^41 }", "name30^41"),
    // XeTeX looks for `\newlinechar` among UTF-16 units.
    Rule(
        "newlinechar past U+FFFF",
        XeTeX,
        "\\newlinechar\"1F600 \\endlinechar46 \\edef\\R{\\scantokens{a\u{1F600}b\\noexpand}}",
        "a\u{1F600}b.",
    ),
    // LuaTeX shares no font: each `\font` loads its own, with its own parameters.
    Rule(
        "a font loaded twice",
        LuaTeX,
        r"\font\r=cmr10 \font\s=cmr10 \fontdimen2\r=9pt\edef\R{\ifx\r\s same\else apart\fi\the\fontdimen2\s}",
        "apart3.33333pt",
    ),
    Rule(
        "a font shared",
        PdfTeX,
        r"\font\r=cmr10 \font\s=cmr10 \fontdimen2\r=9pt\edef\R{\ifx\r\s same\else apart\fi\the\fontdimen2\s}",
        "same9.0pt",
    ),
];

/// Rows whose value satex may leave open: `\R` of the engine must be among what it holds possible.
const OPEN_RULES: &[Rule] = &[
    // The name an undecided `\ifcsname` found, as expl3's `\cs_if_exist_use:c` reads it: satex gave a nameless one.
    Rule(
        "lastnamedcs of a name one path defines",
        LuaTeX,
        r"\ifnum\uniformdeviate2=0 \def\q{q}\fi\def\R{none}\ifcsname q\endcsname\edef\R{\lastnamedcs}\fi",
        "q",
    ),
    // LuaTeX: `\lastnamedcs` after a name the table lacks is a nameless undefined one. satex gave the name, as sure.
    Rule(
        "lastnamedcs of no name",
        LuaTeX,
        r"\ifcsname q\endcsname\fi\edef\R{\expandafter\string\lastnamedcs}\edef\b{\string\q}\edef\R{\ifx\R\b s\else o\fi}",
        "o",
    ),
    // tex.web §§ 655, 796, 889: a mark, an insertion and `\vadjust` material follow the line, the row or the box they
    // came with, so that is not the list's last item. satex read the box, as sure.
    Rule(
        "adjusted penalty",
        PdfTeX,
        r"\setbox0\vbox{\noindent\hbox{}\vadjust{\penalty-9999}\par\xdef\R{\the\lastpenalty}}",
        "-9999",
    ),
    Rule(
        "adjusted kern",
        PdfTeX,
        r"\setbox0\vbox{\noindent\hbox{}\vadjust{\kern7pt}\par\xdef\R{\the\lastkern}}",
        "7.0pt",
    ),
    Rule(
        "adjusted glue",
        PdfTeX,
        r"\setbox0\vbox{\noindent\hbox{}\vadjust{\vskip7pt}\par\xdef\R{\the\lastskip}}",
        "7.0pt",
    ),
    Rule("mark", PdfTeX, r"\setbox0\vbox{\noindent\hbox{}\mark{x}\par\xdef\R{\the\lastnodetype}}", "5"),
    Rule(
        "mark, lastbox",
        PdfTeX,
        r"\setbox0\vbox{\noindent\hbox{}\mark{x}\par\global\setbox1\lastbox}\edef\R{\ifvoid1 void\else box\fi}",
        "void",
    ),
    Rule("insertion", PdfTeX, r"\setbox0\vbox{\noindent\hbox{}\insert9{\hbox{}}\par\xdef\R{\the\lastnodetype}}", "4"),
    Rule(
        "unhbox",
        PdfTeX,
        r"\setbox0\vbox{\setbox2\hbox{\vadjust{\kern7pt}}\noindent\unhbox2\par\xdef\R{\the\lastkern}}",
        "7.0pt",
    ),
    Rule("row", PdfTeX, r"\setbox0\vbox{\halign{#\cr\vadjust{\kern7pt}\cr}\xdef\R{\the\lastkern}}", "7.0pt"),
    Rule("row, mark", PdfTeX, r"\setbox0\vbox{\halign{#\cr\mark{x}\cr}\xdef\R{\the\lastnodetype}}", "5"),
    Rule("hbox, mark", PdfTeX, r"\setbox0\vbox{\hbox{\mark{x}}\xdef\R{\the\lastnodetype}}", "5"),
    Rule(
        "hbox, mark, lastbox",
        PdfTeX,
        r"\setbox0\vbox{\hbox{\mark{x}}\global\setbox1\lastbox}\edef\R{\ifvoid1 void\else box\fi}",
        "void",
    ),
    // tex.web §§ 1194-1196: the formula is set at its end, with the family fonts of then. satex set each character with
    // the font it met, and read `\mathsurround` once the group was undone.
    Rule("family changed at the end", PdfTeX, r"MATH \setbox0\hbox{$ab\textfont1\r$}\edef\R{\the\wd0}", "10.55559pt"),
    Rule(
        "family changed in a group",
        PdfTeX,
        r"MATH \setbox0\hbox{${\textfont1\r ab}ab$}\edef\R{\the\wd0}",
        "19.15509pt",
    ),
    // tex.web § 1034: a word in another language, after which `\par` finds the first one back.
    Rule("language of one word", PdfTeX, r"HYPH abab {\language1 abab} abab\par\xdef\R{\the\prevgraf}}", "5"),
    Rule("language back at the end", PdfTeX, r"HYPH {\language1 abab} abab\par\xdef\R{\the\prevgraf}}", "3"),
    // tex.web § 1010: an insert that does not fit is split, for a price.
    Rule(
        "insertpenalties",
        PdfTeX,
        r"\vsize99pt\maxdepth9pt\vrule height9pt\par\insert9{\hrule height9pt\kern9pt}\penalty0\xdef\R{\the\insertpenalties}",
        "-10000",
    ),
    // XeTeX reference, "Encodings": from the next line on. satex went on in UTF-8, as sure.
    Rule("inputencoding", XeTeX, "\\XeTeXinputencoding \"bytes\"\n\\edef\\R{\\number`\u{E9} }", "195\u{A9} "),
    Rule("inputnormalization", XeTeX, "\\XeTeXinputnormalization1\n\\edef\\R{\\number`e\u{301} }", "233"),
];

/// Intuition: engines differ by single rules, and a rule ported from memory is wrong in a corner no document shows at
/// once. Each row is a corner satex had wrong, stated as sure, beside the plain case it must keep.
#[test]
fn single_engine_rules() {
    crate::support::table(
        RULES,
        |r| r.0,
        |rule| {
            let analysis = run_rule(rule, "")?;
            let bodies = |s: &str| s.split_whitespace().collect::<String>();
            let (got, expected) = (bodies(&crate::support::last_body(&analysis, "R")), bodies(rule.3));
            let certain = crate::support::last_definition(&analysis, "R").is_some_and(|d| d.certain);
            (got != expected || !certain).then(|| format!("{:?}: {got:?}, expected {expected:?}", rule.1))
        },
    );
}

/// [`single_engine_rules`] where satex may leave the value open: the engine's is among what it holds possible.
#[test]
fn single_engine_rules_left_open() {
    crate::support::table(
        OPEN_RULES,
        |r| r.0,
        |rule| {
            let expected = rule.3;
            let asks = format!(
                r"\edef\W{{\detokenize{{{expected}}}}}\edef\R{{\detokenize\expandafter{{\R}}}}\ifx\R\W\def\Hit{{}}\fi"
            );
            let analysis = run_rule(rule, &asks)?;
            (!crate::support::maybe_defined(&analysis, "Hit")).then(|| {
                format!("{:?}: {expected:?} is ruled out, \\R is {:?}", rule.1, crate::support::body(&analysis, "R"))
            })
        },
    );
}

/// The run of a row, `then` after it. `None` where its fonts are not installed.
fn run_rule(&Rule(_, engine, source, _): &Rule, then: &str) -> Option<satex::analysis::machine::Analysis> {
    let source = source.replace("MATH ", MATH).replace("HYPH", HYPH);
    let fonts = source.contains(r"\font");
    if fonts && !crate::support::installed() {
        return None;
    }
    let bare = crate::support::bare();
    let texmf = if fonts { Default::default() } else { bare.texmf.clone() };
    let cfg = Config { engine: Some(engine), kernel: Some(Kernel::None), texmf, ..bare };
    Some(Machine::analyze(&format!("{}{source}{then}", crate::support::PRELUDE), None, &cfg))
}

/// Intuition: a file that ends inside a nested scan ends that scan only (tex.web § 362 closes the file, then
/// inserts `}`). The bug pinned: a second `}` also ended the `\edef` around the `\input`, which leaked its group.
#[test]
fn a_file_ending_inside_a_nested_scan_leaves_the_outer_one() {
    let dir = crate::support::scratch_dir(std::env::temp_dir().join(format!("satex-file-end-{}", std::process::id())));
    std::fs::write(dir.join("end.tex"), r"\detokenize%").unwrap();
    let source = format!("{}\\edef\\R{{[\\input end {{a}}]}}", crate::support::PRELUDE);
    let cfg = Config { kernel: Some(Kernel::None), ..crate::support::bare() };
    let analysis = Machine::analyze(&source, Some(&dir.join("doc.tex")), &cfg);
    assert_eq!(crate::support::last_body(&analysis, "R"), "[{a}]");
}

/// Intuition: `\the\everypar` of a loop that ran any number of times may hold any code, so a run past it assumed
/// something. The row was an imprecision, and `satex lint` called the run complete.
#[test]
fn an_unknown_token_list_that_runs_is_an_assumption() {
    let source = r"\count1=\pdfuniformdeviate 1000 \def\r#1{\ifnum#1<\count1 \everypar\expandafter{\the\everypar\csname x#1\endcsname}\expandafter\r\expandafter{\the\numexpr#1+1\relax}\fi}\r{0}\noindent x";
    let analysis = analyze_plain(source);
    let rows: Vec<_> =
        (analysis.facts.diagnostics.iter()).filter(|d| satex::analysis::facts::NOT_RUN.contains(&d.code)).collect();
    assert!(!rows.is_empty() && rows.iter().all(|d| d.rest().is_some()), "{:?}", analysis.facts.diagnostics);
}

/// Code a cut or a join did not follow. Each row prints one of the given texts in pdfTeX, by the seed, and satex gives
/// all of them or a wider text.
#[test]
fn what_a_cut_or_a_join_drops_is_not_forgotten() {
    // A recursion `\r` to 58 rounds or none, which runs `run` in round 40: past the cut.
    let deep = |run: &str, rest: &str| {
        format!(
            r"\count1=\pdfuniformdeviate 2 \multiply\count1 by 58 \def\r#1{{\ifnum#1=40 {run}\fi\ifnum#1<\count1 \expandafter\r\expandafter{{\the\numexpr#1+1\relax}}\fi}}{rest}"
        )
    };
    let down =
        r"\def\r#1{\ifnum#1>0 \expandafter\r\expandafter{\the\numexpr#1-1\expandafter}\fi}\expandafter\r\expandafter";
    // `body` in each pass, before `\o` takes the pass's number.
    let kept = |body: &str, last: &str| {
        format!(
            r"\count1=\pdfuniformdeviate 1000 \def\o{{2000}}\def\z{{}}\def\r#1{{{body}\edef\o{{#1}}\ifnum#1>0 \expandafter\r\expandafter{{\the\numexpr#1-1\expandafter}}\fi}}\expandafter\r\expandafter{{\the\count1}}\edef\R{{{last}}}"
        )
    };
    let rows = [
        // The number the recursion counts down is not the register it began with: its last value, 0, was that of both.
        (format!(r"\countdef\K=1 \K=\pdfuniformdeviate 5 \relax {down}{{\the\K}}\edef\R{{\the\K}}"), ["0", "4"]),
        (
            format!(
                r"\count1=\pdfuniformdeviate 5 \edef\o{{\the\count1}}{down}{{\o}}\edef\R{{\ifnum\o=0 z\else n\fi}}"
            ),
            ["z", "n"],
        ),
        // Two arms of an `\edef` end in a `}`, each its own: joined around it, one arm ran as the other.
        (
            r"\def\o#1{\gdef\zz{o#1}}\edef\y{\ifnum\pdfuniformdeviate 2=0 \noexpand\o{a}\else\xdef\noexpand\zz{b}\fi}\y\edef\R{\zz}"
                .into(),
            ["b", "oa"],
        ),
        // An `\output` one path sets runs there (tex.web § 1025). It was called unknown and left out.
        (
            r"\ifnum\pdfuniformdeviate 2=0 \output={\global\count7=9 \setbox0\box255 }\fi\hbox{}\penalty-10000 \edef\R{\ifnum\count7=0 z\else n\fi}"
                .into(),
            ["z", "n"],
        ),
        // What a cut drops from an `\edef` runs where the text does, after what stands between.
        (deep(r"\count7=5 ", r"\edef\t{\r{0}}\count7=0 \t\edef\R{\ifnum\count7=0 z\else n\fi}"), ["z", "n"]),
        (deep(r"\noexpand\gdef\noexpand\late{2}", r"\edef\t{\r{0}}\def\late{1}\t\edef\R{\late}"), ["1", "2"]),
        // So it does where a join left the macro that holds it one of two, and where another macro calls it.
        (
            deep(
                r"\noexpand\gdef\noexpand\late{2}",
                r"\edef\t{\r{0}}\ifnum\pdfuniformdeviate 2=0 \def\t{}\fi\def\late{1}\t\edef\R{\late}",
            ),
            ["1", "2"],
        ),
        (
            deep(
                r"\noexpand\gdef\noexpand\late{2}",
                r"\edef\t{\r{0}}\def\u{\t}\ifnum\pdfuniformdeviate 2=0 \def\u{\relax}\fi\def\late{1}\u\edef\R{\late}",
            ),
            ["1", "2"],
        ),
        // Two such texts look alike where they are read, in arms of one test and copied on: neither is lost.
        (
            deep(r"\noexpand\gdef\noexpand\late{2}", r"\edef\t{\r{0}}\let\s\r\def\late{1}\edef\q{\s{0}}\t\edef\R{\late}"),
            ["1", "2"],
        ),
        (
            deep(
                r"\noexpand\gdef\noexpand\late{2}",
                r"\ifnum\pdfuniformdeviate 2=0 \edef\t{\r{0}}\else\def\t{}\fi\def\late{1}\t\edef\R{\late}",
            ),
            ["1", "2"],
        ),
        (
            deep(
                r"\noexpand\gdef\noexpand\late{2}",
                r"\edef\t{\r{0}}\edef\u{\unexpanded\expandafter{\t}}\def\late{1}\u\edef\R{\late}",
            ),
            ["1", "2"],
        ),
        // A macro holds the number of the pass before: the loop's number, one more, may be the same token but not the
        // same value. Counted down from up to 999: the two never agree and differ by one.
        (kept(r"\ifnum\o=#1 \def\z{eq}\else\def\z{ne}\fi", r"\z"), ["ne", "ne"]),
        (kept(r"\ifnum\o>#1 \def\z{gt}\else\def\z{le}\fi", r"\z"), ["gt", "gt"]),
        (kept(r"\ifnum\o<1500 \ifnum\o=#1 \def\z{eq}\else\def\z{ne}\fi\fi", r"\z"), ["ne", ""]),
        (kept(r"\edef\n{#1}\ifx\o\n \def\z{eq}\else\def\z{ne}\fi", r"\z"), ["ne", "ne"]),
        (kept(r"\let\p\o", r"\ifx\p\o e\else d\fi"), ["d", "d"]),
    ];
    // Where a LaTeX document begins, the paths have joined: `\t` is one of two macros, and its call does not split.
    let latex = format!(
        "\\documentclass{{article}}\n{}\n\\begin{{document}}\n{}\n\\end{{document}}\n",
        deep(r"\noexpand\gdef\noexpand\late{2}", r"\ifnum\pdfuniformdeviate 2=0 \edef\t{\r{0}}\else\def\t{}\fi"),
        r"\def\late{1}\t\edef\R{\late}"
    );
    let rows = rows.map(|(code, texts)| (crate::support::analyze_plain(&code), code, texts));
    let document = (crate::support::installed()).then(|| (crate::support::analyze_latex(&latex), latex, ["1", "2"]));
    for (analysis, code, texts) in rows.into_iter().chain(document) {
        let def = crate::support::last_definition(&analysis, "R").expect("\\R is defined");
        let bodies = crate::support::site_bodies(&analysis, def);
        let wide = bodies.iter().any(|b| b.contains('\u{2}'));
        assert!(wide || texts.iter().all(|t| bodies.iter().any(|b| b == t)), "{code}: {bodies:?}");
    }
}

/// Intuition: a group's end keeps what `\global` wrote (tex.web § 283). Where only some paths wrote globally, or one of
/// several registers was, or `\globaldefs` is unknown, both the written and the saved value may be there after the group.
/// Fault pinned: the save was always restored, or never. Each row lists what pdfTeX gives over the seeds.
#[test]
fn a_write_that_may_be_global_may_outlast_its_group() {
    let rows: [(&str, String, &[&str]); 17] = [
        (
            "a global write on one path",
            r"\count1=1 {\count1=2 \ifnum\n=0 \global\count1=3 \fi}\edef\R{\the\count1}".into(),
            &["1", "3"],
        ),
        (
            "a local write after it",
            r"\count1=1 {\count1=2 \ifnum\n=0 \global\count1=3 \fi\count1=4 }\edef\R{\the\count1}".into(),
            &["1", "3"],
        ),
        (
            "two groups",
            r"\count1=1 {{\count1=2 \ifnum\n=0 \global\count1=3 \fi}\xdef\R{\the\count1}}".into(),
            &["1", "3"],
        ),
        (
            "a group per level",
            r"\count1=1 {\count1=2 {\count1=3 \ifnum\n=0 \global\count1=4 \fi}\xdef\R{\the\count1}}".into(),
            &["2", "4"],
        ),
        (
            "a name without a meaning outside",
            r"{\def\a{2}\ifnum\n=0 \gdef\a{3}\fi}\edef\R{\ifdefined\a\a\else u\fi}".into(),
            &["3", "u"],
        ),
        (
            "in a macro run in the group",
            r"\def\s{\ifnum\n=0 \global\count1=2 \fi}\begingroup\count1=1 \s\endgroup\edef\R{\the\count1}".into(),
            &["0", "2"],
        ),
        (
            "in a macro run again and again",
            r"\def\s{\ifnum\n=0 \global\count1=2 \fi}{\count1=1 \s\s\s\s\s}\edef\R{\the\count1}".into(),
            &["0", "2"],
        ),
        (
            "a box changed where it stands",
            r"{\setbox1\hbox{}\ifnum\n=0 \global\setbox1\hbox{}\fi \wd1=9pt}\edef\R{\the\wd1}".into(),
            &["0.0pt", "9.0pt"],
        ),
        (
            "a register behind an unknown number",
            r"{\count4=1 \global\count\numexpr3+\n\relax=7 }\edef\R{\the\count4}".into(),
            &["0", "7"],
        ),
        (r"an unknown \globaldefs", r"\count1=3 {\globaldefs=\n \count1=7 }\edef\R{\the\count1}".into(), &["3", "7"]),
        (
            r"an unknown \globaldefs and \global",
            r"\count1=3 {\globaldefs=-\n \global\count1=7 }\edef\R{\the\count1}".into(),
            &["3", "7"],
        ),
        (r"an unknown \globaldefs in the group", r"\def\a{1}{\globaldefs=\n \def\a{2}\xdef\R{\a}}".into(), &["2"]),
        (
            r"an unknown \globaldefs, a new name",
            r"{\globaldefs=\n \def\a{1}}\edef\R{\ifdefined\a d\else u\fi}".into(),
            &["d", "u"],
        ),
        (
            r"an unknown \globaldefs, a category",
            r"{\globaldefs=\n \catcode`\*=7 }\edef\R{\the\catcode`\*}".into(),
            &["12", "7"],
        ),
        (
            r"an unknown \globaldefs, a box",
            r"{\globaldefs=\n \setbox1\hbox to9pt{}}\edef\R{\the\wd1}".into(),
            &["0.0pt", "9.0pt"],
        ),
        (
            r"\globaldefs known again",
            r"\ifnum\n=0 \globaldefs=1 \fi\globaldefs=0 \def\a{1}{\def\a{2}}\edef\R{\a\the\globaldefs}".into(),
            &["10"],
        ),
        (
            "two texts of one shape",
            r"\ifnum\n=0 \globaldefs=1 \fi\def\a{1}\def\b{5}\edef\R{\ifx\a\b s\else d\fi}".into(),
            &["d"],
        ),
    ];
    texts_stay_possible(ZERO_OR_ONE, &rows);
    // The value the group alone had is gone with it.
    let gone: [(&str, String, &[&str]); 12] = [
        (
            "a global write on one path",
            r"\count1=1 {\count1=2 \ifnum\n=0 \global\count1=3 \fi}\edef\R{\the\count1}".into(),
            &["2"],
        ),
        (
            "a local write after it",
            r"\count1=1 {\count1=2 \ifnum\n=0 \global\count1=3 \fi\count1=4 }\edef\R{\the\count1}".into(),
            &["2", "4"],
        ),
        ("two groups", r"\count1=1 {{\count1=2 \ifnum\n=0 \global\count1=3 \fi}\xdef\R{\the\count1}}".into(), &["2"]),
        (
            "a group per level",
            r"\count1=1 {\count1=2 {\count1=3 \ifnum\n=0 \global\count1=4 \fi}\xdef\R{\the\count1}}".into(),
            &["3"],
        ),
        (
            "a name without a meaning outside",
            r"{\def\a{2}\ifnum\n=0 \gdef\a{3}\fi}\edef\R{\ifdefined\a\a\else u\fi}".into(),
            &["2"],
        ),
        (
            "in a macro run in the group",
            // `\count1` is written outside: a join takes a register one path never wrote for any number.
            r"\def\s{\ifnum\n=0 \global\count1=2 \fi}\count1=0 \begingroup\count1=1 \s\endgroup\edef\R{\the\count1}"
                .into(),
            &["1"],
        ),
        (
            "a register behind an unknown number",
            r"{\count4=1 \global\count\numexpr3+\n\relax=7 }\edef\R{\the\count4}".into(),
            &["1"],
        ),
        (r"an unknown \globaldefs", r"\count1=3 {\globaldefs=\n \count1=7 }\edef\R{\the\count1}".into(), &["5"]),
        (
            r"an unknown \globaldefs and \global",
            r"\count1=3 {\globaldefs=-\n \global\count1=7 }\edef\R{\the\count1}".into(),
            &["5"],
        ),
        (r"an unknown \globaldefs in the group", r"\def\a{1}{\globaldefs=\n \def\a{2}\xdef\R{\a}}".into(), &["1"]),
        (
            r"\globaldefs known again",
            r"\ifnum\n=0 \globaldefs=1 \fi\globaldefs=0 \def\a{1}{\def\a{2}}\edef\R{\a\the\globaldefs}".into(),
            &["20"],
        ),
        (
            "two texts of one shape",
            r"\ifnum\n=0 \globaldefs=1 \fi\def\a{1}\def\b{5}\edef\R{\ifx\a\b s\else d\fi}".into(),
            &["s"],
        ),
    ];
    crate::support::table(
        &gone,
        |r| r.0,
        |(_, source, texts)| {
            let left: Vec<_> = texts.iter().filter(|text| may_be(ZERO_OR_ONE, source, text)).collect();
            (!left.is_empty()).then(|| format!("possible: {left:?}"))
        },
    );
}

/// `\n` is 0 or 1.
const ZERO_OR_ONE: &str = r"\countdef\n=20 \n=\pdfuniformdeviate 2 \relax ";

/// Intuition: `\countdef\c=⟨number⟩` gives a register one more name (tex.web § 1224), whatever is known of the number.
/// Fault pinned: `\c` with an unknown number was a register of its own. Each row lists what pdfTeX gives over the seeds.
#[test]
fn a_register_named_by_an_unknown_number_is_also_a_numbered_one() {
    let rows: [(&str, String, &[&str]); 9] = [
        (
            "written through the name",
            r"\count3=1 \countdef\c=\numexpr3+\n\relax\c=5 \edef\R{\the\count3}".into(),
            &["1", "5"],
        ),
        ("written through the number", r"\countdef\c=\numexpr3+\n\relax\count3=5 \edef\R{\the\c}".into(), &["0", "5"]),
        (
            "advanced",
            r"\count3=1 \countdef\c=\numexpr3+\n\relax\advance\c by 4 \edef\R{\the\count3}".into(),
            &["1", "5"],
        ),
        (
            "a number written in a group",
            r"\countdef\c=\numexpr3+\n\relax{\c=1 \global\count3=5 }\edef\R{\the\c}".into(),
            &["0", "5"],
        ),
        ("a copy of the name", r"\countdef\c=\numexpr3+\n\relax\let\d\c\d=5 \edef\R{\the\c}".into(), &["5"]),
        (
            "two such names",
            r"\countdef\c=\numexpr3+\n\relax\countdef\d=\numexpr3+\n\relax\c=5 \edef\R{\the\d}".into(),
            &["5"],
        ),
        (
            "a dimension",
            r"\dimen3=1pt \dimendef\c=\numexpr3+\n\relax\c=5pt \edef\R{\the\dimen3}".into(),
            &["1.0pt", "5.0pt"],
        ),
        ("a token list", r"\toks3={a}\toksdef\c=\numexpr3+\n\relax\c={b}\edef\R{\the\toks3}".into(), &["a", "b"]),
        (
            "one meaning or two",
            r"\countdef\c=\numexpr3+\n\relax\countdef\d=3 \edef\R{\ifx\c\d s\else d\fi}".into(),
            &["s", "d"],
        ),
    ];
    texts_stay_possible(ZERO_OR_ONE, &rows);
}

/// Intuition: `\newcount\a \let\b\a` gives one new register two names (tex.web § 1221), also where the allocation
/// counter is not known. Fault pinned: from the `\let` on, a write through either name was a write to any register the
/// counter allows. So pgf's scratch counts took LaTeX's `\m@ne` with them once the counter was open. Each row lists what
/// pdfTeX gives over the seeds, then what it never gives.
#[test]
fn a_copy_of_an_allocated_register_is_that_register_and_no_other() {
    let setup = format!(
        r"{ZERO_OR_ONE}\countdef\allocationnumber=21 \def\new#1{{\global\advance\count10 by1 \allocationnumber\count10 \global\countdef#1=\allocationnumber}}\count10=22 \ifnum\n=0 \advance\count10 by1 \fi"
    );
    let rows: [(&str, String, &[&str], &[&str]); 9] = [
        (
            "a copy of one of two numbers",
            r"\count9=1 \countdef\a=\numexpr3+\n\relax\let\b\a\b=5 \edef\R{\the\count9,\the\a}".into(),
            &["1,5"],
            &["5,5"],
        ),
        ("written by the copy", r"\new\a\let\b\a\a=1 \b=5 \edef\R{\the\a}".into(), &["5"], &["0", "1"]),
        ("read by the copy", r"\new\a\let\b\a\b=1 \advance\a by4 \edef\R{\the\b}".into(), &["5"], &["1", "4"]),
        ("a copy in a group", r"\new\a\a=1 {\let\b\a\b=5 }\edef\R{\the\a}".into(), &["1"], &["5"]),
        ("written from it with \\global", r"\new\a\a=1 {\let\b\a\global\b=5 }\edef\R{\the\a}".into(), &["5"], &["1"]),
        ("the first name taken again", r"\new\a\let\b\a\new\a\a=7 \b=5 \edef\R{\the\a}".into(), &["7"], &["5"]),
        ("and the second", r"\new\a\let\b\a\new\b\a=7 \b=5 \edef\R{\the\a}".into(), &["7"], &["5"]),
        (
            "a copy of one of two",
            r"\new\a\new\c\ifnum\n=0 \let\b\a\else\let\b\c\fi\a=0 \c=0 \b=5 \edef\R{\the\a,\the\c}".into(),
            &["5,0", "0,5"],
            &["1,1"],
        ),
        (
            "one of two read by the copy",
            r"\new\a\new\c\ifnum\n=0 \let\b\a\else\let\b\c\fi\a=0 \c=0 \a=5 \edef\R{\the\b}".into(),
            &["0", "5"],
            &["1"],
        ),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |(_, source, given, never)| {
            let missed: Vec<_> = given.iter().filter(|text| !may_be(&setup, source, text)).collect();
            let left: Vec<_> = never.iter().filter(|text| may_be(&setup, source, text)).collect();
            (!missed.is_empty() || !left.is_empty()).then(|| format!("ruled out {missed:?}, possible {left:?}"))
        },
    );
}

/// Intuition: after an undecided conditional the list, the formula and the files are those of one path or the other.
/// Fault pinned: a join kept one path's (no mark, no script, a break, a line, a file), so what the other gave was ruled
/// out. Each row lists what pdfTeX gives over the seeds.
#[test]
fn a_join_keeps_what_either_path_typeset() {
    const MARK: &str = r"\output={\xdef\R{\botmark}\setbox0\box255 \deadcycles=0 }";
    const MATH: &str = r"\catcode`\$=3 \font\f=cmr10 \font\g=cmmi10 \font\h=cmsy10 \font\i=cmex10 \textfont0=\f\scriptfont0=\f\textfont1=\g\scriptfont1=\g\textfont2=\h\scriptfont2=\h\textfont3=\i\scriptfont3=\i\scriptscriptfont2=\h\scriptscriptfont3=\i\catcode`\^=7 \catcode`\_=8 ";
    const FIRST_OR_SECOND: &str =
        r"\def\a#1#2{#1}\def\b#1#2{#2}\def\c{\ifnum\n=0 \expandafter\a\else\expandafter\b\fi}";
    let rows: [(&str, String, &[&str]); 14] = [
        ("a mark on one path after another", format!(r"{MARK}\hbox{{}}\mark{{a}}\ifnum\n=0 \mark{{m}}\fi\hbox{{}}\penalty-10000 "), &["a", "m"]),
        ("a mark on one path", format!(r"{MARK}\hbox{{}}\ifnum\n=0 \mark{{m}}\fi\hbox{{}}\penalty-10000 "), &["", "m"]),
        ("a mark after such ones", format!(r"{MARK}\hbox{{}}\ifnum\n=0 \mark{{m}}\fi\hbox{{}}\setbox1\vbox{{\mark{{b}}}}\penalty-10000 "), &["", "m"]),
        ("a script above or below", format!(r"{MATH}\setbox0\hbox{{$a\ifnum\n=0 ^\else_\fi b$}}\edef\R{{\ifdim\dp0>0pt b\else a\fi}}"), &["a", "b"]),
        ("a script on one path", format!(r"{MATH}\setbox0\hbox{{$a\ifnum\n=0 ^\fi b$}}\edef\R{{\ifdim\ht0>7.5pt a\else o\fi}}"), &["a", "o"]),
        ("a script on one of two boxes", format!(r"{MATH}\setbox0\hbox{{$\ifnum\n=0 \hbox{{}}\else\hbox{{\vrule height20pt}}\fi^b$}}\edef\R{{\ifdim\ht0>15pt h\else l\fi}}"), &["h", "l"]),
        ("a break under a line on one path", r"\vsize=100pt \output={\global\count7=1 \setbox0\box255 \deadcycles=0 }\noindent\hbox{}\ifnum\n=0 \vadjust{\penalty-10000 }\fi\hbox{}\par\edef\R{\the\count7}".into(), &["0", "1"]),
        ("two breaks, one on one path", r"\vsize=100pt \output={\global\advance\count7 by1 \setbox0\box255 \deadcycles=0 }\noindent\hbox{}\vadjust{\penalty-10000 }\ifnum\n=0 \vadjust{\hbox{}\penalty-10001 }\fi\par\edef\R{\the\count7}".into(), &["1", "2"]),
        ("a paragraph that may not be there", r"\ifnum\n=0 \noindent\hbox{}\fi\par\edef\R{\ifdim\prevdepth<0pt n\else l\fi}".into(), &["l", "n"]),
        ("the same in a box", r"\setbox0\vtop{\ifnum\n=0 \noindent\hbox{}\fi\par\hrule height5pt}\edef\R{\the\ht0}".into(), &["0.0pt", "5.0pt"]),
        ("a file one path wrote", r"\ifnum\n=0 \immediate\openout3=onepath \immediate\write3{x}\immediate\closeout3 \fi\openin3=onepath \edef\R{\ifeof3 n\else f\fi}".into(), &["f", "n"]),
        // Both paths stand before the same `}`, which ends another box on each.
        ("boxes for two registers", format!(r"{FIRST_OR_SECOND}\c{{\setbox1\hbox to3pt{{\relax}}}}{{\setbox0\hbox to5pt{{\relax}}}}\edef\R{{\the\wd0,\the\wd1}}"), &["0.0pt,3.0pt", "5.0pt,0.0pt"]),
        ("a box for the list or a register", format!(r"{FIRST_OR_SECOND}\c{{\hbox to3pt{{\relax}}}}{{\setbox0\hbox to5pt{{\relax}}}}\edef\R{{\the\wd0}}"), &["0.0pt", "5.0pt"]),
        ("two kinds of box", format!(r"{FIRST_OR_SECOND}\c{{\setbox0\vtop{{\hrule height2pt\hrule height3pt\relax}}}}{{\setbox0\vbox{{\hrule height2pt\hrule height3pt\relax}}}}\edef\R{{\the\ht0}}"), &["2.0pt", "5.0pt"]),
    ];
    texts_stay_possible(ZERO_OR_ONE, &rows);
}

/// Intuition: a `\vtop` is as high as its first item where that is a box or rule, else 0pt (tex.web § 1087), a penalty
/// or mark included. Unboxing nothing or taking the item off again leaves the next one first.
/// Fault pinned: a penalty or mark did not count as an item, and a list that may be empty counted as one of height 0,
/// so the next box's height was ruled out. Each row lists what pdfTeX gives over the seeds. Heights are in sp.
#[test]
fn a_vtop_is_as_high_as_the_item_that_is_first() {
    let rule = r"\hrule height5pt";
    let rows = [
        ("a penalty first", format!(r"\setbox0\vtop{{\penalty0{rule}}}"), &["0"][..]),
        ("a mark first", format!(r"\setbox0\vtop{{\mark{{x}}{rule}}}"), &["0"]),
        ("a penalty taken off", format!(r"\setbox0\vtop{{\penalty0\unpenalty{rule}}}"), &["327680"]),
        ("a penalty on one path", format!(r"\setbox0\vtop{{\ifnum\n=0 \penalty0 \fi{rule}}}"), &["0", "327680"]),
        ("a box on one path", format!(r"\setbox0\vtop{{\ifnum\n=0 \hrule height3pt\fi{rule}}}"), &["196608", "327680"]),
        ("nothing unboxed", format!(r"\setbox1\vbox{{}}\setbox0\vtop{{\unvbox1{rule}}}"), &["327680"]),
        (
            "nothing or a rule unboxed",
            format!(r"\setbox1\vbox{{\ifnum\n=0 \hrule height3pt\fi}}\setbox0\vtop{{\unvbox1{rule}}}"),
            &["196608", "327680"],
        ),
    ];
    let rows = rows.map(|(name, source, texts)| (name, format!(r"{source}\edef\R{{\number\ht0}}"), texts));
    texts_stay_possible(ZERO_OR_ONE, &rows);
}

/// Intuition: of a number that may lie outside what TeX takes, the part outside is 0 (tex.web §§ 433-437, 1232), so
/// entry 0 or the value 0 is one of the outcomes.
/// Bug pinned: only the part inside was followed. `\catcode` never became 0 and `\count0` surely kept its number.
#[test]
fn a_number_partly_out_of_range_may_be_zero() {
    let rows: [(&str, String, &[&str]); 4] = [
        (
            "a category",
            r"\n=\pdfuniformdeviate5 \advance\n13 \catcode`\!=\n \edef\R{\the\catcode`\!}".into(),
            &["0", "13", "15"],
        ),
        (
            "a code",
            r"\n=\pdfuniformdeviate5 \advance\n32766 \sfcode`\!=\n \edef\R{\the\sfcode`\!}".into(),
            &["0", "32766"],
        ),
        (
            "a register",
            r"\count0=7 \n=\pdfuniformdeviate5 \advance\n-2 \count\n=3 \edef\R{\the\count0}".into(),
            &["3", "7"],
        ),
        (
            "a character",
            r"\sfcode0=7 \n=\pdfuniformdeviate5 \advance\n254 \sfcode\n=3 \edef\R{\the\sfcode0}".into(),
            &["3", "7"],
        ),
    ];
    texts_stay_possible(ZERO_OR_ONE, &rows);
}
