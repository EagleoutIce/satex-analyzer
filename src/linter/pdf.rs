//! The content the document writes into the PDF itself: `\pdfliteral`,
//! `\pdfobj`, `\pdfpageresources` and `pdf:` specials, as the run observed
//! them.

use std::collections::BTreeSet;

use crate::analysis::machine::Analysis;
use crate::engine::builtins::OccKind;
use crate::engine::tex::Span;
use crate::linter::fix::{Applicability, Fix};
use crate::linter::shared::skipped_between;
use crate::linter::{Category, Ref, Report, Rule, Severity, Source};
use crate::plugins::pdf::{Action, Operator, Payload, actions, classify, names, operators};
use crate::project::config::Engine;

pub static RULES: &[Rule] = &[
    Rule {
        code: "unbalanced-pdf-content",
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "unclosed PDF literal",
        explanation: "\
`\\pdfliteral` and `\\special{pdf:…}` (what ocgx2, ocg-p and pdfbase use to
write raw PDF) drop `q`/`Q` and `BMC`/`BDC`/`EMC` straight into the page's
content stream.  `q`/`Q` save and restore the graphics state: color, line
width, the current transform. `BMC`/`BDC`/`EMC` bracket marked content, an
optional content group among them.  Both have to nest within the page (PDF
32000, §§ 8.4.2, 14.6).  One left open leaks its state into everything
typeset after it. A viewer may also just reject the page.

satex does not break pages into content streams itself, so it checks the
order the run executes the literals in.

Fix by closing what is opened in the same group, or by putting the literals
that open and close it in one environment.",
        references: &[Ref { source: Source::Pdf, at: "8.4.2" }, Ref { source: Source::Pdf, at: "14.6" }],
        fixes: &[],
        engines: &[Engine::PdfTeX, Engine::LuaTeX, Engine::XeTeX],
        run: unbalanced_pdf_content,
    },
    Rule {
        code: "undefined-optional-content",
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "unknown optional content group",
        explanation: "\
`/OC /name BDC` refers to `/name` in the page's `/Properties` resources, which
maps it to an optional content group (PDF 32000, § 8.11.3.2).  A name that no
`\\pdfpageresources`, `\\pdfobj` or `pdf:` object mentions is unknown to the
viewer, and the content is shown or hidden at its whim.  The rule is silent
while the run observed no such resources at all.

Fix by declaring the group, or by correcting the name.",
        references: &[Ref { source: Source::Pdf, at: "8.11.3.2" }],
        fixes: &[],
        engines: &[],
        run: undefined_optional_content,
    },
    Rule {
        code: "pdf-string-drops",
        since: "0.2.10",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "bookmark loses part of a heading",
        explanation: "\
hyperref turns a heading, a `\\title` or a `pdftitle` into PDF text (the bookmarks, the
document's title) with `\\pdfstringdef`. It keeps letters and what expands to letters.
Math, `\\\\`, colors, boxes and most other commands have no PDF text: hyperref drops
them with `Token not allowed in a PDF string` and the bookmark reads differently from
the heading.

satex runs hyperref's own code, so it reports exactly what the build drops, at the
heading that holds it.

Fix with `\\texorpdfstring{⟨TeX⟩}{⟨plain text⟩}`: the heading typesets the first
argument, the bookmark gets the second, e.g.
`\\section{The \\texorpdfstring{$\\alpha$}{α} case}`.",
        references: &[],
        fixes: &[Applicability::Safe],
        engines: &[],
        run: pdf_string_drops,
    },
    Rule {
        code: "pdf-action",
        since: "0.2.11",
        category: Category::Security,
        severity: Severity::Warning,
        summary: "PDF acts on the reader's machine",
        explanation: "\
A PDF can do more than show pages (PDF 32000, § 12.6.4).  A launch action starts a
program or opens a file with its program, on a click or when the PDF opens.  Others run
JavaScript, send the fields of a form to an address, read fields from a file, or open a
path of the reader's machine.  `\\href{run:…}`, form buttons, `\\pdfobj`, `\\pdfcatalog`
and `\\special` all make them.  The run reads the PDF object, so the finding holds
whatever command or package made it.  An embedded file is reported when programs run it
by its ending (`lints.runnable-write.endings`).

Fix by removing what you do not know.  A launch of a file the project ships is a note:
viewers ask before they open it, and many refuse.",
        references: &[Ref { source: Source::Pdf, at: "12.6.4" }],
        fixes: &[],
        engines: &[],
        run: pdf_action,
    },
    Rule {
        code: "missing-anchor",
        since: "0.2.11",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "link to a place the PDF does not have",
        explanation: "\
`\\hyperlink{atlas}{…}` jumps to the place `\\hypertarget{atlas}{…}` names.  Without
such a place TeX only logs `name{atlas} has been referenced but does not exist` and
the link leads to the first page.

The rule compares the names typed in `\\hyperlink` with every place the run made,
those of headings, equations and frames too.  It reports nothing where the document
writes the same name as another argument or key value (`label=atlas`), or where the
run did not read everything.  XeTeX's links are not checked.

Fix by adding the `\\hypertarget`, or by correcting the name.  A label is linked with
`\\hyperref[⟨label⟩]{…}`.",
        references: &[Ref { source: Source::Hyperref, at: "6" }],
        fixes: &[Applicability::Unsafe],
        engines: &[Engine::PdfTeX, Engine::LuaTeX],
        run: missing_anchor,
    },
];

