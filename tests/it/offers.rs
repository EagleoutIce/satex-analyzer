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

/// The installation's index, built now. A list never waits for one still being built, so a test that asks a list has
/// it first: else the answer hangs on which test filled the suite's cache before.
fn indexed(analysis: &Analysis) {
    satex::queries::query::run(analysis, satex::queries::query::Query::Exports, &satex::queries::query::Filter::Always);
}

/// The items offered after `typed`, on a line of its own at the body's end, and whether more would come.
fn offers(analysis: &Analysis, path: &str, text: &str, typed: &str, after: &str) -> (Vec<CompletionItem>, bool) {
    // another test's run with a definer of its own drops the index in between: the list then lacks its names and says
    // it is not all, and an editor asks again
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

/// [`offers`], once the index is there: a sweep asks thousands of times, and each time [`indexed`] lists every name
/// installed.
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

/// A list is worth its best names soon more than each of them whole. One that is due at once has every name
/// of the whole list, as the run has it, and says that it is not all, so the next key asks again. Bug pinned: each key
/// of a word typed fast waited for the usage lines of 300 names, one list behind the other, up to 0.6 s.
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

/// What accepting `item` writes.
fn written(item: &CompletionItem) -> String {
    let edit = item.text_edit.as_ref().map(|e| match e {
        CompletionTextEdit::Edit(e) => e.new_text.clone(),
        CompletionTextEdit::InsertAndReplace(e) => e.new_text.clone(),
    });
    plain(&edit.or_else(|| item.insert_text.clone()).unwrap_or_else(|| item.label.clone()))
}

/// `snippet` without its fields.
fn plain(snippet: &str) -> String {
    Regex::new(r"\$\{\d+(:[^}]*)?\}|\$\d+").unwrap().replace_all(snippet, "").into_owned()
}

/// What taking the environment `item` writes. One that does not know its braces says so (`data.known`), and the
/// client asks for them. No command goes with it: an editor that does not know it would report an error.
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
    // a call with fewer arguments than the parameter text has went astray in the body
    let declared = analysis.env.meaning(sym).as_macro().map_or(0, |m| m.parameter_text.arity as usize);
    plain.then(|| items.iter().filter(|i| matches!(i, ArgType::Mandatory)).count()).filter(|n| *n >= declared)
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

/// Which of a document's names a sweep asks for.
#[derive(Clone, Copy)]
enum Share {
    /// This many commands and a quarter as many environments, spread evenly over the alphabet.
    Sample(usize),
    /// Every `of`-th from the `at`-th on, and what is offered inside the arguments of a sixth of them.
    Part { at: usize, of: usize },
}

impl Share {
    fn of<T>(self, all: Vec<T>, few: usize) -> Vec<T> {
        let (from, step) = match self {
            Share::Sample(n) => (0, all.len().div_ceil((n / few).max(1)).max(1)),
            Share::Part { at, of } => (at, of),
        };
        all.into_iter().skip(from).step_by(step).collect()
    }
}

/// The letters of `n` typed: the first three (where completion of names not loaded begins), half of the rest, all.
fn typed(n: &str) -> BTreeSet<usize> {
    let first = 3.min(n.len());
    BTreeSet::from([first, (first + n.len()) / 2, n.len()])
}

/// Whether `item` says what its command reads: one that does not is written bare until the server knows.
fn says(item: &CompletionItem) -> bool {
    let data = item.data.clone().unwrap_or_default();
    data["args"].is_string() || data["known"] == true || written(item) != item.label
}

/// Asks for the commands and environments a document's files and the LaTeX2e manual declare, by three lengths of each
/// name, over one run. Wrong are: a name neither offered nor said to be cut off, or not offered though typed whole; two
/// insertions of one name; braces other than `explain` shows; and arguments of the lean list a trial call does not read. The declarations are read by
/// patterns, so what differs from them is printed, not asserted, and so is what is offered inside an argument.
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
    let mut ask = |typed: &str, after: &str| {
        let t = std::time::Instant::now();
        let found = offers_now(&analysis, &path, &text, typed, after);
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
        // completion writes the braces `satex explain` shows: one signature for both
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

/// Prints the kinds of things offered inside each argument, and after the last, of a sixth of `names` (each question
/// may probe); SATEX_OFFERS_ALL=1 asks for all.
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

/// Commands a sweep of the fast tier asks for: with six environments about ninety questions.
const SAMPLE: usize = 24;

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

/// A snippet as typed, its fields left empty.
fn bare(snippet: &str) -> String {
    Regex::new(r"\$\{\d+(:[^}]*)?\}|\$\d+").unwrap().replace_all(snippet, "").into_owned()
}

/// `text`, run as a `main.tex` of its own, and its path: a list is asked of the file the run read.
fn read(tag: &str, text: &str) -> (Analysis, String) {
    let dir = support::tmp_root().join(format!("satex-offer-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    std::fs::write(&main, text).unwrap();
    let analysis = satex::analysis::machine::Machine::analyze(text, Some(&main), &support::config());
    (analysis, main.display().to_string())
}

/// `text`, run as `main.tex`, and what is offered after `typed` in `edited` (the text now, which the run may not know).
fn ask(tag: &str, text: &str, edited: &str, typed: &str, after: &str) -> Vec<CompletionItem> {
    let (analysis, path) = read(tag, text);
    let found = offers(&analysis, &path, edited, typed, after).0;
    std::fs::remove_dir_all(Path::new(&path).parent().unwrap()).ok();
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
    satex::queries::query::call_items(analysis, sym, true)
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
        // a state before the preamble may show more of it: `\\documentclass` is an error from the class on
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

/// One insertion whichever list a name is offered from: the server's after a run, the names in force the page keeps
/// (`args` of the lean scope), and the installation's index before a run read its package.
#[test]
fn every_source_writes_a_name_the_same() {
    if !support::installed() {
        return;
    }
    let fields = |args: &str| args.matches('m').count();
    let braces = |i: &CompletionItem| written(i).matches("{}").count();
    // asked of the page's list first, before any question to the server probed the name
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
    // a package's names: from the index before a run read it, and from the run after
    let now = document("\\usepackage{xcolor}\n\\usepackage{hyperref}\n");
    let (before, after) = (read("before", &document("")), read("after", &now));
    for name in ["definecolor", "colorlet", "hypersetup", "autoref"] {
        // an item that does not know the arguments has them asked once it is taken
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

/// Every source of an offer says what a command takes or that this is not known, never "none" for "not known", and
/// [`satex::lsp::insertion`], asked as such an item is taken, says it. Bug pinned (`\\usepackage`, four
/// times, then three other commands): each source wrote the bare name, or the braces a macro inside it reads first.
#[test]
fn a_source_that_does_not_know_the_arguments_says_so() {
    if !support::installed() {
        return;
    }
    use satex::lsp::insertion;
    use satex::queries::query::{probe_offered, scope_lean};
    let want = [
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
    let loads = document("\\usepackage{graphicx}\n");
    // a server's run of no document answers for one it has not read yet
    let blank = satex::analysis::machine::Machine::analyze("", None, &support::config());
    let ((plain, at_plain), (whole, at_whole)) = (read("plain", &document("")), read("whole", &loads));
    let mut wrong = Vec::new();
    // An item's own text where it knows, else what the server says once it is taken, else the name alone: all a
    // page can write of a call no state lets one make (`\\maketitle` without a title is an error). Before a run the
    // text's class is still to read.
    let class = ["article.cls".to_string()];
    let mut check = |source: &str, run: &Analysis, name: &str, known: Option<String>, package: Option<&str>| {
        let writes = want.iter().find(|w| w.0 == name).unwrap().1;
        let unread = if std::ptr::eq(run, &blank) { &class[..] } else { &[] };
        let taken = || insertion(run, name, package, unread).map_or_else(|| name.to_string(), |s| bare(&s));
        let got = Some(known.clone().unwrap_or_else(taken));
        if got.as_deref() != Some(writes) {
            wrong.push(format!("{source}: \\{name}: known {known:?}, taken {got:?}, want {writes}"));
        }
    };
    let letters = |name: &str, args: &str| format!("{name}{}", "{}".repeat(args.matches('m').count()));
    for (source, run, probe) in
        [("before a run", &blank, false), ("after a run", &whole, false), ("once idle", &whole, true)]
    {
        if probe {
            probe_offered(run, false);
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
    for (source, run, path, text) in [
        ("the preamble's names", &blank, "main.tex", &loads),
        ("a package not loaded", &plain, &*at_plain, &document("")),
        ("the run's", &whole, &*at_whole, &loads),
    ] {
        for (name, _) in want {
            let items = offers(run, path, text, &format!("\\{name}"), "").0;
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
/// `\\textcolonmonetary`, and graphics was loaded for `\\includegraphics`, which reads no keys. The packages come from
/// what the installed files load, no setting names one: xcolor has all of color, graphics is a part of graphicx, soul-ori
/// of soul.
#[test]
fn a_common_command_leads_with_its_package() {
    if !support::installed() {
        return;
    }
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
/// `list`, environments in alphabetical order, a first entry that read as a bare "#000000" (testers, 2026-12-24), and no
/// colour at all while the `enumerate` was open: `\\protect` stayed `\\noexpand` after the last page's writes.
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
/// pinned: `\\geo` offered `\\geografi`, whose package no other loads, before `\\geometry`. A name comes from the package
/// that defines it for good, whatever its definer. Bugs pinned: `\\lipsum` (`\\NewDocumentCommand`) was not offered at all,
/// and `\\xspace` loaded hyperref.
#[test]
fn names_of_other_packages_are_ordered_by_use() {
    if !support::installed() {
        return;
    }
    let text = document("");
    for (typed, name) in [("\\geo", "geometry"), ("\\lipsu", "lipsum"), ("\\xspac", "xspace")] {
        // what the document has comes before them, however it fits (article's `\\indexspace` for `\\xspac`)
        let mut items = ask("geo", &text, &text, typed, "");
        items.retain(|i| i.additional_text_edits.is_some());
        let found = listed(items.clone());
        assert_eq!(found.first().map(String::as_str), Some(name), "{found:?}");
        let load = items.iter().find(|i| i.label == name).and_then(|i| i.additional_text_edits.clone());
        assert!(load.unwrap_or_default().iter().any(|e| e.new_text == format!("\\usepackage{{{name}}}\n")), "{name}");
    }
}

/// The names a document's class and packages bring are known from its text alone, before a run has read it, and a run
/// confirms them: each says the arguments the run finds, and few are taken back. What authors type most of what nothing
/// loads is offered with its package. Bugs pinned: until the first run ended `\\subsectio` completed to
/// `\\subsectionmark`, and `\\textcolo` to `\\textcolonmonetary`, without xcolor (2026-12-24).
#[test]
fn the_text_brings_its_names_before_a_run() {
    if !support::installed() {
        return;
    }
    let (after, path, text) = run("thesis");
    let blank = satex::analysis::machine::Machine::analyze("", None, &support::config());
    // an index not built yet is made by another thread
    let names = |analysis: &Analysis, unread| {
        let started = std::time::Instant::now();
        loop {
            indexed(analysis);
            let rows = satex::lsp::names_offered(analysis, unread, true);
            if rows.iter().any(|r| r.get("load") == Some(&true.into())) || started.elapsed().as_secs() > 60 {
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
        // `None`: the page asks
        assert!(must(field(&row, "args")).is_none_or(|n| n == args), "{row:?}");
    }
    for name in ["\\subsection", "\\includegraphics"] {
        assert!(find(&before, name).unwrap().contains_key("prior"), "{name} ranks with the common ones");
    }
    // not loaded by thesis.tex, neither before nor after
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

/// What only another class has is offered after every other name, its class said and no package loaded. Bug pinned:
/// `\\chapte` in an article offered `\\chapter` with `\\usepackage{book}`.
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

/// A name is offered by what it means where it is typed, so a later definition of a name the format has
/// leaves the format's at the earlier place; and a name typed whole is listed however many longer ones rank before
/// it. Bug pinned: `\writ` offered no `\write` (the kernel wraps it at `\end{document}`), `\if` no `\if`.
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
