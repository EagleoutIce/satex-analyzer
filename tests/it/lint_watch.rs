//! `satex lint --watch` and `--output`: one run in memory, one document per round.

use std::io::Read as _;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Watch {
    child: std::process::Child,
    out: Arc<Mutex<String>>,
    err: Arc<Mutex<String>>,
}

impl Watch {
    fn start(dir: &std::path::Path, args: &[&str]) -> Watch {
        Watch::with(dir, &["--no-config"], args)
    }

    fn with(dir: &std::path::Path, extra: &[&str], args: &[&str]) -> Watch {
        let mut child = crate::support::satex()
            .args(["lint", "-f", "doc.tex", "--watch", "--set", "watch.settle_ms=20"])
            .args(["--set", "watch.poll_ms=20"])
            .args(extra)
            .args(args)
            .current_dir(dir)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let (out, err) = (Arc::new(Mutex::new(String::new())), Arc::new(Mutex::new(String::new())));
        for (stream, sink) in [
            (Box::new(child.stdout.take().unwrap()) as Box<dyn std::io::Read + Send>, out.clone()),
            (Box::new(child.stderr.take().unwrap()), err.clone()),
        ] {
            std::thread::spawn(move || {
                let (mut stream, mut chunk) = (stream, [0u8; 4096]);
                while let Ok(n @ 1..) = stream.read(&mut chunk) {
                    sink.lock().unwrap().push_str(&String::from_utf8_lossy(&chunk[..n]));
                }
            });
        }
        Watch { child, out, err }
    }

    fn rounds(&self, json: bool) -> Vec<String> {
        let out = self.out.lock().unwrap().clone();
        match json {
            true => out.lines().map(str::to_string).collect(),
            false => {
                let mut parts: Vec<String> = out.split("\x0c\n").map(str::to_string).collect();
                parts.pop();
                parts
            }
        }
    }

    fn wait_rounds(&self, json: bool, n: usize) -> Vec<String> {
        let until = Instant::now() + crate::support::under_load(Duration::from_secs(180));
        loop {
            let rounds = self.rounds(json);
            if rounds.len() >= n {
                return rounds;
            }
            assert!(Instant::now() < until, "{n} rounds wanted, got {rounds:?}; stderr: {}", self.err.lock().unwrap());
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[cfg(unix)]
    fn interrupt(&mut self) -> Option<i32> {
        // SAFETY: `kill` only sends a signal to a child of this process.
        unsafe { libc::kill(self.child.id() as i32, libc::SIGINT) };
        self.child.wait().ok()?.code()
    }

    #[cfg(not(unix))]
    fn interrupt(&mut self) -> Option<i32> {
        self.child.kill().ok()?;
        self.child.wait().ok().map(|_| 0)
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn doc(body: &str) -> String {
    format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n")
}

fn project(tag: &str, text: &str) -> std::path::PathBuf {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("lint-watch-{tag}")));
    std::fs::write(dir.join("doc.tex"), text).unwrap();
    dir
}

fn count(round: &str) -> usize {
    serde_json::from_str::<Vec<serde_json::Value>>(round).unwrap().len()
}

#[test]
fn two_edits_are_two_rounds() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("two", &doc("Fine."));
    let mut watch = Watch::start(&dir, &["--format", "json"]);
    let first = watch.wait_rounds(true, 1);
    assert_eq!(count(&first[0]), 0, "{first:?}");
    std::fs::write(dir.join("doc.tex"), doc("Broken \\undefinedcommand.")).unwrap();
    let second = watch.wait_rounds(true, 2);
    assert!(count(&second[1]) > 0, "{second:?}");
    std::fs::write(dir.join("doc.tex"), doc("Fine again.")).unwrap();
    let third = watch.wait_rounds(true, 3);
    assert_eq!(count(&third[2]), 0, "{third:?}");
    assert_eq!(watch.interrupt(), Some(0), "{}", watch.err.lock().unwrap());
}

#[test]
fn a_deleted_and_written_file_is_one_change() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("replace", &doc("Fine."));
    let watch = Watch::start(&dir, &["--format", "json", "--set", "watch.settle_ms=400"]);
    watch.wait_rounds(true, 1);
    let text = doc("Broken \\undefinedcommand.");
    std::fs::remove_file(dir.join("doc.tex")).unwrap();
    std::fs::write(dir.join("doc.tex"), &text).unwrap();
    let rounds = watch.wait_rounds(true, 2);
    assert!(count(&rounds[1]) > 0, "{rounds:?}");
    std::fs::write(dir.join("doc.tex"), &text).unwrap();
    std::fs::write(dir.join("doc.tex"), doc("Fine.")).unwrap();
    let rounds = watch.wait_rounds(true, 3);
    assert_eq!(count(&rounds[2]), 0, "{rounds:?}");
    assert_eq!(rounds.len(), 3, "{rounds:?}");
}