/// The names typed in `\hyperlink` that no destination of the run has.
fn missing_anchor(report: &mut Report) {
    report.absent("made");
    let analysis = report.analysis();
    let made =
        analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Pdf && o.detail.as_deref() == Some("dest"));
    let made: BTreeSet<&str> = made.map(|o| o.key.as_str()).collect();
    let Some(link) = analysis.interner.lookup("hyperlink").filter(|_| !made.is_empty()) else { return };
    let calls = analysis.facts.expansions.iter().filter(|e| e.name == link && analysis.project_file(e.span.file));
    let calls: BTreeSet<(u16, u32, u32)> = calls.map(|e| (e.span.file, e.span.line, e.span.col)).collect();
    if calls.is_empty() {
        return;
    }
    let edits = report.edits();
    // where a name is written as a link's or as a key of the `.aux` file: neither makes a place
    let keys =
        analysis.facts.occurrences.iter().filter(|o| matches!(o.kind, OccKind::Label | OccKind::Ref | OccKind::Cite));
    let keys = keys.flat_map(|o| [Some(o.span), o.arg.map(|a| a.0)]).flatten();
    let named: std::cell::RefCell<BTreeSet<_>> =
        std::cell::RefCell::new(keys.map(|s| (s.file, s.line, s.col)).collect());
    let typed = |(file, line, col): (u16, u32, u32)| {
        let span = Span::new(file, line, col);
        let (_, text, mut scan, cs) = edits.command(span)?;
        (scan.name(&cs) == Some("hyperlink")).then_some(())?;
        let group = scan.group()?;
        let name = text.slice(group.inner_start, group.inner_end)?.to_string();
        // the link's own words name no place
        let own = [Some(group.start), scan.group().map(|text| text.start)];
        named.borrow_mut().extend(own.into_iter().flatten().map(|p| (file, p.line, p.col + 1)));
        (!name.is_empty() && name.is_ascii() && !name.contains(['\\', '#', '~']) && !made.contains(name.as_str()))
            .then_some((span, name))
    };
    let lost: Vec<(Span, String)> = calls.into_iter().filter_map(typed).collect();
    let own = (0..analysis.files.len() as u16).filter(|f| !lost.is_empty() && analysis.project_file(*f));
    let own: Vec<_> = own.filter_map(|f| Some((f, edits.text(f)?.1))).collect();
    // `label=atlas`, `\hypertarget{atlas}`: what makes the place may not have run.
    let elsewhere = |name: &str| {
        own.iter().any(|(file, text)| {
            let body = text.body();
            body.match_indices(name).any(|(at, _)| {
                let whole = body[at + name.len()..].trim_start().starts_with(['}', ',', ']']);
                let at_pos = text.pos(at);
                let named = named.borrow().contains(&(*file, at_pos.line, at_pos.col));
                whole && !named && body[..at].trim_end().ends_with(['{', '=', ',', '['])
            })
        })
    };
    let known: Vec<String> = made.iter().map(|m| m.to_string()).collect();
    let lost: Vec<_> = lost.into_iter().filter(|(_, name)| !elsewhere(name)).collect();
    for (span, name) in lost {
        let message = format!("no place of the PDF is named `{name}`: the link leads to the first page");
        match crate::linter::correctness::respell_fix(report, span, &name, &known) {
            Some(fix) => report.add_fix(span, &name, message, fix),
            None => {
                let help = format!("name the place with `\\hypertarget{{{name}}}{{…}}`");
                report.add(span, &name, message, Some(help))
            }
        }
    }
}

