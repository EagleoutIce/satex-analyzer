//! satex-doc: generates README.md and doc/wiki/*.md from the templates in
//! doc/src, by running real `satex` commands and capturing their output.
//! This keeps the documentation honest: every shown command actually runs
//! against the sample document, instead of being typed by hand.
//!
//! Directive syntax, written as `{{...}}` inside a `doc/src/**/*.md.in`
//! template:
//!
//!   {{run: satex lint -f samples/paper.tex}}
//!       Runs the command with the `satex` built next to this binary
//!       (the leading `satex` word is replaced by that binary's path),
//!       captures its stdout, and emits a fenced code block whose first
//!       line is the command as written, prefixed with `$ `.
//!
//!   {{run(10): satex lint -f samples/paper.tex}}
//!       The same, but keeps at most 10 lines of output and appends a line
//!       saying how many more were left out.
//!
//!   {{file: samples/paper.tex}}
//!       Inlines that file's content in a fenced code block.
//!
//!   {{example: doc/src/wiki/challenges/01-catcode.tex}}
//!       Inlines the file, then shows side by side the text pdflatex
//!       typesets (one run, random seed 7) and what `satex lint` reports.
//!
//!   {{still-wrong}}
//!       A list of the examples above it whose table has a row marked ✗,
//!       linked by the heading they stand under, so the page never claims a
//!       fixed example is wrong or a wrong one is right.
//!
//!   {{rules}}
//!       A Markdown table of the lint rules (code, category, severity,
//!       summary), from `satex lint --rules --format json`.
//!
//!   {{queries}}
//!       The list of query names, from `satex query --list`.
//!
//!   {{version}}
//!       The crate version, from `satex --version`.
//!
//!   {{type-table}}
//!       The table of the types, from `Ty::all` and `Ty::about`.
//!
//!   {{primitives}}
//!       Every TeX82/eTeX/pdfTeX/XeTeX/LuaTeX primitive `src/engine/builtins.rs`
//!       registers, sectioned by the engine that adds it, with the verdict
//!       `src/engine/builtins.rs::verdict` gives from what `src/engine/exec.rs`,
//!       `src/engine/mode.rs` and `src/engine/commands.rs` do with it. Each row links
//!       to the deciding arm, from the `file!()`/`line!()` that arm
//!       records in `builtins::Site`.
//!
//!   {{fields: STRUCT key}}
//!       One paragraph per field of `config::STRUCT`: its dotted key under
//!       `key`, its default from `Config::default()` and its doc comment,
//!       so a setting's explanation lives next to its code.
//!
//!   {{limits}}
//!       A table of `config::Limits`' fields, their `Default` values and
//!       their doc comments, so a tuned or added limit cannot go stale in
//!       the docs.
//!
//!   {{pick: REGEX :: satex trace --format compact -f FILE}}
//!       The first capture group of REGEX's first match in the command's
//!       stdout (`file PATH`: in that file), escaped for a Mermaid label.
//!       A picture's labels so are what the program printed.
//!   {{text: REGEX :: …}}
//!       The same, unescaped, for the text of a page.
//!
//!   {{graph: FILE LINE:FROM-TO…}}
//!   {{steps: FILE}}
//!   {{inside: FILE LINE:COL}}
//!       What `satex dependencies` has between these pieces of FILE's text,
//!       as a Mermaid flowchart.
//!
//! Run with `--check` to verify the generated files are up to date without
//! writing anything; exits non-zero if any file is stale. Used by
//! `tests/it/docs.rs` and in CI.
//!
//! `--refresh-citations` / `--check-citations` keep the pinned tex.web,
//! etex.ch, latex2e and expl3 links current: a `tex.web § N` (or
//! `etex.ch \`identifier\``) citation names a module number or an
//! identifier, never a line, and this resolves it against the *live*
//! upstream file (the `trunk`/`main` branch, fetched fresh each run) to
//! build a commit-pinned permalink. `--refresh-citations` writes the
//! result (`doc/src/tex-web-sections.tsv`/`tex-web-sha.txt`, the build-time
//! cache `src/linter/mod.rs` embeds, and the `[tw-N]:`/`[ech-<name>]:`
//! definitions in SEMANTICS.md); `--check-citations` (CI) only reports
//! drift and fails if a citation no longer resolves, or resolves to a
//! different line than what is checked in. See [`refresh_citations`].

#[path = "satex-doc/film.rs"]
mod film;
#[path = "satex-doc/map.rs"]
mod map;
#[path = "satex-doc/steps.rs"]
mod steps;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use regex::Regex;
use satex::engine::builtins::{self, Primitive, Site, Verdict};
use satex::engine::tex::{Interner, Meaning};
use satex::linter::cite::{anchor, linkify_citations};
use satex::project::config::{Engine, Limits};

const TEMPLATES: &[(&str, &str)] = &[
    ("doc/src/README.md.in", "README.md"),
    ("doc/src/wiki/lints.md.in", "doc/wiki/lints.md"),
    ("doc/src/wiki/queries.md.in", "doc/wiki/queries.md"),
    ("doc/src/wiki/configuration.md.in", "doc/wiki/configuration.md"),
    ("doc/src/wiki/lsp.md.in", "doc/wiki/lsp.md"),
    ("doc/src/wiki/type-plugins.md.in", "doc/wiki/type-plugins.md"),
    ("doc/src/wiki/writing-type-plugins.md.in", "doc/wiki/writing-type-plugins.md"),
    ("doc/src/wiki/intellij.md.in", "doc/wiki/intellij.md"),
    ("doc/src/wiki/vscode.md.in", "doc/wiki/vscode.md"),
    ("doc/src/wiki/how-satex-works.md.in", "doc/wiki/how-satex-works.md"),
    ("doc/src/wiki/tlver.md.in", "doc/wiki/tlver.md"),
    ("doc/src/wiki/how/run.film", "doc/wiki/img/how-run.svg"),
    ("doc/src/wiki/how/codes.film", "doc/wiki/img/how-codes.svg"),
    ("doc/src/wiki/how/size.film", "doc/wiki/img/how-size.svg"),
    ("doc/src/wiki/how/parity.film", "doc/wiki/img/how-parity.svg"),
    ("doc/src/wiki/how/count.film", "doc/wiki/img/how-count.svg"),
    ("doc/src/wiki/how/loop.film", "doc/wiki/img/how-loop.svg"),
    ("doc/src/wiki/how/grow.film", "doc/wiki/img/how-grow.svg"),
    ("doc/src/wiki/how/edit.film", "doc/wiki/img/how-edit.svg"),
    ("doc/src/wiki/how/arch.map", "doc/wiki/img/how-arch.svg"),
    ("doc/src/wiki/how/stages.map", "doc/wiki/img/how-stages.svg"),
    ("doc/src/wiki/types.md.in", "doc/wiki/types.md"),
    ("doc/src/wiki/other-tools.md.in", "doc/wiki/other-tools.md"),
    ("doc/src/wiki/domains.md.in", "doc/wiki/domains.md"),
    ("doc/src/wiki/challenges.md.in", "doc/wiki/challenges.md"),
    ("doc/src/chktex-coverage.md.in", "doc/chktex-coverage.md"),
    ("doc/src/wiki/primitive-coverage.md.in", "doc/wiki/primitive-coverage.md"),
];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = if args.iter().any(|a| a == "--refresh-citations") {
        refresh_citations(false)
    } else if args.iter().any(|a| a == "--check-citations") {
        refresh_citations(true)
    } else {
        run(args.iter().any(|a| a == "--check"))
    };
    if let Err(message) = result {
        eprintln!("satex-doc: {message}");
        std::process::exit(1);
    }
}

/// The built binary to run: `SATEX_DOC_BIN`, or the `satex` cargo built
/// beside this one. `cargo run --bin satex-doc` builds only satex-doc, so
/// [`current`] checks that binary against this one's source.
fn bin() -> String {
    if let Ok(bin) = std::env::var("SATEX_DOC_BIN") {
        return bin;
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join(format!("satex{}", std::env::consts::EXE_SUFFIX))))
        .filter(|bin| bin.exists())
        .map_or_else(|| "satex".to_string(), |bin| bin.display().to_string())
}

/// `satex --version --format json`'s source id.
fn source_id(bin: &str) -> Option<String> {
    let out = Command::new(bin).args(["--version", "--format", "json"]).output().ok()?;
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    Some(json["source"].as_str()?.to_string())
}

/// Ok when `bin` was built from this binary's source. Run by cargo
/// (`CARGO` set) on its sibling `satex`, rebuilds that in the same profile
/// and target directory; otherwise refuses, so no page comes from a stale build.
fn current(bin: &str) -> Result<(), String> {
    const ID: &str = env!("SATEX_SOURCE_ID");
    if source_id(bin).as_deref() == Some(ID) {
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("no directory of satex-doc")?;
    let (Ok(cargo), None) = (std::env::var("CARGO"), std::env::var_os("SATEX_DOC_BIN")) else {
        return Err(format!(
            "{bin} is built from other source than satex-doc. Rebuild both: `cargo build --features doc --bin satex --bin satex-doc`"
        ));
    };
    let profile = match dir.file_name().and_then(|n| n.to_str()) {
        Some("debug") => "dev",
        Some(name) => name,
        None => return Err("no profile directory".into()),
    };
    eprintln!("satex-doc: {bin} is stale, building it ({profile})");
    let target = dir.parent().ok_or("no target directory")?;
    let built = Command::new(cargo)
        .args(["build", "--profile", profile, "--bin", "satex"])
        .env("CARGO_TARGET_DIR", target)
        .status()
        .map_err(|e| format!("cargo build: {e}"))?;
    match built.success() && source_id(bin).as_deref() == Some(ID) {
        true => Ok(()),
        false => Err(format!("{bin} is still not built from this source")),
    }
}

/// The file recording which installation the checked-in output was generated
/// from.
const SCHEMA: &str = "satex.schema.json";
const STAMP: &str = "doc/src/.installation";

/// What the samples' output depends on besides satex itself: the kernel and
/// the packages they load, which every TeX Live has its own versions of.
/// `satex summary` reports the first line, the loaded files the rest.
fn installation(bin: &str) -> Result<String, String> {
    let out = Command::new(bin)
        .args(["summary", "--all", "-f", "samples/paper.tex"])
        .output()
        .map_err(|e| format!("running `satex summary`: {e}"))?;
    stamp_of(&String::from_utf8_lossy(&out.stdout))
}

/// The stamp of the installation that `satex summary --all` described by `text`.
fn stamp_of(text: &str) -> Result<String, String> {
    let kernel = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("installation "))
        .ok_or("`satex summary` reported no installation")?;
    // Whether the kernel came from the cache says nothing about the installation: in the stamp it
    // made the check skip itself on every run but the first.
    let files: Vec<&str> =
        text.lines().filter(|line| line.contains("/texmf")).map(|line| line.trim_end_matches(" (cached)")).collect();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in files.concat().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    let kernel = kernel.split(", ").take(2).collect::<Vec<_>>().join(", ");
    Ok(format!("{kernel}, files {hash:016x}\n"))
}

/// Which integration renders each type plugin, from the plugins' features and the integrations' table.
fn plugin_support() -> String {
    use satex::lsp::{INTEGRATIONS, plugin_features, works_in};
    let mut out = format!(
        "| Plugin | Features | {} |\n|---|---|{}\n",
        INTEGRATIONS.iter().map(|i| i.1).collect::<Vec<_>>().join(" | "),
        "---|".repeat(INTEGRATIONS.len())
    );
    for (name, features) in plugin_features() {
        let cells = works_in(features)
            .iter()
            .map(|(_, l)| match *l {
                "full" => "full",
                "partial" => "partial",
                "none" => "none",
                _ => "-",
            })
            .collect::<Vec<_>>()
            .join(" | ");
        let _ = writeln!(out, "| `{name}` | {} | {cells} |", features.join(", "));
    }
    out
}

/// The table of the types from [`Ty::about`], rows with the same text merged.
fn type_table() -> String {
    use satex::analysis::roles::Ty;
    let mut rows: Vec<(Vec<String>, Ty)> = Vec::new();
    for t in Ty::all() {
        match rows.iter_mut().find(|(_, r)| r.about() == t.about() && r.parent() == t.parent()) {
            Some((labels, _)) => labels.push(t.to_string()),
            None => rows.push((vec![t.to_string()], t)),
        }
    }
    let mut out = String::from("| Label | Meaning | Example |\n|---|---|---|\n");
    for (labels, t) in rows {
        let (meaning, example) = t.about();
        let below = if matches!(t, Ty::Top | Ty::Bottom) || t.parent() == Ty::Top {
            String::new()
        } else {
            format!(", below `{}`", t.parent())
        };
        let labels = labels.iter().map(|l| format!("`{l}`")).collect::<Vec<_>>().join(", ");
        let _ = writeln!(out, "| {labels} | {meaning}{below} | {example} |");
    }
    out
}

