//! Incremental runs: a run resumed from a checkpoint after an edit says what a full run says
//! ([`satex::analysis::machine::Checkpoints`]).

use crate::support::installed;
use satex::analysis::facts::Code;
use satex::analysis::machine::{Analysis, Checkpoints, Machine};
use satex::engine::builtins::OccKind;
use satex_oracle::mutant::{Class, Doc, Edit, Files, Kind, Mutant, Runner, apply, pick};
use satex_oracle::mutate::Corpus;
use satex_oracle::session::{self, Checked, Session, Tally, at, first_difference, said};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

const MAIN: &str = r"\documentclass{article}
\newcommand\greet[1]{Hello, #1!}
\newcounter{things}
\begin{document}
\section{One}
\greet{world} \stepcounter{things}
Some text -- with a dash.

\input{chapter}

\section{Three}
\ifnum\value{things}>1 many\else few\fi
\begingroup \def\inner{x}\inner \endgroup
\greet{again} \thethings

% Undecided: the run goes on as two paths to the `\fi`.
\ifodd\pdfuniformdeviate 7
Odd branch text.
\def\branch{odd}
\else
Even branch text.
\def\branch{even}
\fi
\branch\ and on.

\section{Four}
Done \undefinedcommand.
\include{appendix}
\end{document}
";

const APPENDIX: &str = r"\section{Appendix}
\greet{appendix}

An appendix line.
Its last line.
";

const CHAPTER: &str = r"\section{Two}
\stepcounter{things}
\renewcommand\greet[1]{Hi, #1.}
\greet{chapter}
More text.

Last line of the chapter.
";

/// Each edit: the file, the text replaced, and its replacement.
const EDITS: &[(&str, &str, &str)] = &[
    // Late in the document: resumes past the input.
    ("main.tex", "Done \\undefinedcommand.", "Done \\undefinedcommand!"),
    // A definition late on that changes what follows.
    ("main.tex", "\\section{Four}", "\\section{Four}\\def\\undefinedcommand{y}"),
    // In the input file.
    ("chapter.tex", "Last line of the chapter.", "Last line of the chapter, \\stepcounter{things}."),
    ("chapter.tex", "{Hi, #1.}", "{Hey, #1.}"),
    // In an included file, which `\include` goes on after.
    ("appendix.tex", "Its last line.", "Its last line, \\greet{edited}."),
    // In the preamble.
    ("main.tex", "{Hello, #1!}", "{Hello there, #1!}"),
    // Where two paths run.
    ("main.tex", "Even branch text.", "Even branch, edited."),
    ("main.tex", "\\def\\branch{odd}", "\\def\\branch{odd}\\def\\other{}"),
    // Back to late, after all of the above.
    ("main.tex", "\\section{Three}", "\\section{Three and a half}"),
];

#[test]
fn a_resumed_run_says_what_a_full_run_says() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("incremental");
    let main = dir.join("main.tex");
    let read = |p: &Path| std::fs::read_to_string(p).unwrap();
    let mut resumed = 0;
    // However many checkpoints stay (`limits.checkpoints`), each one a run resumes from holds.
    // Pins: with more kept, a run resumed where the document begins (`main.tex:4`) said
    // otherwise than a full run after `{Hi, #1.}` became `{Hey, #1.}` in `chapter.tex`.
    for kept in [8, 9, 12, 1000] {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&main, MAIN).unwrap();
        std::fs::write(dir.join("chapter.tex"), CHAPTER).unwrap();
        std::fs::write(dir.join("appendix.tex"), APPENDIX).unwrap();
        let mut cfg = crate::support::config();
        cfg.limits.checkpoints = kept;
        let mut checkpoints = Checkpoints::new(&cfg).every(64);
        let first = checkpoints.analyze(&read(&main), &main);
        let full = Machine::analyze_once(&read(&main), Some(&main), &cfg);
        assert_eq!(first_difference(&said(&first), &said(&full)), None, "the first run");
        for (file, from, to) in EDITS {
            let path = dir.join(file);
            let text = read(&path);
            assert!(text.contains(from), "{from} in {file}");
            std::fs::write(&path, text.replacen(from, to, 1)).unwrap();
            let incremental = checkpoints.analyze(&read(&main), &main);
            resumed += usize::from(kept == 8 && checkpoints.resumed.is_some());
            let full = Machine::analyze_once(&read(&main), Some(&main), &cfg);
            let at = checkpoints.resumed.clone();
            let differs = first_difference(&said(&incremental), &said(&full));
            assert_eq!(differs, None, "{kept} kept: after replacing {from} by {to} in {file}, resumed at {at:?}");
        }
    }
    assert!(resumed >= 5, "only {resumed} runs resumed from a checkpoint");
}

