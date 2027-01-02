//! `satex cache tlver` extraction on a real TeX Live with one fixture package (`tests/fixtures/tlver`): what a run
//! records per file is what the version database later answers, so a fact lost here is "unknown" or "no" in every
//! release.

use satex::tlver::extract::{Blob, Blobs, FileRow, Shard, build, probe_in};
use satex::tlver::{Avail, Db, EXTRACTOR, NameKind, TlDb, VersionInfo};
use std::path::PathBuf;

fn dist() -> Option<PathBuf> {
    let out = std::process::Command::new("kpsewhich").args(["-var-value", "TEXMFDIST"]).output().ok()?;
    let d = PathBuf::from(String::from_utf8(out.stdout).ok()?.trim());
    d.join("tex/latex/base/latex.ltx").is_file().then_some(d)
}

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tlver")
}

const PKG: &str = "tex/latex/tlvopt/tlvopt.sty";

fn run() -> Option<Vec<(String, Blob)>> {
    let Some(dist) = dist() else {
        assert!(!std::env::var("SATEX_REQUIRE_TEX").is_ok_and(|v| v != "0"), "SATEX_REQUIRE_TEX, but no TeX Live");
        return None;
    };
    Some(probe_in(&[fixture(), dist], Some("tlvopt.sty")))
}

#[test]
fn options_survive_process_options() {
    let Some(blobs) = run() else { return };
    let (_, pkg) = blobs.iter().find(|(p, _)| p == PKG).expect("the fixture's blob");
    assert_eq!(pkg.status, satex::tlver::extract::Status::Ok, "{:?}", pkg.status);
    let options: Vec<&str> = pkg.names.iter().filter(|n| n.1 == NameKind::Option).map(|n| n.0.as_str()).collect();
    assert_eq!(options, ["ds@alpha", "ds@beta"]);
    assert!(pkg.names.iter().any(|n| n.0 == "tlvoptcmd" && n.1 == NameKind::Macro));
    assert!(pkg.loads.iter().any(|l| l.ends_with("/keyval.sty")), "{:?}", pkg.loads);

    let files: Vec<FileRow> = (0..)
        .zip(&blobs)
        .map(|(digest, (p, _))| FileRow { path: p.clone(), digest, source: true, ..FileRow::default() })
        .collect();
    let version = VersionInfo { year: 2026, id: "t".into(), kernel_date: "k".into(), release: "k".into() };
    let shard = Shard { extractor: EXTRACTOR.into(), version, files };
    let blobs: Blobs = (0..).zip(blobs).map(|(digest, (_, b))| ((digest, "k".to_string()), b)).collect();
    let db = Db::open(build(vec![shard], |_| Ok(blobs.clone()), true).unwrap().encode()).unwrap();
    assert_eq!(db.option("tlvopt.sty", "alpha").at(0), Avail::Yes);
    assert_eq!(db.option("tlvopt.sty", "gamma").at(0), Avail::Unknown);
    assert!(db.loads("tlvopt.sty").iter().any(|l| l.provider.file.ends_with("/keyval.sty")));
}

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
    // a class with and without its ending, and no "no" about what the data may only lack
    let asked = ["article.cls", "article", r"\nosuchcommand", "nosuch.code.tex"];
    let mut command = crate::support::satex();
    command.env("SATEX_CACHE", &cache).args(["query", "tlver", "--format", "json"]).args(asked).current_dir(&dir);
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&command.output().unwrap().stdout).unwrap();
    let answer = |name: &str| {
        let row = rows.iter().find(|r| r["use"] == name).and_then(|r| r.as_object());
        row.and_then(|r| r.iter().find(|(k, _)| *k != "use")).and_then(|(_, v)| v.as_str())
    };
    // `article.sty` was asked for by `article` alone
    let said = ["article.cls", "article.sty", r"\nosuchcommand", "nosuch.code.tex"].map(answer);
    assert_eq!(said, [Some("ok"), Some("ok"), Some("?"), Some("?")], "{rows:?}");
    std::fs::remove_file(cache.join("tlver/db.tlv")).unwrap();
    assert_eq!(compat().0, first.0);
}

/// Findings kept from an unchanged file's last lint hold only for the version database they saw.
#[test]
fn kept_findings_follow_the_database_that_comes_and_goes() {
    let Some(dist) = dist() else { return };
    if !dist.parent().is_some_and(|root| root.join("tlpkg/texlive.tlpdb").is_file()) {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("clash-later"));
    let cache = crate::support::own_cache(dir.join("cache"));
    let package = "\\ProvidesPackage{box}\n\\newcommand\\openbox{x}\n";
    std::fs::write(dir.join("box.sty"), package).unwrap();
    let document = "\\documentclass{article}\n\\usepackage{amsthm}\n\\begin{document}\nx\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), document).unwrap();
    let satex = |args: &[&str]| {
        let mut command = crate::support::satex();
        let out = command.env("SATEX_CACHE", &cache).args(args).current_dir(&dir).output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let lint = || satex(&["lint", "-f", "box.sty", "--format", "compact"]);
    let without = lint();
    assert!(without.contains("no TeX Live version database"), "{without}");
    satex(&["query", "compat", "-f", "main.tex"]);
    let with = lint();
    assert!(with.contains("also defined by amsthm.sty"), "the database is there now: {with}");
    std::fs::remove_file(cache.join("tlver/db.tlv")).unwrap();
    assert_eq!(lint(), without, "the database is gone again");
}
