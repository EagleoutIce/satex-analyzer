//! What a call of a command reads has one source: a call on trial in a sandbox ([`satex::analysis::probe::takes`]).
//! A list, a hover and an insertion repeat it, and none of them reads a definition's text for it.

use crate::support;
use satex::analysis::machine::{Analysis, Machine};
use satex::analysis::probe::{self, State};
use satex::engine::tex::{ArgType, Sym};
use satex::queries::query;

fn document(preamble: &str) -> String {
    format!("\\documentclass{{article}}\n{preamble}\\begin{{document}}\nText\n\\end{{document}}\n")
}

fn run(text: &str) -> Analysis {
    Machine::analyze(text, None, &support::config())
}

fn sym(run: &Analysis, name: &str) -> Sym {
    run.interner.lookup(name).unwrap_or_else(|| panic!("\\{name} is no name of the run"))
}

/// The letters a list writes for what the sandbox found, computed apart from [`query::arg_letters`].
fn letters(found: &probe::Probed) -> Option<String> {
    let whole = found.complete && !found.refused();
    let letter = |(i, item): (usize, &ArgType)| match item {
        ArgType::Mandatory => Some('m'),
        ArgType::Quantity(kind) if kind == "cs" && !found.bare.contains(&i) => Some('m'),
        ArgType::Optional(_) | ArgType::Delimited { open: '[', close: ']', required: false, .. } => Some('o'),
        ArgType::Star => Some('s'),
        _ => None,
    };
    whole.then(|| found.spec.items.iter().enumerate().map(letter).collect()).flatten()
}

/// A name nobody worked out yet is "not known yet", never "takes nothing": a list says nothing of it until the
/// sandbox ran, whatever its parameter text shows. Bug pinned: `\\tikzset` (`\\def\\tikzset{\\pgfqkeys{/tikz}}`) was
/// written bare, as its text has no parameter and ends in a group.
#[test]
fn a_name_is_not_known_until_the_sandbox_ran() {
    if !support::installed() {
        return;
    }
    let run = run(&document("\\def\\none{x}\n\\def\\two#1#2{}\n\\newcommand\\opt[1][x]{}\n"));
    for (name, want) in [("none", ""), ("two", "mm"), ("opt", "o"), ("section", "som")] {
        let sym = sym(&run, name);
        assert_eq!(probe::taken(&run, sym).map(|_| ()), None, "\\{name} is not worked out");
        assert_eq!(query::call_items(&run, sym, false), None, "\\{name}: not known yet");
        assert_eq!(query::arg_letters(&run, sym), None, "\\{name}: a list says nothing");
        assert!(query::call_items(&run, sym, true).is_some(), "asking for \\{name} works it out");
        assert_eq!(query::arg_letters(&run, sym).as_deref(), Some(want), "\\{name}: and the list has it");
    }
}

