use super::extract::{Blob, Blobs, FileRow, Shard, Status};
use super::testdb::Mem;
use super::*;

fn shard(year: Year, kernel: &str, files: &[(&str, u64)]) -> Shard {
    let files = files
        .iter()
        .map(|(p, d)| FileRow { path: p.to_string(), package: "pkg".into(), digest: *d, ..FileRow::default() })
        .collect();
    let version = VersionInfo { year, id: format!("t{year}"), kernel_date: kernel.into(), release: kernel.into() };
    Shard { extractor: EXTRACTOR.into(), version, files }
}

fn blob(status: Status, names: &[&str]) -> Blob {
    let names = names.iter().map(|n| (n.to_string(), NameKind::Macro, Flags::default())).collect();
    Blob { status, names, ..Blob::default() }
}

/// The soundness core: a release whose extraction did not settle a name is
/// unknown, never absent; only a settled release without it is "no".
/// [`extract::build`] of blobs in memory.
fn build(shards: Vec<Shard>, blobs: &Blobs, force: bool) -> Result<Store, DbError> {
    let of =
        |kernel: &str| blobs.iter().filter(|((_, k), _)| k == kernel).map(|(k, b)| (k.clone(), b.clone())).collect();
    extract::build(shards, |kernel| Ok(of(kernel)), force)
}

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

/// A file that moved between releases is still that file: an older release that ships it elsewhere and was
/// never run is unknown, not "no" (`telprint.sty`, `sistyle.sty`, `aliascnt.sty` all moved).
#[test]
fn a_moved_file_not_run_is_unknown() {
    let shards = vec![
        shard(2019, "k19", &[]),
        shard(2020, "k20", &[("tex/latex/old/x.sty", 1)]),
        shard(2021, "k21", &[("tex/latex/old/x.sty", 2)]),
        shard(2022, "k22", &[("tex/latex/x/x.sty", 3)]),
    ];
    let mut blobs = Blobs::new();
    blobs.insert((2, "k21".into()), blob(Status::Ok, &[]));
    blobs.insert((3, "k22".into()), blob(Status::Ok, &["new"]));
    let db = Db::open(build(shards, &blobs, true).unwrap().encode()).unwrap();
    use Avail::*;
    assert_eq!((0..4).map(|i| db.name("new")[0].presence.at(i)).collect::<Vec<_>>(), [No, Unknown, No, Yes]);
}

/// A name a macro defines when it runs (`\\draw` at `tikzpicture`'s start) was not run by the probe: a
/// release without it is unknown, never "no". An engine is settled only by its own probe: a tree
/// copied without binaries must not make every newer primitive absent.
#[test]
fn inner_names_and_engines_are_never_settled_absent() {
    let shards = vec![
        shard(2020, "k20", &[("tex/x/x.code.tex", 1)]),
        shard(2021, "k21", &[("tex/x/x.code.tex", 2), ("bin/pdftex", 5)]),
        shard(2022, "k22", &[("tex/x/x.code.tex", 3), ("bin/pdftex", 6)]),
    ];
    let mut blobs = Blobs::new();
    blobs.insert((1, "k20".into()), blob(Status::Ok, &[]));
    blobs.insert((2, "k21".into()), blob(Status::Ok, &[]));
    blobs.insert(
        (3, "k22".into()),
        Blob { status: Status::Ok, names: vec![("draw".into(), NameKind::Inner, Flags::default())], ..Blob::default() },
    );
    blobs.insert((5, "k21".into()), blob(Status::Ok, &[]));
    blobs.insert(
        (6, "k22".into()),
        Blob {
            status: Status::Ok,
            names: vec![("pdfnew".into(), NameKind::Primitive, Flags::default())],
            ..Blob::default()
        },
    );
    let db = Db::open(build(shards, &blobs, true).unwrap().encode()).unwrap();
    let at = |n: &str| (0..3).map(|i| db.name(n)[0].presence.at(i)).collect::<Vec<_>>();
    use Avail::*;
    assert_eq!(at("draw"), [Unknown, Unknown, Yes]);
    assert_eq!(at("pdfnew"), [Unknown, No, Yes]);
}

