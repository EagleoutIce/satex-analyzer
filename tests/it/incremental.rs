//! A run resumed from a checkpoint after an edit says exactly what a full
//! run of the edited document says ([`satex::analysis::machine::Checkpoints`]).

use crate::support::installed;
use satex::analysis::machine::{Analysis, Checkpoints, Machine};
use std::path::Path;

fn at(analysis: &Analysis, span: satex::engine::tex::Span) -> String {
    format!("{}:{}:{}", analysis.file_name(span.file), span.line, span.col)
}

/// Everything compared: the diagnostics, the facts in the order they were
/// recorded, what was typeset, and how many steps TeX takes ([`Analysis::tex_steps`]). Not the
/// steps the run counted itself: those leave out what kept effects replayed, and which ones a
/// run holds depends on its history (a rerun that rejoined the last run holds its own, not the
/// ones the skipped stretch kept).
fn said(analysis: &Analysis) -> Vec<String> {
    let name = |sym| analysis.interner.name(sym).to_string();
    // A vertex by what it is: its number only links facts within one run, and a build that
    // numbers like its last run (a rerun that may rejoin it) numbers it otherwise.
    let meaning = |m: satex::analysis::facts::MeaningKind| match m {
        satex::analysis::facts::MeaningKind::Macro(id) => match analysis.graph.vertex(id) {
            Some(v) => format!("Macro({:?} {} {})", v.tag, name(v.name), at(analysis, v.span)),
            None => "Macro(?)".to_string(),
        },
        other => format!("{other:?}"),
    };
    let diagnostics = analysis
        .facts
        .diagnostics
        .iter()
        .map(|d| format!("{:?}|{}|{}|{}|{}", d.severity, d.code, at(analysis, d.span), d.count, d.message));
    let defs = analysis
        .facts
        .defs
        .iter()
        .map(|d| format!("def|{}|{}|{}|{}|{}", name(d.name), name(d.by), d.tag, at(analysis, d.span), d.certain));
    let expansions = analysis
        .facts
        .expansions
        .iter()
        .map(|e| format!("use|{}|{}|{}|{}", name(e.name), at(analysis, e.span), e.count, meaning(e.meaning)));
    let occurrences =
        analysis.facts.occurrences.iter().map(|o| format!("occ|{:?}|{}|{}", o.kind, o.key, at(analysis, o.span)));
    let summary = [format!("steps|{}", analysis.tex_steps()), format!("typeset|{}", analysis.typeset)];
    diagnostics.chain(defs).chain(expansions).chain(occurrences).chain(summary).chain(keyed(analysis)).collect()
}

/// The facts kept by place in the project's own files, in the order of their places: a resumed
/// run writes the edited lines' entries into the last run's tables where they stand. (Those in
/// a package's files depend on what a cache served, which other tests compare.) And every
/// vertex of the graph is found at its site: the sites follow the vertices the edit moved.
fn keyed(analysis: &Analysis) -> Vec<String> {
    let facts = &analysis.facts;
    let own = |at: &satex::engine::tex::Span| analysis.project_file(at.file);
    let mut out: Vec<String> = Vec::new();
    let place = |at: &satex::engine::tex::Span| self::at(analysis, *at);
    out.extend(facts.types.iter().filter(|(at, _)| own(at)).map(|(at, ty)| format!("type|{}|{ty:?}", place(at))));
    out.extend(facts.csnames.iter().filter(|(at, _)| own(at)).map(|(at, r)| format!("csname|{}|{r:?}", place(at))));
    out.extend(facts.slots.iter().filter(|(at, _)| own(at)).map(|(at, slot)| format!("slot|{}|{slot}", place(at))));
    out.extend(facts.spaces.iter().filter(|(at, _)| own(at)).map(|(at, m)| format!("space|{}|{m:?}", place(at))));
    out.extend(facts.kept_spaces.iter().filter(|at| own(at)).map(|at| format!("kept space|{}", place(at))));
    let read = facts.lines.keys().filter(|(file, _)| analysis.project_file(*file));
    out.extend(read.map(|(file, line)| format!("line|{}:{line}", analysis.file_name(*file))));
    out.sort();
    let graph = &analysis.graph;
    let lost = (graph.vertices.iter().enumerate())
        .filter(|(i, v)| graph.find(v.span, v.name, v.tag).map(|id| id.index()) != Some(*i))
        .map(|(i, v)| format!("vertex {i} not at its site {}", self::at(analysis, v.span)));
    out.extend(lost);
    out
}

/// The first place `a` and `b` differ, if they do.
fn first_difference(a: &[String], b: &[String]) -> Option<(usize, Option<String>, Option<String>)> {
    (0..a.len().max(b.len())).find(|&i| a.get(i) != b.get(i)).map(|i| (i, a.get(i).cloned(), b.get(i).cloned()))
}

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

/// A build's rerun, after the `.aux` changed, resumes on the line that
/// opens the document: the preamble before it read nothing that changed.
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

/// A build of a document whose preamble opens and sums a file the body writes (a note column's
/// `.slnc`), with `between` on the line before `\begin{document}`, and whose body writes what it got from
/// it to `\jobname.sum`: what that file held, and the steps the build's last run skipped. The
/// file reads `a`, then `b` for good: three runs. With `steady` it reads `a` for good: two runs,
/// the second the first to find the file.
fn summed(between: &str, rejoin: bool) -> (Option<String>, u64) {
    summed_as(between, rejoin, false)
}

/// [`summed`], the file `steady` or not.
fn summed_as(between: &str, rejoin: bool, steady: bool) -> (Option<String>, u64) {
    summed_in(between, rejoin, steady, false)
}