/// A written line that waits for its first command waits in a kept state too: an edit behind the line, before and
/// after the command's definition and the reading, each resumes with it.
#[test]
fn a_run_resumed_past_a_waiting_line_declares_its_key() {
    if !installed() {
        return;
    }
    let mut text = r"\documentclass{article}
\begin{document}
\makeatletter\newwrite\w\immediate\openout\w=\jobname.lst
\newcommand\mylabel[1]{\immediate\write\w{\string\entry{#1}}}
\mylabel{alpha}\immediate\closeout\w

One.

\def\entry#1{\global\@namedef{r@#1}{{1}{1}}}

Two.

\input{\jobname.lst}

Three.

See~\ref{alpha}.
\end{document}
"
    .to_string();
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("incremental-waiting"));
    let main = dir.join("main.tex");
    let cfg = crate::support::config();
    let mut checkpoints = Checkpoints::new(&cfg).every(1);
    for (from, to) in [("One", "One"), ("Three", "Four"), ("Two", "Five"), ("One", "Six")] {
        text = text.replacen(from, to, 1);
        std::fs::write(&main, &text).unwrap();
        let resumed = checkpoints.analyze(&text, &main);
        let full = Machine::analyze_once(&text, Some(&main), &cfg);
        assert_eq!(first_difference(&said(&resumed), &said(&full)), None, "{from} to {to}");
        let label = resumed.facts.occurrences.iter().find(|o| o.kind == OccKind::Label);
        assert_eq!(label.map(|o| &*o.key), Some("alpha"), "{from} to {to}");
    }
}

/// XeTeX reads the lines after `\XeTeXinputencoding` in that encoding, and a file opened under `\XeTeXdefaultencoding`
/// or `\XeTeXinputnormalization` by those. A checkpoint holds the open files, and an edit gives them their new text.
/// Pins: the new text was read as it stands, so `é` typed under `latin1` was character 233, as sure: XeTeX reads 195
/// and 169. An edit whose text reads the same still resumes.
#[test]
fn an_edit_in_text_xetex_reads_otherwise_says_what_a_full_run_says() {
    use satex::project::config::{Engine, Load};
    let dir = crate::support::tmp_root().join("incremental-foreign");
    let work = "\\edef\\y{\\y x}\\def\\z{\\y}\\edef\\w{\\z}\n".repeat(60);
    let first = |c: u32| format!("\\def\\first#1#2\\end{{\\ifnum`#1={c} \\def\\Hit{{}}\\fi}}\\def\\y{{}}\n");
    let own = |how: &str, c: u32| (format!("{}{how}\n{work}\\first ex\\end\n", first(c)), String::new());
    let input = |how: &str, c: u32| (format!("{}{how}\n\\input part\n", first(c)), format!("{work}\\first ex\\end\n"));
    let rows = [
        ("this file's", own("\\XeTeXinputencoding \"latin1\"", 195), "\u{e9}"),
        ("a new file's", input("\\XeTeXdefaultencoding \"latin1\"", 195), "\u{e9}"),
        ("normalized", own("\\XeTeXinputnormalization=1", 233), "e\u{301}"),
        ("a new file normalized", input("\\XeTeXinputnormalization=1", 233), "e\u{301}"),
    ];
    let bare = crate::support::bare();
    let mut cfg = satex::project::config::Config {
        engine: Some(Engine::XeTeX),
        kernel: Some(satex::plugins::Kernel::None),
        load: Load { inputs: true, ..bare.load.clone() },
        ..bare
    };
    cfg.limits.checkpoints = 1000;
    crate::support::table(
        &rows,
        |r| r.0,
        |(_, (main, part), typed)| {
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("main.tex");
            let mut checkpoints = Checkpoints::new(&cfg).every(16);
            let mut run = |to: &str| {
                let edited = |text: &str| text.replace("\\first ex", &format!("\\first {to}"));
                let main = format!("{}{}", crate::support::PRELUDE, edited(main));
                std::fs::write(&path, &main).unwrap();
                std::fs::write(dir.join("part.tex"), edited(part)).unwrap();
                let now = checkpoints.analyze(&main, &path);
                let full = Machine::analyze_once(&main, Some(&path), &cfg);
                let apart = first_difference(&said(&now), &said(&full));
                (now, checkpoints.resumed.clone(), apart)
            };
            run("ex");
            let (_, resumed, plain) = run("ax");
            let (now, _, apart) = run(&format!("{typed}x"));
            let hit = crate::support::maybe_defined(&now, "Hit");
            let right = resumed.is_some() && plain.is_none() && apart.is_none() && hit;
            (!right).then(|| format!("resumed {resumed:?}, plain {plain:?}, typed {apart:?}, may be the byte {hit}"))
        },
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The second run of a build resumes at `\begin{document}`, behind a preamble that says how the file is read. Pins: it
/// read the body as it stands, so every XeLaTeX document with an `.aux` lost its `\XeTeXinputencoding`.
#[test]
fn a_rerun_reads_the_body_as_the_preamble_told_xetex_to() {
    if !installed() || !crate::support::tool_runs("xelatex", &["--version"], &crate::support::tmp_root()) {
        return;
    }
    let dir = crate::support::tmp_root().join("incremental-rerun-foreign");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let text = "\\documentclass{article}\n\\def\\first#1#2\\end{\\ifnum`#1=195 \\gdef\\Hit{}\\fi}\n\
                \\XeTeXinputencoding \"latin1\"\n\\begin{document}\n\\section{One}\\label{one}\n\
                \\first \u{e9}\\end See \\ref{one}.\n\\end{document}\n";
    std::fs::write(&main, text).unwrap();
    let mut cfg = crate::support::config();
    cfg.engine = Some(satex::project::config::Engine::XeTeX);
    let mut checkpoints = Checkpoints::new(&cfg);
    let analysis = Machine::build(&mut checkpoints, text, &main, &cfg, false);
    assert!(analysis.build_runs > 1 && checkpoints.resumed.is_some(), "the build resumed no second run");
    assert!(crate::support::maybe_defined(&analysis, "Hit"), "XeTeX reads the bytes of `\u{e9}`");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A rerun after the `.aux` changed resumes at the line opening the document: the preamble read nothing that changed.
#[test]
fn a_rerun_resumes_where_the_document_begins() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("incremental-rerun");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let text = "\\documentclass{article}\n\\usepackage{xcolor}\n\\begin{document}\n\\tableofcontents\n\\section{One}\\label{one}\nSee \\ref{one}.\n\\end{document}\n";
    std::fs::write(&main, text).unwrap();
    let cfg = crate::support::config();
    let mut checkpoints = Checkpoints::new(&cfg);
    let analysis = Machine::build(&mut checkpoints, text, &main, &cfg, false);
    assert!(analysis.build_runs > 1, "the build ran once");
    let opens = 1 + text.lines().position(|l| l.starts_with("\\begin{document}")).unwrap() as u32;
    assert_eq!(checkpoints.resumed.map(|(_, line)| line), Some(opens), "{} runs", analysis.build_runs);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bug: the rerun that found the first `.aux` resumed at the line's start and ran the whole set-up again, three
/// quarters of the first run's steps. Second bug: the states inside the line were spaced by `limits.checkpoint_steps`
/// alone, which a short document's whole run stays below, so it kept none. The build says the same from another state
/// of the line (`limits.checkpoint_body_share: 1` keeps fewer).
#[test]
fn a_rerun_resumes_inside_the_line_that_reads_the_aux() {
    if !installed() {
        return;
    }
    let dir =
        crate::support::tmp_root().join(format!("incremental-within-{}-{}", std::process::id(), THREAD.with(|t| *t)));
    let text = "\\documentclass{article}\n\\begin{document}\nText.\n\\end{document}\n";
    let build = |share: Option<u64>| {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let main = dir.join("main.tex");
        std::fs::write(&main, text).unwrap();
        let mut cfg = crate::support::config();
        cfg.limits.checkpoint_body_share = share.unwrap_or(cfg.limits.checkpoint_body_share);
        let mut checkpoints = Checkpoints::new(&cfg);
        let a = Machine::build(&mut checkpoints, text, &main, &cfg, false);
        satex::project::overlay::clear();
        (a.build_runs, said_but_steps(&a), graph_and_facts(&a), checkpoints.ran, checkpoints.resumed.map(|r| r.1))
    };
    let (default, sparse) = (build(None), build(Some(1)));
    let _ = std::fs::remove_dir_all(&dir);
    let opens = 1 + text.lines().position(|l| l.starts_with("\\begin{document}")).unwrap() as u32;
    assert_eq!((default.0, sparse.0), (2, 2), "build runs");
    assert_eq!((default.4, sparse.4), (Some(opens), Some(opens)), "the line the rerun resumed in");
    // The line is more than half of the run, so a rerun from its start takes more than half of the steps itself.
    let (own, all) = default.3;
    assert!(own * 2 < all, "the rerun took {own} of {all} steps itself");
    assert!(own < sparse.3.0, "the rerun took {own} steps itself, with fewer states {}", sparse.3.0);
    assert_eq!(first_difference(&default.1, &sparse.1), None);
    assert_eq!(default.2, sparse.2, "graph and facts");
}

/// Bug: a rerun met the last run only at states kept by their spacing and went on from the last of those, so a body
/// shorter than the spacing ran again whole, and of a long one about half.
#[test]
fn a_rerun_skips_a_body_that_reads_nothing_changed() {
    if !installed() {
        return;
    }
    let dir =
        crate::support::tmp_root().join(format!("incremental-body-{}-{}", std::process::id(), THREAD.with(|t| *t)));
    let words = "Words fill this paragraph so that it has a line or two of text.\n\n".repeat(12);
    let counts = r"\makeatletter\providecommand\runs{0}\AtEndDocument{\immediate\write\@auxout{\gdef\string\runs{\the\numexpr\runs+1\relax}}}\makeatother";
    let text = format!("\\documentclass{{article}}\n{counts}\n\\begin{{document}}\n{words}\\end{{document}}\n");
    let build = |rejoin: bool| {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let main = dir.join("main.tex");
        std::fs::write(&main, &text).unwrap();
        let mut cfg = crate::support::config();
        // The third run reads another count than the second, and is the last: the count stays one number.
        (cfg.cache.rejoin, cfg.cache.rejoin_steps, cfg.limits.build_runs) = (rejoin, 0, 3);
        let mut checkpoints = Checkpoints::new(&cfg);
        let a = Machine::build(&mut checkpoints, &text, &main, &cfg, false);
        satex::project::overlay::clear();
        (a.build_runs, said_but_steps(&a), graph_and_facts(&a), checkpoints.skipped)
    };
    let (rejoined, full) = (build(true), build(false));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!((rejoined.0, full.0, full.3), (3, 3, 0), "build runs, and steps a run in full skipped");
    assert!(rejoined.3 > 0, "the third run ran the body again");
    assert_eq!(first_difference(&rejoined.1, &full.1), None);
    assert_eq!(rejoined.2, full.2, "graph and facts");
}

/// A build of a document whose preamble opens and sums a file (a note column's `.slnc`), with `between` on the
/// line before `\begin{document}`, and whose body writes the sum to `\jobname.sum`. Returns what the file held and
/// the steps the last run skipped. The file is read as `a`, then `b` for good: three runs. With `steady` it reads
/// `a` for good: two runs, the second the first to find the file.
fn summed(between: &str, rejoin: bool) -> (Option<String>, u64) {
    summed_as(between, rejoin, false)
}

/// [`summed`], the file `steady` or not.
fn summed_as(between: &str, rejoin: bool, steady: bool) -> (Option<String>, u64) {
    summed_in(between, rejoin, steady, false)
}

/// [`summed_as`], with the sum lines in a file of their own that the main file `\input`s when `inputs`: the
/// `\input` call is open where the build file is read.
fn summed_in(between: &str, rejoin: bool, steady: bool, inputs: bool) -> (Option<String>, u64) {
    let (_, sum, skipped) = summed_build(between, rejoin, steady, inputs);
    (sum, skipped)
}

/// [`summed_in`], with the build itself.
fn summed_build(between: &str, rejoin: bool, steady: bool, inputs: bool) -> (Analysis, Option<String>, u64) {
    let dir = crate::support::tmp_root().join(format!(
        "incremental-rejoin-{steady}-{inputs}-{}-{}",
        between.len(),
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let written = if steady { "a" } else { r"\ifx\noteline\none a\else b\fi" };
    let head = r"\immediate\openin\notes=\jobname.nts
\edef\notesum{\pdfmdfivesum file {\jobname.nts}}
\def\one{1}\relax
\def\two{2}\relax
\def\three{3}\relax
";
    if inputs {
        std::fs::write(dir.join("part.tex"), head).unwrap();
    }
    let head = if inputs { "\\input{part}\n" } else { head };
    let text = format!(
        r"\documentclass{{article}}
\newread\notes
{head}{between}\relax
\begin{{document}}
Text.
\ifeof\notes \def\noteline{{none}}\else \read\notes to\noteline \fi
\newwrite\sumout
\immediate\openout\sumout=\jobname.sum
\immediate\write\sumout{{\notesum:\copied:\noteline}}
\immediate\closeout\sumout
\newwrite\noteout
\immediate\openout\noteout=\jobname.nts
\def\none{{none}}
\immediate\write\noteout{{{written}}}
\immediate\closeout\noteout
\end{{document}}
"
    );
    std::fs::write(&main, &text).unwrap();
    let mut cfg = crate::support::config();
    // A state on every line that ends quiet, all of them kept.
    (cfg.cache.rejoin, cfg.limits.checkpoint_steps, cfg.limits.checkpoints) = (rejoin, 1, 64);
    let mut checkpoints = Checkpoints::new(&cfg);
    let analysis = Machine::build(&mut checkpoints, &text, &main, &cfg, false);
    satex::project::overlay::clear();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(analysis.build_runs > 1, "the build ran once");
    let sum = analysis.written.iter().find(|(name, _)| name.ends_with(".sum")).and_then(|(_, text)| text.clone());
    (analysis, sum, checkpoints.skipped)
}

/// Bug: a thesis ran 150M preamble steps again in runs 2 and 3 (16 s each).
#[test]
fn a_rerun_rejoins_the_last_run_where_the_preamble_left_the_build_file_alone() {
    if !installed() {
        return;
    }
    let alone = r"\def\copied{none}";
    let (sum, most) = summed(alone, true);
    assert!(most > 0, "the rerun ran the preamble again");
    assert_eq!((sum.clone(), 0), summed(alone, false), "a rejoined rerun writes what a full one writes");
    assert!(sum.as_deref().is_some_and(|s| s.trim_end().ends_with(":none:b") && !s.starts_with(':')), "{sum:?}");
    // The line before the document reads the sum: the rerun runs it, and copies this run's sum.
    // It may skip the stretches after (the body's that read nothing of it), not that line.
    let read = r"\edef\copied{\notesum}";
    let (sum, skipped) = summed(read, true);
    assert!(skipped < most, "the rerun skipped a stretch that read the build file's sum");
    assert_eq!((sum, 0), summed(read, false));
}

/// Bug: a package load's end forgot when each definition was last made again, so no rerun rejoined before a load that
/// made one again (a thesis ran 84M steps again in each of its last two runs).
#[test]
fn a_rerun_rejoins_the_last_run_before_a_package_load() {
    if !installed() {
        return;
    }
    let build = |rest: &str, rejoin| {
        let between = format!("\\def\\hold#1{{\\def\\held{{#1}}}}\\hold{{1}}\\def\\copied{{none}}\n{rest}");
        let (a, sum, skipped) = summed_build(&between, rejoin, false, false);
        ((held(&a), said_but_steps(&a), graph_and_facts(&a), sum), skipped)
    };
    let (_, without) = build("", true);
    // Beside the load's own definitions, one of the document's is made again behind it.
    let load = "\\usepackage{xcolor}\n\\hold{2}";
    let ((full, none), (joined, skipped)) = (build(load, false), build(load, true));
    assert_eq!((&joined, 0), (&full, none), "a rejoined rerun says what a full one says");
    assert_eq!(joined.0.last().and_then(|d| d.0.as_deref()), Some("2"));
    assert!(skipped > 2 * without, "the rerun ran the load again: {skipped} steps skipped, {without} without a load");
    // One made again from the build file's sum runs again.
    let read = "\\usepackage{xcolor}\n\\expandafter\\hold\\expandafter{\\notesum}";
    let (joined, fewer) = build(read, true);
    assert!(fewer < skipped, "the rerun skipped a definition that read the sum");
    assert_eq!((joined, 0), build(read, false));
}

/// Bug: only a found file took a number, so the file that appeared shifted every later number and no rerun could rejoin
/// (a thesis ran its whole preamble again in build run 2). The rest of that preamble read a stream, so braces its
/// package caches replayed left `align_state` apart, the first run's call graph had the sum call an unknown name, and a
/// hook naming the sum, or a call's check of its read names, counted it as a use.
#[test]
fn a_rerun_rejoins_the_last_run_after_a_build_file_appeared() {
    if !installed() {
        return;
    }
    let alone = r"\def\copied{none}";
    let (sum, most) = summed_as(alone, true, true);
    assert!(most > 0, "the rerun ran the preamble again");
    assert_eq!((sum.clone(), 0), summed_as(alone, false, true), "a rejoined rerun writes what a full one writes");
    assert!(sum.as_deref().is_some_and(|s| s.trim_end().ends_with(":none:a") && !s.starts_with(':')), "{sum:?}");
    let other =
        r"\newread\other\immediate\openin\other=\jobname.tex \ifeof\other\fi\immediate\closein\other\def\copied{none}";
    let (sum, skipped) = summed_as(other, true, true);
    assert!(skipped > 0, "a rest that reads another stream ran again");
    assert_eq!((sum, 0), summed_as(other, false, true));
    // A definition that names the sum only mentions it, one that expands it reads it.
    let mention = r"\def\later{\notesum}\def\copied{none}";
    let (sum, skipped) = summed_as(mention, true, true);
    assert!(skipped > 0, "a rest that only mentions the sum ran again");
    assert_eq!((sum, 0), summed_as(mention, false, true));
    let expand = r"\edef\later{\notesum}\def\copied{none}";
    let (sum, skipped) = summed_as(expand, true, true);
    assert!(skipped < most, "the rerun skipped a rest that read the sum");
    assert_eq!((sum, 0), summed_as(expand, false, true));
    let same = r"\ifeof\notes\def\copied{none}\else\def\copied{none}\fi";
    let (sum, skipped) = summed_as(same, true, true);
    assert!(skipped < most, "the rerun skipped a rest that tested the build file's stream");
    assert_eq!((sum, 0), summed_as(same, false, true));
}

/// Bug: the open call's read log differed in length by the unknown sum's read, so no rerun rejoined inside an `\input`
/// file or a package that sums a build file.
#[test]
fn a_rerun_rejoins_inside_a_call_that_read_the_build_file() {
    if !installed() {
        return;
    }
    let alone = r"\def\copied{none}";
    let (sum, most) = summed_in(alone, true, true, true);
    assert!(most > 0, "the rerun ran the rest of the call again");
    assert_eq!((sum.clone(), 0), summed_in(alone, false, true, true), "a rejoined rerun writes what a full one writes");
    assert!(sum.as_deref().is_some_and(|s| s.trim_end().ends_with(":none:a") && !s.starts_with(':')), "{sum:?}");
    let expand = r"\edef\later{\notesum}\def\copied{none}";
    let (sum, skipped) = summed_in(expand, true, true, true);
    assert!(skipped < most, "the rerun skipped a rest that read the sum");
    assert_eq!((sum, 0), summed_in(expand, false, true, true));
}

/// A build writing label `two` as `1` once the `.aux` defines `one`, else `0`, and `late` on its middle
/// line, then `\seen` to `\jobname.sum`: three runs, the third reading `two` as `1`. Its last run, the steps
/// that run skipped, and what it wrote to `.sum`.
fn relabeled(late: &str, rejoin: bool) -> (Analysis, u64, Option<String>) {
    labeled(r"\immediate\write\@auxout{\string\newlabel{two}{{\ifx\r@one\undefined 0\else 1\fi}{1}}}", late, rejoin)
}

/// [`relabeled`] with `two` the line that writes label `two`.
fn labeled(two: &str, late: &str, rejoin: bool) -> (Analysis, u64, Option<String>) {
    labeled_in(two, late, rejoin, false)
}

/// [`labeled`], with `wrapped` the paragraphs of a file `\input` reads inside a macro's argument
/// (`\wrapped{...}`), whose expansion stays open over them. Once `.aux` defines `two`, the argument assigns
/// `\count255` before the file: one assignment more under that expansion than in the run before.
/// Every run assigns it again at the end.
fn labeled_in(two: &str, late: &str, rejoin: bool, wrapped: bool) -> (Analysis, u64, Option<String>) {
    // One folder per test thread: builds run at once must not share files, a test's builds must share one.
    let dir = crate::support::tmp_root().join(format!(
        "incremental-relabel-{}-{}-{wrapped}-{}-{}",
        two.len(),
        late.len(),
        std::process::id(),
        THREAD.with(|t| *t)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let lines: Vec<String> = (1..=12).map(|i| format!("Paragraph {i} has words in it.\n")).collect();
    let (head, tail) = lines.split_at(6);
    let body = format!("{}{late}\n{}", head.join("\n"), tail.join("\n"));
    let body = match wrapped {
        true => {
            std::fs::write(dir.join("body.tex"), format!("{body}\\count255=0\n")).unwrap();
            r"\long\def\wrapped#1{#1}\wrapped{\ifx\r@two\undefined\else\count255=1 \fi\input{body}}".to_string()
        }
        false => body,
    };
    let text = format!(
        r"\documentclass{{article}}
\makeatletter
\def\seen{{none}}
\begin{{document}}
{two}
\immediate\write\@auxout{{\string\newlabel{{one}}{{{{1}}{{1}}}}}}
Text.

{body}
\newwrite\sumout
\immediate\openout\sumout=\jobname.sum
\immediate\write\sumout{{\seen}}
\immediate\closeout\sumout
\end{{document}}
"
    );
    std::fs::write(&main, &text).unwrap();
    let mut cfg = labeled_config();
    // A state on every line that ends quiet, all of them kept.
    (cfg.cache.rejoin, cfg.limits.checkpoint_steps, cfg.limits.checkpoints) = (rejoin, 1, 64);
    let mut checkpoints = Checkpoints::new(&cfg);
    let analysis = Machine::build(&mut checkpoints, &text, &main, &cfg, false);
    satex::project::overlay::clear();
    let _ = std::fs::remove_dir_all(&dir);
    let sum = analysis.written.iter().find(|(name, _)| name.ends_with(".sum")).and_then(|(_, text)| text.clone());
    (analysis, checkpoints.skipped, sum)
}

/// The texts of the definitions of `\held` in `a`, and whether each is certain.
fn held(a: &Analysis) -> Vec<(Option<String>, bool)> {
    let name = a.interner.lookup("held").expect("defined");
    let text = |m: &satex::engine::tex::MacroDef| satex::engine::tex::detokenize(&m.replacement_text, &a.interner);
    let sites = a.facts.defs.iter().filter(|d| d.name == name);
    sites.map(|d| (d.mac.as_deref().map(text), d.certain)).collect()
}

/// Bug: a rejoined run kept its own texts per path and went on with the last run's path ids, so a later path had the id
/// of an earlier one and replaced its text. Here the third run meets two more undecided tests than the second did.
#[test]
fn a_rejoined_run_gives_no_path_id_twice() {
    if !installed() {
        return;
    }
    let build = |rejoin| {
        let two = r"\immediate\write\@auxout{\string\newlabel{two}{{\ifx\r@one\undefined 0\else 1\fi}{1}}}
\def\fork#1{\ifodd\pdfuniformdeviate 7 \else{\def\held{#1}}\fi}
\ifx\r@two\undefined\else\ifnum\expandafter\@firstoftwo\r@two=1 \fork{a}\fork{b}\fi\fi\fork{c}";
        labeled(two, r"\ifx\r@two\undefined\fi\fork{d}", rejoin)
    };
    let (full, joined) = (build(false), build(true));
    assert!(joined.1 > 0, "the last run rejoined");
    assert_eq!(held(&joined.0), held(&full.0));
}

/// Bug: a rerun rejoined the last run only in the preamble, so every rerun ran its whole body again (a thesis: 498M
/// steps, 210 s of its second run, the third never reached).
#[test]
fn a_rerun_rejoins_the_last_run_in_the_body_until_it_reads_a_changed_label() {
    if !installed() {
        return;
    }
    let full = |late| {
        let (a, skipped, sum) = relabeled(late, false);
        assert_eq!((a.build_runs, skipped), (3, 0), "without rejoining");
        (said_but_steps(&a), sum)
    };
    let (a, skipped, sum) = relabeled("", true);
    assert_eq!(a.build_runs, 3);
    assert!(skipped > 0, "the rerun ran its body again");
    assert_eq!(sum.as_deref().map(str::trim_end), Some("none"));
    let rejoined = (said_but_steps(&a), sum);
    assert_eq!(first_difference(&rejoined.0, &full("").0), None);
    let late = r"\edef\seen{\r@two}";
    let (a, _, sum) = relabeled(late, true);
    assert_eq!(sum.as_deref().map(str::trim_end), Some("{1}{1}"), "the line that reads the label ran");
    let (said, sum_full) = full(late);
    assert_eq!((first_difference(&said_but_steps(&a), &said), sum), (None, sum_full));
}

/// A report of `\include`d files with sections, labels, references, lists and notes; file 2 writes another
/// number for a label once the `.aux` is there. `read` starts file 3, `after` file 4. Returns the build and
/// the steps its last run skipped.
fn settled_report(files: usize, read: &str, after: &str, rejoin: bool) -> (Analysis, u64) {
    let name = format!(
        "incremental-settled-{files}-{}-{}-{}-{}",
        read.len(),
        after.len(),
        std::process::id(),
        THREAD.with(|t| *t)
    );
    let dir = crate::support::tmp_root().join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for f in 1..=files {
        let next = f % files + 1;
        let part = |i: usize| {
            format!(
                "\\section{{Part {i} of {f}}}\\label{{s:{f}:{i}}}\nSee \\cref{{s:{next}:{i}}} and \\vref{{s:{next}:{i}}}.\\footnote{{Note {i}.}}\n\n\\begin{{itemize}}\\item One\\item \\emph{{Two}}\\end{{itemize}}\n\n"
            )
        };
        let late = match f {
            2 => {
                "\\makeatletter\\expandafter\\ifx\\csname r@s:1:1\\endcsname\\relax\\def\\n{1}\\else\\def\\n{2}\\fi\\immediate\\write\\@auxout{\\string\\newlabel{late}{{\\n}{1}{}{}{}}}\\makeatother\n"
            }
            3 => read,
            4 => after,
            _ => "",
        };
        std::fs::write(dir.join(format!("p{f}.tex")), late.to_string() + &(1..=4).map(part).collect::<String>())
            .unwrap();
    }
    let includes: String = (1..=files).map(|f| format!("\\include{{p{f}}}\n")).collect();
    let text = format!(
        "\\documentclass{{report}}\n\\usepackage{{hyperref,varioref,cleveref}}\n\\begin{{document}}\n\\tableofcontents\n{includes}\\end{{document}}\n"
    );
    let main = dir.join("main.tex");
    std::fs::write(&main, &text).unwrap();
    let mut cfg = crate::support::config();
    (cfg.cache.rejoin, cfg.limits.checkpoint_steps, cfg.limits.checkpoints) = (rejoin, 1, 64);
    let mut checkpoints = Checkpoints::new(&cfg);
    let a = Machine::build(&mut checkpoints, &text, &main, &cfg, false);
    satex::project::overlay::clear();
    let _ = std::fs::remove_dir_all(&dir);
    (a, checkpoints.skipped)
}

/// Bug: only rows that changed past the meeting were looked at, so a definition's final text was the one from before
/// it.
#[test]
fn a_rejoined_run_has_the_latest_text_of_a_definition_made_again() {
    if !installed() {
        return;
    }
    let build = |rejoin| {
        let read = "\\newcommand\\hold[1]{{\\def\\held{#1}}}\\expandafter\\ifx\\csname r@late\\endcsname\\relax\\else\\edef\\n{\\getrefnumber{late}}\\expandafter\\hold\\expandafter{\\n}\\let\\n\\relax\\fi\n\n";
        let (a, _) = settled_report(4, read, "\\hold{1}\n\n", rejoin);
        (held(&a), said_but_steps(&a), graph_and_facts(&a))
    };
    let (full, joined) = (build(false), build(true));
    assert_eq!(full.0.last().and_then(|d| d.0.as_deref()), Some("1"), "{:?}", full.0);
    assert_eq!(joined, full);
}

/// Builds a document in one session with each pair of `places` in turn, some pages apart and after `before`. The second
/// run must meet the first, and each must say what a fresh run says of `\held`.
fn held_after_edits(name: &str, before: &str, places: &[(&str, &str)]) {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("incremental-held-{name}")));
    let main = dir.join("main.tex");
    let filler = "A paragraph of some words that only fills the page.\n\n".repeat(60);
    let cfg = crate::support::config();
    let mut checkpoints = Checkpoints::new(&cfg).every(64);
    for (i, (here, then)) in places.iter().enumerate() {
        let document = format!(
            "\\documentclass{{article}}\n\
             \\def\\hold#1{{{{\\def\\held{{#1}}}}}}\n\
             \\def\\gobble#1{{}}\n\
             \\def\\sure{{\\hold{{0}}}}\n\
             \\def\\none{{\\gobble{{0}}}}\n\
             \\def\\pick#1#2{{\\ifodd\\pdfuniformdeviate 7 \\else#1\\fi#2\\gobble{{x}}}}\n\
             \\begin{{document}}\n\
             First {before}.\n\n{filler}Here {here}.\n\n{filler}Then {then}.\n\n{filler}\
             \\end{{document}}\n"
        );
        std::fs::write(&main, &document).unwrap();
        let a = Machine::build(&mut checkpoints, &document, &main, &cfg, true);
        let met = checkpoints.converged.is_some();
        let full = Machine::build(&mut Checkpoints::new(&cfg), &document, &main, &cfg, true);
        assert_eq!((held(&a), said(&a)), (held(&full), said(&full)), "{name}: run {i}");
        assert!(i != 1 || met, "{name}: the second run ran its rest again");
    }
    satex::project::overlay::clear();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bug: the times of the run before stood in the spliced end, so a definition made before the meeting counted as made
/// after it and kept its old text.
#[test]
fn an_edit_after_a_shortening_edit_gives_a_definition_its_new_text() {
    if !installed() {
        return;
    }
    let long = format!("\\gobble{{{}}}\\hold{{1}}", "x".repeat(2000));
    let places = [(&*long, ""), ("\\gobble{x}\\hold{1}", ""), ("\\gobble{x}\\hold{2}", "")];
    held_after_edits("shorter", "\\hold{0}", &places);
}

/// Bug: a spliced end kept the last run's texts per path, so a definition made on a path counted as made on every one
/// and lost the text the third run gave it before.
#[test]
fn an_edit_before_a_definition_on_a_path_keeps_both_texts() {
    if !installed() {
        return;
    }
    // `\pick` runs its first argument on one of two paths, its second on both.
    let (on_both, on_one) = ("\\pick\\none\\sure", "\\pick\\sure\\none");
    let places = [("\\hold{0}", on_both), ("\\hold{0}", on_one), ("\\hold{9}", on_one)];
    held_after_edits("on-a-path", &format!("{on_one}{on_both}"), &places);
}

/// Bug: a definition the rest made again with the text it had was taken for one the rest left alone.
#[test]
fn an_edit_leaves_a_definition_the_text_a_later_call_repeats() {
    if !installed() {
        return;
    }
    held_after_edits("repeated", "", &[("\\hold{1}", "\\hold{1}"), ("\\hold{2}", "\\hold{1}")]);
}

#[test]
fn an_edit_leaves_a_definition_the_text_a_later_call_gives() {
    if !installed() {
        return;
    }
    held_after_edits("given", "", &[("\\hold{3}", "\\hold{1}"), ("\\hold{2}", "\\hold{1}")]);
}

#[test]
fn an_edit_leaves_the_latest_text_of_a_definition_made_again() {
    if !installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("incremental-held"));
    let main = dir.join("main.tex");
    let filler = "A paragraph of some words that only fills the page.\n\n".repeat(60);
    let text = format!(
        "\\documentclass{{article}}\n\\begin{{document}}\nFirst \\newcommand\\hold[1]{{{{\\def\\held{{#1}}}}}}\\hold{{1}}.\n\n{filler}Then \\hold{{1}}.\n\n{filler}\\end{{document}}\n"
    );
    let cfg = crate::support::config();
    let mut checkpoints = Checkpoints::new(&cfg).every(64);
    std::fs::write(&main, &text).unwrap();
    Machine::build(&mut checkpoints, &text, &main, &cfg, true);
    let edited = text.replacen("\\hold{1}", "\\hold{2}", 1);
    std::fs::write(&main, &edited).unwrap();
    let a = Machine::build(&mut checkpoints, &edited, &main, &cfg, true);
    let full = Machine::build(&mut Checkpoints::new(&cfg), &edited, &main, &cfg, true);
    satex::project::overlay::clear();
    assert_eq!((held(&a), said(&a)), (held(&full), said(&full)));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bug: the count itself was compared, so a thesis's reruns never rejoined ("path state") and each ran its whole body
/// again (370M steps of a 4-run build's last run).
#[test]
fn a_rerun_rejoins_the_last_run_inside_an_argument_that_assigned_more() {
    if !installed() {
        return;
    }
    let two = r"\ifx\r@one\undefined\else\immediate\write\@auxout{\string\newlabel{two}{{1}{1}}}\fi";
    let (full, skipped, sum) = labeled_in(two, "", false, true);
    assert_eq!((full.build_runs, skipped), (3, 0), "without rejoining");
    let (a, skipped, rejoined) = labeled_in(two, "", true, true);
    assert_eq!(a.build_runs, 3);
    assert!(skipped > 0, "the rerun ran its body again");
    assert_eq!((first_difference(&said_but_steps(&a), &said_but_steps(&full)), rejoined), (None, sum));
    assert_eq!(graph_and_facts(&a), graph_and_facts(&full), "the rejoined run's graph and facts are a full run's");
}

/// Bug: states were compared by their counts of vertices and rows ("graph", "facts"), so a thesis whose chapter `.aux`
/// files grew ran its whole body again in build run 3 (500M steps) and never rejoined.
#[test]
fn a_rerun_rejoins_the_last_run_past_an_aux_with_more_lines() {
    if !installed() {
        return;
    }
    let two = r"\ifx\r@one\undefined\else\immediate\write\@auxout{\string\newlabel{two}{{1}{1}}}\fi";
    let (full, skipped, sum) = labeled(two, "", false);
    assert_eq!((full.build_runs, skipped), (3, 0), "without rejoining");
    let (a, skipped, rejoined) = labeled(two, "", true);
    assert_eq!(a.build_runs, 3);
    assert!(skipped > 0, "the rerun ran its body again");
    assert_eq!((first_difference(&said_but_steps(&a), &said_but_steps(&full)), rejoined), (None, sum));
    assert_eq!(graph_and_facts(&a), graph_and_facts(&full), "the rejoined run's graph and facts are a full run's");
}

/// Bug: every label after a line that came or went counted as bound otherwise, so a rerun ran each stretch that reads
/// any label again (a thesis: 445 names where 58 lines changed).
#[test]
fn a_rerun_rejoins_past_a_read_of_a_label_whose_line_only_moved() {
    if !installed() {
        return;
    }
    let two = r"\ifx\r@one\undefined\else\immediate\write\@auxout{\string\newlabel{two}{{1}{1}}}\fi";
    let (_, unread, _) = labeled(two, r"\edef\seen{\jobname}", true);
    let late = r"\edef\seen{\r@one}";
    let (a, skipped, sum) = labeled(two, late, true);
    assert_eq!(a.build_runs, 3);
    assert!(
        skipped + 64 > unread,
        "the rerun ran the read of a label that only moved: {skipped} of {unread} steps skipped"
    );
    let (full, _, sum_full) = labeled(two, late, false);
    assert_eq!((first_difference(&said_but_steps(&a), &said_but_steps(&full)), &sum), (None, &sum_full));
    assert_eq!(sum.as_deref().map(str::trim_end), Some("{1}{1}"));
}

/// Bug: states were compared by page count and vertex counts, so a run that broke one page more before the meet
/// rejoined at no line ("mode or pages", then "graph").
#[test]
fn a_rerun_rejoins_the_last_run_past_a_page_only_it_ships() {
    if !installed() {
        return;
    }
    // Label `two` reads 1 only in run 3: the same code then breaks one page more. Both runs then
    // break the page so far, so they meet with the same page under way. Without an output routine
    // TeX ships each page itself: LaTeX's count of pages shipped stays, and so does the `.aux`.
    let two = r"\immediate\write\@auxout{\string\newlabel{two}{{\ifx\r@one\undefined 0\else 1\fi}{1}}}
\output={}Extra.\par\penalty-\numexpr9999+\expandafter\@firstoftwo\r@two\relax More.\par\penalty-10000";
    let (full, skipped, sum) = labeled(two, "", false);
    assert_eq!((full.build_runs, skipped), (3, 0), "without rejoining");
    let (a, skipped, rejoined) = labeled(two, "", true);
    assert_eq!(a.build_runs, 3);
    assert!(skipped > 0, "the rerun ran its body again");
    assert_eq!((first_difference(&said_but_steps(&a), &said_but_steps(&full)), rejoined), (None, sum));
    assert_eq!(graph_and_facts(&a), graph_and_facts(&full), "the rejoined run's graph and facts are a full run's");
}

/// A run's vertex count, its edges by their ends' sites, and its counts of definitions, expansions and
/// occurrences: what a rerun that rejoined the last one must end with, as a full run does.
fn graph_and_facts(a: &Analysis) -> (usize, std::collections::BTreeSet<String>, [usize; 3]) {
    let counts = [a.facts.defs.len(), a.facts.expansions.len(), a.facts.occurrences.len()];
    (a.graph.len(), crate::package_cache::edges(a), counts)
}

/// Bug: such a file counted as a project text, so a rerun after which only it had changed was taken for an edit: the
/// run ran the old text again to place checkpoints (a thesis: 18.5 s of build run 3) and numbered its lists and names
/// as an edit's run does.
#[test]
fn a_file_the_build_wrote_is_no_edit_of_the_next_run() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("incremental-own-file-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let text = r"\documentclass{article}
\newcount\runs \newwrite\own
\begin{document}
One.

Two.

\InputIfFileExists{\jobname.dat}{}{}
Three.

\advance\runs 1
\immediate\openout\own=\jobname.dat
\immediate\write\own{\global\runs=\the\runs\relax}
\immediate\closeout\own
Four.
\end{document}
";
    std::fs::write(&main, text).unwrap();
    let cfg = crate::support::config();
    let mut checkpoints = Checkpoints::new(&cfg);
    let mut wrote = Vec::new();
    // The third run is the first whose only changed text is the file its build wrote.
    let runs = 3;
    for run in 1..=runs {
        let analysis = checkpoints.analyze(text, &main);
        assert_eq!(checkpoints.placed, 0, "run {run} took the file it wrote itself for an edit");
        // As the build leaves them for its next run.
        for (name, written) in &analysis.written {
            if let Some(written) = written {
                satex::project::overlay::set_written(&dir.join(name), written.clone());
                if name.ends_with(".dat") {
                    wrote.push(written.chars().filter(char::is_ascii_digit).collect::<String>());
                }
            }
        }
    }
    satex::project::overlay::clear();
    let _ = std::fs::remove_dir_all(&dir);
    // The file is read back: each run counts one further.
    assert_eq!(wrote, (1..=runs).map(|n| n.to_string()).collect::<Vec<_>>());
}

/// Bug: a reference stayed undefined in a document that defines its label.
#[test]
fn a_project_changed_between_build_runs_still_reads_the_aux() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-setup-between-runs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let text = "\\documentclass{article}\\begin{document}\\makeatletter\\@ifundefined{r@s}{\\gdef\\U{}}{\\gdef\\D{}}\\makeatother\\section{S}\\label{s}\\end{document}\n";
    std::fs::write(&main, text).unwrap();
    let cfg = crate::support::config();
    let mut checkpoints = Checkpoints::new(&cfg);
    let extra = dir.join("written-by-a-tool.tex");
    checkpoints.between_runs = Some(Box::new(move |_| std::fs::write(&extra, "\\relax\n").unwrap()));
    let analysis = Machine::build(&mut checkpoints, text, &main, &cfg, false);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(analysis.build_runs, 2);
    assert!(
        crate::support::defined(&analysis, "D") && crate::support::undefined(&analysis, "U"),
        "the second run read no label"
    );
}

/// Pins that the build settles and does not flip between page-less and paged numbers (suspected on a thesis whose
/// fourth run was cut by `limits.seconds`).
#[test]
fn floats_numbered_per_page_settle_as_pdflatex_does() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-per-page-floats-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let text = r"\documentclass{article}\usepackage{etoolbox}\makeatletter
\newcounter{fl}\def\curpgnum{0}
\def\countpage{\stepcounter{fl}%
  \expandafter\providecommand\csname pg@\arabic{fl}\endcsname{0}%
  \protected@write\@auxout{}{\csxdef{pg@\arabic{fl}}{\thepage}}%
  \xdef\curpgnum{\csname pg@\arabic{fl}\endcsname}%
  \ifcsname n@\curpgnum\endcsname\else\csxdef{n@\curpgnum}{0}\fi
  \csxdef{n@\curpgnum}{\the\numexpr\csname n@\curpgnum\endcsname+1}%
  \csxdef{c@lb}{\csname n@\curpgnum\endcsname}}
\def\thefigure{\curpgnum/\csname c@lb\endcsname}
\pretocmd\caption{\countpage}{}{}\makeatother
\begin{document}
\begin{figure}[h]\caption{A}\label{a}\end{figure}
\begin{figure}[h]\caption{B}\label{b}\end{figure}
\newpage
\begin{figure}[h]\caption{C}\label{c}\end{figure}
\end{document}
";
    std::fs::write(&main, text).unwrap();
    let cfg = exact_runs(crate::support::config());
    let analysis = Machine::build(&mut Checkpoints::new(&cfg), text, &main, &cfg, false);
    assert_eq!(analysis.build_runs, 3);
    assert!(text_of(&analysis, "r@b").starts_with("{1/2}{1}"), "{}", text_of(&analysis, "r@b"));
    assert!(text_of(&analysis, "r@c").starts_with("{2/1}{2}"), "{}", text_of(&analysis, "r@c"));
    assert!(!widened(&analysis), "a run read a join");
    // The default bound reads the third run exact too: the same three runs.
    let bounded = bounded_build(&dir, text);
    assert_eq!((bounded.build_runs, widened(&bounded), bounded.limits.len()), (3, false, 0), "{:?}", bounded.limits);
    assert!(text_of(&bounded, "r@b").starts_with("{1/2}{1}"), "{}", text_of(&bounded, "r@b"));
}

/// The build of `text` under the default bound on runs, in a folder of its own under `dir`, which it removes.
fn bounded_build(dir: &std::path::Path, text: &str) -> Analysis {
    let main = dir.join("bounded").join("main.tex");
    std::fs::create_dir_all(main.parent().unwrap()).unwrap();
    std::fs::write(&main, text).unwrap();
    let cfg = crate::support::config();
    let bounded = Machine::build(&mut Checkpoints::new(&cfg), text, &main, &cfg, false);
    let _ = std::fs::remove_dir_all(dir);
    bounded
}

/// Bug: any line run 3 changed was joined with run 2's, so a thesis's list of figures read a width of `1<digit>pt` from
/// then on.
#[test]
fn a_line_changed_once_after_the_second_run_stays_exact() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-changed-once-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let text = r"\documentclass{article}\makeatletter
\newdimen\mx
\def\e#1{\setbox0\hbox{#1}\ifdim\wd0>\mx \global\mx\wd0 \fi}
\begin{document}
\InputIfFileExists{\jobname.lst}{}{}
\immediate\write\@auxout{\string\gdef\string\PQ{\the\mx}}
\newwrite\tf@lst\immediate\openout\tf@lst\jobname.lst
\@ifundefined{PQ}{\immediate\write\tf@lst{\string\e{WW1}}}{\immediate\write\tf@lst{\string\e{1}}}
\immediate\closeout\tf@lst
\end{document}
";
    std::fs::write(&main, text).unwrap();
    let cfg = exact_runs(crate::support::config());
    let analysis = Machine::build(&mut Checkpoints::new(&cfg), text, &main, &cfg, false);
    // pdflatex: 0.0pt, 25.55562pt, 5.00002pt, 5.00002pt
    assert_eq!(analysis.build_runs, 4);
    assert_eq!(text_of(&analysis, "PQ"), "5.00002pt");
    assert!(!widened(&analysis), "a run read a join");
    // Under the default bound the fourth run is the last: it reads the width the third run moved as one of
    // unknown digits, ends the build there and says so.
    let bounded = bounded_build(&dir, text);
    assert_eq!((bounded.build_runs, widened(&bounded), bounded.limits.len()), (4, true, 0), "{:?}", bounded.limits);
}

/// A known document is one path however often the editor builds it: the second build reads the files the
/// first left, which hold what it writes.
#[test]
fn a_known_document_built_again_typesets_one_path() {
    if !installed() {
        return;
    }
    let main = Path::new(env!("CARGO_MANIFEST_DIR")).join("samples/paper.tex");
    let text = std::fs::read_to_string(&main).unwrap();
    let cfg = crate::support::config();
    let mut checkpoints = Checkpoints::new(&cfg);
    for build in 1..=2 {
        let analysis = Machine::build(&mut checkpoints, &text, &main, &cfg, true);
        let rows = satex::queries::query::run(
            &analysis,
            satex::queries::query::Query::Typeset,
            &satex::queries::query::Filter::Always,
        );
        // A choice is `{a|b}` in the notation's private-use brackets.
        let optional: Vec<&str> = rows
            .iter()
            .filter(|r| r["kind"] == "paragraph")
            .filter_map(|r| r["marked"].as_str())
            .filter(|m| m.contains("\u{E000}{\u{E001}"))
            .collect();
        assert!(optional.is_empty(), "build {build}: {optional:?}");
    }
}

/// An edit inside a body read as one argument (a beamer frame) resumes, next time, in the document before that
/// body: the run on the way to the edited line keeps a checkpoint shortly before it, and says what a full run says.
#[test]
fn an_edit_in_a_collected_body_resumes_before_it() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("incremental-frame");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let lines = [
        "\\documentclass{article}",
        "\\long\\def\\slide#1\\endslide{#1\\par}",
        "\\begin{document}",
        "\\slide",
        "First slide, line one.",
        "\\endslide",
        "Between the slides.",
        "",
        "\\slide",
        "Second slide, line one.",
        "Second slide, line two.",
        "\\endslide",
        "\\end{document}",
    ];
    let body = 1 + lines.iter().position(|l| l.starts_with("\\begin{document}")).unwrap() as u32;
    let edited = 1 + lines.iter().position(|l| l.starts_with("Second slide, line one")).unwrap();
    let mut text = lines.join("\n") + "\n";
    std::fs::write(&main, &text).unwrap();
    let cfg = crate::support::config();
    // as the editor builds it: the build's `.aux` decides what `\begin{document}` reads
    let mut checkpoints = Checkpoints::new(&cfg).every(64);
    Machine::build(&mut checkpoints, &text, &main, &cfg, true);
    for edit in 1..=2 {
        let mut now = lines.to_vec();
        let line = format!("Second slide, line one {edit}.");
        now[edited - 1] = &line;
        text = now.join("\n") + "\n";
        std::fs::write(&main, &text).unwrap();
        let incremental = Machine::build(&mut checkpoints, &text, &main, &cfg, true);
        let at = checkpoints.resumed.clone();
        let full = Machine::build(&mut Checkpoints::new(&cfg), &text, &main, &cfg, true);
        assert_eq!(first_difference(&said(&incremental), &said(&full)), None, "edit {edit}, resumed at {at:?}");
    }
    let at = checkpoints.resumed.map(|(_, line)| line);
    assert!(at.is_some_and(|l| l > body && l < edited as u32), "resumed at {at:?}, the body opens on line {body}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A package's look-ahead (`\usepackage`'s `\@ifnextchar[`) that holds the `\begin` of the next line still
/// leaves a restart point before the line opening the document: the rerun does not load the package again.
#[test]
fn a_rerun_after_a_package_with_look_ahead_resumes_where_the_document_begins() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("incremental-rerun-graphicx");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let text = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\n\\section{One}\\label{one}\nSee \\ref{one}.\n\\end{document}\n";
    std::fs::write(&main, text).unwrap();
    let cfg = crate::support::config();
    let mut checkpoints = Checkpoints::new(&cfg);
    let analysis = Machine::build(&mut checkpoints, text, &main, &cfg, false);
    assert!(analysis.build_runs > 1, "the build ran once");
    let opens = 1 + text.lines().position(|l| l.starts_with("\\begin{document}")).unwrap() as u32;
    assert_eq!(checkpoints.resumed.map(|(_, line)| line), Some(opens), "{} runs", analysis.build_runs);
    let _ = std::fs::remove_dir_all(&dir);
}

const PARAGRAPHS: &str = r"\documentclass{article}
\begin{document}
\section{One}\label{one}
\def\name{first}
A first paragraph with a few words in it.

A second paragraph that the edits change.\vspace{2cm}

A third paragraph that reads \name\ and refers to \ref{one}.

A fourth paragraph, the last one.
\end{document}
";

/// After an edit, a run resuming before it checks at each later line the last run kept a checkpoint on whether
/// its state equals the last run's again. If so, the last run's rest is reused with this run's facts up to
/// there (`Checkpoints::converged`). A word in a paragraph changes no binding, mode or file written, so the
/// states meet on the next line. A changed definition keeps them apart up to the last line reading it, and a
/// changed label the `.aux` gets, or a page grown longer, does too. An inserted line moves every later place,
/// so the rest runs again. The result is always a full run's.
#[test]
fn a_run_after_an_edit_reuses_the_last_runs_rest_only_when_the_states_meet() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("incremental-converge");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let cfg = crate::support::config();
    let line_of = |text: &str, part: &str| 1 + text.lines().position(|l| l.contains(part)).unwrap() as u32;
    // (text replaced, its replacement, whether the rest is reused: past the line that holds this)
    let edits = [
        ("that the edits change", "that one edit changed", Some("that one edit changed")),
        // A changed definition: the rest is reused past the last line that reads it, no earlier.
        ("\\def\\name{first}", "\\def\\name{second}", Some("reads \\name")),
        ("\\label{one}", "\\label{two}", None),
        ("\\vspace{2cm}", "\\vspace{30cm}", None),
        ("that the edits change.", "that the edits change.\nAn inserted line.", None),
    ];
    for (from, to, meets) in edits {
        std::fs::write(&main, PARAGRAPHS).unwrap();
        let mut checkpoints = Checkpoints::new(&cfg).every(64);
        checkpoints.analyze(PARAGRAPHS, &main);
        let text = PARAGRAPHS.replacen(from, to, 1);
        std::fs::write(&main, &text).unwrap();
        // Twice: the second run meets the first's spliced state.
        for run in 1..=2 {
            let text = text.replacen("paragraph, the last", &format!("paragraph {run}, the last"), 1);
            std::fs::write(&main, &text).unwrap();
            let incremental = checkpoints.analyze(&text, &main);
            assert!(checkpoints.resumed.is_some(), "{from}: the run did not resume");
            let full = Machine::analyze_once(&text, Some(&main), &cfg);
            let differs = first_difference(&said(&incremental), &said(&full));
            assert_eq!(differs, None, "after replacing {from} by {to}, run {run}");
        }
        let text = PARAGRAPHS.replacen(from, to, 1);
        std::fs::write(&main, PARAGRAPHS).unwrap();
        let mut checkpoints = Checkpoints::new(&cfg).every(64);
        checkpoints.analyze(PARAGRAPHS, &main);
        std::fs::write(&main, &text).unwrap();
        let incremental = checkpoints.analyze(&text, &main);
        let full = Machine::analyze_once(&text, Some(&main), &cfg);
        assert_eq!(first_difference(&said(&incremental), &said(&full)), None, "after replacing {from} by {to}");
        let at = checkpoints.converged.as_ref().map(|(_, line, _)| *line);
        match meets {
            Some(past) => assert!(at.is_none_or(|l| l > line_of(&text, past)), "{from}: met at {at:?}"),
            None => assert_eq!(at, None, "{from}: the rest must run again"),
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A word changed in the argument of the document's own macro, the commonest edit. The run remembered that call
/// to the end, as the last one with an argument, so the states never met again and each such edit ran all
/// pages after it. The call matters only to the tokens of its own line.
#[test]
fn an_edit_in_an_argument_meets_the_last_run_on_the_next_page() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("incremental-argument");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let cfg = crate::support::config();
    let text = "\\documentclass{article}\n\\newcommand\\greet[1]{Hello, #1!}\n\\begin{document}\n\\section{One}\n\\greet{World}\n\
                \\newpage\n\\section{Two}\nThis page stays.\n\\newpage\n\\section{Three}\nSo does this one.\n\\end{document}\n";
    std::fs::write(&main, text).unwrap();
    let mut checkpoints = Checkpoints::new(&cfg).every(64);
    Machine::build(&mut checkpoints, text, &main, &cfg, true);
    let edited = text.replace("World", "TeX");
    std::fs::write(&main, &edited).unwrap();
    let incremental = Machine::build(&mut checkpoints, &edited, &main, &cfg, true);
    let at = checkpoints.converged.as_ref().map(|(_, line, _)| *line);
    assert!(at.is_some_and(|l| (6..=7).contains(&l)), "met at {at:?}");
    let full = Machine::build(&mut Checkpoints::new(&cfg), &edited, &main, &cfg, true);
    assert_eq!(first_difference(&said(&incremental), &said(&full)), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// `\title` is rendered aside (`Machine::aside`) on a copy of the state, which starts without the last uses of
/// the names. Put back, the run noted no use from there on, so after an edit of a definition the rest seemed to
/// read no name the edit changed: it was spliced before the line reading it. It must meet past that line.
#[test]
fn a_title_keeps_the_uses_a_splice_checks() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("incremental-title");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let cfg = crate::support::config();
    let titled = PARAGRAPHS.replacen("\\begin{document}", "\\title{A Title}\n\\begin{document}", 1);
    std::fs::write(&main, &titled).unwrap();
    let mut checkpoints = Checkpoints::new(&cfg).every(64);
    checkpoints.analyze(&titled, &main);
    let text = titled.replacen("\\def\\name{first}", "\\def\\name{second}", 1);
    std::fs::write(&main, &text).unwrap();
    let incremental = checkpoints.analyze(&text, &main);
    assert!(checkpoints.resumed.is_some(), "the run did not resume");
    let full = Machine::analyze_once(&text, Some(&main), &cfg);
    assert_eq!(first_difference(&said(&incremental), &said(&full)), None);
    let reads = 1 + text.lines().position(|l| l.contains("reads \\name")).unwrap() as u32;
    let at = checkpoints.converged.as_ref().map(|(_, line, _)| *line);
    assert!(at.is_none_or(|l| l > reads), "met at {at:?}, before the line that reads \\name");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A word typed in a paragraph leaves nothing a later line reads, so the next run reuses the last run's rest
/// from a later line on: `Text`'s offsets into the characters set move by the word's change in length. The line
/// right after the paragraph may not meet yet: the `\par` call open there recorded the edited line's width.
/// Typing on, each run meets the one before at the checkpoint it kept where it met its predecessor.
#[test]
fn a_word_typed_in_a_paragraph_reuses_the_last_runs_rest() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("incremental-word");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let cfg = crate::support::config();
    std::fs::write(&main, PARAGRAPHS).unwrap();
    let mut checkpoints = Checkpoints::new(&cfg).every(64);
    checkpoints.analyze(PARAGRAPHS, &main);
    // Each as long as the text it replaces: see the next test for one that is not.
    for typed in ["one edit changed", "one edit changes", "one edit changed"] {
        let text = PARAGRAPHS.replacen("that the edits change", &format!("that {typed}"), 1);
        std::fs::write(&main, &text).unwrap();
        let incremental = checkpoints.analyze(&text, &main);
        let full = Machine::analyze_once(&text, Some(&main), &cfg);
        assert_eq!(first_difference(&said(&incremental), &said(&full)), None, "typed {typed}");
        let edited = 1 + text.lines().position(|l| l.contains(typed)).unwrap() as u32;
        let at = checkpoints.converged.as_ref().map(|(_, line, _)| *line);
        assert!(at.is_some_and(|l| l > edited), "typed {typed}: met at {at:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A word typed that is shorter or longer than the one it replaces moves every later character's offset and the
/// counts of tokens taken and assignments made. Whether or not the runs meet (here the page builder's item count
/// differs to the page end, so they do not), the result is a full run's.
#[test]
fn a_longer_word_typed_in_a_paragraph_gives_the_full_runs_result() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("incremental-longer");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let cfg = crate::support::config();
    std::fs::write(&main, PARAGRAPHS).unwrap();
    let mut checkpoints = Checkpoints::new(&cfg).every(64);
    checkpoints.analyze(PARAGRAPHS, &main);
    let text = PARAGRAPHS.replacen("that the edits change", "that an edit changed", 1);
    std::fs::write(&main, &text).unwrap();
    let incremental = checkpoints.analyze(&text, &main);
    let full = Machine::analyze_once(&text, Some(&main), &cfg);
    assert_eq!(first_difference(&said(&incremental), &said(&full)), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The typeset rows of `path`'s lines `lo..=hi`, without page order: a paragraph the page builder still holds has none yet.
fn rows_in(analysis: &Analysis, path: &str, lo: u32, hi: u32) -> Vec<satex::queries::query::Record> {
    use satex::queries::query::{Filter, Query, run};
    (run(analysis, Query::Typeset, &Filter::Always).into_iter())
        .filter(|r| r.get("path").and_then(|p| p.as_str()) == Some(path))
        .filter(|r| {
            r.get("line").and_then(|l| l.as_u64()).is_some_and(|l| (u64::from(lo)..=u64::from(hi)).contains(&l))
        })
        .map(|mut r| {
            r.remove("placed");
            r
        })
        .collect()
}

/// An edit inside a paragraph runs that paragraph first, from the checkpoint a full run resumes from, up to the
/// paragraph's end (`RunHooks::preview`): TeX breaks a paragraph into lines from its start state and text, so its
/// rows are the full run's. Pins: the playground waited for the whole run, since the page builder holds the
/// paragraph until the page ships. A longer word and a word in the last paragraph are covered too. The preview is
/// the run itself up to the paragraph's end, handed on while the run goes on (it ran the paragraph twice before);
/// the main file's last paragraph ends with the run, so its rows are the run's own and none is handed on early.
#[test]
fn a_paragraph_run_first_typesets_the_edited_paragraph_as_the_full_run() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("incremental-preview");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let cfg = crate::support::config();
    std::fs::write(&main, PARAGRAPHS).unwrap();
    let mut checkpoints = Checkpoints::new(&cfg).every(64);
    checkpoints.analyze(PARAGRAPHS, &main);
    let edits = [
        ("the edits change", "an edit changed"),
        ("A third paragraph", "The third paragraph"),
        ("the last one", "the very last one"),
        ("a few words", "few words"),
    ];
    let mut text = PARAGRAPHS.to_string();
    for (was, now) in edits {
        text = text.replacen(was, now, 1);
        std::fs::write(&main, &text).unwrap();
        let got = std::rc::Rc::new(std::cell::RefCell::new(None));
        let sink = got.clone();
        checkpoints.hooks.preview = Some(Box::new(move |run, path, lo, hi| {
            *sink.borrow_mut() = Some((rows_in(&run, path, lo, hi), path.to_string(), lo, hi));
        }));
        let result = checkpoints.analyze(&text, &main);
        let full = Machine::analyze_once(&text, Some(&main), &cfg);
        // handing the preview on leaves the run as it was
        assert_eq!(paragraph_rows(&result), paragraph_rows(&full), "{now}: the run after its preview");
        if now.contains("last") {
            assert!(got.take().is_none(), "{now}: the last paragraph ends with the run, no preview before it");
            continue;
        }
        let (rows, path, lo, hi) = got.take().unwrap_or_else(|| panic!("no paragraph run for {now}"));
        let edited = 1 + text.lines().position(|l| l.contains(now)).unwrap() as u32;
        assert!(lo <= edited && edited <= hi, "{now}: lines {lo}-{hi}");
        assert!(!rows.is_empty(), "{now}: no rows");
        assert_eq!(rows, rows_in(&full, &path, lo, hi), "{now}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The paragraph rows of a run, without page rows and places: what the lax page model keeps.
fn paragraph_rows(analysis: &Analysis) -> Vec<satex::queries::query::Record> {
    use satex::queries::query::{Filter, Query, run};
    (run(analysis, Query::Typeset, &Filter::Always).into_iter())
        .filter(|r| r.get("kind").and_then(|k| k.as_str()) != Some("page"))
        .map(|mut r| {
            r.remove("placed");
            r
        })
        .collect()
}

/// After an edit, the run hands on a whole provisional analysis once its state equals the last run's apart from
/// the page being built (`RunHooks::provisional`): the rows after are the last run's, with page breaks marked
/// not exact. Every paragraph row equals a full run's, so the Typeset view shows the document long before the
/// exact run ends. Bug pinned: the view waited for the exact run, which the page builder keeps from meeting the
/// last one until the page ships.
#[test]
fn a_lax_page_model_reuses_the_rest_of_the_last_run() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("incremental-lax");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let cfg = crate::support::config();
    std::fs::write(&main, PARAGRAPHS).unwrap();
    let mut checkpoints = Checkpoints::new(&cfg).every(64);
    checkpoints.analyze(PARAGRAPHS, &main);
    let mut text = PARAGRAPHS.to_string();
    // A word in a paragraph: the states meet once the page differs only in what it holds. Dropping a word may
    // move an output routine (on a cold cache it does here): then no provisional run may be handed on, the exact one stands alone.
    for (was, now, met) in [("the edits change", "an edit changed", Some(true)), ("a few words", "few words", None)] {
        text = text.replacen(was, now, 1);
        std::fs::write(&main, &text).unwrap();
        let got = std::rc::Rc::new(std::cell::RefCell::new(None));
        let sink = got.clone();
        checkpoints.hooks.provisional = Some(Box::new(move |run| *sink.borrow_mut() = Some(run)));
        checkpoints.analyze(&text, &main);
        checkpoints.hooks.provisional = None;
        let lax = got.take();
        // The exact run may meet the last one first: then no provisional one is due.
        if let Some(met) = met {
            assert_eq!(lax.is_some() || checkpoints.converged.is_some(), met, "{now}: a provisional run");
        }
        if let Some(lax) = lax {
            let full = Machine::analyze_once(&text, Some(&main), &cfg);
            assert_eq!(paragraph_rows(&lax), paragraph_rows(&full), "{now}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every checkpoint copies what grows along the document (graph, facts, sites), so a long document's checkpoints
/// took several times the run's own memory. `limits.checkpoint_memory` bounds what they copy together; a rerun
/// from the fewer that stay still says what a full run says.
#[test]
fn checkpoints_stay_within_their_memory() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("incremental-memory");
    std::fs::create_dir_all(&dir).unwrap();
    let body: String = (0..120)
        .map(|i| format!("\\section{{S{i}}}\\label{{s{i}}}\\newcommand\\m{i}{{x{i}}}\\m{i} see \\ref{{s{i}}}.\n\n"))
        .collect();
    let text = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\\end{{document}}\n");
    let main = dir.join("main.tex");
    std::fs::write(&main, &text).unwrap();
    let mut cfg = crate::support::config();
    cfg.limits.checkpoint_memory = bytesize::ByteSize::b(0);
    let mut unbounded = Checkpoints::new(&cfg).every(64);
    unbounded.analyze(&text, &main);
    let (count, bytes) = unbounded.kept();
    assert!(count >= 2 && bytes > 0, "{count} checkpoints of {bytes} bytes");
    // What the run copies later because a state still holds it is that state's too. Bug pinned: 64 states copied
    // 2 GB in a 300-page document that way, none of it counted.
    let making: usize = unbounded.copies().iter().sum();
    assert!(bytes > making, "{bytes} bytes held, {making} for making them");
    let budget = bytes / 3;
    cfg.limits.checkpoint_memory = bytesize::ByteSize::b(budget as u64);
    let mut bounded = Checkpoints::new(&cfg).every(64);
    bounded.analyze(&text, &main);
    let (kept, held) = bounded.kept();
    assert!(kept >= 1 && kept < count, "{kept} of {count} kept");
    assert!(held <= budget || kept == 1, "{held} bytes held, {budget} allowed");
    let edited = text.replacen("x100", "y100", 1);
    std::fs::write(&main, &edited).unwrap();
    let incremental = bounded.analyze(&edited, &main);
    assert!(bounded.resumed.is_some(), "the rerun resumed");
    let full = Machine::analyze_once(&edited, Some(&main), &cfg);
    assert_eq!(first_difference(&said(&incremental), &said(&full)), None);
}

/// The last run's rest is reused only where it read nothing that changed. Here the chapter is read twice: after
/// an edit the run resumes before its first reading, and between the two readings its state equals the last
/// run's, whose rest read the old chapter again. Pins: a run resumed before the edited file was opened (a
/// checkpoint where the document begins) spliced the last run's end at a line before the file, with the old text.
#[test]
fn a_rest_that_reads_the_edited_file_runs_again() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("incremental-read-again");
    std::fs::create_dir_all(&dir).unwrap();
    let (main, chapter) = (dir.join("main.tex"), dir.join("chapter.tex"));
    let between: String = (0..12).map(|i| format!("Between the readings, paragraph {i}.\n\n")).collect();
    let main_text = format!(
        "\\documentclass{{article}}\n\\begin{{document}}\n\\input{{chapter}}\n\n{between}\\input{{chapter}}\n\nAfter.\n\\end{{document}}\n"
    );
    let paragraphs: Vec<String> = (0..8).map(|i| format!("Paragraph {i} of the chapter.\n")).collect();
    std::fs::write(&main, &main_text).unwrap();
    std::fs::write(&chapter, paragraphs.join("\n")).unwrap();
    let cfg = crate::support::config();
    let mut checkpoints = Checkpoints::new(&cfg).every(64);
    checkpoints.analyze(&main_text, &main);
    for word in ["section", "chapter"] {
        std::fs::write(
            &chapter,
            paragraphs.join("\n").replacen("Paragraph 5 of the chapter", &format!("Paragraph 5 of the {word}"), 1),
        )
        .unwrap();
        let incremental = checkpoints.analyze(&main_text, &main);
        let full = Machine::analyze_once(&main_text, Some(&main), &cfg);
        let at = (checkpoints.resumed.clone(), checkpoints.converged.clone());
        assert_eq!(first_difference(&said(&incremental), &said(&full)), None, "{word}: resumed, met at {at:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A report of `chapters` chapters, each with `sections` sections of five blocks: a paragraph citing an equation,
/// a numbered claim with references, an equation, a list with a footnote, and a figure. Thesis-shaped, small
/// enough to run in seconds.
fn report(chapters: usize, sections: usize) -> Vec<(String, String)> {
    let words = "Some words that fill a paragraph of text across a few lines on the page here";
    let mut main = String::from(
        "\\documentclass{report}\n\\newcommand\\term[1]{\\emph{#1}}\n\\newcounter{claims}\n\
         \\newcommand\\claim[1]{\\refstepcounter{claims}\\textbf{Claim \\theclaims.} #1}\n\
         \\begin{document}\n\\tableofcontents\n",
    );
    let mut files = Vec::new();
    for c in 0..chapters {
        main += &format!("\\include{{ch{c}}}\n");
        let mut text = format!("\\chapter{{Chapter {c}}}\\label{{ch:{c}}}\n\n");
        for s in 0..sections {
            let k = c * sections + s;
            text += &format!(
                "\\section{{Section {c}.{s}}}\\label{{sec:{k}}}\n\n\
                 Paragraph {k}. {words}, {words}, {words} (Equation~\\ref{{eq:{k}}}).\n\n\
                 \\claim{{{words}.}} See Section~\\ref{{sec:{k}}} of Chapter~\\ref{{ch:{c}}}.\n\n\
                 \\begin{{equation}}\n  a_{{{k}}} = b + {k}\\label{{eq:{k}}}\n\\end{{equation}}\n\n\
                 \\begin{{itemize}}\n\\item \\term{{first}} {words}\n\\item second\\footnote{{Note {k}.}} {words}\n\\end{{itemize}}\n\n\
                 \\begin{{figure}}\n\\centering\\rule{{3cm}}{{2cm}}\n\\caption{{Figure {k}}}\\label{{fig:{k}}}\n\\end{{figure}}\n\n"
            );
        }
        files.push((format!("ch{c}.tex"), text));
    }
    main += "\\end{document}\n";
    files.insert(0, ("main.tex".to_string(), main));
    files
}

/// A word typed in a paragraph of one chapter of a long report runs that paragraph again, no more: the run
/// resumes at the edited line, meets the last run on the first line past the paragraph, and takes the rest from
/// it. The first edit at a place first runs the old text from the checkpoint before it, to place those two
/// states; the next ones find them. Pins: every typed word ran the document from `\begin{document}` to its end
/// (a thesis: minutes).
#[test]
fn a_word_typed_in_a_chapter_of_a_long_report_runs_its_paragraph() {
    if !installed() {
        return;
    }
    /// The first edit at a place may run this share of the document's steps, a later one this.
    const FIRST: u64 = 2;
    const LATER: u64 = 50;
    let dir = crate::support::tmp_root().join("incremental-report");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let files = report(6, 3);
    for (name, text) in &files {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let (main, chapter) = (dir.join("main.tex"), dir.join("ch2.tex"));
    let read = |p: &Path| std::fs::read_to_string(p).unwrap();
    let cfg = crate::support::config();
    let mut checkpoints = Checkpoints::new(&cfg);
    Machine::build(&mut checkpoints, &read(&main), &main, &cfg, true);
    let original = read(&chapter);
    // As long as the word replaced, so the paragraph's lines break alike.
    for (n, typed) in ["Paragraph 7! Some", "Paragraph 7? Some", "Paragraph 7; Some"].into_iter().enumerate() {
        std::fs::write(&chapter, original.replacen("Paragraph 7. Some", typed, 1)).unwrap();
        let incremental = Machine::build(&mut checkpoints, &read(&main), &main, &cfg, true);
        let (at, (ran, all)) = ((checkpoints.resumed.clone(), checkpoints.converged.clone()), checkpoints.ran);
        let full = Machine::build(&mut Checkpoints::new(&cfg), &read(&main), &main, &cfg, true);
        assert_eq!(first_difference(&said(&incremental), &said(&full)), None, "typed {typed} (resumed, met: {at:?})");
        assert!(
            at.0.as_ref().is_some_and(|(path, _)| path.ends_with("ch2.tex")),
            "typed {typed}: resumed at {:?}",
            at.0
        );
        assert!(at.1.is_some(), "typed {typed}: the runs never met");
        let share = if n == 0 { FIRST } else { LATER };
        assert!(ran * share <= all, "typed {typed}: ran {ran} of {all} steps");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bug pinned (a thesis): the read log kept the entry of the text before the edit, so after one typed word in a chapter
/// no checkpoint of a later chapter held: a word typed two chapters on resumed inside the first edited chapter (446M
/// steps, 150 to 180 s), and opening a file, which changes no text, ran the rest again (101 s).
#[test]
fn an_edit_in_a_later_chapter_resumes_there_after_an_edit_in_an_earlier_one() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("incremental-two-chapters");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, text) in &report(6, 3) {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let (main, early, late) = (dir.join("main.tex"), dir.join("ch1.tex"), dir.join("ch4.tex"));
    let read = |p: &Path| std::fs::read_to_string(p).unwrap();
    let cfg = crate::support::config();
    let mut checkpoints = Checkpoints::new(&cfg);
    Machine::build(&mut checkpoints, &read(&main), &main, &cfg, true);
    // Paragraph k of chapter c, section s is c * 3 + s (`report`).
    std::fs::write(&early, read(&early).replacen("Paragraph 4. Some", "Paragraph 4! Some", 1)).unwrap();
    Machine::build(&mut checkpoints, &read(&main), &main, &cfg, true);
    // The same texts again: the run's end is the answer, nothing runs.
    Machine::build(&mut checkpoints, &read(&main), &main, &cfg, true);
    assert_eq!(checkpoints.ran.0, 0, "nothing changed, and the run took steps: resumed at {:?}", checkpoints.resumed);
    std::fs::write(&late, read(&late).replacen("Paragraph 13. Some", "Paragraph 13! Some", 1)).unwrap();
    let incremental = Machine::build(&mut checkpoints, &read(&main), &main, &cfg, true);
    let at = checkpoints.resumed.clone();
    assert!(at.as_ref().is_some_and(|(path, _)| path.ends_with("ch4.tex")), "resumed at {at:?}");
    let full = Machine::build(&mut Checkpoints::new(&cfg), &read(&main), &main, &cfg, true);
    assert_eq!(first_difference(&said(&incremental), &said(&full)), None, "resumed at {at:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A small deterministic generator, so a failing sequence is replayed by its seed.
struct Lcg(u64);

impl Lcg {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % n.max(1)
    }
}

/// One random edit of `text` as typed: a word inserted, a character appended, a word deleted, a line doubled or a
/// blank line added. Only body lines change, after `\begin{document}` (or anywhere in a file without one), never
/// the last one, so the document still ends.
fn random_edit(text: &str, rng: &mut Lcg, n: usize) -> String {
    let mut lines: Vec<String> = text.split('\n').map(String::from).collect();
    let body = lines.iter().position(|l| l.starts_with("\\begin{document}")).map_or(0, |i| i + 1);
    let last = lines.iter().rposition(|l| l.starts_with("\\end{document}") || !l.trim().is_empty()).unwrap_or(0);
    let i = body + rng.below(last.saturating_sub(body));
    let line = &mut lines[i];
    match rng.below(5) {
        0 => *line = line.replacen(' ', &format!(" word{n} "), 1),
        1 => line.push('x'),
        2 => {
            let words: Vec<&str> = line.split(' ').collect();
            let plain: Vec<usize> = (0..words.len()).filter(|&w| words[w].chars().all(char::is_alphabetic)).collect();
            if let Some(&w) = plain.get(rng.below(plain.len())) {
                *line =
                    words.iter().enumerate().filter(|&(k, _)| k != w).map(|(_, s)| *s).collect::<Vec<_>>().join(" ");
            }
        }
        3 => {
            let copy = line.clone();
            lines.insert(i, copy);
        }
        _ => lines.insert(i, String::new()),
    }
    lines.join("\n")
}

/// Random edit sequences, each built as the editor builds it (checkpoints kept across edits, build files left
/// for the next build), must say what a fresh build of the same files says, step for step. The model of the LSP
/// test `typing_a_command_ends_with_the_fresh_run_s_findings`, over every kind of incremental reuse at once: a
/// resume before the edit, a splice of the last run's rest where states meet, a rerun after the `.aux` changed.
/// Pins any reuse that is not exact.
#[test]
fn random_edit_sequences_build_what_a_fresh_build_does() {
    if !installed() {
        return;
    }
    /// Edits per sequence, and sequences per fixture (one seed each).
    const EDITS: usize = 6;
    const SEEDS: u64 = 2;
    let dir = crate::support::tmp_root().join("incremental-random");
    let report = report(3, 2);
    let report: Vec<(&str, &str)> = report.iter().map(|(name, text)| (name.as_str(), text.as_str())).collect();
    let fixtures: [&[(&str, &str)]; 4] = [
        &[("main.tex", MAIN), ("chapter.tex", CHAPTER), ("appendix.tex", APPENDIX)],
        &[("main.tex", PARAGRAPHS)],
        &report,
        &FOUND,
    ];
    let cfg = crate::support::config();
    // the rules whose findings stood from the lint before, across any edit
    let mut stood = std::collections::BTreeSet::new();
    for (k, files) in fixtures.iter().enumerate() {
        for seed in 0..SEEDS {
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            for (name, text) in files.iter() {
                std::fs::write(dir.join(name), text).unwrap();
            }
            let main = dir.join("main.tex");
            let read = |p: &Path| std::fs::read_to_string(p).unwrap();
            let mut checkpoints = Checkpoints::new(&cfg).every(64);
            Machine::build(&mut checkpoints, &read(&main), &main, &cfg, true);
            let mut rng = Lcg(seed * 7919 + k as u64);
            let mut linted: Option<(Analysis, satex::linter::Kept)> = None;
            for n in 1..=EDITS {
                let (name, _) = files[rng.below(files.len())];
                let path = dir.join(name);
                let edited = random_edit(&read(&path), &mut rng, n);
                std::fs::write(&path, &edited).unwrap();
                let incremental = Machine::build(&mut checkpoints, &read(&main), &main, &cfg, true);
                let at = (checkpoints.resumed.clone(), checkpoints.converged.clone());
                let full = Machine::build(&mut Checkpoints::new(&cfg), &read(&main), &main, &cfg, true);
                let differs = first_difference(&said(&incremental), &said(&full));
                assert_eq!(
                    differs, None,
                    "fixture {k}, seed {seed}, edit {n} in {name} (resumed, met: {at:?}):\n{edited}"
                );
                // The findings kept from the last lint are those a lint of this run alone makes.
                let last = linted.as_ref().map(|(run, kept)| (run, kept));
                let (found, kept) = satex::linter::lint_document_keeping(&incremental, last);
                assert_eq!(
                    found,
                    satex::linter::lint_document(&incremental),
                    "fixture {k}, seed {seed}, edit {n} in {name}: kept {:?}\n{edited}",
                    kept.stood
                );
                stood.extend(kept.stood.iter().copied());
                linted = Some((incremental, kept));
            }
        }
    }
    println!("{} rules stood across an edit: {stood:?}", stood.len());
    // no list says which: all rules but those of the text as set stand somewhere
    assert!(stood.len() > satex::linter::all().count() / 3, "few rules' findings stand across an edit: {stood:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A document whose rules' findings stand across an edit ([`satex::linter::Kept`]) each find something in it: an
/// unused macro, a self-calling macro with no test (main file), and a label given twice (the chapter edited).
const FOUND: [(&str, &str); 2] = [
    (
        "main.tex",
        "\\documentclass{article}\n\\newcommand\\never{unused}\n\\def\\again{a\\again}\n\\begin{document}\n\\section{One}\\label{one}\n\\input{chapter}\n\\end{document}\n",
    ),
    (
        "chapter.tex",
        "A paragraph of a few words, see Section~\\ref{one}, and then some more of them.\n\nA second one\\label{two} with \\emph{words} in it, named twice\\label{two} on one line.\n\nThe last paragraph of the chapter.\n",
    ),
];

/// Bug: every rule ran over the whole document after each typed character.
#[test]
fn findings_stand_across_a_typed_word_only_where_it_left_what_they_read() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("incremental-found");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, text) in FOUND {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let (main, chapter) = (dir.join("main.tex"), dir.join("chapter.tex"));
    let cfg = crate::support::config();
    let read = |p: &Path| std::fs::read_to_string(p).unwrap();
    let mut checkpoints = Checkpoints::new(&cfg).every(64);
    let first = Machine::build(&mut checkpoints, &read(&main), &main, &cfg, true);
    let (found, kept) = satex::linter::lint_document_keeping(&first, None);
    let codes = |found: &[satex::queries::query::Record]| -> Vec<String> {
        found.iter().filter_map(|r| r.get("code")?.as_str().map(String::from)).collect()
    };
    for code in ["unused-definition", "unguarded-recursion", "duplicate-label"] {
        assert!(codes(&found).iter().any(|c| c == code), "{code} finds nothing in the fixture: {:?}", codes(&found));
    }
    let mut linted = (first, kept);
    // (file, text replaced, its replacement, of the three rules those whose findings may stand)
    let three = ["unused-definition", "unguarded-recursion", "duplicate-label"];
    let all = three.to_vec();
    let edits: [(&Path, &str, &str, Vec<&str>); 6] = [
        // a word before a `\ref` on its line: the reference moves, no rule reads where it stands
        (&chapter, "A paragraph of", "A typed paragraph of", all.clone()),
        (&chapter, "The last paragraph", "The very last paragraph", all.clone()),
        // on the line of the label given twice: its finding stands there, and is found anew
        (&chapter, "A second one", "A second, typed one", vec!["unused-definition", "unguarded-recursion"]),
        // a label typed: an occurrence more
        (&chapter, "The very last paragraph", "The very last\\label{three} paragraph", vec![]),
        // the file the unused macro's fix reads, on another line than it reads
        (&main, "\\section{One}", "\\section{One typed}", all.clone()),
        (&chapter, "of the chapter.", "of the typed chapter.", all.clone()),
    ];
    for (path, was, now, stand) in edits {
        let text = read(path);
        assert!(text.contains(was), "{was} is not in {path:?}");
        std::fs::write(path, text.replacen(was, now, 1)).unwrap();
        let run = Machine::build(&mut checkpoints, &read(&main), &main, &cfg, true);
        let (found, kept) = satex::linter::lint_document_keeping(&run, Some((&linted.0, &linted.1)));
        assert_eq!(found, satex::linter::lint_document(&run), "typed {now}");
        // never more than may stand; fewer where the runs number their names apart
        let wrong: Vec<_> = kept.stood.iter().filter(|code| three.contains(code) && !stand.contains(code)).collect();
        assert!(wrong.is_empty(), "typed {now}: findings stood that the edit touched: {wrong:?}");
        linted = (run, kept);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bug class pinned: what a rule read was kept per file ([`satex::linter::Kept`]), so every key in the main file ran
/// `unused-definition` again.
#[test]
fn findings_stand_by_the_lines_read_not_the_file() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("incremental-found-lines");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    // An empty line below `\begin{document}`: looking for an argument behind the macro reads up to there.
    let text = "\\documentclass{article}\n\\newcommand\\never{unused}\n\\begin{document}\n\nA first paragraph.\n\nA second paragraph of words.\n\n";
    // Paragraphs behind the edit: the run takes the rest of the last one only from a state below it.
    let text = &format!("{text}{}\\end{{document}}\n", "One more paragraph.\n\n".repeat(12));
    let cfg = crate::support::config();
    let mut checkpoints = Checkpoints::new(&cfg).every(64);
    let mut build = |text: &str| {
        std::fs::write(&main, text).unwrap();
        Machine::build(&mut checkpoints, text, &main, &cfg, true)
    };
    let first = build(text);
    let mut linted = (satex::linter::lint_document_keeping(&first, None).1, first);
    let mut now = text.to_string();
    for (was, typed, stands) in [
        ("paragraph of words", "typed paragraph of words", true),
        ("typed paragraph", "paragraph", true),
        ("A first", "A  first", true),
        ("{unused}\n", "{unused} % typed\n", false),
    ] {
        now = now.replacen(was, typed, 1);
        let run = build(&now);
        let (found, kept) = satex::linter::lint_document_keeping(&run, Some((&linted.1, &linted.0)));
        assert_eq!(found, satex::linter::lint_document(&run), "typed {typed}");
        assert_eq!(
            kept.stood.contains(&"unused-definition"),
            stands,
            "typed {typed}: {:?}, apart: {}",
            kept.ran,
            kept.apart
        );
        linted = (kept, run);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bug class pinned: all but three rules by name ran after every edit, whatever they read.
#[test]
fn an_edit_of_one_line_runs_few_rules_again() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("incremental-rules-run");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, text) in report(4, 3) {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let main = dir.join("main.tex");
    let cfg = crate::support::config();
    let read = |p: &Path| std::fs::read_to_string(p).unwrap();
    let mut checkpoints = Checkpoints::new(&cfg).every(64);
    let mut build = || Machine::build(&mut checkpoints, &read(&main), &main, &cfg, true);
    let first = build();
    let mut linted = (satex::linter::lint_document_keeping(&first, None).1, first);
    let all = linted.0.ran.len();
    let rows = [
        ("nothing", "", "", 20),
        // The first run after the opening build numbers names in its own order: nothing is kept over it.
        ("a word", "the page here\n", "the page here typed\n", 1),
        ("a second word", "here typed\n", "here typed twice\n", 2),
        ("a comment", "\n\n", "% typed\n\n", 2),
    ];
    let last = dir.join("ch2.tex");
    for (what, was, typed, share) in rows {
        std::fs::write(&last, read(&last).replacen(was, typed, 1)).unwrap();
        let run = build();
        let (found, kept) = satex::linter::lint_document_keeping(&run, Some((&linted.1, &linted.0)));
        assert_eq!(found, satex::linter::lint_document(&run), "typed {what}");
        println!("{what}: {} of {all} rules ran, apart: {}", kept.ran.len(), kept.apart);
        assert!(
            kept.ran.len() * share <= all,
            "{what}: {} of {all} rules ran again, apart {}: {:?}",
            kept.ran.len(),
            kept.apart,
            kept.ran
        );
        linted = (kept, run);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Whether each name was tokenized before it ran is said after an edit as a build from nothing says it: which calls a
/// run replays, and which tier runs them, changes no row. Bug: both said yes where a file followed the call.
#[test]
fn an_edit_leaves_every_name_tokenized_as_a_full_build_does() {
    if !installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("incremental-tokenized"));
    for (name, text) in report(4, 3) {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let (main, last) = (dir.join("main.tex"), dir.join("ch2.tex"));
    let cfg = crate::support::config();
    let read = |p: &Path| std::fs::read_to_string(p).unwrap();
    let rows = |a: &Analysis| -> std::collections::HashSet<_> {
        a.facts.expansions.iter().map(|e| (a.interner.name(e.name).to_string(), e.span, e.tokenized)).collect()
    };
    let mut checkpoints = Checkpoints::new(&cfg).every(64);
    Machine::build(&mut checkpoints, &read(&main), &main, &cfg, true);
    for (was, typed) in
        [("the page here\n", "the page here typed\n"), ("\n\n", "% typed\n\n"), ("\\item second", "\\item 2nd")]
    {
        std::fs::write(&last, read(&last).replacen(was, typed, 1)).unwrap();
        let text = read(&main);
        let edited = rows(&Machine::build(&mut checkpoints, &text, &main, &cfg, true));
        let full = rows(&Machine::build(&mut Checkpoints::new(&cfg), &text, &main, &cfg, false));
        let apart: Vec<_> = full.symmetric_difference(&edited).take(6).collect();
        assert!(apart.is_empty(), "{typed:?}: {apart:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A book of about 500 pages of generated paragraphs in sections (`doc/site/e2e/kinds/big.mjs` builds the same
/// for the playground). A word typed in its middle must not cost a run of the book: the run resumes at the edit,
/// meets the last run a page on and takes that run's rest. Counted in steps, so the bound holds on a loaded
/// machine; the seconds are printed. Pins the whole chain on a large input. It was red: the book records over a
/// million list items, past half of the old bound (2^21, now `limits.list_items`), so a run after an edit
/// numbered its lists apart and never took its rest: every typed word ran the second half again (2.6M steps for 2 thousand).
#[test]
fn a_word_typed_in_a_book_runs_a_small_share() {
    if !installed() {
        return;
    }
    /// Sections of [`PARAGRAPHS`] paragraphs, about two pages each.
    const SECTIONS: usize = 250;
    const PARAGRAPHS: usize = 12;
    /// The second edit's run takes at most this share of a full run's steps.
    const SHARE: u64 = 20;
    let dir = crate::support::tmp_root().join("incremental-book");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let words: Vec<&str> =
        "the page line word text block field rule mark note part form list item unit step case code name type"
            .split(' ')
            .collect();
    let mut seed: u64 = 7;
    let mut next = move || {
        seed = (seed * 1_103_515_245 + 12_345) % (1 << 31);
        seed as usize
    };
    let mut body = String::new();
    for s in 0..SECTIONS {
        body.push_str(&format!("\\section{{Part {s}}}\\label{{sec:p{s}}}\n"));
        for _ in 0..PARAGRAPHS {
            let text: Vec<&str> = (0..70 + next() % 40).map(|_| words[next() % words.len()]).collect();
            body.push_str(&format!("Words {}.\n\n", text.join(" ")));
        }
    }
    // The edited paragraph: the first of the middle section.
    let marker = format!("\\section{{Part {}}}\\label{{sec:p{}}}\nWords", SECTIONS / 2, SECTIONS / 2);
    let text = |typed: &str| {
        let edited = marker.replace("Words", typed);
        format!(
            "\\documentclass{{article}}\n\\begin{{document}}\n{}\\end{{document}}\n",
            body.replacen(&marker, &edited, 1)
        )
    };
    let edited_line = 3 + text("Words").split(&marker).next().unwrap().lines().count() as u32;
    std::fs::write(&main, text("Words")).unwrap();
    let cfg = crate::support::config();
    let mut checkpoints = Checkpoints::new(&cfg);
    let clock = std::time::Instant::now();
    checkpoints.analyze(&text("Words"), &main);
    eprintln!(
        "book: {} lines, full run {:.1} s, {} steps",
        text("Words").lines().count(),
        clock.elapsed().as_secs_f64(),
        checkpoints.ran.1
    );
    // As long as the word replaced: the line breaks stay.
    for typed in ["Wordy", "Wordz"] {
        std::fs::write(&main, text(typed)).unwrap();
        let clock = std::time::Instant::now();
        let incremental = checkpoints.analyze(&text(typed), &main);
        let (ran, all) = checkpoints.ran;
        eprintln!(
            "book: typed {typed}: {:.2} s, ran {ran} of {all} steps, resumed {:?}",
            clock.elapsed().as_secs_f64(),
            checkpoints.resumed
        );
        if typed == "Wordz" {
            let resumed = checkpoints.resumed.clone().map(|(_, line)| line);
            assert!(
                resumed.is_some_and(|l| l <= edited_line && l + 40 >= edited_line),
                "line {edited_line}: resumed at {resumed:?}"
            );
            assert!(checkpoints.converged.is_some(), "typed {typed}: the runs never met");
            assert!(ran * SHARE <= all, "typed {typed}: ran {ran} of {all} steps");
            let full = Machine::analyze_once(&text(typed), Some(&main), &cfg);
            assert_eq!(first_difference(&said(&incremental), &said(&full)), None, "typed {typed}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A checkpoint stands where a line of the document starts. A line ending in a control word never showed one:
/// TeX skips the blanks after the name (tex.web § 347), so the run goes from one command's end into the next.
/// Such an end is as good as the next line's start ([`Mouth::quiet_line_mark`]).
/// Pins: a body of one command per line (`\Blinddocument` many times, 470 pages) kept no checkpoint after
/// `\begin{document}`, so a word typed near its end ran the whole body again.
#[test]
fn a_body_of_command_lines_resumes_near_the_edit() {
    if !installed() {
        return;
    }
    /// Lines of the body, each one command that sets a paragraph.
    const LINES: usize = 60;
    /// The edit's run starts within this many lines before the edit.
    const NEAR: u32 = 12;
    let dir = crate::support::tmp_root().join("incremental-command-lines");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let head = "\\documentclass{article}\n\\newcommand\\block{Some words that fill a paragraph of text, again and again.\\par}\n\\begin{document}\n";
    let text = |typed: Option<usize>| {
        let body: String =
            (0..LINES).map(|i| if typed == Some(i) { "Typed here.\n\n\\block\n" } else { "\\block\n" }).collect();
        format!("{head}{body}\\end{{document}}\n")
    };
    std::fs::write(&main, text(None)).unwrap();
    let cfg = crate::support::config();
    // Close together: the body is short, the spacing is not what is tested.
    let mut checkpoints = Checkpoints::new(&cfg).every(64);
    checkpoints.analyze(&text(None), &main);
    let at = LINES - 5;
    let edited = head.lines().count() as u32 + at as u32 + 1;
    std::fs::write(&main, text(Some(at))).unwrap();
    let incremental = checkpoints.analyze(&text(Some(at)), &main);
    let full = Machine::analyze_once(&text(Some(at)), Some(&main), &cfg);
    assert_eq!(first_difference(&said(&incremental), &said(&full)), None);
    let resumed = checkpoints.resumed.clone().map(|(_, line)| line);
    assert!(
        resumed.is_some_and(|line| line + NEAR >= edited && line <= edited),
        "the edit on line {edited} resumed at {resumed:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A run after an edit keeps a checkpoint at the first line past each of the next pages it ships (`AFTER_EDIT`).
/// The page holding the edited paragraph is where states meet again, since the page builder holds that paragraph
/// until then (a chapter's `\clearpage` here). So the next edit there meets this run one page on and splices the
/// rest: a small share of the steps, with a full run's result.
/// Pins: the next stale checkpoint was an eighth of the step spacing away, and on a long thesis (few checkpoints
/// within the memory budget) a typed word ran the rest of the document again.
#[test]
fn a_second_edit_meets_the_last_run_a_page_on() {
    if !installed() {
        return;
    }
    /// The edit's run takes at most this share of a full run's steps.
    const SHARE: u64 = 4;
    let dir = crate::support::tmp_root().join("incremental-page-on");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let words = "Some words that fill a paragraph of text across a few lines on the page here";
    /// Paragraphs per chapter, each chapter ends its page.
    const CHAPTER: usize = 10;
    let body: String = (0..60)
        .map(|i| {
            let end = if (i + 1) % CHAPTER == 0 { "\\clearpage\n" } else { "" };
            format!("Paragraph {i}. {words}, {words}, {words}.\n{end}\n")
        })
        .collect();
    let text = |typed: &str| {
        format!(
            "\\documentclass{{article}}\n\\begin{{document}}\n{}\\end{{document}}\n",
            body.replacen("Paragraph 3.", typed, 1)
        )
    };
    std::fs::write(&main, text("Paragraph 3.")).unwrap();
    let cfg = crate::support::config();
    let mut checkpoints = Checkpoints::new(&cfg);
    checkpoints.analyze(&text("Paragraph 3."), &main);
    // As long as the text replaced: the line breaks stay.
    for typed in ["Paragraph 3!", "Paragraph 3?"] {
        std::fs::write(&main, text(typed)).unwrap();
        let incremental = checkpoints.analyze(&text(typed), &main);
        let full = Machine::analyze_once(&text(typed), Some(&main), &cfg);
        assert_eq!(first_difference(&said(&incremental), &said(&full)), None, "typed {typed}");
        let (ran, all) = checkpoints.ran;
        if typed.ends_with('?') {
            assert!(checkpoints.converged.is_some(), "typed {typed}: the runs never met");
            assert!(ran * SHARE <= all, "typed {typed}: ran {ran} of {all} steps");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// An edit in a file read by `\include` resumes inside it, with a full run's result. `\include` tests the file
/// before reading it (`\IfFileExists`, l3file's `\file_full_name:n`, which asks for its size): the size is one
/// unknown number per file, so the test reads nothing an edit changes.
/// Pins: the size was read as the file's text, counting the file as read twice, so a thesis of included chapters
/// ran from `\begin{document}` again for every typed word.
#[test]
fn an_edit_in_an_included_file_resumes_where_it_is_included() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("incremental-include");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let chapter = dir.join("chapter.tex");
    let main_text =
        "\\documentclass{article}\n\\begin{document}\nBefore.\n\\include{chapter}\nAfter.\n\\end{document}\n";
    std::fs::write(&main, main_text).unwrap();
    let paragraphs: Vec<String> = (0..30).map(|i| format!("Paragraph {i} of the chapter.\n")).collect();
    std::fs::write(&chapter, paragraphs.join("\n")).unwrap();
    let cfg = crate::support::config();
    let mut checkpoints = Checkpoints::new(&cfg).every(64);
    Machine::build(&mut checkpoints, main_text, &main, &cfg, true);
    // The first edit's run keeps checkpoints on the way to the edited line, the second resumes from one.
    for edit in ["edited", "edited again"] {
        let edited = paragraphs.join("\n").replacen("Paragraph 20 of", &format!("Paragraph 20, {edit}, of"), 1);
        std::fs::write(&chapter, &edited).unwrap();
        let incremental = Machine::build(&mut checkpoints, main_text, &main, &cfg, true);
        let at = checkpoints.resumed.clone();
        let full = Machine::build(&mut Checkpoints::new(&cfg), main_text, &main, &cfg, true);
        assert_eq!(first_difference(&said(&incremental), &said(&full)), None, "{edit}: resumed at {at:?}");
        let includes = 1 + main_text.lines().position(|l| l.starts_with("\\include")).unwrap() as u32;
        let near = |(path, line): &(String, u32)| path.ends_with("chapter.tex") || *line >= includes;
        assert!(at.as_ref().is_some_and(near), "{edit}: resumed at {at:?}, the chapter is included on line {includes}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bug: the log kept the old text's print where a dropped checkpoint had asked for the chapter first. Undoing the edit
/// brought that text back, the server found nothing changed and showed the findings of the edited text.
#[test]
fn an_undo_in_an_included_chapter_runs_it_again() {
    if !installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("incremental-include-undo"));
    let (main, chapter) = (dir.join("main.tex"), dir.join("ch.tex"));
    let main_text = "\\documentclass{article}\n\n\\begin{document}\n\\include{ch}\n\\end{document}\n";
    std::fs::write(&main, main_text).unwrap();
    let mut cfg = crate::support::config();
    // Placing states around the edit pays here too: as in a long document, one stands behind the chapter.
    cfg.cache.rejoin_steps = 0;
    let mut checkpoints = Checkpoints::new(&cfg).every(64);
    let with = "See \\ref{x}.\nText \\nosuchmacro.\n";
    for (step, text) in [("open", with), ("edit", "See \\ref{x}.\nText.\n"), ("undo", with)] {
        std::fs::write(&chapter, text).unwrap();
        let incremental = Machine::build(&mut checkpoints, main_text, &main, &cfg, true);
        let full = Machine::build(&mut Checkpoints::new(&cfg), main_text, &main, &cfg, true);
        assert_eq!(first_difference(&said(&incremental), &said(&full)), None, "{step}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// `\openin` only opens a file (tex.web § 1275); its first `\read` takes the text, so `\openin` with `\ifeof` (TeX Live
/// 2022's `\IfFileExists`) asks only whether the file is there. Bug: `\openin` read the whole text, so the file counted
/// as read twice and every checkpoint in it fell with the edit.
#[test]
fn an_edit_in_a_file_tested_by_openin_resumes_inside_it() {
    if !installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("incremental-openin"));
    let main = dir.join("main.tex");
    let main_text = "\\documentclass{article}\n\\newread\\probe\n\\begin{document}\nBefore.\n\
                     \\openin\\probe=chapter.tex \\ifeof\\probe\\else\\closein\\probe\\fi\n\\input{chapter}\nAfter.\n\\end{document}\n";
    std::fs::write(&main, main_text).unwrap();
    let paragraphs: Vec<String> = (0..30).map(|i| format!("Paragraph {i} of the chapter.\n")).collect();
    std::fs::write(dir.join("chapter.tex"), paragraphs.join("\n")).unwrap();
    let cfg = crate::support::config();
    let mut checkpoints = Checkpoints::new(&cfg).every(64);
    Machine::build(&mut checkpoints, main_text, &main, &cfg, true);
    for edit in ["edited", "edited again"] {
        let edited = paragraphs.join("\n").replacen("Paragraph 20 of", &format!("Paragraph 20, {edit}, of"), 1);
        std::fs::write(dir.join("chapter.tex"), &edited).unwrap();
        let incremental = Machine::build(&mut checkpoints, main_text, &main, &cfg, true);
        let at = checkpoints.resumed.clone();
        let full = Machine::build(&mut Checkpoints::new(&cfg), main_text, &main, &cfg, true);
        assert_eq!(first_difference(&said(&incremental), &said(&full)), None, "{edit}: resumed at {at:?}");
        let inside = |(path, line): &(String, u32)| path.ends_with("chapter.tex") && *line > 1;
        assert!(at.as_ref().is_some_and(inside), "{edit}: resumed at {at:?}, not inside the chapter");
    }
}

/// A build making its kernel and class caches, and the next build served from them, must say the same, row for
/// row. An edit's rerun resumes from the first build's checkpoints and splices its rest, so any row the two kinds
/// of run record differently breaks it. Pins: the cold run went on from the kernel capture, whose names share
/// macro bodies, so kept call effects (keyed by body) replayed elsewhere than warm, and a replay counted no uses.
#[test]
fn a_report_built_with_its_caches_says_what_one_served_from_them_says() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("incremental-coldwarm");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, text) in &report(6, 3) {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let main = dir.join("main.tex");
    let text = std::fs::read_to_string(&main).unwrap();
    let mut cfg = crate::support::config();
    cfg.cache.dir = Some(dir.join("cache"));
    let cold = said(&Machine::build(&mut Checkpoints::new(&cfg), &text, &main, &cfg, true));
    let warm = said(&Machine::build(&mut Checkpoints::new(&cfg), &text, &main, &cfg, true));
    assert_eq!(first_difference(&cold, &warm), None, "cold build vs warm build");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pins a resumed build of an approximated beamer document (unknown colour names, errors on undecided paths) that
/// published other findings than a fresh one (found by the LSP edit-sequence driver, cex-edit).
#[test]
fn a_resumed_beamer_build_after_an_overlay_edit_says_what_a_fresh_build_says() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("incremental-beamer-only");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let text = "\\documentclass{beamer}\n\\usetheme{Madrid}\\usecolortheme{default}\n\\title{Slides}\\author{S. Peaker}\\date{}\n\\begin{document}\n\\begin{frame}\\titlepage\\end{frame}\n\\begin{frame}{Outline}\\tableofcontents\\end{frame}\n\\section{Overlays}\n\\begin{frame}{Items}\n\\begin{itemize}[<+->]\\item first \\item second \\item \\alert{third}\\end{itemize}\n\\pause Then more.\n\\only<2>{Only on two.}\\uncover<3->{Uncovered from three.}\n\\end{frame}\n\\end{document}\n";
    std::fs::write(&main, text).unwrap();
    let cfg = crate::support::alone(crate::support::config());
    let mut checkpoints = Checkpoints::new(&cfg).every(64);
    Machine::build(&mut checkpoints, text, &main, &cfg, true);
    let edited = text.replacen("\\begin{frame}\\titlepage", "\\begin{frame}\\only<2>{two}\n\\titlepage", 1);
    std::fs::write(&main, &edited).unwrap();
    let incremental = Machine::build(&mut checkpoints, &edited, &main, &cfg, true);
    let at = checkpoints.resumed.clone();
    let full = Machine::build(&mut Checkpoints::new(&cfg), &edited, &main, &cfg, true);
    assert_eq!(first_difference(&said(&incremental), &said(&full)), None, "resumed at {at:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pins an `\include` commented out: the chapter's label stayed in the run's facts (no undefined reference), which a
/// fresh `satex lint` reports.
#[test]
fn an_include_commented_out_builds_what_a_fresh_build_does() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("incremental-include-off");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let text = "\\documentclass{article}\n\\begin{document}\nSee \\ref{sec:ch}.\n\\include{ch}\n\\end{document}\n";
    std::fs::write(&main, text).unwrap();
    std::fs::write(dir.join("ch.tex"), "\\section{Ch}\\label{sec:ch}\n").unwrap();
    let cfg = crate::support::config();
    let mut checkpoints = Checkpoints::new(&cfg);
    Machine::build(&mut checkpoints, text, &main, &cfg, true);
    let edited = text.replace("\\include", "%\\include");
    std::fs::write(&main, &edited).unwrap();
    let incremental = Machine::build(&mut checkpoints, &edited, &main, &cfg, true);
    let at = checkpoints.resumed.clone();
    satex::project::overlay::clear();
    let fresh = Machine::build(&mut Checkpoints::new(&cfg), &edited, &main, &cfg, false);
    assert_eq!(first_difference(&said(&incremental), &said(&fresh)), None, "resumed at {at:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pins the name spelling the number token's index: a run resumed after an edit numbered its new names after the last
/// run's, so `\__seq_map_<n>:w` was another name than in a fresh build (the beamer red's first difference).
#[test]
fn a_name_around_unknown_digits_is_spelled_alike_after_a_resume() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("incremental-digit-name");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let text = "\\documentclass{article}\n\\begin{document}\nOne.\n\n\\ExplSyntaxOn\n\\int_gset:Nn \\g__kernel_prg_map_int { \\pdfelapsedtime }\n\\seq_set_from_clist:Nn \\l_tmpa_seq { a, b }\n\\seq_map_inline:Nn \\l_tmpa_seq { #1 }\n\\ExplSyntaxOff\n\\end{document}\n";
    std::fs::write(&main, text).unwrap();
    let cfg = crate::support::config();
    let mut checkpoints = Checkpoints::new(&cfg).every(64);
    Machine::build(&mut checkpoints, text, &main, &cfg, true);
    // New names before the map: a fresh run numbers the later ones one up.
    let edited = text.replace("One.", "\\def\\one{1}\\def\\two{2}Two.");
    std::fs::write(&main, &edited).unwrap();
    let incremental = Machine::build(&mut checkpoints, &edited, &main, &cfg, true);
    let at = checkpoints.resumed.clone();
    satex::project::overlay::clear();
    let fresh = Machine::build(&mut Checkpoints::new(&cfg), &edited, &main, &cfg, false);
    let numbered = said(&fresh).iter().any(|l| l.contains("__seq_map_") && l.contains('\u{5}'));
    assert!(numbered, "the map's name is built around the unknown digits");
    assert_eq!(first_difference(&said(&incremental), &said(&fresh)), None, "resumed at {at:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pins the playground's `slides.tex:1695` on an 18-line beamer file during a build's second run after an edit (userrun
/// j13): the innermost file frame's line climbed past the file.
#[test]
fn progress_never_names_a_line_past_the_file() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-progress-line-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("progress-line.tex");
    let text = "\\documentclass{beamer}\n\\usetheme{Madrid}\n\\title{T}\n\\begin{document}\n\\begin{frame}\\titlepage\\end{frame}\n\\section{A}\n\\begin{frame}{One}\nText \\ref{x}.\n\\end{frame}\n\\section{B}\\label{x}\n\\begin{frame}{Two}\nMore.\n\\end{frame}\n\\end{document}\n";
    std::fs::write(&main, text).unwrap();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let keep = seen.clone();
    let hearing = satex::util::progress::listen(Box::new(move |s: &satex::util::progress::Status| {
        if s.file == "progress-line.tex" {
            keep.lock().unwrap().push((s.run, s.line, s.text.clone()));
        }
    }));
    let cfg = crate::support::config();
    let mut checkpoints = Checkpoints::new(&cfg);
    let _ = Machine::build(&mut checkpoints, text, &main, &cfg, false);
    let edited = text.replace("More.", "More, more.");
    std::fs::write(&main, &edited).unwrap();
    let _ = Machine::build(&mut checkpoints, &edited, &main, &cfg, false);
    drop(hearing);
    let _ = std::fs::remove_dir_all(&dir);
    let lines = edited.lines().count() as u64 + 1;
    let seen = seen.lock().unwrap();
    assert!(!seen.is_empty(), "the builds named no line of the file");
    let past: Vec<_> = seen.iter().filter(|(_, line, _)| *line > lines).collect();
    assert!(past.is_empty(), "{} of {} statuses past line {lines}: {past:?}", past.len(), seen.len());
}

/// Letters typed into a paragraph whose line count is not known (it holds a kern of unknown width), with
/// paragraphs and no page break after it: the run meets the last one on a line of the same page and takes its
/// rest, with a full run's result. Such a paragraph is 1 to n lines, n bounded by its breakpoints, rounded up to
/// a power of two: one more letter moves the bound at most once in a while (here: once in four letters).
/// Pins: every typed letter raised the bound, and the page's length with it, so runs met only past the next
/// forced page break (a thesis chapter: 12M to 109M steps per typed word).
#[test]
fn letters_typed_into_a_paragraph_of_unknown_lines_meet_the_last_run_on_its_page() {
    if !installed() {
        return;
    }
    /// The edit's run takes at most this share of a full run's steps.
    const SHARE: u64 = 3;
    let dir = crate::support::tmp_root().join("incremental-same-page");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let words = "Some words that fill a paragraph of text across a few lines on the page here";
    let body: String = (0..12)
        .map(|i| format!("Paragraph {i}. {words} \\kern\\pdfuniformdeviate 3pt, {words}, {words}.\n\n"))
        .collect();
    let text = |typed: &str| {
        format!(
            "\\documentclass{{article}}\n\\begin{{document}}\n{}\\end{{document}}\n",
            body.replacen("Paragraph 3.", typed, 1)
        )
    };
    std::fs::write(&main, text("Paragraph 3.")).unwrap();
    let cfg = crate::support::config();
    let mut checkpoints = Checkpoints::new(&cfg);
    checkpoints.analyze(&text("Paragraph 3."), &main);
    let typed = ["Paragraph 3 a.", "Paragraph 3 a b.", "Paragraph 3 a b c.", "Paragraph 3 a b c d."];
    let mut met = 0;
    for typed in typed {
        std::fs::write(&main, text(typed)).unwrap();
        let incremental = checkpoints.analyze(&text(typed), &main);
        let full = Machine::analyze_once(&text(typed), Some(&main), &cfg);
        assert_eq!(first_difference(&said(&incremental), &said(&full)), None, "typed {typed}");
        let (ran, all) = checkpoints.ran;
        met += usize::from(checkpoints.converged.is_some() && ran * SHARE <= all);
    }
    assert!(met + 1 >= typed.len(), "{met} of {} typed letters met the last run on the page", typed.len());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A word typed before a call of the document's own macro that reads and writes one label: the run's notes of the
/// call (name read, line written) stand in the macro's body, in a line no edit touched, and name the call, which
/// moved along its line. The run takes these rows as its own and meets the last run after the paragraph.
/// Guards the class (rows of a moved call); green before, no bug of its own.
#[test]
fn a_word_typed_before_a_macro_call_that_reads_a_label_meets_the_last_run() {
    if !installed() {
        return;
    }
    /// The edit's run takes at most this share of a full run's steps.
    const SHARE: u64 = 3;
    let dir = crate::support::tmp_root().join("incremental-call-moved");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let words = "Some words that fill a paragraph of text across a few lines on the page here";
    let body: String = (0..12)
        .map(|i| {
            format!(
                "Paragraph {i}. {words},\nas \\see{{sec:{i}}} says \\mark{{m:{i}}} and \\cite{{k{i}}},\n{words}.\n\n"
            )
        })
        .collect();
    let text = |typed: &str| {
        format!(
            "\\documentclass{{article}}\n\\newcommand\\see[1]{{Section~\\ref{{#1}} on page~\\pageref{{#1}}}}\n\
             \\newcommand\\mark[1]{{\\label{{#1}}\\index{{#1}}}}\n\\begin{{document}}\n\\section{{One}}\\label{{sec:3}}\n{}\\end{{document}}\n",
            body.replacen("as \\see{sec:3}", typed, 1)
        )
    };
    let first = text("as \\see{sec:3}");
    std::fs::write(&main, &first).unwrap();
    let cfg = crate::support::config();
    let mut checkpoints = Checkpoints::new(&cfg);
    checkpoints.analyze(&first, &main);
    for typed in ["as the \\see{sec:3}", "as the text \\see{sec:3}", "as the text of \\see{sec:3}"] {
        std::fs::write(&main, text(typed)).unwrap();
        let incremental = checkpoints.analyze(&text(typed), &main);
        let full = Machine::analyze_once(&text(typed), Some(&main), &cfg);
        assert_eq!(first_difference(&said(&incremental), &said(&full)), None, "typed {typed}");
        let (ran, all) = checkpoints.ran;
        assert!(checkpoints.converged.is_some(), "typed {typed}: the runs never met");
        assert!(ran * SHARE <= all, "typed {typed}: ran {ran} of {all} steps");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The caret stands on a line before anything is typed there. A server places that line's checkpoints while idle
/// ([`Checkpoints::place_at`]): a run of the unchanged text from the last checkpoint before it, keeping one at the
/// line and some past it. The first word typed there resumes at its line and meets the last run after its
/// paragraph, as every later word does, with a full run's result. Placing again at the same line places nothing.
/// Pins: the first edit at a place ran the old text from the last kept checkpoint before it while the user waited
/// (a thesis: 24M steps, 5 s, before the edit's own run).
#[test]
fn checkpoints_placed_at_the_caret_make_the_first_edit_run_its_paragraph() {
    if !installed() {
        return;
    }
    /// An edit may run this share of the document's steps.
    const SHARE: u64 = 50;
    let dir = crate::support::tmp_root().join("incremental-caret");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let files = report(6, 3);
    for (name, text) in &files {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let (main, chapter) = (dir.join("main.tex"), dir.join("ch2.tex"));
    let read = |p: &Path| std::fs::read_to_string(p).unwrap();
    let cfg = crate::support::config();
    let mut checkpoints = Checkpoints::new(&cfg);
    Machine::build(&mut checkpoints, &read(&main), &main, &cfg, true);
    let original = read(&chapter);
    let line = 1 + original.lines().position(|l| l.contains("Paragraph 7. Some")).unwrap() as u32;
    // a file the run never read has no place in it
    assert!(!checkpoints.place_at(&read(&main), &dir.join("nowhere.tex"), line));
    assert!(checkpoints.place_at(&read(&main), &chapter, line), "nothing placed at line {line}");
    assert!(!checkpoints.place_at(&read(&main), &chapter, line), "placed twice at line {line}");
    for typed in ["Paragraph 7! Some", "Paragraph 7? Some"] {
        std::fs::write(&chapter, original.replacen("Paragraph 7. Some", typed, 1)).unwrap();
        let incremental = Machine::build(&mut checkpoints, &read(&main), &main, &cfg, true);
        let (at, (ran, all)) = ((checkpoints.resumed.clone(), checkpoints.converged.clone()), checkpoints.ran);
        let full = Machine::build(&mut Checkpoints::new(&cfg), &read(&main), &main, &cfg, true);
        assert_eq!(first_difference(&said(&incremental), &said(&full)), None, "typed {typed} (resumed, met: {at:?})");
        assert_eq!(at.0.as_ref().map(|(_, l)| *l), Some(line), "typed {typed}: resumed at {:?}", at.0);
        assert!(at.1.is_some(), "typed {typed}: the runs never met");
        assert!(ran * SHARE <= all, "typed {typed}: ran {ran} of {all} steps");
    }
    // In the document itself, and at another place after the edits: the result stays a full run's.
    let text = read(&main);
    let include = 1 + text.lines().position(|l| l.contains("\\include{ch4}")).unwrap() as u32;
    checkpoints.place_at(&text, &main, include);
    let edited = text.replacen("\\include{ch4}", "Typed. \\include{ch4}", 1);
    std::fs::write(&main, &edited).unwrap();
    let incremental = Machine::build(&mut checkpoints, &edited, &main, &cfg, true);
    let full = Machine::build(&mut Checkpoints::new(&cfg), &edited, &main, &cfg, true);
    assert_eq!(first_difference(&said(&incremental), &said(&full)), None, "typed in the document");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A paragraph typed between generated sections (`blindtext`): every later line's text comes from a package, so
/// the last character the document itself sets stays on the edited line, and the edit's characters move it.
/// Typing on, each run still meets the last one after the paragraph and splices its rest, with a full run's result.
/// Pins: the run never met the last one ("a place on the edited lines"), and every keystroke ran the rest again.
#[test]
fn letters_typed_between_generated_sections_meet_the_last_run() {
    if !installed() {
        return;
    }
    /// An edit may run this share of the document's steps.
    const SHARE: u64 = 50;
    let dir = crate::support::tmp_root().join("incremental-generated");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let sections = "\\Blinddocument\n".repeat(3);
    let text = |typed: &str| {
        format!(
            "\\documentclass{{article}}\n\\usepackage{{blindtext}}\n\\begin{{document}}\n{sections}\nLet's look at an example{typed} we know.\n\n{sections}\\end{{document}}\n"
        )
    };
    let cfg = crate::support::config();
    let mut checkpoints = Checkpoints::new(&cfg);
    std::fs::write(&main, text("")).unwrap();
    Machine::build(&mut checkpoints, &text(""), &main, &cfg, true);
    let line = 1 + text("").lines().position(|l| l.starts_with("Let's")).unwrap() as u32;
    checkpoints.place_at(&text(""), &main, line);
    let mut typed = String::new();
    for c in ["X", "Y", "Z"] {
        typed.push_str(c);
        std::fs::write(&main, text(&typed)).unwrap();
        let incremental = Machine::build(&mut checkpoints, &text(&typed), &main, &cfg, true);
        let (at, (ran, all)) = ((checkpoints.resumed.clone(), checkpoints.converged.clone()), checkpoints.ran);
        let full = Machine::build(&mut Checkpoints::new(&cfg), &text(&typed), &main, &cfg, true);
        assert_eq!(first_difference(&said(&incremental), &said(&full)), None, "typed {typed} (resumed, met: {at:?})");
        assert_eq!(incremental.graph.len(), full.graph.len(), "typed {typed}: vertices");
        assert!(at.1.is_some(), "typed {typed}: the runs never met");
        assert!(ran * SHARE <= all, "typed {typed}: ran {ran} of {all} steps");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The edges, vertices and call graph `body` gives with call rows, checked against a run without
/// them. No kept effects: every call runs, so every repeat asks its row.
fn rows_agree(name: &str, body: &str) -> Analysis {
    let run = |on: bool| {
        let mut cfg = crate::support::config();
        (cfg.call_rows, cfg.limits.call_memo_steps) = (on, 0);
        Machine::analyze(body, None, &cfg)
    };
    let (off, on) = (run(false), run(true));
    let edges = |a: &Analysis| -> Vec<_> {
        (0..a.graph.len()).map(|v| a.graph.outgoing(satex::engine::env::NodeId::at(v)).to_vec()).collect()
    };
    let (was, is) = (edges(&off), edges(&on));
    assert_eq!(was.len(), is.len(), "{name}: vertices");
    if let Some(v) = (0..was.len()).find(|&v| was[v] != is[v]) {
        panic!("{name}: vertex {v} has {:?} with call rows, {:?} without", is[v], was[v]);
    }
    let calls = |a: &Analysis| postcard::to_allocvec(&a.calls).expect("encodes");
    assert!(calls(&off) == calls(&on), "{name}: call graphs differ");
    on
}

/// Bug class pinned: a row kept by the site alone loses the read of the new definition, or the edge to its maker.
#[test]
fn a_call_site_reads_the_definition_made_since_its_last_time() {
    rows_agree("redefined", "\\def\\x{1}\\def\\two{\\x}\n\\two\n\\two\n\\def\\x{2}\n\\two\n\\two\n");
    rows_agree("made again", "\\def\\mk{\\def\\x{1}}\\def\\two{\\x}\n\\mk\n\\two\n\\two\n\\mk\n\\two\n\\two\n");
}

/// Bug class pinned: a row that answers for another caller loses that caller's edge, or a name its caller calls.
#[test]
fn a_call_site_reached_from_two_callers_belongs_to_both() {
    rows_agree("two calls", "\\def\\x{1}\\def\\leaf{\\x}\\def\\a{\\leaf}\\def\\b{\\leaf}\n\\a\n\\b\n\\a\n\\b\n");
    rows_agree(
        "handed on",
        "\\def\\x{1}\\def\\a#1{#1}\\def\\b#1{#1}\\def\\pass#1{\\a{#1}\\b{#1}}\n\\pass{\\x}\n\\pass{\\x}\n",
    );
}

/// Call rows (`call_rows`) leave the graph the run makes without them: same vertices, edges in the same order, stored
/// bytes and findings.
#[test]
fn call_rows_keep_the_graph_the_run_keeps() {
    if !installed() {
        return;
    }
    let calls = r"\def\twice#1{#1#1}\def\inner{x}\def\outer{\inner\inner}\def\remake{\def\inner{y}}
\def\again#1{\ifnum#1>0 \outer\expandafter\again\expandafter{\number\numexpr#1-1\relax}\fi}
\again{9}\outer\remake\outer\again{3}\def\inner{z}\twice{\outer}\remake\again{2}
\ifnum\pdfuniformdeviate2=0 \outer\remake\outer\fi\again{2}
\def\mk{\def\caller{\inner}}\mk\caller\mk\caller
";
    let doc = PARAGRAPHS.replacen(r"\def\name{first}", &format!("{calls}\\def\\name{{first}}"), 1);
    assert_ne!(doc, PARAGRAPHS, "the calls are in the document");
    let graph = |a: &Analysis| {
        let g = &a.graph;
        let edges: Vec<_> = (0..g.len()).map(|v| g.outgoing(satex::engine::env::NodeId::at(v)).to_vec()).collect();
        let calls = postcard::to_allocvec(&a.calls).expect("encodes");
        (format!("{edges:?}"), postcard::to_allocvec(g).expect("encodes"), said(a), calls)
    };
    let runs = |on: bool, memo: u64| {
        // One folder for both: what the runs say names the file.
        let dir = crate::support::tmp_root().join("incremental-call-rows");
        std::fs::create_dir_all(&dir).unwrap();
        let main = dir.join("main.tex");
        let mut cfg = crate::support::config();
        // A cache of its own with only the kernel: what another test stores would change the graph.
        (cfg.call_rows, cfg.cache.dir) = (on, Some(dir.join("cache")));
        cfg.limits.call_memo_steps = memo as _;
        crate::support::seed_kernel(&cfg);
        let mut checkpoints = Checkpoints::new(&cfg).every(64);
        std::fs::write(&main, &doc).unwrap();
        let mut out = vec![graph(&checkpoints.analyze(&doc, &main))];
        let text = doc.replacen("that the edits change", "that one edit changed", 1);
        std::fs::write(&main, &text).unwrap();
        out.push(graph(&checkpoints.analyze(&text, &main)));
        let _ = std::fs::remove_dir_all(&dir);
        out
    };
    for memo in [crate::support::config().limits.call_memo_steps as u64, 0] {
        let (off, on) = (runs(false, memo), runs(true, memo));
        for (i, (off, on)) in off.iter().zip(&on).enumerate() {
            assert!(off.0 == on.0, "graph {i}, {memo}: edges differ");
            assert!(off.1 == on.1, "graph {i}, {memo}: stored bytes differ");
            assert_eq!(first_difference(&off.2, &on.2), None, "graph {i}, {memo}");
            assert!(off.3 == on.3, "graph {i}, {memo}: call graphs differ");
        }
    }
}

/// The number the run gave font `name` at its design size.
fn font_number(analysis: &Analysis, name: &str) -> Option<u32> {
    analysis.fonts.iter().find_map(|(&n, f)| (f.name == name).then_some(n))
}

/// Bug: fonts were numbered by first load. On a thesis about 490 fonts were numbered apart between build runs 2 and 3,
/// and no segment of run 3 could reuse run 2's.
#[test]
fn a_font_keeps_its_number_when_a_rerun_loads_it_earlier() {
    if !installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\begin{document}\n\
                \\makeatletter\\@ifundefined{r@one}{}{\\font\\early=cmss10 \\relax}\\makeatother\n\
                \\font\\mid=cmtt10 \\relax\n\\font\\late=cmss10 \\relax\n\
                \\section{One}\\label{one}\n\\end{document}\n";
    let cfg = crate::support::config();
    let run = |tag: &str, build: bool| {
        let dir = crate::support::tmp_root().join(format!("incremental-font-order-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let main = dir.join("main.tex");
        std::fs::write(&main, text).unwrap();
        let analysis = match build {
            true => Machine::build(&mut Checkpoints::new(&cfg), text, &main, &cfg, false),
            false => Machine::analyze_once(text, Some(&main), &cfg),
        };
        let _ = std::fs::remove_dir_all(&dir);
        analysis
    };
    let (first, built) = (run("first", false), run("built", true));
    assert!(built.build_runs > 1, "the build ran once");
    for name in ["cmss10", "cmtt10"] {
        let (a, b) = (font_number(&first, name), font_number(&built, name));
        assert!(a.is_some(), "{name} loaded");
        assert_eq!(a, b, "{name}: numbered by its load in the first run and in the last");
    }
}

/// Bug: the probe compared open files by number. A thesis's second and third build runs never met in any chapter, so
/// nothing of the third could be measured as reusable.
#[test]
fn a_rerun_meets_the_run_before_in_a_file_it_numbered_apart() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("incremental-file-order-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let late = "\\makeatletter\\@ifundefined{r@two}{\\input{early}}{}\\makeatother\n";
    let soon = late.replace("{\\input{early}}{}", "{}{\\input{early}}");
    // `two` is labelled once `one` is known: run 2's `.aux` is the first to define it.
    let two = "\\makeatletter\\@ifundefined{r@one}{}{\\label{two}}\\makeatother\n";
    let paragraphs: String = (0..40).map(|i| format!("Paragraph {i} of the chapter.\n\n")).collect();
    std::fs::write(dir.join("chap.tex"), format!("\\section{{One}}\\label{{one}}\n{two}{late}\n{paragraphs}")).unwrap();
    std::fs::write(dir.join("early.tex"), "\\relax\n").unwrap();
    let main = format!("\\documentclass{{article}}\n\\begin{{document}}\n{soon}\\input{{chap}}\n\\end{{document}}\n");
    std::fs::write(dir.join("main.tex"), &main).unwrap();
    let out = crate::support::satex()
        .current_dir(&dir)
        .args([
            "lint",
            "-f",
            "main.tex",
            "-vv",
            "--set",
            "limits.checkpoint_steps=2000",
            "--set",
            "cache.rejoin_steps=0",
        ])
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(err.contains("satex: build run 2 took"), "the build ran no third run: {err}");
    let met = err.lines().filter(|l| l.contains(" vs the last run") && l.contains("chap.tex:")).count();
    assert!(met > 0, "no checkpoint in the chapter compared with the run before");
}

/// Builds `text` as `main.tex` of a directory of its own, the kept call effects of a run carried
/// into the rerun (`limits.call_memo_carry`) as `carry` says: each run's analysis.
fn carried_build(tag: &str, text: &str, carry: u8) -> Vec<Analysis> {
    carried_build_with(tag, text, &[], carry)
}

/// [`carried_build`] with `files` (name, text) beside `main.tex`.
fn carried_build_with(tag: &str, text: &str, files: &[(&str, &str)], carry: u8) -> Vec<Analysis> {
    let dir = crate::support::tmp_root().join(format!("incremental-carry-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    std::fs::write(&main, text).unwrap();
    for (name, text) in files {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let mut cfg = crate::support::alone(crate::support::config());
    cfg.limits.call_memo_carry = carry;
    let runs = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut checkpoints = Checkpoints::new(&cfg);
    let heard = runs.clone();
    checkpoints.between_runs = Some(Box::new(move |a: &Analysis| heard.borrow_mut().push(a.clone())));
    let last = Machine::build(&mut checkpoints, text, &main, &cfg, false);
    let _ = std::fs::remove_dir_all(&dir);
    let mut runs = runs.take();
    runs.push(last);
    runs
}

/// What a run says, but how many steps it ran itself ([`said`]): a replay stands for its steps.
fn said_but_steps(analysis: &Analysis) -> Vec<String> {
    said(analysis).into_iter().filter(|l| !l.starts_with("steps|")).collect()
}

/// The final text of macro `name`, detokenized.
fn text_of(analysis: &Analysis, name: &str) -> String {
    let sym = analysis.interner.lookup(name);
    let text = sym.and_then(|s| analysis.env.slot(s)).and_then(|b| b.meaning.as_macro().cloned());
    text.map(|m| satex::engine::tex::detokenize(&m.replacement_text, &analysis.interner)).unwrap_or_default()
}

/// A loop of a few hundred steps that only counts: what it leaves is the count in `\m`.
const COUNTING: &str = "\\newcount\\n \\newcount\\m
\\def\\upto#1{{\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<#1 \\expandafter\\step\\fi}\\step\\global\\m=\\n}}
";

#[test]
fn a_rerun_replays_the_calls_its_first_run_kept() {
    if !installed() {
        return;
    }
    let text = format!(
        "\\documentclass{{article}}\n{COUNTING}\\begin{{document}}\n\\section{{One}}\\label{{one}}\n\\upto{{299}}\\upto{{300}}\\upto{{300}}\nSee \\ref{{one}}.\n\\end{{document}}\n"
    );
    let (on, off) = (carried_build("pure", &text, 1), carried_build("pure", &text, 0));
    assert_eq!((on.len(), off.len()), (2, 2), "a label and its reference take two runs");
    let ([first, rerun], [first_off, rerun_off]) = (&on[..], &off[..]) else { unreachable!() };
    assert_eq!(first.steps, first_off.steps, "the first run carries nothing in");
    let [_, replayed, saved] = rerun.call_memo_carried;
    assert!(replayed > 0, "no kept effect of the first run was replayed: {:?}", rerun.call_memo_carried);
    let memo = |a: &Analysis| (a.steps, a.call_memo, a.call_memo_carried);
    let apart = rerun.tex_steps().abs_diff(rerun_off.tex_steps());
    assert_eq!(apart, 0, "TeX's steps whichever calls replayed: {:?} {:?}", memo(rerun), memo(rerun_off));
    assert!(
        rerun.steps + saved / replayed <= rerun_off.steps,
        "{} steps carried, {} not",
        rerun.steps,
        rerun_off.steps
    );
    assert_eq!(first_difference(&said_but_steps(rerun), &said_but_steps(rerun_off)), None);
}

/// Bug: the key hashed file numbers, and a carried effect naming a file with another number was dropped ("files
/// numbered apart", 8.7 % of a thesis's missed steps in run 2).
#[test]
fn a_rerun_replays_calls_of_a_file_it_numbers_otherwise() {
    if !installed() {
        return;
    }
    // `\input` of a name the project scan cannot read: the file is numbered as the run reads it.
    let own = "\\immediate\\openout\\own=notes.own \\immediate\\write\\own{\\relax}\\immediate\\closeout\\own";
    let text = &format!(
        "\\documentclass{{article}}\n\\newcount\\n\\newwrite\\own\n\\begin{{document}}\n\\IfFileExists{{notes.own}}{{\\input{{notes.own}}}}{{}}\\def\\which{{keeping}}\\input{{\\which}}\n\\section{{One}}\\label{{one}}\n\\keep{{a}}\\keep{{b}}\\keep{{b}}\nSee \\ref{{one}}.\n{own}\n\\end{{document}}\n"
    );
    // `\last`'s text holds tokens of the file: the effect names it.
    let files = [("keeping.tex", &KEEPING.replace("\\gdef\\last{#1}", "\\gdef\\last{#1 kept}")[..])];
    let (on, off) = (carried_build_with("files", text, &files, 1), carried_build_with("files", text, &files, 0));
    assert_eq!((on.len(), off.len()), (2, 2), "a label and its reference take two runs");
    let (first, rerun, rerun_off) = (&on[0], &on[1], &off[1]);
    let number = |a: &Analysis| a.files.iter().position(|f| f.path.ends_with("keeping.tex"));
    assert_ne!(number(first), number(rerun), "the rerun numbers the file otherwise");
    // The same document reading the file in its preamble too, before its own file: numbered alike, the body's calls
    // the same (one `\input` less there is a call less to replay).
    let early = text.replace("\\begin{document}", "\\input{keeping}\n\\begin{document}");
    let named = carried_build_with("named", &early, &files, 1);
    assert_eq!(number(&named[0]), number(&named[1]), "read before the document's file, the file keeps its number");
    let [_, replayed, saved] = rerun.call_memo_carried;
    assert!(replayed > 0, "no kept effect of the first run was replayed: {:?}", rerun.call_memo_carried);
    assert_eq!([replayed, saved], named[1].call_memo_carried[1..], "replays depend on file numbers");
    assert_eq!(text_of(rerun, "last"), "b kept");
    assert_eq!(fact_texts(rerun, "last"), fact_texts(rerun_off, "last"));
    assert_eq!(first_difference(&said_but_steps(rerun), &said_but_steps(rerun_off)), None);
}

/// Bug guarded: a carried effect replayed on what the run before read gave the first run's result in the rerun (here
/// `\got` without the `x` the label adds).
#[test]
fn a_carried_effect_that_read_what_the_aux_changed_runs_again() {
    if !installed() {
        return;
    }
    let reads = "\\def\\uptoref#1{{\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<#1 \\expandafter\\step\\fi}\\step\\xdef\\got{\\the\\n\\ifcsname r@one\\endcsname x\\fi}}}\n";
    let text = format!(
        "\\documentclass{{article}}\n{COUNTING}{reads}\\begin{{document}}\n\\upto{{299}}\\upto{{300}}\\upto{{300}}\n\\uptoref{{299}}\\uptoref{{300}}\\uptoref{{300}}\n\\section{{One}}\\label{{one}}\n\\end{{document}}\n"
    );
    let (on, off) = (carried_build("aux", &text, 1), carried_build("aux", &text, 0));
    let (rerun, rerun_off) = (on.last().unwrap(), off.last().unwrap());
    assert_eq!(on.len(), 2);
    assert!(rerun.call_memo_carried[1] > 0, "the pure calls replay: {:?}", rerun.call_memo_carried);
    assert_eq!(text_of(rerun_off, "got"), "300x");
    assert_eq!(text_of(rerun, "got"), "300x", "the first run's effect replayed");
    let memo = |a: &Analysis| (a.steps, a.call_memo, a.call_memo_carried);
    let apart = rerun.tex_steps().abs_diff(rerun_off.tex_steps());
    assert_eq!(apart, 0, "TeX's steps whichever calls replayed: {:?} {:?}", memo(rerun), memo(rerun_off));
    assert_eq!(first_difference(&said_but_steps(rerun), &said_but_steps(rerun_off)), None);
}

/// Bug guarded: a carried definition named the first run's vertex by its number, which the rerun gives another site
/// (vertices are numbered as first met, and the `.aux` moves them).
#[test]
fn a_carried_definition_keeps_its_site() {
    if !installed() {
        return;
    }
    let branchy = "\\def\\uptobig#1{{\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<#1 \\expandafter\\step\\fi}\\step\\ifnum#1>299 \\gdef\\gotbig{big}\\else\\gdef\\gotsmall{small}\\fi\\global\\m=\\n}}\n";
    let text = format!(
        "\\documentclass{{article}}\n{COUNTING}{branchy}\\begin{{document}}\n\\section{{One}}\\label{{one}}\n\\uptobig{{299}}\\uptobig{{300}}\\uptobig{{300}}\nSee \\ref{{one}}.\n\\end{{document}}\n"
    );
    let (on, off) = (carried_build("defs", &text, 1), carried_build("defs", &text, 0));
    let (rerun, rerun_off) = (on.last().unwrap(), off.last().unwrap());
    assert!(rerun.call_memo_carried[1] > 0, "nothing replayed: {:?}", rerun.call_memo_carried);
    let sites = |a: &Analysis| -> Vec<String> {
        let sym = a.interner.lookup("gotbig");
        let b = sym.and_then(|s| a.env.slot(s)).cloned();
        let defs = b.map(|b| b.defs.to_vec()).unwrap_or_default();
        defs.iter().filter_map(|d| a.graph.vertex(d.site)).map(|v| at(a, v.span)).collect()
    };
    assert!(!sites(rerun_off).is_empty(), "\\gotbig has a definition site");
    assert_eq!(sites(rerun), sites(rerun_off), "go-to-definition of a carried definition");
    assert_eq!(first_difference(&said_but_steps(rerun), &said_but_steps(rerun_off)), None);
}

/// The texts the definition facts of `name` hold, detokenized: what the lints compare (S053).
fn fact_texts(analysis: &Analysis, name: &str) -> Vec<String> {
    let sym = analysis.interner.lookup(name);
    let defs = analysis.facts.defs.iter().filter(|d| Some(d.name) == sym);
    let text = |d: &satex::analysis::facts::Definition| {
        d.mac.as_ref().map(|m| satex::engine::tex::detokenize(&m.replacement_text, &analysis.interner))
    };
    defs.map(|d| format!("{}|{:?}", at(analysis, d.span), text(d))).collect()
}

/// A counting call that keeps its argument in `\last`, defined at one site of the document.
const KEEPING: &str =
    "\\def\\keep#1{{\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<300 \\expandafter\\step\\fi}\\step\\gdef\\last{#1}}}\n";

/// Bug: each `\advance` printed the register's meaning to see whether it names a quantity of the engine's own
/// (`\pagegoal`), which read `\escapechar` and formatted a text per execution.
#[test]
fn advancing_a_register_reads_no_escape_character() {
    let text = |between: &str| {
        format!(
            "\\documentclass{{article}}\n{COUNTING}\\begin{{document}}\n\\upto{{200}}\\upto{{200}}{between}\\upto{{200}}\\upto{{200}}\n\\end{{document}}\n"
        )
    };
    let (plain, _) = memo_on_off(&text(""));
    let (on, off) = memo_on_off(&text("\\escapechar=`\\|\\relax "));
    assert!(plain.call_memo[1] > 0, "a counting call replays: {:?}", plain.call_memo);
    assert_eq!(on.call_memo[1], plain.call_memo[1], "as many replays with another escape character");
    assert_eq!(first_difference(&said_but_steps(&on), &said_but_steps(&off)), None);
}

/// what `\advance`, `\multiply` and `\divide` leave is TeX's (tex.web §§ 1236-1240), whatever stands in front of them
/// or names the register: `\global`, `\globaldefs`, a group, `\afterassignment`, a `\countdef` name beside its number,
/// an integer parameter.
#[test]
fn register_arithmetic_leaves_what_tex_leaves() {
    let text = "\\documentclass{article}\n\\newcount\\n \\countdef\\x=77\n\\begin{document}\n\
        \\n=5 \\advance\\n by 3 \\edef\\ra{\\the\\n}\n\
        {\\global\\advance\\n by 1 }\\edef\\rb{\\the\\n}\n\
        {\\advance\\n by 1 }\\edef\\rc{\\the\\n}\n\
        {\\globaldefs=1 \\advance\\n by 1 }\\edef\\rd{\\the\\n}\n\
        \\def\\note{\\edef\\re{\\the\\n}}\\afterassignment\\note\\advance\\n by 2\n\
        \\x=4 \\advance\\x by 1 \\advance\\count77 by 1 \\edef\\rf{\\the\\x/\\the\\count77}\n\
        \\tracingonline=1 \\advance\\tracingonline by 1 \\edef\\rg{\\the\\tracingonline}\\tracingonline=0\n\
        \\multiply\\n by 2 \\divide\\n by 3 \\edef\\rh{\\the\\n}\n\\end{document}\n";
    let (on, off) = memo_on_off(text);
    let left =
        [("ra", "8"), ("rb", "9"), ("rc", "9"), ("rd", "10"), ("re", "12"), ("rf", "6/6"), ("rg", "2"), ("rh", "8")];
    for (name, value) in left {
        assert_eq!(text_of(&on, name), value, "\\{name}");
    }
    same_as_off(&on, &off, &left.map(|l| l.0));
}

/// Bug: a replay skipped its definitions' facts, so `\last`'s fact kept `a`. On a tikz-sankey diagram the carry changed
/// three S053 findings this way.
#[test]
fn a_replay_gives_its_definition_sites_their_last_text() {
    if !installed() {
        return;
    }
    let body = "\\keep{b}\\keep{b}\\keep{a}\\keep{b}";
    let text = |body: &str| {
        format!("\\documentclass{{article}}\n{COUNTING}{KEEPING}\\begin{{document}}\n{body}\n\\end{{document}}\n")
    };
    let mut off = crate::support::config();
    off.limits.call_memo_steps = 0;
    let (on, off) =
        (Machine::analyze(&text(body), None, &crate::support::config()), Machine::analyze(&text(body), None, &off));
    assert!(on.call_memo[1] > 0, "the second `b` replays: {:?}", on.call_memo);
    assert_eq!(fact_texts(&on, "last"), fact_texts(&off, "last"), "in one run");
    let build = text("\\section{One}\\label{one}\\keep{a}\\keep{b}\nSee \\ref{one}.");
    let (on, off) = (carried_build("texts", &build, 2), carried_build("texts", &build, 0));
    let (rerun, rerun_off) = (on.last().unwrap(), off.last().unwrap());
    assert!(rerun.call_memo_carried[1] > 0, "the carried `b` replays: {:?}", rerun.call_memo_carried);
    assert_eq!(fact_texts(rerun, "last"), fact_texts(rerun_off, "last"), "in the rerun");
    assert_eq!(first_difference(&said_but_steps(rerun), &said_but_steps(rerun_off)), None);
}

/// Bug: a call kept outside environments replayed in one, whose facts were then missing. An edited document held others
/// than a fresh run of it (`\stepcounter` in an equation, amsmath's `\futurelet` in a figure).
#[test]
fn a_replay_in_another_environment_keeps_its_facts() {
    if !installed() {
        return;
    }
    let setup = r"\newenvironment{one}{}{}\newenvironment{two}{}{}\newcommand\inside[1]{\begin{two}\keep{#1}\end{two}}";
    for body in [
        r"\keep{a}\keep{b}\begin{one}\keep{c}\keep{b}\end{one}\begin{two}\keep{b}\end{two}\keep{a}
\begin{one}\begin{two}\keep{b}\keep{b}\end{two}\keep{b}\end{one}\begin{two}\keep{a}\keep{a}\end{two}",
        r"\inside{a}\inside{a}\begin{one}\inside{a}\inside{a}\end{one}\inside{b}",
    ] {
        let text = format!(
            "\\documentclass{{article}}\n{COUNTING}{KEEPING}{setup}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"
        );
        let run = |steps| {
            let mut cfg = crate::support::config();
            cfg.limits.call_memo_steps = steps;
            Machine::analyze(&text, None, &cfg)
        };
        let (on, off) = (run(crate::support::config().limits.call_memo_steps), run(0));
        assert!(on.call_memo[1] > 0, "no call replays: {:?}", on.call_memo);
        assert_eq!(fact_texts(&on, "last"), fact_texts(&off, "last"), "{body}");
        assert_eq!(first_difference(&said_but_steps(&on), &said_but_steps(&off)), None, "{body}");
    }
}

/// Each token of the user's files the text of `name` holds, with its place.
fn text_places(analysis: &Analysis, name: &str) -> Vec<String> {
    let sym = analysis.interner.lookup(name);
    let defs = analysis.facts.defs.iter().filter(|d| Some(d.name) == sym);
    let text = defs.filter_map(|d| d.mac.as_ref()).flat_map(|m| m.replacement_text.iter());
    text.map(|t| format!("{}:{}:{}", analysis.files[usize::from(t.span.file)].path, t.span.line, t.span.col)).collect()
}

/// Bug class pinned: an effect that wrote the user's text held at that one place alone, so cleveref's lists, color's
/// `\XC@edef` and hyperref's titles ran at every use. A replay keeping the first call's places would send
/// go-to-definition to the wrong line.
#[test]
fn a_replay_writes_the_users_text_where_its_call_has_it() {
    if !installed() {
        return;
    }
    let read = "\\def\\keepit{{\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<300 \\expandafter\\step\\fi}\\step\\global\\let\\last\\held}}\n";
    let both = "\\def\\both#1{{\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<300 \\expandafter\\step\\fi}\\step\\expandafter\\gdef\\expandafter\\last\\expandafter{\\held#1}}}\n";
    for body in [
        "\\keep{b}\n\\keep{b}\n \\keep{b}",
        "\\def\\held{b}\\keepit\n\\def\\held{b}\\keepit\n \\def\\held{b}\\keepit",
        "\\def\\held{b}\\both{c}\n\\def\\held{b}\\both{c}\n \\def\\held{b}\\both{c}",
        "\\def\\held{b}\\both{\\held}\n\\def\\held{b}\\both{\\held}\n  \\both{\\held}",
    ] {
        let text = format!(
            "\\documentclass{{article}}\n{COUNTING}{KEEPING}{read}{both}\\begin{{document}}\n{body}\n\\expandafter\\def\\expandafter\\seen\\expandafter{{\\last}}\n\\end{{document}}\n"
        );
        let mut off = crate::support::config();
        off.limits.call_memo_steps = 0;
        let on = Machine::analyze(&text, None, &crate::support::config());
        let off = Machine::analyze(&text, None, &off);
        assert!(on.call_memo[1] > 1, "{body}: the second and third call replay: {:?}", on.call_memo);
        for name in ["last", "seen"] {
            assert!(!text_places(&off, name).is_empty(), "{body}: \\{name} holds text");
            assert_eq!(text_places(&on, name), text_places(&off, name), "{body}: \\{name}");
        }
        assert_eq!(first_difference(&said_but_steps(&on), &said_but_steps(&off)), None, "{body}");
    }
}

/// The call reads a macro of the kernel and one of the user's, whose definition then stands a line further down.
#[test]
fn a_replay_follows_the_users_definition_beside_the_kernels() {
    if !installed() {
        return;
    }
    let take = "\\def\\take{\\upto{300}\\global\\let\\theirs\\quad\\global\\let\\mine\\held}\n";
    let text = |uses: &str| {
        format!("\\documentclass{{article}}\n{COUNTING}{take}\\begin{{document}}\n{uses}\n\\end{{document}}\n")
    };
    let first = "\\def\\held{b}\\take\\take";
    let (on, off) = memo_on_off(&text(&format!("{first}\n{first}")));
    assert!(on.call_memo[1] > 1, "the call replays: {:?}", on.call_memo);
    for name in ["mine", "theirs"] {
        assert!(!text_places(&off, name).is_empty(), "\\{name} holds text");
        assert_eq!(text_places(&on, name), text_places(&off, name), "\\{name}");
    }
    let once = Machine::analyze(&text(first), None, &crate::support::config());
    assert_ne!(text_places(&on, "mine"), text_places(&once, "mine"), "the second definition's place, not the first's");
}

/// Each occurrence with all it says of its place, the vertex it lies within by its site.
fn placed_occurrences(a: &Analysis) -> Vec<String> {
    let name = |s: satex::engine::tex::Sym| a.interner.name(s).to_string();
    let named = |n: Option<(satex::engine::tex::Sym, satex::engine::tex::Span)>| n.map(|(s, p)| (name(s), at(a, p)));
    let row = |o: &satex::analysis::facts::Occurrence| {
        let within = a.graph.vertex(o.node).and_then(|v| v.within).and_then(|w| a.graph.vertex(w));
        format!(
            "{:?}|{}|{:?}|{}|call {:?}|site {:?}|expanded {:?}|{:?}|{:?}|{}|within {:?}",
            o.kind,
            o.key,
            o.detail,
            at(a, o.span),
            named(o.call),
            named(o.site),
            o.expanded.map(|p| at(a, p)),
            o.package.map(name),
            o.section,
            o.certain,
            within.map(|v| (name(v.name), at(a, v.span)))
        )
    };
    a.facts.occurrences.iter().map(row).collect()
}

/// Asserts that a further `body` after `defs` is one replay, not only the loop in it: a few steps.
#[track_caller]
fn assert_whole(defs: &str, body: &str) {
    let steps = |n: usize| {
        let uses = format!("{body}\n").repeat(n);
        let text =
            format!("\\documentclass{{article}}\n{COUNTING}{defs}\n\\begin{{document}}\n{uses}\\end{{document}}\n");
        Machine::analyze(&text, None, &crate::support::config()).steps
    };
    let more = steps(9) - steps(5);
    assert!(more < 4 * 25, "{body}: four more uses took {more} steps");
}

/// Bug class pinned: a call that said or wrote something was never kept, so each `\cite`, `\ref` and `\label` ran whole
/// again; and a replay that said it at the first call's place, or lost a line.
#[test]
fn a_replay_writes_what_its_run_wrote() {
    if !installed() {
        return;
    }
    let defs = r"\newwrite\out \immediate\openout\out=lines.tex
\def\spin{\n=0 \def\step{\advance\n 1 \ifnum\n<300 \expandafter\step\fi}\step}
\def\say#1{{\spin\immediate\write\out{\string\gdef\string\got{\string\got\space #1}}\immediate\write17{LaTeX Warning: Reference `#1' on page 1 undefined}}}
\def\cites#1{{\spin\immediate\write\csname @auxout\endcsname{\string\citation{#1}}\expandafter\let\expandafter\z\csname b@#1\endcsname}}
\def\later#1{{\spin\write\csname @auxout\endcsname{\string\newlabel{#1}{{\thepage}{}}}}}
\def\deep#1{{\spin\say{#1}\cites{#1}\later{#1}}}
\def\levels{{\spin\gdef\foomark{}\write\csname @auxout\endcsname{\string\@writefile{toc}{\string\contentsline{foo}{Title}{1}}}}}
\def\line{{\spin\immediate\write17{On input line \the\inputlineno\space of \the\inputlineno.}}}
\def\lines{{\spin\count0=\inputlineno \immediate\write17{On \the\numexpr14-\inputlineno, \the\count0.}\edef\here{\the\inputlineno}\immediate\write17{\here}}}
\def\decl#1{{\spin\expandafter\gdef\csname x@#1\endcsname{1}}}
\def\got{}";
    for (body, whole) in [
        (r"\say{a}", true),
        (r"\cites{a}", true),
        (r"\later{a}", false),
        (r"\deep{a}", false),
        (r"\say{\deep{a}\relax a}", false),
        (r"\levels", false),
        (r"\decl{a}", true),
        (r"See \cite{k} and \ref{u}.", false),
        (r"\footnote{See \deep{a}}", false),
        (r"\line", true),
        (r"\lines", false),
    ] {
        let uses = format!("{body}\n {body} {body}\n\n\\section{{Two}}\n  {body}\\textbf{{{body}}}");
        let text = format!(
            "\\documentclass{{article}}\n{COUNTING}{defs}\n\\begin{{document}}\n{uses}\n\\newpage {body}\n\\immediate\\closeout\\out \\input{{lines}}\n\\end{{document}}\n"
        );
        for fast in [true, false] {
            let (on, off) = memo_on_off_in(&text, None, fast);
            assert!(on.call_memo[1] > 0, "{body}: a call replays: {:?}", on.call_memo);
            assert_eq!(first_difference(&placed_occurrences(&on), &placed_occurrences(&off)), None, "{body}");
            assert_eq!(text_of(&on, "got"), text_of(&off, "got"), "{body}: the file read back");
            assert_eq!(first_difference(&said_but_steps(&on), &said_but_steps(&off)), None, "{body}");
            assert_eq!(on.tex_steps(), off.tex_steps(), "{body}");
            assert_eq!(on.facts.written_files, off.facts.written_files, "{body}");
        }
        if whole {
            assert_whole(defs, body);
        }
    }
}

/// Bug class pinned: every colour change (`\color` restores with `\aftergroup`) ran again, as would a label under
/// cleveref; a replay dropping the tokens would lose the restore.
#[test]
fn a_replay_gives_its_group_the_same_last_tokens() {
    if !installed() {
        return;
    }
    let defs = r"\def\add#1{\global\advance\m by #1 \xdef\log{\log,#1}}\def\log{}
\def\late#1{{\n=0 \def\step{\advance\n 1 \ifnum\n<300 \expandafter\step\fi}\step}\aftergroup\add\aftergroup#1\let\held#1}
\def\two{\late2\late3}";
    assert_whole(r"\def\leave{\upto{300}\aftergroup\relax\aftergroup\relax}", r"{\leave}");
    let body = r"{\late1}{\late1} {\late1\two}{\two\late1\two}
 {\late1 {\two}\late3}\begingroup\two\two\endgroup \textcolor{red}{a}\textcolor{red}{a} \textcolor{red}{a}";
    let text = format!(
        "\\documentclass{{article}}\n\\usepackage{{xcolor}}\n{COUNTING}{defs}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"
    );
    for fast in [true, false] {
        let (on, off) = memo_on_off_in(&text, None, fast);
        assert!(on.call_memo[1] >= 8, "the calls replay: {:?}", on.call_memo);
        assert!(text_of(&off, "log").len() > 20, "the tokens ran: {}", text_of(&off, "log"));
        same_as_off(&on, &off, &["log", "held"]);
        assert_eq!(text_places(&on, "log"), text_places(&off, "log"));
        assert_eq!(on.tex_steps(), off.tex_steps());
    }
}

/// Bug class pinned: a run that set a colour was never kept, so its literal stood at the user's call; and a replay
/// losing what its run did to the colour stack.
#[test]
fn a_replay_keeps_its_runs_color_stack() {
    if !installed() {
        return;
    }
    assert_whole("\\usepackage{xcolor}\\newsavebox\\one\\def\\c{\\upto{300}\\sbox\\one{\\color{red}}}", "\\c");
    let text = format!(
        "\\documentclass{{article}}\n\\usepackage{{xcolor}}\n{COUNTING}\\newsavebox\\one\n\\def\\c{{\\upto{{300}}\\sbox\\one{{\\color{{red}}}}}}\n\\begin{{document}}\n{}\\end{{document}}\n",
        "\\c\n".repeat(6)
    );
    for fast in [true, false] {
        let (on, off) = memo_on_off_in(&text, None, fast);
        assert!(on.call_memo[1] > 0, "{:?}", on.call_memo);
        let rows = |a: &Analysis| {
            let row = |c: &satex::analysis::facts::ColorStack| format!("{:?} {:?} {}", c.stack, c.op, at(a, c.span));
            a.facts.color_stack.iter().map(row).collect::<Vec<_>>()
        };
        assert!(rows(&off).len() >= 12, "{:?}", rows(&off));
        assert_eq!(rows(&on), rows(&off));
        assert!(on.facts.literals.iter().eq(off.facts.literals.iter()), "a literal stands elsewhere");
    }
}

/// Bug class pinned: what a run left for the later rules, and no counter of a kept effect names, was lost by a replay:
/// the calls after the `\input` used no key.
#[test]
fn a_replay_declares_the_keys_its_run_declared() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-incremental-keys-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let calls = "\\decl{aa}\n\\give{aa}\n".repeat(4);
    std::fs::write(dir.join("sub.tex"), &calls).unwrap();
    let text = format!(
        "\\documentclass{{article}}\n{COUNTING}\\def\\decl#1{{{{\\upto{{300}}\\expandafter\\gdef\\csname x@#1\\endcsname{{1}}}}}}\n\\def\\give#1{{\\decl{{#1}}\\relax}}\n\\begin{{document}}\n\\input{{sub}}\n{calls}\\end{{document}}\n"
    );
    let path = dir.join("doc.tex");
    std::fs::write(&path, &text).unwrap();
    for fast in [true, false] {
        let (on, off) = memo_on_off_in(&text, Some(&path), fast);
        assert!(on.call_memo[1] > 4, "the calls replay: {:?}", on.call_memo);
        let keys = |a: &Analysis| placed_occurrences(a).into_iter().filter(|o| o.contains("|aa|")).collect::<Vec<_>>();
        assert_eq!(keys(&off).len(), 16, "{:#?}", keys(&off));
        assert_eq!(keys(&on), keys(&off));
        same_as_off(&on, &off, &[]);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bug: the rest's first read was counted in the kept steps and again when the replay read it, so `tex_steps` depended
/// on which calls replayed.
#[test]
fn a_call_that_ends_early_replays_its_steps() {
    if !installed() {
        return;
    }
    let spin = "\\def\\spin{\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<300 \\expandafter\\step\\fi}\\step}";
    for (defs, uses) in [
        ("\\def\\b#1{\\relax}\\def\\a{\\spin\\b}", "\\a x\\a x\\a x\\a x\\a x"),
        ("\\def\\a{\\spin\\endgroup}", "\\begingroup\\a\\begingroup\\a\\begingroup\\a\\begingroup\\a x"),
    ] {
        let text = format!(
            "\\documentclass{{article}}\n{COUNTING}{spin}{defs}\n\\begin{{document}}\n{uses}\n\\end{{document}}\n"
        );
        let mut off = crate::support::config();
        off.limits.call_memo_steps = 0;
        let on = Machine::analyze(&text, None, &crate::support::config());
        let off = Machine::analyze(&text, None, &off);
        assert!(on.call_memo[1] > 0, "{defs}: a call replays: {:?}", on.call_memo);
        assert_eq!(on.tex_steps(), off.tex_steps(), "{defs}: {:?}", on.call_memo);
    }
}

/// `\spin` (work enough to keep) and `defs`, then `uses` as the body.
fn spun(defs: &str, uses: &str) -> String {
    let spin = "\\def\\spin{\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<300 \\expandafter\\step\\fi}\\step}";
    format!("\\documentclass{{article}}\n{COUNTING}{spin}{defs}\n\\begin{{document}}\n{uses}\n\\end{{document}}\n")
}

/// Bug class pinned: a replay of the inner call closed the group first and then told its steps, that it approximated
/// and that it named an unknown value, so the outer effect kept at the close lacked them.
#[test]
fn a_call_that_ends_in_a_replay_holds_all_that_replay_did() {
    if !installed() {
        return;
    }
    let defs = "\\def\\in{\\spin\\endgroup}\\def\\out{\\spin\\relax\\in}";
    let uses = "\\begingroup\\in\\begingroup\\in\\begingroup\\out\\begingroup\\out\\begingroup\\out x";
    let (on, off) = memo_on_off(&spun(defs, uses));
    assert!(on.call_memo[1] > 2, "the outer call replays, and the inner within it: {:?}", on.call_memo);
    assert_eq!(on.tex_steps(), off.tex_steps(), "{:?}", on.call_memo);
}

/// Bug class pinned: a replay named every use at the place of the recorded run, so the first name's text counted twice
/// and the second's never. Only the user's tokens that a run wrote were followed, not those it ran.
#[test]
fn a_replay_uses_a_read_text_where_it_stands_now() {
    if !installed() {
        return;
    }
    let defs = "\\def\\hook{}\n\\def\\one{\\hook x}\n\\def\\two{\\hook x}\n\\def\\put{\\spin\\now}\\def\\keep#1{\\spin\\def\\kept{#1}}";
    for uses in [
        "\\let\\now\\one\\put\\put\\let\\now\\two\\put\\put",
        "\\edef\\now{\\unexpanded\\expandafter{\\one}}\\put\\put\\edef\\now{\\unexpanded\\expandafter{\\two}}\\put\\put",
        "\\expandafter\\keep\\expandafter{\\one}\\kept\\expandafter\\keep\\expandafter{\\two}\\kept\\expandafter\\keep\\expandafter{\\one}\\kept",
    ] {
        let (on, off) = memo_on_off(&spun(defs, uses));
        assert!(on.call_memo[1] > 0, "a call replays: {:?}", on.call_memo);
        assert_eq!(first_difference(&said(&on), &said(&off)), None, "{uses}");
    }
}

/// Bug class pinned: the characters were equal, so a replay named the use at the stored text or, the other way round,
/// left out the use and the slot at the user's.
#[test]
fn a_replay_stands_for_tokens_that_count_as_its_runs_did() {
    if !installed() {
        return;
    }
    let defs = "\\def\\seven{7}\\expandafter\\def\\csname n@7\\endcsname{}\\def\\take#1{\\spin\\csname n@#1\\endcsname}\
                \\def\\named{\\spin\\csname n@\\now\\endcsname}";
    let (stored, own) = ("\\expandafter\\take\\seven", "\\take7");
    let (kept, new) = ("\\let\\now\\seven\\named\\named", "\\def\\now{7}\\named\\named");
    for uses in [
        [stored, stored, own, own, stored, own].join("\n\n"),
        [own, own, stored, stored, own, stored].join("\n\n"),
        [kept, new, kept].join("\n\n"),
    ] {
        let (on, off) = memo_on_off(&spun(defs, &uses));
        assert!(on.call_memo[1] > 0, "a call replays: {:?}", on.call_memo);
        assert_eq!(first_difference(&said(&on), &said(&off)), None, "{uses}");
    }
}

/// Bug class pinned: a replay in the document named the package's site, so the document's definition was missing.
#[test]
fn a_replay_defines_in_the_package_it_stands_in() {
    if !installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("replayed-in-package"));
    let spin = "\\def\\spin{\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<300 \\expandafter\\step\\fi}\\step}";
    std::fs::write(dir.join("own.sty"), format!("{COUNTING}{spin}\\def\\go{{\\spin\\def\\made{{1}}}}\n\\go\n\\go\n"))
        .unwrap();
    let text = "\\documentclass{article}\n\\usepackage{own}\n\\begin{document}\n\\go\n\\go\n\\go\n\\end{document}\n";
    let main = dir.join("main.tex");
    std::fs::write(&main, text).unwrap();
    let (on, off) = memo_on_off_in(text, Some(&main), true);
    assert!(on.call_memo[1] > 0, "a call replays: {:?}", on.call_memo);
    assert_eq!(first_difference(&said(&on), &said(&off)), None);
}

/// Bug class pinned: a replay named the site of the recorded run's argument, so the definition at the call's was
/// missing.
#[test]
fn a_replay_defines_a_name_where_its_argument_stands() {
    if !installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("replayed-definition"));
    let spin = "\\def\\spin{\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<300 \\expandafter\\step\\fi}\\step}";
    std::fs::write(dir.join("own.sty"), format!("{COUNTING}{spin}\\def\\give#1{{\\spin\\def#1{{1}}}}\n")).unwrap();
    let uses = "\\give\\made\n".repeat(3);
    let again = "\\def\\again{\\give\\made}\n\\again\n\\again\n";
    let text = format!(
        "\\documentclass{{article}}\n\\usepackage{{own}}\n\\begin{{document}}\n{uses}{again}\\end{{document}}\n"
    );
    let main = dir.join("main.tex");
    std::fs::write(&main, &text).unwrap();
    let (on, off) = memo_on_off_in(&text, Some(&main), true);
    assert!(on.call_memo[1] > 0, "a call replays: {:?}", on.call_memo);
    assert_eq!(first_difference(&said(&on), &said(&off)), None);
}

/// Bug class pinned: a message named the number by its steps, so runs that came to it otherwise (a package read, a
/// package served) said it differently (`\c@figure=\count` of figures-floats/tagged-gallery).
#[test]
fn a_message_with_an_unknown_number_says_the_same_after_more_steps() {
    if !installed() {
        return;
    }
    let messages = |before: &str| -> Vec<String> {
        let text = format!(
            "\\documentclass{{article}}\n\\begin{{document}}\n{before}\\message{{got \\number\\pdfuniformdeviate 90}}\n\\end{{document}}\n"
        );
        let facts = Machine::analyze(&text, None, &crate::support::config()).facts;
        let kept = facts.occurrences.iter().map(|o| o.key.to_string()).filter(|key| key.starts_with("got "));
        kept.collect()
    };
    let said = messages("");
    assert!(said.len() == 1 && said[0].contains("unknown digits"), "one message of an unknown number: {said:?}");
    assert_eq!(messages("\\relax\\relax"), said);
}

/// Bug class pinned: an edit that took `\begin{document}` away reran on the empty `.toc` its first run left, which no
/// build from nothing reads.
#[test]
fn an_edit_that_leaves_nothing_to_read_ends_as_a_build_from_nothing() {
    if !installed() {
        return;
    }
    let cfg = crate::support::config();
    let dir = crate::support::tmp_root().join("nothing-to-read");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("main.tex");
    let text = "\\documentclass{article}\n\\begin{document}\n\\tableofcontents\n\\section{One}\n\\end{document}\n";
    let edited = text.replace("\\begin{document}", "\\bgein{document}");
    std::fs::write(&path, text).unwrap();
    let mut checkpoints = Checkpoints::new(&cfg);
    Machine::build(&mut checkpoints, text, &path, &cfg, true);
    let now = Machine::build(&mut checkpoints, &edited, &path, &cfg, true);
    drop(checkpoints);
    let fresh = Machine::build(&mut Checkpoints::new(&cfg), &edited, &path, &cfg, true);
    assert_eq!(first_difference(&said(&now), &said(&fresh)), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bug class pinned: such a run read past its text, so it was never kept and all of `\section`, `\item` or `\color` ran
/// at every use.
#[test]
fn a_call_that_looks_past_its_end_replays_up_to_the_look() {
    if !installed() {
        return;
    }
    let seen = "\\def\\seen{\\xdef\\got{\\got[\\meaning\\nx]}}\\def\\got{}";
    for defs in [
        "\\def\\a{\\spin\\futurelet\\nx\\seen}",
        "\\def\\b{\\futurelet\\nx}\\def\\a{\\spin\\b\\seen}",
        "\\def\\b#1{\\futurelet\\nx#1}\\def\\a{\\spin\\b\\seen}",
        "\\def\\a{\\spin\\xdef\\got{\\got.}\\ignorespaces}",
        "\\def\\a{\\spin\\let\\nx\\relax\\seen\\ignorespaces}",
    ] {
        let (on, off) = memo_on_off(&spun(&format!("{seen}{defs}"), "\\a x\\a x\\a y\\a  z\\a{}\\a[\\a\\a"));
        assert!(on.call_memo[1] > 3, "{defs}: the later calls replay: {:?}", on.call_memo);
        assert_eq!(on.tex_steps(), off.tex_steps(), "{defs}: {:?}", on.call_memo);
        same_as_off(&on, &off, &["got"]);
    }
}

/// Bug class pinned: the letters counted as something no replay does, so the whole computation ran at every use. A
/// replay setting the first call's letters again would give `\wide` the first font's width and the text the first
/// call's places.
#[test]
fn a_call_that_ends_in_letters_replays_its_work_and_sets_them_anew() {
    if !installed() {
        return;
    }
    let uses = "\\a{vu}\\a{vu}\n\n\\a{vu}, \\textbf{\\a{vu}}\\setbox0\\hbox{\\a{vu}}\\xdef\\wide{\\the\\wd0}\\setbox0\\hbox{\\bfseries\\Huge\\a{vu}}\\xdef\\huge@{\\the\\wd0}\n\n  \\a{vu}";
    for defs in [
        "\\def\\a#1{\\spin\\edef\\r{#1 w}\\r}",
        "\\def\\a#1{\\spin\\edef\\r{AV #1}\\expandafter\\b\\expandafter{\\r}}\\def\\b#1{#1}",
        "\\def\\a#1{\\spin V\\relax A#1 w}",
    ] {
        let defs = format!("\\catcode`\\@=11 {defs}");
        // each effect looked up: which are exact, not which are worth a look
        let mut cfg = crate::support::config();
        cfg.limits.call_memo_dry = 0;
        let (on, off) = memo_on_off_with(&spun(&defs, uses), None, cfg);
        // two calls' work at least: 300 rounds of `\\spin`, more than ten tokens each
        assert!(on.call_memo[2] > 2 * 300 * 10, "{defs}: the later calls replay: {:?}", on.call_memo);
        assert_ne!(text_of(&off, "wide"), text_of(&off, "huge@"), "{defs}: the fonts differ");
        assert_eq!(on.tex_steps(), off.tex_steps(), "{defs}: {:?}", on.call_memo);
        let text = |a: &Analysis| postcard::to_allocvec(&a.facts.text).expect("serializable");
        assert!(text(&on) == text(&off), "{defs}: the text set differs");
        same_as_off(&on, &off, &["wide", "huge@"]);
    }
}

/// Bug class pinned: such a run was never kept, so `\begin` and box openers ran at every use. A replay putting all
/// assignments in one group would give `\mid` or `\after` the text of the inner group.
#[test]
fn a_call_that_leaves_groups_open_replays_them() {
    if !installed() {
        return;
    }
    let end = "\\xdef\\got{\\got[\\v\\w\\z\\g]}\\endgroup\\xdef\\got{\\got[\\v\\w\\z\\g]}\\endgroup\\xdef\\got{\\got[\\v\\w\\z\\g]}";
    let names = "\\def\\got{}\\def\\v{0}\\def\\w{0}\\def\\z{0}\\def\\g{0}";
    let sets = format!("{names}\\def\\fresh{{\\def\\v{{0}}\\def\\w{{0}}\\def\\z{{0}}\\def\\g{{0}}}}\\def\\e{{{end}}}");
    for open in [
        "\\def\\a{\\begingroup\\begingroup\\spin\\def\\v{1}}",
        "\\def\\a{\\spin\\def\\v{1}\\begingroup\\def\\v{2}\\def\\w{2}\\begingroup\\def\\v{3}\\def\\z{3}}",
        "\\def\\a{\\spin\\begingroup\\def\\v{1}\\gdef\\v{2}\\begingroup\\gdef\\g{1}\\def\\g{2}}",
        "\\def\\a{\\begingroup\\def\\v{1}\\gdef\\v{2}\\def\\v{3}\\spin\\begingroup\\def\\v{4}}",
        "\\def\\a{\\spin\\def\\v{1}\\gdef\\w{1}\\begingroup\\def\\w{2}\\begingroup\\def\\v{3}\\gdef\\v{4}}",
        "\\def\\a{\\spin\\gdef\\v{1}\\def\\v{2}\\begingroup\\def\\v{3}\\begingroup\\def\\v{4}}",
        "\\def\\b#1{\\def\\z{#1}}\\def\\a{\\spin\\begingroup\\def\\v{1}\\begingroup\\def\\v{2}\\b}",
        "\\def\\a{\\spin\\begingroup\\def\\v{1}\\begingroup\\def\\v{2}\\futurelet\\nx\\relax}",
    ] {
        let uses = "\\fresh\\a x\\e \\fresh\\a x\\e \\fresh\\a x\\e {\\fresh\\a x\\e \\fresh\\a x\\e}\\xdef\\got{\\got\\v\\w}{{\\fresh\\a x\\e}\\xdef\\got{\\got\\v\\w}}";
        let (on, off) = memo_on_off(&spun(&format!("{sets}{open}"), uses));
        let both = open.contains("\\gdef\\v{1}\\def\\v{2}\\begingroup");
        assert!(both || on.call_memo[1] > 2, "{open}: the later calls replay: {:?}", on.call_memo);
        assert_eq!(on.tex_steps(), off.tex_steps(), "{open}: {:?}", on.call_memo);
        same_as_off(&on, &off, &["got"]);
    }
}

/// Bug class pinned: the kept effect held the last value alone, as a global one, and its replay in a group left that
/// value after the group.
#[test]
fn a_name_set_globally_then_locally_replays_in_a_group() {
    if !installed() {
        return;
    }
    let defs = "\\def\\a{\\spin\\gdef\\v{1}\\def\\v{2}}";
    let (on, off) = memo_on_off(&spun(defs, "\\a\\a\\a{\\a\\xdef\\in{\\v}}\\xdef\\out{\\v}"));
    assert_eq!((text_of(&off, "in"), text_of(&off, "out")), ("2".into(), "1".into()));
    same_as_off(&on, &off, &["in", "out"]);
}

/// Bug class pinned: variants merged without comparing the texts their runs gave definition sites, so the site's fact
/// (S053) showed the variant kept first.
#[test]
fn variants_that_gave_a_site_other_texts_are_not_merged() {
    if !installed() {
        return;
    }
    let body =
        "\\def\\see{{\\upto{300}\\edef\\seen{\\sw}}}\\def\\sw{p}\\see\\see\\def\\sw{q}\\see\\see\\def\\sw{p}\\see";
    let text = format!("\\documentclass{{article}}\n{COUNTING}\\begin{{document}}\n{body}\n\\end{{document}}\n");
    let mut off = crate::support::config();
    off.limits.call_memo_steps = 0;
    let on = Machine::analyze(&text, None, &crate::support::config());
    let off = Machine::analyze(&text, None, &off);
    assert!(on.call_memo[1] > 0, "a call replays: {:?}", on.call_memo);
    assert_eq!(fact_texts(&on, "seen"), fact_texts(&off, "seen"));
}

/// `body` set in one paragraph after the counting loop and `\probe`, which counts and then
/// keeps in `\got` the space factor of the list being built.
fn in_a_paragraph(body: &str, memo: bool) -> Analysis {
    let probe = "\\def\\probe{{\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<300 \\expandafter\\step\\fi}\\step\\xdef\\got{\\the\\spacefactor}}}\n";
    let text =
        format!("\\documentclass{{article}}\n{COUNTING}{probe}\\begin{{document}}\nx{body}\n\\end{{document}}\n");
    let mut cfg = crate::support::config();
    if !memo {
        cfg.limits.call_memo_steps = 0;
    }
    Machine::analyze(&text, None, &cfg)
}

/// `text` analysed with kept effects from `steps` on (0: none) and the fast tier `fast`.
fn with_memo(text: &str, steps: u32, fast: bool) -> Analysis {
    let mut cfg = crate::support::config();
    cfg.limits.call_memo_steps = steps;
    cfg.fast = fast;
    Machine::analyze(text, None, &cfg)
}

/// Everything a run says of the text it set: findings, marks, pages, lines and overfull ones, and
/// the modes each macro expanded in.
fn set_text(a: &Analysis) -> String {
    let mut over: Vec<_> = a.facts.overfull.iter().map(|o| format!("{o:?}")).collect();
    over.sort();
    let text = serde_json::to_string_pretty(&a.facts.text).expect("serializable");
    let modes: Vec<_> =
        a.facts.expansions.iter().map(|e| format!("{} {:?} {:?}", at(a, e.span), e.count, e.mode)).collect();
    format!("{:#?}\n{text}\n{over:#?}\n{modes:#?}", said_but_steps(a))
}

/// Bug class pinned: an effect was kept only where a run left the list and the text's marks alone, so every paragraph's
/// end ran in full; one replaying the run's marks instead would end the first paragraph again. Also the graph lacked
/// the edges from a replayed `\par` to the calls its run made, so it could not tell whether a call had replayed.
#[test]
fn the_end_of_a_paragraph_replays_on_another_paragraph() {
    if !installed() {
        return;
    }
    let usual = crate::support::config().limits.call_memo_steps;
    let plain = ["One ends so.", "Two is it.", "Three 3.", "Four, far.", "Five off.", "Six fi.", "Seven \\textbf{up}."];
    let plain = format!("\\documentclass{{article}}\n\\begin{{document}}\n{}\n\\end{{document}}\n", plain.join("\n\n"));
    let on = with_memo(&plain, usual, true);
    assert!(on.call_memo[2] > 3 * 300, "a plain paragraph's end replays: {:?}", on.call_memo);
    let off = with_memo(&plain, 0, true);
    assert_eq!(set_text(&on), set_text(&off));
    assert_eq!(graph_and_facts(&on), graph_and_facts(&off), "the replayed `\\par` has the edges of the run");
    let words = "some words that fill the line ".repeat(9);
    let body = format!(
        "One.\n\nTwo two.\n\n{words}.\n\nThree.\n\n\\begin{{minipage}}{{3cm}}In a box.\n\n{words}.\n\nEnd.\\end{{minipage}}\n\n\
         \\hbox to 30cm{{wide}}x.\n\n\\noindent\\rule{{30cm}}{{1pt}}.\n\n{words}{words}.\n\nLast.\n\nEnd.\n\n"
    );
    let text = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\\end{{document}}\n");
    let off = with_memo(&text, 0, true);
    let on = with_memo(&text, usual, true);
    assert!(on.call_memo[2] > 6 * 150, "the later paragraphs' ends replay: {:?}", on.call_memo);
    for steps in [100, 5, 1] {
        for fast in [true, false] {
            assert_eq!(set_text(&with_memo(&text, steps, fast)), set_text(&off), "from {steps} steps, tier {fast}");
        }
    }
}

/// Bug class pinned: an effect that answers for the paragraph of the call it was recorded at.
#[test]
fn what_hangs_on_the_end_of_a_paragraph_is_not_replayed_from_another() {
    if !installed() {
        return;
    }
    let words = "some words that fill the line ".repeat(7);
    let spin = "\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<60 \\expandafter\\step\\fi}\\step";
    for end in [
        "\\par",
        "\\unskip\\par",
        "\\hangindent=2cm \\par",
        "\\hsize=3cm \\par\\hsize=10cm ",
        "\\par\\xdef\\got{\\the\\prevgraf}",
        "\\par\\xdef\\got{\\the\\lastskip,\\the\\lastnodetype}",
        "\\xdef\\got{\\the\\lastskip,\\the\\lastnodetype}\\unskip\\xdef\\gut{\\the\\lastnodetype}\\par",
        "\\par\\xdef\\got{\\the\\prevdepth}",
        "\\par\\xdef\\got{\\the\\pagetotal}",
        "\\vadjust{\\penalty-10000 }\\par",
        "\\par\\penalty-10000 ",
        "\\par\\vskip 3pt\\par",
        "\\begingroup\\leftskip=1cm \\par\\endgroup",
        "\\begingroup\\par\\parindent=3cm \\endgroup\\indent",
        "\\par\\noindent y",
        "\\badness=3 \\par\\xdef\\got{\\the\\badness}",
        "\\setbox0=\\vbox{z\\par}\\par",
        "\\setbox0=\\hbox{\\relax\\gut}\\par\\got",
        "\\ifhmode\\par\\else\\vskip 1pt \\fi",
    ] {
        let uses = [
            "a.",
            "b ",
            "",
            &words,
            "c\\/",
            "d\\kern1pt",
            "e\\hskip 2pt",
            "f.",
            &words,
            "\\vadjust{\\penalty-10000 }g",
        ]
        .map(|w| format!("{w}\\finish\n\\message{{\\got\\gut}}\\finish\n"))
        .concat();
        let text = format!(
            "\\documentclass{{article}}\n{COUNTING}\\def\\got{{}}\\def\\gut{{}}\\def\\finish{{{spin}{end}}}\n\\begin{{document}}\n{uses}\\end{{document}}\n"
        );
        let off = with_memo(&text, 0, true);
        for (steps, fast) in [(100, true), (5, true), (5, false), (1, true)] {
            assert_eq!(
                set_text(&with_memo(&text, steps, fast)),
                set_text(&off),
                "{end} from {steps} steps, tier {fast}"
            );
        }
    }
}

/// Bug: a kept effect compared the list's size at its start, so the third `\upto` after two words ran again, as did
/// every pure call between text (129k refusals in one sankey diagram).
#[test]
fn a_kept_effect_that_never_looked_at_the_list_stands_after_text() {
    if !installed() {
        return;
    }
    let (apart, close) = (
        in_a_paragraph("\\upto{300}\\upto{300} two words \\upto{300}", true),
        in_a_paragraph("\\upto{300}\\upto{300}\\upto{300}", true),
    );
    assert!(close.call_memo[1] > 0, "the third call replays the second: {:?}", close.call_memo);
    assert_eq!(apart.call_memo[1], close.call_memo[1], "words between the calls: {:?}", apart.call_memo);
    let off = in_a_paragraph("\\upto{300}\\upto{300} two words \\upto{300}", false);
    assert_eq!(apart.tex_steps(), off.tex_steps(), "TeX's steps whichever calls replayed");
}

/// Bug guarded: a kept effect dropping the list from what it needs, though its run read it, replays the first answer
/// (`\two` equal to `\one`).
#[test]
fn a_kept_effect_that_looked_at_the_list_runs_again_after_text() {
    if !installed() {
        return;
    }
    let body = "\\probe\\probe\\probe\\xdef\\one{\\got}. \\probe\\xdef\\two{\\got}\\probe\\xdef\\three{\\got}y\\probe\\xdef\\four{\\got}";
    let (on, off) = (in_a_paragraph(body, true), in_a_paragraph(body, false));
    assert!(on.call_memo[1] > 0, "the probes at one list replay: {:?}", on.call_memo);
    assert_ne!(text_of(&off, "one"), text_of(&off, "two"), "the list differs");
    assert_ne!(text_of(&off, "three"), text_of(&off, "four"), "a word being set ends");
    for name in ["one", "two", "three", "four"] {
        assert_eq!(text_of(&on, name), text_of(&off, name), "\\{name}");
    }
    assert_eq!(first_difference(&said_but_steps(&on), &said_but_steps(&off)), None);
}

/// A list `\L` of items each followed by a comma; a membership test `\inl` as microtype's `\MT@in@clist` (the list's
/// text taken whole by one argument scan); `\reg` appending an item not in the list by `\xdef\L{\L…}`; and `\work`:
/// `\<reg>`, then eight calls of `\x`. One `\x` is 41 steps, below `limits.call_memo_steps`, so only a whole `\work`
/// is kept, and any replay is one of `\work`.
fn listed(reg_defs: &str, reg: &str, body: &str) -> String {
    format!(
        "\\documentclass{{article}}\n\\makeatletter\n\\let\\L\\@empty \\newif\\ifinl\n\
         \\def\\inl#1#2{{\\def\\r@a##1,#1,##2##3\\@nnil{{\\ifx##2\\@empty\\inlfalse\\else\\inltrue\\fi}}%\n\
         \\expandafter\\r@a\\expandafter,#2,#1,\\@empty\\@nnil}}\n\
         \\def\\reg#1{{\\inl{{#1}}\\L \\ifinl\\else\\xdef\\L{{\\L#1,}}\\fi}}\n{reg_defs}\n\
         \\def\\y{{\\relax\\relax\\relax\\relax}}\\def\\x{{\\y\\y\\y\\y\\y\\y\\y\\y}}\n\
         \\def\\work#1{{\\{reg}{{#1}}\\x\\x\\x\\x\\x\\x\\x\\x}}\n\\makeatother\n\
         \\begin{{document}}\n{body}\n\\end{{document}}\n"
    )
}

/// Rounds of `\work` calls, the list set to each `starts` entry before its round. A call is recorded where it is met
/// again (`limits.call_memo_entries`): round 1 meets it, round 2 keeps its effects, round 3 may replay them.
fn rounds(starts: &[&str], items: &[&str]) -> String {
    let round = |items: &[&str]| items.iter().map(|i| format!("\\work{{{i}}}\\relax ")).collect::<String>();
    starts.iter().map(|s| format!("\\gdef\\L{{{s}}}{}\n", round(items))).collect()
}

/// `text` analyzed with kept effects and without.
fn memo_on_off(text: &str) -> (Analysis, Analysis) {
    memo_on_off_in(text, None, true)
}

/// [`memo_on_off`] of the file `path`, with the `fast` tier or without.
fn memo_on_off_in(text: &str, path: Option<&std::path::Path>, fast: bool) -> (Analysis, Analysis) {
    let on = satex::project::config::Config { fast, ..crate::support::config() };
    memo_on_off_with(text, path, on)
}

/// [`memo_on_off_in`] under the settings `on`.
fn memo_on_off_with(
    text: &str,
    path: Option<&std::path::Path>,
    on: satex::project::config::Config,
) -> (Analysis, Analysis) {
    let mut off = on.clone();
    off.limits.call_memo_steps = 0;
    let run = |cfg| Machine::analyze(text, path, &crate::support::alone(cfg));
    (run(on), run(off))
}

/// `on` says and leaves in `names` what `off` does.
fn same_as_off(on: &Analysis, off: &Analysis, names: &[&str]) {
    for name in names {
        assert_eq!(text_of(on, name), text_of(off, name), "\\{name}");
    }
    assert_eq!(first_difference(&said_but_steps(on), &said_but_steps(off)), None);
}

/// Bug: a kept effect guarded the list by its whole text, so every call after the list grew ran again (microtype's font
/// list in a thesis's rerun).
#[test]
fn asked_membership_replays_after_an_append() {
    if !installed() {
        return;
    }
    // Each round starts from another list without its items.
    let (on, off) = memo_on_off(&listed("", "reg", &rounds(&["", "c,", "d,"], &["a", "b"])));
    assert_eq!(text_of(&off, "L"), "d,a,b,");
    assert!(on.call_memo[1] > 0, "the third round replays the second's: {:?}", on.call_memo);
    same_as_off(&on, &off, &["L"]);
}

/// Bug: as `asked_membership_replays_after_an_append`, and a splice must not take the recorded list for the one it
/// finds.
#[test]
fn an_append_replays_on_the_list_it_finds() {
    if !installed() {
        return;
    }
    // The last round meets `b` then `a` absent, then `b` present.
    let body = rounds(&["", "c,"], &["a", "b"]) + &rounds(&["d,"], &["b", "a", "b"]);
    let (on, off) = memo_on_off(&listed("", "reg", &body));
    assert_eq!(text_of(&off, "L"), "d,b,a,");
    assert!(on.call_memo[1] > 0, "{:?}", on.call_memo);
    same_as_off(&on, &off, &["L"]);
}

/// Bug: an ask must not hide a whole read of the same list in the same call.
#[test]
fn a_list_read_whole_is_no_ask() {
    if !installed() {
        return;
    }
    let reg = "\\def\\regm#1{\\reg{#1}\\global\\let\\M\\L}";
    let (on, off) = memo_on_off(&listed(reg, "regm", &rounds(&["", "c,", "d,"], &["a", "b"])));
    assert_eq!(on.call_memo[1], 0, "{:?}", on.call_memo);
    same_as_off(&on, &off, &["L", "M"]);
}

/// Bug: only lists of characters were copied through, so a font list was read whole.
#[test]
fn a_list_of_fonts_replays_after_an_append() {
    if !installed() {
        return;
    }
    let reg = "\\font\\fa=cmr10 \\font\\fb=cmr12 \\font\\fc=cmr8 \\font\\fd=cmr9 \
               \\def\\regf#1{\\expandafter\\inl\\expandafter{\\csname f#1\\endcsname}\\L\n\
               \\ifinl\\else\\xdef\\L{\\L\\csname f#1\\endcsname,}\\fi}";
    let (on, off) = memo_on_off(&listed(reg, "regf", &rounds(&["", "\\fc,", "\\fd,"], &["a", "b"])));
    assert_eq!(text_of(&off, "L"), "\\fd ,\\fa ,\\fb ,");
    assert!(on.call_memo[1] > 0, "{:?}", on.call_memo);
    same_as_off(&on, &off, &["L"]);
}

/// Bug: a splice was applied where the text was not inert, or where the write was not the append it recorded.
#[test]
fn list_mutations_agree_with_no_kept_effects() {
    if !installed() {
        return;
    }
    let ab = ["a", "b"];
    let cases = [
        // An item that is a macro, redefined before the last round.
        ("\\def\\m{p}", "reg", rounds(&["", "\\m,"], &ab) + "\\def\\m{q}" + &rounds(&["\\m,"], &ab)),
        // A plain write of the list in the call.
        ("\\def\\regw#1{\\reg{#1}\\xdef\\L{w,\\L}}", "regw", rounds(&["", "c,", "d,"], &ab)),
        // A local append inside a group.
        (
            "\\def\\regl#1{\\begingroup\\inl{#1}\\L \\ifinl\\else\\edef\\L{\\L#1,}\\fi\\xdef\\N{\\L}\\endgroup}",
            "regl",
            rounds(&["", "c,", "d,"], &ab),
        ),
    ];
    for (defs, reg, body) in cases {
        let (on, off) = memo_on_off(&listed(defs, reg, &body));
        same_as_off(&on, &off, &["L", "N"]);
    }
}

thread_local! {
    /// `limits.call_memo_carry` of the builds [`labeled_in`] runs on this thread.
    static CARRY: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    /// This test thread's number, for [`labeled_in`]'s folder.
    static THREAD: usize = {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    };
    /// `cache.dir` of the builds [`labeled_in`] runs on this thread, if not the suite's.
    static CACHE: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// The settings [`labeled_in`] starts from.
/// `cfg` with a build of up to five runs whose first three read what the run before wrote as it is: what the tests
/// of a rerun's exact values need. By default the fourth run is the last and reads the join of the two before
/// (`budgets::a_build_that_never_settles_ends_at_its_bound_widened_and_sound`).
fn exact_runs(mut cfg: satex::project::config::Config) -> satex::project::config::Config {
    (cfg.limits.build_runs, cfg.limits.build_widen_after) = (5, 3);
    cfg
}

/// Whether the build said that its last run read joins (`build-widened`).
fn widened(a: &Analysis) -> bool {
    a.facts.diagnostics.iter().any(|d| d.code == Code::BuildWidened)
}

fn labeled_config() -> satex::project::config::Config {
    let mut cfg = exact_runs(crate::support::config());
    cfg.limits.call_memo_carry = CARRY.get();
    if let Some(dir) = CACHE.with_borrow(Clone::clone) {
        cfg.cache.dir = Some(dir);
    }
    cfg
}

/// Bug: the whole state was renumbered, kept effects with it (copied for nothing, up to `limits.call_memo_bytes` twice
/// per attempt on a thesis), and a vertex they named that the map lacked refused the rejoin ("state numbered apart").
/// The end's check that it names only its own vertices read the rerun's carried effects, which name the run before's
/// until replayed, so no rerun that carried effects ever rejoined.
#[test]
fn a_rerun_rejoins_past_an_aux_with_more_lines_while_it_carries_kept_effects() {
    if !installed() {
        return;
    }
    CARRY.set(1);
    let two = r"\ifx\r@one\undefined\else\immediate\write\@auxout{\string\newlabel{two}{{1}{1}}}\fi";
    let (full, skipped, sum) = labeled(two, "", false);
    assert_eq!((full.build_runs, skipped), (3, 0), "without rejoining");
    let (a, skipped, rejoined) = labeled(two, "", true);
    CARRY.set(0);
    assert_eq!(a.build_runs, 3);
    assert!(skipped > 0, "the rerun ran its body again");
    assert_eq!((first_difference(&said_but_steps(&a), &said_but_steps(&full)), rejoined), (None, sum));
    assert_eq!(graph_and_facts(&a), graph_and_facts(&full), "the rejoined run's graph and facts are a full run's");
}

/// Bug: the kernel's site writes and written lines stayed (3 and 7, naming vertices of an 82k-vertex kernel graph in a
/// 5k-vertex document). Renumbering lost them, so the rerun never rejoined ("state numbered apart"), depending on which
/// process built the kernel cache first. Likewise the loop watch's marks, which counted the kernel's steps, so the
/// document's checks ran in other windows than with a cached kernel.
#[test]
fn a_build_whose_first_run_interprets_the_kernel_rejoins_as_one_that_loads_it() {
    if !installed() {
        return;
    }
    let two = r"\ifx\r@one\undefined\else\immediate\write\@auxout{\string\newlabel{two}{{1}{1}}}\fi";
    let (cached, cached_skipped, _) = labeled(two, "", true);
    let dir = crate::support::tmp_root().join(format!("incremental-own-kernel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    CACHE.set(Some(dir.clone()));
    let (built, skipped, _) = labeled(two, "", true);
    CACHE.set(None);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(skipped, cached_skipped, "the rerun after the kernel's own run rejoined otherwise");
    assert_eq!(said_but_steps(&built), said_but_steps(&cached));
}

/// A thesis-like build: chapters `\include`d from `segments/<name>/`, each with an `.aux` that grows (label
/// `two:<name>` once `one` stands), with references across chapters. Gives per mode (`rejoin` off, on) what the
/// build said, its graph and facts, its final vertex count and the steps the last rejoin skipped, with the build's
/// runs and those seeded, and per rerun the last run's states it kept to meet. `apart` bounds the graph a rejoin renumbers.
#[allow(clippy::type_complexity)]
fn thesis(
    rejoin: bool,
    apart: u32,
) -> (Vec<String>, (usize, std::collections::BTreeSet<String>, [usize; 3]), u64, (u32, u32), Vec<usize>) {
    let dir =
        crate::support::tmp_root().join(format!("incremental-thesis-{}-{}", std::process::id(), THREAD.with(|t| *t)));
    let _ = std::fs::remove_dir_all(&dir);
    let chapters = ["intro", "evaluation"];
    for (c, name) in chapters.iter().enumerate() {
        let sub = dir.join("segments").join(name);
        std::fs::create_dir_all(&sub).unwrap();
        let next = chapters[(c + 1) % chapters.len()];
        let body: String = (1..=4)
            .map(|i| format!("\\section{{{name} {i}}}\\label{{{name}:{i}}}\nSee \\ref{{{next}:{i}}} on \\pageref{{{next}:{i}}}.\n\n"))
            .collect();
        let grow = format!(
            r"\ifx\r@one\undefined\else\immediate\write\@auxout{{\string\newlabel{{two:{name}}}{{{{1}}{{1}}}}}}\fi"
        );
        std::fs::write(
            sub.join(format!("{name}.tex")),
            format!("\\makeatletter{grow}\\makeatother\\label{{one}}\n{body}"),
        )
        .unwrap();
    }
    let include: String = chapters.iter().map(|c| format!("\\include{{segments/{c}/{c}}}\n")).collect();
    let text =
        format!("\\documentclass{{report}}\n\\begin{{document}}\n\\tableofcontents\n{include}\\end{{document}}\n");
    let main = dir.join("thesis.tex");
    std::fs::write(&main, &text).unwrap();
    let mut cfg = crate::support::config();
    (cfg.cache.rejoin, cfg.limits.checkpoint_steps, cfg.limits.checkpoints) = (rejoin, 1, 64);
    cfg.cache.rejoin_apart = apart;
    let mut checkpoints = Checkpoints::new(&cfg);
    let a = Machine::build(&mut checkpoints, &text, &main, &cfg, false);
    satex::project::overlay::clear();
    let _ = std::fs::remove_dir_all(&dir);
    let kept = checkpoints.kept.clone();
    (said_but_steps(&a), graph_and_facts(&a), checkpoints.skipped, (a.build_runs, checkpoints.seeded), kept)
}

/// Documents whose build files feed the next run each in another way, with the runs a build from nothing takes:
/// nothing read back but the `.aux`, references, a table of contents, citations, the last page's number, column
/// widths a `longtable` writes, `cleveref`'s label types, and a label whose page moves once a later one is known.
fn fed_back() -> Vec<(&'static str, u32, String)> {
    const WORDS: &str = "Words fill this paragraph so that it has a line or two of text.\n\n";
    let doc = |preamble: &str, body: String| {
        format!("\\documentclass{{article}}\n{preamble}\\begin{{document}}\n{body}\\end{{document}}\n")
    };
    let each = |n: usize, one: &dyn Fn(usize, usize) -> String| -> String {
        (1..=n).map(|i| one(i, i % n + 1) + WORDS).collect()
    };
    let table = |cell: &str| format!("\\begin{{longtable}}{{ll}}\n{cell} & b\\\\\n\\end{{longtable}}\n");
    let cited: String = (1..=4).map(|i| format!("\\bibitem{{k{i}}} Author {i}, Title.\n")).collect();
    vec![
        ("plain", 2, doc("", WORDS.repeat(12))),
        (
            "references",
            2,
            doc(
                "",
                each(6, &|i, to| {
                    format!("\\section{{S{i}}}\\label{{s{i}}}\nSee \\ref{{s{to}}} on \\pageref{{s{to}}}.\n\n")
                }),
            ),
        ),
        ("contents", 2, doc("", format!("\\tableofcontents\n{}", each(6, &|i, _| format!("\\section{{S{i}}}\n"))))),
        (
            "citations",
            2,
            doc(
                "",
                format!(
                    "{}\\begin{{thebibliography}}{{9}}\n{cited}\\end{{thebibliography}}\n",
                    each(4, &|i, _| format!("A claim \\cite{{k{i}}}.\n\n"))
                ),
            ),
        ),
        (
            "last page",
            2,
            doc("\\usepackage{lastpage}\n", each(4, &|_, _| "Page of \\pageref{LastPage}.\\clearpage\n".to_string())),
        ),
        (
            "longtable",
            2,
            doc(
                "\\usepackage{longtable}\n",
                format!("{}{WORDS}{}{WORDS}", table("longer cell"), table("wide wide wide")),
            ),
        ),
        (
            "cleveref",
            2,
            doc(
                "\\usepackage{cleveref}\n",
                each(5, &|i, to| format!("\\section{{S{i}}}\\label{{s{i}}}\n\\Cref{{s{to}}} says so.\n\n")),
            ),
        ),
        // the rows of the tests met count one more in the rerun, before a stretch it takes over
        (
            "a test only the rerun meets",
            2,
            doc(
                "\\makeatletter\n\\newcommand\\seen{\\@ifundefined{r@late}{}{\\ifnum\\c@page=1 \\fi}}\n\\newcommand\\size[1]{\\ifnum#1>2 big\\else small\\fi}\n",
                format!(
                    "\\seen\n{WORDS}\\size1 {WORDS}\\size2 {WORDS}\\size3 on page \\pageref{{late}}.\n\n{WORDS}\\section{{Late}}\\label{{late}}\n\\size4 {WORDS}"
                ),
            ),
        ),
        (
            "a label that moves",
            3,
            doc(
                "\\makeatletter\n",
                format!(
                    "{WORDS}\\@ifundefined{{r@late}}{{}}{{\\clearpage}}\n\\section{{Early}}\\label{{early}}\n{WORDS}\\section{{Late}}\\label{{late}}\nEarly is on \\pageref{{early}}.\n\n{WORDS}"
                ),
            ),
        ),
    ]
}

/// Pins the runs each takes from nothing, so a change that adds a run (or drops one the document needs) shows.
#[test]
fn a_build_that_rejoins_says_what_one_run_in_full_says() {
    if !installed() {
        return;
    }
    let dir =
        crate::support::tmp_root().join(format!("incremental-fed-back-{}-{}", std::process::id(), THREAD.with(|t| *t)));
    let build = |text: &str, rejoin: bool| {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let main = dir.join("main.tex");
        std::fs::write(&main, text).unwrap();
        let mut cfg = crate::support::config();
        (cfg.cache.rejoin, cfg.cache.rejoin_steps, cfg.limits.checkpoint_steps) = (rejoin, 0, 1);
        let mut checkpoints = Checkpoints::new(&cfg);
        let a = Machine::build(&mut checkpoints, text, &main, &cfg, false);
        satex::project::overlay::clear();
        let written: Vec<String> = a.written.iter().map(|w| format!("{w:?}")).collect();
        // an answer to a name looked up before the runs met is the last run's own
        let looked: std::collections::BTreeSet<_> =
            checkpoints.looked().into_iter().filter(|p| p.starts_with(&dir)).collect();
        let said = (said_but_steps(&a), looked);
        (a.build_runs, said, graph_and_facts(&a), written, checkpoints.ran.0, checkpoints.skipped)
    };
    for (name, runs, text) in fed_back() {
        let (rejoined, full) = (build(&text, true), build(&text, false));
        assert_eq!(full.5, 0, "{name}: a run in full skips nothing");
        assert_eq!((rejoined.0, full.0), (runs, runs), "{name}: build runs");
        assert_eq!(first_difference(&rejoined.1.0, &full.1.0), None, "{name}: what the build says");
        assert_eq!(rejoined.1.1, full.1.1, "{name}: files looked for");
        assert_eq!(rejoined.2, full.2, "{name}: graph and facts");
        assert_eq!(rejoined.3, full.3, "{name}: files written");
        assert!(rejoined.4 <= full.4, "{name}: the last run took {} steps itself, in full {}", rejoined.4, full.4);
        // A body that reads nothing the first `.aux` binds: the second run goes on from a state of the first.
        if name == "plain" {
            assert!(rejoined.5 > 0, "{name}: the run that read the first .aux ran its body again");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A thesis's rerun meets the run before by the numbers it seeded from it, and no run is seeded that cannot meet its
/// last. Pins two bugs: (1) the run after the first, which found the `.aux` files the first looked for in vain, was
/// seeded with all of the first run's vertices though no state of that run could be met (they stood unmade in the
/// tables, a third more vertices). A build file now takes its number where a run first looks for it, so that run
/// numbers its files as the first and is seeded as every later one. (2) A rejoin was refused at every state ("expansions")
/// where this run had expanded a site more often than the last run at that state, as a chapter's `\ref` does when its `.aux` grew.
#[test]
fn a_thesis_rerun_rejoins_by_shared_numbers() {
    if !installed() {
        return;
    }
    let apart = crate::support::config().cache.rejoin_apart;
    let (said, graph, ..) = thesis(false, apart);
    let (joined_said, joined_graph, skipped, (runs, seeded), _) = thesis(true, apart);
    assert!(skipped > 0, "the last run did not rejoin the run before");
    assert_eq!(seeded, runs - 1, "seeded otherwise than every run after the first");
    assert_eq!(joined_said, said);
    assert_eq!(joined_graph, graph);
}

/// A rerun keeps the last run's states only where it can meet one: numbered as that run did (seeded), or renumbering a
/// graph small enough. Pins memory a thesis held for nothing: the rerun after the first run, not seeded, with a graph
/// too big to renumber, kept every state of the run before beside its own all run long (a gigabyte more at once on a 100-page thesis).
/// A thesis's reruns are all seeded now (its `.aux` files are numbered where the first run looked for them). The
/// unseeded rerun here follows a run that looked in vain for a file of its own, no build file by its name and not named
/// after a source of the build, and then wrote it: the rerun reads it and numbers every later file otherwise.
#[test]
fn a_rerun_keeps_no_state_of_the_last_run_it_cannot_meet() {
    if !installed() {
        return;
    }
    let (.., kept) = thesis(true, 0);
    assert!(!kept.is_empty() && kept.iter().all(|&k| k > 0), "a seeded rerun kept none to meet: {kept:?}");
    let dir =
        crate::support::tmp_root().join(format!("incremental-own-{}-{}", std::process::id(), THREAD.with(|t| *t)));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let text = r"\documentclass{article}\newwrite\own
\begin{document}
\IfFileExists{notes.own}{\input{notes.own}}{}
\immediate\openout\own=notes.own \immediate\write\own{\string\def\string\seen{}}\immediate\closeout\own
Text.

More.
\end{document}
";
    std::fs::write(&main, text).unwrap();
    let mut cfg = crate::support::config();
    (cfg.cache.rejoin, cfg.cache.rejoin_steps, cfg.cache.rejoin_apart, cfg.limits.checkpoint_steps) = (true, 0, 0, 1);
    let mut checkpoints = Checkpoints::new(&cfg);
    let a = Machine::build(&mut checkpoints, text, &main, &cfg, false);
    satex::project::overlay::clear();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!((a.build_runs, checkpoints.seeded), (2, 0), "the rerun reads a file the first run lacked");
    assert_eq!(checkpoints.kept.first(), Some(&0), "the unseeded rerun kept states it can only renumber");
}

/// Bug: a replay added no edges, so the second and later calls lacked theirs and slicing from them missed what they
/// used.
#[test]
fn a_replayed_call_gets_the_edges_of_its_run() {
    if !installed() {
        return;
    }
    let spin = "\\def\\spin{\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<300 \\expandafter\\step\\fi}\\step}";
    let text = format!(
        "\\documentclass{{article}}\n{COUNTING}{spin}\\def\\x{{\\relax}}\\def\\a{{\\spin\\x}}\n\\begin{{document}}\n\\a\n\\a\n\\a\nx\n\\end{{document}}\n"
    );
    let mut off = crate::support::config();
    off.limits.call_memo_steps = 0;
    let on = Machine::analyze(&text, None, &crate::support::config());
    let off = Machine::analyze(&text, None, &off);
    assert!(on.call_memo[1] > 0, "a call replays: {:?}", on.call_memo);
    let (on, off) = (crate::package_cache::edges(&on), crate::package_cache::edges(&off));
    let (more, less): (Vec<_>, Vec<_>) = (on.difference(&off).collect(), off.difference(&on).collect());
    assert_eq!((more, less), (vec![], vec![]), "edges only with kept effects, only without");
}

/// Bug class pinned: a replay handed the text on alone, and what it calls was charged to the macro around the replay
/// (`\w` in `\w{\ref{u}}` called `\@kernel@ref`), or a caller read out to its end stayed open over the replay.
#[test]
fn a_replay_leaves_the_calls_open_its_run_left_open() {
    if !installed() {
        return;
    }
    let spin = r"\def\spin{\n=0 \def\step{\advance\n 1 \ifnum\n<60 \expandafter\step\fi}\step}";
    let calls = [
        ("the kernel's \\ref", "", r"\ref{u}"),
        ("an argument behind the run", r"\def\a{\spin\pick}\def\pick{\take}", r"\a{x}"),
        ("two calls it left", r"\def\a{\spin\pick}\def\pick{\more y}\def\more{\take{x}\take}", r"\a{x}"),
        ("a look at what follows", r"\def\a{\spin\pick}\def\pick{\futurelet\m\seen}\def\seen{\take}", r"\a{x}"),
        ("the group's end", r"\def\a{\spin\pick}\def\pick{\endgroup\take{y}}", r"\begingroup\a "),
        ("text put back", r"\def\a{\spin\expandafter\one\two}\def\one{\take{y}}\def\two{}", r"\a "),
    ];
    for (what, defs, call) in calls {
        let text = format!(
            "\\documentclass{{article}}\n{COUNTING}{spin}\\def\\take#1{{#1}}\\def\\w#1{{#1}}{defs}\\def\\last{{{call}}}\n\\begin{{document}}\n\
             {call} {call}\n{call} \\w{{{call}}}\n\\last\n\\end{{document}}\n"
        );
        let run = |steps| {
            let mut cfg = crate::support::config();
            cfg.limits.call_memo_steps = steps;
            Machine::analyze(&text, None, &cfg)
        };
        let (on, off) = (run(crate::support::config().limits.call_memo_steps), run(0));
        assert!(on.call_memo[1] > 0, "{what}: no call replays, the row compares nothing: {:?}", on.call_memo);
        assert_eq!(first_difference(&said_but_steps(&on), &said_but_steps(&off)), None, "{what}");
        let (on, off) = (crate::package_cache::edges(&on), crate::package_cache::edges(&off));
        let (more, less): (Vec<_>, Vec<_>) = (on.difference(&off).collect(), off.difference(&on).collect());
        assert_eq!((more, less), (vec![], vec![]), "{what}: edges only with kept effects, only without");
    }
}

#[test]
fn package_machines_say_the_same_with_kept_effects_and_without() {
    if !installed() {
        return;
    }
    let lines = |n: usize, line: &dyn Fn(usize) -> String| (0..n).map(line).collect::<Vec<_>>().join("\n");
    let rows = [
        (
            "tabularray.sty",
            r"\usepackage{tabularray}\usepackage{siunitx}\usepackage{xcolor}",
            format!(
                "\\begin{{tblr}}{{colspec={{rlrl}}, row{{odd}}={{bg=gray!10}}}}\nA & B & C & D \\\\\n{}\n\\end{{tblr}}",
                lines(8, &|i| format!("{i} & {} & name{i} & \\num{{{i}.5}} \\\\", 3 * i))
            ),
        ),
        (
            "siunitx.sty",
            r"\usepackage{siunitx}",
            format!(
                "\\begin{{tabular}}{{rlrS}}\nA & B & C & {{D}} \\\\\n{}\n\\end{{tabular}}",
                lines(12, &|i| format!("{i} & {} & name{i} & {i}.5 \\\\", 3 * i))
            ),
        ),
        (
            "listings.sty",
            r"\usepackage{listings}",
            format!(
                "\\begin{{lstlisting}}\n{}\n\\end{{lstlisting}}",
                lines(12, &|i| format!("int x{i} = {i}; // line {i} of the listing"))
            ),
        ),
        (
            "biblatex.sty",
            r"\usepackage[style=authoryear]{biblatex}",
            format!(
                "{}\n\\printbibliography",
                lines(12, &|i| format!("See \\cite{{key{}}} and \\parencite{{key{i}}}.", i / 2))
            ),
        ),
    ];
    let there = rows.into_iter().filter(|r| crate::support::installed_file_has(r.0, ""));
    for (package, preamble, body) in crate::support::some(there, "package of the rows installed") {
        let text = format!("\\documentclass{{article}}\n{preamble}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
        let run = |steps| {
            let mut cfg = crate::support::config();
            cfg.limits.call_memo_steps = steps;
            Machine::analyze(&text, None, &cfg)
        };
        let (on, off) = (run(crate::support::config().limits.call_memo_steps), run(0));
        assert!(on.call_memo[1] > 0, "{package}: no call replays, the row compares nothing: {:?}", on.call_memo);
        assert_eq!(off.call_memo[..3], [0; 3], "{package}: kept effects are off");
        assert_eq!(first_difference(&said_but_steps(&on), &said_but_steps(&off)), None, "{package}");
        assert_eq!(on.tex_steps(), off.tex_steps(), "{package}: TeX's steps whichever calls replayed");
        let (on, off) = (crate::package_cache::edges(&on), crate::package_cache::edges(&off));
        let (more, less): (Vec<_>, Vec<_>) = (on.difference(&off).collect(), off.difference(&on).collect());
        assert_eq!((more, less), (vec![], vec![]), "{package}: edges only with kept effects, only without");
    }
}

/// Bug class pinned: a replay's edge led to a vertex of the call the effect was kept at: a definition made there, a use
/// at an argument's token (also of a replay inside the run), the run's own call at such a token, a line the run wrote
/// naming its place, the call around the run's own (charged in one place, not another), or a use of a name with no
/// definition now.
#[test]
fn a_replayed_call_has_its_own_vertices() {
    if !installed() {
        return;
    }
    let spin = r"\def\spin{\n=0 \def\step{\advance\n 1 \ifnum\n<60 \expandafter\step\fi}\step}";
    let calls = [
        ("a definition", r"\def\a{\spin\gdef\held{x}\held}", r"\a"),
        ("a nested definition", r"\def\b{\spin\gdef\held{x}}\def\a{\spin\b\held\b}", r"\a"),
        ("an argument's use", r"\def\r{y}\def\a#1{\spin#1\csname r\endcsname}", r"\a{\r}"),
        ("a nested argument's use", r"\def\r{y}\def\b#1{\spin#1}\def\a#1{\spin\b{#1}\b{#1}}", r"\a{\r}"),
        ("its own call", r"\newenvironment{e}{\spin\gdef\in{1}}{\spin\gdef\in{0}}", r"\begin{e}x\end{e}"),
        ("an environment of the kernel", r"", r"\begin{minipage}{3cm}x\end{minipage}"),
        ("a section", r"", r"\section{x}"),
        ("a list", r"", r"\begin{itemize}\item x\end{itemize}"),
        ("a warning with its line", r"", r"\cite{none}"),
        (
            "an effect on the call around",
            r"\def\t{\global\let\held\iffalse}\def\c{\spin\t}\def\a{\c\relax}\def\b{\relax\a\relax}",
            r"\c\a\b",
        ),
    ];
    for (what, code, call) in calls {
        let body = format!("{call}\n").repeat(5);
        let text = format!(
            "\\documentclass{{article}}\n{COUNTING}{spin}{code}\n\\begin{{document}}\n{body}\\end{{document}}\n"
        );
        for fast in [true, false] {
            let run = |steps| {
                let mut cfg = crate::support::config();
                (cfg.fast, cfg.limits.call_memo_steps) = (fast, steps);
                Machine::analyze(&text, None, &cfg)
            };
            let (on, off) = (run(20), run(0));
            assert!(on.call_memo[1] > 0, "{what}: a call replays: {:?}", on.call_memo);
            let (on, off) = (crate::package_cache::edges(&on), crate::package_cache::edges(&off));
            let (more, less): (Vec<_>, Vec<_>) = (on.difference(&off).collect(), off.difference(&on).collect());
            assert_eq!(
                (more, less),
                (vec![], vec![]),
                "{what}, fast {fast}: edges only with kept effects, only without"
            );
        }
    }
}

/// Pins an alignment in a cell of another, kept and replayed at a low threshold, that gave other widths than one that
/// ran. Later uses must save more than a document with one use does: their own hooks replay too.
#[test]
fn a_replayed_alignment_in_an_alignment_measures_alike() {
    if !installed() {
        return;
    }
    let body = r"\two{a}\edef\first{\the\wd0}\two{a}\two{bb}\edef\other{\the\wd0}\two{a}\edef\last{\the\wd0}";
    let two = r"\newcommand\two[1]{\setbox0\hbox{\begin{tabular}{ll}#1&\begin{tabular}{l|r}#1#1&3\\4&\begin{tabular}{l}#1\end{tabular}\end{tabular}\\7&8\end{tabular}}}";
    let text = |body| format!("\\documentclass{{article}}\n{two}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
    let (mut low, mut off) = (crate::support::config(), crate::support::config());
    (low.limits.call_memo_steps, off.limits.call_memo_steps) = (5, 0);
    let once = Machine::analyze(&text(r"\two{a}"), None, &low).call_memo;
    let (on, off) = (Machine::analyze(&text(body), None, &low), Machine::analyze(&text(body), None, &off));
    assert!(on.call_memo[2] > 2 * once[2], "the later uses replay: {:?}, one use {once:?}", on.call_memo);
    // As pdfTeX measures them.
    for (name, width) in [("first", "80.00014pt"), ("other", "104.44466pt"), ("last", "80.00014pt")] {
        assert_eq!(text_of(&on, name).replace(' ', ""), width, "\\{name}");
    }
    same_as_off(&on, &off, &["first", "other", "last"]);
}

/// `on` and `off` of calls whose arguments differ at each use, around runs that count.
fn new_arguments(least: u32) -> (Analysis, Analysis) {
    let defs = r"\newcount\k \def\tick{\global\advance\k 1 }\let\last\relax \def\all{}
\def\head#1{\upto{40}\edef\a{\the\m}\upto{60}\begingroup\upto{50}\edef\b{\the\m}\def\title{#1}\upto{70}%
\xdef\all{\all[\title\a\b]}\endgroup\tick\upto{30}\ifnum\k>3 \upto{45}\edef\c{over\the\m}\else\upto{55}\edef\c{under\the\m}\fi
\xdef\all{\all\c,\the\k;}\upto{20}\edef\last{\the\m}\upto{80}}";
    let uses: String = (0..14).map(|i| format!("\\head{{t{}{i}}}", ["a", "bb", "c"][i % 3])).collect();
    let text =
        format!("\\documentclass{{article}}\n{COUNTING}{defs}\n\\begin{{document}}\n{uses}\n\\end{{document}}\n");
    let [mut on, mut off] = [(); 2].map(|()| crate::support::alone(crate::support::config()));
    (on.limits.call_memo_steps, off.limits.call_memo_steps) = (least, 0);
    (Machine::analyze(&text, None, &on), Machine::analyze(&text, None, &off))
}

#[test]
fn constant_calls_around_new_arguments_replay_alike() {
    if !installed() {
        return;
    }
    for least in [5, 40, 100] {
        let (on, off) = new_arguments(least);
        assert!(on.call_memo[1] > 0, "{least}: a call replays: {:?}", on.call_memo);
        assert_eq!(on.tex_steps(), off.tex_steps(), "{least}: {:?}", on.call_memo);
        same_as_off(&on, &off, &["a", "c", "all", "last"]);
    }
}

/// Four `\include`d files with paragraphs of words and a counter, as a thesis has its chapters.
fn chapters(dir: &Path) -> String {
    let words = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta"];
    for c in 1..=4 {
        let mut text = format!("\\section{{Chapter {c}}}\\label{{s:{c}}}\n");
        for p in 0..6 {
            let line: Vec<_> = (0..50).map(|i| words[(i * 7 + p * 3 + c) % words.len()]).collect();
            text += &format!(
                "{} See~\\ref{{s:{c}}}. \\stepcounter{{note}}\n\\begin{{equation}} x_{p}=1 \\end{{equation}}\n\n",
                line.join(" ")
            );
        }
        std::fs::write(dir.join(format!("c{c}.tex")), text).unwrap();
    }
    "\\documentclass{article}\n\\newcounter{note}\n\\newcommand\\hl[1]{#1}\n\\begin{document}\n\\include{c1}\n\\include{c2}\n\\include{c3}\n\\include{c4}\nFinal: \\ref{s:2}, \\thenote.\n\\end{document}\n".to_string()
}

/// A word typed into an `\include`d chapter: the run resumes at a checkpoint before the file opens, so it knows the
/// edited file only once it opens it. The states it meets after the file closed must still know which lines were
/// edited, and the logs of names read may differ in length (a shorter word reads less). Each edit gives a full run's
/// result, and word-sized ones meet the last run again after the chapter.
/// Bugs pinned: `Prior::window` was taken from the files known at the resume point, so a run resumed before the chapter
/// never met the old run ("edit elsewhere"); and a state whose read log was shorter than the last run's was refused
/// ("read log") at every line.
#[test]
fn a_word_typed_in_an_included_chapter_meets_the_last_run_after_it() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("incremental-chapters-edit");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let mut cfg = crate::support::config();
    // The run starts at the checkpoint before the chapter: none is placed around the edit.
    cfg.limits.checkpoint_meet_steps = 0;
    // (the chapter, the text replaced, its replacement, whether the run meets the old one)
    let edits = [
        (2, "gamma", "delta", true),
        (2, "epsilon", "mu", true),
        (2, "beta", "a longer word than beta", true),
        (2, "\\label{s:2}", "\\label{s:two}", false),
        // the last run stands up to where the next chapter steps the counter
        (2, "\\stepcounter{note}", "\\stepcounter{note}\\stepcounter{note}", true),
    ];
    for (c, from, to, meets) in edits {
        let text = chapters(&dir);
        std::fs::write(&main, &text).unwrap();
        let mut checkpoints = Checkpoints::new(&cfg).every(64);
        checkpoints.analyze(&text, &main);
        let path = dir.join(format!("c{c}.tex"));
        let was = std::fs::read_to_string(&path).unwrap();
        assert!(was.contains(from), "{from} in chapter {c}");
        std::fs::write(&path, was.replacen(from, to, 1)).unwrap();
        let incremental = checkpoints.analyze(&text, &main);
        let full = Machine::analyze_once(&text, Some(&main), &cfg);
        assert_eq!(first_difference(&said(&incremental), &said(&full)), None, "after {from} became {to}");
        let at = checkpoints.converged.clone();
        assert_eq!(at.is_some(), meets, "after {from} became {to}: met {at:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bug: an edited title in a three-section article ran two builds' steps as a fresh run does and paid all of that on
/// top: 1.4 times a run with nothing stored. The other way: a server left the states around an edit unplaced, so the
/// next key there resumed at the document's start.
#[test]
fn a_run_with_little_to_skip_looks_for_no_way_into_the_last_one() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("incremental-little-to-skip");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let body = |title: &str| {
        let section = |i: u32| format!("\\section{{Part {i}}}\\label{{s:{i}}}\nText on \\ref{{s:{}}}.\n\n", i % 4 + 1);
        let all: String = (1..=4).map(section).collect();
        format!("\\documentclass{{article}}\n\\begin{{document}}\n{}\\end{{document}}\n", all.replace("Part 3", title))
    };
    let mut seen = Vec::new();
    for (least, keep) in [(0, false), (u64::MAX, false), (u64::MAX, true)] {
        let mut cfg = crate::support::config();
        (cfg.cache.rejoin_steps, cfg.limits.checkpoint_steps) = (least, 1 << 12);
        let mut checkpoints = Checkpoints::new(&cfg);
        let mut last = None;
        for title in ["Part 3", "Another part"] {
            let text = body(title);
            std::fs::write(&main, &text).unwrap();
            // The first build's files stay, as a one-shot run finds them on disk.
            let keep = keep || last.is_none();
            // Counted for the edited build alone.
            (checkpoints.kept, checkpoints.seeded) = (Vec::new(), 0);
            last = Some(Machine::build(&mut checkpoints, &text, &main, &cfg, keep));
        }
        satex::project::overlay::clear();
        seen.push((checkpoints.kept.iter().any(|&k| k > 0), checkpoints.seeded > 0, said_but_steps(&last.unwrap())));
    }
    let _ = std::fs::remove_dir_all(&dir);
    let [(kept, seeded, said), (kept_not, seeded_not, said_too), (kept_on, seeded_on, said_on)] = &seen[..] else {
        unreachable!()
    };
    assert!(*kept && *seeded, "with no bound a rerun looks for the last run");
    assert!(!kept_not && !seeded_not, "a rerun looked for a last run shorter than the look");
    assert!(*kept_on && *seeded_on, "a process that stays looks whatever the bound");
    assert_eq!(first_difference(said, said_too), None);
    assert_eq!(first_difference(said, said_on), None);
}

/// A word typed into a chapter that changes its length moves the count of justified characters (`Text::justified`,
/// read by the microtype lint): the run that met the last one after the chapter must say what a full run says, with
/// checkpoints placed around the edit (the default) or without.
/// Bug pinned: the rejoined run kept the last run's count (33727 for 33724 characters on a four-chapter document) while
/// its states said they were alike.
#[test]
fn a_word_typed_in_a_chapter_gives_the_full_runs_count_of_justified_characters() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("incremental-chapters-count");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    for meet_steps in [0, crate::support::config().limits.checkpoint_meet_steps] {
        let mut cfg = crate::support::config();
        cfg.limits.checkpoint_meet_steps = meet_steps;
        let text = chapters(&dir);
        std::fs::write(&main, &text).unwrap();
        let mut checkpoints = Checkpoints::new(&cfg).every(64);
        checkpoints.analyze(&text, &main);
        let path = dir.join("c2.tex");
        let was = std::fs::read_to_string(&path).unwrap();
        // In the fourth paragraph, which an equation follows.
        let from = was.match_indices("\n\n").nth(3).unwrap().0;
        std::fs::write(&path, format!("{}{}", &was[..from], was[from..].replacen("delta", "mu", 1))).unwrap();
        let incremental = checkpoints.analyze(&text, &main);
        let full = Machine::analyze_once(&text, Some(&main), &cfg);
        assert_eq!(first_difference(&said(&incremental), &said(&full)), None);
        assert_eq!(
            incremental.facts.text.justified(|_| true),
            full.facts.text.justified(|_| true),
            "meeting {meet_steps} steps past the edit"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn constant_calls_around_new_arguments_keep_their_edges() {
    if !installed() {
        return;
    }
    let (on, off) = new_arguments(5);
    let (on, off) = (crate::package_cache::edges(&on), crate::package_cache::edges(&off));
    let (more, less): (Vec<_>, Vec<_>) = (on.difference(&off).collect(), off.difference(&on).collect());
    assert_eq!((more, less), (vec![], vec![]), "edges only with kept effects, only without");
}

/// Asserts that kept effects leave the graph of `body`, after `defs`, as it is, though some call replays; how many do.
fn same_graph_as_off(defs: &str, body: &str) -> u64 {
    let text =
        format!("\\documentclass{{article}}\n{COUNTING}{defs}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
    let [on, off] = [5, 0].map(|least| {
        let mut cfg = crate::support::config();
        cfg.limits.call_memo_steps = least;
        Machine::analyze(&text, None, &cfg)
    });
    let replays = on.call_memo[1];
    assert!(replays > 0, "a call replays: {:?}", on.call_memo);
    let (on, off) = (crate::package_cache::edges(&on), crate::package_cache::edges(&off));
    let (more, less): (Vec<_>, Vec<_>) = (on.difference(&off).collect(), off.difference(&on).collect());
    assert_eq!((more, less), (vec![], vec![]), "only with kept effects, only without: {body}");
    replays
}

/// Bug: the parameter got its value before its old definition was read, so that read looked like the run's own, and a
/// replay kept to the definition the run had met.
#[test]
fn a_replayed_parameter_reads_the_definition_it_replaces() {
    if !installed() {
        return;
    }
    let anew = r"\let\vbadness\vbadness";
    let defs = r"\def\h{\upto{20}\vbadness=1 \upto{25}}\def\g{\upto{20}\h\upto{30}}";
    let bodies = [
        format!("\\begingroup{anew}\\h\\endgroup\n\\h\n\\begingroup{anew}\\h\\endgroup\\h\n\\h"),
        format!(
            "\\begingroup{anew}\\g\\endgroup\n\\def\\both{{\\g{anew}\\g}}\n\\both\n\\g\n\\def\\more{{\\h\\g}}\\more"
        ),
    ];
    for body in bodies {
        same_graph_as_off(defs, &body);
    }
}

/// Bug: it made a macro call there too, which the run never does.
#[test]
fn a_replayed_use_of_a_parameter_is_no_call() {
    if !installed() {
        return;
    }
    let (used, anew) = (r"\h\vbadness", r"\let\vbadness\vbadness");
    let body = format!("\\begingroup{anew}{used}\\endgroup\n{used}\n{anew}{used}\n{used}");
    same_graph_as_off(r"\def\h#1{\upto{20}#1=1 \upto{25}}", &body);
}

/// Bug: the kept effect compared meaning and value alone, and its replay lacked the use.
#[test]
fn a_replay_needs_a_definition_where_its_run_had_one() {
    if !installed() {
        return;
    }
    for (read, anew) in
        [(r"\relax", r"\let\relax\relax"), (r"\csname if@minipage\endcsname x\fi", r"\csname @minipagefalse\endcsname")]
    {
        let defs = format!("\\def\\h{{\\upto{{20}}{read}\\upto{{25}}}}");
        let calls = |n: usize| "\\h\n".repeat(n);
        let replays = |before, after| same_graph_as_off(&defs, &format!("{}{anew}\n{}", calls(before), calls(after)));
        // A call that runs replays the two within it, one that replays is one replay.
        assert_eq!(replays(4, 0) - replays(3, 0), 1, "{read}: the last call before replays");
        assert_eq!(replays(4, 4) - replays(4, 3), 1, "{read}: the last call after replays");
    }
}

/// One section of [`every_kind_of_line`]: a paragraph with references, a citation, a footnote, a macro and a formula,
/// then a display, a figure, a table, lists and boxes. `k` names its labels.
fn every_kind(k: usize) -> String {
    let words = "some words that fill the line and go on for a while until there are enough of them";
    format!(
        "\\section{{Heading {k} here}}\\label{{sec:{k}}}\n\
         Plain{k} {words}, {words}, see Section~\\ref{{sec:{k}}}, Figure~\\ref{{fig:{k}}} and \\eqref{{eq:{k}}}~\\cite{{key1}}.\n\
         Noted{k} {words}\\footnote{{Below{k} a few words.}} \\term{{marked{k} text}} \\textcolor{{shade}}{{tinted{k} text}} $x_{{{k}}} + y^2$ after{k}.\n\n\
         \\begin{{equation}}\\label{{eq:{k}}}\n  a_{{{k}}} = \\sum_{{i=1}}^{{n}} b_i + {k}00\n\\end{{equation}}\n\
         \\begin{{figure}}\n  \\centering\n  \\rule{{3cm}}{{2cm}}\n  \\caption{{Shown{k} in words}}\\label{{fig:{k}}}\n\\end{{figure}}\n\
         \\begin{{table}}\n  \\centering\n  \\begin{{tabular}}{{lrr}}\n    \\hline\n    cell{k} & 1 & 2 \\\\\n    other{k} & 3 & 4 \\\\\n    \\hline\n  \\end{{tabular}}\n  \\caption{{Listed{k} values}}\\label{{tab:{k}}}\n\\end{{table}}\n\
         \\begin{{itemize}}\n  \\item first{k} {words}\n  \\item second{k} {words}\n\\end{{itemize}}\n\n\
         \\begin{{quote}}\n  quoted{k} {words}\n\\end{{quote}}\n\n\
         \\begin{{center}}\n  centred{k} words\n\\end{{center}}\n\n\
         \\noindent\\begin{{minipage}}{{5cm}}\n  boxed{k} {words}\n\\end{{minipage}}\n\n\
         Last{k} {words}. %said{k}\n\n"
    )
}

/// A document of `sections` sections with every kind of line a thesis has ([`every_kind`]), in one file.
fn every_kind_of_line(sections: usize) -> String {
    let body: String = (0..sections).map(every_kind).collect();
    format!(
        "\\documentclass{{article}}\n\\usepackage{{amsmath,xcolor}}\n\\newcommand\\term[1]{{\\emph{{#1}}}}\n\
         \\definecolor{{shade}}{{rgb}}{{0.2,0.3,0.4}}\n\\begin{{document}}\n\\tableofcontents\n{body}\
         \\begin{{thebibliography}}{{9}}\n\\bibitem{{key1}} A. Author. \\emph{{A title}}.\n\\end{{thebibliography}}\n\\end{{document}}\n"
    )
}

/// Bug: a running sum of the characters justified paragraphs set was compared where the runs meet. A paragraph with a
/// footnote counted some twice, so every key in one ran the document to its end (24 s for 16,000 lines). Any other
/// statistic among what must be equal there would do the same for its kind of line. Second bug: a key in a heading
/// makes the table of contents a character longer, and the rerun that went on from a later state of the run before took
/// that state's floats with the places their text had there. The first figure's caption then reached the page one
/// character short (`word⟦s⟧`).
#[test]
fn a_key_in_every_kind_of_line_takes_the_last_runs_rest() {
    if !installed() {
        return;
    }
    /// The edited section, of how many.
    const AT: usize = 3;
    const OF: usize = 12;
    /// The second key at a place runs at most this share of the document.
    const SHARE: u64 = 10;
    // What stands before the key (`@` for the section), the two keys typed there, and whether the second one's run
    // must meet the last run. One that changes a file the build reads (a heading, a caption, a label) reruns.
    let edits: [(&str, [&str; 2], bool); 26] = [
        ("Plain@", ["x", "xy"], true),
        ("Noted@", ["x", "xy"], true),
        ("\\footnote{Below@", ["x", "xy"], true),
        ("\\term{marked@", ["x", "xy"], true),
        ("{shade}{tinted@", ["x", "xy"], true),
        ("+ y^2", ["z", "zw"], true),
        ("after@", ["x", "xy"], true),
        ("b_i + @", ["1", "12"], true),
        ("cell@", ["x", "xy"], true),
        ("other@ & 3", ["1", "12"], true),
        ("first@", ["x", "xy"], true),
        ("second@", ["x", "xy"], true),
        ("quoted@", ["x", "xy"], true),
        ("centred@", ["x", "xy"], true),
        ("boxed@", ["x", "xy"], true),
        ("Last@", ["x", "xy"], true),
        ("%said@", ["x", "xy"], true),
        // a word of its own, one longer than a line, a paragraph more
        ("Plain@", [" one", " one more"], true),
        (
            "Plain@",
            [
                " and so on, for more than a line of the text there is",
                " and so on, for more than two lines of the text there is, and some",
            ],
            true,
        ),
        ("Last@", ["\n\nx", "\n\nxy"], true),
        // a command, its argument, one more reference
        ("Plain@", [" \\emph{x}", " \\emph{xy}"], true),
        ("Plain@", ["\\", "\\e"], true),
        ("Noted@", ["\\footnote{x}", "\\footnote{xy}"], false),
        ("Plain@", ["~\\ref{fig:1}", "~\\ref{fig:2}"], true),
        ("Heading @", ["x", "xy"], false),
        ("\\caption{Shown@", ["x", "xy"], false),
    ];
    let text = every_kind_of_line(OF);
    let dir = crate::support::tmp_root().join("incremental-every-kind");
    let _ = std::fs::remove_dir_all(&dir);
    let cfg = crate::support::config();
    let check = |edits: &[(&str, [&str; 2], bool)], dir: std::path::PathBuf| {
        std::fs::create_dir_all(&dir).unwrap();
        let main = dir.join("main.tex");
        let mut wrong = Vec::new();
        for &(at, keys, meets) in edits {
            // each place in a document just opened, as the edits before would move it
            let mut checkpoints = Checkpoints::new(&cfg);
            std::fs::write(&main, &text).unwrap();
            let first = Machine::build(&mut checkpoints, &text, &main, &cfg, true);
            let (_, kept) = satex::linter::lint_document_keeping(&first, None);
            let mut linted = (first, kept);
            let at = at.replace('@', &AT.to_string());
            // `y^2` stands in every section
            let from = text.find(&format!("Plain{AT} ")).unwrap() - 60;
            let place = from + text[from..].find(&at).unwrap() + at.len();
            for (n, key) in keys.into_iter().enumerate() {
                let edited = format!("{}{key}{}", &text[..place], &text[place..]);
                std::fs::write(&main, &edited).unwrap();
                let run = Machine::build(&mut checkpoints, &edited, &main, &cfg, true);
                let (met, (ran, all)) = (checkpoints.converged.clone(), checkpoints.ran);
                let (found, kept) = satex::linter::lint_document_keeping(&run, Some((&linted.0, &linted.1)));
                let full = Machine::build(&mut Checkpoints::new(&cfg), &edited, &main, &cfg, true);
                let differs = first_difference(&said(&run), &said(&full));
                if differs.is_some() || found != satex::linter::lint_document(&full) {
                    wrong.push(format!("{key:?} after {at:?}: not a fresh run's result, from {differs:?}"));
                }
                if n == 1 && meets && (met.is_none() || ran * SHARE > all) {
                    wrong.push(format!("{key:?} after {at:?}: met {met:?}, ran {ran} of {all} steps"));
                }
                linted = (run, kept);
            }
        }
        wrong
    };
    // a whole run each way per key: a few places at a time
    const AT_ONCE: usize = 6;
    let wrong: Vec<String> = std::thread::scope(|s| {
        let (check, dir) = (&check, &dir);
        let some = edits.chunks(edits.len().div_ceil(AT_ONCE)).enumerate();
        let run: Vec<_> = some.map(|(n, some)| s.spawn(move || check(some, dir.join(n.to_string())))).collect();
        run.into_iter().flat_map(|t| t.join().expect("the places are checked")).collect()
    });
    let _ = std::fs::remove_dir_all(&dir);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Bug: a file written otherwise kept a run from every later state of the last run. Such a key ran the document to its
/// end, then again from `\begin{document}` to the edited line (4.2M steps for one letter).
#[test]
fn a_key_that_changes_a_file_the_build_reads_runs_what_uses_it() {
    if !installed() {
        return;
    }
    /// The edited section, of how many, and the share of the document's steps the second key may run in all runs.
    const AT: usize = 9;
    const OF: usize = 30;
    const SHARE: u64 = 6;
    let text = every_kind_of_line(OF);
    let dir = crate::support::tmp_root().join("incremental-written-otherwise");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (main, cfg) = (dir.join("main.tex"), crate::support::config());
    let mut wrong = Vec::new();
    for at in ["Heading @", "\\caption{Shown@"] {
        let at = at.replace('@', &AT.to_string());
        let place = text.find(&at).unwrap() + at.len();
        let mut checkpoints = Checkpoints::new(&cfg);
        std::fs::write(&main, &text).unwrap();
        Machine::build(&mut checkpoints, &text, &main, &cfg, true);
        for key in ["x", "xy"] {
            let edited = format!("{}{key}{}", &text[..place], &text[place..]);
            std::fs::write(&main, &edited).unwrap();
            let run = Machine::build(&mut checkpoints, &edited, &main, &cfg, true);
            let (ran, all) = checkpoints.ran;
            let full = Machine::build(&mut Checkpoints::new(&cfg), &edited, &main, &cfg, true);
            if let Some(differs) = first_difference(&said(&run), &said(&full)) {
                wrong.push(format!("{key:?} after {at:?}: not a fresh run's result, from {differs:?}"));
            }
            if key == "xy" && ran * SHARE > all {
                wrong.push(format!("{key:?} after {at:?}: ran {ran} of {all} steps, skipped {}", checkpoints.skipped));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Bug: the registers of that state kept the run before's counts, and the first figure reached its page a character
/// early: its caption read `word⟦s⟧`, the last letter never placed.
#[test]
fn a_float_keeps_its_text_where_a_rerun_goes_on_from_the_run_before() {
    if !installed() {
        return;
    }
    /// The section whose heading is edited, of how many: a figure of an earlier one waits for its page there.
    const AT: usize = 3;
    const OF: usize = 5;
    let text = every_kind_of_line(OF);
    let dir = crate::support::tmp_root().join("incremental-float-rejoin");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (main, cfg) = (dir.join("main.tex"), crate::support::config());
    let heading = format!("Heading {AT}");
    let place = text.find(&heading).unwrap() + heading.len();
    let edited = format!("{}x{}", &text[..place], &text[place..]);
    let mut checkpoints = Checkpoints::new(&cfg);
    std::fs::write(&main, &text).unwrap();
    Machine::build(&mut checkpoints, &text, &main, &cfg, true);
    std::fs::write(&main, &edited).unwrap();
    let run = Machine::build(&mut checkpoints, &edited, &main, &cfg, true);
    let full = Machine::build(&mut Checkpoints::new(&cfg), &edited, &main, &cfg, true);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(run.build_runs > 1, "the heading reaches the table of contents in a rerun");
    assert_eq!(first_difference(&said(&run), &said(&full)), None);
}

/// Bug: the last run's states, its end and its files' texts went into the run that was stopped. The next key placed the
/// states anew (40 million steps, 20 s) and then ran the document from its start: typing faster than a run made every
/// key cost more than opening the document.
#[test]
fn a_run_stopped_for_a_newer_key_leaves_the_last_finished_one() {
    if !installed() {
        return;
    }
    const SHARE: u64 = 10;
    let text = every_kind_of_line(12);
    let dir = crate::support::tmp_root().join("incremental-stopped");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let cfg = crate::support::config();
    let mut checkpoints = Checkpoints::new(&cfg);
    std::fs::write(&main, &text).unwrap();
    let typed = |keys: &str| text.replacen("Plain6", &format!("Plain6{keys}"), 1);
    Machine::build(&mut checkpoints, &text, &main, &cfg, true);
    Machine::build(&mut checkpoints, &typed("a"), &main, &cfg, true);
    // (the text stopped, after how many asks: at once, in run 1, in a later run)
    let stops = [("ab", 0), ("abc", 1), ("abc\\label{new}", 2), ("abc\\label{new}\\ref{new}", 40), ("abcd", 3)];
    for (keys, asks) in stops {
        let asked = std::cell::Cell::new(0);
        let stale = move || asked.replace(asked.get() + 1) >= asks;
        let build = || Machine::build(&mut checkpoints, &typed(keys), &main, &cfg, true);
        let (run, stopped) = satex::analysis::probe::cancellable(Box::new(stale), build);
        assert!(stopped || !run.exhausted, "{keys}: stopped without a newer text");
    }
    let edited = typed("abcde");
    let run = Machine::build(&mut checkpoints, &edited, &main, &cfg, true);
    let ((ran, all), placed) = (checkpoints.ran, checkpoints.placed);
    let full = Machine::build(&mut Checkpoints::new(&cfg), &edited, &main, &cfg, true);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(first_difference(&said(&run), &said(&full)), None);
    assert_eq!(placed, 0, "states around the edit were placed again");
    assert!(ran * SHARE <= all, "ran {ran} of {all} steps");
}

/// Bug: each key of a burst in a new place stopped the placing of the one before and began it again.
#[test]
fn the_first_key_of_a_burst_places_the_states_for_the_others() {
    if !installed() {
        return;
    }
    let text = every_kind_of_line(12);
    let dir = crate::support::tmp_root().join("incremental-burst");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let cfg = crate::support::config();
    let mut checkpoints = Checkpoints::new(&cfg);
    std::fs::write(&main, &text).unwrap();
    let typed = |keys: &str| text.replacen("Plain6", &format!("Plain6{keys}"), 1);
    Machine::build(&mut checkpoints, &text, &main, &cfg, true);
    let build = || Machine::build(&mut checkpoints, &typed("a"), &main, &cfg, true);
    let (_, stopped) = satex::analysis::probe::cancellable(Box::new(|| true), build);
    assert!(stopped);
    let edited = typed("ab");
    let run = Machine::build(&mut checkpoints, &edited, &main, &cfg, true);
    let placed = checkpoints.placed;
    let full = Machine::build(&mut Checkpoints::new(&cfg), &edited, &main, &cfg, true);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(first_difference(&said(&run), &said(&full)), None);
    assert_eq!(placed, 0, "states around the edit were placed again");
}

/// Bug: every key in a package probed all its commands again (10 s for 200 commands), and after the first fix one still
/// did that brought a new name, or took one: the run numbered its names apart from the last one.
#[test]
fn an_edited_package_probes_only_what_the_edit_reaches() {
    if !installed() {
        return;
    }
    const COMMANDS: usize = 12;
    let own: String =
        (0..COMMANDS).map(|n| format!("\\newcommand\\cm{}[1]{{\\textbf{{#1}}}}\n", (b'a' + n as u8) as char)).collect();
    let text = format!(
        "\\NeedsTeXFormat{{LaTeX2e}}\n\\ProvidesPackage{{edited}}\n\\newcommand\\opt[2][x]{{#1#2}}\n{own}\
         \\newcommand\\low[1]{{#1}}\n\\newcommand\\high[1]{{\\low{{#1}}}}\n\\endinput\n"
    );
    // The edit, and the commands it reaches. The last `\newcommand` stays: what it leaves in LaTeX's scratch names
    // (`\@let@token`) counts as read by any command that sets them anew.
    let edits: [(&str, &str, &[&str]); 5] = [
        ("\\cmc[1]{\\textbf", "\\cmc[1]{\\textit", &["cmc"]),
        ("\\low[1]{#1}", "\\low[1]{\\nosuchthing #1}", &["low", "high"]),
        ("\\low[1]{#1}", "\\low[2]{#1#2}", &["low", "high"]),
        ("\\newcommand\\opt[2][x]", "\\newcommand\\opt[2]", &["opt"]),
        ("\\endinput", "\\def\\brandnew#1{#1}\n\\endinput", &["brandnew"]),
    ];
    let dir = crate::support::tmp_root().join("incremental-package-probes");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("edited.sty");
    let mut cfg = crate::support::config();
    cfg.apply_profile(satex::project::config::Profile::Package).unwrap();
    // each run is made, none served from an earlier row's
    cfg.cache.document = false;
    let errors = |a: &Analysis| {
        let of =
            |r: &satex::queries::query::Record| (r["code"] == "package-call-error").then(|| r["message"].to_string());
        satex::linter::lint(a).iter().filter_map(of).collect::<Vec<_>>()
    };
    let mut wrong = Vec::new();
    for (from, to, reached) in edits {
        let edited = text.replacen(from, to, 1);
        // there, and back
        for (first, second, back) in [(&text, &edited, false), (&edited, &text, true)] {
            let mut checkpoints = Checkpoints::new(&cfg);
            std::fs::write(&main, first).unwrap();
            let old = checkpoints.analyze(first, &main);
            errors(&old);
            std::fs::write(&main, second).unwrap();
            // on from the last run's states, and as the language server runs a package, by its names alone
            let new = match back {
                false => checkpoints.analyze(second, &main),
                true => Machine::analyze_after(second, Some(&main), &cfg, Some(&old.interner)),
            };
            satex::analysis::probe::carry_ends(&old, &new);
            let kept: Vec<String> =
                new.faults.lock().unwrap().keys().map(|s| new.interner.name(*s).to_string()).collect();
            if kept.iter().any(|k| reached.contains(&k.as_str())) || kept.len() < COMMANDS {
                wrong.push(format!("{to}: kept {kept:?}"));
            }
            let fresh = errors(&Checkpoints::new(&cfg).analyze(second, &main));
            let found = errors(&new);
            if found != fresh {
                wrong.push(format!("{to}: {found:?}, a fresh run {fresh:?}"));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Bug: eight states were kept, each a copy of the record, so the first key in a new place ran an eighth of a long
/// document twice, and its run linted all before the edit again.
#[test]
fn the_first_key_in_a_new_place_runs_a_small_share() {
    if !installed() {
        return;
    }
    const OF: usize = 60;
    const SHARE: u64 = 8;
    let mut text = every_kind_of_line(OF);
    let dir = crate::support::tmp_root().join("incremental-first-key");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let mut cfg = crate::support::config();
    // as many states as a document some ten times as long has
    cfg.limits.checkpoint_steps /= 10;
    cfg.stream.enabled = true;
    (cfg.stream.after_ms, cfg.stream.every_ms) = (0, 0);
    let mut checkpoints = Checkpoints::new(&cfg);
    std::fs::write(&main, &text).unwrap();
    Machine::build(&mut checkpoints, &text, &main, &cfg, true);
    let copies = checkpoints.copies();
    let mut wrong = Vec::new();
    if let (Some(early), Some(last)) = (copies.get(copies.len() / 4), copies.last())
        && last > &(early * 3)
    {
        wrong.push(format!("the last state copied {last} bytes, an early one {early}: {copies:?}"));
    }
    // each key into the text the one before left
    for at in [55, 20, 40] {
        let edited = text.replacen(&format!("Plain{at} "), &format!("Plain{at}x "), 1);
        assert_ne!(edited, text);
        std::fs::write(&main, &edited).unwrap();
        let prefixes = std::rc::Rc::new(std::cell::Cell::new(0));
        let count = prefixes.clone();
        let then = Box::new(move |_: Analysis| count.set(count.get() + 1));
        let run =
            satex::analysis::machine::streaming(then, || Machine::build(&mut checkpoints, &edited, &main, &cfg, true));
        let ((ran, all), placed) = (checkpoints.ran, checkpoints.placed);
        let full = Machine::build(&mut Checkpoints::new(&cfg), &edited, &main, &cfg, true);
        if let Some(differs) = first_difference(&said(&run), &said(&full)) {
            wrong.push(format!("section {at}: not a fresh run's result, from {differs:?}"));
        }
        if (ran + placed) * SHARE > all || prefixes.get() > 0 {
            wrong.push(format!(
                "section {at}: ran {ran} and placed {placed} of {all} steps, {} prefixes",
                prefixes.get()
            ));
        }
        text = edited;
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// What of the documents' mutants a normal test run applies: one in this many (`SATEX_MUTANTS=all`, or `SHARE/SEED`).
const CI_SHARE: (u64, u64) = (32, 0);
/// Of the edits applied, one in this many is held against a fresh run; every one is held against its undo.
const FRESH: u64 = 4;

/// The share of mutants, and of fresh runs, this test run takes.
fn shares() -> ((u64, u64), (u64, u64)) {
    match std::env::var("SATEX_MUTANTS") {
        Ok(s) => {
            let picked = satex_oracle::truth::parse_share(&s);
            (picked, (FRESH, picked.1))
        }
        Err(_) => (CI_SHARE, (FRESH, CI_SHARE.1)),
    }
}

fn doc(id: &str, files: &[(&str, &str)]) -> Doc {
    let files: Files = files.iter().map(|&(name, text)| (name.to_string(), text.to_string())).collect();
    Doc { id: id.to_string(), main: "main.tex".to_string(), files, engine: "pdflatex".to_string(), runs: 1 }
}

/// `old` (the first there is in `file`) becomes `new`.
fn change(files: &Files, op: &str, class: Class, (file, old, new): (&str, &str, &str)) -> Mutant {
    let at = files[file].find(old).unwrap_or_else(|| panic!("{op}: no {old:?} in {file}"));
    let edit = Edit { file: file.to_string(), at, old: old.to_string(), new: new.to_string() };
    session::unnamed(op, &[edit], files, class)
}

/// A document opened in a directory of its own, held against `fresh` runs.
fn opened<'c>(
    doc: &Doc,
    tag: &str,
    cfg: &'c satex::project::config::Config,
    fresh: (u64, u64),
) -> Checked<Session<'c>> {
    let dir = kept_dir(doc, tag);
    Checked::new(
        Session::open(doc, &crate::support::scratch_dir(dir), cfg).expect("the document is written"),
        &doc.id,
        fresh,
    )
}

fn kept_dir(doc: &Doc, tag: &str) -> std::path::PathBuf {
    let thread = format!("{:?}", std::thread::current().id()).replace(|c: char| !c.is_ascii_alphanumeric(), "");
    crate::support::tmp_root().join(format!("kept-{tag}-{thread}")).join(doc.id.replace('/', "-"))
}

/// The failures of `checked`, each with the command that repeats it, the first inequality reduced.
fn wrongs(doc: &Doc, checked: &Checked<Session>, cfg: &satex::project::config::Config) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for f in &checked.failures {
        let steps: Vec<String> = f.chain.iter().map(|m| format!("{} {:?}", m.place(&doc.main), m.edits)).collect();
        out.push(format!("{:?} {}: {}\n  {}\n  {}", f.kind, doc.id, f.what, steps.join("\n  then "), f.command()));
    }
    if let Some(f) = checked.failures.iter().find(|f| f.kind == Kind::Incremental) {
        let dir = kept_dir(doc, "reduce");
        let smaller =
            session::reduced(doc, &f.chain, &dir, cfg).or_else(|| session::reduced(doc, &checked.past, &dir, cfg));
        out.push(format!("reduced:\n{}", smaller.unwrap_or_else(|| "the chain on its own does not repeat it".into())));
    }
    out
}

/// Prints a part's speed line and fails with what was wrong.
fn conclude(what: &str, tally: &Tally, start: std::time::Instant, wrong: &[String]) {
    let seconds = start.elapsed().as_secs_f64();
    println!(
        "{what}: {} steps, {:.1} a second, {} against a fresh run, {} met the last run, ran {} of {} steps ({:.1} %)",
        tally.steps,
        tally.steps as f64 / seconds,
        tally.fresh,
        tally.met,
        tally.ran.0,
        tally.ran.1,
        100.0 * tally.ran.0 as f64 / tally.ran.1.max(1) as f64
    );
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
}

/// Bug: (1) a paragraph edited on its second or a later line lost where its lines break: items it shares with later
/// paragraphs (the indent) stood with the later ones' places in the text. (2), (3) a build's rerun that went on from a
/// state of the run before forgot the sites only it had met, so an expansion or definition met there again was recorded
/// twice. (4) a build whose files did not settle leaves them joined (one page or two), and every later build of the
/// session read the join, though its run wrote one text whichever it read. (5) a key no database holds, corrected: the
/// files of the build before still asked for biber, and a run on them asks again whatever it cites. (6) a rule of the
/// rest taken from the last run stood among the marks of its line by their old number: before the box it follows.
#[test]
fn edits_whose_run_once_said_otherwise() {
    if !installed() {
        return;
    }
    const LINE: &str = "Every element has exactly one inverse, and the proof is short and it goes on for a while so that the line is full.\n";
    let paragraph = format!(
        "\\documentclass{{article}}\n\\begin{{document}}\n{LINE}{LINE}Then they are equal.\n\nNext paragraph.\n\n\\end{{document}}\n"
    );
    let twice = "\\documentclass{article}\n\\newcommand{\\figbox}[1]{%\n  \\begin{figure}[ht]\n    \\label{#1}\n  \\end{figure}}\n\
                 \\begin{document}\nFigure~\\ref{fig:result}.\n\n\\figbox{fig:setup}\n\n\\end{document}\n";
    let caption = "\\documentclass{article}\n\\usepackage{caption}\n\\begin{document}\n\\begin{figure}[ht]\n  \
                   \\caption{Results\\section{S}, the first one still pending.}\\label{fig:res}\n\\end{figure}\n\\end{figure}\n\\end{verbatim}\n\\end{document}\n";
    let spanning = "\\documentclass{article}\n\\usepackage{booktabs,longtable}\n\\begin{document}\n\\begin{longtable}[l]{@{}ll@{}}\n  \
                    \\endfoot\n  \\bottomrule\n\\end{longtable}\nTable~\\ref{tab:tide} is the last one.\n\\end{document}\n";
    let cites = |backend: &str| {
        format!(
            "\\documentclass{{article}}\n\\begin{{filecontents}}{{own.bib}}\n@book{{key, author = {{A. Author}}, title = {{A Title}}, date = {{2001}}}}\n\\end{{filecontents}}\n\
             \\usepackage[backend={backend}]{{biblatex}}\n\\addbibresource{{own.bib}}\n\\begin{{document}}\nAs \\cite{{key}} and \\cite{{key}} say.\n\\printbibliography\n\\end{{document}}\n"
        )
    };
    let ruled = "\\documentclass[11pt,oneside]{memoir}\n\\chapterstyle{bianchi}\n\\begin{document}\n\\tableofcontents*\n\
                 \\listoffigures*\n  \\section{Lemma}\n\\backmatter\n\\chapter{Closing words}\n\\end{document}\n";
    let (biber, bibtex) = (cites("biber"), cites("bibtex"));
    let only = biber.replace(" and \\cite{key}", "");
    let typo = vec![("\\cite{key} say", "\\cite{kex} say"), ("\\cite{kex} say", "\\cite{key} say")];
    let rows = [
        ("a key no database holds, corrected, with biber", biber.as_str(), typo.clone()),
        ("a key no database holds, corrected, with BibTeX", bibtex.as_str(), typo),
        (
            "the only key, in no database, corrected",
            only.as_str(),
            vec![("\\cite{key}", "\\cite{kex}"), ("\\cite{kex}", "\\cite{key}")],
        ),
        ("a chapter's rules after another number of marks", ruled, vec![("\\backmatter", "ackmatter")]),
        ("a line of a paragraph deleted", paragraph.as_str(), vec![("Then they are equal.\n", "")]),
        (
            "a word typed at a paragraph's end",
            paragraph.as_str(),
            vec![("equal.", "equal, x."), ("equal, x.", "equal, xy.")],
        ),
        ("a label set twice", twice, vec![("\\figbox{fig:setup}\n", "\\figbox{fig:setup}\n\\figbox{fig:setup}\n")]),
        ("a heading out of a caption", caption, vec![("\\section{S}", "")]),
        ("a table that spanned pages", spanning, vec![("\\end{longtable}", "\\end{verse}")]),
    ];
    let cfg = crate::support::config();
    let mut wrong = Vec::new();
    for (name, text, edits) in rows {
        let doc = doc(name, &[("main.tex", text)]);
        let mut checked = opened(&doc, "rows", &cfg, (1, 0));
        let mut files = doc.files.clone();
        for (old, new) in &edits {
            let m = change(&files, "typed", Class::Global, ("main.tex", old, new));
            files = apply(&files, &m.edits);
            checked.apply(&m);
        }
        for _ in &edits {
            checked.undo();
        }
        wrong.extend(wrongs(&doc, &checked, &cfg));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Bug: `query side-effects` named the first edge's caller and `query dependency-graph` listed edges as they were
/// added, so both changed with the edits made before.
#[test]
fn answers_do_not_tell_the_order_edges_were_added_in() {
    if !installed() {
        return;
    }
    use satex::queries::query::{Filter, Query, run};
    let doc = doc("edges", &[("main.tex", MAIN), ("chapter.tex", CHAPTER), ("appendix.tex", APPENDIX)]);
    let cfg = crate::support::config();
    let dir = crate::support::scratch_dir(kept_dir(&doc, "edges"));
    let mut session = Session::open(&doc, &dir, &cfg).expect("the document is written");
    let m = change(&doc.files, "deleted", Class::Global, ("main.tex", "\\ifodd\\pdfuniformdeviate 7\n", ""));
    session.edit(&m.edits);
    let edited = apply(&doc.files, &m.edits);
    std::fs::write(dir.join("main.tex"), &edited["main.tex"]).unwrap();
    let full = Machine::build(&mut Checkpoints::new(&cfg), &edited["main.tex"], &dir.join("main.tex"), &cfg, true);
    let rows = |a: &Analysis, q| -> Vec<String> {
        let rows = run(a, q, &Filter::Always);
        rows.into_iter().map(|r| serde_json::Value::Object(r).to_string()).collect()
    };
    let last = session.last();
    assert_eq!(first_difference(&rows(&last, Query::SideEffects), &rows(&full, Query::SideEffects)), None);
    for row in run(&last, Query::DependencyGraph, &Filter::Always) {
        let to: Vec<u64> = row["edges"].as_array().unwrap().iter().filter_map(|e| e["to"].as_u64()).collect();
        assert!(to.is_sorted(), "{row:?}");
    }
}

/// What a worker of [`each_document`] says.
enum Said {
    Begins(String),
    Ends(Vec<String>, Tally),
}

/// [`each_document`] over part `k` of `of` of the corpus.
fn each_of_part(k: usize, of: usize, check: Check) -> (Vec<String>, Tally) {
    let corpus = Arc::new(corpus());
    let docs = corpus.docs.iter().skip(k).step_by(of).cloned().collect();
    // a cold cache has a run build kernels and packages first
    each_document(&corpus, docs, crate::support::under_load(Duration::from_secs(60)), check)
}

/// `check` for each of `docs`: what was wrong, and what was counted. The documents run on a thread of their
/// own, which names each run before it begins. A run without an end in `bound` is wrong by that name, its thread is
/// told to stop, and the documents after it go on in another.
fn each_document(corpus: &Arc<Corpus>, docs: Vec<Doc>, bound: Duration, check: Check) -> (Vec<String>, Tally) {
    let (mut wrong, mut tally, mut next) = (Vec::new(), Tally::default(), 0);
    while next < docs.len() {
        let (say, heard) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let worker = std::thread::spawn({
            let (corpus, docs, stop) = (corpus.clone(), docs[next..].to_vec(), stop.clone());
            move || {
                let cfg = crate::support::config();
                let begins = say.clone();
                let begins = Box::new(move |run| drop(begins.send(Said::Begins(run))));
                let work = || {
                    for doc in docs {
                        let (wrong, tally) = check(&doc, &corpus, &cfg);
                        if say.send(Said::Ends(wrong, tally)).is_err() {
                            return;
                        }
                    }
                };
                let stopped = Box::new(move || stop.load(Ordering::Relaxed));
                session::telling(begins, || satex::analysis::probe::cancellable(stopped, work));
            }
        });
        let mut run = String::new();
        loop {
            match heard.recv_timeout(bound) {
                Ok(Said::Begins(name)) => run = name,
                Ok(Said::Ends(w, t)) => {
                    wrong.extend(w);
                    tally += t;
                    next += 1;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    stop.store(true, Ordering::Relaxed);
                    wrong.push(format!("no end within {bound:?}: {run}"));
                    next += 1;
                    break;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    if worker.join().is_err() {
                        wrong.push(format!("panicked: {run}"));
                        next += 1;
                    }
                    break;
                }
            }
        }
    }
    (wrong, tally)
}

/// How one document is checked: what was wrong, and what was counted.
type Check = fn(&Doc, &Corpus, &satex::project::config::Config) -> (Vec<String>, Tally);

/// Bug: a part of the mutants test ran for 99 minutes without a word, and with it every test after it.
#[test]
fn a_run_without_an_end_is_named_and_the_next_document_checked() {
    if !installed() {
        return;
    }
    let docs = ["stuck", "next"].map(|id| doc(id, &[("main.tex", "one two")]));
    // the kernel is in the cache before the clock runs
    drop(opened(&docs[1], "bound", &crate::support::config(), (1, 0)));
    let bound = crate::support::under_load(Duration::from_secs(3));
    let (wrong, tally) = each_document(&Arc::new(corpus()), docs.to_vec(), bound, |doc, _, cfg| {
        let mut checked = opened(doc, "bound", cfg, (1, 0));
        checked.apply(&change(&doc.files, "typed", Class::Global, ("main.tex", "two", "too")));
        if doc.id == "stuck" {
            loop {
                std::thread::park();
            }
        }
        (Vec::new(), Tally { steps: 1, ..Tally::default() })
    });
    assert_eq!(tally.steps, 1);
    let [stuck] = &wrong[..] else { panic!("{wrong:?}") };
    assert!(stuck.contains("stuck run afresh: typed@main.tex:1:5"), "{stuck}");
}

/// The mutants of `doc` the operators make, in document order, those of local effect first.
fn mutants_of(doc: &Doc, base: &Analysis, corpus: &Corpus) -> Vec<Mutant> {
    let base = satex_oracle::mutate::Base::new(doc, base);
    let mut skips = Default::default();
    let sites = corpus.ops.iter().flat_map(|op| satex_oracle::mutate::sites(&base, op, &mut skips));
    let mut all: Vec<Mutant> = sites.map(|s| s.mutant).collect();
    all.sort_by_key(|m| (m.class == Class::Global, m.edits.first().map(|e| (e.file.clone(), e.at))));
    all
}

fn corpus() -> Corpus {
    Corpus::read(Path::new(env!("CARGO_MANIFEST_DIR"))).expect("the operators and the ledger")
}

/// Bug: any reuse that is not exact.
fn mutants_on_the_kept_state(k: usize) {
    if !installed() {
        return;
    }
    let start = std::time::Instant::now();
    let (wrong, tally) = each_of_part(k, 2 * crate::PARTS, |doc, corpus, cfg| {
        let (picked, fresh) = shares();
        let mut checked = opened(doc, "one", cfg, fresh);
        let base = checked.runner.analysis.clone();
        for m in mutants_of(doc, &base, corpus).iter().filter(|m| pick(picked.1, picked.0, &doc.id, m)) {
            checked.apply(m);
            checked.undo();
        }
        (wrongs(doc, &checked, cfg), checked.tally)
    });
    conclude("edit and undo", &tally, start, &wrong);
}
// twice as many parts as the others: one of eight took half an hour
parts!(a_mutant_on_the_kept_state_says_what_a_fresh_run_says => mutants_on_the_kept_state:
    part_0 0, part_1 1, part_2 2, part_3 3, part_4 4, part_5 5, part_6 6, part_7 7, part_8 8, part_9 9,
    part_10 10, part_11 11, part_12 12, part_13 13, part_14 14, part_15 15);

/// Mutants a chain takes at most.
const CHAIN: usize = 4;

/// Bug: a state kept from an edit two steps ago that still held it, and tables whose rows depend on the order edits
/// came in.
fn chains(k: usize) {
    if !installed() {
        return;
    }
    let start = std::time::Instant::now();
    let (wrong, tally) = each_of_part(k, crate::PARTS, |doc, corpus, cfg| {
        let (picked, fresh) = shares();
        let mut rng = Lcg(doc.id.bytes().fold(picked.1, |h, b| h.wrapping_mul(31).wrapping_add(b.into())));
        if picked.0 > 1 && rng.below(picked.0 as usize / CHAIN) > 0 {
            return Default::default();
        }
        let mut checked = opened(doc, "chains", cfg, fresh);
        let base = checked.runner.analysis.clone();
        let all = mutants_of(doc, &base, corpus);
        // mutants whose places do not touch, in the order chosen
        let mut pile: Vec<Mutant> = Vec::new();
        for _ in 0..all.len().min(CHAIN * CHAIN) {
            let m = &all[rng.below(all.len())];
            let apart = |o: &Mutant| {
                session::after(&m.edits, &o.edits).is_some() && session::after(&o.edits, &m.edits).is_some()
            };
            if pile.len() < CHAIN && pile.iter().all(apart) {
                pile.push(m.clone());
            }
        }
        // each with its place after those before it
        let moved = |order: &[&Mutant]| -> Option<Vec<Mutant>> {
            let mut done: Vec<Mutant> = Vec::new();
            for m in order {
                let edits = done.iter().try_fold(m.edits.clone(), |e, d| session::after(&e, &d.edits))?;
                done.push(Mutant { edits, ..(*m).clone() });
            }
            Some(done)
        };
        if let [a, b, ..] = pile.as_slice()
            && let (Some(ab), Some(ba)) = (moved(&[a, b]), moved(&[b, a]))
        {
            let last = [ab, ba].map(|two| {
                let last = two.iter().fold(None, |_, m| Some(checked.apply(m)));
                two.iter().for_each(|_| drop(checked.undo()));
                last.expect("two steps")
            });
            if let Some(how) = session::differs(&last[0], &last[1]) {
                checked.fail(
                    Kind::Order,
                    format!("{} and {} in the other order: {how}", a.place(&doc.main), b.place(&doc.main)),
                );
            }
        }
        // all of them, then without one after the other
        let mut open: Vec<&Mutant> = pile.iter().collect();
        let mut now = doc.files.clone();
        for m in moved(&open).unwrap_or_default() {
            now = apply(&now, &m.edits);
            checked.apply(&m);
        }
        while !open.is_empty() && now != doc.files {
            let gone = open.remove(rng.below(open.len()));
            let Some(rest) = moved(&open) else { break };
            let then = rest.iter().fold(doc.files.clone(), |files, m| apply(&files, &m.edits));
            let back =
                session::unnamed(&format!("undo-{}", gone.op), &session::between(&now, &then), &now, Class::Global);
            let step = checked.apply(&back);
            now = then;
            if open.is_empty()
                && let Some(how) = session::differs(&step, checked.base())
            {
                checked.fail(Kind::Incremental, format!("all taken back, not the clean document: {how}"));
            }
        }
        (wrongs(doc, &checked, cfg), checked.tally)
    });
    conclude("chains", &tally, start, &wrong);
}
parts!(edits_in_any_order_say_what_a_fresh_run_says => chains);

/// Bug: a stopped run's states taken for a finished one's, and a prefix (`\begin{fi`) no run came back from.
fn typed(k: usize) {
    if !installed() {
        return;
    }
    // stopped at once, at the next question, and later in the run or in the build's next one
    const ASKS: [u32; 4] = [0, 1, 7, 40];
    let start = std::time::Instant::now();
    let (wrong, tally) = each_of_part(k, crate::PARTS, |doc, corpus, cfg| {
        let (picked, fresh) = shares();
        let mut rng = Lcg(doc.id.bytes().fold(picked.1, |h, b| h.wrapping_mul(31).wrapping_add(b.into())));
        if picked.0 > 1 && rng.below(picked.0 as usize / CHAIN) > 0 {
            return Default::default();
        }
        let mut checked = opened(doc, "typed", cfg, fresh);
        let base = checked.runner.analysis.clone();
        let short = |m: &&Mutant| matches!(&m.edits[..], [e] if (2..=MOST_KEYS).contains(&e.new.chars().count()));
        let all = mutants_of(doc, &base, corpus);
        let all: Vec<&Mutant> = all.iter().filter(short).collect();
        if all.is_empty() {
            return Default::default();
        }
        let m = all[rng.below(all.len())];
        let (whole, mut old) = (&m.edits[0], m.edits[0].old.clone());
        let ends = whole.new.char_indices().map(|(i, c)| i + c.len_utf8());
        for end in ends {
            let key = Edit { old: old.clone(), new: whole.new[..end].to_string(), ..whole.clone() };
            if rng.below(2) == 0 {
                let stopped = checked.runner.overtaken(&[key], ASKS[rng.below(ASKS.len())]);
                checked.tally.overtaken += usize::from(stopped);
                continue;
            }
            old = key.new.clone();
            checked.apply(&Mutant { edits: vec![key], class: Class::Global, ..m.clone() });
        }
        if old != whole.new {
            checked.apply(&Mutant { edits: vec![Edit { old, ..whole.clone() }], ..m.clone() });
        }
        let last = checked.runner.said();
        checked.against_fresh(&last);
        (wrongs(doc, &checked, cfg), checked.tally)
    });
    println!("{} runs overtaken", tally.overtaken);
    conclude("typed", &tally, start, &wrong);
}
parts!(a_word_typed_and_overtaken_ends_as_a_fresh_run => typed);

/// Keys of a word typed one by one at most.
const MOST_KEYS: usize = 12;

/// Bug: each place whose reuse rests on a rule of its own.
#[test]
fn an_edit_at_every_place_of_a_project_says_what_a_fresh_run_says() {
    if !installed() {
        return;
    }
    const PROJECT: &str = "\\documentclass{report}\n\\usepackage{own}\n\\newcommand\\term[1]{\\emph{#1}}\n\\includeonly{late}\n\
        \\begin{document}\n\\tableofcontents\n\\chapter{One}\\label{one}\nThe \\term{first word} stands in \\ref{two}, says \\cite{key}.\n\
        \\input{part}\nBetween them \\mark a line.\n\n\\include{late}\nAfter all.\n\
        \\bibliographystyle{plain}\n\\bibliography{refs}\n\\end{document}\n";
    let files = [
        ("main.tex", PROJECT),
        ("part.tex", "\\section{Part}\nA part of the text.\nAnd its second line.\n"),
        ("late.tex", "\\chapter{Late}\\label{two}\nIncluded text\\footnote{Below it.}.\n"),
        (
            "own.sty",
            "\\ProvidesPackage{own}\n\\renewcommand\\mark{\\textbf{marked}}\n\\newcommand\\unread{x}\n\\endinput\n",
        ),
        (
            "refs.bib",
            "@book{key,\n  author = {A. Author},\n  title = {A Title},\n  publisher = {Press},\n  year = {2001},\n}\n",
        ),
    ];
    // (place, file, before, after one key, after the next)
    let places = [
        ("preamble", "main.tex", "\\emph{#1}", "\\textbf{#1}", "\\textbf{#1.}"),
        ("argument", "main.tex", "first word", "first words", "first wordsy"),
        ("body", "main.tex", "After all", "Afters all", "After alls all"),
        ("comment", "main.tex", "After all.", "After all.%", "After all.%x"),
        ("input", "part.tex", "second line", "second lines", "second linesy"),
        ("include", "late.tex", "Included text", "Included texts", "Included textsy"),
        ("footnote", "late.tex", "Below it", "Below its", "Below itsy"),
        ("package", "own.sty", "{marked}", "{marks}", "{marksy}"),
        ("package, unused", "own.sty", "\\unread{x}", "\\unread{y}", "\\unread{yz}"),
        ("bibliography", "refs.bib", "A Title", "A Titles", "A Titlesy"),
        ("citation", "refs.bib", "{key,", "{kex,", "{key,"),
        ("heading, read back", "main.tex", "\\chapter{One}", "\\chapter{Ones}", "\\chapter{Onesy}"),
        ("label, read back", "late.tex", "\\label{two}", "\\label{twos}", "\\label{two}"),
    ];
    let cfg = crate::support::config();
    let (mut wrong, mut tally, start) = (Vec::new(), Tally::default(), std::time::Instant::now());
    for (place, file, before, one, two) in places {
        let doc = doc(&format!("project {place}"), &files);
        let mut checked = opened(&doc, "places", &cfg, (1, 0));
        let first = change(&doc.files, place, Class::Global, (file, before, one));
        let second = change(&apply(&doc.files, &first.edits), place, Class::Global, (file, one, two));
        checked.apply(&first);
        checked.apply(&second);
        checked.undo();
        checked.undo();
        wrong.extend(wrongs(&doc, &checked, &cfg));
        tally += checked.tally;
    }
    conclude("places", &tally, start, &wrong);
}

#[test]
fn a_failing_chain_reduces_to_the_edit_and_the_line_that_matter() {
    let doc = doc("reduce", &[("main.tex", "one\ntwo\nthree\nfour\nfive\n")]);
    let first = change(&doc.files, "a", Class::Global, ("main.tex", "one", "on"));
    let files = apply(&doc.files, &first.edits);
    let second = change(&files, "b", Class::Global, ("main.tex", "four", "fours"));
    let files = apply(&files, &second.edits);
    let third = change(&files, "c", Class::Global, ("main.tex", "two\n", ""));
    let chain = [first, second, third];
    // fails where the chain makes a line `fours` below the line `three`
    let fails = |files: &Files, chain: &[Mutant]| {
        let made = satex_oracle::shrink::applied(files, chain);
        !files["main.tex"].contains("fours") && made["main.tex"].contains("three\nfours\n")
    };
    assert!(fails(&doc.files, &chain));
    let (files, chain) = satex_oracle::shrink::smallest(&doc.files, &chain, &fails);
    assert_eq!(files["main.tex"], "three\nfour\n");
    let edits: Vec<&Edit> = chain.iter().flat_map(|m| &m.edits).collect();
    assert_eq!(edits, [&Edit { file: "main.tex".into(), at: 10, old: String::new(), new: "s".into() }]);
}

/// `text` with `typed` behind the first `at`, built again from `checkpoints`: a fresh build's result, and the steps of
/// the last run.
fn typed_behind(checkpoints: &mut Checkpoints, main: &Path, text: &str, at: &str, typed: &str) -> (Analysis, u64) {
    let cfg = crate::support::config();
    let place = text.find(at).unwrap_or_else(|| panic!("no {at:?}")) + at.len();
    let edited = format!("{}{typed}{}", &text[..place], &text[place..]);
    std::fs::write(main, &edited).unwrap();
    let run = Machine::build(checkpoints, &edited, main, checkpoints.cfg(), true);
    let full = Machine::build(&mut Checkpoints::new(&cfg), &edited, main, &cfg, true);
    assert_eq!(first_difference(&said(&run), &said(&full)), None, "{typed:?} behind {at:?}");
    (run, checkpoints.ran.0)
}

/// A key costs its paragraph, whatever the document's length: the second key at a place (the first one keeps the states
/// around it) runs what TeX takes for the paragraph, list or table it stands in, and as much in a document twice as long.
#[test]
fn a_word_typed_in_a_long_document_runs_its_paragraph() {
    if !installed() {
        return;
    }
    const PARAGRAPHS: usize = 200;
    /// The line starts and the paragraph's end on both sides, and what two counts of one block may differ by.
    const MARGIN: u64 = 1_000;
    let blocks = [
        ("words70", "Some words70 of a paragraph.\n\n"),
        ("item70", "\\begin{itemize}\n\\item An item70 here\n\\item Another\n\\end{itemize}\n\n"),
        ("cell70", "\\begin{tabular}{ll}\na cell70 & b \\\\\nc & d \\\\\n\\end{tabular}\n\n"),
    ];
    let document = |paragraphs: usize, block: &str| {
        let some =
            |n: std::ops::Range<usize>| n.map(|i| format!("Some text{i} of a paragraph.\n\n")).collect::<String>();
        let (before, after) = (some(0..PARAGRAPHS / 3), some(PARAGRAPHS / 3..paragraphs));
        format!("\\documentclass{{article}}\n\\begin{{document}}\n{before}{block}{after}\\end{{document}}\n")
    };
    let dir = crate::support::tmp_root().join("incremental-long");
    std::fs::create_dir_all(&dir).unwrap();
    let (main, cfg) = (dir.join("main.tex"), crate::support::config());
    let steps = |text: &str| {
        std::fs::write(&main, text).unwrap();
        Machine::build(&mut Checkpoints::new(&cfg), text, &main, &cfg, true).tex_steps()
    };
    let without = steps(&document(PARAGRAPHS, ""));
    for (at, block) in blocks {
        let alone = steps(&document(PARAGRAPHS, block)) - without;
        let [ran, longer] = [PARAGRAPHS, 2 * PARAGRAPHS].map(|paragraphs| {
            let text = document(paragraphs, block);
            let mut checkpoints = Checkpoints::new(&cfg);
            std::fs::write(&main, &text).unwrap();
            Machine::build(&mut checkpoints, &text, &main, &cfg, true);
            typed_behind(&mut checkpoints, &main, &text, at, "x");
            typed_behind(&mut checkpoints, &main, &text, at, "xy").1
        });
        assert!(ran <= alone + MARGIN, "behind {at}: ran {ran} steps, TeX takes {alone} for it");
        assert!(longer.abs_diff(ran) <= MARGIN, "behind {at}: ran {ran} steps, {longer} in a document twice as long");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A rerun of the build numbers its vertices anew, and so does every key after it. Bug: each key wrote the numbers of the
/// whole document. It writes those of its paragraph, and of what the end of a run makes anew (two per label), so as many
/// in a document with twice the text.
#[test]
fn a_word_typed_in_a_document_built_again_numbers_what_it_changed() {
    if !installed() {
        return;
    }
    const PARAGRAPHS: usize = 200;
    /// What two counts of one key may differ by: a few chunks end elsewhere.
    const MARGIN: u64 = 20;
    /// A key writes at most this share of the vertices.
    const SHARE: u64 = 20;
    let document = |paragraphs: usize| {
        let sections: String = (0..10)
            .map(|i| format!("\\section{{Part}}\\label{{s{i}}}\nSome words{i} of \\emph{{it}}, see \\ref{{s{i}}}.\n\n"))
            .collect();
        let rest: String = (0..paragraphs).map(|i| format!("More \\textbf{{text}} and $x_{i}$ here.\n\n")).collect();
        let head = "\\documentclass{article}\n\\begin{document}\n\\tableofcontents\n";
        format!("{head}{sections}{rest}\\end{{document}}\n")
    };
    let dir = crate::support::tmp_root().join("incremental-numbered");
    let cfg = crate::support::config();
    let [(short, _), (long, vertices)] = [PARAGRAPHS, 2 * PARAGRAPHS].map(|paragraphs| {
        let main = dir.join(paragraphs.to_string()).join("main.tex");
        std::fs::create_dir_all(main.parent().unwrap()).unwrap();
        let text = document(paragraphs);
        std::fs::write(&main, &text).unwrap();
        let mut checkpoints = Checkpoints::new(&cfg).checked();
        Machine::build(&mut checkpoints, &text, &main, &cfg, true);
        let mut vertices = 0;
        let written = ["x", "xy", "xyz"].map(|typed| {
            let (run, _) = typed_behind(&mut checkpoints, &main, &text, "words5", typed);
            vertices = run.graph.len() as u64;
            checkpoints.renumbered
        });
        (written, vertices)
    });
    let _ = std::fs::remove_dir_all(&dir);
    let said = format!("numbered anew per key: {short:?}, with twice the text {long:?}, of {vertices} vertices");
    assert!(long.iter().all(|&n| n > 0 && n * SHARE <= vertices), "{said}");
    assert!(short.iter().zip(&long).all(|(a, b)| a.abs_diff(*b) <= MARGIN), "{said}");
}

/// Bug: `\section` ends the paragraph before it and reads on into the next one, so no line start lay between
/// paragraphs: a key ran the sections after it too, a thesis's to its end.
#[test]
fn a_word_typed_before_a_heading_meets_the_last_run_in_it() {
    if !installed() {
        return;
    }
    // Each paragraph starts right behind its heading and ends at the next one.
    let body: String = (0..30).map(|i| format!("\\section{{Part}}\nSome words{i} of a paragraph.\n")).collect();
    let text = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\\end{{document}}\n");
    let dir = crate::support::tmp_root().join("incremental-headed");
    std::fs::create_dir_all(&dir).unwrap();
    let (main, cfg) = (dir.join("main.tex"), crate::support::config());
    let mut checkpoints = Checkpoints::new(&cfg);
    std::fs::write(&main, &text).unwrap();
    Machine::build(&mut checkpoints, &text, &main, &cfg, true);
    typed_behind(&mut checkpoints, &main, &text, "words10", "x");
    let (_, ran) = typed_behind(&mut checkpoints, &main, &text, "words10", "xy");
    let met = checkpoints.converged.clone();
    // The heading line's number: two lines before the body, two a section, and the one behind the edited paragraph.
    let heading = 2 + 2 * 11 + 1;
    assert_eq!(met.map(|m| m.1), Some(heading), "met in the heading behind the paragraph, ran {ran} steps");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bug: a build that ended on a file read as the join of two runs' texts was run once more by the first key, only to
/// read that file exact (a thesis: 5.6 million steps for one letter). A build from nothing ends on the join as well.
#[test]
fn a_key_after_a_build_that_ended_on_a_join_runs_once() {
    if !installed() {
        return;
    }
    // The width each run writes hangs on the list the run before wrote ([`a_line_changed_once_after_the_second_run_stays_exact`]).
    let text = r"\documentclass{article}\makeatletter
\newdimen\mx
\def\e#1{\setbox0\hbox{#1}\ifdim\wd0>\mx \global\mx\wd0 \fi}
\begin{document}
\InputIfFileExists{\jobname.lst}{}{}
\immediate\write\@auxout{\string\gdef\string\PQ{\the\mx}}
\newwrite\tf@lst\immediate\openout\tf@lst\jobname.lst
\@ifundefined{PQ}{\immediate\write\tf@lst{\string\e{WW1}}}{\immediate\write\tf@lst{\string\e{1}}}
\immediate\closeout\tf@lst

Some words40 here.

\end{document}
";
    let dir = crate::support::tmp_root().join("incremental-joined-aux");
    std::fs::create_dir_all(&dir).unwrap();
    let (main, cfg) = (dir.join("main.tex"), crate::support::config());
    let mut checkpoints = Checkpoints::new(&cfg);
    std::fs::write(&main, text).unwrap();
    let first = Machine::build(&mut checkpoints, text, &main, &cfg, true);
    let joined = |a: &Analysis| a.facts.diagnostics.iter().any(|d| d.code == Code::BuildWidened);
    assert!(joined(&first), "the build ends on a join: {} runs", first.build_runs);
    for typed in ["x", "xy"] {
        let (run, ran) = typed_behind(&mut checkpoints, &main, text, "words40", typed);
        assert_eq!(run.build_runs, 1, "typed {typed}: ran {ran} steps in the last run");
        assert!(joined(&run), "typed {typed}: the report says what it read");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bug: after an edited heading the rerun ran on from the table of contents to the next state the steps had brought: a
/// thesis' first chapter with its listings. It now goes on from the first line behind the list.
#[test]
fn a_rerun_goes_on_right_behind_the_contents_it_read() {
    if !installed() {
        return;
    }
    // One line behind the contents takes more steps than all else, and no state lies behind it but by steps.
    let work = "\\newcount\\n\\def\\spin{\\advance\\n1 \\ifnum\\n<20000 \\expandafter\\spin\\fi}\\spin";
    let text = format!(
        "\\documentclass{{article}}\n\\begin{{document}}\n\\tableofcontents\\clearpage\n{work}\n\nWords.\n\n\\section{{Heading}}\nText.\n\n\\end{{document}}\n"
    );
    let dir = crate::support::tmp_root().join("incremental-behind-contents");
    std::fs::create_dir_all(&dir).unwrap();
    let (main, cfg) = (dir.join("main.tex"), crate::support::config());
    let mut checkpoints = Checkpoints::new(&cfg);
    std::fs::write(&main, &text).unwrap();
    Machine::build(&mut checkpoints, &text, &main, &cfg, true);
    typed_behind(&mut checkpoints, &main, &text, "{Heading", "x");
    let (run, _) = typed_behind(&mut checkpoints, &main, &text, "{Heading", "xy");
    assert!(run.build_runs > 1, "the heading reaches the contents in a rerun");
    assert!(checkpoints.skipped > 20_000, "the long line is skipped: {} steps are", checkpoints.skipped);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A report of `chapters` `\include`d files of sections, each referring to its own labels and to pages of the file
/// before it. `moved` starts the last file: what it does once the `.aux` is read reaches no other file. With `word`,
/// the build is kept and run again after that word replaced `Words` once in file 2. Returns the last build, and of
/// its last pass the steps run and the steps it has.
fn chaptered(chapters: usize, moved: &str, word: Option<&str>, rejoin: bool) -> (Analysis, (u64, u64)) {
    let name = format!(
        "incremental-chaptered-{chapters}-{}-{}-{}-{}",
        moved.len(),
        word.is_some(),
        std::process::id(),
        THREAD.with(|t| *t)
    );
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(name));
    let words = "Words fill this paragraph so that it has a line or two of text. ".repeat(3);
    let file = |c: usize| {
        let before = c.max(2) - 1;
        let part = |i: usize| {
            format!(
                "\\section{{Part {i}}}\\label{{s{c}.{i}}}\n{words}See Section~\\ref{{s{c}.{i}}} and page~\\pageref{{s{before}.{i}}}.\n\n{words}\n\n"
            )
        };
        let start = if c == chapters { moved } else { "" };
        format!("{start}\\chapter{{Chapter {c}}}\\label{{c{c}}}\n{}", (1..=6).map(part).collect::<String>())
    };
    for c in 1..=chapters {
        std::fs::write(dir.join(format!("p{c}.tex")), file(c)).unwrap();
    }
    let includes: String = (1..=chapters).map(|c| format!("\\include{{p{c}}}\n")).collect();
    let text =
        format!("\\documentclass{{report}}\n\\begin{{document}}\n\\tableofcontents\n{includes}\\end{{document}}\n");
    let main = dir.join("main.tex");
    std::fs::write(&main, &text).unwrap();
    let mut cfg = crate::support::config();
    (cfg.cache.rejoin, cfg.cache.rejoin_steps, cfg.limits.checkpoint_steps) = (rejoin, 0, 1);
    let mut checkpoints = Checkpoints::new(&cfg);
    let mut a = Machine::build(&mut checkpoints, &text, &main, &cfg, word.is_some());
    if let Some(word) = word {
        std::fs::write(dir.join("p2.tex"), file(2).replacen("Words", word, 1)).unwrap();
        a = Machine::build(&mut checkpoints, &text, &main, &cfg, true);
    }
    satex::project::overlay::clear();
    let _ = std::fs::remove_dir_all(&dir);
    (a, checkpoints.ran)
}

/// What a pass ran of its steps, in thousandths.
fn share((ran, all): (u64, u64)) -> u64 {
    ran * 1000 / all.max(1)
}

/// The last file breaks one page more once the `.aux` is there: its labels and the page total move.
const PAGE_MORE: &str = "\\makeatletter\\@ifundefined{r@c1}{}{\\null\\newpage}\\makeatother\n";

/// Bug: the third pass of a build ran every chapter again where the second moved the last one's pages: each forced
/// page break compares the page total, which had changed, and that counted as a read of its value.
#[test]
fn a_late_pass_runs_only_the_chapters_that_read_what_moved() {
    if !installed() {
        return;
    }
    let mut shares = Vec::new();
    for chapters in [3, 6, 12] {
        let (full, all) = chaptered(chapters, PAGE_MORE, None, false);
        let (a, ran) = chaptered(chapters, PAGE_MORE, None, true);
        assert_eq!((a.build_runs, full.build_runs), (3, 3));
        assert!(ran.0 < all.0, "the third pass of {chapters} ran {ran:?}, in full {all:?}");
        assert_eq!(first_difference(&said_but_steps(&a), &said_but_steps(&full)), None, "of {chapters}");
        assert_eq!(graph_and_facts(&a), graph_and_facts(&full), "graph and facts of {chapters}");
        shares.push(share(ran));
    }
    assert!(shares.is_sorted_by(|a, b| a >= b), "the share run grows with the chapters: {shares:?}");
    assert!(shares[0] < 300, "the third pass ran {shares:?} thousandths of 3, 6 and 12 chapters");
}

/// A changed page number that does reach a chapter is seen there, and a counter that moves every later number.
#[test]
fn a_late_pass_runs_the_chapters_a_moved_number_reaches() {
    if !installed() {
        return;
    }
    let numbered = "\\makeatletter\\@ifundefined{r@c1}{}{\\stepcounter{chapter}}\\makeatother\n";
    for moved in [PAGE_MORE, numbered] {
        // The first file reads the last one's page and number.
        let reads = format!("{moved}See page~\\pageref{{c1}}.\n\n");
        let build = |rejoin| {
            let (a, ran) = chaptered(6, &reads, None, rejoin);
            (a.build_runs, said_but_steps(&a), graph_and_facts(&a), a.written.clone(), ran)
        };
        let (a, full) = (build(true), build(false));
        assert_eq!((a.0, first_difference(&a.1, &full.1)), (full.0, None));
        assert_eq!((a.2, a.3), (full.2, full.3), "graph, facts and files written");
        assert!(a.4.0 < full.4.0, "the last pass ran all of its {} steps", a.4.1);
    }
}

/// An edit is a pass with one changed line: it runs a small share of the document, whatever its size.
#[test]
fn an_edit_of_a_word_runs_a_small_share_of_any_number_of_chapters() {
    if !installed() {
        return;
    }
    let mut shares = Vec::new();
    for chapters in [3, 6, 12] {
        let (a, ran) = chaptered(chapters, "", Some("Other words"), true);
        let (full, _) = chaptered(chapters, "", Some("Other words"), false);
        assert_eq!(first_difference(&said_but_steps(&a), &said_but_steps(&full)), None, "of {chapters}");
        shares.push(share(ran));
    }
    assert!(shares.iter().all(|&s| s < 150), "the edit ran {shares:?} thousandths of 3, 6 and 12 chapters");
}

/// A count the `.aux` hands on, one more each pass, and a body that writes `seen` back: what each pass wrote, and
/// the steps the last pass skipped.
fn counted(seen: &str, rejoin: bool) -> (Vec<String>, u64) {
    let name = format!("incremental-counted-{}-{}-{}", seen.len(), std::process::id(), THREAD.with(|t| *t));
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(name));
    let words = "Words fill this paragraph so that it has a line or two of text.\n\n".repeat(6);
    let counts = r"\makeatletter\providecommand\runs{0}\AtEndDocument{\immediate\write\@auxout{\gdef\string\runs{\the\numexpr\runs+1\relax}}}";
    let text = format!(
        "\\documentclass{{article}}\n{counts}\n\\begin{{document}}\n{words}\\immediate\\write\\@auxout{{\\gdef\\string\\seen{{{seen}}}}}\n\n{words}\\end{{document}}\n"
    );
    let main = dir.join("main.tex");
    std::fs::write(&main, &text).unwrap();
    let mut cfg = crate::support::config();
    // Four passes read the count as it stands, the fifth every count: no line is widened before.
    (cfg.cache.rejoin, cfg.cache.rejoin_steps, cfg.limits.checkpoint_steps) = (rejoin, 0, 1);
    (cfg.limits.build_runs, cfg.limits.build_widen_after) = (5, 5);
    let mut checkpoints = Checkpoints::new(&cfg);
    let a = Machine::build(&mut checkpoints, &text, &main, &cfg, false);
    satex::project::overlay::clear();
    let _ = std::fs::remove_dir_all(&dir);
    (a.written_runs.iter().map(|run| format!("{run:?}")).collect(), checkpoints.skipped)
}

/// A name compared and nothing else is read as the comparison's outcome. Compared and then typeset, written before
/// it is compared, or compared with another outcome, it is read whole: each pass writes what a pass in full writes.
#[test]
fn a_compared_number_is_read_whole_where_more_than_its_outcome_counts() {
    if !installed() {
        return;
    }
    let bodies = [
        r"\ifnum\runs<9 few\else many\fi",
        r"\ifnum\runs=2 two\else other\fi",
        r"\ifnum\runs<9 few\fi\runs",
        r"\runs\ifnum\runs<9 few\fi",
        r"\def\runs{7}\ifnum\runs<9 few\fi",
        r"\ifnum\runs<9 \edef\runs{\runs\runs}\fi\ifnum\runs<9 few\else many\fi",
        r"\ifnum\numexpr\runs*2\relax<5 few\else many\fi",
        r"\ifnum 3<\runs\relax more\else few\fi",
    ];
    for seen in bodies {
        let (written, _) = counted(seen, true);
        assert_eq!(written, counted(seen, false).0, "{seen}");
    }
    assert!(counted(bodies[0], true).1 > 0, "a pass whose comparison came out alike ran its body again");
}

/// A short article built from nothing with `start` at its top: the passes taken, whether the last read a join of the
/// passes before, and whether the bound on passes was hit.
fn settled(start: &str) -> (u32, bool, bool) {
    let name = format!("incremental-settled-{}-{}-{}", start.len(), std::process::id(), THREAD.with(|t| *t));
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(name));
    let words = "Words fill this paragraph so that it has a line or two of text.\n\n".repeat(6);
    let text = format!(
        "\\documentclass{{article}}\n\\begin{{document}}\n\\makeatletter{start}\\makeatother\n\\section{{One}}\\label{{x}}\n{words}See page~\\pageref{{x}}.\n\\end{{document}}\n"
    );
    let main = dir.join("main.tex");
    std::fs::write(&main, &text).unwrap();
    let mut cfg = crate::support::config();
    (cfg.limits.build_runs, cfg.limits.build_widen_after) = (4, 2);
    let a = Machine::analyze_build(&text, Some(&main), &cfg);
    satex::project::overlay::clear();
    let _ = std::fs::remove_dir_all(&dir);
    let widened = a.facts.diagnostics.iter().any(|d| d.code == Code::BuildWidened);
    (a.build_runs, widened, a.limits.iter().any(|l| l.key == "build_runs"))
}

/// A page break that comes with the third pass, as a table of contents brings one: LaTeX builds the document in four
/// passes, the fourth leaving the files as it found them. Bug: with four passes allowed the fourth read every number
/// the third had moved as any number, so a page reference was no page, and biblatex's lists of back references
/// parted eight paths over 35 million steps.
#[test]
fn a_build_that_settles_in_its_last_pass_reads_no_join() {
    if !installed() {
        return;
    }
    let late = r"\@ifundefined{r@x}{}{\label{y}}\@ifundefined{r@y}{}{\null\clearpage}";
    assert_eq!(settled(late), (4, false, false), "passes, a join read, the bound hit");
    // Nothing moves after the second pass: the third confirms it.
    assert_eq!(settled(r"\@ifundefined{r@x}{}{\null\clearpage}"), (3, false, false));
}

/// What does not settle still ends, on a join that holds what the last pass wrote. A count of passes moves in every
/// pass, so the last of four reads it as any number. A break that comes with the fourth pass is confirmed by none:
/// one pass past the bound reads the moved page as a join.
#[test]
fn a_build_that_moves_on_ends_on_a_join() {
    if !installed() {
        return;
    }
    let counts = r"\providecommand\runs{0}\AtEndDocument{\immediate\write\@auxout{\gdef\string\runs{\the\numexpr\runs+1\relax}}}";
    assert_eq!(settled(counts), (4, true, false), "passes, a join read, the bound hit");
    // A value that swings between two states moves in every pass too.
    let swings = r"\providecommand\swing{0}\AtEndDocument{\immediate\write\@auxout{\gdef\string\swing{\ifnum\swing=0 1\else 0\fi}}}";
    assert_eq!(settled(swings), (4, true, false));
    let later = r"\@ifundefined{r@x}{}{\label{y}}\@ifundefined{r@y}{}{\label{z}}\@ifundefined{r@z}{}{\null\clearpage}";
    assert_eq!(settled(later), (5, true, false));
}

/// Bug: a kept state held where its run's stack began. The run resumed from it put that back at its end, so what expands
/// there (a listing the document's end cuts) was measured against another run's stack and cut as nested too deeply.
#[test]
fn a_run_deeper_on_the_stack_than_the_one_it_resumes_ends_alike() {
    if !installed() {
        return;
    }
    /// `run` with this much more of the thread's stack used.
    #[inline(never)]
    fn deeper<R>(kib: usize, run: impl FnOnce() -> R) -> R {
        let used = std::hint::black_box([0u8; 64 << 10]);
        let done = if kib > 64 { deeper(kib - 64, run) } else { run() };
        std::hint::black_box(&used);
        done
    }
    let text = "\\documentclass{article}\n\\usepackage{listings}\n\\section{Data layout}\nSome words.\n\n\
                More text.\n\n\\begin{lstlisting}[style=c-style,morecomment={[l]\\%}]\n";
    let dir = crate::support::tmp_root().join("incremental-deeper");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let mut cfg = crate::support::config();
    // a run is cut past a quarter of it, and takes the thread's own stack while half of it is free there
    cfg.limits.stack = bytesize::ByteSize::mib(4);
    let mut checkpoints = Checkpoints::new(&cfg);
    std::fs::write(&main, text).unwrap();
    Machine::build(&mut checkpoints, text, &main, &cfg, true);
    typed_behind(&mut checkpoints, &main, text, "Some words", "x");
    deeper(2 << 10, || typed_behind(&mut checkpoints, &main, text, "Some words", "xy"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A loop inside one line ends a paragraph in every round, at one place of the line with the same lists open: a state
/// taken there in one round is no state of another. Guards the states inside a line; no bug of its own.
#[test]
fn a_key_before_a_loop_in_a_line_meets_the_same_round() {
    if !installed() {
        return;
    }
    let rounds = [
        // each round counts and sets a heading of its own
        "\\n=0 \\loop\\section{Part}Text \\the\\n.\\advance\\n1 \\ifnum\\n<4 \\repeat",
        // the rounds differ in nothing the page shows
        "\\n=0 \\loop\\par\\relax Text.\\advance\\n1 \\ifnum\\n<4 \\repeat",
        // what the key changes is set again in the second round
        "\\n=0 \\loop\\par\\relax\\ifnum\\n=1 \\setbox0\\lastbox\\fi Text.\\advance\\n1 \\ifnum\\n<4 \\repeat",
    ];
    let dir = crate::support::tmp_root().join("incremental-line-loop");
    std::fs::create_dir_all(&dir).unwrap();
    let (main, cfg) = (dir.join("main.tex"), crate::support::config());
    for round in rounds {
        for before in ["Some words here.\n", "Some words here. "] {
            let rest: String = (0..20).map(|i| format!("Later {i}.\n\n")).collect();
            let text = format!(
                "\\documentclass{{article}}\n\\newcount\\n\n\\begin{{document}}\n{before}{round}\n\n{rest}\\end{{document}}\n"
            );
            let mut checkpoints = Checkpoints::new(&cfg);
            std::fs::write(&main, &text).unwrap();
            Machine::build(&mut checkpoints, &text, &main, &cfg, true);
            for typed in ["x", "xy", "xyz", "xy"] {
                let (run, _) = typed_behind(&mut checkpoints, &main, &text, "Some words", typed);
                let edited = text.replacen("Some words", &format!("Some words{typed}"), 1);
                let full = Machine::build(&mut Checkpoints::new(&cfg), &edited, &main, &cfg, true);
                assert_eq!(graph_and_facts(&run), graph_and_facts(&full), "{typed:?} before {round}");
                assert_eq!(run.steps, full.steps, "{typed:?} before {round}");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bug: a file a package writes for the next pass under a name no list holds (pdfcomment's `\jobname.upa`) had no
/// number in the first pass, which only looked for it. The second pass numbered its files otherwise, so with a large
/// graph every state of the first was dropped unseen and a thesis ran its second pass in full.
#[test]
fn a_second_pass_meets_the_first_behind_a_file_only_it_finds() {
    if !installed() {
        return;
    }
    let build = |rejoin: bool| {
        let name = format!("incremental-found-{}-{}", std::process::id(), THREAD.with(|t| *t));
        let dir = crate::support::scratch_dir(crate::support::tmp_root().join(name));
        let words = "Words fill this paragraph so that it has a line or two of text.\n\n".repeat(300);
        let notes = r"\InputIfFileExists{\jobname.xyz}{}{}\newwrite\notes\immediate\openout\notes=\jobname.xyz \immediate\write\notes{\relax}\immediate\closeout\notes";
        let text = format!("\\documentclass{{article}}\n\\begin{{document}}\n{notes}\n\n{words}\\end{{document}}\n");
        let main = dir.join("main.tex");
        std::fs::write(&main, &text).unwrap();
        let mut cfg = crate::support::config();
        (cfg.cache.rejoin, cfg.cache.rejoin_steps, cfg.limits.checkpoint_steps) = (rejoin, 0, 1);
        // every graph is too large to meet a state renumbered
        cfg.cache.rejoin_apart = 0;
        let mut checkpoints = Checkpoints::new(&cfg);
        let a = Machine::build(&mut checkpoints, &text, &main, &cfg, false);
        satex::project::overlay::clear();
        let _ = std::fs::remove_dir_all(&dir);
        (a, checkpoints.ran, checkpoints.skipped)
    };
    let ((a, ran, skipped), (full, ..)) = (build(true), build(false));
    assert_eq!(a.build_runs, 2);
    assert_eq!(said(&a), said(&full));
    // the rest behind the file is the first pass's: without its states the pass skips nothing
    assert!(skipped > 0 && ran.0 * 2 < ran.1, "the second pass ran {ran:?} steps and skipped {skipped}");
}

/// `paragraphs` labelled ones behind `first`, built in `passes` that each read the count of passes: what each pass
/// wrote, and the steps the last one ran of its steps.
fn held_behind(first: &str, paragraphs: usize, passes: u16, rejoin: bool) -> (Vec<String>, (u64, u64)) {
    let name = format!("incremental-held-{}-{paragraphs}-{}-{}", first.len(), std::process::id(), THREAD.with(|t| *t));
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(name));
    let counts = r"\makeatletter\providecommand\runs{0}\AtEndDocument{\immediate\write\@auxout{\gdef\string\runs{\the\numexpr\runs+1\relax}}}";
    let words = |i| format!("Words fill this paragraph so that it has a line or two.\\label{{p{i}}}\n\n");
    let body: String = (0..paragraphs).map(words).collect();
    let text =
        format!("\\documentclass{{article}}\n{counts}\n\\begin{{document}}\n{first}\n\n{body}\\end{{document}}\n");
    let main = dir.join("main.tex");
    std::fs::write(&main, &text).unwrap();
    let mut cfg = crate::support::config();
    (cfg.cache.rejoin, cfg.cache.rejoin_steps, cfg.limits.checkpoint_steps) = (rejoin, 0, 1);
    (cfg.limits.build_runs, cfg.limits.build_widen_after) = (passes, passes);
    let mut checkpoints = Checkpoints::new(&cfg);
    let a = Machine::build(&mut checkpoints, &text, &main, &cfg, false);
    satex::project::overlay::clear();
    let _ = std::fs::remove_dir_all(&dir);
    (a.written_runs.iter().map(|run| format!("{run:?}")).collect(), checkpoints.ran)
}

/// Bug: a pass that held one `\write` more for the next page than the pass before met none of its states again, as
/// the held lists differ until a page ships. A stretch that only adds to the list is taken over with what it added
/// (the fourth pass ran 36 % of its steps, now 24 %); one that ships the page runs.
#[test]
fn a_stretch_that_only_adds_to_the_held_writes_is_taken_over() {
    if !installed() {
        return;
    }
    // the third pass holds a write more from inside a paragraph, the fourth one less again
    let more = r"Start \ifnum\runs=2 \write\@auxout{\relax}\fi here.";
    let (written, ran) = held_behind(more, 400, 4, true);
    assert_eq!(written, held_behind(more, 400, 4, false).0);
    assert!(ran.0 * 2 < ran.1, "the fourth pass ran {ran:?} steps behind one more held write");
    let firsts = [
        // between paragraphs, where it is an item of the page too
        r"\ifnum\runs=2 \write\@auxout{\relax}\fi Start.",
        // each pass another one
        r"Start \write\@auxout{\gdef\string\was{\runs}}here.",
        // a page ships in the middle of what follows
        r"Start \ifnum\runs=2 \write\@auxout{\relax}\fi here.\par\vbox to 2\textheight{}\clearpage",
    ];
    for first in firsts {
        assert_eq!(held_behind(first, 60, 5, true).0, held_behind(first, 60, 5, false).0, "{first}");
    }
}
