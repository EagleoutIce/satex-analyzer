//! Citations against the entries that declare them: `\bibitem`s the run
//! observed, and the `.bib` databases `\bibliography` names.

use std::collections::{BTreeMap, BTreeSet};

use crate::analysis::machine::Analysis;
use crate::engine::builtins::OccKind;
use crate::engine::tex::Span;
use crate::linter::fix::{Applicability, Fix};
use crate::linter::{Category, Ref, Report, Rule, Severity, Source};

pub static RULES: &[Rule] = &[
    Rule {
        code: "undefined-citation",
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "citation key not in the bibliography",
        explanation: "\
No `\\bibitem` and no entry of the `.bib` databases `\\bibliography` names
declares this key, so LaTeX prints `?` and warns `Citation … undefined`.
Citations are observed rather than listed: a citation command writes its key
to the `.aux` for the bibliography program (`\\citation{⟨key⟩}`) and reads
the name the entry defines when the file is read back (`\\b@⟨key⟩`).  Any line
written so is a citation.  Without any bibliography every citation is
undefined.  Nothing is reported while a named database cannot be found, or
while a file of the document was not read.

Fix by adding the entry, or by correcting the key. The quick fix respells a
key near a declared one's, else adds a stub entry to the first database, to
fill in.",
        references: &[Ref { source: Source::Source2e, at: "ltbibl.dtx" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: undefined_citation,
    },
    Rule {
        code: "missing-bibliography",
        since: "0.2.5",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "citations without a bibliography",
        explanation: "\
The document cites, but no `\\bibliography`, `\\addbibresource` or
`thebibliography` says where the entries stand: every citation prints `?`,
and BibTeX stops with `I found no \\bibdata command`.

The quick fix names the `.bib` files beside the main file: with biblatex
`\\addbibresource` in the preamble and `\\printbibliography` at the end,
else `\\bibliographystyle{plain}` and `\\bibliography` at the end.",
        references: &[Ref { source: Source::Bibtex, at: "Using BibTeX" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: missing_bibliography,
    },
    Rule {
        code: "duplicate-bibliography-entry",
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "key declared twice",
        explanation: "\
Two `\\bibitem`s with one key make LaTeX warn `Label … multiply defined` and
every citation resolves to the later one.  Two `.bib` entries with one key make
BibTeX stop with `Repeated entry`.

Fix by renaming or deleting one of them.",
        references: &[Ref { source: Source::Bibtex, at: "Using BibTeX" }],
        fixes: &[],
        engines: &[],
        run: duplicate_bibliography_entry,
    },
    Rule {
        code: "unused-bibitem",
        since: "0.1.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "bibitem never cited",
        explanation: "\
A `thebibliography` written by hand lists what it lists, cited or not.  A
database only contributes what is cited, so its entries are not reported.
`\\nocite{*}` cites everything.

Fix by citing the entry, or by deleting it.",
        references: &[Ref { source: Source::Bibtex, at: "Using BibTeX" }],
        fixes: &[],
        engines: &[],
        run: unused_bibitem,
    },
    Rule {
        code: "bibtex-command-under-biblatex",
        since: "0.2.0",
        category: Category::Correctness,
        severity: Severity::Error,
        summary: "BibTeX command under biblatex",
        explanation: "\
biblatex makes the commands of a BibTeX bibliography raise errors where it has
its own: the style is its `style` option, not `\\bibliographystyle`, and the
databases are named in the preamble with `\\addbibresource` and printed with
`\\printbibliography`, not with `\\bibliography` (biblatex manual, §3.7.1 and
§3.7.2).  Only a call the run reached and that raised the error is reported.

Fix by deleting `\\bibliographystyle` (choose a style with
`\\usepackage[style=…]{biblatex}`), and by writing `\\printbibliography` for
`\\bibliography` with an `\\addbibresource` per database in the preamble.",
        references: &[Ref { source: Source::Biblatex, at: "§3.7" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: bibtex_command_under_biblatex,
    },
];

/// The document's own calls of `\bibliographystyle` and `\bibliography`
/// that raised biblatex's error.
fn bibtex_command_under_biblatex(report: &mut Report) {
    let analysis = report.analysis();
    if !crate::linter::shared::loaded(analysis, "biblatex") {
        return;
    }
    let index = report.index();
    let edits = report.edits();
    let begin = crate::linter::shared::document_start(analysis);
    let mut seen = BTreeSet::new();
    for expansion in &analysis.facts.expansions {
        let name = analysis.interner.name(expansion.name);
        let span = expansion.span;
        if !matches!(name, "bibliographystyle" | "bibliography")
            || index.origin(span.file) != "document"
            || !index.error_spans().contains(&span)
            || !seen.insert(span)
        {
            continue;
        }
        let (message, fix) = match name {
            "bibliographystyle" => (
                "biblatex chooses the style by its `style` option".to_string(),
                Fix::new("delete it", Applicability::Unsafe, edits.replace_call(span, |_| String::new())),
            ),
            _ => {
                let mut changes = edits.replace_call(span, |_| "\\printbibliography".into());
                let bases = edits.load_request(span).map(|(_, names)| names).unwrap_or_default();
                for base in &bases {
                    let line = format!("\\addbibresource{{{}.bib}}", base.trim_end_matches(".bib"));
                    let added = begin.and_then(|b| edits.insert_before(b, &line));
                    changes = changes.zip(added).map(|(mut c, a)| {
                        c.extend(a);
                        c
                    });
                }
                (
                    "biblatex reads its databases from `\\addbibresource` and prints them with `\\printbibliography`"
                        .to_string(),
                    Fix::new("write `\\printbibliography` and add the databases", Applicability::Unsafe, changes),
                )
            }
        };
        report.add_fix(span, name, message, fix);
    }
}

/// What declares a key: a `\bibitem` at a span, or a line of a database.
enum Declared {
    Item(Span),
    Entry { file: String, line: u32, at: Span },
}

struct Bibliography {
    declared: BTreeMap<String, Vec<Declared>>,
    /// Whether every database a `\bibliography` names was read.
    complete: bool,
}

fn bibliography(analysis: &Analysis) -> Bibliography {
    let mut declared: BTreeMap<String, Vec<Declared>> = BTreeMap::new();
    let mut complete = true;
    let mut read = BTreeSet::new();
    for occurrence in &analysis.facts.occurrences {
        match occurrence.kind {
            OccKind::BibItem => {
                declared.entry(occurrence.key.clone()).or_default().push(Declared::Item(occurrence.span))
            }
            OccKind::Bibliography => {
                let Some(path) = crate::plugins::bib::resolve(analysis, &occurrence.key) else {
                    complete = false;
                    continue;
                };
                if !read.insert(path.clone()) {
                    continue;
                }
                let Ok(text) = crate::project::overlay::read_to_string(&path) else {
                    complete = false;
                    continue;
                };
                let file = path.file_name().map_or_else(String::new, |f| f.to_string_lossy().into_owned());
                for entry in crate::plugins::bib::entries(&text) {
                    declared.entry(entry.key).or_default().push(Declared::Entry {
                        file: file.clone(),
                        line: entry.line,
                        at: occurrence.span,
                    });
                }
            }
            _ => {}
        }
    }
    Bibliography { declared, complete }
}

/// `\nocite{*}` cites every entry (btxdoc, "Using BibTeX").
const EVERY_ENTRY: &str = "*";

fn undefined_citation(report: &mut Report) {
    // `\cite{}` and `\cite{k,}`: the kernel and natbib look up a key of no name
    let empty = |text: &str| text.contains("Citation `'").then(String::new);
    for (span, name, unsure) in crate::linter::correctness::kernel_errors(report, empty) {
        let message = "the citation has an empty key".to_string();
        match unsure {
            Some(cause) => report.add_doubted(span, &name, message, &cause),
            None => report.add(span, &name, message, Some("name an entry, or drop the stray comma".to_string())),
        }
    }
    let analysis = report.analysis;
    let bibliography = bibliography(analysis);
    // With no entry at all, every citation is undefined, as LaTeX warns;
    // unless the entries may stand in what the run did not read.
    if !bibliography.complete || bibliography.declared.is_empty() && report.unread("declared").is_some() {
        return;
    }
    // Every unknown key of one call, in one finding at that call.
    let mut missing: BTreeMap<Span, (Option<String>, Vec<String>)> = BTreeMap::new();
    for o in analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Cite && o.key != EVERY_ENTRY) {
        if bibliography.declared.contains_key(&o.key) {
            continue;
        }
        let (span, via) = report.site(o);
        let keys = &mut missing.entry(span).or_insert((via, Vec::new())).1;
        if !keys.contains(&o.key) {
            keys.push(o.key.clone());
        }
    }
    let declared: Vec<String> = bibliography.declared.keys().cloned().collect();
    // a stub per key at the end of the first database
    let sources = report.edits().sources;
    let first = crate::linter::bibdb::databases(analysis, sources).1.into_iter().next();
    for (span, (via, keys)) in missing {
        let named = keys.iter().map(|k| format!("`{k}`")).collect::<Vec<_>>().join(", ");
        let (entry, key) = if keys.len() > 1 { ("entries", "keys") } else { ("an entry", "key") };
        let message = format!("no bibliography entry declares {named}{}", via.unwrap_or_default());
        let advice = format!("add {entry} {named}, or correct the {key}");
        let stub = first.as_ref().filter(|db| sources.editable(analysis, &db.path)).map(|db| {
            let end = db.text.end();
            let lead = if db.text.body().ends_with('\n') || db.text.body().is_empty() { "" } else { "\n" };
            let text: String = keys.iter().map(|k| format!("\n@misc{{{k},\n  title = {{TODO}}\n}}\n")).collect();
            vec![crate::linter::fix::Edit {
                path: db.path.clone(),
                start: end,
                end,
                replacement: format!("{lead}{text}"),
            }]
        });
        // every key a typo of a declared one: the respelled keys first, the stubs the other way
        let respelled: Option<Vec<Fix>> =
            keys.iter().map(|k| crate::linter::correctness::respell_fix(report, span, k, &declared)).collect();
        let respelled = respelled.map(|fixes| {
            let description = fixes.iter().map(|f| f.description.as_str()).collect::<Vec<_>>().join(" ");
            let edits = fixes.into_iter().flat_map(|f| f.edits).collect();
            Fix::new(description, Applicability::Unsafe, Some(edits))
        });
        let stub = stub.map(|edits| Fix::new(format!("{advice}: add a stub"), Applicability::Unsafe, Some(edits)));
        let fixes: Vec<Fix> = respelled.into_iter().chain(stub).collect();
        match fixes.is_empty() {
            true => report.add(span, &keys.join(","), message, Some(advice)),
            false => report.add_fixes(span, &keys.join(","), message, fixes),
        }
    }
}

fn missing_bibliography(report: &mut Report) {
    let analysis = report.analysis;
    let occurrences = &analysis.facts.occurrences;
    let Some(cite) = occurrences.iter().find(|o| o.kind == OccKind::Cite) else { return };
    if occurrences.iter().any(|o| matches!(o.kind, OccKind::BibItem | OccKind::Bibliography))
        || !crate::linter::bibdb::databases(analysis, report.edits().sources).0.is_empty()
    {
        return;
    }
    let span = report.site(cite).0;
    let main = std::path::Path::new(analysis.file_name(analysis.main_file));
    let dir = crate::project::paths::dir_of(main);
    let mut bases: Vec<String> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok()?.file_name().into_string().ok()?.strip_suffix(".bib").map(str::to_string))
        .collect();
    bases.sort();
    let message = format!("`{}` is cited, but no bibliography is named", cite.key);
    let edits = report.edits();
    let end = occurrences.iter().find(|o| o.kind == OccKind::EndEnvironment && o.key == "document").map(|o| o.span);
    let start = crate::linter::shared::document_start(analysis);
    let changes = (!bases.is_empty()).then_some(()).and(end).and_then(|end| {
        match crate::linter::shared::loaded(analysis, "biblatex") {
            true => {
                let lines: Vec<String> = bases.iter().map(|b| format!("\\addbibresource{{{b}.bib}}")).collect();
                let mut changes = edits.insert_before(start?, &lines.join("\n"))?;
                changes.extend(edits.insert_before(end, "\\printbibliography")?);
                Some(changes)
            }
            false => edits
                .insert_before(end, &format!("\\bibliographystyle{{plain}}\n\\bibliography{{{}}}", bases.join(","))),
        }
    });
    match changes {
        Some(changes) => {
            let fix = Fix::new(format!("name `{}.bib`", bases.join(".bib`, `")), Applicability::Unsafe, Some(changes));
            report.add_fix(span, &cite.key, message, fix)
        }
        None => report.add(span, &cite.key, message, Some("add `\\bibliography{…}` with the `.bib` file".into())),
    }
}

fn duplicate_bibliography_entry(report: &mut Report) {
    let bibliography = bibliography(report.analysis);
    // A `.bbl` repeats the database's entries as `\bibitem`s, so each kind
    // is compared with its own.
    for (key, sites) in &bibliography.declared {
        let mut first_item = None;
        let mut first_entry = None;
        for site in sites {
            let (span, message) = match site {
                Declared::Item(span) => match first_item.replace(*span) {
                    None => continue,
                    Some(at) => {
                        first_item = Some(at);
                        (*span, format!("`{key}` is already declared by the `\\bibitem` at {}", report.place(at)))
                    }
                },
                Declared::Entry { file, line, at } => {
                    let here = format!("{file}:{line}");
                    match first_entry.replace(here.clone()) {
                        None => continue,
                        Some(earlier) => {
                            first_entry = Some(earlier.clone());
                            (*at, format!("`{key}` at {here} is already declared at {earlier}"))
                        }
                    }
                }
            };
            report.add(span, key, message, Some("rename or delete one of the two entries".into()));
        }
    }
}

fn unused_bibitem(report: &mut Report) {
    let analysis = report.analysis;
    let cited: BTreeSet<&str> =
        analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Cite).map(|o| o.key.as_str()).collect();
    if cited.contains(EVERY_ENTRY) {
        return;
    }
    let unused: Vec<(Span, String)> = analysis
        .facts
        .occurrences
        .iter()
        .filter(|o| o.kind == OccKind::BibItem && o.span.file == analysis.main_file)
        .filter(|o| !cited.contains(o.key.as_str()))
        .map(|o| (o.span, o.key.clone()))
        .collect();
    for (span, key) in unused {
        let fix = Some(format!("cite `{key}`, or delete its `\\bibitem`"));
        report.add_absent("cited", span, &key, format!("`\\bibitem` `{key}` is never cited"), fix);
    }
}