/// [`summed_as`], the lines that open and sum the file in a file of their own the main file
/// `\input`s when `inputs`: the call of `\input` is open where the build file is read.
fn summed_in(between: &str, rejoin: bool, steady: bool, inputs: bool) -> (Option<String>, u64) {
    let dir = crate::support::tmp_root().join(format!(
        "incremental-rejoin-{rejoin}-{steady}-{inputs}-{}-{}",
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
    (sum, checkpoints.skipped)
}

/// Intuition: a build's rerun resumes before the first file it reads that changed. A build file
/// the preamble reads (scrlayer-notecolumn sums and opens its `.slnc` there) sends every rerun
/// back into the preamble, though nothing up to `\begin{document}` reads what it found. Once
/// past that read the rerun's state equals the last run's apart from those names and that
/// stream, so it goes on from the last run's state where the document begins, with its own
/// values of them. Where the rest of the preamble reads one (`\copied`), it must run that rest.
/// Bug pinned: a thesis ran 150M steps of preamble again in runs 2 and 3 (16 s each).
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

/// Intuition: a file's number in a run's table is where the run first looked for it, found or
/// not. A build file the preamble looks for (a note column's `.slnc`) is missing in the first
/// run and there in the second: both runs number it alike, so the second run's state equals the
/// first one's past the read and goes on from the first run's state where the document begins.
/// The stream the file is open on is the runs' only other difference: a rest of the preamble that
/// reads another stream goes on from the last run too, one that tests this stream runs.
/// Bug pinned: only a found file took a number, so the file that appeared shifted every later
/// number and no rerun after it could rejoin: a thesis ran its whole preamble again in build run 2.
/// Then the rest of a thesis' preamble read some stream, braces its package caches replayed left
/// `align_state` apart, the first run's call graph had the sum call an unknown name, a hook's code
/// that named the sum counted as a use, and so did a call's check of the names it had read.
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

/// Intuition: a build file read inside a call (a package or an `\input` file that sums it) is
/// read while the call's record is open. The runs read it otherwise (the first one found no file,
/// so its sum is unknown), so their logs of that call differ. The call's record then holds what
/// each run read before they met: the rerun keeps none of it and goes on from the last run's state
/// where the document begins. A rest that reads the sum still runs.
/// Bug pinned: the open call's read log differed in length by the unknown sum's read, so no rerun
/// rejoined inside an `\input` file or a package that sums a build file.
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

/// A build whose body writes label `two` as `1` once the `.aux` defines label `one`, else `0`, and
/// `late` on its middle line, then writes `\seen` to `\jobname.sum`: three runs, the third
/// reading `two` as `1`. Its last run, the steps that run skipped, and what it wrote to `.sum`.
fn relabeled(late: &str, rejoin: bool) -> (Analysis, u64, Option<String>) {
    labeled(r"\immediate\write\@auxout{\string\newlabel{two}{{\ifx\r@one\undefined 0\else 1\fi}{1}}}", late, rejoin)
}

/// [`relabeled`] with `two` the line that writes label `two`.
fn labeled(two: &str, late: &str, rejoin: bool) -> (Analysis, u64, Option<String>) {
    labeled_in(two, late, rejoin, false)
}

/// [`labeled`], with `wrapped` the paragraphs read from a file of their own that `\input` reads
/// inside a macro's argument (`\wrapped{...}`), whose expansion stays open over them. Once the
/// `.aux` defines label `two`, the argument assigns `\count255` before the file: an assignment
/// more under that expansion than in the run before. Every run assigns it again at the end.
fn labeled_in(two: &str, late: &str, rejoin: bool, wrapped: bool) -> (Analysis, u64, Option<String>) {
    // One folder per test thread: tests that run the same build at once must not share its
    // files, and a test's builds must share one, since what they said names its paths.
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

/// Intuition: a build reruns because a label changed, and only what reads that label runs
/// otherwise. Once the rerun's state equals the last run's apart from the label's binding, the
/// stretch up to its next read runs alike in both runs: the rerun goes on from the last run's
/// state where that read begins (here the end, whose `.aux` check reads every label), with its
/// own binding of the label. A body that reads the label on its middle line runs that line:
/// what it got is the rerun's value, as in a full run.
/// Bug pinned: a rerun rejoined the last run only in the preamble, so every build rerun ran its
/// whole body again (a thesis: 498M steps, 210 s of its second run, the third never reached).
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

/// A report of `\include`d files with sections, labels, references, lists and notes, whose second
/// file writes another number for a label once the `.aux` is there. `read` starts the third file and `after`
/// the fourth. The build, and the steps its last run skipped.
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

/// Intuition: a macro's body defines a scratch name at one place for every call, and its row in the
/// facts holds the latest text. The last run called it with the same text before and after the
/// place where the runs meet, so its row does not change there. This run called it with the new number
/// before, and the call after still leaves the old text: the rerun must not keep its own.
/// Bug pinned: only rows that changed past the meeting were looked at, so the final text of such a
/// definition was the one from before it.
#[test]
fn a_rejoined_run_has_the_latest_text_of_a_definition_made_again() {
    if !installed() {
        return;
    }
    let held = |rejoin| {
        let read = "\\newcommand\\hold[1]{{\\def\\held{#1}}}\\expandafter\\ifx\\csname r@late\\endcsname\\relax\\else\\edef\\n{\\getrefnumber{late}}\\expandafter\\hold\\expandafter{\\n}\\let\\n\\relax\\fi\n\n";
        let (a, _) = settled_report(4, read, "\\hold{1}\n\n", rejoin);
        let name = a.interner.lookup("held").expect("defined");
        let texts = a.facts.defs.iter().filter(|d| d.name == name).map(|d| {
            let text = d.mac.as_ref().map(|m| satex::engine::tex::detokenize(&m.replacement_text, &a.interner));
            (text, d.certain)
        });
        (texts.collect::<Vec<_>>(), said_but_steps(&a), graph_and_facts(&a))
    };
    let (full, joined) = (held(false), held(true));
    assert_eq!(full.0.last().and_then(|d| d.0.as_deref()), Some("1"), "{:?}", full.0);
    assert_eq!(joined, full);
}

/// Intuition: the same for an edit ([`a_rejoined_run_has_the_latest_text_of_a_definition_made_again`]):
/// the edited line defines `\hold` and calls it with another text, the call after the place where the
/// edited run meets the last one gives the scratch name the old text again. No state with a token
/// of the edited line may be met: the end would keep this run's row.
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
    let held = |a: &Analysis| {
        let name = a.interner.lookup("held").expect("defined");
        let texts = a.facts.defs.iter().filter(|d| d.name == name).map(|d| {
            let text = d.mac.as_ref().map(|m| satex::engine::tex::detokenize(&m.replacement_text, &a.interner));
            (text, d.certain)
        });
        texts.collect::<Vec<_>>()
    };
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

/// Intuition: a document may read its whole body inside a macro's argument (a thesis's
/// `\hideindraft{...}` around chapters it `\input`s), so that expansion stays open where the
/// runs meet. A rerun that assigned more under it (a label the `.aux` now defines) counts more
/// assignments since it began. What a cut would make of that count is only which names were
/// written since: those are alike, so the rerun rejoins the last run as with no wrapper.
/// Bug pinned: the count itself was compared, so a thesis's reruns never rejoined ("path
/// state") and each ran its whole body again (370M steps of a 4-run build's last run).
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

/// Intuition: a rerun's `.aux` may hold more lines than the last run's (a label written once
/// another is known). Reading them makes more vertices and fact rows, so every later one is
/// numbered higher by the same count in the rerun. Its states past the `.aux` are the last
/// run's renumbered: the rest runs alike and the rerun may go on from a later state of the
/// last run, as a full run would end. Bug pinned: states were compared by their counts of
/// vertices and rows ("graph", "facts"), so a thesis whose chapter `.aux` files grew ran its
/// whole body again in build run 3 (500M steps) and never rejoined.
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

/// Intuition: a rerun may break more pages before it meets the last run (a label it now knows
/// asks for a break). The count of pages broken is the machine's own, read by no TeX code: the
/// page counter TeX sees is a binding, compared as one. States that differ by that count go on
/// alike. Each break also makes vertices (`\outputpenalty`, `\box255`), so the rest is numbered
/// apart by them: the rerun rejoins with the last run's state renumbered by vertex sites, and
/// ends with a full run's graph and facts.
/// Bug pinned: states were compared by their page count and their counts of vertices, so a run
/// that broke one page more before the meet rejoined at no line ("mode or pages", then "graph").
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

/// A run's vertex count, its edges by their ends' sites, and its counts of definitions,
/// expansions and occurrences: what a rerun that rejoined the last one must end with as a full one.
fn graph_and_facts(a: &Analysis) -> (usize, std::collections::BTreeSet<String>, [usize; 3]) {
    let counts = [a.facts.defs.len(), a.facts.expansions.len(), a.facts.occurrences.len()];
    (a.graph.len(), crate::package_cache::edges(a), counts)
}

/// Intuition: an edit is a change of a file the user wrote. A file the build writes and reads
/// back under a name of its own (a note column's `.slnc`) changes from run to run: that is the
/// build, and the read log sends the rerun back before its read. Bug pinned: such a file
/// counted as a text of the project, so a rerun after which only it had changed was taken for
/// an edit of it: the run first ran the old text again to place checkpoints around the "edit"
/// (a thesis: 18.5 s of build run 3) and numbered its lists and names as an edit's run does.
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
                satex::project::overlay::set(&dir.join(name), written.clone());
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

/// Intuition: a build's second run reads the `.aux` the first wrote. When
/// the project changes between the runs (a tool writes a `.tex` file next
/// to the document), the checkpoints and the read log go, and with them the
/// first run's end: an empty log says nothing changed, so that end was
/// reused and the second run never read the `.aux`. The bug pinned: a
/// reference stayed undefined in a document that defines its label.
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

/// Intuition: a float numbered per page reads its page from the `.aux` (a thesis template's
/// `\curpgnum`). Run 1 has no page and numbers `0/n`, run 2 numbers by the pages run 1 wrote,
/// run 3 writes the same `.aux`: three runs, as pdflatex takes. Pins that the build settles
/// and does not flip between the page-less and the paged numbers (suspected on a thesis whose
/// fourth run was only cut by `limits.seconds`).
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
    let cfg = crate::support::config();
    let analysis = Machine::build(&mut Checkpoints::new(&cfg), text, &main, &cfg, false);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(analysis.build_runs, 3);
    assert!(text_of(&analysis, "r@b").starts_with("{1/2}{1}"), "{}", text_of(&analysis, "r@b"));
    assert!(text_of(&analysis, "r@c").starts_with("{2/1}{2}"), "{}", text_of(&analysis, "r@c"));
}

/// Intuition: a build widens a written line to the join of its texts only once reruns
/// changed it again (a page that keeps moving). Here run 2 writes a width measured from the
/// list run 1 wrote, run 3 measures the renumbered list once more: one change, as in TeX's
/// third run, so run 4 reads it exact. Bug pinned: any line run 3 changed was joined with
/// run 2's, so a thesis's list of figures read a number width of `1<digit>pt` from then on.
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
    let cfg = crate::support::config();
    let analysis = Machine::build(&mut Checkpoints::new(&cfg), text, &main, &cfg, false);
    let _ = std::fs::remove_dir_all(&dir);
    // pdflatex: 0.0pt, 25.55562pt, 5.00002pt, 5.00002pt
    assert_eq!(analysis.build_runs, 4);
    assert_eq!(text_of(&analysis, "PQ"), "5.00002pt");
}

/// A known document is one path however often the editor builds it: the
/// second build reads the files the first left, which hold what it writes.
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

/// An edit inside a body read as one argument (a beamer frame) resumes, the
/// next time, inside the document before that body: the run on the way to
/// the edited line keeps a checkpoint shortly before it, and says what a
/// full run says.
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

/// A package's look-ahead (`\usepackage`'s `\@ifnextchar[`) that holds the
/// `\begin` of the next line still leaves a restart point before the line
/// that opens the document: the build's rerun does not load the package again.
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

/// After an edit, a run that resumes before it checks, at each later line the
/// last run kept a checkpoint on, whether its state is the last run's again.
/// Then the last run's rest is reused, with this run's facts up to there
/// (`Checkpoints::converged`). A word in a paragraph changes no binding, mode
/// or file written, so the states meet on the next line. A changed definition
/// keeps them apart up to the last line that reads it: the rest never touched the
/// name, so it ends as the edit bound it. A changed label the `.aux` gets or a page
/// grown longer keeps them apart. An inserted line moves every later place, so the
/// rest is run again. In every case the result is a full run's.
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

/// A word changed in the argument of the document's own macro, the commonest edit there is. The run remembered that
/// call to the end, as the last one with an argument, so the states never met again and each such edit ran all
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

/// A `\title` is rendered aside (`Machine::aside`) on a copy of the state, which starts
/// without the last uses of the names. Put back, the run then noted no use from there on,
/// so after an edit of a definition the last run's rest seemed to read no name the edit
/// changed: the rest was spliced before the line that reads it. It must meet past that line.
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

/// A word typed in a paragraph leaves nothing a later line reads, so the run
/// after it reuses the last run's rest from a later line on: `Text`'s offsets
/// into the characters set move by the word's change in length. The line right
/// after the paragraph may not meet yet: the `\par` call open there recorded
/// the edited line's width. Typing on, each run meets the one before at the
/// checkpoint it kept where it met its own predecessor.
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

/// A word typed that is shorter or longer than the one it replaces moves every
/// later character's offset, and the counts of tokens taken and assignments
/// made. Whether or not the runs meet (here the page builder's item count
/// differs to the page end, so they do not), the result is the full run's.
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

/// The typeset rows of `path`'s lines `lo..=hi`, without the page order: a paragraph the page
/// builder still holds has none yet.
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

/// An edit inside a paragraph runs that paragraph first, from the checkpoint the full run
/// resumes from, up to the paragraph's end (`RunHooks::preview`): TeX breaks a paragraph into lines
/// from the state at its start and its own text, so its rows are the full run's. Pins: the
/// playground waited for the whole run (and the page builder holds the paragraph until the
/// page ships, so the runs never meet earlier); a longer word and a word in the last
/// paragraph are covered too. The preview is the run itself up to the paragraph's end, handed on
/// there while the run goes on (it ran the paragraph twice before); the main file's last paragraph
/// ends with the run, so the run's own rows are its preview and none is handed on early.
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

/// After an edit, the run hands on a whole provisional analysis as soon as its state equals
/// the last run's apart from the page being built (`RunHooks::provisional`): the rows after are the last
/// run's, its page breaks marked not exact. Every paragraph row equals a full run's, so the
/// Typeset view shows the whole document long before the exact run ends. Bug pinned: the
/// view waited for the exact run, which the page builder keeps from meeting the last one
/// until the page ships.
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
    // A word in a paragraph: the states meet once the page differs only in what it holds.
    // Dropping a word may move an output routine (on a cold cache it does here): no
    // provisional run then may be, the exact one stands alone. None is ever wrong.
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

/// Every checkpoint copies what grows along the document (graph, facts,
/// sites), so a long document's checkpoints took several times the run's own
/// memory.  `limits.checkpoint_memory` bounds what they copy together, and a
/// rerun from the fewer that stay says what a full run says.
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

/// The last run's rest is reused only where it read nothing that changed. Here the chapter is
/// read twice: after an edit in it the run resumes before its first reading, and on the lines
/// between the two readings its state equals the last run's, whose rest read the old chapter
/// again. Pins: a run resumed before the edited file was opened (a checkpoint kept where the
/// document begins) spliced the last run's end at a line before the file, with the old text.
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

/// A report of `chapters` included chapters, each with `sections` sections of five blocks: a
/// paragraph that cites an equation, a numbered claim with references, an equation, a list
/// with a footnote, and a figure. What a thesis is made of, small enough to run in seconds.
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

/// A word typed in a paragraph of one chapter of a long report runs that paragraph again, no
/// more: the run resumes at the edited line, meets the last run on the first line past the
/// paragraph, and takes the rest from it. The first edit at a place first runs the old text
/// again from the checkpoint before it, to place those two states; the next ones find them.
/// Pins: every typed word ran the document from `\begin{document}` to its end (a thesis: minutes).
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

/// Intuition: a run that resumes inside an edited file reads the rest of the new text, so what it
/// read of that file is the new text. Every checkpoint taken after the file is closed stands on
/// that read. Bug pinned (a thesis): the read log kept the entry of the text before the edit. So after
/// one typed word in a chapter no checkpoint of a later chapter held any more: a word typed two
/// chapters on resumed inside the first edited chapter (446 M steps, 150 to 180 s), and opening a
/// file in the editor, which changes no text, ran the rest of the document again (101 s).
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

/// One random edit of `text` as typed in the editor: a word inserted, a character appended,
/// a word deleted, a line doubled or a blank line added. Only body lines change, after `\begin{document}`
/// (or anywhere in a file without one), never the last one, so the document still ends.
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

/// Random edit sequences, each built as the editor builds it (checkpoints kept across edits, the
/// build's files left for the next build), say what a fresh build of the same files says, step
/// for step. The model of the LSP test `typing_a_command_ends_with_the_fresh_run_s_findings`, over
/// every kind of incremental reuse at once: a resume before the edit, a splice of the last run's
/// rest where the states meet, a rerun after the `.aux` changed. Pins any reuse that is not exact.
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
    // how often a rule's findings stood from the lint before
    let mut stood = 0;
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
                stood += kept.stood.len();
                linted = Some((incremental, kept));
            }
        }
    }
    assert!(stood > 0, "no finding stood across any edit");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A document the rules whose findings stand across an edit ([`satex::linter::Kept`]) each
