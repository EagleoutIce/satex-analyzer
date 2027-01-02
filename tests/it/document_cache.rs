use satex::analysis::facts::Code;
use std::path::{Path, PathBuf};

use crate::support::installed;
use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Cache, Clock, Config};

fn project(name: &str) -> PathBuf {
    let dir = crate::support::tmp_root().join(format!("satex-document-cache-{name}-{}", std::process::id()));
    crate::support::scratch_dir(dir)
}

fn config(dir: &Path) -> Config {
    _ = satex::caches::document::JUDGE.set(satex::lsp::output_fresh);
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

fn differs(a: &Analysis, b: &Analysis) -> Option<&'static str> {
    facts(a).into_iter().zip(facts(b)).find(|(x, y)| x != y).map(|(x, _)| x.0)
}

fn named(x: &Analysis, t: &impl serde::Serialize) -> Vec<u8> {
    use satex::engine::tex::codec::{self, Mode};
    let files = x.files.iter().map(|f| std::rc::Rc::from(f.path.as_str())).collect();
    let mode = Mode::Hash { names: x.interner.names(), files, own: Vec::new(), seen: Vec::new() };
    codec::with(mode, || postcard::to_allocvec(t).expect("encodable")).0
}

/// Each name with its binding, in the order of the bytes: two runs number their names, and share their values, each in
/// its own way.
fn env_named(x: &Analysis, env: &satex::engine::env::Env) -> (Vec<Vec<u8>>, String) {
    let bindings = env;
    let mut env = serde_json::to_value(env).expect("encodable");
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
            Some(named(x, &(s, bindings.slot(s)?, at(&level, i), at(&stamp, i), at(&trailed, i))))
        })
        .collect();
    bound.sort_unstable();
    (bound, env.to_string())
}

fn facts_named(x: &Analysis) -> Vec<(&'static str, Vec<u8>)> {
    let preamble = x.preamble.as_ref().map(|start| (env_named(x, &start.0), &start.1));
    vec![
        ("facts", named(x, &x.facts)),
        ("graph", named(x, &x.graph)),
        (
            "calls",
            named(
                x,
                &[&x.calls, &x.observed].map(|g| {
                    let mut edges: Vec<(&str, &str)> =
                        g.edges().map(|(a, b)| (x.interner.name(a), x.interner.name(b))).collect();
                    let mut nodes: Vec<&str> = g.names().map(|n| x.interner.name(n)).collect();
                    edges.sort_unstable();
                    nodes.sort_unstable();
                    (nodes, edges)
                }),
            ),
        ),
        ("files", named(x, &x.files)),
        ("env", named(x, &(env_named(x, &x.env), &x.catcodes, preamble))),
        ("rest", named(x, &(&x.fonts, &x.font_states, &x.metadata, &x.written, x.steps))),
    ]
}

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
            sorted(std::mem::take(&mut facts.spaces).iter()),
            sorted(std::mem::take(&mut facts.overfull)),
        );
        (maps, x)
    };
    let ((maps_a, a), (maps_b, b)) = (split(a), split(b));
    if maps_a != maps_b {
        return Some("the maps of facts");
    }
    let bytes = |x: &Analysis| postcard::to_allocvec(&(&x.env, &x.catcodes, &x.preamble)).expect("encodable");
    let env = |x: &Analysis| serde_json::to_value((&x.env, &x.catcodes, &x.preamble)).expect("encodable");
    let by_name = |x: &Analysis| facts_named(x).into_iter().find(|(name, _)| *name == "env").map(|(_, b)| b);
    if bytes(&a) != bytes(&b) && by_name(&a) != by_name(&b) && env(&a) != env(&b) {
        return Some("env");
    }
    let multiset = |(name, mut bytes): (&'static str, Vec<u8>)| {
        if matches!(name, "graph" | "calls") {
            bytes.sort_unstable();
        }
        (name, bytes)
    };
    let ordered =
        |x: &Analysis| facts_named(x).into_iter().filter(|(name, _)| *name != "env").map(multiset).collect::<Vec<_>>();
    let found = ordered(&a).into_iter().zip(ordered(&b)).find(|(x, y)| x != y).map(|(x, _)| x.0);
    if found == Some("facts") {
        let (ja, jb) = (serde_json::to_value(&a.facts).ok()?, serde_json::to_value(&b.facts).ok()?);
        let field = ja.as_object()?.iter().find(|(k, v)| jb.get(k.as_str()) != Some(v)).map(|(k, _)| k.clone());
        return field.map(|f| &*Box::leak(format!("facts.{f}").into_boxed_str()));
    }
    found
}

