use std::fs;

use regex::Regex;

#[path = "../../crates/docs/src/pages.rs"]
mod pages;

fn generated_pages() -> Vec<&'static str> {
    let pages: Vec<_> = pages::TEMPLATES.iter().map(|(_, page)| *page).filter(|p| p.ends_with(".md")).collect();
    assert!(pages.contains(&"README.md"), "the table lists the pages");
    pages
}

/// A template missing in the table is never rendered again, and its page keeps the old text.
#[test]
fn every_template_is_in_the_table() {
    let missing: Vec<_> = walkdir::WalkDir::new("doc/src")
        .into_iter()
        .map(|e| e.unwrap().into_path())
        .filter(|p| p.extension().is_some_and(|e| ["in", "film", "map"].iter().any(|t| e == *t)))
        .map(|p| p.to_str().unwrap().replace('\\', "/"))
        .filter(|p| pages::TEMPLATES.iter().all(|(template, _)| template != p))
        .collect();
    assert!(missing.is_empty(), "not in crates/docs/src/pages.rs: {missing:?}");
}

fn mask(text: &str, re: &Regex) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for m in re.find_iter(text) {
        out.push_str(&text[last..m.start()]);
        out.extend(m.as_str().chars().map(|c| if c == '\n' { '\n' } else { ' ' }));
        last = m.end();
    }
    out.push_str(&text[last..]);
    out
}

#[test]
fn every_showcase_capture_was_taken() {
    let keys = fs::read_to_string("doc/site/showcase/img/keys.json").unwrap();
    let keys: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&keys).unwrap();
    let failed: Vec<_> =
        keys.iter().filter(|(_, k)| k.as_str().is_some_and(|k| k.starts_with("failed"))).map(|(n, _)| n).collect();
    assert!(
        failed.is_empty(),
        "showcase captures that failed in the last site build (doc/site/showcase/shots.json): {failed:?}"
    );
}

/// `[LuaTeX manual, "Macros"]`, `Source: ChkTeX 1.7.9 manual, § 8`). This catches a citation
#[test]
fn generated_docs_have_no_bare_citations() {
    let fence_re = Regex::new(r"(?s)```.*?```").unwrap();
    let link_re = Regex::new(r"\[[^\]]*\](\([^)]*\)|\[[^\]]*\])").unwrap();
    let code_re = Regex::new(r"`[^`]*`").unwrap();
    let definition_re = Regex::new(r"(?m)^\[[^\]]+\]:\s*\S+.*$").unwrap();
    let section_re = Regex::new("§").unwrap();
    // a clause of an ISO standard, which has no page to link
    let iso_re = Regex::new(r"ISO \d+(-\d+)? § [\d.]+").unwrap();

    // Ordinary-word packages (`xcolor`, `chktex`, `latexmk`) count only with a section.
    let distinctive_sources = [
        "tex.web",
        "The TeXbook",
        "source2e",
        "fntguide",
        "usrguide",
        "clsguide",
        "interface3",
        "l2tabu",
        "The LaTeX Companion",
        "btxdoc",
        "pdfTeX manual",
        "LuaTeX manual",
        "PDF 32000",
        "SI brochure",
        "TeX Live manual",
        "MiKTeX manual",
        "ChkTeX",
        "eTeX manual",
        "etex_man",
        "XeTeX reference",
    ];
    let name_res: Vec<Regex> =
        distinctive_sources.iter().map(|name| Regex::new(&format!(r"\b{}\b", regex::escape(name))).unwrap()).collect();

    for page in generated_pages() {
        let text = fs::read_to_string(page).unwrap_or_else(|e| panic!("{page}: {e}"));
        let masked = mask(&text, &fence_re);
        let masked = mask(&masked, &link_re);
        let masked = mask(&masked, &code_re);
        let masked = mask(&masked, &definition_re);
        let masked = mask(&masked, &iso_re);

        if let Some(m) = section_re.find(&masked) {
            let line = masked[..m.start()].matches('\n').count() + 1;
            let context = text.lines().nth(line - 1).unwrap_or_default().trim();
            panic!(
                "{page}:{line}: bare citation `{context}` (a `§` outside any markdown link); \
                 regenerate with `cargo run --release -p satex-docs`, and if it \
                 is still bare after that, `linkify_citations` in crates/docs/src/main.rs needs to \
                 learn this citation's shape"
            );
        }
        for (name, re) in distinctive_sources.iter().zip(&name_res) {
            if let Some(m) = re.find(&masked) {
                let line = masked[..m.start()].matches('\n').count() + 1;
                let context = text.lines().nth(line - 1).unwrap_or_default().trim();
                panic!(
                    "{page}:{line}: bare citation of `{name}` in `{context}` (not a markdown \
                     link); regenerate with `cargo run --release -p \
                     satex-docs`, and if it is still bare after that, `linkify_citations` in \
                     crates/docs/src/main.rs needs to learn this citation's shape"
                );
            }
        }
    }
}

