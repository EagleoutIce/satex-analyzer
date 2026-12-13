//! A document's whole analysis is kept between runs: a rerun of an
//! unchanged document is served, with facts byte for byte those of the run
//! that stored them, and any change to what the run read reads again.

use std::path::{Path, PathBuf};

use crate::support::installed;
use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Cache, Config};

fn project(name: &str) -> PathBuf {
    let dir = crate::support::tmp_root().join(format!("satex-document-cache-{name}-{}", std::process::id()));
    crate::support::scratch_dir(dir)
}

fn config(dir: &Path) -> Config {
    let mut cfg =
        Config { cache: Cache { dir: Some(dir.join("cache")), ..Default::default() }, ..crate::support::config() };
    // Short documents here stand for long ones, whose checkpoints are kept on disk.
    cfg.limits.checkpoint_disk_steps = 0;
    crate::support::seed_kernel(&cfg);
    cfg
}

fn analyze(path: &Path, source: &str, cfg: &Config) -> Analysis {
    std::fs::write(path, source).expect("the document");
    Machine::analyze(source, Some(path), cfg)
}

fn served(analysis: &Analysis) -> bool {
    analysis.package_caches.iter().any(|(name, _, state)| name == "document" && state == "cached")
}

/// Everything a query or lint reads of a run, as bytes, part by part.
fn facts(a: &Analysis) -> Vec<(&'static str, Vec<u8>)> {
    fn bytes(t: &impl serde::Serialize) -> Vec<u8> {
        postcard::to_allocvec(t).expect("encodable")
    }
    vec![
        ("facts", bytes(&a.facts)),
        ("graph", bytes(&a.graph)),
        ("calls", bytes(&(&a.calls, &a.observed))),
        ("names", bytes(&a.interner)),
        ("files", bytes(&a.files)),
        ("env", bytes(&(&a.env, &a.catcodes, &a.preamble))),
        ("rest", bytes(&(&a.fonts, &a.font_states, &a.metadata, &a.written, a.steps))),
    ]
}

/// The first part two runs disagree on.
fn differs(a: &Analysis, b: &Analysis) -> Option<&'static str> {
    facts(a).into_iter().zip(facts(b)).find(|(x, y)| x != y).map(|(x, _)| x.0)
}

/// `t` written with names spelled and files by path ([`satex::engine::tex::codec::Mode::Hash`]):
/// equal bytes mean equal values whichever numbers each run gave its names and files.
fn named(x: &Analysis, t: &impl serde::Serialize) -> Vec<u8> {
    use satex::engine::tex::codec::{self, Mode};
    let files = x.files.iter().map(|f| std::rc::Rc::from(f.path.as_str())).collect();
    let mode = Mode::Hash { names: x.interner.names(), files, own: Vec::new(), seen: Vec::new() };
    codec::with(mode, || postcard::to_allocvec(t).expect("encodable")).0
}

/// [`facts`], each part [`named`], and the bindings by name: a build's rerun numbers names
/// like the run before it (its own new ones after), a fresh run in the order it meets them.
/// Numbers only name: what runs say is the same either way. The names themselves are not
/// compared: a rerun holds the last run's too, and a name never met is one never bound.
fn facts_named(x: &Analysis) -> Vec<(&'static str, Vec<u8>)> {
    // The tables beside the slots, one entry per name too: its group level, last write, trail.
    let mut env = serde_json::to_value(&x.env).expect("encodable");
    let mut row = |field: &str| {
        fn flat(v: &serde_json::Value, out: &mut Vec<serde_json::Value>) {
            match v {
                serde_json::Value::Array(items) => items.iter().for_each(|i| flat(i, out)),
                other => out.push(other.clone()),
            }
        }
        let mut out = Vec::new();
        if let Some(v) = env.get_mut(field) {
            flat(v, &mut out);
            *v = serde_json::Value::Null;
        }
        out
    };
    let (level, stamp, trailed) = (row("level"), row("stamp"), row("trailed"));
    env["slots"] = serde_json::Value::Null;
    let at = |t: &[serde_json::Value], i: usize| t.get(i).map(|v| v.to_string()).unwrap_or_default();
    let mut bound: Vec<Vec<u8>> = (0..x.interner.len() as u32)
        .map(satex::engine::tex::Sym)
        .filter_map(|s| {
            let i = s.0 as usize;
            Some(named(x, &(s, x.env.slot(s)?, at(&level, i), at(&stamp, i), at(&trailed, i))))
        })
        .collect();
    bound.sort_unstable();
    let env = env.to_string();
    vec![
        ("facts", named(x, &x.facts)),
        ("graph", named(x, &x.graph)),
        // Its edges by the names they join: a table beside them is indexed by name number.
        (
            "calls",
            named(
                x,
                &[&x.calls, &x.observed].map(|g| {
                    let mut edges: Vec<(&str, &str)> = (g.edges.iter().enumerate())
                        .flat_map(|(i, to)| to.iter().map(move |&j| (i, j)))
                        .map(|(i, j)| (x.interner.name(g.nodes[i]), x.interner.name(g.nodes[j])))
                        .collect();
                    let mut nodes: Vec<&str> = g.nodes.iter().map(|&n| x.interner.name(n)).collect();
                    (edges.sort_unstable(), nodes.sort_unstable());
                    (nodes, edges)
                }),
            ),
        ),
        ("files", named(x, &x.files)),
        ("env", named(x, &(bound, &env, &x.catcodes, &x.preamble))),
        ("rest", named(x, &(&x.fonts, &x.font_states, &x.metadata, &x.written, x.steps))),
    ]
}

