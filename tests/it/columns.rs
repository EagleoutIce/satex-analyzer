//! Columns count what the engine reads, so what stands before a place on its line never moves it.
use satex::analysis::machine::Machine;
use satex::linter::fix::Sources;
use satex::project::config::{Config, Load};
use satex::queries::rename;
use satex::text::Pos;

const PLAIN: &str = "\\def\\zz{abcd}";
const WIDE: &str = "\\def\\zz{ä—„}";

fn config(engine: &str) -> Config {
    let load = Load { classes: true, packages: true, ..Default::default() };
    let mut cfg = Config { load, ..crate::support::config() };
    cfg.set("engine", engine).unwrap();
    cfg
}

/// The trigger lines of the prose rules and every firing case of the rule files, batched into a few documents, as a
/// run costs seconds whatever it reads. A case that brings its own preamble is a document of its own.
fn documents() -> Vec<(String, String)> {
    let article = |body: &str| format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
    let (mut bodies, mut own) = (Vec::new(), Vec::new());
    for line in include_str!("lint_triggers.txt").lines().filter(|l| !l.starts_with('#')) {
        let mut cells = line.split('\t').skip(1);
        if let Some(text) = cells.next() {
            bodies.push(text.replace('@', cells.next().unwrap_or_default()));
        }
    }
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/it/rules");
    let mut files: Vec<_> = std::fs::read_dir(folder).unwrap().flatten().map(|e| e.path()).collect();
    files.sort();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        for case in text.split("\n### ").flat_map(|c| c.split_once('\n')).filter(|(head, _)| head.contains("fire ")) {
            let body = case.1.replace("⟦!⟧", "");
            match (body.contains("\n--- "), body.contains("\\documentclass"), body.contains("\\begin{document}")) {
                (false, false, false) => bodies.push(body.trim_end().to_string()),
                (false, true, _) => own.push((format!("{}: {}", file.display(), case.0), body)),
                (false, false, true) => {
                    let whole = format!("\\documentclass{{article}}\n{body}");
                    own.push((format!("{}: {}", file.display(), case.0), whole));
                }
                _ => {}
            }
        }
    }
    let size = bodies.len().div_ceil(PARTS_OF_BODIES);
    let batch = |(i, chunk): (usize, &[String])| (format!("batch {i}"), article(&chunk.join("\n\n")));
    bodies.chunks(size).enumerate().map(batch).chain(own).collect()
}

const PARTS_OF_BODIES: usize = 8;

/// `zz` before each line of text in the body.
fn inserted(text: &str, zz: &str) -> String {
    let mut body = false;
    let lines = text.split_inclusive('\n').map(|line| {
        body &= !line.contains("\\end{document}");
        let at = body && line.starts_with(|c: char| c.is_alphabetic() || c == '\\');
        body |= line.contains("\\begin{document}");
        if at { format!("{zz}{line}") } else { line.to_string() }
    });
    lines.collect()
}

fn offset(text: &str, line: u64, col: u64, bytes: bool) -> Option<usize> {
    let start: usize = text.split_inclusive('\n').take(line as usize - 1).map(str::len).sum();
    let row = text.get(start..)?.split('\n').next()?;
    let skip = (col as usize).checked_sub(1)?;
    let at = match bytes {
        true => (skip <= row.len() && row.is_char_boundary(skip)).then_some(skip),
        false => row.char_indices().map(|(i, _)| i).chain([row.len()]).nth(skip),
    };
    Some(start + at?)
}

