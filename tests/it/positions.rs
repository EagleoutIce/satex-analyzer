//! `scope --at`, `explain --at` and `slice --at` take `[FILE:]LINE[:COL]`
//! the way `trace --from` does: a subfile by a trailing part of its path,
//! with or without `.tex`.

fn run(dir: &std::path::Path, args: &[&str]) -> Result<Vec<serde_json::Value>, String> {
    let out = crate::support::satex()
        .args(["--no-config", "--no-classes", "--no-packages", "--set", "limits.seconds=0"])
        .args(args)
        .arg("-f")
        .arg(dir.join("main.tex"))
        .args(["--format", "json"])
        .output()
        .unwrap();
    match out.status.success() {
        true => Ok(serde_json::from_slice(&out.stdout).unwrap_or_default()),
        false => Err(String::from_utf8_lossy(&out.stderr).into()),
    }
}

fn document(tag: &str) -> std::path::PathBuf {
    let dir = crate::support::tmp_root().join(format!("satex-positions-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("child.tex"), "\\def\\c{1}\n\\a\n").unwrap();
    std::fs::write(dir.join("main.tex"), "\\def\\a{1}\n\\input child\n\\def\\late{2}\n").unwrap();
    dir
}

fn names(rows: &[serde_json::Value]) -> Vec<&str> {
    rows.iter().filter_map(|r| r["name"].as_str()).collect()
}

#[test]
fn scope_at_a_position_in_a_subfile() {
    let dir = document("scope");
    for at in ["child.tex:2:1", "child:2:1"] {
        let rows = run(&dir, &["query", "scope", "--at", at]).unwrap();
        let seen = names(&rows);
        assert!(seen.contains(&"\\a") && seen.contains(&"\\c"), "{at}: {seen:?}");
        assert!(!seen.contains(&"\\late"), "{at}: {seen:?}");
    }
    // Before the file defines `\c`, it is the format's accent.
    let rows = run(&dir, &["query", "scope", "--at", "child.tex:1:1"]).unwrap();
    let cedilla = rows.iter().find(|r| r["name"] == "\\c").expect("the format's");
    assert_eq!(cedilla["package"], "kernel", "{cedilla}");
    // The main file still sees the child's definitions after the `\input`.
    let rows = run(&dir, &["query", "scope", "--at", "3:1"]).unwrap();
    assert!(names(&rows).contains(&"\\c"));
    assert!(run(&dir, &["query", "scope", "--at", "nowhere.tex:1:1"]).is_err());
}

/// A completion needs only a name's tag, shape and package, so a `lean` scope returns those: same names,
/// order and lean parts as the full scope. Pins the slow `scope` request, which built every row's usage and
/// documentation (5 s and 5 MB on the thesis example) for two fields.
#[test]
fn a_lean_scope_is_the_full_scope_cut_to_what_completion_shows() {
    use std::io::Write;
    let dir = document("lean");
    let ask = |lean: bool| {
        let mut child = crate::support::satex()
            .args(["--no-config", "--no-classes", "--no-packages", "--set", "limits.seconds=0"])
            .args(["query", "--request", "-"])
            .current_dir(&dir)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let body =
            serde_json::json!({ "file": "main.tex", "queries": [{ "type": "scope", "all": true, "lean": lean }] });
        child.stdin.take().unwrap().write_all(body.to_string().as_bytes()).unwrap();
        let out: serde_json::Value = serde_json::from_slice(&child.wait_with_output().unwrap().stdout).unwrap();
        out[0]["records"].as_array().cloned().unwrap_or_default()
    };
    let (lean, full) = (ask(true), ask(false));
    assert!(names(&lean).contains(&"\\a") && names(&lean).contains(&"\\relax"), "{:?}", names(&lean));
    assert_eq!(names(&lean), names(&full));
    let keys = ["name", "tag", "effective", "package", "args", "math"];
    for (l, f) in lean.iter().zip(&full) {
        let cut: serde_json::Map<_, _> =
            keys.iter().filter_map(|k| Some((k.to_string(), f.get(*k)?.clone()))).collect();
        assert_eq!(l, &serde_json::Value::Object(cut), "{f}");
    }
}

/// A request answers as the same query with `-f` does: the settings are those of its document's
/// folder, wherever it is asked from. Bug pinned: it read the settings of the working directory.
#[test]
fn a_request_is_run_under_the_settings_of_its_document() {
    use std::io::Write;
    let dir = document("request-settings");
    std::fs::write(dir.join("satex.yaml"), "load:\n  inputs: false\n").unwrap();
    let mut child = crate::support::satex()
        .args(["query", "--request", "-"])
        .current_dir(dir.parent().unwrap())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let body = serde_json::json!({ "file": dir.join("main.tex"), "queries": [{ "type": "definitions" }] });
    child.stdin.take().unwrap().write_all(body.to_string().as_bytes()).unwrap();
    let out: serde_json::Value = serde_json::from_slice(&child.wait_with_output().unwrap().stdout).unwrap();
    let defined = names(out[0]["records"].as_array().unwrap()).into_iter().map(str::to_string).collect::<Vec<_>>();
    assert!(defined.contains(&"\\a".into()) && !defined.contains(&"\\c".into()), "{defined:?}");
}

#[test]
fn explain_and_slice_take_a_file_without_its_extension() {
    let dir = document("explain");
    for at in ["child.tex:2", "child:2"] {
        let rows = run(&dir, &["query", "explain", "\\a", "--at", at]).unwrap();
        assert!(!rows.is_empty(), "{at}");
    }
    let rows = run(&dir, &["slice", "--at", "child:2:1", "--list"]);
    assert!(rows.is_ok(), "{rows:?}");
}

/// `satex lint` on a file whose line 1 is `Grüße \foo`, with `args` after it.
fn lint_after_umlaut(tag: &str, args: &[&str]) -> String {
    let dir = crate::support::tmp_root().join(format!("satex-positions-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.tex"), "Grüße \\foo\n").unwrap();
    let out = crate::support::satex()
        .args(["--no-config", "--no-classes", "--no-packages", "--set", "limits.seconds=0", "--color", "never"])
        .args(["lint", "-f"])
        .arg(dir.join("main.tex"))
        .args(args)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// The terminal view marks a finding's source under its column. pdfTeX counts bytes, so after `ü` the column
/// is one past the named character. The renderer counted characters and put the carets under `oo`, not `\foo`.
#[test]
fn the_text_view_marks_a_command_after_a_non_ascii_letter() {
    let text = lint_after_umlaut("caret", &[]);
    let lines: Vec<&str> = text.lines().collect();
    // The other excerpts mark one letter: text before `\documentclass` is an error, and set in `\nullfont` it is
    // missing (as in pdflatex's log).
    let at = lines.windows(2).position(|l| l[0].ends_with("Grüße \\foo") && l[1].contains("^^^^"));
    let at = at.unwrap_or_else(|| panic!("{text}"));
    let (shown, marks) = (lines[at], lines[at + 1]);
    let column = |l: &str, s: &str| l.find(s).map(|b| l[..b].chars().count());
    assert_eq!(column(marks, "^^^^"), column(shown, "\\foo"), "{text}");
}

/// GitHub annotations and SARIF (`columnKind: unicodeCodePoints`) count columns in characters, as editors do.
/// Bug pinned: they carried pdfTeX's byte column, two past `\foo`.
#[test]
fn github_and_sarif_count_columns_in_characters() {
    let column = "Grüße ".chars().count() + 1;
    let github = lint_after_umlaut("github", &["--format", "github"]);
    assert!(github.contains(&format!("line=1,col={column},")), "{github}");
    let sarif: serde_json::Value = serde_json::from_str(&lint_after_umlaut("sarif", &["--format", "sarif"])).unwrap();
    let results = sarif["runs"][0]["results"].as_array().unwrap();
    let foo = results.iter().find(|r| r["ruleId"] == "C015").unwrap_or_else(|| panic!("{sarif}"));
    let region = &foo["locations"][0]["physicalLocation"]["region"];
    assert_eq!(region["startColumn"], column, "{sarif}");
}

/// GitHub annotations and SARIF paths are relative to the repository, whatever folder satex ran in and however
/// `-f` spelled the document. `,` and `:` end a property of a GitHub command, and a SARIF path is a URI.
/// Bug pinned: an included file's path was absolute, or relative to its own subfolder, and a name with a
/// comma or a space went unescaped.
#[test]
fn github_and_sarif_name_files_from_the_repository() {
    let repo = crate::support::scratch_dir(crate::support::tmp_root().join("satex-report-paths"));
    let dir = repo.join("my, docs");
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.tex"), "\\foo\n\\input{part}\n").unwrap();
    std::fs::write(dir.join("part.tex"), "\\bar\n").unwrap();
    let lint = |from: &std::path::Path, file: &std::path::Path, format: &str| {
        let out = crate::support::satex()
            .args(["--no-config", "--no-classes", "--no-packages", "--set", "limits.seconds=0"])
            .args(["lint", "--format", format, "-f"])
            .arg(file)
            .current_dir(from)
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap()
    };
    let main = dir.join("main.tex");
    for (from, file) in [(&dir, std::path::Path::new("main.tex")), (&dir, &main), (&repo, &main)] {
        let github = lint(from, file, "github");
        for name in ["main", "part"] {
            assert!(github.contains(&format!("file=my%2C docs/{name}.tex,line=1")), "{from:?} {file:?}: {github}");
        }
        let sarif: serde_json::Value = serde_json::from_str(&lint(from, file, "sarif")).unwrap();
        let results = sarif["runs"][0]["results"].as_array().unwrap();
        let uri = |r: &serde_json::Value| r["locations"][0]["physicalLocation"]["artifactLocation"]["uri"].clone();
        for name in ["main", "part"] {
            assert!(results.iter().any(|r| uri(r) == format!("my%2C%20docs/{name}.tex")), "{from:?} {file:?}: {sarif}");
        }
        assert!(results.iter().all(|r| r.get("fixes").is_none_or(|f| f.is_array())), "`fixes` is a list: {sarif}");
    }
}

/// A query's name and its flags are checked before the document is read, as `--format` is.
/// Bug pinned: `satex query nosuch` and `query options` without `--for` ran the whole analysis first.
#[test]
fn a_query_s_arguments_are_checked_before_the_document_is_read() {
    let missing = crate::support::tmp_root().join("no-such-document.tex");
    for (args, says) in [
        (&["query", "nosuch"][..], "`satex query --list`"),
        (&["query", "options"][..], "--for NAME"),
        (&["query", "files", "--text", "x"][..], "`--text`"),
    ] {
        let out = crate::support::satex().args(args).arg("-f").arg(&missing).output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            !out.status.success() && stderr.contains(says) && !stderr.contains("No such file"),
            "{args:?}: {stderr}"
        );
    }
}

/// A CSV or Markdown table names where each row stands, as the text table's `@ file:line:col` does.
/// Bug pinned: both kept only the file, so a CSV named the file but not the line.
#[test]
fn csv_and_markdown_findings_carry_their_line_and_column() {
    let csv = lint_after_umlaut("csv", &["--format", "csv"]);
    // `file,line,col` close the header; a quoted cell before them may hold commas.
    assert!(csv.lines().next().is_some_and(|h| h.ends_with(",file,line,col")), "{csv}");
    let foo = csv.lines().find(|l| l.contains("undefined-control-sequence")).unwrap_or_default();
    let row: Vec<&str> = foo.rsplit(',').take(2).collect();
    assert_eq!(row.get(1), Some(&"1"), "{csv}");
    assert!(row.first().is_some_and(|c| c.parse::<u32>().is_ok_and(|c| c > 1)), "{csv}");
    let markdown = lint_after_umlaut("markdown", &["--format", "markdown"]);
    assert!(markdown.lines().next().is_some_and(|h| h.contains("| file | line | col |")), "{markdown}");
}

/// A finding as every format must place it: file below the document's folder, line, column in
/// code points, rule.
type Place = (String, u64, u64, String);

/// One project of two files with commands after non-ASCII letters, the second in a subfolder.
fn non_ascii_project() -> std::path::PathBuf {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-places-every-format"));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    let main = "\\documentclass{article}\n\\begin{document}\nGrüße \\foo{} und Ünïcode \\qux\n\\input{sub/part}\nÀ\\quux\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), main).unwrap();
    std::fs::write(dir.join("sub/part.tex"), "Ça va, Œuvre — \\baz{} ok\n\\zed\n").unwrap();
    dir
}

