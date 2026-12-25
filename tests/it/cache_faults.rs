//! Every kind of file satex keeps, damaged in every way a full disk, a killed process, another program or a failing
//! disk damages one. A run on it reports what a run on an empty cache reports, ends in order, and stores the file anew.

use crate::crash::DEATHS;
use crate::support::{installed, satex, table, tmp_root};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Kernel, packages, checkpoints, the trees' index, probes and a stored run: a document that leaves one of each. The
/// missing file makes the run ask the disk for what is not there.
const DOCUMENT: &str = "\\documentclass{article}\n\\usepackage{xcolor}\n\\usepackage{url}\n\\begin{document}\n\
\\definecolor{mine}{rgb}{1,0,0}\\textcolor{mine}{x}\\section{A}\\label{a}\\ref{b}\\input{nowhere}\n\\end{document}\n";

type Files = BTreeMap<String, Vec<u8>>;

/// What a cache folder keeps, by name: no locks, no background state.
fn kept(cache: &Path) -> Files {
    let entries = std::fs::read_dir(cache).expect("a cache").flatten().filter(|e| e.path().is_file());
    let named = entries.map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()));
    named.filter(|(n, _)| n.ends_with(".postcard")).filter_map(|(n, p)| Some((n, std::fs::read(p).ok()?))).collect()
}

/// Whether a run without a stored one reads the cache `name` and stores it again if it is no good. It may have no
/// question for the trees' index, the probes and the hashes.
fn read_again(name: &str) -> bool {
    ["package-", "document-", "checkpoints-", "format-"].iter().any(|kind| name.starts_with(kind))
}

/// `satex query diagnostics` in `dir` on its cache, behind the shell commands `before`.
fn command(dir: &Path, before: &str) -> Command {
    let exe = satex();
    let mut command = match before.is_empty() {
        true => satex(),
        false => {
            let mut sh = Command::new("sh");
            sh.args(["-c", &format!("{before}; exec \"$0\" \"$@\"")]).arg(exe.get_program());
            sh.envs(exe.get_envs().filter_map(|(k, v)| Some((k, v?))));
            sh
        }
    };
    let set = ["limits.seconds=0", "limits.checkpoint_disk_steps=0", "clock=2026-01-01T12:00:00Z"];
    command.args(["query", "diagnostics", "-f", "main.tex", "--format", "json"]);
    command.args(set.iter().flat_map(|s| ["--set", s])).current_dir(dir).env("SATEX_CACHE", dir.join("cache"));
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    command
}

/// What the run printed, or how it died.
fn report(mut command: Command) -> Result<String, String> {
    let out = command.output().expect("satex starts");
    let (said, told) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    match out.status.success() && !DEATHS.iter().any(|d| said.contains(d) || told.contains(d)) {
        true => Ok(said.into_owned()),
        false => Err(format!("{}: {told}", out.status)),
    }
}

/// A document in a folder of its own, what a run says of it on an empty cache but for the kernel, and the files that
/// run leaves. A stored run is named by its document's path, so every damage happens in this one folder.
struct Sound {
    dir: PathBuf,
    report: String,
    files: Files,
}

impl Sound {
    fn new(tag: &str) -> Sound {
        let dir = crate::support::scratch_dir(tmp_root().join(format!("faults-{tag}")));
        std::fs::write(dir.join("main.tex"), DOCUMENT).expect("the document");
        crate::support::own_cache(dir.join("cache"));
        let report = report(command(&dir, "")).expect("a sound run");
        let files = kept(&dir.join("cache"));
        for kind in ["format-", "package-", "document-", "checkpoints-", "index-"] {
            assert!(files.keys().any(|n| n.starts_with(kind)), "the document leaves a {kind} file: {:?}", files.keys());
        }
        Sound { dir, report, files }
    }

    fn at(&self, name: &str) -> PathBuf {
        self.dir.join("cache").join(name)
    }

    /// The cache holds the sound files whose name `pick` takes, and nothing else.
    fn fill(&self, pick: impl Fn(&str) -> bool) {
        crate::support::scratch_dir(self.dir.join("cache"));
        for (name, bytes) in self.files.iter().filter(|(n, _)| pick(n)) {
            std::fs::write(self.at(name), bytes).expect("a cache file");
        }
    }

    /// What is wrong with a run behind the shell commands `before`: it says what the sound one says.
    fn differs(&self, before: &str) -> Option<String> {
        match report(command(&self.dir, before)) {
            Err(why) => Some(why),
            Ok(said) => (said != self.report).then(|| format!("another report: {said}")),
        }
    }