/// find something in: a macro nothing uses and one that calls itself with no test, in the
/// main file, and a label given twice, in the chapter the edits are typed into.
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

/// Intuition: a word typed into a paragraph changes what is typeset, nothing a rule about
/// definitions, recursion or labels reads. Their findings are kept from the lint before
/// ([`satex::linter::Kept`]), also where the word moves a `\ref` on its line. They are found
/// anew where the edit touches what they read: a finding on the edited line (its place
/// moved), a file the rule read for a fix, a label or a definition typed. Each time the
/// findings are those of a lint that keeps nothing.
/// Pins: every rule ran over the whole document after each typed character.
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
    // (file, text replaced, its replacement, the rules whose findings may stand)
    let all = vec!["unused-definition", "unguarded-recursion", "duplicate-label"];
    let edits: [(&Path, &str, &str, Vec<&str>); 6] = [
        // a word before a `\ref` on its line: the reference moves, no rule reads where it stands
        (&chapter, "A paragraph of", "A typed paragraph of", all.clone()),
        (&chapter, "The last paragraph", "The very last paragraph", all.clone()),
        // on the line of the label given twice: its finding stands there, and is found anew
        (&chapter, "A second one", "A second, typed one", vec!["unused-definition", "unguarded-recursion"]),
        // a label typed: an occurrence more
        (&chapter, "The very last paragraph", "The very last\\label{three} paragraph", vec![]),
        // the file the unused macro's fix reads
        (&main, "\\section{One}", "\\section{One typed}", vec![]),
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
        let wrong: Vec<_> = kept.stood.iter().filter(|code| !stand.contains(code)).collect();
        assert!(wrong.is_empty(), "typed {now}: findings stood that the edit touched: {wrong:?}");
        linted = (run, kept);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A book: about 500 pages of generated paragraphs in sections (doc/site/e2e/kinds/big.mjs
/// builds the same for the playground). A word typed in its middle must not cost a run of the
/// book: the run resumes at the edit, meets the last run a page on and takes that run's rest.
/// Counted in steps, so the bound holds on a loaded machine; the seconds are printed.
/// Pins the whole chain on a large input: checkpoints kept within their number and memory,
/// placed around the edit, the splice of the rest. It was red: the book records over a
/// million list items, past half of the old bound (2^21, now `limits.list_items`), where a
/// run after an edit numbers its lists apart from the last run's and can never take its rest:
/// every typed word ran the second half of the book again (2.6M steps for 2 thousand).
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

/// A checkpoint stands where a line of the document starts. A line that ends in a control
/// word never showed one: TeX skips the line's end with the blanks after the name (tex.web
/// § 347), so the run goes from the end of one command straight into the next. Such an end is
/// as good as the next line's start ([`Mouth::quiet_line_mark`]). Pins: a document whose body
/// is commands, one per line (`\Blinddocument` many times, 470 pages), kept no checkpoint
/// after `\begin{document}`, and a word typed near its end ran the whole body again.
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

/// A run after an edit keeps a checkpoint at the first line past each of the next pages it
/// ships (`AFTER_EDIT`): the page holding the edited paragraph is where the states meet again,
/// the page builder holds that paragraph until then (a chapter's `\clearpage` here). So the
/// next edit there meets this run one page on and splices the rest, a small share of the
/// document's steps, with the full run's result. Pins: the next stale checkpoint was an eighth of the step spacing away, and
/// on a long thesis (few checkpoints within the memory budget) a typed word ran the rest of the
/// document again.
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

/// An edit in a file read by `\include` resumes inside it, with the full run's result.
/// `\include` tests the file before it reads it (`\IfFileExists`, l3file's `\file_full_name:n`,
/// asks for its size): the size is one unknown number per file, so the test reads nothing an
/// edit changes. Pins: the size was read as the file's text, the file counted as read twice,
/// and a thesis of included chapters ran from `\begin{document}` again for every typed word.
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

/// Intuition: `\openin` only opens a file (tex.web § 1275), its first `\read` takes the text, so
/// `\openin` + `\ifeof` (TeX Live 2022's `\IfFileExists`) asks only whether the file is there.
/// An edit in the file then resumes inside it. Bug: `\openin` read the whole text, so the file
/// counted as read twice and every checkpoint in it fell with the edit.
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

/// A build that makes its kernel and class caches and the next build, served from them, say
/// the same, row for row. An edit's rerun resumes from the first build's checkpoints and
/// splices its rest, so any row the two kinds of run record differently breaks the rerun.
/// Pins: the cold run went on from the kernel capture, whose names share macro bodies, so kept
/// call effects (keyed by body) were replayed elsewhere than warm, and a replay counted no uses.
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

/// Intuition: inserting an overlay command into a beamer frame is one edit,
/// and the build that resumes before it must say what a build from nothing
/// says. Pins a resumed build of an approximated beamer document (unknown
/// colour names, errors on undecided paths) that published other findings
/// than a fresh one: found by the LSP edit-sequence driver (cex-edit).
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

/// Intuition: the editor's build after an edit starts from the files the
/// last build left, and must say what a build from no files says. Pins an
/// `\include` commented out: the chapter's label stayed in the run's facts
/// (no undefined reference), which a fresh `satex lint` reports.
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

/// Intuition: a name built around a number's unknown digits is one name per
/// number, whichever run builds it. Pins the name spelling the number
/// token's index: a run resumed after an edit numbers its new names after
/// the last run's, so `\__seq_map_<n>:w` was another name than in a fresh
/// build (the beamer red's first difference).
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

/// Intuition: the status line says where the run reads (`slides.tex:13`); a line past the file's end names a place
/// that does not exist. Pins the playground's `slides.tex:1695` on an 18-line beamer file during a build's second run
/// after an edit (userrun j13): the innermost file frame's line climbed past the file.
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
    satex::util::progress::listen(Some(Box::new(move |s: &satex::util::progress::Status| {
        if s.file == "progress-line.tex" {
            keep.lock().unwrap().push((s.run, s.line, s.text.clone()));
        }
    })));
    let cfg = crate::support::config();
    let mut checkpoints = Checkpoints::new(&cfg);
    let _ = Machine::build(&mut checkpoints, text, &main, &cfg, false);
    let edited = text.replace("More.", "More, more.");
    std::fs::write(&main, &edited).unwrap();
    let _ = Machine::build(&mut checkpoints, &edited, &main, &cfg, false);
    satex::util::progress::listen(None);
    let _ = std::fs::remove_dir_all(&dir);
    let lines = edited.lines().count() as u64 + 1;
    let seen = seen.lock().unwrap();
    assert!(!seen.is_empty(), "the builds named no line of the file");
    let past: Vec<_> = seen.iter().filter(|(_, line, _)| *line > lines).collect();
    assert!(past.is_empty(), "{} of {} statuses past line {lines}: {past:?}", past.len(), seen.len());
}

/// Letters typed into a paragraph whose lines are not known (it holds a kern of unknown
/// width), with paragraphs and no page break after it: the run
/// meets the last one on a line of the same page and takes its rest, with a full run's result.
/// Such a paragraph is 1 to n lines, n bounded by its breakpoints; the bound is rounded up to
/// a power of two, so one more letter moves it at most once in a while (here: at most once
/// in the four letters).
/// Pins: every typed letter raised the bound, and the page's length with it, so the runs met
/// only past the next forced page break (a thesis chapter: 12M to 109M steps per typed word).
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

/// A word typed before a call of the document's own macro that reads a label and writes one:
/// what the run notes of the call (the name read, the line written) stands in the macro's
/// body, in a line no edit touched, and names the call, which moved along its line. The
/// run takes these rows as its own and meets the last run after the paragraph.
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

/// The caret stands on a line before anything is typed there. A server places that line's
/// checkpoints while it is idle ([`Checkpoints::place_at`]): a run of the unchanged text from
/// the last checkpoint before the line, which keeps one at the line and some past it. The
/// first word typed there then resumes at its line and meets the last run after its
/// paragraph, as every later word does, with a full run's result. Placing again at the
/// same line places nothing.
/// Pins: the first edit at a place ran the old text again from the last kept checkpoint
/// before it while the user waited (a thesis: 24M steps, 5 s, before the edit's own run).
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

/// A paragraph typed into between generated sections (`blindtext`): every later line's text
/// comes from a package, so the last character the document itself set stays on the edited
/// line, and the edit's own characters move it. Typing on, each run still meets the last one
/// after the paragraph and splices its rest, with a full run's result.
/// Pins: the run never met the last one ("a place on the edited lines"), and every keystroke
/// ran the rest of the document again.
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

/// Intuition: the `\x` in `\two` is one site. After a redefinition its call reads another
/// definition, so the row of its last time must not answer. The same where one command defines it
/// again: the definition is the one read before, its maker is another call. Bug class pinned: a
/// row kept by the site alone loses the read of the new definition, or the edge to its maker.
#[test]
fn a_call_site_reads_the_definition_made_since_its_last_time() {
    rows_agree("redefined", "\\def\\x{1}\\def\\two{\\x}\n\\two\n\\two\n\\def\\x{2}\n\\two\n\\two\n");
    rows_agree("made again", "\\def\\mk{\\def\\x{1}}\\def\\two{\\x}\n\\mk\n\\two\n\\two\n\\mk\n\\two\n\\two\n");
}

/// Intuition: the `\x` in `\leaf` is one site for every call from the file that gets there, and
/// each of them expands it: the row answers, the edge from the new caller is still made. An `\x`
/// handed to two macros is one site within two calls, which read it each. Bug class pinned: a row
/// that answers for another caller loses that caller's edge, or a name its caller calls.
#[test]
fn a_call_site_reached_from_two_callers_belongs_to_both() {
    rows_agree("two calls", "\\def\\x{1}\\def\\leaf{\\x}\\def\\a{\\leaf}\\def\\b{\\leaf}\n\\a\n\\b\n\\a\n\\b\n");
    rows_agree(
        "handed on",
        "\\def\\x{1}\\def\\a#1{#1}\\def\\b#1{#1}\\def\\pass#1{\\a{#1}\\b{#1}}\n\\pass{\\x}\n\\pass{\\x}\n",
    );
}

/// Call rows (`call_rows`) leave the graph the run makes without them: the same vertices,
/// edges in the same order, stored bytes and findings. Intuition: a row only says that a
/// call's vertex and read edges are there already. Covered: a macro called again at one
/// site (the row answers), redefined between two calls (other definitions read), run by
/// another call from the file (other reader), re-made by another call (other maker), under
/// an undecided test (a control dependency: no row), and an edit resumed from a checkpoint
/// copy (a copy starts without rows), and a caller redefined at one site between two calls
/// (what it calls is forgotten, so it is noted again). With kept effects and without: then every
/// call runs, and most repeats differ in nothing but the call they are read for, whose edges a
/// row adds itself. A row that answered after any of these
/// changed would lose a read edge, a side effect edge, or a call graph edge here.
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

/// Intuition: a font is numbered by what it is (its file and size), not by when the run first
/// loads it. A build's second run that loads a font earlier (here behind a label only the
/// `.aux` of the first run defines) numbers every font as the first run did, so the bindings
/// that hold font numbers (`\the\font`, `\textfont`, each font's `\u{4}font<n>.*` slots) agree
/// and a rerun can reuse what the run before did from a checkpoint on.
/// Bug pinned: fonts were numbered by first load. On a thesis about 490 fonts were numbered
/// apart between build runs 2 and 3, and no segment of run 3 could reuse run 2's.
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

/// Intuition: a rerun meets the run before at a checkpoint where both read the same files at
/// the same places. A file is the same file by its path, whatever number either run gave it.
/// Here the third run reads `early.tex` before the chapter (behind a label only the second
/// run's `.aux` defines), the second run only inside it, so the chapter is numbered apart.
/// Runs 2 and 3: run 1 reads no `.aux`, and a state lacking a file the rerun read is never met.
/// Bug pinned: the probe compared the open files by number. A thesis' second and third build
/// runs never met in any chapter, so nothing of the third could be measured as reusable.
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

/// Intuition: a build's rerun meets the calls its first run met. A call the first run kept the
/// effect of (met twice) is replayed in the rerun at its first meeting: the rerun runs fewer
/// steps by such calls, takes the same TeX steps, and says what it says without the carry.
/// Behaviour pinned: each rerun started with no kept effects (they are made after the preamble),
/// so every pure call of a thesis ran again in every build run.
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

/// Intuition: a file is its path, not the number a run gave it. A rerun reads the `.aux` the
/// first run did not have before the file that defines `\keep`, so that file has another
/// number in it. The call's code and its kept effect (which defines `\last` with a text of
/// that file) are keyed and placed by the path: the rerun still replays what the first run
/// kept, and says what it says without the carry.
/// Bug pinned: the key hashed file numbers and a carried effect naming a file of another
/// number was dropped ("files numbered apart", 8.7 % of a thesis's missed steps in run 2).
#[test]
fn a_rerun_replays_calls_of_a_file_it_numbers_otherwise() {
    if !installed() {
        return;
    }
    // `\input` of a name the project scan cannot read: the file is numbered as the run reads it.
    let text = "\\documentclass{article}\n\\newcount\\n\n\\begin{document}\n\\def\\which{keeping}\\input{\\which}\n\\section{One}\\label{one}\n\\keep{a}\\keep{b}\\keep{b}\nSee \\ref{one}.\n\\end{document}\n";
    // `\last`'s text holds tokens of the file: the effect names it.
    let files = [("keeping.tex", &KEEPING.replace("\\gdef\\last{#1}", "\\gdef\\last{#1 kept}")[..])];
    let (on, off) = (carried_build_with("files", text, &files, 1), carried_build_with("files", text, &files, 0));
    assert_eq!((on.len(), off.len()), (2, 2), "a label and its reference take two runs");
    let (first, rerun, rerun_off) = (&on[0], &on[1], &off[1]);
    let number = |a: &Analysis| a.files.iter().position(|f| f.path.ends_with("keeping.tex"));
    assert_ne!(number(first), number(rerun), "the rerun numbers the file otherwise");
    // The same document reading the file in its preamble, before the `.aux`: numbered alike.
    let early = text
        .replace("\\def\\which{keeping}\\input{\\which}\n", "")
        .replace("\\begin{document}", "\\input{keeping}\n\\begin{document}");
    let named = carried_build_with("named", &early, &files, 1);
    assert_eq!(number(&named[0]), number(&named[1]), "read before the .aux, the file keeps its number");
    let [_, replayed, saved] = rerun.call_memo_carried;
    assert!(replayed > 0, "no kept effect of the first run was replayed: {:?}", rerun.call_memo_carried);
    assert_eq!([replayed, saved], named[1].call_memo_carried[1..], "replays depend on file numbers");
    assert_eq!(text_of(rerun, "last"), "b kept");
    assert_eq!(fact_texts(rerun, "last"), fact_texts(rerun_off, "last"));
    assert_eq!(first_difference(&said_but_steps(rerun), &said_but_steps(rerun_off)), None);
}

/// Intuition: a kept effect replays only while every name its run read holds what it held. A
/// call that reads a label's name reads what the first run's `.aux` did not define and the
/// rerun's does: its effect of the first run does not stand in the rerun, which runs it.
/// Bug it guards: a carried effect replayed on what the run before read gives the first run's
/// result in the rerun (here `\got` without the `x` the label adds).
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

/// Intuition: a replayed call makes its definitions as its run made them, at their sites. The
/// branch a call takes on `300` defines `\gotbig` at a site no call of the rerun ran before the
/// replay: the definition's vertex is made at its site in the rerun's graph, and go-to-definition
/// and the definition facts are those of the rerun without the carry.
/// Bug it guards: a carried definition naming the first run's vertex by its number, which the
/// rerun gives another site (vertices are numbered as first met, and the `.aux` moves them).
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
        defs.iter().filter_map(|&d| a.graph.vertex(d)).map(|v| at(a, v.span)).collect()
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

/// Intuition: a definition site's fact holds the text the site was given last, which the lints
/// read (S053 compares bodies). A replayed call gives its sites the texts its run gave them,
/// so the fact does not depend on which calls replayed: in one run (`b` kept, then `a` runs,
/// then `b` replays) and in a build's rerun (the carried `b` replays after `a` ran).
/// Bug pinned: a replay skipped its definitions' facts, so `\last`'s fact kept `a`. On a
/// tikz-sankey diagram the carry changed three S053 findings this way.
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

/// Each token of the user's files the text of `name` holds, with its place.
fn text_places(analysis: &Analysis, name: &str) -> Vec<String> {
    let sym = analysis.interner.lookup(name);
    let defs = analysis.facts.defs.iter().filter(|d| Some(d.name) == sym);
    let text = defs.filter_map(|d| d.mac.as_ref()).flat_map(|m| m.replacement_text.iter());
    text.map(|t| format!("{}:{}:{}", analysis.files[usize::from(t.span.file)].path, t.span.line, t.span.col)).collect()
}

/// Intuition: a call that keeps its argument, or what a name it read holds, does the same work
/// wherever that text stands: only the places differ, and a replay writes the text where this
/// call has it. Here the text comes as an argument, through a macro the call reads, and through
/// both at once. Bug class pinned: an effect that wrote the user's text held at that one place
/// alone, so cleveref's lists, color's `\XC@edef` and hyperref's titles ran at every use. A
/// replay that kept the first call's places would send go-to-definition to the wrong line.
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

/// Intuition: a call that warns, writes to the `.aux` file or leaves a `\write` to the next page does
/// more than assign, yet the same call later in the text does the same once more, at its own place: its
/// replay makes each write again there. The file a later `\input` reads holds every line, in order, the
/// page's `\write`s wait for the shipout, and the warnings, keys and labels stand at their own calls.
/// Bug class pinned: a call that said or wrote something was never kept, so each `\cite`, `\ref` and
/// `\label` ran whole again; and a replay that said it at the first call's place, or lost a line.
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

/// Intuition: `\aftergroup` gives a token to the group the call stands in, which that group's end puts
/// back. A call that does so leaves more than assignments, but a group's list only grows, so its replay
/// gives its own group the same tokens, in order, where its own arguments have them.
/// Bug class pinned: every color change (`\color` restores with `\aftergroup`) ran again, as would a
/// label under cleveref; and a replay that dropped the tokens would lose the restore at the group's end.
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

/// Intuition: a color set in a box pushes it on the engine's color stack and pops it at the box's end.
/// Both stand in the box, so the list around it is as before, yet the rule that looks for unbalanced
/// pushes reads every one.
/// Bug class pinned: a run that set a color was never kept, its literal stands at the user's call; and a
/// replay that lost what its run did to the color stack.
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

/// Intuition: a call that defines a name built of its own argument declares that argument as a key, or
/// uses one declared before. Which call declares it is the first in the document's order, not in the
/// run's: one after an `\input` stands before those in the file it reads. So a replay must say at its own
/// call that it built the name. A call that gives its argument through another says it for that one.
/// Bug class pinned: what a run left for the rules after it, and no counter of a kept effect named,
/// was lost by a replay: the calls after the `\input` used no key.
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

/// Intuition: a call whose text ends early leaves a rest that its replay reads again: a hop to
/// a macro with parameters, or the close of a group opened before it. TeX's steps are the same
/// with and without kept effects. Bug pinned: the rest's first read was counted in the kept
/// steps and again when the replay read it, so `tex_steps` depended on which calls replayed.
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

/// Intuition: a call whose last word looks at what follows it (`\@ifnextchar`, the
/// `\ignorespaces` of a color change) does the same work whatever follows: only the look and
/// what hangs on it differ. The replay stands for the work and leaves the looking word to read.
/// Here it meets other text at each call, a space included. Bug class pinned: such a run read
/// past its text, so it was never kept and all of `\section`, `\item` or `\color` ran at every use.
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

/// Intuition: a call that computes for long and ends in letters (`\MakeUppercase`) does the same
/// work wherever it stands, but its letters are set in the font and list of their place. The
/// replay stands for the work and leaves the letters to read. Here the same call stands in two
/// fonts, in a paragraph and at its start, in a box whose width tells the font, and with letters
/// from its argument. Bug class pinned: the letters counted as something no replay does, so the
/// whole computation ran at every use. A replay that set the first call's letters again would
/// give `\wide` the first font's width and the text the first call's places.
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
        let (on, off) = memo_on_off(&spun(&defs, uses));
        // two calls' work at least: 300 rounds of `\\spin`, more than ten tokens each
        assert!(on.call_memo[2] > 2 * 300 * 10, "{defs}: the later calls replay: {:?}", on.call_memo);
        assert_ne!(text_of(&off, "wide"), text_of(&off, "huge@"), "{defs}: the fonts differ");
        assert_eq!(on.tex_steps(), off.tex_steps(), "{defs}: {:?}", on.call_memo);
        let text = |a: &Analysis| postcard::to_allocvec(&a.facts.text).expect("serializable");
        assert!(text(&on) == text(&off), "{defs}: the text set differs");
        same_as_off(&on, &off, &["wide", "huge@"]);
    }
}

