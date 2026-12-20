//! The same binary on the same document must say the same thing every time.
//! Two runs differ when an order the analysis never fixed reaches the
//! answer: a hash map walked for a decision, a parallel directory walk, a
//! tie left to whichever file the filesystem listed first.  Each test here
//! compares whole rows in order, so a reordering fails too.

use std::path::PathBuf;

use crate::support::installed;
use satex::analysis::machine::{Analysis, Machine};

fn at(analysis: &Analysis, span: satex::engine::tex::Span) -> String {
    format!("{}:{}:{}", analysis.file_name(span.file), span.line, span.col)
}

/// Every diagnostic the run raised, as a report shows it, in report order.
pub(crate) fn rows(analysis: &Analysis) -> Vec<String> {
    analysis
        .facts
        .diagnostics
        .iter()
        .map(|d| {
            let origin = d.origin.map(|o| at(analysis, o)).unwrap_or_default();
            format!("{:?}|{}|{}|{}|{}|{origin}", d.severity, d.code, at(analysis, d.span), d.count, d.message)
        })
        .collect()
}

/// What the run recorded, in the order it recorded it: a document that
/// diagnoses nothing still has thousands of these, so a decision taken in
/// the wrong order shows here even where no diagnostic moves.
pub(crate) fn facts(analysis: &Analysis) -> Vec<String> {
    let name = |sym| analysis.interner.name(sym).to_string();
    let defs = analysis
        .facts
        .defs
        .iter()
        .map(|d| format!("def|{}|{}|{}|{}|{}", name(d.name), name(d.by), d.tag, at(analysis, d.span), d.certain));
    let expansions = analysis
        .facts
        .expansions
        .iter()
        .map(|e| format!("use|{}|{}|{}|{:?}", name(e.name), at(analysis, e.span), e.count, e.meaning));
    let occurrences =
        analysis.facts.occurrences.iter().map(|o| format!("occ|{:?}|{}|{}", o.kind, o.key, at(analysis, o.span)));
    defs.chain(expansions).chain(occurrences).collect()
}