#[test]
fn every_example_is_served_unchanged() {
    if !installed() {
        return;
    }
    let examples = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("doc/site/examples");
    let dir = project("examples");
    let mut cfg = config(&dir);
    cfg.load.packages = false;
    let paths = std::fs::read_dir(&examples).expect("the examples").flatten().map(|e| e.path());
    let paths: Vec<_> = paths.filter(|p| p.extension().is_some_and(|e| e == "tex")).collect();
    assert!(!paths.is_empty(), "no example in {}", examples.display());
    for path in paths {
        let source = std::fs::read_to_string(&path).expect("an example");
        let cold = Machine::analyze(&source, Some(&path), &cfg);
        let warm = Machine::analyze(&source, Some(&path), &cfg);
        assert!(served(&warm), "{}: not served: {:?}", path.display(), warm.package_caches);
        assert_eq!(differs(&cold, &warm), None, "{}: served facts differ", path.display());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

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

#[test]
fn reports_share_one_run_and_an_analysis_setting_does_not() {
    if !installed() {
        return;
    }
    let dir = project("key");
    let doc = dir.join("doc.tex");
    let source = "\\documentclass{article}\\begin{document}\\section{A}\\end{document}\n";
    let cfg = config(&dir);
    assert!(!served(&analyze(&doc, source, &cfg)), "the first run stores");
    let with = |edit: fn(&mut Config)| {
        let mut c = cfg.clone();
        edit(&mut c);
        served(&analyze(&doc, source, &c))
    };
    assert!(with(|c| c.verbose = 2), "-vv is served from the plain run");
    assert!(with(|c| c.timings = true), "--stats is served from the stored run");
    assert!(served(&analyze(&doc, source, &cfg)), "plain is still served after both");
    assert!(!with(|c| c.pretex = "\\def\\x{}".into()), "an analysis setting misses");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_served_document_names_no_kernel_as_built() {
    let dir = project("kernel-said");
    let kernel = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\def\\one#1{(#1)}\n";
    std::fs::write(dir.join("plain.tex"), kernel).expect("plain.tex");
    let mut cfg = Config { kernel: Some(satex::plugins::Kernel::Plain), ..crate::support::config() };
    (cfg.cache.dir, cfg.cache.document) = (Some(dir.join("cache")), true);
    let report = || analyze(&dir.join("doc.tex"), "\\one{x}\n\\end\n", &cfg).cache_report();
    let first = report();
    assert!(first.iter().any(|l| l.contains("kernel") && l.contains("rebuilt")), "{first:?}");
    let second = report();
    assert!(second.contains(&"cache document: reused".to_string()), "{second:?}");
    assert!(!second.iter().any(|l| l.contains("rebuilt") || l.contains("package segments")), "{second:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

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

#[test]
fn a_touched_file_whose_date_was_read_is_read_again() {
    if !installed() {
        return;
    }
    let dir = project("dated");
    let cfg = config(&dir);
    let doc = dir.join("doc.tex");
    let source = "\\documentclass{article}\\begin{document}\
        \\ifnum\\pdfstrcmp{\\pdffilemoddate{a.eps}}{\\pdffilemoddate{b.pdf}}>0 \\def\\newer{}\\else\\def\\older{}\\fi\
        \\end{document}\n";
    let defined = |a: &Analysis, name: &str| a.facts.defs.iter().any(|d| a.interner.name(d.name) == name);
    let day = std::time::Duration::from_secs(24 * 60 * 60);
    let now = std::time::SystemTime::now();
    let at = |file: &str, time| {
        std::fs::File::options().write(true).open(dir.join(file)).unwrap().set_modified(time).unwrap();
    };
    for file in ["a.eps", "b.pdf"] {
        std::fs::write(dir.join(file), "%!\n").expect(file);
    }
    at("a.eps", now - 3 * day);
    at("b.pdf", now - 2 * day);
    assert!(defined(&analyze(&doc, source, &cfg), "older"));
    let again = analyze(&doc, source, &cfg);
    assert!(served(&again) && defined(&again, "older"));
    at("a.eps", now - day);
    let touched = analyze(&doc, source, &cfg);
    assert!(!served(&touched) && defined(&touched, "newer") && !defined(&touched, "older"));
    let _ = std::fs::remove_dir_all(&dir);
}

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
    crate::support::seed_kernel(&off);
    assert!(analyze(&doc, source, &off).forks > 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_beside_the_document_drops_its_runs_only_where_a_run_takes_it() {
    if !installed() {
        return;
    }
    let bib = "@misc{k, title={T}, author={A}, year={2000}}\n";
    let formatted = "%&own\n\\begin{document}\nx\n\\end{document}\n";
    let plain = "\\documentclass{article}\n\\begin{document}\nx\n\n\\cite{k}\\bibliography{refs}\n\\end{document}\n";
    let sub = "\\documentclass{article}\n\\begin{document}\ny\n\\end{document}\n";
    let cases = [
        ("other", plain, "other.tex", sub, true),
        ("chapter", plain, "parts/chapter.tex", "Text.\n", true),
        ("package", plain, "parts/a.sty", "\\def\\a{}\n", true),
        // satex's own folder is no part of the project, whatever it is named like
        ("cached", plain, "cache/index/refs.bib", bib, true),
        ("database", plain, "parts/refs.bib", bib, false),
        ("engine", plain, "latexmkrc", "$pdf_mode = 4;\n", false),
        ("format", formatted, "parts/own.tex", "\\documentclass{article}\n\\endofdump\n", false),
    ];
    for (name, source, came, text, stands) in cases {
        let dir = project(&format!("beside-{name}"));
        std::fs::write(dir.join("satex.yaml"), "project:\n  depth: 8\n").unwrap();
        let cfg = config(&dir);
        let doc = dir.join("doc.tex");
        let put = |text: &str| {
            std::fs::create_dir_all(dir.join(came).parent().unwrap()).unwrap();
            std::fs::write(dir.join(came), text).unwrap();
        };
        put("");
        std::fs::remove_file(dir.join(came)).unwrap();
        assert!(!served(&analyze(&doc, source, &cfg)), "{name}: a first run");
        let mut kept = satex::analysis::machine::Checkpoints::new(&cfg);
        kept.analyze(source, &doc);
        put(text);
        let second = analyze(&doc, source, &cfg);
        assert_eq!(served(&second), stands, "{name}: the stored run");
        let again = kept.analyze(source, &doc);
        assert_eq!(kept.ran.0 == 0, stands, "{name}: the states kept in the process ran {:?}", kept.ran);
        let listed = |a: &Analysis| format!("{:?}", a.plugins.discovery);
        assert_eq!(listed(&second), listed(&again), "{name}");
        let shown = !came.starts_with("cache/");
        assert_eq!(listed(&second).contains(came), shown, "{name}: the files there are now");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn stats_name_the_limit_that_ended_a_build_between_two_runs() {
    if !installed() {
        return;
    }
    let dir = project("stopped-stats");
    let mut cfg = config(&dir);
    cfg.cache.document = false;
    // The cut needs a limit to report: an hour never ends a test's run.
    cfg.limits.seconds = 3600;
    let doc = dir.join("doc.tex");
    let source = "\\documentclass{article}\\begin{document}\\tableofcontents\\section{A}\\label{a}\
        See \\ref{a}.\\end{document}\n";
    let stats = |a: &Analysis| -> serde_json::Value {
        serde_json::from_str(&satex::cli::render::stats_json(a, std::time::Duration::ZERO, 0)).expect("statistics")
    };
    let whole = stats(&analyze(&doc, source, &cfg));
    satex::analysis::machine::BUILD_CUT.set(1);
    let cut = stats(&analyze(&doc, source, &cfg));
    satex::analysis::machine::BUILD_CUT.set(0);
    assert!(whole["runs"].as_u64() > Some(1) && whole["stopped"].is_null(), "{whole}");
    assert_eq!(cut["runs"].as_u64(), Some(1), "{cut}");
    assert!(
        cut["stopped"].as_str().is_some_and(|s| s.contains("limits.seconds")),
        "the verdict names its limit: {cut}"
    );
}

#[test]
fn a_build_cut_between_runs_goes_on_in_the_next_process() {
    if !installed() {
        return;
    }
    let dir = project("pending");
    let mut cfg = config(&dir);
    cfg.limits.seconds = 3600;
    let doc = dir.join("doc.tex");
    let source = "\\documentclass{article}\\begin{document}\\tableofcontents\\section{A}\\label{a}\
        See \\ref{a} and \\pageref{z}.\\newpage\\section{B}\\label{z}\\end{document}\n";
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
    let word = analyze(&doc, &text("More."), &cfg);
    assert!(!served(&word) && !word.stopped(), "{:?} {:?}", word.package_caches, word.limits);
    assert_eq!(word.build_runs, 1, "a run that writes what it read ends the build");
    assert_eq!(
        differs_unordered(&analyze(&doc, &text("More."), &fresh), &word),
        None,
        "differs from a build from nothing"
    );
    let label = text("\\section{C}\\label{c} See \\ref{c}.");
    let more = analyze(&doc, &label, &cfg);
    assert!(more.build_runs > 1 && !served(&more), "{} runs", more.build_runs);
    assert_eq!(differs_unordered(&analyze(&doc, &label, &fresh), &more), None, "differs from a build from nothing");
    assert!(served(&analyze(&doc, &label, &cfg)));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A build that never settles leaves joined files. Read by other sources, the join hid what these take turns on.
#[test]
fn an_edit_of_a_build_that_never_settles_finds_the_new_cycle() {
    if !installed() {
        return;
    }
    let dir = project("cycle-edit");
    let cfg = config(&dir);
    let doc = dir.join("doc.tex");
    let fresh = Config { cache: Cache { document: false, ..cfg.cache.clone() }, ..cfg.clone() };
    let of = |package: &str, value: &str, mark: &str| {
        format!(
            "\\documentclass{{article}}{package}\\begin{{document}}\nHere \\ifnum{value}=1 \\newpage\\fi\n\
             There{mark}\n\\end{{document}}\n"
        )
    };
    let counted = of("\\usepackage{refcount}", "\\getpagerefnumber{x}", "\\label{x}");
    let recorded = of("", "\\RefProperty{x}{page}", "\\RecordProperties{x}{page}");
    let settles = of("\\usepackage{refcount}", "0", "\\label{x}");
    let said = |a: &Analysis| satex::queries::xref::unsettled(a).iter().map(|u| u.message()).collect::<Vec<_>>();
    analyze(&doc, &counted, &cfg);
    for text in [&recorded, &counted, &settles, &counted] {
        let edited = analyze(&doc, text, &cfg);
        let nothing = analyze(&doc, text, &fresh);
        assert_eq!(said(&edited), said(&nothing), "{text}");
        assert!(*text != counted || !said(&nothing).is_empty(), "{text}");
        let runs =
            |a: &Analysis| a.written_runs.iter().map(|r| format!("{r:?}")).collect::<std::collections::BTreeSet<_>>();
        assert_eq!(runs(&edited), runs(&nothing), "{text}");
        if *text == recorded {
            assert_eq!(differs_unordered(&nothing, &edited), None, "differs from a build from nothing: {text}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_build_from_joined_files_ends_on_the_run_that_writes_what_they_hold() {
    if !installed() {
        return;
    }
    let dir = project("joined");
    // Seven runs: the last value takes four to come, and the run that reads it exact again must be within the bound.
    let mut cfg = config(&dir);
    (cfg.limits.build_runs, cfg.limits.build_widen_after) = (7, 3);
    let doc = dir.join("doc.tex");
    let swing = r"\providecommand\swing{0}\AtEndDocument{\immediate\write\@auxout{\gdef\string\swing{\ifnum\swing=1 2\else 1\fi}}}";
    let of = |swing: &str, body: &str| {
        format!(
            "\\documentclass{{article}}\\makeatletter{swing}\
            \\providecommand\\qa{{0}}\\providecommand\\qb{{0}}\\providecommand\\qc{{0}}\\providecommand\\qd{{0}}\
            \\AtEndDocument{{\\immediate\\write\\@auxout{{\\gdef\\string\\qa{{1}}}}\
            \\immediate\\write\\@auxout{{\\gdef\\string\\qb{{\\qa}}}}\
            \\immediate\\write\\@auxout{{\\gdef\\string\\qc{{\\the\\numexpr\\qa+\\qb\\relax}}}}\
            \\immediate\\write\\@auxout{{\\gdef\\string\\qd{{\\the\\numexpr\\qb+\\qc\\relax}}}}}}\\makeatother\
            \\begin{{document}}Value \\qd. {body}\\end{{document}}\n"
        )
    };
    let fresh = Config { cache: Cache { document: false, ..cfg.cache.clone() }, ..cfg.clone() };
    let text = |body: &str| of(swing, body);
    let nothing = analyze(&doc, &text(""), &fresh);
    let joined = |a: &Analysis| a.build_files.iter().any(|(_, t)| t.chars().any(satex::engine::tex::written_join));
    assert!(joined(&nothing), "the build ends on a joined line: {:?}", nothing.build_files);
    let settled = analyze(&doc, &of("", ""), &fresh);
    assert!(!joined(&settled) && !settled.stopped(), "{:?} {:?}", settled.build_files, settled.limits);
    assert!(settled.build_files.iter().any(|(_, t)| t.contains("\\qd{3}")), "{:?}", settled.build_files);
    let first = analyze(&doc, &text(""), &cfg);
    let widened = u32::from(cfg.limits.build_widen_after) + 1;
    assert!(first.build_runs > widened, "the third value moves past the widening: {}", first.build_runs);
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

#[test]
fn a_stopped_run_is_served_once_no_cache_is_left_to_build() {
    if !installed() {
        return;
    }
    let dir = project("stopped");
    let mut cfg = config(&dir);
    let doc = dir.join("doc.tex");
    let source = "\\documentclass{article}\\begin{document}\\section{A}one two three\\end{document}\n";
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

#[test]
fn checkpoints_on_disk_are_not_resumed_under_another_texinputs() {
    if !installed() {
        return;
    }
    let dir = project("texinputs");
    for (folder, text) in [("a", "\\newcommand\\who{A}\n"), ("b", "\\newcommand\\whob{B}\n")] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
        std::fs::write(dir.join(folder).join("who.tex"), text).unwrap();
    }
    let doc = "\\documentclass{article}\n\\input{who}\n\\begin{document}\n\\who\n\nText.\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), doc).unwrap();
    let undefined = |folder: &str| {
        let out = crate::support::satex()
            .args(["lint", "-f", "main.tex", "--set", "limits.checkpoint_disk_steps=0"])
            .env("TEXINPUTS", format!("{}:", dir.join(folder).display()))
            .current_dir(&dir)
            .output()
            .expect("satex runs");
        String::from_utf8_lossy(&out.stdout).contains("`\\who` is undefined")
    };
    assert_eq!([undefined("a"), undefined("b"), undefined("a")], [false, true, false]);
    let _ = std::fs::remove_dir_all(dir);
}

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

fn counts(a: &Analysis) -> Vec<u64> {
    let found = |s| a.facts.diagnostics.iter().filter(|d| d.severity == s).map(|d| u64::from(d.count)).sum::<u64>();
    use satex::analysis::facts::Severity::{Assumption, Imprecision, Info, Unsupported, Warning};
    let sizes = [a.files.len(), a.facts.defs.len(), a.facts.expansions.len(), a.graph.len(), a.graph.edge_count()];
    let mut all = vec![a.lines, a.steps, a.forks, u64::from(a.build_runs), a.peak_paths as u64, a.limits.len() as u64];
    all.extend(sizes.map(|n| n as u64));
    all.extend([Info, Warning, Imprecision, Unsupported, Assumption].map(found));
    all
}

#[test]
fn a_cut_run_goes_on_from_its_last_checkpoint_in_the_next_process() {
    use satex::analysis::machine::{Checkpoints, RUN_CUT, RUN_CUT_AFTER};
    if !installed() {
        return;
    }
    let dir = project("cut-resume");
    let mut cfg = config(&dir);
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
    build(&source);
    let (whole, empty) = (build(&source), build(&text(0)));
    assert!(!whole.stopped(), "{:?}", whole.limits);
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
    first.to_disk(&doc, satex::analysis::machine::Packing::Fast);
    assert_eq!(checkpoint_files(&dir).len(), 1, "a cut run's checkpoints");
    let mut next = Checkpoints::from_disk(&cfg, &doc);
    let end = Machine::build(&mut next, &source, &doc, &cfg, false);
    let (ran, all) = next.ran;
    assert!(!end.stopped(), "{:?}", end.limits);
    let line = next.resumed.as_ref().map_or(0, |at| at.1 as usize);
    assert!(line > lines / 2 && ran < body, "ran {ran} of {all} steps (body {body}) from line {line}");
    let part = differs_unordered(&whole, &end);
    assert!(matches!(part, None | Some("env")), "the run in two processes differs from the run in one: {part:?}");
    let again = Machine::build(&mut first, &source, &doc, &cfg, false);
    assert_eq!(differs_unordered(&again, &end), None, "resumed from disk differs from resumed in the process");
    assert_eq!(counts(&again), counts(&end), "what --stats counts, against a resume in the process");
    assert_eq!(counts(&whole), counts(&end), "what --stats counts");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The state itself is on no disk, but its runs give it again.
#[test]
fn an_edit_goes_on_from_a_checkpoint_with_a_lua_state_in_the_next_process() {
    use satex::analysis::machine::Checkpoints;
    if !installed() {
        return;
    }
    let dir = project("lua-resume");
    let mut cfg = config(&dir);
    cfg.engine = Some(satex::project::config::Engine::LuaTeX);
    (cfg.limits.seconds, cfg.limits.build_runs) = (3600, 1);
    crate::support::seed_kernel(&cfg);
    let doc = dir.join("doc.tex");
    let line = "\\directlua{n = n + 1}\\loop\\advance\\count255 1 \\ifnum\\count255<\\numexpr\\count255/7*7+3\\relax\\repeat three\\par\n";
    let text = |last: &str| {
        format!(
            "\\documentclass{{article}}\n\\directlua{{n = 1 t = {{size = 7}}}}\n\\begin{{document}}\n{}{last}\n\
             \\directlua{{token.set_macro('seen', n .. '-' .. t.size, 'global')}}\n\\end{{document}}\n",
            line.repeat(40)
        )
    };
    fn build<'a>(checkpoints: &mut Checkpoints<'a>, source: &str, cfg: &'a Config, doc: &std::path::Path) -> Analysis {
        std::fs::write(doc, source).expect("the document");
        let run = Machine::build(checkpoints, source, doc, cfg, false);
        assert!(!run.stopped(), "{:?}", run.limits);
        run
    }
    let steps = build(&mut Checkpoints::new(&cfg), &text("one"), &cfg, &doc).steps;
    cfg.limits.checkpoint_steps = steps / 64;
    let mut first = Checkpoints::from_disk(&cfg, &doc);
    build(&mut first, &text("one"), &cfg, &doc);
    first.to_disk(&doc, satex::analysis::machine::Packing::Fast);
    let mut next = Checkpoints::from_disk(&cfg, &doc);
    let resumed = build(&mut next, &text("other"), &cfg, &doc);
    let (ran, all) = next.ran;
    let at = next.resumed.as_ref().map_or(0, |at| at.1);
    assert!(at > 20 && ran < all / 2, "ran {ran} of {all} steps from line {at}");
    let whole = build(&mut Checkpoints::new(&cfg), &text("other"), &cfg, &doc);
    let seen = |a: &Analysis| {
        let sym = a.interner.lookup("seen")?;
        let meaning = a.env.meaning(sym);
        let chars = meaning.as_macro()?.replacement_text.iter().filter_map(|t| match t.tok {
            satex::engine::tex::Tok::Chr(c, _) => Some(c),
            _ => None,
        });
        Some(chars.collect::<String>())
    };
    assert_eq!(seen(&whole).as_deref(), Some("41-7"));
    assert_eq!(seen(&resumed), seen(&whole));
    assert!(matches!(differs_unordered(&whole, &resumed), None | Some("env")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The end of a run with Lua is stored, so an edit runs only up to where both runs meet. An edit that changes the Lua
/// state runs on to what reads it.
#[test]
fn an_edit_of_a_lua_document_goes_on_from_the_stored_end() {
    use satex::analysis::machine::Checkpoints;
    if !installed() {
        return;
    }
    let dir = project("lua-end");
    let mut cfg = config(&dir);
    cfg.engine = Some(satex::project::config::Engine::LuaTeX);
    (cfg.limits.seconds, cfg.limits.build_runs, cfg.limits.checkpoint_steps) = (3600, 1, 1000);
    crate::support::seed_kernel(&cfg);
    let doc = dir.join("doc.tex");
    let filler = "\\loop\\advance\\count255 1 \\ifnum\\count255<\\numexpr\\count255/7*7+3\\relax\\repeat words\\par\n"
        .repeat(40);
    let text = |edited: &str| {
        format!(
            "\\documentclass{{article}}\n\\directlua{{n = 1}}\n\\begin{{document}}\n{filler}{edited}\\par\n{filler}\
             \\directlua{{token.set_macro('seen', n, 'global')}}\n\\edef\\got{{\\seen}}\n\\end{{document}}\n"
        )
    };
    fn build<'a>(checkpoints: &mut Checkpoints<'a>, source: &str, cfg: &'a Config, doc: &Path) -> String {
        std::fs::write(doc, source).expect("the document");
        crate::support::body(&Machine::build(checkpoints, source, doc, cfg, false), "got")
    }
    for (edited, seen, spliced) in [("two", "1", true), ("\\directlua{n = 2}", "2", false)] {
        let mut first = Checkpoints::from_disk(&cfg, &doc);
        build(&mut first, &text("one"), &cfg, &doc);
        first.to_disk(&doc, satex::analysis::machine::Packing::Fast);
        let mut next = Checkpoints::from_disk(&cfg, &doc);
        assert_eq!(build(&mut next, &text(edited), &cfg, &doc), seen);
        assert_eq!(next.converged.is_some(), spliced, "{edited}: {:?} of the steps", next.ran);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A stretch taken over from the last run brings its file lookups: a package that lands later runs it again.
#[test]
fn an_edit_keeps_the_lookups_of_what_it_does_not_run_again() {
    use satex::analysis::machine::Checkpoints;
    if !installed() {
        return;
    }
    let dir = project("late-lookup");
    let tree = dir.join("texmf");
    let at = tree.join("tex/latex/own");
    std::fs::create_dir_all(&at).expect("the tree");
    let land = |name: &str, names: &str| {
        std::fs::write(at.join(name), "\\relax\n").expect("a file of the tree");
        std::fs::write(tree.join("ls-R"), format!("./tex/latex/own:\n{names}")).expect("ls-R");
    };
    land("own.tex", "own.tex\n");
    let (mut cfg, doc) = (config(&dir), dir.join("doc.tex"));
    let roots = analyze(&doc, "\\relax\n", &cfg).distribution.roots.clone();
    cfg.texmf.roots = std::iter::once(tree.clone()).chain(roots).collect();
    (cfg.limits.seconds, cfg.limits.build_runs, cfg.limits.checkpoint_steps) = (3600, 1, 1000);
    crate::support::seed_kernel(&cfg);
    let filler = "\\loop\\advance\\count255 1 \\ifnum\\count255<\\numexpr\\count255/7*7+3\\relax\\repeat words\\par\n"
        .repeat(40);
    let text = |edited: &str| {
        format!(
            "\\documentclass{{article}}\n\\begin{{document}}\n{filler}{edited}\\par\n{filler}\
             \\InputIfFileExists{{late.tex}}{{}}{{}}\n{filler}\\end{{document}}\n"
        )
    };
    let mut checkpoints = Checkpoints::new(&cfg);
    for (edited, spliced) in [("one", false), ("two", true)] {
        let source = text(edited);
        std::fs::write(&doc, &source).expect("the document");
        Machine::build(&mut checkpoints, &source, &doc, &cfg, false);
        assert_eq!(checkpoints.converged.is_some(), spliced, "{edited}: {:?} of the steps", checkpoints.ran);
    }
    assert!(checkpoints.outside_changed(), "nothing changed, so the run stands");
    land("late.tex", "own.tex\nlate.tex\n");
    assert!(!checkpoints.outside_changed(), "the run missed a file that is there now");
    let _ = std::fs::remove_dir_all(&dir);
}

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
    assert!(served(&analyze(&doc, &text("three"), &cfg)));
    let stored = satex::caches::document::stored(&dir.join("cache"));
    let documents: Vec<_> = stored.iter().map(|(document, ..)| document.clone()).collect();
    let path = std::path::absolute(&doc).expect("a path");
    assert_eq!(documents, [Some(path.clone()), Some(path)]);
    let name = stored[0].1.file_name().expect("a file").to_string_lossy().into_owned();
    assert!(name.starts_with("document-doc.tex-"), "{name}");
    analyze(&dir.join("more.tex"), &text("four"), &cfg);
    assert_eq!(satex::caches::document::stored(&dir.join("cache")).len(), 3);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stats_is_served_from_the_stored_run() {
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
    assert_eq!(warm_runs, 0, "the stored run is served");
    assert_eq!(String::from_utf8_lossy(&warm), String::from_utf8_lossy(&cold), "differs from a build from nothing");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_run_the_stack_cut_is_not_stored() {
    if !installed() {
        return;
    }
    let dir = project("stack-cut");
    let mut cfg = config(&dir);
    let doc = dir.join("doc.tex");
    let deep = format!("\\count0={}0\\relax\n\\bye\n", "\\count".repeat(5000));
    let first = analyze(&doc, &deep, &cfg);
    assert!(first.facts.diagnostics.iter().any(|d| d.code == Code::NestingWidened), "limits.nesting did not cut");
    assert!(served(&analyze(&doc, &deep, &cfg)), "a run limits.nesting cut was not stored");
    cfg.limits.stack = bytesize::ByteSize::kib(256);
    let other = dir.join("other.tex");
    let first = analyze(&other, &deep, &cfg);
    assert!(first.limits.iter().any(|l| l.key == "stack"), "limits.stack did not cut");
    assert!(!served(&analyze(&other, &deep, &cfg)), "a stack-cut run was served from the cache");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_builds_report_is_a_fresh_run_of_its_last_files() {
    if !installed() {
        return;
    }
    let dir = project("last-files");
    let mut cfg = config(&dir);
    (cfg.limits.build_runs, cfg.limits.build_widen_after) = (5, 3);
    cfg.cache.document = false;
    let doc = dir.join("doc.tex");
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

fn graph_by_name(x: &Analysis) -> (Vec<String>, Vec<String>, Vec<String>) {
    use satex::engine::env::NodeId;
    let g = &x.graph;
    let of = |v: NodeId| {
        let v = g.vertex(v).expect("a vertex");
        let file = x.files.get(v.span.file as usize).map_or("", |f| f.path.as_str());
        format!("{} {:?} {file}:{}:{}", x.interner.name(v.name), v.tag, v.span.line, v.span.col)
    };
    let all = || (0..g.len()).map(NodeId::at);
    let mut edges: Vec<String> = all()
        .flat_map(|v| g.outgoing(v).iter().map(move |e| (v, *e)))
        .map(|(v, (to, kind))| format!("{} {kind:?} {}", of(v), of(to)))
        .collect();
    let mut makers: Vec<String> = all().filter_map(|v| Some(format!("{} by {}", of(v), of(g.maker(v)?)))).collect();
    let mut counts: Vec<String> = g.definitions().map(|(s, n)| format!("{} {n}", x.interner.name(s))).collect();
    [&mut edges, &mut makers, &mut counts].into_iter().for_each(|t| t.sort_unstable());
    (edges, makers, counts)
}

#[test]
fn a_stored_graph_says_what_a_fresh_runs_does_under_other_numbers() {
    if !installed() {
        return;
    }
    let dir = project("graph-numbers");
    let mut cfg = config(&dir);
    cfg.limits.seconds = 3600;
    let doc = dir.join("doc.tex");
    let source = "\\documentclass{article}\\providecommand\\stage{0}\\makeatletter\
        \\AtEndDocument{\\immediate\\write\\@auxout{\\gdef\\string\\stage{\\ifnum\\stage<1 \
        \\the\\numexpr\\stage+1\\relax\\else1\\fi}}}\\makeatother\n\
        \\begin{document}\n\\newcommand\\often{\\def\\scratch{x}}\\newcommand\\make{\\def\\made{y}}\n\
        \\often\\often\\often\\often\\often\\often\\often\\often\\often\\often\\often\\often\\often\\often\\often\\often\\often\
        \\make\\make\n\\section{A}\\label{a}Stage \\stage, see \\ref{a} \\scratch \\made\n\\end{document}\n";
    let uncached = Config { cache: Cache { document: false, ..cfg.cache.clone() }, ..cfg.clone() };
    analyze(&doc, source, &uncached);
    let rerun = analyze(&doc, source, &uncached);
    satex::analysis::machine::BUILD_CUT.set(1);
    let cut = analyze(&doc, source, &cfg);
    satex::analysis::machine::BUILD_CUT.set(0);
    assert!(cut.build_pending.is_some(), "{:?}", cut.limits);
    let resumed = analyze(&doc, source, &cfg);
    let stored = analyze(&doc, source, &cfg);
    assert!(!served(&resumed) && served(&stored), "{:?}", stored.package_caches);
    for (at, text) in &rerun.build_files {
        satex::project::overlay::set(at, text.clone());
    }
    let mut once = uncached.clone();
    once.limits.build_runs = 1;
    let fresh = Machine::build(&mut satex::analysis::machine::Checkpoints::new(&once), source, &doc, &once, false);
    for (at, _) in &rerun.build_files {
        satex::project::overlay::remove(at);
    }
    let moved = |run: &Analysis| {
        fresh.graph.definitions().filter(|(s, _)| run.interner.lookup(fresh.interner.name(*s)) != Some(*s)).count()
    };
    let moved = [&rerun, &resumed, &stored].map(moved);
    assert!(moved.iter().any(|n| *n > 0), "every run numbers the defined names alike");
    let expected = graph_by_name(&fresh);
    assert!(expected.2.contains(&"scratch 17".to_string()), "{:?}", expected.2);
    for (what, run) in [("rerun", &rerun), ("resumed", &resumed), ("served", &stored)] {
        let got = graph_by_name(run);
        assert!(got.0 == expected.0, "{what}: edges");
        assert!(got.1 == expected.1, "{what}: makers");
        assert!(got.2 == expected.2, "{what}: counts");
        assert!(
            sorted_bytes(named(run, &run.graph)) == sorted_bytes(named(&fresh, &fresh.graph)),
            "{what}: written by name"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn sorted_bytes(mut bytes: Vec<u8>) -> Vec<u8> {
    bytes.sort_unstable();
    bytes
}

fn after_edit(dir: &Path, cfg: &Config, edit: impl Fn(&str) -> String) -> (bool, Analysis) {
    let doc = dir.join("doc.tex");
    let source = std::fs::read_to_string(&doc).expect("the document");
    let edited = analyze(&doc, &edit(&source), cfg);
    (served(&edited), edited)
}

/// tex.web § 354: TeX drops the rest of a commented line unread, so any text may stand there.
#[test]
fn an_edit_inside_a_comment_serves_the_stored_run() {
    if !installed() {
        return;
    }
    let dir = project("comment-edit");
    let cfg = config(&dir);
    let doc = dir.join("doc.tex");
    std::fs::write(dir.join("part.tex"), "Input text. % note in the input\nMore.\n").expect("part.tex");
    let source = "% !TeX program = pdflatex\n\\documentclass{article} % first note\n% class note\n% a line of its own\n\\begin{document}\n\
        \\input{part}\nBody % trailing note\n\\begin{verbatim}\nraw % not a comment\n\\end{verbatim}\n\\end{document}\n";
    let cold = analyze(&doc, source, &cfg);
    let mut text = source.to_string();
    for (from, to) in [("class note", "class note, longer"), ("of its own", "of\tits own"), ("trailing note", "")] {
        text = text.replace(from, to);
        let (hit, run) = after_edit(&dir, &cfg, |_| text.clone());
        assert!(hit, "{from}: not served");
        assert_eq!(run.steps, run.served_steps, "{from}: ran steps");
        assert_eq!(differs(&cold, &run), None, "{from}: facts differ from the first run's");
    }
    std::fs::write(dir.join("part.tex"), "Input text. % another note\nMore.\n").expect("part.tex");
    let (hit, run) = after_edit(&dir, &cfg, |s| s.to_string());
    assert!(hit && differs(&cold, &run).is_none(), "an input's comment");
    std::fs::write(dir.join("part.tex"), "Input text. % another note\nMore text.\n").expect("part.tex");
    let (hit, _) = after_edit(&dir, &cfg, |s| s.to_string());
    assert!(!hit, "a word of the input");
    #[allow(clippy::type_complexity)]
    let cases: [(&str, fn(&str) -> String); 6] = [
        ("a word", |s| s.replace("Body", "Other body")),
        ("a verbatim line", |s| s.replace("raw % not a comment", "raw % not a comment, changed")),
        ("a line added", |s| s.replace("% a line of its own", "% a line of its own\n% another")),
        ("a directive", |s| s.replace("% trailing note", "%\\satex@assert{true}")),
        ("a magic comment", |s| s.replace("program = pdflatex", "program = xelatex")),
        ("the first line", |s| s.replace("program = pdflatex\n", "program = pdflatex \n")),
    ];
    for (what, edit) in cases {
        let (hit, run) = after_edit(&dir, &cfg, edit);
        assert!(!hit, "{what}: served");
        let _ = run;
        analyze(&doc, source, &cfg);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_served_edit_of_a_comment_reports_what_a_fresh_run_does() {
    if !installed() {
        return;
    }
    let dir = project("comment-report");
    let cache = crate::support::own_cache(dir.join("cache"));
    let doc = dir.join("doc.tex");
    let text =
        |note: &str| format!("\\documentclass{{article}}\n\\begin{{document}}\nBody. % {note}\n\\end{{document}}\n");
    let lint = |extra: &[&str]| {
        let out = crate::support::satex()
            .env("SATEX_CACHE", &cache)
            .args(["-v", "-f", "doc.tex", "lint", "--format", "json"])
            .args(extra)
            .current_dir(&dir)
            .stdin(std::process::Stdio::null())
            .output()
            .expect("satex runs");
        (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    std::fs::write(&doc, text("nothing")).expect("the document");
    let (quiet, _) = lint(&[]);
    assert!(!quiet.contains("TODO"), "{quiet}");
    std::fs::write(&doc, text("TODO write this")).expect("the document");
    let (served, log) = lint(&[]);
    assert!(log.contains("only comments changed"), "not served: {log}");
    assert!(served.contains("TODO"), "the rules did not see the new comment: {served}");
    let (fresh, _) = lint(&["--set", "cache.document=false"]);
    assert_eq!(served, fresh);
    let _ = std::fs::remove_dir_all(&dir);
}

fn lint_cached(dir: &Path, cache: &Path, extra: &[&str]) -> (String, String) {
    let out = crate::support::satex()
        .env("SATEX_CACHE", cache)
        .args(["-v", "-f", "main.tex", "lint", "--format", "json"])
        .args(extra)
        .current_dir(dir)
        .stdin(std::process::Stdio::null())
        .output()
        .expect("satex runs");
    (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn step(dir: &Path, cache: &Path, what: &str, files: &[(&str, &str)], served: bool) {
    for (name, text) in files {
        std::fs::write(dir.join(name), text).expect("a project file");
    }
    let (cached, log) = lint_cached(dir, cache, &[]);
    let (fresh, _) = lint_cached(dir, cache, &["--set", "cache.document=false"]);
    assert_eq!(cached, fresh, "{what}: the report differs from a run without the stored one");
    assert_eq!(log.contains("only comments changed"), served, "{what}: served or not: {log}");
}

fn with(files: &[(&'static str, String)], name: &str, from: &str, to: &str) -> Vec<(&'static str, String)> {
    files.iter().map(|(n, t)| (*n, if *n == name { t.replace(from, to) } else { t.clone() })).collect()
}

fn borrowed<'a>(files: &'a [(&'a str, String)]) -> Vec<(&'a str, &'a str)> {
    files.iter().map(|(n, t)| (*n, t.as_str())).collect()
}

#[test]
fn a_suppression_edited_inside_a_comment_moves_the_findings_of_a_served_run() {
    if !installed() {
        return;
    }
    let dir = project("suppress");
    let cache = crate::support::own_cache(dir.join("cache"));
    let main = "\\documentclass{article}\n\\usepackage{xcolor} % note\n\\input{pre}\n\\begin{document}\nBody.\n\\end{document}\n";
    let base = [("main.tex", main.to_string()), ("pre.tex", "\\usepackage{graphicx} % note\n".to_string())];
    step(&dir, &cache, "cold", &borrowed(&base), false);
    let off = "satex-disable-line unused-package";
    for file in ["main.tex", "pre.tex"] {
        let mut now = base.to_vec();
        for (what, from, to) in [
            ("added", "% note", format!("% {off}")),
            ("changed", off, "satex-disable-line comment-marker".to_string()),
            ("removed", "satex-disable-line comment-marker", "note".to_string()),
        ] {
            now = with(&now, file, from, &to);
            step(&dir, &cache, &format!("{file}: {what}"), &borrowed(&now), true);
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_edit_behind_a_percent_the_run_read_as_text_makes_a_run() {
    if !installed() {
        return;
    }
    let dir = project("percent");
    let cache = crate::support::own_cache(dir.join("cache"));
    let main = "\\documentclass{article}\n\\usepackage{url,listings}\n\\begin{document}\n\
        \\begin{verbatim}\nraw % one\n\\end{verbatim}\n\\url{a%20b}\n\\lstinputlisting{code.c}\n\
        \\input{twice}\n{\\catcode`\\%=12 \\input{twice}}\n\\end{document}\n";
    let base = [
        ("main.tex", main.to_string()),
        ("code.c", "int a; /* x */ // one\n".to_string()),
        ("twice.tex", "Twice % one\n".to_string()),
    ];
    step(&dir, &cache, "cold", &borrowed(&base), false);
    for (what, file, from, to) in [
        ("verbatim", "main.tex", "raw % one", "raw % two"),
        ("url", "main.tex", "a%20b", "a%21b"),
        ("listing", "code.c", "// one", "// two"),
        ("twice", "twice.tex", "Twice % one", "Twice % two"),
    ] {
        let now = with(&base, file, from, to);
        step(&dir, &cache, what, &borrowed(&now), false);
        step(&dir, &cache, "back", &borrowed(&base), false);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_comment_that_changes_the_digits_of_a_files_size_makes_a_run() {
    if !installed() {
        return;
    }
    let dir = project("size");
    let cache = crate::support::own_cache(dir.join("cache"));
    let main = "\\documentclass{article}\n\\begin{document}\n\\edef\\size{\\pdffilesize{part.tex}}\\input{part}\n\\end{document}\n";
    let part = |pad: usize| format!("Part. % {}\n", "x".repeat(pad));
    // 999 bytes: "Part. % " is 8, the line end 1.
    let sized = |bytes: usize| part(bytes - 9);
    let at = |bytes: usize| [("main.tex", main.to_string()), ("part.tex", sized(bytes))];
    step(&dir, &cache, "cold", &borrowed(&at(990)), false);
    step(&dir, &cache, "same digits", &borrowed(&at(999)), true);
    step(&dir, &cache, "a digit more", &borrowed(&at(1001)), false);
    step(&dir, &cache, "same digits again", &borrowed(&at(1005)), true);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_findings_come_before_the_checkpoints_are_written() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("document-cache-findings-first");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cache = crate::support::own_cache(dir.join("cache"));
    let text = "\\documentclass{article}\n\\begin{document}\nA word to change in a paragraph.\n\n\\undefined\n\\end{document}\n";
    let main = dir.join("main.tex");
    let run = || {
        let command = crate::support::satex();
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg("exec \"$0\" \"$@\" 2>&1")
            .arg(command.get_program())
            .args(["-vv", "--set", "limits.checkpoint_disk_steps=0", "-f", "main.tex", "lint"])
            .env("SATEX_CACHE", &cache)
            .current_dir(&dir)
            .stdin(std::process::Stdio::null())
            .output()
            .expect("satex runs");
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    std::fs::write(&main, text).unwrap();
    run();
    std::fs::write(&main, text.replacen("word", "thing", 1)).unwrap();
    let out = run();
    let (findings, wrote) = (out.find("complete: the run reached the end"), out.find("checkpoints ("));
    let wrote = out.match_indices("wrote ").map(|(i, _)| i).next().or(wrote);
    assert!(findings.is_some() && wrote.is_some(), "the run says its end and its write: {out}");
    assert!(findings < wrote, "the findings come before the write: {out}");
    let _ = std::fs::remove_dir_all(&dir);
}

struct Tree(PathBuf);

impl Tree {
    fn new(name: &str) -> Tree {
        let dir = project(name);
        std::fs::create_dir_all(dir.join("texmf/tex/latex/base")).unwrap();
        for at in ["generic/aa", "latex/pack/deep/er"] {
            std::fs::create_dir_all(dir.join("texmf/tex").join(at)).unwrap();
        }
        std::fs::write(dir.join("doc.tex"), "\\catcode`\\{=1 \\catcode`\\}=2 \\input mark \\mark\n").unwrap();
        Tree(dir)
    }

    fn put(&self, at: &str, says: &str) {
        std::fs::write(self.0.join("texmf/tex").join(at).join("mark.tex"), format!("\\def\\mark{{\\{says}}}\n"))
            .unwrap();
    }

    fn remove(&self, at: &str) {
        std::fs::remove_file(self.0.join("texmf/tex").join(at).join("mark.tex")).unwrap();
    }

    fn read(&self) -> &'static str {
        let out = crate::support::satex()
            .args(["--set", "kernel=none", "--set", "engine=pdftex", "--set", "texmf.bundle=texmf"])
            .args(["--set", "texmf.kpsewhich=false", "--set", "texmf.fallback=false", "lint", "-f", "doc.tex"])
            .env("SATEX_CACHE", self.0.join("cache"))
            .current_dir(&self.0)
            .output()
            .expect("satex starts");
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        match () {
            _ if text.contains("fromlatex") => "latex",
            _ if text.contains("fromgeneric") => "generic",
            _ if text.contains("mark") => "none",
            _ => panic!("{text}{}", String::from_utf8_lossy(&out.stderr)),
        }
    }
}

#[test]
fn a_tree_without_ls_r_is_read_as_it_is_now() {
    let tree = Tree::new("tree-walked");
    assert_eq!(tree.read(), "none");
    tree.put("generic/aa", "fromgeneric");
    assert_eq!(tree.read(), "generic", "a file that came is missing");
    tree.put("latex/pack/deep/er", "fromlatex");
    assert_eq!(tree.read(), "latex", "a file that came deeper is missing");
    assert_eq!(tree.read(), "latex");
    tree.remove("latex/pack/deep/er");
    assert_eq!(tree.read(), "generic", "a file that went hides its namesake");
    tree.remove("generic/aa");
    assert_eq!(tree.read(), "none", "a file that went is still read");
}

#[test]
fn a_tree_with_ls_r_is_what_it_lists() {
    let tree = Tree::new("tree-listed");
    let ls_r = tree.0.join("texmf/ls-R");
    std::fs::write(&ls_r, "./tex/generic/aa:\n").unwrap();
    assert_eq!(tree.read(), "none");
    tree.put("generic/aa", "fromgeneric");
    assert_eq!(tree.read(), "none", "a file the ls-R does not name was found");
    std::fs::write(&ls_r, "./tex/generic/aa:\nmark.tex\n").unwrap();
    assert_eq!(tree.read(), "generic", "the new ls-R was not read");
    std::fs::remove_file(&ls_r).unwrap();
    tree.put("latex/pack/deep/er", "fromlatex");
    assert_eq!(tree.read(), "latex", "the tree lost its ls-R and was not walked");
}

#[test]
fn a_font_a_bundle_lacks_is_not_missing() {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("bundle-font"));
    std::fs::create_dir_all(dir.join("texmf/tex")).unwrap();
    std::fs::write(dir.join("doc.tex"), "\\font\\x=nosuchfont1095 \\x a\\end\n").unwrap();
    let run = |bundle: bool| {
        let mut cmd = crate::support::satex();
        cmd.args(["--set", "kernel=none", "--set", "engine=pdftex", "--set", "texmf.kpsewhich=false"]);
        cmd.args(["--set", "texmf.fallback=false"]);
        cmd.args(["--set", if bundle { "texmf.bundle=texmf" } else { "texmf.roots=[texmf]" }]);
        let out = cmd.args(["lint", "-f", "doc.tex"]).env("SATEX_CACHE", dir.join("cache")).current_dir(&dir);
        String::from_utf8_lossy(&out.output().expect("satex starts").stdout).into_owned()
    };
    assert!(run(false).contains("not loadable"), "the full tree has no such font: {}", run(false));
    assert!(!run(true).contains("not loadable"), "{}", run(true));
}

#[test]
fn a_package_probe_is_kept_between_processes() {
    if !installed() {
        return;
    }
    let dir = project("probe");
    std::fs::write(
        dir.join("doc.tex"),
        "\\documentclass{article}\\begin{document}\\textcolor{red}{x}\\end{document}\n",
    )
    .expect("the document");
    let own = format!("{}-{:?}", std::process::id(), std::time::SystemTime::now());
    let lint = || {
        let out = crate::support::satex()
            .env("SATEX_TEST_RUN", &own)
            .args(["-v", "-f", "doc.tex", "lint", "--format", "json", "--set", "limits.probe_seconds=0"])
            .current_dir(&dir)
            .stdin(std::process::Stdio::null())
            .output()
            .expect("satex runs");
        let probes = String::from_utf8_lossy(&out.stderr).lines().filter(|l| l.ends_with("reading <input>")).count();
        (String::from_utf8_lossy(&out.stdout).into_owned(), probes)
    };
    let (cold, cold_probes) = lint();
    assert!(cold.contains("xcolor"), "the finding names the package to load: {cold}");
    assert!(cold_probes > 0, "the package's own run says it defines the command");
    let (warm, warm_probes) = lint();
    assert_eq!(warm_probes, 0, "an unchanged project runs no probe again");
    assert_eq!(warm, cold, "the kept verdicts give other findings");
    std::fs::write(dir.join("xcolor.sty"), "\\ProvidesPackage{xcolor}\n").expect("the package");
    let (own, own_probes) = lint();
    assert!(own_probes > 0, "a kept verdict outlived a file its run looked for");
    assert!(own.contains("load `color`") && !own.contains("load `xcolor`"), "{own}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_run_read_back_keeps_its_typed_names() {
    if !installed() {
        return;
    }
    let dir = project("typed-names");
    let cfg = config(&dir);
    let source = "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n";
    let stored = analyze(&dir.join("doc.tex"), source, &cfg);
    let warm = analyze(&dir.join("doc.tex"), source, &cfg);
    assert!(served(&warm), "not served: {:?}", warm.package_caches);
    for (run, a) in [("stored", &stored), ("served", &warm)] {
        assert!(a.interner.typed_names().is_some_and(|t| !t.is_empty()), "{run}: no typed names");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn in_tree(dir: &Path, args: &[&str]) -> std::process::Command {
    let mut cmd = crate::support::satex();
    cmd.args(["--set", "kernel=none", "--set", "engine=pdftex", "--set", "texmf.kpsewhich=false"])
        .args(["--set", "texmf.fallback=false", "--set", "limits.checkpoint_disk_steps=0"])
        .args(["--set", "limits.checkpoint_steps=1000"])
        .args(args)
        .env("SATEX_CACHE", dir.join("cache"))
        .current_dir(dir);
    cmd
}

fn said(cmd: &mut std::process::Command) -> String {
    let out = cmd.stdin(std::process::Stdio::null()).output().expect("satex starts");
    String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr)
}

#[test]
fn a_package_installed_since_is_found_by_a_resumed_run() {
    let tree = Tree::new("installed-since");
    let lint = |word: &str| {
        let body: String = (0..400).map(|i| format!("\\count1={i} \\advance\\count1 1 \\relax\n")).collect();
        let head = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\input mark\n\\mark{}\n";
        std::fs::write(tree.0.join("doc.tex"), format!("{head}{body}{word}\n\\end\n")).unwrap();
        said(&mut in_tree(&tree.0, &["--set", "texmf.bundle=texmf", "-vv", "lint", "-f", "doc.tex"]))
    };
    let missing = |out: &str| out.contains("C039") && !out.contains("fromlatex");
    let first = lint("one");
    assert!(missing(&first), "{first}");
    let resumed = lint("two");
    assert!(missing(&resumed) && resumed.contains("resuming at"), "nothing installed, the states stand: {resumed}");
    tree.put("latex/base", "fromlatex");
    let found = lint("three");
    assert!(found.contains("fromlatex"), "the installed file is not read: {found}");
    let again = lint("four");
    assert!(again.contains("fromlatex") && again.contains("resuming at"), "the new states stand: {again}");
}

#[test]
fn a_root_that_appears_voids_the_stored_run() {
    let tree = Tree::new("root-appears");
    let home = tree.0.join("home");
    let roots = format!("texmf.roots=[{}, {}]", home.display(), tree.0.join("texmf").display());
    let lint = || said(&mut in_tree(&tree.0, &["--set", &roots, "lint", "-f", "doc.tex"]));
    assert!(!lint().contains("fromhome"));
    std::fs::create_dir_all(home.join("tex/latex/own")).unwrap();
    std::fs::write(home.join("tex/latex/own/mark.tex"), "\\def\\mark{\\fromhome}\n").unwrap();
    assert!(lint().contains("fromhome"));
}

#[test]
#[cfg(unix)]
fn a_walked_tree_holds_what_kpathsea_finds() {
    use std::os::unix::fs::symlink;
    let deep = "latex/1/2/3/4/5/6/7/8/9/10";
    for (name, at, found) in [
        ("folder", "latex/linked", true),
        ("file", "latex/base/mark.tex", true),
        ("deep", deep, true),
        ("hidden", "latex/.git", false),
        ("knot", "latex/knot", true),
    ] {
        let tree = Tree::new(&format!("walk-{name}"));
        let tex = tree.0.join("texmf/tex");
        let own = tree.0.join("own");
        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(own.join("mark.tex"), "\\def\\mark{\\fromlatex}\n").unwrap();
        match name {
            "file" => symlink(own.join("mark.tex"), tex.join(at)).unwrap(),
            "folder" => symlink(&own, tex.join(at)).unwrap(),
            "knot" => {
                let folder = |i: usize| tree.0.join(format!("knot/{i}"));
                (0..12).for_each(|i| std::fs::create_dir_all(folder(i)).unwrap());
                for (i, j) in (0..12).flat_map(|i| (0..12).map(move |j| (i, j))).filter(|(i, j)| i != j) {
                    symlink(folder(j), folder(i).join(format!("to{j}"))).unwrap();
                }
                std::fs::rename(own.join("mark.tex"), folder(7).join("mark.tex")).unwrap();
                symlink(folder(0), tex.join(at)).unwrap();
            }
            _ => {
                std::fs::create_dir_all(tex.join(at)).unwrap();
                std::fs::rename(own.join("mark.tex"), tex.join(at).join("mark.tex")).unwrap();
            }
        }
        assert_eq!(tree.read() == "latex", found, "{name}");
    }
}

#[test]
fn a_font_installed_since_is_found() {
    let tree = Tree::new("font-since");
    std::fs::write(tree.0.join("doc.tex"), "\\font\\x=zzfont \\x a\\end\n").unwrap();
    let roots = format!("texmf.roots=[{}]", tree.0.join("texmf").display());
    let lint = || said(&mut in_tree(&tree.0, &["--set", &roots, "lint", "-f", "doc.tex"]));
    assert!(lint().contains("not loadable"));
    let at = tree.0.join("texmf/fonts/source/own");
    std::fs::create_dir_all(&at).unwrap();
    std::fs::write(at.join("zzfont.mf"), "end\n").unwrap();
    let after = lint();
    assert!(!after.contains("not loadable"), "{after}");
}

#[test]
fn a_new_folder_below_a_recursive_path_is_searched() {
    let tree = Tree::new("recursive");
    std::fs::create_dir_all(tree.0.join("lib/a")).unwrap();
    let lint =
        || said(in_tree(&tree.0, &["--set", "texmf.bundle=texmf", "lint", "-f", "doc.tex"]).env("TEXINPUTS", "lib//:"));
    assert!(!lint().contains("fromlib"));
    std::fs::create_dir_all(tree.0.join("lib/b")).unwrap();
    std::fs::write(tree.0.join("lib/b/mark.tex"), "\\def\\mark{\\fromlib}\n").unwrap();
    assert!(lint().contains("fromlib"));
}

#[test]
#[cfg(unix)]
fn a_date_is_read_again_in_another_time_zone() {
    let tree = Tree::new("zone");
    std::fs::write(tree.0.join("side.dat"), "x").unwrap();
    let day = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    std::fs::File::options().write(true).open(tree.0.join("side.dat")).unwrap().set_modified(day).unwrap();
    let explain = |text: &str, zone: &str| {
        std::fs::write(tree.0.join("doc.tex"), text).unwrap();
        let args = ["--set", "texmf.bundle=texmf", "-v", "query", "explain", "when", "-f", "doc.tex"];
        said(in_tree(&tree.0, &args).env("TZ", zone))
    };
    let head = "\\catcode`\\{=1 \\catcode`\\}=2 ";
    let dated = format!("{head}\\edef\\when{{\\pdffilemoddate{{side.dat}}}}\\end\n");
    for (zone, date) in
        [("UTC0", "D:20231114221320Z"), ("AAA-9", "D:20231115071320+09'00'"), ("UTC0", "D:20231114221320Z")]
    {
        let said = explain(&dated, zone);
        assert!(said.contains(date), "{zone}: {said}");
    }
    let plain = format!("{head}\\def\\when{{never}}\\end\n");
    explain(&plain, "UTC0");
    let served = explain(&plain, "AAA-9");
    assert!(!served.contains("document cache not used"), "no date is read: {served}");
}

#[test]
fn kept_findings_see_a_file_that_came() {
    if !installed() {
        return;
    }
    let dir = project("came");
    let source = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\n\\includegraphics{pic}\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), source).unwrap();
    let lint = || {
        said(
            crate::support::satex()
                .args(["lint", "-f", "main.tex"])
                .env("SATEX_CACHE", dir.join("cache"))
                .current_dir(&dir),
        )
    };
    assert!(lint().contains("add the file"));
    std::fs::create_dir_all(dir.join("img")).unwrap();
    std::fs::write(dir.join("img/pic.png"), "").unwrap();
    let after = lint();
    assert!(after.contains("\\graphicspath{{img/}}"), "{after}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_written_again_under_its_old_time_has_another_print() {
    let dir = project("print");
    let file = dir.join("sub.tex");
    std::fs::write(&file, "\\def\\a{S}").unwrap();
    let time = std::fs::metadata(&file).unwrap().modified().unwrap();
    let first = satex::project::overlay::fingerprint(&file);
    std::fs::write(&file, "\\def\\b{S}").unwrap();
    std::fs::File::options().write(true).open(&file).unwrap().set_modified(time).unwrap();
    assert_ne!(first, satex::project::overlay::fingerprint(&file));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_run_built_on_earlier_parts_stands_on_their_reads() {
    if !installed() {
        return;
    }
    let dir = project("parts");
    let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
    write("outer.sty", "\\ProvidesPackage{outer}\\RequirePackage{inner}\n");
    write("inner.sty", "\\ProvidesPackage{inner}\\newcommand\\zzold{}\n");
    let lint = |last: &str| {
        write(
            "main.tex",
            &format!(
                "\\documentclass{{article}}\n\\usepackage{{outer}}\n\\InputIfFileExists{{late}}{{}}{{}}\n\\begin{{document}}\n\
                 \\zzold\n\nA\n\n{last}\n\\end{{document}}\n"
            ),
        );
        let mut cmd = crate::support::satex();
        cmd.args(["--set", "limits.checkpoint_disk_steps=0", "-vv", "lint", "-f", "main.tex"]);
        said(cmd.env("SATEX_CACHE", dir.join("cache")).current_dir(&dir))
    };
    lint("one");
    let resumed = lint("two");
    assert!(resumed.contains("resuming at"), "{resumed}");
    write("late.tex", "\\zzlate\n");
    assert!(lint("two").contains("zzlate"), "the file looked for in vain came");
    checkpoint_files(&dir).iter().for_each(|f| std::fs::remove_file(f).unwrap());
    lint("three");
    write("inner.sty", "\\ProvidesPackage{inner}\\newcommand\\zznew{}\n");
    assert!(lint("four").contains("zzold"), "the package's file changed");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_variable_a_run_asked_for_is_part_of_what_it_stands_on() {
    if !installed() {
        return;
    }
    let dir = project("variable");
    let text = "\\documentclass{article}\n\\directlua{if os.getenv('LC_ZZFLAG') then tex.print('\\string\\\\zzflagged') end}\n\
                \\begin{document}x\\end{document}\n";
    std::fs::write(dir.join("main.tex"), text).unwrap();
    let lint = |flag: Option<&str>, other: &str| {
        let mut cmd = crate::support::satex();
        cmd.args(["--set", "engine=luatex", "-v", "lint", "-f", "main.tex"]).env("ZZOTHER", other);
        flag.map(|f| cmd.env("LC_ZZFLAG", f));
        said(cmd.env("SATEX_CACHE", dir.join("cache")).current_dir(&dir))
    };
    assert!(!lint(None, "1").contains("zzflagged"));
    assert!(lint(Some("1"), "1").contains("zzflagged"));
    assert!(!lint(None, "1").contains("zzflagged"));
    let served = lint(None, "2");
    assert!(!served.contains("document cache not used"), "nothing asked for that variable: {served}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_stored_run_is_served_from_every_folder() {
    let dir = project("folders");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("main.tex"), "\\relax\\bye\n").unwrap();
    let lint = |from: &Path, name: &str| {
        let mut cmd = crate::support::satex();
        cmd.args(["--no-packages", "--no-classes", "--set", "load.format=false", "-v", "lint", "-f", name]);
        said(cmd.env("SATEX_CACHE", dir.join("cache")).current_dir(from))
    };
    let full = dir.join("main.tex").display().to_string();
    let sub = dir.join("sub");
    let kept = |said: String| !said.contains("document cache not used");
    assert!(!kept(lint(&dir, &full)), "the first run of the full name");
    assert!(kept(lint(&sub, &full)), "the full name from another folder");
    assert!(!kept(lint(&dir, "main.tex")), "the first run of the name from its folder");
    assert!(kept(lint(&dir, "main.tex")), "the name from its folder again");
    assert!(kept(lint(&dir, &full)), "the full name, after a run of the other");
    assert!(!kept(lint(&sub, "../main.tex")), "this run's names start with `../`");
    let _ = std::fs::remove_dir_all(dir);
}

/// `f` at a fixed noon and `later` seconds.
fn at<R>(later: i64, f: impl FnOnce() -> R) -> R {
    let noon = "2026-09-29T12:00:00".parse::<Clock>().expect("a date").resolve().expect("a date");
    let now = noon.checked_add(time::Duration::seconds(later));
    satex::util::slot::within(&satex::project::config::NOW, now, f).0
}

/// Runs `source` at noon and `later` seconds after it on one cache: whether the second was served, and both its answers,
/// from this cache and from nothing.
fn later(name: &str, source: &str, later: i64) -> (bool, Analysis, Analysis) {
    let dir = project(name);
    let now = |dir: &Path| Config { clock: Clock::Now, ..config(dir) };
    let (path, cfg, fresh) = (dir.join("main.tex"), now(&dir), now(&dir.join("fresh")));
    at(0, || analyze(&path, source, &cfg));
    at(later, || {
        let again = analyze(&path, source, &cfg);
        (served(&again), again, analyze(&path, source, &fresh))
    })
}

const DAY: i64 = 24 * 3600;

/// What the document prints of days and dates.
fn said_in(a: &Analysis) -> Vec<String> {
    let messages = a.facts.occurrences.iter().filter(|o| o.kind == satex::engine::builtins::OccKind::Message);
    messages.map(|o| o.key.clone()).filter(|k| k.starts_with("Day")).collect()
}

#[test]
fn a_run_that_printed_or_tested_the_date_is_not_served_on_another() {
    for (i, body) in [
        "Am \\today.\\typeout{Day \\today}",
        "\\ifnum\\day=\\number\\day\\relax\\fi \\newcount\\n \\n=\\day \\ifnum\\n>40 a\\else b\\fi",
        "\\edef\\x{\\the\\year-\\the\\day}\\x",
        "\\title{T}\\maketitle",
        "\\ExplSyntaxOn \\int_use:N \\c_sys_day_int \\ExplSyntaxOff",
    ]
    .iter()
    .enumerate()
    {
        let source = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
        let (served, again, fresh) = later(&format!("date-{i}"), &source, DAY);
        assert!(!served, "{body}: served on another day");
        assert_eq!(said_in(&again), said_in(&fresh), "{body}");
    }
}

#[test]
fn a_run_that_shows_the_minute_is_not_served_in_the_next() {
    let source = "\\documentclass{article}\n\\begin{document}\n\\the\\time\n\\end{document}\n";
    assert!(!later("minute", source, 60).0);
}

/// The kernel and pgf copy the time at every start, and nothing later reads what they keep.
#[test]
fn a_run_that_only_passes_the_time_on_is_served_later() {
    for (i, (packages, body, after)) in [
        ("", "Text \\ref{a}\\label{a}", DAY),
        ("", "Am \\today.", 1),
        ("\\usepackage{tikz}", "\\tikz\\draw (0,0) -- (1,1);", 60),
    ]
    .iter()
    .enumerate()
    {
        let source =
            format!("\\documentclass{{article}}\n{packages}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
        assert!(later(&format!("passed-{i}"), &source, *after).0, "{packages}{body}: read again");
    }
}

#[test]
fn a_seed_drawn_from_the_time_makes_the_minute_count() {
    let source = "\\documentclass{article}\n\\usepackage{tikz}\n\\begin{document}\n\\pgfmathparse{rnd}\\pgfmathresult\n\\end{document}\n";
    assert!(!later("seed", source, 60).0);
}

#[test]
fn an_edited_run_resumed_on_another_day_reads_its_date() {
    let dir = project("resumed-date");
    let (path, cfg) = (dir.join("main.tex"), Config { clock: Clock::Now, ..config(&dir) });
    let source = |end: &str| {
        format!(
            "\\documentclass{{article}}\n\\begin{{document}}\n\\typeout{{Day \\the\\day}}\n\n{end}\n\\end{{document}}\n"
        )
    };
    let first = at(0, || analyze(&path, &source("one"), &cfg));
    let edited = at(DAY, || analyze(&path, &source("two"), &cfg));
    assert_eq!((first.clock.values()[2], edited.clock.values()[2]), (29, 30));
    assert_eq!((said_in(&first), said_in(&edited)), (vec!["Day 29".to_string()], vec!["Day 30".to_string()]));
}

/// Both texts settle on what the build before left. From nothing the label is never set.
#[test]
fn an_edited_build_settles_where_one_from_nothing_does() {
    let doc = |body: &str| {
        format!(
            "\\documentclass{{article}}\n\\usepackage{{refcount}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"
        )
    };
    let before = doc("\\newpage a\\label{z}");
    for (i, (body, undefined)) in [
        ("\\makeatletter\\@ifundefined{r@z}{}{\\newpage y\\label{z}}\\makeatother \\pageref{z}", true),
        ("\\ifcsname r@z\\endcsname \\newpage y\\label{z}\\fi \\pageref{z}", true),
        ("\\ifnum0\\getpagerefnumber{z}>1 \\newpage y\\label{z}\\fi \\pageref{z}", true),
        ("\\newpage b\\label{z} \\pageref{z}", false),
    ]
    .iter()
    .enumerate()
    {
        let dir = project(&format!("bistable-{i}"));
        let (path, cfg) = (dir.join("main.tex"), config(&dir));
        std::fs::write(&path, &before).expect("the document");
        Machine::analyze_build(&before, Some(&path), &cfg);
        let after = doc(body);
        std::fs::write(&path, &after).expect("the document");
        let edited = Machine::analyze_build(&after, Some(&path), &cfg);
        let labels =
            edited.facts.occurrences.iter().filter(|o| o.kind == satex::engine::builtins::OccKind::Label).count();
        assert_eq!(labels == 0, *undefined, "{body}: {labels} labels");
    }
}

/// Builds `before`, then `after` in its place.
fn edited_build(name: &str, before: &str, after: &str) -> Analysis {
    let dir = project(name);
    let (path, cfg) = (dir.join("main.tex"), config(&dir));
    std::fs::write(&path, before).expect("the document");
    Machine::analyze_build(before, Some(&path), &cfg);
    std::fs::write(&path, after).expect("the document");
    Machine::analyze_build(after, Some(&path), &cfg)
}

fn labelled(preamble: &str, body: &str) -> String {
    format!(
        "\\documentclass{{article}}\n\\usepackage{{ifthen,refcount}}\n{preamble}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"
    )
}

/// The page of `z` is 2 only where the old build said so. From nothing it is 1.
#[test]
fn an_edited_build_that_tests_a_page_number_settles_where_one_from_nothing_does() {
    if !installed() {
        return;
    }
    let before = labelled("", "a\\newpage b\\label{z}");
    for (i, (preamble, test)) in [
        ("", "\\ifthenelse{\\equal{\\pageref{z}}{2}}{\\newpage}{}"),
        ("", "\\ifthenelse{\\pageref{z}>1}{\\newpage}{}"),
        ("\\newcommand\\on[2]{\\ifthenelse{\\equal{\\pageref{#1}}{#2}}{\\newpage}{}}", "\\on{z}{2}"),
        ("", "\\edef\\x{\\getpagerefnumber{z}}\\def\\y{2}\\ifx\\x\\y\\newpage\\fi"),
        ("", "\\edef\\x{\\getpagerefnumber{z}}\\ifthenelse{\\equal{\\x}{2}}{\\newpage}{}"),
        ("\\newcounter{c}", "\\setcounter{c}{\\getpagerefnumber{z}}\\ifnum\\value{c}>1 \\newpage\\fi"),
        ("", "\\if\\getpagerefnumber{z}2\\newpage\\fi"),
        ("", "\\ifnum\\pdfstrcmp{\\getpagerefnumber{z}}{2}=0 \\newpage\\fi"),
    ]
    .iter()
    .enumerate()
    {
        let after = labelled(preamble, &format!("a{test} b\\label{{z}}\\typeout{{Day \\getpagerefnumber{{z}}}}"));
        let edited = edited_build(&format!("tested-{i}"), &before, &after);
        assert_eq!(said_in(&edited), ["Day 1"], "{test}");
    }
}

/// The next edit starts from the files of this build.
#[test]
fn a_document_that_only_prints_its_references_keeps_its_build_files() {
    if !installed() {
        return;
    }
    for (i, (preamble, body)) in [
        ("", "\\tableofcontents\\section{A}\\label{z}\\ref{z} \\textbf{\\pageref{z}}"),
        ("\\usepackage{hyperref,cleveref}", "\\section{A}\\label{z}\\cref{z} \\textbf{\\cref{z}} \\autoref{z}"),
        ("\\usepackage{hyperref,cleveref}\\newcommand\\see[1]{see \\cref{#1}}", "\\section{A}\\label{z}\\see{z}"),
    ]
    .iter()
    .enumerate()
    {
        let edited =
            edited_build(&format!("printed-{i}"), &labelled(preamble, body), &labelled(preamble, &format!("{body} b")));
        assert!(!edited.labels_tested, "{body}: built from nothing next time");
    }
}

/// An editor keeps the states of its runs. The build from nothing goes on from none of the build before it.
#[test]
fn a_session_that_builds_from_nothing_says_what_a_fresh_one_does() {
    use satex_oracle::session::{first_difference, said};
    if !installed() {
        return;
    }
    let dir = project("session");
    let (path, mut cfg) = (dir.join("main.tex"), config(&dir));
    cfg.cache.dir = None;
    let words = "Some words in a paragraph.\n\n".repeat(12);
    let test = "\\ifthenelse{\\equal{\\pageref{z}}{2}}{\\newpage}{}";
    let text =
        |a: &str| labelled("", &format!("a{words}{a} b\\label{{z}}\\typeout{{Day \\getpagerefnumber{{z}}}}{words}"));
    let mut session = satex::analysis::machine::Checkpoints::new(&cfg);
    for body in ["\\newpage ".to_string(), test.to_string(), format!("{test}c"), format!("{test}c\\relax ")] {
        std::fs::write(&path, text(&body)).expect("the document");
        let edited = Machine::build(&mut session, &text(&body), &path, &cfg, true);
        let changed = text(&body).lines().position(|l| l.contains("Day")).expect("the test") + 1;
        let entered = session.entered.as_ref().map(|(_, line)| *line as usize);
        assert!(entered.is_none_or(|line| line <= changed), "{body}: went on at {entered:?}, changed at {changed}");
        let mut none = satex::analysis::machine::Checkpoints::new(&cfg);
        let fresh = Machine::build(&mut none, &text(&body), &path, &cfg, true);
        assert_eq!(said_in(&edited), said_in(&fresh), "{body}");
        assert_eq!(first_difference(&said(&edited), &said(&fresh)), None, "{body}");
    }
}
