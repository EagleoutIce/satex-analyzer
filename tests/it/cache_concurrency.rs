//! Processes sharing one cache directory report what one process alone
//! reports, whoever writes the cache first.

use crate::support::installed;
use std::path::{Path, PathBuf};

/// A project with its own empty cache directory.
fn project(name: &str) -> PathBuf {
    let dir = crate::support::tmp_root().join(format!("satex-cache-concurrency-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("cache")).expect("temporary directory");
    dir
}

/// `satex query diagnostics` on `source`, as JSON, against `dir`'s cache.
fn run(dir: &Path, source: &str) -> std::process::Child {
    crate::support::satex()
        .args([
            "query",
            "diagnostics",
            "-f",
            source,
            "--format",
            "json",
            "--set",
            "limits.seconds=0",
            "--set",
            "clock=2026-01-01T12:00:00Z",
        ])
        .current_dir(dir)
        .env("SATEX_CACHE", dir.join("cache"))
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("satex runs")
}

fn wait(child: std::process::Child) -> String {
    let out = child.wait_with_output().expect("satex finishes");
    assert!(out.status.success(), "satex failed: {:?}", out.status);
    String::from_utf8(out.stdout).expect("json is utf-8")
}

/// Each document uses a different preamble, so a package read after two
/// preambles puts two trees in one cache file.
fn documents(dir: &Path) -> Vec<&'static str> {
    let files: [(&str, &str); 3] = [
        ("plain.tex", "\\documentclass{article}\n\\begin{document}\nHello.\n\\end{document}\n"),
        (
            "color.tex",
            "\\documentclass{article}\n\\usepackage{xcolor}\n\\begin{document}\n\
             \\definecolor{mine}{rgb}{1,0,0}\\textcolor{mine}{x}\n\\end{document}\n",
        ),
        (
            "tools.tex",
            "\\documentclass{article}\n\\newcommand\\before{}\n\\usepackage{xcolor}\n\
             \\usepackage{etoolbox}\n\\begin{document}\\relax\\end{document}\n",
        ),
    ];
    for (name, text) in files {
        std::fs::write(dir.join(name), text).expect("document");
    }
    files.iter().map(|(name, _)| *name).collect()
}

/// The cache directory's entries, for a corruption check afterwards.
fn caches(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir.join("cache"))
        .expect("cache directory")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn processes_racing_on_one_cache_agree_with_a_serial_run() {
    if !installed() {
        return;
    }
    // One process alone, nothing else touching the cache.
    let alone = project("serial");
    let names = documents(&alone);
    let serial: Vec<String> = names.iter().map(|name| wait(run(&alone, name))).collect();

    // Three processes at once on a fresh cache: each builds the kernel and the
    // packages and races to store them.
    let shared = project("racing");
    documents(&shared);
    let racing: Vec<std::process::Child> = names.iter().map(|name| run(&shared, name)).collect();
    let raced: Vec<String> = racing.into_iter().map(wait).collect();
    for (i, name) in names.iter().enumerate() {
        assert_eq!(raced[i], serial[i], "{name} read differently while three processes shared a cache");
    }

    // The cache left behind is readable and gives the same report: a torn or
    // mis-grafted entry would show here.
    for (i, name) in names.iter().enumerate() {
        assert_eq!(wait(run(&shared, name)), serial[i], "{name} after the race");
    }
    let left = caches(&shared);
    assert!(
        left.iter().any(|n| n.starts_with("format-") && n.ends_with(".postcard")),
        "a kernel cache was stored: {left:?}"
    );
    assert!(
        left.iter().any(|n| n.starts_with("package-") && n.ends_with(".postcard")),
        "a package cache was stored: {left:?}"
    );
    // No temporary is left: each write renamed into place or died with its process.
    assert_eq!(left.iter().filter(|n| n.ends_with(".tmp")).count(), 0, "{left:?}");
}

#[test]
fn one_document_in_many_processes_at_once_reports_one_answer() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{xcolor}\n\\begin{document}\n\
                  \\definecolor{mine}{rgb}{1,0,0}\\textcolor{mine}{x}\n\\end{document}\n";
    // The report of a document with a cache of its own, which every racing
    // process must match.
    let alone = project("same-alone");
    std::fs::write(alone.join("doc.tex"), source).expect("doc.tex");
    let expected = wait(run(&alone, "doc.tex"));

    let dir = project("same");
    std::fs::write(dir.join("doc.tex"), source).expect("doc.tex");
    // Four processes on one fresh cache, one document: one store wins, and none may disagree.
    let racing: Vec<std::process::Child> = (0..4).map(|_| run(&dir, "doc.tex")).collect();
    let answers: Vec<String> = racing.into_iter().map(wait).collect();
    for (i, answer) in answers.iter().enumerate() {
        assert_eq!(*answer, expected, "process {i} of four disagreed with a run of its own");
    }
    // The cache they left gives the same answer again.
    assert_eq!(wait(run(&dir, "doc.tex")), expected, "the cache they left");
    // One package cache file, not one per process.
    let left = caches(&dir);
    let packages = left.iter().filter(|n| n.starts_with("package-") && n.ends_with(".postcard")).count();
    assert!(packages > 0, "the race stored the packages it read: {left:?}");
    assert_eq!(left.iter().filter(|n| n.ends_with(".tmp")).count(), 0, "{left:?}");
}

/// Writers of one file each write a temporary of their own and rename it into place. With one
/// shared temporary (`blobs.part`) the first rename took it away under the others: their rename
/// failed, or put half of another writer's bytes in place for a reader to choke on.
#[test]
fn writers_of_one_file_share_no_temporary() {
    use satex::tlver::extract::{Blob, Blobs, Layer, Status};
    const WRITERS: usize = 8;
    const ROUNDS: usize = 40;
    const ENTRIES: u64 = 2000;
    let dir =
        crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-atomic-{}", std::process::id())));
    let layer = &Layer(dir.clone());
    let blobs: &Blobs =
        &(0..ENTRIES).map(|n| ((n, n.to_string()), Blob { status: Status::Ok, ..Blob::default() })).collect();
    std::thread::scope(|scope| {
        for _ in 0..WRITERS {
            scope.spawn(move || {
                for _ in 0..ROUNDS {
                    layer.save_blobs(blobs).expect("every write lands");
                    assert_eq!(layer.load().expect("a reader sees a whole file").1.len(), blobs.len());
                }
            });
        }
    });
    let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(left, ["blobs.tlb"], "no temporary stays");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Extractions run at once (`query compat` in several projects) each read the layer before their runs and
/// write after them: a plain write dropped the runs the others had made, and their packages answered "?" again.
#[test]
fn extractions_keep_each_others_runs() {
    use satex::tlver::extract::{Blob, Blobs, Layer, Status};
    const WRITERS: u64 = 8;
    const ROUNDS: u64 = 10;
    let dir =
        crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-merge-{}", std::process::id())));
    let layer = &Layer(dir.join("local"));
    std::thread::scope(|scope| {
        for writer in 0..WRITERS {
            scope.spawn(move || {
                for round in 0..ROUNDS {
                    let blob = Blob { status: Status::Ok, ..Blob::default() };
                    let own: Blobs = [((writer * ROUNDS + round, "k".to_string()), blob)].into_iter().collect();
                    let asked = [(writer.to_string(), round.to_string())].into_iter().collect();
                    layer.merge(&own, &asked).expect("every merge lands");
                }
            });
        }
    });
    assert_eq!(layer.load().unwrap().1.len() as u64, WRITERS * ROUNDS);
    let _ = std::fs::remove_dir_all(&dir);
}
