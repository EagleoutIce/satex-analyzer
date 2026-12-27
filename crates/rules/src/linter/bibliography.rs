//! Citations against the entries that declare them: `\bibitem`s the run
//! observed, and the `.bib` databases `\bibliography` names.

use std::collections::{BTreeMap, BTreeSet};

use crate::analysis::machine::Analysis;
use crate::engine::builtins::OccKind;
use crate::engine::tex::Span;
use crate::linter::fix::{Applicability, Edit, Fix};
use crate::linter::{Category, Ref, Report, Rule, Severity, Source};
use crate::plugins::bib::{DATASOURCE, opened, resolve};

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
undefined.  Nothing is reported while a named database cannot be found, and
only a note while a file of the document was not read or a database's name or
text is not known.

BibTeX takes `Knot` and `knot` for one key, stops at the second spelling with
`Case mismatch error between cite keys` and leaves it undefined.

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
and BibTeX stops with `I found no \\bibdata command`.  With biblatex a document can
name its databases and lack the `\\printbibliography` that prints the list: its
citations point at nothing.  Styles that cite a work in full (`verbose`) and
`\\fullcite` need no list.

The quick fix names the `.bib` files beside the main file: with biblatex
`\\addbibresource` in the preamble and `\\printbibliography` at the end,
else `\\bibliography` at the end, after a `\\bibliographystyle` where no class or
package chooses one (`bib.style` in `satex.yaml`).",
        references: &[],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: missing_bibliography,
    },
    Rule {
        code: "missing-database",
        since: "0.2.5",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "bibliography database not found",
        explanation: "\
`\\bibliography` or `\\addbibresource` names a `.bib` file that is neither in the
project nor in the installation: BibTeX stops with `I couldn't open database
file`, biber with `Cannot find`, and its citations print `?`.

BibTeX adds `.bib` to the name.  biber opens the name as `\\addbibresource`
gives it, so `\\addbibresource{refs}` does not find `refs.bib`.

Fix by correcting the name, or by adding the file.",
        references: &[],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: missing_database,
    },
    Rule {
        code: "missing-bibliography-style",
        since: "0.2.5",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "bibliography without a style",
        explanation: "\
`\\bibliography` hands the databases to BibTeX, which also wants a style:
without `\\bibliographystyle`, here or in a package or class, it stops with
`I found no \\bibstyle command`. biblatex takes its style as an option.

The quick fix writes `\\bibliographystyle` (`bib.style` in `satex.yaml`, by
default `plain`) before `\\bibliography`.",
        references: &[],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: missing_bibliography_style,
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
        references: &[],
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
        references: &[Ref { source: Source::Bibtex, at: "2.1" }],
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
`\\printbibliography`, not with `\\bibliography` (biblatex manual, §3.8.1 and
§3.8.2).  Only a call the run reached and that raised the error is reported.

Fix by deleting `\\bibliographystyle` (choose a style with
`\\usepackage[style=…]{biblatex}`), and by writing `\\printbibliography` for
`\\bibliography` with an `\\addbibresource` per database in the preamble.",
        references: &[Ref { source: Source::Biblatex, at: "§3.8" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: bibtex_command_under_biblatex,
    },
];

/// Whether this is a call of the document's of `\bibliographystyle` or `\bibliography` that raised biblatex's error. An
/// error raised in a macro's body stands at the macro's call: a `\bibliography` there that loaded nothing raised it.
fn refused_by_biblatex(report: &Report, call: &crate::analysis::facts::Expansion) -> bool {
    let analysis = report.analysis();
    let (name, errors) = (analysis.interner.name(call.name), report.index().error_spans());
    let ignored = || {
        name == "bibliography"
            && !errors.is_empty()
            && crate::linter::shared::document_start(analysis).is_some()
            && !report.bib().loads.iter().any(|l| l.span == call.span)
    };
    matches!(name, "bibliographystyle" | "bibliography")
        && report.index().own(call.span.file)
        && (errors.contains_key(&call.span) || ignored())
}

fn bibtex_command_under_biblatex(report: &mut Report) {
    let analysis = report.analysis();
    if !crate::linter::shared::loaded(analysis, "biblatex") {
        return;
    }
    let edits = report.edits();
    let begin = crate::linter::shared::document_start(analysis);
    let loads = &report.bib().loads;
    let errors = report.index().error_spans();
    let mut seen = BTreeSet::new();
    for expansion in &analysis.facts.expansions {
        let name = analysis.interner.name(expansion.name);
        let span = expansion.span;
        if !refused_by_biblatex(report, expansion) || !seen.insert(span) {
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
                for file in bases.iter().map(|base| opened(base, None)) {
                    if loads.iter().any(|l| l.name == file) {
                        continue;
                    }
                    let line = format!("\\addbibresource{{{file}}}");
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
        // Through a macro of the document's it stands at the call, as TeX's error does.
        let at = errors.get(&span).copied().filter(|at| Some(*at) != begin).unwrap_or(span);
        let related: Vec<Span> = (at != span).then_some(span).into_iter().collect();
        report.add_fix_related(at, name, message, fix, &related);
    }
}

/// `\nocite{*}` cites every entry (btxdoc § 2.1).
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
    let (analysis, bib) = (report.analysis, report.bib());
    let items: BTreeSet<&str> =
        (analysis.facts.occurrences.iter()).filter(|o| o.kind == OccKind::BibItem).map(|o| o.key.as_str()).collect();
    // Every unknown key of one call, in one finding at that call.
    let mut missing: BTreeMap<Span, (Option<String>, Vec<String>)> = BTreeMap::new();
    // BibTeX keeps the spelling it meets first and drops the others of the key
    let mut spelled: BTreeMap<String, &str> = BTreeMap::new();
    for o in analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Cite && o.key != EVERY_ENTRY) {
        let kept = *spelled.entry(bib.model.key(&o.key)).or_insert(&o.key);
        if items.contains(o.key.as_str()) || kept == o.key && bib.declares(&o.key) {
            continue;
        }
        let (span, via) = report.site(o);
        let keys = &mut missing.entry(span).or_insert((via, Vec::new())).1;
        if !keys.contains(&o.key) {
            keys.push(o.key.clone());
        }
    }
    // `missing-database` says why; what else was not read whole may declare them: a note
    if bib.loads.iter().any(|l| l.missing()) {
        return;
    }
    let unread = bib.unread().next().map(|l| match l.name.contains(crate::engine::tex::written_join) {
        true => " (the run does not know the name of a database: it may be declared there)".to_string(),
        false => format!(" (database `{}` was not read: it may be declared there)", l.name),
    });
    let gap = (report.unread("declared").into_iter().chain(unread))
        .chain(
            bib.lost()
                .map(|p| format!(" (a broken entry in `{p}` swallows what follows it: it may be declared there)")),
        )
        .reduce(|a, b| a + &b);
    let declared: Vec<String> = items
        .iter()
        .map(|k| k.to_string())
        .chain(bib.dbs.iter().flat_map(|d| d.entries.iter().map(|e| e.key.clone())))
        .collect();
    // a stub per key at the end of the first database
    let sources = report.edits().sources;
    let first = bib.dbs.first();
    for (span, (via, keys)) in missing {
        let quoted = |k: &String| format!("`{k}`{}", crate::linter::correctness::blank_in(k));
        let named = keys.iter().map(quoted).collect::<Vec<_>>().join(", ");
        let (entry, key) = if keys.len() > 1 { ("entries", "keys") } else { ("an entry", "key") };
        let other = |k: &String| spelled.get(&bib.model.key(k)).filter(|kept| *kept != k && bib.declares(k));
        let recased = keys.iter().any(|k| other(k).is_some());
        let case = keys.iter().find_map(other).map(|k| format!(": BibTeX keeps the spelling `{k}`, cited first"));
        let notes = case.unwrap_or_default() + &via.unwrap_or_default();
        let message = format!("no bibliography entry declares {named}{notes}");
        if let Some(note) = &gap {
            report.add_held(span, &keys.join(","), message, note);
            continue;
        }
        let advice = match keys.iter().find_map(other) {
            Some(kept) => format!("cite it as `{kept}` everywhere"),
            None => format!("add {entry} {named}, or correct the {key}"),
        };
        // no entry's key has a blank, and the kept spelling has its entry
        let fits = !recased && keys.iter().all(|k| k.trim() == k);
        let stub = first.filter(|db| fits && sources.editable(analysis, &db.path)).map(|db| {
            let stubs: String = keys.iter().map(|k| format!("\n@misc{{{k},\n  title = {{TODO}}\n}}\n")).collect();
            vec![match db.part.end == db.text.body().len() {
                true => crate::linter::fix::append(db.path.clone(), &db.text, &stubs),
                false => crate::linter::bibdb::put(db, db.part.end, db.part.end, stubs.trim_end()),
            }]
        });
        // every key a typo of a declared one: the respelled keys first, the stubs the other way
        let near = |k: &String| other(k).map_or_else(|| declared.clone(), |kept| vec![kept.to_string()]);
        let respelled: Option<Vec<Fix>> =
            keys.iter().map(|k| crate::linter::correctness::respell_fix(report, span, k, &near(k))).collect();
        let respelled = respelled.map(|fixes| {
            let description = fixes.iter().map(|f| f.description.as_str()).collect::<Vec<_>>().join(" ");
            let edits = fixes.into_iter().flat_map(|f| f.edits).collect();
            Fix::new(description, Applicability::Unsafe, Some(edits))
        });
        let stub = stub.map(|edits| Fix::new(format!("add a stub for {named}"), Applicability::Unsafe, Some(edits)));
        let fixes: Vec<Fix> = respelled.into_iter().chain(stub).collect();
        match fixes.is_empty() {
            true => report.add(span, &keys.join(","), message, Some(advice)),
            false => report.add_fixes(span, &keys.join(","), message, fixes),
        }
    }
}

fn missing_bibliography(report: &mut Report) {
    report.absent("named");
    let analysis = report.analysis;
    let occurrences = &analysis.facts.occurrences;
    let Some(cite) = occurrences.iter().find(|o| o.kind == OccKind::Cite) else { return };
    let span = report.site(cite).0;
    if occurrences.iter().any(|o| matches!(o.kind, OccKind::BibItem | OccKind::Bibliography))
        || !report.bib().loads.is_empty()
    {
        return unprinted_bibliography(report, span, &cite.key);
    }
    let main = analysis.main_path();
    let dir = crate::project::paths::dir_of(main);
    let bases: Vec<String> = crate::project::overlay::names(&dir)
        .iter()
        .filter_map(|p| p.file_name()?.to_str()?.strip_suffix(".bib").map(str::to_string))
        .collect();
    let message = format!("`{}` is cited, but no bibliography is named", cite.key);
    let edits = report.edits();
    let end = occurrences.iter().find(|o| o.kind == OccKind::EndEnvironment && o.key == "document").map(|o| o.span);
    let start = crate::linter::shared::document_start(analysis);
    let biblatex = crate::linter::shared::loaded(analysis, "biblatex");
    let changes = (!bases.is_empty()).then_some(()).and(end).and_then(|end| match biblatex {
        true => {
            let lines: Vec<String> = bases.iter().map(|b| format!("\\addbibresource{{{b}.bib}}")).collect();
            let mut changes = edits.insert_before(start?, &lines.join("\n"))?;
            changes.extend(edits.insert_before(end, "\\printbibliography")?);
            Some(changes)
        }
        false => {
            let style = crate::plugins::bib::missing_style(analysis);
            let style = style.map(|s| format!("\\bibliographystyle{{{s}}}\n")).unwrap_or_default();
            edits.insert_before(end, &format!("{style}\\bibliography{{{}}}", bases.join(",")))
        }
    });
    match changes {
        Some(changes) => {
            let fix = Fix::new(format!("name `{}.bib`", bases.join(".bib`, `")), Applicability::Unsafe, Some(changes));
            report.add_fix(span, &cite.key, message, fix)
        }
        None => {
            let command = if biblatex { "\\addbibresource{…}" } else { "\\bibliography{…}" };
            report.add(span, &cite.key, message, Some(format!("name the `.bib` file with `{command}`")))
        }
    }
}

/// biblatex reads its databases in the preamble and lists them where `\printbibliography` stands: nothing prints the
/// list. Quiet for a style that cites a work in full (`verbose` and its kind have the macro `cite:full`).
fn unprinted_bibliography(report: &mut Report, span: Span, key: &str) {
    report.absent("printed");
    let analysis = report.analysis;
    if !crate::linter::shared::loaded(analysis, "biblatex") || report.bib().loads.is_empty() {
        return;
    }
    // whatever command prints a list, biblatex notes it for the `.bcf` file, or sets it, or finds it empty
    let set = ["blx@bibliography", "blx@warn@bibempty"].map(|name| analysis.interner.lookup(name));
    let listed = crate::analysis::machine::macro_text(analysis, "blx@dlistnames").is_none_or(|t| !t.is_empty())
        || analysis.facts.expansions.iter().any(|x| set.contains(&Some(x.name)));
    // `bibtex-command-under-biblatex` names a `\bibliography` in the body: the list is missing for that reason
    let refused = |x: &crate::analysis::facts::Expansion| {
        analysis.interner.name(x.name) == "bibliography" && refused_by_biblatex(report, x)
    };
    let whole = analysis.interner.lookup("abx@macro@cite:full");
    if listed
        || whole.is_some_and(|sym| !matches!(analysis.env.meaning(sym), crate::engine::tex::Meaning::Undefined))
        || cited_whole(analysis)
        || analysis.facts.expansions.iter().any(refused)
    {
        return;
    }
    let message = format!("`{key}` is cited, but no `\\printbibliography` lists it");
    let advice = "write `\\printbibliography` where the list belongs";
    let end = |o: &&crate::analysis::facts::Occurrence| o.kind == OccKind::EndEnvironment && o.key == "document";
    let end = analysis.facts.occurrences.iter().find(end).map(|o| o.span);
    let changes = end.and_then(|end| report.edits().insert_before(end, "\\printbibliography"));
    report.add_fix(span, key, message, Fix::new(advice, Applicability::Unsafe, changes));
}

/// Whether the document calls a citation command that prints a work's whole entry, as `\fullcite` does: one whose code
/// runs the entry type's driver.
fn cited_whole(analysis: &Analysis) -> bool {
    let of = |name: &str| analysis.interner.lookup(name).map(|sym| analysis.env.meaning(sym));
    let driver = analysis.interner.lookup("usedriver");
    let codes = analysis.facts.defs.iter().filter_map(|d| {
        let name = analysis.interner.name(d.name).strip_prefix("blx@citei@")?;
        let runs = analysis
            .env
            .meaning(d.name)
            .as_macro()?
            .replacement_text
            .iter()
            .any(|t| t.cs().is_some_and(|c| Some(c) == driver));
        runs.then(|| of(name)).flatten()
    });
    let codes: Vec<crate::engine::tex::Meaning> = codes.collect();
    // a package that loads calls its own commands and prints nothing
    let called = analysis.facts.expansions.iter().filter(|x| x.package.is_none());
    let called: BTreeSet<crate::engine::tex::Sym> = called.map(|x| x.name).collect();
    called.into_iter().any(|name| codes.contains(&analysis.env.meaning(name)))
}

fn missing_database(report: &mut Report) {
    let analysis = report.analysis;
    for l in report.bib().loads.iter().filter(|l| l.missing()) {
        let file = opened(&l.name, l.biber.then_some(DATASOURCE));
        let message = format!("database `{file}` is not found: the bibliography program stops at it");
        // `\addbibresource{refs}`, where `refs.bib` is there
        let whole = opened(&l.name, None);
        let fix = match l.biber && resolve(analysis, &whole, None).is_some() {
            true => {
                let edits = l.spelled.as_ref().and_then(|s| {
                    let at = report.edits().sources.get(&s.file)?.pos(s.item.1);
                    Some(vec![Edit { path: s.file.clone(), start: at, end: at, replacement: ".bib".into() }])
                });
                Fix::new(format!("write `{whole}`: biber adds no extension"), Applicability::Unsafe, edits)
            }
            false => Fix::new("correct the name or add the file", Applicability::Unsafe, None),
        };
        report.add_fix(l.span, &file, message, fix);
    }
}

fn missing_bibliography_style(report: &mut Report) {
    report.absent("named");
    let analysis = report.analysis;
    let called =
        |names: &[&str]| analysis.facts.expansions.iter().find(|x| names.contains(&analysis.interner.name(x.name)));
    let Some(style) = crate::plugins::bib::missing_style(analysis) else { return };
    // Only a document that cites: with nothing cited, nothing needs BibTeX.
    if !analysis.facts.occurrences.iter().any(|o| o.kind == OccKind::Cite) {
        return;
    }
    let Some(span) = report.bib().loads.first().map(|l| l.span) else { return };
    if called(&["bibliography"]).is_none() {
        return;
    }
    let message = "no `\\bibliographystyle` is named: BibTeX stops without one".to_string();
    let call = format!("\\bibliographystyle{{{style}}}");
    let edits = report.edits().insert_before(span, &call);
    let fix = Fix::new(format!("write `{call}`"), Applicability::Unsafe, edits);
    report.add_fix(span, "bibliography", message, fix);
}

fn duplicate_bibliography_entry(report: &mut Report) {
    let analysis = report.analysis;
    // A `.bbl` repeats the database's entries as `\\bibitem`s, so each kind is compared with its own.
    let mut items: BTreeMap<&str, Span> = BTreeMap::new();
    for o in analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::BibItem) {
        match items.get(o.key.as_str()) {
            None => _ = items.insert(&o.key, o.span),
            Some(at) => {
                let message = format!("`{}` is already declared by the `\\bibitem` at {}", o.key, report.place(*at));
                report.add(o.span, &o.key, message, Some("rename or delete one of the two entries".into()));
            }
        }
    }
    // the tool compares keys its own way: BibTeX folds case, biber counts the aliases
    let mut entries: BTreeMap<String, String> = BTreeMap::new();
    let bib = report.bib();
    for db in &bib.dbs {
        let file = crate::linter::bibdb::file_name(&db.path);
        for e in &db.entries {
            let here = format!("{file}:{}", e.line);
            for key in bib.model.names(e) {
                match entries.get(&bib.model.key(key)) {
                    None => _ = entries.insert(bib.model.key(key), here.clone()),
                    Some(earlier) => {
                        let message = format!("`{key}` at {here} is already declared at {earlier}");
                        report.add(db.at, key, message, Some("rename or delete one of the two entries".into()));
                    }
                }
            }
        }
    }
}

fn unused_bibitem(report: &mut Report) {
    report.absent("cited");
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
        report.add(span, &key, format!("`\\bibitem` `{key}` is never cited"), fix);
    }
}
