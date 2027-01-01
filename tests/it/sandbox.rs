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

/// tex.web § 476: `#{` reads up to a brace that it leaves there.
#[test]
fn what_stands_before_a_text_up_to_a_brace_is_no_option() {
    if !support::installed() {
        return;
    }
    let run = run(&document(
        "\\def\\body#1#2{}\n\\def\\until#1#{\\body{#1}}\n\\def\\one#1#2#{\\body{#2}}\n\\def\\two#1#2#3#{\\body{#3}}\n\
        \\makeatletter\n\\def\\option{\\@ifnextchar[\\given{\\given[]}}\n\\def\\given[#1]#2#{\\body{#2}}\n\\makeatother\n",
    ));
    for (name, want) in [("until", "lm"), ("one", "mlm"), ("two", "mmlm"), ("option", "olm")] {
        let found = probe::takes(&run, sym(&run, name)).unwrap_or_else(|| panic!("\\{name}: no answer"));
        assert_eq!(probe::raw_of(&found.spec.items), want, "\\{name}: {found:?}");
    }
}

/// tex.web §§ 501-509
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

const GATE_TRIALS: usize = 160;
const TRIAL_LIMIT: &str = "20";
const TRIAL_JOBS: usize = 4;
const SEED: u64 = 0x5a7e_2026;

/// The marker in the `n`-th argument. One token: a macro may hand its argument on without braces, as
/// `\declare@commandcopy@do` does with the command it is for.
fn marker(n: usize) -> String {
    format!("\\satexarg{}", "i".repeat(n))
}

fn trial(name: &str, letters: &str) -> String {
    let markers: Vec<String> = (1..=letters.matches('m').count()).map(marker).collect();
    let groups: String = markers.iter().map(|m| format!("{{{m}}}")).collect();
    let defined: String = markers.iter().map(|m| format!("\\def{m}{{}}")).collect();
    format!(
        "\\documentclass{{article}}\n\\makeatletter\n\\def\\satexmark{{\\relax}}\n{defined}\n\
        \\begin{{document}}\n\\setbox\\z@\\vbox{{\\tracingonline\\z@ \\tracingmacros\\@ne \\tracingcommands\\@ne \
        \\immediate\\write\\m@ne{{SATEX-CALL}}\\{name}{groups}\\satexmark\\immediate\\write\\m@ne{{SATEX-DONE}}}}\n\
        \\end{{document}}\n"
    )
}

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
        let marker = format!("{} ", marker(n));
        let left = lines
            .windows(2)
            .any(|w| w[0].starts_with("{begin-group character") && w[1].starts_with(&format!("{marker}->")));
        if left && !bound(&marker) {
            wrong.push(format!("reads fewer: argument {n} is left to the main loop"));
        }
    }
    Some(wrong)
}

#[test]
fn tex_reads_what_the_sandbox_says() {
    tex_reads(GATE_TRIALS);
}

/// Slow (tests/slow.txt): every command there is.
#[test]
fn tex_reads_every_command_as_the_sandbox_says() {
    tex_reads(usize::MAX);
}

fn tex_reads(most: usize) {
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
    let mut state = SEED;
    let mut next = || {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (state >> 33) as usize
    };
    for i in (1..names.len()).rev() {
        names.swap(i, next() % (i + 1));
    }
    let root = support::scratch_dir(support::tmp_root().join(format!("sandbox-tex-{most}-{}", std::process::id())));
    let (mut wrong, mut checked, mut open, mut tried) = (Vec::new(), 0, 0, 0);
    let mut names = names.into_iter();
    while tried < most {
        let batch: Vec<(String, String)> = (names.by_ref())
            .filter_map(|(name, sym)| Some((name, probe::takes(&run, sym).as_ref().and_then(letters)?)))
            .take(TRIAL_JOBS.min(most - tried))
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

fn items_taken(analysis: &satex::analysis::machine::Analysis, name: &str, meant: bool) -> usize {
    use satex::analysis::probe;
    let sym = analysis.interner.lookup(name).expect("a name");
    let found = if meant { probe::takes_meant(analysis, sym) } else { probe::takes(analysis, sym) };
    found.and_then(|p| p.whole()).expect("a whole answer").len()
}

/// The environment reads its argument before the command in it does.
#[test]
fn a_trial_gives_an_environment_its_own_arguments() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\def\\one#1{}\\def\\two#1#2{}\\def\\relaxed{\\relax}\n\
        \\newenvironment{sized}[1]{\\def\\size{#1}}{}\n\
        \\def\\sizing{\\ifx\\size\\undefined\\errmessage{no size}\\else\\ifx\\size\\relaxed\\let\\next\\two\\else\\let\\next\\one\\fi\\expandafter\\next\\fi}\n\
        \\begin{document}\n\\begin{sized}{3}\\sizing{a}\\end{sized}\n\\end{document}\n";
    let analysis = satex::analysis::machine::Machine::analyze(text, None, &crate::support::config());
    assert_eq!(items_taken(&analysis, "sizing", false), 1);
}

#[test]
fn what_a_command_takes_does_not_depend_on_what_was_asked_before() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\newcommand\\odd[1]{#1}\\def\\two#1#2{}\n\
        \\newenvironment{place}{\\def\\inplace{}}{}\n\\begin{document}\n\
        \\gdef\\odd{\\ifx\\inplace\\undefined\\errmessage{only in place}\\else\\expandafter\\two\\fi}\n\
        \\begin{place}\\odd{a}{b}\\end{place}\n\\end{document}\n";
    let asked = |order: [bool; 3]| {
        let analysis = satex::analysis::machine::Machine::analyze(text, None, &crate::support::config());
        let said = order.map(|meant| items_taken(&analysis, "odd", meant));
        let sym = analysis.interner.lookup("odd").unwrap();
        let taken = satex::analysis::probe::taken(&analysis, sym).flatten().and_then(|p| p.whole());
        (said, taken.map(|items| items.len()))
    };
    assert_eq!(asked([false, true, false]), ([1, 2, 1], Some(1)));
    assert_eq!(asked([true, false, true]), ([2, 1, 2], Some(1)));
}

#[test]
fn arguments_read_behind_the_declared_ones_are_counted() {
    let run = run(&document(
        "\\NewExpandableDocumentCommand\\pair{O{page}mm}{\\three{#1#2}{#3}}\\newcommand\\three[3]{#1#2#3}\\pair{a}{b}{c}",
    ));
    for (name, raw) in [("pair", "O{page}mmm"), ("IfMarksEqualT", "O{page}mmmm"), ("IfMarksEqualTF", "O{page}mmmmm")] {
        let sym = run.interner.lookup(name).unwrap();
        assert_eq!(probe::takes(&run, sym).unwrap().spec.raw, raw, "{name}");
    }
}