/// The type lattice as a picture from [`Ty::parent`], the general types at the left, coloured by [`Ty::family`]. Three or
/// more leaves of one parent and family share a box. `nothing` is left out.
fn types_picture() -> String {
    use satex::analysis::roles::Ty;
    const ROW: f32 = 19.0;
    const CHAR: f32 = 7.3;
    struct Tree {
        types: Vec<Ty>,
        lines: Vec<String>,
        below: Vec<Tree>,
    }
    let all: Vec<Ty> = Ty::all().into_iter().filter(|t| *t != Ty::Bottom).collect();
    let name = |t: Ty| if t == Ty::Top { "any".to_string() } else { t.to_string() };
    fn tree(t: Ty, all: &[Ty], name: &dyn Fn(Ty) -> String) -> Tree {
        let under = |p: Ty| all.iter().copied().filter(move |c| *c != Ty::Top && c.parent() == p);
        let (leaves, inner): (Vec<Ty>, Vec<Ty>) = under(t).partition(|c| under(*c).next().is_none());
        let mut below: Vec<Tree> = inner.into_iter().map(|c| tree(c, all, name)).collect();
        let mut groups: Vec<Vec<Ty>> = Vec::new();
        for l in leaves {
            match groups.iter_mut().find(|g| g[0].family() == l.family()) {
                Some(g) => g.push(l),
                None => groups.push(vec![l]),
            }
        }
        for types in groups
            .into_iter()
            .flat_map(|g| if g.len() > 2 { vec![g] } else { g.into_iter().map(|t| vec![t]).collect() })
        {
            let mut lines = vec![String::new()];
            for (i, t) in types.iter().enumerate() {
                let text = name(*t);
                let last = lines.last_mut().expect("a line");
                if last.chars().count() + text.chars().count() > 46 && !last.is_empty() {
                    lines.push(text);
                } else {
                    *last += &format!("{}{text}", if last.is_empty() { "" } else { " · " });
                }
                if i + 1 < types.len() && lines.last().is_some_and(|l| l.chars().count() > 46) {
                    lines.push(String::new());
                }
            }
            below.push(Tree { types, lines, below: Vec::new() });
        }
        Tree { types: vec![t], lines: vec![name(t)], below }
    }
    fn widths(t: &Tree, depth: usize, out: &mut Vec<f32>) {
        let own = t.lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as f32 * CHAR + 18.0;
        if out.len() <= depth {
            out.push(0.0);
        }
        // a shared box ends its branch, so it may reach over the columns after it
        if !t.below.is_empty() {
            out[depth] = out[depth].max(own);
        }
        t.below.iter().for_each(|b| widths(b, depth + 1, out));
    }
    /// Draws the tree from `y` on: the height it takes, its middle, and how far right it reaches.
    fn draw(t: &Tree, depth: usize, y: f32, columns: &[f32], out: &mut String) -> (f32, f32, f32) {
        let x = 10.0 + columns[..depth].iter().map(|w| w + 34.0).sum::<f32>();
        let w = t.lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as f32 * CHAR + 18.0;
        let own = t.lines.len() as f32 * ROW + 5.0;
        let (mut at, mut mids, mut right) = (y, Vec::new(), x + w);
        for b in &t.below {
            let (h, mid, far) = draw(b, depth + 1, at, columns, out);
            (at, right) = (at + h, right.max(far));
            mids.push(mid);
        }
        let height = (at - y).max(own + 8.0);
        let mid = match (mids.first(), mids.last()) {
            (Some(a), Some(b)) => (a + b) / 2.0,
            _ => y + height / 2.0,
        };
        for m in mids {
            let (a, b) = (x + w, 10.0 + columns[..=depth].iter().map(|w| w + 34.0).sum::<f32>());
            let c = (a + b) / 2.0;
            let _ = write!(out, "<path d=\"M{a} {mid}C{c} {mid},{c} {m},{b} {m}\"/>"); // not prose
        }
        let about: Vec<String> = t.types.iter().map(|t| format!("{t}: {}", t.about().0)).collect();
        let _ = write!(
            out,
            "<g class=\"ty-{}\"><title>{}</title><rect x=\"{x}\" y=\"{}\" width=\"{w}\" height=\"{own}\" rx=\"4\"/>",
            t.types[0].family(),
            escape(&about.join("\n")),
            mid - own / 2.0
        ); // not prose
        for (i, l) in t.lines.iter().enumerate() {
            let y = mid - own / 2.0 + 16.0 + i as f32 * ROW;
            let _ = write!(out, "<text x=\"{}\" y=\"{y}\">{}</text>", x + 9.0, escape(l)); // not prose
        }
        out.push_str("</g>\n");
        (height, mid, right)
    }
    fn escape(text: &str) -> String {
        text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
    }
    let root = tree(Ty::Top, &all, &name);
    let (mut columns, mut body) = (Vec::new(), String::new());
    widths(&root, 0, &mut columns);
    let (h, _, w) = draw(&root, 0, 8.0, &columns, &mut body);
    let colors = [
        ("top", "#8a8f98"),
        ("quantity", "#3b82f6"),
        ("register", "#ea7a1a"),
        ("key", "#8b5cf6"),
        ("file", "#14b8a6"),
        ("cs", "#ef4444"),
        ("expl3", "#ca8a04"),
        ("text", "#22a35a"),
    ];
    let families: String = colors.iter().map(|(c, k)| format!(".types .ty-{c}{{--k:{k}}}")).collect();
    format!(
        "<svg class=\"map types\" viewBox=\"0 0 {} {}\" xmlns=\"http://www.w3.org/2000/svg\" role=\"img\" aria-label=\"The types as a tree: the most general one at the left, each type right of the one above it.\">\n<style>\n\
         .types{{--f-bg:#fff;--f-fg:#1f2328;--f-line:#d0d7de;--f-soft:#59636e}}\n\
         @media(prefers-color-scheme:dark){{.types{{--f-bg:#0d1117;--f-fg:#e6edf3;--f-line:#30363d;--f-soft:#9198a1}}}}\n\
         .types .mp-back{{fill:var(--f-bg)}}.types text{{fill:var(--f-fg);font:12px ui-monospace,SFMono-Regular,Menlo,Consolas,monospace}}.types path{{fill:none;stroke:var(--f-soft);stroke-opacity:.6}}.types g rect{{fill:var(--k);fill-opacity:.14;stroke:var(--k);stroke-opacity:.7}}{families}\n\
         </style>\n<rect class=\"mp-back\" width=\"100%\" height=\"100%\" rx=\"8\"/>\n{body}</svg>\n",
        w + 12.0,
        h + 16.0
    ) // not prose
}

fn run(check: bool) -> Result<(), String> {
    let bin = bin();
    if !Path::new(&bin).exists() {
        return Err(format!("{bin} not found. Run `cargo build --release` first"));
    }
    current(&bin)?;
    // The first run against a cold cache reports the kernel as interpreted
    // rather than cached, so the generated text would differ from the next
    // run's.  One warm-up run settles it.
    let _ = Command::new(&bin).args(["cache", "-f", "samples/paper.tex"]).output();
    // Kernel line numbers, package versions and installed paths all reach the
    // generated text, so output from another TeX Live says nothing about
    // whether the checked-in files follow their templates.
    let here = installation(&bin)?;
    let generated_with = fs::read_to_string(STAMP).unwrap_or_default();
    if check && !generated_with.is_empty() && generated_with != here {
        println!("skipping: generated with {}, this installation is {}", generated_with.trim(), here.trim());
        return Ok(());
    }
    let mut stale = Vec::new();
    let mut written = Vec::new();
    let mut pages: Vec<(String, String)> = TEMPLATES.iter().map(|(s, d)| (s.to_string(), d.to_string())).collect();
    let mut templates: Vec<String> = TEMPLATES
        .iter()
        .map(|(src, _)| fs::read_to_string(src).map_err(|e| format!("{src}: {e}")))
        .collect::<Result<_, _>>()?;
    pages.push(("types".into(), "doc/wiki/img/types.svg".into()));
    templates.push("{{types-picture}}".into());
    // every example can be stepped through
    let examples: Vec<String> = templates
        .iter()
        .flat_map(|t| directives(t))
        .filter_map(|d| d.strip_prefix("example:").map(|p| p.trim().to_string()))
        .collect();
    for path in examples {
        let name = stem(&path)?;
        pages.push((format!("steps-{name}.film"), format!("doc/wiki/img/steps-{name}.svg")));
        templates.push(format!("{{{{steps: {path}}}}}\n"));
    }
    let expanded = expand_all(templates.iter().flat_map(|t| directives(t)).collect());
    // A page that fails keeps its last text, and the others are written all the same.
    let mut failed = Vec::new();
    for ((src, dst), template) in pages.iter().zip(&templates) {
        let rendered =
            render(template, &expanded).and_then(|text| match src.rsplit('/').next().and_then(|f| f.split_once('.')) {
                Some((name, "film")) => film::svg(&text, name),
                Some((_, "map")) => map::svg(&text),
                _ => Ok(linkify_citations(&text)),
            });
        let generated = match rendered {
            Ok(text) => text,
            Err(e) => {
                failed.push(format!("{src}: {e}"));
                continue;
            }
        };
        let dead = dead_anchors(&generated);
        if !dead.is_empty() {
            failed.push(format!("{src}: links to no heading of the page: {}", dead.join(", ")));
            continue;
        }
        let existing = fs::read_to_string(dst).unwrap_or_default();
        if existing == generated || check && without_cache_state(&existing) == without_cache_state(&generated) {
            continue;
        }
        if check {
            stale.push(dst.as_str());
            continue;
        }
        fs::write(dst, &generated).map_err(|e| format!("{dst}: {e}"))?;
        written.push(dst.as_str());
    }
    // The schema the `# yaml-language-server: $schema=` line of a satex.yaml names.
    let documented = fs::read_to_string("satex.yaml").map_err(|e| format!("satex.yaml: {e}"))?;
    let schema =
        serde_json::to_string_pretty(&satex::project::config::schema(&documented)).map_err(|e| e.to_string())? + "\n";
    if fs::read_to_string(SCHEMA).unwrap_or_default() != schema {
        match check {
            true => stale.push(SCHEMA),
            false => {
                fs::write(SCHEMA, &schema).map_err(|e| format!("{SCHEMA}: {e}"))?;
                written.push(SCHEMA);
            }
        }
    }
    if check {
        if !stale.is_empty() {
            failed.push(format!("out of date, run `satex-doc`: {}", stale.join(", ")));
        }
        return if failed.is_empty() { Ok(()) } else { Err(failed.join("\nsatex-doc: ")) };
    }
    if fs::read_to_string(STAMP).unwrap_or_default() != here {
        fs::write(STAMP, &here).map_err(|e| format!("{STAMP}: {e}"))?;
        written.push(STAMP);
    }
    for path in &written {
        println!("wrote {path}");
    }
    if !failed.is_empty() {
        return Err(failed.join("\nsatex-doc: "));
    }
    if written.is_empty() {
        println!("up to date");
    }
    Ok(())
}

// Citations (`tex.web § N`, `etex.ch \`identifier\``, kernel links) resolve
// by name against the upstream commit, never by a hand-typed line number.

/// One upstream source these docs cite by module number (`tex.web`) or by
/// identifier (`etex.ch`), or without either (`expl3-code`/`latex.ltx`,
/// cited as a directory: LaTeX2e/expl3 are many `.dtx` files, not one
/// numbered source).
struct CiteSource {
    name: &'static str,
    repo: &'static str,
    git_ref: &'static str,
    path: &'static str,
    kind: CiteKind,
}

#[derive(PartialEq, Eq)]
enum CiteKind {
    /// Has WEB modules; `tw-N` citations resolve against it.
    Web,
    /// Addressed by identifier; `ech-<name>` citations resolve against it.
    Ident,
    /// A directory: no per-line citations, only the bare source name.
    Tree,
}

const CITE_SOURCES: &[CiteSource] = &[
    CiteSource {
        name: "tex.web",
        repo: "TeX-Live/texlive-source",
        git_ref: "trunk",
        path: "texk/web2c/tex.web",
        kind: CiteKind::Web,
    },
    CiteSource {
        name: "etex.ch",
        repo: "TeX-Live/texlive-source",
        git_ref: "trunk",
        path: "texk/web2c/etexdir/etex.ch",
        kind: CiteKind::Ident,
    },
    CiteSource { name: "expl3-code", repo: "latex3/latex3", git_ref: "main", path: "l3kernel", kind: CiteKind::Tree },
    CiteSource { name: "latex.ltx", repo: "latex3/latex2e", git_ref: "main", path: "base", kind: CiteKind::Tree },
];

/// A WEB module (what tex.web calls a "section") starts on a line
/// beginning with `@ ` or `@*` (also a bare `@` at end of line or
/// followed by a tab).
fn is_web_module_start(line: &str) -> bool {
    line == "@" || line.starts_with("@*") || line.starts_with("@ ") || line.starts_with("@\t")
}

/// `{module number: 1-based line it starts on}`, numbered from 1 in file order.
fn tex_web_sections(content: &str) -> BTreeMap<u32, u32> {
    let mut sections = BTreeMap::new();
    let mut n = 0u32;
    for (i, line) in content.lines().enumerate() {
        if is_web_module_start(line) {
            n += 1;
            sections.insert(n, i as u32 + 1);
        }
    }
    sections
}

/// The line `identifier` is defined on in a WEB source, preferring an
/// actual declaration (`function`/`procedure identifier`, `@d identifier=`,
/// `@!identifier:`) to an incidental mention; `None` if it does not appear
/// at all.
fn find_identifier_line(content: &str, identifier: &str) -> Option<u32> {
    let def = Regex::new(&format!(
        r"^\s*(?:(?:function|procedure)\s+{ident}\b|@d\s+{ident}\s*=|@!{ident}\s*:)",
        ident = regex::escape(identifier)
    ))
    .expect("valid regex");
    let any = Regex::new(&format!(r"\b{}\b", regex::escape(identifier))).expect("valid regex");
    let mut fallback = None;
    for (i, line) in content.lines().enumerate() {
        if def.is_match(line) {
            return Some(i as u32 + 1);
        }
        if fallback.is_none() && any.is_match(line) {
            fallback = Some(i as u32 + 1);
        }
    }
    fallback
}

