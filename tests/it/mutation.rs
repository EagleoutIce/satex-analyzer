//! Mutation testing: find blind spots in the analysis.

use crate::support::bare as config;
use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Config, Load, Texmf};

const CORPUS: [&str; 5] = [
    r"\NeedsTeXFormat{LaTeX2e}
\ProvidesPackage{sample}[2026/01/01 v1.0 sample]
\makeatletter
\newif\ifsample@draft
\DeclareOption{draft}{\sample@drafttrue}
\DeclareOption*{\PackageWarning{sample}{unknown \CurrentOption}}
\ProcessOptions\relax
\newcounter{item}\newlength{\indent@}\setlength{\indent@}{1.5em}
\newcommand{\parcel}[2][plain]{\fbox{#1:#2}}
\newenvironment{frame}[1]{\begin{center}#1}{\end{center}}
\ifsample@draft\def\mode{draft}\else\def\mode{final}\fi",
    r"\documentclass{article}
\begin{document}
\section{One}\label{a}
See \ref{a} and \ref{b}.
\begin{itemize}\item x\end{itemize}
\end{document}",
    r"\def\a#1,#2.{(#1|#2)}\a x,y.
\def\rec#1{#1\rec{#1}}\rec{z}
\let\alias\rec
\expandafter\def\csname dynamic\endcsname{d}",
    r"\ExplSyntaxOn
\tl_new:N \l_sample_tl
\bool_new:N \l_sample_bool
\bool_set_true:N \l_sample_bool
\cs_new_protected:Npn \sample_do:nn #1#2 { #1 #2 }
\cs_generate_variant:Nn \sample_do:nn { Vn , cn }
\ExplSyntaxOff",
    r"\makeatletter
\@ifundefined{foo}{\def\foo{1}}{\def\foo{2}}
\ifnum\value{page}>1\def\late{y}\else\def\late{n}\fi
\catcode`\!=11 \def\bang!{x}
\makeatother",
];

/// The corpus is LaTeX, so it runs on the (cached) kernel: `\\newif`,
/// `\\makeatletter` and expl3 are the kernel's own code.
fn analyze(source: &str) -> Analysis {
    let cfg = Config {
        load: Load { format: true, ..Default::default() },
        texmf: Texmf { kpsewhich: true, ..Default::default() },
        ..config()
    };
    Machine::analyze(source, None, &cfg)
}

/// One mutant in this many runs in a normal test run, all with `SATEX_MUTANTS=all`, else `SHARE/SEED`.
const CI_SHARE: (u64, u64) = (16, 0);

fn corpus() -> satex::oracle::mutate::Corpus {
    satex::oracle::mutate::Corpus::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")))
        .expect("the operators and the ledger")
}

/// Intuition: a clean document with one known mistake (an operator of `tests/mutants/operators.yaml`) must report that
/// mistake there and nothing else, have an error where TeX has one and none where it has none; and what TeX does not read
/// (a comment, a second space, a name) must change nothing. TeX's word was recorded once (`tests/mutants/truth`).
/// Pinned: every blind spot, false alarm and misplaced finding such an edit shows, at any place of the documents.
fn mutants(k: usize) {
    use satex::oracle::{mutant::pick, mutate, truth};
    if !crate::support::installed() {
        return;
    }
    let corpus = corpus();
    let (share, seed) = std::env::var("SATEX_MUTANTS").map_or(CI_SHARE, |s| truth::parse_share(&s));
    let (mut wrong, mut run, start) = (Vec::new(), 0, std::time::Instant::now());
    // documents without truth are not clean, and `record` names them
    let docs = corpus.docs.iter().filter(|d| corpus.truth.contains_key(&d.id));
    for doc in crate::part(crate::support::some(docs, "recorded truth (`satex-oracle --mutants record`)"), k) {
        let dir =
            crate::support::scratch_dir(crate::support::tmp_root().join("mutants").join(doc.id.replace('/', "-")));
        let mut runner = mutate::Fresh::new(doc, &dir, crate::support::config()).expect("the document is written");
        let analysis = runner.analysis.clone();
        let base = mutate::Base::new(doc, &analysis);
        let swept = mutate::sweep(doc, &base, &corpus, &|m| pick(seed, share, &doc.id, m), &mut runner);
        run += swept.mutants;
        wrong.extend(swept.failures.iter().map(|f| format!("{:?} {}\n  {}", f.kind, f.what, f.command())));
    }
    println!("{run} mutants, {:.1} a second", run as f64 / start.elapsed().as_secs_f64());
    assert!(wrong.is_empty(), "{} of {run} mutants:\n{}", wrong.len(), wrong.join("\n"));
}
parts!(mutants_say_what_their_operator_says => mutants);

/// Intuition: rules read files as well as the run, so a mutant's lint has to see the mutant's files. Pins the main
/// file's lint reading the document as it was, which hid a `%` typed in (`unescaped-percent`).
#[test]
fn a_mutant_is_linted_with_its_own_text() {
    use satex::oracle::mutant::{Doc, Edit, Runner};
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\begin{document}\nUp 5 percent.\n\\end{document}\n";
    let doc = Doc {
        id: "own/text".into(),
        main: "doc.tex".into(),
        files: [("doc.tex".to_string(), text.to_string())].into_iter().collect(),
        engine: "pdflatex".into(),
        runs: 1,
    };
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("mutants-own-text"));
    let mut run = satex::oracle::mutate::Fresh::new(&doc, &dir, crate::support::config()).expect("written");
    let at = text.find(" percent").unwrap();
    let step = run.edit(&[Edit { file: "doc.tex".into(), at, old: String::new(), new: "%".into() }]);
    assert!(step.found.iter().any(|f| f.code == "unescaped-percent"), "{:?}", step.found);
}

/// Intuition: an operator that finds no place in any document tests nothing.
/// Guards the list against words that match no fact any more.
#[test]
fn every_operator_has_places_with_truth() {
    let corpus = corpus();
    let has = |id: &str| corpus.truth.values().any(|t| t.rows.iter().any(|r| r.op == id && !r.refuted));
    let ops = crate::support::some(&corpus.ops, "operator");
    let idle: Vec<&str> = ops.iter().map(|o| o.id.as_str()).filter(|id| !has(id)).collect();
    assert!(idle.is_empty(), "no place with truth: {idle:?}");
}

/// Intuition: a fault of soundness is parked only beside a red test that keeps saying so.
#[test]
fn every_ledger_entry_of_soundness_names_its_test() {
    let tests: String = walkdir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/it"));
    let named = |t: &str| tests.contains(&format!("fn {}(", t.rsplit("::").next().unwrap_or(t)));
    let lost: Vec<String> = (corpus().known.iter().filter(|k| k.kind == "soundness" && !named(&k.test)))
        .map(|k| format!("{} {}: {}", k.op, k.place, k.test))
        .collect();
    assert!(lost.is_empty(), "no such test: {lost:?}");
}

/// The text of every `.rs` file in `dir`.
fn walkdir(dir: std::path::PathBuf) -> String {
    let files = std::fs::read_dir(dir).expect("the tests").flatten().map(|f| f.path());
    files.filter(|p| p.extension().is_some_and(|e| e == "rs")).filter_map(|p| std::fs::read_to_string(p).ok()).collect()
}

/// Intuition: a document whose comments mark its faults (`tests/truth/AREA/NAME.tex`) is a mutant made by hand: each
/// marked fault is found at its line, and no error or warning stands where no mark does.
/// Pinned: faults of all areas SaTeX missed or saw where there are none.
fn marked(k: usize) {
    use satex::oracle::{mutate, truth};
    if !crate::support::installed() {
        return;
    }
    let docs = truth::marked(std::path::Path::new(env!("CARGO_MANIFEST_DIR")));
    let docs = crate::support::some(docs, "marked document");
    let rows: Vec<_> = crate::part(docs, k).collect();
    crate::support::table(
        &rows,
        |d| &d.id,
        |doc| {
            let dir =
                crate::support::scratch_dir(crate::support::tmp_root().join("marked").join(doc.id.replace('/', "-")));
            let run = mutate::Fresh::new(doc, &dir, crate::support::config()).ok()?;
            let wrong = truth::against_marks(
                &doc.files[&doc.main],
                &doc.main,
                &satex::oracle::mutant::Runner::base(&run).found,
            );
            (!wrong.is_empty()).then(|| wrong.join("\n  "))
        },
    );
}
parts!(marked_documents_agree => marked);

/// xorshift64* PRNG (seed can be replayed).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

const NOISE: [char; 12] = ['\\', '{', '}', '#', '$', '&', '%', '^', '_', '~', '[', ']'];

fn mutate(source: &str, rng: &mut Rng) -> String {
    let mut chars: Vec<char> = source.chars().collect();
    if chars.is_empty() {
        return source.to_string();
    }
    let at = rng.below(chars.len());
    match rng.below(7) {
        0 => {
            chars.remove(at);
        }
        1 => chars.insert(at, *rng.pick(&NOISE)),
        2 => {
            let other = rng.below(chars.len());
            chars.swap(at, other);
        }
        3 => chars.truncate(at),
        4 => {
            let c = chars[at];
            chars.insert(at, c);
        }
        5 => {
            let text: String = chars.iter().collect();
            let mut lines: Vec<&str> = text.lines().collect();
            if !lines.is_empty() {
                let line = rng.below(lines.len());
                lines.remove(line);
            }
            return lines.join("\n");
        }
        _ => {
            let text: String = chars.iter().collect();
            let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
            if !lines.is_empty() {
                let line = rng.below(lines.len());
                lines.insert(line, lines[line].clone());
            }
            return lines.join("\n");
        }
    }
    chars.into_iter().collect()
}

/// How many random edits of [`CORPUS`] must end within their budgets.
const RANDOM_MUTANTS: usize = 4000;

/// Part `k` of the random mutants: none runs past a budget or a ceiling.
fn runs_end(k: usize) {
    let cfg = config();
    let mut rng = Rng(0x5A7E_C0DE_1234_5678);
    // every part draws the whole sequence, so a seed names the same mutant in each
    let sources = (0..RANDOM_MUTANTS).map(|seed| (seed, mutate(CORPUS[seed % CORPUS.len()], &mut rng)));
    for (seed, source) in crate::part(sources, k) {
        let analysis = Machine::analyze(&source, None, &cfg);
        assert!(
            analysis.steps <= cfg.limits.steps,
            "seed {seed} ran past its budget: {}",
            analysis.stats(std::time::Duration::ZERO)
        );
        assert!(analysis.graph.len() <= cfg.limits.vertices, "seed {seed} grew the graph past its ceiling");
        let facts = &analysis.facts;
        assert!(
            facts.defs.len() + facts.expansions.len() + facts.occurrences.len() <= cfg.limits.facts,
            "seed {seed} grew the fact tables past their ceiling"
        );
    }
}
parts!(mutants_never_run_away => runs_end);

fn fingerprint(analysis: &Analysis) -> Vec<String> {
    let mut out: Vec<String> = analysis
        .facts
        .defs
        .iter()
        .map(|d| {
            format!(
                "def {} {} {} {} {}",
                analysis.interner.cs(d.name),
                d.tag,
                d.arity(),
                d.mac.as_ref().map_or(String::new(), |m| {
                    let spec = m.arg_spec.as_ref().map_or("", |s| s.raw.as_str());
                    format!("{}{spec}", m.parameter_text.render(&analysis.interner))
                }),
                d.certain
            ) + " = "
                + &d.mac
                    .as_ref()
                    .map_or(String::new(), |m| satex::engine::tex::detokenize(&m.replacement_text, &analysis.interner))
        })
        .collect();
    out.extend(analysis.facts.occurrences.iter().map(|o| format!("occ {} {}", o.kind.as_str(), o.key)));
    out.extend(analysis.facts.loads.iter().map(|l| format!("load {} {}", l.kind.as_str(), l.name)));
    out.sort();
    out
}

const SEMANTIC_MUTANTS: [(&str, &str, &str); 12] = [
    // `\box` is a primitive, so `\newcommand` there always fails with "already defined" in both runs.
    // A free name is used instead.
    ("rename a definition", r"\newcommand{\parcel}", r"\newcommand{\crate}"),
    ("change an arity", r"\newcommand{\parcel}[2]", r"\newcommand{\parcel}[3]"),
    ("change an optional default", r"[plain]", r"[fancy]"),
    ("drop a definition", r"\newcounter{item}", r""),
    ("flip a switch", r"\sample@drafttrue", r"\sample@draftfalse"),
    ("invert a conditional", r"\ifsample@draft", r"\ifsample@wide"),
    ("remove an option", r"\DeclareOption{draft}", r"\DeclareOption{final}"),
    ("break a label", r"\label{a}", r"\label{c}"),
    ("drop a reference", r"\ref{a}", r"\ref{z}"),
    ("change a delimiter", r"\def\a#1,#2.", r"\def\a#1;#2."),
    ("rename an expl3 function", r"\sample_do:nn", r"\sample_run:nn"),
    ("change an environment name", r"\newenvironment{frame}", r"\newenvironment{slide}"),
];

#[test]
fn semantic_mutants_are_detected() {
    let mut applied = 0;
    for (what, from, to) in SEMANTIC_MUTANTS {
        for original in CORPUS {
            if !original.contains(from) {
                continue;
            }
            applied += 1;
            let mutant = original.replacen(from, to, 1);
            let before = fingerprint(&analyze(original));
            let after = fingerprint(&analyze(&mutant));
            assert_ne!(before, after, "mutant survived: {what}");
        }
    }
    assert_eq!(applied, SEMANTIC_MUTANTS.len(), "every mutant should apply to exactly one corpus entry");
}

#[test]
fn analysis_is_deterministic() {
    for source in CORPUS {
        assert_eq!(fingerprint(&analyze(source)), fingerprint(&analyze(source)));
    }
}

/// Part `k` of every seventh cut of each corpus source: no cut runs past its budget.
fn truncations_are_safe(k: usize) {
    for source in CORPUS {
        let chars: Vec<char> = source.chars().collect();
        for cut in crate::part((0..chars.len()).step_by(7), k) {
            let prefix: String = chars[..cut].iter().collect();
            let analysis = analyze(&prefix);
            assert!(analysis.steps <= config().limits.steps, "truncation at {cut} ran away");
        }
    }
}
parts!(truncation_at_every_position_is_safe => truncations_are_safe);
