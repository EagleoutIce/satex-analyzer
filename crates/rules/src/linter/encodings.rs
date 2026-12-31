//! Letters and symbols that the encoding in force does not have. LaTeX raises the errors; the trees say which
//! encoding has each one.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::analysis::facts::Code;
use crate::caches::distribution::files_with;
use crate::engine::source::{byte_of_col, columns};
use crate::engine::tex::Span;
use crate::fixed::HashSet;
use crate::linter::fix::{Applicability, Edit, Fix, Pos, Scan};
use crate::linter::shared::{document_start, is_error, requested_at};
use crate::linter::{Category, Ref, Report, Rule, Severity, Source};
use crate::project::config::Engine;

pub static RULES: &[Rule] = &[Rule {
    code: Code::LetterOutsideEncoding,
    since: "0.2.11",
    category: Category::Correctness,
    severity: Severity::Error,
    summary: "letter that the font encoding does not have",
    explanation: "\
A font encoding says which letters and symbols a font can set.  OT1, LaTeX's default, and T1 have the Latin
letters only: Greek is in LGR, Cyrillic in T2A and its relatives.  A letter the encoding in force does not have
stops pdflatex (`Unicode character … not set up for use with LaTeX`, `Command … unavailable in encoding …`), and
the letter is missing from the PDF.

The rule reads in your TeX installation which encodings have each letter.  It reports once for each encoding that
is missing, names the letters and lists the other places.

Fix by giving `fontenc` that encoding.  Put it before the last option, so that the default for all other text stays:
`\\usepackage[LGR,T1]{fontenc}`.  For another alphabet this alone is not enough: the text must also be switched to
the encoding, as the fix does with `\\fontencoding{LGR}\\selectfont`, or as babel or the packages textalpha and
alphabeta do.  T1 is different: it is LaTeX's Latin encoding, so it becomes the default.

LuaTeX and XeTeX use Unicode fonts, where `missing-character` reports the letters a font lacks.",
    references: &[Ref { source: Source::Fntguide, at: "2" }, Ref { source: Source::Source2e, at: "utf8ienc.dtx" }],
    fixes: &[Applicability::Unsafe],
    engines: &[Engine::PdfTeX],
    run: letter_outside_encoding,
}];

/// What LaTeX's error says it could not set.
enum Lacking<'a> {
    Char(u32),
    Command(&'a str, &'a str),
}

fn lacking(headline: &str) -> Option<Lacking<'_>> {
    let said = headline.split_once("LaTeX Error: ")?.1;
    if let Some(rest) = said.strip_prefix("Unicode character ") {
        let (_, rest) = rest.split_once("(U+")?;
        let (hex, rest) = rest.split_once(')')?;
        rest.trim_start().starts_with("not set up").then(|| u32::from_str_radix(hex, 16).ok())?.map(Lacking::Char)
    } else {
        let (name, rest) = said.strip_prefix("Command ")?.split_once(" unavailable in encoding ")?;
        Some(Lacking::Command(name.strip_prefix('\\')?, rest.split('.').next()?))
    }
}

/// The argument of each `\name` in `text`, then of the group after it.
fn declarations<'a>(text: &'a str, name: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
    text.lines().filter_map(move |line| {
        let rest = line.split('%').next()?.split_once(name)?.1.trim_start_matches('*').trim_start();
        let (first, rest) = match rest.strip_prefix('{') {
            Some(braced) => braced.split_once('}')?,
            None => rest.split_at(1 + rest.get(1..)?.find(|c: char| !c.is_ascii_alphabetic())?),
        };
        Some((first.trim(), rest.trim_start().strip_prefix('{')?.split_once('}')?.0.trim()))
    })
}

/// The files of the trees that declare which encoding has which letter.
struct Trees {
    defs: Vec<String>,
    /// Encoding (upper case) and text of each `<encoding>enc.dfu`.
    dfus: Vec<(String, String)>,
    /// Font definition files, lower case.
    fds: BTreeSet<String>,
}