#[test]
fn generated_docs_have_no_machine_specific_paths() {
    let checkout = std::env::current_dir().expect("current directory");
    let checkout = checkout.display().to_string();
    let home_re = Regex::new(r"(?:^|[^~\w])(/home/[A-Za-z0-9_.-]+)").unwrap();
    let user = std::env::var("USER").or_else(|_| std::env::var("LOGNAME")).ok();

    let mut violations = Vec::new();
    for page in all_pages() {
        let text = fs::read_to_string(&page).unwrap_or_else(|e| panic!("{page}: {e}"));
        for (n, line) in text.lines().enumerate() {
            if line.contains(&checkout) {
                violations.push(format!("{page}:{}: this checkout's own path: {line}", n + 1));
            }
            if let Some(m) = home_re.find(line) {
                violations.push(format!("{page}:{}: an absolute `/home` path ({}): {line}", n + 1, m.as_str().trim()));
            }
            if let Some(user) = &user
                && !user.is_empty()
                && line.contains(user.as_str())
            {
                violations.push(format!("{page}:{}: the current user's name (`{user}`): {line}", n + 1));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "generated pages contain machine-specific paths; `redact_paths` in \
         crates/docs/src/main.rs needs to cover this shape too, then regenerate with \
         `cargo run --release -p satex-docs`:\n{}",
        violations.join("\n")
    );
}

#[test]
fn prose_has_no_semicolons_or_em_dashes() {
    let masks = [
        Regex::new(r"(?s)```.*?```|<!--.*?-->").unwrap(),
        Regex::new(r"<td[^>]*>\s*—\s*</td>|\|[ \t]*—[ \t]*").unwrap(),
        Regex::new(r"(?s)<pre.*?</pre>|<code.*?</code>|<script.*?</script>|<style.*?</style>").unwrap(),
        Regex::new(r"`[^`\n]*`").unwrap(),
        Regex::new("\"—\"").unwrap(),
        Regex::new(r"<[^>\n]*>").unwrap(),
        Regex::new(r"&#?\w+;").unwrap(),
        Regex::new(r"\]\([^)\s]*\)").unwrap(),
    ];
    let joined = Regex::new(r"(?m);(\s|$)|—").unwrap();
    let mut pages = all_pages();
    pages.extend(
        [
            "crates/reports/src/data/knowledge.md",
            "editors/vscode/README.md",
            "editors/vscode/package.json",
            "satex.schema.json",
        ]
        .map(String::from),
    );
    for dir in ["doc/src", "doc/site"] {
        for entry in walkdir::WalkDir::new(dir).into_iter().filter_map(Result::ok) {
            let path = entry.path().display().to_string();
            if path.ends_with(".md.in") || path.ends_with(".html") {
                pages.push(path);
            }
        }
    }
    let mut faults = Vec::new();
    for page in &pages {
        let text = fs::read_to_string(page).unwrap_or_else(|e| panic!("{page}: {e}"));
        let masked = masks.iter().fold(text.clone(), |text, re| mask(&text, re));
        for m in joined.find_iter(&masked) {
            let line = masked[..m.start()].matches('\n').count() + 1;
            faults.push(format!("{page}:{line}: {}", text.lines().nth(line - 1).unwrap_or_default().trim()));
        }
    }
    let what = Regex::new(r"(?m)(^|[.!?]\s+)What ").unwrap();
    for page in &pages {
        let text = fs::read_to_string(page).unwrap_or_default();
        let masked = masks.iter().fold(text.clone(), |text, re| mask(&text, re));
        for m in what.find_iter(&masked) {
            let line = masked[..m.start()].matches('\n').count() + 1;
            eprintln!("warning: {page}:{line}: a sentence starts with \"What\", say it directly");
        }
    }
    assert!(faults.is_empty(), "rephrase into short sentences:\n{}", faults.join("\n"));
}

#[test]
fn wiki_prose_uses_one_name_per_concept() {
    let masks = [
        Regex::new(r"(?s)```.*?```").unwrap(),
        Regex::new(r"(?s)<pre.*?</pre>|<code.*?</code>").unwrap(),
        Regex::new(r"`[^`\n]*`").unwrap(),
        Regex::new(r"\{\{[^}\n]*\}\}").unwrap(),
        Regex::new(r"<[^>\n]*>").unwrap(),
        Regex::new(r"\]\([^)\s]*\)").unwrap(),
    ];
    let discouraged =
        Regex::new(r"\b(analysis passes?|build runs?|build files?|snapshots?|branch(es)?|merg(e|es|ed)|reruns?)\b")
            .unwrap();
    let allowed = [
        ("ci", "reach the base branch"),
        ("configuration", "Mappings merge"),
        ("configuration", "build file"),
        ("type-plugins", "build file"),
        ("type-plugins", "merges cells"),
    ];
    let mut faults = Vec::new();
    for entry in fs::read_dir("doc/src/wiki").unwrap().filter_map(Result::ok) {
        let path = entry.path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let Some(page) = name.strip_suffix(".md.in") else { continue };
        let text = fs::read_to_string(&path).unwrap();
        let masked = masks.iter().fold(text.clone(), |text, re| mask(&text, re));
        for (i, line) in masked.lines().enumerate() {
            let source = text.lines().nth(i).unwrap_or_default();
            if discouraged.is_match(line) && !allowed.iter().any(|(p, n)| *p == page && source.contains(n)) {
                faults.push(format!("{name}:{}: {}", i + 1, source.trim()));
            }
        }
    }
    assert!(
        faults.is_empty(),
        "use the name how-satex-works defines, or list the line as allowed:\n{}",
        faults.join("\n")
    );
}

fn all_pages() -> Vec<String> {
    let mut pages: Vec<String> = generated_pages().into_iter().map(String::from).collect();
    for entry in fs::read_dir("doc/wiki").unwrap().filter_map(Result::ok) {
        let path = entry.path().display().to_string();
        if path.ends_with(".md") && !pages.contains(&path) {
            pages.push(path);
        }
    }
    pages.extend(
        ["doc/developing.md", "doc/releasing.md", "SEMANTICS.md", "CONTRIBUTING.md", "skills/satex/SKILL.md"]
            .map(String::from),
    );
    pages
}

fn code_spans(text: &str) -> Vec<(usize, String, bool)> {
    let inline = Regex::new(r"``(.+?)``|`([^`]+)`").unwrap();
    let mut spans = Vec::new();
    let mut fenced = false;
    for (i, line) in text.lines().enumerate() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        } else if fenced {
            spans.push((i + 1, line.trim().trim_start_matches("$ ").to_string(), true));
        } else {
            spans.extend(
                inline
                    .captures_iter(line)
                    .map(|c| (i + 1, c.iter().flatten().last().map_or("", |m| m.as_str()).to_string(), false)),
            );
        }
    }
    spans
}