/// `curl`s `url`, failing on a non-2xx response or a transport error. The
/// only network access in this binary; everything else in `satex-doc` (and
/// the `satex` binary it drives) works offline.
fn curl(url: &str) -> Result<String, String> {
    let mut cmd = Command::new("curl");
    cmd.args(["-sSL", "--max-time", "30", "--fail"]);
    if url.starts_with("https://api.github.com/")
        && let Some(token) = std::env::var("GITHUB_TOKEN").ok().filter(|t| !t.is_empty())
    {
        cmd.args(["-H", &format!("Authorization: Bearer {token}")]);
    }
    cmd.arg(url);
    let out = cmd.output().map_err(|e| format!("curl {url}: {e}"))?;
    if !out.status.success() {
        return Err(format!("curl {url}: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn github_commit_sha(repo: &str, git_ref: &str) -> Result<String, String> {
    let url = format!("https://api.github.com/repos/{repo}/commits/{git_ref}");
    let body = curl(&url)?;
    let json: serde_json::Value = serde_json::from_str(&body).map_err(|e| format!("{url}: {e}"))?;
    json["sha"].as_str().map(str::to_string).ok_or_else(|| format!("{url}: response had no `sha`"))
}

/// Fetches and caches each [`CiteSource`]'s current commit and content, so
/// resolving many citations against the same source hits the network once.
#[derive(Default)]
struct CitationResolver {
    shas: HashMap<String, String>,
    contents: HashMap<String, String>,
    sections: Option<BTreeMap<u32, u32>>,
}

impl CitationResolver {
    fn source(name: &str) -> Result<&'static CiteSource, String> {
        CITE_SOURCES.iter().find(|s| s.name == name).ok_or_else(|| format!("unknown citation source `{name}`"))
    }

    /// Caches `f()`'s result in `map` under `key`, so a repeated lookup skips
    /// the network; shared by [`Self::sha`] and [`Self::content`].
    fn cached<'a>(
        map: &'a mut HashMap<String, String>,
        key: &str,
        f: impl FnOnce() -> Result<String, String>,
    ) -> Result<&'a str, String> {
        if !map.contains_key(key) {
            map.insert(key.to_string(), f()?);
        }
        Ok(&map[key])
    }

    fn sha(&mut self, name: &str) -> Result<String, String> {
        let src = Self::source(name)?;
        Self::cached(&mut self.shas, name, || github_commit_sha(src.repo, src.git_ref)).map(str::to_string)
    }

    fn content(&mut self, name: &str) -> Result<&str, String> {
        let sha = self.sha(name)?;
        let src = Self::source(name)?;
        Self::cached(&mut self.contents, name, || {
            curl(&format!("https://raw.githubusercontent.com/{}/{sha}/{}", src.repo, src.path))
        })
    }

    fn sections(&mut self) -> Result<&BTreeMap<u32, u32>, String> {
        if self.sections.is_none() {
            let sections = tex_web_sections(self.content("tex.web")?);
            self.sections = Some(sections);
        }
        Ok(self.sections.as_ref().expect("just set"))
    }

    /// `name`'s GitHub URL at its current commit: a `blob` link to its file,
    /// or (for a [`CiteKind::Tree`] source) a `tree` link to its directory.
    fn source_url(&mut self, name: &str, tree: bool) -> Result<String, String> {
        let sha = self.sha(name)?;
        let src = Self::source(name)?;
        Ok(format!("https://github.com/{}/{}/{sha}/{}", src.repo, if tree { "tree" } else { "blob" }, src.path))
    }

    /// `ref_id` is `tw-N`, `ech-<identifier>`, or one of [`CITE_SOURCES`]'
    /// own names (the bare, whole-document form).
    fn resolve(&mut self, ref_id: &str) -> Result<String, String> {
        if let Some(rest) = ref_id.strip_prefix("tw-") {
            let n: u32 = rest.parse().map_err(|_| format!("bad citation id `{ref_id}`"))?;
            let line = *self
                .sections()?
                .get(&n)
                .ok_or_else(|| format!("tex.web § {n}: no such module at the current upstream commit"))?;
            return Ok(format!("{}#L{line}", self.source_url("tex.web", false)?));
        }
        if let Some(identifier) = ref_id.strip_prefix("ech-") {
            let line = find_identifier_line(self.content("etex.ch")?, identifier).ok_or_else(|| {
                format!("etex.ch: identifier `{identifier}` not found at the current upstream commit")
            })?;
            return Ok(format!("{}#L{line}", self.source_url("etex.ch", false)?));
        }
        let src = Self::source(ref_id)?;
        self.source_url(ref_id, src.kind == CiteKind::Tree)
    }
}

static REF_ID_RE: OnceLock<Regex> = OnceLock::new();
static DEF_LINE_RE: OnceLock<Regex> = OnceLock::new();

fn ref_id_re() -> &'static Regex {
    REF_ID_RE.get_or_init(|| {
        let names = CITE_SOURCES.iter().map(|s| regex::escape(s.name)).collect::<Vec<_>>().join("|");
        Regex::new(&format!(r"\]\[(tw-\d+|ech-[A-Za-z_][A-Za-z0-9_]*|{names})\]")).expect("valid regex")
    })
}

fn def_line_re() -> &'static Regex {
    DEF_LINE_RE.get_or_init(|| Regex::new(r"(?m)^\[([A-Za-z0-9_.-]+)\]:[ \t]*(\S+)[ \t]*$").expect("valid regex"))
}

/// Re-resolves every `[tw-N]`/`[ech-<identifier>]`/named-source citation
/// used in `path` against the current upstream commit, and rewrites (or,
/// with `write: false`, just diffs) that file's `[id]: url` definitions.
/// Returns whether anything would change; fails outright if any citation
/// used in the file can no longer be resolved at all.
fn resolve_file_citations(path: &str, resolver: &mut CitationResolver, write: bool) -> Result<bool, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let mut used: Vec<String> = ref_id_re().captures_iter(&text).map(|c| c[1].to_string()).collect();
    used.sort();
    used.dedup();
    let mut new_urls: HashMap<String, String> = HashMap::new();
    for ref_id in &used {
        let url = resolver.resolve(ref_id).map_err(|e| format!("{path}: {e}"))?;
        new_urls.insert(ref_id.clone(), url);
    }
    let new_text = def_line_re()
        .replace_all(&text, |caps: &regex::Captures| match new_urls.get(&caps[1]) {
            Some(url) => format!("[{}]: {url}", &caps[1]),
            None => caps[0].to_string(),
        })
        .into_owned();
    let changed = if write { new_text != text } else { unpinned(&new_text) != unpinned(&text) };
    if write && changed {
        fs::write(path, &new_text).map_err(|e| format!("{path}: {e}"))?;
    }
    Ok(changed)
}

/// `text` without the commits its links are pinned to. A link at an older commit stays right, so
/// `--check-citations` asks only whether a cited place moved, not whether upstream has a new commit.
fn unpinned(text: &str) -> String {
    static COMMIT: OnceLock<Regex> = OnceLock::new();
    COMMIT.get_or_init(|| Regex::new(r"\b[0-9a-f]{40}\b").expect("valid regex")).replace_all(text, "").into_owned()
}

/// The tex.web module -> line table `src/linter/mod.rs` and this binary
/// embed with `include_str!`, so a normal `satex` build and a normal
/// `satex-doc` run need no network access: only `--refresh-citations`
/// (writing it) and `--check-citations` (verifying it is not stale) fetch
/// tex.web itself.
const TEX_WEB_SECTIONS_TSV: &str = "doc/src/tex-web-sections.tsv";
const TEX_WEB_SHA_TXT: &str = "doc/src/tex-web-sha.txt";
/// Hand-written files (not rendered from a `doc/src/**/*.md.in` template)
/// that carry their own `[tw-N]:`/`[ech-<identifier>]:` citations.
const HAND_WRITTEN_CITATION_FILES: &[&str] = &["SEMANTICS.md"];

fn refresh_citations(check_only: bool) -> Result<(), String> {
    let mut resolver = CitationResolver::default();
    let sections = resolver.sections()?.clone();
    let sha = resolver.sha("tex.web")?;
    let mut tsv = String::new();
    for (n, line) in &sections {
        let _ = writeln!(tsv, "{n}\t{line}");
    }
    let sha_txt = format!("{sha}\n");

    let stale = fs::read_to_string(TEX_WEB_SECTIONS_TSV).unwrap_or_default() != tsv
        || !check_only && fs::read_to_string(TEX_WEB_SHA_TXT).unwrap_or_default() != sha_txt;
    const RERUN: &str = "run `cargo run --features doc --bin satex-doc -- --refresh-citations`";
    if check_only && stale {
        return Err(format!(
            "{TEX_WEB_SECTIONS_TSV} is stale: modules moved in the current upstream commit ({sha}). {RERUN}"
        ));
    } else if stale {
        fs::write(TEX_WEB_SECTIONS_TSV, &tsv).map_err(|e| format!("{TEX_WEB_SECTIONS_TSV}: {e}"))?;
        fs::write(TEX_WEB_SHA_TXT, &sha_txt).map_err(|e| format!("{TEX_WEB_SHA_TXT}: {e}"))?;
        println!("wrote {TEX_WEB_SECTIONS_TSV}, {TEX_WEB_SHA_TXT} (tex.web trunk {sha}, {} modules)", sections.len());
    }

    let mut any_changed = false;
    for path in HAND_WRITTEN_CITATION_FILES {
        let changed = resolve_file_citations(path, &mut resolver, !check_only)?;
        any_changed |= changed;
        if check_only && changed {
            return Err(format!("{path}: citations resolve differently against the current upstream commit. {RERUN}"));
        }
        if !check_only && changed {
            println!("updated {path}");
        }
    }

    if check_only {
        println!("citations up to date with the current upstream commit");
    } else if !stale && !any_changed {
        println!("up to date");
    }
    Ok(())
}

/// Replace every `{{directive}}` in `template` with its expansion, passing
/// everything else through unchanged.
/// The `{{...}}` directives of `template`, in order.
fn directives(template: &str) -> Vec<&str> {
    template.split("{{").skip(1).filter_map(|d| d.split_once("}}")).map(|(d, _)| d.trim()).collect()
}

/// Every distinct directive expanded, several at once: each is a separate
/// `satex` or `pdflatex` run. `satex cache` reports what the others stored,
/// so those go last. SATEX_DOC_JOBS caps the runs at once, else a core and
/// 2 GB of the free memory each.
fn expand_all(mut todo: Vec<&str>) -> HashMap<&str, Result<String, String>> {
    let mut seen = HashSet::new();
    todo.retain(|d| seen.insert(*d));
    let jobs = std::env::var("SATEX_DOC_JOBS").ok().and_then(|j| j.parse().ok()).unwrap_or_else(|| {
        let free = fs::read_to_string("/proc/meminfo").ok().and_then(|m| {
            m.lines().find_map(|l| l.strip_prefix("MemAvailable:")?.trim().strip_suffix(" kB")?.parse::<usize>().ok())
        });
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        free.map_or(cores, |kb| cores.min(kb >> 21).max(1))
    });
    let (total, start, done) = (todo.len(), Instant::now(), AtomicUsize::new(0));
    let (last, first): (Vec<&str>, Vec<&str>) = todo.into_iter().partition(|d| d.contains("satex cache"));
    let mut out = HashMap::new();
    for batch in [first, last] {
        let next = AtomicUsize::new(0);
        let results = Mutex::new(Vec::new());
        std::thread::scope(|s| {
            for _ in 0..jobs.min(batch.len()) {
                s.spawn(|| {
                    while let Some(&d) = batch.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let took = Instant::now();
                        let r = expand(d);
                        let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                        let (t, all) = (took.elapsed().as_secs_f32(), start.elapsed().as_secs());
                        eprintln!("satex-doc: [{n}/{total} {}m{:02}s] {t:.1}s {d}", all / 60, all % 60);
                        results.lock().expect("results").push((d, r));
                    }
                });
            }
        });
        out.extend(results.into_inner().expect("results"));
    }
    out
}

/// Marks an example whose table has a row satex computes wrong.
const WRONG: &str = "<!-- satex: wrong -->\n";

fn render(template: &str, expanded: &HashMap<&str, Result<String, String>>) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = template;
    // The wrong examples, by the heading they stand under, for `{{still-wrong}}`.
    let mut wrong: Vec<String> = Vec::new();
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let end = after.find("}}").ok_or("unterminated `{{` directive")?;
        let directive = after[..end].trim();
        // Expansions are built line by line and so end with a trailing
        // newline; trim it so the template's own surrounding blank lines
        // control spacing, rather than adding to it.
        let text = if directive == "still-wrong" { still_wrong(&wrong) } else { expanded[directive].clone()? };
        if text.starts_with(WRONG) {
            let heading = out.lines().rev().find_map(|l| l.strip_prefix("### ")).unwrap_or("this page");
            wrong.push(format!("- [{heading}](#{})", anchor(heading)));
        }
        out.push_str(text.trim_end_matches('\n'));
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    Ok(out)
}

/// The in-page links (`](#x)`) of `page` no heading of it is the anchor of: an index entry without its section.
fn dead_anchors(page: &str) -> Vec<String> {
    let mut code = false;
    let headings: HashSet<String> = page
        .lines()
        .filter(|l| {
            code ^= l.starts_with("```");
            !code
        })
        .filter_map(|l| l.trim_start_matches('#').strip_prefix(' ').filter(|_| l.starts_with('#')))
        .map(satex::linter::cite::anchor)
        .collect();
    let explicit: HashSet<&str> =
        page.match_indices("id=\"").filter_map(|(i, _)| page[i + 4..].split('"').next()).collect();
    let mut dead: Vec<String> = page
        .match_indices("](#")
        .filter_map(|(i, _)| page[i + 3..].split(')').next())
        .filter(|a| !headings.contains(*a) && !explicit.contains(a))
        .map(str::to_string)
        .collect();
    dead.sort();
    dead.dedup();
    dead
}

/// The section on the examples satex gets wrong, nothing while there is none.
fn still_wrong(wrong: &[String]) -> String {
    match wrong {
        [] => String::new(),
        _ => format!("## Where satex is still wrong\n\nThe rows marked ✗ stand under:\n\n{}\n", wrong.join("\n")),
    }
}

