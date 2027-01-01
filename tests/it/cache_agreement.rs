use satex::analysis::facts::Code;
use std::path::{Path, PathBuf};

use crate::support::installed;
use satex::analysis::machine::{Analysis, Machine};
use satex::engine::builtins::OccKind;
use satex::project::config::{Cache, Config, Stub, StubKind, StubResult};

type Edit<'a> = (&'a str, &'a dyn Fn(&mut Config));

fn project(name: &str) -> PathBuf {
    let dir = crate::support::tmp_root().join(format!("satex-cache-agreement-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("cache")).expect("temporary directory");
    dir
}

fn seeded(name: &str) -> PathBuf {
    let dir = project(name);
    crate::support::seed_kernel(&config(&dir));
    dir
}

fn config(dir: &Path) -> Config {
    Config {
        cache: Cache { dir: Some(dir.join("cache")), document: false, ..Default::default() },
        ..crate::support::config()
    }
}

fn analyze(dir: &Path, source: &str, cfg: &Config) -> Analysis {
    let path = dir.join("doc.tex");
    std::fs::write(&path, source).expect("doc.tex");
    Machine::analyze(source, Some(&path), cfg)
}

fn run(dir: &Path, source: &str) -> Analysis {
    analyze(dir, source, &config(dir))
}

fn rows(analysis: &Analysis) -> Vec<String> {
    analysis
        .facts
        .diagnostics
        .iter()
        .map(|d| {
            format!(
                "{} {} {}:{}:{} x{} {}",
                d.code,
                d.severity.as_str(),
                analysis.file_name(d.span.file),
                d.span.line,
                d.span.col,
                d.count,
                d.message
            )
        })
        .collect()
}

fn count_of(analysis: &Analysis, code: &str) -> usize {
    analysis.facts.diagnostics.iter().filter(|d| code == d.code).count()
}

fn same_rows(a: &Analysis, b: &Analysis, what: &str) {
    let (x, y) = (rows(a), rows(b));
    let at = x.iter().zip(&y).take_while(|(p, q)| p == q).count();
    assert!(
        x == y,
        "{what}: diagnostics differ at {at} of {}/{}\n  uncached {:?}\n  cached   {:?}",
        x.len(),
        y.len(),
        x.get(at),
        y.get(at)
    );
}

const PLAIN: &str = "\\documentclass{article}\n\\begin{document}\nHello.\n\\end{document}\n";

const PACKAGES: &str = "\\documentclass{article}\n\\usepackage{xcolor}\n\\usepackage{etoolbox}\n\
\\begin{document}\n\\definecolor{mine}{rgb}{1,0,0}\\textcolor{mine}{x}\n\\end{document}\n";

const GAPPY: &str = "\\ProvidesPackage{gappy}[2020/01/01 v1]\n\
\\RequirePackage{satex-no-such-package}\n\\def\\gappymacro{g}\n";

const GAPS: &str = "\\documentclass{article}\n\\usepackage{gappy}\n\
\\begin{document}\\gappymacro\\end{document}\n";

#[test]
fn a_run_that_builds_the_caches_and_one_that_reads_them_agree() {
    if !installed() {
        return;
    }
    let dir = project("twice");
    std::fs::write(dir.join("gappy.sty"), GAPPY).expect("gappy.sty");
    let uncached =
        analyze(&dir, PACKAGES, &Config { cache: Cache { enabled: false, ..Default::default() }, ..config(&dir) });
    assert!(uncached.format.as_ref().is_some_and(|f| !f.cached), "the uncached run interpreted the kernel");
    for (what, source) in [("plain", PLAIN), ("packages", PACKAGES), ("gaps", GAPS)] {
        let cold = run(&dir, source);
        let warm = run(&dir, source);
        same_rows(&cold, &warm, what);
        let again = run(&dir, source);
        same_rows(&warm, &again, what);
        assert_eq!(colors(&cold), colors(&warm), "{what}: color facts");
        if source == PACKAGES {
            same_rows(&uncached, &cold, "no cache against a cache being built");
            same_rows(&uncached, &warm, "no cache against a cache being read");
            assert!(warm.format.as_ref().is_some_and(|f| f.cached), "the warm run installed the cached kernel");
        }
    }
    let warm = run(&dir, PACKAGES);
    let served = |package: &str| {
        warm.package_caches
            .iter()
            .any(|(name, .., state)| name == package && satex::analysis::machine::cache_served(state))
    };
    assert!(served("xcolor"), "xcolor was replayed: {:?}", warm.package_caches);
    assert!(served("etoolbox"), "etoolbox was replayed: {:?}", warm.package_caches);
}

fn colors(analysis: &Analysis) -> Vec<String> {
    let mut out: Vec<String> = analysis
        .facts
        .colors
        .iter()
        .map(|c| {
            format!(
                "def {} {:?} {}:{} {:?}",
                c.name,
                c.value,
                analysis.file_name(c.span.file),
                c.span.line,
                c.package.map(|p| analysis.interner.name(p).to_string())
            )
        })
        .collect();
    out.extend(analysis.facts.color_uses.iter().map(|u| {
        format!("use {} {:?} {} {}:{}", u.name, u.role, u.defined, analysis.file_name(u.span.file), u.span.line)
    }));
    out.extend(
        analysis.facts.color_stack.iter().map(|e| {
            format!("stack {:?} {} {}:{}", e.stack, e.op.as_str(), analysis.file_name(e.span.file), e.span.line)
        }),
    );
    out
}

#[test]
fn colors_a_package_defines_are_reported_cached_or_not() {
    if !installed() {
        return;
    }
    let dir = seeded("colors");
    let cold = run(&dir, PACKAGES);
    let warm = run(&dir, PACKAGES);
    let named = |a: &Analysis| -> Vec<String> {
        let mut names: Vec<String> =
            a.facts.colors.iter().filter(|c| c.package.is_some()).map(|c| c.name.clone()).collect();
        names.sort();
        names.dedup();
        names
    };
    for base in ["red", "green", "blue", "white", "black"] {
        assert!(named(&cold).iter().any(|n| n == base), "{base} from the cold run: {:?}", named(&cold));
    }
    assert_eq!(named(&cold), named(&warm));
    assert_eq!(colors(&cold), colors(&warm));
}

const PRELOAD: &str = "\\lccode\"2019=\"2019\n\\lccode\"201C=\"201C\n\\lccode\"201D=\"201D\n";

#[test]
fn what_the_kernel_build_diagnosed_is_reported_on_both_paths() {
    if !installed() {
        return;
    }
    let dir = project("preload");
    let preload = dir.join("preload.tex");
    std::fs::write(&preload, PRELOAD).expect("preload.tex");
    let with = Config { preload: Some(preload), ..config(&dir) };
    let built = analyze(&dir, PLAIN, &with);
    let installed = analyze(&dir, PLAIN, &with);
    assert!(built.format.as_ref().is_some_and(|f| !f.cached), "the first run interpreted the kernel");
    assert!(installed.format.as_ref().is_some_and(|f| f.cached), "the second run installed it");
    let from_preload = |a: &Analysis| {
        a.facts
            .diagnostics
            .iter()
            .filter(|d| d.code == Code::InvalidCode && a.file_name(d.span.file).ends_with("preload.tex"))
            .count()
    };
    assert_eq!(from_preload(&built), 6, "{:?}", rows(&built));
    assert_eq!(from_preload(&installed), 6, "{:?}", rows(&installed));
    assert_eq!(count_of(&installed, "invalid-code"), count_of(&built, "invalid-code"));
    same_rows(&built, &installed, "a preloaded format");
}

#[test]
fn a_package_and_a_document_in_one_project_share_the_kernel_cache() {
    if !installed() {
        return;
    }
    let dir = project("shared-kernel");
    std::fs::create_dir_all(dir.join("tex")).expect("tex");
    std::fs::create_dir_all(dir.join("doc")).expect("doc");
    std::fs::write(dir.join("tex/mypkg.sty"), "\\ProvidesPackage{mypkg}[2020/01/01 v1]\n\\def\\mymacro{x}\n")
        .expect("mypkg.sty");
    let document = "\\documentclass{article}\n\\begin{document}\\relax\\end{document}\n";
    std::fs::write(dir.join("doc/mydoc.tex"), document).expect("mydoc.tex");
    let at = |path: &str, source: &str| {
        let path = dir.join(path);
        Machine::analyze(source, Some(&path), &config(&dir))
    };
    let package = at("tex/mypkg.sty", "\\ProvidesPackage{mypkg}[2020/01/01 v1]\n\\def\\mymacro{x}\n");
    assert_eq!(
        package.format.as_ref().map(|f| f.cached),
        Some(false),
        "the first run builds the kernel cache: {:?}",
        package.format.as_ref().map(|f| f.source.clone())
    );
    for (path, source) in
        [("tex/mypkg.sty", "\\ProvidesPackage{mypkg}[2020/01/01 v1]\n\\def\\mymacro{x}\n"), ("doc/mydoc.tex", document)]
    {
        let again = at(path, source);
        assert_eq!(again.format.as_ref().map(|f| f.cached), Some(true), "{path} rebuilt the kernel cache");
    }
    let names: Vec<String> = std::fs::read_dir(dir.join("cache"))
        .expect("cache")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("format-"))
        .collect();
    let caches: Vec<&str> = names.iter().filter_map(|n| n.strip_suffix(".postcard")).collect();
    assert_eq!(caches.len(), 1, "{names:?}");
    let stem = |n: &str| n.strip_suffix(".building.lock").or_else(|| n.strip_suffix(".lock")).map(str::to_string);
    let orphans: Vec<&String> =
        names.iter().filter(|n| stem(n).is_some_and(|s| !caches.contains(&s.as_str()))).collect();
    assert!(orphans.is_empty(), "locks of no cache: {orphans:?}");
}

#[test]
fn an_unread_stream_served_from_a_cache_reads_this_projects_file() {
    if !installed() {
        return;
    }
    let dir = seeded("unread-stream");
    let package = "\\ProvidesPackage{opens}[2020/01/01 v1]\n\\newread\\notes\n\\openin\\notes=notes.tex\n\\relax\n";
    let document = "\\documentclass{article}\n\\usepackage{opens}\n\\begin{document}\n\\read\\notes to\\note\\note\n\\end{document}\n";
    for project in ["first", "second"] {
        std::fs::create_dir_all(dir.join(project)).expect("project");
        std::fs::write(dir.join(project).join("opens.sty"), package).expect("opens.sty");
        std::fs::write(dir.join(project).join("notes.tex"), "\\label{same}\n").expect("notes.tex");
    }
    let labels = |project: &str| -> (Vec<String>, Vec<String>) {
        let path = dir.join(project).join("doc.tex");
        std::fs::write(&path, document).expect("doc.tex");
        let run = Machine::analyze(document, Some(&path), &config(&dir));
        let occurrences = run.facts.occurrences.iter();
        let keys = occurrences.filter(|o| o.kind == OccKind::Label).map(|o| o.key.to_string()).collect();
        let states = run.package_caches.iter().filter(|c| c.0 == "opens").map(|c| c.2.clone()).collect();
        (keys, states)
    };
    assert_eq!(labels("first").0, ["same"]);
    std::fs::write(dir.join("first/notes.tex"), "\\label{other}\n").expect("notes.tex");
    let (keys, states) = labels("second");
    assert_eq!(states, ["cached"], "the second project is served the first one's cache");
    assert_eq!(keys, ["same"]);
}

#[test]
fn a_tagged_class_fills_an_empty_cache_and_ends() {
    if !crate::support::tagging_installed() {
        return;
    }
    let dir = seeded("tagged-class");
    let class = "\\NeedsTeXFormat{LaTeX2e}\\ProvidesClass{tagged}\n\\makeatletter\n\
                 \\@firstofone{\\let\\documentclass\\relax\\DocumentMetadata{tagging=on}\
                 \\let\\documentclass\\@twoclasseserror}\\makeatletter\n\
                 \\LoadClass{article}\n\\RequirePackage{keyed}\n\\relax\n";
    let package = "\\ProvidesPackage{keyed}\n\\RequirePackage{xkeyval}\n\
                   \\define@key{fam}{scale}{\\def\\oscale{#1}}\n\\setkeys{fam}{scale=.9}\n";
    std::fs::write(dir.join("tagged.cls"), class).expect("tagged.cls");
    std::fs::write(dir.join("keyed.sty"), package).expect("keyed.sty");
    let document = "\\documentclass{tagged}\n\\begin{document}\nA\n\\end{document}\n";
    let mut cfg = config(&dir);
    cfg.limits.steps = 200_000_000;
    for round in ["empty", "filled"] {
        let run = analyze(&dir, document, &cfg);
        assert!(!run.exhausted, "{round} cache: the run gave up");
        assert!(run.forks < 2_000, "{round} cache: {} forks", run.forks);
    }
}

const LISTS: &str = "\\documentclass{article}\n\
\\ifnum\\lastnodetype=-1 \\gdef\\listmark{empty}\\else\\gdef\\listmark{items}\\fi\n\
\\begin{document}x\\end{document}\n";

/// tex.web § 1299: a format holds no lists.
#[test]
fn the_lists_a_job_reads_are_the_same_whether_the_kernel_was_read_or_loaded() {
    if !installed() {
        return;
    }
    let dir = project("lists");
    let marks = |a: &Analysis| {
        let mark = a.interner.lookup("listmark");
        a.facts.defs.iter().filter(|d| Some(d.name) == mark).map(|d| (d.span.line, d.span.col)).collect::<Vec<_>>()
    };
    let uncached =
        analyze(&dir, LISTS, &Config { cache: Cache { enabled: false, ..Default::default() }, ..config(&dir) });
    let stored = run(&dir, LISTS);
    let loaded = run(&dir, LISTS);
    assert!(loaded.format.as_ref().is_some_and(|f| f.cached), "the third run installed the cached kernel");
    assert!(!marks(&uncached).is_empty(), "the mark is defined");
    assert_eq!(marks(&uncached), marks(&stored), "interpreting the kernel into the cache");
    assert_eq!(marks(&uncached), marks(&loaded), "installing the kernel and replaying the class");
    same_rows(&uncached, &loaded, "the lists a job reads");
}

const METADATA: &str = "\\DocumentMetadata{lang=en}\n\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n";

#[test]
fn a_tagged_document_reads_the_same_with_its_loads_replayed() {
    if !installed() {
        return;
    }
    let dir = seeded("metadata");
    let cold = run(&dir, METADATA);
    let warm = run(&dir, METADATA);
    same_rows(&cold, &warm, "a tagged document");
}

/// LaTeX errors on a load in a group, then reads it anyway, its local definitions one level deeper.
#[test]
fn a_load_in_a_group_reports_the_same_cold_and_from_a_top_level_cache() {
    if !installed() {
        return;
    }
    const TOP: &str =
        "\\documentclass{article}\n\\usepackage{xcolor}\n\\begin{document}\n\\textcolor{red}{x}\n\\end{document}\n";
    const GROUP: &str =
        "\\documentclass{article}\n\\begingroup\\usepackage{xcolor}\\endgroup\n\\begin{document}\nx\n\\end{document}\n";
    let lint = |a: &Analysis| -> Vec<String> {
        let s = |f: &satex::queries::query::Record, k: &str| f.get(k).map(|v| v.to_string()).unwrap_or_default();
        satex::linter::lint(a).iter().map(|f| format!("{} {}", s(f, "code"), s(f, "message"))).collect()
    };
    let cold = run(&seeded("group-load-cold"), GROUP);
    let dir = seeded("group-load-warm");
    run(&dir, TOP);
    let warm = run(&dir, GROUP);
    let (c, w) = (lint(&cold), lint(&warm));
    let only = |a: &[String], b: &[String]| a.iter().filter(|x| !b.contains(x)).cloned().collect::<Vec<_>>();
    assert!(c == w, "cold only {:?}, warm only {:?}", only(&c, &w), only(&w, &c));
    same_rows(&cold, &warm, "group load");
}

#[test]
fn a_package_cache_is_shared_by_projects_that_freeze_different_files() {
    if !installed() {
        return;
    }
    let dir = seeded("frozen-globs");
    let source = "\\documentclass{article}\n\\usepackage{keyval}\n\\begin{document}x\\end{document}\n";
    let run = |project: &str| {
        let home = dir.join(project);
        std::fs::create_dir_all(&home).expect("project folder");
        let mut cfg = config(&dir);
        cfg.project.frozen = vec![format!("{}/lib/**", home.display())];
        let path = home.join("doc.tex");
        std::fs::write(&path, source).expect("doc.tex");
        Machine::analyze(source, Some(&path), &cfg)
    };
    let (first, second) = (run("one"), run("two"));
    let stored = |a: &Analysis| a.package_caches.iter().filter(|(_, _, state)| state.ends_with("stored")).count();
    assert!(stored(&first) > 0, "the first project builds the caches: {:?}", first.package_caches);
    assert_eq!(stored(&second), 0, "the second project built them again: {:?}", second.package_caches);
    same_rows(&first, &second, "frozen globs");
}

fn in_group_runs(name: &str, package: &str, sty: &str, group: &str, firsts: &[&str]) -> Analysis {
    let dir = seeded(name);
    let said = |a: &Analysis| {
        let lint = satex::linter::lint(a).iter().map(|f| format!("{:?}", f.get("message"))).collect::<Vec<_>>();
        [crate::coldwarm::said(a), lint].concat()
    };
    let fresh = || {
        for e in std::fs::read_dir(&dir).expect("dir").flatten() {
            if e.file_name() != "cache" {
                let _ = std::fs::remove_file(e.path());
            }
        }
        for e in std::fs::read_dir(dir.join("cache")).expect("cache").flatten() {
            if e.file_name().to_string_lossy().starts_with(&format!("package-{package}")) {
                let _ = std::fs::remove_file(e.path());
            }
        }
        std::fs::write(dir.join(format!("{package}.sty")), sty).expect("sty");
    };
    fresh();
    let cold = run(&dir, group);
    let leaked: Vec<_> =
        cold.facts.diagnostics.iter().filter(|d| d.message.contains("leaked") || d.message.contains("lost")).collect();
    assert!(leaked.is_empty(), "cold: {leaked:?}");
    let mut last = cold;
    for (i, first) in firsts.iter().enumerate() {
        fresh();
        run(&dir, first);
        let warm = run(&dir, group);
        let diff = crate::coldwarm::difference(&said(&last), &said(&warm));
        assert!(diff.is_empty(), "primed by run {i}:\n{diff}");
        last = warm;
    }
    last
}

#[test]
fn a_tiny_package_in_a_group_says_the_same_cold_and_from_either_cache() {
    if !installed() {
        return;
    }
    const STY: &str = "\\ProvidesPackage{grp}\n\\def\\grpdef{1}\n\\let\\grplet\\relax\n\\gdef\\grpglobal{1}\n\
                       \\dimen@=1pt\n\\catcode`\\^^A=14\n";
    const TOP: &str = "\\documentclass{article}\n\\usepackage{grp}\n\\begin{document}\nx\n\\end{document}\n";
    const GROUP: &str = "\\documentclass{article}\n\\begingroup\\usepackage{grp}\\endgroup\n\
                         \\ifdefined\\grplet\\errmessage{let leaked}\\fi\n\\ifdefined\\grpdef\\errmessage{def leaked}\\fi\n\
                         \\ifdefined\\grpglobal\\else\\errmessage{global lost}\\fi\n\
                         \\ifnum\\catcode`\\^^A=14 \\errmessage{catcode leaked}\\fi\n\
                         \\makeatletter\\ifdim\\dimen@=1pt \\errmessage{dimen leaked}\\fi\\makeatother\n\
                         \\begin{document}\nx\n\\end{document}\n";
    in_group_runs("tiny-group", "grp", STY, GROUP, &[TOP, GROUP]);
}

/// tex.web § 283
#[test]
fn a_global_then_local_write_in_a_group_load_leaves_the_global_value() {
    if !installed() {
        return;
    }
    const STY: &str = "\\ProvidesPackage{mix}\n\\gdef\\mixname{G}\n\\def\\mixname{L}\n";
    const GROUP: &str = "\\documentclass{article}\n\\begingroup\\usepackage{mix}\\endgroup\n\
                         \\def\\mixG{G}\\ifx\\mixname\\mixG\\else\\errmessage{global lost}\\fi\n\
                         \\begin{document}\nx\n\\end{document}\n";
    in_group_runs("mix-group", "mix", STY, GROUP, &[GROUP]);
}

#[test]
fn a_tool_setting_is_no_part_of_a_cache_key() {
    let key = |edit: &dyn Fn(&mut Config)| {
        let mut cfg = crate::support::config();
        edit(&mut cfg);
        serde_json::to_string(&cfg.interpretation(&|p| p.clone(), Default::default())).expect("encodes")
    };
    let plain = key(&|_| {});
    let tools: [Edit; 6] = [
        ("updates.index", &|c| c.updates.index = "file:///elsewhere/{name}.json".into()),
        ("type_plugins.units", &|c| c.type_plugins.units.enabled = !c.type_plugins.units.enabled),
        ("limits.probe_seconds", &|c| c.limits.probe_seconds += 1),
        ("limits.checkpoints", &|c| c.limits.checkpoints += 1),
        ("limits.checkpoint_steps", &|c| c.limits.checkpoint_steps += 1),
        ("limits.checkpoint_memory", &|c| c.limits.checkpoint_memory = bytesize::ByteSize::b(1)),
    ];
    for (name, edit) in tools {
        assert_eq!(key(edit), plain, "{name} keys the caches");
    }
    assert_ne!(key(&|c| c.limits.choices += 1), plain, "a limit of the run keys the caches");
}

#[test]
fn a_build_setting_is_no_part_of_a_package_cache_key() {
    let key = |edit: &dyn Fn(&mut Config)| {
        let mut cfg = crate::support::config();
        edit(&mut cfg);
        serde_json::to_string(&cfg.interpretation(&|p| p.clone(), Default::default())).expect("encodes")
    };
    let plain = key(&|_| {});
    assert_eq!(key(&|c| c.limits.build_runs = 1), plain, "limits.build_runs keys the caches");
    assert_eq!(key(&|c| c.limits.build_widen_after += 1), plain, "limits.build_widen_after keys the caches");
}

#[test]
fn a_replay_setting_is_no_part_of_a_cache_key() {
    let key =
        |cfg: &Config| serde_json::to_string(&cfg.interpretation(&|p| p.clone(), Default::default())).expect("encodes");
    let plain = crate::support::config();
    let limits = serde_json::to_value(&plain.limits).expect("encodes");
    let names: Vec<&String> =
        limits.as_object().expect("a map").keys().filter(|k| k.starts_with("call_memo_")).collect();
    assert!(!names.is_empty(), "the replay settings are named call_memo_*");
    for name in names {
        let mut cfg = plain.clone();
        cfg.set(&format!("limits.{name}"), "1").expect("a setting");
        assert_ne!(serde_json::to_value(&cfg.limits).expect("encodes"), limits, "{name} was set");
        assert_eq!(key(&cfg), key(&plain), "limits.{name} keys the caches");
    }
}

#[test]
fn a_document_setting_is_no_part_of_the_kernel_s_key() {
    let key = |lookups: bool, edit: &dyn Fn(&mut Config)| {
        let mut cfg = crate::support::config();
        edit(&mut cfg);
        serde_json::to_string(&cfg.interpretation(&|p| p.clone(), Default::default()).kernel(lookups)).expect("encodes")
    };
    let plain = key(true, &|_| {});
    let stub =
        || Stub { args: None, until: None, result: StubResult::Plain(StubKind::Nothing), sets: Default::default() };
    let document: [Edit; 26] = [
        ("stubs", &|c| drop(c.stubs.insert("\\x".into(), stub()))),
        ("opaque_conditionals", &|c| c.opaque_conditionals.push("draft".into())),
        ("load.classes", &|c| c.load.classes = !c.load.classes),
        ("load.packages", &|c| c.load.packages = !c.load.packages),
        ("load.inputs", &|c| c.load.inputs = !c.load.inputs),
        ("load.expect", &|c| c.load.expect.push("beamer".into())),
        ("load.expect_detect", &|c| c.load.expect_detect = !c.load.expect_detect),
        ("load.alone", &|c| c.load.alone.push('x')),
        ("load.product", &|c| c.load.product.push('x')),
        ("interaction", &|c| c.interaction = satex::project::config::Interaction::Errorstopmode),
        ("answer", &|c| c.answer.push('y')),
        ("pretex", &|c| c.pretex.push_str("\\relax")),
        ("bib.early", &|c| c.bib.early = !c.bib.early),
        ("limits.build_runs", &|c| c.limits.build_runs += 1),
        ("at_letter", &|c| c.at_letter = !c.at_letter),
        ("call_rows", &|c| c.call_rows = !c.call_rows),
        ("shell_escape", &|c| c.shell_escape = Some(satex::project::config::ShellEscape::Full)),
        ("plugins.augment", &|c| c.plugins.augment.clear()),
        ("plugins.discovery", &|c| c.plugins.discovery = !c.plugins.discovery),
        ("plugins.docs", &|c| c.plugins.docs = !c.plugins.docs),
        ("analysis.assume_positions", &|c| c.analysis.assume_positions = !c.analysis.assume_positions),
        ("analysis.assume_package_random", &|c| c.analysis.assume_package_random = !c.analysis.assume_package_random),
        ("limits.choices", &|c| c.limits.choices += 1),
        ("limits.line_steps", &|c| c.limits.line_steps += 1),
        ("limits.site_forks", &|c| c.limits.site_forks += 1),
        ("the three at once", &|c| (c.load.classes, c.load.packages, c.load.inputs) = (false, false, false)),
    ];
    for (name, edit) in document {
        assert_eq!(key(true, edit), plain, "{name} keys the kernel");
        assert_eq!(key(false, edit), key(false, &|_| {}), "{name} keys the kernel of an engine that runs Lua");
    }
    let searched: [Edit; 3] = [
        ("search_paths", &|c| c.search_paths.push("lib".into())),
        ("paths.output_directory", &|c| c.paths.output_directory.push_str("build")),
        ("load.build_files", &|c| c.load.build_files = !c.load.build_files),
    ];
    for (name, edit) in searched {
        assert_eq!(key(true, edit), plain, "{name} keys a kernel that checks its lookups");
        assert_ne!(key(false, edit), key(false, &|_| {}), "{name} does not key a kernel that checks no lookup");
    }
    let read: [Edit; 3] = [
        ("limits.nesting", &|c| c.limits.nesting += 1),
        ("load.skip", &|c| c.load.skip.push("x".into())),
        ("load.format", &|c| c.load.format = !c.load.format),
    ];
    for (name, edit) in read {
        assert_ne!(key(true, edit), plain, "{name} does not key the kernel");
    }
}

#[test]
fn a_kernel_cache_serves_every_document_setting_and_only_where_its_files_are_found() {
    if !installed() {
        return;
    }
    const DOC: &str = "\\documentclass{article}\n\\begin{document}\n\\shadowed x\n\\end{document}\n";
    // none is seeded: a kernel's bytes name the trees of the run that built it
    let [stock, shadow, suite] = ["kernel-stock", "kernel-shadow", "kernel-suite"].map(project);
    let on = |cache: &Path| Config {
        cache: Cache { dir: Some(cache.join("cache")), document: false, ..Default::default() },
        ..crate::support::config()
    };
    let mut bites = on(&stock);
    let stub = Stub {
        args: Some("m".into()),
        until: None,
        result: StubResult::Plain(StubKind::Nothing),
        sets: Default::default(),
    };
    bites.stubs.insert("\\@gobble".into(), stub);
    bites.opaque_conditionals = vec!["@tempswa".into()];
    (bites.load.classes, bites.load.packages, bites.load.inputs) = (false, false, false);
    (bites.pretex, bites.search_paths) = ("\\def\\pre{}".into(), vec![stock.join("lib")]);
    let kernel = |a: &Analysis| a.format.as_ref().and_then(|f| f.cache.clone()).expect("a kernel cache");
    let built = |a: &Analysis| a.format.as_ref().is_some_and(|f| !f.cached);
    let codes =
        |a: &Analysis| a.facts.diagnostics.iter().map(|d| (d.code.as_str(), d.span, d.count)).collect::<Vec<_>>();
    let undefined = |a: &Analysis| crate::support::undefined(a, "shadowed");
    let first = analyze(&stock, "\\relax\n", &bites);
    assert!(built(&first), "the test's own cache held a kernel");
    let default = analyze(&suite, "\\relax\n", &on(&suite));
    let bytes = |a: &Analysis| std::fs::read(kernel(a)).expect("the kernel cache");
    assert!(bytes(&first) == bytes(&default), "document settings changed the kernel");
    let plain = analyze(&stock, DOC, &on(&stock));
    assert!(!built(&plain) && kernel(&plain) == kernel(&first), "a default run built its own kernel");
    assert!(undefined(&plain), "\\shadowed is defined without the project's file");
    std::fs::write(shadow.join("fonttext.cfg"), "\\input fonttext.ltx\n\\def\\shadowed{}\n").expect("fonttext.cfg");
    let own = analyze(&shadow, DOC, &on(&stock));
    assert!(
        built(&own) && kernel(&own) != kernel(&first),
        "the shared kernel served a project with its own kernel file"
    );
    assert!(!undefined(&own), "the project's fonttext.cfg was not read: {:?}", codes(&own));
    let warm = analyze(&shadow, DOC, &on(&stock));
    assert!(!built(&warm) && kernel(&warm) == kernel(&own), "the project's kernel was built again");
    assert_eq!(codes(&warm), codes(&own));
    let again = analyze(&stock, DOC, &on(&stock));
    assert!(!built(&again) && kernel(&again) == kernel(&first), "the project's kernel became the shared one");
    assert_eq!(codes(&again), codes(&plain));
    let _ = (std::fs::remove_dir_all(stock), std::fs::remove_dir_all(shadow), std::fs::remove_dir_all(suite));
}

fn small_kernel(dir: &Path, text: &str) -> Config {
    let tree = dir.join("texmf-dist");
    std::fs::create_dir_all(tree.join("tex/plain")).expect("the tree");
    let kernel = format!("\\catcode`\\{{=1 \\catcode`\\}}=2 {text}\n");
    std::fs::write(tree.join("tex/plain/plain.tex"), kernel).expect("plain.tex");
    let mut plain = Config { kernel: Some(satex::plugins::Kernel::Plain), ..config(dir) };
    (plain.texmf.roots, plain.texmf.kpsewhich) = (vec![tree], false);
    plain
}

#[test]
fn an_engine_has_one_kernel_however_a_run_names_it() {
    use satex::project::config::{Clock, Engine};
    let dir = project("kernel-engine");
    let plain = small_kernel(&dir, "\\def\\kernel{}");
    let run = |source: &str, edit: &dyn Fn(&mut Config)| {
        let mut cfg = plain.clone();
        edit(&mut cfg);
        let a = analyze(&dir, source, &cfg);
        let format = a.format.expect("a kernel");
        (a.plugins.engine, format.cache.expect("cached"), format.cached)
    };
    for engine in [Engine::PdfTeX, Engine::LuaTeX] {
        let (named, kernel, cached) = run("\\relax\n", &|c| c.engine = Some(engine));
        assert!(!cached && named == engine, "{named:?}");
        let comment = format!("% !TeX program = {}\n\\relax\n", engine.program());
        let unknown: &dyn Fn(&mut Config) = &|c| (c.engine, c.clock) = (Some(engine), Clock::Unknown);
        for (how, again) in [("comment", run(&comment, &|_| {})), ("clock", run("\\relax\n", unknown))] {
            assert_eq!(again, (engine, kernel.clone(), true), "{how}");
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_kernel_that_asked_for_a_setting_is_served_only_where_the_answer_is_the_same() {
    use satex::project::config::ShellEscape;
    let dir = project("kernel-asked");
    let plain = small_kernel(&dir, "\\edef\\shell{\\number\\pdfshellescape}");
    let run = |edit: &dyn Fn(&mut Config)| {
        let mut cfg = plain.clone();
        edit(&mut cfg);
        let a = analyze(&dir, "\\relax\n", &cfg);
        let shell = a.interner.lookup("shell").and_then(|s| a.env.meaning(s).as_macro().cloned());
        let text = shell.map(|m| satex::engine::tex::detokenize(&m.replacement_text, &a.interner));
        (text, a.format.is_some_and(|f| f.cached))
    };
    let access = |mode| run(&|c| c.shell_escape = Some(mode));
    let answers = [ShellEscape::default(), ShellEscape::Full].map(|mode| (access(mode), access(mode)));
    for ((first, built), (second, served)) in &answers {
        assert!(!built && *served, "each access builds one kernel: {answers:?}");
        assert!(first.is_some() && first == second, "{answers:?}");
    }
    assert_ne!(answers[0].0.0, answers[1].0.0, "one access read the other's kernel");
    let other = run(&|c| c.analysis.assume_positions = !c.analysis.assume_positions);
    assert_eq!(other, (answers[0].0.0.clone(), true), "a setting the kernel never asked for keys it");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_fast_path_builds_the_kernel_the_full_machine_builds() {
    if !installed() {
        return;
    }
    let (fast, full) = (project("kernel-fast"), project("kernel-full"));
    let off = Config { fast: false, ..config(&full) };
    let (a, b) = (analyze(&fast, "\\relax\n", &config(&fast)), analyze(&full, "\\relax\n", &off));
    let format = |a: &Analysis| a.format.clone().filter(|f| !f.cached).expect("a kernel built here");
    let bytes = |a: &Analysis| std::fs::read(format(a).cache.expect("a kernel cache")).expect("the kernel cache");
    assert!(format(&a).fast > 0, "the fast path expanded nothing");
    assert_eq!(format(&a).steps, format(&b).steps, "the two count steps otherwise");
    assert!(bytes(&a) == bytes(&b), "the fast path built another kernel");
    let _ = (std::fs::remove_dir_all(fast), std::fs::remove_dir_all(full));
}

fn own_kernel(defs: &str, piece: &str, n: usize, used: &str, uses: usize) -> (u64, u64) {
    own_kernel_by(defs, piece, n, used, uses, true)
}

fn own_kernel_by(defs: &str, piece: &str, n: usize, used: &str, uses: usize, fast: bool) -> (u64, u64) {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    (defs, piece, used, fast).hash(&mut h);
    let dir = project(&format!("own-kernel-{:x}-{n}-{uses}", h.finish()));
    let kernel = format!(
        "\\catcode`\\{{=1 \\catcode`\\}}=2 \\catcode`\\#=6\n{defs}\n\\def\\pieces{{{}}}\n{}\n",
        piece.repeat(n),
        used.repeat(uses)
    );
    let tree = dir.join("texmf-dist");
    std::fs::create_dir_all(tree.join("tex/plain")).expect("the tree");
    std::fs::write(tree.join("tex/plain/plain.tex"), kernel).expect("plain.tex");
    let mut cfg = Config { kernel: Some(satex::plugins::Kernel::Plain), fast, ..config(&dir) };
    (cfg.texmf.roots, cfg.texmf.kpsewhich) = (vec![tree], false);
    let format = analyze(&dir, "\\relax\n", &cfg).format.filter(|f| !f.cached).expect("a kernel built here");
    let _ = std::fs::remove_dir_all(dir);
    (format.steps - format.fast, format.fast)
}

const PIECES: usize = 8;

#[test]
fn the_fast_path_counts_the_tokens_tex_reads() {
    if !installed() {
        return;
    }
    let defs = "\\def\\a{\\b}\\def\\b{}\\countdef\\c=10 \\c=3 \\def\\r#1{\\if#1\\string^3\\fi}\\def\\l{ab}";
    let pieces = [
        "\\ifdefined\\a\\fi",
        "\\ifnum1<2 \\fi",
        "\\ifcsname a\\endcsname\\a\\fi",
        "\\romannumeral-`0\\a",
        "\\expandafter\\a\\the\\c",
        "\\expandafter\\a\\detokenize{\\a}",
        "\\ifnum\\numexpr(1+1)*2\\relax>1 \\a\\fi",
        "\\ifnum\\c=0\\a\\fi",
        "\\number\\the\\c",
        "\\r a",
        "\\expandafter\\ifx\\csname zz\\endcsname\\relax\\a\\fi",
        "\\csname z\\a\\endcsname",
        "\\ifnum\\numexpr\\tolerance=1 \\a\\fi",
    ];
    let edef = pieces.map(|p| (p, "\\edef\\y{\\pieces}"));
    for (piece, used) in edef.into_iter().chain([("\\xdef\\l{\\l,x}", "\\pieces")]) {
        let count = |fast| {
            let (full, tier) = own_kernel_by(defs, piece, PIECES, used, 1, fast);
            full + tier
        };
        assert_eq!(count(true), count(false), "{piece}");
    }
}

/// tex.web §§ 472, 1370
#[test]
fn the_fast_path_prints_names_and_texts() {
    if !installed() {
        return;
    }
    let defs = "\\def\\x{ab}\\def\\drop#1{}\\def\\droptwo#1#2{}";
    let piece = "\\expandafter\\drop\\expandafter{\\detokenize\\expandafter{\\x}}\\expandafter\\droptwo\\string\\x";
    let build = |n, uses| own_kernel(defs, piece, n, "\\edef\\y{\\pieces}", uses);
    let (once, twice, more) = (build(PIECES, 1), build(PIECES, 2), (build(2 * PIECES, 1), build(2 * PIECES, 2)));
    assert!(more.0.1 > once.1, "the fast tier read nothing of the pieces");
    assert_eq!(more.1.0 - more.0.0, twice.0 - once.0, "the full machine read part of a piece");
}

/// tex.web § 403: TeX expands before the `{` of a general text.
#[test]
fn the_fast_path_expands_before_a_general_text() {
    if !installed() {
        return;
    }
    let build = |n| own_kernel("\\def\\x{ab}", "\\unexpanded\\expandafter{\\x}", n, "\\edef\\y{\\pieces}", 1).1;
    let (one, two, three) = (build(PIECES), build(2 * PIECES), build(3 * PIECES));
    assert!(two > one, "the fast tier read nothing before the general texts");
    assert_eq!(three - two, two - one, "pieces alike are not read alike");
}

#[test]
fn the_fast_path_binds_arguments_that_end_far_behind() {
    if !installed() {
        return;
    }
    const FAR: usize = 100;
    let defs = format!("\\def\\x{{{}}}\\def\\take#1\\stop{{}}", "a".repeat(FAR));
    let build = |n, uses| own_kernel(&defs, "\\expandafter\\take\\x\\stop", n, "\\edef\\y{\\pieces}", uses);
    let (once, twice, more) = (build(PIECES, 1), build(PIECES, 2), (build(2 * PIECES, 1), build(2 * PIECES, 2)));
    assert!(more.0.1 - once.1 > (PIECES * FAR) as u64, "the fast tier did not read the arguments");
    assert_eq!(more.1.0 - more.0.0, twice.0 - once.0, "the full machine read part of a piece");
}

#[test]
fn a_kernel_is_the_same_under_every_limit_of_the_document() {
    if !installed() {
        return;
    }
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/documents/cut_inside_library_call/main.tex");
    let source = std::fs::read_to_string(fixture).expect("the fixture");
    let (shared, fresh) = (project("kernel-config-shared"), project("kernel-config-fresh"));
    let mut other = config(&shared);
    (other.limits.choices, other.limits.site_forks, other.call_rows) = (1, 1, false);
    let first = analyze(&shared, "\\relax\n", &other);
    let cut = |dir: &Path| Config {
        limits: satex::project::config::Limits { line_steps: 1_000_000, ..config(dir).limits },
        ..config(dir)
    };
    let after = analyze(&shared, &source, &cut(&shared));
    let alone = analyze(&fresh, &source, &cut(&fresh));
    let steps = |a: &Analysis| a.steps - a.load_steps;
    let codes =
        |a: &Analysis| a.facts.diagnostics.iter().map(|d| (d.code.as_str(), d.span, d.count)).collect::<Vec<_>>();
    let kernel = |a: &Analysis| a.format.as_ref().and_then(|f| f.cache.clone()).expect("a kernel cache");
    let bytes = |a: &Analysis| std::fs::read(kernel(a)).expect("the kernel cache");
    assert_eq!(kernel(&after), kernel(&first), "a limit of the document keys the kernel");
    assert!(bytes(&first) == bytes(&alone), "a limit of the document changed the kernel");
    assert_eq!(steps(&after), steps(&alone));
    assert_eq!(codes(&after), codes(&alone));
    let _ = (std::fs::remove_dir_all(shared), std::fs::remove_dir_all(fresh));
}

#[test]
fn a_load_that_clears_a_title_field_replays_alike() {
    if !installed() {
        return;
    }
    const DOC: &str = "\\documentclass{article}\n\\title{A}\\author{B}\n\\usepackage{cleared}\n\\begin{document}\nx\n\\end{document}\n";
    let dir = seeded("metadata-cleared");
    std::fs::write(dir.join("cleared.sty"), "\\gdef\\@title{}\n").expect("cleared.sty");
    let fields = |a: &Analysis| a.metadata.iter().map(|m| format!("{}={}", m.field, m.text)).collect::<Vec<_>>();
    let cold = run(&dir, DOC);
    let warm = run(&dir, DOC);
    assert_eq!((count_of(&cold, "internal-error"), count_of(&warm, "internal-error")), (0, 0));
    assert_eq!(fields(&cold), ["author=B"], "cold");
    assert_eq!(fields(&cold), fields(&warm), "warm replay");
}

/// Tests, editors and jobs share one cache, so a run finds any part of it filled, by itself or by another document.
fn agrees_in_every_state_of_the_cache(name: &str, source: &str, neighbour: &str, own_halves: bool) {
    if !installed() {
        return;
    }
    let dir = seeded(name);
    let cache = dir.join("cache");
    let said = || crate::incremental::said_but_steps(&analyze(&dir, source, &config(&dir)));
    let packages = || {
        let files = std::fs::read_dir(&cache).unwrap().flatten().map(|e| e.path());
        let is = |p: &PathBuf| {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            name.starts_with("package-") && name.ends_with(".postcard")
        };
        let mut all: Vec<PathBuf> = files.filter(is).collect();
        all.sort();
        all
    };
    let cold = said();
    let own = packages();
    assert!(own.len() > 3, "the run stored packages: {own:?}");
    let mut wrong = Vec::new();
    let mut compare = |state: &str, now: &[String]| {
        if let Some((at, now, was)) = satex_oracle::session::first_difference(now, &cold) {
            wrong.push(format!("{state}: line {at} says {now:?}, not {was:?}"));
        }
    };
    compare("full", &said());
    for part in 0..if own_halves { 2 } else { 0 } {
        own.iter().skip(part).step_by(2).for_each(|p| std::fs::remove_file(p).unwrap());
        compare(["every second package", "every other second package"][part], &said());
    }
    packages().iter().for_each(|p| std::fs::remove_file(p).unwrap());
    analyze(&dir, neighbour, &config(&dir));
    compare("filled by another document", &said());
    let theirs: Vec<(PathBuf, Vec<u8>)> =
        packages().into_iter().map(|p| (p.clone(), std::fs::read(p).unwrap())).collect();
    own.iter().for_each(|p| _ = std::fs::remove_file(p));
    said();
    for part in 0..2 {
        theirs.iter().skip(part).step_by(2).for_each(|(p, bytes)| std::fs::write(p, bytes).unwrap());
        compare(["half of it from another document", "all of it from another document"][part], &said());
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_document_reads_the_same_in_every_state_of_the_cache() {
    let source = crate::incremental::every_kind_of_line(2);
    let neighbour = "\\documentclass[11pt]{report}\n\\usepackage[dvipsnames]{xcolor}\n\\usepackage{amsmath,graphicx}\n\
        \\begin{document}\n\\chapter{A}\n\\end{document}\n";
    agrees_in_every_state_of_the_cache("states", &source, neighbour, true);
}

#[test]
fn a_tagged_document_reads_the_same_in_every_state_of_the_cache() {
    let tagged = |class: &str, body: &str| {
        format!(
            "\\DocumentMetadata{{lang=en,tagging=on}}\n\\documentclass{{{class}}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"
        )
    };
    let (source, neighbour) = (tagged("article", "\\section{A}"), tagged("report", "\\chapter{B} $x$"));
    agrees_in_every_state_of_the_cache("tagged-states", &source, &neighbour, false);
}

/// A package's first use of a line of the kernel is its own, whatever used the line before it where it was stored.
#[test]
fn a_package_stored_after_any_other_reads_the_same() {
    if !installed() {
        return;
    }
    let source = crate::incremental::every_kind_of_line(1);
    let said = |dir: &Path| -> Vec<String> {
        let here = dir.display().to_string();
        let lines = crate::incremental::said_but_steps(&analyze(dir, &source, &config(dir)));
        lines.into_iter().map(|line| line.replace(&here, "")).collect()
    };
    let of = |name: &str, before: Option<&str>| {
        let dir = seeded(name);
        if let Some(packages) = before {
            let text = format!("\\documentclass{{article}}\n{packages}\n\\begin{{document}}\nx\n\\end{{document}}\n");
            analyze(&dir, &text, &config(&dir));
        }
        let said = said(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        said
    };
    let cold = of("stored-cold", None);
    let mut wrong = Vec::new();
    for (i, packages) in [
        "\\usepackage{xcolor}\\usepackage{amsmath}",
        "\\usepackage[dvipsnames]{xcolor}\\usepackage{amsmath}",
        "\\usepackage[demo]{graphicx}\\usepackage{amsmath}",
        "\\usepackage[margin=2cm]{geometry}\\usepackage{amsmath}",
        "\\usepackage[T1]{fontenc}\\usepackage{amsopn}",
        "\\usepackage[utf8]{inputenc}\\usepackage[ngerman]{babel}\\usepackage{amsmath}",
    ]
    .into_iter()
    .enumerate()
    {
        if let Some((_, now, was)) =
            satex_oracle::session::first_difference(&of(&format!("stored-{i}"), Some(packages)), &cold)
        {
            wrong.push(format!("after {packages}: {now:?}, not {was:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