#[test]
fn pages_name_only_commands_flags_and_settings_that_exist() {
    let out = crate::support::satex().args(["completions", "json"]).output().expect("failed to run satex");
    let tree: serde_json::Value = serde_json::from_slice(&out.stdout).expect("completions json");
    let longs = |node: &serde_json::Value| -> Vec<String> {
        node["args"].as_array().unwrap().iter().filter_map(|a| a["long"].as_str().map(|l| format!("--{l}"))).collect()
    };
    let mut every_flag: Vec<String> = Vec::new();
    fn collect(node: &serde_json::Value, flags: &mut Vec<String>, longs: &dyn Fn(&serde_json::Value) -> Vec<String>) {
        flags.extend(longs(node));
        for sub in node["subcommands"].as_array().into_iter().flatten() {
            collect(sub, flags, longs);
        }
    }
    collect(&tree["command"], &mut every_flag, &longs);
    let keys: Vec<Vec<String>> =
        tree["config_keys"].as_object().unwrap().keys().map(|k| k.split('.').map(String::from).collect()).collect();
    let tops: std::collections::BTreeSet<&str> = keys.iter().map(|k| k[0].as_str()).collect();
    let is_setting = |path: &str| {
        let parts: Vec<&str> = path.split('.').collect();
        parts.len() > 1
            && !["cnf", "ndjson"].contains(&parts[parts.len() - 1])
            && tops.contains(parts[0])
            && parts.iter().all(|p| {
                !p.is_empty() && p.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
            })
    };
    let known_setting = |path: &str| {
        let parts: Vec<&str> = path.split('.').collect();
        keys.iter().any(|k| {
            let n = k.len().min(parts.len());
            k[..n].iter().map(String::as_str).eq(parts[..n].iter().copied())
        })
    };

    let hidden_or_foreign = [
        ("doc/developing.md", "--lines"),
        ("doc/developing.md", "--dev"),
        ("doc/developing.md", "--build-only"),
        ("doc/developing.md", "--release"),
        ("doc/developing.md", "--satex"),
        ("doc/developing.md", "--ab"),
        ("doc/wiki/domains.md", "--outfile"),
        ("doc/wiki/lints.md", "--validate-datamodel"),
        ("doc/wiki/lints.md", "--shell-escape"),
        ("doc/wiki/lints.md", "--shell-restricted"),
        ("doc/wiki/lints.md", "--socket"),
        ("SEMANTICS.md", "--check"),
    ];
    let mut faults = Vec::new();
    for page in all_pages() {
        let text = fs::read_to_string(&page).unwrap_or_else(|e| panic!("{page}: {e}"));
        for (line, span, fenced) in code_spans(&text) {
            let words: Vec<&str> = span.split_whitespace().collect();
            let mut flags_ok: Option<Vec<String>> = None;
            let prose = |at: usize| !fenced && at > 0 && words[at - 1].chars().all(char::is_alphabetic);
            if let Some(at) = words.iter().position(|w| *w == "satex")
                && words.len() > at + 1
                && !prose(at)
            {
                let mut node = &tree["command"];
                let mut scope = longs(node);
                for (i, w) in words.iter().enumerate().skip(at + 1) {
                    let subs = node["subcommands"].as_array().unwrap();
                    if let Some(sub) = subs.iter().find(|s| s["name"] == *w) {
                        node = sub;
                        scope.extend(longs(node));
                    } else if i == at + 1 && !fenced && !subs.is_empty() && w.chars().all(|c| c.is_ascii_lowercase()) {
                        faults.push(format!("{page}:{line}: no command `{w}` in `{span}`"));
                    }
                }
                flags_ok = Some(scope);
            }
            for (j, w) in words.iter().enumerate() {
                let w = w.trim_matches(|c: char| ",.;:()\"'".contains(c));
                if let Some(flag) =
                    w.strip_prefix("--").filter(|f| f.chars().next().is_some_and(|c| c.is_ascii_lowercase()))
                {
                    let flag = format!("--{}", flag.split('=').next().unwrap());
                    let ok = hidden_or_foreign.contains(&(page.as_str(), flag.as_str()))
                        || match &flags_ok {
                            Some(scope) => scope.contains(&flag) || ["--help", "--version"].contains(&flag.as_str()),
                            None => every_flag.contains(&flag) || !words[0].starts_with("--") || words.len() > 1,
                        };
                    if !ok {
                        faults.push(format!("{page}:{line}: no flag `{flag}` in `{span}`"));
                    }
                }
                let setting = if words.get(j.wrapping_sub(1)) == Some(&"--set") {
                    w.split('=').next().unwrap()
                } else if words.len() == 1 && !fenced {
                    w
                } else {
                    ""
                };
                if is_setting(setting) && !known_setting(setting) {
                    faults.push(format!("{page}:{line}: no setting `{setting}`"));
                }
            }
        }
    }
    assert!(faults.is_empty(), "pages name things the program does not have:\n{}", faults.join("\n"));
}