fn expand(directive: &str) -> Result<String, String> {
    if directive == "still-wrong" {
        return Ok(String::new());
    }
    if directive == "rules" {
        return rules_table();
    }
    if directive == "early" {
        return early_table();
    }
    if directive == "explanations" {
        return explanations();
    }
    if directive == "chktex" {
        return chktex_table();
    }
    if directive == "queries" {
        return queries_list();
    }
    if directive == "engines" {
        return enum_list(&Engine::ALL.iter().map(|e| e.as_str()).collect::<Vec<_>>());
    }
    if directive == "kernels" {
        return enum_list(&satex::plugins::Kernel::ALL.iter().map(|k| k.as_str()).collect::<Vec<_>>());
    }
    if directive == "outputs" {
        return enum_list(&satex::plugins::output::Output::ALL.iter().map(|o| o.as_str()).collect::<Vec<_>>());
    }
    if directive == "build-systems" {
        return enum_list(&satex::plugins::build::BuildSystem::ALL.iter().map(|b| b.as_str()).collect::<Vec<_>>());
    }
    if directive == "version" {
        return version();
    }
    if directive == "types" {
        return Ok("![The types as a tree, the most general one at the left](img/types.svg)".into());
    }
    if directive == "type-table" {
        return Ok(type_table());
    }
    if directive == "plugin-support" {
        return Ok(plugin_support());
    }
    if directive == "primitives" {
        return primitives_table();
    }
    if directive == "limits" {
        return limits_table();
    }
    if directive == "settings" {
        return Ok(settings_tables());
    }
    if directive == "satex-directives" {
        return Ok(satex_directives());
    }
    if let Some(rest) = directive.strip_prefix("fields:") {
        let (name, key) = rest.trim().split_once(' ').ok_or_else(|| format!("bad directive: {{{{{directive}}}}}"))?;
        return fields_text(name, key.trim());
    }
    if let Some(path) = directive.strip_prefix("example:") {
        return example(path.trim());
    }
    if let Some(path) = directive.strip_prefix("file:") {
        return inline_file(path.trim());
    }
    // `pick:` for a picture, escaped as its labels are; `text:` for a page's own text
    if let Some((rest, escaped)) =
        directive.strip_prefix("pick:").map(|r| (r, true)).or(directive.strip_prefix("text:").map(|r| (r, false)))
    {
        let (pattern, source) = rest.split_once(" :: ").ok_or_else(|| format!("bad directive: {{{{{directive}}}}}"))?;
        return pick(pattern.trim(), source.trim(), escaped);
    }
    if directive == "types-picture" {
        return Ok(types_picture());
    }
    if let Some(file) = directive.strip_prefix("steps:") {
        return steps::film(file.trim());
    }
    if let Some(spec) = directive.strip_prefix("inside:") {
        return steps::inside_of(spec.trim());
    }
    if let Some(spec) = directive.strip_prefix("graph:") {
        return graph_chart(spec.trim());
    }
    if let Some(command) = directive.strip_prefix("run:") {
        return run_command(command.trim(), None);
    }
    if let Some(rest) = directive.strip_prefix("run(") {
        let (count, command) = rest.split_once(')').ok_or_else(|| format!("bad directive: {{{{{directive}}}}}"))?;
        let count: usize = count.trim().parse().map_err(|_| format!("bad line count in: {{{{{directive}}}}}"))?;
        let command = command.trim().strip_prefix(':').ok_or_else(|| format!("bad directive: {{{{{directive}}}}}"))?;
        return run_command(command.trim(), Some(count));
    }
    Err(format!("unknown directive: {{{{{directive}}}}}"))
}

/// `page` without the output of `satex cache`: what this machine's cache holds changes with every document it
/// reads and leaves no page stale.
fn without_cache_state(page: &str) -> String {
    let block = Regex::new(r"(?s)(\$ satex cache\n).*?\n```").expect("valid regex");
    block.replace_all(page, "${1}```").into_owned()
}

/// A `{{run: ...}}` transcript is real `satex` output against this
/// checkout, on this machine, so it genuinely contains this machine's
/// absolute paths: where the checkout sits, `$HOME`, the installation's
/// personal and per-year texmf trees. None of that is the same for another
/// reader, so it is rewritten to something everyone sees alike before it is
/// embedded: the checkout's own path becomes relative, the way the rest of
/// these docs already refer to `samples/paper.tex`; `$HOME` becomes `~`;
/// and a TeX Live year, which would otherwise date the page to whichever
/// installation generated it, becomes `YYYY`. A path that is the same on
/// every installation (`/usr/local/texlive/texmf-local`, with no year) is
/// left alone.
fn redact_paths(line: &str) -> String {
    let mut out = line.to_string();
    // The checkout's own absolute path: strip its prefix so what remains
    // reads the same as every other repo-relative path already in these
    // docs (`samples/paper.tex:12`, not `/home/.../satex/samples/...`).
    if let Ok(cwd) = std::env::current_dir() {
        let prefix = format!("{}/", cwd.display());
        out = out.replace(&prefix, "");
    }
    // Anything still under `$HOME` (a personal texmf tree, a per-user
    // texlive var directory) is this machine's alone.
    if let Some(home) = satex::project::paths::home_dir() {
        let home = home.display().to_string();
        if !home.is_empty() {
            out = out.replace(&home, "~");
        }
    }
    // `/usr/local/texlive/2026/...` and `.texlive2026` both name the year
    // of the installation that generated the page; a reader still sees
    // that there is a versioned texlive tree, just not which year.
    let year = Regex::new(r"(texlive/?)20\d{2}").expect("redact_paths: invalid year regex");
    year.replace_all(&out, "${1}YYYY").into_owned()
}

/// The stdout of `command` (whose first word must be `satex`), run once however many pictures read it.
fn stdout_of(command: &str) -> Result<String, String> {
    static SEEN: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    let seen = SEEN.get_or_init(Mutex::default);
    if let Some(out) = seen.lock().expect("outputs").get(command) {
        return Ok(out.clone());
    }
    let out = run_satex(command)?;
    seen.lock().expect("outputs").insert(command.to_string(), out.clone());
    Ok(out)
}

/// What `command` prints, run anew each time: for an output too big to keep, like a whole trace.
fn run_satex(command: &str) -> Result<String, String> {
    let words = split_words(command);
    let Some(("satex", args)) = words.split_first().map(|(first, args)| (first.as_str(), args)) else {
        return Err(format!("command must start with `satex`: {command}"));
    };
    let output = Command::new(bin()).args(args).output().map_err(|e| format!("running `{command}`: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "`{command}` exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// `text` as the inside of a quoted Mermaid label: Mermaid reads `#`, quotes, angle brackets and `\n` itself.
fn label(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '#' | '"' | '\\' | '<' | '>' | '&' => {
                let _ = write!(out, "#{};", c as u32); // not prose
            }
            c => out.push(c),
        }
    }
    out
}

/// `{{pick: REGEX :: SOURCE}}`: the first capture group of REGEX's first match in SOURCE, runs of spaces as one.
/// A page whose command no longer prints the text fails to generate, so a picture cannot go stale.
fn pick(pattern: &str, source: &str, escaped: bool) -> Result<String, String> {
    let text = match source.strip_prefix("file ") {
        Some(path) => fs::read_to_string(path.trim()).map_err(|e| format!("{path}: {e}"))?,
        None => stdout_of(source)?,
    };
    let re = Regex::new(&format!("(?m){pattern}")).map_err(|e| format!("bad pattern `{pattern}`: {e}"))?;
    let found = re.captures(&text).and_then(|c| c.get(1));
    let found = found.ok_or_else(|| format!("`{pattern}` matches nothing in `{source}`"))?;
    let found = found.as_str().split_whitespace().collect::<Vec<_>>().join(" ");
    Ok(if escaped { label(&found) } else { found })
}

/// `{{graph: FILE LINE:FROM-TO…}}`: what `satex dependencies` has between these pieces of FILE's text, as the
/// lines of a film, from what is written to what reads it. A piece holds every vertex that starts in it.
fn graph_chart(spec: &str) -> Result<String, String> {
    let mut words = spec.split_whitespace();
    let file = words.next().ok_or("graph: no file")?;
    let text = fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
    let pieces = words
        .map(|w| {
            let (line, cols) = w.split_once(':')?;
            let (from, to) = cols.split_once('-')?;
            let (line, from, to): (usize, usize, usize) = (line.parse().ok()?, from.parse().ok()?, to.parse().ok()?);
            let source = text.lines().nth(line.checked_sub(1)?)?.get(from.checked_sub(1)?..to)?;
            Some((line, from, to, source))
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| format!("graph: bad piece in `{spec}`"))?;
    let json: serde_json::Value =
        serde_json::from_str(&stdout_of(&format!("satex dependencies --format json -f {file}"))?)
            .map_err(|e| format!("satex dependencies: {e}"))?;
    let list = |key: &str| json[key].as_array().cloned().unwrap_or_default();
    let mut piece_of: HashMap<u64, usize> = HashMap::new();
    let mut kinds = vec!["out"; pieces.len()];
    for v in list("vertices").iter().filter(|v| v["file"] == file) {
        let (Some(id), Some(line), Some(col)) = (v["id"].as_u64(), v["line"].as_u64(), v["col"].as_u64()) else {
            continue;
        };
        let holds = |p: &(usize, usize, usize, &str)| p.0 as u64 == line && (p.1 as u64..=p.2 as u64).contains(&col);
        let Some(i) = pieces.iter().position(holds) else { continue };
        piece_of.insert(id, i);
        if v["tag"].as_str().is_some_and(|t| t.ends_with("definition")) {
            kinds[i] = "exact";
        }
    }
    let mut edges: BTreeSet<(usize, usize, bool)> = BTreeSet::new();
    for e in list("edges") {
        let end = |key: &str| e[key].as_u64().and_then(|v| piece_of.get(&v)).copied();
        let (Some(reader), Some(written)) = (end("from"), end("to")) else { continue };
        for t in e["types"].as_array().into_iter().flatten().filter_map(|t| t.as_str()) {
            match t {
                "reads" if reader != written => _ = edges.insert((written, reader, false)),
                "control-dependency" if reader != written => {
                    kinds[written] = "open";
                    edges.insert((written, reader, true));
                }
                _ => {}
            }
        }
    }
    let mut out = String::new();
    for (i, (line, _, _, source)) in pieces.iter().enumerate() {
        let (word, open) = match kinds[i] {
            "exact" => ("def", ""),
            "open" => ("use", " | open"),
            _ => ("use", ""),
        };
        let _ = writeln!(out, "{word} n{i} {line} {}{open}", label(source.trim())); // not prose
    }
    for (from, to, test) in &edges {
        let _ = writeln!(out, "edge n{from} n{to}{}", if *test { " if" } else { "" }); // not prose
    }
    Ok(out)
}

/// Run `command` (whose first word must be `satex`) with the built binary,
/// and render its stdout as a fenced code block. `limit` caps the number of
/// output lines kept.
fn run_command(command: &str, limit: Option<usize>) -> Result<String, String> {
    let words = split_words(command);
    let (first, args) = words.split_first().ok_or("empty command")?;
    if first != "satex" {
        return Err(format!("command must start with `satex`: {command}"));
    }
    let output = Command::new(bin()).args(args).output().map_err(|e| format!("running `{command}`: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "`{command}` exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    // The settings files above the repository and the user's own are this machine's alone.
    let here = std::env::current_dir().map(|d| d.display().to_string()).unwrap_or_default();
    let elsewhere = |line: &str| {
        line.ends_with("satex.yaml") && Path::new(line.trim()).is_absolute() && !line.trim().starts_with(&here)
    };
    let mut lines: Vec<String> = stdout
        .lines()
        .filter(|line| !elsewhere(line))
        .map(|line| match line.starts_with("satex ") {
            true => line.find(" (").or_else(|| line.find(", built ")).map_or(line, |at| &line[..at]),
            false => line,
        })
        .map(redact_paths)
        .collect();
    let omitted = match limit {
        Some(n) if lines.len() > n => {
            let omitted = lines.len() - n;
            lines.truncate(n);
            Some(omitted)
        }
        _ => None,
    };
    let mut block = String::new();
    let _ = writeln!(block, "```text");
    let _ = writeln!(block, "$ {command}");
    for line in &lines {
        let _ = writeln!(block, "{line}");
    }
    if let Some(omitted) = omitted {
        let _ = writeln!(block, "… {omitted} more line{} omitted", if omitted == 1 { "" } else { "s" });
    }
    let _ = writeln!(block, "```");
    Ok(block)
}

/// Minimal shell-like word splitting: whitespace separated, with single or
/// double quotes grouping a word that itself may contain whitespace. No
/// escaping, which every template command here can do without.
fn split_words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut in_word = false;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' => {
                if in_word {
                    words.push(std::mem::take(&mut current));
                    in_word = false;
                }
            }
            '\'' | '"' => {
                in_word = true;
                for next in chars.by_ref() {
                    if next == c {
                        break;
                    }
                    current.push(next);
                }
            }
            _ => {
                in_word = true;
                current.push(c);
            }
        }
    }
    if in_word {
        words.push(current);
    }
    words
}

fn inline_file(path: &str) -> Result<String, String> {
    let content = fs::read_to_string(path).map_err(|_| format!("missing file: {path}"))?;
    let lang = Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("");
    let mut block = String::new();
    let _ = writeln!(block, "```{lang}");
    block.push_str(&content);
    if !content.ends_with('\n') {
        block.push('\n');
    }
    let _ = writeln!(block, "```");
    Ok(block)
}

/// The name of the file at `path`, without its ending.
fn stem(path: &str) -> Result<&str, String> {
    Path::new(path).file_stem().and_then(|s| s.to_str()).ok_or_else(|| format!("bad path: {path}"))
}

/// The runs of a document that draws random numbers, each with numbers of its own.
const DRAWS: u32 = 24;