/// [`differs`] for two runs that were not served from one another: the maps
/// of facts filled per site hold the same entries, in the order each run met
/// them (a run that resumes at a checkpoint meets them in another order), and
/// names are compared by their text ([`facts_named`]).
fn differs_unordered(a: &Analysis, b: &Analysis) -> Option<&'static str> {
    fn sorted<K: std::fmt::Debug, V: std::fmt::Debug>(map: impl IntoIterator<Item = (K, V)>) -> Vec<String> {
        let mut entries: Vec<String> = map.into_iter().map(|e| format!("{e:?}")).collect();
        entries.sort();
        entries
    }
    let split = |x: &Analysis| {
        let mut x = x.clone();
        let facts = &mut x.facts;
        let maps = (
            sorted(std::mem::take(&mut facts.shapes)),
            sorted(std::mem::take(&mut facts.csnames)),
            sorted(std::mem::take(&mut facts.spaces)),
            sorted(std::mem::take(&mut facts.overfull)),
        );
        (maps, x)
    };
    let ((maps_a, a), (maps_b, b)) = (split(a), split(b));
    if maps_a != maps_b {
        return Some("the maps of facts");
    }
    // The bindings by value: a hash map serializes in the order its entries came in.
    // Equal bytes are equal values; only bytes that differ are compared as JSON
    // values (maps sorted), which hold some 3.5 GiB per side (OOM-killed shards).
    let bytes = |x: &Analysis| postcard::to_allocvec(&(&x.env, &x.catcodes, &x.preamble)).expect("encodable");
    let env = |x: &Analysis| serde_json::to_value((&x.env, &x.catcodes, &x.preamble)).expect("encodable");
    let by_name = |x: &Analysis| facts_named(x).into_iter().find(|(name, _)| *name == "env").map(|(_, b)| b);
    if bytes(&a) != bytes(&b) && by_name(&a) != by_name(&b) && env(&a) != env(&b) {
        return Some("env");
    }
    // The graph's and the calls' tables too: the same bytes, in the order each run filled them.
    let multiset = |(name, mut bytes): (&'static str, Vec<u8>)| {
        if matches!(name, "graph" | "calls") {
            bytes.sort_unstable();
        }
        (name, bytes)
    };
    let ordered =
        |x: &Analysis| facts_named(x).into_iter().filter(|(name, _)| *name != "env").map(multiset).collect::<Vec<_>>();
    let found = ordered(&a).into_iter().zip(ordered(&b)).find(|(x, y)| x != y).map(|(x, _)| x.0);
    // the fact table that differs, named
    if found == Some("facts") {
        let (ja, jb) = (serde_json::to_value(&a.facts).ok()?, serde_json::to_value(&b.facts).ok()?);
        let field = ja.as_object()?.iter().find(|(k, v)| jb.get(k.as_str()) != Some(v)).map(|(k, _)| k.clone());
        return field.map(|f| &*Box::leak(format!("facts.{f}").into_boxed_str()));
    }
    found
}

/// Every site example, run twice: the second is served and agrees byte for byte.
#[test]
fn every_example_is_served_unchanged() {
    if !installed() {
        return;
    }
    let examples = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("doc/site/examples");
    let dir = project("examples");
    let mut cfg = config(&dir);
    cfg.load.packages = false;
    for entry in std::fs::read_dir(&examples).expect("the examples").flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e != "tex") {
            continue;
        }
        let source = std::fs::read_to_string(&path).expect("an example");
        let cold = Machine::analyze(&source, Some(&path), &cfg);
        let warm = Machine::analyze(&source, Some(&path), &cfg);
        assert!(served(&warm), "{}: not served: {:?}", path.display(), warm.package_caches);
        assert_eq!(differs(&cold, &warm), None, "{}: served facts differ", path.display());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Runs 2 and 3 rebuild nothing and run nothing.