#[test]
fn pages_name_no_source_line_numbers() {
    let numbered = Regex::new(r"\b\w+\.(rs|ts|mjs|js):\d+|\(lines? \d+").unwrap();
    let mut faults = Vec::new();
    for page in all_pages() {
        let text = fs::read_to_string(&page).unwrap_or_else(|e| panic!("{page}: {e}"));
        for (i, line) in text.lines().enumerate() {
            if numbered.is_match(line) {
                faults.push(format!("{page}:{}: {}", i + 1, line.trim()));
            }
        }
    }
    assert!(faults.is_empty(), "name the symbol, not its line:\n{}", faults.join("\n"));
}

#[test]
fn no_long_paragraph_stands_on_two_pages() {
    const MIN_CHARS: usize = 200;
    const ALLOWED: &[&str] = &[];
    let mut seen: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut faults = Vec::new();
    for page in all_pages() {
        let text = fs::read_to_string(&page).unwrap_or_else(|e| panic!("{page}: {e}"));
        let mut fenced = false;
        let mut block = String::new();
        let mut start = 0;
        let mut flush = |block: &mut String, start: usize, fenced: bool| {
            let norm = block.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
            block.clear();
            let prose = !fenced && !norm.starts_with(['|', '#', '<', '!']) && norm.len() >= MIN_CHARS;
            if prose && !ALLOWED.iter().any(|a| norm.contains(a)) {
                match seen.get(&norm) {
                    Some(first) if *first != page => {
                        faults.push(format!("{page}:{start} repeats {first}: {}", &norm[..60.min(norm.len())]))
                    }
                    _ => {
                        seen.insert(norm, page.clone());
                    }
                }
            }
        };
        for (i, line) in text.lines().enumerate() {
            if line.trim_start().starts_with("```") {
                flush(&mut block, start, true);
                fenced = !fenced;
            } else if fenced {
                continue;
            } else if line.trim().is_empty() {
                flush(&mut block, start, false);
            } else {
                if block.is_empty() {
                    start = i + 1;
                }
                block.push_str(line);
                block.push(' ');
            }
        }
        flush(&mut block, start, false);
    }
    assert!(faults.is_empty(), "one home page per paragraph, link from the others:\n{}", faults.join("\n"));
}

#[test]
fn the_lint_page_quotes_what_satex_says() {
    let page = fs::read_to_string("doc/wiki/lints.md").expect("the lint page");
    let block = page.split("```text\n").nth(1).and_then(|b| b.split("```").next()).expect("its first finding");
    let dir = std::env::temp_dir().join(format!("satex-lint-page-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("main.tex"),
        "\\documentclass{article}\n\\begin{document}\nSee \\ref{fig:a} and  the end .\n\\end{document}\n",
    )
    .unwrap();
    let out = crate::support::satex().args(["lint", "-f", "main.tex"]).current_dir(&dir).output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    for line in block.lines() {
        assert!(said.contains(line.trim()), "the page's `{line}` is not said:\n{said}");
    }
    assert!(page.contains("there are three findings") && said.contains("3 warnings"), "{said}");
    let _ = fs::remove_dir_all(&dir);
}