impl Trees {
    fn of(roots: &[PathBuf]) -> Trees {
        let read = |path: &Path| crate::project::overlay::read_to_string(path).ok();
        let named = |ext: &str| {
            let mut found = files_with(roots, ext);
            found.sort();
            found
        };
        Trees {
            defs: named("enc.def").iter().filter_map(|(_, p)| read(p)).collect(),
            dfus: (named("enc.dfu").iter())
                .filter_map(|(n, p)| Some((n.strip_suffix("enc.dfu")?.to_uppercase(), read(p)?)))
                .collect(),
            fds: named(".fd").into_iter().map(|(n, _)| n.to_lowercase()).collect(),
        }
    }

    /// The encodings that declare the command `name`.
    fn declaring(&self, name: &str) -> BTreeSet<String> {
        let kinds = ["\\DeclareTextSymbol", "\\DeclareTextCommand", "\\DeclareTextAccent", "\\DeclareTextComposite"];
        let mut out = BTreeSet::new();
        for text in self.defs.iter().filter(|t| t.contains(name)) {
            for kind in kinds {
                let found = declarations(text, kind).filter(|(cs, _)| cs.strip_prefix('\\') == Some(name));
                out.extend(found.map(|(_, encoding)| encoding.to_string()));
            }
        }
        out
    }

    /// The encodings that have the character `code`, and the command it stands for.
    fn having(&self, code: u32) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        for (encoding, text) in &self.dfus {
            let found = declarations(text, "\\DeclareUnicodeCharacter")
                .find(|(hex, _)| u32::from_str_radix(hex, 16) == Ok(code));
            if found.is_some() {
                out.insert(encoding.clone());
            }
        }
        out
    }

    /// How many font families have the encoding: PDF strings and Unicode have no font definitions.
    fn families(&self, encoding: &str) -> usize {
        let start = encoding.to_lowercase();
        self.fds.iter().filter(|f| f.starts_with(&start)).count()
    }
}

struct At {
    span: Span,
    /// As the source has it: the character, or `\name`.
    written: String,
    math: bool,
}

struct Group {
    current: String,
    places: Vec<At>,
}