/// Intuition: the first half of an environment opens a group and leaves it open for the second.
/// Its effect is what it assigned outside, the group, and what it assigned within: each group's
/// end must give back what stood before it, at whatever level the replay stands. Names are set
/// outside and inside, in two groups, globally inside, globally and then locally. Bug class
/// pinned: such a run was never kept, so `\begin` and box openers ran at every use. A replay that
/// put all assignments in one group would give `\mid` or `\after` the text of the inner group.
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

/// Intuition: outside every group a local assignment is a global one, so `\gdef` and then `\def`
/// of one name leave one value there. The same call within a group leaves two: the group's end
/// gives back the `\gdef`'s. Bug class pinned: the effect kept outside held the last value
/// alone, as a global one, and its replay in a group left that value after the group.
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

/// Intuition: two kept variants of a call that differ in one value it read and leave the same
/// writes are one kept effect for either value, and each value gave the call's definition
/// site another text (here a local `\edef` in a group, so no write shows it). The replay of
/// that merged effect would give the site one text for both. Bug class pinned: variants merged
/// without comparing the texts their runs gave definition sites, so the site's fact (S053
/// compares bodies) showed the text of the variant that was kept first, not the one that ran.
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

/// Intuition: LaTeX ends a paragraph with some 190 steps of hooks around one `\par`, and what the
/// `\par` does hangs on the paragraph, not on the hooks. A replay skips the hooks and ends the
/// paragraph it stands in, be it longer, shorter or on another page. Bug class pinned: an effect
/// was kept only where a run left the list and the text's marks alone, so every paragraph's end
/// ran in full; and one that replayed the run's marks instead would end the first paragraph again.
/// Another: the graph lacked the edges from a replayed `\par` to the calls its run made, so it told
/// whether a call had replayed.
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