#[test]
fn a_rerun_rebuilds_and_runs_nothing() {
    if !installed() {
        return;
    }
    let dir = project("guard");
    let cfg = config(&dir);
    let source = "\\documentclass{article}\\usepackage{hyperref}\\begin{document}\\section{A}\\label{a}\\ref{a}\\end{document}\n";
    let cold = analyze(&dir.join("doc.tex"), source, &cfg);
    for run in [2, 3] {
        let warm = analyze(&dir.join("doc.tex"), source, &cfg);
        let rebuilt: Vec<_> = warm.cache_report().into_iter().filter(|l| l.contains("rebuilt")).collect();
        assert!(rebuilt.is_empty(), "run {run}: {rebuilt:?}");
        assert_eq!(warm.steps, warm.served_steps, "run {run} ran steps");
        assert_eq!(differs(&cold, &warm), None, "run {run}: served facts differ");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// An edit to a file the document reads, a file it looked for and did not
/// find appearing, and an edit to the document itself each read again.
#[test]
fn a_changed_input_is_read_again() {
    if !installed() {
        return;
    }
    let dir = project("inputs");
    let cfg = config(&dir);
    let doc = dir.join("doc.tex");
    let source = "\\documentclass{article}\\begin{document}\\input{part}\\IfFileExists{late.tex}{\\input{late}}{}\\end{document}\n";
    let defined = |a: &Analysis, name: &str| a.facts.defs.iter().any(|d| a.interner.name(d.name) == name);
    std::fs::write(dir.join("part.tex"), "\\def\\one{}").expect("part.tex");
    analyze(&doc, source, &cfg);
    let again = analyze(&doc, source, &cfg);
    assert!(served(&again) && defined(&again, "one"));
    std::fs::write(dir.join("part.tex"), "\\def\\two{}").expect("part.tex");
    let edited = analyze(&doc, source, &cfg);
    assert!(!served(&edited) && defined(&edited, "two") && !defined(&edited, "one"));
    std::fs::write(dir.join("late.tex"), "\\def\\three{}").expect("late.tex");
    let appeared = analyze(&doc, source, &cfg);
    assert!(!served(&appeared) && defined(&appeared, "three"));
    let changed = analyze(&doc, &source.replace("\\end{document}", "\\def\\four{}\\end{document}"), &cfg);
    assert!(!served(&changed) && defined(&changed, "four"));
    let off = Config { cache: Cache { document: false, ..cfg.cache.clone() }, ..cfg.clone() };
    assert!(!served(&analyze(&doc, source, &off)));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Intuition: l3file takes `\pdffilesize` apart token by token (`\tl_if_blank:nF`), so the run must
/// know how long the size of a project file is. It knows the number of digits and no more: typing in
/// the file leaves what looked for it standing, and an edit that changes the digits is read again.
/// Bug pinned: the size was any number from 1 up, so each look for a project file (`\input`,
/// `\includegraphics`, `\file_if_exist:nTF`) forked on the number of digits (Lars: 360 of 2k forks a run).
#[test]
fn a_project_file_is_looked_for_on_one_path() {
    if !installed() {
        return;
    }
    let dir = project("size-digits");
    let cfg = config(&dir);
    let doc = dir.join("doc.tex");
    let source = "\\documentclass{article}\\begin{document}\\ExplSyntaxOn\\file_if_exist:nT{part.tex}{\\def\\has{}}\\ExplSyntaxOff\\end{document}\n";
    let [two, also_two, one] = ["\\def\\one{}", "\\def\\two{}", "\\def\\o{}"];
    assert!(two.len() == also_two.len() && two.len().ilog10() > one.len().ilog10());
    std::fs::write(dir.join("part.tex"), two).expect("part.tex");
    let first = analyze(&doc, source, &cfg);
    assert_eq!(first.forks, 0);
    std::fs::write(dir.join("part.tex"), also_two).expect("part.tex");
    assert!(served(&analyze(&doc, source, &cfg)), "as many digits: the look stands");
    std::fs::write(dir.join("part.tex"), one).expect("part.tex");
    assert!(!served(&analyze(&doc, source, &cfg)), "fewer digits: read again");
    let mut off = cfg.clone();
    off.analysis.file_size_digits = false;
    // another configuration, another kernel: seeded like the first, not built here
    crate::support::seed_kernel(&off);
    assert!(analyze(&doc, source, &off).forks > 0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Intuition: `limits.seconds` ends a build between two runs when one more as long as the last
/// would not fit. How many runs a build takes then hangs on the machine's load, and each count
/// is another state of the build. `--stats-json` names the limit that stopped it, so a
/// benchmark does not take such a build for one that reached its end. Bug pinned: Lars built
/// in 3 runs or in 4 by the load, and `scripts/bench.py` compared both as whole builds.
#[test]
fn stats_name_the_limit_that_ended_a_build_between_two_runs() {
    if !installed() {
        return;
    }
    let dir = project("stopped-stats");
    let mut cfg = config(&dir);
    cfg.cache.document = false;
    // The cut needs a limit to report. An hour never ends a test's run.
    cfg.limits.seconds = 3600;
    let doc = dir.join("doc.tex");
    let source = "\\documentclass{article}\\begin{document}\\tableofcontents\\section{A}\\label{a}\
        See \\ref{a}.\\end{document}\n";
    let stats = |a: &Analysis| -> serde_json::Value {
        serde_json::from_str(&satex::cli::render::stats_json(a, std::time::Duration::ZERO)).expect("statistics")
    };
    let whole = stats(&analyze(&doc, source, &cfg));
    satex::analysis::machine::BUILD_CUT.set(1);
    let cut = stats(&analyze(&doc, source, &cfg));
    satex::analysis::machine::BUILD_CUT.set(0);
    assert!(whole["runs"].as_u64() > Some(1) && whole["stopped"].is_null(), "{whole}");
    assert_eq!((cut["runs"].as_u64(), cut["stopped"].as_str()), (Some(1), Some("seconds")), "{cut}");
}

/// A build that `limits.seconds` cut between two runs is kept with the files
/// its next run reads. The next process goes on with that run instead of run
/// 1, ends with the facts of a build nothing cut, and the one after is served.
/// Before, such a build was never stored: every process began again.
#[test]
fn a_build_cut_between_runs_goes_on_in_the_next_process() {
    if !installed() {
        return;
    }
    let dir = project("pending");
    let mut cfg = config(&dir);
    // The cut needs a limit to report. An hour never ends a test's run.
    cfg.limits.seconds = 3600;
    let doc = dir.join("doc.tex");
    let source = "\\documentclass{article}\\begin{document}\\tableofcontents\\section{A}\\label{a}\
        See \\ref{a} and \\pageref{z}.\\newpage\\section{B}\\label{z}\\end{document}\n";
    // The reference: the whole build in one process, on warm package caches.
    let whole = Config { cache: Cache { document: false, ..cfg.cache.clone() }, ..cfg.clone() };
    analyze(&doc, source, &whole);
    let whole = analyze(&doc, source, &whole);
    assert!(whole.build_runs > 1, "the build needs a second run: {}", whole.build_runs);
    satex::analysis::machine::BUILD_CUT.set(1);
    let cut = analyze(&doc, source, &cfg);
    satex::analysis::machine::BUILD_CUT.set(0);
    assert!(cut.stopped() && cut.build_pending.is_some() && cut.build_runs == 1, "{:?}", cut.limits);
    assert!(cut.limit_notes().iter().any(|n| n.contains("goes on from here")), "{:?}", cut.limit_notes());
    let next = analyze(&doc, source, &cfg);
    assert!(!served(&next) && !next.stopped(), "{:?} {:?}", next.package_caches, next.limits);
    assert_eq!(next.build_runs, whole.build_runs);
    assert_eq!(differs_unordered(&whole, &next), None, "the build in two processes differs from the build in one");
    let last = analyze(&doc, source, &cfg);
    assert!(served(&last), "{:?}", last.package_caches);
    assert_eq!(differs(&next, &last), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A build whose run `limits.seconds` cut is kept as its last whole run with the files the
/// cut run read. The next process starts that run again instead of run 1, and ends with the
/// facts of a build nothing cut. Before, only a cut between two runs was kept: a build whose
/// runs are long (a thesis) began at run 1 in every process and never ended.
#[test]
fn a_build_cut_inside_a_run_goes_on_with_that_run_in_the_next_process() {
    if !installed() {
        return;
    }
    let dir = project("pending-inside");
    let mut cfg = config(&dir);
    cfg.limits.seconds = 3600;
    let doc = dir.join("doc.tex");
    let source = "\\documentclass{article}\\begin{document}\\tableofcontents\\section{A}\\label{a}\
        See \\ref{a} and \\pageref{z}.\\newpage\\section{B}\\label{z}\\end{document}\n";
    let whole = Config { cache: Cache { document: false, ..cfg.cache.clone() }, ..cfg.clone() };
    analyze(&doc, source, &whole);
    let whole = analyze(&doc, source, &whole);
    assert!(whole.build_runs > 1, "the build needs a second run: {}", whole.build_runs);
    let last = whole.build_runs;
    satex::analysis::machine::RUN_CUT.set(last);
    let cut = analyze(&doc, source, &cfg);
    satex::analysis::machine::RUN_CUT.set(0);
    let pending = cut.build_pending.as_ref().map(|p| p.run);
    assert!(cut.stopped() && pending == Some(last - 1), "{pending:?} {:?}", cut.limits);
    let next = analyze(&doc, source, &cfg);
    assert!(!served(&next) && !next.stopped(), "{:?} {:?}", next.package_caches, next.limits);
    assert_eq!(next.build_runs, last, "the next process starts at the cut run");
    assert_eq!(differs_unordered(&whole, &next), None, "the build in two processes differs from the build in one");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A finished build is kept with the files it left. The next process builds an edited text
/// from them: an edit that changes no build file settles in one run, one that adds a label
/// takes the runs that change needs, and both end with the facts of a build from nothing.
/// Before, every process built from nothing: three runs of the whole body for a typed word.
#[test]
fn an_edited_document_builds_from_the_last_builds_files() {
    if !installed() {
        return;
    }
    let dir = project("seed");
    let cfg = config(&dir);
    let doc = dir.join("doc.tex");
    let text = |body: &str| {
        format!(
            "\\documentclass{{article}}\\begin{{document}}\\tableofcontents\\section{{A}}\\label{{a}}\
            See \\ref{{a}} and \\pageref{{z}}. {body}\\newpage\\section{{B}}\\label{{z}}\\end{{document}}\n"
        )
    };
    let fresh = Config { cache: Cache { document: false, ..cfg.cache.clone() }, ..cfg.clone() };
    let first = analyze(&doc, &text(""), &cfg);
    assert!(first.build_runs > 1, "the build needs a second run: {}", first.build_runs);
    // A typed word: the build files stay what they were.
    let word = analyze(&doc, &text("More."), &cfg);
    assert!(!served(&word) && !word.stopped(), "{:?} {:?}", word.package_caches, word.limits);
    assert_eq!(word.build_runs, 1, "a run that writes what it read ends the build");
    assert_eq!(
        differs_unordered(&analyze(&doc, &text("More."), &fresh), &word),
        None,
        "differs from a build from nothing"
    );
    // A new label that is referenced: the run that first writes it is not the last.
    let label = text("\\section{C}\\label{c} See \\ref{c}.");
    let more = analyze(&doc, &label, &cfg);
    assert!(more.build_runs > 1 && !served(&more), "{} runs", more.build_runs);
    assert_eq!(differs_unordered(&analyze(&doc, &label, &fresh), &more), None, "differs from a build from nothing");
    assert!(served(&analyze(&doc, &label, &cfg)));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Intuition: a build ends on the first run whose files lie in the ones it read. Where the runs
/// kept moving a line, that line is a join when the build ends (`\qd` is 0, 0, 2, 3 over four runs,
/// changed in two runs past the widening, so the last run reads "2 or 3"). The next build starts from these files. Its first run reads the join
/// and writes a text the join holds, which is the same end. The bug it pins: the new build
/// compared its exact text with the join, called the file changed and ran the whole body again
/// (Lars: 150 s more for a typed word, and for opening a chapter in the editor). It also ended
/// on other values than a build from nothing, so the result hung on what was built before.
#[test]
fn a_build_from_joined_files_ends_on_the_run_that_writes_what_they_hold() {
    if !installed() {
        return;
    }
    let dir = project("joined");
    let cfg = config(&dir);
    let doc = dir.join("doc.tex");
    let text = |body: &str| {
        format!(
            "\\documentclass{{article}}\\makeatletter\
            \\providecommand\\qa{{0}}\\providecommand\\qb{{0}}\\providecommand\\qc{{0}}\\providecommand\\qd{{0}}\
            \\AtEndDocument{{\\immediate\\write\\@auxout{{\\gdef\\string\\qa{{1}}}}\
            \\immediate\\write\\@auxout{{\\gdef\\string\\qb{{\\qa}}}}\
            \\immediate\\write\\@auxout{{\\gdef\\string\\qc{{\\the\\numexpr\\qa+\\qb\\relax}}}}\
            \\immediate\\write\\@auxout{{\\gdef\\string\\qd{{\\the\\numexpr\\qb+\\qc\\relax}}}}}}\\makeatother\
            \\begin{{document}}Value \\qd. {body}\\end{{document}}\n"
        )
    };
    let fresh = Config { cache: Cache { document: false, ..cfg.cache.clone() }, ..cfg.clone() };
    // The files a build leaves go into the document cache with it: read from one that keeps none.
    let nothing = analyze(&doc, &text(""), &fresh);
    let joined = nothing.build_files.iter().any(|(_, t)| t.chars().any(satex::engine::tex::written_join));
    assert!(joined, "the build ends on a joined line: {:?}", nothing.build_files);
    let first = analyze(&doc, &text(""), &cfg);
    let widened = u32::from(cfg.limits.build_widen_after) + 1;
    assert!(first.build_runs > widened, "the third value moves past the widening: {}", first.build_runs);
    // A typed word: the run reads the join and writes what it holds.
    let word = analyze(&doc, &text("More."), &cfg);
    assert!(!served(&word) && !word.stopped(), "{:?} {:?}", word.package_caches, word.limits);
    assert_eq!(word.build_runs, 1, "a run that writes what its files hold ends the build");
    assert_eq!(
        differs_unordered(&analyze(&doc, &text("More."), &fresh), &word),
        None,
        "differs from a build from nothing"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A run a budget stopped is stored once it built no cache: the next run
/// would stop at the same place, so it is served, and the limit's note says
/// so. The run that built the class's cache is not stored, since the next
/// one gets further in the same time. Before, a stopped run ran again each time.
#[test]
fn a_stopped_run_is_served_once_no_cache_is_left_to_build() {
    if !installed() {
        return;
    }
    let dir = project("stopped");
    let mut cfg = config(&dir);
    let doc = dir.join("doc.tex");
    let source = "\\documentclass{article}\\begin{document}\\section{A}one two three\\end{document}\n";
    // The budget ends the run just before the document does.
    let whole = Config { cache: Cache { dir: Some(dir.join("other")), ..cfg.cache.clone() }, ..cfg.clone() };
    crate::support::seed_kernel(&whole);
    cfg.limits.steps = analyze(&doc, source, &whole).steps - 1;
    let cold = analyze(&doc, source, &cfg);
    assert!(cold.stopped() && cold.caches_built() > 0, "{:?} {:?}", cold.limits, cold.package_caches);
    let warm = analyze(&doc, source, &cfg);
    assert!(warm.stopped() && !served(&warm) && warm.caches_built() == 0, "{:?}", warm.package_caches);
    let again = analyze(&doc, source, &cfg);
    assert!(again.stopped() && served(&again), "{:?}", again.package_caches);
    assert_eq!(differs(&warm, &again), None, "served facts differ");
    assert!(again.limit_notes().iter().any(|n| n.contains("stored result")), "{:?}", again.limit_notes());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The checkpoint files in `dir`'s cache.
fn checkpoint_files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut open = vec![dir.join("cache")];
    while let Some(d) = open.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let (path, name) = (e.path(), e.file_name().to_string_lossy().into_owned());
            match path.is_dir() {
                true => open.push(path),
                false if name.starts_with("checkpoints-") => found.push(path),
                false => {}
            }
        }
    }
    found
}

/// Intuition: writing a state and reading it back costs the same for the shortest document, whose
/// whole run costs less. Pins a one-line document that spent most of its time on checkpoints:
/// a run below `limits.checkpoint_disk_steps` leaves none, one at it does.
#[test]
fn a_run_shorter_than_its_checkpoints_take_leaves_none_on_disk() {
    if !installed() {
        return;
    }
    let dir = project("short-checkpoints");
    let mut cfg = config(&dir);
    let doc = dir.join("doc.tex");
    let short = "\\documentclass{article}\n\\begin{document}\none\n\\end{document}\n";
    cfg.limits.checkpoint_disk_steps = satex::project::config::Config::default().limits.checkpoint_disk_steps;
    let steps = analyze(&doc, short, &cfg).tex_steps();
    assert!(steps < cfg.limits.checkpoint_disk_steps, "{steps}");
    assert_eq!(checkpoint_files(&dir).len(), 0, "a short run's checkpoints");
    cfg.limits.checkpoint_disk_steps = steps;
    analyze(&doc, &short.replace("one", "two"), &cfg);
    assert_eq!(checkpoint_files(&dir).len(), 1, "a long run's checkpoints");
    let _ = std::fs::remove_dir_all(dir);
}

/// A run a budget cut leaves its checkpoints for the next process: each is an exact state,
/// so the next run goes on from there with a budget of its own. One file serves runs that
/// differ only in how they report or what they may spend. Before, a cut run wrote none, and
/// a `-vv` run never found a `-v` run's file.
#[test]
fn a_cut_run_leaves_its_checkpoints_for_any_verbosity() {
    if !installed() {
        return;
    }
    let dir = project("cut-checkpoints");
    let mut cfg = config(&dir);
    let doc = dir.join("doc.tex");
    let line = "one two three four five six seven eight nine ten\\par\n";
    let source = format!("\\documentclass{{article}}\n\\begin{{document}}\n{}\\end{{document}}\n", line.repeat(40));
    let whole = analyze(&doc, &source, &cfg).steps;
    let _ = std::fs::remove_dir_all(dir.join("cache"));
    crate::support::seed_kernel(&cfg);
    cfg.limits.steps = whole - 1;
    let cut = analyze(&doc, &source, &cfg);
    assert!(cut.stopped(), "{:?}", cut.limits);
    assert_eq!(checkpoint_files(&dir).len(), 1, "a cut run's checkpoints");
    for (verbose, seconds) in [(1, 30), (2, 3000)] {
        let other =
            Config { verbose, limits: satex::project::config::Limits { seconds, ..cfg.limits.clone() }, ..cfg.clone() };
        analyze(&doc, &source, &other);
        assert_eq!(checkpoint_files(&dir).len(), 1, "verbose {verbose}, {seconds} s: one file");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// What `--stats` counts of a run, apart from its times and caches.
fn counts(a: &Analysis) -> Vec<u64> {
    let found = |s| a.facts.diagnostics.iter().filter(|d| d.severity == s).map(|d| u64::from(d.count)).sum::<u64>();
    use satex::analysis::facts::Severity::{Assumption, Imprecision, Info, Unsupported, Warning};
    let sizes = [a.files.len(), a.facts.defs.len(), a.facts.expansions.len(), a.graph.len(), a.graph.edge_count()];
    let mut all = vec![a.lines, a.steps, a.forks, u64::from(a.build_runs), a.peak_paths as u64, a.limits.len() as u64];
    all.extend(sizes.map(|n| n as u64));
    all.extend([Info, Warning, Imprecision, Unsupported, Assumption].map(found));
    all
}

/// A run `limits.seconds` cut goes on in the next process from the last checkpoint it left:
/// that process runs the document's rest only, and ends with the facts and the `--stats`
/// counts of a run nothing cut, and with all a resume in the same process ends with. The loop keeps its passes apart by the address of the text
/// it reads, so the checkpoint must read back the lists it shares as one list.
/// Before, nothing tested a resume from disk: a state came back with every shared list
/// copied (a thesis: 763 MB for five states, 12 s to read) and a pattern's meanings dropped.
#[test]
fn a_cut_run_goes_on_from_its_last_checkpoint_in_the_next_process() {
    use satex::analysis::machine::{Checkpoints, RUN_CUT, RUN_CUT_AFTER};
    if !installed() {
        return;
    }
    let dir = project("cut-resume");
    let mut cfg = config(&dir);
    // One run: the run that is cut is the one that goes on.
    (cfg.limits.seconds, cfg.limits.build_runs) = (3600, 1);
    let doc = dir.join("doc.tex");
    let line =
        "\\loop\\advance\\count255 1 one two\\ifnum\\count255<\\numexpr\\count255/7*7+3\\relax\\repeat three\\par\n";
    let text = |lines: usize| {
        format!("\\documentclass{{article}}\n\\begin{{document}}\n{}\\end{{document}}\n", line.repeat(lines))
    };
    let (source, lines) = (text(60), 60);
    std::fs::write(&doc, &source).expect("the document");
    let build = |source: &str| Machine::build(&mut Checkpoints::new(&cfg), source, &doc, &cfg, false);
    // Twice: the second run is served the packages the first one read, as the cut run is.
    build(&source);
    let (whole, empty) = (build(&source), build(&text(0)));
    assert!(!whole.stopped(), "{:?}", whole.limits);
    // Checkpoints a few lines apart, and a cut in the body's last quarter.
    let body = whole.steps - empty.steps;
    let mut cfg = cfg.clone();
    cfg.limits.checkpoint_steps = body / 16;
    let mut first = Checkpoints::from_disk(&cfg, &doc);
    RUN_CUT.set(1);
    RUN_CUT_AFTER.set(whole.steps - body / 4);
    let cut = Machine::build(&mut first, &source, &doc, &cfg, false);
    RUN_CUT.set(0);
    RUN_CUT_AFTER.set(0);
    assert!(cut.stopped(), "{:?}", cut.limits);
    first.to_disk(&doc);
    assert_eq!(checkpoint_files(&dir).len(), 1, "a cut run's checkpoints");
    let mut next = Checkpoints::from_disk(&cfg, &doc);
    let end = Machine::build(&mut next, &source, &doc, &cfg, false);
    let (ran, all) = next.ran;
    assert!(!end.stopped(), "{:?}", end.limits);
    let line = next.resumed.as_ref().map_or(0, |at| at.1 as usize);
    assert!(line > lines / 2 && ran < body, "ran {ran} of {all} steps (body {body}) from line {line}");
    // A resumed run's `Env` differs from a whole run's in its bookkeeping, in one process too.
    let part = differs_unordered(&whole, &end);
    assert!(matches!(part, None | Some("env")), "the run in two processes differs from the run in one: {part:?}");
    let again = Machine::build(&mut first, &source, &doc, &cfg, false);
    assert_eq!(differs_unordered(&again, &end), None, "resumed from disk differs from resumed in the process");
    assert_eq!(counts(&again), counts(&end), "what --stats counts, against a resume in the process");
    assert_eq!(counts(&whole), counts(&end), "what --stats counts");
    let _ = std::fs::remove_dir_all(&dir);
}

/// One cache file per document: runs of its edited text, and a run under
/// another setting, replace the entry, and the listing names the document.
/// Before, each text and setting left its own file behind for good.
#[test]
fn an_edited_document_keeps_one_entry() {
    if !installed() {
        return;
    }
    let dir = project("one-entry");
    let cfg = config(&dir);
    let doc = dir.join("doc.tex");
    let text = |word: &str| format!("\\documentclass{{article}}\\begin{{document}}{word}\\end{{document}}\n");
    for word in ["one", "two", "three"] {
        assert!(!served(&analyze(&doc, &text(word), &cfg)));
    }
    let other = Config { record_arguments: !cfg.record_arguments, ..cfg.clone() };
    assert!(!served(&analyze(&doc, &text("three"), &other)));
    assert!(served(&analyze(&doc, &text("three"), &other)));
    let stored = satex::caches::document::stored(&dir.join("cache"));
    let documents: Vec<_> = stored.iter().map(|(document, ..)| document.clone()).collect();
    assert_eq!(documents, [Some(std::path::absolute(&doc).expect("a path"))]);
    let name = stored[0].1.file_name().expect("a file").to_string_lossy().into_owned();
    assert!(name.starts_with("document-doc.tex-"), "{name}");
    // A second document gets its own.
    analyze(&dir.join("more.tex"), &text("four"), &cfg);
    assert_eq!(satex::caches::document::stored(&dir.join("cache")).len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

/// `--stats` measures a run, so it is never served. Intuition: it still starts from the files
/// the last build left, as an edit does, so an unchanged document takes one run whose files are
/// what it read, with the findings of a build from nothing. The bug it pins: `--stats` turned the
/// document cache off, so every call built from an empty `.aux` and took two runs (4.9 s for a
/// tagged document where one run takes 3 s).
#[test]
fn stats_builds_from_the_last_builds_files() {
    if !installed() {
        return;
    }
    let dir = project("stats");
    let doc = dir.join("doc.tex");
    std::fs::write(
        &doc,
        "\\documentclass{article}\\begin{document}\\section{A}\\label{a}See \\ref{a}.\\end{document}\n",
    )
    .expect("the document");
    let lint = || {
        let out = crate::support::satex()
            .args(["-v", "--stats", "-f", "doc.tex", "lint", "--format", "json"])
            .current_dir(&dir)
            .stdin(std::process::Stdio::null())
            .output()
            .expect("satex runs");
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        (out.stdout, err.lines().filter(|l| l.contains("build run")).count())
    };
    let (cold, cold_runs) = lint();
    assert!(cold_runs > 1, "the label needs a second run from nothing: {cold_runs}");
    let (warm, warm_runs) = lint();
    assert_eq!(warm_runs, 1, "a run that writes what it read ends the build");
    assert_eq!(String::from_utf8_lossy(&warm), String::from_utf8_lossy(&cold), "differs from a build from nothing");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Intuition: a cache keeps what its key decides. `limits.nesting` is in the key, so a run it
/// cut is the same run everywhere and is stored. Where the Rust stack ends depends on the
/// build's frames, so a run `limits.stack` cut is not stored: a build with smaller frames reads
/// the document itself.
/// Pins: kernel and document caches kept what a test thread's stack cut, and later tests in the
/// same process read that widened state (order-dependent reds on TeX Live 2019 and 2022).
#[test]
fn a_run_the_stack_cut_is_not_stored() {
    if !installed() {
        return;
    }
    let dir = project("stack-cut");
    let mut cfg = config(&dir);
    let doc = dir.join("doc.tex");
    // a register number read as a register's value, nested: a quantity inside a quantity
    let deep = format!("\\count0={}0\\relax\n\\bye\n", "\\count".repeat(5000));
    let first = analyze(&doc, &deep, &cfg);
    assert!(first.facts.diagnostics.iter().any(|d| d.code == "nesting-widened"), "limits.nesting did not cut");
    assert!(served(&analyze(&doc, &deep, &cfg)), "a run limits.nesting cut was not stored");
    // a stack whose quarter holds a few levels
    cfg.limits.stack = bytesize::ByteSize::kib(256);
    let other = dir.join("other.tex");
    let first = analyze(&other, &deep, &cfg);
    assert!(first.limits.iter().any(|l| l.key == "stack"), "limits.stack did not cut");
    assert!(!served(&analyze(&other, &deep, &cfg)), "a stack-cut run was served from the cache");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Intuition: a build's report is the run of its last inputs. A build that ends after 1, 2
/// or 3 runs shows what one fresh run shows that starts from the files the build left, with
/// no checkpoint, rejoin or kept effect of an earlier run. Pinned for lean build runs (runs
/// that only make build files): the shown run may then be run again whole, which is sound
/// only where this holds.
#[test]
fn a_builds_report_is_a_fresh_run_of_its_last_files() {
    if !installed() {
        return;
    }
    let dir = project("last-files");
    let mut cfg = config(&dir);
    cfg.cache.document = false;
    let doc = dir.join("doc.tex");
    // `\stage` counts up to `cap` through the `.aux`: each step is one more run.
    let staged = |cap: u32| {
        format!(
            "\\documentclass{{article}}\\providecommand\\stage{{0}}\\makeatletter\
             \\AtEndDocument{{\\immediate\\write\\@auxout{{\\gdef\\string\\stage{{\\ifnum\\stage<{cap} \
             \\the\\numexpr\\stage+1\\relax\\else{cap}\\fi}}}}}}\\makeatother\
             \\begin{{document}}\\section{{A}}\\label{{a}}Stage \\stage, see \\ref{{a}}.\\end{{document}}\n"
        )
    };
    let nofiles = "\\documentclass{article}\\nofiles\\begin{document}Text.\\end{document}\n".to_string();
    for (source, runs) in [(nofiles, 1), (staged(1), 2), (staged(2), 3)] {
        std::fs::write(&doc, &source).expect("the document");
        // On warm package caches, as the fresh run below reads them.
        Machine::analyze_build(&source, Some(&doc), &cfg);
        let built = Machine::analyze_build(&source, Some(&doc), &cfg);
        assert_eq!(built.build_runs, runs, "{source}");
        assert!(!built.stopped(), "{:?}", built.limits);
        for (at, text) in &built.build_files {
            satex::project::overlay::set(at, text.clone());
        }
        let mut once = cfg.clone();
        once.limits.build_runs = 1;
        let mut checkpoints = satex::analysis::machine::Checkpoints::new(&once);
        let mut fresh = Machine::build(&mut checkpoints, &source, &doc, &once, false);
        for (at, _) in &built.build_files {
            satex::project::overlay::remove(at);
        }
        fresh.build_runs = built.build_runs;
        fresh.written_runs.clone_from(&built.written_runs);
        assert_eq!(
            differs_unordered(&built, &fresh),
            None,
            "{runs} runs: the report is no fresh run of the last files"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
