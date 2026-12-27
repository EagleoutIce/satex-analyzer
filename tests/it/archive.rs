//! Packages as they ship: a folder, a `.zip` or a `.tar.gz` of a `.dtx` with its `.ins`.

use std::path::{Path, PathBuf};

use satex::analysis::facts::LoadStatus;
use satex::analysis::machine::Machine;
use satex::project::archive::{self, Package};
use satex::project::config::Config;

const DTX: &str = "% \\iffalse\n%<*driver>\n\\documentclass{ltxdoc}\n%</driver>\n% \\fi\n\
                   %<*package>\n\\ProvidesPackage{demo}\n\\newcommand\\demo{x}\n%</package>\n";
const INS: &str = "\\input docstrip\n\\generate{\\file{demo.sty}{\\from{demo.dtx}{package}}}\n\\endbatchfile\n";

fn files() -> Vec<(&'static str, &'static [u8])> {
    vec![("demo/demo.dtx", DTX.as_bytes()), ("demo/demo.ins", INS.as_bytes()), ("demo/README", b"demo\n")]
}

fn scratch(name: &str) -> PathBuf {
    let dir = crate::support::tmp_root().join(format!("satex-archive-{name}-{}", std::process::id()));
    _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn config(dir: &Path) -> Config {
    let mut cfg = crate::support::config();
    cfg.cache.dir = Some(dir.join("cache"));
    cfg
}

pub(crate) fn tar(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, data) in entries {
        let mut head = [0u8; 512];
        head[..name.len()].copy_from_slice(name.as_bytes());
        head[100..107].copy_from_slice(b"0000644");
        head[124..135].copy_from_slice(format!("{:011o}", data.len()).as_bytes());
        head[156] = b'0';
        head[257..263].copy_from_slice(b"ustar\0");
        out.extend_from_slice(&head);
        out.extend_from_slice(data);
        out.resize(out.len().div_ceil(512) * 512, 0);
    }
    out.resize(out.len() + 1024, 0);
    out
}

fn gzip(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255];
    out.extend(miniz_oxide::deflate::compress_to_vec(data, 6));
    out.extend([0u8; 8]);
    out
}

/// A zip whose first file is deflated and the others stored.
fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut out, mut central) = (Vec::new(), Vec::new());
    for (i, (name, data)) in entries.iter().enumerate() {
        let packed = if i == 0 { miniz_oxide::deflate::compress_to_vec(data, 6) } else { data.to_vec() };
        let method: u16 = if i == 0 { 8 } else { 0 };
        let at = out.len() as u32;
        let (n, p, s) = (name.len() as u16, packed.len() as u32, data.len() as u32);
        out.extend(b"PK\x03\x04");
        out.extend([20, 0, 0, 0]);
        out.extend(method.to_le_bytes());
        out.extend([0u8; 8]);
        out.extend(p.to_le_bytes());
        out.extend(s.to_le_bytes());
        out.extend(n.to_le_bytes());
        out.extend([0, 0]);
        out.extend(name.as_bytes());
        out.extend(&packed);
        central.extend(b"PK\x01\x02");
        central.extend([20, 0, 20, 0, 0, 0]);
        central.extend(method.to_le_bytes());
        central.extend([0u8; 8]);
        central.extend(p.to_le_bytes());
        central.extend(s.to_le_bytes());
        central.extend(n.to_le_bytes());
        central.extend([0u8; 12]);
        central.extend(at.to_le_bytes());
        central.extend(name.as_bytes());
    }
    let (start, count) = (out.len() as u32, entries.len() as u16);
    out.extend(&central);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend(count.to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend([0, 0]);
    out
}

fn open(dir: &Path, name: &str, bytes: &[u8], cfg: &Config) -> Result<Option<Package>, String> {
    let file = dir.join(name);
    std::fs::write(&file, bytes).unwrap();
    archive::open(&file, cfg)
}

fn names(package: &Package) -> Vec<String> {
    package.roots.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect()
}