/// Every format and the LSP place a finding at one file, line, column and rule, in source order.
/// Column units drifted (bytes in text, JSON, CSV, Markdown, compact and the TeX log; code points in GitHub
/// and SARIF; UTF-16 in LSP), so one finding had three columns. The TeX log cut its line inside `\undefinedcmd`,
/// and compact named `sub/part.tex` as `part.tex`, which no editor opens from the document's folder.
#[test]
fn every_format_places_a_finding_alike() {
    let dir = non_ascii_project();
    let lint = |format: &str| {
        let out = crate::support::satex()
            .args(["--no-config", "--no-classes", "--no-packages", "--set", "limits.seconds=0", "--color", "never"])
            .args(["lint", "--no-group", "--format", format, "-f"])
            .arg(dir.join("main.tex"))
            .current_dir(dir.parent().unwrap())
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    // Every format names the file under the test's own folder, however it spells the path before it
    // (`C:\\…`, `/C:/…`, an 8.3 short name, `\\?\\`): what follows that folder is the file.
    let folder = format!("/{}/", dir.file_name().unwrap().to_str().unwrap());
    let rel = |p: &str| {
        let p = p.replace('\\', "/");
        let p = p.rsplit_once(folder.as_str()).map_or(p.as_str(), |(_, rest)| rest);
        p.trim_start_matches(['/', '.']).trim_start_matches('/').to_string()
    };
    let text_of = |file: &str| std::fs::read_to_string(dir.join(file)).unwrap();
    let json: Vec<serde_json::Value> = serde_json::from_str(&lint("json")).unwrap();
    let wanted: Vec<Place> = json
        .iter()
        .map(|r| {
            (
                rel(r["path"].as_str().unwrap()),
                r["line"].as_u64().unwrap(),
                r["col"].as_u64().unwrap(),
                r["code"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    let mut sorted = wanted.clone();
    let order = |p: &Place| (p.0 != "main.tex", p.1, p.2);
    sorted.sort_by_key(order);
    assert_eq!(wanted, sorted, "findings in source order");
    // the command each undefined-name finding names stands at its column, counted in characters
    let undefined: Vec<&Place> = wanted.iter().filter(|p| p.3 == "undefined-control-sequence").collect();
    for name in ["\\foo", "\\qux", "\\quux", "\\baz", "\\zed"] {
        let hit = undefined.iter().find(|p| {
            let line = text_of(&p.0).lines().nth(p.1 as usize - 1).unwrap_or_default().to_string();
            line.chars().skip(p.2 as usize - 1).collect::<String>().starts_with(name)
        });
        assert!(hit.is_some(), "{name} at its character column: {wanted:?}");
    }
    let set = |places: Vec<Place>| places.into_iter().collect::<std::collections::BTreeSet<_>>();
    let wanted_set = set(wanted.clone());
    let places =
        |p: &Vec<Place>| p.iter().map(|(f, l, c, _)| (f.clone(), *l, *c)).collect::<std::collections::BTreeSet<_>>();
    // compact: `file:line:col: severity code message`
    let compact: Vec<Place> = lint("compact")
        .lines()
        .filter_map(|l| {
            let (place, rest) = l.split_once(": ")?;
            let mut it = place.rsplitn(3, ':');
            let (c, line, f) = (it.next()?, it.next()?, it.next()?);
            Some((f.to_string(), line.parse().ok()?, c.parse().ok()?, rest.split_whitespace().nth(1)?.to_string()))
        })
        .collect();
    assert_eq!(compact, wanted, "compact");
    // CSV and Markdown: the `file`, `line`, `col` and `code` columns
    let table = |rows: Vec<Vec<String>>| -> Vec<Place> {
        let head = &rows[0];
        let at = |k: &str| head.iter().position(|h| h == k).unwrap_or_else(|| panic!("{k} in {head:?}"));
        let (f, l, c, k) = (at("file"), at("line"), at("col"), at("code"));
        rows[1..].iter().map(|r| (r[f].clone(), r[l].parse().unwrap(), r[c].parse().unwrap(), r[k].clone())).collect()
    };
    let csv_rows = lint("csv")
        .lines()
        .map(|l| {
            let (mut cells, mut cell, mut quoted) = (Vec::new(), String::new(), false);
            for ch in l.chars() {
                match ch {
                    '"' => quoted = !quoted,
                    ',' if !quoted => cells.push(std::mem::take(&mut cell)),
                    _ => cell.push(ch),
                }
            }
            cells.push(cell);
            cells
        })
        .collect();
    assert_eq!(set(table(csv_rows)), wanted_set, "csv");
    let md_rows = lint("markdown")
        .lines()
        .filter(|l| !l.starts_with("| ---") && !l.starts_with("|---") && l.starts_with('|'))
        .map(|l| {
            l.replace("\\|", "\u{1}").trim_matches('|').split('|').map(|c| c.trim().replace('\u{1}', "|")).collect()
        })
        .collect();
    assert_eq!(set(table(md_rows)), wanted_set, "markdown");
    // GitHub: `file=…,line=…,col=…,title=⟨number⟩ ⟨code⟩`, the file from the repository (or folder)
    let github: std::collections::BTreeSet<_> = lint("github")
        .lines()
        .filter_map(|l| {
            let field = |k: &str| l.split([' ', ',', ':']).find_map(|p| p.strip_prefix(k)).map(str::to_string);
            Some((field("line=")?.parse::<u64>().ok()?, field("col=")?.parse::<u64>().ok()?))
        })
        .collect();
    assert_eq!(github, wanted.iter().map(|p| (p.1, p.2)).collect(), "github");
    // SARIF
    let sarif: serde_json::Value = serde_json::from_str(&lint("sarif")).unwrap();
    let sarif: std::collections::BTreeSet<_> = sarif["runs"][0]["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            let region = &r["locations"][0]["physicalLocation"]["region"];
            (region["startLine"].as_u64().unwrap(), region["startColumn"].as_u64().unwrap())
        })
        .collect();
    assert_eq!(sarif, wanted.iter().map(|p| (p.1, p.2)).collect(), "sarif");
    // LSP: 0-based line, UTF-16 column, converted back to characters from the file
    let lsp: Vec<serde_json::Value> = serde_json::from_str(&lint("lsp")).unwrap();
    let mut from_lsp = Vec::new();
    for file in &lsp {
        let path = rel(file["uri"].as_str().unwrap());
        let text = text_of(&path);
        for d in file["diagnostics"].as_array().unwrap() {
            let (line, units) =
                (d["range"]["start"]["line"].as_u64().unwrap(), d["range"]["start"]["character"].as_u64().unwrap());
            let mut seen = 0;
            let chars = text.lines().nth(line as usize).unwrap_or_default().chars().take_while(|c| {
                seen += c.len_utf16() as u64;
                seen <= units
            });
            from_lsp.push((
                path.clone(),
                line + 1,
                chars.count() as u64 + 1,
                d["data"]["rule"].as_str().unwrap().to_string(),
            ));
        }
    }
    assert_eq!(set(from_lsp), wanted_set, "lsp");
    // the TeX log: an error's `l.⟨line⟩ ⟨read part⟩` ends where the finding stands
    let texlog = lint("texlog");
    let mut logged = Vec::new();
    for frame in texlog.split("\n)\n") {
        let Some(file) = frame.lines().next().and_then(|l| l.strip_prefix('(')) else { continue };
        let Some(l) = frame.lines().find(|l| l.starts_with("l.")) else { continue };
        let (number, read) = l[2..].split_once(' ').unwrap();
        logged.push((rel(file), number.parse::<u64>().unwrap(), read.chars().count() as u64 + 1));
    }
    let errors = json
        .iter()
        .filter(|r| r["severity"] == "error")
        .map(|r| (rel(r["path"].as_str().unwrap()), r["line"].as_u64().unwrap(), r["col"].as_u64().unwrap()));
    assert_eq!(logged.into_iter().collect::<std::collections::BTreeSet<_>>(), errors.collect(), "texlog\n{texlog}");
    // the terminal view: `file:line:col` beside each finding
    let text = lint("text");
    let shown: std::collections::BTreeSet<(String, u64, u64)> = text
        .split_whitespace()
        .filter_map(|w| {
            let mut it = w.rsplitn(3, ':');
            let (c, l, f) = (it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next()?);
            f.ends_with(".tex").then(|| (f.to_string(), l, c))
        })
        .collect();
    assert_eq!(shown, places(&wanted), "text\n{text}");
}

/// TeX looks for an `\input` name in its run folder and the installation, never in the asking file's folder:
/// `\input{zqpart}` in `sub/a.tex` is missing even with `sub/zqpart.tex` there. The miss is the same error
/// a miss in the main file gives, at `sub/a.tex`, whatever folder satex runs from.
#[test]
fn a_missing_input_in_a_subfolder_file_is_an_error() {
    for beside in [false, true] {
        let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-nested-input-{beside}")));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(
            dir.join("main.tex"),
            "\\documentclass{article}\n\\begin{document}\n\\input{sub/a}\n\\end{document}\n",
        )
        .unwrap();
        std::fs::write(dir.join("sub/a.tex"), "Chapter A.\n\\input{zqpart}\n").unwrap();
        if beside {
            std::fs::write(dir.join("sub/zqpart.tex"), "Part.\n").unwrap();
        }
        for (from, file) in
            [(dir.clone(), "main.tex".into()), (dir.parent().unwrap().to_path_buf(), dir.join("main.tex"))]
        {
            let out = crate::support::satex()
                .args(["--no-config", "--no-classes", "--no-packages", "--set", "limits.seconds=0"])
                .args(["lint", "--format", "json", "-f"])
                .arg(&file)
                .current_dir(&from)
                .output()
                .unwrap();
            let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap_or_default();
            let missing: Vec<_> = rows.iter().filter(|r| r["code"] == "unresolved-file").collect();
            assert!(
                missing.len() == 1
                    && missing[0]["file"] == "sub/a.tex"
                    && missing[0]["line"] == 2
                    && missing[0]["severity"] == "error",
                "beside {beside}, from {from:?}: {rows:?}"
            );
        }
    }
}

/// An error a package raises while the project's own class or package loads it stands at that load in the
/// project's file, also on its last line, where the `[date]` look after `\RequirePackage{xcolor}` ends the input level.
/// Bug pinned: the error then stood in latex.ltx, library code, and was dropped.
#[test]
fn an_error_of_a_package_the_project_loads_stands_at_the_load() {
    for (last, kind) in [(true, "cls"), (false, "cls"), (true, "sty"), (false, "sty")] {
        let dir =
            crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-local-load-{last}-{kind}")));
        let (head, main) = match kind {
            "cls" => ("\\NeedsTeXFormat{LaTeX2e}\n\\ProvidesClass{x}\n\\LoadClass{article}\n", "\\documentclass{x}\n"),
            _ => ("\\NeedsTeXFormat{LaTeX2e}\n\\ProvidesPackage{x}\n", "\\documentclass{article}\n\\usepackage{x}\n"),
        };
        let tail = if last { "" } else { "\\relax\n" };
        std::fs::write(dir.join(format!("x.{kind}")), format!("{head}\\RequirePackage[bogus]{{xcolor}}\n{tail}"))
            .unwrap();
        std::fs::write(dir.join("y.tex"), format!("{main}\\begin{{document}}\nx\n\\end{{document}}\n")).unwrap();
        let out = crate::support::satex()
            .args(["--no-config", "--set", "limits.seconds=0"])
            .args(["lint", "--format", "json", "-f"])
            .arg(dir.join("y.tex"))
            .output()
            .unwrap();
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap_or_default();
        let line = head.lines().count() + 1;
        let said = rows.iter().any(|r| {
            r["file"] == format!("x.{kind}")
                && r["line"] == line
                && r["message"].as_str().is_some_and(|m| m.contains("bogus"))
        });
        assert!(said, "last line {last}, .{kind}: {rows:?}");
    }
}

/// A file is read through a root only when that root's run reads it. A root that merely spells the file's
/// name (in a comment, or `sub/intro` beside an `intro.tex`) took its place, and the file's own errors
/// vanished behind 'read through its root'.
#[test]
fn a_root_that_does_not_read_a_file_does_not_stand_for_it() {
    type Case<'a> = (&'a str, &'a str, &'a [(&'a str, &'a str)]);
    let cases: [Case; 3] = [
        (
            "commented",
            "ch.tex",
            &[(
                "main.tex",
                "\\documentclass{article}\n\\begin{document}\n\\section{A}\\label{ch}\n% \\input{ch}\nsee \\ref{ch}\n\\end{document}\n",
            )],
        ),
        (
            "other-folder",
            "intro.tex",
            &[
                ("main.tex", "\\documentclass{article}\n\\begin{document}\n\\input{sub/intro}\n\\end{document}\n"),
                ("sub/intro.tex", "sub ok\n"),
            ],
        ),
        (
            "read",
            "ch.tex",
            &[("main.tex", "\\documentclass{article}\n\\begin{document}\n\\input{ch}\n\\end{document}\n")],
        ),
    ];
    for (tag, file, others) in cases {
        let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-root-reads-{tag}")));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join(file), "\\section{Orphan} \\zqundefined\n").unwrap();
        for (name, text) in others {
            std::fs::write(dir.join(name), text).unwrap();
        }
        let out = crate::support::satex()
            .args(["--no-config", "--set", "limits.seconds=0"])
            .args(["lint", "--format", "json", "-f"])
            .arg(dir.join(file))
            .output()
            .unwrap();
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap_or_default();
        let own = rows.iter().any(|r| r["file"] == file && r["code"] == "undefined-control-sequence");
        assert!(own, "{tag}: {rows:?}\n{}", String::from_utf8_lossy(&out.stderr));
    }
}

/// TeX raises 'Extra alignment tab' on reading the `&` with no template left, and its log line stops right after it
/// (`l.11 a & b &`). The error stood one token early, on the space or letter before the `&`, in every alignment kind.
#[test]
fn an_extra_tab_stands_at_its_own_ampersand() {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-extra-tab"));
    let rows = ["a&b&c\\\\", "aa & bb & c \\\\", "Ü & é & c\\\\"];
    let body = format!(
        "\\documentclass{{article}}\n\\begin{{document}}\n\\begin{{tabular}}{{ll}}\n{}\n\\end{{tabular}}\n\\halign{{#\\cr x&y\\cr}}\n\\end{{document}}\n",
        rows.join("\n")
    );
    std::fs::write(dir.join("t.tex"), &body).unwrap();
    let out = crate::support::satex()
        .args(["--no-config", "--set", "limits.seconds=0", "lint", "--format", "json", "-f"])
        .arg(dir.join("t.tex"))
        .output()
        .unwrap();
    let found: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap_or_default();
    let extra: Vec<(u64, u64)> = found
        .iter()
        .filter(|r| r["message"].as_str().is_some_and(|m| m.contains("Extra alignment tab")))
        .map(|r| (r["line"].as_u64().unwrap(), r["col"].as_u64().unwrap()))
        .collect();
    // the second `&` of each line, in characters
    let want: Vec<(u64, u64)> = body
        .lines()
        .enumerate()
        .filter(|(_, l)| l.matches('&').count() == 2 || l.starts_with("\\halign"))
        .map(|(i, l)| {
            let at = if l.starts_with("\\halign") { l.find('&') } else { l.rfind('&') }.unwrap();
            (i as u64 + 1, l[..at].chars().count() as u64 + 1)
        })
        .collect();
    assert_eq!(extra, want, "{found:?}");
}

/// A file ending inside a macro's argument ends the call, and TeX drops what the argument read:
/// `\verb|50%|` in a footnote comments out its `}`, the argument swallows `\end{document}`, and pdflatex stops
/// without running it. Satex read the swallowed text again, ran `\end{document}`, wrote an `.aux` and reported
/// errors in it, a file the author never wrote. The same holds for an `\input` chapter.
#[test]
fn a_file_ending_inside_an_argument_runs_none_of_it() {
    let note = "Note\\footnote{Use \\verb|50%| here.} and more text.\n";
    for (tag, files) in [
        (
            "main",
            vec![("t.tex", format!("\\documentclass{{article}}\n\\begin{{document}}\n{note}\\end{{document}}\n"))],
        ),
        (
            "chapter",
            vec![
                (
                    "t.tex",
                    "\\documentclass{article}\n\\begin{document}\n\\input{ch}\nafter\n\\end{document}\n".to_string(),
                ),
                ("ch.tex", format!("{note}\\section{{X}}\n")),
            ],
        ),
    ] {
        let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-file-ends-arg-{tag}")));
        for (name, text) in &files {
            std::fs::write(dir.join(name), text).unwrap();
        }
        let out = crate::support::satex()
            .args(["--no-config", "--set", "limits.seconds=0", "lint", "--format", "json", "-f"])
            .arg(dir.join("t.tex"))
            .output()
            .unwrap();
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap_or_default();
        let file = |r: &serde_json::Value| r["file"].as_str().unwrap_or_default().to_string();
        assert!(rows.iter().all(|r| file(r).ends_with(".tex")), "{tag}: a finding in a file satex wrote: {rows:?}");
        let said =
            rows.iter().any(|r| r["message"].as_str().is_some_and(|m| m.contains("File ended while scanning use of")));
        assert!(said, "{tag}: {rows:?}");
    }
}

/// `satex lint` on `main.tex` in a fresh directory holding `files`, in `format`: the output text.
fn lint_in(tag: &str, files: &[(&str, &str)], format: &str) -> String {
    let dir = crate::support::tmp_root().join(format!("satex-place-{tag}-{format}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, text) in files {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let out = crate::support::satex()
        .args(["--no-config", "lint", "--format", format, "-f"])
        .arg(dir.join("main.tex"))
        .current_dir(&dir)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    String::from_utf8_lossy(&out.stdout).into_owned()
}

const BIB_DOC: &str = "\\documentclass{article}\n\\begin{document}\n\\cite{good,bad}\n\\bibliographystyle{plain}\n\\bibliography{r}\n\\end{document}\n";
const BIB: &str = "@article{good,\n  author = {A},\n  title = {T},\n  journal = {J},\n  year = {2020}\n}\n\
                   @article{bad,\n  author = {B}\n  title = {X},\n  journal = {J},\n  year = {2021}\n}\n";

/// Intuition: a finding about a database stands in the database, where the tool gives up, in every
/// output format, and the citation that needs it is the related place. Pins the finding at the
/// `\cite` line with the database's line only in the message (and two different numbers there).
#[test]
fn a_database_finding_stands_in_the_bib_file_in_every_format() {
    if !crate::support::installed() {
        return;
    }
    let files = [("main.tex", BIB_DOC), ("r.bib", BIB)];
    // the title line: BibTeX expects the comma there, after the author's value
    let gives_up = 9;
    let json: Vec<serde_json::Value> = serde_json::from_str(&lint_in("bib", &files, "json")).unwrap();
    let found = json.iter().find(|r| r["code"] == "malformed-bibliography-entry").expect("a finding");
    assert_eq!((found["file"].as_str(), found["line"].as_u64()), (Some("r.bib"), Some(gives_up)), "{found}");
    assert!(found["path"].as_str().unwrap().ends_with("r.bib"), "{found}");
    let message = found["message"].as_str().unwrap();
    assert!(!message.chars().any(|c| c.is_ascii_digit()), "no line number in the words: {message}");
    let cite = &found["related"][0];
    assert_eq!((cite["file"].as_str(), cite["line"].as_u64()), (Some("main.tex"), Some(3)), "{found}");
    assert!(found["edits"][0]["path"].as_str().unwrap().ends_with("r.bib"), "{found}");

    let sarif: serde_json::Value = serde_json::from_str(&lint_in("bib", &files, "sarif")).unwrap();
    let results = sarif["runs"][0]["results"].as_array().unwrap();
    let result = results.iter().find(|r| r["ruleId"] == "C066").expect("a SARIF result");
    let at = &result["locations"][0]["physicalLocation"];
    assert!(at["artifactLocation"]["uri"].as_str().unwrap().ends_with("r.bib"), "{result}");
    assert_eq!(at["region"]["startLine"], gives_up);
    assert!(
        result["relatedLocations"][0]["physicalLocation"]["artifactLocation"]["uri"]
            .as_str()
            .unwrap()
            .ends_with("main.tex")
    );

    let lsp: Vec<serde_json::Value> = serde_json::from_str(&lint_in("bib", &files, "lsp")).unwrap();
    let file =
        lsp.iter().find(|f| f["uri"].as_str().is_some_and(|u| u.ends_with("r.bib"))).expect("diagnostics of r.bib");
    let diagnostic = &file["diagnostics"][0];
    assert_eq!(diagnostic["range"]["start"]["line"], gives_up - 1, "{diagnostic}");
    assert!(diagnostic["relatedInformation"][0]["location"]["uri"].as_str().unwrap().ends_with("main.tex"));

    let text = lint_in("bib", &files, "text");
    assert!(text.contains(&format!("r.bib:{gives_up}")), "{text}");
}

/// Intuition: an error raised by tokens stored earlier and run later stands where TeX stops, and the
/// place the tokens were written is related, for every package error that quotes user text, with no
/// package named. Pins the key's origin missing when `\PackageError` quotes a stored `\keys`.
#[test]
fn an_error_quoting_stored_text_names_where_it_was_written() {
    if !crate::support::installed() {
        return;
    }
    let main = "\\documentclass{article}\n\\begin{document}\n\\def\\keys{xlable}\n\\def\\run{\\PackageError{pkg}{\\keys}{}}\n\\run\n\\end{document}\n";
    let json: Vec<serde_json::Value> = serde_json::from_str(&lint_in("stored", &[("main.tex", main)], "json")).unwrap();
    let found = json.iter().find(|r| r["message"].as_str().is_some_and(|m| m.contains("xlable"))).expect("the error");
    assert_eq!(found["line"], 5, "TeX stops at the call: {found}");
    let lines: Vec<u64> = found["related"].as_array().unwrap().iter().map(|r| r["line"].as_u64().unwrap()).collect();
    assert!(lines.contains(&3) && !lines.contains(&5), "{found}");
}

/// Intuition: TeX may stop far below the line to mend: where a list's text left vertical mode, where a key's text was
/// given, where a stored text stands that runs at the end. Such a line is related to the error.
/// Bug pinned: the errors named only the place TeX stops at.
#[test]
fn an_error_names_the_line_that_led_to_it() {
    if !crate::support::installed() {
        return;
    }
    let rows = [
        (
            "item",
            "",
            "\\begin{itemize}\n  Text before\n  the first.\n  \\item a\n\\end{itemize}\n",
            "missing \\item",
            6,
            4,
        ),
        (
            "key",
            "\\usepackage{tikz}\n\\tikzset{\n  step/.style={draw},\n}\n",
            "\\begin{tikzpicture}\n\\node[step] {a};\n\\end{tikzpicture}\n",
            "requires a value",
            8,
            4,
        ),
        (
            "later",
            "\\usepackage{pgfplots}\n",
            "\\begin{tikzpicture}\n\\begin{axis}\n\\addplot {x}\n\\addlegendentry{a}\n\\addplot {2};\n\\end{axis}\n\\end{tikzpicture}\n",
            "Giving up on this path",
            9,
            6,
        ),
    ];
    for (name, preamble, body, says, line, cause) in rows {
        // a small TeX Live lacks it
        if preamble.contains("pgfplots") && !crate::support::installed_file_has("pgfplots.sty", "") {
            continue;
        }
        let main = format!("\\documentclass{{article}}\n{preamble}\\begin{{document}}\n{body}\\end{{document}}\n");
        let json: Vec<serde_json::Value> =
            serde_json::from_str(&lint_in(&format!("led-{name}"), &[("main.tex", &main)], "json")).unwrap();
        let found = json.iter().find(|r| r["message"].as_str().is_some_and(|m| m.contains(says)));
        let found = found.unwrap_or_else(|| panic!("{name}: {json:?}"));
        assert_eq!(found["line"], line, "{name}: TeX stops there: {found}");
        let related = found["related"].as_array().unwrap();
        assert!(related.iter().any(|r| r["line"] == cause), "{name}: {found}");
    }
}

/// Every command places a token at the column the editor shows, also where its text output is not the
/// generic table. `explain`'s header, `tokens` and `query typeset` printed the engine's byte column after
/// non-ASCII letters (pdfTeX reads bytes), while their JSON and `query definitions` gave code points: one
/// macro had two columns.
#[test]
fn every_command_counts_columns_alike() {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-columns-every-command"));
    let line = "Grüße „ä“ \\def\\foo{bar}\\foo\\par";
    std::fs::write(dir.join("main.tex"), format!("{line}\n\nÜber \\foo\n\\bye\n")).unwrap();
    let run = |args: &[&str]| {
        let out = crate::support::satex()
            .args(["--no-config", "--profile", "plain", "--color", "never", "-f"])
            .arg(dir.join("main.tex"))
            .args(args)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let col = |needle: &str| line.find(needle).map(|at| line[..at].chars().count() + 1).unwrap();
    let (defined, used) = (col("\\foo"), col("\\foo") + "\\foo{bar}".len());
    let json = |args: &[&str]| serde_json::from_str::<Vec<serde_json::Value>>(&run(args)).unwrap();
    let (explained, place) = (run(&["explain", "\\foo"]), &json(&["explain", "\\foo", "--format", "json"])[0]);
    assert!(place["col"].as_u64().is_some_and(|c| c as usize <= defined), "{place}");
    assert!(explained.contains(&format!("main.tex:{}:{}\n", place["line"], place["col"])), "{explained}");
    let tokens = run(&["tokens"]);
    let places: Vec<&str> =
        tokens.lines().filter(|l| l.contains("\\foo")).filter_map(|l| l.rsplit("@ ").next()).collect();
    assert_eq!(
        places.iter().map(|p| p.trim()).collect::<Vec<_>>()[..2],
        [format!("1:{defined}"), format!("1:{used}")],
        "{tokens}"
    );
    // a paragraph's row is where it ends: the same place in text and JSON
    let typeset = run(&["query", "typeset"]);
    for r in json(&["query", "typeset", "--format", "json"]).iter().filter(|r| r["kind"] == "paragraph") {
        assert!(typeset.lines().any(|l| l.starts_with(&format!("{}:{}  ", r["line"], r["col"]))), "{r} in {typeset}");
    }
}

/// Intuition: a call is shown as one writes it. Bug pinned: `\\x[c]{2}`, the second argument's place read as the
/// text `2`.
#[test]
fn an_optional_arguments_call_shows_no_bare_argument_number() {
    let dir = crate::support::tmp_root().join(format!("satex-options-shape-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.tex"), "\\newcommand\\x[2][c]{#1#2}\n\\x{a}\n").unwrap();
    let out = crate::support::satex()
        .args(["--no-config", "query", "options", "--for", "x", "--format", "json", "-f", "main.tex"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(said.contains("optional argument") && !said.contains("{2}"), "{said}");
    let _ = std::fs::remove_dir_all(&dir);
}
