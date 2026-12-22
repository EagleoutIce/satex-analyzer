//! The README and wiki pages `satex-doc` generates from doc/src must be up to date.

use std::fs;

use regex::Regex;

// `satex-doc` is only built with the `doc` feature, the other checks here need no such build.
#[cfg(feature = "doc")]
#[test]
fn generated_docs_are_up_to_date() {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_satex-doc"))
        .arg("--check")
        // `satex-doc` runs real commands, against the binary of this profile.
        .env("SATEX_DOC_BIN", env!("CARGO_BIN_EXE_satex"))
        .env("XDG_CONFIG_HOME", crate::support::user_config())
        .env("APPDATA", crate::support::user_config())
        .current_dir(manifest_dir)
        .output()
        .expect("failed to run satex-doc");

    assert!(
        output.status.success(),
        "README.md and doc/wiki/*.md are stale; regenerate with \
         `cargo run --release --features doc --bin satex-doc`\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Every generated page `satex-doc` writes, so a page added to `TEMPLATES`
/// there needs no separate addition here to be covered.
const GENERATED_PAGES: &[&str] = &[
    "README.md",
    "doc/wiki/lints.md",
    "doc/wiki/queries.md",
    "doc/wiki/configuration.md",
    "doc/wiki/lsp.md",
    "doc/wiki/how-satex-works.md",
    "doc/wiki/domains.md",
    "doc/chktex-coverage.md",
    "doc/wiki/primitive-coverage.md",
];

/// Replaces every match of `re` with spaces (newlines kept as newlines), so
/// a later scan sees the same offsets and line numbers as the original text
/// but none of the masked content.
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

/// A showcase capture the site build could not take is only marked `failed` in its keys and the old picture stays:
/// the build goes on, so a UI change that broke a shot's steps (the PDF views became a menu, the shot still pressed a
/// hidden tab) went unseen. Every shot must have been taken from the current UI.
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

/// `linkify_citations` links every citation of an authoritative source (`tex.web § 211`,
/// `[LuaTeX manual, "Macros"]`, `Source: ChkTeX 1.7.9 manual, § 8`). This catches a citation
/// form the linker misses and leaves as bare text. Code blocks, code spans and link labels are
/// masked first. What's left must hold neither a `§` nor a source name that only appears as a citation.
#[test]
fn generated_docs_have_no_bare_citations() {
    let fence_re = Regex::new(r"(?s)```.*?```").unwrap();
    // Inline `[text](url)` and reference-style `[text][label]` links.
    let link_re = Regex::new(r"\[[^\]]*\](\([^)]*\)|\[[^\]]*\])").unwrap();
    let code_re = Regex::new(r"`[^`]*`").unwrap();
    // Reference definitions, `[tw-347]: https://…/tex.web#L7326`.
    let definition_re = Regex::new(r"(?m)^\[[^\]]+\]:\s*\S+.*$").unwrap();
    let section_re = Regex::new("§").unwrap();
    // a clause of an ISO standard, which has no page to link
    let iso_re = Regex::new(r"ISO \d+(-\d+)? § [\d.]+").unwrap();

    // Names that are always a citation here, with or without a section. Ordinary-word
    // packages (`xcolor`, `chktex`, `latexmk`) are left out: they count only before a `§`,
    // which `section_re` already checks.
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

    for page in GENERATED_PAGES {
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
                 regenerate with `cargo run --release --features doc --bin satex-doc`, and if it \
                 is still bare after that, `linkify_citations` in src/bin/satex-doc.rs needs to \
                 learn this citation's shape"
            );
        }
        for (name, re) in distinctive_sources.iter().zip(&name_res) {
            if let Some(m) = re.find(&masked) {
                let line = masked[..m.start()].matches('\n').count() + 1;
                let context = text.lines().nth(line - 1).unwrap_or_default().trim();
                panic!(
                    "{page}:{line}: bare citation of `{name}` in `{context}` (not a markdown \
                     link); regenerate with `cargo run --release --features doc --bin \
                     satex-doc`, and if it is still bare after that, `linkify_citations` in \
                     src/bin/satex-doc.rs needs to learn this citation's shape"
                );
            }
        }
    }
}