/// gzip members in a row are one file (RFC 1952 § 2.2), and the limit holds over them all. Bug: only the first was
/// read, so the package lost files without a word. Bytes behind the last member are no gzip: `gzip` warns and `tar`
/// fails on them, only zeros are padding.
#[test]
fn gzip_members_are_read_to_the_last() {
    let dir = scratch("members");
    let mut cfg = config(&dir);
    let whole = tar(&files());
    let (head, tail) = whole.split_at(700);
    let members = [gzip(head), gzip(tail)].concat();
    let package = open(&dir, "demo.tar.gz", &members, &cfg).unwrap().unwrap();
    assert_eq!((names(&package), package.batches.len()), (vec!["demo.dtx".to_string()], 1));
    let junk = [gzip(&whole), b"no gzip".to_vec()].concat();
    assert!(open(&dir, "junk.tar.gz", &junk, &cfg).unwrap_err().contains("gzip"));
    assert!(open(&dir, "short.tar.gz", &members[..members.len() - 9], &cfg).unwrap_err().contains("gzip"));
    // Into a new folder: an archive unpacked before is judged by its files, not unpacked again.
    cfg.cache.dir = Some(dir.join("other"));
    cfg.archive.max_size = bytesize::ByteSize::b(whole.len() as u64 - 1);
    assert!(open(&dir, "long.tar.gz", &members, &cfg).unwrap_err().contains("archive.max_size"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every container gives the package: its documented source is the root and its batch file is known.
#[test]
fn a_folder_a_zip_and_a_tar_gz_are_the_same_package() {
    let dir = scratch("same");
    let cfg = config(&dir);
    let plain = dir.join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    for (name, data) in files() {
        std::fs::write(plain.join(name.trim_start_matches("demo/")), data).unwrap();
    }
    let folder = archive::open(&plain, &cfg).unwrap().unwrap();
    let zipped = open(&dir, "demo.zip", &zip(&files()), &cfg).unwrap().unwrap();
    let tarred = open(&dir, "demo.tar.gz", &gzip(&tar(&files())), &cfg).unwrap().unwrap();
    for package in [&folder, &zipped, &tarred] {
        assert_eq!(names(package), ["demo.dtx"]);
        assert_eq!(package.batches.len(), 1);
        assert!(package.root.ends_with("demo") || package.root == plain);
    }
    // the second open reads the folder of the first
    assert_eq!(open(&dir, "again.zip", &zip(&files()), &cfg).unwrap().unwrap().root, zipped.root);
}

/// What the `.ins` writes is what `\usepackage{demo}` reads, from the archive's files ahead of the
/// distribution: the `.sty` does not exist on disk anywhere.
#[test]
fn the_package_of_an_archive_is_loaded_by_name() {
    if !crate::support::installed() {
        return;
    }
    let dir = scratch("load");
    // the suite's own cache: a cache folder of its own would build the kernel again
    let mut cfg = crate::support::config();
    let package = open(&dir, "demo.tar.gz", &gzip(&tar(&files())), &cfg).unwrap().unwrap();
    for assignment in archive::settings(&package) {
        let (path, value) = assignment.split_once('=').unwrap();
        cfg.set(path, value).unwrap();
    }
    let doc = dir.join("doc.tex");
    let text = "\\documentclass{article}\n\\usepackage{demo}\n\\begin{document}\n\\demo\n\\end{document}\n";
    std::fs::write(&doc, text).unwrap();
    let analysis = Machine::analyze(text, Some(&doc), &cfg);
    let load = analysis.facts.loads.iter().find(|l| l.name == "demo").expect("demo is loaded");
    assert_eq!(load.status, LoadStatus::Read);
    assert_eq!(package.loadable(), ["demo"]); // what `satex cache build demo.tar.gz` prepares
}

/// An entry that leaves the folder, or is absolute, refuses the whole archive, and nothing is unpacked.
#[test]
fn an_archive_that_leaves_its_folder_is_refused() {
    let dir = scratch("evil");
    let cfg = config(&dir);
    for name in ["../evil.sty", "/etc/evil.sty", "demo/../../evil.sty", "C:/evil.sty", "demo/C:evil.sty"] {
        let entries: Vec<(&str, &[u8])> = vec![("demo/demo.dtx", DTX.as_bytes()), (name, b"x")];
        for bytes in [zip(&entries), gzip(&tar(&entries))] {
            let why = open(&dir, "evil.bin", &bytes, &cfg).unwrap_err();
            assert!(why.contains("archive's folder") || why.contains("absolute"), "{name}: {why}");
        }
    }
    assert!(!dir.join("evil.sty").exists());
    let unpacked = std::fs::read_dir(dir.join("cache").join("archives")).map_or(0, |d| d.count());
    assert_eq!(unpacked, 0, "a refused archive leaves nothing behind");
    // a colon elsewhere is a name's own
    let named = zip(&[files(), vec![("demo/fig:one.txt", &b"x"[..])]].concat());
    assert!(cfg!(windows) || open(&dir, "named.zip", &named, &cfg).is_ok());
}

/// The limits are named settings: more files, or more bytes, than they allow refuses the archive.
#[test]
fn the_limits_of_archive_bound_what_unpacks() {
    let dir = scratch("limits");
    let mut cfg = config(&dir);
    cfg.archive.max_files = 2;
    assert!(open(&dir, "a.zip", &zip(&files()), &cfg).unwrap_err().contains("archive.max_files"));
    let mut cfg = config(&dir);
    cfg.archive.max_size = bytesize::ByteSize::b(40);
    assert!(open(&dir, "b.tar.gz", &gzip(&tar(&files())), &cfg).unwrap_err().contains("archive.max_size"));
}

/// `data` as an `.xz` file of one block in stored chunks, its checksums left zero.
pub(crate) fn xz(data: &[u8]) -> Vec<u8> {
    let mut out = b"\xfd7zXZ\0\0\0\0\0\0\0".to_vec();
    out.extend([2, 0, 0x21, 1, 0x1c, 0, 0, 0, 0, 0, 0, 0]);
    for (i, chunk) in data.chunks(1 << 16).enumerate() {
        out.push(if i == 0 { 1 } else { 2 });
        out.extend(((chunk.len() - 1) as u16).to_be_bytes());
        out.extend(chunk);
    }
    out.push(0);
    out.resize(out.len().next_multiple_of(4), 0);
    // an index of no records, its checksum, the footer
    out.extend([0; 4 + 4 + 10]);
    out.extend(b"YZ");
    out
}

/// An `.xz` is the same package, and `archive.max_size` ends it before what is past it is made.
#[test]
fn a_tar_xz_unpacks_to_its_limit() {
    let dir = scratch("xz");
    let packed = xz(&tar(&files()));
    let package = open(&dir, "a.tar.xz", &packed, &config(&dir)).unwrap().unwrap();
    assert_eq!(names(&package), names(&open(&dir, "a.zip", &zip(&files()), &config(&dir)).unwrap().unwrap()));
    let mut cfg = config(&scratch("xz-limit"));
    cfg.archive.max_size = bytesize::ByteSize::kib(1);
    assert!(open(&dir, "b.tar.xz", &packed, &cfg).unwrap_err().contains("archive.max_size"));
}

/// A folder is made on the disk as a file is, so it counts as one, and no name is longer than a path may be.
#[test]
fn folders_of_an_archive_count_as_files() {
    let dir = scratch("folders");
    let deep = "d/".repeat(29) + "README";
    let demo = ("demo.dtx", DTX.as_bytes());
    let mut cfg = config(&dir);
    cfg.archive.max_files = 31;
    assert!(open(&dir, "a.tar", &tar(&[demo, (&deep, b"")]), &cfg).is_ok());
    let two = tar(&[demo, (&deep, b""), ("e/README", b"")]);
    assert!(open(&dir, "b.tar", &two, &cfg).unwrap_err().contains("archive.max_files"));
    let long = zip(&[demo, (&"n".repeat(5000), b"")]);
    assert!(open(&dir, "c.zip", &long, &config(&dir)).unwrap_err().contains("4096"));
}

/// A file that is no archive and no folder is read as it is.
#[test]
fn a_plain_file_is_no_package_input() {
    let dir = scratch("plain");
    let cfg = config(&dir);
    assert!(open(&dir, "demo.dtx", DTX.as_bytes(), &cfg).unwrap().is_none());
}

/// `satex lint pkg.zip` needs no `-f`. A query's words are names, so a package among them must be told to
/// go to `-f`: passed over, the query would answer about the folder it was run in.
#[test]
fn the_command_line_takes_an_archive_by_name() {
    let dir = scratch("cli");
    std::fs::write(dir.join("demo.zip"), zip(&files())).unwrap();
    let run = |args: &[&str]| {
        let out = crate::support::satex().args(args).current_dir(&dir).output().unwrap();
        (out.status.code(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let (_, said) = run(&["query", "compat", "demo.zip"]);
    assert!(said.contains("name it with -f demo.zip"), "{said}");
    let (_, said) = run(&["lint", "--fix", "demo.zip"]);
    assert!(said.contains("does not write into an archive"), "{said}");
}