fn scratch(name: &str) -> PathBuf {
    let dir = crate::support::tmp_root().join(format!("satex-determinism-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temporary directory");
    dir
}

/// Enough expl3 to reach the loops and undecided conditionals where an
/// order-sensitive decision would show.
const EXPL3: &str = r"\documentclass{article}
\ExplSyntaxOn
\seq_new:N \l_my_seq
\seq_put_right:Nn \l_my_seq {LF}
\seq_put_right:Nn \l_my_seq {OsF}
\prg_new_protected_conditional:Nnn \my_exists:n { TF }
  { \prg_return_true: }
\ExplSyntaxOff
\begin{document}
\ExplSyntaxOn
\seq_map_inline:Nn \l_my_seq
  { \my_exists:nTF {##1} { \seq_map_break:n { \typeout{stop} } } { } }
\ExplSyntaxOff
x -- y
\end{document}
";

/// Two analyses in one process share the hash seed, so this catches an
/// order that changes within a run rather than between runs.
#[test]
fn one_process_analyzing_twice_says_the_same() {
    if !installed() {
        return;
    }
    let cfg = crate::support::config();
    let first = Machine::analyze(EXPL3, None, &cfg);
    let second = Machine::analyze(EXPL3, None, &cfg);
    assert_eq!(rows(&first), rows(&second), "two analyses of one document in one process diagnose differently");
    assert_eq!(facts(&first), facts(&second), "two analyses of one document in one process record differently");
    assert!(facts(&first).len() > 100, "the run should record something for the comparison to mean anything");
}

/// A package that opens a stream while loading.
const STREAM_STY: &str = r"\ProvidesPackage{detstream}
\newread\det@in
\immediate\openin\det@in=detstream.sty
\immediate\closein\det@in
\newcommand\detmacro[1]{(#1)}
";

/// The run that builds the kernel goes on as one that loads it: a format
/// keeps no streams (tex.web § 1299). The kernel once left its streams set
/// in the building run only, so the next run keyed its package caches apart,
/// read the packages again, and only the third replayed them.
#[test]
fn the_runs_that_build_and_extend_the_cache_say_the_same() {
    if !installed() {
        return;
    }
    let dir = scratch("generations");
    std::fs::write(dir.join("detstream.sty"), STREAM_STY).expect("write package");
    let doc =
        "\\documentclass{article}\n\\usepackage{detstream}\n\\begin{document}\n\\detmacro{x} -- y\n\\end{document}\n";
    let path = dir.join("d.tex");
    std::fs::write(&path, doc).expect("write document");
    let mut cfg = crate::support::config();
    cfg.cache.enabled = true;
    cfg.cache.dir = Some(dir.join("cache"));
    let runs: Vec<Analysis> = (0..3).map(|_| Machine::analyze(doc, Some(&path), &cfg)).collect();
    let rebuilt: Vec<String> = runs[1].cache_report().into_iter().filter(|l| l.contains("rebuilt")).collect();
    assert!(rebuilt.is_empty(), "the second run did not reuse what the first stored: {rebuilt:?}");
    for (i, run) in runs.iter().enumerate().skip(1) {
        assert_eq!(rows(&runs[0]), rows(run), "run {i} diagnoses unlike the run that built the cache");
        assert_eq!(facts(&runs[0]), facts(run), "run {i} records unlike the run that built the cache");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A fresh process draws a fresh `RandomState` seed, so every hash map in
/// the run is walked in another order.  Both runs share one cache
/// directory, warmed first, so nothing but the process differs.  The clock
/// is pinned: `now` is an input, and \pdfcreationdate shows its seconds.
#[test]
fn two_processes_agree() {
    if !installed() {
        return;
    }
    let dir = scratch("processes");
    std::fs::write(dir.join("d.tex"), EXPL3).expect("write document");
    let cache = dir.join("cache");
    let run = |query: &str| {
        let output = crate::support::satex()
            .args([
                "query",
                query,
                "-f",
                "d.tex",
                "--format",
                "json",
                "--set",
                "limits.seconds=0",
                "--set",
                "clock=2026-09-29T14:30:00Z",
            ])
            .current_dir(&dir)
            .env("SATEX_CACHE", &cache)
            .output()
            .expect("satex runs");
        let said = String::from_utf8_lossy(&output.stdout).into_owned();
        assert!(serde_json::from_str::<serde_json::Value>(&said).is_ok(), "`query {query}` answers: {output:?}");
        said
    };
    // The first run builds the caches; what is compared is two runs that
    // both read them, so only the process differs.
    let _ = run("diagnostics");
    for query in ["diagnostics", "definitions", "expansions", "occurrences", "gaps"] {
        let first = run(query);
        let second = run(query);
        assert_eq!(first, second, "two processes disagree on `query {query}`");
        if query == "definitions" {
            assert!(first.len() > 1000, "`query definitions` should answer something: {first}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The names of a set, walked through two hashers seeded differently on
/// purpose: what `RandomState` does between processes, done here so the two
/// orders really are two orders.
fn two_orders(names: &[String]) -> (Vec<String>, Vec<String>) {
    use std::hash::{BuildHasher, Hasher};

    /// A hasher whose seed the caller picks.
    #[derive(Clone, Copy, Default)]
    struct Seeded<const S: u64>;

    struct SeededHasher(std::collections::hash_map::DefaultHasher);

    impl<const S: u64> BuildHasher for Seeded<S> {
        type Hasher = SeededHasher;
        fn build_hasher(&self) -> SeededHasher {
            let mut inner = std::collections::hash_map::DefaultHasher::new();
            inner.write_u64(S);
            SeededHasher(inner)
        }
    }

    impl Hasher for SeededHasher {
        fn finish(&self) -> u64 {
            self.0.finish()
        }
        fn write(&mut self, bytes: &[u8]) {
            self.0.write(bytes);
        }
    }

    let one: std::collections::HashSet<&String, Seeded<1>> = names.iter().collect();
    let two: std::collections::HashSet<&String, Seeded<7>> = names.iter().collect();
    (one.into_iter().cloned().collect(), two.into_iter().cloned().collect())
}

/// Each file declares its own `% !TeX root`, so which one the project
/// starts from is a choice the walk would otherwise make: the two
/// directories hold the same files, written in two different orders.
#[test]
fn the_file_order_does_not_decide_the_declared_root() {
    let names: Vec<String> = (0..48).map(|i| format!("r{i:02}")).collect();
    let (one, two) = two_orders(&names);
    assert_ne!(one, two, "the two seeds should walk the names in different orders");
    let write = |dir: &PathBuf, order: &[String]| {
        for name in order {
            let text = format!("% !TeX root = {name}.tex\n\\input{{x}}\n");
            std::fs::write(dir.join(format!("{name}.tex")), text).expect("write file");
        }
    };
    let (first_dir, second_dir) = (scratch("order-a"), scratch("order-b"));
    write(&first_dir, &one);
    write(&second_dir, &two);
    let named = |found: &satex::plugins::Discovery| {
        found.declared_root.as_ref().map(|root| root.file_name().unwrap().to_string_lossy().into_owned())
    };
    for threads in [1, 8] {
        let a = satex::plugins::discovery::scan_with(&first_dir, threads, &satex::project::config::Config::default());
        let b = satex::plugins::discovery::scan_with(&second_dir, threads, &satex::project::config::Config::default());
        assert_eq!(named(&a), named(&b), "the file order decided the `% !TeX root` on {threads} thread(s)");
        assert_eq!(named(&a), Some("r00.tex".to_string()), "the first root in path order should win");
    }
    let _ = std::fs::remove_dir_all(&first_dir);
    let _ = std::fs::remove_dir_all(&second_dir);
}

/// The parallel walker finishes its threads in no fixed order, so one
/// directory is scanned repeatedly and every list compared.
#[test]
fn a_parallel_project_walk_reports_one_thing() {
    let dir = scratch("walk");
    for i in 0..48 {
        let text = format!("% !TeX root = r{i:02}.tex\nx\n");
        std::fs::write(dir.join(format!("r{i:02}.tex")), text).expect("write file");
    }
    let first = satex::plugins::discovery::scan_with(&dir, 8, &satex::project::config::Config::default());
    for _ in 0..8 {
        let again = satex::plugins::discovery::scan_with(&dir, 8, &satex::project::config::Config::default());
        assert_eq!(first.declared_root, again.declared_root, "the parallel walk picked another `% !TeX root`");
        assert_eq!(first.inputs, again.inputs);
        assert_eq!(first.documents, again.documents);
        assert_eq!(first.packages, again.packages);
    }
    let single = satex::plugins::discovery::scan_with(&dir, 1, &satex::project::config::Config::default());
    assert_eq!(first.declared_root, single.declared_root, "the walkers disagree on the `% !TeX root`");
    assert_eq!(first.inputs, single.inputs, "the walkers disagree on the inputs");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Forks over unknown numbers, for the load test below.
const FORKS: &str = r"\catcode`\{=1 \catcode`\}=2 \catcode`\#=6
\count1=\pdfuniformdeviate 1000 \advance\count1 by -500
\dimen1=\pdfuniformdeviate 200000000sp \advance\dimen1 by -100000000sp
\def\d#1#2\end{\if\noexpand#10\if\relax\detokenize{#2}\relax\def\alone{}\else\def\follow{}\fi\fi}
\def\c#1#2\end{\if\noexpand#1-\d#2\end\else\d#1#2\end\fi}
\count2=0
\def\loop{\advance\count2 by 1 \edef\u{\the\count1}\expandafter\c\u\end
  \edef\t{\the\dimen1}\expandafter\c\t\end
  \ifnum\count2<\pdfuniformdeviate 400 \expandafter\loop\fi}
\loop";

/// Cuts, widenings and the degrading of precision count steps, never
/// seconds or bytes: a busy machine gives the same paths and findings as an
/// idle one. The time limit is low, so a cut that read the clock would fall
/// elsewhere under load.
#[test]
fn load_does_not_change_the_analysis() {
    let mut cfg = crate::support::bare();
    // Low enough that a cut reading the clock would move, high enough that a run of the
    // whole suite and the spinners below do not reach it.
    cfg.limits.seconds = 10;
    let idle = Machine::analyze(FORKS, None, &cfg);
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let spinners: Vec<_> = (0..std::thread::available_parallelism().map_or(4, |n| n.get()))
        .map(|_| {
            let stop = stop.clone();
            std::thread::spawn(move || {
                let mut x = 0u64;
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    x = std::hint::black_box(x.wrapping_mul(6364136223846793005).wrapping_add(1));
                }
            })
        })
        .collect();
    let busy = Machine::analyze(FORKS, None, &cfg);
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    spinners.into_iter().for_each(|s| s.join().unwrap());
    assert!(
        !idle.exhausted && !busy.exhausted,
        "the runs must end before the time limit for the comparison to mean anything"
    );
    assert_eq!(rows(&idle), rows(&busy), "load changed the diagnostics");
    assert_eq!(facts(&idle), facts(&busy), "load changed the facts");
}