/// `{{run: ...}}` transcripts are real `satex` output against this checkout, so without
/// `redact_paths` (in src/bin/satex-doc.rs) they embed absolute paths: the checkout, `$HOME`,
/// a personal texmf tree. The committed page would then be wrong for every other reader, and
/// `generated_docs_are_up_to_date` fails from any worktree at another path. Guards the whole set.
#[test]
fn generated_docs_have_no_machine_specific_paths() {
    let checkout = std::env::current_dir().expect("current directory");
    let checkout = checkout.display().to_string();
    let home_re = Regex::new(r"(?:^|[^~\w])(/home/[A-Za-z0-9_.-]+)").unwrap();
    let user = std::env::var("USER").or_else(|_| std::env::var("LOGNAME")).ok();

    let mut violations = Vec::new();
    for page in GENERATED_PAGES {
        let text = fs::read_to_string(page).unwrap_or_else(|e| panic!("{page}: {e}"));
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
         src/bin/satex-doc.rs needs to cover this shape too, then regenerate with \
         `cargo run --release --features doc --bin satex-doc`:\n{}",
        violations.join("\n")
    );
}

/// Prose is short sentences: no `;` or `—` joins two clauses. Code, tags and entities are
/// masked first. A `—` alone in a table cell is a symbol, not a dash.
#[test]
fn prose_has_no_semicolons_or_em_dashes() {
    let masks = [
        Regex::new(r"(?s)```.*?```").unwrap(),
        // A table's empty cell; the dash alone after its `|`, so neighbors sharing one match too.
        Regex::new(r"<td[^>]*>\s*—\s*</td>|\|[ \t]*—[ \t]*").unwrap(),
        Regex::new(r"(?s)<pre.*?</pre>|<code.*?</code>|<script.*?</script>|<style.*?</style>").unwrap(),
        Regex::new(r"`[^`\n]*`").unwrap(),
        // a character as a setting's value
        Regex::new("\"—\"").unwrap(),
        Regex::new(r"<[^>\n]*>").unwrap(),
        Regex::new(r"&#?\w+;").unwrap(),
        // A link's target: a URL may hold `;`.
        Regex::new(r"\]\([^)\s]*\)").unwrap(),
    ];
    let joined = Regex::new(r"(?m);(\s|$)|—").unwrap();
    let mut pages: Vec<String> = GENERATED_PAGES.iter().map(|p| p.to_string()).collect();
    pages.extend(
        ["src/data/knowledge.md", "editors/vscode/README.md", "editors/vscode/package.json", "satex.schema.json"]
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
    // A soft rule: a sentence that opens with "What" reads indirect. Said, not failed.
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

/// One name per concept (defined in how-satex-works): a path starts at a fork and is joined,
/// a build has rounds, a conditional has arms. Code, tags and link targets are masked first.
/// A line where a discouraged word is right is listed with its page and a needle from that line.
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
    // (page, needle in the line): the word is the right one there
    let allowed = [
        ("challenges", "Conditionals branch on"),
        ("challenges", "A build runs pdflatex"),
        ("configuration", "SaTeX merges"),
        ("configuration", "Mappings merge"),
        ("configuration", "It merges after"),
        ("configuration", "build file"),
        ("domains", "intervals merge"),
        ("domains", "The build runs rounds"),
        ("domains", "machine snapshot"),
        ("domains", "| merge |"),
        ("type-plugins", "build file"),
        ("type-plugins", "snapshot"),
        ("type-plugins", "merges cells"),
        ("configuration", "block merges as layer"),
        ("tlver", "makes a new snapshot"),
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
