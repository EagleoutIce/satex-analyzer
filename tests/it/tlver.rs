//! `satex cache tlver` extraction on a real TeX Live with one fixture package (`tests/fixtures/tlver`): what a
//! run records per file is what the version database later answers, so a fact lost here is "unknown"
//! or "no" in every release.

use satex::tlver::extract::{Blob, Blobs, FileRow, Shard, build, probe_in};
use satex::tlver::{Avail, Db, EXTRACTOR, NameKind, TlDb, VersionInfo};
use std::path::PathBuf;

/// The installation's `texmf-dist`, or none without TeX.
fn dist() -> Option<PathBuf> {
    let out = std::process::Command::new("kpsewhich").args(["-var-value", "TEXMFDIST"]).output().ok()?;
    let d = PathBuf::from(String::from_utf8(out.stdout).ok()?.trim());
    d.join("tex/latex/base/latex.ltx").is_file().then_some(d)
}

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tlver")
}

const PKG: &str = "tex/latex/tlvopt/tlvopt.sty";

/// The fixture package's run, with the blob of every file it read.
fn run() -> Option<Vec<(String, Blob)>> {
    let Some(dist) = dist() else {
        assert!(!std::env::var("SATEX_REQUIRE_TEX").is_ok_and(|v| v != "0"), "SATEX_REQUIRE_TEX, but no TeX Live");
        return None;
    };
    Some(probe_in(&[fixture(), dist], Some("tlvopt.sty")))
}

/// F1: `\ProcessOptions` relaxes every `\ds@opt` it ran, so the end state has no options. They must
/// still be rows of the declaring file, or `TlDb::option` and the lint's option rows never see one.
/// The run also names what the file loads.
#[test]
fn options_survive_process_options() {
    let Some(blobs) = run() else { return };
    let (_, pkg) = blobs.iter().find(|(p, _)| p == PKG).expect("the fixture's blob");
    assert_eq!(pkg.status, satex::tlver::extract::Status::Ok, "{:?}", pkg.status);
    let options: Vec<&str> = pkg.names.iter().filter(|n| n.1 == NameKind::Option).map(|n| n.0.as_str()).collect();
    assert_eq!(options, ["ds@alpha", "ds@beta"]);
    assert!(pkg.names.iter().any(|n| n.0 == "tlvoptcmd" && n.1 == NameKind::Macro));
    assert!(pkg.loads.iter().any(|l| l.ends_with("/keyval.sty")), "{:?}", pkg.loads);

    // through the database: declared options are present, an undeclared one unknown (a key, `\DeclareOption*`)
    let files: Vec<FileRow> = (0..)
        .zip(&blobs)
        .map(|(digest, (p, _))| FileRow {
            path: p.clone(),
            package: String::new(),
            digest,
            ident: None,
            releases: Vec::new(),
        })
        .collect();
    let version = VersionInfo { year: 2026, id: "t".into(), kernel_date: "k".into(), release: "k".into() };
    let shard = Shard { extractor: EXTRACTOR.into(), version, files };
    let blobs: Blobs = (0..).zip(blobs).map(|(digest, (_, b))| ((digest, "k".to_string()), b)).collect();
    let db = Db::open(build(vec![shard], &blobs, true).unwrap().encode()).unwrap();
    assert_eq!(db.option("tlvopt.sty", "alpha").at(0), Avail::Yes);
    assert_eq!(db.option("tlvopt.sty", "gamma").at(0), Avail::Unknown);
    assert!(db.loads("tlvopt.sty").iter().any(|l| l.provider.file.ends_with("/keyval.sty")));
}

/// F2: a register allocated by number lives under satex's own name (`\u{2}count…`). Stored as a name,
/// every two packages allocating registers "shared" names (memoir and hyperref: 5 of 27).
#[test]
fn no_allocation_slots_are_names() {
    let Some(blobs) = run() else { return };
    let slots: Vec<&String> = blobs
        .iter()
        .flat_map(|(_, b)| b.names.iter().map(|n| &n.0))
        .filter(|n| n.starts_with(satex::analysis::machine::REGISTER_PREFIX))
        .collect();
    assert!(slots.is_empty(), "{slots:?}");
    let (_, pkg) = blobs.iter().find(|(p, _)| p == PKG).unwrap();
    assert!(pkg.names.iter().any(|n| n.0 == "tlvopt@count" && n.1 == NameKind::Count));
}

/// What `satex query compat` asked once is settled: a second run of an unchanged document reads the database and
/// writes nothing. It ran the packages without an answer again and rewrote every layer, so the cost grew with the
/// database, not with the document.
#[test]
fn a_second_compat_query_leaves_the_database_alone() {
    let Some(dist) = dist() else { return };
    if !dist.parent().is_some_and(|root| root.join("tlpkg/texlive.tlpdb").is_file()) {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("compat-twice"));
    let cache = crate::support::own_cache(dir.join("cache"));
    let document = "\\documentclass{article}\n\\begin{document}\n\\section{A}\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), document).unwrap();
    let compat = || {
        let mut command = crate::support::satex();
        command.env("SATEX_CACHE", &cache).args(["query", "compat", "-f", "main.tex"]).current_dir(&dir);
        let out = command.output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(!said.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
        let mut files: Vec<_> = walkdir::WalkDir::new(cache.join("tlver"))
            .into_iter()
            .flatten()
            .filter(|e| e.file_type().is_file())
            .map(|e| (e.path().to_path_buf(), e.metadata().unwrap().modified().unwrap()))
            .collect();
        files.sort();
        (said, files)
    };
    let first = compat();
    assert!(first.1.iter().any(|(p, _)| p.ends_with("db.tlv")), "{:?}", first.1);
    assert_eq!(compat(), first);
    // a database that is gone is made again from the layers
    std::fs::remove_file(cache.join("tlver/db.tlv")).unwrap();
    assert_eq!(compat().0, first.0);
}
