use crate::support::{installed, own_cache, scratch_dir, tmp_root};

/// The class of the document is run once by itself: its steps are not the packages'.
const CLASS_ALONE: usize = 1;

fn lint(dir: &std::path::Path, cache: &std::path::Path, body: &str, threads: usize) -> (Vec<String>, String) {
    let source = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\\end{{document}}\n");
    std::fs::write(dir.join("main.tex"), source).unwrap();
    let out = crate::support::satex()
        .args(["lint", "-f", "main.tex", "--format", "json", "-v", "--filter", "code=undefined-control-sequence"])
        .args(["--set", &format!("limits.threads={threads}"), "--set", "cache.document=false"])
        .args(["--set", "limits.probe_seconds=0"])
        .env("SATEX_CACHE", cache)
        .current_dir(dir)
        .output()
        .unwrap();
    let found: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("a list of findings");
    let said = |r: &serde_json::Value| format!("{} {} {}", r["message"], r["fix"], r["help"]);
    let mut said: Vec<String> = found.iter().map(said).collect();
    said.sort();
    (said, String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn missing_commands_are_asked_of_each_package_once() {
    if !installed() {
        return;
    }
    let lines = [
        "\\includegraphics[width=1cm]{a}\n",
        "\\toprule\n",
        "\\textcolor{red}{x}\n",
        "\\rotatebox[origin=c]{90}{x}\n",
        "\\url{a}\n",
        "\\multirow{2}{*}{a}\n",
    ];
    let dir = scratch_dir(tmp_root().join("trials"));
    let cache = own_cache(dir.join("cache"));
    let (together, notes) = lint(&dir, &cache, &lines.concat(), 3);
    assert_eq!(together.len(), lines.len(), "{together:?}");
    let runs = notes.lines().filter(|l| l.ends_with("reading <input>")).count();
    let made = notes.lines().find(|l| l.contains("trials of packages made ahead")).expect("a note").to_string();
    let numbers: Vec<usize> = made.split_whitespace().filter_map(|w| w.parse().ok()).collect();
    let [trials, loads] = numbers[..] else { panic!("{made}") };
    assert_eq!(runs, loads + CLASS_ALONE, "no trial is left to the rule: {made}");
    assert!(trials > loads, "calls with an option share their package's load: {made}");
    for (order, threads) in [([5, 4, 3, 2, 1, 0], 1), ([2, 0, 4, 1, 5, 3], 1), ([3, 5, 0, 2, 4, 1], 4)] {
        let body: String = order.iter().map(|&i| lines[i]).collect();
        assert_eq!(lint(&dir, &cache, &body, threads).0, together, "in the order {order:?} on {threads} threads");
    }
    let mut alone: Vec<String> = lines.iter().flat_map(|line| lint(&dir, &cache, line, 1).0).collect();
    alone.sort();
    assert_eq!(alone, together);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_bare_use_shares_the_load_of_its_package() {
    if !crate::support::installed_file_has("yquantlanguage-qasm.sty", "{zz}") {
        return;
    }
    let dir = scratch_dir(tmp_root().join("trials-bare"));
    let cache = own_cache(dir.join("cache"));
    let (said, notes) = lint(&dir, &cache, "Text \\zz\n", 1);
    assert_eq!(said.len(), 1, "{said:?}");
    let runs = notes.lines().filter(|l| l.ends_with("reading <input>")).count();
    assert!(notes.contains("2 trials of packages made ahead in 1 loads"), "{notes}");
    assert_eq!(runs, 1 + CLASS_ALONE, "no trial is left to the rule");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_misspelt_command_reads_no_index_of_the_installation() {
    if !installed() {
        return;
    }
    let dir = scratch_dir(tmp_root().join("trials-misspelt"));
    let cache = own_cache(dir.join("cache"));
    let body = "\\newcommand\\greetqvx{Hello}\\greetqvx \\gretqvx\n";
    let (said, _) = lint(&dir, &cache, body, 1);
    assert!(said.len() == 1 && said[0].contains("did you mean `\\\\greetqvx`"), "{said:?}");
    let index = || {
        let names = std::fs::read_dir(&cache).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned());
        names.filter(|n| n.starts_with("exports-")).count()
    };
    assert_eq!(index(), 0, "no installed file holds the name");
    lint(&dir, &cache, "\\toprule\n", 1);
    assert_eq!(index(), 1, "an index is kept here");
    let _ = std::fs::remove_dir_all(&dir);
}
