//! What completion offers for every documented command and environment of the kernel and of common packages, as an
//! editor asks: some letters typed, the item accepted, the caret put inside each argument. The oracles are outside
//! the completion code: the packages' source, the LaTeX2e manual's synopses, and a probe call of the definition.

use crate::support;
use lsp_types::{CompletionItem, CompletionItemKind, CompletionResponse, CompletionTextEdit, Position};
use regex::Regex;
use satex::analysis::machine::Analysis;
use satex::engine::tex::ArgType;
use satex::text::Text;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const KOMA: &str = "\\documentclass{scrartcl}\n\\usepackage[english]{babel}\n\\usepackage{blindtext}\n\\usepackage{amsmath}\n\
    \\usepackage{graphicx}\n\\usepackage{booktabs}\n\\usepackage{listings}\n\\usepackage{tikz}\n\\usepackage{siunitx}\n\
    \\usepackage[backend=bibtex]{biblatex}\n\\usepackage{hyperref}\n\\usepackage{glossaries}\n\\usepackage{cleveref}\n\
    \\begin{document}\nText\n\n\\end{document}\n";

/// A document of the site's examples, or [`KOMA`], in a folder of its own: its run, its path and its text.
fn run(name: &str) -> (Analysis, String, String) {
    let dir = support::tmp_root().join(format!("satex-offers-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("doc/site/examples");
    let text = match name {
        "koma" => KOMA.to_string(),
        _ => std::fs::read_to_string(examples.join(format!("{name}.tex"))).unwrap(),
    };
    for beside in ["chapter.tex", "refs.bib"] {
        std::fs::copy(examples.join(beside), dir.join(beside)).unwrap();
    }
    let main = dir.join(format!("{name}.tex"));
    std::fs::write(&main, &text).unwrap();
    let analysis = satex::analysis::machine::Machine::analyze(&text, Some(&main), &support::config());
    (analysis, main.display().to_string(), text)
}

/// The items offered after `typed`, on a line of its own at the body's end, and whether more would come.
fn offers(analysis: &Analysis, path: &str, text: &str, typed: &str, after: &str) -> (Vec<CompletionItem>, bool) {
    let cut = text.rfind("\\end{document}").unwrap();
    let doc = Text::new(format!("{}{typed}{after}\n{}", &text[..cut], &text[cut..]));
    let line = text[..cut].matches('\n').count() as u32;
    let at = Position { line, character: typed.encode_utf16().count() as u32 };
    match satex::lsp::completion(analysis, &doc, path, at) {
        CompletionResponse::Array(items) => (items, false),
        CompletionResponse::List(l) => (l.items, l.is_incomplete),
    }
}

/// What accepting `item` writes.
fn written(item: &CompletionItem) -> String {
    let edit = item.text_edit.as_ref().map(|e| match e {
        CompletionTextEdit::Edit(e) => e.new_text.clone(),
        CompletionTextEdit::InsertAndReplace(e) => e.new_text.clone(),
    });
    let raw = edit.or_else(|| item.insert_text.clone()).unwrap_or_else(|| item.label.clone());
    Regex::new(r"\$\{\d+(:[^}]*)?\}|\$\d+").unwrap().replace_all(&raw, "").into_owned()
}

/// How many mandatory braced arguments each name's declaration in the loaded files reads.
fn declared(analysis: &Analysis) -> BTreeMap<String, usize> {
    let latex = Regex::new(
        r"\\(?:re|provide)?(?:new)?(?:command|DeclareRobustCommand|DeclareTextFontCommand)\*?\s*\{?\\([A-Za-z]+)\s*\}?\s*(?:\[(\d)\])?(\[)?",
    )
    .unwrap();
    let spec = Regex::new(
        r"\\(?:New|Renew|Provide|Declare)(?:Expandable)?DocumentCommand\s*\{?\s*\\([A-Za-z]+)\s*\}?\s*\{([^{}]*)\}",
    )
    .unwrap();
    let def = Regex::new(r"\\[gex]?def\s*\\([A-Za-z]+)((?:#\d)*)\{").unwrap();
    let mut out = BTreeMap::new();
    for f in &analysis.files {
        if !f.path.starts_with('/')
            || !(f.path.ends_with(".sty") || f.path.ends_with(".cls") || f.path.ends_with(".code.tex"))
        {
            continue;
        }
        let Ok(bytes) = std::fs::read(&f.path) else { continue };
        let body = String::from_utf8_lossy(&bytes);
        let code: String =
            body.lines().filter(|l| !l.trim_start().starts_with('%')).fold(String::new(), |o, l| o + l + "\n");
        for c in latex.captures_iter(&code) {
            let n: usize = c.get(2).map_or(0, |n| n.as_str().parse().unwrap());
            out.insert(c[1].to_string(), n - usize::from(c.get(3).is_some() && n > 0));
        }
        for c in spec.captures_iter(&code) {
            out.insert(c[1].to_string(), c[2].matches(['m']).count());
        }
        for c in def.captures_iter(&code) {
            out.insert(c[1].to_string(), c[2].matches('#').count());
        }
    }
    out
}

/// The mandatory braced arguments the LaTeX2e manual's synopses give each command (the fewest of them).
fn manual() -> BTreeMap<String, usize> {
    let root = satex::project::paths::which("kpsewhich")
        .ok()
        .and_then(|k| std::process::Command::new(k).arg("-var-value=TEXMFDIST").output().ok());
    let root = root.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    let texi = Path::new(&root).join("doc/latex/latex2e-help-texinfo/latex2e.texi");
    let Ok(text) = std::fs::read_to_string(texi) else { return BTreeMap::new() };
    let head = Regex::new(
        r"^\\([A-Za-z]+)\*?((?:@\{(?:@var\{[^{}]*\}|[^{}@]|@dots\{\})*@\}|\[(?:@var\{[^{}]*\}|[^\[\]])*\])*)",
    )
    .unwrap();
    let mut out: BTreeMap<String, usize> = BTreeMap::new();
    // a synopsis: the example lines right after "Synopsis"
    for part in text.split("\nSynops").skip(1) {
        let Some(example) = part.split("@example\n").nth(1).and_then(|e| e.split("@end example").next()) else {
            continue;
        };
        for c in example.lines().filter_map(|l| head.captures(l)) {
            let n = c[2].matches("@{").count();
            out.entry(c[1].to_string()).and_modify(|m| *m = n.min(*m)).or_insert(n);
        }
    }
    out
}

/// The mandatory arguments a probe call reads.
fn probed(analysis: &Analysis, name: &str) -> Option<usize> {
    let sym = analysis.interner.lookup(name)?;
    let items = satex::analysis::probe::probe_inside(analysis, sym).filter(|p| p.complete)?.spec.items;
    let plain = items.iter().all(|i| {
        matches!(
            i,
            ArgType::Mandatory
                | ArgType::Optional(_)
                | ArgType::Star
                | ArgType::TokenFlag(_)
                | ArgType::Delimited { required: false, .. }
                | ArgType::Embellishment(_)
        )
    });
    plain.then(|| items.iter().filter(|i| matches!(i, ArgType::Mandatory)).count())
}

/// How many mandatory arguments each environment's declaration in the loaded files reads.
fn declared_environments(analysis: &Analysis) -> BTreeMap<String, usize> {
    let latex = Regex::new(r"\\newenvironment\*?\s*\{([A-Za-z]+\*?)\}\s*(?:\[(\d)\])?(\[)?").unwrap();
    let spec =
        Regex::new(r"\\(?:New|Renew|Provide|Declare)DocumentEnvironment\s*\{([A-Za-z]+\*?)\}\s*\{([^{}]*)\}").unwrap();
    let mut out = BTreeMap::new();
    for f in analysis.files.iter().filter(|f| f.path.starts_with('/')) {
        let Ok(bytes) = std::fs::read(&f.path) else { continue };
        let code = String::from_utf8_lossy(&bytes);
        for c in latex.captures_iter(&code) {
            let n: usize = c.get(2).map_or(0, |n| n.as_str().parse().unwrap());
            out.insert(c[1].to_string(), n - usize::from(c.get(3).is_some() && n > 0));
        }
        for c in spec.captures_iter(&code) {
            out.insert(c[1].to_string(), c[2].matches('m').count());
        }
    }
    out
}

/// What sort of thing an item is.
fn kind(i: &CompletionItem) -> String {
    let d = i.detail.as_deref().unwrap_or("");
    match i.kind {
        Some(CompletionItemKind::COLOR) => "color".into(),
        _ if d.contains("arrow tip") => "tip".into(),
        _ if d.contains("pattern") => "pattern".into(),
        Some(CompletionItemKind::PROPERTY) => format!("key {}", d.rsplit(" · ").next().unwrap_or("")),
        Some(k) => format!("{k:?}"),
        None => "none".into(),
    }
}

fn sweep(name: &str) {
    if !support::installed() {
        return;
    }
    let t = std::time::Instant::now();
    let (analysis, path, text) = run(name);
    eprintln!("{name}: run {:?}", t.elapsed());
    let (source, manual) = (declared(&analysis), manual());
    let names: BTreeSet<&String> =
        source.keys().chain(manual.keys()).filter(|n| support::defined(&analysis, n)).collect();
    let (mut asked, mut spent) = (0u32, std::time::Duration::ZERO);
    let mut bad: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut probing = std::time::Duration::ZERO;
    for n in &names {
        let mut seen: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for k in 3.min(n.len())..=n.len() {
            let t = std::time::Instant::now();
            let (items, more) = offers(&analysis, &path, &text, &format!("\\{}", &n[..k]), "");
            spent += t.elapsed();
            asked += 1;
            match items.iter().find(|i| i.label == **n) {
                Some(i) => seen.entry(written(i)).or_default().push(k),
                None if more => bad.entry("cut off").or_default().push(format!("{n}@{k}")),
                None => bad.entry("missing").or_default().push(format!("{n}@{k}")),
            }
        }
        if seen.len() > 1 {
            bad.entry("two insertions").or_default().push(format!("{n} {seen:?}"));
        }
        let Some((w, _)) = seen.iter().max_by_key(|(_, k)| k.iter().max()) else { continue };
        let got = w.trim_start_matches("\\(").matches('{').count();
        let t = std::time::Instant::now();
        let probe = probed(&analysis, n);
        probing += t.elapsed();
        let mut check = |kind: &'static str, want: Option<usize>| {
            if let Some(want) = want.filter(|w| *w != got) {
                bad.entry(kind).or_default().push(format!("{w} want {want}"));
            }
        };
        check("against probe", probe);
        check("against source", source.get(*n).copied());
        check("against manual", manual.get(*n).copied());
        let sym = analysis.interner.lookup(n).unwrap();
        let mac = analysis.env.meaning(sym);
        let lean = satex::queries::query::arg_letters(&analysis, sym, mac.as_macro().map(|m| &**m)).unwrap_or_default();
        if probe.is_some_and(|p| p != lean.matches('m').count()) {
            bad.entry("lean against probe").or_default().push(format!("{n} lean {lean:?} probe {probe:?}"));
        }
    }
    let environments = declared_environments(&analysis);
    for (n, want) in environments.iter().filter(|(n, _)| support::defined(&analysis, n)) {
        let mut seen: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for k in 3.min(n.len())..=n.len() {
            let (items, _) = offers(&analysis, &path, &text, &format!("\\begin{{{}", &n[..k]), "}");
            match items.iter().find(|i| i.label == **n) {
                Some(i) => seen.entry(written(i)).or_default().push(k),
                None => bad.entry("environment missing").or_default().push(format!("{n}@{k}")),
            }
        }
        if seen.len() > 1 {
            bad.entry("two insertions").or_default().push(format!("{n} {seen:?}"));
        }
        let got = seen.keys().next().map_or(0, |w| w.split("\n").next().unwrap().matches('{').count());
        let probe = probed(&analysis, n);
        if got != *want || probe.is_some_and(|p| p != got) {
            bad.entry("environment arguments")
                .or_default()
                .push(format!("{n} got {got} source {want} probe {probe:?}"));
        }
    }
    eprintln!("{name}: {} environments", environments.len());
    eprintln!("{name}: {} names, {asked} questions in {spent:?}, probes {probing:?}", names.len());
    for (kind, list) in &bad {
        eprintln!("== {name} {kind}: {}\n  {}", list.len(), list.join("\n  "));
    }
    // inside each argument
    let mut inside: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let t = std::time::Instant::now();
    // a sixth of the names, spread over the alphabet (each question may probe); SATEX_OFFERS_ALL=1 asks for all
    let step = if std::env::var_os("SATEX_OFFERS_ALL").is_some() { 1 } else { 6 };
    for n in names.iter().step_by(step) {
        let count = source.get(*n).or(manual.get(*n)).copied().unwrap_or(0).max(probed(&analysis, n).unwrap_or(0));
        let braced = (0..=count).map(|k| (format!("\\{n}{}{{", "{}".repeat(k)), "}", format!("{{{k}")));
        for (typed, close, place) in braced.chain([(format!("\\{n}["), "]", "[".to_string())]) {
            let (items, _) = offers(&analysis, &path, &text, &typed, close);
            let kinds: BTreeSet<String> = items.iter().map(kind).collect();
            if !kinds.is_empty() {
                let past = if place == format!("{{{count}") { " past its arguments" } else { "" };
                inside.entry(format!("{kinds:?}{past}")).or_default().push(format!("{n}{place}"));
            }
        }
    }
    eprintln!("{name}: inside in {:?}", t.elapsed());
    for (kind, list) in &inside {
        eprintln!("-- {name} {kind}: {}: {}", list.len(), list.join(" "));
    }
}

#[test]
fn thesis() {
    sweep("thesis");
}

#[test]
fn slides() {
    sweep("slides");
}

#[test]
fn koma() {
    sweep("koma");
}

/// `text`, run as `main.tex`, and what is offered after `typed` in `edited` (the text now, which the run may not know).
fn ask(tag: &str, text: &str, edited: &str, typed: &str, after: &str) -> Vec<CompletionItem> {
    let dir = support::tmp_root().join(format!("satex-offer-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    std::fs::write(&main, text).unwrap();
    let analysis = satex::analysis::machine::Machine::analyze(text, Some(&main), &support::config());
    let found = offers(&analysis, &main.display().to_string(), edited, typed, after).0;
    std::fs::remove_dir_all(dir).ok();
    found
}

fn document(preamble: &str) -> String {
    format!("\\documentclass{{article}}\n{preamble}\\begin{{document}}\nText\n\\end{{document}}\n")
}

/// listings sets the catcode of `\\` in a hook of `\\begin{document}`, to 0: an escape still. Bug pinned: the whole
/// document was taken for a listing's body, so with KOMA-Script and listings loaded no command was offered anywhere.
#[test]
fn listings_leaves_the_document_its_commands() {
    let text = document("\\usepackage{listings}\n").replace("article", "scrartcl");
    let items = ask("listings", &text, &text, "\\sec", "");
    assert!(items.iter().any(|i| i.label == "section"), "{} items", items.len());
}

/// A command only the preamble may call is written with its argument, as every other. Bug pinned: `\\usepackage`
/// came without braces, since its probe at the document's end only raised "Can be used only in preamble".
#[test]
fn a_preamble_command_is_written_with_its_argument() {
    let text = document("");
    for typed in ["\\use", "\\usepack", "\\usepackage"] {
        let items = ask("usepackage", &text, &text, typed, "");
        let item = items.iter().find(|i| i.label == "usepackage").unwrap_or_else(|| panic!("offered after {typed}"));
        assert_eq!(written(item), "usepackage{}", "after {typed}");
    }
}

/// `\\Blinddocument` reads no argument: it is written bare, and a brace after it offers nothing. A colour stands
/// where `\\textcolor` reads one. Bug pinned: colours, TikZ keys and arrow tips in `\\Blinddocument{`, whose code
/// reaches a key dispatcher somewhere.
#[test]
fn a_command_without_arguments_offers_none() {
    let text = document("\\usepackage{blindtext}\n\\usepackage{tikz}\n");
    let items = ask("blind", &text, &text, "\\Blinddocu", "");
    let item = items.iter().find(|i| i.label == "Blinddocument").expect("offered");
    assert_eq!(written(item), "Blinddocument");
    let inside = ask("blind", &text, &text, "\\Blinddocument{", "}");
    assert!(inside.is_empty(), "{:?}", inside.iter().map(kind).collect::<BTreeSet<_>>());
    let colors = ask("blind", &text, &text, "\\textcolor{", "}");
    assert!(colors.iter().any(|i| i.label == "red"), "{} items", colors.len());
    let keys = ask("blind", &text, &text, "\\tikzset{", "}");
    assert!(keys.iter().any(|i| i.label == "draw"), "{} items", keys.len());
}

/// The text loads a package the run has not read yet: its names are in scope, offered without another load. Bug
/// pinned: they were dropped, so right after `\\usepackage{blindtext}` was typed `\\blind` offered nothing.
#[test]
fn a_package_typed_since_the_run_brings_its_names() {
    let (before, now) = (document(""), document("\\usepackage{blindtext}\n"));
    let items = ask("brought", &before, &now, "\\blinddoc", "");
    let item = items.iter().find(|i| i.label == "Blinddocument").expect("offered");
    assert!(item.additional_text_edits.is_none(), "{item:?}");
}

/// What a call of `name` reads as completion knows it, probed as for a shown item.
fn reads(analysis: &Analysis, name: &str) -> Option<Vec<ArgType>> {
    let sym = analysis.interner.lookup(name)?;
    let meaning = analysis.env.meaning(sym);
    satex::queries::query::call_items(analysis, sym, meaning.as_macro().map(|m| &**m), true)
}

/// Every command the kernel's own `\\@preamblecmds` lists reads, asked after a whole document, what it reads asked in
/// a run that never leaves the preamble. Bug pinned (its fourth return): `\\begin{document}` makes each an error, so
/// after a run `\\usepackage` was "not known" and came without braces.
#[test]
fn preamble_commands_keep_their_arguments_after_the_document() {
    if !support::installed() {
        return;
    }
    let of = |text: &str| satex::analysis::machine::Machine::analyze(text, None, &support::config());
    let (preamble, whole) = (of("\\documentclass{article}\n"), of(&document("")));
    let list = preamble.interner.lookup("@preamblecmds").expect("the kernel's list");
    let meaning = preamble.env.meaning(list);
    let body = &meaning.as_macro().expect("a list").replacement_text;
    let names: BTreeSet<&str> = body.iter().filter_map(|t| t.cs()).map(|s| preamble.interner.name(s)).collect();
    assert!(names.len() > 40 && names.contains("usepackage"), "{} names", names.len());
    let (mut known, mut lost) = (0, Vec::new());
    for n in names {
        let Some(want) = reads(&preamble, n).filter(|w| w.contains(&ArgType::Mandatory)) else { continue };
        known += 1;
        let got = reads(&whole, n);
        if got.as_ref() != Some(&want) {
            lost.push(format!("\\{n}: {want:?} became {got:?}"));
        }
    }
    eprintln!("{known} preamble commands with arguments, {} lost", lost.len());
    assert!(known > 20, "{known}");
    assert!(lost.is_empty(), "{}", lost.join("\n"));
    let class = reads(&whole, "documentclass").unwrap_or_default();
    assert!(class.contains(&ArgType::Mandatory), "{class:?}");
}

/// One insertion whichever list a name is offered from: the server's after a run, the names in force the page keeps
/// (`args` of the lean scope), and the installation's index before a run read its package.
#[test]
fn every_source_writes_a_name_the_same() {
    if !support::installed() {
        return;
    }
    let config = support::config();
    let fields = |args: &str| args.matches('m').count();
    let of = |text: &str| satex::analysis::machine::Machine::analyze(text, None, &config);
    let braces = |i: &CompletionItem| written(i).matches("{}").count();
    // asked of the page's list first, before any question to the server probed the name
    let whole = of(&document("\\usepackage{graphicx}\n\\usepackage{booktabs}\n"));
    satex::queries::query::probe_common(&whole);
    let rows = satex::queries::query::scope_lean(&whole, true);
    for (name, want) in [("usepackage", 1), ("documentclass", 1), ("section", 1), ("frac", 2), ("includegraphics", 1)] {
        let row = rows.iter().find(|r| r["name"].as_str() == Some(format!("\\{name}").as_str())).expect(name);
        let args = row.get("args").and_then(|a| a.as_str()).unwrap_or_default();
        assert_eq!(fields(args), want, "the kept list's {name}: {args:?}");
        let items = offers(&whole, "main.tex", &document(""), &format!("\\{name}"), "").0;
        let item = items.iter().find(|i| i.label == name).expect(name);
        assert_eq!(braces(item), want, "the server's {name}: {}", written(item));
    }
    // a package's names: from the index before a run read it, and from the run after
    let (before, after) = (of(&document("")), of(&document("\\usepackage{xcolor}\n\\usepackage{hyperref}\n")));
    let now = document("\\usepackage{xcolor}\n\\usepackage{hyperref}\n");
    for name in ["definecolor", "colorlet", "hypersetup", "autoref"] {
        let ask = |a: &Analysis| {
            let items = offers(a, "main.tex", &now, &format!("\\{name}"), "").0;
            items.iter().find(|i| i.label == name).map(written)
        };
        let (index, run) = (ask(&before), ask(&after));
        assert!(run.is_some() && index == run, "{name}: the index {index:?}, the run {run:?}");
    }
}

/// Every source of an offer says what a command takes or that this is not known, never "none" for "not known", and
/// [`satex::lsp::insertion`], asked as such an item is taken, says it. Bug pinned (`\\usepackage`, four
/// times, then three other commands): each source wrote the bare name, or the braces a macro inside it reads first.
#[test]
fn a_source_that_does_not_know_the_arguments_says_so() {
    if !support::installed() {
        return;
    }
    use satex::lsp::insertion;
    use satex::queries::query::{probe_common, scope_lean};
    let of = |text: &str| satex::analysis::machine::Machine::analyze(text, None, &support::config());
    let bare = |s: &str| Regex::new(r"\$\{\d+(:[^}]*)?\}|\$\d+").unwrap().replace_all(s, "").into_owned();
    let want = [
        ("usepackage", "usepackage{}"),
        ("includegraphics", "includegraphics{}"),
        ("subsection", "subsection{}"),
        ("newcommand", "newcommand{}{}"),
        ("maketitle", "maketitle"),
        ("noindent", "noindent"),
    ];
    let loads = document("\\usepackage{graphicx}\n");
    let (blank, plain, whole) = (of(""), of(&document("")), of(&loads));
    let mut wrong = Vec::new();
    // an item's own text where it knows, else what the server says once it is taken
    let mut check = |source: &str, run: &Analysis, name: &str, known: Option<String>, package: Option<&str>| {
        let writes = want.iter().find(|w| w.0 == name).unwrap().1;
        let got = known.clone().or_else(|| insertion(run, name, package).map(|s| bare(&s)));
        if got.as_deref() != Some(writes) {
            wrong.push(format!("{source}: \\{name}: known {known:?}, taken {got:?}, want {writes}"));
        }
    };
    let letters = |name: &str, args: &str| format!("{name}{}", "{}".repeat(args.matches('m').count()));
    for (source, run, probe) in
        [("before a run", &blank, false), ("after a run", &whole, false), ("once idle", &whole, true)]
    {
        if probe {
            probe_common(run);
        }
        let rows = scope_lean(run, true);
        for (name, _) in want {
            let Some(row) = rows.iter().find(|r| r["name"].as_str() == Some(format!("\\{name}").as_str())) else {
                assert!(source == "before a run", "{source}: no \\{name}");
                continue;
            };
            let args = row.get("args").and_then(|a| a.as_str());
            check(source, run, name, args.map(|a| letters(name, a)), None);
            if probe && !matches!(name, "maketitle") {
                assert!(args.is_some(), "the idle work knows \\{name}");
            }
        }
    }
    // the server's lists: of a document no run read, of one without the package, after its run
    for (source, run, text) in [
        ("the preamble's names", &blank, &loads),
        ("a package not loaded", &plain, &document("")),
        ("the run's", &whole, &loads),
    ] {
        for (name, _) in want {
            let items = offers(run, "main.tex", text, &format!("\\{name}"), "").0;
            let item = items.iter().find(|i| i.label == name).unwrap_or_else(|| panic!("{source}: no \\{name}"));
            let data = item.data.clone().unwrap_or_default();
            let known = data["args"].is_string() || data["known"] == true || written(item) != name;
            check(source, run, name, known.then(|| written(item)), data["package"].as_str());
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A command authors type most leads though its package is not loaded, and another package's name does not win by being
/// what is typed so far. Bugs pinned: `\\includegraphic` offered itself (lnavicol's), `\\textcolo` the kernel's
/// `\\textcolonmonetary`, and graphics was loaded for `\\includegraphics`, which reads no keys.
#[test]
fn a_common_command_leads_with_its_package() {
    if !support::installed() {
        return;
    }
    for (typed, name, load) in
        [("\\includegraphic", "includegraphics", "{graphicx}"), ("\\textcolo", "textcolor", "{xcolor}")]
    {
        let items = ask("common", &document(""), &document(""), typed, "");
        assert_eq!(listed(items.clone()).first().map(String::as_str), Some(name), "{typed}");
        let item = items.iter().find(|i| i.label == name).unwrap();
        let edits = item.additional_text_edits.clone().unwrap_or_default();
        assert!(edits.iter().any(|e| e.new_text.contains(load)), "{typed}: {edits:?}");
    }
}

/// The labels of `items` as an editor lists them before a letter is typed: by `sortText`, then label.
fn listed(mut items: Vec<CompletionItem>) -> Vec<String> {
    items.sort_by_key(|i| (i.sort_text.clone().unwrap_or_else(|| i.label.clone()), i.label.clone()));
    items.into_iter().map(|i| i.label).collect()
}

/// `\\end{` names the open environment first and closes no brace the text has; `\\begin{tab` puts the common ones and
/// those the document uses before the rest; a colour's name comes before xcolor's `.`. Bugs pinned: `\\end{` offering
/// `list`, environments in alphabetical order, a first entry that read as a bare "#000000" (testers, 2026-12-24).
#[test]
fn offers_are_ordered_by_what_fits() {
    if !support::installed() {
        return;
    }
    let text = document("\\usepackage{xcolor}\n").replace("Text\n", "\\begin{enumerate}\n\\item one\n");
    let ends = ask("order", &text, &text, "\\end{", "}");
    let closing = ends.iter().find(|i| i.label == "enumerate").map(written);
    assert_eq!(closing.as_deref(), Some("enumerate"), "the text's brace stays the only one");
    assert_eq!(listed(ends)[0], "enumerate");
    let begins = listed(ask("order", &text, &text, "\\begin{", "}"));
    let at = |n: &str| begins.iter().position(|b| b == n).unwrap_or_else(|| panic!("{n} offered"));
    assert!(at("enumerate") < at("table"), "the document uses it");
    assert!(at("table") < at("tabbing") && at("tabular") < at("tabbing"), "{begins:?}");
    let colors = listed(ask("order", &text, &text, "\\color{", "}"));
    assert_eq!(colors.last().map(String::as_str), Some("."), "{colors:?}");
}

/// Of the names packages not loaded define, those with the case typed come first, then the most used package's. Bug
/// pinned: `\\geo` offered `\\geografi`, whose package no other loads, before `\\geometry`.
#[test]
fn names_of_other_packages_are_ordered_by_use() {
    if !support::installed() {
        return;
    }
    let text = document("");
    let found = listed(ask("geo", &text, &text, "\\geo", ""));
    assert_eq!(found.first().map(String::as_str), Some("geometry"), "{found:?}");
}
