//! What completion offers for every documented command and environment of the kernel and of common packages, as an
//! editor asks: some letters typed, the item accepted, the caret put inside each argument.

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

fn indexed(analysis: &Analysis) {
    satex::queries::query::run(analysis, satex::queries::query::Query::Exports, &satex::queries::query::Filter::Always);
}

fn offers(analysis: &Analysis, path: &str, text: &str, typed: &str, after: &str) -> (Vec<CompletionItem>, bool) {
    for _ in 0..3 {
        indexed(analysis);
        let (items, more) = offers_now(analysis, path, text, typed, after);
        let lacks = items.is_empty() || !items.iter().any(|i| Some(i.label.as_str()) == typed.strip_prefix('\\'));
        if !(more && lacks) {
            return (items, more);
        }
    }
    indexed(analysis);
    offers_now(analysis, path, text, typed, after)
}

fn offers_now(analysis: &Analysis, path: &str, text: &str, typed: &str, after: &str) -> (Vec<CompletionItem>, bool) {
    let cut = text.rfind("\\end{document}").unwrap();
    let doc = Text::new(format!("{}{typed}{after}\n{}", &text[..cut], &text[cut..]));
    let line = text[..cut].matches('\n').count() as u32;
    let at = Position { line, character: typed.encode_utf16().count() as u32 };
    match satex::lsp::completion(analysis, &doc, path, at) {
        CompletionResponse::Array(items) => (items, false),
        CompletionResponse::List(l) => (l.items, l.is_incomplete),
    }
}

#[test]
fn a_list_due_at_once_loses_no_name() {
    if !support::installed() {
        return;
    }
    let (analysis, path, text) = run("koma");
    let soon = std::time::Instant::now();
    let (bare, more) = satex::util::progress::due(soon, || offers(&analysis, &path, &text, "\\textb", ""));
    let (whole, _) = offers(&analysis, &path, &text, "\\textb", "");
    let names = |items: &[CompletionItem]| items.iter().map(|i| i.label.clone()).collect::<Vec<_>>();
    assert!(more && names(&bare).contains(&"textbf".to_string()), "{more} {:?}", names(&bare));
    assert_eq!(names(&bare), names(&whole));
    let shaped = |items: &[CompletionItem]| items.iter().filter(|i| i.label_details.is_some()).count();
    assert!(shaped(&bare) == 0 && shaped(&whole) > 0, "the shapes are what takes time");
}

#[test]
fn a_whole_name_typed_is_offered_among_hundreds() {
    if !support::installed() {
        return;
    }
    let shown = support::config().conventions.completion.shown;
    let letter = |n: usize| char::from(b'a' + n as u8);
    let many: String = (0..=shown).map(|i| format!("\\def\\s{}{}{{text}}\n", letter(i / 26), letter(i % 26))).collect();
    let text = format!(
        "\\documentclass{{article}}\n\\newcommand{{\\s}}{{\\mathrm s}}\n{many}\\begin{{document}}\nText\n\n\\end{{document}}\n"
    );
    let analysis = satex::analysis::machine::Machine::analyze(&text, None, &support::config());
    let path = analysis.file_name(analysis.main_file).to_string();
    let offered = |typed: &&str| offers_now(&analysis, &path, &text, typed, "").0.iter().any(|i| i.label == typed[1..]);
    // the first answer finds out that the name needs a formula
    let lost: Vec<&str> = ["\\in", "\\pi", "\\s"].into_iter().filter(|t| !offered(t) || !offered(t)).collect();
    assert!(lost.is_empty(), "{lost:?}");
}

fn written(item: &CompletionItem) -> String {
    let edit = item.text_edit.as_ref().map(|e| match e {
        CompletionTextEdit::Edit(e) => e.new_text.clone(),
        CompletionTextEdit::InsertAndReplace(e) => e.new_text.clone(),
    });
    plain(&edit.or_else(|| item.insert_text.clone()).unwrap_or_else(|| item.label.clone()))
}