/// What pdflatex ships in each of [`DRAWS`] runs, every text once: all a document that draws random numbers can come
/// out as, as far as that many draws show. Kept beside the example like [`typeset_text`]'s.
fn outcomes(path: &str, name: &str, dir: &Path, first: &[String]) -> Vec<Vec<String>> {
    let mut seen = vec![first.to_vec()];
    if !fs::read_to_string(path).is_ok_and(|t| t.contains("\\pdfuniformdeviate")) {
        return seen;
    }
    let kept = Path::new(path).with_extension("outcomes.txt");
    const APART: &str = "\n---\n";
    for seed in 1..=DRAWS {
        let Some(lines) = pdflatex(name, dir, seed) else {
            let old = fs::read_to_string(&kept).unwrap_or_default();
            seen.extend(old.split(APART).map(|run| run.lines().map(String::from).collect()));
            return seen;
        };
        if !seen.contains(&lines) {
            seen.push(lines);
        }
    }
    let _ = fs::write(&kept, seen.iter().map(|r| r.join("\n")).collect::<Vec<_>>().join(APART) + "\n");
    seen
}

/// The texts a computed paragraph stands for, if they can be listed: its choices and nothing else. `marked` sets
/// satex's signs between U+E000 and U+E001.
fn texts_of(marked: &str) -> Option<Vec<String>> {
    // each open choice: the texts before it, those of its finished arms, and those of the arm being read
    let mut open: Vec<(Vec<String>, Vec<String>)> = Vec::new();
    let mut here = vec![String::new()];
    for (i, part) in marked.split('\u{E000}').enumerate() {
        let (sign, text) = if i == 0 { ("", part) } else { part.split_once('\u{E001}')? };
        match sign {
            "" => {}
            "{" => open.push((std::mem::replace(&mut here, vec![String::new()]), Vec::new())),
            "|" => open.last_mut()?.1.append(&mut std::mem::replace(&mut here, vec![String::new()])),
            "}" => {
                let (before, mut arms) = open.pop()?;
                arms.append(&mut here);
                here = before.iter().flat_map(|b| arms.iter().map(move |a| format!("{b}{a}"))).collect();
            }
            _ => return None,
        }
        here.iter_mut().for_each(|t| t.push_str(text));
        if here.len() > 64 {
            return None;
        }
    }
    open.is_empty().then_some(here)
}

/// The first page pdflatex makes of an example, cut to what is on it, as a picture on paper. Without the tools the
/// kept picture stays. Its size in points, for the page that shows it.
fn page_picture(name: &str, dir: &Path) -> Option<(f32, f32)> {
    let kept = format!("doc/wiki/img/page-{name}.svg");
    let run = |command: &str, args: &[&str]| {
        Command::new(command).current_dir(dir).args(args).output().is_ok_and(|o| o.status.success())
    };
    let tex = format!("\\AddToHook{{begindocument}}{{\\pagestyle{{empty}}}}\\pdfsetrandomseed 7 \\input{{{name}.tex}}");
    let (page, cut, svg) = (format!("{name}-page"), format!("{name}-cut.pdf"), format!("{name}-page.svg"));
    // an example with an error of its own still makes a page
    let _ = run("pdflatex", &["-interaction=nonstopmode", &format!("-jobname={page}"), &tex]);
    let drawn = run("pdfcrop", &["--margins", "6", &format!("{page}.pdf"), &cut])
        && run("pdftocairo", &["-svg", "-f", "1", "-l", "1", &cut, &svg]);
    if let Some(text) = drawn.then(|| fs::read_to_string(dir.join(&svg)).ok()).flatten()
        && let Some((head, rest)) = text.split_once("viewBox=").and_then(|(a, b)| Some((a, b.split_once('>')?)))
    {
        let _ = fs::write(
            &kept,
            format!("{head}viewBox={}>\n<rect width=\"100%\" height=\"100%\" fill=\"#fff\"/>{}", rest.0, rest.1),
        ); // not prose
    }
    let text = fs::read_to_string(&kept).ok()?;
    let size = |key: &str| text.split_once(key)?.1.split("pt").next()?.parse().ok();
    Some((size("width=\"")?, size("height=\"")?))
}

/// A document, then one row per paragraph: the text pdflatex ships, the
/// text satex computes, and how they compare. A compact trace follows.
/// Both run on a copy in `target/doc-examples`.
fn example(path: &str) -> Result<String, String> {
    let source = inline_file(path)?;
    let name = stem(path)?;
    let dir = Path::new("target/doc-examples");
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    fs::copy(path, dir.join(format!("{name}.tex"))).map_err(|e| format!("{path}: {e}"))?;
    // Both sides read the same `.aux`: the one kept beside the example, or
    // none. The file a previous build left behind is the next run's input.
    let aux = || {
        let (kept, staged) = (Path::new(path).with_extension("aux"), dir.join(format!("{name}.aux")));
        let _ = if kept.exists() { fs::copy(&kept, &staged).map(drop) } else { fs::remove_file(&staged) };
    };
    aux();
    let shipped = typeset_text(path, name, dir);
    aux();
    let file = format!("{name}.tex");
    let json = |args: &[&str]| -> Vec<serde_json::Value> {
        let args: Vec<&str> =
            args.iter().copied().chain(["-f", &file, "--format", "json", "--set", "limits.seconds=60"]).collect();
        Command::new(bin())
            .current_dir(dir)
            .args(&args)
            .output()
            .ok()
            .and_then(|o| serde_json::from_slice(&o.stdout).ok())
            .unwrap_or_default()
    };
    let rows = json(&["query", "typeset"]);
    let paragraphs: Vec<&serde_json::Value> = rows.iter().filter(|r| r["kind"] == "paragraph").collect();
    let detail = |r: &serde_json::Value| r["detail"].as_str().unwrap_or("").to_string();
    let computed: Vec<(String, bool)> =
        paragraphs.iter().map(|r| (detail(r), r["open"].as_bool().unwrap_or(false))).collect();
    let mark = |v: &str| match v {
        "equal" => "✓",
        "covers" => "⊇",
        _ => "✗",
    };
    // Each shipped paragraph beside the computed ones it pairs with: an open
    // one (on some path it goes on) with those it may go on into.
    let mut pairs: Vec<(String, &[&serde_json::Value])> = satex::queries::query::pair_paragraphs(&computed, &shipped)
        .into_iter()
        .map(|(e, range)| (e, &paragraphs[range]))
        .collect();
    // what else the paragraph comes out as in other runs, and whether satex lists exactly those texts
    let runs = outcomes(path, name, dir, &shipped);
    let start = |c: &[&serde_json::Value]| c.first().map(|r| std::ptr::from_ref(*r));
    let seen = |e: &str, c: &[&serde_json::Value]| {
        let mut all = vec![e.to_string()];
        for run in &runs {
            for (t, range) in satex::queries::query::pair_paragraphs(&computed, run) {
                if start(&paragraphs[range]) == start(c) && !all.contains(&t) {
                    all.push(t);
                }
            }
        }
        all
    };
    let exact = |seen: &[String], c: &[&serde_json::Value]| {
        let marked = c.iter().map(|r| r["marked"].as_str().unwrap_or("")).collect::<Vec<_>>().join(" ");
        let same = |a: &str, b: &str| satex::queries::query::typeset_verdict(a, b) == "equal";
        texts_of(&marked).is_some_and(|all| all.len() > 1 && all.iter().all(|a| seen.iter().any(|b| same(a, b))))
    };
    let joined = |c: &[&serde_json::Value]| c.iter().map(|r| detail(r)).collect::<Vec<_>>().join(" ");
    // An assumption the document's own code made, not one a package made
    // while loading (the clock, for example).
    let assumed: Vec<String> = rows
        .iter()
        .filter(|r| r["kind"] == "assumption" && r["file"] == file.as_str())
        .filter_map(|r| r["detail"].as_str().map(String::from))
        .collect();
    let escape = |l: &str| l.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    // satex's notation (choice, repeat, box, unknown) is bold, text is plain;
    // `¶` where an open paragraph went on into the next.
    let styled = |c: &[&serde_json::Value]| {
        let mut html = String::new();
        for (k, r) in c.iter().enumerate() {
            if k > 0 {
                html.push_str(" <b>¶</b> ");
            }
            let marked = r["marked"].as_str().unwrap_or("");
            for (i, part) in marked.split('\u{E000}').enumerate() {
                match part.split_once('\u{E001}') {
                    Some((notation, text)) if i > 0 => {
                        let _ = write!(html, "<b>{}</b>{}", escape(notation), escape(text));
                    }
                    _ => html.push_str(&escape(part)),
                }
            }
        }
        html
    };
    // A box that is never shipped is not on the page.
    let boxes = Regex::new("⟦[^⟧]*⟧").expect("boxes regex");
    let boxed_only = |c: &str| c.contains('⟦') && boxes.replace_all(c, "").trim().is_empty();
    pairs.retain(|(e, c)| (!e.is_empty() || !joined(c).is_empty()) && !(e.is_empty() && boxed_only(&joined(c))));
    let mut table = String::new();
    let mut worst = "✓";
    let mut wrong = None;
    let mut why: Vec<String> = Vec::new();
    for (e, c) in &pairs {
        let text = joined(c);
        let m = mark(satex::queries::query::typeset_verdict(&text, e));
        let all = seen(e, c);
        let m = if m == "⊇" && exact(&all, c) { "=" } else { m };
        let rank = |m: &str| ["✓", "=", "⊇", "✗"].iter().position(|x| *x == m);
        if rank(m) > rank(worst) {
            worst = m;
        }
        if m == "✗" && wrong.is_none() {
            wrong = Some((e.clone(), text.clone()));
        }
        if m != "✓" {
            for cause in c.iter().flat_map(|r| r["causes"].as_array()).flatten() {
                let (mark, line) = (cause["mark"].as_str().unwrap_or(""), &cause["line"]);
                let test = cause["test"].as_str().unwrap_or("");
                let reads: Vec<String> = cause["reads"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|r| r.as_str())
                    .map(|r| format!("`{r}`"))
                    .collect();
                let parted = cause["parted"].as_str().unwrap_or("");
                why.push(match (test.is_empty(), reads.is_empty()) {
                    _ if !parted.is_empty() => format!("- `{mark}`: l.{line} is set on paths parted at {parted}."),
                    (true, _) => format!("- `{mark}`: l.{line} sets a character the run could not compute."),
                    (false, true) => format!("- `{mark}`: l.{line} `{test}` is undecided."),
                    (false, false) => {
                        format!("- `{mark}`: l.{line} `{test}` is undecided, it reads {}.", reads.join(", "))
                    }
                });
            }
        }
        let _ = writeln!(
            table,
            "<tr><td>{m}</td><td><code>{}</code></td><td><code>{}</code></td></tr>",
            match all.len() {
                1 => escape(e),
                n => {
                    let more = if n > 6 { format!("</code> and {} more<code>", n - 6) } else { String::new() };
                    let some = all.iter().take(6).map(|t| if t.is_empty() { "(nothing)".into() } else { escape(t) });
                    some.collect::<Vec<_>>().join("</code> or <code>") + &more
                }
            },
            styled(c)
        );
    }
    // Equal text stands once. A table of two equal columns says nothing more.
    let (kind, verdict) = match worst {
        "✓" => {
            let text: Vec<String> = pairs
                .iter()
                .map(|(e, _)| format!("<code>{}</code>", escape(e)))
                .filter(|t| t != "<code></code>")
                .collect();
            let text = if text.is_empty() { "no text".to_string() } else { text.join(" ¶ ") };
            ("equal", format!("<p>✓ pdflatex and SaTeX agree: {text}</p>\n"))
        }
        m => {
            let (kind, says) = match m {
                "=" => ("equal", "SaTeX lists exactly the texts pdflatex typesets in runs with other random numbers"),
                "⊇" => ("covers", "SaTeX's result covers what pdflatex typesets, and more"),
                _ => ("wrong", "SaTeX's result differs, a bug"),
            };
            let head = "<tr><th></th><th>pdflatex</th><th>SaTeX</th></tr>";
            (kind, format!("<p>{m} {says}:</p>\n<table>{head}\n{table}</table>\n"))
        }
    };
    let assumes = match assumed.is_empty() {
        true => String::new(),
        false => format!("<p>It assumes {}.</p>\n", escape(&assumed.join(", "))),
    };
    why.truncate(5);
    let page = page_picture(name, dir).map_or(String::new(), |(w, _)| {
        let width = (w * 1.6).round();
        format!("<p><img class=\"page\" src=\"img/page-{name}.svg\" width=\"{width}\" alt=\"The page pdflatex makes\"></p>\n") // not prose
    });
    let mut out = format!("<div class=\"ran-both agree-{kind}\">\n\n{source}\n{verdict}{page}{assumes}\n");
    if wrong.is_some() {
        out.insert_str(0, WRONG);
    }
    if let Some((e, c)) = wrong {
        let _ = writeln!(out, "pdflatex ships `{e}` where satex computes `{c}`.\n");
    }
    if !why.is_empty() {
        let _ =
            writeln!(out, "{}\n\n{}\n", if worst == "=" { "What the run decides:" } else { "Why:" }, why.join("\n"));
    }
    // The commands a reader can run, with their text output verbatim.
    let text = |args: &[&str]| -> (String, String) {
        let args: Vec<&str> = args.iter().copied().chain(["-f", &file, "--set", "limits.seconds=60"]).collect();
        let output = Command::new(bin()).current_dir(dir).args(&args).output().expect("satex runs");
        // A command that fails must break the build, never show up as an empty block.
        assert!(output.status.success(), "satex {}: {}", args.join(" "), String::from_utf8_lossy(&output.stderr));
        let stdout = output.stdout;
        let shown = String::from_utf8_lossy(&stdout).lines().map(redact_paths).collect::<Vec<_>>().join("\n");
        (format!("satex {}", args.join(" ")), shown)
    };
    let _ = writeln!(
        out,
        "<details><summary>Step through the run</summary>\n\n<img src=\"img/steps-{name}.svg\" alt=\"The run step by step\">\n\n</details>\n"
    ); // not prose
    out.push_str("<details><summary>What ran, and what SaTeX computed</summary>\n\n```sh\n");
    for args in [&["trace", "--format", "compact"][..], &["query", "typeset"]] {
        let (command, shown) = text(args);
        let shown = if shown.trim().is_empty() { "(no output)" } else { &shown };
        let _ = writeln!(out, "$ {command}\n{shown}"); // not prose
    }
    out.push_str("```\n\n</details>\n\n</div>\n");
    Ok(out)
}

