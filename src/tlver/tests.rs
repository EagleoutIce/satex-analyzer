use super::extract::{Blob, Blobs, FileRow, Shard, Status, build};
use super::testdb::Mem;
use super::*;

fn shard(year: Year, kernel: &str, files: &[(&str, u64)]) -> Shard {
    let files = files
        .iter()
        .map(|(p, d)| FileRow { path: p.to_string(), package: "pkg".into(), digest: *d, ident: None })
        .collect();
    let version = VersionInfo { year, id: format!("t{year}"), kernel_date: kernel.into(), release: kernel.into() };
    Shard { extractor: EXTRACTOR.into(), version, files }
}

fn blob(status: Status, names: &[&str]) -> Blob {
    Blob { status, names: names.iter().map(|n| (n.to_string(), NameKind::Macro)).collect() }
}

/// The soundness core: a release whose extraction did not settle a name is
/// unknown, never absent; only a settled release without it is "no".
#[test]
fn presence_is_three_valued() {
    let db = Mem::new()
        .version(2019, "2019-10-01")
        .version(2020, "2020-02-02")
        .version(2021, "2021-06-01")
        .name_unknown("\\NewThing", "tex/latex/base/latex.ltx", NameKind::Macro, &[2021], &[2019])
        .build();
    let f = &db.name("NewThing")[0];
    assert_eq!([0, 1, 2].map(|i| f.presence.at(i)), [Avail::Unknown, Avail::No, Avail::Yes]);
    assert_eq!(f.provider.package, "base");
}

/// Names spread over many buckets must all be found again, written with or
/// without their backslash; the control symbol `\\` must not lose its name to
/// the backslash stripping.
#[test]
fn every_name_survives_the_file_format() {
    let mut mem = Mem::new().version(2025, "2025-06-01");
    for i in 0..2000 {
        mem = mem.name(&format!("n{i}"), "tex/latex/x/x.sty", NameKind::Macro, &[2025]);
    }
    let db = mem.name("\\", "tex/latex/base/latex.ltx", NameKind::Macro, &[2025]).build();
    assert!((0..2000).all(|i| db.name(&format!("\\n{i}")).len() == 1 && db.name(&format!("n{i}")).len() == 1));
    assert_eq!(db.name("\\\\").len(), 1);
    assert_eq!(db.name("\\").len(), 1);
    assert!(db.name("missing").is_empty());
}

/// `\usepackage{p}[date]`: the oldest release whose copy of `p` is at least
/// that date, with `/` and `-` dates comparing alike.
#[test]
fn oldest_release_with_a_date() {
    let db = Mem::new()
        .version(2019, "")
        .version(2022, "")
        .version(2025, "")
        .package("p.sty", &[2019, 2022, 2025], &[(2019, "2019/01/01", "1.0"), (2022, "2022-03-01", "2.0")])
        .build();
    assert_eq!(db.first_with_date("p.sty", "2022/01/01"), Some(2022));
    assert_eq!(db.first_with_date("p.sty", "2018/01/01"), Some(2019));
    assert_eq!(db.first_with_date("p.sty", "2023/01/01"), None);
    assert_eq!(db.select(Some(2020), None, &[]), VerSet(0b110));
    assert_eq!(db.select(Some(2020), None, &[2019]), VerSet(0b001));
}

/// An option is "no" only where its package is missing: a present package
/// may take it as a key or through `\DeclareOption*`.
#[test]
fn options_are_absent_only_with_their_package() {
    let db = Mem::new()
        .version(2019, "")
        .version(2022, "")
        .package("p.sty", &[2022], &[])
        .name("ds@draft", "tex/latex/p/p.sty", NameKind::Macro, &[2022])
        .build();
    let draft = db.option("p.sty", "draft");
    assert_eq!([draft.at(0), draft.at(1)], [Avail::No, Avail::Yes]);
    let other = db.option("p.sty", "final");
    assert_eq!([other.at(0), other.at(1)], [Avail::No, Avail::Unknown]);
}