#[test]
fn every_format_gives_one_document_per_round() {
    if !crate::support::installed() {
        return;
    }
    for (format, json) in [
        ("json", true),
        ("sarif", true),
        ("lsp", true),
        ("csv", false),
        ("markdown", false),
        ("github", false),
        ("texlog", false),
        ("compact", false),
        ("text", false),
    ] {
        let dir = project(format, &doc("Fine."));
        let watch = Watch::start(&dir, &["--format", format]);
        watch.wait_rounds(json, 1);
        std::fs::write(dir.join("doc.tex"), doc("Broken \\undefinedcommand.")).unwrap();
        let rounds = watch.wait_rounds(json, 2);
        assert_eq!(rounds.len(), 2, "{format}: {rounds:?}");
        assert_ne!(rounds[0], rounds[1], "{format}: the edit's findings are in the second round");
        if json {
            rounds.iter().for_each(|r| drop(serde_json::from_str::<serde_json::Value>(r).unwrap()));
        }
    }
}

#[test]
fn a_changed_input_file_is_a_round() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("input", &doc("\\input{chap}"));
    std::fs::write(dir.join("chap.tex"), "Fine.\n").unwrap();
    let watch = Watch::start(&dir, &["--format", "json"]);
    let first = watch.wait_rounds(true, 1);
    assert_eq!(count(&first[0]), 0, "{first:?}");
    std::fs::write(dir.join("chap.tex"), "Broken \\undefinedcommand.\n").unwrap();
    let rounds = watch.wait_rounds(true, 2);
    assert!(count(&rounds[1]) > 0, "{rounds:?}");
}