/// What a body reads past its own text only a call shows: the command called last lacks arguments, looks ahead, or
/// is carried over a `\\fi`. Bugs pinned, each once a guess from the body's text: `\\tikzset` and `\\lacks` read
/// nothing, `\\held` (its `\\expandafter`s counted as arguments of the macro between them), `\\sqrt` (its radical's
/// math field left to the main loop), `\\caption` (no environment tried that lets one call it, in a document without a
/// float), `\\back` (a parameter's text met again after a
/// lookahead counted as not read).
#[test]
fn a_call_on_trial_says_what_is_read() {
    if !support::installed() {
        return;
    }
    let run = run(&document(
        "\\usepackage{tikz}\n\\usepackage{graphicx}\n\\makeatletter\n\\def\\two#1#2{}\n\\def\\lacks{\\two{a}}\n\\def\\has{\\two{a}{b}}\n\
        \\def\\stars{\\@ifstar{a}{b}}\n\\def\\looks{\\@ifnextchar[{a}{b}}\n\\def\\heads{\\section{X}}\n\
        \\def\\bolds{\\textbf{a}}\n\
        \\def\\picks{\\ifx\\a\\b\\expandafter\\@firstoftwo\\else\\expandafter\\@secondoftwo\\fi{a}{b}}\n\
        \\NewDocumentCommand\\grabs{+m m}{}\n\\newcommand{\\opts}[2][]{}\n\\newcommand\\opt[1][x]{}\n\
        \\def\\three#1#2#3{}\n\\def\\held{\\expandafter\\three\\expandafter{\\empty}}\n\\def\\short{\\held{x}}\n\
        \\def\\full{\\held{x}{y}}\n\\def\\back#1#2{\\futurelet\\next\\relax#1}\n\\makeatother\n",
    ));
    let want = [
        ("lacks", "m"),
        ("has", ""),
        ("stars", "s"),
        ("looks", ""),
        ("heads", ""),
        ("bolds", ""),
        ("picks", ""),
        ("grabs", "mm"),
        ("opts", "om"),
        ("opt", "o"),
        ("held", "mm"),
        ("short", "m"),
        ("full", ""),
        ("back", "mm"),
        ("tikzset", "m"),
        ("subsection", "som"),
        ("footnote", "om"),
        ("includegraphics", "soom"),
        ("sqrt", "om"),
        ("caption", "om"),
    ];
    let mut wrong = Vec::new();
    for (name, want) in want {
        let sym = sym(&run, name);
        query::call_items(&run, sym, true);
        let got = query::arg_letters(&run, sym);
        if got.as_deref() != Some(want) {
            wrong.push(format!("\\{name}: {got:?}, want {want:?} ({:?})", probe::probe(&run, sym, State::End)));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A conditional takes its test (tex.web §§ 501-509): tokens, numbers and a relation, never the text of its arms,
/// which it skips or leaves to the main loop. Bug pinned: the sandbox said nothing of a conditional.
#[test]
fn a_conditional_takes_its_test() {
    if !support::installed() {
        return;
    }
    let run = run(&document("\\newif\\ifmine\n"));
    let want = [
        ("ifx", "⟨token⟩⟨token⟩"),
        ("ifnum", "⟨number⟩⟨relation⟩⟨number⟩"),
        ("ifdim", "⟨dimen⟩⟨relation⟩⟨dimen⟩"),
        ("ifodd", "⟨number⟩"),
        ("ifcase", "⟨number⟩"),
        ("iftrue", ""),
        ("ifmine", ""),
    ];
    for (name, want) in want {
        let found = probe::takes(&run, sym(&run, name)).unwrap_or_else(|| panic!("\\{name}: no answer"));
        assert_eq!((found.spec.raw.as_str(), found.complete), (want, true), "\\{name}: {found:?}");
    }
}

/// An error raised before the call read anything makes what it reads next the recovery's (`\\@gobble` after
/// `\\caption outside float`): no answer, unless a state or an environment lets one call it. And a call its budget
/// cut still read what its own parameter text took (tex.web § 391): a lower bound, said as one. Bugs pinned: the
/// recovery's group counted as the command's argument, and a cut call answered by its parameter text alone.
#[test]
fn an_error_first_or_a_cut_call_is_no_whole_answer() {
    if !support::installed() {
        return;
    }
    let run = run(&document(
        "\\makeatletter\n\\def\\gobbles{\\@latex@error{never}\\@ehc\\@gobble}\n\\makeatother\n\
        \\def\\spins#1{\\spins{#1}}\n",
    ));
    let gobbles = sym(&run, "gobbles");
    assert!(probe::probe(&run, gobbles, State::End).is_some_and(|p| p.refused()), "the error came first");
    assert_eq!(query::call_items(&run, gobbles, true), None, "no state lets one call it");
    let spins = probe::takes(&run, sym(&run, "spins")).expect("what it read by then");
    assert_eq!(spins.spec.items, [ArgType::Mandatory], "{spins:?}");
}

/// How long [`tex_reads_what_the_sandbox_says`] starts new trials for.
const TRIAL_SECONDS: u64 = 60;
/// The longest one pdflatex run may take, in seconds: a command that loops is not checked.
const TRIAL_LIMIT: &str = "20";
/// pdflatex runs at once.
const TRIAL_JOBS: usize = 4;
/// The order the commands are tried in: the same on every run.
const SEED: u64 = 0x5a7e_2026;

/// The document that calls `\name` as the sandbox says it is called (`letters`), each mandatory argument a group
/// with a numbered `\satexarg`, and `\satexmark` right behind. TeX logs every macro's arguments and every command.
fn trial(name: &str, letters: &str) -> String {
    let groups: String = (1..=letters.matches('m').count()).map(|n| format!("{{\\satexarg{{{n}}}}}")).collect();
    format!(
        "\\documentclass{{article}}\n\\makeatletter\n\\def\\satexmark{{\\relax}}\n\\def\\satexarg#1{{}}\n\
        \\begin{{document}}\n\\setbox\\z@\\vbox{{\\tracingonline\\z@ \\tracingmacros\\@ne \\tracingcommands\\@ne \
        \\immediate\\write\\m@ne{{SATEX-CALL}}\\{name}{groups}\\satexmark\\immediate\\write\\m@ne{{SATEX-DONE}}}}\n\
        \\end{{document}}\n"
    )
}

/// What TeX's log of a [`trial`] says against the sandbox: the marker bound as some macro's argument (the call
/// reads more than said), or a numbered group no macro took that the main loop opened itself (it reads fewer).
/// `None` where TeX raised an error or never met the marker (the command swallowed the rest): nothing checked.
fn verdict(log: &str, mandatory: usize) -> Option<Vec<String>> {
    let call = log.split_once("SATEX-CALL")?.1;
    let lines: Vec<&str> = call.lines().filter(|l| !l.trim().is_empty()).collect();
    let bound = |text: &str| lines.iter().any(|l| l.starts_with('#') && l.contains("<-") && l.contains(text));
    if !lines.iter().any(|l| l.starts_with("\\satexmark ->")) && !bound("\\satexmark") {
        return None;
    }
    // an error makes what follows the recovery's reading (a preamble command in the document)
    if call.split("SATEX-DONE").next().is_some_and(|c| c.lines().any(|l| l.starts_with('!'))) {
        return None;
    }
    let mut wrong = Vec::new();
    if bound("\\satexmark") {
        wrong.push("reads more: the marker is an argument".to_string());
    }
    for n in 1..=mandatory {
        // the main loop's own `{`, then the argument's marker at once: nobody read the group
        let left = lines.windows(3).any(|w| {
            w[0].starts_with("{begin-group character")
                && w[1].starts_with("\\satexarg #1->")
                && w[2] == format!("#1<-{n}")
        });
        if left && !bound(&format!("\\satexarg {{{n}}}")) {
            wrong.push(format!("reads fewer: argument {n} is left to the main loop"));
        }
    }
    Some(wrong)
}

/// TeX itself against the sandbox: commands of the kernel and article whose call the sandbox saw whole, in an order
/// a fixed seed gives, as many as [`TRIAL_SECONDS`] start. Each is called in pdflatex as the sandbox says, with a
/// marker behind its arguments, and the marker must be what TeX reads next ([`verdict`]). Bug pinned: an answer
/// could only be held against another routine of SaTeX, never against TeX.
#[test]
fn tex_reads_what_the_sandbox_says() {
    let tools = ["kpsewhich", "pdflatex", "timeout"].map(|tool| satex::project::paths::which(tool).is_ok());
    if tools.contains(&false) {
        return;
    }
    let run = run(&document(""));
    let mut names: Vec<(String, Sym)> = (0..run.interner.len() as u32)
        .map(Sym)
        .filter(|s| run.env.meaning(*s).as_macro().is_some())
        .map(|s| (run.interner.name(s).to_string(), s))
        .filter(|(n, _)| n.len() > 1 && n.chars().all(|c| c.is_ascii_alphabetic() || c == '@'))
        .collect();
    names.sort();
    // a fixed order no name's place in the kernel decides
    let mut state = SEED;
    let mut next = || {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (state >> 33) as usize
    };
    for i in (1..names.len()).rev() {
        names.swap(i, next() % (i + 1));
    }
    let started = std::time::Instant::now();
    let root = support::scratch_dir(support::tmp_root().join(format!("sandbox-tex-{}", std::process::id())));
    let (mut wrong, mut checked, mut open, mut tried) = (Vec::new(), 0, 0, 0);
    let mut names = names.into_iter();
    while started.elapsed().as_secs() < TRIAL_SECONDS {
        // the sandbox's answers here, TeX's runs beside each other
        let batch: Vec<(String, String)> = (names.by_ref())
            .filter_map(|(name, sym)| Some((name, probe::takes(&run, sym).as_ref().and_then(letters)?)))
            .take(TRIAL_JOBS)
            .collect();
        if batch.is_empty() {
            break;
        }
        let logs: Vec<String> = std::thread::scope(|scope| {
            let jobs: Vec<_> = (batch.iter().enumerate())
                .map(|(i, (name, letters))| {
                    let dir = support::scratch_dir(root.join(i.to_string()));
                    scope.spawn(move || {
                        std::fs::write(dir.join("t.tex"), trial(name, letters)).expect("the trial");
                        let _ = std::process::Command::new("timeout")
                            .args([TRIAL_LIMIT, "pdflatex", "-interaction=nonstopmode", "t.tex"])
                            .env("max_print_line", "100000")
                            .current_dir(&dir)
                            .output();
                        String::from_utf8_lossy(&std::fs::read(dir.join("t.log")).unwrap_or_default()).into_owned()
                    })
                })
                .collect();
            jobs.into_iter().map(|job| job.join().expect("a trial")).collect()
        });
        for ((name, letters), log) in batch.iter().zip(&logs) {
            tried += 1;
            match verdict(log, letters.matches('m').count()) {
                Some(found) => {
                    checked += 1;
                    wrong.extend(found.into_iter().map(|w| format!("\\{name} as {letters:?} {w}")));
                }
                None => open += 1,
            }
        }
    }
    let _ = std::fs::remove_dir_all(root);
    eprintln!("{tried} commands tried in pdflatex, {checked} checked, {open} whose marker TeX never met");
    assert!(checked > 0, "no trial reached its marker");
    assert!(wrong.is_empty(), "{} of {checked} differ from TeX:\n{}", wrong.len(), wrong.join("\n"));
}