/// Intuition: the commands a replay does again on the list come after the run's writes, so an effect
/// may hold them only where neither side sees the other. Each body here breaks one part of that:
/// a write the paragraph's end reads, one after it, a read of what it wrote or left on the list,
/// breaks it gives back as tokens, a group around it, text set after it. Bug class pinned: an
/// effect that answers for the paragraph of the call it was recorded at.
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

/// Intuition: a call that only computes never looks at the list being built, so its kept
/// effect stands whatever was set since. Words between two such calls are no reason to run
/// the second.
/// Bug pinned: a kept effect compared the list's size at its start, so the third `\upto`
/// after two words ran again, as every pure call between text did (129k refusals in one
/// sankey diagram).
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

/// Intuition: a call that asks for the list's space factor looked at the
/// list, so its kept effect stands only on the list it met. After a full stop and a space
/// the same call gives another answer and must run. So must one met while a word is being
/// set: its first command ends the word, which the kept effects of calls between words did not.
/// Bug it guards: a kept effect that drops the list from what it needs although its run read
/// it replays the first answer (`\two` equal to `\one`).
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

/// A list `\L` of items each followed by a comma, a membership test `\inl` as microtype's
/// `\MT@in@clist` (the list's text taken whole by one argument scan), `\reg` appending an item
/// not in the list by `\xdef\L{\L…}`, and `\work`: `\<reg>`, then eight calls of `\x`. One `\x`
/// is 41 steps, below `limits.call_memo_steps`, so only a whole `\work` is ever kept, and any
/// replay is one of `\work`.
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