    /// What is wrong with the files left: no half-written one stays, and every cache is whole.
    fn left(&self) -> Option<String> {
        let names = std::fs::read_dir(self.dir.join("cache")).expect("a cache").flatten();
        let names: Vec<String> = names.map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        if names.iter().any(|n| n.ends_with(".tmp")) {
            return Some(format!("a temporary stays: {names:?}"));
        }
        let mut verify = satex();
        verify.args(["cache", "verify", "--format", "json"]).current_dir(&self.dir);
        let out = verify.env("SATEX_CACHE", self.dir.join("cache")).output().expect("satex starts");
        let said: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
        said["removed"].as_array().is_none_or(|r| !r.is_empty()).then(|| format!("damaged files stay: {said}"))
    }
}

/// What stands at a file's name afterwards.
enum Damage {
    Bytes(Vec<u8>),
    Unreadable,
    Folder,
}

/// `bytes` with one bit at `at` flipped.
fn flipped(bytes: &[u8], at: usize) -> Damage {
    let mut bytes = bytes.to_vec();
    if let Some(byte) = bytes.get_mut(at) {
        *byte ^= 1;
    }
    Damage::Bytes(bytes)
}

/// How a file is damaged, from its bytes and those of a cache of another kind.
type Fault = (&'static str, fn(&[u8], &[u8]) -> Damage);

const FAULTS: [Fault; 12] = [
    ("empty", |_, _| Damage::Bytes(Vec::new())),
    ("one byte left", |b, _| Damage::Bytes(b[..1].to_vec())),
    ("half left", |b, _| Damage::Bytes(b[..b.len() / 2].to_vec())),
    ("the last byte gone", |b, _| Damage::Bytes(b[..b.len() - 1].to_vec())),
    ("a bit of the first byte", |b, _| flipped(b, 0)),
    ("a bit of the head", |b, _| flipped(b, b.len() / 16)),
    ("a bit of the body", |b, _| flipped(b, b.len() / 2)),
    ("a bit of the last byte", |b, _| flipped(b, b.len() - 1)),
    // lengths past any memory wherever one is read, behind a version that still fits
    ("lengths without end", |b, _| Damage::Bytes([&b[..1], &[0xff; 64][..], &b[1..]].concat())),
    ("another kind's bytes", |_, other| Damage::Bytes(other.to_vec())),
    ("unreadable", |_, _| Damage::Unreadable),
    ("a folder", |_, _| Damage::Folder),
];

/// Puts `damage` at `file`.
fn damage(file: &Path, damage: &Damage) {
    std::fs::remove_file(file).expect("the file stands");
    match damage {
        Damage::Bytes(bytes) => std::fs::write(file, bytes).expect("damaged"),
        Damage::Folder => std::fs::create_dir(file).expect("a folder"),
        Damage::Unreadable => {
            std::fs::write(file, b"nothing of use").expect("damaged");
            #[cfg(unix)]
            std::fs::set_permissions(file, std::os::unix::fs::PermissionsExt::from_mode(0o000)).expect("closed");
        }
    }
}

/// Intuition: a cache only saves work, so whatever becomes of its files a run says what it says without them, and
/// leaves sound ones. Each fault hits every file of a group at once: the stored run, what a run reads where none is
/// stored, and the kernel. Bugs pinned: a damaged length in the checkpoints asked for more memory than there is and
/// ended every later run of the document; a flipped bit that still decoded was believed; an unreadable file was
/// written again as unreadable, so it was never used.
fn damaged(k: usize) {
    if !installed() {
        return;
    }
    let sound = Sound::new(&format!("damaged-{k}"));
    type Pick = fn(&str) -> bool;
    let (kernel, stored): (Pick, Pick) = (|n| n.starts_with("format-"), |n| n.starts_with("document-"));
    let parts: Pick = |n| !n.starts_with("format-") && !n.starts_with("document-");
    // The files that may stay as they are: a run reads one kernel, the suite has many.
    let others = sound.files.keys().filter(|n| kernel(n)).count() - 1;
    let mut rows: Vec<(String, Pick, usize, Fault)> = Vec::new();
    for (group, pick) in [("the stored run", stored), ("what a run reads", parts)] {
        rows.extend(FAULTS.map(|fault| (format!("{group}: {}", fault.0), pick, 0, fault)));
    }
    // A kernel is built anew in each: the one fault that only the seal tells.
    rows.push(("the kernel: a bit of the body".into(), kernel, others, FAULTS[6]));
    let rows: Vec<_> = crate::part(rows, k).collect();
    let of = |kind: &str| sound.files.iter().find(|(n, _)| n.starts_with(kind)).expect("a file of each kind").1;
    let (index, package) = (of("index-"), of("package-"));
    table(
        &rows,
        |row| &row.0,
        |(_, pick, others, fault)| {
            // no stored run is there to answer in place of what is damaged, its checkpoints neither: a run that resumes
            // from them opens no kernel
            sound.fill(|n| pick(n) || !(stored(n) || n.starts_with("checkpoints-")));
            let mut then: BTreeMap<&String, Option<Vec<u8>>> = BTreeMap::new();
            for (name, bytes) in sound.files.iter().filter(|(n, _)| pick(n)) {
                let how = fault.1(bytes, if name.starts_with("index-") { package } else { index });
                damage(&sound.at(name), &how);
                then.insert(name, if let Damage::Bytes(bytes) = how { Some(bytes) } else { None });
            }
            if let Some(why) = sound.differs("") {
                return Some(why);
            }
            let now = kept(&sound.dir.join("cache"));
            let stands = |n: &String, was: &Option<Vec<u8>>| now.get(n).is_none_or(|now| was.as_ref() == Some(now));
            let stay: Vec<_> = then.iter().filter(|(n, was)| read_again(n) && stands(n, was)).map(|(n, _)| n).collect();
            if stay.len() > *others {
                return Some(format!("not replaced: {stay:?}"));
            }
            sound.differs("").map(|why| format!("on what the run left: {why}"))
        },
    );
}
parts!(a_damaged_cache_changes_no_report_and_is_replaced => damaged);

/// Intuition: a store that fails leaves the report as it is, no file behind, and the next run able to store. Bugs
/// pinned: none known, no test had a disk without room, a process killed inside a write, or a cache cleared under a
/// run. `ulimit -f` stands for the full disk: a write past it fails, or kills the process where it is not caught.
#[cfg(unix)]
#[test]
fn a_cache_that_cannot_be_written_changes_no_report() {
    if !installed() {
        return;
    }
    let sound = Sound::new("unwritten");
    let kernel = |n: &str| n.starts_with("format-");
    // blocks of 512 or 1024 bytes: less than a package here takes
    const FULL: &str = "ulimit -f 4";
    sound.fill(kernel);
    assert_eq!(sound.differs(&format!("trap '' XFSZ; {FULL}")), None, "no room");
    assert_eq!(sound.left(), None, "no room");
    assert_eq!(sound.differs(""), None, "room again");

    sound.fill(kernel);
    let killed = command(&sound.dir, &format!("ulimit -c 0; {FULL}")).output().expect("satex starts");
    assert_eq!(killed.status.code(), None, "a write past the limit ends the process: {:?}", killed.status);
    assert_eq!(sound.differs(""), None, "after a killed writer");
    assert_eq!(sound.differs(""), None, "on what followed a killed writer");

    sound.fill(kernel);
    let cache = sound.dir.join("cache");
    let mode = |mode| std::fs::set_permissions(&cache, std::os::unix::fs::PermissionsExt::from_mode(mode));
    mode(0o500).expect("closed");
    let said = sound.differs("");
    mode(0o700).expect("open");
    assert_eq!(said, None, "a read-only folder");
}

/// Intuition: whoever else works on the cache, each run reads whole files or none. Three processes meet one damaged
/// cache and each replaces it, then a run's cache is cleared again and again while it reads and writes.
#[test]
fn a_damaged_or_vanishing_cache_is_shared_in_order() {
    if !installed() {
        return;
    }
    let sound = Sound::new("shared");
    let parts: Vec<&String> = sound.files.keys().filter(|n| !n.starts_with("format-")).collect();
    sound.fill(|_| true);
    for name in parts.iter().filter(|n| read_again(n)) {
        let bytes = &sound.files[*name];
        damage(&sound.at(name), &flipped(bytes, bytes.len() / 2));
    }
    let said: Vec<Option<String>> = std::thread::scope(|s| {
        let racing: Vec<_> = (0..3).map(|_| s.spawn(|| sound.differs(""))).collect();
        racing.into_iter().map(|r| r.join().expect("a run")).collect()
    });
    assert!(said.iter().all(Option::is_none), "three processes on a damaged cache: {said:?}");
    assert_eq!(sound.differs(""), None, "on what the three left");
    assert_eq!(sound.left(), None);

    sound.fill(|n| !n.starts_with("document-"));
    let mut run = command(&sound.dir, "").spawn().expect("satex starts");
    while run.try_wait().expect("satex runs").is_none() {
        for name in &parts {
            let _ = std::fs::remove_file(sound.at(name));
        }
        crate::support::pause(std::time::Duration::from_millis(1));
    }
    let out = run.wait_with_output().expect("satex ends");
    assert!(out.status.success(), "{:?}", out.status);
    assert_eq!(String::from_utf8_lossy(&out.stdout), sound.report, "the cache was cleared under the run");
    assert_eq!(sound.differs(""), None, "after the clearing");
}
