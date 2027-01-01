//! A command runs what its answer reads: the same answer from fewer build runs and fewer steps.

use std::path::{Path, PathBuf};

use crate::support::{config, installed, scratch_dir, tmp_root};
use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Cache, Config};
use satex::queries::query::{Filter, Query, Record};

fn project(name: &str) -> PathBuf {
    scratch_dir(tmp_root().join(format!("satex-asks-{name}-{}", std::process::id())))
}

fn run(path: &Path, source: &str, cfg: &Config) -> Analysis {
    std::fs::write(path, source).expect("the document");
    Machine::analyze(source, Some(path), cfg)
}

const BARE: &str = "\\documentclass{article}\\newcommand\\my[1]{#1}\\begin{document}\\my{x}\\end{document}\n";
const LABEL: &str = "\\documentclass{article}\\newcommand\\my[1]{#1}\\begin{document}\\section{A}\\label{k}\n\\my{\\ref{k}}\\end{document}\n";

#[test]
fn an_index_after_its_entries_saves_a_run() {
    if !installed() {
        return;
    }
    let dir = project("index");
    let path = dir.join("a.tex");
    let source = "\\documentclass{article}\\usepackage{makeidx}\\makeindex\\begin{document}\
        A\\index{a}\\newpage B\\index{b!c}\\index{a}\\printindex\\end{document}\n";
    let early = run(&path, source, &config());
    let mut plain = config();
    plain.bib.early = false;
    let late = run(&path, source, &plain);
    assert_eq!((early.build_runs, late.build_runs), (2, 3));
    assert_eq!(early.written, late.written);
    let rows = |a: &Analysis| satex::queries::request::run(a, Query::Typeset);
    assert_eq!(rows(&early), rows(&late));
    let after = source.replace("\\end{document}", "C\\index{z}\\end{document}");
    let (after, late) = (run(&path, &after, &config()), run(&path, &after, &plain));
    let index = after.written.iter().find(|(n, _)| n == "a.ind").and_then(|(_, t)| t.clone());
    assert!(index.as_ref().is_some_and(|t| t.contains("\\item z")), "{index:?}");
    assert_eq!((rows(&after), &after.written), (rows(&late), &late.written));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_fix_round_starts_from_the_last_build_s_files() {
    if !installed() {
        return;
    }
    let dir = project("fix");
    let path = dir.join("a.tex");
    let body = "Some \\emph{words} of a paragraph that is set again and again.\n\n".repeat(80);
    let source = format!(
        "\\documentclass{{article}}\\begin{{document}}\\tableofcontents\\section{{A}}\\label{{k}}\n{body}\
         See \\ref{{k}} and say \"word\" here.\\end{{document}}\n"
    );
    let cfg = config();
    let analysis = run(&path, &source, &cfg);
    let runs = |f: &mut dyn FnMut()| satex::util::work::during("build run", f).1;
    let mut outcome = None;
    let select = |r: &Record| r["code"] == "missing-nonbreaking-space";
    let round = runs(&mut || outcome = Some(crate::support::fixpoint(&analysis, &cfg, &select, true)));
    let outcome = outcome.unwrap();
    assert!(outcome.applied > 0, "nothing applied");
    let (_, fixed) = outcome.changed.values().next().expect("the file changed");
    let mut whole = Vec::new();
    let anew = runs(&mut || whole = satex::linter::lint(&run(&path, fixed, &cfg)));
    assert!(
        anew > 1 && round == outcome.rounds as u64,
        "{round} runs in {} rounds, {anew} from nothing",
        outcome.rounds
    );
    whole.retain(select);
    assert_eq!(outcome.remaining, whole);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn trials_are_kept_and_change_no_other_answer() {
    if !installed() {
        return;
    }
    let _store = satex::util::lock(&crate::probe_reuse::STORE);
    let dir = project("trials");
    let cfg = Config { cache: Cache { dir: Some(dir.join("cache")), answers: true, ..Default::default() }, ..config() };
    crate::support::seed_kernel(&cfg);
    let (path, source) = (dir.join("a.tex"), LABEL);
    let ask = |query: Query| {
        satex::analysis::answers::forget();
        let a = run(&path, source, &cfg);
        satex::util::work::during("probe", || match query {
            Query::Explain => {
                let names = ["section", "ref", "my"].map(str::to_string);
                satex::queries::query::explain_asked(&a, source, &names, false, None).expect("an answer").0
            }
            Query::Scope => {
                satex::queries::query::scope_asked(&a, source, None, false, &Filter::Always).expect("an answer")
            }
            query => satex::queries::request::run(&a, query),
        })
    };
    let first = [Query::Definitions, Query::Explain, Query::Scope].map(ask);
    let again = [Query::Definitions, Query::Explain, Query::Scope].map(ask);
    for ((was, _), (now, _)) in first.iter().zip(&again) {
        assert_eq!(serde_json::to_string(was).unwrap(), serde_json::to_string(now).unwrap());
    }
    let tried = |answers: &[(Vec<Record>, u64); 3]| answers.iter().map(|(_, n)| n).sum::<u64>();
    assert!(tried(&again) < tried(&first), "{} trials, then {}", tried(&first), tried(&again));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_trial_searches_the_trees_of_the_run() {
    if !installed() {
        return;
    }
    let dir = project("trees");
    let mut cfg = config();
    cfg.texmf.kpsewhich = true;
    let a = run(&dir.join("a.tex"), BARE, &cfg);
    let own = satex::analysis::probe::sandbox_config(&cfg);
    let mut sandbox = Machine::sandbox(&own, &a, satex::analysis::probe::State::End).expect("a sandbox");
    assert!(!a.distribution.roots.is_empty());
    assert_eq!(sandbox.resolver_mut().distribution().roots, a.distribution.roots);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_filtered_scope_tries_what_it_shows() {
    if !installed() {
        return;
    }
    let dir = project("scope");
    let (path, source, cfg) = (dir.join("a.tex"), LABEL, config());
    let ask = |filter: &Filter| {
        let a = run(&path, source, &cfg);
        let ask = || satex::queries::query::scope_asked(&a, source, None, false, filter).expect("an answer");
        satex::util::work::during("probe", ask)
    };
    let (all, tried) = ask(&Filter::Always);
    for text in ["name=section", "name=nothing", "tag=environment", "name~^s and args~m", "nofield=1"] {
        let filter = Filter::parse(text).expect("a filter");
        let (mut rows, few) = ask(&filter);
        let known = satex::queries::request::known_fields(&filter, &rows, "record");
        assert_eq!(known, satex::queries::request::known_fields(&filter, &all, "record"), "{text}");
        rows.retain(|r| filter.accepts(r));
        assert_eq!(rows, all.iter().filter(|r| filter.accepts(r)).cloned().collect::<Vec<_>>(), "{text}");
        assert!(text != "name=section" || few * 4 < tried, "{few} of {tried}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_later_row_shows_what_an_earlier_one_asked() {
    if !installed() {
        return;
    }
    let dir = project("later");
    let source = "\\documentclass{article}\\usepackage[T1]{fontenc}\\usepackage{lmodern}\\begin{document}\\itshape a\\end{document}\n";
    let a = run(&dir.join("a.tex"), source, &config());
    let rows = satex::queries::request::run(&a, Query::Definitions);
    let font: Vec<_> = rows.iter().filter(|r| r["name"] == "\\T1+lmr").collect();
    assert!(font.iter().any(|r| r["origin"] == "library") && font.iter().any(|r| r["origin"] == "document"));
    assert!(font.iter().all(|r| r["takes"] == serde_json::json!({"min": 0, "max": 0})), "{font:?}");
    let _ = std::fs::remove_dir_all(dir);
}

const LATE: [(&str, &str); 3] = [
    (
        "a.tex",
        "\\documentclass{article}\n\\makeatletter\n\\AtBeginDocument{\\@ifundefined{r@a}{}{\\RequirePackage{late}}}\n\\begin{document}\n\
         \\section{A}\\label{a}\n\\@ifundefined{r@a}{}{\\input{extra}\\frompackage{y}{z}}\n\\end{document}\n",
    ),
    ("late.sty", "\\ProvidesPackage{late}\n\\newcommand\\frompackage[2]{#1#2}\n"),
    (
        "extra.tex",
        "% TODO: only the second run reads it\n\\section{Later}\\label{later}\n\\newcommand\\fromfile[1]{#1}\n\\fromfile{x}\\ref{nowhere}\n",
    ),
];

#[test]
fn every_job_answers_from_the_settled_build() {
    if !installed() {
        return;
    }
    let dir = project("jobs");
    LATE.iter().for_each(|(name, text)| std::fs::write(dir.join(name), text).unwrap());
    let ask = |job: &str, set: &str| {
        let args = ["--format", "json", "--set", "clock=2026-12-26", "--set", set];
        let mut satex = crate::support::satex();
        satex.args(args).args(job.split(' ')).args(["-f", "a.tex"]).current_dir(&dir);
        let out = satex.env("SATEX_CACHE", dir.join("cache")).output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let mut cfg = config();
    cfg.cache.dir = Some(dir.join("cache"));
    crate::support::seed_kernel(&cfg);
    ask("lint", "cache.document=true");
    for (job, differs) in [
        ("lint", true),
        ("lint --filter code=comment-marker", true),
        ("lint --filter code=undefined-reference", true),
        ("query files", true),
        ("query definitions", true),
        ("query dependencies", true),
        ("query occurrences", true),
        ("query outline", true),
        ("query typeset", true),
        ("query expansions", true),
        ("query dependency-graph", true),
        ("query gaps", false),
        ("query type-plugins", false),
        ("query scope --filter name=fromfile", true),
        ("query scope --filter name=frompackage", true),
        ("query explain fromfile frompackage", true),
    ] {
        let (cold, kept) = (ask(job, "cache.document=false"), ask(job, "cache.document=true"));
        assert_eq!(cold, kept, "{job}");
        assert!(!differs || cold != ask(job, "limits.build_runs=1"), "{job}: the first run says the same");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_package_kept_with_arguments_adds_none_to_a_run_without() {
    if !installed() {
        return;
    }
    let dir = project("arguments");
    std::fs::write(dir.join("late.sty"), LATE[1].1).unwrap();
    let source = "\\documentclass{article}\\usepackage{late}\\begin{document}\\frompackage{y}{z}\\end{document}\n";
    let answers = |cache: &str, record: bool| {
        let cache = Cache { dir: Some(dir.join(cache)), document: false, ..Default::default() };
        let cfg = Config { cache, record_arguments: record, ..config() };
        crate::support::seed_kernel(&cfg);
        let a = run(&dir.join("a.tex"), source, &cfg);
        let of = |q| satex::queries::request::run(&a, q);
        [Query::DependencyGraph, Query::Expansions, Query::Occurrences, Query::Definitions].map(of)
    };
    let alone = answers("alone", false);
    let recorded = answers("shared", true);
    assert_ne!(recorded, alone, "the recording run shows them");
    assert_eq!(answers("shared", false), alone);
}

#[test]
fn a_single_run_says_whether_it_settles_the_build() {
    if !installed() {
        return;
    }
    let dir = project("single");
    let (cfg, mut one) = (config(), config());
    one.limits.build_runs = 1;
    LATE[1..].iter().for_each(|(name, text)| std::fs::write(dir.join(name), text).unwrap());
    let quiet = BARE.replace("\\begin{document}", "\\nofiles\\begin{document}");
    let toc = "\\documentclass{article}\\begin{document}\\tableofcontents\\section{A}\\end{document}\n";
    for (name, source) in [("quiet", &*quiet), ("label", LABEL), ("toc", toc), ("late", LATE[0].1)] {
        let path = dir.join(format!("{name}.tex"));
        let runs = run(&path, source, &cfg).build_runs;
        let cut = run(&path, source, &one).limits.iter().any(|hit| hit.key == "build_runs");
        assert_eq!((cut, runs > 1), (name != "quiet", name != "quiet"), "{name}: {runs} runs settle it");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// The package database and scripts read from this list which errors TeX raises.
#[test]
fn an_error_of_an_unknown_value_is_marked_possible() {
    if !installed() {
        return;
    }
    let path = project("possible").join("a.tex");
    let source = "\\documentclass{article}\\errmessage{Sure}\\errmessage{Got \\the\\pdfelapsedtime}\
        \\begin{document}x\\end{document}\n";
    let rows = satex::queries::query::occurrences_of(&run(&path, source, &config()), |_| true);
    let of = |said: &str| {
        let is = |r: &&Record| r["kind"] == "message" && r["key"].as_str().is_some_and(|key| key.starts_with(said));
        rows.iter().find(is).unwrap_or_else(|| panic!("no {said}: {rows:?}")).get("possible").cloned()
    };
    assert_eq!((of("Sure"), of("Got")), (None, Some(true.into())));
}