/// Every action the document's PDF objects hold, each said once.
fn pdf_action(report: &mut Report) {
    let analysis = report.analysis;
    let runs = &analysis.settings.lints.runnable_write;
    let folder = crate::project::paths::dir_of(std::path::Path::new(analysis.file_name(analysis.main_file)));
    let mut said = BTreeSet::new();
    for o in analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Pdf) {
        let object = match (o.detail.as_deref().unwrap_or_default(), o.key.trim_start()) {
            ("action" | "object", text) => text,
            ("special", text) if text.starts_with("pdf:") || text.starts_with("ps:") => text,
            _ => continue,
        };
        for action in actions(object) {
            let runnable = |file: &str| {
                let ending =
                    std::path::Path::new(file).extension().unwrap_or_default().to_string_lossy().to_lowercase();
                runs.endings.contains(&ending)
            };
            let (severity, name, does) = match &action {
                Action::Launch(file) if file.is_empty() => {
                    (Severity::Warning, "", "can start a program on the reader's machine".to_string())
                }
                Action::Embeds(file) if !runnable(file) => continue,
                Action::Embeds(file) => (Severity::Warning, file.as_str(), format!("holds the program `{file}`")),
                Action::Launch(file) => {
                    let own = !runnable(file) && crate::project::overlay::is_file(&folder.join(file));
                    let severity = if own { Severity::Info } else { Severity::Warning };
                    (severity, file.as_str(), format!("can start `{file}` on the reader's machine"))
                }
                Action::JavaScript => (Severity::Warning, "", "runs JavaScript".to_string()),
                Action::Submit(to) => (Severity::Warning, to.as_str(), format!("sends form fields to `{to}`")),
                Action::Import(file) => (Severity::Warning, file.as_str(), format!("reads form fields from `{file}`")),
                Action::Open(file) => {
                    (Severity::Warning, file.as_str(), format!("opens `{file}` on the reader's machine"))
                }
            };
            if said.insert(does.clone()) {
                let (span, via) = report.site(o);
                let message = format!("the PDF {does}{}", via.unwrap_or_default());
                report.add_as(severity, span, name, message, Some("remove it unless you know what it does".into()));
            }
        }
    }
}

