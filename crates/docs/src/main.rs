//! Generates README.md and doc/wiki/*.md from the templates in doc/src by running real
//! `satex` commands and capturing their output, so every shown command really runs.
//!
//! Directives in a `doc/src/**/*.md.in` template:
//!
//!   {{run: CMD}}            Fenced output of CMD; its leading `satex` becomes the built binary.
//!   {{run(10): CMD}}        As `run`, at most 10 output lines, then a count of the rest.
//!   {{file: PATH}}          The file's content in a fenced block.
//!   {{example: PATH}}       The file, beside what pdflatex typesets (seed 7) and what `satex lint` reports.
//!   {{measured: PATH}}      The paragraphs `NAME: VALUE, VALUE` of a file as a table, the first its head: SaTeX's values,
//!                           beside them those pdflatex prints otherwise.
//!   {{still-wrong}}         The examples with a ✗ row, linked by their heading.
//!   {{rules}}               Lint rules table from `satex lint --rules --format json`.
//!   {{queries}}             Query names from `satex query --list`.
//!   {{version}}             Crate version from `satex --version`.
//!   {{crates}}              The crates satex is built from, from the manifests.
//!   {{crate-notes}}         The same as notes on the boxes of `crates.map`.
//!   {{type-table}}          Types from `Ty::all` and `Ty::about`.
//!   {{primitives}}          Every primitive `crates/tex/src/engine/engines` declares, by engine, with its verdict
//!                           and the deciding arm.
//!   {{fields: STRUCT key}}  One paragraph per field of `config::STRUCT`: key, default, doc comment.
//!   {{limits}}              Table of `config::Limits`' fields, defaults and docs.
//!   {{pick: REGEX :: CMD}}  First capture group of REGEX in CMD's stdout (`file PATH`: in that file),
//!                           escaped for a Mermaid label.
//!   {{text: REGEX :: …}}    As `pick`, unescaped, for page text.
//!   {{graph: FILE LINE:FROM-TO…}}, {{steps: FILE}}, {{inside: FILE LINE:COL}}
//!                           What `satex query dependency-graph` has between these pieces, as a Mermaid flowchart.
//!
//! `--check` verifies the output is current without writing, and fails if any file is stale. CI and
//! `crates/docs/tests/pages.rs` use it.
//!
//! `--refresh-citations` and `--check-citations` keep the pinned tex.web, etex.ch, latex2e and expl3
//! links current. A `tex.web § N` or `etex.ch` identifier names a module or identifier, never a line,
//! so it resolves against the live upstream (`trunk`/`main`) into a commit-pinned permalink.
//! `--refresh-citations` writes the cache (`doc/src/tex-web-sections.tsv`, `tex-web-sha.txt`, embedded
//! by `crates/reports/src/linter/mod.rs`) and the `[tw-N]:`/`[ech-<name>]:` definitions in SEMANTICS.md.
//! `--check-citations` (CI) reports drift and fails on citations that no longer resolve or moved.
//! See [`refresh_citations`].

#![forbid(unsafe_code)]

mod film;
mod map;
mod pages;
mod steps;

use satex::util::style::CLEAR_REST;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use regex::Regex;
use satex::engine::builtins::{self, Primitive, Site, Verdict};
use satex::engine::engines::{ETEX, Program, primitives_json};
use satex::engine::tex::{Interner, Meaning};
use satex::linter::cite::{anchor, linkify_citations};
use satex::plugins::Kernel;
use satex::project::config::{Engine, Limits};

use pages::TEMPLATES;

fn main() {
    satex::install();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = if let [flag, path] = &args[..]
        && flag == "--primitives"
    {
        write_primitives(Path::new(path))
    } else if args.iter().any(|a| a == "--refresh-citations") {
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

/// What the site's build reads of the primitives ([`primitives_json`]).
fn write_primitives(path: &Path) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("{}: {e}", path.display());
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(failed)?;
    }
    fs::write(path, primitives_json().to_string()).map_err(failed)
}

/// Each engine with its programs and the format bundle they run on. ConTeXt's programs drive LuaTeX on a bundle of
/// their own.
fn engines_json() -> serde_json::Value {
    let mut rows = Vec::new();
    let mut context = Vec::new();
    for &engine in Engine::ALL {
        let (theirs, ours): (Vec<_>, Vec<_>) =
            engine.def().programs.iter().partition(|program| program.format == Kernel::Context);
        rows.push(engines_row(engine, engine.props().format.bundle, &ours));
        context.extend((!theirs.is_empty()).then(|| engines_row(engine, "context", &theirs)));
    }
    rows.extend(context);
    rows.into()
}

fn engines_row(engine: Engine, kernel: &str, programs: &[&Program]) -> serde_json::Value {
    let names: Vec<&str> = programs.iter().map(|program| program.name).collect();
    serde_json::json!({ "engine": engine.as_str(), "kernel": kernel, "programs": names })
}

/// The binary to run: `SATEX_DOC_BIN`, else the `satex` beside this one. `cargo run -p satex-docs`
/// builds only satex-doc, so [`current`] checks that sibling's source.
fn bin() -> String {
    if let Ok(bin) = std::env::var("SATEX_DOC_BIN") {
        return bin;
    }
    // the satex beside satex-doc, which `current` builds when it is missing or stale
    std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join(format!("satex{}", std::env::consts::EXE_SUFFIX))))
        .map_or_else(|| "satex".to_string(), |bin| bin.display().to_string())
}

/// `satex --version --format json`'s source id.
fn source_id(bin: &str) -> Option<String> {
    let out = Command::new(bin).args(["--version", "--format", "json"]).output().ok()?;
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    Some(json["source"].as_str()?.to_string())
}

