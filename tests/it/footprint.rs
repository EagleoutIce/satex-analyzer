//! Footprints: what loading a package or class file read and wrote, noted by the run itself
//! (`satex::analysis::footprint`).

use std::path::{Path, PathBuf};

use satex::analysis::footprint::{Footprint, Guard};
use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Cache, Config};

fn project(name: &str) -> PathBuf {
    let dir = crate::support::tmp_root().join(format!("satex-footprint-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("cache")).expect("temporary directory");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pkg");
    for entry in std::fs::read_dir(fixtures).expect("fixtures").flatten() {
        std::fs::copy(entry.path(), dir.join(entry.file_name())).expect("a fixture copied");
    }
    crate::support::seed_kernel(&config(&dir));
    dir
}

fn config(dir: &Path) -> Config {
    Config {
        cache: Cache { dir: Some(dir.join("cache")), document: false, ..Default::default() },
        ..crate::support::config()
    }
}

fn loading(dir: &Path, packages: &[&str], cfg: &Config) -> Analysis {
    let uses: String = packages.iter().map(|p| format!("\\usepackage{{{p}}}\n")).collect();
    let source = format!("\\documentclass{{article}}\n{uses}\\begin{{document}}\nx\n\\end{{document}}\n");
    let path = dir.join("doc.tex");
    std::fs::write(&path, &source).expect("doc.tex");
    Machine::analyze(&source, Some(&path), cfg)
}

fn footprint(a: &Analysis, package: &str) -> Footprint {
    Footprint::of(a, Footprint::file(a, package).unwrap_or_else(|| panic!("{package} was loaded")))
}

fn of(name: &str, package: &str) -> Footprint {
    let dir = project(name);
    footprint(&loading(&dir, &[package], &config(&dir)), package)
}

fn differences(a: &Footprint, b: &Footprint) -> String {
    let rows = |f: &Footprint| {
        let mut rows: Vec<String> = f.writes.iter().map(|w| format!("{w:?}")).collect();
        rows.extend(f.reads.iter().flatten().map(|r| format!("read {r:?}")));
        let rest = (&f.provides, &f.mentions, &f.patterns, &f.loads, &f.options, &f.catcodes, &f.allocs, f.settled);
        rows.push(format!("{rest:?} reads known {}", f.reads.is_some()));
        rows
    };
    let (a, b) = (rows(a), rows(b));
    let only = |x: &[String], y: &[String], side: &str| {
        x.iter().filter(|r| !y.contains(r)).map(|r| format!("{side} {r}\n")).collect::<String>()
    };
    only(&a, &b, "<") + &only(&b, &a, ">")
}

fn guard(f: &Footprint, name: &str) -> Option<Guard> {
    f.writes.iter().find(|w| w.name == name).map(|w| w.guard)
}

fn read<'a>(f: &'a Footprint, name: &str) -> Option<&'a satex::analysis::footprint::Parts> {
    f.reads.as_ref()?.iter().find(|(n, _)| n == name).map(|(_, parts)| parts)
}

#[test]
fn a_write_is_classed_by_what_the_file_had_read_of_the_name() {
    if !crate::support::installed() {
        return;
    }
    let f = of("classes", "fpwrites");
    assert_eq!(guard(&f, "fpwblind"), Some(Guard::Blind), "{:?}", f.writes);
    assert_eq!(guard(&f, "fpwnew"), Some(Guard::Test));
    assert_eq!(guard(&f, "fpwprovide"), Some(Guard::Test));
    assert_eq!(guard(&f, "textbf"), Some(Guard::Text));
    assert_eq!(guard(&f, "fpwold"), Some(Guard::Blind));
    for name in ["fpwa", "fpwb", "fpwc", "fpwd", "fpwe", "fpwf", "fpwg", "fpwh"] {
        assert_eq!(guard(&f, name), Some(Guard::Test), "{name}");
    }
    let public: Vec<&str> = f.writes.iter().filter(|w| w.public && w.line.is_some()).map(|w| w.name.as_str()).collect();
    assert!(public.contains(&"fpwnew") && public.contains(&"textbf"), "{public:?}");
    assert!(f.settled);
}

#[test]
fn values_assigned_and_tested_are_writes_and_reads_of_the_value() {
    if !crate::support::installed() {
        return;
    }
    let f = of("values", "fpwrites");
    let parindent = f.writes.iter().find(|w| w.name == "parindent").expect("\\parindent is written");
    assert!(!parindent.meaning && parindent.guard == Guard::Blind, "{parindent:?}");
    assert!(read(&f, "parskip").is_some_and(|p| p.value), "{:?}", read(&f, "parskip"));
    assert!(guard(&f, "parskip").is_none());
}

#[test]
fn a_deferred_write_and_a_hooked_command_are_writes_made_later() {
    if !crate::support::installed() {
        return;
    }
    let f = of("later", "fpwrites");
    assert_eq!(guard(&f, "fpwlater"), Some(Guard::Later), "{:?}", f.writes);
    for name in ["fpwhelper", "fpwhooked", "fpwundefinedhelper", "textit"] {
        assert!(f.mentions.iter().any(|m| m == name), "{name} is mentioned: {:?}", f.mentions);
    }
    assert!(!f.mentions.iter().any(|m| m == "fpwold" || m == "fpwblind" || m.contains('@')), "{:?}", f.mentions);
}