/// hyperref's `\pdfstringdef` warns once per token it drops (`Token not allowed in a PDF string
/// (…): removing `⟨token⟩'`): one finding per heading, naming every dropped token.
fn pdf_string_drops(report: &mut Report) {
    let mut at: Vec<(Span, Vec<String>)> = Vec::new();
    for o in report.analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Message) {
        let Some(rest) = o.key.split_once("Token not allowed in a PDF string").map(|(_, r)| r) else { continue };
        let Some(token) = rest.split_once("removing `").and_then(|(_, r)| r.split_once('\'')).map(|(t, _)| t) else {
            continue;
        };
        let token = if token == "math shift" { "$".to_string() } else { token.to_string() };
        match at.iter_mut().find(|(s, _)| *s == o.span) {
            Some((_, tokens)) if !tokens.contains(&token) => tokens.push(token),
            Some(_) => {}
            None => at.push((o.span, vec![token])),
        }
    }
    for (span, tokens) in at {
        if !report.wanted(span) {
            continue;
        }
        let list: Vec<String> =
            tokens.iter().map(|t| if t == "$" { "math".into() } else { format!("`{t}`") }).collect();
        let message = format!("the PDF bookmark drops {}: it has no plain text", list.join(", "));
        let edits = report.edits().texorpdfstring(span, &tokens);
        let fix = Fix::new("wrap it in `\\texorpdfstring{⟨TeX⟩}{⟨plain text⟩}`", Applicability::Safe, edits);
        report.add_fix(span, "texorpdfstring", message, fix);
    }
}

/// The construct that hands a payload to the PDF writer, in the document's
/// own spelling, read off the same `detail` [`classify`] itself switches on.
fn emitter(detail: &str) -> &'static str {
    match detail {
        "special" => "`\\special{pdf:…}`",
        _ => "`\\pdfliteral`",
    }
}

/// Every payload in run order, parsed by what it is, with the construct that wrote it. A literal
/// reached by several paths is recorded once per path (not `certain`), under one graph node and call
/// site, and only the first is real content. One macro's literal at many call sites (accsupp's
/// `\EndAccSupp`) is one node with a payload each. Nested macros share the outermost call site, so a
/// site's sequence that repeats its own prefix whole (`B E B E`) is one pass; `B B E E` and `B E B`
/// repeat nothing.
fn payloads(analysis: &Analysis) -> impl Iterator<Item = (usize, Span, &'static str, Payload<'_>)> {
    let pdf: Vec<_> = analysis.facts.occurrences.iter().enumerate().filter(|(_, o)| o.kind == OccKind::Pdf).collect();
    let mut sites: crate::fixed::HashMap<Span, Vec<usize>> = Default::default();
    for (i, (_, o)) in pdf.iter().enumerate() {
        sites.entry(o.span).or_default().push(i);
    }
    let mut real = vec![true; pdf.len()];
    for at in sites.values() {
        // Content every run reaches is on one path: each literal is real.
        if at.iter().all(|&i| pdf[i].1.certain) {
            continue;
        }
        let same = |i: usize, j: usize| pdf[at[i]].1.node == pdf[at[j]].1.node && pdf[at[i]].1.key == pdf[at[j]].1.key;
        let whole = |p: usize| at.len() % p == 0 && (p..at.len()).all(|i| same(i, i - p));
        let Some(period) = (1..at.len()).find(|&p| whole(p)) else { continue };
        for &i in &at[period..] {
            real[i] = false;
        }
    }
    pdf.into_iter().zip(real).filter(|(_, real)| *real).map(|((index, o), _)| {
        let detail = o.detail.as_deref().unwrap_or("");
        (index, o.span, emitter(detail), classify(detail, &o.key))
    })
}

/// What a `q`/`Q` or `BMC`/`BDC`/`EMC` pair holds, in words a document
/// author writes TeX rather than PDF would recognize.
fn holds(operator: &Operator) -> &'static str {
    match operator {
        Operator::Save | Operator::Restore => "the graphics state",
        Operator::BeginMarked { .. } | Operator::EndMarked => "marked content",
    }
}

/// What is left in force everywhere after `operator`, once it is known to
/// leak past where it should have closed (PDF 32000 §§ 8.4.2, 14.6).
fn leaks(operator: &Operator) -> &'static str {
    match operator {
        Operator::Save | Operator::Restore => {
            "color, line width and the current transform leak into everything typeset after it"
        }
        Operator::BeginMarked { .. } | Operator::EndMarked => {
            "its optional content layer stays applied to everything typeset after it"
        }
    }
}