/// What the findings stand at and what their fixes make of the text, with the inserted text taken out again.
fn judged(source: &str, zz: &str, engine: &str) -> (Vec<String>, Vec<String>) {
    let text = inserted(source, zz);
    let dir = crate::support::tmp_root().join("columns");
    let path = dir.join("doc.tex");
    let analysis = Machine::analyze(&text, Some(&path), &config(engine));
    let bytes = engine == "pdftex";
    let (mut found, mut fixed) = (Vec::new(), Vec::new());
    for r in satex::linter::lint(&analysis).iter().filter(|r| r["path"].as_str() == path.to_str()) {
        let at = |v: &serde_json::Value| offset(&text, v["line"].as_u64().unwrap_or(0), v["col"].as_u64()?, bytes);
        let code = r["code"].as_str().unwrap_or_default();
        let rest = match offset(&text, r["line"].as_u64().unwrap_or(0), r["col"].as_u64().unwrap_or(0), bytes) {
            Some(at) => text[at..].split('\n').next().unwrap_or_default().replace(zz, ""),
            None => "no such column".into(),
        };
        found.push(format!("{code} {} {rest}", r["line"]));
        let Some(edits) = r.get("edits").and_then(|e| e.as_array()) else { continue };
        let mut edits: Vec<_> = edits
            .iter()
            .filter(|e| e["path"].as_str() == path.to_str())
            .map(|e| (at(&e["start"]), at(&e["end"]), e["replacement"].as_str().unwrap_or_default()))
            .collect();
        edits.sort();
        let mut new = text.clone();
        for (from, to, by) in edits.into_iter().rev() {
            match (from, to) {
                (Some(from), Some(to)) if from <= to => new.replace_range(from..to, by),
                _ => new = "no such range".into(),
            }
        }
        fixed.push(format!("{code} {}", new.replace(zz, "")));
    }
    found.sort();
    fixed.sort();
    (found, fixed)
}

fn what_stands_before_moves_nothing(k: usize) {
    if !crate::support::installed() {
        return;
    }
    let rows: Vec<_> = crate::part(crate::support::some(documents(), "document"), k).collect();
    crate::support::table(
        &rows,
        |(name, _)| name,
        |(_, source)| {
            ["pdftex", "luatex"].iter().find_map(|engine| {
                let (plain, wide) = (judged(source, PLAIN, engine), judged(source, WIDE, engine));
                let differ =
                    |a: &[String], b: &[String]| a.iter().filter(|x| !b.contains(x)).take(3).cloned().collect();
                let shown = |a: &(Vec<String>, Vec<String>), b: &(Vec<String>, Vec<String>)| -> [Vec<String>; 2] {
                    [differ(&a.0, &b.0), differ(&a.1, &b.1)]
                };
                (plain != wide).then(|| {
                    format!("{engine}: {:#?}\nwith umlauts before: {:#?}", shown(&plain, &wide), shown(&wide, &plain))
                })
            })
        },
    );
}
parts!(findings_and_fixes_cover_the_same_text => what_stands_before_moves_nothing);

/// The sites a rename of the name at the `nth` place of `key` changes.
fn renamed(source: &str, key: &str, nth: usize, command: bool) -> Result<String, String> {
    let test = std::thread::current().name().unwrap_or_default().replace("::", "-");
    let path = crate::support::tmp_root().join(format!("columns-rename-{test}")).join("doc.tex");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, source).unwrap();
    let analysis = Machine::analyze(source, Some(&path), &config("pdftex"));
    satex::engine::source::with(satex::engine::source::encoding(), || {
        let at = source.match_indices(key).nth(nth).unwrap().0;
        let line = source[..at].matches('\n').count() as u32 + 1;
        let start = source[..at].rfind('\n').map_or(0, |i| i + 1);
        let pos = Pos::new(line, (at - start) as u32 + 1);
        let sources = Sources::default();
        let file = path.to_string_lossy();
        let run = || {
            let source = satex::project::overlay::read_to_string(&path).ok()?;
            Some(Machine::analyze(&source, Some(&path), &config("pdftex")))
        };
        let mut edits = rename::rename(&analysis, &sources, (&file, pos), (key, command), "zzz", run)?.edits;
        edits.sort_by_key(|e| (e.start.line, e.start.col));
        let text = satex::text::Text::new(source.to_string());
        let mut out = source.to_string();
        for e in edits.iter().rev() {
            out.replace_range(text.offset(e.start).unwrap()..text.offset(e.end).unwrap(), &e.replacement);
        }
        Ok(out)
    })
}