fn plain(snippet: &str) -> String {
    Regex::new(r"\$\{\d+(:[^}]*)?\}|\$\d+").unwrap().replace_all(snippet, "").into_owned()
}

fn taken(analysis: &Analysis, item: &CompletionItem) -> String {
    let data = item.data.clone().unwrap_or_default();
    if data["known"] != false {
        return written(item);
    }
    assert!(item.command.is_none(), "{}", item.label);
    let braces = satex::lsp::environment_insertion(analysis, &item.label, data["package"].as_str()).unwrap();
    let name = format!("{}}}", item.label);
    written(item).replacen(&name, &format!("{name}{}", plain(&braces)), 1)
}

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

fn probed(analysis: &Analysis, name: &str) -> Option<usize> {
    let sym = analysis.interner.lookup(name)?;
    let items = satex::analysis::probe::takes(analysis, sym).and_then(|p| p.whole())?;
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
    let declared = analysis.env.meaning(sym).as_macro().map_or(0, |m| m.parameter_text.arity as usize);
    plain.then(|| items.iter().filter(|i| matches!(i, ArgType::Mandatory)).count()).filter(|n| *n >= declared)
}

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

#[derive(Clone, Copy)]
enum Share {
    Sample(usize),
    Part { at: usize, of: usize },
}

impl Share {
    fn of<T>(self, all: Vec<T>, few: usize) -> Vec<T> {
        let (from, step, take) = match self {
            Share::Sample(n) => (0, all.len().div_ceil((n / few).max(1)).max(1), all.len()),
            Share::Part { at, of } => {
                let chunk = all.len().div_ceil(of);
                (at * chunk, 1, chunk)
            }
        };
        all.into_iter().skip(from).step_by(step).take(take).collect()
    }
}

fn typed(n: &str) -> BTreeSet<usize> {
    let first = 3.min(n.len());
    BTreeSet::from([first, (first + n.len()) / 2, n.len()])
}

fn says(item: &CompletionItem) -> bool {
    let data = item.data.clone().unwrap_or_default();
    data["args"].is_string() || data["known"] == true || written(item) != item.label
}