fn letter_outside_encoding(report: &mut Report) {
    let analysis = report.analysis();
    let view = report.text();
    let loaded: Vec<String> = (analysis.facts.loads.iter())
        .filter(|l| l.name == "fontenc")
        .flat_map(|l| l.options.iter().map(|o| o.trim().to_string()))
        .collect();
    let body = view.ours().find_map(|i| view.font(i)).map(|f| f.encoding.to_string()).filter(|e| !e.is_empty());
    let body = body.or_else(|| loaded.last().cloned()).unwrap_or_else(|| "OT1".into());
    let mut found = Vec::new();
    for (i, o) in analysis.facts.occurrences.iter().enumerate() {
        if !o.certain || !is_error(analysis, o) || crate::linter::shared::doubt(analysis, i).is_some() {
            continue;
        }
        let headline = o.key.split("\n\n").next().unwrap_or_default();
        let headline = headline.split_whitespace().collect::<Vec<_>>().join(" ");
        let Some(what) = lacking(&headline) else { continue };
        let (span, _) = requested_at(analysis, view, o.span);
        if view.document(span.file) {
            let (code, command, current) = match what {
                Lacking::Char(code) => (Some(code), None, body.clone()),
                Lacking::Command(name, encoding) => (None, Some(name.to_string()), encoding.to_string()),
            };
            found.push((span, code, command, current));
        }
    }
    if found.is_empty() {
        return;
    }
    let trees = Trees::of(&analysis.distribution.roots);
    // The encodings LaTeX itself loads (OT1, T1, ...): its Latin ones.
    let text_fonts = analysis
        .distribution
        .roots
        .iter()
        .find_map(|r| crate::project::overlay::read_to_string(&r.join("tex/latex/base/fonttext.ltx")).ok());
    let preloaded =
        |e: &str| text_fonts.as_ref().is_some_and(|k| k.contains(&format!("{{{}enc.def}}", e.to_lowercase())));
    let family = view.ours().find_map(|i| view.font(i)).map(|f| f.family.to_lowercase()).unwrap_or_default();
    let mut groups: BTreeMap<String, Group> = BTreeMap::new();
    let mut seen = HashSet::default();
    for (span, code, command, current) in found {
        if !seen.insert((span, code, command.clone())) {
            continue;
        }
        let mut have = match (&command, code) {
            (Some(name), _) => trees.declaring(name),
            (None, Some(code)) => trees.having(code),
            (None, None) => continue,
        };
        have.retain(|e| *e != current && trees.families(e) > 0);
        // LaTeX's own encodings first, then one the document's family has, then the one most families have.
        let target = have.iter().min_by_key(|e| {
            let own = trees.fds.contains(&format!("{}{family}.fd", e.to_lowercase()));
            (!preloaded(e), !own, Reverse(trees.families(e)), e.to_string())
        });
        let Some(target) = target.cloned() else { continue };
        let written = match &command {
            Some(name) => format!("\\{name}"),
            None => code.and_then(char::from_u32).map(String::from).unwrap_or_default(),
        };
        // A command made of the typed character: the source has the character.
        let typed = report.edits().text(span.file).and_then(|(_, text)| {
            let rest = from_col(text.line(span.line), span.col);
            match rest.starts_with(&written) {
                true => Some(written.clone()),
                false => rest.chars().next().filter(|c| !c.is_ascii()).map(String::from),
            }
        });
        let math = report.edits().text(span.file).is_some_and(|(_, text)| {
            let line = text.line(span.line);
            in_formula(&line[..byte_of_col(line, span.col)])
        });
        let group = groups.entry(target).or_insert_with(|| Group { current, places: Vec::new() });
        group.places.push(At { span, written: typed.unwrap_or(written), math });
    }
    for (target, group) in groups {
        let mut letters: Vec<&str> = Vec::new();
        for p in &group.places {
            if !letters.contains(&p.written.as_str()) {
                letters.push(&p.written);
            }
        }
        let shown: Vec<&str> = letters.iter().take(8).copied().collect();
        let more = if letters.len() > shown.len() { " …" } else { "" };
        let first = group.places[0].span;
        let has = loaded.contains(&target);
        // LaTeX's own Latin encoding becomes the default; another one is switched to where its letters stand.
        let switched = !preloaded(&target);
        let tail = match (has, switched) {
            (true, _) => format!("{target} is loaded and has them, but the text is not switched to it"),
            (false, true) => format!(
                "{target} has them: load it with `fontenc` and switch the text to it, loading alone is not enough"
            ),
            (false, false) => format!("{target} has them: load it with `fontenc`"),
        };
        let message = format!(
            "`{}`{more} cannot be set: the encoding in force, {}, does not have {}. {tail}",
            shown.join(" "),
            group.current,
            if letters.len() == 1 { "it" } else { "them" },
        );
        let edits = fontenc(report, &target, &group.current, has, switched).and_then(|mut edits| {
            if switched {
                edits.extend(switches(report, &target, &group.places)?);
            }
            Some(edits)
        });
        let others: Vec<Span> = group.places.iter().skip(1).map(|p| p.span).collect();
        report.about(others.iter().map(|s| report.at(*s).noted("also here")).collect());
        let description = match (has, switched) {
            (true, _) => format!("switch these letters to {target}"),
            (false, true) => format!("load {target} and switch these letters to it"),
            (false, false) => format!("load `\\usepackage[{target}]{{fontenc}}`"),
        };
        report.add_fix(first, &target, message, Fix::new(description, Applicability::Unsafe, edits));
    }
}