/// Rounds of `\work` calls, the list set to each `starts` entry before its round: a call is
/// recorded where it is met again (`limits.call_memo_entries`), so the first round is met, the
/// second keeps its effects, the third may replay them.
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

/// Intuition: a call that tests whether its item is in a list and appends it when not depends
/// on the list only through that answer and the list's text, which the append copies through.
/// Another list with the same answer gives the same effect, with the list it finds spliced in.
/// Bug pinned: a kept effect guarded the list by its whole text, so every call after the list
/// grew ran again (microtype's font list in a thesis's rerun).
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

/// Intuition: the items of a list come in another order (a rerun loads fonts in another order),
/// and an item in the list must not be appended again. The replay splices in the list it finds
/// and holds only where the item is absent; a present item runs.
/// Bug pinned: as `asked_membership_replays_after_an_append`; and a splice must not take the
/// recorded list for the one it finds.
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

/// Intuition: a call that reads the list some other way (`\let`) depends on all of it: no
/// answer stands in for the text. Bug pinned: an ask must not hide a whole read of the same
/// list in the same call.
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

/// Intuition: a list of control sequences (microtype's font list holds font identifiers) is
/// copied through an `\xdef` as it is: each item is unexpandable. The ask holds for any such
/// list where the item is absent.
/// Bug pinned: only lists of characters were copied through, so a font list was read whole.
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