fn unbalanced_pdf_content(report: &mut Report) {
    let analysis = report.analysis;
    let mut open: Vec<(Operator, Span, &'static str, usize)> = Vec::new();
    let mut findings = Vec::new();
    for (index, span, emitter, payload) in payloads(analysis) {
        let Payload::Content(content) = payload else { continue };
        for operator in operators(content) {
            if operator.opens() {
                open.push((operator, span, emitter, index));
                continue;
            }
            let at = open.iter().rposition(|(o, _, _, _)| o.closer() == operator.closer());
            // Code the run skipped since the last opener may have opened or
            // closed any: the balance is unknown, nothing is said.
            let since = open.last().map_or(0, |o| o.3);
            if at != Some(open.len().wrapping_sub(1)) && skipped_between(analysis, since, index) {
                if let Some(at) = at {
                    open.truncate(at);
                }
                continue;
            }
            match at {
                Some(at) if at == open.len() - 1 => {
                    open.pop();
                }
                Some(at) => {
                    let (inner, inner_span, inner_emitter, inner_index) = &open[open.len() - 1];
                    findings.push((
                        crate::linter::shared::gap_between(analysis, *inner_index, index),
                        span,
                        operator.name(),
                        format!(
                            "{emitter} closes {} (`{}`), but {inner_emitter} at {inner_span} opened {} (`{}`) that is \
                             still open: {}",
                            holds(&operator),
                            operator.name(),
                            holds(inner),
                            inner.name(),
                            leaks(inner)
                        ),
                        format!(
                            "close `{}` before this `{}`, or move this `{}` after it",
                            inner.name(),
                            operator.name(),
                            operator.name()
                        ),
                    ));
                    open.truncate(at);
                }
                None => findings.push((
                    crate::linter::shared::doubt(analysis, index),
                    span,
                    operator.name(),
                    format!(
                        "{emitter} closes {} (`{}`) that nothing here opened: no matching {} precedes it",
                        holds(&operator),
                        operator.name(),
                        opener(&operator)
                    ),
                    format!("remove this `{}`, or add the {} it should close", operator.name(), opener(&operator)),
                )),
            }
        }
    }
    // What the run lost after an opener may hold its closer, and so may what a stopped run did not read.
    let unread = report.unended("closed");
    for (operator, span, emitter, index) in open {
        if skipped_between(analysis, index, usize::MAX) {
            continue;
        }
        let message = format!(
            "{emitter} opens {} (`{}`) and never closes it (`{}`): {}",
            holds(&operator),
            operator.name(),
            operator.closer(),
            leaks(&operator)
        );
        if let Some(note) = &unread {
            report.add_held(span, operator.name(), message, note);
            continue;
        }
        findings.push((
            crate::linter::shared::gap_between(analysis, index, usize::MAX),
            span,
            operator.name(),
            message,
            format!("add the matching `{}` in the same group before it ends", operator.closer()),
        ));
    }
    for (doubt, span, name, message, fix) in findings {
        match doubt {
            Some(cause) => report.add_doubted(span, name, message, &cause),
            None => report.add(span, name, message, Some(fix)),
        }
    }
}

fn opener(operator: &Operator) -> &'static str {
    match operator.closer() {
        "EMC" => "`BMC` or `BDC`",
        _ => "`q`",
    }
}

fn undefined_optional_content(report: &mut Report) {
    report.absent("declared");
    let analysis = report.analysis;
    let mut known = BTreeSet::new();
    let mut references = Vec::new();
    for (_, span, _, payload) in payloads(analysis) {
        match payload {
            Payload::Object(object) => known.extend(names(object)),
            Payload::Content(content) => {
                for operator in operators(content) {
                    if let Operator::BeginMarked { optional_content: Some(name), .. } = operator {
                        references.push((span, name));
                    }
                }
            }
            Payload::Other => {}
        }
    }
    if known.is_empty() {
        return;
    }
    for (span, name) in references {
        if known.contains(&name) {
            continue;
        }
        report.add(
            span,
            &name,
            format!("/OC /{name} names no optional content group the page resources declare"),
            Some(format!("declare /{name} in the page's /Properties, or correct the name")),
        );
    }
}