/// Gives `fontenc` the encoding `target`: before the last option where the default is to stay, else last.
fn fontenc(report: &Report, target: &str, current: &str, loaded: bool, switched: bool) -> Option<Vec<Edit>> {
    if loaded {
        return Some(Vec::new());
    }
    let analysis = report.analysis();
    let edits = report.edits();
    let load = analysis.facts.loads.iter().rev().find(|l| l.name == "fontenc" && l.by.is_none());
    let list = load.and_then(|l| {
        let at = l.call.unwrap_or(l.span);
        let (path, text) = edits.text(at.file)?;
        let mut scan = Scan::at(&text, Pos::new(at.line, at.col), crate::engine::tex::CatcodeTable::latex())?;
        let head = scan.advance()?;
        matches!(scan.name(&head)?, "usepackage" | "RequirePackage").then_some(())?;
        let options = scan.optional()?;
        let old = text.slice(options.inner_start, options.inner_end)?.to_string();
        Some((path, at.file, options, old))
    });
    let Some((_, file, options, old)) = list else {
        let line = match switched {
            true => format!("\\usepackage[{target},{current}]{{fontenc}}"),
            false => format!("\\usepackage[{target}]{{fontenc}}"),
        };
        return edits.insert_before(document_start(analysis)?, &line);
    };
    let mut names: Vec<&str> = old.split(',').map(str::trim).filter(|o| !o.is_empty()).collect();
    names.insert(if switched { names.len().saturating_sub(1) } else { names.len() }, target);
    Some(vec![edits.replace_in(file, options.inner_start, options.inner_end, &names.join(","))?])
}

/// Whether a line's `$`, `\(` or `\[` leave a formula open at its end.
fn in_formula(before: &str) -> bool {
    let mut open = false;
    let mut chars = before.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('(' | '[') => open = true,
                Some(')' | ']') => open = false,
                _ => {}
            },
            '$' => {
                chars.next_if_eq(&'$');
                open = !open;
            }
            _ => {}
        }
    }
    open
}

/// The line from a span's column, which counts as the engine reads: bytes in pdfTeX.
fn from_col(line: &str, col: u32) -> &str {
    &line[byte_of_col(line, col)..]
}

/// `{\fontencoding{X}\selectfont …}` around each word of the letters, in a box in math. None where the source does
/// not have them as written.
fn switches(report: &Report, target: &str, places: &[At]) -> Option<Vec<Edit>> {
    let edits = report.edits();
    let mut spans: Vec<(Span, u32, bool)> = Vec::new();
    let mut at: Vec<&At> = places.iter().collect();
    at.sort_by_key(|p| (p.span.file, p.span.line, p.span.col));
    for p in at {
        let (_, text) = edits.text(p.span.file)?;
        let line = text.line(p.span.line);
        let rest = from_col(line, p.span.col);
        let after = rest.strip_prefix(&p.written)?;
        let command = p.written.starts_with('\\');
        if command && after.starts_with(['{', '[']) {
            return None;
        }
        let end = p.span.col + columns(&p.written) as u32;
        let between = |to: u32| line.get(byte_of_col(line, to)..byte_of_col(line, p.span.col)).unwrap_or("x");
        match spans.last_mut().filter(|(s, to, math)| {
            (s.file, s.line, *math) == (p.span.file, p.span.line, p.math) && between(*to).chars().all(|c| c == ' ')
        }) {
            Some(last) => last.1 = end,
            None => spans.push((p.span, end, p.math)),
        }
    }
    spans
        .into_iter()
        .map(|(start, end, math)| {
            let (_, text) = edits.text(start.file)?;
            let line = text.line(start.line);
            let word = line.get(byte_of_col(line, start.col)..byte_of_col(line, end))?;
            let new = format!("\\fontencoding{{{target}}}\\selectfont {word}");
            // A script takes one group.
            let new = match math {
                false => format!("{{{new}}}"),
                true if line[..byte_of_col(line, start.col)].ends_with(['_', '^']) => format!("{{\\mbox{{{new}}}}}"),
                true => format!("\\mbox{{{new}}}"),
            };
            edits.replace_in(start.file, Pos::new(start.line, start.col), Pos::new(start.line, end), &new)
        })
        .collect()
}