/// `build` settles a name's absence only where the providing file is missing
/// or its run reached the end: a partial run leaves the release unknown.
#[test]
fn build_settles_absence_by_runs_and_missing_files() {
    let shards = vec![
        shard(2019, "k19", &[]),
        shard(2020, "k20", &[("tex/latex/x/x.sty", 1)]),
        shard(2021, "k21", &[("tex/latex/x/x.sty", 2)]),
        shard(2022, "k22", &[("tex/latex/x/x.sty", 3)]),
    ];
    let mut blobs = Blobs::new();
    blobs.insert((1, "k20".into()), blob(Status::Ok, &[]));
    blobs.insert((2, "k21".into()), blob(Status::Partial("budget".into()), &["old"]));
    blobs.insert((3, "k22".into()), blob(Status::Ok, &["new", "old"]));
    let store = build(shards, &blobs, true).unwrap();
    let db = Db::open(store.encode()).unwrap();
    let at = |n: &str| (0..4).map(|i| db.name(n)[0].presence.at(i)).collect::<Vec<_>>();
    use Avail::*;
    assert_eq!(at("new"), [No, No, Unknown, Yes]);
    assert_eq!(at("old"), [No, No, Yes, Yes]);
    assert_eq!(db.package("x.sty").unwrap().presence.at(0), No);
}

/// The same bytes under another kernel are another run: a file guarded by
/// `\IfFormatAtLeast` defines other names there, so its blob is not reused.
#[test]
fn blobs_are_keyed_by_kernel() {
    let shards = vec![shard(2020, "k20", &[("tex/latex/x/x.sty", 7)]), shard(2021, "k21", &[("tex/latex/x/x.sty", 7)])];
    let mut blobs = Blobs::new();
    blobs.insert((7, "k21".into()), blob(Status::Ok, &["x"]));
    let db = Db::open(build(shards, &blobs, true).unwrap().encode()).unwrap();
    assert_eq!(db.name("x")[0].presence.at(0), Avail::Unknown);
}

/// The sanity gate: a release with under half the files of the one before
/// is a broken extraction and must not become "everything was removed": it is
/// left out, so its answers are unknown, and `--force` takes it.
#[test]
fn gate_leaves_out_a_shrunken_release() {
    let many: Vec<(String, u64)> = (0..10).map(|i| (format!("tex/a{i}.sty"), i)).collect();
    let many: Vec<(&str, u64)> = many.iter().map(|(p, d)| (p.as_str(), *d)).collect();
    let shards = vec![shard(2020, "a", &many), shard(2021, "b", &many[..3])];
    let years = |s: Store| s.versions.iter().map(|v| v.year).collect::<Vec<_>>();
    assert_eq!(years(build(shards.clone(), &Blobs::new(), false).unwrap()), [2020]);
    assert_eq!(years(build(shards, &Blobs::new(), true).unwrap()), [2020, 2021]);
}

/// Another extractor's file or damaged bytes are refused, never read as an
/// empty database that claims nothing exists.
#[test]
fn stale_and_corrupt_files_are_refused() {
    let mut store = Mem::new().version(2020, "").store();
    let good = store.encode();
    assert!(matches!(Db::open(good[..good.len() - 1].to_vec()), Err(DbError::Corrupt(_))));
    assert!(matches!(Db::open(b"garbage!".to_vec()), Err(DbError::Corrupt(_))));
    store.extractor = "tlver-0".into();
    assert!(matches!(Db::open(store.encode()), Err(DbError::Stale(_))));
}

/// Identification lines as packages write them: optional argument, expl3's
/// three groups, spread over `%`-ended lines, or a date made by a macro,
/// which is no date at all.
#[test]
fn identification_lines() {
    use super::extract::ident;
    let pair = |d: &str, v: &str| Some((d.to_string(), v.to_string()));
    assert_eq!(ident("\\ProvidesPackage{a}[2020/01/20 v2.17e AMS math]"), pair("2020/01/20", "v2.17e"));
    assert_eq!(ident("\\ProvidesExplPackage {siunitx} {2026-03-26} {3.5.1}\n  {x}"), pair("2026-03-26", "3.5.1"));
    assert_eq!(ident("\\ProvidesPackage{m}%\n  [2024/03/11 v1.30 tools]"), pair("2024/03/11", "v1.30"));
    assert_eq!(ident("\\ProvidesPackage{p}[\\pgfplotsversiondate\\space v1]"), None);
    assert_eq!(ident("no line"), None);
}