#[test]
fn a_rename_changes_the_name_and_nothing_else() {
    if !crate::support::installed() {
        return;
    }
    let article = |preamble: &str, body: &str| {
        format!("\\documentclass{{article}}\n{preamble}\n\\begin{{document}}\n{body}\n\\end{{document}}\n")
    };
    let command = "\\newcommand\\foo{x}";
    for source in [
        article(command, "Die Größe \\foo"),
        article(&format!("\\DeclareUnicodeCharacter{{1F600}}{{:-)}}\n{command}"), "😀 \\foo"),
    ] {
        assert_eq!(renamed(&source, "foo", 0, true).as_deref(), Ok(&*source.replace("foo", "zzz")), "{source}");
    }
    let label = article("", "\\section{Ä}\\label{fig:größe}\nÜber — \\ref{fig:größe}.");
    assert_eq!(renamed(&label, "fig:größe", 0, false).as_deref(), Ok(&*label.replace("fig:größe", "zzz")));
}

/// The findings of `lint` on the file `name` holding `bytes`: code, line and column.
fn places(name: &str, bytes: &[u8]) -> Vec<(String, u64, u64)> {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("columns-{name}")));
    std::fs::write(dir.join("main.tex"), bytes).unwrap();
    let out = crate::support::satex()
        .args(["--no-config", "lint", "--format", "json", "--fail-on", "never", "-f", "main.tex"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap_or_default();
    let of = |r: &serde_json::Value| Some((r["code"].as_str()?.into(), r["line"].as_u64()?, r["col"].as_u64()?));
    let mut found: Vec<_> = rows.iter().filter_map(of).collect();
    found.sort();
    found
}

#[test]
fn an_8_bit_file_is_placed_as_its_utf8_twin() {
    if !crate::support::installed() {
        return;
    }
    let text = |encoding: &str| {
        format!(
            "\\documentclass{{article}}\n\\usepackage[{encoding}]{{inputenc}}\n\\begin{{document}}\n\
             üü \\ref{{nix}} $$x$$ \"Zitat\"\n\\end{{document}}\n"
        )
    };
    let latin1: Vec<u8> = text("latin1").chars().map(|c| c as u8).collect();
    let twin = places("twin", text("utf8").as_bytes());
    for code in ["undefined-reference", "wrong-quote-character"] {
        assert!(twin.iter().any(|p| p.0 == code), "{twin:?}");
    }
    let found = places("eight", &latin1);
    let body = |all: &[(String, u64, u64)]| all.iter().filter(|p| p.1 == 4).cloned().collect::<Vec<_>>();
    assert_eq!(body(&found), body(&twin));
}

/// A column is counted by [`satex::text::Pos::past`] or `col_of_byte`, which know what the engine reads.
#[test]
fn no_source_line_counts_characters_for_a_column() {
    fn walk(dir: &std::path::Path, bad: &mut Vec<String>) {
        for path in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
            if path.is_dir() {
                walk(&path, bad);
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            for (n, line) in text.lines().enumerate() {
                let counts = line.contains(".chars().count()") || line.contains(".len() as u32");
                let places = ["col:", "col +", "let col", ".col ", "Pos::new(", "character:"];
                if counts && places.iter().any(|p| line.contains(p)) {
                    bad.push(format!("{}:{}: {}", path.display(), n + 1, line.trim()));
                }
            }
        }
    }
    let mut bad = Vec::new();
    // The crates whose places are places in a source file.
    for name in ["tex", "core", "reports", "rules", "editor", "cli"] {
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("crates").join(name).join("src"), &mut bad);
    }
    assert!(bad.is_empty(), "count with `Pos::past` or `col_of_byte`:\n{}", bad.join("\n"));
}

