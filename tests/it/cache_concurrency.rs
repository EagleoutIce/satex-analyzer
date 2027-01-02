use crate::support::installed;
use std::path::{Path, PathBuf};

fn project(name: &str) -> PathBuf {
    let dir = crate::support::tmp_root().join(format!("satex-cache-concurrency-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("cache")).expect("temporary directory");
    dir
}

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
    let alone = project("serial");
    let names = documents(&alone);
    let serial: Vec<String> = names.iter().map(|name| wait(run(&alone, name))).collect();

    let shared = project("racing");
    documents(&shared);
    let racing: Vec<std::process::Child> = names.iter().map(|name| run(&shared, name)).collect();
    let raced: Vec<String> = racing.into_iter().map(wait).collect();
    for (i, name) in names.iter().enumerate() {
        assert_eq!(raced[i], serial[i], "{name} read differently while three processes shared a cache");
    }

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
    assert_eq!(left.iter().filter(|n| n.ends_with(".tmp")).count(), 0, "{left:?}");
}

#[test]
fn one_document_in_many_processes_at_once_reports_one_answer() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{xcolor}\n\\begin{document}\n\
                  \\definecolor{mine}{rgb}{1,0,0}\\textcolor{mine}{x}\n\\end{document}\n";
    let alone = project("same-alone");
    std::fs::write(alone.join("doc.tex"), source).expect("doc.tex");
    let expected = wait(run(&alone, "doc.tex"));

    let dir = project("same");
    std::fs::write(dir.join("doc.tex"), source).expect("doc.tex");
    let racing: Vec<std::process::Child> = (0..4).map(|_| run(&dir, "doc.tex")).collect();
    let answers: Vec<String> = racing.into_iter().map(wait).collect();
    for (i, answer) in answers.iter().enumerate() {
        assert_eq!(*answer, expected, "process {i} of four disagreed with a run of its own");
    }
    assert_eq!(wait(run(&dir, "doc.tex")), expected, "the cache they left");
    let left = caches(&dir);
    let packages = left.iter().filter(|n| n.starts_with("package-") && n.ends_with(".postcard")).count();
    assert!(packages > 0, "the race stored the packages it read: {left:?}");
    assert_eq!(left.iter().filter(|n| n.ends_with(".tmp")).count(), 0, "{left:?}");
}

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
        &(0..ENTRIES).map(|n| ((n, "k".to_string()), Blob { status: Status::Ok, ..Blob::default() })).collect();
    std::thread::scope(|scope| {
        for _ in 0..WRITERS {
            scope.spawn(move || {
                for _ in 0..ROUNDS {
                    layer.save_blobs(blobs).expect("every write lands");
                    assert_eq!(layer.blobs("k").expect("a reader sees a whole file").len(), blobs.len());
                }
            });
        }
    });
    let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(left, ["blobs.k.tlb"], "no temporary stays");
    let _ = std::fs::remove_dir_all(&dir);
}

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
                    layer.merge("k", &own, &asked).expect("every merge lands");
                }
            });
        }
    });
    assert_eq!(layer.blobs("k").unwrap().len() as u64, WRITERS * ROUNDS);
    let _ = std::fs::remove_dir_all(&dir);
}