fn sweep(name: &str, share: Share) {
    if !support::installed() {
        return;
    }
    let t = std::time::Instant::now();
    let (analysis, path, text) = run(name);
    eprintln!("{name}: run {:?}", t.elapsed());
    let (source, manual) = (declared(&analysis), manual());
    let names: BTreeSet<&String> =
        source.keys().chain(manual.keys()).filter(|n| support::defined(&analysis, n)).collect();
    let all = names.len();
    let names = share.of(names.into_iter().collect(), 1);
    assert!(!names.is_empty(), "{name}: no name declared");
    let (mut asked, mut spent) = (0u32, std::time::Duration::ZERO);
    let mut bad: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut probing = std::time::Duration::ZERO;
    indexed(&analysis);
    // Neighbouring names begin alike: what is typed once is asked once.
    let mut heard: BTreeMap<(String, String), (Vec<CompletionItem>, bool)> = BTreeMap::new();
    let mut ask = |typed: &str, after: &str| {
        let t = std::time::Instant::now();
        let found = heard
            .entry((typed.to_string(), after.to_string()))
            .or_insert_with(|| offers_now(&analysis, &path, &text, typed, after))
            .clone();
        spent += t.elapsed();
        asked += 1;
        found
    };
    for n in &names {
        let mut seen: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for k in typed(n) {
            let (items, more) = ask(&format!("\\{}", &n[..k]), "");
            match items.iter().find(|i| i.label == **n) {
                Some(i) if says(i) => seen.entry(written(i)).or_default().push(k),
                Some(_) => {}
                None if more && k < n.len() => bad.entry("cut off").or_default().push(format!("{n}@{k}")),
                None => bad.entry("missing").or_default().push(format!("{n}@{k}")),
            }
        }
        if seen.len() > 1 {
            bad.entry("two insertions").or_default().push(format!("{n} {seen:?}"));
        }
        let t = std::time::Instant::now();
        let probe = probed(&analysis, n);
        probing += t.elapsed();
        if let Some((w, _)) = seen.iter().max_by_key(|(_, k)| k.iter().max()) {
            let got = w.trim_start_matches("\\(").matches('{').count();
            let wanted = [("against probe", probe), ("against source", source.get(*n).copied())];
            for (kind, want) in wanted.into_iter().chain([("against manual", manual.get(*n).copied())]) {
                if let Some(want) = want.filter(|w| *w != got) {
                    bad.entry(kind).or_default().push(format!("{w} want {want}"));
                }
            }
        }
        let explained = satex::queries::query::explain(&analysis, std::slice::from_ref(*n), false).ok();
        let letters = explained.and_then(|(rows, _)| Some(rows.first()?.get("args")?.as_str()?.to_string()));
        if let Some((w, letters)) = seen.iter().max_by_key(|(_, k)| k.iter().max()).zip(letters).map(|(a, l)| (a.0, l))
        {
            let got = w.trim_start_matches("\\(").matches('{').count();
            if got != letters.matches('m').count() {
                bad.entry("against explain").or_default().push(format!("{n} writes {w:?}, explain {letters:?}"));
            }
        }
        let sym = analysis.interner.lookup(n).unwrap();
        let lean = satex::queries::query::arg_letters(&analysis, sym);
        if let Some((lean, p)) = lean.zip(probe).filter(|(lean, p)| *p != lean.matches('m').count()) {
            bad.entry("lean against probe").or_default().push(format!("{n} lean {lean:?} probe {p}"));
        }
    }
    let environments = declared_environments(&analysis);
    let environments: Vec<_> = environments.iter().filter(|(n, _)| support::defined(&analysis, n)).collect();
    let environments = share.of(environments, 4);
    for (n, want) in &environments {
        let mut seen: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for k in typed(n) {
            let (items, more) = ask(&format!("\\begin{{{}", &n[..k]), "}");
            match items.iter().find(|i| i.label == **n) {
                Some(i) => seen.entry(taken(&analysis, i)).or_default().push(k),
                None if more && k < n.len() => bad.entry("cut off").or_default().push(format!("{{{n}}}@{k}")),
                None => bad.entry("missing").or_default().push(format!("{{{n}}}@{k}")),
            }
        }
        if seen.len() > 1 {
            bad.entry("two insertions").or_default().push(format!("{{{n}}} {seen:?}"));
        }
        let got = seen.keys().next().map_or(0, |w| w.split('\n').next().unwrap().matches('{').count());
        let probe = probed(&analysis, n);
        if got != **want || probe.is_some_and(|p| p != got) {
            let found = format!("{n} got {got} source {want} probe {probe:?}");
            bad.entry("environment arguments").or_default().push(found);
        }
    }
    eprintln!("{name}: {} of {all} names, {} environments", names.len(), environments.len());
    eprintln!("{name}: {asked} questions in {spent:?}, probes {probing:?}");
    for (kind, list) in &bad {
        eprintln!("== {name} {kind}: {}\n  {}", list.len(), list.join("\n  "));
    }
    if matches!(share, Share::Part { .. }) {
        inside(name, &names, &analysis, &path, &text, |n| source.get(n).or(manual.get(n)).copied().unwrap_or(0));
    }
    let wrong =
        ["missing", "two insertions", "lean against probe", "against explain"].map(|k| bad.remove(k).map(|l| (k, l)));
    let wrong: Vec<_> = wrong.into_iter().flatten().collect();
    assert!(wrong.is_empty(), "{name}: {wrong:#?}");
}