/// The text one pdflatex run ships out from `path`, one entry per
/// paragraph, read from the boxes `\tracingoutput` writes to the log, so
/// characters are the font's char codes, not glyph names. Kept beside the
/// example as `<name>.pdflatex.txt`: without pdflatex the kept text is
/// used, so the docs build anywhere.
fn typeset_text(path: &str, name: &str, dir: &Path) -> Vec<String> {
    let kept = Path::new(path).with_extension("pdflatex.txt");
    let Some(lines) = pdflatex(name, dir, 7) else {
        return match fs::read_to_string(&kept) {
            Ok(k) => k.lines().map(String::from).collect(),
            Err(_) => vec!["(pdflatex output not available)".into()],
        };
    };
    let _ = fs::write(&kept, lines.join("\n") + "\n");
    lines
}

/// The paragraphs one run of pdflatex ships with these random numbers.
fn pdflatex(name: &str, dir: &Path, seed: u32) -> Option<Vec<String>> {
    let tex = format!(
        "\\showboxdepth=\\maxdimen \\showboxbreadth=\\maxdimen \\tracingoutput=1 \\tracingonline=0 \\pdfsetrandomseed {seed} \\input{{{name}.tex}}"
    );
    let ran = Command::new("pdflatex")
        .current_dir(dir)
        .env("max_print_line", "100000")
        .args(["-interaction=nonstopmode", &tex])
        .output()
        .is_ok();
    let log = ran.then(|| fs::read_to_string(dir.join(format!("{name}.log"))).ok()).flatten();
    let log = log.filter(|l| l.contains("Completed box being shipped out"))?;
    let mut lines: Vec<String> =
        shipped(&log).into_iter().filter(|l| !l.is_empty() && !l.chars().all(|c| c.is_ascii_digit())).collect();
    if lines.is_empty() {
        lines.push("(no text)".into());
    }
    Some(lines)
}

/// One node of a shipped box as the log shows it: its nesting depth and
/// what follows the dots. Box dimensions stay in `item` for a later reader.
fn box_nodes(log: &str) -> Vec<(usize, &str)> {
    let mut nodes = Vec::new();
    let mut inside = false;
    for line in log.lines() {
        if line.starts_with("Completed box being shipped out") {
            inside = true;
            continue;
        }
        if !inside {
            continue;
        }
        let item = line.trim_start_matches('.');
        if !item.starts_with('\\') {
            inside = !line.is_empty() && line.starts_with('.');
            continue;
        }
        nodes.push((line.len() - item.len(), item));
    }
    nodes
}

/// The text of shipped boxes, one entry per paragraph: characters by char
/// code (`^^` notation decoded, ligatures as their characters), interword
/// glue as a space, `\parskip` and each part of the page as a break.
fn shipped(log: &str) -> Vec<String> {
    let mut paragraphs = vec![String::new()];
    // The depth of the line being read, and of the last line read.
    let (mut line, mut last_line) = (None::<usize>, None::<usize>);
    for (depth, item) in box_nodes(log) {
        let (head, rest) = item.split_once(' ').unwrap_or((item, ""));
        let starts_line = head.starts_with("\\hbox") && line.is_none_or(|d| depth <= d);
        if line.is_some_and(|d| depth <= d) && !starts_line {
            line = None;
        }
        if depth == 0 || head == "\\glue(\\parskip)" || (starts_line && last_line.is_some_and(|d| depth < d)) {
            paragraphs.push(String::new());
        }
        let last = paragraphs.last_mut().expect("one paragraph");
        if starts_line {
            (line, last_line) = (Some(depth), Some(depth));
            if !last.is_empty() && !last.ends_with(' ') {
                last.push(' ');
            }
        } else if head == "\\glue" || head == "\\glue(\\spaceskip)" || head == "\\glue(\\xspaceskip)" {
            if !last.ends_with(' ') {
                last.push(' ');
            }
        } else if head.contains('/') && !rest.is_empty() {
            match rest.split_once(" (ligature ") {
                Some((_, lig)) => last.push_str(lig.trim_end_matches(')')),
                None => last.push_str(&caret_decode(rest)),
            }
        }
    }
    paragraphs.into_iter().map(|p| p.trim().to_string()).collect()
}

/// TeX's `^^` notation: `^^3e` or `^^M` back to the character.
fn caret_decode(s: &str) -> String {
    let b = s.as_bytes();
    if b.len() == 4 && s.starts_with("^^") && b[2..].iter().all(u8::is_ascii_hexdigit) {
        return u8::from_str_radix(&s[2..], 16).map_or(s.to_string(), |c| char::from(c).to_string());
    }
    if b.len() == 3 && s.starts_with("^^") {
        return char::from(b[2] ^ 0x40).to_string();
    }
    s.to_string()
}

/// The chktex warnings each rule follows, from `--chktex`.
fn chktex_origins() -> Result<std::collections::BTreeMap<String, Vec<String>>, String> {
    let mut chktex: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for row in lint_json(&["--chktex", "--format", "json"])? {
        for code in row["rules"].as_str().unwrap_or("").split(", ").filter(|c| !c.is_empty()) {
            chktex.entry(code.to_string()).or_default().push(row["warning"].to_string());
        }
    }
    Ok(chktex)
}

/// A rule's badges: its default severity as a shape (and its title), its
/// category, its quick-fix kinds and the chktex warnings it follows. `wide`
/// also spells the severity out, for a rule's own section.
fn badges(
    rule: &serde_json::Value,
    chktex: &std::collections::BTreeMap<String, Vec<String>>,
    wide: bool,
) -> [String; 4] {
    let [code, category, severity] = ["code", "category", "severity"].map(|k| rule[k].as_str().unwrap_or(""));
    let shape = match severity {
        "error" => "◆",
        "warning" => "▲",
        _ => "●",
    };
    // The site draws the shape itself (`.sev::before`), so a wide badge
    // spells the severity only. A table cell keeps its shape for the wiki.
    let label = if wide { format!("default: {severity}") } else { shape.to_string() };
    let origin = chktex.get(code).map_or("—".into(), |n| {
        format!(
            "<a class=\"from\" href=\"Chktex-Coverage\" title=\"follows chktex warning {}\">chktex {}</a>",
            n.join(", "),
            n.join(", ")
        )
    });
    let engines: Vec<&str> = rule["engines"].as_array().into_iter().flatten().filter_map(|e| e.as_str()).collect();
    let engine = match engines.is_empty() {
        true => "—".to_string(),
        false => format!("<span class=\"eng\" title=\"only under {0}\">{0}</span>", engines.join(", ")),
    };
    [
        format!(
            "<span class=\"sev sev-{severity}\" title=\"default: {severity}\">{label}</span> <span class=\"cat cat-{category}\">{category}</span>"
        ),
        engine,
        fix_kinds(rule).unwrap_or_else(|| "—".into()),
        origin,
    ]
}

/// The rule list as a table, every code linked to its own section below.
/// Severity reads as a shape (and its title), not only as a color.
fn rules_table() -> Result<String, String> {
    let chktex = chktex_origins()?;
    let mut out = String::from(
        "| no. | code | kind | engine | quick fix | summary | since | origin |\n| --- | --- | --- | --- | --- | --- | --- | --- |\n",
    );
    for rule in lint_json(&["--rules", "--format", "json"])? {
        let [number, code, summary] = ["number", "code", "message"].map(|k| rule[k].as_str().unwrap_or(""));
        let [kind, engine, fixes, origin] = badges(&rule, &chktex, false);
        let since = rule["since"].as_str().unwrap_or("");
        let _ = writeln!(
            out,
            "| {number} | [`{code}`](#{code}) | {kind} | {engine} | {fixes} | {summary} | {since} | {origin} |"
        );
    }
    Ok(out)
}

/// The rules that run early, by the facts they need ([`satex::linter::Needs`]).
fn early_table() -> Result<String, String> {
    let mut out = String::from("| needs | rules |\n| --- | --- |\n");
    let rules = lint_json(&["--rules", "--format", "json"])?;
    for needs in ["text", "names", "keys"] {
        let codes: Vec<String> = (rules.iter().filter(|r| r["needs"] == needs))
            .map(|r| format!("[`{0}`](#{0})", r["code"].as_str().unwrap_or("")))
            .collect();
        let _ = writeln!(out, "| {needs} | {} |", codes.join(", "));
    }
    Ok(out)
}

/// The rule's quick-fix kinds as badges, `None` when it has none.
fn fix_kinds(rule: &serde_json::Value) -> Option<String> {
    let kinds: Vec<String> = rule["fixes"]
        .as_array()?
        .iter()
        .filter_map(|k| k.as_str())
        .map(|k| {
            let (short, about) = match k {
                "safe" => ("S", "safe: the fix keeps the document's meaning, --fix applies it"),
                _ => ("U", "unsafe: the fix may change the meaning, only --unsafe-fixes applies it"),
            };
            format!("<span class=\"fix fix-{k}\" title=\"{about}\">{short}</span>")
        })
        .collect();
    (!kinds.is_empty()).then(|| kinds.join(" "))
}

/// The JSON `satex lint ARGS` prints.
fn lint_json(args: &[&str]) -> Result<Vec<serde_json::Value>, String> {
    let output =
        Command::new(bin()).arg("lint").args(args).output().map_err(|e| format!("running `satex lint`: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "`satex lint {}` exited with {}: {}",
            args.join(" "),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    serde_json::from_slice(&output.stdout).map_err(|e| format!("parsing `satex lint {}`: {e}", args.join(" ")))
}

/// `satex lint --explain CODE --format json`: one rule's whole record.
fn explain_json(code: &str) -> Result<serde_json::Value, String> {
    let command = format!("satex lint --explain {code} --format json");
    let output = Command::new(bin())
        .args(["lint", "--explain", code, "--format", "json"])
        .output()
        .map_err(|e| format!("running `{command}`: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "`{command}` exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    serde_json::from_slice(&output.stdout).map_err(|e| format!("parsing `{command}`: {e}"))
}

/// One collapsible group per category, one section per rule inside it. The
/// categories and the rules both come from the binary's own rule list, so a
/// new rule or a new category needs no edit here.
fn explanations() -> Result<String, String> {
    let rules = lint_json(&["--rules", "--format", "json"])?;
    let chktex = chktex_origins()?;
    let mut out = String::new();
    let mut open: Option<String> = None;
    for rule in &rules {
        let category = rule["category"].as_str().unwrap_or("");
        if open.as_deref() != Some(category) {
            if open.is_some() {
                out.push_str("</div>\n\n");
            }
            let count = rules.iter().filter(|r| r["category"].as_str() == Some(category)).count();
            let plural = if count == 1 { "rule" } else { "rules" };
            // every card shows without scripts; the site folds all but the first few
            let _ = writeln!(out, "<div class=\"fold\" id=\"category-{category}\">");
            // markdown inside a block of HTML needs the blank line after it
            let _ = writeln!(out, "<h3 class=\"fold-head\"><b>{category}</b> ({count} {plural})</h3>\n");
            open = Some(category.to_string());
        }
        out.push_str(&explain_section(rule, &chktex)?);
    }
    if open.is_some() {
        out.push_str("</div>\n");
    }
    Ok(out)
}

/// One rule's section: a heading carrying its anchor, the rules table's
/// badges, the summary in bold, the explanation as markdown, and the works
/// it follows. Everything comes from `--explain CODE --format json`, so
/// nothing here is written twice.
fn explain_section(
    listed: &serde_json::Value,
    chktex: &std::collections::BTreeMap<String, Vec<String>>,
) -> Result<String, String> {
    let code = listed["code"].as_str().unwrap_or("");
    let rule = explain_json(code)?;
    let summary = rule["summary"].as_str().unwrap_or("");
    let mut out = String::new();
    let _ = writeln!(out, "### {code}\n");
    let number =
        format!("<code class=\"num\" title=\"rule number\">{}</code>", listed["number"].as_str().unwrap_or(""));
    let badges = badges(listed, chktex, true).into_iter().filter(|b| b != "—");
    let since =
        format!("<span class=\"since\" title=\"first release\">since {}</span>", rule["since"].as_str().unwrap_or(""));
    let shown: Vec<String> = std::iter::once(number).chain(badges).chain(std::iter::once(since)).collect();
    let _ = writeln!(out, "<p class=\"badges\">{}</p>\n", shown.join(" "));
    let _ = writeln!(out, "**{summary}**\n");
    out.push_str(&explanation_markdown(rule["explanation"].as_str().unwrap_or("")));
    let sources: Vec<String> = rule["references"]
        .as_array()
        .map(|refs| {
            refs.iter()
                .map(|r| format!("[{}]({})", r["cite"].as_str().unwrap_or(""), r["url"].as_str().unwrap_or("")))
                .collect()
        })
        .unwrap_or_default();
    if !sources.is_empty() {
        let _ = writeln!(out, "\nSee {}.", sources.join(", "));
    }
    out.push('\n');
    Ok(out)
}

/// A rule's explanation as markdown. The text is already written in it —
/// code spans, links and `*…*` emphasis — but hard-wrapped, so the wraps
/// come out and an indented example becomes a fenced block. Nothing is
/// added to what the rule says.
fn explanation_markdown(text: &str) -> String {
    let mut out = String::new();
    for block in text.split("\n\n") {
        let block = block.trim_matches('\n');
        if block.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        if block.lines().all(|line| line.trim().is_empty() || line.starts_with("    ")) {
            let body: Vec<&str> = block.lines().map(|line| line.strip_prefix("    ").unwrap_or(line)).collect();
            let _ = writeln!(out, "```{}", fence_language(&body));
            for line in &body {
                let _ = writeln!(out, "{line}");
            }
            let _ = writeln!(out, "```");
        } else {
            let _ = writeln!(out, "{}", unwrap_paragraph(block));
        }
    }
    out
}

/// What an indented example is written in: `latex` once a control sequence
/// appears in it, plain text otherwise.
fn fence_language(body: &[&str]) -> &'static str {
    for line in body {
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\\' && chars.peek().is_some_and(char::is_ascii_alphabetic) {
                return "latex";
            }
        }
    }
    "text"
}

/// One hard-wrapped paragraph as a single line. Runs of spaces collapse,
/// except inside a code span, where a space may be meant.
fn unwrap_paragraph(block: &str) -> String {
    let joined = block.lines().map(str::trim).collect::<Vec<_>>().join(" ");
    let mut out = String::with_capacity(joined.len());
    let mut code = false;
    let mut chars = joined.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '`' {
            code = !code;
        } else if c == ' ' && !code {
            while chars.peek() == Some(&' ') {
                chars.next();
            }
        }
        out.push(c);
    }
    out
}

