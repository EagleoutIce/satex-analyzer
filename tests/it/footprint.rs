//! Footprints: what loading a package or class file read and wrote, noted by the run itself
//! (`satex::analysis::footprint`). The fixture packages under `tests/fixtures/pkg` hold one
//! line per class of write, read and mention.

use std::path::{Path, PathBuf};

use satex::analysis::footprint::{Footprint, Guard};
use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Cache, Config};

/// A project holding the fixture packages, with its own cache next to a seeded kernel.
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

/// The run of a document that loads `packages`, in this order.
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

/// The footprint of one fixture loaded by a document.
fn of(name: &str, package: &str) -> Footprint {
    let dir = project(name);
    footprint(&loading(&dir, &[package], &config(&dir)), package)
}

/// What two footprints differ in, entry by entry.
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

/// Intuition: whether two packages clash on a name depends on what each knew of it when it wrote
/// it. `\def` knows nothing (the last load wins), `\newcommand` and `\providecommand` asked whether
/// it was defined (one errors, one skips), a `\let\old\x` before `\def\x` read its text (a patch).
/// The run notes this itself. Bug class pinned: the class was guessed from the defining command's
/// spelling (`by.starts_with("new")`), which no user-defined definer has.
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
    // a run of the same definer: each asks about its own name, none is classed by another's read
    for name in ["fpwa", "fpwb", "fpwc", "fpwd", "fpwe", "fpwf", "fpwg", "fpwh"] {
        assert_eq!(guard(&f, name), Some(Guard::Test), "{name}");
    }
    let public: Vec<&str> = f.writes.iter().filter(|w| w.public && w.line.is_some()).map(|w| w.name.as_str()).collect();
    assert!(public.contains(&"fpwnew") && public.contains(&"textbf"), "{public:?}");
    assert!(f.settled);
}

/// Intuition: an assignment changes a value, not what the name is. `\parindent=0pt` writes the
/// value blindly, and `\ifdim\parskip>0pt` reads a value the package never writes: another
/// package that sets `\parskip` before this one changes what it does.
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

/// Intuition: code a package defers runs after its load, in a state the load never saw. Its
/// write is known (the definition stands in the package's lines), what it had read is not.
/// A generic `cmd` hook rewrites the command it hooks: that is a write of `\footnote`.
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
    // its own names are no mentions, and the kernel's code that ran for it is not its text
    assert!(!f.mentions.iter().any(|m| m == "fpwold" || m == "fpwblind" || m.contains('@')), "{:?}", f.mentions);
}

/// Intuition: `\ProcessOptions` makes every declared option `\relax`, so the end state has none.
/// The footprint lists what the file declared. An allocated register is counted and is no name:
/// its number differs in every document. Bug pinned: the TeX Live index held no option at all
/// and listed `\count286` as a name two packages both define.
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

/// Intuition: what a package asks about another is a read of the name that says it is loaded
/// (`\ver@fpwrites.sty`): its footprint holds only beside the same answer. A local definition
/// inside a group is gone at the group's end, so a test after it reads what was there before.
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
    // the file loaded inside has its own footprint, and its names are not this file's
    assert!(guard(&f, "fpinner").is_none());
    let inner = of("reads-inner", "fpinner");
    assert_eq!(guard(&inner, "fpinner"), Some(Guard::Test));
    assert_eq!(inner.options, ["deep"]);
}

/// Intuition: a cache must not change an answer. A served load hands back the record its read
/// noted, also for a file loaded inside another, whose line a later run stores as one segment
/// with the load.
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

/// Intuition: what a package reads does not depend on whether a cache was on.
/// RED (tests/known-red.txt): a call replayed from its summary ([`satex::analysis::machine`]'s
/// kept effects) notes the reads the call made as reads of the text, and none of its tests. A run
/// that records a package cache replays fewer calls, so the two differ in the kernel's names
/// (`\@pkgextension` compared by `\ifx`: a test in one, a text read in the other).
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

/// Intuition: `satex lint mypkg.sty` runs the file alone, in a document made for it. An author
/// must get the footprint a user's document gives the package.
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
        // What the kernel's code reads and keeps for the file (`\@currext`) depends on the state
        // the load begins in, and alone no class was loaded: the names compared are those the
        // file's lines spell.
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

/// Intuition: a footprint says what is absent only if the run saw everything. After a fatal
/// stop the names seen so far are listed, and nothing may be concluded from what is missing.
#[test]
fn a_run_that_stops_early_settles_no_footprint() {
    if !crate::support::installed_file_has("fontspec.sty", "fontspec") {
        return;
    }
    let dir = project("unsettled");
    let a = loading(&dir, &["fpwrites", "fontspec"], &config(&dir));
    let f = footprint(&a, "fpwrites");
    assert!(!f.settled);
    assert_eq!(guard(&f, "fpwnew"), Some(Guard::Test));
}