/// Intuition: what may change the effect of an append besides the answer: an item that is a
/// macro (an `\xdef` expands it, the list is not copied as it is), a plain write of the list
/// inside the call (no splice: the write is the text), an append inside a group (undone at its
/// end). Each must say and leave what a run without kept effects does.
/// Bug pinned: a splice applied where the text was not inert, or where the write was not the
/// append it recorded.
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
fn labeled_config() -> satex::project::config::Config {
    let mut cfg = crate::support::config();
    cfg.limits.call_memo_carry = CARRY.get();
    if let Some(dir) = CACHE.with_borrow(Clone::clone) {
        cfg.cache.dir = Some(dir);
    }
    cfg
}

/// Intuition: a rerun whose `.aux` grew rejoins the last run with that run's state renumbered by
/// vertex sites. The kept effects of calls are the rerun's own at the end, and the ones a run
/// carries from the run before name that run's vertices, which no map of this pair holds. They
/// are left out of the renumbered state, so carrying effects changes nothing of the rejoin.
/// Bug pinned: the whole state was renumbered, kept effects with it: copied for nothing (up to
/// `limits.call_memo_bytes` twice per attempt on a thesis), and a vertex they named that the map
/// lacked refused the rejoin ("state numbered apart"). Then the end's check that it names only its
/// own vertices read the rerun's carried effects, which name the run before's until replayed: no
/// rerun that carried effects ever rejoined.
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