/// Whether a lint rule fires by default: `satex.yaml`'s own `lint_off`
/// (what a `document` input, the baseline profile, gets), and the other
/// profiles (`package`, `class`, `literate`, `plain`) whose own `lint_off`
/// disagrees with that baseline. A rule several of those turn off but
/// `document` still fires is not fully "on"; a rule `document` itself
/// leaves off is just "off", full stop, regardless of the rest.
struct RuleDefault {
    off_by_default: bool,
    /// Non-`document` profiles that flip the rule the other way from the
    /// `document` baseline: off when `off_by_default` is false, on when it
    /// is true. Empty when every profile agrees with `document`.
    disagreeing_profiles: Vec<&'static str>,
}

/// One [`RuleDefault`] per rule code, computed from `Config::default()`
/// merged with `satex.yaml` and every `profiles.*` overlay applied on top
/// of it in turn ([`satex::project::config::Config::apply_profile`]) — the same
/// merge a real run does — so a rule's on/off state can never drift from
/// what `satex lint` actually does with it.
fn rule_defaults() -> Result<std::collections::HashMap<&'static str, RuleDefault>, String> {
    use satex::project::config::Profile;
    let mut base = satex::Config::default();
    base.merge(Path::new("satex.yaml")).map_err(|e| format!("satex.yaml: {e}"))?;
    let mut off_by_profile: Vec<(Profile, Vec<String>)> = Vec::new();
    for profile in Profile::ALL {
        let mut cfg = base.clone();
        cfg.apply_profile(*profile).map_err(|e| format!("profiles.{}: {e}", profile.as_str()))?;
        off_by_profile.push((*profile, cfg.lint_off));
    }
    let document_off: std::collections::HashSet<&str> = off_by_profile
        .iter()
        .find(|(p, _)| *p == Profile::Document)
        .map(|(_, off)| off.iter().map(String::as_str).collect())
        .unwrap_or_default();

    let mut result = std::collections::HashMap::new();
    for rule in satex::linter::all() {
        let off_by_default = document_off.contains(rule.code);
        let mut disagreeing_profiles = Vec::new();
        for (profile, off) in &off_by_profile {
            if *profile == Profile::Document {
                continue;
            }
            let off_here = off.iter().any(|c| c == rule.code);
            if off_here != off_by_default {
                disagreeing_profiles.push(profile.as_str());
            }
        }
        result.insert(rule.code, RuleDefault { off_by_default, disagreeing_profiles });
    }
    Ok(result)
}

/// `RuleDefault` as one short cell: `no` when `document` itself leaves the
/// rule off, `yes` when every profile agrees it fires, and `yes` plus which
/// profiles turn it back off otherwise — several typographic rules are
/// document-only this way, silent for `package`, `class` and `literate`.
fn satex_default_cell(default: &RuleDefault) -> String {
    if default.off_by_default {
        return "no".to_string();
    }
    if default.disagreeing_profiles.is_empty() {
        return "yes".to_string();
    }
    format!("yes, off for {}", default.disagreeing_profiles.join("/"))
}

/// chktex's warnings against the rules that cover them, and, distinctly
/// from whether chktex itself reports each one (`on`/`off`, chktex's own
/// wording), whether satex's covering rule fires by default (`yes`/`no`,
/// so the two columns are never mistaken for each other at a glance).
fn chktex_table() -> Result<String, String> {
    let rows = lint_json(&["--chktex", "--format", "json"])?;
    let defaults = rule_defaults()?;
    let mut out = String::new();
    out.push_str("| # | chktex reports | chktex enables it | satex rule | satex enables it |\n");
    out.push_str("| --- | --- | --- | --- | --- |\n");
    for row in &rows {
        let number = row["warning"].as_u64().unwrap_or(0);
        let message = row["message"].as_str().unwrap_or("").replace('|', "\\|");
        let default = row["default"].as_str().unwrap_or("");
        let rules = row["rules"].as_str().unwrap_or("");
        let (covered, satex_default) = match rules.is_empty() {
            true => ("—".to_string(), "—".to_string()),
            false => {
                let codes: Vec<&str> = rules.split(", ").collect();
                let covered = codes.iter().map(|c| format!("[`{c}`](Lints#{c})")).collect::<Vec<_>>().join(", ");
                let satex_default = match codes.as_slice() {
                    [code] => defaults.get(code).map_or("?".to_string(), satex_default_cell),
                    codes => codes
                        .iter()
                        .map(|c| format!("`{c}`: {}", defaults.get(c).map_or("?".to_string(), satex_default_cell)))
                        .collect::<Vec<_>>()
                        .join(", "),
                };
                (covered, satex_default)
            }
        };
        let _ = writeln!(out, "| {number} | {message} | {default} | {covered} | {satex_default} |");
    }
    Ok(out)
}