#[test]
fn output_files_follow_the_rounds() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("files", &doc("Fine."));
    let once = crate::support::satex()
        .args(["lint", "-f", "doc.tex", "--output", "json=once.json", "--output", "sarif=once.sarif"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(once.status.success(), "{}", String::from_utf8_lossy(&once.stderr));
    assert!(std::fs::read_to_string(dir.join("once.sarif")).unwrap().contains("\"version\""));
    assert_eq!(std::fs::read_to_string(dir.join("once.json")).unwrap().trim(), "[]");
    let watch = Watch::start(&dir, &["--format", "compact", "--output", "json=w.json", "--output", "sarif=w.sarif"]);
    watch.wait_rounds(false, 1);
    let first = std::fs::metadata(dir.join("w.json")).unwrap().modified().unwrap();
    std::fs::write(dir.join("doc.tex"), doc("Fine, said differently.")).unwrap();
    watch.wait_rounds(false, 2);
    assert_eq!(std::fs::metadata(dir.join("w.json")).unwrap().modified().unwrap(), first, "same findings, same file");
    std::fs::write(dir.join("doc.tex"), doc("Broken \\undefinedcommand.")).unwrap();
    watch.wait_rounds(false, 3);
    assert!(std::fs::read_to_string(dir.join("w.json")).unwrap().contains("\"code\""));
    assert!(std::fs::read_to_string(dir.join("w.sarif")).unwrap().contains("results"));
    let left: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn an_edit_during_a_round_ends_it() {
    if !crate::support::installed() {
        return;
    }
    let slow = doc("\\newcount\\n\\loop\\advance\\n1 \\ifnum\\n<1000000 \\repeat \\undefinedcommand");
    let dir = project("during", &slow);
    let watch = Watch::start(&dir, &["--format", "json", "-v"]);
    let until = Instant::now() + crate::support::under_load(Duration::from_secs(120));
    while !watch.err.lock().unwrap().contains("doc.tex") {
        assert!(Instant::now() < until, "{}", watch.err.lock().unwrap());
        std::thread::sleep(Duration::from_millis(10));
    }
    std::fs::write(dir.join("doc.tex"), doc("Fine.")).unwrap();
    let rounds = watch.wait_rounds(true, 1);
    assert_eq!(count(&rounds[0]), 0, "the first document is the edit's: {rounds:?}");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(watch.rounds(true).len(), 1, "the cut round gave nothing");
    assert!(watch.err.lock().unwrap().contains("round 1"), "{}", watch.err.lock().unwrap());
}

fn said(watch: &Watch, what: &str, n: usize) {
    let until = Instant::now() + crate::support::under_load(Duration::from_secs(120));
    while watch.err.lock().unwrap().matches(what).count() < n {
        assert!(Instant::now() < until, "no {n}x `{what}`: {}", watch.err.lock().unwrap());
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_missing_document_keeps_the_watch() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("missing", &doc("Fine."));
    let mut watch = Watch::start(&dir, &["--format", "json"]);
    assert_eq!(count(&watch.wait_rounds(true, 1)[0]), 0);
    for (round, text) in [(2, doc("Broken \\undefinedcommand.")), (3, doc("Fine again."))] {
        std::fs::remove_file(dir.join("doc.tex")).unwrap();
        said(&watch, "doc.tex", round - 1);
        assert_eq!(watch.rounds(true).len(), round - 1, "the error is no round");
        std::fs::write(dir.join("doc.tex"), text).unwrap();
        let rounds = watch.wait_rounds(true, round);
        assert_eq!(count(&rounds[round - 1]) > 0, round == 2, "{rounds:?}");
    }
    assert_eq!(watch.interrupt(), Some(0));
}

#[test]
fn an_invalid_settings_file_keeps_the_watch() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("settings", &doc("Broken \\undefinedcommand."));
    let off = "lint_off: [undefined-control-sequence]\n";
    std::fs::write(dir.join("satex.yaml"), off).unwrap();
    let mut watch = Watch::with(&dir, &[], &["--format", "json"]);
    assert_eq!(count(&watch.wait_rounds(true, 1)[0]), 0, "the setting applies");
    std::fs::write(dir.join("satex.yaml"), "lint_off: [\n").unwrap();
    let rounds = watch.wait_rounds(true, 2);
    said(&watch, "ignored", 1);
    assert!(count(&rounds[1]) > 0, "without the file's settings: {rounds:?}");
    std::fs::write(dir.join("satex.yaml"), off).unwrap();
    let rounds = watch.wait_rounds(true, 3);
    assert_eq!(count(&rounds[2]), 0, "the settings apply again: {rounds:?}");
    assert_eq!(watch.interrupt(), Some(0));
}

#[test]
fn a_settings_file_created_later_is_a_round() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("settings-new", &doc("Broken \\undefinedcommand."));
    let mut watch = Watch::with(&dir, &[], &["--format", "json"]);
    assert!(count(&watch.wait_rounds(true, 1)[0]) > 0, "no settings yet");
    std::fs::write(dir.join("satex.yaml"), "lint_off: [undefined-control-sequence]\n").unwrap();
    let rounds = watch.wait_rounds(true, 2);
    assert_eq!(count(&rounds[1]), 0, "the new file's setting applies: {rounds:?}");
    assert_eq!(watch.interrupt(), Some(0));
}

#[test]
fn an_input_edited_during_the_first_round_is_a_round() {
    if !crate::support::installed() {
        return;
    }
    let slow = doc("\\input{chap}\\input{gate}\\newcount\\n\\loop\\advance\\n1 \\ifnum\\n<1000000 \\repeat");
    let dir = project("first", &slow);
    std::fs::write(dir.join("chap.tex"), "Fine.\n").unwrap();
    std::fs::write(dir.join("gate.tex"), "\n").unwrap();
    // One run, since a build's second run would read the edited file itself.
    let watch = Watch::start(&dir, &["--format", "json", "-v", "--set", "limits.build_runs=1"]);
    said(&watch, "gate.tex", 1);
    std::fs::write(dir.join("chap.tex"), "Broken \\undefinedcommand.\n").unwrap();
    let rounds = watch.wait_rounds(true, 2);
    let told = |round: &String| round.contains("undefinedcommand");
    assert!(!told(&rounds[0]), "round 1 is of the text it read: {rounds:?}");
    assert!(told(&rounds[1]), "{rounds:?}");
}

#[test]
fn a_file_created_later_is_a_change() {
    let dir = project("created", &doc("\\input{sub/later}"));
    let watch = Watch::start(&dir, &["--format", "json"]);
    let first = watch.wait_rounds(true, 1);
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub/later.tex"), "$$x$$\n").unwrap();
    let second = watch.wait_rounds(true, 2);
    assert_ne!(first[0], second[1]);
}