#[test]
fn options_survive_their_processing_and_allocation_slots_are_no_names() {
    if !crate::support::installed() {
        return;
    }
    let f = of("options", "fpwrites");
    assert_eq!(f.options, ["loud"]);
    assert_eq!(f.provides.as_ref().map(|p| p.0.as_str()), Some("fpwrites"), "{:?}", f.provides);
    assert!(f.allocs.iter().any(|(kind, n)| kind == "count" && *n == 1), "{:?}", f.allocs);
    assert!(guard(&f, "fpwcount").is_some());
    let odd = |name: &str| name.contains(|c: char| c < ' ');
    assert!(!f.writes.iter().any(|w| odd(&w.name)), "{:?}", f.writes);
    assert!(!f.reads.iter().flatten().any(|(name, _)| odd(name)));
}

#[test]
fn reads_of_names_the_file_never_writes_and_its_loads() {
    if !crate::support::installed() {
        return;
    }
    let f = of("reads", "fpreads");
    assert!(read(&f, "ver@fpwrites.sty").is_some_and(|p| p.test), "{:?}", f.reads);
    assert!(read(&f, "fpinner").is_some_and(|p| p.text), "what fpinner defines is read, not written");
    assert_eq!(guard(&f, "@title"), Some(Guard::Text), "an append reads the text");
    assert!(read(&f, "fprlocal").is_some_and(|p| p.test), "a local write hides no later read");
    assert_eq!(guard(&f, "fprwith"), Some(Guard::Blind));
    let loads: Vec<_> = f.loads.iter().map(|l| (l.name.as_str(), l.options.join(","))).collect();
    assert_eq!(loads, [("fpinner", "deep".to_string())]);
    assert!(!f.catcodes.is_empty(), "the active bar is a category code it leaves");
    assert!(guard(&f, "fpinner").is_none());
    let inner = of("reads-inner", "fpinner");
    assert_eq!(guard(&inner, "fpinner"), Some(Guard::Test));
    assert_eq!(inner.options, ["deep"]);
}

#[test]
fn a_cold_run_and_served_runs_give_the_same_footprint() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("coldwarm");
    let cfg = config(&dir);
    let runs: Vec<Analysis> = (0..3).map(|_| loading(&dir, &["fpwrites", "fpreads"], &cfg)).collect();
    assert!(runs[1].package_caches.iter().any(|(name, _, state)| name == "fpreads" && state == "cached"));
    for package in ["fpwrites", "fpreads", "fpinner"] {
        let cold = footprint(&runs[0], package);
        assert!(cold.reads.as_ref().is_some_and(|r| !r.is_empty()), "{package}");
        for served in &runs[1..] {
            let served = footprint(served, package);
            assert!(cold == served, "{package}:\n{}", differences(&cold, &served));
        }
    }
}

/// RED (tests/known-red.txt): a call replayed from its summary notes the reads as reads of the text, and none of its
/// tests.
#[test]
fn a_run_without_a_package_cache_gives_the_same_footprint() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("uncached");
    let cfg = config(&dir);
    let cold = loading(&dir, &["fpwrites", "fpreads"], &cfg);
    let off = Config { cache: Cache { enabled: false, ..cfg.cache.clone() }, ..cfg.clone() };
    let uncached = loading(&dir, &["fpwrites", "fpreads"], &off);
    let (cold, uncached) = (footprint(&cold, "fpreads"), footprint(&uncached, "fpreads"));
    assert!(cold == uncached, "{}", differences(&cold, &uncached));
}

#[test]
fn a_package_alone_has_the_footprint_it_has_in_a_document_that_loads_only_it() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("alone");
    let cfg = config(&dir);
    for package in ["fpwrites", "fpreads"] {
        let path = dir.join(format!("{package}.sty"));
        let source = std::fs::read_to_string(&path).expect("the fixture");
        let alone = Machine::analyze(&source, Some(&path), &cfg);
        let loaded = footprint(&loading(&dir, &[package], &cfg), package);
        let spelled = |f: Footprint| {
            let own = |name: &str| source.contains(&format!("\\{name}"));
            let reads = f.reads.map(|r| r.into_iter().filter(|(name, _)| own(name)).collect());
            let writes = f.writes.into_iter().filter(|w| own(&w.name)).collect();
            Footprint { reads, writes, ..f }
        };
        assert!(loaded.writes.iter().any(|w| w.public), "{package}");
        let (alone, loaded) = (spelled(Footprint::of(&alone, alone.main_file)), spelled(loaded));
        assert!(alone.reads.as_ref().is_some_and(|r| !r.is_empty()), "{package}");
        assert!(alone == loaded, "{package}:\n{}", differences(&alone, &loaded));
    }
}

#[test]
fn a_run_that_stops_early_settles_no_footprint() {
    if !crate::support::installed_file_has("fontspec.sty", "fontspec") {
        return;
    }
    let dir = project("unsettled");
    // fontspec ends a pdfTeX run, and a document that names no engine is run under one that suits it
    let cfg = Config { engine: Some(satex::project::config::Engine::PdfTeX), ..config(&dir) };
    let a = loading(&dir, &["fpwrites", "fontspec"], &cfg);
    let f = footprint(&a, "fpwrites");
    assert!(!f.settled);
    assert_eq!(guard(&f, "fpwnew"), Some(Guard::Test));
}