fn queries_list() -> Result<String, String> {
    let output = Command::new(bin())
        .args(["query", "--list", "--format", "json"])
        .output()
        .map_err(|e| format!("running `satex query --list`: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "`satex query --list` exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())?;
    let (mut out, mut last) = (String::new(), String::new());
    for row in rows {
        let group = row["group"].as_str().unwrap_or("");
        if group != last {
            let _ = writeln!(out, "\n**[{group}](#{})**\n", anchor(group));
            last = group.to_string();
        }
        let (name, about) = (row["name"].as_str().unwrap_or(""), row["about"].as_str().unwrap_or(""));
        let since =
            row["since"].as_str().filter(|s| *s != "0.1.0").map(|s| format!(" (since {s})")).unwrap_or_default();
        let _ = writeln!(out, "- [{name}](#{name}): {about}{since}");
    }
    Ok(out)
}

fn version() -> Result<String, String> {
    let output =
        Command::new(bin()).arg("--version").output().map_err(|e| format!("running `satex --version`: {e}"))?;
    if !output.status.success() {
        return Err("`satex --version` failed".to_string());
    }
    let text = String::from_utf8_lossy(&output.stdout);
    // `satex 0.1.0, built …`: the word after the name, without its comma.
    text.split_whitespace()
        .nth(1)
        .map(|word| word.trim_end_matches(',').to_string())
        .ok_or_else(|| "could not parse `satex --version` output".to_string())
}

fn display_primitive(name: &str) -> String {
    match name {
        " " => "`\\ ` (control space)".to_string(),
        _ => format!("`\\{name}`"),
    }
}

/// Every primitive `src/engine/builtins.rs` registers, sectioned by the engine
/// block that adds it, with `builtins::verdict`'s judgment on each. Runs
/// `initial_meanings` in-process, so a renamed or added primitive cannot
/// leave this page stale.
fn primitives_table() -> Result<String, String> {
    let mut it = Interner::default();
    let core_table = builtins::initial_meanings(&mut it, Engine::Tex);
    let pdftex_table = builtins::initial_meanings(&mut it, Engine::PdfTeX);
    let xetex_table = builtins::initial_meanings(&mut it, Engine::XeTeX);
    let luatex_table = builtins::initial_meanings(&mut it, Engine::LuaTeX);

    let prim_map =
        |table: &satex::fixed::HashMap<satex::engine::tex::Sym, Meaning>| -> std::collections::BTreeMap<String, Primitive> {
            table.iter().filter_map(|(s, m)| m.prim().map(|p| (it.name(*s).to_string(), p))).collect()
        };
    let pdftex_all = prim_map(&pdftex_table);
    // Knuth's `tex` has no eTeX; its primitives are listed with TeX82's,
    // as every other engine has them.
    let mut core = prim_map(&core_table);
    core.extend(
        pdftex_all
            .iter()
            .filter(|(n, _)| builtins::ETEX_PRIMITIVES.contains(&n.as_str()))
            .map(|(n, p)| (n.clone(), *p)),
    );
    let xetex_all = prim_map(&xetex_table);
    let luatex_all = prim_map(&luatex_table);

    // Each primitive is listed once, under the earliest engine that adds it:
    // pdfTeX's own extensions, then what XeTeX adds on top, then LuaTeX's
    // rest — the same order `Engine::has_*` layers them in `builtins.rs`.
    let pdftex_extra: std::collections::BTreeMap<String, Primitive> =
        pdftex_all.iter().filter(|(n, _)| !core.contains_key(*n)).map(|(n, p)| (n.clone(), *p)).collect();
    let xetex_extra: std::collections::BTreeMap<String, Primitive> = xetex_all
        .iter()
        .filter(|(n, _)| !core.contains_key(*n) && !pdftex_extra.contains_key(*n))
        .map(|(n, p)| (n.clone(), *p))
        .collect();
    let luatex_extra: std::collections::BTreeMap<String, Primitive> = luatex_all
        .iter()
        .filter(|(n, _)| !core.contains_key(*n) && !pdftex_extra.contains_key(*n) && !xetex_extra.contains_key(*n))
        .map(|(n, p)| (n.clone(), *p))
        .collect();

    let bugs: std::collections::HashMap<&str, &str> = builtins::known_bugs().iter().copied().collect();
    // Link label -> URL, so the same arm is defined once however many rows cite it.
    let mut sites: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    let (mut total, mut modeled) = (0usize, 0usize);
    let mut bug_notes = Vec::new();
    let mut out = String::new();

    let sections: [(&str, &str, &std::collections::BTreeMap<String, Primitive>); 4] = [
        (
            "TeX82 & eTeX",
            "tex.web parts 24-49. eTeX is in every engine but Knuth's `tex` (`Engine::has_etex`), so its primitives are listed with TeX82's, not apart",
            &core,
        ),
        ("pdfTeX extensions", "the pdfTeX manual, \"Primitives\"", &pdftex_extra),
        ("XeTeX extensions", "the XeTeX reference", &xetex_extra),
        ("LuaTeX extensions", "the LuaTeX manual", &luatex_extra),
    ];
    for (heading, source, map) in sections {
        let mut rows = String::new();
        let (mut sound, mut exact) = (0usize, 0usize);
        // primitives modelled alike share a row, at the place of the first
        let mut alike: Vec<(String, Vec<String>)> = Vec::new();
        for (name, p) in map {
            total += 1;
            let display = display_primitive(name);
            if let Some(reason) = bugs.get(name.as_str()) {
                bug_notes.push((name.clone(), (*reason).to_string()));
                let _ = writeln!(rows, "| {display} | known bug | Not modeled soundly, see below |");
                continue;
            }
            let (verdict, detail, site) = builtins::verdict(*p);
            sound += usize::from(verdict != Verdict::Unsupported);
            modeled += usize::from(verdict != Verdict::Unsupported);
            exact += usize::from(verdict == Verdict::Exact);
            let verdict = match verdict {
                Verdict::Exact => "exact",
                Verdict::Approximated => "approximated",
                Verdict::Unsupported => "unsupported + diagnostic",
            };
            let label = source_ref(&site);
            sites.insert(label.clone(), source_url(&site));
            let how = format!("[{verdict}][{label}] | {}", sentence(detail).replace('|', "\\|"));
            match alike.iter_mut().find(|(h, _)| *h == how) {
                Some((_, names)) => names.push(display),
                None => alike.push((how, vec![display])),
            }
        }
        for (how, names) in &alike {
            let _ = writeln!(rows, "| {} | {how} |", names.join(", "));
        }
        let status = match sound == map.len() {
            true => format!("**All modeled**: {} primitives, {exact} of them exactly.", map.len()),
            false => format!(
                "{sound} of {} primitives are modeled, {exact} of them exactly. The others end in a diagnostic.",
                map.len()
            ),
        };
        let _ = writeln!(out, "## {heading}{}\n", if sound == map.len() { " ✓" } else { "" });
        let _ = writeln!(out, "{status} Source: {source}.\n");
        let _ = writeln!(out, "| primitives | fidelity | how |");
        let _ = writeln!(out, "| --- | --- | --- |");
        out.push_str(&rows);
        out.push('\n');
    }

    let _ = match modeled == total {
        true => writeln!(out, "**All {total} primitives are modeled.**"),
        false => writeln!(out, "**{modeled} of {total} primitives are modeled. The others end in a diagnostic.**"),
    };
    if !bug_notes.is_empty() {
        let _ = writeln!(out, "\nKnown bugs, tracked for a fix and not counted above:\n");
        for (name, reason) in &bug_notes {
            let _ = writeln!(out, "- `\\{name}`: {reason}.");
        }
    }
    out.push('\n');
    for (label, url) in &sites {
        let _ = writeln!(out, "[{label}]: {url}");
    }
    Ok(out)
}

/// A table cell as a sentence: no leading article, a capital first letter.
fn sentence(text: &str) -> String {
    let rest = ["a ", "an ", "the "].iter().find_map(|a| text.strip_prefix(a)).unwrap_or(text);
    // a file's name (`tex.web`) and a name like `eTeX` are written as they are, also where a sentence begins
    let named = |word: &str| word.trim_end_matches('.').contains('.') || word.contains(char::is_uppercase);
    if rest.split(' ').next().is_some_and(named) {
        return rest.to_string();
    }
    let mut chars = rest.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

/// The reference-link label for a [`Site`]: the file's stem and the line.
/// Every row citing the same arm shares one label, so the table stays short
/// and the URL is written once.
fn source_ref(site: &Site) -> String {
    let stem = Path::new(site.file).file_stem().map_or("src", |s| s.to_str().unwrap_or("src"));
    format!("{stem}-{}", site.line)
}

/// The GitHub URL of the arm that decides a verdict, from `file!()`/`line!()`
/// and `CARGO_PKG_REPOSITORY`. Pinned to `main`, not to `SATEX_COMMIT`: a
/// commit in the URL would make this page stale the moment it is committed,
/// and `tests/it/docs.rs` compares the checked-in output byte for byte.
fn source_url(site: &Site) -> String {
    let repo = env!("CARGO_PKG_REPOSITORY").trim_end_matches('/');
    let file = site.file.replace('\\', "/");
    format!("{repo}/blob/main/{file}#L{}", site.line)
}

/// The comment directives, from the table their parser reads: each usage
/// line and what it does, then the grammar of every form they name.
fn satex_directives() -> String {
    use satex::analysis::machine::directive::{DIRECTIVES, grammar, usage};
    let mut out = String::new();
    let mut forms: Vec<(String, String)> = Vec::new();
    for (name, _, does) in DIRECTIVES {
        let usage = usage(name).unwrap_or_default();
        let _ = writeln!(out, "* `{usage}`: {does}");
        forms.extend(grammar(&usage).into_iter().filter(|f| !forms.contains(f)).collect::<Vec<_>>());
    }
    out.push('\n');
    for (form, rule) in forms {
        let _ = writeln!(out, "* `⟨{form}⟩` is {rule}.");
    }
    out
}

/// `config::Limits`' precision fields (those that trade precision for a bounded
/// search; the others only stop or pace a run), their default and doc comment.
/// Every row links to the configuration page, so this table only gives the number.
fn limits_table() -> Result<String, String> {
    let source = fs::read_to_string("src/project/config.rs").map_err(|e| format!("src/project/config.rs: {e}"))?;
    let fields = struct_doc_fields(&source, "Limits")?;
    let limits = Limits::default();
    let defaults = serde_json::to_value(&limits).map_err(|e| format!("serializing Limits::default(): {e}"))?;
    let defaults = defaults.as_object().ok_or("Limits did not serialize to a JSON object")?;

    let mut out = String::new();
    let _ = writeln!(out, "| setting | default | what it bounds |");
    let _ = writeln!(out, "| --- | --- | --- |");
    for (name, doc) in fields.into_iter().filter(|(name, _)| Limits::is_precision(name)) {
        // `ByteSize` prints as "4 GiB"; everything else round-trips through JSON.
        let value = match name.as_str() {
            "memory" => limits.memory.to_string(),
            "cache_size" => limits.cache_size.to_string(),
            _ => match defaults.get(&name) {
                Some(serde_json::Value::String(s)) => s.clone(),
                Some(other) => other.to_string(),
                None => "?".to_string(),
            },
        };
        let _ = writeln!(
            out,
            "| [`limits.{name}`](Configuration#configurable-limits-for-the-analysis) | {value} | {} |",
            doc.replace('|', "\\|")
        );
    }
    Ok(out)
}

/// `{{settings}}`: one folded table per section of `satex.yaml`, for a reader who looks one setting up. `limits` and
/// the type plugins have pages of their own.
fn settings_tables() -> String {
    const ELSEWHERE: [&str; 2] = ["limits", "type_plugins"];
    let all = satex::project::config::described();
    let cell = |text: &str| text.replace('|', "\\|").replace('<', "&lt;");
    let row = |key: &str, default: &serde_json::Value, text: &str| {
        let value = default.to_string().replace("\",\"", "\", \"");
        let value = match value.chars().count() > 48 {
            true => format!("{}…", value.chars().take(44).collect::<String>()),
            false => value,
        };
        format!("| `{key}` | `{}` | {} |\n", value.replace('|', "\\|"), cell(text))
    };
    const HEAD: &str = "| Setting | Default | What it does |\n| --- | --- | --- |\n";
    let (mut single, mut sections) = (String::from(HEAD), String::new());
    for (key, default, text) in all.iter().filter(|(key, ..)| !key.contains('.') && !ELSEWHERE.contains(&key.as_str()))
    {
        let inside = format!("{key}.");
        let rows: String = all
            .iter()
            .filter(|(k, ..)| k.starts_with(&inside))
            .filter_map(|(k, d, t)| Some(row(k, d.as_ref()?, t)))
            .collect();
        match default {
            _ if !rows.is_empty() => {
                let _ = write!(
                    sections,
                    "<details><summary><code>{key}</code> {}</summary>\n\n{HEAD}{rows}\n</details>\n\n",
                    cell(text)
                );
            }
            Some(default) => single.push_str(&row(key, default, text)),
            None => {}
        }
    }
    format!("{single}\n{sections}")
}

/// `{{fields: NAME key}}`: each field of `config::NAME` as `` `key.field`
/// (default `…`): doc ``, the default read from `Config::default()` at the
/// dotted `key`.
fn fields_text(name: &str, key: &str) -> Result<String, String> {
    fn strip_nulls(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(map) => {
                map.retain(|_, v| !v.is_null());
                map.values_mut().for_each(strip_nulls);
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(strip_nulls),
            _ => {}
        }
    }
    /// A value the way `satex.yaml` would write it, in flow style.
    fn flow(value: &serde_json::Value) -> String {
        match value {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Array(items) => format!("[{}]", items.iter().map(flow).collect::<Vec<_>>().join(", ")),
            serde_json::Value::Object(map) => {
                format!("{{{}}}", map.iter().map(|(k, v)| format!("{k}: {}", flow(v))).collect::<Vec<_>>().join(", "))
            }
            other => other.to_string(),
        }
    }
    let source = fs::read_to_string("src/project/config.rs").map_err(|e| format!("src/project/config.rs: {e}"))?;
    let mut defaults = serde_json::to_value(satex::project::config::Config::default())
        .map_err(|e| format!("Config::default(): {e}"))?;
    strip_nulls(&mut defaults);
    let block = key
        .split('.')
        .try_fold(&defaults, |v, k| v.get(k))
        .ok_or_else(|| format!("no `{key}` in Config::default()"))?;
    let mut out = String::new();
    for (field, doc) in struct_doc_fields(&source, name)? {
        let value = block.get(&field).map(|v| format!(" (default `{}`)", flow(v))).unwrap_or_default();
        if doc.is_empty() {
            return Err(format!("`{name}::{field}` has no doc comment"));
        }
        let _ = writeln!(out, "`{key}.{field}`{value}: {doc}\n");
    }
    Ok(out.trim_end().to_string())
}

/// The `pub name: Type,` fields of `struct NAME { ... }` in `source`, each
/// with its preceding `///` doc comment joined into one line. A minimal
/// scan over one struct's block, not a Rust parser, good enough for the
/// plain field lists this repo writes.
fn struct_doc_fields(source: &str, name: &str) -> Result<Vec<(String, String)>, String> {
    let start = source.find(&format!("struct {name} {{")).ok_or_else(|| format!("no `struct {name}` in the source"))?;
    let body = &source[start..];
    let end = body.find("\n}").ok_or_else(|| format!("unterminated `struct {name}`"))?;
    let mut fields = Vec::new();
    let mut doc = String::new();
    for line in body[..end].lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("///") {
            if !doc.is_empty() {
                doc.push(' ');
            }
            doc.push_str(rest.trim());
        } else if let Some(rest) = line.strip_prefix("pub ")
            && let Some((field, _)) = rest.split_once(':')
        {
            fields.push((field.trim().to_string(), std::mem::take(&mut doc)));
        } else if !line.starts_with('#') && !line.is_empty() {
            doc.clear();
        }
    }
    Ok(fields)
}

/// Generate a comma-and-or-separated list of enum variants in backticks.
/// For example, `["a", "b", "c"]` becomes `` `a`, `b`, or `c` ``.
fn enum_list(variants: &[&str]) -> Result<String, String> {
    match variants {
        [] => Ok(String::new()),
        [one] => Ok(format!("`{one}`")),
        [first, second] => Ok(format!("`{first}` or `{second}`")),
        [first, middle @ .., last] => {
            let mut out = String::new();
            out.push_str(&format!("`{first}`"));
            for v in middle {
                out.push_str(&format!(", `{v}`"));
            }
            out.push_str(&format!(", or `{last}`"));
            Ok(out)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{label, linkify_citations, pick, stamp_of, without_cache_state};

    /// Intuition: a picture's label is program output inside Mermaid's own syntax. There a `"` ends the label,
    /// `#` starts an entity and `\n` breaks the line, so `\newcount` would lose its first letters. A pattern
    /// that matches nothing fails the page, so a picture never keeps text the program no longer prints.
    #[test]
    fn a_picked_label_is_literal_text_in_mermaid() {
        assert_eq!(label(r#"\newcount #1 "a" <b>"#), "#92;newcount #35;1 #34;a#34; #60;b#62;");
        let example = "file doc/src/wiki/how/example.tex";
        assert_eq!(pick(r"^(\\def\\greet.*)$", example, true).as_deref(), Ok("#92;def#92;greet#35;1{Hello, #35;1!}"));
        assert!(pick("^(absent)$", example, true).is_err());
    }

    /// Intuition: a cache that is warm or holds other packages is the same installation, and leaves no page
    /// stale. Pins a stamp that held "(cached)": the check of the pages skipped itself and passed.
    #[test]
    fn the_state_of_the_cache_is_no_part_of_the_check() {
        let summary = "  installation TeX Live 2026, LaTeX2e 2025-11-01, 6 trees\n  format 7 definitions from /t/texmf-dist/x.ltx";
        assert_eq!(stamp_of(summary), stamp_of(&format!("{summary} (cached)")));
        assert_ne!(stamp_of(summary), stamp_of(&summary.replace('7', "8")));
        let page = |stored| format!("a\n```text\n$ satex cache\n  packages {stored}\n```\nb");
        assert_eq!(without_cache_state(&page(1)), without_cache_state(&page(2)));
        assert_ne!(without_cache_state(&page(1)), without_cache_state(&page(1).replace('b', "c")));
    }

    /// A citation inside a `{{run: ...}}` transcript ("prints `tex.web §
    /// 211` on success") must become a markdown link, exactly like the same
    /// citation would outside a fenced block. No checked-in transcript
    /// happens to contain one today, so this constructs the case directly.
    #[test]
    fn citation_inside_run_fence_is_linked() {
        let markdown = "\
Some prose.

```text
$ satex lint -f samples/paper.tex
warning: see tex.web § 211 for the rule
```
";
        let sha = include_str!("../../doc/src/tex-web-sha.txt").trim();
        let expected = format!(
            "\
Some prose.

```text
$ satex lint -f samples/paper.tex
warning: see [tex.web § 211](https://github.com/TeX-Live/texlive-source/blob/{sha}/texk/web2c/tex.web#L4220) for the rule
```
"
        );
        assert_eq!(linkify_citations(markdown), expected);
    }

    /// A bare `§` after a link that is not tex.web's is still tex.web's
    /// (audit B 17): `[machine.rs](…) … § 1352`.
    #[test]
    fn bare_section_after_other_link_is_tex_web() {
        let got = linkify_citations("See [the code](src/analysis/machine.rs) and § 1352.\n");
        let sha = include_str!("../../doc/src/tex-web-sha.txt").trim();
        assert!(
            got.contains(&format!(
                "[§ 1352](https://github.com/TeX-Live/texlive-source/blob/{sha}/texk/web2c/tex.web#L"
            )),
            "{got}"
        );
    }

    /// A `§` after an ISO standard is the standard's clause, not a tex.web module: the wiki's
    /// graphic-without-alt cited `ISO 14289-1 § 7.3` and linked `§§ 7` and `3` into tex.web.
    #[test]
    fn section_after_iso_standard_stays_plain() {
        let src = "per PDF/UA, ISO 14289-1 § 7.3). Then more.\n";
        assert_eq!(linkify_citations(src), src);
    }

    /// `SEMANTICS § 14` links its heading, a TeXbook chapter the book's
    /// page, which has no anchor per chapter (audit B 18, 52).
    #[test]
    fn semantics_and_texbook_targets() {
        let got = linkify_citations("(SEMANTICS § 14) and The TeXbook, chapter 8 says so.\n");
        assert!(
            got.contains("(https://eagleoutice.github.io/satex-analyzer/SEMANTICS#14-where-satex-is-not-exact)"),
            "{got}"
        );
        assert!(got.contains("[The TeXbook, chapter 8](https://ctan.org/pkg/texbook)"), "{got}");
    }

    /// A citation-looking string inside a fence that is *not* a `{{run:
    /// ...}}` transcript (no `$ satex ...` first line) must pass through
    /// byte for byte: no linking, and the fence markers unchanged.
    #[test]
    fn non_run_fence_is_left_verbatim() {
        let markdown = "\
```yaml
# see tex.web § 211
depp:
  file: DEPENDS.txt
```
";
        let got = linkify_citations(markdown);
        assert_eq!(got, markdown, "a non-run fence must be rendered byte for byte unchanged");
    }
}