/// Ok when `bin` was built from this source. Under cargo (`CARGO` set) it rebuilds the sibling `satex`
/// in the same profile; otherwise it refuses, so no page comes from a stale build.
fn current(bin: &str) -> Result<(), String> {
    const ID: &str = satex::SOURCE_ID;
    if source_id(bin).as_deref() == Some(ID) {
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("no directory of satex-doc")?;
    let (Ok(cargo), None) = (std::env::var("CARGO"), std::env::var_os("SATEX_DOC_BIN")) else {
        return Err(format!(
            "{bin} is built from other source than satex-doc. Rebuild both: `cargo build -p satex-analyzer -p satex-docs`"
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
        .args(["build", "--profile", profile, "-p", "satex-analyzer", "--bin", "satex"])
        .env("CARGO_TARGET_DIR", target)
        .status()
        .map_err(|e| format!("cargo build: {e}"))?;
    match built.success() && source_id(bin).as_deref() == Some(ID) {
        true => Ok(()),
        false => Err(format!("{bin} is still not built from this source")),
    }
}

const SCHEMA: &str = "satex.schema.json";
/// Each program's engine and format bundle, as the playground reads them ([`engines_json`]).
/// Committed, as the site's unit tests read it without a build; `primitives.json` has line numbers and is made by one.
const ENGINES: &str = "doc/site/engines.json";
const REGISTRY: &str = satex::lsp::registry::FILE;
/// Records the installation the checked-in output came from.
const STAMP: &str = "doc/src/.installation";

/// What the sample output depends on besides satex: the kernel and loaded packages, which differ per
/// TeX Live. `satex query summary` reports the first line, the loaded files the rest.
fn installation(bin: &str) -> Result<String, String> {
    let out = Command::new(bin)
        .args(["query", "summary", "--all", "-f", "samples/paper.tex"])
        .output()
        .map_err(|e| format!("running `satex query summary`: {e}"))?;
    stamp_of(&String::from_utf8_lossy(&out.stdout))
}

/// The stamp of the installation that `satex query summary --all` described by `text`.
fn stamp_of(text: &str) -> Result<String, String> {
    let kernel = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("installation "))
        .ok_or("`satex query summary` reported no installation")?;
    // A cache hit says nothing about the installation. Stamping it made the check skip itself on
    // every run but the first.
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

/// The crates read from the manifests, each before those it needs: a table, or as `notes` a line per box of the map.
fn crates(notes: bool) -> Result<String, String> {
    struct Crate {
        name: String,
        folder: String,
        about: String,
        developers: bool,
        uses: BTreeSet<String>,
    }
    let mut manifests = vec![PathBuf::from("Cargo.toml")];
    for entry in fs::read_dir("crates").map_err(|e| format!("crates: {e}"))? {
        manifests.push(entry.map_err(|e| e.to_string())?.path().join("Cargo.toml"));
    }
    let mut all: BTreeMap<String, Crate> = BTreeMap::new();
    for path in manifests {
        let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let table = |head: &str| {
            let lines = text.lines().skip_while(move |l| l.trim() != head).skip(1);
            lines.take_while(|l| !l.starts_with('[')).map(str::to_string).collect::<Vec<_>>()
        };
        let package = table("[package]");
        let field = |key: &str| {
            let line = package.iter().find_map(|l| l.strip_prefix(key)?.trim_start().strip_prefix('='));
            line.map(|v| v.trim().trim_matches('"').to_string()).unwrap_or_default()
        };
        let named = |l: &String| {
            let end = l.find(|c: char| !(c.is_alphanumeric() || c == '-')).unwrap_or(l.len());
            Some(l[..end].to_string()).filter(|n| n.starts_with("satex-"))
        };
        let uses = table("[dependencies]").iter().filter_map(named).collect();
        let krate = Crate {
            name: field("name"),
            folder: path.parent().map(|p| p.display().to_string()).unwrap_or_default(),
            about: field("description"),
            developers: field("publish") == "false",
            uses,
        };
        all.insert(krate.name.clone(), krate);
    }
    // everything a crate is built on
    let mut below: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    fn walk<'a>(all: &'a BTreeMap<String, Crate>, name: &str, out: &mut BTreeSet<&'a str>) {
        for used in all.get(name).iter().flat_map(|c| &c.uses) {
            if out.insert(used) {
                walk(all, used, out);
            }
        }
    }
    for name in all.keys() {
        let mut out = BTreeSet::new();
        walk(&all, name, &mut out);
        below.insert(name, out);
    }
    let mut order: Vec<&Crate> = all.values().collect();
    order.sort_by_key(|c| (c.developers, std::cmp::Reverse(below[c.name.as_str()].len()), &c.name));
    let mut out = String::from(if notes { "" } else { "| Crate | What it is |\n|---|---|\n" });
    for c in &order {
        let developers = if c.developers { " (for developers, not published)" } else { "" };
        let Crate { name, folder, about, .. } = c;
        let _ = if notes {
            writeln!(out, "say {} {about}{developers}", name.trim_start_matches("satex-"))
        } else {
            writeln!(
                out,
                "| [`{name}`](../../{}) | {about}{developers} |",
                if folder.is_empty() { "src" } else { folder }
            )
        };
    }
    Ok(out)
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

/// The type lattice from [`Ty::parent`], general types left. Three or more
/// leaves of one parent and family share a box. `nothing` is omitted.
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
        // A shared box ends its branch, so it may reach over later columns.
        if !t.below.is_empty() {
            out[depth] = out[depth].max(own);
        }
        t.below.iter().for_each(|b| widths(b, depth + 1, out));
    }
    /// Draws the tree from `y`: returns its height, middle and right edge.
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
            esc_text(&about.join("\n")),
            mid - own / 2.0
        ); // not prose
        for (i, l) in t.lines.iter().enumerate() {
            let y = mid - own / 2.0 + 16.0 + i as f32 * ROW;
            let _ = write!(out, "<text x=\"{}\" y=\"{y}\">{}</text>", x + 9.0, esc_text(l)); // not prose
        }
        out.push_str("</g>\n");
        (height, mid, right)
    }
    let root = tree(Ty::Top, &all, &name);
    let (mut columns, mut body) = (Vec::new(), String::new());
    widths(&root, 0, &mut columns);
    let (h, _, w) = draw(&root, 0, 8.0, &columns, &mut body);
    format!(
        "<svg class=\"map types\" viewBox=\"0 0 {} {}\" xmlns=\"http://www.w3.org/2000/svg\" role=\"img\" aria-label=\"The types as a tree: the most general one at the left, each type right of the one above it.\">\n<style>\n\
         .types{{--f-bg:#fff;--f-fg:#1f2328;--f-line:#d0d7de;--f-soft:#565c69}}\n\
         @media(prefers-color-scheme:dark){{.types{{--f-bg:#0d1117;--f-fg:#e6edf3;--f-line:#30363d;--f-soft:#9198a1}}}}\n\
         .types .mp-back{{fill:var(--f-bg)}}.types text{{fill:var(--f-fg);font:12px ui-monospace,SFMono-Regular,Menlo,Consolas,monospace}}.types path{{fill:none;stroke:var(--f-soft);stroke-opacity:.6}}.types g rect{{fill:var(--f-soft);fill-opacity:.08;stroke:var(--f-soft);stroke-opacity:.6}}\n\
         </style>\n<rect class=\"mp-back\" width=\"100%\" height=\"100%\" rx=\"8\"/>\n{body}</svg>\n",
        w + 12.0,
        h + 16.0
    ) // not prose
}