fn inside(
    name: &str,
    names: &[&String],
    analysis: &Analysis,
    path: &str,
    text: &str,
    declared: impl Fn(&String) -> usize,
) {
    let mut inside: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let t = std::time::Instant::now();
    let step = if std::env::var_os("SATEX_OFFERS_ALL").is_some() { 1 } else { 6 };
    for n in names.iter().step_by(step) {
        let count = declared(n).max(probed(analysis, n).unwrap_or(0));
        let braced = (0..=count).map(|k| (format!("\\{n}{}{{", "{}".repeat(k)), "}", format!("{{{k}")));
        for (typed, close, place) in braced.chain([(format!("\\{n}["), "]", "[".to_string())]) {
            let (items, _) = offers_now(analysis, path, text, &typed, close);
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

const SAMPLE: usize = 12;

#[test]
fn thesis() {
    sweep("thesis", Share::Sample(SAMPLE));
}

#[test]
fn slides() {
    sweep("slides", Share::Sample(SAMPLE));
}

#[test]
fn koma() {
    sweep("koma", Share::Sample(SAMPLE));
}

/// Every name of the three documents, in the slow tier (tests/slow.txt).
mod every {
    macro_rules! parts {
        ($($doc:ident of $of:tt: $($part:ident $at:literal)*;)*) => {
            $(mod $doc {
                const OF: usize = $of;
                $(#[test]
                fn $part() {
                    super::super::sweep(stringify!($doc), super::super::Share::Part { at: $at, of: OF });
                })*
            })*
        };
    }
    parts! {
        thesis of 8: part_0 0 part_1 1 part_2 2 part_3 3 part_4 4 part_5 5 part_6 6 part_7 7;
        slides of 8: part_0 0 part_1 1 part_2 2 part_3 3 part_4 4 part_5 5 part_6 6 part_7 7;
        koma of 16: part_0 0 part_1 1 part_2 2 part_3 3 part_4 4 part_5 5 part_6 6 part_7 7 part_8 8 part_9 9
            part_10 10 part_11 11 part_12 12 part_13 13 part_14 14 part_15 15;
    }
}

fn bare(snippet: &str) -> String {
    Regex::new(r"\$\{\d+(:[^}]*)?\}|\$\d+").unwrap().replace_all(snippet, "").into_owned()
}

fn read(tag: &str, text: &str) -> (Analysis, String) {
    let dir = support::tmp_root().join(format!("satex-offer-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    std::fs::write(&main, text).unwrap();
    let analysis = satex::analysis::machine::Machine::analyze(text, Some(&main), &support::config());
    (analysis, main.display().to_string())
}

fn ask(tag: &str, text: &str, edited: &str, typed: &str, after: &str) -> Vec<CompletionItem> {
    asking(tag, text)(edited, typed, after)
}

/// One run of `text`, asked as often as a test needs.
fn asking(tag: &str, text: &str) -> impl Fn(&str, &str, &str) -> Vec<CompletionItem> + use<> {
    let (analysis, path) = read(tag, text);
    std::fs::remove_dir_all(Path::new(&path).parent().unwrap()).ok();
    move |edited, typed, after| offers(&analysis, &path, edited, typed, after).0
}

fn document(preamble: &str) -> String {
    format!("\\documentclass{{article}}\n{preamble}\\begin{{document}}\nText\n\\end{{document}}\n")
}

#[test]
fn listings_leaves_the_document_its_commands() {
    let text = document("\\usepackage{listings}\n").replace("article", "scrartcl");
    let items = ask("listings", &text, &text, "\\sec", "");
    assert!(items.iter().any(|i| i.label == "section"), "{} items", items.len());
}

#[test]
fn a_preamble_command_is_written_with_its_argument() {
    let text = document("");
    let run = asking("usepackage", &text);
    for typed in ["\\use", "\\usepack", "\\usepackage"] {
        let items = run(&text, typed, "");
        let item = items.iter().find(|i| i.label == "usepackage").unwrap_or_else(|| panic!("offered after {typed}"));
        assert_eq!(written(item), "usepackage{}", "after {typed}");
    }
}

#[test]
fn a_command_without_arguments_offers_none() {
    let text = document("\\usepackage{blindtext}\n\\usepackage{tikz}\n");
    let run = asking("blind", &text);
    let items = run(&text, "\\Blinddocu", "");
    let item = items.iter().find(|i| i.label == "Blinddocument").expect("offered");
    assert_eq!(written(item), "Blinddocument");
    let inside = run(&text, "\\Blinddocument{", "}");
    assert!(inside.is_empty(), "{:?}", inside.iter().map(kind).collect::<BTreeSet<_>>());
    let colors = run(&text, "\\textcolor{", "}");
    assert!(colors.iter().any(|i| i.label == "red"), "{} items", colors.len());
    let keys = run(&text, "\\tikzset{", "}");
    assert!(keys.iter().any(|i| i.label == "draw"), "{} items", keys.len());
}

#[test]
fn a_package_typed_since_the_run_brings_its_names() {
    let (before, now) = (document(""), document("\\usepackage{blindtext}\n"));
    let items = ask("brought", &before, &now, "\\blinddoc", "");
    let item = items.iter().find(|i| i.label == "Blinddocument").expect("offered");
    assert!(item.additional_text_edits.is_none(), "{item:?}");
}

fn reads(analysis: &Analysis, name: &str) -> Option<Vec<ArgType>> {
    let sym = analysis.interner.lookup(name)?;
    satex::queries::query::call_items(analysis, sym, true)
}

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
        let mandatory = |items: &Vec<ArgType>| items.iter().filter(|i| **i == ArgType::Mandatory).count();
        if got.as_ref().is_none_or(|got| *got != want && mandatory(got) < mandatory(&want)) {
            lost.push(format!("\\{n}: {want:?} became {got:?}"));
        }
    }
    eprintln!("{known} preamble commands with arguments, {} lost", lost.len());
    assert!(known > 20, "{known}");
    assert!(lost.is_empty(), "{}", lost.join("\n"));
    let class = reads(&whole, "documentclass").unwrap_or_default();
    assert!(class.contains(&ArgType::Mandatory), "{class:?}");
}

#[test]
fn every_source_writes_a_name_the_same() {
    if !support::installed() {
        return;
    }
    let fields = |args: &str| args.matches('m').count();
    let braces = |i: &CompletionItem| written(i).matches("{}").count();
    let (whole, main) = read("kept", &document("\\usepackage{graphicx}\n\\usepackage{booktabs}\n"));
    satex::queries::query::probe_offered(&whole, false);
    let rows = satex::queries::query::scope_lean(&whole, true);
    for (name, want) in [("usepackage", 1), ("documentclass", 1), ("section", 1), ("frac", 2), ("includegraphics", 1)] {
        let row = rows.iter().find(|r| r["name"].as_str() == Some(format!("\\{name}").as_str())).expect(name);
        let args = row.get("args").and_then(|a| a.as_str()).unwrap_or_default();
        assert_eq!(fields(args), want, "the kept list's {name}: {args:?}");
        let items = offers(&whole, &main, &document(""), &format!("\\{name}"), "").0;
        let item = items.iter().find(|i| i.label == name).expect(name);
        assert_eq!(braces(item), want, "the server's {name}: {}", written(item));
    }
    let now = document("\\usepackage{xcolor}\n\\usepackage{hyperref}\n");
    let (before, after) = (read("before", &document("")), read("after", &now));
    for name in ["definecolor", "colorlet", "hypersetup", "autoref"] {
        let ask = |(a, path): &(Analysis, String)| {
            let items = offers(a, path, &now, &format!("\\{name}"), "").0;
            let item = items.iter().find(|i| i.label == name)?;
            let data = item.data.clone().unwrap_or_default();
            match data["args"].is_string() || data["known"] == true {
                true => Some(written(item)),
                false => satex::lsp::insertion(a, name, data["package"].as_str(), &[]).map(|s| bare(&s)),
            }
        };
        let (index, run) = (ask(&before), ask(&after));
        assert!(run.is_some() && index == run, "{name}: the index {index:?}, the run {run:?}");
    }
}

const WRITES: [(&str, &str); 10] = [
    ("usepackage", "usepackage{}"),
    ("includegraphics", "includegraphics{}"),
    ("subsection", "subsection{}"),
    ("section", "section{}"),
    ("caption", "caption{}"),
    ("footnote", "footnote{}"),
    ("ref", "ref{}"),
    ("newcommand", "newcommand{}{}"),
    ("maketitle", "maketitle"),
    ("noindent", "noindent"),
];

/// What `source` writes for `name`, where it knows or where the item taken asks `run`.
#[allow(clippy::too_many_arguments)]
fn writes_so(
    wrong: &mut Vec<String>,
    blank: &Analysis,
    source: &str,
    run: &Analysis,
    name: &str,
    known: Option<String>,
    package: Option<&str>,
) {
    use satex::lsp::insertion;
    let writes = WRITES.iter().find(|w| w.0 == name).unwrap().1;
    let class = ["article.cls".to_string()];
    let unread = if std::ptr::eq(run, blank) { &class[..] } else { &[] };
    let taken = || insertion(run, name, package, unread).map_or_else(|| name.to_string(), |s| bare(&s));
    let got = Some(known.clone().unwrap_or_else(taken));
    if got.as_deref() != Some(writes) {
        wrong.push(format!("{source}: \\{name}: known {known:?}, taken {got:?}, want {writes}"));
    }
}

#[test]
fn a_list_that_does_not_know_the_arguments_says_so() {
    if !support::installed() {
        return;
    }
    use satex::queries::query::{probe_offered, scope_lean};
    let loads = document("\\usepackage{graphicx}\n");
    let blank = satex::analysis::machine::Machine::analyze("", None, &support::config());
    let (whole, _) = read("listed", &loads);
    let mut wrong = Vec::new();
    let letters = |name: &str, args: &str| format!("{name}{}", "{}".repeat(args.matches('m').count()));
    for (source, run, probe) in
        [("before a run", &blank, false), ("after a run", &whole, false), ("once idle", &whole, true)]
    {
        if probe {
            probe_offered(run, false);
        }
        let rows = scope_lean(run, true);
        for (name, _) in WRITES {
            let Some(row) = rows.iter().find(|r| r["name"].as_str() == Some(format!("\\{name}").as_str())) else {
                assert!(source == "before a run", "{source}: no \\{name}");
                continue;
            };
            let args = row.get("args").and_then(|a| a.as_str());
            writes_so(&mut wrong, &blank, source, run, name, args.map(|a| letters(name, a)), None);
            if probe && !matches!(name, "maketitle") {
                assert!(args.is_some(), "the idle work knows \\{name}");
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The item taken writes the arguments `source` does not know: a run of `text` asked at `path`, or of nothing.
fn taken_so(source: &str, of: Option<&str>) {
    if !support::installed() {
        return;
    }
    let blank = satex::analysis::machine::Machine::analyze("", None, &support::config());
    let loads = document("\\usepackage{graphicx}\n");
    let asked = of.map(|text| (read(source.split(' ').next_back().unwrap(), text), text.to_string()));
    let (run, path, text) = match &asked {
        Some(((run, path), text)) => (run, path.as_str(), text.as_str()),
        None => (&blank, "main.tex", loads.as_str()),
    };
    let mut wrong = Vec::new();
    for (name, _) in WRITES {
        let items = offers(run, path, text, &format!("\\{name}"), "").0;
        let item = items.iter().find(|i| i.label == name).unwrap_or_else(|| panic!("{source}: no \\{name}"));
        let data = item.data.clone().unwrap_or_default();
        let known = data["args"].is_string() || data["known"] == true || written(item) != name;
        let package = data["package"].as_str();
        writes_so(&mut wrong, &blank, source, run, name, known.then(|| written(item)), package);
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_preambles_names_taken_before_a_run_say_their_arguments() {
    taken_so("the preamble's names", None);
}

#[test]
fn a_package_not_loaded_says_its_arguments() {
    taken_so("a package not loaded", Some(&document("")));
}

#[test]
fn the_runs_items_say_their_arguments() {
    taken_so("the run's", Some(&document("\\usepackage{graphicx}\n")));
}

#[test]
fn a_common_command_leads_with_its_package() {
    if !support::installed() {
        return;
    }
    let (text, run) = (document(""), asking("common", &document("")));
    for (typed, name, load) in [
        ("\\includegraphic", "includegraphics", "{graphicx}"),
        ("\\rotatebo", "rotatebox", "{graphicx}"),
        ("\\textcolo", "textcolor", "{xcolor}"),
        ("\\toprul", "toprule", "{booktabs}"),
        ("\\Blinddocumen", "Blinddocument", "{blindtext}"),
        ("\\usetikzlibrar", "usetikzlibrary", "{tikz}"),
        ("\\sethlcolo", "sethlcolor", "{soul}"),
        ("\\captionsetu", "captionsetup", "{caption}"),
    ] {
        let items = run(&text, typed, "");
        assert_eq!(listed(items.clone()).first().map(String::as_str), Some(name), "{typed}");
        let item = items.iter().find(|i| i.label == name).unwrap();
        let edits = item.additional_text_edits.clone().unwrap_or_default();
        assert!(edits.iter().any(|e| e.new_text.contains(load)), "{typed}: {edits:?}");
    }
}

fn listed(mut items: Vec<CompletionItem>) -> Vec<String> {
    items.sort_by_key(|i| (i.sort_text.clone().unwrap_or_else(|| i.label.clone()), i.label.clone()));
    items.into_iter().map(|i| i.label).collect()
}

#[test]
fn offers_are_ordered_by_what_fits() {
    if !support::installed() {
        return;
    }
    let text = document("\\usepackage{xcolor}\n").replace("Text\n", "\\begin{enumerate}\n\\item one\n");
    let run = asking("order", &text);
    let ends = run(&text, "\\end{", "}");
    let closing = ends.iter().find(|i| i.label == "enumerate").map(written);
    assert_eq!(closing.as_deref(), Some("enumerate"), "the text's brace stays the only one");
    assert_eq!(listed(ends)[0], "enumerate");
    let begins = listed(run(&text, "\\begin{", "}"));
    let at = |n: &str| begins.iter().position(|b| b == n).unwrap_or_else(|| panic!("{n} offered"));
    assert!(at("enumerate") < at("table"), "the document uses it");
    assert!(at("table") < at("tabbing") && at("tabular") < at("tabbing"), "{begins:?}");
    let colors = listed(run(&text, "\\color{", "}"));
    assert_eq!(colors.last().map(String::as_str), Some("."), "{colors:?}");
}

#[test]
fn names_of_other_packages_are_ordered_by_use() {
    if !support::installed() {
        return;
    }
    let text = document("");
    let run = asking("geo", &text);
    for (typed, name) in [("\\geo", "geometry"), ("\\lipsu", "lipsum"), ("\\xspac", "xspace")] {
        let mut items = run(&text, typed, "");
        items.retain(|i| i.additional_text_edits.is_some());
        let found = listed(items.clone());
        assert_eq!(found.first().map(String::as_str), Some(name), "{found:?}");
        let load = items.iter().find(|i| i.label == name).and_then(|i| i.additional_text_edits.clone());
        assert!(load.unwrap_or_default().iter().any(|e| e.new_text == format!("\\usepackage{{{name}}}\n")), "{name}");
    }
}

#[test]
fn the_text_brings_its_names_before_a_run() {
    if !support::installed() {
        return;
    }
    let (after, path, text) = run("thesis");
    let blank = satex::analysis::machine::Machine::analyze("", None, &support::config());
    let names = |analysis: &Analysis, unread| {
        let until = std::time::Instant::now() + support::under_load(std::time::Duration::from_secs(60));
        loop {
            indexed(analysis);
            let rows = satex::lsp::names_offered(analysis, unread, true);
            if rows.iter().any(|r| r.get("load") == Some(&true.into())) || std::time::Instant::now() > until {
                return rows;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    };
    let (before, ran) = (names(&blank, Some((path.as_str(), text.as_str()))), names(&after, None));
    let field = |r: &satex::queries::query::Record, k: &str| r.get(k).and_then(|v| v.as_str()).map(str::to_string);
    let find = |rows: &[satex::queries::query::Record], name: &str| {
        rows.iter().find(|r| field(r, "name").as_deref() == Some(name)).cloned()
    };
    let must = |args: Option<String>| args.map(|a| a.matches('m').count());
    for (name, args) in [("\\subsection", 1), ("\\maketitle", 0), ("\\includegraphics", 1), ("\\usetikzlibrary", 1)] {
        let row = find(&before, name).unwrap_or_else(|| panic!("{name} is brought by the text"));
        assert_eq!(row.get("load"), Some(&false.into()), "{name}");
        assert!(must(field(&row, "args")).is_none_or(|n| n == args), "{row:?}");
    }
    for name in ["\\subsection", "\\includegraphics"] {
        assert!(find(&before, name).unwrap().contains_key("prior"), "{name} ranks with the common ones");
    }
    let bare = names(&blank, Some(("main.tex", "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n")));
    let color = find(&bare, "\\textcolor").expect("offered with its load");
    assert_eq!((field(&color, "package").as_deref(), color.get("load")), (Some("xcolor"), Some(&true.into())));
    let chapter = find(&bare, "\\chapter").expect("offered with its class");
    assert_eq!((field(&chapter, "class").as_deref(), chapter.get("load")), (Some("book"), None));
    let brought: Vec<_> = before.iter().filter(|r| r.get("load") == Some(&false.into())).collect();
    let (mut gone, mut wrong) = (Vec::new(), Vec::new());
    for row in &brought {
        let name = field(row, "name").unwrap();
        let known = after.interner.lookup(&name[1..]).map(|s| after.env.meaning(s));
        if known.is_none_or(|m| matches!(m, satex::engine::tex::Meaning::Undefined)) {
            gone.push(name);
        } else if let (Some(said), Some(is)) =
            (must(field(row, "args")), must(find(&ran, &name).and_then(|r| field(&r, "args"))))
            && said != is
        {
            wrong.push(format!("{name}: {said}, the run says {is}"));
        }
    }
    eprintln!("{} names brought, {} not in force after the run: {gone:?}", brought.len(), gone.len());
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert!(gone.len() * 10 < brought.len(), "{} of {} taken back: {gone:?}", gone.len(), brought.len());
}

#[test]
fn a_name_of_another_class_comes_last_with_its_class() {
    if !support::installed() {
        return;
    }
    let items = ask("class", &document(""), &document(""), "\\chapte", "");
    let item = items.iter().find(|i| i.label == "chapter").expect("offered");
    assert_eq!((item.detail.as_deref(), &item.additional_text_edits), (Some("(book class)"), &None));
    let classes = |i: &&CompletionItem| i.data.as_ref().is_some_and(|d| d.get("class").is_some());
    let last = listed(items.iter().filter(classes).cloned().collect());
    assert!(!last.is_empty() && listed(items.clone()).ends_with(&last), "{:?}", listed(items));
}

#[test]
fn a_name_typed_is_offered_whatever_else_holds_it() {
    if !support::installed() {
        return;
    }
    let text = document("\\usepackage{tikz}\n").replace("Text\n", "Text\n\n\\renewcommand{\\textbf}[2]{#1#2}\n");
    let (analysis, path) = read("later", &text);
    let (before, _) = text.split_once("\n\\renewcommand").unwrap();
    let at = Position { line: before.matches('\n').count() as u32, character: 5 };
    let doc = Text::new(text.replace("Text\n\n\\renewcommand", "Text\n\\text\n\\renewcommand"));
    let items = match satex::lsp::completion(&analysis, &doc, &path, at) {
        CompletionResponse::Array(items) => items,
        CompletionResponse::List(l) => l.items,
    };
    assert!(items.iter().any(|i| i.label == "textbf"), "{} items", items.len());
    for name in ["write", "if"] {
        for k in 2..=name.len() {
            let (items, more) = offers(&analysis, &path, &text, &format!("\\{}", &name[..k]), "");
            let found = items.iter().any(|i| i.label == name);
            assert!(found || more && k < name.len(), "{name}@{k}: {} items, more {more}", items.len());
        }
    }
}