/// `\\usepackage{array}[=v2.4]` stops LaTeX where array.sty declares no release `v2.4`: the
/// names come from its `\\DeclareRelease` lines, and each release keeps its own list.
#[test]
fn declared_releases() {
    let text = "\\DeclareRelease{v2.4}{2020-02-10}{array-2020-02-10.sty}\n\\DeclareRelease{}{2016-10-06}{array-2016-10-06.sty}\n\\DeclareCurrentRelease{}{2023-11-01}\n\\def\\DeclareRelease#1{}";
    assert_eq!(super::extract::releases(text), ["", "v2.4"]);
    let db = Mem::new()
        .version(2019, "")
        .version(2022, "")
        .package("array.sty", &[2019, 2022], &[])
        .releases("array.sty", 2019, &[""])
        .releases("array.sty", 2022, &["", "v2.4"])
        .package("plain.sty", &[2019, 2022], &[])
        .build();
    assert_eq!([0, 1].map(|i| db.release("array.sty", "v2.4").at(i)), [Avail::No, Avail::Yes]);
    // a file that declares no release takes any request, as LaTeX does
    assert_eq!(db.release("plain.sty", "v1").at(0), Avail::Yes);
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

/// A local layer another extractor wrote in its own layout is stale, never "corrupt": `query compat` drops it
/// and makes its runs again instead of failing on every document (h5: an older shard stopped the query).
#[test]
fn a_layer_of_another_layout_is_stale_and_dropped() {
    use super::extract::Layer;
    #[derive(serde::Serialize)]
    struct OldRow(String, String, u64, Option<(String, String)>);
    #[derive(serde::Serialize)]
    struct OldShard(String, VersionInfo, Vec<OldRow>);
    let dir = crate::util::TestDir::new("tlver-stale");
    let old = OldShard("tlver-1".into(), VersionInfo::default(), vec![OldRow("a.sty".into(), "a".into(), 1, None)]);
    let raw = postcard::to_allocvec(&old).unwrap();
    std::fs::write(dir.join("2019-0.shard"), zstd::bulk::compress(&raw, 3).unwrap()).unwrap();
    assert!(matches!(Layer(dir.to_path_buf()).shards(), Err(DbError::Stale(_))));
    assert!(Layer(dir.to_path_buf()).shards_current().unwrap().is_empty());
    assert!(!dir.exists());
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
    // a commented example, and one whose date a macro gives, stand before the file's own
    assert_eq!(ident("% \\ProvidesPackage{x}\n\\ProvidesPackage{p}[2016/05/16 v3.5]"), pair("2016/05/16", "v3.5"));
}

/// A fake installation: `walk` refuses a tree without TFM files, reads the year from
/// `release-texlive.txt`, the kernel date from `latex.ltx`, each file's package and identification,
/// and skips documentation. The layers then pack, load and build into a database that answers for it.
#[test]
fn walk_pack_and_build_a_fake_tree() {
    use super::extract::{Layer, build_dir, pack, walk};
    let root = crate::util::TestDir::new("tlver");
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
    write("texmf-dist/tex/latex/foo/foo-de.odd", "\u{feff}% German\n\\def\\foode{}\n");
    write("texmf-dist/tex/latex/foo/foo.eps", "%!PS-Adobe-3.0\n");
    write("texmf-dist/bibtex/bst/foo/foo.bst", "ENTRY {}\n");
    assert!(matches!(walk(&root, "fake"), Err(DbError::Corrupt(_))), "a tree without fonts runs nothing to its end");
    write("texmf-dist/fonts/tfm/public/cm/cmr10.tfm", "");
    let shard = walk(&root, "fake").unwrap();
    assert_eq!((shard.version.year, shard.version.kernel_date.as_str()), (2024, "2024-06-01"));
    assert_eq!(shard.version.release, "2024-06-01 patch level 2");
    let foo = shard.files.iter().find(|f| f.path == "tex/latex/foo/foo.sty").unwrap();
    assert_eq!((foo.package.as_str(), foo.ident.clone()), ("foo", Some(("2024/02/03".into(), "v1.1".into()))));
    let names: Vec<(&str, bool)> = shard.files.iter().map(|f| (f.path.rsplit('/').next().unwrap(), f.source)).collect();
    // every file is there, the ones that hold TeX are run
    let want = [("foo.bst", false), ("latex.ltx", true), ("README", false), ("foo-de.odd", true), ("foo.eps", false)];
    assert_eq!(names, [&want[..], &[("foo.sty", true)]].concat());
    let db = root.join("db");
    Layer(db.join("local")).save_shard(&shard).unwrap();
    pack(&db, &root.join("p.tlp")).unwrap();
    std::fs::remove_dir_all(db.join("local")).unwrap();
    std::fs::create_dir_all(db.join("base")).unwrap();
    std::fs::rename(root.join("p.tlp"), db.join("base/p.tlp")).unwrap();
    let (store, _) = build_dir(&db, false).unwrap();
    let db = Db::open(store.encode()).unwrap();
    assert_eq!(db.first_with_date("foo.sty", "2024/01/01"), Some(2024));
}

#[test]
fn a_pack_of_unchanged_facts_is_the_same_bytes() {
    use super::extract::{Layer, pack};
    let root = crate::util::TestDir::new("tlver-same");
    let (base, local) = (Layer(root.join("base")), Layer(root.join("local")));
    let runs = |digests: &[u64]| -> Blobs {
        digests.iter().map(|d| ((*d, "k26".to_string()), blob(Status::Ok, &["x"]))).collect()
    };
    let packed = |name: &str| {
        let out = root.join(name);
        pack(&root, &out).unwrap();
        std::fs::read(out).unwrap()
    };
    base.save_shard(&shard(2026, "k26", &[("tex/latex/x/x.sty", 1)])).unwrap();
    base.save_blobs(&runs(&[1])).unwrap();
    let first = packed("1.tlp");
    let mut again = shard(2026, "k26", &[("tex/latex/x/x.sty", 1)]);
    again.version.id = "another image".into();
    let path = local.save_shard(&again).unwrap();
    local.save_blobs(&runs(&[1, 9])).unwrap();
    assert!(packed("2.tlp") == first, "the same files under another id, and a run no release asks for");
    std::fs::remove_file(path).unwrap();
    local.save_shard(&shard(2026, "k26", &[("tex/latex/x/x.sty", 9)])).unwrap();
    assert!(packed("3.tlp") != first, "a changed file is published");
}

/// Reading a release unpacked the blobs of every release: gigabytes, which ended the machines that extract them. Here the
/// other kernel's part is damaged, and nobody notices who does not ask for it.
#[test]
fn a_release_is_read_without_the_blobs_of_the_others() {
    use super::extract::{Layer, check, pack};
    let root = crate::util::TestDir::new("tlver-parts");
    let base = Layer(root.join("base"));
    base.save_shard(&shard(2025, "k25", &[("tex/latex/x/x.sty", 1)])).unwrap();
    base.save_shard(&shard(2026, "k26", &[("tex/latex/x/x.sty", 2)])).unwrap();
    base.save_blobs(&[((1, "k25".into()), blob(Status::Ok, &["old"]))].into()).unwrap();
    base.save_blobs(&[((2, "k26".into()), blob(Status::Ok, &["new"]))].into()).unwrap();
    let damaged = |layer: &Layer| {
        let names = |k: &str| layer.blobs(k).map(|b| b.into_values().flat_map(|b| b.names).count());
        assert_eq!(layer.shards().unwrap().len(), 2);
        assert_eq!(names("k25").unwrap(), 1);
        assert!(matches!(names("k26"), Err(DbError::Corrupt(_))));
    };
    pack(&root, &root.join("p.tlp")).unwrap();
    std::fs::write(root.join("base/blobs.k26.tlb"), b"damaged").unwrap();
    damaged(&base);
    let good = std::fs::read(root.join("p.tlp")).unwrap();
    let at = |bytes: &[u8]| check(&root.join("p.tlp"), bytes);
    at(&good).unwrap();
    // one bit of each place on the way, and every kind of short file
    for i in (0..good.len()).step_by(7) {
        let mut bad = good.clone();
        bad[i] ^= 1;
        assert!(at(&bad).is_err(), "byte {i} of {}", good.len());
        assert!(at(&good[..i]).is_err(), "cut at {i}");
    }
    let mut bytes = good;
    // the last part is the newest kernel's
    let end = bytes.len();
    bytes[end - 20..].fill(0);
    let fetched = Layer(root.join("fetched"));
    std::fs::create_dir_all(&fetched.0).unwrap();
    std::fs::write(fetched.0.join("p.tlp"), bytes).unwrap();
    damaged(&fetched);
}

/// A pack of before the parts, one compressed list of everything, still says all it knew.
#[test]
fn a_pack_without_parts_is_still_read() {
    use super::extract::{Layer, pack};
    let root = crate::util::TestDir::new("tlver-whole");
    let old = Layer(root.join("base"));
    std::fs::create_dir_all(&old.0).unwrap();
    let shards = vec![shard(2025, "k25", &[("tex/a.sty", 1)]), shard(2026, "k26", &[("tex/a.sty", 2)])];
    let blobs = [((1u64, "k25"), blob(Status::Ok, &["a"])), ((2, "k26"), blob(Status::Ok, &["a", "b"]))].to_vec();
    let raw = postcard::to_allocvec(&(shards, EXTRACTOR, blobs)).unwrap();
    std::fs::write(old.0.join("base.tlp"), zstd::bulk::compress(&raw, 3).unwrap()).unwrap();
    pack(&root, &root.join("new.tlp")).unwrap();
    let new = Layer(root.join("new"));
    std::fs::create_dir_all(&new.0).unwrap();
    std::fs::rename(root.join("new.tlp"), new.0.join("base.tlp")).unwrap();
    for layer in [old, new] {
        let names = |k: &str| layer.blobs(k).unwrap().into_values().flat_map(|b| b.names).count();
        assert_eq!((layer.shards().unwrap().len(), names("k25"), names("k26"), names("k27")), (2, 1, 2, 0));
    }
}

/// What one extraction found is added to what the others did: a run cut short never hides one that ended.
#[test]
fn layers_join_run_by_run() {
    use super::extract::{Layer, build_layers};
    let root = crate::util::TestDir::new("tlver-join");
    let (base, local) = (Layer(root.join("base")), Layer(root.join("local")));
    base.save_shard(&shard(2026, "k", &[("tex/latex/x/x.sty", 1)])).unwrap();
    base.save_blobs(&[((1, "k".into()), blob(Status::Ok, &["a"]))].into()).unwrap();
    let cut: Blobs = [((1, "k".into()), blob(Status::Partial("budget".into()), &["b"]))].into();
    local.merge("k", &cut, &Default::default()).unwrap();
    let store = build_layers(&root, true).unwrap();
    assert_eq!((store.runs[0].settled, store.runs[0].partial.len()), (1, 0));
    let db = Db::open(store.encode()).unwrap();
    assert!(["a", "b"].iter().all(|n| db.name(n)[0].presence.at(0) == Avail::Yes));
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
            Flags::default(),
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

/// Options are rows of kind `Option`: present where declared, "no" only without the package,
/// unknown where the declaring run did not settle.
#[test]
fn option_rows_are_three_valued() {
    let db = Mem::new()
        .version(2019, "")
        .version(2022, "")
        .version(2025, "")
        .package("p.sty", &[2022, 2025], &[])
        .name_unknown("ds@draft", "tex/latex/p/p.sty", NameKind::Option, &[2025], &[2022])
        .build();
    let draft = db.option("p.sty", "draft");
    assert_eq!([0, 1, 2].map(|i| draft.at(i)), [Avail::No, Avail::Unknown, Avail::Yes]);
}

/// Two files writing one name keep their own rows and flags: a `\def` beside a `\newcommand` is the
/// pair a conflict check asks about, and joining them would lose which one tests first.
#[test]
fn flags_stay_per_writer() {
    let db = Mem::new()
        .version(2025, "")
        .flagged("x", "tex/latex/a/a.sty", NameKind::Macro, Flags::BLIND, &[2025])
        .flagged("x", "tex/latex/b/b.sty", NameKind::Macro, Flags::TEST | Flags::CERTAIN, &[2025])
        .build();
    let mut rows: Vec<(&str, u8)> = db.name("x").iter().map(|f| (f.provider.file.as_str(), f.flags.0)).collect();
    rows.sort();
    assert_eq!(rows, [("tex/latex/a/a.sty", Flags::BLIND), ("tex/latex/b/b.sty", Flags::TEST | Flags::CERTAIN)]);
}

/// `reads` and `loads` survive the file format beside many names: the reverse questions ("who reads
/// `\x`", "what does `a.sty` load") are lookups, and an empty answer is "none recorded", not an error.
#[test]
fn reads_and_loads_round_trip() {
    let mut mem = Mem::new().version(2024, "").version(2025, "");
    for i in 0..1000 {
        mem = mem.name(&format!("n{i}"), "tex/latex/a/a.sty", NameKind::Macro, &[2025]);
    }
    let db = mem
        .read("\\n7", "tex/latex/b/b.sty", 3, &[2024, 2025])
        .load("tex/latex/a/a.sty", "tex/latex/k/keyval.sty", &[2025])
        .build();
    let r = db.readers("n7");
    assert_eq!((r.len(), r[0].provider.file.as_str(), r[0].bits), (1, "tex/latex/b/b.sty", 3));
    assert_eq!(r[0].presence.at(0), Avail::Yes);
    let l = db.loads("a.sty");
    assert_eq!(
        (l[0].provider.file.as_str(), l[0].presence.at(0), l[0].presence.at(1)),
        ("tex/latex/k/keyval.sty", Avail::No, Avail::Yes)
    );
    assert_eq!(db.loads("tex/latex/a/a.sty").len(), 1);
    assert!(db.readers("n8").is_empty() && db.loads("b.sty").is_empty());
}

/// `tlver report` says how far each release was extracted: a database of mostly unrun packages
/// answers "unknown" nearly everywhere, and only these counts tell it from a settled one.
#[test]
fn runs_are_counted_per_release() {
    let files =
        [("tex/a.sty", 1), ("tex/b.sty", 2), ("tex/c.sty", 3), ("tex/d.sty", 4), ("tex/e.def", 5), ("tex/f.fd", 6)];
    let mut blobs = Blobs::new();
    blobs.insert((1, "k".into()), blob(Status::Ok, &["a"]));
    blobs.insert((2, "k".into()), blob(Status::Partial("stopped".into()), &[]));
    blobs.insert((3, "k".into()), blob(Status::Failed("exit 1".into()), &[]));
    blobs.insert((5, "k".into()), blob(Status::Ok, &[]));
    let db = Db::open(build(vec![shard(2025, "k", &files)], &blobs, true).unwrap().encode()).unwrap();
    let r = &db.runs()[0];
    assert_eq!((r.settled, r.partial.len(), r.failed.len(), r.unrun, r.unread), (2, 1, 1, 1, 1));
    assert_eq!(db.files()[r.partial[0].0 as usize].file, "tex/b.sty");
    assert_eq!(r.failed[0].1, "exit 1");
}

/// A database, blob file or pack of the first format is refused as stale, naming its extractor,
/// never decoded into a database without options that answers "no" for them.
#[test]
fn first_format_is_refused() {
    use super::extract::Layer;
    #[derive(serde::Serialize)]
    struct HeaderV1 {
        extractor: String,
        versions: Vec<VersionInfo>,
        files: Vec<Provider>,
        packages: Vec<(String, PackageFact)>,
        ends: Vec<u64>,
    }
    let zst = |raw: Vec<u8>| zstd::bulk::compress(&raw, 3).unwrap();
    let header = zst(postcard::to_allocvec(&HeaderV1 {
        extractor: "tlver-1".into(),
        versions: vec![],
        files: vec![],
        packages: vec![],
        ends: vec![0],
    })
    .unwrap());
    let mut v1 = b"SATEXTLV".to_vec();
    v1.extend((header.len() as u64).to_le_bytes());
    v1.extend(header);
    assert!(matches!(Db::open(v1), Err(DbError::Stale(e)) if e == "tlver-1"));

    let dir = crate::util::TestDir::new("tlver-v1");
    type BlobV1 = (Status, Vec<(String, NameKind)>);
    let blobs_v1: Vec<((u64, String), BlobV1)> =
        vec![((1, "k".into()), (Status::Ok, vec![("x".into(), NameKind::Macro)]))];
    std::fs::write(dir.join("blobs.tlb"), zst(postcard::to_allocvec(&blobs_v1).unwrap())).unwrap();
    assert!(matches!(Layer(dir.to_path_buf()).blobs("k"), Err(DbError::Stale(_))));
    std::fs::remove_file(dir.join("blobs.tlb")).unwrap();
    let mut old = shard(2025, "k", &[]);
    old.extractor = "tlver-1".into();
    std::fs::write(dir.join("p.tlp"), zst(postcard::to_allocvec(&(vec![old], blobs_v1)).unwrap())).unwrap();
    assert!(matches!(Layer(dir.to_path_buf()).shards(), Err(DbError::Stale(e)) if e == "tlver-1"));
    assert!(matches!(Layer(dir.to_path_buf()).blobs("k"), Err(DbError::Stale(e)) if e == "tlver-1"));
}

/// Two builds of the same layers give the same bytes and the same row order: `tlver query` listed a
/// name's providers in hash order, so two databases of one release read as different.
#[test]
fn builds_are_deterministic() {
    let files: Vec<(String, u64)> = (0..50).map(|i| (format!("tex/p{i}.sty"), i)).collect();
    let files: Vec<(&str, u64)> = files.iter().map(|(p, d)| (p.as_str(), *d)).collect();
    let mut blobs = Blobs::new();
    for i in 0..50 {
        blobs.insert((i, "k".into()), blob(Status::Ok, &["shared", &format!("own{i}")]));
    }
    let bytes = || build(vec![shard(2025, "k", &files)], &blobs, true).unwrap().encode();
    let first = bytes();
    assert!((0..5).all(|_| bytes() == first));
}

/// A file of a TeX Live package that the package reads only at a document's request (a library
/// `\tcbuselibrary` loads, an option's `.def`) is probed after the package named like the TeX Live
/// package. Without, `\NewTcbTheorem` was unknown in every release (compat run).
#[test]
fn a_package_file_no_run_read_is_probed_after_its_package() {
    let row = |path: &str, package: &str| FileRow {
        path: path.into(),
        package: package.into(),
        source: !path.ends_with(".png"),
        ..FileRow::default()
    };
    let files = [
        row("tex/latex/tcolorbox/tcolorbox.sty", "tcolorbox"),
        row("tex/latex/tcolorbox/tcbtheorems.code.tex", "tcolorbox"),
        row("tex/latex/tcolorbox/tcbbreakable.code.tex", "tcolorbox"),
        row("tex/latex/tcolorbox/tcolorbox.4.sty", "tcolorbox"),
        row("tex/latex/tcolorbox/tcolorbox.png", "tcolorbox"),
        row("tex/latex/other/other.def", "other"),
    ];
    let job = |f: &str| (Some(format!("tcolorbox.sty>{f}")), format!("tex/latex/tcolorbox/{f}"));
    // a module `.sty` an `--only` run left out comes too; the package itself is never its own companion
    let read = |p: &str| p.ends_with("tcbbreakable.code.tex");
    let jobs = super::extract::companions(&files, &|_| true, &read);
    assert_eq!(jobs, [job("tcbtheorems.code.tex"), job("tcolorbox.4.sty")]);
    // a package not asked for (`--only`) brings none
    assert!(super::extract::companions(&files, &|b| b != "tcolorbox.sty", &read).is_empty());
}

/// The site's cut of the database: a run over the kept files and the engine gets the same answers,
/// a dropped file's definitions go and count as not run, so no answer about all of TeX Live reads full.
#[test]
fn restricting_keeps_the_kept_files_answers() {
    let mut store = Mem::new()
        .version(2025, "2025-11-01")
        .name("a", "tex/latex/x/x.sty", NameKind::Macro, &[2025])
        .name("a", "tex/latex/y/y.sty", NameKind::Macro, &[2025])
        .name("b", "tex/latex/y/y.sty", NameKind::Macro, &[2025])
        .name("c", "bin/pdftex", NameKind::Primitive, &[2025])
        .package("y.sty", &[2025], &[])
        .runs(2025, Runs::default())
        .store();
    store.restrict(&["x.sty".to_string()].into_iter().collect());
    let db = Db::open(store.encode()).unwrap();
    assert_eq!([db.name("a").len(), db.name("b").len(), db.name("c").len()], [1, 0, 1]);
    assert!(db.package("y.sty").is_some(), "a package's releases stay");
    assert_eq!(db.runs()[0].unrun, 1);
}

/// Machines that share a release run each file once, and what is read after a package goes with the package.
#[test]
fn the_parts_of_a_release_share_it_without_overlap() {
    let part = |base: &str| super::extract::part_of(base, 3);
    let bases: Vec<String> = (0..300).map(|i| format!("package{i}.sty")).collect();
    for k in 0..3 {
        let share = bases.iter().filter(|b| part(b) == k).count();
        assert!((60..=140).contains(&share), "part {k} runs {share} of 300");
    }
    assert_eq!(part("tcolorbox.sty"), part("tcolorbox.cls"));
    assert!(bases.iter().all(|b| super::extract::part_of(b, 1) == 0), "one part runs all");
}