fn run(check: bool) -> Result<(), String> {
    let bin = bin();
    current(&bin)?;
    // A cold cache reports the kernel as interpreted, not cached, changing the text. One warm-up run settles it.
    let _ = Command::new(&bin).args(["cache", "-f", "samples/paper.tex"]).output();
    // Kernel lines, package versions and paths reach the text, so another TeX Live's output says nothing
    // about the checked-in files.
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
    // A failing page keeps its last text; the others are still written.
    let mut failed = Vec::new();
    for ((src, dst), template) in pages.iter().zip(&templates) {
        let rendered =
            render(template, &expanded).and_then(|text| match src.rsplit('/').next().and_then(|f| f.split_once('.')) {
                Some((name, "film")) => film::svg(&text, name),
                Some((_, "map")) => map::svg(&text),
                _ => Ok(linkify_citations(&text)),
            });
        let generated = match rendered {
            Ok(text) => format!("<!-- generated from {src} by satex-doc; do not edit -->\n\n{}", text.trim_start()), // not prose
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
    // the program's own tables the clients' tests import: no client test reads the Rust source
    let jsons = [
        (SCHEMA, satex::project::config::schema(&documented)),
        (REGISTRY, satex::lsp::registry::registry()),
        (ENGINES, engines_json()),
    ];
    for (dst, json) in jsons {
        let text = serde_json::to_string_pretty(&json).map_err(|e| e.to_string())? + "\n";
        if fs::read_to_string(dst).unwrap_or_default() == text {
            continue;
        }
        if check {
            stale.push(dst);
            continue;
        }
        fs::write(dst, &text).map_err(|e| format!("{dst}: {e}"))?;
        written.push(dst);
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

// Citations resolve by name against the upstream commit, never by a hand-typed line number.

/// An upstream source the docs cite: by module number (`tex.web`), by identifier (`etex.ch`), or as a
/// directory (`expl3-code`, `latex.ltx`: many `.dtx` files).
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

/// A WEB module (tex.web's "section") starts on a line beginning with `@ `, `@*`, or a bare `@` at the
/// line's end or before a tab.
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

/// The line `identifier` is declared on in a WEB source (`function`/`procedure`, `@d`, `@!`), not merely
/// mentioned; `None` if absent.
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

/// `curl`s `url`, failing on non-2xx or transport errors. The only network access in this binary: the
/// `satex` binary and `satex-doc` otherwise work offline.
fn curl(url: &str) -> Result<String, String> {
    let mut cmd = Command::new("curl");
    // a server's 5xx passes by itself, a 404 is asked once
    cmd.args(["-sSL", "--max-time", "30", "--retry", "4", "--fail"]);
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

/// Fetches each [`CiteSource`]'s current commit and content once, however many citations use it.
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

    /// Caches `f()` in `map` under `key`; shared by [`Self::sha`] and [`Self::content`].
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

    /// GitHub URL of `name` at its current commit: `blob` for a file, `tree` for a [`CiteKind::Tree`].
    fn source_url(&mut self, name: &str, tree: bool) -> Result<String, String> {
        let sha = self.sha(name)?;
        let src = Self::source(name)?;
        Ok(format!("https://github.com/{}/{}/{sha}/{}", src.repo, if tree { "tree" } else { "blob" }, src.path))
    }

    /// `ref_id` is `tw-N`, `ech-<identifier>`, or a [`CITE_SOURCES`] name (the whole document).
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

/// Re-resolves the citations used in `path` against the current upstream commit, and rewrites (or with
/// `write: false` only diffs) its `[id]: url` definitions. Returns whether anything changed; fails if a
/// citation no longer resolves.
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

/// `text` without its pinned commits: `--check-citations` asks whether a cited place moved, not whether
/// upstream has a newer commit.
fn unpinned(text: &str) -> String {
    static COMMIT: OnceLock<Regex> = OnceLock::new();
    COMMIT.get_or_init(|| Regex::new(r"\b[0-9a-f]{40}\b").expect("valid regex")).replace_all(text, "").into_owned()
}

/// The tex.web module-to-line table, embedded with `include_str!` so builds and runs need no network.
/// Only `--refresh-citations` (writes it) and `--check-citations` (verifies it) fetch tex.web.
const TEX_WEB_SECTIONS_TSV: &str = "doc/src/tex-web-sections.tsv";
const TEX_WEB_SHA_TXT: &str = "doc/src/tex-web-sha.txt";
/// Hand-written files (not templates) with their own `[tw-N]:`/`[ech-<identifier>]:` citations.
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
    const RERUN: &str = "run `cargo run -p satex-docs -- --refresh-citations`";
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

/// The `{{...}}` directives of `template`, in order.
fn directives(template: &str) -> Vec<&str> {
    template.split("{{").skip(1).filter_map(|d| d.split_once("}}")).map(|(d, _)| d.trim()).collect()
}

/// Expands the distinct directives concurrently, each a `satex` or `pdflatex` run. `satex cache` goes last,
/// so it reports what the others stored. `SATEX_DOC_JOBS` caps the runs (default: one per core, 2 GB free each).
fn expand_all(mut todo: Vec<&str>) -> HashMap<&str, Result<String, String>> {
    let mut seen = HashSet::new();
    todo.retain(|d| seen.insert(*d));
    let jobs = std::env::var("SATEX_DOC_JOBS").ok().and_then(|j| j.parse().ok()).unwrap_or_else(|| {
        let free = fs::read_to_string("/proc/meminfo").ok().and_then(|m| {
            m.lines().find_map(|l| l.strip_prefix("MemAvailable:")?.trim().strip_suffix(" kB")?.parse::<usize>().ok())
        });
        let cores = satex::util::cores();
        free.map_or(cores, |kb| cores.min(kb >> 21).max(1))
    });
    let (total, start, done) = (todo.len(), Instant::now(), AtomicUsize::new(0));
    let (last, first): (Vec<&str>, Vec<&str>) = todo.into_iter().partition(|d| d.contains("satex cache"));
    let mut out = HashMap::new();
    // One line rewritten in place on a terminal, a line per tenth in a log; the slowest are named at the end.
    let live = std::io::IsTerminal::is_terminal(&std::io::stderr());
    let slow = Mutex::new(Vec::new());
    let say = |n: usize, t: f32, d: &str| {
        let all = start.elapsed().as_secs();
        slow.lock().expect("slow").push((t, d.to_string()));
        let filled = n * 20 / total.max(1);
        let what: String = d.chars().take(60).collect();
        let line = format!(
            "satex-doc: [{}{}] {n}/{total} {}m{:02}s · {what}",
            "#".repeat(filled),
            "·".repeat(20 - filled),
            all / 60,
            all % 60
        );
        if live {
            eprint!("{CLEAR_REST}{line}");
        } else if n == total || n * 10 / total.max(1) != (n - 1) * 10 / total.max(1) {
            eprintln!("{line}");
        }
    };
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
                        say(n, took.elapsed().as_secs_f32(), d);
                        results.lock().expect("results").push((d, r));
                    }
                });
            }
        });
        out.extend(results.into_inner().expect("results"));
    }
    let mut slow = slow.into_inner().expect("slow");
    slow.sort_by(|a, b| b.0.total_cmp(&a.0));
    let named: Vec<String> =
        slow.iter().take(3).map(|(t, d)| format!("{t:.0}s {}", d.chars().take(50).collect::<String>())).collect();
    let all = start.elapsed().as_secs();
    if live {
        eprint!("{CLEAR_REST}");
    }
    eprintln!("satex-doc: {total} examples in {}m{:02}s, slowest: {}", all / 60, all % 60, named.join(" · "));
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
        // Trim the trailing newline, so the template's own blank lines control spacing.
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
        // `#run-7` is the 7th step of the film `run` the page shows (site.ts)
        .filter(|a| {
            !a.rsplit_once('-')
                .is_some_and(|(film, n)| n.parse::<usize>().is_ok() && page.contains(&format!("-{film}.svg)")))
        })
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
    match directive {
        "still-wrong" => return Ok(String::new()),
        "rules" => return rules_table(),
        "early" => return early_table(),
        "explanations" => return explanations(),
        "chktex" => return chktex_table(),
        "queries" => return queries_list(),
        "engines" => return enum_list(Engine::ALL, Engine::as_str),
        "kernels" => return enum_list(satex::plugins::Kernel::ALL, satex::plugins::Kernel::as_str),
        "outputs" => return enum_list(satex::plugins::output::Output::ALL, satex::plugins::output::Output::as_str),
        "build-systems" => {
            return enum_list(satex::plugins::build::BuildSystem::ALL, satex::plugins::build::BuildSystem::as_str);
        }
        "version" => return version(),
        "types" => return Ok("![The types as a tree, the most general one at the left](img/types.svg)".into()),
        "type-table" => return Ok(type_table()),
        "crates" => return crates(false),
        "crate-notes" => return crates(true),
        "plugin-support" => return Ok(plugin_support()),
        "primitives" => return primitives_table(),
        "limits" => return limits_table(),
        "settings" => return Ok(settings_tables()),
        "satex-directives" => return Ok(satex_directives()),
        "types-picture" => return Ok(types_picture()),
        _ => {}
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
    if let Some(path) = directive.strip_prefix("measured:") {
        return measured(path.trim());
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

/// `page` without the `satex cache` output, which changes with every document read and would stale pages.
fn without_cache_state(page: &str) -> String {
    let block = Regex::new(r"(?s)(\$ satex cache\n).*?\n```").expect("valid regex");
    block.replace_all(page, "${1}```").into_owned()
}

/// A `{{run: ...}}` transcript is real output on this machine, so it holds local absolute paths: the
/// checkout, `$HOME`, and the personal and per-year texmf trees. They are rewritten before embedding: the
/// checkout path becomes relative (as `samples/paper.tex` is), `$HOME` becomes `~`, and a TeX Live year
/// becomes `YYYY`. A path the same on every installation (`/usr/local/texlive/texmf-local`) is left alone.
fn redact_paths(line: &str) -> String {
    let mut out = line.to_string();
    // [`own_cache`]'s folder stands for the user's.
    if let Ok(cwd) = std::env::current_dir() {
        out = out.replace(&cwd.join("target/doc-cache").display().to_string(), "~/.cache/satex");
    }
    // Strip the checkout prefix, as the docs use repo-relative paths (`samples/paper.tex:12`).
    if let Ok(cwd) = std::env::current_dir() {
        let prefix = format!("{}/", cwd.display());
        out = out.replace(&prefix, "");
    }
    // Other paths under `$HOME` (personal texmf, texlive var) are local.
    if let Some(home) = satex::project::paths::home_dir() {
        let home = home.display().to_string();
        if !home.is_empty() {
            out = out.replace(&home, "~");
        }
    }
    // Both year forms name the generating installation: keep that the tree is versioned, not which year.
    let year = Regex::new(r"(texlive/?)20\d{2}").expect("redact_paths: invalid year regex");
    year.replace_all(&out, "${1}YYYY").into_owned()
}

/// `text` as HTML text.
pub(crate) fn esc_text(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// `text` as the inside of a double-quoted HTML attribute.
pub(crate) fn esc_attr(text: &str) -> String {
    esc_text(text).replace('"', "&quot;")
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
    Ok(String::from_utf8_lossy(&satex_stdout(command, args)?).into_owned())
}

/// The stdout of the built binary run with `args`, `shown` being how errors name the command.
fn satex_stdout<S: AsRef<std::ffi::OsStr>>(shown: &str, args: &[S]) -> Result<Vec<u8>, String> {
    let mut command = Command::new(bin());
    command.args(args);
    if let Some(cache) = own_cache(&mut command)? {
        // only what the example document stores, not what this machine happens to hold
        let mut fill = Command::new(bin());
        fill.args(["query", "summary", "-f", "samples/paper.tex"]).env("SATEX_CACHE", cache);
        fill.output().map_err(|e| format!("running `{shown}`: {e}"))?;
    }
    let output = command.output();
    let output = output.map_err(|e| format!("running `{shown}`: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "`{shown}` exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(output.stdout)
}

/// `satex cache` reports a cache folder: it gets an empty one of its own, returned here.
fn own_cache(command: &mut Command) -> Result<Option<PathBuf>, String> {
    if !command.get_args().eq(["cache"]) {
        return Ok(None);
    }
    let dir = std::env::current_dir().map_err(|e| e.to_string())?.join("target/doc-cache");
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    command.env("SATEX_CACHE", &dir);
    Ok(Some(dir))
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

/// `{{pick: REGEX :: SOURCE}}`: the first capture group of REGEX's first match in SOURCE, spaces collapsed.
/// A page whose command stops printing the text fails to generate, so a picture cannot go stale.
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

/// `{{graph: FILE LINE:FROM-TO…}}`: what `satex query dependency-graph` has between these pieces of FILE, as lines of a
/// film from writer to reader. A piece holds every vertex starting in it.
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
        serde_json::from_str(&stdout_of(&format!("satex query dependency-graph --format json -f {file}"))?)
            .map_err(|e| format!("satex query dependency-graph: {e}"))?;
    let vertices: Vec<serde_json::Value> = json.as_array().cloned().unwrap_or_default();
    let mut piece_of: HashMap<u64, usize> = HashMap::new();
    let mut kinds = vec!["out"; pieces.len()];
    for v in vertices.iter().filter(|v| v["file"] == file) {
        let (Some(id), Some(line), Some(col)) = (v["node"].as_u64(), v["line"].as_u64(), v["col"].as_u64()) else {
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
    let arrows = vertices.iter().flat_map(|v| {
        let from = v["node"].clone();
        v["edges"]
            .as_array()
            .into_iter()
            .flatten()
            .map(move |e| serde_json::json!({ "from": from, "to": e["to"], "types": e["types"] }))
    });
    for e in arrows {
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

/// Runs `command` (first word `satex`) with the built binary and renders its stdout as a fenced block,
/// keeping at most `limit` lines.
fn run_command(command: &str, limit: Option<usize>) -> Result<String, String> {
    let words = split_words(command);
    let (first, args) = words.split_first().ok_or("empty command")?;
    if first != "satex" {
        return Err(format!("command must start with `satex`: {command}"));
    }
    let stdout = satex_stdout(command, args)?;
    let stdout = String::from_utf8_lossy(&stdout);
    // An example that answers nothing shows the reader nothing (queries.md printed an empty feature model).
    let says = |line: &str| !matches!(line.trim(), "" | "features" | "document" | "optional" | "[]");
    if !stdout.lines().any(says) {
        return Err(format!("the example `{command}` has no results: name a document it answers for"));
    }
    // Settings files above the repo and the user's own are local.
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

/// Shell-like word splitting: whitespace, with quotes grouping words. No escapes: no template needs them.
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

/// The runs of a document that draws random numbers, each with its own numbers.
const DRAWS: u32 = 24;

/// The texts pdflatex ships over the [`DRAWS`] runs, each once: all a random document can come out as, as far
/// as those draws show. With the texts a build that never settles takes in turn ([`turns`]). Kept beside the
/// example like [`turns`]' texts.
fn outcomes(path: &str, name: &str, dir: &Path, turns: &[(Vec<String>, String)]) -> Vec<Vec<String>> {
    let mut seen: Vec<Vec<String>> = Vec::new();
    for (text, _) in turns {
        if !seen.contains(text) {
            seen.push(text.clone());
        }
    }
    if !fs::read_to_string(path).is_ok_and(|t| t.contains("\\pdfuniformdeviate")) {
        return seen;
    }
    let kept = Path::new(path).with_extension("outcomes.txt");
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

/// Between two runs in a file that keeps them.
const APART: &str = "\n---\n";

/// The runs of the build from the `.aux` in `dir` on, as latexmk runs it, each with its text and the `.aux` it
/// read: until a run reads what an earlier one read. The runs from that one on repeat: one where the build
/// settles, more where it never does. Kept beside the example as
/// `<name>.pdflatex.txt`, so the docs build without pdflatex, which then gives no `.aux`.
fn turns(path: &str, name: &str, dir: &Path) -> Vec<(Vec<String>, String)> {
    let aux = dir.join(format!("{name}.aux"));
    let kept = Path::new(path).with_extension("pdflatex.txt");
    let mut runs: Vec<(Vec<String>, String)> = Vec::new();
    // latexmk's `$max_repeat`: past it, the last run stands
    let mut from = 4;
    for _ in 0..5 {
        let read = fs::read_to_string(&aux).unwrap_or_default();
        if let Some(at) = runs.iter().position(|r| r.1 == read) {
            from = at;
            break;
        }
        let Some(text) = pdflatex(name, dir, 7) else {
            let old = fs::read_to_string(&kept).unwrap_or_else(|_| "(pdflatex output not available)".into());
            return old.split(APART).map(|t| (t.lines().map(String::from).collect(), String::new())).collect();
        };
        runs.push((text, read));
    }
    let runs = runs.split_off(from.min(runs.len() - 1));
    let texts: Vec<String> = runs.iter().map(|r| r.0.join("\n")).collect();
    let _ = fs::write(&kept, texts.join(APART) + "\n");
    runs
}

/// The texts a computed paragraph stands for, if listable: its choices only. `marked` sets satex's signs
/// between U+E000 and U+E001.
fn texts_of(marked: &str) -> Option<Vec<String>> {
    // Per open choice: the texts before it, its finished arms, and the arm being read.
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

/// The first page pdflatex makes of an example, cut to its content. Without the tools the kept picture
/// stays. The `turn`th of a build that never settles reads its `.aux` ([`turns`]). Returns the picture's name
/// and its width in points.
fn page_picture(name: &str, dir: &Path, aux: Option<&str>, turn: usize) -> Option<(String, f32)> {
    let shown = if turn == 0 { name.to_string() } else { format!("{name}-{}", turn + 1) };
    let kept = format!("doc/wiki/img/page-{shown}.svg");
    let run = |command: &str, args: &[&str]| {
        Command::new(command).current_dir(dir).args(args).output().is_ok_and(|o| o.status.success())
    };
    let tex = format!("\\AddToHook{{begindocument}}{{\\pagestyle{{empty}}}}\\pdfsetrandomseed 7 \\input{{{name}.tex}}");
    let (page, cut, svg) = (format!("{name}-page"), format!("{name}-cut.pdf"), format!("{name}-page.svg"));
    // the `.aux` the text's run read, not the one the last page run left
    let _ = match aux {
        Some(aux) => fs::write(dir.join(format!("{page}.aux")), aux),
        None => fs::remove_file(dir.join(format!("{page}.aux"))),
    };
    // an example with an error of its own still makes a page
    let _ = run("pdflatex", &["-interaction=nonstopmode", &format!("-jobname={page}"), &tex]);
    let drawn = run("pdfcrop", &["--margins", "6", &format!("{page}.pdf"), &cut])
        && run("pdftocairo", &["-svg", "-f", "1", "-l", "1", &cut, &svg]);
    if let Some(text) = drawn.then(|| fs::read_to_string(dir.join(&svg)).ok()).flatten()
        && let Some((head, rest)) = text.split_once("viewBox=").and_then(|(a, b)| Some((a, b.split_once('>')?)))
    {
        let _ = fs::write(&kept, format!("{head}viewBox={}>{}", rest.0, rest.1)); // not prose
    }
    let text = fs::read_to_string(&kept).ok()?;
    let width = text.split_once("width=\"")?.1.split("pt").next()?.parse().ok()?;
    Some((shown, width))
}

/// A document, then one row per paragraph: the text pdflatex ships, the text satex computes, and how they
/// compare, then a compact trace. Both run on a copy in `target/doc-examples`.
fn example(path: &str) -> Result<String, String> {
    let source = inline_file(path)?;
    let name = stem(path)?;
    let dir = Path::new("target/doc-examples");
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    fs::copy(path, dir.join(format!("{name}.tex"))).map_err(|e| format!("{path}: {e}"))?;
    // Both sides read the same kept `.aux`, or none. A previous build's file is the next run's input.
    let aux = || {
        let (kept, staged) = (Path::new(path).with_extension("aux"), dir.join(format!("{name}.aux")));
        let _ = if kept.exists() { fs::copy(&kept, &staged).map(drop) } else { fs::remove_file(&staged) };
    };
    aux();
    // The build's runs from the kept `.aux` on: the text is the first that repeats, the pictures are theirs.
    let turns = turns(path, name, dir);
    let error = |l: &String| l.starts_with("! ");
    let (errors, shipped): (Vec<String>, Vec<String>) = turns[0].0.iter().cloned().partition(error);
    aux();
    let file = format!("{name}.tex");
    // satex on the example, within a fixed time: the command and what it gave
    let satex = |args: &[&str], format: &[&str]| {
        let args: Vec<&str> = [args, &["-f", &file], format, &["--set", "limits.seconds=60"]].concat();
        let output = Command::new(bin()).current_dir(dir).args(&args).output();
        (args.join(" "), output)
    };
    let json = |args: &[&str]| -> Vec<serde_json::Value> {
        satex(args, &["--format", "json"])
            .1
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
    // Pairs each shipped paragraph with its computed ones. An open paragraph pairs with those it may continue into.
    let mut pairs: Vec<(String, &[&serde_json::Value])> = satex::queries::query::pair_paragraphs(&computed, &shipped)
        .into_iter()
        .map(|(e, range)| (e, &paragraphs[range]))
        .collect();
    // What the paragraph is in other runs, and whether satex lists exactly those texts.
    let runs: Vec<Vec<String>> =
        outcomes(path, name, dir, &turns).into_iter().map(|r| r.into_iter().filter(|l| !error(l)).collect()).collect();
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
    // An assumption the document's own code made, not a package's (e.g. the clock).
    let assumed: Vec<String> = rows
        .iter()
        .filter(|r| r["kind"] == "assumption" && r["file"] == file.as_str())
        .filter_map(|r| r["detail"].as_str().map(String::from))
        .collect();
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
                        let _ = write!(html, "<b>{}</b>{}", esc_text(notation), esc_text(text));
                    }
                    _ => html.push_str(&esc_text(part)),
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
        if m != "✓" {
            for cause in c.iter().flat_map(|r| r["causes"].as_array()).flatten() {
                let line = &cause["line"];
                let test = cause["test"].as_str().unwrap_or("");
                let reads: Vec<String> = cause["reads"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|r| r.as_str())
                    .map(|r| format!("`{r}`"))
                    .collect();
                let (parted, cycle) = (cause["parted"].as_str().unwrap_or(""), cause["cycle"].as_str().unwrap_or(""));
                why.push(match (test.is_empty(), reads.is_empty()) {
                    _ if !cycle.is_empty() => format!("- l.{line}: {cycle}"),
                    _ if !parted.is_empty() => format!("- l.{line}: set on each path from {parted}"),
                    (true, _) => format!("- l.{line}: a character not known"),
                    (false, true) => format!("- l.{line}: `{test}`"),
                    (false, false) => format!("- l.{line}: `{test}`, reads {}", reads.join(", ")),
                });
            }
        }
        // both columns list the texts alike, sorted; SaTeX's notation stays only where its texts cannot be listed
        let listed = |mut all: Vec<String>| {
            all.sort();
            let n = all.len();
            let more = if n > 6 { format!(" and {} more", n - 6) } else { String::new() };
            let some = all.iter().take(6).map(|t| if t.is_empty() { "(nothing)".into() } else { esc_text(t) });
            format!("<code>{}</code>{more}", some.collect::<Vec<_>>().join("</code> or <code>"))
        };
        let marked = c.iter().map(|r| r["marked"].as_str().unwrap_or("")).collect::<Vec<_>>().join(" ");
        let ours =
            texts_of(&marked).filter(|t| t.len() <= 6).map_or_else(|| format!("<code>{}</code>", styled(c)), listed);
        let _ = writeln!(table, "<tr><td>{m}</td><td>{}</td><td>{ours}</td></tr>", listed(all));
    }
    // Equal text appears once: two equal columns say nothing more.
    let (kind, verdict) = match worst {
        "✓" => {
            let text: Vec<String> = pairs
                .iter()
                .map(|(e, _)| format!("<code>{}</code>", esc_text(e)))
                .filter(|t| t != "<code></code>")
                .collect();
            let text = if text.is_empty() { "no text".to_string() } else { text.join(" ¶ ") };
            ("equal", format!("<p>✓ Both print {text}</p>\n"))
        }
        m => {
            let (kind, says) = match m {
                "=" => ("equal", "Same texts"),
                "⊇" => ("covers", "SaTeX allows more"),
                _ => ("wrong", "Different, a bug"),
            };
            let runs = if runs.len() > 1 { format!(", {DRAWS} seeds") } else { String::new() };
            let head = format!("<tr><th></th><th>pdflatex prints{runs}</th><th>SaTeX: it may print</th></tr>");
            (kind, format!("<p>{m} {says}</p>\n<table>{head}\n{table}</table>\n"))
        }
    };
    // the errors of both, by line
    let ours: Vec<String> = json(&["query", "diagnostics"])
        .iter()
        .filter(|r| r["file"] == file.as_str() && matches!(r["severity"].as_str(), Some("error" | "warning")))
        .map(|r| format!("l.{} {}", r["line"], r["message"].as_str().unwrap_or("")))
        .collect();
    let errors = match (errors.is_empty(), ours.is_empty()) {
        (true, true) => String::new(),
        _ => {
            let cell = |all: Vec<String>| match all.is_empty() {
                true => "none".to_string(),
                false => all.iter().map(|e| format!("<code>{}</code>", esc_text(e))).collect::<Vec<_>>().join(", "),
            };
            let theirs = cell(errors.iter().map(|e| e[2..].to_string()).collect());
            format!("<p>Errors:</p>\n<ul><li>pdflatex: {theirs}</li><li>SaTeX: {}</li></ul>\n", cell(ours))
        }
    };
    let assumes = match assumed.is_empty() {
        true => String::new(),
        false => format!("<p>Assumes {}.</p>\n", esc_text(&assumed.join(", "))),
    };
    why.truncate(5);
    // A build that never settles shows each page it takes in turn.
    let auxes: Vec<Option<&str>> = turns.iter().map(|(_, a)| Some(a.as_str()).filter(|a| !a.is_empty())).collect();
    let page: String = (auxes.iter().enumerate())
        .filter_map(|(k, a)| page_picture(name, dir, *a, k).map(|p| (k, p)))
        .map(|(k, (shown, w))| {
            let width = (w * 1.6).round();
            let run = if auxes.len() > 1 { format!(" run {}", k + 1) } else { String::new() };
            format!(
                "<figure class=\"page\"><img class=\"ink\" src=\"img/page-{shown}.svg\" width=\"{width}\" alt=\"The page pdflatex makes\"><figcaption>pdflatex{run}, page 1</figcaption></figure>\n"
            ) // not prose
        })
        .collect();
    let mut out = format!("<div class=\"ran-both agree-{kind}\">\n\n{source}\n{verdict}{errors}{page}{assumes}\n");
    if worst == "✗" {
        out.insert_str(0, WRONG);
    }
    if !why.is_empty() {
        let _ = writeln!(out, "Undecided:\n\n{}\n", why.join("\n"));
    }
    // The commands a reader can run, with their text output verbatim.
    let text = |args: &[&str]| -> (String, String) {
        let (args, output) = satex(args, &[]);
        let output = output.expect("satex runs");
        // A command that fails must break the build, never show up as an empty block.
        assert!(output.status.success(), "satex {args}: {}", String::from_utf8_lossy(&output.stderr));
        let stdout = output.stdout;
        let shown = String::from_utf8_lossy(&stdout).lines().map(redact_paths).collect::<Vec<_>>().join("\n");
        (format!("satex {args}"), shown)
    };
    let _ = writeln!(
        out,
        "<details><summary>Step through the run</summary>\n\n<img src=\"img/steps-{name}.svg\" alt=\"The run step by step\">\n\n</details>\n"
    ); // not prose
    out.push_str("<details><summary>Commands and output</summary>\n\n```sh\n");
    for args in [&["trace", "--format", "compact"][..], &["query", "typeset"]] {
        let (command, shown) = text(args);
        let shown = if shown.trim().is_empty() { "(no output)" } else { &shown };
        let _ = writeln!(out, "$ {command}\n{shown}"); // not prose
    }
    out.push_str("```\n\n</details>\n\n</div>\n");
    Ok(out)
}

/// The paragraphs `NAME: VALUE` of a document as a table: what satex computes beside what pdflatex prints.
fn measured(path: &str) -> Result<String, String> {
    let (name, dir) = (stem(path)?, Path::new("target/doc-examples"));
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    fs::copy(path, dir.join(format!("{name}.tex"))).map_err(|e| format!("{path}: {e}"))?;
    let _ = fs::remove_file(dir.join(format!("{name}.aux")));
    let theirs = turns(path, name, dir).swap_remove(0).0;
    let rows: Vec<serde_json::Value> =
        serde_json::from_str(&stdout_of(&format!("satex query typeset --format json -f {path}"))?)
            .map_err(|e| format!("{path}: {e}"))?;
    let ours = rows.iter().filter(|r| r["kind"] == "paragraph").filter_map(|r| r["detail"].as_str());
    let mut out = String::new();
    for (ours, theirs) in ours.zip(&theirs) {
        let split = |text: &str| text.split_once(": ").map(|(a, b)| (a.trim().to_string(), b.trim().to_string()));
        let ((what, ours), (_, theirs)) =
            split(ours).zip(split(theirs)).ok_or_else(|| format!("{path}: no `NAME: VALUE`: {ours} / {theirs}"))?;
        // a value pdfTeX sees otherwise shows both
        let cells: Vec<String> = ours
            .split(", ")
            .zip(theirs.split(", "))
            .map(|(a, b)| if a == b { a.to_string() } else { format!("{a} (pdfTeX: {b})") })
            .collect();
        let head = if out.is_empty() { "|---".repeat(cells.len() + 1) + "|\n" } else { String::new() };
        let _ = write!(out, "| {what} | {} |\n{head}", cells.join(" | ")); // to a string
    }
    Ok(out)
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
    // each error as `! l.N message`, the line from the `l.N` TeX prints after it
    let all: Vec<&str> = log.lines().collect();
    for (i, e) in all.iter().enumerate().filter(|(_, l)| l.starts_with("! ")) {
        let at = all[i..].iter().find_map(|l| l.strip_prefix("l.")?.split(' ').next());
        lines.push(format!("! l.{} {}", at.unwrap_or("?"), &e[2..]));
    }
    Some(lines)
}

/// One node of a shipped box as the log shows it: nesting depth and what follows the dots. Box dimensions
/// stay in `item`.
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

/// Text of shipped boxes, one entry per paragraph: characters by char code (`^^` decoded, ligatures
/// expanded), interword glue as a space, `\parskip` and page parts as breaks.
fn shipped(log: &str) -> Vec<String> {
    let mut paragraphs = vec![String::new()];
    // The depth of the line being read, and of the last line read.
    let (mut line, mut last_line) = (None::<usize>, None::<usize>);
    // A discretionary's pre- and post-break text is set only where a line broke, and then moved into the line (§ 882).
    let mut disc = None::<usize>;
    for (depth, item) in box_nodes(log) {
        if disc.is_some_and(|d| depth > d) {
            continue;
        }
        let (head, rest) = item.split_once(' ').unwrap_or((item, ""));
        disc = (head == "\\discretionary").then_some(depth);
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

/// A rule's badges: severity shape and title, category, quick-fix kinds and chktex warnings. `wide` also
/// spells the severity out.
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
    // The site draws the shape (`.sev::before`), so a wide badge spells the severity only. A table cell keeps it.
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

/// The rule list as a table, each code linked to its section. Severity reads as a shape, not only a colour.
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
    let shown = format!("satex lint {}", args.join(" "));
    let stdout = satex_stdout(&shown, &[&["lint"], args].concat())?;
    serde_json::from_slice(&stdout).map_err(|e| format!("parsing `{shown}`: {e}"))
}

/// `satex lint --explain CODE --format json`: one rule's whole record.
fn explain_json(code: &str) -> Result<serde_json::Value, String> {
    let command = format!("satex lint --explain {code} --format json");
    let stdout = satex_stdout(&command, &["lint", "--explain", code, "--format", "json"])?;
    serde_json::from_slice(&stdout).map_err(|e| format!("parsing `{command}`: {e}"))
}

/// One collapsible group per category, one section per rule. Both come from the binary's rule list, so a
/// new rule or category needs no edit here.
fn explanations() -> Result<String, String> {
    let mut rules = lint_json(&["--rules", "--format", "json"])?;
    // one group per category, in the order the categories appear: the list itself mixes them
    let mut order: Vec<serde_json::Value> = Vec::new();
    for rule in &rules {
        if !order.contains(&rule["category"]) {
            order.push(rule["category"].clone());
        }
    }
    rules.sort_by_key(|r| order.iter().position(|c| *c == r["category"]));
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

/// One rule's section: anchored heading, badges, bold summary, explanation as markdown, and the works it
/// follows. All from `--explain CODE --format json`, so nothing is written twice.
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

/// A rule's explanation as markdown. The text is already markdown but hard-wrapped: the wraps go, and an
/// indented example becomes a fenced block. Nothing is added to what the rule says.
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

/// `latex` if the example has a control sequence, else plain text.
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

/// One hard-wrapped paragraph as a line. Spaces collapse, except in code spans.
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

/// Whether a lint rule fires by default: `document` (the baseline) from `satex.yaml`'s `lint_off`, and the
/// other profiles (`package`, `class`, `literate`, `plain`) that disagree with it. A rule `document` fires
/// but another profile turns off is not fully "on"; one `document` leaves off is "off".
struct RuleDefault {
    off_by_default: bool,
    /// Profiles that flip the rule against the `document` baseline. Empty when all agree.
    disagreeing_profiles: Vec<&'static str>,
}

/// One [`RuleDefault`] per rule code, from `Config::default()` merged with `satex.yaml` and each
/// `profiles.*` overlay ([`satex::project::config::Config::apply_profile`]), the same merge a run does, so
/// it never drifts from `satex lint`.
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
        let off_by_default = document_off.contains(rule.code.as_str());
        let mut disagreeing_profiles = Vec::new();
        for (profile, off) in &off_by_profile {
            if *profile == Profile::Document {
                continue;
            }
            let off_here = off.iter().any(|c| *c == rule.code);
            if off_here != off_by_default {
                disagreeing_profiles.push(profile.as_str());
            }
        }
        result.insert(rule.code.as_str(), RuleDefault { off_by_default, disagreeing_profiles });
    }
    Ok(result)
}

/// `RuleDefault` as a short cell: `no` if `document` leaves the rule off, `yes` if all profiles agree it
/// fires, else `yes` plus the profiles that turn it off. Typographic rules are document-only this way.
fn satex_default_cell(default: &RuleDefault) -> String {
    if default.off_by_default {
        return "no".to_string();
    }
    if default.disagreeing_profiles.is_empty() {
        return "yes".to_string();
    }
    format!("yes, off for {}", default.disagreeing_profiles.join("/"))
}

/// chktex's warnings against the covering satex rules. Chktex's own `on`/`off` and satex's default `yes`/`no`
/// are kept apart, so no column is mistaken for the other.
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
    let stdout = satex_stdout("satex query --list", &["query", "--list", "--format", "json"])?;
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&stdout).map_err(|e| e.to_string())?;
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

/// Every primitive `crates/tex/src/engine/engines` declares, by the engine that adds it, with `builtins::verdict`'s
/// judgment. Runs `initial_meanings` in-process, so it never goes stale.
/// In how many contexts `tests/compliance` holds an engine's answer for each primitive.
fn tested_contexts() -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    for engine in ["pdftex", "xetex", "luatex"] {
        let text = fs::read_to_string(format!("tests/compliance/answers/{engine}.txt")).unwrap_or_default();
        // `:⟨cases⟩ TAB \\⟨primitive⟩`. The other groups are combinations.
        let groups = text.lines().filter_map(|l| l.strip_prefix(':')?.split_once("\t\\"));
        out.extend(groups.map(|(cases, name)| (name.to_string(), cases.to_string())));
    }
    out
}

fn primitives_table() -> Result<String, String> {
    let tested = tested_contexts();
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
    // Knuth's `tex` has no eTeX: its primitives sit with TeX82's, as in other engines.
    let mut core = prim_map(&core_table);
    core.extend(
        pdftex_all
            .iter()
            .filter(|(n, _)| ETEX.primitives.iter().any(|entry| entry.name == n.as_str()))
            .map(|(n, p)| (n.clone(), *p)),
    );
    let xetex_all = prim_map(&xetex_table);
    let luatex_all = prim_map(&luatex_table);

    // Each primitive is listed under the earliest engine adding it, in the order `Engine::has_*` layers them.
    let mut listed: std::collections::HashSet<String> = core.keys().cloned().collect();
    let mut extra =
        |all: &std::collections::BTreeMap<String, Primitive>| -> std::collections::BTreeMap<String, Primitive> {
            all.iter().filter(|(n, _)| listed.insert((*n).clone())).map(|(n, p)| (n.clone(), *p)).collect()
        };
    let [pdftex_extra, xetex_extra, luatex_extra] = [&pdftex_all, &xetex_all, &luatex_all].map(&mut extra);

    let bugs: std::collections::HashMap<&str, &str> = builtins::known_bugs().iter().copied().collect();
    // Label -> URL, so each arm is defined once.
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
        // Primitives modelled alike share a row, at the first one's place.
        let mut alike: Vec<(String, Vec<String>)> = Vec::new();
        for (name, p) in map {
            total += 1;
            let mut display = display_primitive(name);
            if let Some(cases) = tested.get(name) {
                let _ = write!(display, " <sub>{cases}</sub>");
            }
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
    // File names (`tex.web`) and names like `eTeX` stay as written, even at a sentence start.
    let named = |word: &str| word.trim_end_matches('.').contains('.') || word.contains(char::is_uppercase);
    if rest.split(' ').next().is_some_and(named) {
        return rest.to_string();
    }
    let mut chars = rest.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

/// The reference-link label for a [`Site`]: file stem and line. Rows citing one arm share it.
fn source_ref(site: &Site) -> String {
    let stem = Path::new(site.file).file_stem().map_or("src", |s| s.to_str().unwrap_or("src"));
    format!("{stem}-{}", site.line)
}

/// GitHub URL of the arm deciding a verdict, from `file!()`/`line!()` and `CARGO_PKG_REPOSITORY`. Pinned to
/// `main`, not `SATEX_COMMIT`: a commit in the URL would stale this page, and `tests/it/docs.rs` compares it
/// byte for byte.
fn source_url(site: &Site) -> String {
    let repo = env!("CARGO_PKG_REPOSITORY").trim_end_matches('/');
    let file = site.file.replace('\\', "/");
    format!("{repo}/blob/main/{file}#L{}", site.line)
}

/// The comment directives, from their parser's table: each usage line and what it does.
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

/// `config::Limits`' precision fields (those trading precision for a bounded search; the others only stop or
/// pace a run), with default and doc. Each row links the configuration page.
fn limits_table() -> Result<String, String> {
    let source = fs::read_to_string("crates/tex/src/project/config.rs")
        .map_err(|e| format!("crates/tex/src/project/config.rs: {e}"))?;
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
            "| [`limits.{name}`](configuration.md#configurable-limits-for-the-analysis) | {value} | {} |",
            doc.replace('|', "\\|")
        );
    }
    Ok(out)
}

/// `{{settings}}`: one folded table per `satex.yaml` section, for looking up one setting. `limits` and the
/// type plugins have their own pages.
fn settings_tables() -> String {
    const ELSEWHERE: [&str; 2] = ["limits", "type_plugins"];
    let all = satex::project::config::described();
    let cell = |text: &str| text.replace('|', "\\|").replace('<', "&lt;");
    let row = |key: &str, default: &serde_json::Value, text: &str| {
        let value = satex::util::elide(&default.to_string().replace("\",\"", "\", \""), 48);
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

/// `{{fields: NAME key}}`: each field of `config::NAME` as `` `key.field` (default `…`): doc ``, the default
/// read from `Config::default()` at the dotted `key`.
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
    let source = fs::read_to_string("crates/tex/src/project/config.rs")
        .map_err(|e| format!("crates/tex/src/project/config.rs: {e}"))?;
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

/// The `pub name: Type,` fields of `struct NAME` in `source`, each with its `///` doc joined onto one line.
/// A minimal scan, not a Rust parser: the repo's field lists are plain.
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
fn enum_list<T: Copy>(all: &[T], name: fn(T) -> &'static str) -> Result<String, String> {
    match all.iter().map(|v| name(*v)).collect::<Vec<_>>().as_slice() {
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

/// Cargo runs a crate's tests in its folder, and these read the repository's files.
#[cfg(test)]
fn at_root() {
    std::env::set_current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).expect("the repository");
}

#[cfg(test)]
mod tests {
    use super::{Command, label, linkify_citations, own_cache, pick, stamp_of, without_cache_state};

    #[test]
    fn a_picked_label_is_literal_text_in_mermaid() {
        super::at_root();
        assert_eq!(label(r#"\newcount #1 "a" <b>"#), "#92;newcount #35;1 #34;a#34; #60;b#62;");
        let example = "file doc/src/wiki/how/example.tex";
        assert_eq!(pick(r"^(\\newcount.*)$", example, true).as_deref(), Ok("#92;newcount#92;stars"));
        assert!(pick("^(absent)$", example, true).is_err());
    }

    #[test]
    fn the_cache_example_has_its_own_folder() {
        let folder = |args: &[&str]| {
            let mut command = Command::new("satex");
            command.args(args);
            own_cache(&mut command).expect("a folder").map(|dir| (dir, command.get_envs().count()))
        };
        let (dir, set) = folder(&["cache"]).expect("its own folder");
        assert!(dir.ends_with("target/doc-cache") && set == 1, "{dir:?}");
        assert_eq!(folder(&["lint", "-f", "samples/paper.tex"]), None);
    }

    /// Pins a stamp holding "(cached)", where the page check skipped itself and passed.
    #[test]
    fn the_state_of_the_cache_is_no_part_of_the_check() {
        let summary = "  installation TeX Live 2026, LaTeX2e 2025-11-01, 6 trees\n  format 7 definitions from /t/texmf-dist/x.ltx";
        assert_eq!(stamp_of(summary), stamp_of(&format!("{summary} (cached)")));
        assert_ne!(stamp_of(summary), stamp_of(&summary.replace('7', "8")));
        let page = |stored| format!("a\n```text\n$ satex cache\n  packages {stored}\n```\nb");
        assert_eq!(without_cache_state(&page(1)), without_cache_state(&page(2)));
        assert_ne!(without_cache_state(&page(1)), without_cache_state(&page(1).replace('b', "c")));
    }

    /// A citation in a `{{run: ...}}` transcript ("prints `tex.web § 211`") becomes a markdown link, as
    /// outside a fence. No checked-in transcript has one, so this builds the case directly.
    #[test]
    fn citation_inside_run_fence_is_linked() {
        let markdown = "\
Some prose.

```text
$ satex lint -f samples/paper.tex
warning: see tex.web § 211 for the rule
```
";
        let sha = include_str!("../../../doc/src/tex-web-sha.txt").trim();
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

    /// A `§` right after a link to a work cites that work: csquotes' explanation was a bare citation.
    #[test]
    fn a_section_right_after_a_link_cites_its_work() {
        let got = linkify_citations("marks ([csquotes](https://ctan.org/pkg/csquotes) § 3.1).\n");
        assert_eq!(got, "marks ([csquotes](https://ctan.org/pkg/csquotes) [§ 3.1](https://ctan.org/pkg/csquotes)).\n");
        let got = linkify_citations("The [SI brochure](https://bipm.org/si) (9th ed., § 5.4.3) asks.\n");
        assert_eq!(got, "The [SI brochure](https://bipm.org/si) (9th ed., [§ 5.4.3](https://bipm.org/si)) asks.\n");
    }

    /// A bare `§` after a non-tex.web link is still tex.web's (audit B 17): `[machine.rs](…) … § 1352`.
    #[test]
    fn bare_section_after_other_link_is_tex_web() {
        let got = linkify_citations("See [the code](crates/core/src/analysis/machine.rs) and § 1352.\n");
        let sha = include_str!("../../../doc/src/tex-web-sha.txt").trim();
        assert!(
            got.contains(&format!(
                "[§ 1352](https://github.com/TeX-Live/texlive-source/blob/{sha}/texk/web2c/tex.web#L"
            )),
            "{got}"
        );
    }

    /// A `§` after an ISO standard is its clause, not a tex.web module: the wiki's graphic-without-alt cited
    /// `ISO 14289-1 § 7.3` and linked `§§ 7` and `3` into tex.web.
    #[test]
    fn section_after_iso_standard_stays_plain() {
        let src = "per PDF/UA, ISO 14289-1 § 7.3). Then more.\n";
        assert_eq!(linkify_citations(src), src);
    }

    /// `SEMANTICS § 14` links its heading. A TeXbook chapter links the book's page, which has no per-chapter
    /// anchor (audit B 18, 52).
    #[test]
    fn semantics_and_texbook_targets() {
        let got = linkify_citations("(SEMANTICS § 14) and The TeXbook, chapter 8 says so.\n");
        assert!(
            got.contains("(https://eagleoutice.github.io/satex-analyzer/SEMANTICS#14-where-satex-is-not-exact)"),
            "{got}"
        );
        assert!(got.contains("[The TeXbook, chapter 8](https://ctan.org/pkg/texbook)"), "{got}");
    }

    /// A citation-looking string in a fence that is *not* a `{{run: ...}}` transcript (no `$ satex` first
    /// line) passes through byte for byte.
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