/// A fake installation: `walk` must refuse a tree without TFM files, find the year in `release-texlive.txt`,
/// the kernel date in `latex.ltx`, each input file's package from the
/// TeX Live database and its identification, and skip documentation; the
/// layers then pack, load and build into a database that answers for it.
#[test]
fn walk_pack_and_build_a_fake_tree() {
    use super::extract::{Layer, build_dir, pack, walk};
    let root = std::env::temp_dir().join(format!("satex-tlver-{}", std::process::id()));
    let write = |rel: &str, text: &str| {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    };
    write("release-texlive.txt", "TeX Live (https://tug.org/texlive) version 2024\n");
    write("tlpkg/texlive.tlpdb", "name foo\nrevision 3\nrunfiles size=1\n texmf-dist/tex/latex/foo/foo.sty\n");
    write("texmf-dist/tex/latex/base/latex.ltx", "\\def\\fmtversion{2024-06-01}\n\\def\\patch@level{2}\n");
    write("texmf-dist/tex/latex/foo/foo.sty", "\\ProvidesPackage{foo}[2024/02/03 v1.1 Foo]\n");
    write("texmf-dist/tex/latex/foo/README", "not TeX");
    assert!(matches!(walk(&root, "fake"), Err(DbError::Corrupt(_))), "a tree without fonts runs nothing to its end");
    write("texmf-dist/fonts/tfm/public/cm/cmr10.tfm", "");
    let shard = walk(&root, "fake").unwrap();
    assert_eq!((shard.version.year, shard.version.kernel_date.as_str()), (2024, "2024-06-01"));
    assert_eq!(shard.version.release, "2024-06-01 patch level 2");
    let foo = shard.files.iter().find(|f| f.path == "tex/latex/foo/foo.sty").unwrap();
    assert_eq!((foo.package.as_str(), foo.ident.clone()), ("foo", Some(("2024/02/03".into(), "v1.1".into()))));
    assert_eq!(shard.files.len(), 2);
    let db = root.join("db");
    Layer(db.join("local")).save_shard(&shard).unwrap();
    pack(&db, &root.join("p.tlp")).unwrap();
    std::fs::remove_dir_all(db.join("local")).unwrap();
    std::fs::create_dir_all(db.join("base")).unwrap();
    std::fs::rename(root.join("p.tlp"), db.join("base/p.tlp")).unwrap();
    let (store, _) = build_dir(&db, false).unwrap();
    let db = Db::open(store.encode()).unwrap();
    assert_eq!(db.first_with_date("foo.sty", "2024/01/01"), Some(2024));
    std::fs::remove_dir_all(&root).unwrap();
}

/// The speed budget: a document asks a few hundred names of every release at
/// once. Opening a database of 200k names and asking 1000 of them must take
/// milliseconds, since a lint run pays it on every save.
#[test]
fn a_document_is_answered_in_milliseconds() {
    let mut store = Mem::new().version(2019, "").version(2026, "").store();
    let p = Presence { present: VerSet(0b10), known: VerSet(0b11) };
    for i in 0..200_000 {
        store.add(
            &format!("name{i}"),
            Provider { file: format!("tex/latex/p{}/p.sty", i % 3000), package: String::new() },
            NameKind::Macro,
            p,
        );
    }
    let bytes = store.encode();
    let start = std::time::Instant::now();
    let db = Db::open(bytes.clone()).unwrap();
    let found = (0..1000).filter(|i| db.name(&format!("name{}", i * 197)).len() == 1).count();
    let took = start.elapsed();
    assert_eq!(found, 1000);
    assert!(took < std::time::Duration::from_millis(250), "{took:?} for 1000 names");
    // compact: interned providers and one bitset pair per fact
    assert!(bytes.len() < 200_000 * 8, "{} bytes", bytes.len());
}