/// `lint --fix` on `main` reading `part`, both written as given. The files as they are afterwards.
fn fix(name: &str, main: &[u8], part: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("columns-{name}")));
    std::fs::write(dir.join("main.tex"), main).unwrap();
    std::fs::write(dir.join("part.tex"), part).unwrap();
    let out = crate::support::satex()
        .args(["--no-config", "lint", "--fix", "--unsafe-fixes", "--fail-on", "never", "-f", "main.tex"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    (std::fs::read(dir.join("main.tex")).unwrap(), std::fs::read(dir.join("part.tex")).unwrap())
}

#[test]
fn a_byte_order_mark_and_an_8_bit_file_are_fixed_without_damage() {
    if !crate::support::installed() {
        return;
    }
    let main = b"\\documentclass{article}\n\\begin{document}\n\\input{part}\n\\end{document}\n";
    let part = "Text \"Zitat\" und $$y$$ hier.\n";
    let (_, fixed) = fix("plain", main, part.as_bytes());
    let (_, marked) = fix("bom", main, format!("\u{feff}{part}").as_bytes());
    assert_ne!(fixed, part.as_bytes());
    assert_eq!(String::from_utf8(marked).unwrap(), format!("\u{feff}{}", String::from_utf8(fixed).unwrap()));

    let latin1 = |s: &str| s.chars().map(|c| c as u8).collect::<Vec<_>>();
    let main = latin1(
        "\\documentclass{article}\n\\usepackage[latin1]{inputenc}\n\\begin{document}\n\
         üüüüüü {\\bf fett} \"Zitat\" $$y$$ Ende.\n\\end{document}\n",
    );
    let (fixed, _) = fix("latin1", &main, b"");
    let fixed: String = fixed.iter().map(|&b| char::from(b)).collect();
    assert!(fixed.contains("üüüüüü {") && fixed.contains("fett}") && fixed.contains("Ende."), "{fixed}");
    assert!(!fixed.contains("\"Zitat\"") && !fixed.contains("$$"), "refused, not fixed: {fixed}");
}

#[test]
fn a_rename_finds_the_name_of_every_declaring_command() {
    if !crate::support::installed() {
        return;
    }
    let article = |preamble: &str, body: &str| {
        format!(
            "\\documentclass{{article}}\n\\usepackage{{amsmath,amsthm,array}}\n{preamble}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"
        )
    };
    let command = [
        "\\NewDocumentCommand\\foo{m}{x#1}",
        "\\NewDocumentCommand{\\foo}{m}{x#1}",
        "\\NewDocumentCommand { \\foo } {m} {x#1}",
        "\\NewDocumentCommand\n  \\foo{m}{x#1}",
        "\\NewDocumentCommand{%\n  \\foo}{m}{x#1}",
        "\\ProvideDocumentCommand\\foo{m}{x#1}",
        "\\DeclareDocumentCommand{\\foo}{m}{x#1}",
        "\\newcommand\\foo{}\\RenewDocumentCommand\\foo{m}{x#1}",
        "\\newcommand\\foo[1]{x#1}",
        "\\newcommand*{\\foo}[1]{x#1}",
        "\\def\\foo#1{x#1}",
        "\\newcommand\\baz[1]{x#1}\\let\\foo\\baz",
    ];
    for command in command {
        let source = article(command, "\\foo{a} \\foo{b}");
        assert_eq!(renamed(&source, "foo", 0, true).as_deref(), Ok(&*source.replace("foo", "zzz")), "{source}");
    }
    let math = article("\\DeclareMathOperator*{\\foo}{arg}", "$\\foo x$");
    assert_eq!(renamed(&math, "foo", 0, true).as_deref(), Ok(&*math.replace("foo", "zzz")), "{math}");
    let environment = [
        "\\NewDocumentEnvironment{foo}{m}{x#1}{y}",
        "\\NewDocumentEnvironment\n  { foo }{m}{x#1}{y}",
        "\\ProvideDocumentEnvironment{foo}{m}{x#1}{y}",
        "\\DeclareDocumentEnvironment{foo}{m}{x#1}{y}",
        "\\newenvironment{foo}[1]{x#1}{y}",
        "\\newenvironment*{foo}[1]{x#1}{y}",
        "\\newtheorem{foo}{Satz}",
        "\\newtheorem*{foo}{Satz}",
    ];
    for environment in environment {
        let source = article(environment, "\\begin{foo}{a}\\end{foo}");
        assert_eq!(renamed(&source, "foo", 0, false).as_deref(), Ok(&*source.replace("foo", "zzz")), "{source}");
    }
    let built = article("\\expandafter\\def\\csname f\\string o\\string o\\endcsname{x}", "\\foo");
    assert!(renamed(&built, "foo", 0, true).is_err(), "{built}");
}
