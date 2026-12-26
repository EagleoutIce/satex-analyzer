//! `satex query updates` (crates/cli/src/cli/updates.rs): installed releases against the newest, and what changed.
//! Offline: a folder stands in for CTAN, its JSON records and its archives read over `file://`.

use satex::analysis::machine::Machine;
use satex::cli::Output;
use satex::project::config::{Config, Load};
use satex::queries::query::Record;
use std::path::{Path, PathBuf};

const OLD: &str = "\\ProvidesPackage{demo}[2020/01/01 v1.0 Demo]
\\DeclareOption{draft}{}
\\ProcessOptions
\\newcommand\\demoa{old}
\\newcommand\\demob[1]{#1}
\\newenvironment{demobox}{[}{]}
\\def\\demo@x{1}
";

const NEW: &str = "\\ProvidesPackage{demo}[2024/05/01 v2.0 Demo]
\\DeclareOption{draft}{}
\\DeclareOption{final}{}
\\ProcessOptions
\\newcommand\\demoa[1]{new #1}
\\newcommand\\democ{}
\\newenvironment{demobox}{[}{]}
\\def\\demo@x{2}
";

/// A project loading `demo` v1.0, a fake CTAN whose record says `version` of `date`, and a
/// mirror holding the v2.0 sources. Returns the folder and a config reading them.
fn setup(tag: &str, version: &str, date: &str) -> (PathBuf, Config) {
    let dir = crate::support::tmp_root().join(format!("updates-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    for sub in ["ctan", "mirror/demo"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    std::fs::write(dir.join("demo.sty"), OLD).unwrap();
    std::fs::write(dir.join("mirror/demo/demo.sty"), NEW).unwrap();
    let record =
        format!(r#"{{"id":"demo","version":{{"number":"{version}","date":"{date}"}},"ctan":{{"path":"/demo"}}}}"#);
    std::fs::write(dir.join("ctan/demo.json"), record).unwrap();
    let mut cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let url = |p: &str| format!("file://{}", crate::support::tex_path(&dir.join(p)));
    cfg.updates.index = url("ctan/{name}.json");
    cfg.updates.archives = vec![url("mirror{path}")];
    (dir, cfg)
}

/// Where the suite's cache keeps records and releases.
fn updates() -> PathBuf {
    crate::support::test_cache().join("updates")
}

/// The `demo` row of `satex query updates` on a document loading it.
fn demo(dir: &Path, cfg: &Config) -> Record {
    let source = "\\documentclass{article}\n\\usepackage{demo}\n\\begin{document}\n\\end{document}\n";
    let analysis = Machine::analyze(source, Some(&dir.join("main.tex")), cfg);
    let Ok(Output::Records(rows)) = satex::cli::updates::run(&analysis, cfg) else { panic!("records") };
    rows.into_iter().find(|r| r["name"] == "demo").expect("a row for demo")
}

fn field(row: &Record, key: &str) -> String {
    row.get(key).map(|v| v.as_str().map_or(v.to_string(), str::to_string)).unwrap_or_default()
}

/// Intuition: the installed version is what `\ProvidesPackage` set when run, the newest what
/// the index record says, and an older date is outdated. Pins: both versions in the finding.
#[test]
fn an_older_release_is_outdated_with_both_versions() {
    if !crate::support::installed() {
        return;
    }
    let (dir, cfg) = setup("outdated", "2.0", "2024-05-01");
    let row = demo(&dir, &cfg);
    assert_eq!(field(&row, "status"), "outdated", "{row:?}");
    assert_eq!(field(&row, "installed"), "2020-01-01 v1.0", "what `\\ProvidesPackage` set");
    assert_eq!(field(&row, "newest"), "2024-05-01 v2.0");
    assert!(!row.contains_key("added"), "changes are opt-in (`updates.changes`)");
}

/// Intuition: the same version as the record is current, whatever the date says.
#[test]
fn the_same_version_is_current() {
    if !crate::support::installed() {
        return;
    }
    let (dir, cfg) = setup("current", "1.0", "2021-03-04");
    assert_eq!(field(&demo(&dir, &cfg), "status"), "current");
}

/// Intuition: a `file://` URL is a URL: `%20` in it is the space of the folder's name. Pins: the
/// index and the archives are found in a folder whose name an editor or a script escaped; the
/// text after `file://` was read as the path, so `a%20b` named no folder and the row was unknown.
#[test]
fn a_file_url_names_its_path_decoded() {
    if !crate::support::installed() {
        return;
    }
    let (dir, mut cfg) = setup("a b", "1.0", "2021-03-04");
    let base = satex::util::url::file_url(&dir);
    assert!(base.contains("%20"), "{base}");
    cfg.updates.index = format!("{base}/ctan/{{name}}.json");
    cfg.updates.archives = vec![format!("{base}/mirror{{path}}")];
    assert_eq!(field(&demo(&dir, &cfg), "status"), "current");
}

/// Intuition: no record (offline, fetching off, not on CTAN) knows nothing. Pins: a missing
/// record never reads as up to date.
#[test]
fn without_a_record_a_package_is_unknown() {
    if !crate::support::installed() {
        return;
    }
    let (dir, mut cfg) = setup("unknown", "1.0", "2020-01-01");
    cfg.updates.index = "https://ctan.invalid/{name}".into();
    let row = demo(&dir, &cfg);
    assert_eq!(field(&row, "status"), "unknown");
    assert!(field(&row, "note").contains("updates.fetch"), "{row:?}");
}

/// Intuition: a cached record past `refresh_days` may miss a newer release. Pins: a stale
/// cache saying "same version" gives unknown, not current.
#[test]
fn a_stale_record_is_never_current() {
    if !crate::support::installed() {
        return;
    }
    let (dir, mut cfg) = setup("stale", "1.0", "2020-01-01");
    // its own URL: a record is cached per URL, so no other test reads this one
    cfg.updates.index = "https://ctan.invalid/stale/{name}".into();
    let record = r#"{"version":{"number":"1.0","date":"2020-01-01"}}"#;
    let entry = format!(r#"{{"url":"https://ctan.invalid/stale/demo","fetched":0,"record":{record}}}"#);
    std::fs::create_dir_all(updates()).unwrap();
    std::fs::write(updates().join("demo.json"), entry).unwrap();
    let row = demo(&dir, &cfg);
    assert_eq!(field(&row, "status"), "unknown", "{row:?}");
}

/// Intuition: both releases run alone with the package, and their definitions are compared by meaning:
/// added or dropped commands and options, changed bodies or arities, an unchanged environment absent.
/// Pins: changes come from runs, not a text diff (both files differ on every `\ProvidesPackage` line).
#[test]
fn changes_come_from_running_both_releases() {
    if !crate::support::installed() {
        return;
    }
    let (dir, mut cfg) = setup("changes", "2.0", "2024-05-01");
    cfg.updates.changes = true;
    // unpacked once per version: a copy from an earlier run of the suite would serve
    let _ = std::fs::remove_dir_all(updates().join("demo"));
    let row = demo(&dir, &cfg);
    assert_eq!(field(&row, "status"), "outdated", "{row:?}");
    assert_eq!(field(&row, "added"), "[final] \\democ", "{row:?}");
    assert_eq!(field(&row, "removed"), "\\demob");
    assert_eq!(field(&row, "changed"), "\\demoa");
    assert!(row["changed_internal"].as_u64() >= Some(1), "\\demo@x changed: {row:?}");
    assert!(updates().join("demo/2.0/demo.sty").is_file(), "the release is cached by version");
}

/// Intuition: an index record names a path at a host the settings name, nothing else. Bug pinned: `{path}` went
/// into the archive's URL unchecked, so a record chose the host (`@other.example/x`) or climbed out of a mirror.
#[test]
fn a_record_cannot_choose_where_its_archive_comes_from() {
    if !crate::support::installed() {
        return;
    }
    for (tag, base, path) in [("climb", "base", "/../mirror/demo"), ("relative", "mirr", "or/demo")] {
        let (dir, mut cfg) = setup(tag, "9.0", "2024-05-01");
        let record = format!(
            r#"{{"id":"demo","version":{{"number":"9.0-{tag}","date":"2024-05-01"}},"ctan":{{"path":"{path}"}}}}"#
        );
        std::fs::write(dir.join("ctan/demo.json"), record).unwrap();
        std::fs::create_dir_all(dir.join("base")).unwrap();
        cfg.updates.changes = true;
        cfg.updates.archives = vec![format!("{}{{path}}", satex::util::url::file_url(&dir.join(base)))];
        let row = demo(&dir, &cfg);
        assert!(field(&row, "note").contains("no archive of the release"), "{tag}: {row:?}");
    }
}

/// Intuition: a checksum vouches only when it was known before the download. Bug pinned: `tlver fetch --url`
/// took the pack's checksum from the server it took the pack from.
#[test]
fn a_pack_from_another_address_needs_its_checksum() {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("updates-tlver"));
    std::fs::write(dir.join("pack.tlp"), "not a pack").unwrap();
    std::fs::write(dir.join("pack.tlp.sha256"), "0".repeat(64)).unwrap();
    let fetch = |url: &str| {
        let mut satex = crate::support::satex();
        satex.env("SATEX_CACHE", dir.join("cache")).current_dir(&dir).args(["cache", "tlver", "fetch", "--url", url]);
        let out = satex.output().unwrap();
        assert!(!out.status.success());
        String::from_utf8_lossy(&out.stderr).into_owned()
    };
    let said = fetch("https://example.invalid/pack.tlp");
    assert!(said.contains("--sha256"), "{said}");
    // a local pack is the user's own file: its `.sha256` beside it, as before
    let said = fetch("pack.tlp");
    assert!(said.contains("expected 0000"), "{said}");
}