/// Intuition: a run that interprets the kernel itself goes on into the document from the state a
/// run that loads the kernel's cache starts from. The kernel's graph is dropped there, so nothing
/// the kernel's run noted may name its vertices: what a site wrote in its last round, the lines
/// `\write` handed a file. A build whose first run interpreted the kernel then rejoins its
/// reruns exactly as one whose kernel was cached.
/// Bug pinned: the kernel's site writes and written lines stayed (3 and 7, naming vertices of an
/// 82k-vertex kernel graph in a 5k-vertex document): renumbering the first run's states lost
/// them, so its rerun never rejoined ("state numbered apart"), depending on which test or
/// process built the kernel cache first. Likewise the loop watch's marks, which counted the
/// kernel's steps: the document's checks then ran in other windows than a cached kernel's.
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

/// A thesis-like build: chapters `\include`d from `segments/<name>/`, an `.aux` each that grows
/// (label `two:<name>` once `one` stands), references across chapters. Gives per mode
/// (`rejoin` off, on) what the build said, its graph and facts, its final vertex count and the
/// steps the last rejoin skipped, with the build's runs and those seeded, and per rerun the
/// last run's states it kept to meet. `apart` bounds the graph a rejoin renumbers.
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

/// A thesis's rerun meets the run before by the numbers it seeded from it, and no run is seeded
/// that cannot meet its last. Pins two bugs a thesis hit: (1) the run after the first, which
/// found the `.aux` files the first looked for in vain, was seeded with all of the first run's
/// vertices though no state of that run can be met: they stood unmade in its tables and the next
/// run's (a third more vertices); every later run is seeded; (2) a rejoin was refused at every state ("expansions") where
/// this run had expanded a site more often than the last run had at that state, as a chapter's
/// `\ref` does when its `.aux` grew.
#[test]
fn a_thesis_rerun_rejoins_by_shared_numbers() {
    if !installed() {
        return;
    }
    let apart = crate::support::config().cache.rejoin_apart;
    let (said, graph, ..) = thesis(false, apart);
    let (joined_said, joined_graph, skipped, (runs, seeded), _) = thesis(true, apart);
    assert!(skipped > 0, "the last run did not rejoin the run before");
    assert_eq!(seeded, runs - 2, "seeded otherwise than every run after the second");
    assert_eq!(joined_said, said);
    assert_eq!(joined_graph, graph);
}

/// A rerun keeps the last run's states only where it can meet one: numbered as that run did
/// (seeded), or renumbering a graph small enough. Pins memory a thesis held for nothing: its
/// rerun after the first run, not seeded, with a graph too big to renumber, kept every state of
/// the run before all run long beside its own (a gigabyte more at once on a 100-page thesis).
#[test]
fn a_rerun_keeps_no_state_of_the_last_run_it_cannot_meet() {
    if !installed() {
        return;
    }
    let (.., kept) = thesis(true, 0);
    assert_eq!(kept.first(), Some(&0), "the unseeded rerun kept states it can only renumber");
    assert!(kept.get(1).is_some_and(|&k| k > 0), "the seeded rerun kept none to meet: {kept:?}");
}
/// Intuition: a call at a place of the document gets the edges of what its run expanded and
/// read, charged to that call. A replay of a kept effect stands for the run, so the graph is
/// the one of a run without kept effects, edges included. Bug pinned: a replay added no edges,
/// so the second and later calls lacked theirs and slicing from them missed what they used.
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

/// Intuition: the vertices of a run stand at its call, at its arguments' tokens or in the code
/// it ran, and only the last are the same at another call. A replay's edges hang on those a run
/// there would make. Bug class pinned: a replay's edge led to a vertex of the call the effect was
/// kept at: a definition made there, a use at an argument's token (of a replay inside the run as
/// well), the run's own call at such a token, a line the run wrote that names its place, the call around
/// the run's own (the one charged in one place, not in another), or a use of a name that has no definition now.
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

/// Intuition: an alignment's state is kept under a name per level and column, found by those
/// numbers, and a replayed alignment must leave the state a run leaves. Pins an alignment in a cell
/// of another, kept and replayed at a low threshold, that gives other widths than one that ran.
/// The later uses must save more than a document with one use does: its own hooks replay too.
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

/// Intuition: a macro called with another argument each time still runs the same calls around it,
/// and those replay. One stands before an open group, one after the argument went into a
/// definition, one in a conditional that changes its arm, one last in the text. Guards the class: a
/// replay that leaves another value, or counts other steps, than the run it stands for.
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

/// A word typed into a chapter that is `\include`d: the run resumes at a checkpoint before the
/// file opens, so it knows the edited file only once it opens it. The states it meets after the
/// file closed must still know which lines were edited, and the logs of names read may differ
/// in length (a shorter word reads less). Each edit gives the full run's result, and the
/// word-sized ones meet the last run again after the chapter.
/// Bugs pinned: `Prior::window` was taken from the files known at the resume point, so a
/// run resumed before the chapter never met the old run ("edit elsewhere"), and a state whose
/// log of reads was shorter than the last run's was refused ("read log") at every line.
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
        (2, "\\stepcounter{note}", "\\stepcounter{note}\\stepcounter{note}", false),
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

/// Intuition: looking for a way into the last run (placing states around the edit, numbering a
/// rerun as the last run, comparing states) costs by the size of a state, so it is done only where
/// the rest of the last run is longer (`cache.rejoin_steps`). What the runs say never depends on it.
/// Bug pinned: an edited title in a three-section article ran two builds' steps as a fresh run does
/// and paid all of that on top: 1.4 times a run with nothing stored. And the other way: a server
/// left the states around an edit unplaced, so the next key there resumed at the document's start.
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

/// A word typed into a chapter that changes its length moves the count of justified
/// characters (`Analysis::justified_text`, which the microtype lint reads): the run that
/// met the last one after the chapter must say what a full run says, with checkpoints placed
/// around the edit (the default) or without.
/// Bug pinned: the rejoined run kept the last run's count (33727 for 33724 characters on a
/// four-chapter document) while its states said they were alike.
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
        assert_eq!(incremental.justified_text, full.justified_text, "meeting {meet_steps} steps past the edit");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Intuition: the edges of those calls hang on the call in the file, replayed or run. Guards the
/// class: a replay that leaves out an edge of its run, or charges it to another use.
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

/// Intuition: a call that sets a parameter reads the definition it replaces, whichever that is when
/// the call is made. Here a `\let` to itself gives the parameter another definition of the same
/// meaning and value, so the kept effect still holds. Bug pinned: the parameter got its value before
/// its old definition was read, so that read looked like one of the run's own and a replay kept to
/// the definition the run had met.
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

/// Intuition: a parameter handed to a call as an argument is used there, not called: a replay for
/// another token makes the use at that token. Bug pinned: it made a macro call there too, which the
/// run never does.
#[test]
fn a_replayed_use_of_a_parameter_is_no_call() {
    if !installed() {
        return;
    }
    let (used, anew) = (r"\h\vbadness", r"\let\vbadness\vbadness");
    let body = format!("\\begingroup{anew}{used}\\endgroup\n{used}\n{anew}{used}\n{used}");
    same_graph_as_off(r"\def\h#1{\upto{20}#1=1 \upto{25}}", &body);
}

/// Intuition: a name nothing defined, a primitive or one the format set, gets no vertex where it is
/// read. Once a definition gives it the meaning it had, a run makes the use and its edges, so what
/// an earlier run left is no effect of this call. Bug pinned: the kept effect compared meaning and
/// value alone, and its replay lacked the use.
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
